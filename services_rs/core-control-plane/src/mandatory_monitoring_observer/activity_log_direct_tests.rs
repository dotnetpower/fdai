// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::mandatory_monitoring_observer::collectors::map_activity_rows_to_arm_events;
use crate::mandatory_monitoring_observer::telemetry_source::{KuduGetRequest, SourceFuture};
use fdai_http_runtime::serde_json::json;
use std::sync::Mutex;

/// 2026-06-01T00:00:00Z
const T0: i64 = 1_780_272_000_000;
const SUB: &str = "00000000-0000-0000-0000-000000000001";

/// Answers `arm_get` from a script keyed by a path fragment; records every path.
struct ArmScript {
    replies: Vec<(&'static str, Result<Value, String>)>,
    paths: Mutex<Vec<String>>,
}

impl ArmScript {
    fn new(replies: Vec<(&'static str, Result<Value, String>)>) -> Self {
        Self { replies, paths: Mutex::new(Vec::new()) }
    }
    fn paths(&self) -> Vec<String> {
        self.paths.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

fn unused<'a, T: Send + 'a>() -> SourceFuture<'a, T> {
    Box::pin(async { Err(String::from("unused")) })
}

impl MandatoryTelemetrySource for ArmScript {
    fn query_resource_graph<'a>(&'a self, _: &'a [String], _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn query_log_analytics<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        if let Ok(mut p) = self.paths.lock() {
            p.push(path.to_string());
        }
        let reply = self
            .replies
            .iter()
            .find(|(k, _)| path.contains(k))
            .map_or_else(|| Err(String::from("http 404: none")), |(_, r)| r.clone());
        Box::pin(async move { reply })
    }
    fn arm_list_appsettings<'a>(&'a self, _: &'a str) -> SourceFuture<'a, Value> {
        unused()
    }
    fn kudu_get<'a>(&'a self, _: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        unused()
    }
}

fn event(op: &str, status: &str, body: Value) -> Value {
    json!({
        "eventTimestamp": "2026-06-01T00:00:00.1234567Z",
        "eventDataId": format!("{op}-{status}"),
        "operationName": { "value": op, "localizedValue": "x" },
        "status": { "value": status },
        "subStatus": { "value": "Created" },
        "caller": "user@example.invalid",
        "claims": { OID_CLAIM: "00000000-0000-0000-0000-0000000000aa" },
        "httpRequest": { "clientIpAddress": "203.0.113.7" },
        "resourceId": format!("/subscriptions/{SUB}/resourceGroups/rg/providers/Microsoft.X/y/z"),
        "properties": { "requestbody": body.to_string(), "secretNote": "must-not-survive" }
    })
}

fn target(groups: Option<Vec<String>>) -> Vec<DirectReadTarget> {
    vec![DirectReadTarget { subscription_id: SUB.to_string(), resource_groups: groups }]
}

/// One read without a missing part.
fn since(from: i64) -> BTreeMap<String, ReadPlan> {
    BTreeMap::from([(String::from(SUB), ReadPlan { since_ms: from, from_ms: from, unread: Vec::new(), gap_too_long: false })])
}

async fn read(src: &ArmScript, groups: Option<Vec<String>>) -> DirectActivityRead {
    let deadline = Instant::now() + Duration::from_secs(5);
    read_activity_log_direct(src, &target(groups), &since(T0), &mut UnfinishedReads::default(), T0 + 60_000, Duration::from_secs(1), deadline).await
}

#[test]
fn arm_event_maps_to_the_same_fields_as_a_log_analytics_row() -> Result<(), String> {
    let body = json!({
        "location": "koreacentral", "secretBody": "must-not-survive",
        "properties": { "roleDefinitionId": "role-guid", "principalId": "p-1", "sourceAddressPrefixes": ["*"] }
    });
    let row = activity_event_to_row(&event("Microsoft.Authorization/roleAssignments/write", "Succeeded", body), SUB)
        .ok_or("row expected")?;
    assert!(!row.to_string().contains("must-not-survive"));
    let mapped = map_activity_rows_to_arm_events(&[row], T0);
    let ev = mapped.first().ok_or("event expected")?;
    assert_eq!(ev.timestamp_ms, T0 + 123);
    assert_eq!(ev.subscription_id, SUB);
    assert_eq!(ev.caller, "user@example.invalid");
    assert_eq!(ev.caller_object_id, "00000000-0000-0000-0000-0000000000aa");
    assert_eq!(ev.caller_ip, "203.0.113.7");
    assert_eq!(ev.role_definition, "role-guid");
    assert_eq!(ev.target_principal_id, "p-1");
    assert_eq!(ev.location, "koreacentral");
    assert_eq!(ev.nsg_source_prefixes, vec![String::from("*")]);
    assert!(ev.is_new_resource);
    Ok(())
}

