// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! From when the Activity Log is read.
//!
//! Every subscription keeps the time from which its next read starts. The time moves only past events
//! that are stored, so neither a failed read, nor a busy hour, nor a stop of the service leaves a period
//! that nobody read. The periods overlap, because Azure shows an event minutes later. What raised an
//! alert is kept as well, so that the overlap and a restart raise nothing twice.
//!
//! After a long stop the last hour is read first, so that what happens now never waits for the past. The
//! time before it stays in the record as [`Behind`] and follows, as far as each cycle has time for it.

use super::activity_alerts::{Alerts, Raised};
use super::history_coverage::{How, Span};
use super::persistence::Left;
use super::{
    http_json_request, is_auth_token_error, parse_activity_log_event, parse_authorized_rg_scopes_for_subscription,
    ActivityLogEventItem, ActivityLogOutcome, AzureLogObserverState, ARM_BASE_URL, ARM_SCOPE,
};
use crate::azure_log_observer_telemetry::MAX_ACTIVITY_LOG_SUB_CONCURRENCY;
use crate::mandatory_monitoring_observer::activity_log_direct::{read_events, read_every_page, DirectReadState, DirectReadTarget, ReadPage, TOO_LATE};
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::mandatory_monitoring_observer::telemetry_source::SourceFuture;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, Value};
use futures_util::stream::{self, StreamExt as _};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) const WINDOW_KEY: &str = "runtime:azure-log-observer:activity-window:v1";
const SOURCE_KEY: &str = "observation-campaign:source:activity-log";
const MINUTE_MS: i64 = 60_000;
/// How far every read reaches back before the previous one.
pub(super) const OVERLAP_MS: i64 = 30 * MINUTE_MS;
/// Azure keeps the Activity Log for 90 days.
pub(super) const AZURE_KEEPS_MS: i64 = 90 * 24 * 60 * MINUTE_MS;
/// The longest interval is ten minutes, so after this time a read was missing.
pub(super) const LATE_AFTER_MS: i64 = 20 * MINUTE_MS;
/// Two records of one operation can be written some time apart.
const ALERT_KEPT_MS: i64 = 60 * MINUTE_MS;
/// One request with its own repeats, and all of one cycle. A long gap goes on in the next cycle.
pub(super) const REQUEST_LIMIT: Duration = Duration::from_secs(60);
pub(super) const READ_LIMIT: Duration = Duration::from_secs(120);
/// A read that would reach back further starts with this much.
const HEAD_MS: i64 = 60 * MINUTE_MS;
/// How long one cycle reads older time, after everything that is new.
const BEHIND_LIMIT: Duration = Duration::from_secs(30);
/// The longest and the shortest part of older time that is read in one go.
const LONGEST_STEP_MS: i64 = 6 * 60 * MINUTE_MS;
const SHORTEST_STEP_MS: i64 = MINUTE_MS;

/// Why an alert comes late or again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// The service itself was off.
    Stopped,
    /// Only the read failed.
    Unread,
    /// The version before an update raised it, and nothing shows that a message arrived.
    Updated,
}

/// A time without a complete read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Gap {
    pub(super) since_ms: i64,
    pub(super) until_ms: i64,
    pub(super) why: Why,
    /// The older part is still being read, so more can follow.
    pub(super) goes_on: bool,
    /// People heard about the newest part of it before.
    pub(super) is_rest: bool,
}

