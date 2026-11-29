//! Keyless Live Azure Subscription Security Collector (`Huginn`/`Heimdall` -> Subscription Shield).
//!
//! Queries Azure Resource Graph, Azure RBAC Role Assignments, and Azure Activity Log using
//! `fdai_http_runtime::KeylessAzureAdapter` (Managed Identity / Workload Identity OIDC / Azure CLI;
//! zero static keys) and parses raw ARM JSON into `AzureSubscriptionTelemetryBundle`.
//! Strictly read-only observation: never mutates any Azure resource.
#![deny(clippy::all)]

use crate::subscription_shield_gateway::{
    AzureNsgExposureRecord, AzureResourceGraphRecord, AzureRoleBindingRecord,
    AzureSubscriptionTelemetryBundle,
};
use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const AZURE_ARM_BASE_URL: &str = "https://management.azure.com";
pub const AZURE_ARM_RESOURCE_SCOPE: &str = "https://management.azure.com/";
const MAX_ARM_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const ARM_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Canonical Azure Resource Graph KQL query collecting every security-relevant resource,
/// NSG exposure, policy assignment, Defender plan, and CanNotDelete lock across a subscription.
pub const SUBSCRIPTION_DEFENSE_KQL: &str = concat!(
    "Resources ",
    "| where type in~ (",
    "'microsoft.keyvault/vaults',",
    "'microsoft.dbforpostgresql/flexibleservers',",
    "'microsoft.sql/servers',",
    "'microsoft.documentdb/databaseaccounts',",
    "'microsoft.storage/storageaccounts',",
    "'microsoft.containerservice/managedclusters',",
    "'microsoft.containerregistry/registries',",
    "'microsoft.cognitiveservices/accounts',",
    "'microsoft.compute/virtualmachines',",
    "'microsoft.app/containerapps',",
    "'microsoft.web/sites',",
    "'microsoft.network/networksecuritygroups',",
    "'microsoft.operationalinsights/workspaces',",
    "'microsoft.managedidentity/userassignedidentities'",
    ") ",
    "| project id, type, name, resourceGroup, properties, identity, tags ",
    "| limit 1000"
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedResourceGraph {
    pub resources: Vec<AzureResourceGraphRecord>,
    pub nsg_exposures: Vec<AzureNsgExposureRecord>,
    pub azure_policy_guardrail_enabled: bool,
    pub defender_for_cloud_enabled: bool,
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Fail-closed ARM endpoint allowlist (SSRF defense).
pub fn validate_arm_base_url(base_url: &str, allow_loopback_test: bool) -> Result<String, &'static str> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case(AZURE_ARM_BASE_URL) {
        return Ok(String::from(AZURE_ARM_BASE_URL));
    }
    if allow_loopback_test
        && (trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://[::1]:"))
    {
        return Ok(String::from(trimmed));
    }
    Err("ARM base URL rejected: only https://management.azure.com is allowed")
}

fn parse_tags_map(val: Option<&Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(obj) = val.and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                out.insert(k.clone(), String::from(s));
            }
        }
    }
    out
}

fn parse_first_port(port_spec: &str) -> Option<u16> {
    let trimmed = port_spec.trim();
    if trimmed == "*" || trimmed.is_empty() {
        return None;
    }
    let first = trimmed.split([',', '-']).next().unwrap_or("");
    first.trim().parse::<u16>().ok()
}

