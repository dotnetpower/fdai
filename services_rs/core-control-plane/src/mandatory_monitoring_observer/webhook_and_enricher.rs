// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure Monitor Common Alert Schema Webhook Parser, Context Enricher & Notification Router (P0-4).
//!
//! Converts incoming Azure Monitor Common Alert Schema (`azureMonitorCommonAlertSchema`) payloads
//! for contextual and immediate Activity Log alerts into enriched `MandatoryArmEvent` records,
//! enriches pre-event state (such as `al-05` prior `Stopped` state from cached ARG snapshots),
//! runs the deterministic 35-control evaluator, and returns the Teams/SMS vs Suppressed decision.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;
use fdai_domain_core::subscription_security_shield::entra_signin_detector::parse_iso8601_utc_ms;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    diagnostic_logs_enabled, evaluate_mandatory_monitoring, failed_recon_control_id,
    internet_open_nsg_source, is_vm_extension_write, request_scalars_from_body, MandatoryArmEvent,
    MandatoryControlFinding,
    MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
    MandatoryNotificationChannel, MandatoryPriority, MANDATORY_EXTENDED_CONTROL_IDS,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::Value;

use super::arg_and_kudu::ArgSecuritySnapshot;
use super::extension_installs::{installer_columns, put_installer, APP_ID_COLUMN, RESOURCE_COLUMN};

/// Dispatch verdict returned by `/api/v1/mandatory-monitoring/webhook/azure-alert`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookAlertDispatchResult {
    pub schema_valid: bool,
    pub alert_rule: String,
    pub dispatch_action: String, // "dispatch_teams_sms" | "dispatch_teams_only" | "suppressed"
    pub enriched_stopped_state: bool,
    pub violated_control_ids: Vec<String>,
    pub findings: Vec<MandatoryControlFinding>,
    pub reason: String,
}

fn str_at<'a>(val: &'a Value, ptr: &str) -> &'a str {
    val.pointer(ptr).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

