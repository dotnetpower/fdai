// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::*;
use crate::repos::test_graph::TestGraph;

fn found(id: &str, image: &str) -> Value {
    let mut issue = json!({ "issue_id": id, "fingerprint": id, "image_target": image });
    super::super::image_results::own_identity(&mut issue);
    issue
}

fn decision(id: &str, issue: &str, what: &str, at: &str) -> (String, Value) {
    (issue.into(), json!({ "adjudication_id": id, "issue_id": issue, "decision": what, "created_at": at, "expired": false }))
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_earlier_decision_continues_only_for_the_one_image_it_was_about() {
    let graph = TestGraph::create("earlier_decisions", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE code_security_adjudication (adjudication_id text, issue_id text, created_at timestamptz); \
             CREATE TABLE code_security_scan_run (coverage_receipt jsonb, issues_json jsonb, started_at timestamptz); \
             INSERT INTO code_security_adjudication VALUES ('ed-1', 'CS-SCA-1', NOW()), ('ed-2', 'CS-SCA-2', NOW()), \
               ('ed-3', 'CS-SCA-3', NOW()), ('ed-4', 'CS-SCA-4', NOW()), ('ed-5', 'CS-SCA-5', NOW()); \
             INSERT INTO code_security_scan_run VALUES \
               ('{\"image_target\": \"a:1\"}', '[{\"issue_id\": \"CS-SCA-1\"}, {\"issue_id\": \"CS-SCA-2\"}, \
                 {\"issue_id\": \"CS-SCA-4\"}, {\"issue_id\": \"CS-SCA-5\"}]', NOW() - INTERVAL '2 days'), \
               ('{\"image_target\": \"a:1\"}', '[{\"issue_id\": \"CS-SCA-1\"}]', NOW() - INTERVAL '1 day'), \
               ('{\"image_target\": \"b:1\"}', '[{\"issue_id\": \"CS-SCA-2\"}]', NOW() - INTERVAL '3 days'), \
               ('{\"image_target\": \"b:1\"}', '[{\"issue_id\": \"CS-SCA-1\"}]', NOW() + INTERVAL '1 day')",
        )
        .await;
    let mut issues = vec![
        found("CS-SCA-1", "a:1"), found("CS-SCA-1", "b:1"), found("CS-SCA-2", "a:1"), found("CS-SCA-2", "b:1"),
        found("CS-SCA-3", "a:1"), found("CS-SCA-4", "a:1"), found("CS-SCA-5", "a:1"),
        json!({ "issue_id": "CS-SAST-1" }),
    ];
    let own = |issue: &Value| issue["issue_id"].as_str().unwrap_or("").to_string();
    let decided_again = own(&issues[6]);
    let mut decisions = BTreeMap::from([
        decision("ed-1", "CS-SCA-1", "accepted_risk", "2026-01-01"),
        decision("ed-2", "CS-SCA-2", "accepted_risk", "2026-01-01"),
        decision("ed-3", "CS-SCA-3", "false_positive", "2026-01-01"),
        decision("ed-4", "CS-SCA-4", "risk_acceptance_requested", "2026-01-01"),
        decision("ed-5", "CS-SCA-5", "accepted_risk", "2026-01-01"),
        decision("own", &decided_again, "open", "2026-02-01"),
    ]);
    let counts = apply(&graph.db, &mut issues, &mut decisions).await;
    graph.remove().await;

    let state = |at: usize| decisions.get(&own(&issues[at])).map_or("open", |d| d["decision"].as_str().unwrap_or(""));
    assert_eq!(state(0), "accepted_risk", "only this image had it when the decision was made");
    assert_eq!((state(1), &issues[1]["earlier_decision"]["continues"]), ("open", &json!(false)), "found later in another image");
    assert_eq!((state(2), state(3)), ("open", "open"), "two images had it");
    assert_eq!(state(4), "open", "no scan shows which image it was");
    assert_eq!((state(5), &issues[5]["earlier_decision"]["about_this_image"]), ("open", &json!(true)), "a request waits for nobody");
    assert_eq!((state(6), &issues[6]["earlier_decision"]), ("open", &Value::Null), "a newer decision wins");
    assert!((1..6).all(|at| issues[at]["earlier_decision"]["adjudication_id"].is_string()));
    assert_eq!(counts.values().filter(|counts| **counts).count(), 1);
    assert!(counts["CS-SCA-1"] && issues[7].get("earlier_decision").is_none());
}
