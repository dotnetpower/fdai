// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const START: i64 = 1_800_000_000;
const GUID: &str = "00000000-0000-0000-0000-000000000001";

#[derive(Default)]
struct Other {
    asked: Vec<String>,
    /// What a read answers, and the status of every answer.
    shows: String,
    status: u16,
    /// Requests with this text in their first line are refused with 403.
    refuses: String,
}

/// A small service that notes what it is told.
async fn other() -> (String, Arc<Mutex<Other>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(Other { shows: "{}".into(), status: 200, ..Other::default() }));
    let held = Arc::clone(&state);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let held = Arc::clone(&held);
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut part = [0_u8; 4096];
                loop {
                    let n = stream.read(&mut part).await.unwrap_or(0);
                    raw.extend_from_slice(&part[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else { if n == 0 { return } else { continue } };
                    let length = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|v| v.parse::<usize>().ok())).unwrap_or(0);
                    if body.len() < length && n > 0 {
                        continue;
                    }
                    let (status, answer) = {
                        let mut other = held.lock().unwrap();
                        let line = head.lines().next().unwrap_or("");
                        let status = if !other.refuses.is_empty() && line.contains(&other.refuses) { 403 } else { other.status };
                        other.asked.push(format!("{} {body}", head.lines().next().unwrap_or("").trim_end_matches(" HTTP/1.1")));
                        (status, other.shows.clone())
                    };
                    let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}", answer.len()).as_bytes()).await;
                    return;
                }
            });
        }
    });
    (base, state)
}

fn take(state: &Arc<Mutex<Other>>) -> Vec<String> {
    std::mem::take(&mut state.lock().unwrap().asked)
}

fn says(state: &Arc<Mutex<Other>>, answer: Value) {
    state.lock().unwrap().shows = answer.to_string();
}

async fn alert(db: &TestDatabase, id: &str, told_at: i64, more: Value) {
    let mut value = json!({ "alert_id": id, "severity": "critical", "state": "open", "category": "agent_agent_health", "resource": "",
        "vector": "Agent Thor is stopped", "observation": "", "told_at": told_at, "console_url": "https://console.example.com/operations/live?alert=a" });
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:operational-alert:{id}', '{value}') \
        ON CONFLICT (key) DO UPDATE SET value = state_kv.value || EXCLUDED.value")).await;
}