fn first_non_empty<'a>(candidates: &[&'a str]) -> String {
    candidates
        .iter()
        .copied()
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

fn extract_subscription_from_id(res_id: &str) -> String {
    let lower = res_id.to_ascii_lowercase();
    let Some(idx) = lower.find("/subscriptions/") else {
        return String::new();
    };
    res_id[idx + "/subscriptions/".len()..]
        .split('/')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Parses an Azure Monitor Common Alert Schema JSON body into a `MandatoryArmEvent`.
/// Returns `None` when the payload does not carry an Activity Log operation.
#[must_use]
pub fn parse_azure_common_alert_schema(payload: &Value, fallback_now_ms: i64) -> Option<MandatoryArmEvent> {
    let ctx = payload.pointer("/data/alertContext")?;
    let essentials = payload.pointer("/data/essentials").unwrap_or(&Value::Null);

    let operation = first_non_empty(&[
        str_at(ctx, "/operationName"),
        str_at(ctx, "/operationName/value"),
        str_at(ctx, "/properties/operationName"),
    ]);
    // Do NOT fall back to `essentials/alertRule`: Scheduled Query Rules and Metric Alerts have no
    // ARM `operationName` and are routed separately so they never pollute `rolling_arm_events` (P3-10).
    if operation.is_empty() || !operation.contains('/') {
        return None;
    }

    let resource_id = first_non_empty(&[
        str_at(ctx, "/resourceId"),
        str_at(essentials, "/alertTargetIDs/0"),
        str_at(ctx, "/properties/resource"),
    ]);

    let subscription_id = first_non_empty(&[
        str_at(ctx, "/subscriptionId"),
        str_at(essentials, "/subscriptionId"),
        &extract_subscription_from_id(&resource_id),
    ]);

    let caller = first_non_empty(&[
        str_at(ctx, "/caller"),
        str_at(ctx, "/authorization/evidence/principalId"),
        str_at(ctx, "/claims/http:~1~1schemas.xmlsoap.org~1ws~12005~105~1identity~1claims~1upn"),
        str_at(ctx, "/claims/appid"),
    ]);

    let caller_object_id = first_non_empty(&[
        str_at(ctx, "/claims/http:~1~1schemas.microsoft.com~1identity~1claims~1objectidentifier"),
        str_at(ctx, "/authorization/evidence/principalId"),
    ]);

    let caller_ip = first_non_empty(&[
        str_at(ctx, "/callerIpAddress"),
        str_at(ctx, "/httpRequest/clientIpAddress"),
        str_at(ctx, "/claims/ipaddr"),
    ]);

    let status = first_non_empty(&[
        str_at(ctx, "/status"),
        str_at(ctx, "/status/value"),
        "Succeeded",
    ]);

    let timestamp_ms = [
        str_at(ctx, "/eventTimestamp"),
        str_at(essentials, "/firedDateTime"),
    ]
    .iter()
    .filter(|s| !s.is_empty())
    .find_map(|s| parse_iso8601_utc_ms(s))
    .unwrap_or(fallback_now_ms);

    // Optional requestbody JSON string embedded inside Activity Log `properties.requestbody`
    let req_body_val: Value = ctx
        .pointer("/properties/requestbody")
        .or_else(|| ctx.pointer("/properties/requestBody"))
        .and_then(Value::as_str)
        .and_then(|s| fdai_http_runtime::serde_json::from_str::<Value>(s).ok())
        .or_else(|| ctx.pointer("/properties/requestbody").cloned())
        .unwrap_or(Value::Null);

    let props = ctx.pointer("/properties").unwrap_or(&Value::Null);

    let location = first_non_empty(&[
        str_at(&req_body_val, "/location"),
        str_at(props, "/location"),
        str_at(ctx, "/location"),
    ]);

    let role_definition = first_non_empty(&[
        str_at(&req_body_val, "/properties/roleDefinitionId"),
        str_at(props, "/roleDefinitionId"),
        str_at(props, "/roleDefinition"),
    ]);

    let target_principal_id = first_non_empty(&[
        str_at(&req_body_val, "/properties/principalId"),
        str_at(props, "/principalId"),
        str_at(props, "/targetPrincipalId"),
    ]);

    let pricing_tier = first_non_empty(&[
        str_at(&req_body_val, "/properties/pricingTier"),
        str_at(props, "/pricingTier"),
    ]);

    let allow_basic_auth = req_body_val
        .pointer("/properties/allow")
        .or_else(|| props.pointer("/allow"))
        .and_then(Value::as_bool);

    let deployment_model = first_non_empty(&[
        str_at(&req_body_val, "/properties/model/name"),
        str_at(props, "/deploymentModel"),
    ]);

    let deployment_capacity = req_body_val
        .pointer("/sku/capacity")
        .or_else(|| req_body_val.pointer("/properties/scaleSettings/capacity"))
        .or_else(|| props.pointer("/deploymentCapacity"))
        .and_then(Value::as_u64);

    let deployment_sku = first_non_empty(&[
        str_at(&req_body_val, "/sku/name"),
        str_at(props, "/deploymentSku"),
    ]);

    let mut nsg_source_prefix = first_non_empty(&[
        str_at(&req_body_val, "/properties/sourceAddressPrefix"),
        str_at(props, "/sourceAddressPrefix"),
    ]);
    let nsg_source_prefixes = req_body_val
        .pointer("/properties/sourceAddressPrefixes")
        .or_else(|| props.pointer("/sourceAddressPrefixes"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut nsg_access = first_non_empty(&[
        str_at(&req_body_val, "/properties/access"),
        str_at(props, "/access"),
    ]);
    let mut nsg_direction = first_non_empty(&[
        str_at(&req_body_val, "/properties/direction"),
        str_at(props, "/direction"),
    ]);
    // A whole-group write carries its rules in one list instead of one rule at the top level.
    if let Some(source) = req_body_val
        .pointer("/properties/securityRules")
        .and_then(internet_open_nsg_source)
    {
        nsg_source_prefix = source;
        nsg_access = String::from("Allow");
        nsg_direction = String::from("Inbound");
    }

    let sql_fw_start_ip = first_non_empty(&[
        str_at(&req_body_val, "/properties/startIpAddress"),
        str_at(&req_body_val, "/properties/startIP"),
        str_at(props, "/startIpAddress"),
    ]);
    let sql_fw_end_ip = first_non_empty(&[
        str_at(&req_body_val, "/properties/endIpAddress"),
        str_at(&req_body_val, "/properties/endIP"),
        str_at(props, "/endIpAddress"),
    ]);

    let public_network_access = first_non_empty(&[
        str_at(&req_body_val, "/properties/publicNetworkAccess"),
        str_at(props, "/publicNetworkAccess"),
    ]);
    let network_acl_default_action = first_non_empty(&[
        str_at(&req_body_val, "/properties/networkAcls/defaultAction"),
        str_at(props, "/networkAclsDefaultAction"),
    ]);
    let allow_shared_key_access = req_body_val
        .pointer("/properties/allowSharedKeyAccess")
        .or_else(|| props.pointer("/allowSharedKeyAccess"))
        .and_then(Value::as_bool);
    let mut is_enabled_after = req_body_val
        .pointer("/properties/enabled")
        .or_else(|| props.pointer("/enabled"))
        .and_then(Value::as_bool);

    // BUG-07: `diagnosticSettings/write` carries per-category `properties.logs[].enabled` rather
    // than a top-level `properties.enabled` flag. Derive effective enabled status so benign CI/CD
    // reconciles keep `is_enabled_after = Some(true)` while disabling all log categories triggers AL-14.
    if is_enabled_after.is_none()
        && operation
            .to_ascii_lowercase()
            .contains("microsoft.insights/diagnosticsettings/write")
    {
        is_enabled_after = req_body_val
            .pointer("/properties/logs")
            .and_then(diagnostic_logs_enabled);
    }

    let sub_status = str_at(ctx, "/subStatus").to_ascii_lowercase();
    let is_new_resource = sub_status == "created"
        || props
            .pointer("/isNewResource")
            .and_then(Value::as_bool)
            .unwrap_or(false);

    let site_state_before = str_at(props, "/siteStateBefore").to_string();

    let mut request_scalars = request_scalars_from_body(&operation, &req_body_val);
    if is_vm_extension_write(&operation) {
        let installer: BTreeMap<_, _> = installer_columns(ctx.get("claims").unwrap_or(&Value::Null)).into_iter().collect();
        let of = |column| installer.get(column).map_or("", String::as_str);
        put_installer(&mut request_scalars, of(APP_ID_COLUMN), of(RESOURCE_COLUMN));
    }

    Some(MandatoryArmEvent {
        correlation_id: super::collectors::deletion_id(&operation, str_at(ctx, "/correlationId")),
        timestamp_ms,
        subscription_id,
        caller,
        caller_object_id,
        caller_ip,
        operation,
        resource_id,
        status,
        location,
        role_definition,
        target_principal_id,
        site_state_before,
        is_new_resource,
        pricing_tier,
        allow_basic_auth,
        deployment_model,
        deployment_capacity,
        deployment_sku,
        nsg_source_prefix,
        nsg_source_prefixes,
        nsg_access,
        nsg_direction,
        sql_fw_start_ip,
        sql_fw_end_ip,
        public_network_access,
        network_acl_default_action,
        allow_shared_key_access,
        is_enabled_after,
        request_scalars,
    })
}

/// Evaluates an Azure Monitor Common Alert Schema webhook payload against the mandatory monitoring policy,
/// enriching missing attributes (such as `al-05` prior Stopped state) from cached ARG snapshots.
#[must_use]
pub fn evaluate_azure_alert_webhook(
    payload: &Value,
    policy: &MandatoryMonitoringPolicy,
    cached_arg_by_sub: &BTreeMap<String, ArgSecuritySnapshot>,
    now_ms: i64,
) -> WebhookAlertDispatchResult {
    evaluate_azure_alert_webhook_with_history(payload, policy, cached_arg_by_sub, &[], now_ms).0
}

fn map_alert_rule_to_mandatory_control_id(alert_rule: &str) -> Option<&'static str> {
    let lower = alert_rule.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    const PATTERNS: [(&str, &str); 38] = [
        ("pq-01", "fdai.mon.pq-01"),
        ("pq-02", "fdai.mon.pq-02"),
        ("pq-03", "fdai.mon.pq-03"),
        ("ex-01", "fdai.mon.ex-01"),
        ("ex-02", "fdai.mon.ex-02"),
        ("ex-03", "fdai.mon.ex-03"),
        ("ex-04", "fdai.mon.ex-04"),
        ("ex-06", "fdai.mon.ex-06"),
        ("ex-07", "fdai.mon.ex-07"),
        ("ex-08", "fdai.mon.ex-08"),
        ("ex-09", "fdai.mon.ex-09"),
        ("ex-10", "fdai.mon.ex-10"),
        ("ex-11", "fdai.mon.ex-11"),
        ("al-01", "fdai.mon.al-01"),
        ("al-02", "fdai.mon.al-02"),
        ("al-03", "fdai.mon.al-03"),
        ("al-04", "fdai.mon.al-04"),
        ("al-05", "fdai.mon.al-05"),
        ("al-06", "fdai.mon.al-06"),
        ("al-07", "fdai.mon.al-07"),
        ("al-08", "fdai.mon.al-08"),
        ("al-09", "fdai.mon.al-09"),
        ("al-10", "fdai.mon.al-10"),
        ("al-11", "fdai.mon.al-11"),
        ("al-12", "fdai.mon.al-12"),
        ("al-13", "fdai.mon.al-13"),
        ("al-14", "fdai.mon.al-14"),
        ("al-15", "fdai.mon.al-15"),
        ("al-16", "fdai.mon.al-16"),
        ("al-17", "fdai.mon.al-17"),
        ("al-18", "fdai.mon.al-18"),
        ("al-19", "fdai.mon.al-19"),
        ("al-20", "fdai.mon.al-20"),
        ("al-21", "fdai.mon.al-21"),
        ("al-recon", "fdai.mon.al-14"),
        ("aoai-gen-surge", "fdai.mon.ex-06"),
        ("aoai-surge", "fdai.mon.ex-06"),
        ("elevate-access", "fdai.mon.al-12"),
    ];
    for (needle, cid) in PATTERNS {
        if lower.contains(needle) {
            return Some(cid);
        }
    }
    if let Some(cid) = MANDATORY_EXTENDED_CONTROL_IDS
        .into_iter()
        .find(|cid| cid.strip_prefix("fdai.mon.").is_some_and(|id| lower.contains(id)))
    {
        return Some(cid);
    }
    if lower.contains("cost-guard")
        || lower.contains("asp-cpu-surge")
        || lower.contains("la-ingestion-surge")
        || lower.contains("monthly-budget")
    {
        return Some("fdai.mon.ex-06");
    }
    None
}

/// Reads one split column of a Scheduled Query alert. The rules write `-` when a column does not apply.
fn alert_dimension<'a>(payload: &'a Value, name: &str) -> &'a str {
    payload
        .pointer("/data/alertContext/condition/allOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("dimensions").and_then(Value::as_array))
        .flatten()
        .find(|d| str_at(d, "/name").eq_ignore_ascii_case(name))
        .map(|d| str_at(d, "/value").trim())
        .filter(|v| *v != "-")
        .unwrap_or("")
}

/// An alert of a rule that belongs to no mandatory control.
const UNMAPPED_ALERT_CONTROL: &str = "fdai.mon.unmapped_azure_alert";

/// The alert that a `Resolved` metric alert ends. A resolved query alert ends nothing: it says only that
/// no new row came, not that somebody dealt with what the row reported.
pub(super) fn finding_ended_by(payload: &Value, now_ms: i64) -> Option<MandatoryControlFinding> {
    let essentials = payload.pointer("/data/essentials")?;
    if !str_at(essentials, "/monitorCondition").eq_ignore_ascii_case("Resolved")
        || !str_at(essentials, "/signalType").eq_ignore_ascii_case("Metric")
    {
        return None;
    }
    let mut fired = payload.clone();
    *fired.pointer_mut("/data/essentials/monitorCondition")? = Value::from("Fired");
    let rule = str_at(essentials, "/alertRule").to_string();
    evaluate_non_activity_log_alert(&fired, true, rule, now_ms)?
        .findings
        .into_iter()
        .find(|finding| finding.control_id == UNMAPPED_ALERT_CONTROL)
}

/// Evaluates pre-filtered Scheduled Query (`Log Alerts V2`) or Metric (`Platform`) webhooks so
/// they forward into `operational_alert_dispatcher` instead of being silently suppressed (P3-10).
fn evaluate_non_activity_log_alert(
    payload: &Value,
    schema_valid: bool,
    alert_rule: String,
    now_ms: i64,
) -> Option<WebhookAlertDispatchResult> {
    let essentials = payload.pointer("/data/essentials")?;
    let svc = str_at(essentials, "/monitoringService").to_ascii_lowercase();
    let is_security_or_defender = svc.contains("security") || svc.contains("defender");
    let is_cost_or_budget = svc.contains("cost") || svc.contains("budget");
    let is_query_or_metric = svc.contains("log alerts")
        || svc.contains("log analytics")
        || svc.contains("platform")
        || svc.contains("metric")
        || is_security_or_defender
        || is_cost_or_budget;
    let detail = alert_dimension(payload, "FdaiDetail");
    // One rule watches failed attempts for several controls; its detail names the operation.
    let control_id = Some(detail)
        .filter(|_| alert_rule.to_ascii_lowercase().contains("al-recon"))
        .and_then(failed_recon_control_id)
        .or_else(|| map_alert_rule_to_mandatory_control_id(&alert_rule));
    if !is_query_or_metric && control_id.is_none() {
        return None;
    }

    let condition = str_at(essentials, "/monitorCondition");
    if condition.eq_ignore_ascii_case("Resolved") {
        return Some(WebhookAlertDispatchResult {
            schema_valid,
            alert_rule,
            dispatch_action: String::from("suppressed"),
            enriched_stopped_state: false,
            violated_control_ids: Vec::new(),
            findings: Vec::new(),
            reason: String::from("azure_monitor_alert_resolved"),
        });
    }

    // Never fall back to `fdai.mon.ex-05`, which is reserved for synthetic High Activity Log
    // routing summaries and skipped by `emit_findings_to_operational_dispatcher` (P4-09).
    let cid = control_id.unwrap_or_else(|| {
        if is_security_or_defender {
            "fdai.mon.ex-11"
        } else if is_cost_or_budget {
            "fdai.mon.ex-06"
        } else {
            UNMAPPED_ALERT_CONTROL
        }
    });
    // Azure sends every Activity Log alert as `Sev4`. A Defender alert carries its own severity.
    let defender_severity = ["/severity", "/properties/severity", "/properties/Severity"]
        .iter()
        .map(|field| str_at(payload, &format!("/data/alertContext{field}")))
        .find(|severity| is_security_or_defender && !severity.is_empty());
    let sev_raw =
        defender_severity.unwrap_or_else(|| str_at(essentials, "/severity")).to_ascii_lowercase();
    let is_high = matches!(sev_raw.as_str(), "sev0" | "sev1" | "high" | "critical");
    let priority = if is_high {
        MandatoryPriority::High
    } else {
        MandatoryPriority::Medium
    };
    let channel = if is_high {
        MandatoryNotificationChannel::TeamsSms
    } else {
        MandatoryNotificationChannel::TeamsOnly
    };
    let alert_target = first_non_empty(&[
        str_at(essentials, "/alertTargetIDs/0"),
        str_at(essentials, "/configurationItems/0"),
        &alert_rule,
    ]);
    // The alert target of a query rule is its workspace, so the split columns name who and what.
    let target_resource = first_non_empty(&[alert_dimension(payload, "FdaiTarget"), &alert_target]);
    let subscription_id = first_non_empty(&[
        &extract_subscription_from_id(&target_resource),
        &extract_subscription_from_id(&alert_target),
    ]);
    let actor = first_non_empty(&[
        alert_dimension(payload, "FdaiActor"),
        // Only its rule tells apart two alerts of other rules on one resource.
        &if cid == UNMAPPED_ALERT_CONTROL {
            format!("azure-monitor:{alert_rule}")
        } else {
            format!("azure-monitor:{}", str_at(essentials, "/monitoringService"))
        },
    ]);
    let fired_ts = parse_iso8601_utc_ms(str_at(essentials, "/firedDateTime")).unwrap_or(now_ms);
    let desc = str_at(essentials, "/description");
    let summary_en = if desc.is_empty() {
        format!("Azure Monitor alert fired: {alert_rule}")
    } else {
        format!("{alert_rule}: {desc}")
    };
    let finding = MandatoryControlFinding {
        control_id: cid.to_string(),
        priority,
        severity: if is_high {
            AttackPathSeverity::Critical
        } else {
            AttackPathSeverity::High
        },
        channel,
        direct_azure_alert_sms: is_high,
        status: MandatoryEvaluationStatus::Violated,
        actor,
        source_ip: String::new(),
        target_resource,
        subscription_id,
        event_time_ms: fired_ts,
        title_en: summary_en.clone(),
        title_ko: format!("Azure Monitor 알람 발생({cid}): {alert_rule}"),
        evidence: [
            format!("alert_rule={alert_rule}"),
            format!("monitoring_service={}", str_at(essentials, "/monitoringService")),
            format!("severity={}", str_at(essentials, "/severity")),
        ]
        .into_iter()
        .chain((!detail.is_empty()).then(|| format!("detail={detail}")))
        .collect(),
        governance_proposal_hint: if cid == "fdai.mon.ex-06" {
            Some(String::from("cost.governed_runbook_disable_proposal"))
        } else {
            None
        },
    };
    Some(WebhookAlertDispatchResult {
        schema_valid,
        alert_rule,
        dispatch_action: if is_high {
            String::from("dispatch_teams_sms")
        } else {
            String::from("dispatch_teams_only")
        },
        enriched_stopped_state: false,
        violated_control_ids: vec![cid.to_string()],
        findings: vec![finding],
        reason: String::from("azure_monitor_query_or_metric_alert_forwarded"),
    })
}

/// Evaluates an incoming webhook payload WITH rolling prior ARM event history (BUG-02) so
/// 10-minute repetition (`al-03`/`al-04`/`al-19`/`al-recon`) and 60-minute 1-hop/2-hop
/// RBAC->`listKeys` correlation (`ex-03`) work across real-time Azure Monitor webhooks without
/// re-dispatching stale historical events.
#[must_use]
pub fn evaluate_azure_alert_webhook_with_history(
    payload: &Value,
    policy: &MandatoryMonitoringPolicy,
    cached_arg_by_sub: &BTreeMap<String, ArgSecuritySnapshot>,
    prior_arm_events: &[MandatoryArmEvent],
    now_ms: i64,
) -> (WebhookAlertDispatchResult, Option<MandatoryArmEvent>) {
    let schema_id = payload
        .get("schemaId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let alert_rule = str_at(payload, "/data/essentials/alertRule").to_string();
    let schema_valid = schema_id.eq_ignore_ascii_case("azureMonitorCommonAlertSchema");

    // Short-circuit `Resolved` alerts before Activity Log or non-Activity-Log parsing so resolved
    // notifications never trigger spurious re-alerts or pollute `rolling_arm_events` (P5-06).
    let condition = str_at(payload, "/data/essentials/monitorCondition");
    if condition.eq_ignore_ascii_case("Resolved") {
        return (
            WebhookAlertDispatchResult {
                schema_valid,
                alert_rule,
                dispatch_action: String::from("suppressed"),
                enriched_stopped_state: false,
                violated_control_ids: Vec::new(),
                findings: Vec::new(),
                reason: String::from("azure_monitor_alert_resolved"),
            },
            None,
        );
    }

    let Some(mut arm_ev) = parse_azure_common_alert_schema(payload, now_ms) else {
        if let Some(forwarded) =
            evaluate_non_activity_log_alert(payload, schema_valid, alert_rule.clone(), now_ms)
        {
            return (forwarded, None);
        }
        return (
            WebhookAlertDispatchResult {
                schema_valid,
                alert_rule,
                dispatch_action: String::from("suppressed"),
                enriched_stopped_state: false,
                violated_control_ids: Vec::new(),
                findings: Vec::new(),
                reason: String::from("no_activity_log_operation_in_alert_context"),
            },
            None,
        );
    };

    // Enrich `site_state_before` for `al-05` from cached ARG snapshot when omitted in ARM Activity Log.
    let mut enriched_stopped_state = false;
    if arm_ev.site_state_before.trim().is_empty() {
        let sub_key = arm_ev.subscription_id.trim().to_ascii_lowercase();
        let res_lc = arm_ev
            .resource_id
            .trim()
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if let Some(snap) = cached_arg_by_sub.get(&sub_key) {
            if snap
                .stopped_app_ids
                .iter()
                .any(|s| s.trim().trim_end_matches('/').eq_ignore_ascii_case(&res_lc))
            {
                arm_ev.site_state_before = String::from("Stopped");
                enriched_stopped_state = true;
            }
        }
    }

    let current_ts = arm_ev.timestamp_ms;
    let current_actor_lc = arm_ev.caller.trim().to_ascii_lowercase();
    let current_res_lc = arm_ev
        .resource_id
        .trim()
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let mut all_events = Vec::with_capacity(prior_arm_events.len() + 1);
    all_events.extend_from_slice(prior_arm_events);
    all_events.push(arm_ev.clone());

    let input = MandatoryMonitoringInput {
        now_ms: now_ms.max(current_ts),
        arm_events: all_events,
        ..MandatoryMonitoringInput::default()
    };
    let report = evaluate_mandatory_monitoring(&input, policy);

    // Filter to findings triggered by the incoming event (matching timestamp + actor/resource),
    // preventing historical seed events in the rolling ring from being re-dispatched.
    let mut violated: Vec<MandatoryControlFinding> = report
        .findings
        .into_iter()
        .filter(|f| {
            f.status == MandatoryEvaluationStatus::Violated
                && f.control_id != "fdai.mon.ex-05"
                && f.event_time_ms == current_ts
                && f.actor.trim().to_ascii_lowercase() == current_actor_lc
                && (current_res_lc.is_empty()
                    || f.target_resource
                        .trim()
                        .trim_end_matches('/')
                        .to_ascii_lowercase()
                        == current_res_lc)
        })
        .collect();

    if violated.is_empty() {
        return (
            WebhookAlertDispatchResult {
                schema_valid,
                alert_rule,
                dispatch_action: String::from("suppressed"),
                enriched_stopped_state,
                violated_control_ids: Vec::new(),
                findings: Vec::new(),
                reason: String::from("allowlisted_or_non_violating_context"),
            },
            Some(arm_ev),
        );
    }

    // Re-attach ex-05 summary marker if any High-priority Activity Log control fired on this event.
    let has_high_al = violated.iter().any(|f| {
        f.control_id.starts_with("fdai.mon.al-")
            && f.channel == MandatoryNotificationChannel::TeamsSms
    });
    let needs_sms = has_high_al
        || violated
            .iter()
            .any(|f| f.channel == MandatoryNotificationChannel::TeamsSms);
    let mut id_set: BTreeSet<String> = violated.iter().map(|f| f.control_id.clone()).collect();
    if has_high_al {
        id_set.insert(String::from("fdai.mon.ex-05"));
    }
    let ids: Vec<String> = id_set.into_iter().collect();

    // Ensure deterministic order
    violated.sort_by(|a, b| a.control_id.cmp(&b.control_id));

    (
        WebhookAlertDispatchResult {
            schema_valid,
            alert_rule,
            dispatch_action: if needs_sms {
                String::from("dispatch_teams_sms")
            } else {
                String::from("dispatch_teams_only")
            },
            enriched_stopped_state,
            violated_control_ids: ids,
            findings: violated,
            reason: String::from("mandatory_control_violated"),
        },
        Some(arm_ev),
    )
}