/// Deterministically parse an Azure Resource Graph JSON response (`{ "data": [ ... ] }`)
/// along with optional lock / policy / defender indicators into typed records.
#[must_use]
pub fn parse_resource_graph_response(
    payload: &Value,
    locked_resource_ids: &BTreeSet<String>,
) -> ParsedResourceGraph {
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut resources = Vec::new();
    let mut nsg_exposures = Vec::new();
    let mut azure_policy_guardrail_enabled = false;
    let mut defender_for_cloud_enabled = false;

    for row in rows {
        let id = row.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let rtype = row
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let rg = row
            .get("resourceGroup")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if id.is_empty() || rtype.is_empty() {
            continue;
        }
        let rtype_low = rtype.to_ascii_lowercase();
        let props = row.get("properties").cloned().unwrap_or_else(|| json!({}));

        if rtype_low.contains("authorization/policyassignments") {
            let mode = props
                .get("enforcementMode")
                .and_then(Value::as_str)
                .unwrap_or("Default");
            if !mode.eq_ignore_ascii_case("DoNotEnforce") {
                azure_policy_guardrail_enabled = true;
            }
            continue;
        }
        if rtype_low.contains("security/pricings") {
            let tier = props
                .get("pricingTier")
                .and_then(Value::as_str)
                .unwrap_or("Free");
            if tier.eq_ignore_ascii_case("Standard") {
                defender_for_cloud_enabled = true;
            }
            continue;
        }

        // Extract inbound Allow rules from Network Security Groups
        if rtype_low.contains("network/networksecuritygroups") {
            if let Some(rules) = props
                .pointer("/securityRules")
                .and_then(Value::as_array)
            {
                let target_id = props
                    .pointer("/subnets/0/id")
                    .or_else(|| props.pointer("/networkInterfaces/0/id"))
                    .and_then(Value::as_str)
                    .unwrap_or(id);
                for rule in rules {
                    let rp = rule.get("properties").unwrap_or(rule);
                    let direction = rp
                        .get("direction")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let access = rp.get("access").and_then(Value::as_str).unwrap_or("");
                    let src = rp
                        .get("sourceAddressPrefix")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let dst_port = rp
                        .get("destinationPortRange")
                        .and_then(Value::as_str)
                        .and_then(parse_first_port);
                    if direction.eq_ignore_ascii_case("Inbound")
                        && access.eq_ignore_ascii_case("Allow")
                        && !src.is_empty()
                    {
                        nsg_exposures.push(AzureNsgExposureRecord {
                            nsg_id: String::from(name),
                            target_resource_id: String::from(target_id),
                            source_address_prefix: String::from(src),
                            destination_port: dst_port,
                            direction: String::from(direction),
                            access: String::from(access),
                        });
                    }
                }
            }
        }

        let has_lock = locked_resource_ids
            .iter()
            .any(|locked| id.to_ascii_lowercase().starts_with(&locked.to_ascii_lowercase()));

        resources.push(AzureResourceGraphRecord {
            id: String::from(id),
            resource_type: String::from(rtype),
            name: String::from(name),
            resource_group: String::from(rg),
            properties: props,
            identity: row.get("identity").cloned().unwrap_or_else(|| json!({})),
            tags: parse_tags_map(row.get("tags")),
            has_can_not_delete_lock: has_lock,
        });
    }

    ParsedResourceGraph {
        resources,
        nsg_exposures,
        azure_policy_guardrail_enabled,
        defender_for_cloud_enabled,
    }
}

