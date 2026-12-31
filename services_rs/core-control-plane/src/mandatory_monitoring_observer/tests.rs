// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unit tests for the periodic Mandatory 35-Control Observer (ARG diff, weekly drift, Opt-in Kudu).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    MandatoryEvaluationStatus, MandatoryMonitoringPolicy, MandatoryPriority,
};
use fdai_http_runtime::serde_json::{self, json};

use super::*;

#[test]
fn arg_generation_diff_detects_all_five_pq02_drifts_and_elevates_non_ci_callers() {
    let prev = ArgSecuritySnapshot {
        subscription_id: String::from("sub-01"),
        slots: BTreeMap::from([(
            String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/staging"),
            String::from("staging"),
        )]),
        webapp_scm_basic_auth: BTreeMap::from([(
            String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app"),
            false,
        )]),
        firewall_query: super::database_firewalls::GENERATION,
        ..ArgSecuritySnapshot::default()
    };

    let mut curr = prev.clone();
    curr.slots.insert(
        String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/restore-99"),
        String::from("restore-99"),
    );
    curr.serverfarms_delegated_subnets.insert(String::from(
        "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/vnet1/subnets/snet-app",
    ));
    curr.webapp_scm_basic_auth.insert(
        String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app"),
        true,
    );
    curr.nsg_internet_allow_rules.insert(
        String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg1/securityRules/allow-any"),
        String::from("Internet"),
    );
    curr.sql_open_firewall_rules.insert(
        String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Sql/servers/sql1/firewallRules/allow-all"),
        (String::from("0.0.0.0"), String::from("255.255.255.255")),
    );
    curr.public_ip_ids.insert(String::from(
        "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Network/publicIPAddresses/pip-new",
    ));

    let callers = BTreeMap::from([(
        String::from("/subscriptions/sub-01/resourcegroups/rg/providers/microsoft.web/sites/app/slots/restore-99"),
        ResourceCallerAttribution {
            caller: String::from("rogue@example.invalid"),
            caller_ip: String::from("203.0.113.10"),
        },
    )]);

    let deltas = diff_arg_snapshots_to_infra_deltas(&prev, &curr, &callers, 1_780_279_200_000);
    assert_eq!(deltas.len(), 6, "expected 6 drift deltas across all 5 PQ-02 categories");
}

#[test]
fn kudu_readonly_probe_enforces_https_entra_bearer_and_metadata_only_diff() {
    assert!(validate_kudu_readonly_probe_target("http://app.scm.azurewebsites.net", "Bearer").is_err());
    assert!(validate_kudu_readonly_probe_target("https://user:pass@app.scm.azurewebsites.net", "Bearer").is_err());
    assert!(validate_kudu_readonly_probe_target("https://app.scm.azurewebsites.net", "Basic").is_err());
    assert!(validate_kudu_readonly_probe_target("https://evil.example.invalid", "Bearer").is_err());
    assert!(validate_kudu_readonly_probe_target("https://app.scm.azurewebsites.net/", "Bearer").is_ok());

    let prev_files = BTreeSet::from([String::from("wwwroot/index.html")]);
    let prev_traces = BTreeSet::new();
    let vfs = vec![
        json!({"path": "wwwroot/index.html"}),
        json!({"path": "wwwroot/i1a2b3.py"}),
    ];
    let webjobs = vec![json!({"name": "unauthorized-job"})];
    let procs = vec![json!({"name": "python3"}), json!({"name": "w3wp"})];
    let traces = vec![json!({"path": "LogFiles/Application/trace-new.xml"})];

    let snap = parse_kudu_readonly_probe_metadata(
        "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app",
        "sub-01",
        1_780_331_400_000,
        true,
        &prev_files,
        &prev_traces,
        &vfs,
        &webjobs,
        &procs,
        &traces,
    );
    assert_eq!(snap.new_wwwroot_or_webjobs_files, vec!["wwwroot/i1a2b3.py"]);
    assert_eq!(snap.observed_webjobs, vec!["unauthorized-job"]);
    assert_eq!(snap.running_processes, vec!["python3", "w3wp"]);
    assert_eq!(snap.new_trace_files, vec!["LogFiles/Application/trace-new.xml"]);
}

#[test]
fn weekly_config_drift_extractor_identifies_non_package_and_basic_auth_apps() {
    let rows = vec![
        json!({
            "id": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app-ok",
            "subscriptionId": "sub-01",
            "websiteRunFromPackage": "1",
            "scmBasicAuth": false
        }),
        json!({
            "id": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app-bad",
            "subscriptionId": "sub-01",
            "websiteRunFromPackage": "0",
            "scmBasicAuth": true
        }),
    ];
    let samples = extract_weekly_app_config_drift(&rows);
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[1].website_run_from_package, "0");
    assert!(samples[1].scm_basic_auth_enabled);
}

