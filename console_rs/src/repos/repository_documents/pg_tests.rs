// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::{reader::tests::Fake, *};
use crate::repos::test_graph::TestGraph;

const FIRST: &str = "1111111111111111111111111111111111111111";
const SECOND: &str = "2222222222222222222222222222222222222222";

fn owner() -> MutationActor {
    MutationActor { id: String::from("oid-kim"), name: Some(String::from("kim")), owner: true }
}

fn form() -> NewConnection {
    NewConnection { service: String::from("github"), repository: String::from("acme/ops"), ..NewConnection::default() }
}

async fn documents(db: &DbHandle) -> Vec<Value> {
    let all = governance::fetch_operational_documents_unified(db, None, None, None).await;
    let rows = all["documents"].as_array().cloned().unwrap_or_default();
    rows.into_iter().filter(|doc| doc["doc_id"].as_str().is_some_and(is_repository_document)).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_repository_is_connected_read_again_and_disconnected() {
    let graph = TestGraph::create("repository_docs", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now()); \
             CREATE TABLE IF NOT EXISTS catalog_search_generation_document (rule_id text, document_kind text, ordinal int, text text, \
               generation_id text, content_hash text, metadata jsonb)",
        )
        .await;
    let db = graph.writable();
    let fake = Fake::start().await;
    let base = Some(fake.base.as_str());
    let refused = connect_at(&db, &form(), &owner(), 1, base).await;
    let nothing_stored = load(&db).await.expect("list").len();

    fake.github(FIRST, &[("README.md", "aa", "# Start here\nCall 1st line."), ("docs/disk.md", "bb", "# Disk full\nClean up.")]);
    let connected = connect_at(&db, &form(), &owner(), 2, base).await.expect("connected");
    let twice = connect_at(&db, &form(), &owner(), 3, base).await;
    let id = connected["id"].as_str().expect("id").to_string();
    let first = documents(&db).await;
    let held = first[0]["doc_id"].as_str().expect("id").to_string();
    let belongs = (belongs_to_repository(&db, &held).await, belongs_to_repository(&db, "repo-other-1").await);

    fake.github(SECOND, &[("README.md", "aa", "never read again"), ("docs/new.md", "cc", "# New one")]);
    let again = read_again_at(&db, &id, "oid-kim", 4, base).await.expect("read again");
    let second = documents(&db).await;

    fake.answer("/repos/acme/ops", 401, "");
    let failed = read_again_at(&db, &id, "system", 5, base).await.expect("a failure is an answer");
    let kept = documents(&db).await.len();
    let shown = overview(&db).await;

    // No token is saved here, so nothing could be posted. Once it was allowed, the repository is a place for issues.
    let refused_issues = allow(&db, &id, Right::Issues, true, "oid-kim", 5).await;
    let code = allow(&db, &id, Right::Code, true, "oid-kim", 5).await.expect("code")["with_code"].clone();
    let places_before = issues::targets(&db).await.len();
    let mut all = load(&db).await.expect("list");
    all[&id]["with_issues"] = json!(true);
    store(&db, &all, "oid-kim", "governance.repositories.allow_issues", &id, 6).await.expect("stored");
    let places: Vec<String> = issues::targets(&db).await.iter().map(issues::Target::name).collect();
    let taken_back = allow(&db, &id, Right::Issues, false, "oid-kim", 7).await.expect("issues")["with_issues"].clone();

    let ended = disconnect(&db, &id, "oid-kim", 6).await.expect("disconnected");
    let left = documents(&db).await.len();
    let unknown = disconnect(&db, &id, "oid-kim", 7).await;
    drop(db);
    graph.remove().await;

    assert_eq!((refused, nothing_stored), (Err((422, "repository_not_found")), 0), "a failed connection is not stored");
    assert_eq!(twice, Err((409, "repository_already_connected")));
    let titles = |docs: &[Value]| {
        let mut titles: Vec<String> = docs.iter().map(|doc| doc["title"].as_str().unwrap_or_default().to_string()).collect();
        titles.sort();
        titles
    };
    assert_eq!(titles(&first), ["Disk full", "Start here"]);
    assert!(first.iter().all(|doc| doc["editable"] == false && doc["current_version"] == 1), "{first:?}");
    assert_eq!(belongs, (true, false));
    assert_eq!(titles(&second), ["New one", "Start here"], "the deleted file is gone");
    assert!(second.iter().all(|doc| doc["current_version"] == 1), "an unchanged document gets no new version");
    assert_eq!((&again["commit_sha"], &again["failure"]), (&json!(SECOND), &Value::Null));
    assert_eq!((&failed["failure"], &failed["commit_sha"], kept), (&json!("repository_no_access"), &json!(SECOND), 2));
    assert_eq!((&shown["connections"][0]["connected_by"], &shown["tokens"]["github"]), (&json!("kim"), &json!(false)));
    assert_eq!((&ended["removed_documents"], left), (&json!(2), 0));
    assert_eq!((refused_issues, code, places_before), (Err((422, "repository_token_missing")), json!(true), 0));
    assert_eq!((places, taken_back), (vec![String::from("GitHub acme/ops")], json!(false)));
    assert_eq!(unknown, Err((404, "repository_connection_unknown")));
}

#[test]
fn a_connection_is_read_again_a_few_times_a_day() {
    let saved = json!({ "tried_at_ms": 1_000 });
    assert!(!is_due(&saved, READ_EVERY_MS) && is_due(&saved, READ_EVERY_MS + 1_000));
}
