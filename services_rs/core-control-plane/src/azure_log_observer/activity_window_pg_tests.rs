// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests: no activity event is missed, and none raises an alert twice.
#![allow(clippy::expect_used, clippy::panic)]

use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
use super::super::{activity_alerts, persistence::persist_activity_outcome};
use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::serde_json::json;

const SUB: &str = "sub-test";
const NSG: &str = "Microsoft.Network/networkSecurityGroups";

/// The Activity Log of Azure: the age in minutes and the name of each deleted resource. `None` refuses.
type Log = Option<Vec<(i64, String)>>;

fn log(events: &[(i64, &str)]) -> Log {
    Some(events.iter().map(|(age, name)| (*age, (*name).to_string())).collect())
}

fn bound(path: &str, word: &str) -> Option<i64> {
    let rest = path.split(&format!("eventTimestamp%20{word}%20%27")).nth(1)?;
    parse_iso8601_utc_ms(&rest.split("%27").next()?.replace("%3A", ":"))
}

fn page(log: &Log, start_ms: i64, path: &str) -> Result<Value, String> {
    let Some(events) = log else { return Err(String::from("http 500: no")) };
    let from = bound(path, "ge").expect("the request names its start");
    let to = bound(path, "le").unwrap_or(i64::MAX);
    let value: Vec<Value> = events
        .iter()
        .map(|(age, name)| (start_ms - age * MINUTE_MS, name))
        .filter(|(at, _)| (from..=to).contains(at))
        .map(|(at, name)| {
            let is_threat = name.starts_with("threat");
            let operation = if is_threat { String::from("Microsoft.Authorization/elevateAccess/action") } else { format!("{NSG}/delete") };
            json!({ "eventDataId": name, "correlationId": name, "operationName": { "value": operation },
                    "status": { "value": "Succeeded" }, "level": "Informational", "caller": "a@example.com",
                    "eventTimestamp": format_iso_utc(at), "resourceType": { "value": NSG },
                    "resourceId": format!("/subscriptions/{SUB}/resourceGroups/rg/providers/{NSG}/{name}") })
        })
        .collect();
    Ok(json!({ "value": value }))
}

/// One cycle of a service that started `up_ms` ago: the alerts it raised and what it read.
async fn cycle(db: &TestDatabase, state: &AzureLogObserverState, log: &Log, start_ms: i64) -> (usize, ActivityLogOutcome) {
    let get = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { page(log, start_ms, &path) }) };
    let read = state.read_activity_log_through(&get, &db.dsn, &[String::from(SUB)]).await;
    let alerts = activity_alerts::plan(&read, &ActiveMutes::default());
    state.activity_memory.remember(&alerts.raised);
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
    let left = persist_activity_outcome(&mut client, &read, &alerts.threats, Duration::ZERO, &format_iso_utc(now_ms())).await.expect("stored");
    state.activity_memory.store(&mut client, &read, &alerts, left).await;
    (alerts.raised.len(), read)
}

async fn set_window(db: &TestDatabase, read_minutes_ago: i64) {
    let window = Window::new(now_ms() - read_minutes_ago * MINUTE_MS);
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
    save(&mut client, &BTreeMap::from([(scope_of(SUB), window)])).await.expect("saved");
}

async fn starts_minutes_ago(db: &TestDatabase) -> i64 {
    let sql = format!("SELECT value->'{}'->>'from' FROM state_kv WHERE key = '{WINDOW_KEY}'", scope_of(SUB));
    let from: i64 = db.scalar(&sql).await.parse().expect("a stored start");
    (now_ms() - from) / MINUTE_MS
}

/// The time that waits for its read, in minutes ago.
async fn behind(db: &TestDatabase) -> Vec<(i64, i64)> {
    let sql = format!("SELECT value->'{}'->'behind' FROM state_kv WHERE key = '{WINDOW_KEY}'", scope_of(SUB));
    let parts: Vec<Behind> = serde_json::from_str(&db.scalar(&sql).await).expect("parts");
    parts.iter().map(|part| ((now_ms() - part.from) / MINUTE_MS, (now_ms() - part.to) / MINUTE_MS)).collect()
}

