// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The past is filled once, goes on after a stop, and raises nothing.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use std::sync::atomic::AtomicUsize;

const NSG: &str = "Microsoft.Network/networkSecurityGroups";

fn hours(value: i64) -> i64 {
    value * HOUR_MS
}

#[test]
fn a_gap_is_cut_at_midnight_and_the_newest_day_comes_first() {
    let parts = days_of(&[(hours(20), hours(50)), (hours(60), hours(61)), (hours(70), hours(70) + 1_000)]);
    assert_eq!(parts, [(hours(60), hours(61)), (hours(48), hours(50)), (hours(24), hours(48)), (hours(20), hours(24))]);
}

#[test]
fn the_period_stays_inside_what_azure_keeps() {
    let now = 200 * DAY_MS;
    assert_eq!(period(7, now), (193 * DAY_MS, now - OVERLAP_MS));
    assert_eq!(period(400, now).0, 110 * DAY_MS + 10 * MINUTE_MS);
}

#[test]
fn a_run_that_did_not_end_goes_on_and_a_finished_one_does_not_start_again() {
    let request = Request { id: String::from("a"), days: 7, action: String::from("start") };
    let status = |id: &str, state: &str| Status { request_id: String::from(id), state: String::from(state), ..Status::default() };
    assert!(is_open(&request, &Status::default()));
    assert!(is_open(&request, &status("a", "running")));
    assert!(!is_open(&request, &status("a", "done")) && !is_open(&request, &status("a", "stopped")));
    assert!(is_open(&request, &status("b", "stopped")));
    assert!(!is_open(&Request { action: String::from("stop"), ..request }, &status("a", "running")));
}

/// An event of the Activity Log, `ago` hours before now.
fn event(sub: &str, name: &str, operation: &str, status: &str, ago_hours: i64) -> Value {
    json!({ "eventDataId": name, "correlationId": format!("C-{name}"), "operationName": { "value": operation },
            "status": { "value": status }, "level": "Informational", "caller": "a@example.com",
            "eventTimestamp": format_iso_utc(now_ms() - hours(ago_hours)), "resourceType": { "value": NSG },
            "resourceId": format!("/subscriptions/{sub}/resourceGroups/rg/providers/{NSG}/{name}") })
}

fn bound(path: &str, word: &str) -> i64 {
    let rest = path.split(&format!("eventTimestamp%20{word}%20%27")).nth(1).expect("both ends are named");
    parse_iso8601_utc_ms(&rest.split("%27").next().expect("end").replace("%3A", ":")).expect("time")
}

/// The Activity Log of all subscriptions. `denied` refuses, and `fails` is the number of failures to come.
#[derive(Default)]
struct Log {
    events: Vec<(&'static str, Value)>,
    denied: &'static str,
    fails: AtomicUsize,
    requests: AtomicUsize,
    /// Every request takes this long.
    takes: Duration,
    /// How long one part may take, or zero for a minute.
    limit: Duration,
}

impl Log {
    fn page(&self, path: &str) -> Result<Value, String> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        if !self.denied.is_empty() && path.contains(self.denied) {
            return Err(String::from("http 403: AuthorizationFailed"));
        }
        if self.fails.load(Ordering::SeqCst) > 0 {
            self.fails.fetch_sub(1, Ordering::SeqCst);
            return Err(String::from("http 503: busy"));
        }
        let (from, to) = (bound(path, "ge"), bound(path, "le"));
        let of = self.events.iter().filter(|(sub, _)| path.contains(sub)).map(|(_, event)| event.clone());
        let value: Vec<Value> = of
            .filter(|event| (from..=to).contains(&event["eventTimestamp"].as_str().and_then(parse_iso8601_utc_ms).expect("time")))
            .collect();
        Ok(json!({ "value": value }))
    }

