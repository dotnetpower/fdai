// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::repos::test_graph::TestGraph;

fn strings(all: &[&str]) -> Vec<String> {
    all.iter().map(|one| (*one).to_string()).collect()
}

#[test]
fn a_star_stands_for_any_letters() {
    for (pattern, name, fits) in [
        ("web-*", "WEB-shop", true), ("web-*", "a-web-shop", false), ("*-prod", "app-prod", true), ("*-prod", "app-prod-2", false),
        ("app*prod*01", "app-eu-prod-vm01", true), ("vm-a", "vm-a", true), ("vm-a", "vm-ab", false), ("*", "x", true), ("a*a", "a", false),
    ] {
        assert_eq!(is_like(pattern, name), fits, "{pattern} {name}");
    }
}

#[test]
fn what_a_procedure_names_must_fit_and_one_that_names_nothing_fits_nothing() {
    let one = Procedure { words: strings(&["느림", "timeout"]), resources: strings(&["web-*"]), on: true, severities: strings(&["high"]), ..Procedure::default() };
    let shop = strings(&["web-shop"]);
    assert!(one.fits_question("web-shop 왜 TIMEOUT 이야?", &shop));
    assert!(!one.fits_question("web-shop 비용은?", &shop) && !one.fits_question("왜 느림?", &strings(&["db"])));
    assert!(!Procedure { on: false, ..one.clone() }.fits_question("timeout", &shop));
    assert!(one.fits_incident("Timeout", "web-a", "High") && !one.fits_incident("Timeout", "web-a", "low") && !one.begins_for("Timeout", "web-a", "high"));
    assert!(Procedure { incidents: true, ..one.clone() }.begins_for("Timeout", "web-a", "high"));
    assert!(Procedure { words: Vec::new(), ..one.clone() }.fits_question("비용은?", &shop));
    assert!(!Procedure { words: Vec::new(), resources: Vec::new(), ..one }.fits_question("비용은?", &shop));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_procedure_is_kept_changed_and_gone_and_sees_past_incidents() {
    let graph = TestGraph::create("procedures", &[], &[]).await;
    let row = |id: &str, severity: &str, days: u32| {
        format!(
            "('{id}', NULL, true, '{id}-i', 'INC-{id}', 'resolved', '{severity}', 1, to_char(now() AT TIME ZONE 'UTC' - interval '{days} days', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
              '[{{\"entry\": {{\"title\": \"down\", \"target_ref\": \"scope-1/resource-group/rg/vm-{id}\"}}}}]'::jsonb)"
        )
    };
    graph
        .run(&format!(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE operator_incident_projection (correlation_id text, valid_to_seq bigint, has_canonical_incident boolean, canonical_incident_id text, canonical_incident_number text, \
               projected_state text, projected_severity text, last_seq bigint, canonical_opened_at text, history jsonb); \
             INSERT INTO operator_incident_projection VALUES {}",
            [row("a", "high", 9), row("b", "LOW", 2), row("old", "high", 40)].join(", ")
        ))
        .await;
    let db = graph.writable();
    let one = Procedure { id: "a".repeat(32), name: String::from("it's"), steps: String::from("1. 로그"), on: true, created_at: 1, ..Procedure::default() };
    save(&db, &one, "ann").await.expect("saved");
    let other = Procedure { on: false, ..one.clone() };
    save(&db, &other, "bob").await.expect("changed");
    let changed = read(&db, &one.id).await.expect("read");
    let wrong = read(&db, "x' OR TRUE --").await.expect("read");
    let past = past_incidents(&db).await;
    delete(&db, &other, "bob").await.expect("deleted");
    let left = listed(&db).await.expect("list");
    drop(db);
    graph.remove().await;

    assert_eq!((changed, wrong, left.len()), (Some(other), None, 0));
    let past = past.expect("past");
    assert_eq!(past.iter().map(|one| (one.incident.as_str(), one.resource.as_str(), one.severity.as_str())).collect::<Vec<_>>(), [("b", "vm-b", "low"), ("a", "vm-a", "high")]);
}
