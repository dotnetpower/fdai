// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! After a long stop the newest events are judged first and the past is worked off. The result has to be
//! the same as if everything had been read in the order in which it happened.
#![allow(clippy::expect_used)]

use super::super::collectors::LA_AOAI_15M_KQL;
use super::outage::state_on;
use super::*;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use crate::test_database::with_test_database;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const WHO: &str = "someone@example.invalid";
const DELETE: &str = "Microsoft.Network/networkInterfaces/delete";
const GRANT: &str = "Microsoft.Authorization/roleAssignments/write";
const WIPE: &str = "Microsoft.Insights/diagnosticSettings/delete";
const KEYS: &str = "Microsoft.Storage/storageAccounts/listKeys/action";
const HOST_KEYS: &str = "Microsoft.Web/sites/host/listkeys/action";

/// An Activity Log that answers by time, and only a limited number of requests in one cycle.
struct Log {
    rest: MockSource,
    events: Mutex<Vec<(i64, Value)>>,
    left: Mutex<usize>,
    now: Mutex<i64>,
    page: usize,
}

impl Log {
    fn new(events: Vec<(i64, Value)>) -> Self {
        Self { rest: MockSource::default(), events: Mutex::new(events), left: Mutex::new(usize::MAX), now: Mutex::new(0), page: 200 }
    }
    async fn cycle(&self, state: &MandatoryMonitoringObserverState, now: i64, requests: usize) -> MandatoryMonitoringReport {
        *self.now.lock().unwrap() = now;
        *self.left.lock().unwrap() = requests;
        state.run_fast_lane_with(self, now).await.expect("report")
    }
    fn bound(path: &str, name: &str) -> Option<i64> {
        let at = path.split(&format!("eventTimestamp%20{name}%20%27")).nth(1)?;
        parse_iso8601_utc_ms(&at.split("%27").next()?.replace("%3A", ":"))
    }
}

impl MandatoryTelemetrySource for Log {
    fn query_resource_graph<'a>(&'a self, s: &'a [String], kql: &'a str) -> SourceFuture<'a, Vec<Value>> {
        self.rest.query_resource_graph(s, kql)
    }
    fn query_log_analytics<'a>(&'a self, w: &'a str, kql: &'a str, t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        self.rest.query_log_analytics(w, kql, t)
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        if !path.starts_with("/subscriptions/") || !path.contains("/eventtypes/management/values") {
            return self.rest.arm_get(path);
        }
        let from = Self::bound(path, "ge").unwrap_or(0);
        let mut left = self.left.lock().unwrap();
        if *left == 0 {
            return Box::pin(async { Err(String::from("lane_deadline_exceeded")) });
        }
        *left -= 1;
        let to = Self::bound(path, "le").unwrap_or(i64::MAX).min(*self.now.lock().unwrap());
        let events = self.events.lock().unwrap();
        let mut hits: Vec<&(i64, Value)> = events.iter().filter(|(at, _)| (from..=to).contains(at)).collect();
        // Azure answers with the newest event first.
        hits.sort_by_key(|(at, _)| -at);
        let skip: usize = path.split("&skip=").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
        let page: Vec<Value> = hits.iter().skip(skip).take(self.page).map(|(_, e)| e.clone()).collect();
        let next = skip + self.page;
        let first = path.split("&skip=").next().unwrap_or(path);
        let link = (next < hits.len()).then(|| format!("{}{first}&skip={next}", crate::azure_log_observer::ARM_BASE_URL));
        Box::pin(async move { Ok(json!({ "value": page, "nextLink": link })) })
    }
    fn arm_list_appsettings<'a>(&'a self, r: &'a str) -> SourceFuture<'a, Value> {
        self.rest.arm_list_appsettings(r)
    }
    fn kudu_get<'a>(&'a self, req: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        self.rest.kudu_get(req)
    }
}

