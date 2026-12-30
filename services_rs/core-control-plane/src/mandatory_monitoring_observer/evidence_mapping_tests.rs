// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Request-body evidence reaches the engine the same way from every source: workspace rows, direct
//! ARM reads, and alert webhooks.

use super::activity_log_direct::activity_event_to_row;
use super::collectors::{
    format_iso_utc, map_activity_rows_to_arm_events, map_keyvault_rows, map_signin_rows,
    LA_EGRESS_15M_KQL, LA_KEYVAULT_15M_KQL, LA_SIGNIN_15M_KQL,
};
use super::*;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring, MandatoryEvaluationStatus, MandatoryMonitoringInput, REQ_BODY_PRESENT,
};

/// 2026-06-01T00:00:00Z
const T0: i64 = 1_780_272_000_000;
const DAY_MS: i64 = 86_400_000;
const PROVIDERS: &str = "/subscriptions/sub-1/resourceGroups/rg/providers";

fn arm_event(operation: &str, resource: &str, body: &Value) -> MandatoryArmEvent {
    let event = json!({
        "eventTimestamp": format_iso_utc(T0),
        "eventDataId": "e-1",
        "operationName": { "value": operation },
        "status": { "value": "Succeeded" },
        "caller": "ops@example.invalid",
        "resourceId": format!("{PROVIDERS}/{resource}"),
        "properties": { "requestbody": if body.is_null() { Value::Null } else { json!(body.to_string()) } },
    });
    let row = activity_event_to_row(&event, "sub-1").expect("terminal event");
    map_activity_rows_to_arm_events(&[row], T0).remove(0)
}

fn status_of(event: MandatoryArmEvent, control: &str) -> MandatoryEvaluationStatus {
    let input = MandatoryMonitoringInput {
        arm_events: vec![event],
        ..MandatoryMonitoringInput::default()
    };
    evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default()).control_statuses[control]
}

fn webhook(operation: &str, resource: &str, body: &Value) -> Value {
    json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "fdai-contextual", "firedDateTime": format_iso_utc(T0) },
            "alertContext": {
                "operationName": operation,
                "resourceId": format!("{PROVIDERS}/{resource}"),
                "subscriptionId": "sub-1",
                "caller": "ops@example.invalid",
                "status": "Succeeded",
                "properties": { "requestbody": body.to_string() }
            }
        }
    })
}

fn webhook_controls(payload: &Value) -> Vec<String> {
    evaluate_azure_alert_webhook(payload, &MandatoryMonitoringPolicy::default(), &BTreeMap::new(), T0)
        .violated_control_ids
}

fn nsg_body(source: &str, access: &str, direction: &str) -> Value {
    let rule = |source: &str, access: &str, direction: &str| {
        json!({ "properties": {
            "sourceAddressPrefix": source, "access": access, "direction": direction
        } })
    };
    json!({ "properties": { "securityRules": [
        rule("10.0.0.0/8", "Allow", "Inbound"), rule(source, access, direction)
    ] } })
}

#[test]
fn whole_group_nsg_write_is_judged_by_its_inner_rules() {
    let op = "Microsoft.Network/networkSecurityGroups/write";
    let nsg = "Microsoft.Network/networkSecurityGroups/web";
    let open = nsg_body("*", "Allow", "Inbound");
    assert_eq!(status_of(arm_event(op, nsg, &open), "fdai.mon.al-10"), MandatoryEvaluationStatus::Violated);
    assert!(webhook_controls(&webhook(op, nsg, &open)).iter().any(|c| c == "fdai.mon.al-10"));
    for closed in [
        nsg_body("*", "Deny", "Inbound"),
        nsg_body("*", "Allow", "Outbound"),
        nsg_body("10.1.0.0/16", "Allow", "Inbound"),
    ] {
        assert_ne!(status_of(arm_event(op, nsg, &closed), "fdai.mon.al-10"), MandatoryEvaluationStatus::Violated);
        assert!(!webhook_controls(&webhook(op, nsg, &closed)).iter().any(|c| c == "fdai.mon.al-10"));
    }
}