#[test]
fn non_terminal_and_unnamed_events_are_dropped_and_bad_bodies_tolerated() {
    for status in ["Started", "Accepted", "start", "ACCEPT"] {
        assert!(activity_event_to_row(&event("a/b/write", status, json!({})), SUB).is_none());
    }
    assert!(activity_event_to_row(&event("", "Succeeded", json!({})), SUB).is_none());
    let mut e = event("a/b/write", "Succeeded", json!({}));
    e["properties"]["requestbody"] = json!("{not json");
    assert!(activity_event_to_row(&e, SUB).is_some());
}

#[tokio::test]
async fn pages_are_followed_and_the_filter_is_encoded() {
    let next = format!("{ARM_BASE_URL}/subscriptions/{SUB}/providers/page2?$skipToken=abc");
    let src = ArmScript::new(vec![
        ("page2", Ok(json!({ "value": [event("a/b/delete", "Succeeded", json!({}))] }))),
        ("eventtypes", Ok(json!({ "value": [event("a/b/write", "Succeeded", json!({}))], "nextLink": next }))),
    ]);
    let out = read(&src, None).await;
    assert_eq!(out.rows.len(), 2);
    assert!(out.all_complete() && out.is_complete(&SUB.to_uppercase()));
    let paths = src.paths();
    assert_eq!(paths.len(), 2);
    assert!(paths[0].ends_with("$filter=eventTimestamp%20ge%20%272026-06-01T00%3A00%3A00Z%27"), "{}", paths[0]);
}

#[tokio::test]
async fn an_empty_window_is_a_complete_read() {
    let src = ArmScript::new(vec![("eventtypes", Ok(json!({ "value": [] })))]);
    let out = read(&src, None).await;
    assert!(out.rows.is_empty() && out.all_complete());
}

#[tokio::test]
async fn incomplete_reads_are_never_reported_complete() {
    let foreign = ArmScript::new(vec![(
        "eventtypes",
        Ok(json!({ "value": [], "nextLink": "https://attacker.example.invalid/subscriptions/x" })),
    )]);
    let looping = ArmScript::new(vec![(
        "eventtypes",
        Ok(json!({ "value": [], "nextLink": format!("{ARM_BASE_URL}/subscriptions/{SUB}/eventtypes?p=n") })),
    )]);
    for src in [&foreign, &looping] {
        assert_eq!(read(src, None).await.subscriptions.get(SUB), Some(&DirectReadState::Truncated));
    }
    assert_eq!(foreign.paths().len(), 1);
    assert_eq!(looping.paths().len(), MAX_ACTIVITY_LOG_PAGES);

    for (reply, reason) in [
        (Err(String::from("http 403: principal user@example.invalid denied")), "http_403"),
        (Ok(json!({ "error": "x" })), "malformed_response"),
    ] {
        let src = ArmScript::new(vec![("eventtypes", reply)]);
        let out = read(&src, None).await;
        assert_eq!(out.first_error().as_deref(), Some(reason));
        assert!(!out.all_complete());
    }
    assert!(!DirectActivityRead::default().all_complete());
}