#[tokio::test]
async fn observer_state_tracks_consecutive_arg_generations_and_evaluates_pq02() {
    let policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-cicd@example.invalid")],
        ..MandatoryMonitoringPolicy::default()
    };
    let state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: false,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy,
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: Some(String::from("test-webhook-secret")),
    });

    // Generation 1 seeds baseline
    let gen1 = ArgSecuritySnapshot {
        subscription_id: String::from("sub-01"),
        ..ArgSecuritySnapshot::default()
    };
    let r1 = state
        .evaluate_cycle(MandatoryEvaluationRequest {
            now_ms: Some(1_780_279_200_000),
            arg_snapshot: Some(gen1),
            ..MandatoryEvaluationRequest::default()
        })
        .await;
    assert_eq!(r1.violated_count, 0);

    // Generation 2 adds a new Public IP by a non-CI caller
    let mut gen2 = ArgSecuritySnapshot {
        subscription_id: String::from("sub-01"),
        ..ArgSecuritySnapshot::default()
    };
    gen2.public_ip_ids.insert(String::from(
        "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Network/publicIPAddresses/pip-rogue",
    ));
    let r2 = state
        .evaluate_cycle(MandatoryEvaluationRequest {
            now_ms: Some(1_780_279_500_000),
            arg_snapshot: Some(gen2),
            ..MandatoryEvaluationRequest::default()
        })
        .await;
    assert_eq!(
        r2.control_statuses.get("fdai.mon.pq-02"),
        Some(&MandatoryEvaluationStatus::Violated)
    );
    assert_eq!(r2.findings[0].priority, MandatoryPriority::High);
}

#[tokio::test]
async fn observer_evaluates_entra_signins_and_common_alert_schema_webhook_e2e() {
    let policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-ci@example.invalid")],
        ..MandatoryMonitoringPolicy::default()
    };
    let state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: false,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy,
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: Some(String::from("test-webhook-secret")),
    });

    // 1. Seed ARG snapshot with a Stopped App Service (for AL-05 enrichment) and evaluate entra_signins (EX-02)
    let mut snap = ArgSecuritySnapshot {
        subscription_id: String::from("sub-01"),
        ..ArgSecuritySnapshot::default()
    };
    snap.stopped_app_ids.insert(String::from(
        "/subscriptions/sub-01/resourcegroups/rg/providers/microsoft.web/sites/app-stopped",
    ));
    let report = state
        .evaluate_cycle(MandatoryEvaluationRequest {
            now_ms: Some(1_780_279_200_000),
            arg_snapshot: Some(snap),
            entra_signins: vec![
                fdai_domain_core::subscription_security_shield::entra_signin_detector::EntraSignInRecord {
                    timestamp_ms: 1_780_279_200_000,
                    user_principal_name: String::from("admin@example.invalid"),
                    ip_address: String::from("203.0.113.55"),
                    error_code: Some(0),
                    authentication_requirement: String::from("singleFactorAuthentication"),
                    app_display_name: String::from("Azure Portal"),
                    ..Default::default()
                },
            ],
            ..MandatoryEvaluationRequest::default()
        })
        .await;
    assert_eq!(
        report.control_statuses.get("fdai.mon.ex-02"),
        Some(&MandatoryEvaluationStatus::Violated)
    );

    // 2. Common Alert Schema webhook for AL-05 start on stopped app (omits siteStateBefore -> enriched from ARG!)
    let al05_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "al-fdai-al-05-sites-start",
                "firedDateTime": "2026-06-01T02:00:00Z"
            },
            "alertContext": {
                "operationName": "Microsoft.Web/sites/start/action",
                "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app-stopped",
                "subscriptionId": "sub-01",
                "caller": "ops@example.invalid",
                "callerIpAddress": "203.0.113.99",
                "status": "Succeeded"
            }
        }
    });
    let res_al05 = state.ingest_azure_alert_webhook(&al05_payload).await;
    assert!(res_al05.schema_valid);
    assert!(res_al05.enriched_stopped_state);
    assert_eq!(res_al05.dispatch_action, "dispatch_teams_only");
    assert!(res_al05.violated_control_ids.iter().any(|c| c == "fdai.mon.al-05"));

    // 3. Common Alert Schema webhook for contextual High AL-01 by allowlisted CI/CD -> SUPPRESSED!
    let al01_ci_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "al-fdai-al-01-publishxml" },
            "alertContext": {
                "operationName": "Microsoft.Web/sites/slots/publishxml/action",
                "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app-1/slots/staging",
                "subscriptionId": "sub-01",
                "caller": "sp-ci@example.invalid",
                "status": "Succeeded"
            }
        }
    });
    let res_ci = state.ingest_azure_alert_webhook(&al01_ci_payload).await;
    assert_eq!(res_ci.dispatch_action, "suppressed");

    // 4. Common Alert Schema webhook for slot AL-01 by non-CI -> DISPATCH TEAMS+SMS!
    let al01_rogue_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "al-fdai-al-01b-slots-publishxml" },
            "alertContext": {
                "operationName": "Microsoft.Web/sites/slots/publishxml/action",
                "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Web/sites/app-1/slots/staging",
                "subscriptionId": "sub-01",
                "caller": "rogue@example.invalid",
                "status": "Succeeded"
            }
        }
    });
    let res_rogue = state.ingest_azure_alert_webhook(&al01_rogue_payload).await;
    assert_eq!(res_rogue.dispatch_action, "dispatch_teams_sms");
    assert!(res_rogue.violated_control_ids.iter().any(|c| c == "fdai.mon.al-01"));
}

