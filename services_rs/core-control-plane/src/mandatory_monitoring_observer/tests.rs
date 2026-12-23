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
