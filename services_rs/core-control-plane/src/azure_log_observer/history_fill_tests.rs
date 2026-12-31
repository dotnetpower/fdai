// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The past is filled once, goes on after a stop, and raises nothing.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use crate::test_database::{with_test_database, TestDatabase};
use std::sync::atomic::AtomicUsize;

const NSG: &str = "Microsoft.Network/networkSecurityGroups";

fn hours(value: i64) -> i64 {
    value * HOUR_MS
}

#[test]
fn a_busy_gap_is_cut_every_six_hours_and_the_newest_part_comes_first() {
    let gaps = [(hours(20), hours(32)), (hours(60), hours(61)), (hours(70), hours(70) + 1_000)];
    let parts = parts_of(&gaps, |_| false);
    assert_eq!(parts, [(hours(60), hours(61)), (hours(30), hours(32)), (hours(24), hours(30)), (hours(20), hours(24))]);
    assert_eq!(parts_of(&gaps, |_| true), [(hours(60), hours(61)), (hours(24), hours(32)), (hours(20), hours(24))]);
}

#[test]
fn a_time_is_quiet_when_its_age_has_few_events() {
    let ages = [(7, 20_000.0), (30, 50.0), (90, 9_000.0)].map(|(days, events_a_day)| Age { days, events_a_day, rows_a_day: 0.0 }).to_vec();
    let check = Check { ages, ..Check::default() };
    assert_eq!([3, 7, 8, 30, 31, 91].map(|days| check.is_quiet(days * DAY_MS)), [false, false, true, true, false, false]);
    assert!(!Check::default().is_quiet(0), "without a check nothing is known");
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
    /// Events of one page, or zero for all.
    page_size: usize,
    /// Requests that run now, for each subscription, and the most at once for one and for all.
    open: std::sync::Mutex<(BTreeMap<String, usize>, usize, usize)>,
    graph_requests: AtomicUsize,
    /// The subscription of every request, in order.
    asked: std::sync::Mutex<Vec<(String, std::time::Instant)>>,
    /// Every request takes this long.
    takes: Duration,
    /// How long one part may take, or zero for a minute.
    limit: Duration,
    /// The least time between two requests for one subscription.
    between: Duration,
    /// Azure refuses more than this in one tenth of a second for a subscription. Zero is no limit.
    allowed: usize,
    refused: AtomicUsize,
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
        if self.page_size == 0 {
            return Ok(json!({ "value": value }));
        }
        let skip: usize = path.split("&$skipToken=").nth(1).map_or(0, |raw| raw.parse().expect("number"));
        let base = path.split("&$skipToken=").next().expect("path");
        let rest = value.len().saturating_sub(skip + self.page_size);
        let page: Vec<Value> = value.into_iter().skip(skip).take(self.page_size).collect();
        let next = (rest > 0).then(|| format!("{ARM_BASE_URL}{base}&$skipToken={}", skip + self.page_size));
        Ok(json!({ "value": page, "nextLink": next }))
    }

    /// Like [`Self::page`], and notes how many requests run at the same time.
    async fn timed_page(&self, path: &str) -> Result<Value, String> {
        let sub = path.split('/').nth(2).expect("subscription").to_string();
        let is_refused = {
            let mut asked = self.asked.lock().expect("lock");
            asked.push((sub.clone(), std::time::Instant::now()));
            let lately = asked.iter().filter(|(of, at)| *of == sub && at.elapsed() < Duration::from_millis(100)).count();
            self.allowed > 0 && lately > self.allowed
        };
        if is_refused {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return Err(String::from("http 429: ActivityLogSubscriptionThrottledError"));
        }
        {
            let mut open = self.open.lock().expect("lock");
            let of = open.0.entry(sub.clone()).or_default();
            *of += 1;
            let of = *of;
            open.1 = open.1.max(of);
            open.2 = open.2.max(open.0.values().sum());
        }
        tokio::time::sleep(self.takes).await;
        *self.open.lock().expect("lock").0.entry(sub).or_default() -= 1;
        self.page(path)
    }

    async fn fill(&self, db: &TestDatabase, subs: &[&str], request: &str, is_stopped: &AtomicBool) -> Status {
        let page = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { self.timed_page(&path).await }) };
        let graph = |body: Value| -> SourceFuture<'_, Value> {
            Box::pin(async move {
                self.graph_requests.fetch_add(1, Ordering::SeqCst);
                assert!(body["query"].as_str().is_some_and(|query| query.starts_with("resourcechanges")));
                Ok(json!({ "data": [{ "cid": "c-w-changed", "names": ["properties.provisioningState", "properties.securityRules"], "power": "",
                    "rid": format!("/subscriptions/sub-a/resourceGroups/RG/providers/{NSG}/w-changed") }] }))
            })
        };
        let groups = BTreeMap::new();
        let targets = subs.iter().map(|id| ((*id).to_string(), read_target(id, &groups))).collect();
        let request = Request { id: String::from(request), days: 7, action: String::from("start") };
        let before = status(db).await;
        let pace = Pace {
            between_requests: self.between,
            after_refusal: self.between * 5,
            after_failure: Duration::ZERO,
            part_limit: if self.limit.is_zero() { Duration::from_secs(60) } else { self.limit },
        };
        fill(&db.cfg, Azure { page: &page, graph: &graph }, targets, &request, before, is_stopped, pace).await.expect("filled");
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
async fn a_busy_part_is_read_page_by_page_and_only_once() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let mut log = Log {
            // Three events in each hour of two days, so a part has 18.
            events: (0..144).map(|at| ("sub-a", event("sub-a", &format!("w{at}"), &write, "Succeeded", 24 + at / 3))).collect(),
            page_size: 1,
            ..Log::default()
        };
        // One hour has more than the 25 pages of a normal read.
        for at in 0..40 {
            log.events.push(("sub-a", event("sub-a", &format!("v{at}"), &write, "Succeeded", 30)));
        }
        let done = log.fill(&db, &["sub-a"], "one", &AtomicBool::new(false)).await;
        let of = &done.subscriptions["sub-a"];
        assert_eq!((of.state.as_str(), of.added, of.events, of.filled_ms), ("done", 184, 184, of.total_ms));
        // One request for each event, and one for each part without any.
        assert!(of.requests < 184 + 30 && of.requests == log.requests.load(Ordering::SeqCst) as u64, "{of:?}");
        assert!(log.open.lock().expect("lock").1 <= PARTS_AT_ONCE);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_part_that_takes_too_long_is_cut_in_half() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let log = Log {
            events: (0..24).map(|at| ("sub-a", event("sub-a", &format!("w{at}"), &write, "Succeeded", 24 + at))).collect(),
            page_size: 1,
            takes: Duration::from_millis(60),
            limit: Duration::from_millis(200),
            ..Log::default()
        };
        let done = log.fill(&db, &["sub-a"], "one", &AtomicBool::new(false)).await;
        let of = &done.subscriptions["sub-a"];
        assert_eq!((of.state.as_str(), of.added, of.filled_ms), ("done", 24, of.total_ms));
        assert_eq!(db.scalar("SELECT count(*)::text FROM inventory_observation_journal").await, "24");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn sixty_subscriptions_never_ask_too_much_at_once() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let ids: Vec<&'static str> = (0..60).map(|at| &*Box::leak(format!("sub-{at:02}").into_boxed_str())).collect();
        let log = Log {
            events: ids.iter().map(|id| (*id, event(id, &format!("w-{id}"), &write, "Succeeded", 30))).collect(),
            takes: Duration::from_millis(5),
            // Azure is busy now and then.
            fails: AtomicUsize::new(2),
            ..Log::default()
        };
        let done = log.fill(&db, &ids, "one", &AtomicBool::new(false)).await;
        assert_eq!(done.subscriptions.values().filter(|of| of.state == "done" && of.added == 1).count(), 60);
        let (_, of_one, of_all) = *log.open.lock().expect("lock");
        assert!(of_one <= PARTS_AT_ONCE && of_all <= PARTS_AT_ONCE * AT_ONCE, "{of_one} {of_all}");
        assert_eq!(log.graph_requests.load(Ordering::SeqCst), 60, "one question for each day with a change");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_fill_stays_below_the_limit_of_azure_and_waits_when_it_is_reached() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let events_of = |sub: &'static str| (0..60).map(|at| (sub, event(sub, &format!("{sub}-{at}"), &write, "Succeeded", 30))).collect();
        let log = Log { events: events_of("sub-a"), page_size: 1, between: Duration::from_millis(20), allowed: 8, ..Log::default() };
        let done = log.fill(&db, &["sub-a"], "one", &AtomicBool::new(false)).await;
        assert_eq!((done.subscriptions["sub-a"].added, log.refused.load(Ordering::SeqCst)), (60, 0));
        // Someone else uses most of what Azure allows.
        let log = Log { events: events_of("sub-b"), page_size: 1, between: Duration::from_millis(20), allowed: 3, ..Log::default() };
        let done = log.fill(&db, &["sub-b"], "two", &AtomicBool::new(false)).await;
        let of = &done.subscriptions["sub-b"];
        assert_eq!((of.state.as_str(), of.added, of.filled_ms), ("done", 60, of.total_ms), "{of:?}");
        assert!(log.refused.load(Ordering::SeqCst) > 0);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_slow_subscription_never_holds_up_the_others() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let log = Log {
            events: (0..400).map(|at| ("slow", event("slow", &format!("w{at}"), &write, "Succeeded", 30))).collect(),
            page_size: 1,
            takes: Duration::from_millis(20),
            ..Log::default()
        };
        let done = log.fill(&db, &["quick", "slow"], "one", &AtomicBool::new(false)).await;
        assert!(done.subscriptions.values().all(|of| of.state == "done"), "{done:?}");
        let asked = log.asked.lock().expect("lock");
        let last = |sub: &str| asked.iter().rposition(|(of, _)| of == sub).expect("asked");
        // The slow one is still in its last week when the quick one has all of its time.
        assert!(last("quick") + 100 < last("slow"), "{} {}", last("quick"), last("slow"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_check_says_what_can_be_read_and_how_much() {
    with_test_database(|db| async move {
        let write = format!("{NSG}/write");
        let log = Log {
            // Two events an hour in the last week and one before, and every second one is a completed change.
            events: (0..90 * 24)
                .flat_map(|at| [at, at].into_iter().take(if at < 7 * 24 { 2 } else { 1 }).enumerate())
                .map(|(nth, at)| ("sub-a", event("sub-a", "w", &write, if (at + nth as i64) % 2 == 0 { "Succeeded" } else { "Started" }, at)))
                .collect(),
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
        let ages: Vec<_> = a.ages.iter().map(|age| (age.days, age.events_a_day as i64)).collect();
        assert!(a.state == "ok" && ages.iter().map(|age| age.0).eq(ROUNDS), "{a:?}");
        // The test log has an event at both ends of a sample, so it counts slightly more.
        assert!((44..=57).contains(&ages[0].1) && (22..=28).contains(&ages[1].1) && (22..=28).contains(&ages[2].1), "{a:?}");
        assert!((0.4..=0.6).contains(&(a.rows_a_day / a.events_a_day)), "{a:?}");
        assert_eq!((checks.subscriptions["sub-b"].state.as_str(), checks.subscriptions["sub-b"].events_a_day), ("denied", 0.0));
    })
    .await;
}