#[test]
fn paas_write_is_clean_only_when_its_body_was_recorded() {
    for (op, resource) in [
        ("Microsoft.ContainerRegistry/registries/write", "Microsoft.ContainerRegistry/registries/acr"),
        ("Microsoft.ServiceBus/namespaces/write", "Microsoft.ServiceBus/namespaces/sb"),
        ("Microsoft.EventHub/namespaces/write", "Microsoft.EventHub/namespaces/eh"),
    ] {
        let status = |body: Value| status_of(arm_event(op, resource, &body), "fdai.mon.al-10");
        let access = |value: &str| json!({ "properties": { "publicNetworkAccess": value } });
        assert_eq!(status(access("Enabled")), MandatoryEvaluationStatus::Violated, "{op}");
        assert_eq!(status(json!({ "tags": { "a": "b" } })), MandatoryEvaluationStatus::Compliant, "{op}");
        assert_eq!(status(Value::Null), MandatoryEvaluationStatus::Abstained, "{op}");
    }
    // The marker is only added where a verdict needs it.
    let other = arm_event("Microsoft.Web/sites/write", "Microsoft.Web/sites/app", &json!({ "kind": "app" }));
    assert!(!other.request_scalars.contains_key(REQ_BODY_PRESENT));
}

#[test]
fn diagnostic_setting_that_disables_every_log_is_reported_from_every_source() {
    let op = "Microsoft.Insights/diagnosticSettings/write";
    let setting = "Microsoft.Insights/diagnosticSettings/audit";
    let logs = |enabled: bool| json!({ "properties": { "logs": [{ "category": "Administrative", "enabled": enabled }] } });
    assert_eq!(arm_event(op, setting, &logs(false)).is_enabled_after, Some(false));
    assert_eq!(arm_event(op, setting, &logs(true)).is_enabled_after, Some(true));
    assert_eq!(arm_event(op, setting, &json!({ "properties": {} })).is_enabled_after, None);
    assert_eq!(status_of(arm_event(op, setting, &logs(false)), "fdai.mon.al-14"), MandatoryEvaluationStatus::Violated);
    assert!(webhook_controls(&webhook(op, setting, &logs(false))).iter().any(|c| c == "fdai.mon.al-14"));
}

#[test]
fn failed_recon_alert_is_filed_under_the_control_of_its_operation() {
    let alert = |detail: &str| {
        json!({
            "schemaId": "azureMonitorCommonAlertSchema",
            "data": {
                "essentials": {
                    "alertRule": "sq-fdai-al-recon-failed-high-risk", "monitoringService": "Log Alerts V2",
                    "severity": "Sev2", "monitorCondition": "Fired", "firedDateTime": format_iso_utc(T0)
                },
                "alertContext": { "condition": { "allOf": [{ "dimensions": [
                    { "name": "FdaiActor", "value": "ops@example.invalid" },
                    { "name": "FdaiDetail", "value": detail }
                ] }] } }
            }
        })
    };
    assert_eq!(webhook_controls(&alert("microsoft.web/sites/config/list/action")), ["fdai.mon.al-03"]);
    // An unknown or missing operation keeps the previous owner instead of losing the alert.
    assert_eq!(webhook_controls(&alert("-")), ["fdai.mon.al-14"]);
}

#[tokio::test]
async fn webhook_uses_the_learned_addresses_like_the_polling_lanes() {
    let key_read = |ip: &str, ts: i64| {
        let mut payload = webhook(
            "Microsoft.Storage/storageAccounts/listKeys/action",
            "Microsoft.Storage/storageAccounts/st",
            &json!({}),
        );
        payload["data"]["essentials"]["firedDateTime"] = json!(format_iso_utc(ts));
        payload["data"]["alertContext"]["httpRequest"] = json!({ "clientIpAddress": ip });
        payload["data"]["alertContext"]["callerIpAddress"] = json!(ip);
        payload
    };
    let state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: false,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy: MandatoryMonitoringPolicy::default(),
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: None,
    });
    let seen = MandatoryArmEvent {
        timestamp_ms: T0,
        subscription_id: String::from("sub-1"),
        caller: String::from("ops@example.invalid"),
        caller_ip: String::from("198.51.100.4"),
        ..MandatoryArmEvent::default()
    };
    state.learned.write().await.observe_cycle(T0, &[seen], &[], &[], &[]);
    let now = T0 + 14 * DAY_MS;
    let is_new_address = |r: &WebhookAlertDispatchResult| r.violated_control_ids.iter().any(|c| c == "fdai.mon.ex-03");
    let known = state.ingest_azure_alert_webhook_at(&key_read("198.51.100.4", now), now).await;
    assert!(!is_new_address(&known), "{:?}", known.violated_control_ids);
    let new = state.ingest_azure_alert_webhook_at(&key_read("203.0.113.9", now + 1_000), now + 1_000).await;
    assert!(is_new_address(&new), "{:?}", new.violated_control_ids);
}

