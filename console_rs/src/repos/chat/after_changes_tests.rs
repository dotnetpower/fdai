// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::access_gate::PrivateDataViewer;
use crate::repos::test_graph::TestGraph;

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_change_from_the_chat_is_compared_once() {
    let graph = TestGraph::create("after_changes", &[], &[]).await;
    let run = |id: &str, request: &str, state: &str, more: &str| {
        format!("('Thor', 'run:{id}', '{{\"run_id\": \"{id}\", \"correlation_id\": \"{request}\", \"state\": \"{state}\", \"resource_ref\": \"/r/{id}\", \"action_type\": \"ops.x\"{more}}}'::jsonb, now())")
    };
    let made = |id: &str, minutes: u32| format!("('object.action-run', '{{\"run_id\": \"{id}\", \"state\": \"executed\"}}'::jsonb, now() - interval '{minutes} minutes')");
    let runs = [
        run("due", "chat-r1", "succeeded", ""),
        run("early", "chat-r1", "executed", ""),
        run("old", "chat-r1", "succeeded", ""),
        run("back", "chat-r1", "rolled_back", ""),
        run("drill", "chat-r1", "succeeded", ", \"drill\": true"),
        run("rule", "finding-1", "succeeded", ""),
        run("gone", "chat-r2", "succeeded", ""),
    ];
    let events = [made("due", 20), made("due", 14), made("early", 11), made("old", 1500), made("back", 20), made("drill", 20), made("rule", 20), made("gone", 20)];
    graph
        .run(&format!(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO state_kv VALUES ('chat:question:r1', '{{\"session_id\": \"s1\", \"question\": \"다시 시작해줘\"}}'), ('chat:session:s1', '{{\"owner\": \"ann\"}}'), \
               ('chat:question:r2', '{{\"session_id\": \"s2\"}}'), ('chat:session:s2', '{{\"deleted\": true}}'); \
             CREATE TABLE agent_state (agent text, key text, value jsonb, updated_at timestamptz); INSERT INTO agent_state VALUES {}; \
             CREATE TABLE agent_event (topic text, payload jsonb, emitted_at timestamptz); INSERT INTO agent_event VALUES {}",
            runs.join(", "),
            events.join(", ")
        ))
        .await;
    let db = graph.writable();
    let first = due(&db).await.expect("due");
    let compared = Compared { run_id: String::from("due"), owner: String::from("ann"), result: String::from("better"), ..Compared::default() };
    save(&db, &compared).await.expect("saved");
    save(&db, &Compared { run_id: String::from("x"), result: String::from("not_measured"), ..compared.clone() }).await.expect("saved");
    let again = due(&db).await.expect("due");
    let ann = told_to(&db, &PrivateDataViewer::signed_in("ann", false)).await.expect("told");
    let bob = told_to(&db, &PrivateDataViewer::signed_in("bob", true)).await.expect("told");
    graph.remove().await;

    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!((first[0].run_id.as_str(), first[0].session_id.as_str(), first[0].owner.as_str(), first[0].question.as_str()), ("due", "s1", "ann", "다시 시작해줘"));
    assert!(again.is_empty(), "{again:?}");
    assert_eq!((ann, bob), (vec![compared], vec![]));
}
