// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fills the past of the change history from the Activity Log when somebody asks for it.
//!
//! The running service reads on by itself after a stop. This covers what it never read, such as the time
//! before the installation. It works on one day of one subscription at a time, the newest days first, and
//! remembers each finished day, so it goes on after a restart and never reads a day twice.
//!
//! The past raises no alert. A change that would have raised one is marked, and the Console lists the
//! marked ones together. Rows of the past carry the revision [`FILLED`], and an event that is stored
//! already keeps its row.

use super::activity_window::{now_ms, read_target, scope_of, AZURE_KEEPS_MS, OVERLAP_MS, REQUEST_LIMIT};
use super::history_coverage::{gaps, insert, load, save, How, Span, Spans, FILLED_KEY, READ_KEY};
use super::{
    activity_alerts, activity_record, http_json_request, is_auth_token_error, neutralize_arm_resource_id,
    parse_activity_log_event, persistence, ActivityLogEventItem, AzureLogObserverState, ARM_BASE_URL, ARM_SCOPE,
};
use crate::mandatory_monitoring_observer::activity_log_direct::{read_past_events, DirectReadState, DirectReadTarget, ReadPage};
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::mandatory_monitoring_observer::telemetry_source::SourceFuture;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{de::DeserializeOwned, Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use futures_util::stream::{self, StreamExt as _};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// How a row of the past differs from one that was read while it happened.
pub(super) const FILLED: &str = "filled";
/// Written by the Console.
const REQUEST_KEY: &str = "runtime:change-history:request:v1";
const CHECK_REQUEST_KEY: &str = "runtime:change-history:check-request:v1";
/// Written here.
const STATUS_KEY: &str = "runtime:change-history:status:v1";
const CHECK_KEY: &str = "runtime:change-history:check:v1";

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;
/// Azure Resource Graph keeps the changed settings for 14 days.
const SETTINGS_KEPT_MS: i64 = 14 * DAY_MS - HOUR_MS;
/// A limit of Azure counts for each subscription, so each has one request at a time.
const AT_ONCE: usize = 4;
/// The newest week of every subscription comes first, then the rest of the month.
const ROUNDS: [i64; 3] = [7, 30, 90];
const TRIES: u32 = 3;
const PAUSE_BEFORE_NEXT_TRY: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_secs(5);
/// One crowded day of one subscription.
/// A busy day can hold tens of thousands of events. What was read in this time is stored, and the rest goes on from there.
const PART_LIMIT: Duration = Duration::from_secs(120);
/// A part of which nothing was read in time is cut in half, down to this size.
const SMALLEST_PART_MS: i64 = 10 * MINUTE_MS;
const TOO_LATE: &str = "lane_deadline_exceeded";
const CHECK_AGAIN_AFTER_MS: i64 = DAY_MS;
const STOPPED: &str = "stopped";

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Request {
    id: String,
    days: i64,
    /// `start` or `stop`.
    action: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Status {
    request_id: String,
    days: i64,
    /// `running`, `done` or `stopped`.
    state: String,
    started_ms: i64,
    updated_ms: i64,
    finished_ms: Option<i64>,
    subscriptions: BTreeMap<String, Progress>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Progress {
    /// `waiting`, `running`, `done`, `denied` or `failed`.
    state: String,
    reason: Option<String>,
    /// Time to fill at the start of this run, and what is filled.
    total_ms: i64,
    filled_ms: i64,
    /// Rows that this run added.
    added: u64,
    /// Added rows that would have raised an alert.
    risky: u64,
    /// The day that is read now.
    reading: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Checks {
    asked_ms: i64,
    checked_ms: i64,
    is_running: bool,
    subscriptions: BTreeMap<String, Check>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Check {
    /// `ok`, `denied` or `failed`.
    state: String,
    reason: Option<String>,
    checked_ms: i64,
    /// Events and kept rows of a day, from a few samples.
    events_a_day: f64,
    rows_a_day: f64,
    ms_per_request: i64,
}

/// What a filled row keeps of the event: completed changes, and the health states of Azure.
fn is_worth_keeping(ev: &ActivityLogEventItem) -> bool {
    let operation = ev.operation.to_ascii_lowercase();
    operation.starts_with("microsoft.resourcehealth/")
        || operation.starts_with("microsoft.servicehealth/")
        || crate::telemetry_concept_map::is_config_change_activity(&ev.operation, &ev.operation_status, &ev.category)
}

/// How bad the change would have been as an alert.
fn risk_of(ev: &ActivityLogEventItem) -> Option<String> {
    if !ev.raises_alerts() {
        return None;
    }
    let signal = activity_alerts::signal_of(ev).map(|signal| signal.severity);
    signal.or_else(|| ev.threat_hits().first().map(|hit| hit.rule.severity.as_str().to_ascii_lowercase()))
}

/// The gaps cut at midnight (UTC), newest first. A gap of a minute is no gap.
fn days_of(gaps: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut parts = Vec::new();
    for &(from, to) in gaps {
        let mut from = from;
        while from < to {
            let midnight = (from.div_euclid(DAY_MS) + 1) * DAY_MS;
            let end = midnight.min(to);
            if end - from >= MINUTE_MS {
                parts.push((from, end));
            }
            from = end;
        }
    }
    parts.reverse();
    parts
}

/// The time to fill. Azure refuses what is older than 90 days, and the running service reads the last minutes.
fn period(days: i64, now_ms: i64) -> (i64, i64) {
    let days = days.clamp(1, 90);
    ((now_ms - days * DAY_MS).max(now_ms - AZURE_KEEPS_MS + 10 * MINUTE_MS), now_ms - OVERLAP_MS)
}

fn state_of_error(reason: &str) -> &'static str {
    if reason == "http_403" { "denied" } else { "failed" }
}

async fn read_value<T: DeserializeOwned>(client: &mut PgWireClient, key: &str) -> Result<Option<T>, String> {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key));
    let rows = client.simple_query(&sql).await?.rows;
    Ok(rows.first().and_then(|row| row.first()).and_then(Option::as_deref).and_then(|raw| serde_json::from_str(raw).ok()))
}

async fn write_value<T: Serialize>(client: &mut PgWireClient, key: &str, value: &T) -> Result<(), String> {
    let value = serde_json::to_string(value).map_err(|err| err.to_string())?;
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(key),
        pg_quote_literal(&value)
    );
    client.simple_query(&sql).await.map(|_| ())
}

/// The settings that changed, by the correlation and the resource of the change.
type Settings = HashMap<(String, String), Value>;

/// Answers a query of Azure Resource Graph about one subscription.
type AskGraph<'s> = dyn Fn(Value) -> SourceFuture<'s, Value> + Send + Sync + 's;

/// What a run works with. Tests give their own Azure.
struct Azure<'s> {
    page: &'s ReadPage<'s>,
    graph: &'s AskGraph<'s>,
}

