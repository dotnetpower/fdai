// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

use crate::repos::test_graph::TestGraph;

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_query_is_kept_changed_and_gone() {
    let graph = TestGraph::create("saved_queries", &[], &[]).await;
    graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now())").await;
    let db = graph.writable();
    let one = SavedQuery { id: "a".repeat(32), name: String::from("it's"), query: String::from("requests | take 1"), hours: 6, created_at: 1, ..SavedQuery::default() };
    let two = SavedQuery { id: "b".repeat(32), name: String::from("두 번째"), created_at: 2, ..one.clone() };
    save(&db, &one, "ann").await.expect("saved");
    save(&db, &two, "ann").await.expect("saved");
    let both = listed(&db).await.expect("list");
    let other = SavedQuery { hours: 12, ..one.clone() };
    save(&db, &other, "bob").await.expect("changed");
    let changed = read(&db, &one.id).await.expect("read");
    let wrong = read(&db, "x' OR TRUE --").await.expect("read");
    delete(&db, &two, "bob").await.expect("deleted");
    let left = listed(&db).await.expect("list");
    graph.remove().await;

    assert_eq!(both, [two, one]);
    assert_eq!((changed, wrong), (Some(other.clone()), None));
    assert_eq!(left, [other]);
}
