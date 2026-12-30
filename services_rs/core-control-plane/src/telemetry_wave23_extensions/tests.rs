// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

#[test]
fn nobody_decides_their_own_request_and_no_setting_changes_that() {
    let request = |expires| PendingL4Request {
        requested_by: String::from("Person-A"),
        terms: serde_json::from_value(json!({
            "scope_arm_id": "/x", "table_name": "SecurityEvent", "reason": "investigation",
            "ttl_seconds": 300
        }))
        .expect("terms"),
        expires_at_epoch_secs: expires,
    };
    let mut waiting = BTreeMap::from([
        (String::from("open"), request(100)),
        (String::from("late"), request(50)),
    ]);
    std::env::set_var("FDAI_SINGLE_OPERATOR_PROFILE", "true");
    let own = take_l4_request(&mut waiting, "open", " person-a ", 60).expect_err("own request");
    assert_eq!(own, (StatusCode::FORBIDDEN, "l4_independent_approval_required_no_self_approval"));
    let late = take_l4_request(&mut waiting, "late", "person-b", 60).expect_err("too late");
    assert_eq!(late.0, StatusCode::NOT_FOUND);
    let taken = take_l4_request(&mut waiting, "open", "person-b", 60).expect("another person");
    assert_eq!(taken.requested_by, "Person-A");
    assert!(take_l4_request(&mut waiting, "open", "person-b", 60).is_err(), "it is used once");
}

const KEY: &str = "a-test-key-that-is-long-enough-for-the-check";

/// Calls a route as a signed-in Owner, and returns the status and the answer.
async fn call_as(app: &Router, person: &str, path: &str, body: Value) -> (u16, Value) {
    use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
    use fdai_http_runtime::hyper::service::Service as _;
    use fdai_http_runtime::hyper_util::service::TowerToHyperService;
    let principal = json!({"auth_typ": "aad", "claims": [
        {"typ": "oid", "val": person}, {"typ": "roles", "val": "Owner"}
    ]});
    let encoded = STANDARD.encode(principal.to_string());
    let token = fdai_http_runtime::auth::mint_easy_auth_assertion_jwt(KEY, &encoded, None, None, None);
    let request = Request::builder()
        .method("POST")
        .uri(format!("/internal/telemetry/{path}"))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {}", token.expect("token")))
        .body(fdai_http_runtime::axum::body::Body::from(body.to_string()))
        .expect("request");
    let answer = TowerToHyperService::new(app.clone()).call(request).await.expect("answer");
    let status = answer.status().as_u16();
    let bytes = answer.into_body().collect().await.expect("body").to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
#[ignore = "needs FDAI_VALIDATION_DATABASE_URL"]
async fn one_person_can_neither_open_an_emergency_session_nor_promote_a_recipe_alone() {
    crate::test_database::with_test_database(|db| async move {
        for (name, value) in [
            ("FDAI_ENTRA_TENANT_ID", "00000000-0000-0000-0000-000000000000"),
            ("FDAI_API_AUDIENCE", "api://test"),
            ("FDAI_EASY_AUTH_ASSERTION_KEY", KEY),
            ("FDAI_SINGLE_OPERATOR_PROFILE", "true"),
        ] {
            std::env::set_var(name, value);
        }
        let mut config = test_wave23_state().gateway.config().clone();
        config.database_url = Some(db.dsn.clone());
        let app = build_telemetry_wave23_routes(TelemetryGatewayState::new(config));
        let scope = "/subscriptions/sub-1/resourceGroups/rg-app/providers/\
                     Microsoft.OperationalInsights/workspaces/w1";
        let terms = json!({"scope_arm_id": scope, "table_name": "SecurityEvent",
            "reason": "an open investigation", "ttl_seconds": 300});

        // The former body named any other person as the one who asked.
        let mut invented = terms.clone();
        invented["requester_principal"] = json!("somebody-else");
        assert_eq!(call_as(&app, "person-a", "breakglass/open", invented).await.0, 422);

        let (status, asked) = call_as(&app, "person-a", "breakglass/request", terms).await;
        assert_eq!((status, &asked["requested_by"]), (202, &json!("person-a")), "{asked}");
        let open = json!({"request_id": asked["request_id"]});
        let (status, answer) = call_as(&app, "person-a", "breakglass/open", open.clone()).await;
        assert_eq!(status, 403);
        assert_eq!(answer["error"], "l4_independent_approval_required_no_self_approval");
        let audit = "SELECT count(*) FROM telemetry_l4_breakglass_audit";
        assert_eq!(db.scalar(audit).await, "0");

        let (status, session) = call_as(&app, "person-b", "breakglass/open", open.clone()).await;
        assert_eq!(status, 200, "{session}");
        let people = db.query("SELECT principal_id, approved_by FROM telemetry_l4_breakglass_audit").await;
        assert_eq!(people, [["person-a", "person-b"]]);
        assert_eq!(call_as(&app, "person-b", "breakglass/open", open).await.0, 404);
        let view = json!({"session_id": session["session_id"], "scope_arm_id": scope,
            "table_name": "SecurityEvent"});
        assert_eq!(call_as(&app, "person-b", "breakglass/query", view.clone()).await.0, 403);
        assert_eq!(call_as(&app, "person-a", "breakglass/query", view).await.0, 200);

        db.query("INSERT INTO telemetry_recipe_candidate (candidate_id, tenant_id, workspace_id, \
            table_name, parameterized_template, approved_columns_json, backtest_samples, proposed_by) VALUES \
            ('c-1', 'tenant-1', 'w1', 'AppRequests', 'AppRequests | take 5', '[\"Name\"]', 5000, 'Person-A')").await;
        let promote = json!({"candidate_id": "c-1", "promotion_event_id": "evt-20261227-0001"});
        let (status, answer) = call_as(&app, "person-a", "catalog/promote", promote.clone()).await;
        assert_eq!(status, 403);
        assert_eq!(answer["error"], "promotion_independent_approver_required_no_self_promotion");
        let mode = "SELECT autonomy_mode FROM telemetry_recipe_candidate";
        assert_eq!(db.scalar(mode).await, "shadow");
        let (status, answer) = call_as(&app, "person-b", "catalog/promote", promote).await;
        assert_eq!((status, db.scalar(mode).await.as_str()), (200, "promoted"), "{answer}");
    })
    .await;
}