fn event(at: i64, operation: &str, name: &str, body: &Value) -> (i64, Value) {
    let group = "/subscriptions/sub-1/resourceGroups/rg/providers";
    let value = json!({
        "eventTimestamp": format_iso_utc(at), "eventDataId": format!("{operation}-{name}-{at}"), "operationId": format!("o-{name}-{at}"), "correlationId": format!("c-{name}-{at}"),
        "operationName": { "value": operation }, "status": { "value": "Succeeded" }, "subStatus": { "value": "" }, "caller": WHO,
        "claims": {}, "httpRequest": { "clientIpAddress": "203.0.113.7" }, "resourceId": format!("{group}/Microsoft.X/things/{name}"),
        "properties": if body.is_null() { json!({}) } else { json!({ "requestbody": body.to_string() }) }
    });
    (at, value)
}

fn act(at: i64, operation: &str, name: &str) -> (i64, Value) {
    event(at, operation, name, &Value::Null)
}

/// Alerts so far, the controls that were ever violated, and whether a chain that ends at `chain` was told.
#[derive(Debug, PartialEq, Eq)]
struct Told {
    alerts: u64,
    controls: BTreeSet<String>,
    chain: bool,
}

fn violated(report: &MandatoryMonitoringReport) -> BTreeSet<String> {
    report.findings.iter().filter(|f| f.status == MandatoryEvaluationStatus::Violated).map(|f| f.control_id.clone()).collect()
}

/// Reads up to a stop, starts again after `hours`, and answers `requests` of every later cycle.
async fn run(events: &[(i64, Value)], stop: i64, back: i64, requests: usize) -> Told {
    run_paged(events, stop, back, requests, 200).await
}

async fn run_paged(events: &[(i64, Value)], stop: i64, back: i64, requests: usize, page: usize) -> Told {
    let log = Log { page, ..Log::new(events.to_vec()) };
    let state = state_with(MandatoryMonitoringPolicy::default(), Arc::new(MockSource::default()));
    log.cycle(&state, stop - 3 * HOUR, usize::MAX).await;
    let before = log.cycle(&state, stop - 5 * MINUTE, usize::MAX).await;
    let mut controls: BTreeSet<String> = violated(&before);
    let mut now = stop;
    let last = events.iter().map(|(at, _)| *at).max().unwrap_or(0).max(back);
    for cycle in 0..60 {
        let report = log.cycle(&state, now, if cycle == 0 { usize::MAX } else { requests }).await;
        controls.extend(violated(&report));
        let positions = state.source_positions.read().await;
        let is_done = positions.read_through("arm_activity_log", "sub-1") == Some(now);
        drop(positions);
        if is_done && now > last {
            break;
        }
        assert!(cycle < 59, "the past was never finished");
        now = if cycle == 0 { back } else { now + 5 * MINUTE };
    }
    assert!(state.activity_borders.read().await.is_empty());
    let reading = events.iter().filter(|(_, e)| e["operationName"]["value"] == KEYS).map(|(at, _)| *at).max().unwrap_or(0);
    let chain = state.dispatch_log.lock().await.goes_on(&format!("attack chain|{WHO}|sub-1"), reading, 1);
    let alerts = state.lane_metrics.read().await.operational_alerts_emitted;
    Told { alerts, controls, chain }
}

/// The same events without a stop, read every five minutes as they happen.
async fn live(events: &[(i64, Value)]) -> Told {
    let first = events.iter().map(|(at, _)| *at).min().unwrap_or(0);
    let last = events.iter().map(|(at, _)| *at).max().unwrap_or(0);
    let cycles = usize::try_from((last - first) / (5 * MINUTE) + 3).expect("count");
    let log = Log::new(events.to_vec());
    let state = state_with(MandatoryMonitoringPolicy::default(), Arc::new(MockSource::default()));
    let mut controls = BTreeSet::new();
    for cycle in 0..cycles {
        let now = first - MINUTE + 5 * MINUTE * i64::try_from(cycle).expect("count");
        controls.extend(violated(&log.cycle(&state, now, usize::MAX).await));
    }
    let alerts = state.lane_metrics.read().await.operational_alerts_emitted;
    Told { alerts, controls, chain: false }
}

