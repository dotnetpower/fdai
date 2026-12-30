// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn test_state() -> TelemetryGatewayState {
    let mut approved_subscriptions = BTreeSet::new();
    approved_subscriptions.insert(String::from("sub-1"));
    let mut authorized_resource_groups = BTreeSet::new();
    authorized_resource_groups.insert(String::from("rg-app"));
    TelemetryGatewayState::new(TelemetryGatewayConfig {
        database_url: None,
        policy_revision: String::from(POLICY_REVISION_DEFAULT),
        role_assignment_etag: String::from("etag-1"),
        envelope: AuthorizedScopeEnvelope {
            tenant_id: String::from("tenant-1"),
            approved_subscriptions,
            authorized_resource_groups,
            enrolled_oss_origins: BTreeSet::new(),
        },
        default_workspace_id: Some(String::from("11111111-1111-1111-1111-111111111111")),
    })
}

#[tokio::test]
async fn gateway_blocks_unclassified_custom_tables_even_if_caller_spoofs_catalog_known() {
    let st = test_state();
    let req = TelemetryQueryRequest {
        query_mode: String::from("schema_ast"),
        workspace_id: None,
        workspace_arm_id: Some(String::from(
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.OperationalInsights/workspaces/law-1",
        )),
        resource_arm_id: None,
        table_name: String::from("CustomerPiiEvents_CL"),
        // Attacker tries to spoof is_catalog_known=true and omit column_names:
        is_catalog_known: true,
        plan_tier: None,
        lookback_minutes: Some(30),
        project_columns: Vec::new(),
        aggregate_by_dimensions: Vec::new(),
        time_bin_minutes: None,
        limit_rows: Some(20),
        resource_tags: BTreeMap::new(),
        column_names: Vec::new(),
        workspace_requires_workspace_permissions: false,
        incident_id: None,
        investigation_l2_query_index: 0,
        dry_run: true,
    };
    let resp = execute_governed_query(&st, "reader-alice", &req).await;
    assert_eq!(resp.privacy_level, "L3");
    assert_eq!(resp.outcome_code, "governance_restricted_pii");
    assert!(resp.compiled_kql.is_none());

    let mut adhoc = req.clone();
    adhoc.query_mode = String::from("guarded_adhoc");
    let resp2 = execute_governed_query(&st, "reader-alice", &adhoc).await;
    assert_eq!(resp2.outcome_code, "guarded_adhoc_deferred_to_wave3");
    assert_ne!(resp.receipt_id, resp2.receipt_id);
}

#[tokio::test]
async fn gateway_routes_cross_rg_workspace_to_resource_centric_and_enforces_server_l2_budget() {
    let st = test_state();
    let req = TelemetryQueryRequest {
        query_mode: String::from("schema_ast"),
        workspace_id: Some(String::from("22222222-2222-2222-2222-222222222222")),
        workspace_arm_id: Some(String::from(
            "/subscriptions/sub-1/resourceGroups/rg-shared-logging/providers/Microsoft.OperationalInsights/workspaces/law-central",
        )),
        resource_arm_id: Some(String::from(
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Web/sites/app1",
        )),
        table_name: String::from("AppExceptions"),
        is_catalog_known: true,
        plan_tier: Some(String::from("Analytics")),
        lookback_minutes: Some(30),
        project_columns: vec![String::from("TimeGenerated"), String::from("ExceptionType")],
        aggregate_by_dimensions: Vec::new(),
        time_bin_minutes: None,
        limit_rows: Some(50),
        resource_tags: BTreeMap::new(),
        column_names: Vec::new(),
        workspace_requires_workspace_permissions: false,
        incident_id: None,
        investigation_l2_query_index: 0,
        dry_run: true,
    };
    let resp = execute_governed_query(&st, "reader-alice", &req).await;
    assert_eq!(resp.backend, "azure_resource_centric_logs");
    assert_eq!(resp.privacy_level, "L1");
    assert_eq!(resp.outcome_code, "dry_run_validated");
    assert!(resp
        .compiled_kql
        .as_deref()
        .is_some_and(|q| q.contains("| project TimeGenerated, ExceptionType")));

    // Server-side L2 budget blocks 5th query even when caller rotates incident_id every time!
    let mut l2_tags = BTreeMap::new();
    l2_tags.insert(String::from("fdai-log-access"), String::from("aggregate-only"));
    let mut l2_req = req.clone();
    l2_req.resource_tags = l2_tags;
    l2_req.aggregate_by_dimensions = vec![String::from("SeverityLevel")];
    l2_req.time_bin_minutes = Some(5);
    for i in 0..4 {
        l2_req.incident_id = Some(format!("rotating-inc-{i}"));
        let ok_r = execute_governed_query(&st, "reader-bob", &l2_req).await;
        assert_eq!(ok_r.outcome_code, "dry_run_validated");
    }
    l2_req.incident_id = Some(String::from("rotating-inc-99"));
    let blocked = execute_governed_query(&st, "reader-bob", &l2_req).await;
    assert_eq!(blocked.outcome_code, "l2_differencing_query_budget_exceeded");
}

#[test]
fn sanitize_rows_drops_undersized_l2_cohorts_applies_l1_hmac_and_routes_private_keys_to_hil() {
    let key = b"test-ephemeral-hmac-key-32-bytes";
    let l2_payload = json!({
        "tables": [{
            "columns": [{"name": "cohort_count"}, {"name": "ResultCode"}],
            "rows": [[2, "500"], [19, "200"]]
        }]
    });
    let (rows, _, suppressed_any, unred) =
        sanitize_log_analytics_rows(&l2_payload, PrivacyAccessLevel::L2AggregateOnly, key);
    assert!(!unred);
    assert!(suppressed_any);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["cohort"], json!("200"));
    assert_eq!(rows[0]["count"], json!(19));

    // L1 pseudonymizes OperationId with session HMAC
    let l1_payload = json!({
        "tables": [{
            "columns": [{"name": "OperationId"}, {"name": "ResultCode"}],
            "rows": [["op-12345", "500"]]
        }]
    });
    let (l1_rows, _, _, l1_unred) =
        sanitize_log_analytics_rows(&l1_payload, PrivacyAccessLevel::L1PositiveProjection, key);
    assert!(!l1_unred);
    assert!(l1_rows[0]["OperationId"].as_str().unwrap_or("").starts_with("hmac:"));

    let key_payload = json!({
        "tables": [{
            "columns": [{"name": "Message"}],
            "rows": [["-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----"]]
        }]
    });
    let (_, redactions, _, key_unred) =
        sanitize_log_analytics_rows(&key_payload, PrivacyAccessLevel::L0AllowFull, key);
    assert!(redactions >= 1);
    assert!(key_unred);
}