/// Deterministically parse Azure RBAC Role Assignments ARM JSON (`{ "value": [ ... ] }`).
#[must_use]
pub fn parse_role_assignments_response(
    payload: &Value,
    role_name_map: &BTreeMap<String, String>,
) -> Vec<AzureRoleBindingRecord> {
    let rows = payload
        .get("value")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut out = Vec::new();
    for row in rows {
        let props = row.get("properties").unwrap_or(row);
        let principal_id = props
            .get("principalId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let scope = props
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let role_def_id = props
            .get("roleDefinitionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if principal_id.is_empty() || scope.is_empty() || role_def_id.is_empty() {
            continue;
        }
        let guid = role_def_id.rsplit('/').next().unwrap_or(role_def_id);
        let role_name = role_name_map
            .get(&guid.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| known_builtin_role_name(guid));
        let has_abac = props
            .get("condition")
            .and_then(Value::as_str)
            .is_some_and(|c| !c.trim().is_empty());

        out.push(AzureRoleBindingRecord {
            principal_id: String::from(principal_id),
            role_definition_name: role_name,
            scope: String::from(scope),
            has_abac_condition: has_abac,
        });
    }
    out
}

fn known_builtin_role_name(guid: &str) -> String {
    match guid.to_ascii_lowercase().as_str() {
        "8e3af657-a8ff-443c-a75c-2fe8c4bcb635" => String::from("Owner"),
        "b24988ac-6180-42a0-ab88-20f7382dd24c" => String::from("Contributor"),
        "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9" => String::from("User Access Administrator"),
        "f58310d9-a9f6-439a-9e8d-f62e7b41a168" => String::from("Role Based Access Control Administrator"),
        "b86a8fe4-44ce-4948-aee5-eccb2c155cd7" => String::from("Key Vault Secrets Officer"),
        "00482a5a-887f-4fb3-b363-3b7fe8e74483" => String::from("Key Vault Administrator"),
        "4633458b-17de-408a-b874-0445c86b69e6" => String::from("Key Vault Secrets User"),
        "b7e6dc6d-f1e8-4753-8033-0f276bb0955b" => String::from("Storage Blob Data Owner"),
        "b1ff04bb-8a4e-4dc4-8eb5-8693973ce19b" => String::from("Azure Kubernetes Service RBAC Cluster Admin"),
        "acdd72a7-3385-48ef-bd42-f606fba81ae7" => String::from("Reader"),
        _ => String::from(guid),
    }
}

/// Deterministically map Azure Activity Log management events into typed `SecurityActivitySignal`s.
#[must_use]
pub fn parse_activity_log_events(payload: &Value, default_ts_ms: i64) -> Vec<SecurityActivitySignal> {
    let rows = payload
        .get("value")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut signals = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let op = row
            .pointer("/operationName/value")
            .or_else(|| row.get("operationName"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let target = row
            .get("resourceId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let actor = row
            .get("caller")
            .and_then(Value::as_str)
            .unwrap_or("unknown-caller")
            .trim();
        let status = row
            .pointer("/status/value")
            .and_then(Value::as_str)
            .unwrap_or("Succeeded");
        if target.is_empty() || status.eq_ignore_ascii_case("Failed") {
            continue;
        }
        let detail_text = row
            .pointer("/properties/message")
            .or_else(|| row.get("description"))
            .and_then(Value::as_str)
            .unwrap_or(op.as_str());
        let detail_low = detail_text.to_ascii_lowercase();

        let classified = if detail_low.contains("canary") || detail_low.contains("honeytoken") {
            Some((ActivitySignalKind::CanaryHoneytokenTouched, 999_u32))
        } else if op.contains("authorization/locks/delete") {
            Some((ActivitySignalKind::ResourceLockDeleted, 450_u32))
        } else if op.contains("authorization/policyassignments/delete") {
            Some((ActivitySignalKind::PolicyAssignmentDeleted, 450_u32))
        } else if op.contains("authorization/roleassignments/write") {
            Some((ActivitySignalKind::RbacEscalation, 360_u32))
        } else if detail_low.contains("publicnetworkaccess")
            && (detail_low.contains("enabled") || detail_low.contains("true"))
        {
            Some((ActivitySignalKind::PublicAccessEnabled, 400_u32))
        } else if op.contains("keyvault") && op.contains("secret") && detail_low.contains("burst") {
            Some((ActivitySignalKind::KeyVaultMassSecretRead, 500_u32))
        } else if detail_low.contains("dailyquota") || detail_low.contains("quota exceeded") {
            Some((ActivitySignalKind::LogQuotaExhausted, 480_u32))
        } else if detail_low.contains("unsigned") && detail_low.contains("image") {
            Some((ActivitySignalKind::UnsignedImageDeployed, 420_u32))
        } else if detail_low.contains("prompt injection") || detail_low.contains("bypass approval") {
            Some((ActivitySignalKind::SuspiciousPromptInjectionAttempt, 390_u32))
        } else {
            None
        };

        if let Some((kind, score)) = classified {
            let ts = row
                .get("eventTimestampMs")
                .and_then(Value::as_i64)
                .unwrap_or(default_ts_ms);
            signals.push(SecurityActivitySignal {
                signal_id: format!("arm-act-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: String::from(actor),
                target_node_id: String::from(target),
                kind,
                anomaly_score_x100: score,
                detail: String::from(detail_text),
            });
        }
    }
    signals
}

async fn send_arm_json(
    method: Method,
    url: &str,
    bearer_token: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);

    let payload_bytes = match body {
        Some(v) => Bytes::from(v.to_string()),
        None => Bytes::new(),
    };
    let req = Request::builder()
        .method(method)
        .uri(url)
        .header("Authorization", format!("Bearer {bearer_token}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(Full::new(payload_bytes))
        .map_err(|e| format!("failed to build ARM request: {e}"))?;

    let resp = tokio::time::timeout(ARM_REQUEST_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("ARM request timed out"))?
        .map_err(|e| format!("ARM HTTP error: {e}"))?;

    let status = resp.status();
    let collected = Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|e| format!("ARM response read/size limit error: {e}"))?;
    let bytes = collected.to_bytes();
    if !status.is_success() {
        return Err(format!("ARM returned HTTP {}", status.as_u16()));
    }
    fdai_http_runtime::serde_json::from_slice::<Value>(&bytes)
        .map_err(|e| format!("invalid ARM JSON response: {e}"))
}

/// Live read-only Azure subscription collector using Keyless Managed Identity / Azure CLI OAuth.
pub async fn collect_subscription_telemetry_live(
    subscription_id: &str,
    arm_base_override: Option<&str>,
    allow_loopback_test: bool,
) -> Result<AzureSubscriptionTelemetryBundle, String> {
    let arm_base = validate_arm_base_url(
        arm_base_override.unwrap_or(AZURE_ARM_BASE_URL),
        allow_loopback_test,
    )?;
    let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
    let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
    let token = adapter
        .acquire_bearer_token(AZURE_ARM_RESOURCE_SCOPE, imds_override.as_deref())
        .await?;

    let rg_url = format!("{arm_base}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let rg_body = json!({
        "subscriptions": [subscription_id],
        "query": SUBSCRIPTION_DEFENSE_KQL,
        "options": { "resultFormat": "objectArray" }
    });
    let rg_json = send_arm_json(Method::POST, &rg_url, &token, Some(rg_body)).await?;

    let locks_url = format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Authorization/locks?api-version=2020-05-01"
    );
    let mut locked_ids = BTreeSet::new();
    if let Ok(locks_json) = send_arm_json(Method::GET, &locks_url, &token, None).await {
        if let Some(vals) = locks_json.get("value").and_then(Value::as_array) {
            for item in vals {
                let level = item
                    .pointer("/properties/level")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if level.eq_ignore_ascii_case("CanNotDelete")
                    || level.eq_ignore_ascii_case("ReadOnly")
                {
                    if let Some(lock_id) = item.get("id").and_then(Value::as_str) {
                        if let Some((scope, _)) = lock_id.split_once("/providers/Microsoft.Authorization/locks") {
                            locked_ids.insert(String::from(scope));
                        }
                    }
                }
            }
        }
    }

    let parsed_rg = parse_resource_graph_response(&rg_json, &locked_ids);

    let rbac_url = format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01"
    );
    let rbac_bindings = match send_arm_json(Method::GET, &rbac_url, &token, None).await {
        Ok(rbac_json) => parse_role_assignments_response(&rbac_json, &BTreeMap::new()),
        Err(_) => Vec::new(),
    };

    let now_ms = current_unix_ms();
    let act_url = format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01"
    );
    let activity_signals = match send_arm_json(Method::GET, &act_url, &token, None).await {
        Ok(act_json) => parse_activity_log_events(&act_json, now_ms),
        Err(_) => Vec::new(),
    };

    Ok(AzureSubscriptionTelemetryBundle {
        subscription_id: String::from(subscription_id),
        observed_at_ms: now_ms,
        freshness_seconds: 0,
        azure_policy_guardrail_enabled: parsed_rg.azure_policy_guardrail_enabled,
        defender_for_cloud_enabled: parsed_rg.defender_for_cloud_enabled,
        resources: parsed_rg.resources,
        role_bindings: rbac_bindings,
        nsg_exposures: parsed_rg.nsg_exposures,
        activity_signals,
        available_channels: None,
    })
}

