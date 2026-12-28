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
               usage_scope text); \
             INSERT INTO llm_invocation VALUES \
               (now(), 'chat.intent', 'm', 'auto', 100, 10, NULL, NULL, 'operator_chat'), \
               (now(), 't1.embedding', 'e', 'T1', 7, 0, 0, 'USD', 'control_plane'), \
               (now(), 't2.reasoner', 'r', 'T2', 20, 1, 0, 'USD', 'control_plane')",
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
}