#[tokio::test]
async fn an_authorized_resource_group_scope_is_kept_and_is_not_full_coverage() {
    let src = ArmScript::new(vec![("eventtypes", Ok(json!({ "value": [event("a/b/write", "Succeeded", json!({}))] })))]);
    let out = read(&src, Some(vec![String::from("rg-a"), String::from("rg-b")])).await;
    assert_eq!(out.subscriptions.get(SUB), Some(&DirectReadState::Scoped));
    assert_eq!(out.rows.len(), 1, "the same record in both answers happened once");
    // Azure refuses parentheses, and without them it ignores every group but the first.
    let paths = src.paths();
    assert_eq!(paths.len(), 2);
    for (path, group) in paths.iter().zip(["rg-a", "rg-b"]) {
        assert!(path.ends_with(&format!("%20and%20resourceGroupName%20eq%20%27{group}%27")), "{path}");
    }

    let injected = ArmScript::new(vec![]);
    let out = read(&injected, Some(vec![String::from("rg' or 1 eq 1")])).await;
    assert_eq!(out.first_error().as_deref(), Some("invalid_resource_group_scope"));
    assert!(injected.paths().is_empty());
}

/// Holds events by time and answers like ARM: one page of at most `page` events per filter.
struct ArmStore {
    events: Vec<(i64, Value)>,
    fail_from: Option<i64>,
    calls: Mutex<usize>,
}

impl ArmStore {
    fn bound(path: &str, name: &str) -> Option<i64> {
        let at = path.split(&format!("eventTimestamp%20{name}%20%27")).nth(1)?;
        parse_iso8601_utc_ms(&at.split("%27").next()?.replace("%3A", ":"))
    }
}

impl MandatoryTelemetrySource for ArmStore {
    fn query_resource_graph<'a>(&'a self, _: &'a [String], _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn query_log_analytics<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        if let Ok(mut n) = self.calls.lock() {
            *n += 1;
        }
        let (from, to) = (Self::bound(path, "ge").unwrap_or(0), Self::bound(path, "le").unwrap_or(i64::MAX));
        let hits: Vec<Value> =
            self.events.iter().filter(|(at, _)| (from..=to).contains(at)).map(|(_, e)| e.clone()).collect();
        let reply = if self.fail_from.is_some_and(|at| to > at) {
            Err(String::from("http 503: busy"))
        } else if hits.len() > 50 {
            // More than one read takes: a page that never ends.
            Ok(json!({ "value": hits[..50], "nextLink": format!("{ARM_BASE_URL}{path}") }))
        } else {
            Ok(json!({ "value": hits }))
        };
        Box::pin(async move { reply })
    }
    fn arm_list_appsettings<'a>(&'a self, _: &'a str) -> SourceFuture<'a, Value> {
        unused()
    }
    fn kudu_get<'a>(&'a self, _: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        unused()
    }
}

fn store(count: i64, every_ms: i64, fail_from: Option<i64>) -> ArmStore {
    let events = (0..count)
        .map(|n| {
            let mut e = event("a/b/write", "Succeeded", json!({}));
            e["eventDataId"] = json!(format!("e-{n}"));
            e["operationId"] = json!(format!("o-{n}"));
            e["eventTimestamp"] = json!(format_iso_utc(T0 + n * every_ms));
            (T0 + n * every_ms, e)
        })
        .collect();
    ArmStore { events, fail_from, calls: Mutex::new(0) }
}

async fn catch_up(src: &ArmStore, hours: i64) -> DirectActivityRead {
    let deadline = Instant::now() + Duration::from_secs(20);
    read_activity_log_direct(src, &target(None), &since(T0), &mut UnfinishedReads::default(), T0 + hours * 3_600_000, Duration::from_secs(1), deadline).await
}

fn minute(op: &str, status: &str, sub_status: &str, at_min: i64, ids: (&str, &str)) -> Value {
    let mut e = event(op, status, json!({}));
    e["eventTimestamp"] = json!(format_iso_utc(T0 + at_min * 60_000));
    e["eventDataId"] = json!(format!("{status}-{at_min}-{}", ids.1));
    e["correlationId"] = json!(ids.0);
    e["operationId"] = json!(ids.1);
    e["subStatus"] = json!({ "value": sub_status });
    e["properties"] = json!({});
    e
}

fn rows_of(events: &[Value], now_min: Option<i64>) -> ActivityRows {
    let mut b = ActivityRowBuilder::new(SUB);
    events.iter().for_each(|e| b.push(e));
    b.finish(&now_min.map(|m| (T0, T0 + m * 60_000)).into_iter().collect::<Vec<_>>())
}

const SITE: &str = "Microsoft.Web/sites/write";

