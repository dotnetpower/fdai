//! Cross-Plane ARM High-Risk Classifier, Log-to-DET-148 Bridge, and SP Secret Merger (SRP submodule).
//!
//! Covers:
//! - C1: Promote Cross-Plane (`AP-16`/`xplane_*`/`aoai_*`/`mg_*`) signals and Extended-148 (`DET-*`)
//!   findings into `forensic_timeline`, `category_totals`, and `actor_hit_totals`.
//! - C2/C3/C4: Streaming JSON parsers & helpers for Management Group RBAC (`MgRbacAssignmentRecord`),
//!   Azure OpenAI Diagnostic Logs (`AoaiDiagnosticRecord`), and Containment Watch entries.
//! - C5: Expanded Azure ARM high-risk operation classifier (`elevateAccess`, `policyAssignments`,
//!   VM `runCommand`, Disk `beginGetAccess`, Kudu `listpublishingcredentials`, Functions `_master`,
//!   AKS `listClusterAdminCredential`, Key Vault firewall/secrets, RBAC, Diagnostics blinding, AI).
//! - D: Log-based `ExtendedRuntimeEvent` synthesis from Entra Sign-in, M365/Entra Directory Audit,
//!   and ARM Activity logs so Domain A/B/E/F/I/J `DET-*` detectors execute inside streaming analysis.
//! - Unified SP Secret Tracking merge across Sign-in (`KeyId` usage) and Directory Audit (add/remove/owner).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{AttackPathSeverity, SecurityActivitySignal};
use serde_json::Value;

use super::super::cross_plane_correlator::{
    extract_subscription_from_arm_id, AoaiDiagnosticRecord, ArmActivityRecord,
    MgRbacAssignmentRecord,
};
use super::super::entra_signin_detector::{parse_iso8601_utc_ms, EntraSignInRecord};
use super::super::extended_threats::{
    ExtendedRuntimeEvent, ExtendedThreatEvaluationReport,
};
use super::super::m365_audit_detector::M365AuditRecord;
use super::sp_secret_and_advanced::SpSecretTrackingEntry;
use super::{
    push_forensic_stratified, push_signal_stratified, ForensicEvidenceItem, StreamingEntraReport,
    StreamingM365Report,
};
use fdai_contracts::subscription_security::ActivitySignalKind;

/// Classifies high-risk Azure ARM Activity Log operations (C5).
/// Returns `(category, severity, score_x100)` if the operation is security-relevant.
#[must_use]
pub fn classify_arm_high_risk_operation(op_low: &str) -> Option<(&'static str, &'static str, u32)> {
    if op_low.contains("diagnosticsettings/delete") {
        Some(("observability_blinding", "critical", 950))
    } else if op_low.contains("elevateaccess") {
        Some(("arm_elevate_access", "critical", 970))
    } else if op_low.contains("listclusteradmincredential") {
        Some(("arm_aks_admin_cred", "critical", 960))
    } else if op_low.contains("listpublishingcredentials")
        || op_low.contains("host/default/listkeys")
        || op_low.contains("functions/listkeys")
        || op_low.contains("listsecrets")
    {
        Some(("arm_kudu_or_func_cred", "critical", 940))
    } else if op_low.contains("begingetaccess")
        && (op_low.contains("disks/") || op_low.contains("snapshots/"))
    {
        Some(("arm_disk_sas_exfil", "critical", 940))
    } else if op_low.contains("runcommand")
        || op_low.contains("deploymentscripts/write")
        || op_low.contains("virtualmachines/extensions/write")
    {
        Some(("arm_compute_exec", "critical", 930))
    } else if op_low.contains("roleassignments/write") {
        Some(("arm_rbac_escalation", "critical", 920))
    } else if op_low.contains("policyassignments/write")
        || op_low.contains("policyassignments/delete")
        || op_low.contains("policyexemptions/write")
    {
        Some(("arm_policy_bypass", "high", 890))
    } else if op_low.contains("microsoft.keyvault/vaults/write")
        || op_low.contains("microsoft.keyvault/vaults/accesspolicies")
        || op_low.contains("microsoft.keyvault/vaults/secrets")
    {
        Some(("arm_keyvault_tampering", "high", 890))
    } else if op_low.contains("cognitiveservices/accounts/listkeys")
        || op_low.contains("storageaccounts/listkeys")
    {
        Some(("arm_listkeys_exfil", "high", 870))
    } else if op_low.contains("cognitiveservices/accounts/write")
        || op_low.contains("cognitiveservices/accounts/deployments/write")
    {
        Some(("arm_ai_provisioning", "high", 820))
    } else {
        None
    }
}

