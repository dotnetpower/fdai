// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::*;
use crate::repos::test_graph::TestGraph;

const DAY: i64 = 86_400_000;

fn person(name: &str) -> MutationActor {
    MutationActor { id: format!("oid-{name}"), name: Some(name.to_string()), owner: false }
}

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock");
    i64::try_from(since.as_millis()).expect("fits")
}

fn request(form_id: &str, kind: &str, start_ms: i64) -> NewChangeRequest {
    NewChangeRequest {
        form_id: form_id.to_string(),
        change_model: kind.to_string(),
        risk_tier: String::from("A2"),
        target_scope: String::from("scope-1/RG-a"),
        summary: String::from("Move the web tier to the new size"),
        start_ms,
        end_ms: start_ms + 3_600_000,
        way_back: String::from("Set the old size again"),
        template_id: String::new(),
        ticket: String::new(),
    }
}

fn freeze(form_id: &str, target: &str, start_ms: i64, emergency_allowed: bool) -> NewChangeWindow {
    NewChangeWindow {
        form_id: form_id.to_string(),
        window_kind: String::from("freeze"),
        title: String::from("Year end"),
        target_scope: target.to_string(),
        start_ms,
        end_ms: start_ms + DAY,
        timezone: String::from("Asia/Seoul"),
        emergency_allowed,
    }
}

async fn graph(name: &str) -> TestGraph {
    let graph = TestGraph::create(name, &["rg-a resource-group", "rg-a/vm-1 compute.vm", "rg-b resource-group"], &[]).await;
    let schema = include_str!("../../../migrations/0003_change_management.sql");
    graph.run(schema).await;
    graph
        .run("CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())")
        .await;
    graph
}

