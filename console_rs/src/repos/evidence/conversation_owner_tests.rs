// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL test for whose conversation records a person can read.
#![allow(clippy::expect_used)]

use super::fetch_conversations;
use crate::access_gate::PrivateDataViewer;
use crate::repos::chat::{fetch_chat_session_turns_from_db, fetch_chat_sessions_filtered};
use crate::repos::test_graph::TestGraph;
use serde_json::Value;

fn ids(payload: &Value, list: &str, field: &str) -> Vec<String> {
    let mut ids: Vec<String> = payload[list]
        .as_array()
        .expect("list")
        .iter()
        .filter_map(|item| item[field].as_str().map(String::from))
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_person_reads_only_their_own_conversation_records() {
    let graph = TestGraph::create("conversation_owner", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE conversation_outbound_delivery (delivery_id text PRIMARY KEY, principal_id text NOT NULL, \
               scope_ref text, conversation_id text, channel_kind text, response jsonb, response_digest text, \
               state text, created_at timestamptz DEFAULT now(), attempt_count int DEFAULT 1, last_error_code text); \
             INSERT INTO conversation_outbound_delivery \
               (delivery_id, principal_id, scope_ref, conversation_id, channel_kind, response, response_digest, state) \
             SELECT 'd-' || who, who, 's', 'c-' || who, 'web', '{\"summary\": \"text\"}'::jsonb, 'x', 'failed' \
               FROM unnest(ARRAY['ann', 'bob']) who \
             UNION ALL SELECT 'd-old', '', 's', 'c-old', 'teams', '{}'::jsonb, 'x', 'delivered'",
        )
        .await;
    let ann = PrivateDataViewer::signed_in("ann", false);
    let owner = PrivateDataViewer::signed_in("bob", true);
    let local = PrivateDataViewer::default();
    let mut seen = Vec::new();
    for viewer in [&ann, &owner, &local] {
        let records = fetch_conversations(&graph.db, viewer, None, None, None).await;
        let sessions = fetch_chat_sessions_filtered(&graph.db, viewer, "all", "").await;
        seen.push((ids(&records, "items", "delivery_id"), ids(&sessions, "sessions", "id").len()));
    }
    let web = fetch_conversations(&graph.db, &owner, None, Some("web"), None).await;
    let own = fetch_chat_session_turns_from_db(&graph.db, &ann, "c-ann").await;
    let other = fetch_chat_session_turns_from_db(&graph.db, &ann, "c-bob").await;
    graph.remove().await;

    assert_eq!(seen[0], (vec![String::from("d-ann")], 1));
    // An Owner also sees the old records that name nobody, but not those of another person.
    assert_eq!(seen[1], (vec![String::from("d-bob"), String::from("d-old")], 2));
    assert_eq!(seen[2].0.len(), 3);
    assert_eq!(ids(&web, "items", "delivery_id"), ["d-bob"]);
    assert!(own.is_some());
    assert!(other.is_none());
}