#[test]
fn a_resource_is_new_when_only_the_acceptance_says_so() {
    let rows = rows_of(
        &[minute(SITE, "Started", "", 0, ("c", "o1")), minute(SITE, "Accepted", "Created", 0, ("c", "o1")), minute(SITE, "Succeeded", "", 1, ("c", "o2"))],
        Some(5),
    );
    let events = map_activity_rows_to_arm_events(&rows.rows, T0);
    assert_eq!(events.len(), 1);
    assert!(events[0].is_new_resource);
}

#[test]
fn a_repeated_end_is_not_a_second_operation() {
    let first = [minute(SITE, "Started", "", 0, ("c", "o1")), minute(SITE, "Succeeded", "", 1, ("c", "o2"))];
    let mut twice = first.to_vec();
    twice.push(minute(SITE, "Succeeded", "", 11, ("c", "o3")));
    let out = rows_of(&twice, Some(20));
    assert_eq!((out.rows.len(), out.repeats.len()), (1, 1));
    // A caller can choose the correlation id, so a second request under the same one still counts.
    twice.push(minute(SITE, "Started", "", 10, ("c", "o4")));
    assert_eq!(rows_of(&twice, Some(20)).rows.len(), 2);
}

#[test]
fn an_accepted_request_without_an_end_is_judged_once() {
    let accepted = [minute(SITE, "Started", "", 0, ("c", "o1")), minute(SITE, "Accepted", "OK", 0, ("c", "o1"))];
    assert!(rows_of(&accepted, Some(14)).rows.is_empty(), "its end may still arrive");
    assert!(rows_of(&accepted, None).rows.is_empty(), "a read with a hole proves nothing");
    let judged = map_activity_rows_to_arm_events(&rows_of(&accepted, Some(15)).rows, T0);
    assert_eq!(judged.len(), 1);
    // The end arrives later after all: it is the same event, not a second one.
    let mut ended = accepted.to_vec();
    ended.push(minute(SITE, "Succeeded", "", 18, ("c", "o9")));
    let out = rows_of(&ended, Some(20));
    let later = map_activity_rows_to_arm_events(&out.rows, T0);
    assert_eq!(super::super::arm_event_hash(&judged[0]), super::super::arm_event_hash(&later[0]));
    assert_eq!(out.repeats.len(), 1, "the end record itself is remembered as judged");
}

/// Replays recorded Activity Log pages: `FDAI_ACTIVITY_LOG_REPLAY=<file with a JSON list of events>`.
#[test]
#[ignore = "needs recorded events"]
fn replay_recorded_events() {
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring as engine;
    let Ok(path) = std::env::var("FDAI_ACTIVITY_LOG_REPLAY") else {
        return println!("skipped: FDAI_ACTIVITY_LOG_REPLAY is not set");
    };
    let events: Vec<Value> = serde_json::from_slice(&std::fs::read(path).expect("file")).expect("json");
    let now = events.iter().map(event_time_ms).max().unwrap_or(0);
    let mut b = ActivityRowBuilder::new(SUB);
    let unique: BTreeMap<String, &Value> = events.iter().map(|e| (text(e, "/eventDataId"), e)).collect();
    unique.values().for_each(|e| b.push(e));
    let out = b.finish(&[(0, now)]);
    let mut arm_events = map_activity_rows_to_arm_events(&out.rows, now);
    // Optional file `{path: resource}` with what the resources look like now.
    if let Ok(path) = std::env::var("FDAI_RESOURCE_REPLAY") {
        let resources = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<BTreeMap<String, Value>>(&b).ok());
        let missing = super::super::resource_settings::replay(&mut arm_events, &resources.unwrap_or_default());
        std::fs::write(format!("{path}.missing"), missing.join("\n")).expect("write");
    }
    println!("records={} operations={} repeats={}", unique.len(), out.rows.len(), out.repeats.len());
    let no_end = out.rows.iter().filter(|r| r["ActivityStatusValue"] == STATUS_NO_END).count();
    println!("no_end={no_end}");
    let input = engine::MandatoryMonitoringInput { now_ms: now, arm_events, activity_log_observed: true, ..Default::default() };
    let report = engine::evaluate_mandatory_monitoring(&input, &engine::MandatoryMonitoringPolicy::default());
    let mut per: BTreeMap<(String, String, String, String), usize> = BTreeMap::new();
    for f in &report.findings {
        let op = f.evidence.iter().find(|e| e.starts_with("op=")).cloned().unwrap_or_default().to_ascii_lowercase();
        *per.entry((f.control_id.clone(), format!("{:?}/{:?}", f.status, f.priority), f.title_ko.chars().take(60).collect(), op)).or_default() += 1;
    }
    for (k, n) in per {
        println!("{n} {} {} {} {}", k.0, k.1, k.2, k.3);
    }
}