/// Names of the changed settings in one part. The values stay in Azure, except for a power state.
async fn changed_settings(azure: &Azure<'_>, subscription: &str, (from, to): (i64, i64)) -> Result<Settings, String> {
    let mut settings = Settings::new();
    let scope = scope_of(subscription);
    let query = format!(
        "resourcechanges | extend a = properties.changeAttributes, c = properties.changes \
         | extend at = todatetime(a.timestamp), cid = tolower(tostring(a.correlationId)) \
         | where at >= datetime({}) and at < datetime({}) and isnotempty(cid) \
         | project id, cid, rid = tostring(properties.targetResourceId), names = bag_keys(c), \
             power = tostring(c['properties.extended.instanceView.powerState.code'].newValue) | order by id asc",
        format_iso_utc(from),
        format_iso_utc(to)
    );
    let mut skip = None::<String>;
    for _ in 0..50 {
        let mut options = json!({ "resultFormat": "objectArray", "$top": 1_000 });
        if let Some(skip) = &skip {
            options["$skipToken"] = json!(skip);
        }
        let page = (azure.graph)(json!({ "subscriptions": [subscription], "query": query, "options": options })).await?;
        for row in page["data"].as_array().into_iter().flatten() {
            let text = |key: &str| row[key].as_str().unwrap_or_default();
            let names: Vec<&str> = row["names"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|name| !says_nothing(name)).collect();
            if names.is_empty() {
                continue;
            }
            let key = (text("cid").to_string(), neutralize_arm_resource_id(text("rid"), &scope));
            let entry = settings.entry(key).or_insert_with(|| json!({ "names": [] }));
            if let Some(known) = entry["names"].as_array_mut() {
                for name in names {
                    if known.len() < 8 && !known.iter().any(|one| one == name) {
                        known.push(json!(name));
                    }
                }
            }
            if !text("power").is_empty() {
                entry["power"] = json!(text("power"));
            }
        }
        skip = page["$skipToken"].as_str().map(String::from);
        if skip.is_none() {
            break;
        }
    }
    Ok(settings)
}