/// Wherever the events lie around the edges of what was missed, reading the newest first finds what
/// reading in order finds. It alerts no more often either, except that `graver` acts were told before
/// the past showed how much worse they are.
async fn same_result(events_at: impl Fn(i64) -> Vec<(i64, Value)>, control: &str, wants_chain: bool, graver: u64) {
    let stop = T0;
    let back = T0 + 30 * HOUR;
    for edge in [stop, back - HOUR, stop + 9 * HOUR] {
        for shift in (-70..=60).step_by(5) {
            let events = events_at(edge + shift * MINUTE + 7_000);
            let whole = run(&events, stop, back, usize::MAX).await;
            let live = live(&events).await;
            for told in [&whole, &live] {
                assert!(told.controls.contains(control) && told.alerts > 0, "{control} {shift}: {told:?}");
            }
            let parts = run(&events, stop, back, 2).await;
            let at = format!("edge {} shift {shift}: {parts:?}, whole {whole:?}, live {live:?}", (edge - stop) / HOUR);
            assert!(parts.controls.is_superset(&whole.controls), "missing at {at}");
            assert_eq!((parts.chain, whole.chain), (wants_chain, wants_chain), "chain at {at}");
            assert!((whole.alerts..=whole.alerts.max(live.alerts) + graver).contains(&parts.alerts), "alerts at {at}");
        }
    }
}

#[tokio::test]
async fn deletions_around_an_edge_are_counted_together() {
    same_result(|at| (0..24).map(|n| act(at + n * 20_000, DELETE, &format!("nic-{n}"))).collect(), "fdai.mon.ex-12", false, 0).await;
}

#[tokio::test]
async fn a_key_reading_finds_the_grant_that_was_read_later() {
    same_result(|at| vec![act(at, GRANT, "grant"), act(at + 45 * MINUTE, KEYS, "store")], "fdai.mon.ex-03", false, 1).await;
}

/// In a crowd the reading is judged at once, and the grant some cycles later.
#[tokio::test]
async fn a_key_reading_finds_its_grant_behind_a_crowd() {
    let mut events: Vec<_> = (0..3_000_i64).map(|n| act(T0 + n * 1_300, "Microsoft.Resources/tags/write", &format!("tag-{n}"))).collect();
    events.extend([act(T0 + 10 * MINUTE + 500, GRANT, "grant"), act(T0 + 64 * MINUTE + 500, KEYS, "store")]);
    events.sort_by_key(|(at, _)| *at);
    let whole = run_paged(&events, T0, T0 + 70 * MINUTE, usize::MAX, 1_000).await;
    assert!(whole.controls.contains("fdai.mon.ex-03"), "{whole:?}");
    for requests in [30, 40] {
        let parts = run_paged(&events, T0, T0 + 70 * MINUTE, requests, 50).await;
        assert!(parts.controls.is_superset(&whole.controls) && parts.alerts <= whole.alerts + 1, "{requests}: {parts:?}, {whole:?}");
    }
}

/// Azure answers with the newest page first, so a part that ends early has the reading but not its grant.
#[tokio::test]
async fn a_part_that_ended_early_is_judged_when_all_of_it_is_read() {
    let back = T0 + 30 * HOUR;
    for hours in [4, 11, 20] {
        let at = T0 + hours * HOUR;
        let events = [act(at, GRANT, "role"), act(at + 50 * MINUTE, HOST_KEYS, "app")];
        let whole = run(&events, T0, back, usize::MAX).await;
        assert!(whole.controls.contains("fdai.mon.ex-03"), "{whole:?}");
        for requests in 3..9 {
            assert_eq!(run_paged(&events, T0, back, requests, 1).await, whole, "{hours} hours, {requests} requests");
        }
    }
}

#[tokio::test]
async fn a_chain_of_acts_around_an_edge_is_found_once() {
    let acts = |at| vec![act(at, GRANT, "grant"), act(at + 25 * MINUTE, WIPE, "logs"), act(at + 50 * MINUTE, KEYS, "store")];
    same_result(acts, "fdai.mon.ex-03", true, 1).await;
}

#[tokio::test]
async fn repeated_readings_around_an_edge_are_one_alert() {
    same_result(|at| (0..8).map(|n| act(at + n * MINUTE, HOST_KEYS, "app")).collect(), "fdai.mon.al-04", false, 0).await;
}