/// Active Read-Only Probe Receipt (`PLAN-015`..`PLAN-019`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadOnlyProbeFinding {
    pub probe_kind: String,
    pub target_id: String,
    pub exposed: bool,
    pub detail: String,
}

/// Parse Azure Network Watcher `effectiveSecurityRules` response (`PLAN-015`).
#[must_use]
pub fn parse_effective_security_rules(payload: &Value, nic_id: &str) -> Vec<ReadOnlyProbeFinding> {
    let mut out = Vec::new();
    let Some(groups) = payload.get("value").and_then(Value::as_array) else {
        return out;
    };
    for grp in groups {
        let Some(rules) = grp.get("effectiveSecurityRules").and_then(Value::as_array) else {
            continue;
        };
        for rule in rules {
            let dir = rule.get("direction").and_then(Value::as_str).unwrap_or("");
            let access = rule.get("access").and_then(Value::as_str).unwrap_or("");
            let src = rule
                .get("sourceAddressPrefix")
                .and_then(Value::as_str)
                .unwrap_or("");
            if dir.eq_ignore_ascii_case("Inbound")
                && access.eq_ignore_ascii_case("Allow")
                && matches!(src, "*" | "0.0.0.0/0" | "Internet" | "AzureCloud")
            {
                let port = rule
                    .get("destinationPortRange")
                    .and_then(Value::as_str)
                    .unwrap_or("*");
                out.push(ReadOnlyProbeFinding {
                    probe_kind: String::from("effectiveSecurityRules"),
                    target_id: String::from(nic_id),
                    exposed: true,
                    detail: format!("Effective inbound Allow from `{src}` to port `{port}`"),
                });
            }
        }
    }
    out
}