    async fn fill(&self, db: &TestDatabase, subs: &[&str], request: &str, is_stopped: &AtomicBool) -> Status {
        let page = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { tokio::time::sleep(self.takes).await; self.page(&path) }) };
        let graph = |body: Value| -> SourceFuture<'_, Value> {
            Box::pin(async move {
                assert!(body["query"].as_str().is_some_and(|query| query.starts_with("resourcechanges")));
                Ok(json!({ "data": [{ "cid": "c-w-changed", "names": ["properties.provisioningState", "properties.securityRules"], "power": "",
                    "rid": format!("/subscriptions/sub-a/resourceGroups/RG/providers/{NSG}/w-changed") }] }))
            })
        };
        let groups = BTreeMap::new();
        let targets = subs.iter().map(|id| ((*id).to_string(), read_target(id, &groups))).collect();
        let request = Request { id: String::from(request), days: 7, action: String::from("start") };
        let before = status(db).await;
        fill(&db.cfg, Azure { page: &page, graph: &graph }, targets, &request, before, is_stopped, (Duration::ZERO, if self.limit.is_zero() { Duration::from_secs(60) } else { self.limit })).await.expect("filled");
        status(db).await
    }
}

async fn status(db: &TestDatabase) -> Status {
    asked(&db.cfg).await.expect("read").status
}

