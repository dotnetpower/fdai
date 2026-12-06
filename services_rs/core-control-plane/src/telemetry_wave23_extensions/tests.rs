
use super::*;
use crate::telemetry_gateway::{TelemetryGatewayConfig, POLICY_REVISION_DEFAULT};
use fdai_domain_core::telemetry_governance::AuthorizedScopeEnvelope;
use std::collections::BTreeSet;

fn test_wave23_state() -> TelemetryWave23State {
    let mut approved_subscriptions = BTreeSet::new();
    approved_subscriptions.insert(String::from("sub-1"));
    let mut authorized_resource_groups = BTreeSet::new();
    authorized_resource_groups.insert(String::from("rg-app"));
    let mut enrolled_oss_origins = BTreeSet::new();
    enrolled_oss_origins.insert(String::from("https://loki.corp.example"));
    enrolled_oss_origins.insert(String::from("https://prom.corp.example"));
    enrolled_oss_origins.insert(String::from("https://tempo.corp.example"));
    let gw = TelemetryGatewayState::new(TelemetryGatewayConfig {
        database_url: None,
        policy_revision: String::from(POLICY_REVISION_DEFAULT),
        role_assignment_etag: String::from("etag-1"),
        envelope: AuthorizedScopeEnvelope {
            tenant_id: String::from("tenant-1"),
            approved_subscriptions,
            authorized_resource_groups,
            enrolled_oss_origins,
        },
        default_workspace_id: Some(String::from("11111111-1111-1111-1111-111111111111")),
    });
    TelemetryWave23State::new(gw)
}

#[tokio::test]
async fn oss_query_blocks_unpinned_origins_and_unclassified_loki_enumeration() {
    let st = test_wave23_state();
    let unpinned = OssQueryRequest {
        backend_kind: String::from("grafana_loki"),
        pinned_origin: String::from("https://discovered-evil.example"),
        query: String::from("{app=\"checkout\"}"),
        is_source_classified: true,
        range_secs: None,
        step_secs: None,
        limit: Some(50),
        enumerate_loki_label_values: false,
        dry_run: true,
    };
    let r1 = evaluate_oss_query_plan(&st, &unpinned).await;
    assert_eq!(r1["allowed"], json!(false));
    assert_eq!(
        r1["outcome_code"],
        json!("endpoint_rejected_oss_origin_not_enrolled_and_pinned")
    );

    let enum_loki = OssQueryRequest {
        backend_kind: String::from("grafana_loki"),
        pinned_origin: String::from("https://loki.corp.example"),
        query: String::from("{app=\"checkout\"}"),
        is_source_classified: false,
        range_secs: None,
        step_secs: None,
        limit: Some(50),
        enumerate_loki_label_values: true,
        dry_run: true,
    };
    let r2 = evaluate_oss_query_plan(&st, &enum_loki).await;
    assert_eq!(r2["allowed"], json!(false));
    assert_eq!(r2["outcome_code"], json!("loki_label_value_enumeration_forbidden"));

    let ok_tempo = OssQueryRequest {
        backend_kind: String::from("tempo"),
        pinned_origin: String::from("https://tempo.corp.example"),
        query: String::from("{ resource.service.name = \"payments\" }"),
        is_source_classified: true,
        range_secs: None,
        step_secs: None,
        limit: Some(25),
        enumerate_loki_label_values: false,
        dry_run: true,
    };
    let r3 = evaluate_oss_query_plan(&st, &ok_tempo).await;
    assert_eq!(r3["allowed"], json!(true));
    assert_eq!(r3["outcome_code"], json!("oss_dry_run_validated"));
}

#[tokio::test]
async fn guarded_adhoc_handles_warming_up_classic_appinsights_and_mode_union() {
    let st = test_wave23_state();
    let now = current_unix_secs();
    let warm_req = GuardedAdhocQueryRequest {
        workspace_id: Some(String::from("11111111-1111-1111-1111-111111111111")),
        workspace_arm_id: Some(String::from(
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.OperationalInsights/workspaces/law-1",
        )),
        resource_arm_id: None,
        classic_app_insights_id: None,
        table_name: String::from("AppRequests"),
        kql: String::from("AppRequests | where TimeGenerated >= ago(30m) | project TimeGenerated, ResultCode | take 20"),
        lookback_minutes: Some(30),
        diagnostic_configured_at_epoch_secs: Some(now - 600),
        table_materialized: Some(false),
        legacy_diagnostics_present: false,
        dedicated_table_present: false,
        dry_run: true,
    };
    let w = evaluate_guarded_adhoc_query(&st, "reader-1", &warm_req).await;
    assert_eq!(w["outcome_code"], json!("diagnostic_warming_up"));

    let classic_req = GuardedAdhocQueryRequest {
        classic_app_insights_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
        resource_arm_id: Some(String::from(
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Insights/components/appi-1",
        )),
        diagnostic_configured_at_epoch_secs: None,
        ..warm_req.clone()
    };
    let c = evaluate_guarded_adhoc_query(&st, "reader-1", &classic_req).await;
    assert_eq!(c["outcome_code"], json!("classic_app_insights_validated"));
    assert_eq!(c["classic_table"], json!("requests"));

    // Classic App Insights without canonical resource_arm_id fails closed
    let classic_no_arm = GuardedAdhocQueryRequest {
        classic_app_insights_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
        resource_arm_id: None,
        diagnostic_configured_at_epoch_secs: None,
        ..warm_req.clone()
    };
    let c_bad = evaluate_guarded_adhoc_query(&st, "reader-1", &classic_no_arm).await;
    assert_eq!(c_bad["outcome_code"], json!("classic_app_insights_resource_arm_required"));

    let ok_req = GuardedAdhocQueryRequest {
        diagnostic_configured_at_epoch_secs: None,
        legacy_diagnostics_present: true,
        dedicated_table_present: true,
        ..warm_req
    };
    let ok = evaluate_guarded_adhoc_query(&st, "reader-1", &ok_req).await;
    assert_eq!(ok["outcome_code"], json!("guarded_adhoc_dry_run_validated"));
    assert_eq!(
        ok["mode_transition_union_hint"],
        json!("union isfuzzy=true AzureDiagnostics, AppRequests")
    );
}