/// Older time that nobody read yet, and that the reads of the present do not wait for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub(super) struct Behind {
    /// The next read of it starts here.
    from: i64,
    to: i64,
    /// Up to when the log was read before. The time from `from` to here is only an overlap.
    since: i64,
    /// Whether the service was off then.
    stopped: bool,
    /// How much one read takes, as a busy subscription answers slowly.
    step: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub(super) struct Window {
    /// The next read starts here.
    pub(super) from: i64,
    /// Up to when the log was read.
    pub(super) read_to: i64,
    /// What raised an alert, with its time.
    #[serde(default)]
    pub(super) alerted: BTreeMap<String, i64>,
    /// Messages of their own about the gap that is being read.
    #[serde(default)]
    pub(super) told_apart: usize,
    /// Late alerts that wait for the message at the end of the gap.
    #[serde(default)]
    pub(super) held: usize,
    /// The version before an update read up to `read_to`, and no read has passed that time yet.
    #[serde(default)]
    pub(super) follows_older: bool,
    /// Oldest first.
    #[serde(default)]
    pub(super) behind: Vec<Behind>,
    /// Where this read began with what is new. What it found before that comes from `behind`.
    #[serde(skip)]
    pub(super) head_from: i64,
    #[serde(skip)]
    pub(super) gap: Option<Gap>,
    /// The times that this read covers.
    #[serde(skip)]
    pub(super) covered: Vec<Span>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Windows {
    pub(super) by_scope: BTreeMap<String, Window>,
    /// What the version before an update may have told people, with the key of its alert in the inbox.
    pub(super) maybe_told: HashMap<String, String>,
    /// `false` when the database did not answer. Nothing is stored then, so the older state stays.
    pub(super) is_loaded: bool,
}

impl Window {
    fn new(read_to: i64) -> Self {
        Self { from: read_to - OVERLAP_MS, read_to, ..Self::default() }
    }

    /// Leaves everything but the last hour for later.
    fn split(&mut self, now_ms: i64, service_started_ms: i64) {
        let kept_since = now_ms - AZURE_KEEPS_MS;
        if self.from < kept_since {
            eprintln!(
                "[azure-log-observer] activity events before {} are no longer kept by Azure; not read since {}",
                format_iso_utc(kept_since),
                format_iso_utc(self.from)
            );
            self.from = kept_since;
        }
        for part in &mut self.behind {
            part.from = part.from.max(kept_since).min(part.to);
        }
        self.head_from = self.from;
        let head = now_ms - HEAD_MS;
        // The comparison with the version before an update needs that time in one read.
        if self.from >= head || self.follows_older {
            return;
        }
        let stopped = self.read_to < service_started_ms;
        match self.behind.last_mut() {
            // The start of a read that failed. Its hour has moved on.
            Some(last) if last.to >= self.from && last.stopped == stopped => last.to = last.to.max(head),
            _ => self.behind.push(Behind { from: self.from, to: head, since: self.read_to, stopped, step: LONGEST_STEP_MS }),
        }
        self.from = head;
        self.head_from = head;
    }

    /// The time that an event of this read must not be older than to be news.
    pub(super) fn gap_at(&self, at_ms: i64) -> Option<Gap> {
        self.gap.filter(|gap| at_ms <= gap.until_ms)
    }

    /// Takes over how far the older time was read.
    fn caught_up(&mut self, read: Vec<Behind>) {
        for (before, after) in self.behind.iter().zip(&read).filter(|(before, after)| after.from > before.from) {
            self.covered.push(Span(before.from, after.from, How::Late));
            let part = Gap {
                since_ms: before.from.max(before.since).min(after.from),
                until_ms: after.from,
                why: if before.stopped { Why::Stopped } else { Why::Unread },
                goes_on: false,
                is_rest: true,
            };
            self.gap = Some(self.gap.map_or(part, |gap| Gap {
                since_ms: gap.since_ms.min(part.since_ms),
                until_ms: gap.until_ms.max(part.until_ms),
                why: if part.why == Why::Stopped { Why::Stopped } else { gap.why },
                goes_on: false,
                is_rest: gap.is_rest,
            }));
        }
        self.behind = read;
        let goes_on = self.behind.iter().any(|part| part.from < part.to);
        if let Some(gap) = &mut self.gap {
            gap.goes_on = goes_on;
        }
    }

    /// The next read has to return these events again.
    fn read_again(&mut self, waiting: &[i64]) {
        for &at in waiting {
            let older = (at < self.head_from).then(|| self.behind.iter_mut().find(|part| at < part.to)).flatten();
            let from = older.map_or(&mut self.from, |part| &mut part.from);
            *from = (*from).min(at);
        }
        self.behind.retain(|part| part.from < part.to);
    }

    /// Moves to the end of a read. `None` means that nothing was read.
    fn advance(&mut self, through: Option<i64>, now_ms: i64, service_started_ms: i64) {
        let Some(through) = through else { return };
        if now_ms - self.read_to > LATE_AFTER_MS {
            let why = if self.read_to < service_started_ms { Why::Stopped } else { Why::Unread };
            self.gap = Some(Gap { since_ms: self.read_to, until_ms: through, why, goes_on: false, is_rest: false });
        }
        let (since, how) = self.gap.map_or((self.from, How::Live), |gap| (gap.since_ms.max(self.from), How::Late));
        self.covered.push(Span(since, through, how));
        self.follows_older &= through < self.read_to;
        self.read_to = self.read_to.max(through);
        self.from = self.from.max(through - OVERLAP_MS);
    }
}

/// What the process knows and the database does not have yet.
pub(super) struct Memory {
    started_ms: i64,
    unsaved: Mutex<BTreeMap<String, i64>>,
    is_behind: AtomicBool,
}

impl Default for Memory {
    fn default() -> Self {
        Self { started_ms: now_ms(), unsaved: Mutex::default(), is_behind: AtomicBool::new(false) }
    }
}

pub(super) fn now_ms() -> i64 {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX)
}

