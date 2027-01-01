// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::access_gate::PrivateDataViewer;
use crate::repos::test_graph::TestGraph;

#[test]
fn a_model_without_a_known_price_has_no_cost() {
    assert_eq!(known_cost_usd("gpt-4o", 1_000_000, 100_000), Some(3.5));
    assert_eq!(known_cost_usd("my-deployment", 1_000, 1_000), None);
    assert_eq!((origin_of("check-1"), origin_of("investigation-1"), origin_of("s-check-1")), ("check", "investigation", "person"));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn each_person_sees_the_own_conversations_with_what_they_used() {
    let graph = TestGraph::create("chat_usage", &[], &[]).await;
    let question = |id: &str, by: &str, session: &str, rest: &str| {
        format!(
            "('chat:question:{id}', '{{\"request_id\": \"{id}\", \"asked_by\": \"{by}\", \"session_id\": \"{session}\", \
             \"asked_at\": \"2027-01-01T00:00:0{}Z\", \"question\": \"q {id}\"{rest}}}'::jsonb, now())",
            id.len()
        )
    };
    let rows = [
        question("a", "ann", "s1", r#", "answered": true, "verification": "v_claim_passed", "read": [{"source": "screen", "total": 1}, {"source": "cost", "total": 0}]"#),
        question("aa", "ann", "check-1", r#", "answered": true, "measured": {"replaced_by_records": true}, "read": null"#),
        question("b", "bob", "s2", r#", "answered": false"#),
        question("bbb", "local-console", "s3", r#", "answered": true"#),
        String::from("('chat:session:s1', '{\"title\": \"비용\"}'::jsonb, now())"),
        String::from("('chat:session:check-1', '{\"title\": \"x\", \"deleted\": true}'::jsonb, now())"),
        String::from("('chat:feedback:a:ann', '{\"request_id\": \"a\", \"vote\": \"down\"}'::jsonb, now())"),
    ];
    graph
        .run(&format!(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); INSERT INTO state_kv VALUES {}; \
             CREATE TABLE llm_invocation (occurred_at timestamptz, correlation_id text, model_key text, prompt_tokens bigint, completion_tokens bigint, usage_scope text); \
             INSERT INTO llm_invocation VALUES (now(), 'a', 'gpt-4o', 1000, 100, 'operator_chat'), (now(), 'a', 'odd', 5, 5, 'operator_chat'), \
               (now(), 'aa', 'gpt-4o', 10, 1, 'operator_chat'), (now(), 'check-1', 'gpt-4o', 20, 2, 'operator_chat'), \
               (now(), 'b', 'gpt-4o', 7, 7, 'operator_chat'), (now(), 'a', 'gpt-4o', 9, 9, 'control_plane')",
            rows.join(", ")
        ))
        .await;
    let ann = PrivateDataViewer::signed_in("ann", false);
    let asked = questions(&graph.db, &ann).await.expect("questions");
    let calls = used(&graph.db, &ann).await.expect("calls");
    let owner = questions(&graph.db, &PrivateDataViewer::signed_in("root", true)).await.expect("questions");
    let all = questions(&graph.db, &PrivateDataViewer::default()).await.expect("questions");
    graph.remove().await;

    assert_eq!(asked.len(), 2, "{asked:?}");
    let (first, second) = (&asked[0], &asked[1]);
    assert_eq!((first.title.as_deref(), first.down, first.is_checked, first.is_empty, first.is_replaced), (Some("비용"), 1, true, true, false));
    assert_eq!((second.title.as_deref(), second.is_checked, second.is_empty, second.is_replaced), (None, false, false, true));
    assert_eq!(calls.keys().collect::<Vec<_>>(), ["check-1", "s1"]);
    let s1 = calls["s1"];
    assert_eq!((s1.calls, s1.input, s1.output, s1.unpriced), (2, 1005, 105, 1));
    assert!((s1.cost_usd - 0.0035).abs() < 1e-12, "{s1:?}");
    assert_eq!((calls["check-1"].calls, calls["check-1"].input), (2, 30), "the comparison of two runs counts too");
    assert_eq!(owner.iter().map(|q| q.session.as_str()).collect::<Vec<_>>(), ["s3"], "an Owner does not see the questions of others");
    assert_eq!(all.len(), 4);
}