#[test]
fn webhook_judges_extended_controls_from_the_request_body() {
    let post = |body: serde_json::Value| {
        let payload = json!({
            "schemaId": "azureMonitorCommonAlertSchema",
            "data": {
                "essentials": { "alertRule": "fdai-al-30-contextual", "firedDateTime": "2026-06-01T02:00:00Z" },
                "alertContext": {
                    "operationName": "Microsoft.Network/frontDoorWebApplicationFirewallPolicies/write",
                    "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Network/frontDoorWebApplicationFirewallPolicies/waf",
                    "subscriptionId": "sub-01",
                    "caller": "rogue@example.invalid",
                    "status": "Succeeded",
                    "properties": { "requestbody": body.to_string() }
                }
            }
        });
        evaluate_azure_alert_webhook(&payload, &MandatoryMonitoringPolicy::default(), &BTreeMap::new(), 1_780_279_200_000)
    };
    let waf = |mode: &str| json!({ "properties": { "policySettings": { "mode": mode } } });
    let hit = post(waf("Detection"));
    assert_eq!(hit.dispatch_action, "dispatch_teams_sms");
    // `ex-05` is the routing summary added for every High Activity Log finding.
    assert_eq!(hit.violated_control_ids, ["fdai.mon.al-30", "fdai.mon.ex-05"]);
    // Proven benign and unproven writes never page.
    assert_eq!(post(waf("Prevention")).dispatch_action, "suppressed");
    assert_eq!(post(json!({})).dispatch_action, "suppressed");
}

#[test]
fn arm_appsettings_extractor_discards_secrets_and_persistence_sql_is_safe() {
    assert!(build_arm_appsettings_list_url("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-1").is_ok());
    assert!(build_arm_appsettings_list_url("https://evil.example/../../etc").is_err());

    let arm_ok = json!({
        "properties": {
            "DATABASE_PASSWORD": "super-secret-value-never-retained",
            "WEBSITE_RUN_FROM_PACKAGE": "1"
        }
    });
    assert_eq!(extract_run_from_package_flag_from_arm_appsettings(&arm_ok), "1");

    let arm_sas = json!({
        "properties": {
            "WEBSITE_RUN_FROM_PACKAGE": "https://st.blob.core.windows.net/pkg.zip?sig=secret-sas-token"
        }
    });
    let extracted = extract_run_from_package_flag_from_arm_appsettings(&arm_sas);
    assert_eq!(extracted, "non_1_or_url");
    assert!(!extracted.contains("secret-sas-token"));

    assert_eq!(KuduProbePaths::for_os(true).wwwroot_vfs_path, "/api/vfs/home/site/wwwroot/");
    assert_eq!(KuduProbePaths::for_os(false).wwwroot_vfs_path, "/api/vfs/site/wwwroot/");

    // PostgreSQL snapshot & baseline SQL safety checks
    let snap = ArgSecuritySnapshot {
        subscription_id: String::from("sub-01"),
        ..ArgSecuritySnapshot::default()
    };
    let sql = build_upsert_arg_snapshot_sql(&snap, 1_780_279_200_000).expect("valid snapshot sql");
    assert!(sql.contains("INSERT INTO mandatory_monitoring_arg_snapshots"));
    assert!(build_upsert_arg_snapshot_sql(
        &ArgSecuritySnapshot {
            subscription_id: String::from("sub'; DROP TABLE x;--"),
            ..ArgSecuritySnapshot::default()
        },
        0
    )
    .is_err());
    assert!(build_upsert_baseline_sql("/subscriptions/sub-1/app", "BytesSent", 2, 14, 1024.5, 1_780_279_200_000).is_ok());
    assert!(build_upsert_baseline_sql("/subscriptions/sub-1/app", "BytesSent", 25, 14, 1.0, 0).is_err());
}