impl Memory {
    /// Whether older time is left to read.
    pub(super) fn is_behind(&self) -> bool {
        self.is_behind.load(Ordering::SeqCst)
    }

    pub(super) fn remember(&self, raised: &[Raised]) {
        let mut unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        unsaved.extend(raised.iter().map(|one| (one.key.clone(), one.at_ms)));
    }

    /// The state of the subscriptions, with everything that already raised an alert.
    async fn load(&self, dsn: &str, scopes: &[String], now_ms: i64) -> Windows {
        let loaded = async {
            let pg_cfg = PgConnectionConfig::from_dsn(dsn)?;
            let mut client = PgWireClient::checkout_pooled(&pg_cfg).await?;
            let loaded = stored_windows(&mut client, scopes, now_ms).await;
            PgWireClient::checkin_pooled(&pg_cfg, client).await;
            loaded
        }
        .await;
        let mut windows = match loaded {
            Ok(by_scope) => Windows { by_scope, is_loaded: true, ..Windows::default() },
            Err(err) => {
                eprintln!("[azure-log-observer] the last read time of the activity log is unknown: {err}");
                let by_scope = scopes.iter().map(|scope| (scope.clone(), Window::new(now_ms))).collect();
                Windows { by_scope, ..Windows::default() }
            }
        };
        let unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        for window in windows.by_scope.values_mut() {
            window.alerted.extend(unsaved.iter().map(|(key, at)| (key.clone(), *at)));
        }
        windows
    }

    /// Stores how far the read got, once its events are stored.
    pub(super) async fn store(&self, client: &mut PgWireClient, read: &ActivityLogOutcome, alerts: &Alerts, left: Left) {
        self.unsaved.lock().unwrap_or_else(PoisonError::into_inner).retain(|key, _| !left.unrecorded.contains(key));
        if !read.windows.is_loaded {
            return;
        }
        let mut next = read.windows.by_scope.clone();
        for one in alerts.raised.iter().filter(|one| !left.unrecorded.contains(&one.key)) {
            if let Some(window) = next.get_mut(&one.scope) {
                window.alerted.insert(one.key.clone(), one.at_ms);
            }
        }
        for (scope, window) in &mut next {
            window.read_again(left.waiting.get(scope).map_or(&[], Vec::as_slice));
            window.told_apart = if window.gap.is_some() || !window.behind.is_empty() { window.told_apart + alerts.told_apart } else { 0 };
            let is_told = window.gap.is_some_and(|gap| !gap.goes_on);
            window.held = if is_told { 0 } else { window.held + alerts.held.get(scope).copied().unwrap_or_default() };
            let oldest = window.behind.iter().map(|part| part.from).fold(window.from, i64::min) - ALERT_KEPT_MS;
            window.alerted.retain(|_, at| *at >= oldest);
        }
        // Before the position, so that a stop in between only repeats it.
        let covered = next.iter().map(|(scope, window)| (scope.clone(), window.covered.clone())).collect();
        if let Err(err) = super::history_coverage::add_read(client, &covered, now_ms()).await {
            eprintln!("[azure-log-observer] the time that was read is not stored: {err}");
        }
        self.is_behind.store(next.values().any(|window| !window.behind.is_empty()), Ordering::SeqCst);
        match save(client, &next).await {
            Ok(()) => self.unsaved.lock().unwrap_or_else(PoisonError::into_inner).clear(),
            Err(err) => eprintln!("[azure-log-observer] the last read time of the activity log was not stored: {err}"),
        }
    }
}