async fn journal(db: &TestDatabase) -> String {
    let sql = "SELECT coalesce(string_agg(properties->>'event_id', ' ' ORDER BY properties->>'event_id'), '') \
               FROM inventory_observation_journal WHERE properties ? 'event_id'";
    db.scalar(sql).await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn nothing_is_missed_after_a_long_stop_and_nothing_is_told_twice() {
    with_test_database(|db| async move {
        let t0 = now_ms();
        let service = AzureLogObserverState::from_env();
        // A new installation starts with the last 30 minutes.
        let (raised, read) = cycle(&db, &service, &log(&[(300, "w-old"), (10, "w-a")]), t0).await;
        assert_eq!((raised, read.windows.by_scope[&scope_of(SUB)].gap), (1, None));
        assert_eq!(cycle(&db, &service, &log(&[(300, "w-old"), (10, "w-a")]), t0).await.0, 0);
        // The same after a restart, because the database knows it.
        let service = AzureLogObserverState::from_env();
        assert_eq!(cycle(&db, &service, &log(&[(10, "w-a")]), t0).await.0, 0);

        // Off for eight hours, more than one part of a read, and the first read after that fails.
        set_window(&db, 480).await;
        let service = AzureLogObserverState::from_env();
        let (_, failed) = cycle(&db, &service, &None, t0).await;
        assert_eq!((failed.status.as_str(), starts_minutes_ago(&db).await, behind(&db).await), ("degraded", 60, vec![(510, 60)]));
        let after = log(&[(470, "w-first"), (200, "w-mid"), (100, "w-late"), (1, "w-now")]);
        let (raised, read) = cycle(&db, &service, &after, t0).await;
        let gap = read.windows.by_scope[&scope_of(SUB)].gap.expect("a gap");
        assert!(gap.why == Why::Stopped && (gap.until_ms - gap.since_ms) / MINUTE_MS >= 479);
        assert_eq!((raised, read.status.as_str(), starts_minutes_ago(&db).await, behind(&db).await), (4, "healthy", 30, Vec::new()));
        let spans = "SELECT concat_ws(' ', round(sum((s->>1)::numeric - (s->>0)::numeric) / 60000), (array_agg(s->>2 ORDER BY s->>0))[1]) \
                     FROM state_kv, jsonb_each(value) e, jsonb_array_elements(e.value) s WHERE state_kv.key = 'runtime:change-history:read:v1'";
        assert_eq!(db.scalar(spans).await, "510 late", "no minute of the stop is missing");
        assert_eq!(journal(&db).await, "w-a w-first w-late w-mid w-now");
        let (raised, read) = cycle(&db, &service, &after, t0).await;
        assert_eq!((raised, read.windows.by_scope[&scope_of(SUB)].gap), (0, None), "only the first read is late");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_updated_installation_goes_on_where_the_old_version_stopped() {
    with_test_database(|db| async move {
        let source = json!({ "status": "healthy", "observed_at": format_iso_utc(now_ms() - 120 * MINUTE_MS) });
        db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('{SOURCE_KEY}', '{source}'::jsonb) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"))
            .await;
        let service = AzureLogObserverState::from_env();
        let events = log(&[(300, "u-before"), (100, "u-during")]);
        assert_eq!(cycle(&db, &service, &events, now_ms()).await.0, 1);
        assert_eq!(journal(&db).await, "u-during");
    })
    .await;
}

/// The records of the version before an update: an alert about `event` and what a channel said.
async fn old_threat(db: &TestDatabase, event: &str, states: &[&str]) {
    let alert = json!({ "alert_id": format!("id-{event}"), "source_table": "azure_log_observer", "evidence_digest": event });
    db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:operational-alert:id-{event}', '{alert}'::jsonb)")).await;
    for (n, state) in states.iter().enumerate() {
        let receipt = json!({ "alert_id": format!("id-{event}"), "state": state });
        db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:alert-delivery:{event}-{n}', '{receipt}'::jsonb)")).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn after_an_update_only_a_delivered_alert_is_not_sent_again() {
    with_test_database(|db| async move {
        let source = json!({ "status": "healthy", "observed_at": format_iso_utc(now_ms() - MINUTE_MS) });
        let item = |event: &str, scope: String| {
            json!({ "source": "azure_log_observer", "scope": scope, "dedup_key": format!("old-{event}"), "approval_status": "pending",
                    "body": format!("Operation {NSG}/delete by caller=a@example.com ip= (event={event})") })
        };
        let inbox = json!({ "items": [item("h-inbox", scope_of(SUB)), item("h-elsewhere", scope_of("another"))] });
        db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('{SOURCE_KEY}', '{source}'::jsonb), \
             ('operator-state:inbox:realtime-alerts', '{inbox}'::jsonb) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"))
            .await;
        old_threat(&db, "threat-delivered", &["accepted", "delivered"]).await;
        old_threat(&db, "threat-one-failed", &["accepted", "failed"]).await;
        old_threat(&db, "threat-no-receipt", &[]).await;
        let events = log(&[
            (5, "threat-delivered"), (5, "threat-one-failed"), (5, "threat-no-receipt"), (5, "threat-unknown"),
            (5, "h-inbox"), (5, "h-elsewhere"), (0, "h-new"),
        ]);
        let t0 = now_ms();
        // The first read fails, and the comparison is still made after a restart.
        cycle(&db, &AzureLogObserverState::from_env(), &None, t0).await;
        let service = AzureLogObserverState::from_env();
        let (raised, read) = cycle(&db, &service, &events, t0).await;
        assert_eq!(raised, 6, "all but the delivered one");
        assert_eq!(read.windows.maybe_told.values().collect::<Vec<_>>(), ["old-h-inbox"]);
        assert!(!read.windows.by_scope[&scope_of(SUB)].follows_older);
        let threats = activity_alerts::plan(&read, &ActiveMutes::default()).threats;
        assert!(threats.contains_key("threat-one-failed") && !threats.contains_key("threat-delivered"));
        let (raised, read) = cycle(&db, &AzureLogObserverState::from_env(), &events, t0).await;
        assert_eq!((raised, read.windows.maybe_told.len()), (0, 0), "only the first read compares");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn records_that_cannot_be_read_hide_no_alert() {
    with_test_database(|db| async move {
        let source = json!({ "status": "healthy", "observed_at": format_iso_utc(now_ms() - MINUTE_MS) });
        db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('{SOURCE_KEY}', '{source}'::jsonb), \
             ('operator-state:inbox:realtime-alerts', '{{\"items\": 7}}'::jsonb) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"))
            .await;
        old_threat(&db, "threat-sent", &["accepted"]).await;
        let (raised, _) = cycle(&db, &AzureLogObserverState::from_env(), &log(&[(5, "threat-sent"), (5, "r-a")]), now_ms()).await;
        assert_eq!(raised, 2);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn events_that_do_not_fit_into_a_cycle_keep_the_start_back() {
    with_test_database(|db| async move {
        let limit = crate::azure_log_observer_telemetry::MAX_ACTIVITY_EVENTS_PERSISTED_PER_CYCLE;
        set_window(&db, 400).await;
        let mut service = AzureLogObserverState::from_env();
        let names: Vec<(i64, String)> = (0..limit + 5).map(|n| (if n < limit { 390 } else { 200 }, format!("left-{n}"))).collect();
        let now = now_ms();
        // Alerts about all of them, and the rows that are left wait for the next cycle.
        let get = |path: String| -> SourceFuture<'_, Value> {
            let mut answer = page(&Some(names.clone()), now, &path);
            for event in answer.as_mut().expect("page")["value"].as_array_mut().expect("events") {
                event["operationName"]["value"] = json!("Microsoft.Test/things/write");
            }
            Box::pin(async move { answer })
        };
        for (starts, waits, rows) in [(30, vec![(200, 60)], limit), (30, Vec::new(), limit + 5)] {
            let read = service.read_activity_log_through(&get, &db.dsn, &[String::from(SUB)]).await;
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
            let left = persist_activity_outcome(&mut client, &read, &Default::default(), Duration::ZERO, &format_iso_utc(now)).await.expect("stored");
            service.activity_memory.store(&mut client, &read, &Default::default(), left).await;
            assert_eq!((starts_minutes_ago(&db).await, behind(&db).await), (starts, waits));
            assert_eq!(db.scalar("SELECT count(*)::text FROM inventory_observation_journal").await, rows.to_string());
            service = AzureLogObserverState::from_env();
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_event_that_the_database_refuses_does_not_stop_the_others() {
    with_test_database(|db| async move {
        let service = AzureLogObserverState::from_env();
        for (events, waits) in [(&[(100, "x-bad")][..], vec![(100, 60)]), (&[(100, "x-bad"), (90, "x-good")][..], Vec::new())] {
            set_window(&db, 200).await;
            let now = now_ms();
            let get = |path: String| -> SourceFuture<'_, Value> {
                let mut answer = page(&log(events), now, &path);
                for event in answer.as_mut().expect("page")["value"].as_array_mut().expect("events") {
                    if event["eventDataId"] == "x-bad" {
                        event["level"] = json!("not\u{0}valid");
                    }
                }
                Box::pin(async move { answer })
            };
            let read = service.read_activity_log_through(&get, &db.dsn, &[String::from(SUB)]).await;
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
            let left = persist_activity_outcome(&mut client, &read, &Default::default(), Duration::ZERO, &format_iso_utc(now)).await.expect("stored");
            service.activity_memory.store(&mut client, &read, &Default::default(), left).await;
            assert_eq!((starts_minutes_ago(&db).await, behind(&db).await), (30, waits));
        }
        assert_eq!(journal(&db).await, "x-good");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_present_never_waits_for_a_long_past() {
    with_test_database(|db| async move {
        set_window(&db, 300).await;
        let t0 = now_ms();
        let names = [(290, "p-1"), (200, "p-2"), (130, "p-3"), (61, "p-4"), (2, "p-now")];
        // Azure is so slow that one cycle cannot read more than an hour of the past.
        let get = |path: String| -> SourceFuture<'_, Value> {
            let from = bound(&path, "ge").expect("a start");
            let is_too_much = bound(&path, "le").is_some_and(|to| to - from > 60 * MINUTE_MS);
            let answer = if is_too_much { Err(String::from(TOO_LATE)) } else { page(&log(&names), t0, &path) };
            Box::pin(async move { answer })
        };
        let (mut raised, mut told, mut left) = (Vec::new(), 0, Vec::new());
        for at in 0..14 {
            // A restart after every cycle loses nothing.
            let service = AzureLogObserverState::from_env();
            let read = service.read_activity_log_through(&get, &db.dsn, &[String::from(SUB)]).await;
            assert_eq!(read.status, "healthy");
            let alerts = activity_alerts::plan(&read, &ActiveMutes::default());
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
            let waits = persist_activity_outcome(&mut client, &read, &alerts.threats, Duration::ZERO, &format_iso_utc(now_ms())).await.expect("stored");
            service.activity_memory.store(&mut client, &read, &alerts, waits).await;
            if at == 0 {
                assert_eq!((alerts.raised.len(), journal(&db).await.as_str(), starts_minutes_ago(&db).await), (1, "p-now", 30));
                assert!(read.windows.by_scope[&scope_of(SUB)].gap.is_some_and(|gap| gap.goes_on));
            }
            raised.extend(alerts.raised.iter().map(|one| one.key.clone()));
            told += alerts.told_apart;
            left = behind(&db).await;
            if left.is_empty() {
                break;
            }
        }
        assert_eq!((left.len(), raised.len(), told), (0, 5, 5));
        assert_eq!(db.scalar(&format!("SELECT value->'{}'->>'held' FROM state_kv WHERE key = '{WINDOW_KEY}'", scope_of(SUB))).await, "0");
        assert_eq!(journal(&db).await, "p-1 p-2 p-3 p-4 p-now");
        let service = AzureLogObserverState::from_env();
        let (again, read) = cycle(&db, &service, &log(&names), t0).await;
        assert_eq!((again, read.windows.by_scope[&scope_of(SUB)].gap), (0, None));
    })
    .await;
}

#[test]
fn what_waits_goes_back_to_the_part_it_came_from() {
    let part = |from: i64, to: i64| Behind { from, to, since: from, stopped: true, step: LONGEST_STEP_MS };
    let mut window = Window { from: 950, head_from: 900, behind: vec![part(100, 100), part(800, 900)], ..Window::default() };
    window.read_again(&[960, 920, 850, 870, 60]);
    let parts: Vec<_> = window.behind.iter().map(|part| (part.from, part.to)).collect();
    assert_eq!((window.from, parts), (920, vec![(60, 100), (800, 900)]));
}
