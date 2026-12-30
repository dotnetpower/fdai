// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, Zero-I/O Cross-Plane Identity-to-AI Hijacking Correlator (`AP-16`),
//! 24h Cross-Subscription AI Sprawl Ledger, Post-Deletion Token Survival Detector,
//! Post-Containment 72h Residual Compromise Watchlist, Structured AOAI Diagnostic Parser,
//! and Management Group Nested-Group Policy-Bypass Auditor.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde_json::Value;

use super::entra_signin_detector::{parse_iso8601_utc_ms, EntraSignInRecord};
use super::m365_audit_detector::EphemeralSecretWindow;

pub const TOKEN_SURVIVAL_POST_REVOKE_WINDOW_MS: i64 = 60 * 60 * 1_000;
pub const AI_SPRAWL_WINDOW_MS: i64 = 24 * 3_600 * 1_000;
pub const AI_SPRAWL_MIN_SUBSCRIPTIONS: usize = 3;
pub const AI_SPRAWL_MIN_ACCOUNTS: usize = 5;
pub const POST_CONTAINMENT_WATCHLIST_WINDOW_MS: i64 = 72 * 3_600 * 1_000;
pub const AOAI_TOKEN_SPIKE_THRESHOLD: u64 = 500_000;

/// Normalized ARM Activity Log event carrying IP/UA/Subscription for 3-plane correlation.
///
/// The contextual fields after `status` are optional, parsed from the Activity Log
/// `properties` / `requestbody` payload when available, and stay empty (`Default`) otherwise so
/// mandatory 35-control evaluators can fail closed on missing evidence instead of guessing.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ArmActivityRecord {
    pub timestamp_ms: i64,
    pub subscription_id: String,
    pub caller: String,
    pub caller_ip: String,
    pub user_agent: String,
    pub operation: String,
    pub resource_id: String,
    pub status: String,
    /// Role definition ID (GUID or full ARM ID) written by `roleAssignments/write` (`al-06`).
    pub role_definition_id: String,
    /// Basic auth `allow` written by `basicPublishingCredentialsPolicies/write` (`al-18`, DET-135).
    pub allow_basic_auth: Option<bool>,
    /// Defender `pricingTier` written by `Microsoft.Security/pricings/write` (`al-17`, DET-098).
    pub pricing_tier: String,
    /// AOAI deployment model name (`al-20`).
    pub deployment_model: String,
    /// AOAI deployment capacity in TPM/PTU units (`al-20`).
    pub deployment_capacity: Option<u64>,
    /// AOAI deployment SKU name (`al-20`).
    pub deployment_sku: String,
    /// Resource region (`al-08`).
    pub location: String,
    /// Prior App Service state, e.g. `Stopped` (`al-05`).
    pub site_state_before: String,
    /// True when the write created a new resource (`al-09`, `al-10`).
    pub is_new_resource: bool,
    /// Raw Activity Log `properties` JSON (optional, kept for replay/evidence; never secrets).
    pub properties_json: String,
}

/// Structured Azure OpenAI / Cognitive Services Data-Plane Diagnostic Log row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AoaiDiagnosticRecord {
    pub timestamp_ms: i64,
    pub resource_id: String,
    pub category: String,
    pub operation_name: String,
    pub caller_ip: String,
    pub auth_type: String,
    pub status_code: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// Management Group scope RBAC / PIM assignment entry (including nested group expansion).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MgRbacAssignmentRecord {
    pub principal_id: String,
    pub principal_type: String,
    pub role_name: String,
    pub scope: String,
    pub via_nested_group: bool,
    pub is_pim_eligible_only: bool,
    pub allowed_actions: Vec<String>,
}

/// Containment action timestamp + attacker IOC fingerprint for 72h post-containment watch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContainmentWatchEntry {
    pub actor_id: String,
    pub contained_at_ms: i64,
    pub attacker_ips: Vec<String>,
    pub attacker_user_agents: Vec<String>,
}

/// Quantitative cross-plane correlation report feeding `AP-16` and bitemporal ontology distillation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrossPlaneCorrelationReport {
    pub ap16_killchain_detected: bool,
    pub post_deletion_token_survival_hits: usize,
    pub cross_sub_ai_sprawl_actors: usize,
    pub shared_ip_cross_plane_bridges: usize,
    pub post_containment_residual_hits: usize,
    pub aoai_apikey_or_token_spike_hits: usize,
    pub mg_policy_bypass_principals: usize,
    pub ai_dataplane_blindspot_resources: Vec<String>,
    pub signals: Vec<SecurityActivitySignal>,
}