/// The stored windows. A subscription without one gets it now, so that a first read that fails does not
/// move its start. An installation that was updated goes on where the version before it stopped.
async fn stored_windows(client: &mut PgWireClient, scopes: &[String], now_ms: i64) -> Result<BTreeMap<String, Window>, String> {
    let rows = client
        .simple_query(&format!(
            "SELECT key, value::text FROM state_kv WHERE key IN ({}, {})",
            pg_quote_literal(WINDOW_KEY),
            pg_quote_literal(SOURCE_KEY)
        ))
        .await?
        .rows;
    let value = |wanted: &str| {
        let row = rows.iter().find(|row| row.first().and_then(Option::as_deref) == Some(wanted))?;
        serde_json::from_str::<Value>(row.get(1)?.as_deref()?).ok()
    };
    let stored = value(WINDOW_KEY);
    let before = value(SOURCE_KEY)
        .filter(|source| stored.is_none() && matches!(source["status"].as_str(), Some("healthy" | "partial")))
        .and_then(|source| parse_iso8601_utc_ms(source["observed_at"].as_str()?));
    let first = Window { follows_older: before.is_some(), ..Window::new(before.map_or(now_ms, |at| at.min(now_ms))) };
    let mut added = BTreeMap::new();
    let windows = scopes
        .iter()
        .map(|scope| {
            let known = stored.as_ref().and_then(|value| Window::deserialize(value.get(scope)?).ok());
            let window = known.unwrap_or_else(|| {
                added.insert(scope.clone(), first.clone());
                first.clone()
            });
            (scope.clone(), window)
        })
        .collect();
    if !added.is_empty() {
        save(client, &added).await?;
    }
    Ok(windows)
}

async fn save(client: &mut PgWireClient, windows: &BTreeMap<String, Window>) -> Result<(), String> {
    let value = serde_json::to_string(windows).map_err(|err| err.to_string())?;
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = state_kv.value || EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(WINDOW_KEY),
            pg_quote_literal(&value)
        ))
        .await
        .map(|_| ())
}

pub(super) fn scope_of(subscription: &str) -> String {
    format!("scope-{}", &super::sha256_hex(subscription.as_bytes())[..16])
}

/// The subscription with the resource groups that an operator chose, if any.
pub(super) fn read_target(id: &str, saved_groups: &BTreeMap<String, Vec<String>>) -> Result<DirectReadTarget, String> {
    let resource_groups = match parse_authorized_rg_scopes_for_subscription(id)? {
        Some(groups) => Some(groups),
        None => saved_groups.get(&id.to_ascii_lowercase()).cloned(),
    };
    Ok(DirectReadTarget { subscription_id: id.to_string(), resource_groups })
}

struct ReadSubscription {
    scope: String,
    events: Vec<ActivityLogEventItem>,
    state: DirectReadState,
    through: Option<i64>,
}