#[tokio::test]
async fn a_long_outage_is_read_again_without_a_hole() {
    // Three days with an event every ten minutes, and far more than one read returns.
    let src = store(72 * 6, 600_000, None);
    let out = catch_up(&src, 72).await;
    let ids: std::collections::BTreeSet<String> = out.rows.iter().map(|r| r["EventDataId"].to_string()).collect();
    assert_eq!(ids.len(), 72 * 6);
    assert!(out.all_complete());
    assert_eq!(out.covered, [(String::from(SUB), T0, T0 + 72 * 3_600_000)]);
}

#[tokio::test]
async fn a_crowded_part_is_split_until_it_fits() {
    // 600 events within one hour.
    let src = store(600, 6_000, None);
    let out = catch_up(&src, 6).await;
    let ids: std::collections::BTreeSet<String> = out.rows.iter().map(|r| r["EventDataId"].to_string()).collect();
    assert_eq!(ids.len(), 600);
    // The halves bring the first pages once more. A repeat counts as judged, so none may be one.
    assert_eq!((out.rows.len(), out.repeats.len()), (600, 0));
    assert!(out.all_complete());
}

#[tokio::test]
async fn a_failure_in_the_middle_keeps_the_position_before_it() {
    let src = store(72 * 6, 600_000, Some(T0 + 13 * 3_600_000));
    let out = catch_up(&src, 72).await;
    assert_eq!(out.first_error().as_deref(), Some("http_503"));
    assert_eq!(out.covered, [(String::from(SUB), T0, T0 + 12 * 3_600_000)], "the next read continues here");
    assert!(!out.rows.is_empty(), "what was read is judged now");
}

/// A crowd that takes far longer than one cycle: every cycle answers `pages` pages of 50 records.
struct Slow {
    log: ArmStore,
    left: Mutex<usize>,
    read_at: Mutex<i64>,
}

impl MandatoryTelemetrySource for Slow {
    fn query_resource_graph<'a>(&'a self, _: &'a [String], _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn query_log_analytics<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        let mut left = self.left.lock().expect("lock");
        if *left == 0 {
            return Box::pin(async { Err(String::from(TOO_LATE)) });
        }
        *left -= 1;
        let now = *self.read_at.lock().expect("lock");
        let (from, to) = (ArmStore::bound(path, "ge").unwrap_or(0), ArmStore::bound(path, "le").unwrap_or(i64::MAX).min(now));
        let skip: usize = path.split("&skip=").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
        let hits: Vec<&Value> = self.log.events.iter().rev().filter(|(at, _)| (from..=to).contains(at)).map(|(_, e)| e).collect();
        let page: Vec<&Value> = hits.iter().skip(skip).take(50).copied().collect();
        let first = path.split("&skip=").next().unwrap_or(path);
        let link = (skip + 50 < hits.len()).then(|| format!("{ARM_BASE_URL}{first}&skip={}", skip + 50));
        let page = json!({ "value": page, "nextLink": link });
        Box::pin(async move { Ok(page) })
    }
    fn arm_list_appsettings<'a>(&'a self, _: &'a str) -> SourceFuture<'a, Value> {
        unused()
    }
    fn kudu_get<'a>(&'a self, _: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        unused()
    }
}