fn id_of(saved: &Value) -> String {
    saved["id"].as_str().expect("id").to_string()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_choice_of_messages_is_saved_with_who_made_it() {
    let graph = graph("change_alerts").await;
    let db = graph.writable();
    let ana = person("ana");
    let before = change_alerts(&db).await;
    let unknown = choose_change_alerts(&db, "never", &ana, 5).await;
    let saved = choose_change_alerts(&db, "off", &ana, 7).await;
    let after = crate::repos::changes::fetch_unauthorized_changes(&db).await;
    let records = fetch_records(&db).await.expect("records");
    graph.remove().await;

    assert_eq!((before["mode"].as_str(), before["by"].as_str()), (Some("hourly"), None));
    assert_eq!(unknown, Err((400, "alert_mode_invalid")));
    assert!(saved.is_ok());
    assert_eq!(after["alerts"], json!({ "mode": "off", "by": "ana", "at_ms": 7, "last_sent_at": null }));
    assert_eq!(records["change-alerts"][0]["mode"], "off");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_request_needs_another_person_and_keeps_who_did_what() {
    let graph = graph("change_steps").await;
    let db = graph.writable();
    let (ana, ben, cho) = (person("ana"), person("ben"), person("cho"));
    let t = now();

    let form = request("form-0001", "normal", t - 1000);
    let first = register_request(&db, &form, &ana, t).await.expect("registered");
    let id = id_of(&first);
    let again = register_request(&db, &form, &ana, t + 5).await.expect("same form");
    let mut other_text = request("form-0001", "normal", t - 1000);
    other_text.summary = String::from("Something else entirely");
    let reused = register_request(&db, &other_text, &ana, t + 6).await;

    let own = take_step(&db, &id, Step::Approve, "", &ana, t + 10).await;
    let early = take_step(&db, &id, Step::Start, "", &ana, t + 11).await;
    let no_reason = take_step(&db, &id, Step::Reject, "", &ben, t + 12).await;
    let not_mine = take_step(&db, &id, Step::Withdraw, "", &ben, t + 13).await;
    let approved = take_step(&db, &id, Step::Approve, "", &ben, t + 14).await.expect("approved");
    let started = take_step(&db, &id, Step::Start, "", &ana, t + 15).await.expect("started");
    let finished = take_step(&db, &id, Step::Finish, "", &ana, t + 16).await.expect("finished");
    let undone = take_step(&db, &id, Step::Undo, "Slower than before", &ana, t + 17).await.expect("undone");
    let closed = take_step(&db, &id, Step::Confirm, "", &ana, t + 18).await;

    // Two people for an emergency, and never the same one twice.
    let urgent = id_of(&register_request(&db, &request("form-0002", "emergency", t), &ana, t).await.expect("urgent"));
    let one = take_step(&db, &urgent, Step::Approve, "", &ben, t + 1).await.expect("first approval");
    assert_eq!(one["approvals_needed"], 2, "an emergency needs two people");
    let twice = take_step(&db, &urgent, Step::Approve, "", &ben, t + 2).await;
    let two = take_step(&db, &urgent, Step::Approve, "", &cho, t + 3).await.expect("second approval");
    let list = requests_with_records(&db).await;
    graph.remove().await;

    assert_eq!(first["approvals_needed"], 1);
    assert_eq!(again["replayed"], true);
    assert_eq!(reused, Err((409, "form_already_used")));
    assert_eq!(own, Err((403, "own_request")));
    assert_eq!(early, Err((409, "state_moved_on")));
    assert_eq!(no_reason, Err((422, "reason_length")));
    assert_eq!(not_mine, Err((403, "not_your_request")));
    assert_eq!(approved["state"], "approved");
    assert_eq!(started["state"], "implementing");
    assert_eq!(finished["state"], "verifying");
    assert_eq!(undone["state"], "rolled_back");
    assert_eq!(closed, Err((409, "state_moved_on")));
    assert_eq!((&one["state"], &one["approvals_needed"]), (&json!("pending_approval"), &json!(2)));
    assert_eq!(twice, Err((409, "already_approved_by_you")));
    assert_eq!(two["state"], "approved");
    let items = list["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    let item = items.iter().find(|i| i["change_id"] == id.as_str()).expect("first request");
    let did: Vec<_> = item["records"].as_array().expect("records").iter()
        .map(|r| format!("{} {}", r["actor"].as_str().unwrap_or("?"), r["action"].as_str().unwrap_or("?"))).collect();
    assert_eq!(did, ["ana register", "ben approve", "ana start", "ana finish", "ana undo"]);
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_freeze_stops_an_approval_until_it_is_switched_off() {
    let graph = graph("change_freeze").await;
    let db = graph.writable();
    let (ana, ben, cho) = (person("ana"), person("ben"), person("cho"));
    let t = now();
    let start = t + DAY;

    // The freeze names a machine in the group that the request changes.
    let window = id_of(&register_window(&db, &freeze("wind-0001", "scope-1/rg-a/vm-1", start, true), &ana, t).await.expect("freeze"));
    let elsewhere = register_window(&db, &freeze("wind-0002", "scope-1/rg-b", start, true), &ana, t).await;
    let id = id_of(&register_request(&db, &request("form-0001", "normal", start), &ana, t).await.expect("request"));
    let blocked = take_step(&db, &id, Step::Approve, "", &ben, t + 1).await;
    let held_start = take_step(&db, &id, Step::Start, "", &ana, t + 1).await;
    let urgent = id_of(&register_request(&db, &request("form-0002", "emergency", start + 7_200_000), &ana, t).await.expect("urgent"));
    let passes = take_step(&db, &urgent, Step::Approve, "", &ben, t + 2).await;
    let off = switch_window_off(&db, &window, "The release moved", &ben, t + 3).await;
    let off_again = switch_window_off(&db, &window, "The release moved", &ben, t + 4).await;
    let free = take_step(&db, &id, Step::Approve, "", &ben, t + 5).await;
    let too_early = take_step(&db, &id, Step::Start, "", &ana, t + 6).await;
    // A second change of the same target at the same time.
    let same = id_of(&register_request(&db, &request("form-0003", "normal", start), &ana, t).await.expect("same time"));
    let clash = take_step(&db, &same, Step::Approve, "", &cho, t + 7).await;
    let withdrawn = take_step(&db, &same, Step::Withdraw, "", &ana, t + 8).await;
    let calendar = calendar_with_records(&db).await;
    graph.remove().await;

    assert!(elsewhere.is_ok());
    assert_eq!(blocked, Err((403, "freeze_needs_owner")));
    assert_eq!(held_start, Err((409, "state_moved_on")));
    assert!(passes.is_ok());
    assert!(off.is_ok());
    assert_eq!(off_again, Err((409, "window_already_over")));
    assert_eq!(free.expect("approved")["state"], "approved");
    assert_eq!(too_early, Err((409, "too_early")));
    assert_eq!(clash, Err((409, "other_change_in_the_way")));
    assert_eq!(withdrawn.expect("withdrawn")["state"], "rejected");
    let windows = calendar["windows"].as_array().expect("windows");
    let of = windows.iter().find(|w| w["window_id"] == window.as_str()).expect("window");
    assert_eq!(of["active"], false);
    assert_eq!(of["records"][1]["actor"], "ben");
    assert_eq!(of["records"][1]["reason"], "The release moved");
}

#[test]
fn only_an_owner_ends_a_freeze() {
    let (ben, cho) = (person("ben"), MutationActor { owner: true, ..person("cho") });
    for kind in ["freeze", "blackout"] {
        assert_eq!(may_switch_off(kind, &ben), Err((403, "freeze_off_needs_owner")));
        assert_eq!(may_switch_off(kind, &cho), Ok(()));
    }
    assert_eq!(may_switch_off("maintenance", &ben), Ok(()));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn one_owner_lets_a_request_through_a_freeze() {
    let graph = graph("change_owner").await;
    let db = graph.writable();
    let (ana, ben) = (person("ana"), person("ben"));
    let owner = |name: &str| MutationActor { owner: true, ..person(name) };
    let t = now();
    let hour = 3_600_000;
    let whole = freeze("wind-0001", "scope-1/rg-a", t - 1000, false);
    let window = id_of(&register_window(&db, &whole, &ana, t).await.expect("freeze"));

    let id = id_of(&register_request(&db, &request("form-0001", "normal", t - 1000), &ana, t).await.expect("request"));
    let approver = take_step(&db, &id, Step::Approve, "", &ben, t + 1).await;
    let own = take_step(&db, &id, Step::Approve, "", &owner("ana"), t + 2).await;
    let passed = take_step(&db, &id, Step::Approve, "", &owner("cho"), t + 3).await.expect("approved");

    let urgent = id_of(&register_request(&db, &request("form-0002", "emergency", t + 2 * hour), &ana, t).await.expect("urgent"));
    let urgent_approver = take_step(&db, &urgent, Step::Approve, "", &ben, t + 4).await;
    let urgent_passed = take_step(&db, &urgent, Step::Approve, "", &owner("cho"), t + 5).await.expect("approved");

    // A freeze that nobody saw at the approval still stops the start.
    let later = id_of(&register_window(&db, &freeze("wind-0002", "scope-1/rg-a", t - 1000, false), &ben, t + 6).await.expect("later"));
    let held = take_step(&db, &id, Step::Start, "", &ana, t + 7).await;
    switch_window_off(&db, &later, "Not needed", &ben, t + 8).await.expect("off");
    let started = take_step(&db, &id, Step::Start, "", &ana, t + 9).await;
    let list = requests_with_records(&db).await;
    graph.remove().await;

    assert_eq!(approver, Err((403, "freeze_needs_owner")));
    assert_eq!(own, Err((403, "own_request")));
    assert_eq!((&passed["state"], &passed["approvals_needed"]), (&json!("approved"), &json!(1)));
    assert_eq!(urgent_approver, Err((403, "freeze_needs_owner")));
    assert_eq!((&urgent_passed["state"], &urgent_passed["approvals_needed"]), (&json!("approved"), &json!(1)));
    assert_eq!(held, Err((409, "freeze_in_the_way")));
    assert_eq!(started.expect("started")["state"], "implementing");
    let items = list["items"].as_array().expect("items");
    let item = items.iter().find(|i| i["change_id"] == id.as_str()).expect("request");
    assert_eq!(item["records"][1]["actor"], "cho");
    assert_eq!(item["records"][1]["let_through"], json!([window]));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_form_with_a_wrong_value_saves_nothing() {
    let graph = graph("change_refused").await;
    let db = graph.writable();
    let ana = person("ana");
    let t = now();
    let with = |change: fn(&mut NewChangeRequest)| {
        let mut form = request("form-0001", "normal", t + DAY);
        change(&mut form);
        form
    };
    let cases = [
        (with(|f| f.risk_tier = String::from("A4")), "risk_always_denied"),
        (with(|f| f.change_model = String::from("unauthorized")), "type_invalid"),
        (with(|f| f.target_scope = String::from("scope-1/gone")), "target_unknown"),
        (with(|f| f.target_scope = String::from("*")), "target_unknown"),
        (with(|f| f.summary = String::from("x")), "summary_length"),
        (with(|f| f.way_back = String::new()), "way_back_length"),
        (with(|f| f.end_ms = f.start_ms), "end_before_start"),
        (with(|f| (f.start_ms, f.end_ms) = (1000, 2000)), "period_is_over"),
        (with(|f| f.end_ms = f.start_ms + 40 * DAY), "period_too_long"),
        (with(|f| f.change_model = String::from("standard")), "procedure_unknown"),
        (
            with(|f| {
                f.change_model = String::from("standard");
                f.template_id = String::from("std.nonprod-autoscale-tuning");
            }),
            "risk_above_procedure",
        ),
    ];
    let mut answers = Vec::new();
    for (form, code) in &cases {
        answers.push((register_request(&db, form, &ana, t).await, *code));
    }
    let quoted = {
        let mut form = request("form-0009", "normal", t + DAY);
        form.summary = String::from("It's a '); DROP TABLE change_request; -- test");
        register_request(&db, &form, &ana, t).await
    };
    let read_only = register_request(&graph.db, &request("form-0010", "normal", t + DAY), &ana, t).await;
    let list = requests_with_records(&db).await;
    graph.remove().await;

    for (answer, code) in answers {
        assert_eq!(answer.expect_err(code).1, code);
    }
    assert!(quoted.is_ok());
    assert!(read_only.is_err());
    assert_eq!(list["items"].as_array().map(Vec::len), Some(1));
}