/// Acts of different people, spread over a stop, with a restart in the middle of the catch-up.
#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn every_act_of_a_stop_is_told_once_and_the_newest_first() {
    with_test_database(|db| async move {
        let back = current_unix_ms();
        let stop = back - 30 * HOUR;
        let border = back - HOUR;
        let by = |n: usize, mut act: (i64, Value)| {
            act.1["caller"] = json!(format!("person-{n}@example.invalid"));
            act
        };
        let mut events: Vec<(i64, Value)> = (0..36_i64)
            .map(|n| by(usize::try_from(n).expect("count"), act(stop - 20 * MINUTE + n * 51 * MINUTE + n * n % 7 * 1_000, WIPE, &format!("act-{n}-"))))
            .collect();
        // One that was accepted before the border and ended after it, and one that ended twice.
        for (n, minutes) in [(90, [-20, -20, 10]), (91, [-50, -30, -5])] {
            let mut records: Vec<_> = minutes.iter().map(|m| by(n, act(border + m * MINUTE, WIPE, &format!("act-{n}-")))).collect();
            for (record, (status, sub)) in records.iter_mut().zip([("Started", ""), ("Accepted", "Created"), ("Succeeded", "")]) {
                record.1["status"]["value"] = json!(status);
                record.1["subStatus"]["value"] = json!(sub);
                record.1["correlationId"] = json!(format!("long-{n}"));
                record.1["operationId"] = json!(format!("long-{n}"));
                record.1["eventDataId"] = json!(format!("long-{n}-{status}"));
            }
            events.extend(records);
        }
        let log = Log::new(events);
        let told = |name: String| {
            let db = &db;
            async move {
                let count = format!("SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value::text ILIKE '%/things/{name}%'");
                db.scalar(&count).await
            }
        };
        let new_core = || state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        let mut state = new_core();
        assert!(state.hydrate_from_persistence().await);
        log.cycle(&state, stop - 3 * HOUR, usize::MAX).await;
        log.cycle(&state, stop, usize::MAX).await;
        assert_eq!(told(String::from("act-0-")).await, "1");

        for cycle in 0..12 {
            drop(state);
            state = new_core();
            assert!(state.hydrate_from_persistence().await);
            log.cycle(&state, back + cycle * 5 * MINUTE, if cycle == 0 { 1 } else { 2 }).await;
            if cycle == 0 {
                assert_eq!(told(String::from("act-35-")).await, "1", "the newest act is told in the first cycle");
                assert_eq!(told(String::from("act-10-")).await, "0", "the past is not read yet");
            }
        }
        assert!(state.activity_borders.read().await.is_empty(), "nothing is missing any more");
        for n in (0..36).chain([90, 91]) {
            assert_eq!(told(format!("act-{n}-")).await, "1", "act {n}");
        }
    })
    .await;
}

/// A table of the workspace returns the same records for windows that overlap.
#[tokio::test]
async fn overlapping_windows_of_a_table_count_a_record_once() {
    let src = Arc::new(MockSource::default());
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let back = T0 + 30 * HOUR;
    state.source_positions.write().await.advance("la_aoai_15m", "ws-1", T0);
    src.set_la(LA_AOAI_15M_KQL, Ok(vec![json!({"ResourceId": "a", "E429": 3}), json!({"ResourceId": "b", "E429": 3})]));
    let mut run = super::super::lanes::LaneRun::new(std::time::Duration::from_secs(30), std::time::Duration::from_secs(5));
    let workspaces = [String::from("ws-1")];
    let rows = state.la_window(&mut run, src.as_ref(), &workspaces, "la_aoai_15m", LA_AOAI_15M_KQL, 20 * MINUTE, back).await.expect("rows");
    assert!(src.calls().iter().filter(|c| *c == "la").count() > 1, "the newest part and the past are read apart");
    assert_eq!(rows.len(), 2);
}