/// Reads older time of one subscription step by step until `deadline`. A step counts only as a whole.
async fn read_behind(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    mut behind: Vec<Behind>,
    deadline: tokio::time::Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> (Vec<Behind>, Option<String>) {
    let get = |path: String| -> SourceFuture<'_, Value> {
        Box::pin(async move {
            crate::activity_log_pace::wait_for_room(&path).await;
            get(path).await
        })
    };
    for part in &mut behind {
        while part.from < part.to {
            let started = tokio::time::Instant::now();
            if started >= deadline {
                return (behind, None);
            }
            let to = part.to.min(part.from + part.step);
            let mut events = Vec::new();
            let read = tokio::time::timeout_at(
                deadline,
                read_every_page(&get, target, (part.from, to), REQUEST_LIMIT, deadline, &mut |event| events.push(event.clone())),
            )
            .await
            .unwrap_or_else(|_| DirectReadState::Failed(String::from(TOO_LATE)));
            match read {
                DirectReadState::Failed(reason) if reason == TOO_LATE => {
                    // With half of the time it was too much for one step, and else only too late in this cycle.
                    if deadline - started >= BEHIND_LIMIT / 2 {
                        part.step = (part.step / 2).max(SHORTEST_STEP_MS);
                    }
                    return (behind, None);
                }
                DirectReadState::Failed(reason) => return (behind, Some(reason)),
                _ => {}
            }
            events.iter().for_each(&mut *keep);
            part.from = to;
            part.step = (part.step * 2).min(LONGEST_STEP_MS);
        }
    }
    (behind, None)
}

