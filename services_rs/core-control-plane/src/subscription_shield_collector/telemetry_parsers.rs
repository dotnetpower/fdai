// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

pub(super) fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Paginate an Azure Resource Graph query for one subscription using `$skipToken` so large
/// subscriptions never truncate silently at 1,000 rows.
pub async fn query_arg_paginated_for_subscription(
    rg_url: &str,
    token: &str,
    subscription_id: &str,
    kql: &str,
    max_pages: usize,
) -> Result<Value, String> {
    let mut merged_rows: Vec<Value> = Vec::new();
    let mut skip_token: Option<String> = None;
    let pages = max_pages.clamp(1, 64);
    for _ in 0..pages {
        let mut options = json!({
            "resultFormat": "objectArray",
            "$top": 1000
        });
        if let Some(st) = skip_token.as_ref() {
            if let Some(obj) = options.as_object_mut() {
                obj.insert(String::from("$skipToken"), json!(st));
            }
        }
        let body = json!({
            "subscriptions": [subscription_id],
            "query": kql,
            "options": options
        });
        let page = send_arm_json(Method::POST, rg_url, token, Some(body)).await?;
        if let Some(arr) = page.get("data").and_then(Value::as_array) {
            merged_rows.extend(arr.iter().cloned());
        }
        let next_tok = page
            .get("$skipToken")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if next_tok.is_none() {
            break;
        }
        skip_token = next_tok;
    }
    Ok(json!({ "data": merged_rows }))
}

/// Parses Defender for Cloud `securityresources` (`assessments` & `subassessments`) into typed
/// security signals (`(any_seen, signals)`), preserving CVE/TVM identifiers in `detail`.
#[must_use]
pub fn parse_defender_assessments_to_signals(
    payload: &Value,
    now_ms: i64,
) -> (bool, Vec<SecurityActivitySignal>) {
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let any_seen = !rows.is_empty();
    let mut out = Vec::new();
    for (idx, row) in rows.iter().take(500).enumerate() {
        let props = row.get("properties").unwrap_or(&Value::Null);
        let status = props
            .pointer("/status/code")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !status.eq_ignore_ascii_case("Unhealthy") {
            continue;
        }
        let id = row.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let target = props
            .pointer("/resourceDetails/Id")
            .or_else(|| props.pointer("/resourceDetails/id"))
            .or_else(|| props.pointer("/resourceDetails/ResourceId"))
            .and_then(Value::as_str)
            .unwrap_or(id);
        let display = props
            .get("displayName")
            .and_then(Value::as_str)
            .or_else(|| row.get("name").and_then(Value::as_str))
            .unwrap_or("Defender unhealthy assessment");
        let severity = props
            .pointer("/status/severity")
            .or_else(|| props.pointer("/metadata/severity"))
            .and_then(Value::as_str)
            .unwrap_or("Medium");
        let cve_hint = props
            .pointer("/additionalData/cve")
            .or_else(|| props.pointer("/additionalData/patchable"))
            .map(Value::to_string)
            .unwrap_or_default();
        let score = if severity.eq_ignore_ascii_case("Critical") || severity.eq_ignore_ascii_case("High") {
            420
        } else {
            280
        };
        let is_sub = row
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.to_ascii_lowercase().contains("subassessments"));
        let kind = if is_sub || !cve_hint.is_empty() {
            ActivitySignalKind::UnsignedImageDeployed
        } else {
            ActivitySignalKind::PublicAccessEnabled
        };
        out.push(SecurityActivitySignal {
            signal_id: format!("defender:{idx}:{}", id.rsplit('/').next().unwrap_or("assessment")),
            event_time_ms: now_ms,
            actor_id: String::from("microsoft.security/defender-for-cloud"),
            target_node_id: String::from(target),
            kind,
            anomaly_score_x100: score,
            detail: format!("Defender [{severity}] {display} {cve_hint}").trim().to_string(),
        });
    }
    (any_seen, out)
}

/// Parses Azure Policy `policyresources` non-compliant rows into typed guardrail drift signals.
#[must_use]
pub fn parse_policy_noncompliant_to_signals(
    payload: &Value,
    now_ms: i64,
) -> (bool, Vec<SecurityActivitySignal>) {
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let any_seen = !rows.is_empty();
    let mut out = Vec::new();
    for (idx, row) in rows.iter().take(500).enumerate() {
        let props = row.get("properties").unwrap_or(&Value::Null);
        let state = props
            .get("complianceState")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !state.eq_ignore_ascii_case("NonCompliant") {
            continue;
        }
        let target = props
            .get("resourceId")
            .and_then(Value::as_str)
            .or_else(|| row.get("id").and_then(Value::as_str))
            .unwrap_or("");
        let policy_name = props
            .get("policyDefinitionName")
            .or_else(|| props.get("policyAssignmentName"))
            .and_then(Value::as_str)
            .unwrap_or("policy-noncompliant");
        out.push(SecurityActivitySignal {
            signal_id: format!("policy-nc:{idx}:{policy_name}"),
            event_time_ms: now_ms,
            actor_id: String::from("microsoft.policyinsights/policystates"),
            target_node_id: String::from(target),
            kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
            anomaly_score_x100: 320,
            detail: format!("Azure Policy NonCompliant: {policy_name}"),
        });
    }
    (any_seen, out)
}