/// An installation where an earlier version read `events` up to `until`, but told only some of them.
async fn updated(db: &crate::test_database::TestDatabase, told: &[(i64, Value)], until: i64) -> MandatoryMonitoringObserverState {
    let old = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
    assert!(old.hydrate_from_persistence().await);
    let log = Log::new(told.to_vec());
    let first = told.iter().map(|(at, _)| *at).min().unwrap_or(until);
    log.cycle(&old, first - 30 * MINUTE, usize::MAX).await;
    log.cycle(&old, until, usize::MAX).await;
    old.dispatch_log.lock().await.unsaved = true;
    assert!(old.alerts_are_safe().await);
    // The version before knew no recheck, and the monitoring is a month old.
    db.query("DELETE FROM mandatory_monitoring_state_blobs WHERE blob_key = 'missed_alerts'").await;
    let mut learned = old.learned.read().await.clone();
    learned.learning_started_ms = until - 30 * 24 * HOUR;
    let blob = fdai_http_runtime::serde_json::to_value(&learned).expect("blob");
    assert!(old.save_blob("learned_identities", &blob, until).await);
    let new = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
    assert!(new.hydrate_from_persistence().await);
    new
}

const SUMMARIES: &str = "SELECT coalesce(string_agg(value->>'observation', ' '), '') FROM state_kv WHERE value->>'category' = 'fdai_missed_alerts'";
const ALERTS: &str = "SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";

async fn recheck_all(state: &MandatoryMonitoringObserverState, log: &Log, least: usize) -> usize {
    for turn in 0..200 {
        match state.recheck_once(log, least).await {
            missed_alerts::Turn::Done => return turn,
            missed_alerts::Turn::Went => {}
            missed_alerts::Turn::Waits => panic!("nothing should be in the way"),
        }
    }
    panic!("the recheck never ended");
}