/// Settings that Azure changes with every write.
fn says_nothing(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with("provisioningstate") || name.ends_with("etag") || name.starts_with("systemdata.") || name.ends_with("lastmodifiedat")
}

/// Stores the events of one part. Returns the new rows and how many of them are risky.
async fn store_events(client: &mut PgWireClient, events: &[ActivityLogEventItem], settings: &Settings, now_iso: &str) -> Result<(u64, u64), String> {
    let finished = HashSet::new();
    let (mut added, mut risky) = (0, 0);
    for ev in events {
        let Some(key) = activity_record::record_key(ev, &finished, now_iso) else { continue };
        let mut properties = persistence::event_properties(ev);
        properties["filled_at"] = json!(now_iso);
        let risk = risk_of(ev);
        if let Some(risk) = &risk {
            properties["risk"] = json!(risk);
        }
        if let Some(changed) = settings.get(&(ev.correlation_id.to_ascii_lowercase(), ev.resource_id.clone())) {
            properties["changed"] = changed.clone();
        }
        let is_new = persistence::insert_journal_row(
            client, &key, &ev.resource_id, &ev.resource_type, "upsert", &properties.to_string(), &ev.scope_ref, &ev.operation,
            &ev.operation_status, &ev.timestamp, FILLED,
        )
        .await?;
        added += u64::from(is_new);
        risky += u64::from(is_new && risk.is_some());
    }
    Ok((added, risky))
}

/// What became of one part.
struct Stored {
    added: u64,
    risky: u64,
    to: i64,
    ended: Option<String>,
}

/// One run for all subscriptions.
struct Run<'a> {
    cfg: &'a PgConnectionConfig,
    azure: Azure<'a>,
    /// Somebody stopped it or asked for something else.
    is_stopped: &'a AtomicBool,
    pause: Duration,
    limit: Duration,
    status: Mutex<Status>,
    filled: Mutex<Spans>,
}