/// Reads every five minutes with `pages` answers each, and notes in which cycle a record made a row.
async fn cycles(log: ArmStore, pages: usize, count: i64) -> (BTreeMap<String, i64>, SourcePositions) {
    let src = Slow { log, left: Mutex::new(0), read_at: Mutex::new(0) };
    let mut positions = SourcePositions::default();
    positions.advance("s", SUB, T0);
    let (mut unfinished, mut first) = (UnfinishedReads::default(), BTreeMap::new());
    for cycle in 0..count {
        let now = T0 + (30 + cycle * 5) * 60_000;
        (*src.left.lock().expect("lock"), *src.read_at.lock().expect("lock")) = (pages, now);
        let plans = BTreeMap::from([(String::from(SUB), positions.plan("s", SUB, now, DIRECT_OVERLAP_MS))]);
        let deadline = Instant::now() + Duration::from_secs(20);
        let out = read_activity_log_direct(&src, &target(None), &plans, &mut unfinished, now, Duration::from_secs(1), deadline).await;
        for (sub, from, to) in &out.covered {
            positions.cover("s", sub, *from, *to);
        }
        for row in &out.rows {
            first.entry(row["EventDataId"].as_str().unwrap_or_default().to_string()).or_insert(cycle);
        }
    }
    (first, positions)
}

/// 27 minutes with 7,000 records, and answers for 2,000 in one cycle.
#[tokio::test]
async fn a_crowd_that_takes_several_cycles_is_read_to_the_end() {
    let mut log = store(7_000, 230, None);
    log.events[6_999].1["operationName"]["value"] = json!("a/b/delete");
    let (rows, positions) = cycles(log, 40, 24).await;
    assert_eq!(rows.len(), 7_000, "every record");
    assert_eq!(rows["e-6999"], 0, "the newest act is not held up");
    let last = T0 + (30 + 23 * 5) * 60_000;
    assert_eq!(positions.read_through("s", SUB), Some(last), "and the reading is up to date again");
}

/// After a stop the same crowd lies in the overlap before the missing part.
#[tokio::test]
async fn a_crowd_in_the_overlap_of_the_past_does_not_stop_the_catch_up() {
    let mut log = store(7_000, 230, None);
    log.events.iter_mut().for_each(|(at, e)| {
        *at -= 300 * 60_000;
        e["eventTimestamp"] = json!(format_iso_utc(*at));
    });
    let src = Slow { log, left: Mutex::new(0), read_at: Mutex::new(T0) };
    let mut positions = SourcePositions::default();
    positions.advance("s", SUB, T0 - 270 * 60_000);
    let mut unfinished = UnfinishedReads::default();
    for cycle in 0..12 {
        let now = T0 + cycle * 5 * 60_000;
        (*src.left.lock().expect("lock"), *src.read_at.lock().expect("lock")) = (40, now);
        let plans = BTreeMap::from([(String::from(SUB), positions.plan("s", SUB, now, DIRECT_OVERLAP_MS))]);
        let out = read_activity_log_direct(&src, &target(None), &plans, &mut unfinished, now, Duration::from_secs(1), Instant::now() + Duration::from_secs(20)).await;
        for (sub, from, to) in &out.covered {
            positions.cover("s", sub, *from, *to);
        }
        if out.all_complete() {
            assert_eq!(positions.read_through("s", SUB), Some(now));
            assert!(unfinished.0.is_empty());
            return;
        }
    }
    panic!("the past was never finished");
}

/// The start of a write lies in the part that is not read yet. Judged without it, nobody would learn what
/// was written, and the act would count as judged.
#[tokio::test]
async fn a_write_waits_for_its_start_while_a_crowd_is_read() {
    let mut log = store(7_000, 230, None);
    let at = |second: i64| T0 + second * 1_000;
    for (second, status) in [(600, "Started"), (1_500, "Succeeded")] {
        let mut e = record("Microsoft.Network/networkSecurityGroups/write", status, 1, ("c-long", "o-long"), None);
        if status == "Started" {
            e["properties"] = json!({ "requestbody": json!({ "location": "somewhere" }).to_string() });
        }
        e["eventTimestamp"] = json!(format_iso_utc(at(second)));
        log.events.push((at(second), e));
    }
    log.events.sort_by_key(|(at, _)| *at);
    let (rows, _) = cycles(log, 40, 24).await;
    let judged = rows.iter().find(|(id, _)| id.starts_with("Succeeded")).map(|(_, cycle)| *cycle);
    assert!(judged.is_some_and(|cycle| cycle > 0), "{judged:?}");
}

const OWNER: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
const READER: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
const GRANT: &str = "Microsoft.Authorization/roleAssignments/write";

