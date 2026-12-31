// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks on PostgreSQL that the cost and control answers count each cost, change and rule once.

use super::*;
use crate::repos::test_graph::TestGraph;

const TABLES: &str = "CREATE TABLE audit_log (seq bigserial, correlation_id text, entry jsonb, \
       created_at timestamptz DEFAULT now(), action_kind text, mode text); \
     CREATE TABLE state_kv (key text, value jsonb, updated_at timestamptz DEFAULT now()); \
     CREATE TABLE agent_state (agent text, key text, value jsonb); \
     CREATE TABLE cost_observation (observation_id text, amount numeric); \
     CREATE TABLE cost_observation_current (observation_id text, scope_id text, service_id text, \
       currency text, event_day date, recorded_at timestamptz DEFAULT now()); \
     CREATE TABLE cost_governance_settlement (terminal boolean, rollback_request_id text); \
     CREATE TABLE cost_governance_analytics_run_receipt (run_id text, package_id text, scope_id text, \
       venue text, status text, observation_count bigint, trend_point_count bigint, budget_count bigint, \
       recommendation_count bigint, utilization_count bigint, failure_reason text, recorded_at timestamptz);";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn costs_are_added_once_and_stop_at_the_last_final_day() {
    let graph = TestGraph::create("costs", &[], &[]).await;
    graph.run(TABLES).await;
    // Forty days of two services in two subscriptions. The last of them is two days ago, and the
    // two days after it are not final. One old amount is no longer valid.
    graph
        .run(
            "INSERT INTO cost_observation_current \
               SELECT format('%s-%s', s, d), CASE s WHEN 1 THEN 'scope-a' ELSE 'scope-b' END, \
                 CASE s WHEN 1 THEN 'Virtual Machines' ELSE 'Storage' END, 'USD', \
                 (now() AT TIME ZONE 'UTC')::date - d \
               FROM generate_series(1, 2) s, generate_series(0, 39) d; \
             INSERT INTO cost_observation \
               SELECT observation_id, CASE scope_id WHEN 'scope-a' THEN 3 ELSE 1 END FROM cost_observation_current; \
             INSERT INTO cost_observation VALUES ('replaced', 5000); \
             INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('scope-a', 'Resource', '{\"type\":\"subscription\",\"name\":\"sample-a\"}'), \
               ('scope-a/resource-group/RG-One/providers/x/y/1', 'Resource', '{}'), \
               ('scope-a/resource-group/rg-one/providers/x/y/2', 'Resource', '{}'); \
             INSERT INTO audit_log (entry, action_kind) \
               SELECT jsonb_build_object('scope', 'scope-a', 'service', 'Virtual Machines', 'day', d, 'amount', 9), \
                 'agent.cost-anomaly' FROM generate_series(1, 3) d; \
             INSERT INTO state_kv VALUES ('agents:budget:scope-a|USD', '{\"monthly\":\"100\"}');",
        )
        .await;
    let all = fetch_cost_governance(&graph.db, "overview", "all").await;
    let one = fetch_cost_governance(&graph.db, "overview", "scope-a").await;
    graph.remove().await;

    let spend = &all["data"]["spend"];
    let days = spend["month_days"].as_f64().unwrap_or_else(|| panic!("{all}"));
    assert_eq!(spend["month"], 4.0 * days, "{spend}");
    assert_eq!(spend["total"], 160.0, "{spend}");
    assert_eq!(spend["last_7_days"], 28.0, "{spend}");
    assert_eq!(spend["previous_7_days"], 28.0, "{spend}");
    assert_eq!(spend["month_expected"], 4.0 * spend["days_in_month"].as_f64().unwrap(), "{spend}");
    let open = spend["daily"].as_array().unwrap().iter().filter(|d| d["incomplete"] == true).count();
    assert_eq!(open, 2, "{spend}");

    let data = &all["data"];
    assert_eq!(data["anomalies"]["total"], 3, "{data}");
    assert_eq!(data["anomalies"]["places"], 1, "three days of one service are one thing to look at");
    assert_eq!(data["inventory_groups"].as_array().map(Vec::len), Some(1), "{data}");
    assert_eq!(data["inventory_groups"][0]["resource_count"], 2, "{data}");
    assert!(data["summary"]["verified_savings"].is_null(), "a saving nobody measured is not zero");
    let budget = |name: &str| {
        spend["scopes"].as_array().unwrap().iter().find(|s| s["id"] == name).unwrap()["budget"].clone()
    };
    assert_eq!(budget("scope-a"), 100.0);
    assert!(budget("scope-b").is_null());

    let spend = &one["data"]["spend"];
    assert_eq!(spend["month"], 3.0 * days, "{spend}");
    assert_eq!(spend["service_count"], 1, "{spend}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_proposal_is_counted_once_and_a_rule_without_a_case_has_no_share() {
    let graph = TestGraph::create("control", &[], &[]).await;
    graph.run(TABLES).await;
    let step = |run: &str, state: &str, more: &str| {
        format!(
            "('{{\"run_id\":\"{run}\",\"action_type\":\"remediate.tag-add\",\"route\":\"hil\"{more}}}', \
             'agent.action_run.{state}', 'shadow')"
        )
    };
    let waiting = [
        step("run-1", "proposed", ""),
        step("run-1", "awaiting_approval", ""),
        step("run-2", "awaiting_approval", ""),
        "('{\"run_id\":\"run-1\",\"action_type\":\"remediate.tag-add\",\"state\":\"prepared\"}', 'agent.rollback', 'shadow')".into(),
        "('{\"run_id\":\"run-2\",\"action_type\":\"remediate.tag-add\",\"state\":\"missing\"}', 'agent.rollback', 'shadow')".into(),
    ];
    graph
        .run(&format!("INSERT INTO audit_log (entry, action_kind, mode) VALUES {}", waiting.join(", ")))
        .await;
    // The actor of one of two recent changes is known. An old change does not count.
    graph
        .run(
            "INSERT INTO ontology_resource (id, object_type, properties) \
             SELECT 'change-' || n, 'Change', jsonb_build_object('change_kind', 'arm.update', 'change_type', 'Update', 'actor_ref', actor, \
               'effective_at', to_char((now() - ago) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
             FROM (VALUES (1, 'sample-user', interval '1 day'), (2, 'Unspecified', '2 days'), (3, 'unknown', '60 days')) v(n, actor, ago)",
        )
        .await;
    let before = fetch_control_assurance(&graph.db, "all").await;
    // One of two changes ran with an approval and had its effect confirmed.
    let ran = [
        step("run-3", "executing", ",\"approver\":\"sample-user\",\"impact\":{\"resources\":1}"),
        step("run-3", "succeeded", ""),
        step("run-4", "executing", ""),
    ];
    graph
        .run(&format!("INSERT INTO audit_log (entry, action_kind, mode) VALUES {}", ran.join(", ")))
        .await;
    let after = fetch_control_assurance(&graph.db, "all").await;
    // One more change waits in another subscription, and one rule is broken there.
    let other = subscription_scope_hash("sample-subscription-b");
    graph
        .run(&format!(
            "INSERT INTO audit_log (entry, action_kind, mode) VALUES {}; \
             INSERT INTO state_kv VALUES ('baseline-evaluation:outcomes:1', \
               '{{\"resource_ref\":\"resource:{other}/vm-9\",\"outcome\":\"violated\"}}')",
            step("run-5", "awaiting_approval", &format!(",\"resource_ref\":\"{other}/vm-9\""))
        ))
        .await;
    let one = fetch_control_assurance(&graph.db, "sample-subscription-b").await;
    graph.remove().await;

    let guard = |answer: &Value, code: &str| {
        answer["data"]["guards"]
            .as_array()
            .and_then(|all| all.iter().find(|g| g["code"] == code))
            .unwrap_or_else(|| panic!("{answer}"))
            .clone()
    };
    let picked = &one["data"];
    assert_eq!((&picked["control_path"]["total"], &picked["control_path"]["sent"]), (&json!(1), &json!(0)), "{one}");
    assert_eq!(picked["maturity"]["total_events"], 1, "{one}");
    assert_eq!(picked["intervention_signals"]["baseline_violated"], 1, "{one}");
    assert_eq!(picked["undo"]["total"], 0, "{one}");

    let path = &before["data"]["control_path"];
    assert_eq!((&path["total"], &path["approval"], &path["sent"]), (&json!(2), &json!(2), &json!(0)), "{path}");
    assert_eq!(path["states"], json!([{"state": "awaiting_approval", "count": 2}]), "{path}");
    assert_eq!(before["data"]["undo"]["prepared"], 1, "{before}");
    assert_eq!(guard(&before, "rollback_rehearsal_guard")["value_pct"], 50.0);
    assert_eq!(guard(&before, "unattributed_effect_guard")["value_pct"], 50.0, "{before}");
    assert!(guard(&one, "unattributed_effect_guard")["value_pct"].is_null(), "nothing changed there: {one}");
    for code in ["policy_escape_zero_guard", "effect_verification_guard", "blast_radius_limit_guard"] {
        let empty = guard(&before, code);
        assert!(empty["value_pct"].is_null(), "{empty}");
        assert_eq!(empty["measurement"], "no-case", "{empty}");
        let judged = guard(&after, code);
        assert_eq!(judged["value_pct"], 50.0, "{judged}");
    }
}
