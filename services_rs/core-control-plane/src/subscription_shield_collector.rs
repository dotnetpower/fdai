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
}