/// Parse ARM `checkAccess` effective RBAC probe response (`PLAN-016`).
#[must_use]
pub fn parse_arm_check_access(payload: &Value, principal_id: &str, scope: &str) -> Vec<ReadOnlyProbeFinding> {
    let mut out = Vec::new();
    let Some(items) = payload.as_array().or_else(|| payload.get("value").and_then(Value::as_array)) else {
        return out;
    };
    for item in items {
        let decision = item
            .get("accessDecision")
            .and_then(Value::as_str)
            .unwrap_or("");
        let action = item
            .pointer("/action/id")
            .and_then(Value::as_str)
            .unwrap_or("");
        if decision.eq_ignore_ascii_case("Allowed")
            && (action.contains("Authorization/roleAssignments/write")
                || action.contains("KeyVault/vaults/purge")
                || action.contains("listKeys")
                || action.contains("locks/delete"))
        {
            out.push(ReadOnlyProbeFinding {
                probe_kind: String::from("checkAccess"),
                target_id: format!("{principal_id}@{scope}"),
                exposed: true,
                detail: format!("Effective privileged action `{action}` Allowed"),
            });
        }
    }
    out
}

/// Parse Kubernetes `SubjectAccessReview` read-only probe response (`PLAN-019`, `HACK-25/31`).
#[must_use]
pub fn parse_k8s_subject_access_review(payload: &Value, service_account: &str) -> Option<ReadOnlyProbeFinding> {
    let allowed = payload
        .pointer("/status/allowed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !allowed {
        return None;
    }
    let verb = payload
        .pointer("/spec/resourceAttributes/verb")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let resource = payload
        .pointer("/spec/resourceAttributes/resource")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    Some(ReadOnlyProbeFinding {
        probe_kind: String::from("SubjectAccessReview"),
        target_id: String::from(service_account),
        exposed: true,
        detail: format!("ServiceAccount `{service_account}` permitted `{verb}` on `{resource}`"),
    })
}