/// Thirty deletions in the crowded hours. The earlier version told ten of them and lost twenty.
fn deletions(until: i64) -> (Vec<(i64, Value)>, Vec<(i64, Value)>) {
    let start = until - 40 * HOUR;
    let all: Vec<_> = (0..30_i64).map(|n| act(start + n * 7 * MINUTE, WIPE, &format!("logs-{n}-"))).collect();
    let told = all.iter().step_by(3).cloned().collect();
    (all, told)
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn lost_alerts_are_told_once_in_one_alert_and_told_ones_never_again() {
    with_test_database(|db| async move {
        let until = current_unix_ms() - 30 * MINUTE;
        let (mut all, told) = deletions(until);
        // The same act far from the crowded hours was judged in its own time and is left alone.
        all.push(act(until - 5 * HOUR, WIPE, "calm-"));
        let mut state = updated(&db, &told, until).await;
        let before = db.scalar(ALERTS).await;
        let log = Log::new(all.clone());
        *log.now.lock().unwrap() = current_unix_ms();
        assert_eq!(state.recheck_once(&log, 20).await, missed_alerts::Turn::Waits, "the present comes first");
        log.cycle(&state, current_unix_ms(), usize::MAX).await;
        *log.left.lock().unwrap() = usize::MAX;

        // A stop after every turn loses nothing.
        for turn in 1..60 {
            if state.recheck_once(&log, 20).await == missed_alerts::Turn::Done {
                break;
            }
            state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
            let loaded = state.hydrate_from_persistence().await;
            assert!(loaded, "{:?}", state.last_persistence_error.read().await);
            log.cycle(&state, current_unix_ms() + turn * MINUTE, usize::MAX).await;
        }
        assert_eq!(state.recheck_blob().await["open"], json!({}));
        let summary = db.scalar(SUMMARIES).await;
        assert!(summary.contains("missed=20; "), "{summary}");
        for n in 0..30 {
            assert_eq!(summary.contains(&format!("logs-{n}-")), n % 3 != 0, "act {n}");
        }
        assert!(!summary.contains("calm-"));
        let after = (db.scalar(ALERTS).await, summary);
        assert_eq!(after.0.parse::<u32>().expect("count"), before.parse::<u32>().expect("count") + 1);

        // Never again, also when somebody removes the note that it was done.
        db.query("UPDATE mandatory_monitoring_state_blobs SET blob_json = blob_json WHERE blob_key = 'missed_alerts'").await;
        assert_eq!(recheck_all(&state, &log, 20).await, 0);
        db.query("DELETE FROM mandatory_monitoring_state_blobs WHERE blob_key = 'missed_alerts'").await;
        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        assert!(state.hydrate_from_persistence().await);
        log.cycle(&state, current_unix_ms() + 2 * HOUR, usize::MAX).await;
        recheck_all(&state, &log, 20).await;
        assert_eq!((db.scalar(ALERTS).await, db.scalar(SUMMARIES).await), after);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_calm_subscription_and_a_new_installation_hear_nothing() {
    with_test_database(|db| async move {
        let until = current_unix_ms() - 30 * MINUTE;
        let (all, told) = deletions(until);
        let new = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        assert!(new.hydrate_from_persistence().await);
        assert_eq!(new.recheck_blob().await["open"], json!({}), "nothing was ever read here");
        db.query("DELETE FROM mandatory_monitoring_state_blobs WHERE blob_key = 'missed_alerts'").await;

        let state = updated(&db, &told, until).await;
        let log = Log::new(all);
        log.cycle(&state, current_unix_ms(), usize::MAX).await;
        assert!(recheck_all(&state, &log, 31).await > 5, "it did look");
        assert_eq!(db.scalar(SUMMARIES).await, "");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_failed_read_is_tried_again_and_nothing_before_the_monitoring_is_told() {
    with_test_database(|db| async move {
        let until = current_unix_ms() - 30 * MINUTE;
        let (all, told) = deletions(until);
        let state = updated(&db, &told, until).await;
        // Monitoring began in the middle of the deletions.
        let began = all[15].0;
        let mut blob = state.recheck_blob().await;
        blob["open"]["sub-1"]["from_ms"] = json!(began);
        assert!(state.save_blob("missed_alerts", &blob, until).await);
        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        assert!(state.hydrate_from_persistence().await);
        let log = Log::new(all);
        log.cycle(&state, current_unix_ms(), usize::MAX).await;
        *log.left.lock().unwrap() = 0;
        assert_eq!(state.recheck_once(&log, 20).await, missed_alerts::Turn::Waits);
        assert_eq!(state.recheck_blob().await["open"]["sub-1"]["failures"], json!(1));
        *log.left.lock().unwrap() = usize::MAX;
        recheck_all(&state, &log, 20).await;
        let summary = db.scalar(SUMMARIES).await;
        assert!(summary.contains("missed=10; ") && !summary.contains("logs-14-") && summary.contains("logs-16-"), "{summary}");
    })
    .await;
}

/// The earlier version also judged acts after the position that it saved, and the first version with the
/// recheck did not look there.
#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_act_lost_after_the_saved_position_is_told_once() {
    with_test_database(|db| async move {
        let until = current_unix_ms() - 40 * MINUTE;
        let (mut all, told) = deletions(until);
        let old = updated(&db, &told, until).await;
        let late: Vec<_> = (1..=30_i64).map(|n| act(until + n * MINUTE, WIPE, &format!("late-{n}-"))).collect();
        let log = Log::new(vec![late[6].clone()]);
        // What the earlier version left behind: the act counts as judged, and nobody was told.
        let judged = state_with(MandatoryMonitoringPolicy::default(), Arc::new(MockSource::default()));
        log.cycle(&judged, current_unix_ms(), usize::MAX).await;
        let mut seen = old.seen_events.read().await.clone();
        seen.extend(judged.seen_events.read().await.clone());
        assert!(old.save_blob("seen_events", &fdai_http_runtime::serde_json::to_value(&seen).expect("blob"), until).await);
        assert!(old.save_blob("missed_alerts", &json!({ "open": {} }), until).await);
        all.extend(late);

        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        assert!(state.hydrate_from_persistence().await);
        let log = Log::new(all);
        log.cycle(&state, current_unix_ms() + MINUTE, usize::MAX).await;
        assert_eq!(db.scalar(SUMMARIES).await, "");
        *log.left.lock().unwrap() = usize::MAX;
        recheck_all(&state, &log, 20).await;
        let summary = db.scalar(SUMMARIES).await;
        assert!(summary.contains("missed=21; ") && summary.contains("late-7-"), "{summary}");
        assert!((1..=30).filter(|n| *n != 7).all(|n| !summary.contains(&format!("late-{n}-"))), "{summary}");

        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        assert!(state.hydrate_from_persistence().await);
        log.cycle(&state, current_unix_ms() + 6 * MINUTE, usize::MAX).await;
        assert_eq!(recheck_all(&state, &log, 20).await, 0, "it is done for good");
    })
    .await;
}