impl Run<'_> {
    async fn client(&self) -> Result<PgWireClient, String> {
        PgWireClient::checkout_pooled(self.cfg).await
    }

    async fn update(&self, id: &str, change: impl FnOnce(&mut Progress)) {
        let mut status = self.status.lock().await;
        change(status.subscriptions.entry(id.to_string()).or_default());
        status.updated_ms = now_ms();
        self.write_status(&status).await;
    }

    /// Written while the lock is held, so that an older state never replaces a newer one.
    async fn write_status(&self, status: &Status) {
        let Ok(mut client) = self.client().await else { return };
        if let Err(err) = write_value(&mut client, STATUS_KEY, status).await {
            eprintln!("[history-fill] progress not stored: {err}");
        }
        PgWireClient::checkin_pooled(self.cfg, client).await;
    }

    /// Stores what could be read of one part, and says up to when that is and why it ended early.
    async fn part(&self, target: &DirectReadTarget, (from, to): (i64, i64)) -> Result<Stored, String> {
        let id = target.subscription_id.as_str();
        let is_judged = crate::mandatory_monitoring_observer::controls_judge_subscription(id);
        let mut events = Vec::new();
        let mut keep = |event: &Value| events.extend(parse_activity_log_event(event, id, is_judged).filter(is_worth_keeping));
        let deadline = tokio::time::Instant::now() + self.limit;
        let (state, through) = read_past_events(self.azure.page, target, (from, to), REQUEST_LIMIT, deadline, &mut keep).await;
        let (to, ended) = match (state, through) {
            (DirectReadState::Failed(reason), Some(through)) if through > from && through < to => {
                events.retain(|ev| parse_iso8601_utc_ms(&ev.timestamp).is_some_and(|at| at < through));
                (through, Some(reason))
            }
            (DirectReadState::Failed(reason), _) => return Err(reason),
            _ => (to, None),
        };
        let settings = if !events.is_empty() && from >= now_ms() - SETTINGS_KEPT_MS {
            // The change itself counts without the names of its settings.
            changed_settings(&self.azure, id, (from, to)).await.unwrap_or_else(|err| {
                eprintln!("[history-fill] changed settings not read: {err}");
                Settings::new()
            })
        } else {
            Settings::new()
        };
        let mut client = self.client().await?;
        let stored = store_events(&mut client, &events, &settings, &format_iso_utc(now_ms())).await;
        if stored.is_ok() {
            let mut filled = self.filled.lock().await;
            insert(filled.entry(scope_of(id)).or_default(), Span(from, to, How::Filled));
            save(&mut client, FILLED_KEY, &mut filled, now_ms()).await?;
        }
        PgWireClient::checkin_pooled(self.cfg, client).await;
        stored.map(|(added, risky)| Stored { added, risky, to, ended })
    }

    /// The pause after a failure, which a stop ends early.
    async fn wait(&self, times: u32) {
        let until = tokio::time::Instant::now() + self.pause * times;
        while tokio::time::Instant::now() < until && !self.is_stopped.load(Ordering::SeqCst) {
            tokio::time::sleep(POLL.min(self.pause)).await;
        }
    }

    /// Fills the given parts of one subscription. `false` ends the work on it.
    async fn subscription(&self, target: &DirectReadTarget, parts: &[(i64, i64)]) -> bool {
        let id = target.subscription_id.as_str();
        // The last one is next.
        let mut left: Vec<(i64, i64)> = parts.iter().rev().copied().collect();
        let mut tries = 0;
        while let Some(part) = left.pop() {
            if self.is_stopped.load(Ordering::SeqCst) {
                return false;
            }
            let day = format_iso_utc(part.0).get(..10).unwrap_or_default().to_string();
            self.update(id, |of| {
                of.state = String::from("running");
                of.reading = Some(day);
            })
            .await;
            match self.part(target, part).await {
                Ok(stored) => {
                    self.update(id, |of| {
                        of.filled_ms += stored.to - part.0;
                        of.added += stored.added;
                        of.risky += stored.risky;
                        of.reason = None;
                    })
                    .await;
                    tries = 0;
                    if let Some(reason) = stored.ended {
                        left.push((stored.to, part.1));
                        if reason != TOO_LATE {
                            self.wait(1).await;
                        }
                    }
                }
                Err(reason) if reason == TOO_LATE && part.1 - part.0 > SMALLEST_PART_MS => {
                    let middle = part.0 + (part.1 - part.0) / 2;
                    left.extend([(part.0, middle), (middle, part.1)]);
                }
                Err(_) if self.is_stopped.load(Ordering::SeqCst) => return false,
                Err(reason) => {
                    tries += 1;
                    let state = state_of_error(&reason);
                    if matches!(reason.as_str(), "http_403" | "http_404") || tries >= TRIES {
                        eprintln!("[history-fill] one subscription ended early: {reason}");
                        self.update(id, |of| {
                            of.state = String::from(state);
                            of.reason = Some(reason);
                            of.reading = None;
                        })
                        .await;
                        return false;
                    }
                    self.update(id, |of| of.reason = Some(reason)).await;
                    left.push(part);
                    self.wait(tries).await;
                }
            }
        }
        true
    }

    async fn all(&self, targets: Vec<(String, Result<DirectReadTarget, String>)>, days: i64, read: &Spans) {
        let now = now_ms();
        let (from, to) = period(days, now);
        let mut work: Vec<(DirectReadTarget, Vec<(i64, i64)>)> = Vec::new();
        for (id, target) in targets {
            let scope = scope_of(&id);
            let mut known = read.get(&scope).cloned().unwrap_or_default();
            known.extend(self.filled.lock().await.get(&scope).into_iter().flatten());
            let parts = days_of(&gaps(&known, (from, to)));
            let total_ms: i64 = parts.iter().map(|part| part.1 - part.0).sum();
            let (state, reason) = match &target {
                Err(err) => ("failed", Some(err.clone())),
                Ok(_) if parts.is_empty() => ("done", None),
                Ok(_) => ("waiting", None),
            };
            self.update(&id, |of| {
                // A restart goes on with the same run, so what it added stays.
                of.total_ms = total_ms + of.filled_ms;
                of.state = String::from(state);
                of.reason = reason;
                of.reading = None;
            })
            .await;
            if let (Ok(target), false) = (target, parts.is_empty()) {
                work.push((target, parts));
            }
        }
        for round in ROUNDS {
            let limit = now - round * DAY_MS;
            let is_last = round == ROUNDS[ROUNDS.len() - 1];
            work = stream::iter(work)
                .map(|(target, parts)| async move {
                    let of_round: Vec<_> = parts.iter().copied().filter(|part| part.1 > limit || is_last).collect();
                    let goes_on = self.subscription(&target, &of_round).await;
                    let rest: Vec<_> = parts.into_iter().filter(|part| !of_round.contains(part)).collect();
                    if goes_on {
                        let state = if rest.is_empty() { "done" } else { "waiting" };
                        self.update(&target.subscription_id, |of| {
                            of.state = String::from(state);
                            of.reading = None;
                        })
                        .await;
                    }
                    (goes_on && !rest.is_empty()).then_some((target, rest))
                })
                .buffer_unordered(AT_ONCE)
                .filter_map(|left| async move { left })
                .collect()
                .await;
            if self.is_stopped.load(Ordering::SeqCst) {
                break;
            }
        }
        let is_stopped = self.is_stopped.load(Ordering::SeqCst);
        let mut status = self.status.lock().await;
        status.state = String::from(if is_stopped { "stopped" } else { "done" });
        status.finished_ms = Some(now_ms());
        status.updated_ms = now_ms();
        for of in status.subscriptions.values_mut().filter(|of| is_stopped && matches!(of.state.as_str(), "running" | "waiting")) {
            of.state = String::from("waiting");
            of.reading = None;
        }
        self.write_status(&status).await;
    }
}