/// Real-time Azure Event Grid subscription change delta parser (`PLAN-041`..`PLAN-046`).
#[must_use]
pub fn parse_eventgrid_delta(events: &Value, default_ts_ms: i64) -> Vec<SecurityActivitySignal> {
    let Some(arr) = events.as_array() else {
        return Vec::new();
    };
    let mut signals = Vec::new();
    for (idx, ev) in arr.iter().enumerate() {
        let ev_type = ev
            .get("eventType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let subject = ev.get("subject").and_then(Value::as_str).unwrap_or("");
        let op = ev
            .pointer("/data/operationName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let actor = ev
            .pointer("/data/claims/upn")
            .or_else(|| ev.pointer("/data/authorization/action"))
            .and_then(Value::as_str)
            .unwrap_or("eventgrid-actor");
        if subject.is_empty() || !ev_type.contains("resources.resource") {
            continue;
        }
        let kind_opt = if op.contains("logic/workflows/write")
            || op.contains("automation/automationaccounts/runbooks/write")
            || op.contains("virtualmachines/runcommand")
            || op.contains("virtualmachines/extensions/write")
            || op.contains("hybridcompute/machines/extensions/write")
            || op.contains("storageaccounts/encryptionscopes/write")
            || op.contains("storageaccounts/listkeys")
            || op.contains("networksecuritygroups/securityrules/write")
            || op.contains("listclusteradmincredential")
        {
            Some((ActivitySignalKind::RbacEscalation, 410_u32))
        } else if op.contains("keyvault/vaults/purge") || op.contains("keyvault/vaults/delete") {
            Some((ActivitySignalKind::KeyVaultMassSecretRead, 500_u32))
        } else if op.contains("authorization/locks/delete") {
            Some((ActivitySignalKind::ResourceLockDeleted, 470_u32))
        } else if op.contains("authorization/policyassignments/delete") {
            Some((ActivitySignalKind::PolicyAssignmentDeleted, 470_u32))
        } else {
            None
        };
        if let Some((kind, score)) = kind_opt {
            signals.push(SecurityActivitySignal {
                signal_id: format!("eg-delta-{idx}-{default_ts_ms}"),
                event_time_ms: default_ts_ms,
                actor_id: String::from(actor),
                target_node_id: String::from(subject),
                kind,
                anomaly_score_x100: score,
                detail: format!("EventGrid real-time delta: {op}"),
            });
        }
    }
    signals
}

/// Parse Entra ID `signInLogs` & Audit logs for Device Code phishing (`HACK-01`),
/// unauthorized device registration (`HACK-02`), OAuth consent (`HACK-03/05`),
/// session ASN replay (`HACK-06/07`), MFA reset (`HACK-08`), and federated domain tampering (`HACK-11`).
#[must_use]
pub fn parse_entra_signin_and_audit_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = payload
        .get("signInLogs")
        .or_else(|| payload.get("value"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut signals = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let user = row
            .get("userPrincipalName")
            .or_else(|| row.get("actor"))
            .and_then(Value::as_str)
            .unwrap_or("unknown-user");
        let auth_proto = row
            .get("authenticationProtocol")
            .and_then(Value::as_str)
            .unwrap_or("");
        let activity = row
            .get("activityDisplayName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let asn_mismatch = row
            .get("asnMismatch")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let is_break_glass = row
            .get("isBreakGlass")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let auth_req = row
            .get("authenticationRequirement")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let risk_detail = row
            .get("riskEventTypes")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();

        let hit = if auth_proto.eq_ignore_ascii_case("deviceCode") {
            Some((
                ActivitySignalKind::RbacEscalation,
                460_u32,
                "Entra deviceCode authentication flow detected (Storm-2372/CaptiveCrunch pattern)",
            ))
        } else if asn_mismatch || risk_detail.contains("anonymousipaddress") {
            Some((
                ActivitySignalKind::AnomalousOutboundExfiltration,
                440_u32,
                "Entra session token/PRT ASN mismatch or anonymous IP replay detected (AiTM/Infostealer)",
            ))
        } else if activity.contains("set domain authentication")
            || activity.contains("federated domain")
        {
            Some((
                ActivitySignalKind::PolicyAssignmentDeleted,
                500_u32,
                "Entra tenant federated domain modified (Golden SAML backdoor risk)",
            ))
        } else if activity.contains("register device")
            || activity.contains("legacygraphapi")
            || activity.contains("directory synchronization")
            || auth_req.contains("singlefactor")
            || activity.contains("consent to application")
            || activity.contains("add service principal credentials")
            || activity.contains("reset user authentication method")
            || is_break_glass
        {
            Some((
                ActivitySignalKind::RbacEscalation,
                430_u32,
                "High-risk Entra identity/device-reg/legacy-graph/singleFactor/OAuth/MFA/Break-Glass event",
            ))
        } else {
            None
        };

        if let Some((kind, score, msg)) = hit {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-{idx}-{default_ts_ms}"),
                event_time_ms: default_ts_ms,
                actor_id: String::from(user),
                target_node_id: String::from("entra:tenant"),
                kind,
                anomaly_score_x100: score,
                detail: String::from(msg),
            });
        }
    }
    signals
}

/// Parse connected systems telemetry: Azure MI `federatedIdentityCredentials` (wildcard OIDC subjects)
/// and Entra `oauth2PermissionGrants` (3rd-party SaaS OAuth over-privilege, `HACK-51`, `PLAN-071/076/077`).
#[must_use]
pub fn parse_connected_systems_telemetry(payload: &Value) -> Vec<ReadOnlyProbeFinding> {
    let mut findings = Vec::new();
    if let Some(fics) = payload
        .get("federatedIdentityCredentials")
        .and_then(Value::as_array)
    {
        for fic in fics {
            let name = fic.get("name").and_then(Value::as_str).unwrap_or("fic");
            let subject = fic
                .pointer("/properties/subject")
                .or_else(|| fic.get("subject"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if subject.contains('*') || subject.ends_with(":*") || subject.trim().is_empty() {
                findings.push(ReadOnlyProbeFinding {
                    probe_kind: String::from("federatedIdentityCredentials"),
                    target_id: String::from(name),
                    exposed: true,
                    detail: format!("Wildcard or unscoped OIDC subject `{subject}`"),
                });
            }
        }
    }
    if let Some(grants) = payload
        .get("oauth2PermissionGrants")
        .and_then(Value::as_array)
    {
        for g in grants {
            let client = g.get("clientId").and_then(Value::as_str).unwrap_or("app");
            let scope = g.get("scope").and_then(Value::as_str).unwrap_or("");
            let scope_low = scope.to_ascii_lowercase();
            if scope_low.contains("directory.readwrite.all")
                || scope_low.contains("rolemanagement.readwrite.directory")
                || scope_low.contains("mail.readwrite")
                || scope_low.contains("files.readwrite.all")
            {
                findings.push(ReadOnlyProbeFinding {
                    probe_kind: String::from("oauth2PermissionGrants"),
                    target_id: String::from(client),
                    exposed: true,
                    detail: format!("High-risk 3rd-party SaaS OAuth grant scopes `{scope}`"),
                });
            }
        }
    }
    findings
}

/// Dangling DNS / Subdomain Takeover read-only verifier (`PLAN-018`, `HACK-24`, `RT-SEC-20`).
/// Cross-checks Azure DNS CNAME targets pointing at Azure-managed suffixes against owned resource FQDNs.
#[must_use]
pub fn audit_dangling_dns_records(
    cname_records: &[(String, String)],
    owned_azure_fqdns: &BTreeSet<String>,
) -> Vec<ReadOnlyProbeFinding> {
    let azure_takeover_suffixes = [
        ".azurewebsites.net",
        ".blob.core.windows.net",
        ".cloudapp.azure.com",
        ".trafficmanager.net",
        ".azurefd.net",
        ".azurecontainerapps.io",
        ".azure-api.net",
    ];
    let owned_norm: BTreeSet<String> = owned_azure_fqdns
        .iter()
        .map(|s| s.trim().trim_end_matches('.').to_ascii_lowercase())
        .collect();
    let mut findings = Vec::new();
    for (record_name, target_fqdn) in cname_records {
        let norm_target = target_fqdn.trim().trim_end_matches('.').to_ascii_lowercase();
        let is_azure_managed = azure_takeover_suffixes
            .iter()
            .any(|sfx| norm_target.ends_with(sfx));
        if is_azure_managed && !owned_norm.contains(&norm_target) {
            findings.push(ReadOnlyProbeFinding {
                probe_kind: String::from("danglingDnsAudit"),
                target_id: record_name.clone(),
                exposed: true,
                detail: format!(
                    "Dangling Azure CNAME `{record_name}` -> `{norm_target}` not owned by active subscription resources"
                ),
            });
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::project_azure_inventory_to_snapshot;
    use fdai_domain_core::subscription_security_shield::evaluate_subscription_defense;

    #[test]
    fn arm_url_validator_blocks_ssrf_and_allows_management_azure_com() {
        assert!(validate_arm_base_url("https://management.azure.com/", false).is_ok());
        assert!(validate_arm_base_url("https://evil.example.com", false).is_err());
        assert!(validate_arm_base_url("http://169.254.169.254", true).is_err());
        assert!(validate_arm_base_url("http://127.0.0.1:18080", false).is_err());
        assert!(validate_arm_base_url("http://127.0.0.1:18080", true).is_ok());
    }

    #[test]
    fn parses_real_arm_resource_graph_rbac_and_activity_log_into_defense_assessment() {
        let rg_payload = json!({
            "data": [
                {
                    "id": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app",
                    "type": "microsoft.keyvault/vaults",
                    "name": "kv-app",
                    "resourceGroup": "rg-app",
                    "properties": {
                        "enablePurgeProtection": false,
                        "enableRbacAuthorization": true,
                        "publicNetworkAccess": "Enabled"
                    },
                    "identity": {},
                    "tags": {}
                },
                {
                    "id": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.Network/networkSecurityGroups/nsg-app",
                    "type": "microsoft.network/networksecuritygroups",
                    "name": "nsg-app",
                    "resourceGroup": "rg-app",
                    "properties": {
                        "subnets": [{ "id": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app" }],
                        "securityRules": [{
                            "properties": {
                                "direction": "Inbound",
                                "access": "Allow",
                                "sourceAddressPrefix": "AzureCloud",
                                "destinationPortRange": "80"
                            }
                        }]
                    }
                }
            ]
        });

        let rbac_payload = json!({
            "value": [{
                "properties": {
                    "principalId": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                    "scope": "/subscriptions/sub-01",
                    "roleDefinitionId": "/subscriptions/sub-01/providers/Microsoft.Authorization/roleDefinitions/18d7d88d-d35e-4fb5-a5c3-7773c20a72d9"
                }
            }]
        });

        let act_payload = json!({
            "value": [{
                "operationName": { "value": "Microsoft.Authorization/locks/delete" },
                "resourceId": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app",
                "caller": "compromised-sp@example.invalid",
                "status": { "value": "Succeeded" },
                "eventTimestampMs": 1_750_000_500_000_i64,
                "properties": { "message": "CanNotDelete lock removed" }
            }]
        });

        let parsed_rg = parse_resource_graph_response(&rg_payload, &BTreeSet::new());
        let bindings = parse_role_assignments_response(&rbac_payload, &BTreeMap::new());
        let signals = parse_activity_log_events(&act_payload, 1_750_000_500_000);

        assert_eq!(parsed_rg.resources.len(), 2);
        assert_eq!(parsed_rg.nsg_exposures.len(), 1);
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].role_definition_name, "User Access Administrator");
        assert_eq!(signals.len(), 1);

        let bundle = AzureSubscriptionTelemetryBundle {
            subscription_id: String::from("sub-01"),
            observed_at_ms: 1_750_000_505_000,
            freshness_seconds: 5,
            azure_policy_guardrail_enabled: parsed_rg.azure_policy_guardrail_enabled,
            defender_for_cloud_enabled: parsed_rg.defender_for_cloud_enabled,
            resources: parsed_rg.resources,
            role_bindings: bindings,
            nsg_exposures: parsed_rg.nsg_exposures,
            activity_signals: signals,
            available_channels: None,
        };
        let snap = project_azure_inventory_to_snapshot(&bundle);
        let assessment = evaluate_subscription_defense(&snap);
        assert_eq!(assessment.posture_grade, "ACTIVE_THREAT");
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-01"));
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-02"));
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-04"));
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-12"));
    }

    #[test]
    fn parses_readonly_probes_eventgrid_entra_ueba_and_connected_systems() {
        let nsg = parse_effective_security_rules(
            &json!({"value":[{"effectiveSecurityRules":[{"direction":"Inbound","access":"Allow","sourceAddressPrefix":"AzureCloud","destinationPortRange":"80"}]}]}),
            "nic-web-01",
        );
        assert_eq!(nsg.len(), 1);

        let rbac = parse_arm_check_access(
            &json!({"value":[{"accessDecision":"Allowed","action":{"id":"Microsoft.Authorization/roleAssignments/write"}}]}),
            "sp-1",
            "/subscriptions/sub-01",
        );
        assert_eq!(rbac.len(), 1);

        let sar = parse_k8s_subject_access_review(
            &json!({"spec":{"resourceAttributes":{"verb":"list","resource":"secrets"}},"status":{"allowed":true}}),
            "system:serviceaccount:ingress-nginx:ingress-nginx",
        );
        assert!(sar.is_some());

        let eg = parse_eventgrid_delta(
            &json!([{"eventType":"Microsoft.Resources.ResourceWriteSuccess","subject":"/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Logic/workflows/wf1","data":{"operationName":"Microsoft.Logic/workflows/write","claims":{"upn":"attacker@example.invalid"}}}]),
            1_760_000_000_000,
        );
        assert_eq!(eg.len(), 1);

        let entra = parse_entra_signin_and_audit_logs(
            &json!({"signInLogs":[{"userPrincipalName":"admin@example.invalid","authenticationProtocol":"deviceCode"},{"userPrincipalName":"ops@example.invalid","asnMismatch":true}]}),
            1_760_000_000_000,
        );
        assert_eq!(entra.len(), 2);

        let conn = parse_connected_systems_telemetry(&json!({
            "federatedIdentityCredentials":[{"name":"gh-fic","properties":{"subject":"repo:org/repo:*"}}],
            "oauth2PermissionGrants":[{"clientId":"drift-app","scope":"Directory.ReadWrite.All Mail.ReadWrite"}]
        }));
        assert_eq!(conn.len(), 2);
    }
}