async fn rows(db: &TestDatabase) -> String {
    let sql = "SELECT coalesce(string_agg(properties->>'event_id' || ':' || source_revision || ':' || coalesce(properties->>'risk', '-'), ' ' \
               ORDER BY properties->>'event_id'), '') FROM inventory_observation_journal";
    db.scalar(sql).await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_past_is_filled_once_and_only_where_it_is_missing() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let log = Log {
            events: vec![
                ("sub-a", event("sub-a", "w-changed", &write, "Succeeded", 30)),
                ("sub-a", event("sub-a", "x-failed", &write, "Failed", 31)),
                ("sub-a", event("sub-a", "x-read", "Microsoft.Storage/storageAccounts/listKeys/action", "Succeeded", 32)),
                ("sub-a", event("sub-a", "w-known", &write, "Succeeded", 80)),
                ("sub-a", event("sub-a", "x-live", &write, "Succeeded", 5)),
                ("sub-a", event("sub-a", "x-old", &write, "Succeeded", 24 * 8)),
                ("sub-b", event("sub-b", "w-other", "Microsoft.Authorization/elevateAccess/action", "Succeeded", 100)),
                ("sub-b", event("sub-b", "w-tag", "Microsoft.Resources/tags/write", "Succeeded", 100)),
            ],
            ..Log::default()
        };
        // The service was running for the last ten hours, and one older change is stored already.
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
        let mut read = Spans::from([(scope_of("sub-a"), vec![Span(now_ms() - hours(10), now_ms(), How::Live)])]);
        save(&mut client, READ_KEY, &mut read, now_ms()).await.expect("saved");
        let known = parse_activity_log_event(&log.events[3].1, "sub-a", false).expect("event");
        let key = activity_record::record_key(&known, &HashSet::new(), "").expect("key");
        let props = json!({ "event_id": "w-known" }).to_string();
        assert!(persistence::insert_journal_row(&mut client, &key, &known.resource_id, NSG, "upsert", &props, &known.scope_ref, &write, "Succeeded", &known.timestamp, "live").await.expect("row"));

        let done = log.fill(&db, &["sub-a", "sub-b"], "one", &AtomicBool::new(false)).await;
        assert_eq!(done.state, "done");
        let stored = rows(&db).await;
        assert!(stored.starts_with("w-changed:filled:") && stored.contains("w-known:live:-") && stored.contains("w-tag:filled:-"), "{stored}");
        assert!(!stored.contains("x-"), "{stored}");
        let a = &done.subscriptions["sub-a"];
        assert_eq!((a.state.as_str(), a.added, a.filled_ms), ("done", 1, a.total_ms));
        let names = "SELECT properties->'changed'->>'names' FROM inventory_observation_journal WHERE properties->>'event_id' = 'w-changed'";
        assert_eq!(db.scalar(names).await, r#"["properties.securityRules"]"#);
        // Nothing outside the journal changes, so no screen takes the past for something new.
        assert_eq!(db.scalar("SELECT count(*)::text FROM ontology_resource").await, "0");
        assert_eq!(db.scalar("SELECT count(*)::text FROM state_kv WHERE key LIKE '%alert%' OR key LIKE '%threat-event%'").await, "0");

        // The same request again has nothing to do.
        let requests = log.requests.load(Ordering::SeqCst);
        let again = log.fill(&db, &["sub-a", "sub-b"], "two", &AtomicBool::new(false)).await;
        assert_eq!((again.state.as_str(), again.subscriptions["sub-b"].added), ("done", 0));
        // Only the minutes since the first run can be new, and they are less than one.
        assert_eq!(log.requests.load(Ordering::SeqCst), requests);
        assert_eq!(rows(&db).await, stored);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn one_refused_subscription_stops_no_other_and_a_stop_goes_on_later() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let mut log = Log {
            events: vec![("sub-a", event("sub-a", "w-a", &write, "Succeeded", 30)), ("sub-b", event("sub-b", "w-b", &write, "Succeeded", 30))],
            denied: "sub-b",
            fails: AtomicUsize::new(2),
            ..Log::default()
        };
        let stopped = log.fill(&db, &["sub-a", "sub-b"], "one", &AtomicBool::new(true)).await;
        assert_eq!((stopped.state.as_str(), stopped.subscriptions["sub-a"].state.as_str(), rows(&db).await.as_str()), ("stopped", "waiting", ""));

        let done = log.fill(&db, &["sub-a", "sub-b"], "two", &AtomicBool::new(false)).await;
        let of = |id: &str| (done.subscriptions[id].state.clone(), done.subscriptions[id].reason.clone());
        assert_eq!(of("sub-a"), (String::from("done"), None), "two failures are tried again");
        assert_eq!(of("sub-b"), (String::from("denied"), Some(String::from("http_403"))));
        assert_eq!(done.subscriptions["sub-b"].filled_ms, 0);

        // The permission was given, and only the missing subscription is read.
        log.denied = "";
        let done = log.fill(&db, &["sub-a", "sub-b"], "three", &AtomicBool::new(false)).await;
        assert_eq!((done.subscriptions["sub-a"].added, done.subscriptions["sub-b"].added), (0, 1));
        // A failure that stays ends the subscription and says why.
        log.fails = AtomicUsize::new(usize::MAX);
        let failed = log.fill(&db, &["sub-c"], "four", &AtomicBool::new(false)).await;
        assert_eq!((failed.subscriptions["sub-c"].state.as_str(), failed.subscriptions["sub-c"].reason.as_deref()), ("failed", Some("http_503")));
        assert!(!failed.subscriptions.contains_key("sub-a"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_busy_day_is_stored_piece_by_piece() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let log = Log {
            events: (24..72).map(|ago| ("sub-a", event("sub-a", &format!("w{ago}"), &write, "Succeeded", ago))).collect(),
            // A day is read in four requests, and only about two of them end in time.
            takes: Duration::from_millis(100),
            limit: Duration::from_millis(250),
            ..Log::default()
        };
        let done = log.fill(&db, &["sub-a"], "one", &AtomicBool::new(false)).await;
        let of = &done.subscriptions["sub-a"];
        assert_eq!((of.state.as_str(), of.added, of.filled_ms), ("done", 48, of.total_ms));
        assert_eq!(db.scalar("SELECT count(*)::text FROM inventory_observation_journal").await, "48");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_check_says_what_can_be_read_and_how_much() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let log = Log {
            events: (0..6).map(|at| ("sub-a", event("sub-a", "w", &write, if at < 3 { "Succeeded" } else { "Started" }, 24 + at))).collect(),
            denied: "sub-b",
            ..Log::default()
        };
        let page = |path: String| -> SourceFuture<'_, Value> { let log = &log; Box::pin(async move { log.page(&path) }) };
        let groups = BTreeMap::new();
        let targets = ["sub-a", "sub-b"].iter().map(|id| ((*id).to_string(), read_target(id, &groups))).collect();
        check_all(&db.cfg, &page, targets, 5).await.expect("checked");
        let checks = asked(&db.cfg).await.expect("read").checks;
        assert!(!checks.is_running && checks.asked_ms == 5);
        let a = &checks.subscriptions["sub-a"];
        // One of three days has events: up to six in six hours are 24 a day, so 8 on average.
        assert!(a.state == "ok" && (6.0..=8.0).contains(&a.events_a_day) && a.rows_a_day <= a.events_a_day / 2.0 + 1.0, "{a:?}");
        assert_eq!((checks.subscriptions["sub-b"].state.as_str(), checks.subscriptions["sub-b"].events_a_day), ("denied", 0.0));
    })
    .await;
}