/// Reads one page of three days and says how much a day has.
async fn check_subscription(page: &ReadPage<'_>, target: &DirectReadTarget) -> Check {
    let now = now_ms();
    let id = target.subscription_id.as_str();
    let (mut events, mut kept, mut days, mut took, mut requests) = (0.0, 0.0, 0.0, 0_i64, 0_i64);
    for ago in [1, 30, 89] {
        let until = now - ago * DAY_MS;
        let (mut count, mut worth, mut oldest) = (0.0_f64, 0.0_f64, until);
        // The first page answers; the rest of the day is not needed.
        let pages = std::sync::atomic::AtomicUsize::new(0);
        let first = |path: String| -> SourceFuture<'_, Value> {
            let is_first = pages.fetch_add(1, Ordering::SeqCst) == 0;
            Box::pin(async move { if is_first { page(path).await } else { Ok(json!({ "value": [] })) } })
        };
        let mut keep = |event: &Value| {
            count += 1.0;
            if let Some(ev) = parse_activity_log_event(event, id, false) {
                worth += f64::from(u8::from(is_worth_keeping(&ev)));
                oldest = oldest.min(crate::subscription_shield_collector::parse_iso8601_utc_ms(&ev.timestamp).unwrap_or(until));
            }
        };
        let started = Instant::now();
        let deadline = tokio::time::Instant::now() + REQUEST_LIMIT;
        // Six hours are one part of a read, so this is one request.
        let window = (until - 6 * HOUR_MS, until);
        let (state, _) = read_past_events(&first, target, window, REQUEST_LIMIT, deadline, &mut keep).await;
        if let DirectReadState::Failed(reason) = state {
            return Check { state: String::from(state_of_error(&reason)), reason: Some(reason), checked_ms: now, ..Check::default() };
        }
        took += i64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        requests += 1;
        let is_cut = pages.load(Ordering::SeqCst) > 1;
        // A full page reaches back only as far as its oldest event.
        let span = if is_cut { (until - oldest).max(MINUTE_MS) } else { 6 * HOUR_MS };
        #[allow(clippy::cast_precision_loss)]
        let share = DAY_MS as f64 / span as f64;
        events += count * share;
        kept += worth * share;
        days += 1.0;
    }
    Check {
        state: String::from("ok"),
        reason: None,
        checked_ms: now,
        events_a_day: (events / days).round(),
        rows_a_day: (kept / days).round(),
        ms_per_request: took / requests.max(1),
    }
}