#[must_use]
pub fn parse_arm_activity_records_from_json(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<ArmActivityRecord> {
    let rows = payload
        .get("value")
        .and_then(Value::as_array)
        .or_else(|| payload.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut out = Vec::with_capacity(rows.len().min(4_096));
    for row in rows.iter().take(4_096) {
        let ts = row
            .get("eventTimestampMs")
            .and_then(Value::as_i64)
            .or_else(|| {
                row.get("eventTimestamp")
                    .or_else(|| row.get("TimeGenerated"))
                    .and_then(Value::as_str)
                    .and_then(parse_iso8601_utc_ms)
            })
            .unwrap_or(default_ts_ms);
        let resource_id = row
            .get("resourceId")
            .or_else(|| row.get("_ResourceId"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let sub = row
            .get("subscriptionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| extract_subscription_from_arm_id(&resource_id));
        let operation = row
            .pointer("/operationName/value")
            .or_else(|| row.get("operationName"))
            .or_else(|| row.get("OperationNameValue"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let caller = row
            .get("caller")
            .or_else(|| row.get("Caller"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let caller_ip = row
            .pointer("/httpRequest/clientIpAddress")
            .or_else(|| row.get("callerIpAddress"))
            .or_else(|| row.get("CallerIpAddress"))
            .or_else(|| row.pointer("/properties/callerIpAddress"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let user_agent = row
            .pointer("/httpRequest/headers/User-Agent")
            .or_else(|| row.pointer("/httpRequest/headers/user-agent"))
            .or_else(|| row.pointer("/properties/userAgent"))
            .or_else(|| row.get("userAgent"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(256)
            .collect();
        let status = row
            .pointer("/status/value")
            .or_else(|| row.get("status"))
            .or_else(|| row.get("ActivityStatusValue"))
            .and_then(Value::as_str)
            .unwrap_or("Succeeded")
            .trim()
            .to_string();
        if operation.is_empty() && resource_id.is_empty() {
            continue;
        }
        let mut rec = ArmActivityRecord {
            timestamp_ms: ts,
            subscription_id: sub,
            caller,
            caller_ip,
            user_agent,
            operation,
            resource_id,
            status,
            ..ArmActivityRecord::default()
        };
        enrich_arm_activity_record_context(row, &mut rec);
        out.push(rec);
    }
    out
}

fn ctx_str<'a>(v: &'a Value, ptr: &str) -> &'a str {
    v.pointer(ptr).and_then(Value::as_str).map_or("", str::trim)
}

fn ctx_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn ctx_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

/// Maximum retained length of the sanitized `properties_json` evidence string.
const MAX_PROPERTIES_JSON_LEN: usize = 4_096;

fn first_ctx_str(candidates: &[&str]) -> String {
    candidates
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Parses a value that may be an embedded JSON string (Activity Log `requestbody`,
/// Log Analytics `Properties`) or an already-structured object.
fn embedded_json(v: Option<&Value>) -> Value {
    match v {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or(Value::Null),
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

/// Extracts the optional mandatory-monitoring context (`role_definition_id`, `allow_basic_auth`,
/// `pricing_tier`, AOAI deployment model/SKU/capacity, `location`, `site_state_before`,
/// `is_new_resource`) from an ARM Activity Log row in any of the shapes FDAI ingests:
/// raw Activity Log JSON (`properties.requestbody` string), Log Analytics `AzureActivity`
/// (`Properties` / `Properties_d` with nested `requestbody`), or pre-normalized flat keys.
///
/// Missing values are left at their `Default` so downstream rules fail closed. The raw
/// `requestbody` is never copied into `properties_json` because it can contain secrets.
pub fn enrich_arm_activity_record_context(row: &Value, rec: &mut ArmActivityRecord) {
    let first_json = |v: &Value, keys: &[&str]| -> Value {
        keys.iter()
            .map(|k| embedded_json(v.get(*k)))
            .find(|j| !j.is_null())
            .unwrap_or(Value::Null)
    };
    let props = first_json(row, &["properties", "Properties_d", "Properties"]);
    let req = {
        let nested = first_json(&props, &["requestbody", "requestBody", "RequestBody"]);
        if nested.is_null() {
            first_json(row, &["requestbody", "requestBody"])
        } else {
            nested
        }
    };
    let resp = first_json(&props, &["responseBody", "responsebody", "ResponseBody"]);

    if rec.role_definition_id.is_empty() {
        rec.role_definition_id = first_ctx_str(&[
            ctx_str(&req, "/properties/roleDefinitionId"),
            ctx_str(&req, "/Properties/RoleDefinitionId"),
            ctx_str(&props, "/roleDefinitionId"),
            ctx_str(row, "/roleDefinitionId"),
            ctx_str(row, "/role_definition_id"),
        ]);
    }
    if rec.allow_basic_auth.is_none() {
        rec.allow_basic_auth = [
            req.pointer("/properties/allow"),
            req.pointer("/Properties/Allow"),
            props.get("allow"),
            row.get("allowBasicAuth"),
            row.get("allow_basic_auth"),
        ]
        .into_iter()
        .flatten()
        .find_map(ctx_bool);
    }
    if rec.pricing_tier.is_empty() {
        rec.pricing_tier = first_ctx_str(&[
            ctx_str(&req, "/properties/pricingTier"),
            ctx_str(&req, "/Properties/PricingTier"),
            ctx_str(&props, "/pricingTier"),
            ctx_str(row, "/pricingTier"),
            ctx_str(row, "/pricing_tier"),
        ]);
    }
    if rec.deployment_model.is_empty() {
        rec.deployment_model = first_ctx_str(&[
            ctx_str(&req, "/properties/model/name"),
            ctx_str(&props, "/deploymentModel"),
            ctx_str(row, "/deploymentModel"),
            ctx_str(row, "/deployment_model"),
        ]);
    }
    if rec.deployment_sku.is_empty() {
        rec.deployment_sku = first_ctx_str(&[
            ctx_str(&req, "/sku/name"),
            ctx_str(&props, "/deploymentSku"),
            ctx_str(row, "/deploymentSku"),
            ctx_str(row, "/deployment_sku"),
        ]);
    }
    if rec.deployment_capacity.is_none() {
        rec.deployment_capacity = [
            req.pointer("/sku/capacity"),
            req.pointer("/properties/scaleSettings/capacity"),
            props.get("deploymentCapacity"),
            row.get("deploymentCapacity"),
            row.get("deployment_capacity"),
        ]
        .into_iter()
        .flatten()
        .find_map(ctx_u64);
    }
    if rec.location.is_empty() {
        rec.location = first_ctx_str(&[
            ctx_str(&req, "/location"),
            ctx_str(&resp, "/location"),
            ctx_str(&props, "/location"),
            ctx_str(row, "/location"),
        ]);
    }
    if rec.site_state_before.is_empty() {
        rec.site_state_before = first_ctx_str(&[
            ctx_str(&props, "/siteStateBefore"),
            ctx_str(row, "/siteStateBefore"),
            ctx_str(row, "/site_state_before"),
        ]);
    }
    if !rec.is_new_resource {
        let sub_status = first_ctx_str(&[
            ctx_str(row, "/subStatus/value"),
            ctx_str(row, "/subStatus"),
            ctx_str(row, "/ActivitySubstatusValue"),
            ctx_str(&props, "/statusCode"),
        ])
        .to_ascii_lowercase();
        rec.is_new_resource = sub_status == "created"
            || [
                props.get("isNewResource"),
                row.get("isNewResource"),
                row.get("is_new_resource"),
            ]
            .into_iter()
            .flatten()
            .find_map(ctx_bool)
            .unwrap_or(false);
    }
    if rec.properties_json.is_empty() {
        if let Value::Object(map) = &props {
            // Never retain request/response bodies: they can carry secrets or connection strings.
            let sanitized: serde_json::Map<String, Value> = map
                .iter()
                .filter(|(k, _)| {
                    let kl = k.to_ascii_lowercase();
                    kl != "requestbody" && kl != "responsebody"
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if !sanitized.is_empty() {
                let encoded = Value::Object(sanitized).to_string();
                if encoded.len() <= MAX_PROPERTIES_JSON_LEN {
                    rec.properties_json = encoded;
                }
            }
        }
    }
}

#[must_use]
pub fn extract_subscription_from_arm_id(arm_id: &str) -> String {
    let parts: Vec<&str> = arm_id.split('/').collect();
    for win in parts.windows(2) {
        if win[0].eq_ignore_ascii_case("subscriptions") && !win[1].trim().is_empty() {
            return win[1].trim().to_ascii_lowercase();
        }
    }
    String::new()
}

fn is_policy_bypass_action(action: &str) -> bool {
    let al = action.trim().to_ascii_lowercase();
    if al == "*" || al == "microsoft.authorization/*" {
        return true;
    }
    if matches!(
        al.as_str(),
        "microsoft.authorization/roleassignments/write"
            | "microsoft.authorization/roleassignments/*"
            | "microsoft.authorization/elevateaccess/action"
    ) {
        return true;
    }
    let is_policy_plane = al.starts_with("microsoft.authorization/policyassignments/")
        || al.starts_with("microsoft.authorization/policyexemptions/")
        || al.starts_with("microsoft.authorization/policydefinitions/")
        || al.starts_with("microsoft.authorization/policysetdefinitions/");
    is_policy_plane
        && (al.ends_with("/write") || al.ends_with("/delete") || al.ends_with("/*"))
}

/// Evaluates Management Group RBAC/PIM assignments for Azure Policy bypass risk.
#[must_use]
pub fn audit_mg_rbac_policy_bypass(
    assignments: &[MgRbacAssignmentRecord],
    observed_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let mut signals = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for rec in assignments {
        let scope_low = rec.scope.trim().to_ascii_lowercase();
        let is_mg_or_root = scope_low == "/"
            || scope_low.contains("/providers/microsoft.management/managementgroups/");
        if !is_mg_or_root || rec.is_pim_eligible_only {
            continue;
        }
        let role_low = rec.role_name.trim().to_ascii_lowercase();
        let has_policy_bypass_role = role_low == "owner"
            || role_low == "resource policy contributor"
            || role_low == "user access administrator"
            || rec.allowed_actions.iter().any(|a| is_policy_bypass_action(a));
        if !has_policy_bypass_role {
            continue;
        }
        let principal_key = rec.principal_id.trim().to_ascii_lowercase();
        if !seen.insert((principal_key, scope_low.clone())) {
            continue;
        }
        let score = if rec.via_nested_group { 655 } else { 610 };
        signals.push(SecurityActivitySignal {
            signal_id: format!("mg-policy-bypass-{}-{}", rec.principal_id, observed_ts_ms),
            event_time_ms: observed_ts_ms,
            actor_id: rec.principal_id.clone(),
            target_node_id: rec.scope.clone(),
            kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
            anomaly_score_x100: score,
            detail: format!(
                "Standing Management Group policy-bypass privilege: principal `{}` ({}, nested_group={}) holds `{}` at scope `{}`",
                rec.principal_id, rec.principal_type, rec.via_nested_group, rec.role_name, rec.scope
            ),
        });
    }
    signals
}

/// Evaluates structured Azure OpenAI / Cognitive Services Data-Plane diagnostic logs.
#[must_use]
pub fn evaluate_aoai_diagnostic_records(
    records: &[AoaiDiagnosticRecord],
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let mut signals = Vec::new();
    let mut tokens_by_ip_res: BTreeMap<(String, String), (u64, usize, i64)> = BTreeMap::new();
    let mut apikey_seen: BTreeSet<(String, String)> = BTreeSet::new();

    for (idx, rec) in records.iter().enumerate() {
        let ts = if rec.timestamp_ms > 0 {
            rec.timestamp_ms
        } else {
            default_ts_ms
        };
        let auth_low = rec.auth_type.trim().to_ascii_lowercase();
        let op_low = rec.operation_name.trim().to_ascii_lowercase();
        let is_inference = op_low.contains("chatcompletions")
            || op_low.contains("completions")
            || op_low.contains("responses")
            || op_low.contains("embeddings")
            || rec.category.eq_ignore_ascii_case("RequestResponse");
        if (auth_low == "apikey" || auth_low == "api_key" || auth_low == "key")
            && is_inference
            && apikey_seen.insert((rec.caller_ip.clone(), rec.resource_id.clone()))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("aoai-apikey-dataplane-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: format!("ip:{}", rec.caller_ip),
                target_node_id: rec.resource_id.clone(),
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                anomaly_score_x100: 545,
                detail: format!(
                    "Azure OpenAI data-plane inference via static ApiKey from ip `{}` on `{}` (op=`{}`)",
                    rec.caller_ip, rec.resource_id, rec.operation_name
                ),
            });
        }
        let total_tok = rec.prompt_tokens.saturating_add(rec.completion_tokens);
        let entry = tokens_by_ip_res
            .entry((rec.caller_ip.clone(), rec.resource_id.clone()))
            .or_insert((0, 0, ts));
        entry.0 = entry.0.saturating_add(total_tok);
        entry.1 += 1;
        entry.2 = entry.2.max(ts);
    }

    for ((ip, res), (tok_sum, calls, last_ts)) in tokens_by_ip_res {
        if tok_sum >= AOAI_TOKEN_SPIKE_THRESHOLD {
            signals.push(SecurityActivitySignal {
                signal_id: format!("aoai-token-spike-{ip}-{last_ts}"),
                event_time_ms: last_ts,
                actor_id: format!("ip:{ip}"),
                target_node_id: res.clone(),
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                anomaly_score_x100: 625,
                detail: format!(
                    "Azure OpenAI data-plane token surge (LLMjacking indicator): {tok_sum} tokens across {calls} calls from ip `{ip}` on `{res}`"
                ),
            });
        }
    }
    signals
}

/// Evaluates 3-Plane correlation across Entra Sign-in, Ephemeral App Secret windows,
/// ARM Activity Logs, AOAI Data-Plane Diagnostics, MG RBAC, and 72h Post-Containment Watchlist.
#[must_use]
pub fn evaluate_cross_plane_correlation(
    entra_signins: &[EntraSignInRecord],
    secret_windows: &[EphemeralSecretWindow],
    arm_events: &[ArmActivityRecord],
    aoai_diag_records: &[AoaiDiagnosticRecord],
    mg_rbac_assignments: &[MgRbacAssignmentRecord],
    containment_watch: &[ContainmentWatchEntry],
    default_ts_ms: i64,
) -> CrossPlaneCorrelationReport {
    let mut report = CrossPlaneCorrelationReport::default();

    let mut entra_suspicious_ips: BTreeSet<String> = BTreeSet::new();
    let mut ropc_or_mfa_bypass_actors: BTreeSet<String> = BTreeSet::new();
    for rec in entra_signins {
        let ip = rec.ip_address.trim();
        let code = rec.error_code.unwrap_or(-1);
        let proto = rec.authentication_protocol.trim().to_ascii_lowercase();
        if !ip.is_empty() && (matches!(code, 50126 | 50053 | 50076 | 50079 | 7000215) || proto.contains("ropc")) {
            entra_suspicious_ips.insert(ip.to_string());
        }
        if proto.contains("ropc") && code == 0 && !rec.user_principal_name.trim().is_empty() {
            ropc_or_mfa_bypass_actors.insert(rec.user_principal_name.trim().to_ascii_lowercase());
        }
    }

    let mut sp_arm_after_secret = false;
    for win in secret_windows {
        let app_low = win.target_app_id.trim().to_ascii_lowercase();
        let actor_low = win.actor.trim().to_ascii_lowercase();
        let mut surviving_calls = 0_usize;
        let mut latest_call_ts = win.valid_to_ms;
        for arm in arm_events {
            let arm_caller_low = arm.caller.trim().to_ascii_lowercase();
            let caller_matches = (!app_low.is_empty() && arm_caller_low.contains(&app_low))
                || (!actor_low.is_empty() && arm_caller_low == actor_low);
            let in_survival_window = arm.timestamp_ms > win.valid_to_ms
                && arm.timestamp_ms <= win.valid_to_ms.saturating_add(TOKEN_SURVIVAL_POST_REVOKE_WINDOW_MS);
            let in_active_window = arm.timestamp_ms >= win.valid_from_ms
                && arm.timestamp_ms <= win.valid_to_ms.saturating_add(TOKEN_SURVIVAL_POST_REVOKE_WINDOW_MS);
            if caller_matches && in_active_window {
                sp_arm_after_secret = true;
            }
            if caller_matches && in_survival_window {
                surviving_calls += 1;
                latest_call_ts = latest_call_ts.max(arm.timestamp_ms);
            }
        }
        if surviving_calls > 0 {
            report.post_deletion_token_survival_hits += 1;
            report.signals.push(SecurityActivitySignal {
                signal_id: format!("xplane-token-survival-{app_low}-{latest_call_ts}"),
                event_time_ms: latest_call_ts,
                actor_id: if app_low.is_empty() { actor_low } else { app_low.clone() },
                target_node_id: format!("entra:ephemeral-credential:{app_low}"),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 690,
                detail: format!(
                    "Post-deletion JWT token survival: {surviving_calls} ARM control-plane calls executed after ephemeral secret `{}` was deleted (within 60m validity tail)",
                    win.secret_display_name
                ),
            });
        }
    }

    struct AiArmSample {
        ts: i64,
        sub: String,
        account: Option<String>,
        ip: String,
        is_deploy: bool,
        is_listkeys: bool,
    }
    let mut ai_samples_by_actor: BTreeMap<String, Vec<AiArmSample>> = BTreeMap::new();
    let mut created_ai_resources: BTreeSet<String> = BTreeSet::new();
    let mut shared_ip_hits: BTreeSet<String> = BTreeSet::new();

    for arm in arm_events {
        let op_low = arm.operation.trim().to_ascii_lowercase();
        let is_ai_create = op_low.contains("cognitiveservices/accounts/write");
        let is_ai_deploy = op_low.contains("cognitiveservices/accounts/deployments/write");
        let is_ai_listkeys = op_low.contains("cognitiveservices/accounts/listkeys");
        if is_ai_create && !arm.resource_id.is_empty() {
            created_ai_resources.insert(arm.resource_id.to_ascii_lowercase());
        }
        if is_ai_create || is_ai_deploy || is_ai_listkeys {
            let actor = if arm.caller.trim().is_empty() {
                format!("ip:{}", arm.caller_ip.trim())
            } else {
                arm.caller.trim().to_ascii_lowercase()
            };
            ai_samples_by_actor.entry(actor).or_default().push(AiArmSample {
                ts: arm.timestamp_ms,
                sub: arm.subscription_id.trim().to_ascii_lowercase(),
                account: if is_ai_create && !arm.resource_id.trim().is_empty() {
                    Some(arm.resource_id.trim().to_ascii_lowercase())
                } else {
                    None
                },
                ip: arm.caller_ip.trim().to_string(),
                is_deploy: is_ai_deploy,
                is_listkeys: is_ai_listkeys,
            });
        }

        if !arm.caller_ip.is_empty()
            && entra_suspicious_ips.contains(&arm.caller_ip)
            && (is_ai_create || is_ai_deploy || is_ai_listkeys)
            && shared_ip_hits.insert(arm.caller_ip.clone())
        {
            report.shared_ip_cross_plane_bridges += 1;
            report.signals.push(SecurityActivitySignal {
                signal_id: format!("xplane-shared-ip-{}-{}", arm.caller_ip, arm.timestamp_ms),
                event_time_ms: arm.timestamp_ms,
                actor_id: format!("ip:{}", arm.caller_ip),
                target_node_id: arm.resource_id.clone(),
                kind: ActivitySignalKind::UnapprovedAiResourceCreated,
                anomaly_score_x100: 675,
                detail: format!(
                    "Shared-IP cross-plane bridge: Entra attack IP `{}` also executed ARM `{}` on `{}`",
                    arm.caller_ip, arm.operation, arm.resource_id
                ),
            });
        }
    }

    let mut has_sprawl = false;
    for (actor, samples) in &mut ai_samples_by_actor {
        samples.sort_by_key(|s| s.ts);
        let mut best: Option<(usize, usize, usize, usize, usize, i64)> = None;
        let mut left = 0_usize;
        for right in 0..samples.len() {
            while samples[right].ts.saturating_sub(samples[left].ts) > AI_SPRAWL_WINDOW_MS {
                left += 1;
            }
            let slice = &samples[left..=right];
            let subs: BTreeSet<&str> = slice.iter().map(|s| s.sub.as_str()).filter(|s| !s.is_empty()).collect();
            let accounts: BTreeSet<&str> = slice.iter().filter_map(|s| s.account.as_deref()).collect();
            let ips: BTreeSet<&str> = slice.iter().map(|s| s.ip.as_str()).filter(|s| !s.is_empty()).collect();
            let deployments = slice.iter().filter(|s| s.is_deploy).count();
            let list_keys = slice.iter().filter(|s| s.is_listkeys).count();
            if subs.len() >= AI_SPRAWL_MIN_SUBSCRIPTIONS
                || accounts.len() >= AI_SPRAWL_MIN_ACCOUNTS
                || (accounts.len() >= 2 && list_keys >= 2)
            {
                let rank = accounts.len() + subs.len();
                let replace = best.is_none_or(|(ba, bs, ..)| rank > ba + bs);
                if replace {
                    best = Some((accounts.len(), subs.len(), ips.len(), deployments, list_keys, samples[right].ts));
                }
            }
        }
        if let Some((acct_cnt, sub_cnt, ip_cnt, dep_cnt, lk_cnt, last_ts)) = best {
            has_sprawl = true;
            report.cross_sub_ai_sprawl_actors += 1;
            report.signals.push(SecurityActivitySignal {
                signal_id: format!("xplane-ai-sprawl-{actor}-{last_ts}"),
                event_time_ms: last_ts,
                actor_id: actor.clone(),
                target_node_id: String::from("azure:cross-subscription:ai-sprawl"),
                kind: ActivitySignalKind::OffHoursMassProvisioningBurst,
                anomaly_score_x100: 710,
                detail: format!(
                    "24h Cross-Subscription AI Sprawl (LLMjacking): actor `{actor}` provisioned {acct_cnt} AI accounts across {sub_cnt} subscriptions ({ip_cnt} IPs, {dep_cnt} deployments, {lk_cnt} listKeys)"
                ),
            });
        }
    }

    let diag_resources: BTreeSet<String> = aoai_diag_records
        .iter()
        .map(|d| d.resource_id.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    for res in &created_ai_resources {
        if !diag_resources.contains(res) {
            report.ai_dataplane_blindspot_resources.push(res.clone());
        }
    }

    let aoai_sigs = evaluate_aoai_diagnostic_records(aoai_diag_records, default_ts_ms);
    report.aoai_apikey_or_token_spike_hits = aoai_sigs.len();
    report.signals.extend(aoai_sigs);

    let mg_sigs = audit_mg_rbac_policy_bypass(mg_rbac_assignments, default_ts_ms);
    report.mg_policy_bypass_principals = mg_sigs.len();
    report.signals.extend(mg_sigs);

    for watch in containment_watch {
        let watch_actor = watch.actor_id.trim().to_ascii_lowercase();
        let watch_ips: BTreeSet<&str> = watch.attacker_ips.iter().map(String::as_str).collect();
        let watch_uas: Vec<String> = watch
            .attacker_user_agents
            .iter()
            .map(|u| u.trim().to_ascii_lowercase())
            .filter(|u| !u.is_empty())
            .collect();
        for rec in entra_signins {
            let ts = rec.timestamp_ms;
            if ts <= watch.contained_at_ms
                || ts > watch.contained_at_ms.saturating_add(POST_CONTAINMENT_WATCHLIST_WINDOW_MS)
            {
                continue;
            }
            let same_actor = !watch_actor.is_empty()
                && rec.user_principal_name.trim().eq_ignore_ascii_case(&watch_actor);
            let same_ip = watch_ips.contains(rec.ip_address.trim());
            let rec_ua_low = rec.user_agent.trim().to_ascii_lowercase();
            let same_ua = !rec_ua_low.is_empty() && watch_uas.iter().any(|u| rec_ua_low.contains(u));
            if (same_actor || same_ip) && (same_ip || same_ua) && rec.error_code == Some(0) {
                report.post_containment_residual_hits += 1;
                report.signals.push(SecurityActivitySignal {
                    signal_id: format!("xplane-post-contain-{}-{ts}", watch.actor_id),
                    event_time_ms: ts,
                    actor_id: if rec.user_principal_name.is_empty() {
                        watch.actor_id.clone()
                    } else {
                        rec.user_principal_name.clone()
                    },
                    target_node_id: String::from("entra:post-containment-watchlist"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 700,
                    detail: format!(
                        "Post-containment residual compromise within 72h: matching attacker fingerprint (ip=`{}`, ua=`{}`) succeeded after containment at {}",
                        rec.ip_address, rec.user_agent, watch.contained_at_ms
                    ),
                });
                break;
            }
        }
    }

    let stages_hit = usize::from(!ropc_or_mfa_bypass_actors.is_empty())
        + usize::from(!secret_windows.is_empty() || sp_arm_after_secret)
        + usize::from(has_sprawl || report.shared_ip_cross_plane_bridges > 0)
        + usize::from(report.post_deletion_token_survival_hits > 0);
    if stages_hit >= 2 && (has_sprawl || sp_arm_after_secret || report.shared_ip_cross_plane_bridges > 0) {
        report.ap16_killchain_detected = true;
        report.signals.push(SecurityActivitySignal {
            signal_id: format!("ap16-cross-plane-ai-hijack-{default_ts_ms}"),
            event_time_ms: default_ts_ms,
            actor_id: String::from("cross-plane-killchain"),
            target_node_id: String::from("attack-path:AP-16"),
            kind: ActivitySignalKind::UnapprovedAiResourceCreated,
            anomaly_score_x100: 750,
            detail: format!(
                "AP-16 Cross-Plane Identity-to-AI Hijacking kill-chain verified ({stages_hit}/4 stages: ropc_bypass={}, ephemeral_secrets={}, ai_sprawl_actors={}, token_survival={}, blindspot_ai_resources={})",
                ropc_or_mfa_bypass_actors.len(),
                secret_windows.len(),
                report.cross_sub_ai_sprawl_actors,
                report.post_deletion_token_survival_hits,
                report.ai_dataplane_blindspot_resources.len()
            ),
        });
    }

    report.signals.sort_by(|a, b| {
        b.anomaly_score_x100
            .cmp(&a.anomaly_score_x100)
            .then_with(|| a.event_time_ms.cmp(&b.event_time_ms))
            .then_with(|| a.signal_id.cmp(&b.signal_id))
    });
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correlates_full_ap16_killchain_token_survival_sprawl_and_blindspot() {
        let base = 1_760_500_000_000_i64;
        let entra = vec![EntraSignInRecord {
            timestamp_ms: base,
            user_principal_name: String::from("compromised@example.invalid"),
            ip_address: String::from("198.51.100.77"),
            error_code: Some(0),
            authentication_protocol: String::from("ropc"),
            user_agent: String::from("python-requests/2.31.0"),
            ..EntraSignInRecord::default()
        }];
        let secret_windows = vec![EphemeralSecretWindow {
            actor: String::from("compromised@example.invalid"),
            target_app_id: String::from("sp-app-01"),
            secret_display_name: String::from("diag-i0001-tmp-key"),
            valid_from_ms: base + 10_000,
            valid_to_ms: base + 25_000,
            lifetime_secs: 15,
        }];
        let mut arm = Vec::new();
        for s in 1..=3 {
            arm.push(ArmActivityRecord {
                timestamp_ms: base + 40_000 + (s as i64) * 5_000,
                subscription_id: format!("sub-synth-{s}"),
                caller: String::from("sp-app-01"),
                caller_ip: String::from("198.51.100.77"),
                user_agent: String::from("python-requests/2.31.0"),
                operation: String::from("microsoft.cognitiveservices/accounts/write"),
                resource_id: format!("/subscriptions/sub-synth-{s}/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-{s}"),
                status: String::from("Succeeded"),
                ..ArmActivityRecord::default()
            });
        }
        let mg = vec![MgRbacAssignmentRecord {
            principal_id: String::from("grp-nested-admin"),
            principal_type: String::from("Group"),
            role_name: String::from("Resource Policy Contributor"),
            scope: String::from("/providers/Microsoft.Management/managementGroups/root-mg"),
            via_nested_group: true,
            is_pim_eligible_only: false,
            allowed_actions: vec![String::from("Microsoft.Authorization/policyAssignments/*")],
        }];

        let report = evaluate_cross_plane_correlation(
            &entra,
            &secret_windows,
            &arm,
            &[],
            &mg,
            &[],
            base + 100_000,
        );
        assert!(report.ap16_killchain_detected);
        assert_eq!(report.post_deletion_token_survival_hits, 1);
        assert_eq!(report.cross_sub_ai_sprawl_actors, 1);
        assert_eq!(report.shared_ip_cross_plane_bridges, 1);
        assert_eq!(report.mg_policy_bypass_principals, 1);
        assert_eq!(report.ai_dataplane_blindspot_resources.len(), 3);
    }

    #[test]
    fn hardening_sliding_24h_sprawl_survives_multiday_log_span_and_empty_app_id_does_not_false_match() {
        let base = 1_760_700_000_000_i64;
        let mut arm = Vec::new();
        for s in 1..=3 {
            arm.push(ArmActivityRecord {
                timestamp_ms: base + (s as i64) * 1_000,
                subscription_id: format!("sub-win-{s}"),
                caller: String::from("SP-Actor-MixedCase"),
                caller_ip: String::from("198.51.100.88"),
                user_agent: String::from("python-requests/2.31.0"),
                operation: String::from("Microsoft.CognitiveServices/accounts/write"),
                resource_id: format!("/subscriptions/sub-win-{s}/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai-{s}"),
                status: String::from("Succeeded"),
                ..ArmActivityRecord::default()
            });
        }
        // Stray event 40 hours later (total span > 24h) MUST NOT suppress the 3-sub burst in hour 0!
        arm.push(ArmActivityRecord {
            timestamp_ms: base + 40 * 3_600 * 1_000,
            subscription_id: String::from("sub-win-4"),
            caller: String::from("SP-Actor-MixedCase"),
            caller_ip: String::from("198.51.100.88"),
            user_agent: String::from("python-requests/2.31.0"),
            operation: String::from("Microsoft.CognitiveServices/accounts/write"),
            resource_id: String::from("/subscriptions/sub-win-4/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai-4"),
            status: String::from("Succeeded"),
            ..ArmActivityRecord::default()
        });
        let empty_win = vec![EphemeralSecretWindow {
            actor: String::new(),
            target_app_id: String::new(),
            secret_display_name: String::from("empty"),
            valid_from_ms: base - 10_000,
            valid_to_ms: base,
            lifetime_secs: 10,
        }];
        let report = evaluate_cross_plane_correlation(&[], &empty_win, &arm, &[], &[], &[], base + 50_000);
        assert_eq!(report.cross_sub_ai_sprawl_actors, 1);
        assert_eq!(report.post_deletion_token_survival_hits, 0);
    }

    #[test]
    fn round4_mg_rbac_policy_bypass_excludes_readonly_and_catches_policy_def_and_role_write() {
        let base = 1_760_000_000_000_i64;
        let mg_scope = String::from("/providers/Microsoft.Management/managementGroups/mg-root");
        let assignments = vec![
            // Read-only custom auditor role must NOT FP as Policy bypass.
            MgRbacAssignmentRecord {
                principal_id: String::from("auditor-ro@contoso.example"),
                principal_type: String::from("User"),
                role_name: String::from("Custom Policy Reader"),
                scope: mg_scope.clone(),
                allowed_actions: vec![
                    String::from("Microsoft.Authorization/policyAssignments/read"),
                    String::from("Microsoft.Authorization/policyExemptions/read"),
                ],
                is_pim_eligible_only: false,
                via_nested_group: false,
            },
            // Policy definition mutation can disable policies and MUST be flagged.
            MgRbacAssignmentRecord {
                principal_id: String::from("policy-mutator@contoso.example"),
                principal_type: String::from("ServicePrincipal"),
                role_name: String::from("Custom Policy Editor"),
                scope: mg_scope.clone(),
                allowed_actions: vec![String::from(
                    "Microsoft.Authorization/policyDefinitions/write",
                )],
                is_pim_eligible_only: false,
                via_nested_group: false,
            },
            // Duplicate principal differing only in case must be deduplicated.
            MgRbacAssignmentRecord {
                principal_id: String::from("POLICY-MUTATOR@CONTOSO.EXAMPLE"),
                principal_type: String::from("ServicePrincipal"),
                role_name: String::from("Custom Role Writer"),
                scope: mg_scope,
                allowed_actions: vec![String::from(
                    "Microsoft.Authorization/roleAssignments/write",
                )],
                is_pim_eligible_only: false,
                via_nested_group: false,
            },
        ];
        let hits = audit_mg_rbac_policy_bypass(&assignments, base);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].actor_id, "policy-mutator@contoso.example");
    }
}