#[test]
fn both_key_vault_tables_and_risky_token_sign_ins_are_read() {
    for needle in ["(AzureDiagnostics ", "(AZKVAuditLogs ", "'KeySign'", "CallerOid, CallerIp"] {
        assert!(LA_KEYVAULT_15M_KQL.contains(needle), "missing {needle}");
    }
    let rows = [json!({
        "LastTime": format_iso_utc(T0), "ResourceId": format!("{PROVIDERS}/Microsoft.KeyVault/vaults/kv"),
        "Caller": "ops@example.invalid", "CallerOid": "00000000-0000-0000-0000-0000000000aa", "Reads": 3
    })];
    assert_eq!(map_keyvault_rows(&rows, T0)[0].caller_object_id, "00000000-0000-0000-0000-0000000000aa");

    let token_leg = LA_SIGNIN_15M_KQL.split("(AADNonInteractiveUserSignInLogs").nth(1).expect("token leg");
    assert!(!token_leg.contains("AuthenticationRequirement"), "a refresh must never count as missing MFA");
    let rows = [json!({
        "TimeGenerated": format_iso_utc(T0), "Id": "t-1", "UserPrincipalName": "ops@example.invalid",
        "IPAddress": "203.0.113.9", "ResultType": "0", "RiskLevelDuringSignIn": "high", "RiskState": "atRisk"
    })];
    let input = MandatoryMonitoringInput {
        entra_signins: map_signin_rows(&rows, T0),
        ..MandatoryMonitoringInput::default()
    };
    let report = evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default());
    let fired: Vec<_> = report.findings.iter().map(|f| f.control_id.as_str()).collect();
    assert!(fired.contains(&"fdai.mon.ex-01") && !fired.contains(&"fdai.mon.ex-02"), "{fired:?}");
}

#[test]
fn a_metric_alert_ends_when_azure_says_so_and_a_query_alert_does_not() {
    let alert = |rule: &str, condition: &str, signal: &str| {
        json!({ "schemaId": "azureMonitorCommonAlertSchema", "data": { "alertContext": {}, "essentials": {
            "alertRule": rule, "monitoringService": "Platform", "severity": "Sev2", "signalType": signal,
            "monitorCondition": condition, "alertTargetIDs": [format!("{PROVIDERS}/Microsoft.Compute/virtualMachines/vm")]
        }}})
    };
    let raised = |rule: &str| {
        let policy = MandatoryMonitoringPolicy::default();
        let found = webhook_and_enricher::evaluate_azure_alert_webhook(
            &alert(rule, "Fired", "Metric"), &policy, &Default::default(), T0,
        );
        found.findings[0].clone()
    };
    let key = |f: &MandatoryControlFinding| (f.control_id.clone(), f.target_resource.clone(), f.actor.clone());
    let ended = webhook_and_enricher::finding_ended_by(&alert("cpu", "Resolved", "Metric"), T0).expect("ends");
    assert_eq!(key(&ended), key(&raised("cpu")));
    assert_ne!(key(&ended), key(&raised("disk")), "the alert of another rule stays");
    for (condition, signal) in [("Fired", "Metric"), ("Resolved", "Log")] {
        assert!(webhook_and_enricher::finding_ended_by(&alert("cpu", condition, signal), T0).is_none());
    }
    // A rule of a control stays open until a person or the control itself ends it.
    assert!(webhook_and_enricher::finding_ended_by(&alert("fdai-aoai-gen-surge", "Resolved", "Metric"), T0).is_none());
}

#[test]
fn internet_addresses_of_flow_records_are_read() {
    // `FlowType has 'External'` never matches `ExternalPublic`, and `DestIp` is blank for it.
    for needle in ["in~ ('ExternalPublic', 'MaliciousFlow')", "coalesce(tostring(DestPublicIps), tostring(DestIp))", "ingestion_time() > __SINCE__"] {
        assert!(LA_EGRESS_15M_KQL.contains(needle), "missing {needle}");
    }
    let network = format!("{PROVIDERS}/Microsoft.Network/virtualNetworks/vnet");
    let rows = [json!({
        "LastTime": format_iso_utc(T0), "Source": "", "Destination": "203.0.113.9|1|0|4|3|900|300",
        "ResourceId": network, "Bytes": 900, "Telemetry": "vnet_flow_log"
    })];
    assert_eq!(super::collectors::map_egress_rows(&rows, T0)[0].source_resource_id, network);
}