async fn check_all(cfg: &PgConnectionConfig, page: &ReadPage<'_>, targets: Vec<(String, Result<DirectReadTarget, String>)>, asked_ms: i64) -> Result<(), String> {
    let checks = Mutex::new(Checks { asked_ms, is_running: true, checked_ms: now_ms(), subscriptions: BTreeMap::new() });
    let write = |checks: Checks| async move {
        let mut client = PgWireClient::checkout_pooled(cfg).await?;
        let written = write_value(&mut client, CHECK_KEY, &checks).await;
        PgWireClient::checkin_pooled(cfg, client).await;
        written
    };
    stream::iter(targets)
        .for_each_concurrent(AT_ONCE, |(id, target)| {
            let (checks, write) = (&checks, &write);
            async move {
                let check = match target {
                    Ok(target) => check_subscription(page, &target).await,
                    Err(err) => Check { state: String::from("failed"), reason: Some(err), checked_ms: now_ms(), ..Check::default() },
                };
                let mut checks = checks.lock().await;
                checks.subscriptions.insert(id, check);
                if let Err(err) = write(checks.clone()).await {
                    eprintln!("[history-fill] check not stored: {err}");
                }
            }
        })
        .await;
    let mut checks = checks.into_inner();
    checks.is_running = false;
    checks.checked_ms = now_ms();
    write(checks).await
}

/// Waits for a request of the Console and works on it. A run that a restart ended goes on.
pub(super) async fn run(state: AzureLogObserverState) {
    let Some(dsn) = state.config.database_url.clone() else { return };
    let Ok(cfg) = PgConnectionConfig::from_dsn(&dsn) else { return };
    loop {
        if let Err(err) = state.history_step(&dsn, &cfg).await {
            eprintln!("[history-fill] {err}");
            tokio::time::sleep(POLL * 6).await;
        }
        tokio::time::sleep(POLL).await;
    }
}

struct Asked {
    request: Option<Request>,
    status: Status,
    check_asked_ms: i64,
    checks: Checks,
}

async fn asked(cfg: &PgConnectionConfig) -> Result<Asked, String> {
    let mut client = PgWireClient::checkout_pooled(cfg).await?;
    let check_asked = read_value::<Value>(&mut client, CHECK_REQUEST_KEY).await?;
    let asked = Asked {
        request: read_value(&mut client, REQUEST_KEY).await?,
        status: read_value(&mut client, STATUS_KEY).await?.unwrap_or_default(),
        check_asked_ms: check_asked.and_then(|value| value["at_ms"].as_i64()).unwrap_or_default(),
        checks: read_value(&mut client, CHECK_KEY).await?.unwrap_or_default(),
    };
    PgWireClient::checkin_pooled(cfg, client).await;
    Ok(asked)
}

