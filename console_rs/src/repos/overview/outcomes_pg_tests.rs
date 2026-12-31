// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks on PostgreSQL that the outcomes answer holds every rule, its violated resources and its own way of acting.

use super::*;
use crate::repos::test_graph::TestGraph;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn every_rule_keeps_its_own_resources_and_way_of_acting() {
    let graph = TestGraph::create("outcomes", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE audit_log (correlation_id text, entry jsonb, created_at timestamptz, \
               action_kind text, mode text); \
             CREATE TABLE state_kv (key text, value jsonb, updated_at timestamptz); \
             CREATE TABLE operational_state_transition_coverage (state_type text, complete boolean, \
               recorded_at timestamptz); \
             CREATE TABLE cost_governance_analytics_run_receipt (recorded_at timestamptz, status text); \
             CREATE TABLE llm_invocation (occurred_at timestamptz); \
             CREATE TABLE operator_incident_projection (correlation_id text, last_seq bigint, valid_to_seq bigint, \
               projected_state text, canonical_opened_at text, history jsonb); \
             INSERT INTO operator_incident_projection \
               SELECT id, 1, NULL, state, to_char((now() - took) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                 jsonb_build_array(jsonb_build_object('entry', jsonb_build_object('resource_ref', 'resource:scope-1/vm-1')), \
                   jsonb_build_object('created_at', now(), 'entry', jsonb_build_object('to_state', last_step))) \
               FROM (VALUES ('one', 'resolved', interval '1 hour', 'resolved'), ('two', 'closed', '3 hours', 'resolved'), \
                 ('finding', 'closed', '9 hours', 'closed'), ('open', 'open', '9 hours', 'open')) v(id, state, took, last_step); \
             INSERT INTO llm_invocation VALUES (now()); \
             INSERT INTO audit_log VALUES \
               ('event-1', '{\"tier\":\"t0\"}', now(), 'control_loop.t0_evaluate', 'shadow'), \
               ('event-1', '{\"tier\":\"t0\"}', now(), 'control_loop.compliant', 'shadow'), \
               ('event-2', '{\"rule_id\":\"test.rule-03.required\"}', now(), 'action.executed', 'enforce'); \
             INSERT INTO state_kv \
               SELECT format('baseline-evaluation:outcomes:%s:%s', r, n), \
                 jsonb_build_object('rule_ref', format('test.rule-%s.required', lpad(r::text, 2, '0')), \
                   'resource_ref', format('resource:scope-1/vm-%s', n), 'evaluated_at', '2026-11-04T00:00:00Z', \
                   'outcome', CASE WHEN n = 1 THEN 'violated' WHEN n = 2 THEN 'compliant' ELSE 'abstained' END), \
                 now() \
               FROM generate_series(1, 40) r, generate_series(1, 3) n",
        )
        .await;
    let answer = fetch_outcomes(&graph.db, "30d", "auto-resolution", "all").await;
    let other = subscription_scope_hash("sample-subscription-b");
    graph
        .run(&format!(
            "INSERT INTO state_kv VALUES ('baseline-evaluation:outcomes:1:other', jsonb_build_object( \
               'rule_ref', 'test.rule-01.required', 'resource_ref', 'resource:{other}/vm-9', 'outcome', 'violated'), now()); \
             INSERT INTO audit_log VALUES ('event-3', '{{\"resource_ref\":\"{other}/vm-9\"}}', now(), 'hil.requested', 'shadow')"
        ))
        .await;
    let one = fetch_outcomes(&graph.db, "30d", "auto-resolution", "sample-subscription-b").await;
    let empty = fetch_outcomes(&graph.db, "30d", "auto-resolution", "sample-subscription-c").await;
    graph.remove().await;

    let rows = one["data"]["rule_outcomes"].as_array().unwrap_or_else(|| panic!("{one}"));
    assert_eq!(rows.len(), 1, "only the rules of the picked subscription: {one}");
    assert_eq!(rows[0]["violated_resources"], json!([format!("resource:{other}/vm-9")]), "{one}");
    assert_eq!((&one["data"]["event_count"], &one["data"]["hil_requested"]), (&json!(1), &json!(1)), "{one}");
    assert_eq!(empty["data"]["rule_outcomes"], json!([]), "{empty}");

    // Two incidents recovered after one and three hours. The finding and the open one have no recovery.
    let auto = &answer["data"]["autonomy"];
    assert_eq!(auto["recovered_incidents"], 2, "{auto}");
    assert!((7_199..=7_201).contains(&auto["mttr_seconds"].as_i64().unwrap_or(0)), "{auto}");
    assert_eq!(answer["data"]["metric_states"]["mttr"], "measured");
    assert_eq!(one["data"]["metric_states"]["mttr"], "not-measured", "no incident there");

    let data = &answer["data"];
    let rules: Vec<&Value> = data["rule_outcomes"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"))
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|id| id.starts_with("test.")))
        .collect();
    assert_eq!(rules.len(), 40, "no rule is left out: {data}");
    for rule in &rules {
        assert_eq!(rule["violated"], 1, "{rule}");
        assert_eq!(rule["evaluated"], 3, "{rule}");
        assert_eq!(rule["violated_resources"], json!(["resource:scope-1/vm-1"]), "{rule}");
        let acts = rule["id"] == "test.rule-03.required";
        assert_eq!(rule["auth"], if acts { "approval" } else { "observe" }, "{rule}");
    }
    assert_eq!(data["baseline_summary"]["violated"], 40, "{data}");

    // One event with two records was settled by rules, and one model call was made.
    let without_ai = data["rule_outcomes"]
        .as_array()
        .and_then(|all| all.iter().find(|r| r["id"] == "llm-cost:t0-deterministic-bypass"))
        .unwrap_or_else(|| panic!("{data}"));
    assert_eq!(without_ai["evaluated"], 2, "{without_ai}");
    assert_eq!(without_ai["compliant"], 1, "{without_ai}");
}