/// Audits custom RBAC `roledefinitions` returned from `AuthorizationResources` for wildcard `*` actions.
#[must_use]
pub fn parse_custom_role_definitions_to_signals(
    payload: &Value,
    now_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut out = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let rtype = row.get("type").and_then(Value::as_str).unwrap_or("");
        if !rtype.eq_ignore_ascii_case("microsoft.authorization/roledefinitions") {
            continue;
        }
        let props = row.get("properties").unwrap_or(&Value::Null);
        let role_type = props.get("type").and_then(Value::as_str).unwrap_or("");
        if !role_type.eq_ignore_ascii_case("CustomRole") {
            continue;
        }
        let has_wildcard = props
            .get("permissions")
            .and_then(Value::as_array)
            .is_some_and(|perms| {
                perms.iter().any(|p| {
                    p.get("actions")
                        .and_then(Value::as_array)
                        .is_some_and(|acts| {
                            acts.iter().filter_map(Value::as_str).any(|a| {
                                let t = a.trim();
                                t == "*"
                                    || t.eq_ignore_ascii_case("Microsoft.Authorization/*")
                                    || t.eq_ignore_ascii_case("Microsoft.Authorization/roleAssignments/*")
                            })
                        })
                })
            });
        if !has_wildcard {
            continue;
        }
        let id = row.get("id").and_then(Value::as_str).unwrap_or("");
        let role_name = props
            .get("roleName")
            .and_then(Value::as_str)
            .unwrap_or("custom-role");
        out.push(SecurityActivitySignal {
            signal_id: format!("custom-role-wildcard:{idx}:{role_name}"),
            event_time_ms: now_ms,
            actor_id: String::from("microsoft.authorization/roledefinitions"),
            target_node_id: String::from(id),
            kind: ActivitySignalKind::RbacEscalation,
            anomaly_score_x100: 440,
            detail: format!("CustomRole `{role_name}` grants wildcard control-plane actions"),
        });
    }
    out
}

/// Fail-closed ARM endpoint allowlist (SSRF defense).
pub fn validate_arm_base_url(base_url: &str, allow_loopback_test: bool) -> Result<String, &'static str> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case(AZURE_ARM_BASE_URL) {
        return Ok(String::from(AZURE_ARM_BASE_URL));
    }
    if allow_loopback_test && fdai_contracts::loopback::is_loopback_http_url(trimmed) {
        return Ok(String::from(trimmed));
    }
    Err("ARM base URL rejected: only https://management.azure.com is allowed")
}