#[tokio::test]
async fn audit_bug01_bug02_bug07_webhook_auth_rolling_correlation_diag_logs_and_readiness() {
    let mut policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-ci@example.invalid")],
        allowed_key_callers: vec![String::from("sp-ops@example.invalid")],
        ..MandatoryMonitoringPolicy::default()
    };
    policy.known_ips_by_actor.insert(
        String::from("sp-ops@example.invalid"),
        BTreeSet::from([String::from("10.0.0.10")]),
    );
    let state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: false,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy,
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: Some(String::from("secret-tok-123")),
    });

    // 1. BUG-01 / P3-04: Webhook auth rejects missing/wrong token and accepts header OR ?code=/?token=
    let empty_headers = HeaderMap::new();
    let mut bad_headers = HeaderMap::new();
    bad_headers.insert("x-fdai-webhook-token", "wrong".parse().unwrap());
    assert!(require_webhook_auth(&bad_headers, None, Some("secret-tok-123")).await.is_err());
    let mut ok_headers = HeaderMap::new();
    ok_headers.insert("x-fdai-webhook-token", "secret-tok-123".parse().unwrap());
    assert!(require_webhook_auth(&ok_headers, None, Some("secret-tok-123")).await.is_ok());
    assert!(
        require_webhook_auth(&empty_headers, Some("code=secret-tok-123"), Some("secret-tok-123"))
            .await
            .is_ok()
    );
    assert!(
        require_webhook_auth(
            &empty_headers,
            Some("foo=1&token=secret-tok%2D123"),
            Some("secret-tok-123")
        )
        .await
        .is_ok()
    );
    assert!(
        require_webhook_auth(&empty_headers, Some("code=wrong-secret"), Some("secret-tok-123"))
            .await
            .is_err()
    );

    // 2. BUG-07: CI/CD diagnosticSettings/write with enabled=true log categories -> SUPPRESSED (no FP)
    let diag_ci_ok = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "al-14b-diagnostic-settings-write", "firedDateTime": "2026-06-01T02:00:00Z" },
            "alertContext": {
                "operationName": "Microsoft.Insights/diagnosticSettings/write",
                "resourceId": "/subscriptions/sub-1/providers/Microsoft.Insights/diagnosticSettings/fdai-diag",
                "subscriptionId": "sub-1",
                "caller": "sp-ci@example.invalid",
                "status": "Succeeded",
                "properties": {
                    "requestbody": "{\"properties\":{\"logs\":[{\"category\":\"Administrative\",\"enabled\":true}]}}"
                }
            }
        }
    });
    let base_ts = 1_780_279_200_000_i64; // 2026-06-01T02:00:00Z
    let res_diag_ok = state.ingest_azure_alert_webhook_at(&diag_ci_ok, base_ts).await;
    assert_eq!(res_diag_ok.dispatch_action, "suppressed");

    // 3. BUG-07: diagnosticSettings/write disabling ALL log categories -> MUST alert AL-14!
    let diag_disable = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "al-14b-diagnostic-settings-write", "firedDateTime": "2026-06-01T02:01:00Z" },
            "alertContext": {
                "operationName": "Microsoft.Insights/diagnosticSettings/write",
                "resourceId": "/subscriptions/sub-1/providers/Microsoft.Insights/diagnosticSettings/fdai-diag",
                "subscriptionId": "sub-1",
                "caller": "sp-ci@example.invalid",
                "status": "Succeeded",
                "properties": {
                    "requestbody": "{\"properties\":{\"logs\":[{\"category\":\"Administrative\",\"enabled\":false}]}}"
                }
            }
        }
    });
    let res_diag_bad = state
        .ingest_azure_alert_webhook_at(&diag_disable, base_ts + 60_000)
        .await;
    assert_eq!(res_diag_bad.dispatch_action, "dispatch_teams_sms");
    assert!(res_diag_bad.violated_control_ids.iter().any(|c| c == "fdai.mon.al-14"));

    // 4. BUG-02: Rolling 65m webhook correlation detects 2-hop RBAC -> listKeys across separate webhooks!
    let rbac_hook = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "al-06-role-assignments-write" },
            "alertContext": {
                "eventTimestamp": "2026-06-01T02:05:00Z",
                "operationName": "Microsoft.Authorization/roleAssignments/write",
                "resourceId": "/subscriptions/sub-1/providers/Microsoft.Authorization/roleAssignments/ra-1",
                "subscriptionId": "sub-1",
                "caller": "admin@example.invalid",
                "status": "Succeeded",
                "properties": {
                    "requestbody": "{\"properties\":{\"principalId\":\"aaaa-bbbb-cccc\",\"roleDefinitionId\":\"8e3af657-a8ff-443c-a75c-2fe8c4bcb635\"}}"
                }
            }
        }
    });
    let _ = state
        .ingest_azure_alert_webhook_at(&rbac_hook, base_ts + 300_000)
        .await;

    let keys_hook = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "al-19a-aoai-listkeys" },
            "alertContext": {
                "eventTimestamp": "2026-06-01T02:08:00Z",
                "operationName": "Microsoft.CognitiveServices/accounts/listKeys/action",
                "resourceId": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1",
                "subscriptionId": "sub-1",
                "caller": "sp-ops@example.invalid",
                "callerIpAddress": "10.0.0.10",
                "claims": {
                    "http://schemas.microsoft.com/identity/claims/objectidentifier": "aaaa-bbbb-cccc"
                },
                "status": "Succeeded"
            }
        }
    });
    let res_keys = state
        .ingest_azure_alert_webhook_at(&keys_hook, base_ts + 480_000)
        .await;
    assert_eq!(res_keys.dispatch_action, "dispatch_teams_sms");
    assert!(
        res_keys.violated_control_ids.iter().any(|c| c == "fdai.mon.ex-03"),
        "rolling 65m buffer must detect 2-hop RBAC->listKeys across separate webhooks"
    );

    // 5. BUG-01: Verified operational_alert_dispatcher emission counter incremented
    let metrics = state.lane_metrics.read().await.clone();
    assert!(metrics.operational_alerts_emitted >= 2);
    assert!(metrics.rolling_arm_events_buffered >= 4);

    // 6. OMISSION-15: Readiness report exposes policy-dependent non-operating advisories & never false-healthy
    let readiness = state.build_readiness_report().await;
    assert!(readiness.false_healthy_blocked);
    assert_eq!(readiness.total_controls_registered, MANDATORY_CONTROL_COUNT);
    assert_ne!(readiness.overall_status, "healthy");
    assert!(readiness
        .advisories
        .iter()
        .any(|a| a.code == "background_scheduler_disabled_by_policy"));
    assert!(readiness
        .advisories
        .iter()
        .any(|a| a.code == "kudu_artifact_probe_disabled_by_policy"));
    assert!(readiness
        .advisories
        .iter()
        .any(|a| a.code == "prereq_entra_p2_identity_protection"));

    // 7. GAP-7 / P3-07: Live `observation-campaign:source:logs` parser (30m vs 24h semantics + error)
    let live_kv_30m = json!({
        "subscription_id": "sub-live-1",
        "status": "ok",
        "error": null,
        "tables": [
            { "table": "AzureActivity", "rows": 120, "errors": 0 },
            { "table": "AuditLogs", "rows": 0, "errors": 0 }
        ]
    });
    let (parsed_30m, err_30m) = parse_log_observer_state_kv_status(&live_kv_30m);
    assert!(err_30m.is_none());
    // 30m snapshot must NOT fabricate 24h silence for quiet low-volume tables (`AuditLogs` rows=0 in 30m).
    assert_eq!(parsed_30m.len(), 1);
    assert_eq!(parsed_30m[0].table_name, "AzureActivity");
    assert_eq!(parsed_30m[0].row_count_24h, 120);

    let live_kv_24h = json!({
        "subscription_id": "sub-live-1",
        "window_hours": 24,
        "error": "workspace_timeout",
        "tables": [
            { "table": "AzureActivity", "rows": 500 },
            { "table": "SigninLogs", "rows": 0 }
        ]
    });
    let (parsed_24h, err_24h) = parse_log_observer_state_kv_status(&live_kv_24h);
    assert_eq!(err_24h.as_deref(), Some("workspace_timeout"));
    assert_eq!(parsed_24h.len(), 2);
    assert_eq!(parsed_24h[1].table_name, "SigninLogs");
    assert_eq!(parsed_24h[1].row_count_24h, 0);

    // 8. P3-10: Pre-filtered Scheduled Query (`Log Alerts V2`) webhook forwards cleanly without
    //    being suppressed as missing Activity Log `operationName`, does not pollute `rolling_arm_events`,
    //    and `Resolved` suppresses cleanly.
    let ring_before = state.lane_metrics.read().await.rolling_arm_events_buffered;
    let sq_fired_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "sq-fdai-prod-pq-01a-stopped-app-traffic",
                "monitoringService": "Log Alerts V2",
                "severity": "Sev1",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T02:30:00Z",
                "alertTargetIDs": ["/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-stopped"],
                "description": "Stopped app received HTTP traffic"
            },
            "alertContext": {}
        }
    });
    let sq_res = state
        .ingest_azure_alert_webhook_at(&sq_fired_payload, base_ts)
        .await;
    assert_eq!(sq_res.dispatch_action, "dispatch_teams_sms");
    assert_eq!(sq_res.violated_control_ids, vec!["fdai.mon.pq-01"]);
    assert_eq!(
        state.lane_metrics.read().await.rolling_arm_events_buffered,
        ring_before,
        "non-Activity-Log webhooks must not pollute rolling_arm_events"
    );

    let sq_resolved_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "sq-fdai-prod-pq-01a-stopped-app-traffic",
                "monitoringService": "Log Alerts V2",
                "severity": "Sev1",
                "monitorCondition": "Resolved",
                "firedDateTime": "2026-01-15T02:45:00Z"
            },
            "alertContext": {}
        }
    });
    let sq_resolved = state
        .ingest_azure_alert_webhook_at(&sq_resolved_payload, base_ts + 60_000)
        .await;
    assert_eq!(sq_resolved.dispatch_action, "suppressed");
    assert_eq!(sq_resolved.reason, "azure_monitor_alert_resolved");

    // 8b. A query rule splits its alert by who, what, and detail. Two people on one workspace are two
    //     alerts; the same person again is a repeat.
    let split_payload = |actor: &str| {
        json!({
            "schemaId": "azureMonitorCommonAlertSchema",
            "data": {
                "essentials": {
                    "alertRule": "sq-fdai-prod-ex-02-no-mfa-single-factor-signin",
                    "monitoringService": "Log Alerts V2",
                    "severity": "Sev1",
                    "monitorCondition": "Fired",
                    "firedDateTime": "2026-01-15T02:46:00Z",
                    "alertTargetIDs": ["/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.OperationalInsights/workspaces/law"]
                },
                "alertContext": {"condition": {"allOf": [{"dimensions": [
                    {"name": "FdaiActor", "value": actor},
                    {"name": "FdaiTarget", "value": "-"},
                    {"name": "FdaiDetail", "value": "no-mfa"}
                ]}]}}
            }
        })
    };
    let split_before = state.lane_metrics.read().await.clone();
    for (actor, offset) in [
        ("first@example.com", 70_000),
        ("second@example.com", 71_000),
        ("first@example.com", 72_000),
    ] {
        let res = state
            .ingest_azure_alert_webhook_at(&split_payload(actor), base_ts + offset)
            .await;
        assert_eq!(res.violated_control_ids, vec!["fdai.mon.ex-02"]);
    }
    let split_after = state.lane_metrics.read().await.clone();
    assert_eq!(
        split_after.operational_alerts_emitted - split_before.operational_alerts_emitted,
        2
    );
    assert_eq!(
        split_after.duplicate_dispatch_suppressed - split_before.duplicate_dispatch_suppressed,
        1
    );

    // 9. P4-08 / P4-09: `aoai-gen-surge`, `al-12-elevate-access-audit`, and unmapped Log/Metric
    //    alerts must route to real control IDs and increment `operational_alerts_emitted` (never
    //    silently dropped via `fdai.mon.ex-05`).
    let emitted_before = state.lane_metrics.read().await.operational_alerts_emitted;
    let gen_surge_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "cost-fdai-prod-aoai-gen-surge-core_llm",
                "monitoringService": "Platform",
                "severity": "Sev1",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T02:50:00Z",
                "alertTargetIDs": ["/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1"]
            },
            "alertContext": {}
        }
    });
    let gen_res = state
        .ingest_azure_alert_webhook_at(&gen_surge_payload, base_ts + 120_000)
        .await;
    assert_eq!(gen_res.violated_control_ids, vec!["fdai.mon.ex-06"]);
    assert_eq!(gen_res.dispatch_action, "dispatch_teams_sms");

    let al12_audit_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "sq-fdai-prod-al-12-elevate-access-audit",
                "monitoringService": "Log Alerts V2",
                "severity": "Sev1",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T02:55:00Z"
            },
            "alertContext": {}
        }
    });
    let al12_res = state
        .ingest_azure_alert_webhook_at(&al12_audit_payload, base_ts + 180_000)
        .await;
    assert_eq!(al12_res.violated_control_ids, vec!["fdai.mon.al-12"]);
    assert_eq!(al12_res.dispatch_action, "dispatch_teams_sms");

    let unmapped_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "custom-org-alert-rule-xyz",
                "monitoringService": "Log Alerts V2",
                "severity": "Sev2",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T03:00:00Z"
            },
            "alertContext": {}
        }
    });
    let unmapped_res = state
        .ingest_azure_alert_webhook_at(&unmapped_payload, base_ts + 240_000)
        .await;
    assert_eq!(
        unmapped_res.violated_control_ids,
        vec!["fdai.mon.unmapped_azure_alert"]
    );
    assert_eq!(
        state.lane_metrics.read().await.operational_alerts_emitted,
        emitted_before + 3,
        "aoai-gen-surge, al-12-elevate-access-audit, and unmapped alerts must never be silently dropped"
    );

    let sched_state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: true,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy: MandatoryMonitoringPolicy::default(),
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: Some(String::from("tok")),
    });
    let sched_readiness = sched_state.build_readiness_report().await;
    assert!(
        sched_readiness
            .advisories
            .iter()
            .any(|a| a.code == "collector_feed_unobserved"),
        "scheduler_enabled without received /evaluate cycles must surface collector_feed_unobserved"
    );
}