/// Whether the request is new, or its run did not end.
fn is_open(request: &Request, status: &Status) -> bool {
    request.action == "start" && !request.id.is_empty() && (request.id != status.request_id || status.state == "running")
}

impl AzureLogObserverState {
    async fn history_step(&self, dsn: &str, cfg: &PgConnectionConfig) -> Result<(), String> {
        let asked = asked(cfg).await?;
        let checks = &asked.checks;
        let is_check_due = asked.check_asked_ms > checks.asked_ms || checks.is_running || now_ms() - checks.checked_ms > CHECK_AGAIN_AFTER_MS;
        let request = asked.request.filter(|request| is_open(request, &asked.status));
        if request.is_none() && !is_check_due {
            return Ok(());
        }
        let ids = self.activity_log_subscriptions(dsn).await;
        let groups = crate::azure_log_observer_telemetry::load_saved_scope_rg_map_from_pg(dsn).await;
        let targets: Vec<_> = ids.iter().map(|id| (id.to_ascii_lowercase(), read_target(id, &groups))).collect();
        let is_stopped = AtomicBool::new(false);
        let page = |path: String| -> SourceFuture<'_, Value> {
            let is_stopped = &is_stopped;
            Box::pin(async move {
                if is_stopped.load(Ordering::SeqCst) {
                    return Err(String::from(STOPPED));
                }
                let url = format!("{ARM_BASE_URL}{path}");
                match self.get_activity_page(&url, false).await {
                    Err(err) if is_auth_token_error(&err) => self.get_activity_page(&url, true).await,
                    answer => answer,
                }
            })
        };
        if is_check_due {
            check_all(cfg, &page, targets.clone(), asked.check_asked_ms).await?;
        }
        let Some(request) = request else { return Ok(()) };
        let graph = |body: Value| -> SourceFuture<'_, Value> {
            Box::pin(async move {
                let token = Self::acquire_cached_token(&self.arm_token_cache, ARM_SCOPE, false).await?;
                let url = format!("{ARM_BASE_URL}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
                http_json_request(Method::POST, &url, &token, Some(body.to_string())).await
            })
        };
        let work = fill(cfg, Azure { page: &page, graph: &graph }, targets, &request, asked.status, &is_stopped, (PAUSE_BEFORE_NEXT_TRY, PART_LIMIT));
        let watch = async {
            loop {
                tokio::time::sleep(POLL).await;
                let now_asked = self::asked(cfg).await.ok().and_then(|asked| asked.request);
                if now_asked.is_some_and(|now_asked| now_asked != request) {
                    is_stopped.store(true, Ordering::SeqCst);
                }
            }
        };
        tokio::select! {
            done = work => done,
            () = watch => Ok(()),
        }
    }
}

async fn fill<'a>(
    cfg: &'a PgConnectionConfig,
    azure: Azure<'a>,
    targets: Vec<(String, Result<DirectReadTarget, String>)>,
    request: &Request,
    before: Status,
    is_stopped: &'a AtomicBool,
    (pause, limit): (Duration, Duration),
) -> Result<(), String> {
    let mut client = PgWireClient::checkout_pooled(cfg).await?;
    let read = load(&mut client, READ_KEY).await?.unwrap_or_default();
    let filled = load(&mut client, FILLED_KEY).await?.unwrap_or_default();
    PgWireClient::checkin_pooled(cfg, client).await;
    let mut status = if before.request_id == request.id { before } else { Status { started_ms: now_ms(), ..Status::default() } };
    status.request_id.clone_from(&request.id);
    status.days = request.days;
    status.state = String::from("running");
    status.finished_ms = None;
    // A subscription can leave the scope while the service is off.
    status.subscriptions.retain(|id, _| targets.iter().any(|(target, _)| target == id));
    let run = Run { cfg, azure, is_stopped, pause, limit, status: Mutex::new(status), filled: Mutex::new(filled) };
    run.all(targets, request.days, &read).await;
    Ok(())
}

#[cfg(test)]
#[path = "history_fill_tests.rs"]
mod tests;
