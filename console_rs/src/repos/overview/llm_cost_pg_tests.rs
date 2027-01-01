// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks on PostgreSQL that model calls without a tier are counted apart from T1 and T2.

use super::*;
use crate::repos::test_graph::TestGraph;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn calls_without_a_tier_are_not_t1_and_stay_in_the_token_trend() {
    let graph = TestGraph::create("llm_cost", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE llm_invocation (occurred_at timestamptz, capability_id text, model_key text, \
               tier text, prompt_tokens bigint, completion_tokens bigint, cost numeric, currency text, \
               usage_scope text, correlation_id text); \
             CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO state_kv VALUES ('chat:question:r1', '{\"session_id\":\"check-1\"}'); \
             CREATE TABLE audit_log (correlation_id text, entry jsonb, created_at timestamptz); \
             INSERT INTO audit_log VALUES \
               ('event-1', '{\"tier\":\"t0\"}', now()), ('event-1', '{\"tier\":\"t0\"}', now()), \
               ('event-2', '{\"tier\":\"t0\"}', now()), ('event-3', '{\"tier\":\"t1\"}', now()), \
               ('event-4', '{\"tier\":\"t0\"}', now() - interval '40 days'); \
             INSERT INTO llm_invocation VALUES \
               (now(), 'chat.intent', 'm', 'auto', 100, 10, NULL, NULL, 'operator_chat', 'r1'), \
               (now(), 't1.embedding', 'e', 'T1', 7, 0, 0.0000006, 'USD', 'control_plane', NULL), \
               (now(), 't2.reasoner', 'r', 'T2', 20, 1, 0, 'USD', 'control_plane', NULL), \
               (now() - interval '40 days', 'chat.intent', 'old', 'auto', 5, 5, 1, 'USD', 'operator_chat', 'r2')",
        )
        .await;
    let answer = fetch_llm_cost(&graph.db, "30d").await;
    graph.remove().await;

    let data = &answer["data"];
    for key in ["t1_invocations", "t2_invocations", "untiered_invocations"] {
        assert_eq!(data[key], 1, "{key}: {data}");
    }
    let bucket = &data["buckets"][0];
    assert_eq!(bucket["t1_tokens"], 7, "{bucket}");
    assert_eq!(bucket["t2_tokens"], 21, "{bucket}");
    assert_eq!(bucket["untiered_tokens"], 110, "{bucket}");
    assert_eq!(data["total_tokens"], 138, "{data}");

    // A call without a price has an unknown cost. A cost below a cent keeps its value.
    let row = |capability: &str| {
        data["models"]
            .as_array()
            .and_then(|rows| rows.iter().find(|m| m["capability_id"] == capability))
            .unwrap_or_else(|| panic!("{capability}: {data}"))
    };
    assert!(row("chat.intent")["cost_total_usd"].is_null(), "{data}");
    assert_eq!(row("chat.intent")["priced_invocations"], 0, "{data}");
    assert_eq!(row("t1.embedding")["cost_total_usd"], 6e-7, "{data}");
    assert_eq!(row("t2.reasoner")["cost_total_usd"], 0.0, "{data}");
    assert_eq!(data["priced_invocations"], 2, "{data}");
    assert_eq!(data["model_invocations"], 3, "{data}");
    assert_eq!(data["total_cost_usd"], 6e-7, "{data}");

    // A question that FDAI asks by itself is apart from the questions of people.
    let scopes: Vec<_> = data["scopes"].as_array().into_iter().flatten().map(|s| (s["usage_scope"].as_str().unwrap_or(""), s["invocations"].as_i64())).collect();
    assert_eq!(scopes, [("control_plane", Some(2)), ("regular_check", Some(1))], "{data}");

    // Several records of one event count once, and records before the period do not count.
    assert_eq!(data["t0_invocations"], 2, "{data}");
}