#[tokio::test]
async fn pass5_audit_arg_basic_auth_child_join_evaluate_correlation_webhook_routing_and_dsn_error()
{
    // 1. P5-01: ARG Basic Auth child-resource query & join (sites + slots)
    assert!(
        !ARG_WEB_SITES_AND_SLOTS_KQL.contains("scmBasicAuthEnabled")
            && !ARG_WEB_SITES_AND_SLOTS_KQL.contains("ftpBasicAuthEnabled"),
        "ARG_WEB_SITES_AND_SLOTS_KQL must not project nonexistent siteConfig basic auth fields"
    );
    assert!(
        ARG_BASIC_AUTH_POLICIES_KQL.contains("microsoft.web/sites/basicpublishingcredentialspolicies")
            && ARG_BASIC_AUTH_POLICIES_KQL
                .contains("microsoft.web/sites/slots/basicpublishingcredentialspolicies")
    );
    let site_id = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-a";
    let slot_id = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-a/slots/staging";
    let policy_rows = vec![
        json!({
            "id": format!("{site_id}/basicPublishingCredentialsPolicies/scm"),
            "name": "app-a/scm",
            "properties": { "allow": true }
        }),
        json!({
            "id": format!("{slot_id}/basicPublishingCredentialsPolicies/scm"),
            "name": "app-a/staging/scm",
            "channel": "scm",
            "parentSiteId": slot_id.to_ascii_lowercase(),
            "allow": false
        }),
        json!({
            "id": format!("{slot_id}/basicPublishingCredentialsPolicies/ftp"),
            "name": "ftp",
            "allow": true
        }),
    ];
    let (scm_map, ftp_map) = extract_basic_auth_map_from_arg_rows(&policy_rows);
    assert_eq!(scm_map.get(&site_id.to_ascii_lowercase()), Some(&true));
    assert_eq!(scm_map.get(&slot_id.to_ascii_lowercase()), Some(&false));
    assert_eq!(ftp_map.get(&slot_id.to_ascii_lowercase()), Some(&true));

    let arg_site_rows = vec![
        json!({"id": site_id, "subscriptionId": "sub-1"}),
        json!({"id": slot_id, "subscriptionId": "sub-1"}),
    ];
    let mut run_from_pkg = BTreeMap::new();
    run_from_pkg.insert(site_id.to_ascii_lowercase(), String::from("1"));
    run_from_pkg.insert(slot_id.to_ascii_lowercase(), String::from("1"));
    let merged = merge_weekly_app_config_drift_with_basic_auth(&arg_site_rows, &run_from_pkg, &scm_map);
    assert_eq!(merged.len(), 2);
    assert!(merged[0].scm_basic_auth_enabled);
    assert!(!merged[1].scm_basic_auth_enabled);

    // 2. P5-05: `/evaluate` cross-cycle rolling ARM correlation (ex-03) without historical
    //    re-emission, `al-05` ARG Stopped-app enrichment, and cached table-health fallback.
    let state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: true,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy: MandatoryMonitoringPolicy::default(),
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: Some(String::from("tok")),
    });
    let t0 = 1_768_450_000_000_i64; // 2026-01-15T13:13:20Z (~22:13 KST, daytime/evening not off-hours)

    // Cycle 1: Seed ARG stopped app + table health + RBAC Owner assignment
    let mut snap = ArgSecuritySnapshot {
        subscription_id: String::from("sub-1"),
        ..ArgSecuritySnapshot::default()
    };
    snap.stopped_app_ids.insert(format!("{site_id}/").to_ascii_lowercase());

    let rbac_ev = MandatoryArmEvent {
        timestamp_ms: t0,
        subscription_id: String::from("sub-1"),
        caller: String::from("eve@contoso.com"),
        caller_object_id: String::from("oid-eve"),
        caller_ip: String::from("203.0.113.9"),
        operation: String::from("Microsoft.Authorization/roleAssignments/write"),
        resource_id: String::from("/subscriptions/sub-1/providers/Microsoft.Authorization/roleAssignments/ra-1"),
        status: String::from("Succeeded"),
        role_definition: String::from("Owner"),
        target_principal_id: String::from("oid-eve"),
        ..MandatoryArmEvent::default()
    };
    let r1 = state
        .evaluate_cycle(MandatoryEvaluationRequest {
            now_ms: Some(t0),
            arg_snapshot: Some(snap),
            arm_events: vec![rbac_ev],
            telemetry_table_health: vec![
                TelemetryTableHealth {
                    table_name: String::from("AppServiceHTTPLogs"),
                    subscription_id: String::from("sub-1"),
                    row_count_24h: 0,
                },
                TelemetryTableHealth {
                    table_name: String::from("AzureActivity"),
                    subscription_id: String::from("sub-1"),
                    row_count_24h: 0,
                },
            ],
            ..MandatoryEvaluationRequest::default()
        })
        .await;
    assert!(r1.findings.iter().any(|f| f.control_id == "fdai.mon.al-06"));

    // Cycle 2 (5m later): Storage listKeys + Stopped App start (no `site_state_before` and empty
    // `telemetry_table_health`). Must correlate RBAC->listKeys (`ex-03`), enrich `al-05`, keep
    // cached silent-table watchdog (`al-14`), and NOT re-emit Cycle 1's `al-06`.
    let t1 = t0 + 300_000;
    let list_keys_ev = MandatoryArmEvent {
        timestamp_ms: t1,
        subscription_id: String::from("sub-1"),
        caller: String::from("eve@contoso.com"),
        caller_object_id: String::from("oid-eve"),
        caller_ip: String::from("203.0.113.9"),
        operation: String::from("Microsoft.Storage/storageAccounts/listKeys/action"),
        resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/st1/"),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    };
    let start_stopped_ev = MandatoryArmEvent {
        timestamp_ms: t1,
        subscription_id: String::from("sub-1"),
        caller: String::from("bob@contoso.com"),
        caller_ip: String::from("203.0.113.10"),
        operation: String::from("Microsoft.Web/sites/start/action"),
        resource_id: format!("{site_id}/"),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    };
    let r2 = state
        .evaluate_cycle(MandatoryEvaluationRequest {
            now_ms: Some(t1),
            arm_events: vec![list_keys_ev, start_stopped_ev],
            ..MandatoryEvaluationRequest::default()
        })
        .await;
    assert!(
        r2.findings.iter().any(|f| f.control_id == "fdai.mon.ex-03"),
        "Cycle 2 /evaluate must correlate Cycle 1 RBAC into ex-03"
    );
    assert!(
        !r2.findings.iter().any(|f| f.control_id == "fdai.mon.al-06"),
        "Cycle 2 /evaluate must NOT re-emit historical Cycle 1 al-06 finding"
    );
    assert!(
        r2.findings.iter().any(|f| f.control_id == "fdai.mon.al-05"),
        "Cycle 2 /evaluate must enrich al-05 Stopped state from cached ARG snapshot"
    );
    assert!(
        r2.findings
            .iter()
            .any(|f| f.control_id == "fdai.mon.pq-01" && f.actor == "telemetry-silence-watchdog")
            && r2.findings.iter().any(|f| {
                f.control_id == "fdai.mon.al-14" && f.actor == "telemetry-silence-watchdog"
            }),
        "Cycle 2 /evaluate must fall back to cached table health (including al-14 AzureActivity) when omitted"
    );

    // 3. P5-05: Invalid PG DSN surfaces explicitly in persistence & readiness (never silently swallowed)
    let bad_pg = MandatoryObserverPersistence::from_dsn_str("FDAI_DATABASE_URL", "not-a-valid-dsn");
    assert!(!bad_pg.is_pg_configured());
    assert!(bad_pg
        .dsn_config_error()
        .is_some_and(|e| e.contains("invalid_pg_dsn(FDAI_DATABASE_URL)")));
    let bad_pg_state = MandatoryMonitoringObserverState::new_with_persistence(
        MandatoryMonitoringObserverConfig {
            enabled: true,
            scheduler_enabled: true,
            fast_lane_interval_secs: 300,
            baseline_lane_interval_secs: 900,
            weekly_drift_interval_secs: 604_800,
            policy: MandatoryMonitoringPolicy::default(),
            policy_source: String::from("test"),
            policy_load_error: None,
            webhook_secret_token: Some(String::from("tok")),
        },
        bad_pg,
    );
    let bad_pg_readiness = bad_pg_state.build_readiness_report().await;
    assert_eq!(bad_pg_readiness.overall_status, "degraded_persistence");
    assert!(bad_pg_readiness
        .advisories
        .iter()
        .any(|a| a.code == "pg_persistence_error"));

    // 4. P5-06: Webhook Activity Log `Resolved` short-circuit, Defender/Budget routing,
    //    `"High"`/`"Critical"` severities, and trailing `/` resource ID matching.
    let ring_before = state.lane_metrics.read().await.rolling_arm_events_buffered;
    let resolved_al_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "al-fdai-al-07-vm-run-command",
                "monitoringService": "Activity Log - Administrative",
                "severity": "Sev1",
                "monitorCondition": "Resolved",
                "firedDateTime": "2026-01-15T13:20:00Z"
            },
            "alertContext": {
                "operationName": "Microsoft.Compute/virtualMachines/runCommand/action",
                "resourceId": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm1",
                "caller": "attacker@contoso.com",
                "status": "Succeeded"
            }
        }
    });
    let resolved_al = state
        .ingest_azure_alert_webhook_at(&resolved_al_payload, t1 + 60_000)
        .await;
    assert_eq!(resolved_al.dispatch_action, "suppressed");
    assert_eq!(resolved_al.reason, "azure_monitor_alert_resolved");
    assert_eq!(
        state.lane_metrics.read().await.rolling_arm_events_buffered,
        ring_before,
        "Resolved Activity Log alert must not pollute rolling_arm_events"
    );

    let defender_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "Suspicious PowerShell execution detected",
                "monitoringService": "Security",
                "severity": "High",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T13:21:00Z",
                "alertTargetIDs": ["/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-a"]
            },
            "alertContext": {}
        }
    });
    let def_res = state
        .ingest_azure_alert_webhook_at(&defender_payload, t1 + 120_000)
        .await;
    assert_eq!(def_res.violated_control_ids, vec!["fdai.mon.ex-11"]);
    assert_eq!(def_res.dispatch_action, "dispatch_teams_sms");

    let budget_payload = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "org-monthly-spend-cap",
                "monitoringService": "Cost Management",
                "severity": "Critical",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T13:22:00Z",
                "alertTargetIDs": ["/subscriptions/sub-1"]
            },
            "alertContext": {}
        }
    });
    let bud_res = state
        .ingest_azure_alert_webhook_at(&budget_payload, t1 + 180_000)
        .await;
    assert_eq!(bud_res.violated_control_ids, vec!["fdai.mon.ex-06"]);
    assert_eq!(bud_res.dispatch_action, "dispatch_teams_sms");

    let trailing_slash_al05 = json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {
                "alertRule": "al-fdai-al-05-app-start",
                "monitoringService": "Activity Log - Administrative",
                "severity": "Sev2",
                "monitorCondition": "Fired",
                "firedDateTime": "2026-01-15T13:23:00Z"
            },
            "alertContext": {
                "operationName": "Microsoft.Web/sites/start/action",
                "resourceId": format!("{site_id}/"),
                "caller": "bob@contoso.com",
                "status": "Succeeded"
            }
        }
    });
    let slash_res = state
        .ingest_azure_alert_webhook_at(&trailing_slash_al05, t1 + 240_000)
        .await;
    assert!(slash_res.enriched_stopped_state);
    assert!(slash_res
        .violated_control_ids
        .iter()
        .any(|id| id == "fdai.mon.al-05"));
}