/// One lifecycle record as Azure writes it: only the opening record carries the request body.
fn record(op: &str, status: &str, second: u32, ids: (&str, &str), body: Option<Value>) -> Value {
    let mut e = event(op, status, json!({}));
    e["eventTimestamp"] = json!(format!("2026-06-01T00:00:{second:02}.1234567Z"));
    e["eventDataId"] = json!(format!("{status}-{second}-{}", ids.1));
    e["correlationId"] = json!(ids.0);
    e["operationId"] = json!(ids.1);
    e["properties"] = match body {
        Some(b) => json!({ "requestbody": b.to_string(), "secretNote": "must-not-survive" }),
        None => json!({ "statusCode": "Created" }),
    };
    e
}

fn grant(role: &str) -> Option<Value> {
    Some(json!({ "properties": {
        "roleDefinitionId": format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleDefinitions/{role}"),
        "principalId": "p-1", "description": "must-not-survive"
    }}))
}

#[tokio::test]
async fn request_details_reach_the_final_record_across_pages_and_operation_ids() {
    let next = format!("{ARM_BASE_URL}/subscriptions/{SUB}/providers/page2?$skipToken=abc");
    // Azure returns the newest records first, so the end can come one page before the start.
    let first = json!({ "value": [
        record(GRANT, "Succeeded", 9, ("c-1", "o-late"), None),
        record(GRANT, "Succeeded", 5, ("c-2", "o-2"), None),
    ], "nextLink": next });
    let second = json!({ "value": [
        record(GRANT, "Accepted", 3, ("c-1", "o-1"), None),
        record(GRANT, "Started", 2, ("c-1", "o-1"), grant(OWNER)),
        record(GRANT, "Started", 1, ("c-2", "o-2"), grant(READER)),
    ] });
    let src = ArmScript::new(vec![("page2", Ok(second)), ("eventtypes", Ok(first))]);
    let out = read(&src, None).await;
    assert_eq!(out.rows.len(), 2, "one row per finished operation");
    assert!(!out.rows.iter().any(|r| r.to_string().contains("must-not-survive")));
    let roles: Vec<String> =
        map_activity_rows_to_arm_events(&out.rows, T0).into_iter().map(|e| e.role_definition).collect();
    // In the order in which the operations ended.
    assert_eq!(roles, vec![READER.to_string(), OWNER.to_string()]);
}

#[test]
fn a_request_is_never_borrowed_from_another_operation() {
    let build = |events: Vec<Value>| {
        let mut b = ActivityRowBuilder::new(SUB);
        events.iter().for_each(|e| b.push(e));
        map_activity_rows_to_arm_events(&b.finish(&[]).rows, T0).into_iter().map(|e| e.role_definition).collect::<Vec<_>>()
    };
    let end = |second, ids| record(GRANT, "Succeeded", second, ids, None);
    // Another correlation id, another resource, or a request that began after the end.
    assert_eq!(build(vec![record(GRANT, "Started", 1, ("c-9", "o-9"), grant(OWNER)), end(2, ("c-1", "o-1"))]), vec![""]);
    let mut other = record(GRANT, "Started", 1, ("c-1", "o-1"), grant(OWNER));
    other["resourceId"] = json!("/subscriptions/x/other");
    assert_eq!(build(vec![other, end(2, ("c-1", "o-1"))]), vec![""]);
    assert_eq!(build(vec![record(GRANT, "Started", 8, ("c-1", "o-8"), grant(OWNER)), end(2, ("c-1", "o-1"))]), vec![""]);
    // Two writes under one correlation id keep their own request.
    let two = vec![
        record(GRANT, "Started", 1, ("c-1", "o-1"), grant(OWNER)),
        record(GRANT, "Started", 2, ("c-1", "o-2"), grant(READER)),
        end(3, ("c-1", "o-1")),
        end(4, ("c-1", "o-2")),
    ];
    assert_eq!(build(two), vec![OWNER, READER]);
}

#[test]
fn a_deletion_keeps_the_id_of_the_operation_it_belongs_to() {
    let rows = rows_of(&[minute("Microsoft.Network/networkInterfaces/delete", "Succeeded", "", 1, ("c-1", "o1"))], Some(5));
    assert_eq!(map_activity_rows_to_arm_events(&rows.rows, T0)[0].correlation_id, "c-1");
}