async fn stored(db: &TestDatabase, key: &str) -> Value {
    let rows = db.query(&format!("SELECT value::text FROM state_kv WHERE key = '{key}'")).await;
    rows.first().map_or(Value::Null, |row| fdai_http_runtime::serde_json::from_str(&row[0]).unwrap())
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_alert_lives_the_same_life_at_pagerduty() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let (base, state) = other().await;
        let place = Place::Outside(Desk::PagerDuty { events: base.clone(), api: base, key: "k".repeat(32), token: Some("t".into()) });
        alert(&db, "before", START - 60, json!({})).await;
        round(&mut pg, &place, START, MailLang::Ko).await.expect("first round");
        assert!(take(&state).is_empty(), "what was there before the connection is not told");

        for (id, more) in [("a", json!({})), ("low", json!({"severity": "medium"})), ("mute", json!({"notification": "muted"})), ("trial", json!({"synthetic": true})), ("over", json!({"state": "resolved"}))] {
            alert(&db, id, START + 10, more).await;
        }
        for _ in 0..2 {
            round(&mut pg, &place, START + 30, MailLang::Ko).await.expect("round");
        }
        let asked = take(&state);
        let told: Vec<&String> = asked.iter().filter(|one| one.contains("trigger")).collect();
        assert_eq!(told.len(), 1, "{asked:?}");
        assert!(told[0].contains("\"dedup_key\":\"fdai-a-1800000010\"") && told[0].contains("에이전트가 멈췄습니다: Thor"), "{told:?}");

        // Somebody takes it over there.
        says(&state, json!({"incidents": [{"status": "acknowledged", "incident_number": 7, "html_url": "https://x.example.com/7", "acknowledgements": [{"acknowledger": {"summary": "Kim"}}]}]}));
        round(&mut pg, &place, START + 60, MailLang::Ko).await.expect("round");
        let here = stored(&db, "runtime:operational-alert:a").await;
        assert_eq!((&here["state"], &here["acknowledged_by"]), (&json!("acknowledged"), &json!("Kim (PagerDuty)")));
        assert_eq!(db.query("SELECT actor FROM audit_log WHERE action_kind = 'operations.alert.acknowledge'").await, [["Kim (PagerDuty)"]]);
        take(&state);

        // A person takes the check back in FDAI. The same check over there does not undo that.
        alert(&db, "a", START + 10, json!({})).await;
        for at in [90, 120] {
            round(&mut pg, &place, START + at, MailLang::Ko).await.expect("round");
        }
        assert_eq!(stored(&db, "runtime:operational-alert:a").await["state"], "open");

        // Worse again: the same record. Over: resolved. Back after that: a new record.
        alert(&db, "a", START + 200, json!({})).await;
        round(&mut pg, &place, START + 210, MailLang::Ko).await.expect("round");
        alert(&db, "a", START + 200, json!({"state": "resolved"})).await;
        round(&mut pg, &place, START + 240, MailLang::Ko).await.expect("round");
        alert(&db, "a", START + 300, json!({})).await;
        round(&mut pg, &place, START + 310, MailLang::Ko).await.expect("round");
        let said: Vec<(bool, bool)> = take(&state).iter().filter(|one| one.starts_with("POST")).map(|one| (one.contains("trigger"), one.contains("fdai-a-1800000010"))).collect();
        assert_eq!(said, [(true, true), (false, true), (true, false)]);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn servicenow_gets_notes_and_a_refused_sign_in_stops_the_round() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let (base, state) = other().await;
        let place = Place::Outside(Desk::ServiceNow { base, sign_in: "name:word".into() });
        round(&mut pg, &place, START, MailLang::En).await.expect("first round");
        for id in ["a", "b"] {
            alert(&db, id, START + 10, json!({})).await;
        }
        state.lock().unwrap().status = 401;
        round(&mut pg, &place, START + 30, MailLang::En).await.expect("round");
        assert_eq!(take(&state).len(), 1, "one refusal ends the round");
        assert_eq!(stored(&db, "runtime:alert-desk-state:servicenow").await["problem"], "desk_sign_in_refused");
        db.query("DELETE FROM state_kv WHERE key = 'runtime:operational-alert:b'").await;

        state.lock().unwrap().status = 200;
        let id = "0123456789abcdef0123456789abcdef";
        let shown = |state: &str, note: &str| json!({"result": {"sys_id": {"value": id, "display_value": id}, "number": {"value": "INC1", "display_value": "INC1"},
            "state": {"value": state, "display_value": ""}, "assigned_to": {"value": "", "display_value": "Lee"}, "work_notes": {"value": "", "display_value": note}}});
        says(&state, json!({"result": {"sys_id": id, "number": "INC1"}}));
        round(&mut pg, &place, START + 60, MailLang::En).await.expect("round");
        assert_eq!(stored(&db, "runtime:alert-desk-state:servicenow").await["problem"], Value::Null);
        assert_eq!(stored(&db, "runtime:alert-desk:servicenow:a").await["record"], id);

        says(&state, shown("2", "2027-01-02 10:00:00 - Lee (Work notes)\nRestarting it now."));
        round(&mut pg, &place, START + 90, MailLang::En).await.expect("round");
        let row = stored(&db, "runtime:alert-desk:servicenow:a").await;
        assert_eq!((&row["number"], &row["note"], &row["stage"]), (&json!("INC1"), &json!("Restarting it now."), &json!("acknowledged")));
        assert_eq!(stored(&db, "runtime:operational-alert:a").await["acknowledged_by"], "Lee (ServiceNow)");
        take(&state);

        // A person takes the check back in FDAI. ServiceNow still says "in progress", and that does not undo it.
        alert(&db, "a", START + 10, json!({})).await;
        for at in [100, 105, 110] {
            round(&mut pg, &place, START + at, MailLang::En).await.expect("round");
            assert_eq!(stored(&db, "runtime:operational-alert:a").await["state"], "open");
        }
        assert_eq!(stored(&db, "runtime:alert-desk:servicenow:a").await["outside"], "acknowledged", "as it was read last");
        assert_eq!(db.query("SELECT actor FROM audit_log WHERE action_kind = 'operations.alert.acknowledge'").await, [["Lee (ServiceNow)"]], "nobody is named twice");
        assert_eq!(take(&state).iter().filter(|one| one.starts_with("PATCH ") && one.contains("opened again")).count(), 1);

        alert(&db, "a", START + 10, json!({"state": "resolved"})).await;
        round(&mut pg, &place, START + 120, MailLang::En).await.expect("round");
        let asked = take(&state);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].starts_with("PATCH ") && asked[0].contains("no longer detected") && !asked[0].contains("\"state\""), "{asked:?}");
        assert_eq!(stored(&db, "runtime:alert-desk:servicenow:a").await["outside"], "acknowledged", "nobody closed it there");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_alert_of_azure_follows_and_a_missing_right_names_the_identity() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let (arm, state) = other().await;
        // {"oid":"reader-1"}
        let place = Place::Azure { arm, token: Ok("a.eyJvaWQiOiJyZWFkZXItMSJ9.c".into()) };
        let azure = format!("/subscriptions/{GUID}/providers/Microsoft.AlertsManagement/alerts/{GUID}");
        round(&mut pg, &place, START, MailLang::Ko).await.expect("first round");
        alert(&db, "own", START + 10, json!({})).await;
        alert(&db, "a", START + 10, json!({})).await;
        remember_azure_alert(&mut pg, "a", &azure).await;
        remember_azure_alert(&mut pg, "own", "https://elsewhere.example.com/x").await;
        says(&state, json!({"properties": {"essentials": {"alertState": "New"}}}));
        round(&mut pg, &place, START + 30, MailLang::Ko).await.expect("round");
        assert_eq!(take(&state), [format!("GET {azure}?api-version={API} ")]);

        alert(&db, "a", START + 10, json!({"state": "acknowledged"})).await;
        round(&mut pg, &place, START + 60, MailLang::Ko).await.expect("round");
        assert_eq!(take(&state)[1], format!("POST {azure}/changestate?newState=Acknowledged&api-version={API} "));

        state.lock().unwrap().status = 403;
        alert(&db, "a", START + 10, json!({"state": "resolved"})).await;
        round(&mut pg, &place, START + 90, MailLang::Ko).await.expect("round");
        let shown = stored(&db, "runtime:alert-desk-state:azure").await;
        assert_eq!((&shown["problem"], &shown["principal"]), (&json!("desk_not_allowed"), &json!("reader-1")));
        assert_eq!(shown["scope"], format!("/subscriptions/{GUID}"));
        // Once the right is there, it catches up.
        state.lock().unwrap().status = 200;
        round(&mut pg, &place, START + 120, MailLang::Ko).await.expect("round");
        assert!(take(&state).iter().any(|one| one.contains("newState=Closed")));
        assert_eq!(stored(&db, "runtime:alert-desk:azure:a").await["stage"], "resolved");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_subscription_without_the_right_does_not_hold_up_the_others() {
    with_test_database(|db| async move {
        const OTHER: &str = "00000000-0000-0000-0000-000000000002";
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let (arm, state) = other().await;
        let place = Place::Azure { arm, token: Ok("a.eyJvaWQiOiJyZWFkZXItMSJ9.c".into()) };
        says(&state, json!({"properties": {"essentials": {"alertState": "New"}}}));
        round(&mut pg, &place, START, MailLang::Ko).await.expect("first round");
        // More alerts without the right than one round takes, and all of them before the one that has it.
        for (n, subscription) in (0..12).map(|n| (n, GUID)).chain([(12, OTHER)]) {
            let id = format!("a{n}");
            alert(&db, &id, START + 10 + n, json!({})).await;
            remember_azure_alert(&mut pg, &id, &format!("/subscriptions/{subscription}/providers/Microsoft.AlertsManagement/alerts/00000000-0000-0000-0000-0000000001{n:02}")).await;
        }
        for at in [30, 31] {
            round(&mut pg, &place, START + at, MailLang::Ko).await.expect("round");
        }
        db.query("UPDATE state_kv SET value = value || '{\"state\":\"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%'").await;
        take(&state);

        // The identity may read everywhere, and change only in the other subscription.
        state.lock().unwrap().refuses = format!("POST /subscriptions/{GUID}/");
        for at in 60..68 {
            round(&mut pg, &place, START + at, MailLang::Ko).await.expect("round");
            let shown = stored(&db, "runtime:alert-desk-state:azure").await;
            assert_eq!((&shown["problem"], &shown["scope"]), (&json!("desk_not_allowed"), &json!(format!("/subscriptions/{GUID}"))), "it stays visible");
        }
        assert_eq!(stored(&db, "runtime:alert-desk:azure:a12").await["stage"], "acknowledged");
        let asked = take(&state);
        assert_eq!(asked.iter().filter(|one| one.starts_with("POST") && one.contains(GUID)).count(), 8, "one try for the subscription in each round");

        // After more rounds than a wrong content gets, the right is given and everything catches up.
        state.lock().unwrap().refuses = String::new();
        for at in [90, 91] {
            round(&mut pg, &place, START + at, MailLang::Ko).await.expect("round");
        }
        for n in 0..12 {
            assert_eq!(stored(&db, &format!("runtime:alert-desk:azure:a{n}")).await["stage"], "acknowledged", "a{n}");
        }
        assert_eq!(stored(&db, "runtime:alert-desk-state:azure").await["problem"], Value::Null);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_record_that_servicenow_refuses_does_not_hold_up_the_others() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let (base, state) = other().await;
        let place = Place::Outside(Desk::ServiceNow { base, sign_in: "name:word".into() });
        round(&mut pg, &place, START, MailLang::En).await.expect("first round");
        let record = |n: i64| format!("0123456789abcdef0123456789abcd{n:02}");
        for n in 0..5 {
            alert(&db, &format!("a{n}"), START + 10 + n, json!({"state": "resolved"})).await;
            db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:alert-desk:servicenow:a{n}', '{}')", json!({"key": "k", "record": record(n), "stage": "open", "outside": "open", "news": START + 10 + n}))).await;
        }
        // Writing is refused. The records are still open there.
        says(&state, json!({"result": {"sys_id": {"value": record(0)}, "state": {"value": "1"}}}));
        state.lock().unwrap().refuses = String::from("PATCH");
        round(&mut pg, &place, START + 30, MailLang::En).await.expect("round");
        assert_eq!(take(&state).iter().filter(|one| one.starts_with("PATCH")).count(), KEPT, "a bounded number of refusals");
        assert_eq!(stored(&db, "runtime:alert-desk-state:servicenow").await["problem"], "desk_not_allowed");
        round(&mut pg, &place, START + 60, MailLang::En).await.expect("round");
        assert!(take(&state).iter().any(|one| one.starts_with("PATCH") && one.contains(&record(4))), "the next ones have their turn");

        // A record that somebody closed takes no more notes. That is no trouble.
        says(&state, json!({"result": {"sys_id": {"value": record(0)}, "state": {"value": "7"}}}));
        for at in [90, 120] {
            round(&mut pg, &place, START + at, MailLang::En).await.expect("round");
        }
        assert_eq!(stored(&db, "runtime:alert-desk:servicenow:a4").await["stage"], "resolved");
        assert_eq!(stored(&db, "runtime:alert-desk-state:servicenow").await["problem"], Value::Null);
    })
    .await;
}

#[test]
fn only_the_address_of_an_alert_goes_into_a_request_that_changes_it() {
    let good = format!("/subscriptions/{GUID}/providers/Microsoft.AlertsManagement/alerts/{GUID}");
    let below = format!("/subscriptions/{GUID}/resourceGroups/rg/providers/Microsoft.Web/sites/a/providers/Microsoft.AlertsManagement/alerts/{GUID}");
    assert!(is_azure_alert(&good) && is_azure_alert(&below));
    for bad in [
        String::new(),
        format!("{good}?x=1"),
        format!("{good}/changestate"),
        good.replace("alerts/", "alerts/../"),
        good.replace("AlertsManagement", "Compute"),
        format!("https://elsewhere.example.com{good}"),
    ] {
        assert!(!is_azure_alert(&bad), "{bad}");
    }
}
