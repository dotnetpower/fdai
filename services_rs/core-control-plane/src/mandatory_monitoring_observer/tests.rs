//! Unit tests for the periodic Mandatory 35-Control Observer (ARG diff, weekly drift, Opt-in Kudu).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    MandatoryEvaluationStatus, MandatoryMonitoringPolicy, MandatoryPriority,
};
use fdai_http_runtime::serde_json::json;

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
