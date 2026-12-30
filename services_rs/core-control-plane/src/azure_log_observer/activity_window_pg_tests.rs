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
        assert_eq!((failed.status.as_str(), starts_minutes_ago(&db).await), ("degraded", 510));
        let after = log(&[(470, "w-first"), (200, "w-mid"), (100, "w-late"), (1, "w-now")]);
        let (raised, read) = cycle(&db, &service, &after, t0).await;
        let gap = read.windows.by_scope[&scope_of(SUB)].gap.expect("a gap");
        assert!(gap.why == Why::Stopped && (gap.until_ms - gap.since_ms) / MINUTE_MS >= 479);
        assert_eq!((raised, read.status.as_str(), starts_minutes_ago(&db).await), (4, "healthy", 30));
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
        for (starts, rows) in [(200, limit), (30, limit + 5)] {
            let read = service.read_activity_log_through(&get, &db.dsn, &[String::from(SUB)]).await;
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
            let left = persist_activity_outcome(&mut client, &read, &Default::default(), Duration::ZERO, &format_iso_utc(now)).await.expect("stored");
            service.activity_memory.store(&mut client, &read, &Default::default(), left).await;
            assert_eq!(starts_minutes_ago(&db).await, starts);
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
        for (events, starts) in [(&[(100, "x-bad")][..], 100), (&[(100, "x-bad"), (50, "x-good")][..], 30)] {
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
            assert_eq!(starts_minutes_ago(&db).await, starts);
        }
        assert_eq!(journal(&db).await, "x-good");
    })
    .await;
}