impl AzureLogObserverState {
    /// Reads every subscription from where its last read ended. One that fails is read again from the
    /// same time.
    pub(super) async fn read_activity_log(&self, dsn: &str, subscriptions: &[String]) -> ActivityLogOutcome {
        let first_error = Mutex::new(None::<String>);
        let get = |path: String| -> SourceFuture<'_, Value> {
            let first_error = &first_error;
            Box::pin(async move {
                let answer = self.get_activity_path(&path).await;
                if let Err(err) = &answer {
                    first_error.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(|| err.clone());
                }
                answer
            })
        };
        let mut outcome = self.read_activity_log_through(&get, dsn, subscriptions).await;
        // The answer of Azure says more than the state of a read.
        let said = first_error.lock().unwrap_or_else(PoisonError::into_inner).take();
        if outcome.error.is_some() && said.is_some() {
            outcome.error = said;
        }
        outcome
    }

    pub(super) async fn get_activity_path(&self, path: &str) -> Result<Value, String> {
        let url = format!("{ARM_BASE_URL}{path}");
        let answer = self.get_activity_page(&url, false).await;
        if answer.as_ref().err().is_some_and(|err| is_auth_token_error(err)) {
            return self.get_activity_page(&url, true).await;
        }
        answer
    }

    pub(super) async fn get_activity_page(&self, url: &str, with_new_token: bool) -> Result<Value, String> {
        let token = Self::acquire_cached_token(&self.arm_token_cache, ARM_SCOPE, with_new_token)
            .await
            .map_err(|err| format!("arm token error: {err}"))?;
        http_json_request(Method::GET, url, &token, None).await
    }

    pub(super) async fn read_activity_log_through(
        &self,
        get: &ReadPage<'_>,
        dsn: &str,
        subscriptions: &[String],
    ) -> ActivityLogOutcome {
        let started = Instant::now();
        let now_ms = now_ms();
        let deadline = tokio::time::Instant::now() + READ_LIMIT;
        let scopes: Vec<String> = subscriptions.iter().map(|id| scope_of(id)).collect();
        let mut windows = self.activity_memory.load(dsn, &scopes, now_ms).await;
        windows.by_scope.values_mut().for_each(|window| window.split(now_ms, self.activity_memory.started_ms));
        let saved_groups = crate::azure_log_observer_telemetry::load_saved_scope_rg_map_from_pg(dsn).await;
        let (known, saved_groups) = (&windows.by_scope, &saved_groups);
        let reads: Vec<ReadSubscription> = stream::iter(subscriptions.to_vec())
            .map(|id| async move {
                let scope = scope_of(&id);
                let target = match read_target(&id, saved_groups) {
                    Ok(target) => target,
                    Err(err) => {
                        return ReadSubscription { scope, events: Vec::new(), state: DirectReadState::Failed(err), through: None }
                    }
                };
                let from = known.get(&scope).map_or(now_ms - OVERLAP_MS, |window| window.from);
                let is_judged = crate::mandatory_monitoring_observer::controls_judge_subscription(&id);
                let mut events = Vec::new();
                let mut keep = |event: &Value| events.extend(parse_activity_log_event(event, &id, is_judged));
                let (state, through) = read_events(get, &target, (from, now_ms), REQUEST_LIMIT, deadline, &mut keep).await;
                ReadSubscription { scope, events, state, through }
            })
            .buffered(MAX_ACTIVITY_LOG_SUB_CONCURRENCY)
            .collect()
            .await;

        let (mut events, mut ends, mut error) = (Vec::new(), Vec::new(), None);
        let is_any_read = reads.iter().any(|read| read.through.is_some());
        for read in reads {
            ends.push((read.scope, read.through));
            match read.state {
                DirectReadState::Failed(err) => {
                    error.get_or_insert(err);
                }
                DirectReadState::Truncated => {
                    eprintln!("[azure-log-observer] one minute has more activity events than can be read");
                    error.get_or_insert_with(|| String::from("page_limit_reached"));
                }
                _ => {}
            }
            events.extend(read.events);
        }
        // The present is complete, so the past gets its turn. Whoever has the least left is done first.
        let deadline = tokio::time::Instant::now() + BEHIND_LIMIT;
        let left_of = |window: &Window| window.behind.iter().map(|part| part.to - part.from).sum::<i64>();
        let mut late: Vec<(&String, String, &Window)> =
            subscriptions.iter().map(|id| (id, scope_of(id))).filter_map(|(id, scope)| Some((id, scope.clone(), known.get(&scope)?))).collect();
        late.retain(|(_, _, window)| !window.behind.is_empty());
        late.sort_by_key(|(_, _, window)| left_of(window));
        let late: Vec<_> = stream::iter(late.into_iter().map(|(id, scope, window)| (id.clone(), scope, window.behind.clone())).collect::<Vec<_>>())
            .map(|(id, scope, behind)| async move {
                let mut events = Vec::new();
                let Ok(target) = read_target(&id, saved_groups) else { return (scope, events, behind, None) };
                let is_judged = crate::mandatory_monitoring_observer::controls_judge_subscription(&id);
                let mut keep = |event: &Value| events.extend(parse_activity_log_event(event, &id, is_judged));
                let (behind, failed) = read_behind(get, &target, behind, deadline, &mut keep).await;
                (scope, events, behind, failed)
            })
            .buffer_unordered(MAX_ACTIVITY_LOG_SUB_CONCURRENCY)
            .collect()
            .await;
        let mut caught_up = Vec::new();
        for (scope, older, behind, failed) in late {
            events.extend(older);
            caught_up.push((scope, behind));
            error = error.or(failed);
        }
        // Two parts of a read share the events at their border.
        let mut seen = HashSet::new();
        events.retain(|event| seen.insert(event.event_id.clone()));
        // What is new is stored first, because one cycle stores a limited number.
        events.sort_by_cached_key(|event| {
            let at = parse_iso8601_utc_ms(&event.timestamp);
            (at.zip(known.get(&event.scope_ref)).is_some_and(|(at, window)| at < window.head_from), at)
        });
        super::activity_handover::recognize(dsn, &mut windows, &events).await;
        super::install_roles::recognize(dsn, &mut events).await;
        let writes: Vec<_> = events.iter().filter_map(|event| event.protection.as_deref().cloned()).collect();
        super::defender_protection::prove(get, &writes).await;
        super::other_installation::recognize(dsn, &mut events).await;
        for (scope, through) in ends {
            if let Some(window) = windows.by_scope.get_mut(&scope) {
                window.advance(through, now_ms, self.activity_memory.started_ms);
            }
        }
        for (scope, behind) in caught_up {
            if let Some(window) = windows.by_scope.get_mut(&scope) {
                window.caught_up(behind);
            }
        }
        let word = |all: &str, some: &str, none: &str| {
            String::from(if !is_any_read { none } else if error.is_some() { some } else { all })
        };
        ActivityLogOutcome {
            subscription_id: subscriptions.first().cloned().unwrap_or_default(),
            status: word("healthy", "partial", "degraded"),
            coverage: word("ready", "partial", "unreachable"),
            freshness: word("fresh", "fresh", "unavailable"),
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            events,
            error,
            windows,
        }
    }
}

#[cfg(test)]
#[path = "activity_window_pg_tests.rs"]
mod pg_tests;