/// Attempts to parse an Azure OpenAI / Cognitive Services data-plane Diagnostic Log JSON row (C3).
#[must_use]
pub fn parse_aoai_diagnostic_record_from_value(
    row: &Value,
    default_ts_ms: i64,
) -> Option<AoaiDiagnosticRecord> {
    let cat = row
        .get("category")
        .or_else(|| row.get("Category"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let op = row
        .get("operationName")
        .or_else(|| row.get("OperationName"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let resource_id = row
        .get("resourceId")
        .or_else(|| row.get("_ResourceId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let cat_low = cat.to_ascii_lowercase();
    let res_low = resource_id.to_ascii_lowercase();
    let is_aoai = (cat_low == "requestresponse" || cat_low == "audit" || cat_low.contains("openai"))
        && (res_low.contains("microsoft.cognitiveservices")
            || op.to_ascii_lowercase().contains("completions")
            || op.to_ascii_lowercase().contains("embeddings")
            || row.pointer("/properties/promptTokens").is_some()
            || row.get("promptTokens").is_some());
    if !is_aoai {
        return None;
    }
    let ts = row
        .get("time")
        .or_else(|| row.get("TimeGenerated"))
        .or_else(|| row.get("timestamp"))
        .and_then(Value::as_str)
        .and_then(parse_iso8601_utc_ms)
        .unwrap_or(default_ts_ms);
    let caller_ip = row
        .get("callerIpAddress")
        .or_else(|| row.get("CallerIpAddress"))
        .or_else(|| row.pointer("/properties/callerIpAddress"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let auth_type = row
        .pointer("/identity/type")
        .or_else(|| row.pointer("/properties/authType"))
        .or_else(|| row.get("authType"))
        .or_else(|| row.get("AuthType"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let status_code = row
        .get("resultSignature")
        .or_else(|| row.get("statusCode"))
        .or_else(|| row.pointer("/properties/statusCode"))
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        })
        .unwrap_or_default();
    let prompt_tokens = row
        .pointer("/properties/promptTokens")
        .or_else(|| row.get("promptTokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let completion_tokens = row
        .pointer("/properties/completionTokens")
        .or_else(|| row.get("completionTokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    Some(AoaiDiagnosticRecord {
        timestamp_ms: ts,
        resource_id: resource_id.to_string(),
        category: cat.to_string(),
        operation_name: op.to_string(),
        caller_ip,
        auth_type,
        status_code,
        prompt_tokens,
        completion_tokens,
    })
}

/// Attempts to parse a Management Group RBAC assignment JSON row (C2).
#[must_use]
pub fn parse_mg_rbac_record_from_value(row: &Value) -> Option<MgRbacAssignmentRecord> {
    let scope = row
        .pointer("/properties/scope")
        .or_else(|| row.get("scope"))
        .or_else(|| row.get("Scope"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !scope.to_ascii_lowercase().contains("managementgroups") {
        return None;
    }
    let principal_id = row
        .pointer("/properties/principalId")
        .or_else(|| row.get("principalId"))
        .or_else(|| row.get("PrincipalId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if principal_id.is_empty() {
        return None;
    }
    let principal_type = row
        .pointer("/properties/principalType")
        .or_else(|| row.get("principalType"))
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .trim()
        .to_string();
    let role_name = row
        .pointer("/properties/roleName")
        .or_else(|| row.get("roleName"))
        .or_else(|| row.get("roleDefinitionName"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let via_nested_group = row
        .get("viaNestedGroup")
        .or_else(|| row.pointer("/properties/viaNestedGroup"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let is_pim_eligible_only = row
        .get("isPimEligibleOnly")
        .or_else(|| row.pointer("/properties/isPimEligibleOnly"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let allowed_actions = row
        .get("allowedActions")
        .or_else(|| row.pointer("/properties/allowedActions"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    Some(MgRbacAssignmentRecord {
        principal_id: principal_id.to_string(),
        principal_type,
        role_name,
        scope: scope.to_string(),
        via_nested_group,
        is_pim_eligible_only,
        allowed_actions,
    })
}

#[allow(clippy::too_many_arguments)]
fn push_runtime_event(
    events: &mut Vec<ExtendedRuntimeEvent>,
    plane: &str,
    event_type: &str,
    timestamp_ms: i64,
    actor: String,
    source_ip: String,
    target_resource: String,
    subscription_id: String,
    attributes: BTreeMap<String, String>,
) {
    let idx = events.len();
    events.push(ExtendedRuntimeEvent {
        event_id: format!("stream-{plane}-{idx:05}"),
        plane: plane.to_string(),
        event_type: event_type.to_string(),
        actor,
        source_ip,
        target_resource,
        subscription_id,
        timestamp_ms,
        status: String::from("Succeeded"),
        attributes,
    });
}

/// Synthesizes log-derivable `ExtendedRuntimeEvent` records from Entra Sign-in, M365/Entra
/// Directory Audit, and ARM Activity logs so Domain A/B/E/F/I/J `DET-*` detectors execute (D).
#[must_use]
pub fn synthesize_extended_runtime_events(
    entra_recs: &[EntraSignInRecord],
    m365_recs: &[M365AuditRecord],
    arm_recs: &[ArmActivityRecord],
) -> Vec<ExtendedRuntimeEvent> {
    let mut events = Vec::new();
    const MAX_EVENTS: usize = 2_048;

    // 1. M365 / Entra Directory Audit -> Domain A & Domain B runtime events
    for rec in m365_recs {
        if events.len() >= MAX_EVENTS {
            break;
        }
        let op = rec.operation.trim().to_ascii_lowercase();
        let mods = rec.modified_properties_summary.to_ascii_lowercase();
        let target = if !rec.target_app_id.trim().is_empty() {
            rec.target_app_id.clone()
        } else {
            rec.target_hint.clone()
        };

        // DET-006: CA Named Location CIDR modification
        if op.contains("named location")
            || mods.contains("namedlocation")
            || mods.contains("ipranges")
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("approved_corp_cidr"), String::from("false"));
            attrs.insert(String::from("added_cidr"), rec.modified_properties_summary.clone());
            attrs.insert(String::from("cidr"), rec.modified_properties_summary.clone());
            push_runtime_event(
                &mut events,
                "m365_audit",
                "ca_named_location_update",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                attrs,
            );
        }

        // DET-010: Cross-Tenant Sync / B2B Direct Connect / MultiTenantOrg update
        if op.contains("cross-tenant")
            || op.contains("crosstenant")
            || op.contains("multitenantorg")
            || op.contains("multi-tenant organization")
            || op.contains("b2b direct")
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("approved_partner"), String::from("false"));
            let partner_tid = if !rec.target_hint.trim().is_empty() {
                rec.target_hint.trim().to_string()
            } else {
                rec.modified_properties_summary.trim().to_string()
            };
            attrs.insert(String::from("partner_tenant_id"), partner_tid);
            push_runtime_event(
                &mut events,
                "m365_audit",
                "cross_tenant_sync_update",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                attrs,
            );
        }

        // DET-011: Temporary Access Pass issuance -> MFA method registration
        if op.contains("temporary access pass") || mods.contains("temporaryaccesspass") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("target_user"), rec.target_hint.clone());
            push_runtime_event(
                &mut events,
                "m365_audit",
                "tap_issued",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                rec.target_hint.clone(),
                String::new(),
                attrs,
            );
        }
        if op.contains("register security info")
            || op.contains("user registered security info")
            || (op.contains("update user") && mods.contains("strongauthentication"))
        {
            push_runtime_event(
                &mut events,
                "m365_audit",
                "mfa_method_registered",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                rec.target_hint.clone(),
                String::new(),
                BTreeMap::new(),
            );
        }

        // DET-012 & DET-014: App/SP X.509 cert & secret add/remove
        let is_cert_op = (op.contains("certificate") || mods.contains("keycredentials"))
            && (op.contains("update application")
                || op.contains("update service principal")
                || op.contains("service principal credentials"));
        let is_secret_op = (op.contains("secret") || mods.contains("passwordcredential"))
            && (op.contains("update application")
                || op.contains("update service principal")
                || op.contains("service principal credentials"));
        if is_cert_op {
            push_runtime_event(
                &mut events,
                "m365_audit",
                if rec.is_secret_removal || op.contains("remove") {
                    "app_x509_cert_removed"
                } else {
                    "app_x509_cert_added"
                },
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                BTreeMap::new(),
            );
        } else if is_secret_op && !rec.is_secret_removal && !op.contains("remove") {
            push_runtime_event(
                &mut events,
                "m365_audit",
                "app_secret_added",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                BTreeMap::new(),
            );
        }

        // DET-013: Single-tenant -> Multi-Tenant (AzureADMultipleOrgs)
        if mods.contains("signinaudience") && mods.contains("azureadmultipleorgs") {
            let mut attrs = BTreeMap::new();
            attrs.insert(
                String::from("new_sign_in_audience"),
                String::from("AzureADMultipleOrgs"),
            );
            attrs.insert(String::from("approved_multi_tenant"), String::from("false"));
            push_runtime_event(
                &mut events,
                "m365_audit",
                "app_audience_changed",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                attrs,
            );
        }

        // DET-014: App / SP Owner Added
        if op.contains("add owner to application") || op.contains("add owner to service principal") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("approved_owner"), String::from("false"));
            push_runtime_event(
                &mut events,
                "m365_audit",
                "app_owner_added",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                attrs,
            );
        }

        // DET-015: OIDC Federated Identity Credential added
        if (op.contains("federated identity credential")
            || mods.contains("federatedidentitycredential"))
            && !op.contains("remove")
            && !op.contains("delete")
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(
                String::from("subject"),
                if rec.modified_properties_summary.is_empty() {
                    rec.secret_display_name.clone()
                } else {
                    rec.modified_properties_summary.clone()
                },
            );
            push_runtime_event(
                &mut events,
                "m365_audit",
                "app_fic_added",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                attrs,
            );
        }

        // DET-021: OAuth Redirect URI hijack
        if mods.contains("replyurl") && !op.contains("delete") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("owned_domain"), String::from("false"));
            attrs.insert(
                String::from("added_redirect_uri"),
                rec.modified_properties_summary.clone(),
            );
            attrs.insert(
                String::from("redirect_uri"),
                rec.modified_properties_summary.clone(),
            );
            push_runtime_event(
                &mut events,
                "m365_audit",
                "app_redirect_uri_updated",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target.clone(),
                String::new(),
                attrs,
            );
        }

        // DET-022: TokenLifetimePolicy extension
        if op.contains("tokenlifetimepolicy") || op.contains("token lifetime policy") {
            let mut attrs = BTreeMap::new();
            attrs.insert(
                String::from("access_token_lifetime_secs"),
                String::from("86400"),
            );
            push_runtime_event(
                &mut events,
                "m365_audit",
                "token_lifetime_policy_write",
                rec.timestamp_ms,
                rec.actor.clone(),
                rec.client_ip.clone(),
                target,
                String::new(),
                attrs,
            );
        }
    }

    // 2. Entra Sign-in -> Domain A (DET-001 post-revocation API token call)
    for rec in entra_recs {
        if events.len() >= MAX_EVENTS {
            break;
        }
        if rec.error_code == Some(0) && !rec.user_principal_name.is_empty() {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("cae_capable"), String::from("false"));
            push_runtime_event(
                &mut events,
                "entra_signin",
                "api_call_with_token",
                rec.timestamp_ms,
                rec.user_principal_name.clone(),
                rec.ip_address.clone(),
                rec.resource_display_name.clone(),
                String::new(),
                attrs,
            );
        }
    }

    // 3. ARM Activity -> Domain E/F/I/J runtime events (supplementing direct arm_activities checks)
    for arm in arm_recs {
        if events.len() >= MAX_EVENTS {
            break;
        }
        let op = arm.operation.to_ascii_lowercase();
        let sub = if arm.subscription_id.is_empty() {
            extract_subscription_from_arm_id(&arm.resource_id)
        } else {
            arm.subscription_id.clone()
        };
        if op.contains("elevateaccess") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("active_hours"), String::from("3"));
            push_runtime_event(
                &mut events,
                "arm_activity",
                "root_elevate_access",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        } else if op.contains("policyassignments/write") || op.contains("policyexemptions/write") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("not_scopes_added"), String::from("true"));
            push_runtime_event(
                &mut events,
                "arm_activity",
                "policy_assignment_updated",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        } else if op.contains("cognitiveservices/accounts/regeneratekey") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("operation"), arm.operation.clone());
            push_runtime_event(
                &mut events,
                "arm_activity",
                "ai_key_regenerated",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        } else if op.contains("cognitiveservices/accounts/raipolicies")
            || op.contains("cognitiveservices/accounts/raiblocklists")
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("rai_weakened"), String::from("true"));
            attrs.insert(String::from("prompt_shield_disabled"), String::from("true"));
            push_runtime_event(
                &mut events,
                "arm_activity",
                "ai_rai_policy_write",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        } else if op.contains("cognitiveservices/accounts/deployments/write") {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("operation"), arm.operation.clone());
            attrs.insert(String::from("sku_tier"), String::from("GlobalStandard"));
            push_runtime_event(
                &mut events,
                "arm_activity",
                "ai_model_deployment_quota",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        } else if op.contains("cognitiveservices/deletedaccounts")
            || (op.contains("cognitiveservices/accounts/write") && op.contains("restore"))
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("operation"), arm.operation.clone());
            push_runtime_event(
                &mut events,
                "arm_activity",
                "ai_soft_deleted_restore",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        } else if (op.contains("compute/virtualmachines/write")
            || op.contains("compute/virtualmachinescalesets/write")
            || op.contains("containerservice/managedclusters/agentpools/write")
            || op.contains("machinelearningservices/workspaces/computes/write")
            || op.contains("app/managedenvironments/write"))
            && super::super::is_azure_gpu_sku_or_workload(
                &arm.resource_id,
                &arm.operation,
                &arm.resource_id,
            )
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("vm_sku"), arm.resource_id.clone());
            push_runtime_event(
                &mut events,
                "arm_activity",
                "gpu_compute_created",
                arm.timestamp_ms,
                arm.caller.clone(),
                arm.caller_ip.clone(),
                arm.resource_id.clone(),
                sub,
                attrs,
            );
        }
    }

    events
}

fn classify_cross_plane_signal_category(signal_id: &str) -> (&'static str, &'static str) {
    if signal_id.starts_with("ap16-") {
        ("ap16_cross_plane_killchain", "critical")
    } else if signal_id.starts_with("aoai-apikey-") {
        ("aoai_apikey_dataplane", "critical")
    } else if signal_id.starts_with("aoai-token-spike-") {
        ("aoai_token_spike", "high")
    } else if signal_id.starts_with("mg-policy-bypass-") {
        ("mg_policy_bypass", "critical")
    } else if signal_id.starts_with("xplane-token-survival-") {
        ("xplane_token_survival", "critical")
    } else if signal_id.starts_with("xplane-ai-sprawl-") {
        ("xplane_ai_sprawl", "critical")
    } else if signal_id.starts_with("xplane-post-contain-") {
        ("xplane_post_containment_hit", "critical")
    } else {
        ("xplane_shared_ip_bridge", "high")
    }
}

/// Promotes Cross-Plane (`AP-16`/`xplane_*`/`aoai_*`/`mg_*`) signals and Extended-148 (`DET-*`)
/// findings into `forensic_timeline`, `category_totals`, and `actor_hit_totals` (C1).
pub(super) fn promote_cross_plane_and_extended_forensics(
    corr_signals: &[SecurityActivitySignal],
    ext_report: &ExtendedThreatEvaluationReport,
    cap: usize,
    timeline: &mut Vec<ForensicEvidenceItem>,
    category_totals: &mut BTreeMap<String, u64>,
    actor_hit_totals: &mut BTreeMap<String, (u64, u8)>,
) {
    for sig in corr_signals {
        let (cat, sev) = classify_cross_plane_signal_category(&sig.signal_id);
        *category_totals.entry(cat.to_string()).or_insert(0) += 1;
        let actor_norm = sig.actor_id.trim().to_ascii_lowercase();
        if !actor_norm.is_empty() && actor_norm != "unknown-actor" {
            let entry = actor_hit_totals.entry(actor_norm).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 |= 0b100;
        }
        push_forensic_stratified(
            timeline,
            cap,
            ForensicEvidenceItem {
                timestamp_ms: sig.event_time_ms,
                plane: String::from("cross_plane"),
                category: String::from(cat),
                severity: String::from(sev),
                score_x100: sig.anomaly_score_x100,
                actor: sig.actor_id.clone(),
                ip_address: String::new(),
                country: String::new(),
                user_agent: String::new(),
                app_or_workload: String::from("Cross-Plane Correlator"),
                target_resource: sig.target_node_id.clone(),
                source_file: String::new(),
                source_line: 0,
                detail: sig.detail.clone(),
            },
        );
    }

    for f in &ext_report.findings {
        let cat = format!(
            "extended_{}",
            f.detector_id.to_ascii_lowercase().replace('-', "_")
        );
        let (sev, score) = match f.severity {
            AttackPathSeverity::Critical => ("critical", 960_u32),
            AttackPathSeverity::High => ("high", 860_u32),
            AttackPathSeverity::Medium => ("medium", 740_u32),
            AttackPathSeverity::Low => ("low", 620_u32),
        };
        *category_totals.entry(cat.clone()).or_insert(0) += 1;
        let actor_norm = f.actor.trim().to_ascii_lowercase();
        if !actor_norm.is_empty() && actor_norm != "unknown-actor" {
            let entry = actor_hit_totals.entry(actor_norm).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 |= 0b100;
        }
        push_forensic_stratified(
            timeline,
            cap,
            ForensicEvidenceItem {
                timestamp_ms: f.observed_from_ms,
                plane: String::from("extended_148"),
                category: cat,
                severity: String::from(sev),
                score_x100: score,
                actor: f.actor.clone(),
                ip_address: String::new(),
                country: String::new(),
                user_agent: String::new(),
                app_or_workload: format!("{} ({})", f.detector_id, f.attack_path_id),
                target_resource: f.target_resource.clone(),
                source_file: String::new(),
                source_line: 0,
                detail: format!("[{}] {}", f.detector_id, f.summary_en),
            },
        );
    }
}

/// Merges Service Principal Secret tracking entries from Entra Sign-in (`KeyId` usage) and
/// M365/Entra Directory Audit (secret/cert/FIC add, remove, ephemeral, owner-to-cred).
#[must_use]
pub(super) fn merge_sp_secret_tracking(
    entra_entries: &[SpSecretTrackingEntry],
    audit_entries: &[SpSecretTrackingEntry],
) -> Vec<SpSecretTrackingEntry> {
    let mut merged: BTreeMap<String, SpSecretTrackingEntry> = BTreeMap::new();
    let make_key = |e: &SpSecretTrackingEntry| -> String {
        let sp = e.sp_id.trim().to_ascii_lowercase();
        let kid = e.key_id.trim().to_ascii_lowercase();
        if !kid.is_empty() {
            format!("{sp}|{kid}")
        } else if !e.thumbprint.trim().is_empty() {
            format!("{sp}|{}", e.thumbprint.trim().to_ascii_lowercase())
        } else {
            format!("{sp}|{}", e.credential_kind)
        }
    };

    for e in entra_entries {
        merged.insert(make_key(e), e.clone());
    }
    for a in audit_entries {
        let k = make_key(a);
        let target_key = if merged.contains_key(&k) {
            k
        } else if !a.sp_id.trim().is_empty() {
            let sp_low = a.sp_id.trim().to_ascii_lowercase();
            merged
                .iter()
                .find(|(_, v)| {
                    v.sp_id.eq_ignore_ascii_case(&sp_low)
                        && (a.key_id.is_empty()
                            || v.key_id.is_empty()
                            || v.key_id.eq_ignore_ascii_case(&a.key_id))
                })
                .map(|(mk, _)| mk.clone())
                .unwrap_or(k)
        } else {
            k
        };
        let entry = merged.entry(target_key).or_insert_with(|| a.clone());
        if entry.sp_id.is_empty() {
            entry.sp_id = a.sp_id.clone();
        }
        if (entry.sp_name.is_empty() || entry.sp_name == entry.sp_id) && !a.sp_name.is_empty() {
            entry.sp_name = a.sp_name.clone();
        }
        if entry.key_id.is_empty() && !a.key_id.is_empty() {
            entry.key_id = a.key_id.clone();
        }
        if entry.credential_kind.is_empty() || entry.credential_kind == "unknown" {
            entry.credential_kind = a.credential_kind.clone();
        }
        if entry.added_by.is_empty() && !a.added_by.is_empty() {
            entry.added_by = a.added_by.clone();
        }
        if entry.added_at_ms.is_none() {
            entry.added_at_ms = a.added_at_ms;
        }
        if entry.removed_at_ms.is_none() {
            entry.removed_at_ms = a.removed_at_ms;
        }
        if entry.secret_display_name.is_empty() && !a.secret_display_name.is_empty() {
            entry.secret_display_name = a.secret_display_name.clone();
        }
        entry.ephemeral_detected |= a.ephemeral_detected;
        entry.owner_to_cred_detected |= a.owner_to_cred_detected;
        entry.recompute_risk_tier();
    }

    let mut out: Vec<SpSecretTrackingEntry> = merged
        .into_values()
        .map(|mut e| {
            e.recompute_risk_tier();
            e
        })
        .collect();
    out.sort_by(|a, b| {
        let rank = |tier: &str| match tier {
            "critical" => 0_u8,
            "high" => 1,
            "medium" => 2,
            _ => 3,
        };
        rank(&a.risk_tier)
            .cmp(&rank(&b.risk_tier))
            .then_with(|| {
                (b.invalid_secret_7000215_count
                    + b.expired_secret_7000222_count
                    + b.invalid_cert_count
                    + b.sign_in_success_count)
                    .cmp(
                        &(a.invalid_secret_7000215_count
                            + a.expired_secret_7000222_count
                            + a.invalid_cert_count
                            + a.sign_in_success_count),
                    )
            })
            .then_with(|| a.sp_id.cmp(&b.sp_id))
    });
    out.truncate(256);
    out
}

/// Cross-plane IR gap & defense-evasion correlation (C12/C13):
/// - Containment reverted by AD/Entra Connect sync (Disable -> Enable within 2h)
/// - Compromised account risk dismissed via AuditLogs `DismissUser`
/// - Compromised account missing post-compromise password reset / session revocation
#[allow(clippy::too_many_arguments)]
pub(super) fn correlate_cross_plane_ir_gaps(
    entra: Option<&StreamingEntraReport>,
    m365: Option<&StreamingM365Report>,
    max_signals: usize,
    cap: usize,
    signals: &mut Vec<SecurityActivitySignal>,
    timeline: &mut Vec<ForensicEvidenceItem>,
    category_totals: &mut BTreeMap<String, u64>,
) -> (usize, usize, usize) {
    let mut ir_gap_unremediated_count = 0_usize;
    let mut ir_dismissed_compromised_count = 0_usize;
    let mut ir_sync_reenable_count = 0_usize;
    let Some(m) = m365 else {
        return (0, 0, 0);
    };
    for (target, &(dis_ts, ref dis_actor)) in &m.disabled_accounts {
        if let Some(&(en_ts, ref en_actor, is_sync)) = m.enabled_accounts.get(target) {
            if en_ts >= dis_ts && en_ts.saturating_sub(dis_ts) <= 2 * 3_600 * 1_000 {
                ir_sync_reenable_count += 1;
                let delta_min = (en_ts - dis_ts) / 60_000;
                let detail = format!(
                    "Containment reverted: `{target}` disabled by `{dis_actor}` then re-enabled {delta_min}m later by `{en_actor}` (sync_service={is_sync})"
                );
                push_signal_stratified(
                    signals,
                    max_signals,
                    SecurityActivitySignal {
                        signal_id: format!("xplane-sync-reenable-{target}-{en_ts}"),
                        event_time_ms: en_ts,
                        actor_id: en_actor.clone(),
                        target_node_id: target.clone(),
                        kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                        anomaly_score_x100: 960,
                        detail: detail.clone(),
                    },
                );
                *category_totals
                    .entry(String::from("xplane_containment_reverted_by_sync"))
                    .or_insert(0) += 1;
                push_forensic_stratified(
                    timeline,
                    cap,
                    ForensicEvidenceItem {
                        timestamp_ms: en_ts,
                        plane: String::from("cross_plane"),
                        category: String::from("xplane_containment_reverted_by_sync"),
                        severity: String::from("critical"),
                        score_x100: 960,
                        actor: target.clone(),
                        ip_address: String::new(),
                        country: String::new(),
                        user_agent: String::new(),
                        app_or_workload: en_actor.clone(),
                        target_resource: target.clone(),
                        source_file: String::from("cross_plane_ir"),
                        source_line: 0,
                        detail,
                    },
                );
            }
        }
    }
    if let Some(e) = entra {
        for (comp_actor, &comp_ts) in &e.compromised_actors {
            if let Some(&(dis_ts, ref dis_actor)) = m.dismissed_risk_targets.get(comp_actor) {
                ir_dismissed_compromised_count += 1;
                let detail = format!(
                    "Compromised account `{comp_actor}` had risk dismissed (DismissUser) by `{dis_actor}` (compromise_ts={comp_ts}, dismiss_ts={dis_ts})"
                );
                push_signal_stratified(
                    signals,
                    max_signals,
                    SecurityActivitySignal {
                        signal_id: format!("xplane-compromised-dismissed-{comp_actor}-{dis_ts}"),
                        event_time_ms: dis_ts,
                        actor_id: dis_actor.clone(),
                        target_node_id: comp_actor.clone(),
                        kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                        anomaly_score_x100: 980,
                        detail: detail.clone(),
                    },
                );
                *category_totals
                    .entry(String::from("xplane_compromised_actor_dismissed"))
                    .or_insert(0) += 1;
                push_forensic_stratified(
                    timeline,
                    cap,
                    ForensicEvidenceItem {
                        timestamp_ms: dis_ts,
                        plane: String::from("cross_plane"),
                        category: String::from("xplane_compromised_actor_dismissed"),
                        severity: String::from("critical"),
                        score_x100: 980,
                        actor: comp_actor.clone(),
                        ip_address: String::new(),
                        country: String::new(),
                        user_agent: String::new(),
                        app_or_workload: dis_actor.clone(),
                        target_resource: comp_actor.clone(),
                        source_file: String::from("cross_plane_ir"),
                        source_line: 0,
                        detail,
                    },
                );
            }
            if m.total_rows_seen > 0 {
                let remediated_after = m
                    .remediated_password_or_session
                    .get(comp_actor)
                    .is_some_and(|&rem_ts| rem_ts >= comp_ts);
                if !remediated_after {
                    ir_gap_unremediated_count += 1;
                    let detail = format!(
                        "IR gap: confirmed compromised account `{comp_actor}` has no password reset or session token revocation recorded after last compromise ({comp_ts})"
                    );
                    push_signal_stratified(
                        signals,
                        max_signals,
                        SecurityActivitySignal {
                            signal_id: format!("xplane-unremediated-{comp_actor}-{comp_ts}"),
                            event_time_ms: comp_ts,
                            actor_id: comp_actor.clone(),
                            target_node_id: comp_actor.clone(),
                            kind: ActivitySignalKind::RbacEscalation,
                            anomaly_score_x100: 910,
                            detail: detail.clone(),
                        },
                    );
                    *category_totals
                        .entry(String::from("xplane_unremediated_compromise"))
                        .or_insert(0) += 1;
                    push_forensic_stratified(
                        timeline,
                        cap,
                        ForensicEvidenceItem {
                            timestamp_ms: comp_ts,
                            plane: String::from("cross_plane"),
                            category: String::from("xplane_unremediated_compromise"),
                            severity: String::from("high"),
                            score_x100: 910,
                            actor: comp_actor.clone(),
                            ip_address: String::new(),
                            country: String::new(),
                            user_agent: String::new(),
                            app_or_workload: String::from("IR Remediation Audit"),
                            target_resource: comp_actor.clone(),
                            source_file: String::from("cross_plane_ir"),
                            source_line: 0,
                            detail,
                        },
                    );
                }
            }
        }
    }
    (
        ir_gap_unremediated_count,
        ir_dismissed_compromised_count,
        ir_sync_reenable_count,
    )
}

/// Builds prioritized cross-plane remediation checklist items from Entra, M365, IR, and ARM telemetry.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_cross_plane_remediation_checklist(
    entra: Option<&StreamingEntraReport>,
    m365: Option<&StreamingM365Report>,
    ir_dismissed_compromised_count: usize,
    ir_sync_reenable_count: usize,
    ir_gap_unremediated_count: usize,
    ap16_killchain_detected: bool,
    sprawl_actors: usize,
    ai_listkeys_calls: usize,
) -> Vec<String> {
    let mut checklist: Vec<String> = Vec::new();
    if let Some(e) = entra {
        if e.summary.cross_tenant_ropc_bypasses > 0 {
            checklist.push(String::from(
                "Audit cross-tenant inbound/outbound Conditional Access policies and block single-factor ROPC across partner tenants.",
            ));
        }
        if e.summary.sp_key_reuse_compromises > 0 || e.summary.sp_cross_sweep_events > 0 {
            checklist.push(String::from(
                "Immediately rotate Service Principal secrets showing baseline+external KeyId reuse or cross-SP sweeps and enforce Workload Identity CA IP restrictions.",
            ));
        }
        if e.summary.lockout_dos_waves > 0 {
            checklist.push(String::from(
                "Tune Entra Smart Lockout thresholds and mitigate distributed password-spray DoS lockouts.",
            ));
        }
        if e.summary.blocked_location_bypasses > 0 {
            checklist.push(String::from(
                "Investigate successful sign-ins originating from Conditional Access Named Location blocked IPs and close CA policy exclusions.",
            ));
        }
        if e.summary.high_risk_compromises > 0
            || e.summary.spray_ips_compromised > 0
            || e.summary.post_denial_breakout_users > 0
        {
            checklist.push(String::from(
                "Revoke Entra refresh tokens and require MFA re-registration for compromised accounts.",
            ));
        }
        if e.summary.ropc_bypass_events > 0 || e.summary.mfa_less_ai_app_events > 0 {
            checklist.push(String::from(
                "Block legacy ROPC authentication and enforce phishing-resistant MFA on AI application surfaces.",
            ));
        }
        if e.summary.user_bruteforce_actors > 0 || e.summary.spray_ips_detected > 0 {
            checklist.push(String::from(
                "Enable Entra Smart Lockout, block password-spray source IPs via Conditional Access Named Locations, and audit affected accounts.",
            ));
        }
        if e.summary.impossible_travel_users > 0 {
            checklist.push(String::from(
                "Verify impossible-travel sign-in sessions against corporate VPN/proxy egress and revoke anomalous token sessions.",
            ));
        }
    }
    if let Some(m) = m365 {
        if m.summary.entra_persistence_events > 0 || m.summary.ephemeral_app_secret_chains > 0 {
            checklist.push(String::from(
                "Audit and revoke newly added Entra Application / Service Principal secrets and certificates.",
            ));
        }
        if m.category_totals.contains_key("entra_ca_policy_tampering")
            || m.category_totals.contains_key("entra_federation_backdoor")
        {
            checklist.push(String::from(
                "Review and revert unauthorized Conditional Access policy or domain federation trust modifications immediately.",
            ));
        }
        if m.category_totals.contains_key("entra_mfa_method_tampering")
            || m.category_totals.contains_key("entra_app_owner_hijack")
        {
            checklist.push(String::from(
                "Audit MFA security-info deletions and unexpected Application/Service Principal owner assignments.",
            ));
        }
        if m.summary.inbox_or_forwarding_rule_events > 0 {
            checklist.push(String::from(
                "Inspect and remove suspicious Exchange InboxRule / TransportRule auto-forwarding or message-hiding rules.",
            ));
        }
        if m.summary.mass_mail_harvest_users > 0 || m.summary.mass_file_download_users > 0 {
            checklist.push(String::from(
                "Scope data exposure for mass MailItemsAccessed / SharePoint FileDownloaded actors and initiate DLP/IR escalation.",
            ));
        }
    }
    if ir_dismissed_compromised_count > 0 {
        checklist.push(String::from(
            "Restore ConfirmedCompromised state for compromised accounts whose risk was prematurely dismissed (DismissUser) and audit the dismissing automation app.",
        ));
    }
    if ir_sync_reenable_count > 0 {
        checklist.push(String::from(
            "Disable compromised hybrid accounts in on-premises AD (not only cloud) so Entra Connect synchronization does not re-enable them.",
        ));
    }
    if ir_gap_unremediated_count > 0 {
        checklist.push(String::from(
            "Complete password reset and refresh-token revocation for all compromised accounts lacking post-compromise remediation audit records.",
        ));
    }
    if ap16_killchain_detected || sprawl_actors > 0 || ai_listkeys_calls > 0 {
        checklist.push(String::from(
            "Rotate Cognitive Services / Storage keys accessed via listKeys and audit cross-subscription AI deployments (AP-16).",
        ));
    }
    checklist
}