pub(super) fn parse_tags_map(val: Option<&Value>) -> BTreeMap<String, String> {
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

pub(super) fn parse_first_port(port_spec: &str) -> Option<u16> {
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
            if let Some(rules) = props.pointer("/securityRules") {
                let target_id = props
                    .pointer("/subnets/0/id")
                    .or_else(|| props.pointer("/networkInterfaces/0/id"))
                    .and_then(Value::as_str)
                    .unwrap_or(id);
                for rule in fdai_domain_core::inbound_rules::without_shut_rules(rules) {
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

        let mut enriched_props = props;
        if let Some(obj) = enriched_props.as_object_mut() {
            if let Some(sku) = row.get("sku").filter(|v| !v.is_null()) {
                obj.entry(String::from("_sku")).or_insert_with(|| sku.clone());
            }
            if let Some(loc) = row.get("location").filter(|v| !v.is_null()) {
                obj.entry(String::from("_location")).or_insert_with(|| loc.clone());
            }
            if let Some(plan) = row.get("plan").filter(|v| !v.is_null()) {
                obj.entry(String::from("_plan")).or_insert_with(|| plan.clone());
            }
        }
        resources.push(AzureResourceGraphRecord {
            id: String::from(id),
            resource_type: String::from(rtype),
            name: String::from(name),
            resource_group: String::from(rg),
            properties: enriched_props,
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

pub(super) fn known_builtin_role_name(guid: &str) -> String {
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

/// Whether a text names a decoy. "canary" alone also names a gradual release.
fn names_a_decoy(lower_text: &str) -> bool {
    ["honeytoken", "canarytoken", "canary-token", "canary token", "canary-decoy"]
        .iter()
        .any(|name| lower_text.contains(name))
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
        let is_high_risk_denied_recon = op.contains("begingetaccess")
            || op.contains("authorization/locks/delete")
            || op.contains("authorization/policyassignments/delete")
            || op.contains("diskaccesses/write")
            || op.contains("virtualmachines/capture")
            || op.contains("galleries/share");
        let is_failed = status.eq_ignore_ascii_case("Failed");
        if target.is_empty() {
            continue;
        }
        let ts = row
            .get("eventTimestampMs")
            .and_then(Value::as_i64)
            .or_else(|| {
                row.get("eventTimestamp")
                    .and_then(Value::as_str)
                    .and_then(fdai_domain_core::subscription_security_shield::parse_iso8601_utc_ms)
            })
            .unwrap_or(default_ts_ms);
        if is_failed && !is_high_risk_denied_recon && !super::activity_log_reads::may_be_refused(&op, row) {
            continue;
        }
        if is_failed && !is_high_risk_denied_recon {
            signals.push(SecurityActivitySignal {
                signal_id: format!("arm-denied-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: String::from(actor),
                target_node_id: String::from(target),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 160,
                detail: format!("denied_probe:{op}"),
            });
            continue;
        }
        let detail_text = row
            .pointer("/properties/message")
            .or_else(|| row.get("description"))
            .and_then(Value::as_str)
            .unwrap_or(op.as_str());
        let detail_low = detail_text.to_ascii_lowercase();

        let classified = if names_a_decoy(&detail_low) {
            Some((ActivitySignalKind::CanaryHoneytokenTouched, 999_u32))
        } else if op.contains("authorization/locks/delete") {
            Some((ActivitySignalKind::ResourceLockDeleted, 450_u32))
        } else if op.contains("authorization/policyassignments/delete") {
            Some((ActivitySignalKind::PolicyAssignmentDeleted, 450_u32))
        } else if op.contains("compute/snapshots/begingetaccess")
            || op.contains("compute/disks/begingetaccess")
            || op.contains("diskrestorepoints/begingetaccess")
        {
            Some((ActivitySignalKind::DiskSnapshotSasExported, 520_u32))
        } else if op.contains("compute/images/write")
            || op.contains("compute/virtualmachines/capture")
            || op.contains("compute/galleries/images/versions/write")
            || op.contains("compute/galleries/share")
        {
            Some((ActivitySignalKind::DiskImageOrGalleryExported, 470_u32))
        } else if op.contains("compute/snapshots/write")
            || op.contains("compute/disks/write")
            || op.contains("restorepoints/write")
            || op.contains("compute/diskaccesses/write")
        {
            Some((ActivitySignalKind::DiskSnapshotCreated, 410_u32))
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
        } else if op.contains("cognitiveservices/accounts/deployments/write") {
            Some((ActivitySignalKind::UnauthorizedModelDeploymentBurst, 460_u32))
        } else if op.contains("cognitiveservices/accounts/write")
            || op.contains("cognitiveservices/deletedaccounts")
        {
            Some((ActivitySignalKind::UnapprovedAiResourceCreated, 430_u32))
        } else if op.contains("cognitiveservices/accounts/raipolicies")
            || op.contains("cognitiveservices/accounts/raiblocklists")
            || op.contains("cognitiveservices/accounts/defenderforaisettings")
        {
            Some((ActivitySignalKind::PolicyAssignmentDeleted, 515_u32))
        } else if op.contains("insights/diagnosticsettings/delete")
            || op.contains("cognitiveservices/accounts/delete")
            || op.contains("cognitiveservices/accounts/deployments/delete")
        {
            Some((ActivitySignalKind::GuardrailOrResourceDeleted, 510_u32))
        } else if detail_low.contains("token_spend_spike")
            || detail_low.contains("processedprompttokens")
            || (op.contains("cognitiveservices") && detail_low.contains("429"))
        {
            Some((ActivitySignalKind::AiEndpointUsageSpike, 430_u32))
        } else if op.contains("authorization/policyexemptions/write")
            || (op.contains("authorization/policyassignments/write")
                && detail_low.contains("donotenforce"))
        {
            Some((ActivitySignalKind::PolicyExemptionOrBypassRegistered, 485_u32))
        } else if op.contains("microsoft.quota/quotas/write")
            || op.contains("microsoft.support/supporttickets/write")
            || op.contains("microsoft.capacity/resourceproviders/locations/servicelimits/write")
        {
            Some((ActivitySignalKind::QuotaIncreaseRequested, 460_u32))
        } else if op.contains("cognitiveservices/accounts/listkeys")
            || op.contains("cognitiveservices/accounts/regeneratekey")
        {
            Some((ActivitySignalKind::StealthPersistenceMutated, 510_u32))
        } else if op.contains("authorization/roledefinitions/write")
            || op.contains("virtualnetworkpeerings/write")
            || op.contains("automationaccounts/runbooks/write")
            || op.contains("hybridrunbookworkergroups/write")
            || op.contains("federatedidentitycredentials/write")
        {
            Some((ActivitySignalKind::StealthPersistenceMutated, 460_u32))
        } else if op.contains("recoveryservices/vaults")
            && (op.contains("delete") || op.contains("backuppolicies/write"))
        {
            Some((ActivitySignalKind::BackupOrRecoveryNeutralized, 495_u32))
        } else if op.contains("keyvault/vaults/keys/delete")
            || (op.contains("keyvault") && detail_low.contains("wrapkey"))
            || detail_low.contains("keyvaultproperties")
        {
            Some((ActivitySignalKind::CloudCmkOrCryptoTampered, 515_u32))
        } else if op.contains("virtualmachines/runcommand")
            || op.contains("virtualmachines/extensions/write")
        {
            Some((ActivitySignalKind::PolymorphicExecutionDrift, 465_u32))
        } else if op.contains("microsoft.saas/resources/write")
            || detail_low.contains("provisionedmanaged")
            || fdai_domain_core::subscription_security_shield::is_azure_gpu_sku_or_workload(
                &op,
                &detail_low,
                target,
            )
        {
            Some((ActivitySignalKind::HighCostResourceProvisioned, 490_u32))
        } else {
            None
        };

        if let Some((kind, score)) = classified {
            let caller_ip = row
                .pointer("/httpRequest/clientIpAddress")
                .or_else(|| row.get("callerIpAddress"))
                .or_else(|| row.pointer("/properties/callerIpAddress"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let user_agent = row
                .pointer("/httpRequest/headers/User-Agent")
                .or_else(|| row.pointer("/httpRequest/headers/user-agent"))
                .or_else(|| row.pointer("/properties/userAgent"))
                .or_else(|| row.get("userAgent"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let final_score = if is_failed { score.saturating_sub(40) } else { score };
            let mut final_detail = if is_failed {
                format!("denied_attempt:{detail_text}")
            } else {
                String::from(detail_text)
            };
            if !caller_ip.is_empty() {
                final_detail.push_str(&format!(" ip={caller_ip}"));
            }
            if !user_agent.is_empty() {
                let short_ua: String = user_agent.chars().take(120).collect();
                final_detail.push_str(&format!(" ua={short_ua}"));
            }
            signals.push(SecurityActivitySignal {
                signal_id: format!("arm-act-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: String::from(actor),
                target_node_id: String::from(target),
                kind,
                anomaly_score_x100: final_score,
                detail: final_detail,
            });
        } else {
            for (mi, m) in fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                fdai_domain_core::subscription_security_shield::ThreatSurface::Any,
                &format!("{op} {detail_text}"),
            )
            .iter()
            .take(2)
            .enumerate()
            {
                signals.push(m.to_activity_signal(
                    format!("arm-act-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                    ts,
                    actor,
                    target,
                ));
            }
        }
    }
    signals
}

pub(crate) async fn send_arm_json(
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
    const MAX_ATTEMPTS: usize = 3;
    let mut last_err = String::from("ARM request failed");
    for attempt in 1..=MAX_ATTEMPTS {
        let req = Request::builder()
            .method(method.clone())
            .uri(url)
            .header("Authorization", format!("Bearer {bearer_token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .body(Full::new(payload_bytes.clone()))
            .map_err(|e| format!("failed to build ARM request: {e}"))?;

        let resp = match tokio::time::timeout(ARM_REQUEST_TIMEOUT, client.request(req)).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                last_err = format!("ARM HTTP error: {e}");
                if attempt < MAX_ATTEMPTS {
                    tokio::time::sleep(std::time::Duration::from_millis(250 * attempt as u64)).await;
                    continue;
                }
                return Err(last_err);
            }
            Err(_) => {
                last_err = String::from("ARM request timed out");
                if attempt < MAX_ATTEMPTS {
                    tokio::time::sleep(std::time::Duration::from_millis(250 * attempt as u64)).await;
                    continue;
                }
                return Err(last_err);
            }
        };

        let status = resp.status();
        let retry_after_secs = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|s| s.clamp(1, 15));
        let collected = Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES)
            .collect()
            .await
            .map_err(|e| format!("ARM response read/size limit error: {e}"))?;
        let bytes = collected.to_bytes();
        let code = status.as_u16();
        if code == 429 {
            crate::activity_log_pace::was_refused(url);
        }
        if matches!(code, 429 | 502 | 503 | 504) && attempt < MAX_ATTEMPTS {
            last_err = format!("ARM returned HTTP {code}");
            let wait_secs = retry_after_secs.unwrap_or(attempt as u64);
            tokio::time::sleep(std::time::Duration::from_secs(wait_secs.min(10))).await;
            continue;
        }
        if !status.is_success() {
            return Err(format!("ARM returned HTTP {code}"));
        }
        return fdai_http_runtime::serde_json::from_slice::<Value>(&bytes)
            .map_err(|e| format!("invalid ARM JSON response: {e}"));
    }
    Err(last_err)
}

/// Live read-only Azure subscription collector returning both the telemetry bundle and an
/// epistemic multi-surface coverage receipt (`MultiSurfaceCollectReceipt`). Automatically
/// discovers subscription Log Analytics workspaces from ARG (`properties.customerId`).
pub async fn collect_subscription_telemetry_live_with_receipt(
    subscription_id: &str,
    arm_base_override: Option<&str>,
    allow_loopback_test: bool,
) -> Result<(AzureSubscriptionTelemetryBundle, super::MultiSurfaceCollectReceipt), String> {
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
    let rg_json = query_arg_paginated_for_subscription(
        &rg_url,
        &token,
        subscription_id,
        SUBSCRIPTION_DEFENSE_KQL,
        32,
    )
    .await?;
    let discovered_ws_ids = super::extract_log_analytics_workspace_ids_from_arg(&rg_json);
    let authz_arg_opt = query_arg_paginated_for_subscription(
        &rg_url,
        &token,
        subscription_id,
        SUBSCRIPTION_AUTHORIZATION_KQL,
        8,
    )
    .await
    .ok();
    let defender_arg_opt = query_arg_paginated_for_subscription(
        &rg_url,
        &token,
        subscription_id,
        DEFENDER_ASSESSMENTS_KQL,
        8,
    )
    .await
    .ok();
    let policy_arg_opt = query_arg_paginated_for_subscription(
        &rg_url,
        &token,
        subscription_id,
        POLICY_NONCOMPLIANT_KQL,
        8,
    )
    .await
    .ok();

    let locks_url = format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Authorization/locks?api-version=2020-05-01"
    );
    let mut locked_ids = BTreeSet::new();
    let locks_json_opt = send_arm_json(Method::GET, &locks_url, &token, None).await.ok();
    if let Some(locks_json) = locks_json_opt.as_ref() {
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

    let mut parsed_rg = parse_resource_graph_response(&rg_json, &locked_ids);

    let rbac_url = format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01"
    );
    let rbac_bindings = match send_arm_json(Method::GET, &rbac_url, &token, None).await {
        Ok(rbac_json) => parse_role_assignments_response(&rbac_json, &BTreeMap::new()),
        Err(_) => Vec::new(),
    };

    let now_ms = current_unix_ms();
    let mut positions = if allow_loopback_test {
        super::read_windows::ReadPositions::of_test(Default::default())
    } else {
        super::read_windows::ReadPositions::shared(now_ms).await
    };
    let super::activity_log_reads::ActivityLog { events: act_json_opt, blind_spot: activity_blind_spot } =
        super::activity_log_reads::read_activity_log(&arm_base, &token, subscription_id, now_ms, &mut positions).await;
    let mut activity_signals = act_json_opt
        .as_ref()
        .map(|act_json| parse_activity_log_events(act_json, now_ms))
        .unwrap_or_default();
    let policy_exemptions_url = format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Authorization/policyExemptions?api-version=2022-07-01-preview"
    );
    let policy_exemptions_json_opt = send_arm_json(Method::GET, &policy_exemptions_url, &token, None)
        .await
        .ok();
    let approved_regions = super::parse_approved_regions_env();
    let prod_subscriptions = super::parse_prod_subscriptions_env();
    let nonprod_subscriptions = super::parse_nonprod_subscriptions_env();
    let approved_registries = super::parse_approved_registries_env();
    let (multi_surface_signals, mut multi_surface_receipt, multi_surface_payload) =
        super::collect_multi_surface_telemetry_live_detailed(
            &adapter,
            imds_override.as_deref(),
            now_ms,
            None,
            None,
            &discovered_ws_ids,
            allow_loopback_test,
        )
        .await;
    activity_signals.extend(multi_surface_signals);
    if let Some(spot) = activity_blind_spot {
        multi_surface_receipt.blind_spots.push(spot);
        multi_surface_receipt.complete_coverage = false;
    }

    // Run Cross-Plane Correlation across live Entra Sign-ins, Directory Audits, ARM Activity, & AOAI Diagnostics
    let arm_records_for_corr = act_json_opt
        .as_ref()
        .map(|v| fdai_domain_core::subscription_security_shield::parse_arm_activity_records_from_json(v, now_ms))
        .unwrap_or_default();
    let m365_report_for_corr =
        fdai_domain_core::subscription_security_shield::evaluate_m365_audit_records(
            &multi_surface_payload.m365_audits,
            now_ms,
        );
    let cross_plane_report =
        fdai_domain_core::subscription_security_shield::evaluate_cross_plane_correlation(
            &multi_surface_payload.entra_signins,
            &m365_report_for_corr.ephemeral_secret_windows,
            &arm_records_for_corr,
            &multi_surface_payload.aoai_diagnostics,
            &[],
            &[],
            now_ms,
        );
    activity_signals.extend(cross_plane_report.signals);

    let ext_bundle = super::build_live_extended_telemetry_bundle_with_surfaces(
        subscription_id,
        now_ms,
        &rg_json,
        act_json_opt.as_ref(),
        locks_json_opt.as_ref(),
        policy_exemptions_json_opt.as_ref(),
        &approved_regions,
        &prod_subscriptions,
        &nonprod_subscriptions,
        &approved_registries,
        multi_surface_payload.entra_signins,
        multi_surface_payload.m365_audits,
        multi_surface_payload.aoai_diagnostics,
    );
    let (_ext_report, ext_signals, _ext_edges) = super::evaluate_live_extended_148(&ext_bundle, now_ms);
    activity_signals.extend(ext_signals);
    if let Some(authz_json) = authz_arg_opt.as_ref() {
        activity_signals.extend(parse_custom_role_definitions_to_signals(authz_json, now_ms));
    }
    if let Some(defender_json) = defender_arg_opt.as_ref() {
        let (defender_seen, def_signals) = parse_defender_assessments_to_signals(defender_json, now_ms);
        if defender_seen {
            parsed_rg.defender_for_cloud_enabled = true;
        }
        activity_signals.extend(def_signals);
    }
    if let Some(policy_json) = policy_arg_opt.as_ref() {
        let (policy_seen, pol_signals) = parse_policy_noncompliant_to_signals(policy_json, now_ms);
        if policy_seen {
            parsed_rg.azure_policy_guardrail_enabled = true;
        }
        activity_signals.extend(pol_signals);
    }

    Ok((
        AzureSubscriptionTelemetryBundle {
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
        },
        multi_surface_receipt,
    ))
}

/// Live read-only Azure subscription collector using Keyless Managed Identity / Azure CLI OAuth.
pub async fn collect_subscription_telemetry_live(
    subscription_id: &str,
    arm_base_override: Option<&str>,
    allow_loopback_test: bool,
) -> Result<AzureSubscriptionTelemetryBundle, String> {
    collect_subscription_telemetry_live_with_receipt(
        subscription_id,
        arm_base_override,
        allow_loopback_test,
    )
    .await
    .map(|(bundle, _)| bundle)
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
        let is_eg_failure_recon = ev_type.contains("resourceactionfailure")
            || ev_type.contains("resourcewritefailure");
        let kind_opt = if op.contains("compute/snapshots/begingetaccess")
            || op.contains("compute/disks/begingetaccess")
            || op.contains("diskrestorepoints/begingetaccess")
        {
            Some((ActivitySignalKind::DiskSnapshotSasExported, if is_eg_failure_recon { 480_u32 } else { 520_u32 }))
        } else if op.contains("compute/images/write")
            || op.contains("compute/virtualmachines/capture")
            || op.contains("compute/galleries/images/versions/write")
            || op.contains("compute/galleries/share")
        {
            Some((ActivitySignalKind::DiskImageOrGalleryExported, 470_u32))
        } else if op.contains("compute/snapshots/write")
            || op.contains("compute/disks/write")
            || op.contains("restorepoints/write")
            || op.contains("compute/diskaccesses/write")
        {
            Some((ActivitySignalKind::DiskSnapshotCreated, 410_u32))
        } else if op.contains("cognitiveservices/accounts/deployments/write") {
            Some((ActivitySignalKind::UnauthorizedModelDeploymentBurst, 440_u32))
        } else if op.contains("cognitiveservices/accounts/write") {
            Some((ActivitySignalKind::UnapprovedAiResourceCreated, 410_u32))
        } else if op.contains("logic/workflows/write")
            || op.contains("automation/automationaccounts/runbooks/write")
            || op.contains("virtualmachines/runcommand")
            || op.contains("virtualmachines/extensions/write")
            || op.contains("hybridcompute/machines/extensions/write")
            || op.contains("storageaccounts/encryptionscopes/write")
            || op.contains("storageaccounts/listkeys")
            || op.contains("cognitiveservices/accounts/listkeys")
            || op.contains("networksecuritygroups/securityrules/write")
            || op.contains("listclusteradmincredential")
        {
            Some((ActivitySignalKind::RbacEscalation, 410_u32))
        } else if op.contains("recoveryservices/vaults")
            && (op.contains("delete") || op.contains("protecteditems") || op.contains("backuppolicies"))
        {
            Some((ActivitySignalKind::BackupOrRecoveryNeutralized, 495_u32))
        } else if op.contains("keyvault/vaults/keys/delete") || op.contains("keyvault/vaults/keys/purge") {
            Some((ActivitySignalKind::CloudCmkOrCryptoTampered, 515_u32))
        } else if op.contains("keyvault/vaults/purge") || op.contains("keyvault/vaults/delete") {
            Some((ActivitySignalKind::KeyVaultMassSecretRead, 500_u32))
        } else if op.contains("authorization/locks/delete") {
            Some((ActivitySignalKind::ResourceLockDeleted, 470_u32))
        } else if op.contains("authorization/policyassignments/delete") {
            Some((ActivitySignalKind::PolicyAssignmentDeleted, 470_u32))
        } else if is_eg_failure_recon {
            Some((ActivitySignalKind::DeniedProbeAttempt, 180_u32))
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
        } else {
            let eg_text = format!("{op} {ev_type} {ev}");
            for (mi, m) in fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                fdai_domain_core::subscription_security_shield::ThreatSurface::Any,
                &eg_text,
            )
            .iter()
            .take(2)
            .enumerate()
            {
                signals.push(m.to_activity_signal(
                    format!("eg-sig-{}-{idx}-{mi}-{default_ts_ms}", m.rule.id),
                    default_ts_ms,
                    actor,
                    subject,
                ));
            }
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
            .or_else(|| row.pointer("/initiatedBy/user/userPrincipalName"))
            .or_else(|| row.pointer("/initiatedBy/app/displayName"))
            .or_else(|| row.pointer("/InitiatedBy/user/userPrincipalName"))
            .or_else(|| row.pointer("/InitiatedBy/app/displayName"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown-user");
        let ev_ts = row
            .get("activityDateTime")
            .or_else(|| row.get("createdDateTime"))
            .or_else(|| row.get("TimeGenerated"))
            .and_then(Value::as_str)
            .and_then(fdai_domain_core::subscription_security_shield::parse_iso8601_utc_ms)
            .unwrap_or(default_ts_ms);
        let auth_proto = row
            .get("authenticationProtocol")
            .and_then(Value::as_str)
            .unwrap_or("");
        let activity = fdai_domain_core::subscription_security_shield::normalize_entra_operation_name(
            row.get("activityDisplayName")
                .or_else(|| row.get("operationName"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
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
        let error_code_opt = row
            .pointer("/status/errorCode")
            .or_else(|| row.get("ResultType"))
            .or_else(|| row.get("errorCode"))
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())));
        let is_signin_success = error_code_opt == Some(0);
        let ua_low = row
            .get("userAgent")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        // Later sign-ins of a browser session show one factor although MFA was done, so only tools count.
        let high_risk_single_factor = auth_req.contains("singlefactor")
            && is_signin_success
            && (ua_low.contains("python")
                || ua_low.contains("curl")
                || ua_low.contains("powershell")
                || ua_low.contains("azcli"));
        let risk_tokens =
            fdai_domain_core::subscription_security_shield::extract_risk_event_types_from_value(
                row,
            );
        let has_anonymized_ip = risk_tokens
            .iter()
            .any(|t| t == "anonymizedipaddress" || t == "anonymousipaddress");

        let refused = matches!(
            row.get("result").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase().as_str(),
            "failure" | "failed" | "timeout"
        );
        let hit = if refused && !activity.is_empty() {
            None
        } else if auth_proto.to_ascii_lowercase().contains("devicecode")
            && (is_signin_success || error_code_opt.is_none())
        {
            Some((
                ActivitySignalKind::RbacEscalation,
                460_u32,
                "Entra deviceCode / deviceCodeFlow authentication flow detected (Storm-2372/CaptiveCrunch pattern)",
            ))
        } else if asn_mismatch || has_anonymized_ip {
            Some((
                ActivitySignalKind::AnomalousOutboundExfiltration,
                440_u32,
                "Entra session token/PRT ASN mismatch or anonymous IP replay detected (AiTM/Infostealer)",
            ))
        } else if activity.contains("add service principal credentials")
            || activity.contains("add application credentials")
            || (activity.contains("certificates and secrets management")
                && !fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(row, ev_ts)
                    .adds_no_key())
            || activity.contains("add federated identity credential")
        {
            Some((
                ActivitySignalKind::StealthPersistenceMutated,
                480_u32,
                "Entra SPN/App additional credential or federated identity added (T1098.001)",
            ))
        } else if activity.contains("set domain authentication")
            || activity.contains("federated domain")
        {
            Some((
                ActivitySignalKind::PolicyAssignmentDeleted,
                500_u32,
                "Entra tenant federated domain modified (Golden SAML backdoor risk)",
            ))
        } else if activity.contains("legacygraphapi")
            || activity.contains("directory synchronization")
            || high_risk_single_factor
            || activity.contains("reset user authentication method")
            || is_break_glass
        {
            Some((
                ActivitySignalKind::RbacEscalation,
                430_u32,
                "High-risk Entra identity/legacy-graph/singleFactor/MFA/Break-Glass event",
            ))
        } else {
            None
        };

        if let Some((kind, score, msg)) = hit {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-{}{idx}-{ev_ts}", if high_risk_single_factor { "single-factor-" } else { "" }),
                event_time_ms: ev_ts,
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

pub const MAX_AUTONOMOUS_PROBES_PER_CYCLE: usize = 16;
pub const LIVE_PROBE_REQUEST_TIMEOUT: Duration = Duration::from_secs(4);
pub const MAX_PROBE_CYCLE_BUDGET: Duration = Duration::from_secs(20);

/// Returns a verified Azure ARM `api-version` per resource provider / probe kind (`AZHC-W2-07`).
#[must_use]
pub const fn arm_api_version_for_probe(kind: AzureReadOnlyProbeKind) -> &'static str {
    match kind {
        AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint => "2023-07-01",
        AzureReadOnlyProbeKind::StorageImmutabilityAndPublicAccess
        | AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy => "2023-05-01",
        AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth
        | AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking => "2023-12-01-preview",
        AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess => "2023-07-01",
        AzureReadOnlyProbeKind::AiEndpointPrivateAndManagedAuth
        | AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary => "2023-10-01-preview",
        AzureReadOnlyProbeKind::K8sSubjectAccessReview => "2024-02-01",
        AzureReadOnlyProbeKind::EffectiveNsgRules => "2023-09-01",
        AzureReadOnlyProbeKind::ArmCheckAccess
        | AzureReadOnlyProbeKind::ManagedIdentityImdsScope => "2022-04-01",
        AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog
        | AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil => "2021-05-01-preview",
        AzureReadOnlyProbeKind::DanglingDnsCheck => "2023-07-01",
        AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary => "2024-03-02",
        AzureReadOnlyProbeKind::ConditionalAccessRopcPolicy
        | AzureReadOnlyProbeKind::EntraAppCredentialAndConsent => "v1.0",
        AzureReadOnlyProbeKind::AiDiagnosticSettingsCoverage => "2021-05-01-preview",
        AzureReadOnlyProbeKind::AiPolicyAndLocalAuth => "2023-10-01-preview",
        AzureReadOnlyProbeKind::ManagementGroupNestedRbac => "2022-04-01",
    }
}

/// Fail-closed Azure ARM resource ID validator preventing URL/path injection, percent-encoding
/// traversal (`%2e%2e`/`%2f`), or cross-subscription SSRF (`AZHC-W2-03`).
pub fn validate_azure_arm_resource_id(
    resource_id: &str,
    expected_subscription_id: &str,
) -> Result<String, &'static str> {
    let trimmed = resource_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 512
        || trimmed.contains("..")
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('%')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("invalid_azure_arm_resource_id");
    }
    let expected_prefix = format!("/subscriptions/{}/", expected_subscription_id.trim());
    let expected_sub_only = format!("/subscriptions/{}", expected_subscription_id.trim());
    if !trimmed
        .to_ascii_lowercase()
        .starts_with(&expected_prefix.to_ascii_lowercase())
        && !trimmed.eq_ignore_ascii_case(&expected_sub_only)
    {
        return Err("resource_id_outside_subscription_scope");
    }
    Ok(trimmed.to_string())
}

pub(super) fn trusted_authority_for_probe(kind: AzureReadOnlyProbeKind) -> &'static str {
    match kind {
        AzureReadOnlyProbeKind::EffectiveNsgRules => "azure-network-watcher",
        AzureReadOnlyProbeKind::ArmCheckAccess => "azure-rbac-checkaccess",
        AzureReadOnlyProbeKind::K8sSubjectAccessReview => "azure-aks-sar",
        AzureReadOnlyProbeKind::DanglingDnsCheck => "azure-dns-resolver",
        AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog
        | AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil
        | AzureReadOnlyProbeKind::AiDiagnosticSettingsCoverage => "azure-monitor-diagnostic",
        AzureReadOnlyProbeKind::ManagementGroupNestedRbac => "azure-rbac-checkaccess",
        _ => "azure-arm-read-only-probe",
    }
}

