// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::repos::test_graph::TestGraph;

const NOW: i64 = 1_800_000_000;

#[test]
fn a_lost_run_ends_and_only_own_work_counts_for_the_day() {
    let mut study = Study { incident: String::from("inc-1"), ..Study::default() };
    study.start(NOW);
    let long = Study { incident: "a.b:".repeat(30), ..study.clone() };
    assert!(crate::repos::chat::is_safe_chat_session_key(&long.session_id()), "{}", long.session_id());
    assert_eq!(study.clone().seen_at(NOW + LOST_AFTER_SECONDS).status, "running");
    assert_eq!(study.clone().seen_at(NOW + LOST_AFTER_SECONDS + 1).reason, "process_lost");
    let person = Study { by_person: true, ..study.clone() };
    let old = Study { started_at: NOW - 86_400, ..study.clone() };
    assert_eq!(begun_today(&[study, person, old], NOW), 1);
    let found = |kind: &str| Study { status: String::from("succeeded"), ended_at: NOW, causes: vec![json!({ "verdict": "no", "kind": "azure" }), json!({ "verdict": "yes", "kind": kind })], ..Study::default() };
    let open = Study { causes: vec![json!({ "verdict": "unknown", "kind": "code" })], ..found("code") };
    assert_eq!(cause_kinds(&[found("change"), found("capacity"), found("capacity"), found(""), open], NOW), [json!({ "kind": "capacity", "count": 2 }), json!({ "kind": "change", "count": 1 }), json!({ "kind": "other", "count": 1 })]);
    assert!(is_incident("inc-evi-645-3") && !is_incident("x' OR true") && !is_incident(""));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn new_serious_incidents_are_studied_once_within_the_limit() {
    let graph = TestGraph::create("incident_studies", &[], &[]).await;
    let row = |id: &str, severity: &str, state: &str, minutes: u32, resource: &str| {
        format!(
            "('{id}', NULL, true, '{id}-i', 'INC-{id}', '{state}', '{severity}', 1, to_char(now() AT TIME ZONE 'UTC' - interval '{minutes} minutes', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
              '[{{\"entry\": {{\"title\": \"down\", \"target_ref\": \"scope-1/resource-group/rg/{resource}\"}}}}]'::jsonb)"
        )
    };
    let rows = [
        row("new", "high", "open", 5, "vm-1"),
        row("same", "high", "open", 6, "vm-1"),
        row("worst", "critical", "open", 5, "vm-2"),
        row("fresh", "high", "open", 0, "vm-3"),
        row("old", "high", "open", 90, "vm-4"),
        row("small", "medium", "open", 5, "vm-5"),
        row("over", "high", "resolved", 5, "vm-6"),
    ];
    graph
        .run(&format!(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE operator_incident_projection (correlation_id text, valid_to_seq bigint, has_canonical_incident boolean, canonical_incident_id text, canonical_incident_number text, \
               projected_state text, projected_severity text, last_seq bigint, canonical_opened_at text, history jsonb); \
             INSERT INTO operator_incident_projection VALUES {}",
            rows.join(", ")
        ))
        .await;
    let db = graph.writable();
    let now = i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0);
    let names = |due: &[Study]| due.iter().map(|study| study.incident.clone()).collect::<Vec<_>>();
    let first = due(&db, now).await.expect("due");
    let mut worst = first[0].clone();
    worst.start(now);
    save(&db, &worst, "t").await.expect("saved");
    let second = due(&db, now).await.expect("due");
    worst.end(Err("chat_did_not_answer"), now);
    save(&db, &worst, "t").await.expect("saved");
    let tried_again = due(&db, now).await.expect("due");
    let plan = Procedure {
        id: "c".repeat(32), name: String::from("p"), words: vec![String::from("DOWN")], on: true, incidents: true, severities: vec![String::from("medium")], ..Procedure::default()
    };
    procedures::save(&db, &plan, "t").await.expect("saved");
    let planned = due(&db, now).await.expect("due");
    procedures::save(&db, &Procedure { on: false, ..plan }, "t").await.expect("saved");
    let without = due(&db, now).await.expect("due");
    save_settings(&db, &Settings { per_day: 1, ..Settings::default() }, "t").await.expect("saved");
    let full = due(&db, now).await.expect("due");
    save_settings(&db, &Settings { on: false, ..Settings::default() }, "t").await.expect("saved");
    let asked = Study { status: String::from("queued"), by_person: true, asked_at: now, ..of_incident(&db, "old").await.expect("read").expect("incident") };
    save(&db, &asked, "t").await.expect("saved");
    let off = due(&db, now).await.expect("due");
    worst.start(now + 1);
    worst.end(Ok((String::from("because"), vec![json!({ "cause": "a" })], Value::Null)), now + 2);
    save(&db, &worst, "t").await.expect("saved");
    let read_again = read(&db, "worst", now).await.expect("read").expect("study");
    drop(db);
    graph.remove().await;

    assert_eq!(names(&first), ["worst", "new"], "the worst first, one for each resource, and none that is old, small or over");
    assert_eq!((first[0].resource.as_str(), first[0].number.as_str()), ("vm-2", "INC-worst"));
    assert_eq!(names(&second), ["new"]);
    assert_eq!(names(&tried_again), ["worst", "new"], "a failed study is tried once more");
    assert_eq!(names(&planned), ["worst", "new", "small"], "a smaller incident that a team procedure is about");
    assert_eq!(names(&without), ["worst", "new"]);
    assert!(full.is_empty(), "the limit of the day holds");
    assert_eq!(names(&off), ["old"], "a person may always ask");
    assert_eq!((read_again.status.as_str(), read_again.answer.as_str(), read_again.causes.len()), ("succeeded", "because", 1));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn recovery_counts_help_only_when_it_came_before_the_end() {
    let graph = TestGraph::create("incident_recovery", &[], &[]).await;
    let row = |id: &str, took: u32| {
        format!(
            "('{id}', NULL, 'resolved', 1, to_char(now() AT TIME ZONE 'UTC' - interval '5 hours', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
              jsonb_build_array(jsonb_build_object('created_at', now() - interval '5 hours' + interval '{took} minutes', 'entry', jsonb_build_object('to_state', 'resolved'))))"
        )
    };
    let study = |id: &str, verdict: &str, minutes: u32| {
        format!("('incident:study:{id}', jsonb_build_object('status', 'succeeded', 'causes', '[{{\"verdict\": \"{verdict}\"}}]'::jsonb, 'ended_at', extract(epoch FROM now() - interval '5 hours' + interval '{minutes} minutes')::bigint))")
    };
    graph
        .run(&format!(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE audit_log (correlation_id text, mode text, created_at timestamptz); \
             CREATE TABLE operator_incident_projection (correlation_id text, valid_to_seq bigint, projected_state text, last_seq bigint, canonical_opened_at text, history jsonb); \
             INSERT INTO operator_incident_projection VALUES {}; INSERT INTO state_kv (key, value) VALUES {}; \
             INSERT INTO audit_log VALUES ('acted', 'enforce', now() - interval '5 hours'), ('watched', 'shadow', now() - interval '5 hours')",
            [row("found", 20), row("acted", 40), row("late", 60), row("unsure", 60), row("watched", 120)].join(", "),
            [study("found", "yes", 5), study("late", "yes", 90), study("unsure", "unknown", 5)].join(", "),
        ))
        .await;
    let got = recovery(&graph.writable()).await;
    graph.remove().await;
    let got = got.expect("read");
    let near = |part: &Value, count: i64, minutes: i64| part["count"] == count && (part["seconds"].as_i64().unwrap_or(0) - minutes * 60).abs() <= 2;
    assert!(near(&got["helped"], 2, 30) && near(&got["others"], 3, 80), "{got}");
}