#[test]
fn observer_tables_are_provisioned_by_migration_not_runtime_ddl() {
    let migration = include_str!(
        "../../../../migrations/services/0168_branches__core-control-plane__versions__20261224_core_mandatory_monitoring_state.sql"
    );
    let order = include_str!("../../../../migrations/0000_execution_order.json");
    assert!(order.contains("20261224_core_mandatory_monitoring_state.sql"));
    let check = super::persistence::build_missing_tables_sql();
    for table in super::MANDATORY_OBSERVER_TABLES {
        assert!(migration.contains(&format!("CREATE TABLE IF NOT EXISTS {table} (")));
        assert!(check.contains(&format!("'{table}'")));
    }
    assert!(migration.contains("TO fdai_core;"));
    assert!(!check.contains("CREATE"), "runtime role must not issue DDL");
}

#[tokio::test]
async fn unresolved_posture_findings_are_sent_once_a_day_and_events_keep_their_own_time() {
    const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
    let noon = 20_000 * DAY_MS + DAY_MS / 2;
    let posture = |now_ms: i64, plans: &[&str]| {
        let input = MandatoryMonitoringInput {
            now_ms,
            defender_postures: vec![DefenderPlanPosture {
                subscription_id: String::from("sub-1"),
                enabled_standard_plans: plans.iter().map(|p| (*p).to_string()).collect(),
            }],
            weekly_app_config_samples: vec![AppServiceConfigDriftSample {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-a"),
                scm_basic_auth_enabled: true,
                ..AppServiceConfigDriftSample::default()
            }],
            ..MandatoryMonitoringInput::default()
        };
        evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default())
            .findings
            .into_iter()
            .filter(|f| f.status == MandatoryEvaluationStatus::Violated)
            .collect::<Vec<_>>()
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
    let emitted = || async { state.lane_metrics.read().await.operational_alerts_emitted };

    let first = posture(noon, &["Arm", "StorageAccounts"]);
    assert_eq!(first.len(), 2, "ex-11 and pq-03 describe a state");
    state.enqueue_findings(&first).await;
    assert_eq!(emitted().await, 2);

    state.enqueue_findings(&posture(noon + 900_000, &["Arm", "StorageAccounts"])).await;
    assert_eq!(emitted().await, 2, "the next lane run must not page again");

    state.enqueue_findings(&posture(noon + 900_000, &["Arm"])).await;
    assert_eq!(emitted().await, 3, "a further missing plan is a new state");

    state.enqueue_findings(&posture(noon + DAY_MS, &["Arm", "StorageAccounts"])).await;
    assert_eq!(emitted().await, 3, "a state that stays is not sent again the next day");

    state.enqueue_findings(&posture(noon + 3 * DAY_MS, &["Arm", "StorageAccounts"])).await;
    assert_eq!(emitted().await, 5, "it was gone for a day");

    let mut event = first[0].clone();
    event.actor = String::from("ops@example.invalid");
    let digest_at_noon = finding_dispatch_digest(&event);
    event.event_time_ms += 1_000;
    assert_ne!(finding_dispatch_digest(&event), digest_at_noon);
}
