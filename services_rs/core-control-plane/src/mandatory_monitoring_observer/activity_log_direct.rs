// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Direct Activity Log reads over ARM (`Microsoft.Insights/eventtypes/management/values`).
//!
//! `AzureActivity` in Log Analytics exists only when an operator routed the subscription's Activity
//! Log there. ARM keeps the same events for 90 days for every subscription the identity can read, so
//! the fast lane reads them directly and merges the result with whatever Log Analytics returns.
//!
//! Rows are projected to the exact column names of [`super::collectors::LA_AZURE_ACTIVITY_10M_KQL`]
//! so both sources share one mapper. Only whitelisted request-body scalars survive; the body itself
//! is never kept, logged, or returned.
//!
//! Azure writes the request body only on the `Started` record of an operation, never on the final
//! one. Rules judge final records, so [`ActivityRowBuilder`] carries the values over from the start.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::time::Instant;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::keeps_installer;
use fdai_http_runtime::serde_json::{self, Map, Value};
use futures_util::stream::{self, StreamExt as _};

use super::collectors::{format_iso_utc, COVERAGE_ARM_CONCURRENCY};
use super::source_windows::{ReadPlan, SourcePositions, Unread};
use super::telemetry_source::{MandatoryTelemetrySource, SourceFuture};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use crate::activity_log_pace;
use crate::azure_log_observer::{install_roles::InstallRecord, ARM_BASE_URL};
use crate::azure_log_observer_telemetry::{
    activity_log_group_reads, extract_safe_arm_next_link, MAX_ACTIVITY_LOG_PAGES,
};

/// Lane source name (status, errors, truncation).
pub const SOURCE_ACTIVITY_LOG_DIRECT: &str = "arm_activity_log";
/// Activity Log records reach ARM minutes after the operation, so every pull reads this much again.
/// Events that were judged already are recognised and dropped.
pub const DIRECT_OVERLAP_MS: i64 = 40 * 60 * 1_000;
/// Longest part of a gap read in one go, and the shortest one a crowded part is split into.
const CHUNK_MS: i64 = 6 * 60 * 60 * 1_000;
const MIN_CHUNK_MS: i64 = 60 * 1_000;
/// A part that took at most this many pages is followed by one twice as long.
const FEW_PAGES: usize = 10;
/// So many operations are remembered between two cycles for the sake of the past.
const MAX_REMEMBERED: usize = 50_000;
/// A read about the past may wait this long for its turn.
const PACE_WAIT: Duration = Duration::from_secs(35);
/// The reason of a read that ran out of time.
pub(crate) const TOO_LATE: &str = "lane_deadline_exceeded";
const CALL_TIMEOUT: &str = "source_call_timeout";

const OID_CLAIM: &str = "http://schemas.microsoft.com/identity/claims/objectidentifier";

/// Path before the ID of a management group.
pub const MANAGEMENT_GROUPS: &str = "/providers/Microsoft.Management/managementGroups/";

/// One subscription to read. `resource_groups` is the operator-authorized scope, if narrowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectReadTarget {
    pub subscription_id: String,
    pub resource_groups: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectReadState {
    /// Every page of the window was read for the whole subscription.
    Complete,
    /// Read, but only for the authorized resource groups: subscription-level operations are unseen.
    Scoped,
    /// Like `Scoped`, and the workspace holds the log of the whole subscription.
    Routed,
    /// The page bound was reached; older events in the window are missing.
    Truncated,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct DirectActivityRead {
    pub rows: Vec<Value>,
    /// Further end records of an operation in `rows`. They tell nothing new, but the caller has to
    /// remember them, because a later read can return them without the first one.
    pub repeats: Vec<Value>,
    pub subscriptions: BTreeMap<String, DirectReadState>,
    /// Records about what an installation of FDAI does, to tell its own acts from others.
    pub(crate) installation: Vec<InstallRecord>,
    /// What is read now without a hole: `(subscription, from, to)`.
    pub covered: Vec<(String, i64, i64)>,
    /// Subscriptions of which something earlier is still missing.
    pub behind: BTreeSet<String>,
    /// Acts of the present are judged here before what happened shortly before them is read.
    pub(crate) is_present_unfinished: bool,
}

impl DirectActivityRead {
    #[must_use]
    pub fn complete_count(&self) -> usize {
        self.subscriptions.values().filter(|s| **s == DirectReadState::Complete).count()
    }

    /// `true` when every requested subscription was read as far as its scope allows.
    #[must_use]
    pub fn all_read(&self) -> bool {
        !self.subscriptions.is_empty()
            && self.subscriptions.values().all(|s| matches!(s, DirectReadState::Complete | DirectReadState::Scoped | DirectReadState::Routed))
    }

    /// `true` only when every requested subscription was read completely, without a missing part.
    #[must_use]
    pub fn all_complete(&self) -> bool {
        self.behind.is_empty() && !self.subscriptions.is_empty() && self.complete_count() == self.subscriptions.len()
    }

    #[must_use]
    pub fn is_complete(&self, subscription_id: &str) -> bool {
        self.subscriptions.get(&subscription_id.trim().to_ascii_lowercase()) == Some(&DirectReadState::Complete)
    }

    #[must_use]
    pub fn first_error(&self) -> Option<String> {
        self.subscriptions.values().find_map(|s| match s {
            DirectReadState::Failed(e) => Some(e.clone()),
            DirectReadState::Truncated => Some(String::from("page_limit_reached")),
            _ => None,
        })
    }
}

fn is_valid_subscription_id(sub: &str) -> bool {
    !sub.is_empty() && sub.len() <= 64 && sub.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn is_valid_resource_group(rg: &str) -> bool {
    !rg.is_empty()
        && rg.chars().count() <= 90
        && rg.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')'))
}

pub(crate) fn encode(raw: &str) -> String {
    use std::fmt::Write as _;
    raw.bytes().fold(String::with_capacity(raw.len() * 2), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

/// Start of the path of a log above the subscriptions: `""` for the tenant, else a management group.
fn log_path_above(scope: &str, (since_ms, until_ms): (i64, Option<i64>)) -> Result<String, String> {
    let group = scope.strip_prefix(MANAGEMENT_GROUPS);
    let is_group_id = |id: &str| !id.is_empty() && id.len() <= 90 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')'));
    if !scope.is_empty() && !group.is_some_and(is_group_id) {
        return Err(String::from("invalid_scope"));
    }
    let mut filter = format!("eventTimestamp ge '{}'", format_iso_utc(since_ms));
    if let Some(until) = until_ms {
        filter.push_str(&format!(" and eventTimestamp le '{}'", format_iso_utc(until)));
    }
    let version = if scope.is_empty() { "2015-04-01" } else { "2017-03-01-preview" };
    Ok(format!("{scope}/providers/Microsoft.Insights/eventtypes/management/values?api-version={version}&$filter={}", encode(&filter)))
}

fn first_page_path(sub: &str, window: (i64, Option<i64>), group: Option<&str>) -> Result<String, String> {
    match group {
        Some(group) if !is_valid_resource_group(group) => Err(String::from("invalid_resource_group_scope")),
        Some(group) => Ok(filtered_page_path(sub, window, &format!(" and resourceGroupName eq '{group}'"))),
        None => Ok(filtered_page_path(sub, window, "")),
    }
}

/// The log of one resource and of everything below it. Azure takes the ID in any case.
fn resource_page_path(resource: &str, window: (i64, Option<i64>)) -> Result<String, String> {
    let is_plain = resource.chars().all(|c| c.is_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '(' | ')'));
    let sub = resource.strip_prefix("/subscriptions/").and_then(|rest| rest.split_once("/resourcegroups/")).map(|(sub, _)| sub);
    match sub.filter(|sub| is_plain && is_valid_subscription_id(sub)) {
        Some(sub) => Ok(filtered_page_path(sub, window, &format!(" and resourceUri eq '{resource}'"))),
        None => Err(String::from("invalid_resource_id")),
    }
}

fn filtered_page_path(sub: &str, (since_ms, until_ms): (i64, Option<i64>), more: &str) -> String {
    let mut filter = format!("eventTimestamp ge '{}'", format_iso_utc(since_ms));
    if let Some(until) = until_ms {
        filter.push_str(&format!(" and eventTimestamp le '{}'", format_iso_utc(until)));
    }
    filter.push_str(more);
    format!(
        "/subscriptions/{sub}/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01&$filter={}",
        encode(&filter)
    )
}

/// A stretch that is read part by part, oldest first. A slow or crowded read needs several cycles.
#[derive(Clone, Copy, Debug)]
struct Pass {
    /// What counts as read once the pass has come this far, without the overlap.
    from_ms: i64,
    to_ms: i64,
    /// What is read. The end stays where it was when the pass began: records that arrive late are found
    /// by the next pass, which reads the last part of this one again.
    since_ms: i64,
    until_ms: i64,
    /// Everything before this is read.
    next_ms: i64,
    step_ms: i64,
}

impl Pass {
    fn is_done(&self) -> bool {
        self.next_ms >= self.until_ms
    }

    fn covered(&self) -> Option<(i64, i64)> {
        let to = self.next_ms.min(self.to_ms);
        (to > self.from_ms).then_some((self.from_ms, to))
    }

    /// Reads on until the end or the deadline. Azure answers with the newest page first, so a part counts
    /// only as a whole: the end of an act without its start would be judged before what explains it.
    async fn go_on(&mut self, get: &ReadPage<'_>, target: &DirectReadTarget, per_call: Duration, deadline: Instant, builder: &mut ActivityRowBuilder) -> DirectReadState {
        let pages = AtomicUsize::new(0);
        let counted = |path: String| {
            pages.fetch_add(1, Ordering::Relaxed);
            get(path)
        };
        let (mut state, mut is_first) = (DirectReadState::Complete, true);
        while !self.is_done() {
            let to = self.until_ms.min(self.next_ms + self.step_ms);
            let length = to - self.next_ms;
            let mut held: Vec<Value> = Vec::new();
            pages.store(0, Ordering::Relaxed);
            let read = read_pages(&counted, target, (self.next_ms, Some(to)), MAX_ACTIVITY_LOG_PAGES, per_call, deadline, &mut |event| held.push(event.clone())).await;
            match read {
                DirectReadState::Truncated if length > MIN_CHUNK_MS => {
                    self.step_ms = (length / 2).max(MIN_CHUNK_MS);
                    continue;
                }
                DirectReadState::Failed(reason) => {
                    // The whole time was not enough for this part, so the next cycle begins with less.
                    if is_first && matches!(reason.as_str(), TOO_LATE | CALL_TIMEOUT) {
                        self.step_ms = (length / 2).max(MIN_CHUNK_MS);
                    }
                    return DirectReadState::Failed(reason);
                }
                // Reading it once more would end the same way; the state says that events are missing.
                DirectReadState::Truncated => state = DirectReadState::Truncated,
                read if state == DirectReadState::Complete => state = read,
                _ => {}
            }
            held.iter().for_each(|event| builder.push(event));
            self.next_ms = to;
            is_first = false;
            if pages.load(Ordering::Relaxed) <= FEW_PAGES {
                self.step_ms = (self.step_ms * 2).min(CHUNK_MS);
            }
        }
        state
    }
}

/// What a cycle could not finish. Without it a read that takes longer than one cycle would begin again
/// every time and never end. A restart loses only the time that it took.
#[derive(Default)]
pub(crate) struct UnfinishedReads(BTreeMap<String, Unfinished>);

struct Unfinished {
    builder: ActivityRowBuilder,
    whole: Vec<(i64, i64)>,
    newest: Option<Pass>,
    past: Option<Pass>,
}

/// One subscription while it is read: the newest part first, then what is missing before it. All parts feed
/// one builder, so an operation that began in one part and ended in the other stays one row.
struct SubscriptionRead {
    target: DirectReadTarget,
    plan: ReadPlan,
    work: Unfinished,
    state: DirectReadState,
    covered: Vec<(i64, i64)>,
    is_behind: bool,
    /// Nothing after this was read without a hole, although records from there are known.
    read_ms: Option<i64>,
}

fn is_read(state: &DirectReadState) -> bool {
    matches!(state, DirectReadState::Complete | DirectReadState::Scoped)
}

impl SubscriptionRead {
    /// One look at the newest records. What it finds is judged at once, also when it does not reach back
    /// to what was read before; then a pass reads everything in order.
    async fn newest(src: &dyn MandatoryTelemetrySource, target: DirectReadTarget, plan: ReadPlan, before: Option<Unfinished>, now_ms: i64, per_call: Duration, deadline: Instant) -> Self {
        let mut work = before.unwrap_or_else(|| Unfinished {
            builder: ActivityRowBuilder::new(target.subscription_id.trim()),
            whole: Vec::new(),
            newest: None,
            past: None,
        });
        let get = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { src.arm_get(&path).await }) };
        let since = work.newest.map_or(plan.since_ms, |pass| pass.until_ms);
        // The pass needs the larger share, because the look reads the same again in every cycle.
        let share = if work.newest.is_some() { 3 } else { 2 };
        let look_until = Instant::now() + deadline.saturating_duration_since(Instant::now()) / share;
        let mut oldest = now_ms;
        let builder = &mut work.builder;
        // Without an upper end, so that a clock difference hides nothing.
        let state = read_pages(&get, &target, (since, None), MAX_ACTIVITY_LOG_PAGES, per_call, look_until, &mut |event| {
            oldest = oldest.min(event_time_ms(event));
            builder.push(event);
        })
        .await;
        let mut covered = Vec::new();
        let is_all = is_read(&state) || (state == DirectReadState::Truncated && now_ms - since <= MIN_CHUNK_MS);
        if is_read(&state) {
            work.whole.push((since, now_ms));
        }
        if work.newest.is_none() {
            if is_all {
                covered.push((plan.from_ms, now_ms));
            } else {
                let length = now_ms - since;
                // As much as the look could read is what fits into one part.
                let fits = if oldest < now_ms { now_ms - oldest.max(since) } else { length / 8 };
                let step_ms = fits.min(length / 2).clamp(MIN_CHUNK_MS, CHUNK_MS);
                work.newest = Some(Pass { from_ms: plan.from_ms, to_ms: now_ms, since_ms: since, until_ms: now_ms, next_ms: since, step_ms });
            }
        }
        Self { target, plan, work, state, covered, is_behind: false, read_ms: None }
    }

    /// Reads what the look at the newest records left out, then what is missing from earlier, oldest first,
    /// until the time is over. What it could not read is read next time.
    async fn go_on(mut self, src: &dyn MandatoryTelemetrySource, now_ms: i64, per_call: Duration, deadline: Instant) -> Self {
        if let Some(mut pass) = self.work.newest.take() {
            let get = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { src.arm_get(&path).await }) };
            let state = pass.go_on(&get, &self.target, per_call, deadline, &mut self.work.builder).await;
            self.covered.extend(pass.covered());
            if pass.next_ms > pass.since_ms && state != DirectReadState::Truncated {
                self.work.whole.push((pass.since_ms, pass.next_ms));
            }
            let is_present_read = pass.until_ms == now_ms || is_read(&self.state);
            if !pass.is_done() {
                self.work.newest = Some(pass);
                self.state = state;
            } else if is_present_read {
                self.state = state;
            }
            self.is_behind = !pass.is_done() || !is_present_read;
            self.read_ms = self.is_behind.then_some(pass.next_ms);
        }
        // Without the newest part there is no reason to read about the past.
        if self.is_behind || !(is_read(&self.state) || self.state == DirectReadState::Truncated) {
            return self;
        }
        self.is_behind = !self.plan.unread.is_empty();
        let get = |path: String| -> SourceFuture<'_, Value> {
            Box::pin(async move {
                if tokio::time::timeout_at(deadline, activity_log_pace::wait_for_room(&path)).await.is_err() {
                    return Err(String::from(TOO_LATE));
                }
                src.arm_get(&path).await
            })
        };
        let mut before = self.work.past.take();
        for part in std::mem::take(&mut self.plan.unread) {
            let mut from_ms = part.from_ms;
            let mut at = part.since_ms;
            while at < part.until_ms {
                let is_same = |pass: &Pass| pass.since_ms <= at && pass.to_ms > at && pass.to_ms <= part.until_ms;
                let mut pass = before.take().filter(is_same).unwrap_or_else(|| Self::past_pass(&part, from_ms, at, now_ms));
                let state = pass.go_on(&get, &self.target, per_call + PACE_WAIT, deadline, &mut self.work.builder).await;
                self.covered.extend(pass.covered());
                if state == DirectReadState::Truncated {
                    self.state = state;
                } else if pass.next_ms > pass.since_ms {
                    self.work.whole.push((pass.since_ms, pass.next_ms));
                }
                if !pass.is_done() {
                    self.work.past = Some(pass);
                    return self;
                }
                (from_ms, at) = (pass.to_ms, pass.to_ms);
            }
        }
        self.is_behind = false;
        self
    }

    fn past_pass(part: &Unread, from_ms: i64, at: i64, now_ms: i64) -> Pass {
        let to_ms = part.until_ms.min(at + CHUNK_MS);
        // The overlap on both sides joins what began before the part or ended after it.
        let (since_ms, until_ms) = (at - DIRECT_OVERLAP_MS, (to_ms + DIRECT_OVERLAP_MS).min(now_ms));
        Pass { from_ms, to_ms, since_ms, until_ms, next_ms: since_ms, step_ms: until_ms - since_ms }
    }

    /// The rows, and what the next cycle goes on with.
    fn finish(self) -> (ActivityRows, Option<Unfinished>) {
        let Self { mut work, read_ms, .. } = self;
        let mut known = work.builder.clone();
        if let Some(at) = read_ms {
            known.leave_out_unexplained(at);
        }
        let rows = known.finish(&work.whole);
        match (work.newest, work.past) {
            // The next look reaches further than this one.
            (Some(pass), _) => work.whole.retain(|(from, _)| *from < pass.until_ms),
            (None, Some(_)) if work.builder.closed.len() <= MAX_REMEMBERED => {}
            _ => return (rows, None),
        }
        (rows, Some(work))
    }
}

/// Answers an ARM path with one page.
pub(crate) type ReadPage<'s> = dyn Fn(String) -> SourceFuture<'s, Value> + Send + Sync + 's;

/// Reads the events of one subscription, oldest part first, and says up to when it is complete. A part
/// with more events than one read returns is read again in halves.
pub(crate) async fn read_events(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    window: (i64, i64),
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> (DirectReadState, Option<i64>) {
    // The newest part has no upper end, so that a clock difference hides nothing.
    read_parts(get, target, window, true, per_call, deadline, keep).await
}

/// Like [`read_events`] for a time that is over: nothing after its end is read.
pub(crate) async fn read_past_events(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    window: (i64, i64),
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> (DirectReadState, Option<i64>) {
    read_parts(get, target, window, false, per_call, deadline, keep).await
}

/// Every page of a time that is over, however many there are. The deadline is the only bound.
pub(crate) async fn read_every_page(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    (from, to): (i64, i64),
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> DirectReadState {
    read_pages(get, target, (from, Some(to)), usize::MAX, per_call, deadline, keep).await
}

async fn read_parts(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    (since_ms, now_ms): (i64, i64),
    has_open_end: bool,
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> (DirectReadState, Option<i64>) {
    let mut parts: Vec<(i64, i64)> = Vec::new();
    let mut from = since_ms;
    while from < now_ms {
        let to = if now_ms - from <= CHUNK_MS { now_ms } else { from + CHUNK_MS };
        parts.push((from, to));
        from = to;
    }
    parts.reverse();
    let mut read_through = None;
    let mut state = DirectReadState::Complete;
    while let Some((from, to)) = parts.pop() {
        let window = (from, (!has_open_end || to < now_ms).then_some(to));
        // Azure answers with the newest page first. What is new is judged at once, but the end of a past
        // part without its start would count as judged before the acts that explain it are read.
        let mut held: Vec<Value> = Vec::new();
        let mut hold = |event: &Value| held.push(event.clone());
        let sink: &mut (dyn FnMut(&Value) + Send) = if has_open_end { &mut *keep } else { &mut hold };
        let read = read_pages(get, target, window, MAX_ACTIVITY_LOG_PAGES, per_call, deadline, sink).await;
        let is_read_again = matches!(read, DirectReadState::Failed(_)) || (read == DirectReadState::Truncated && to - from > MIN_CHUNK_MS);
        if !is_read_again {
            held.iter().for_each(&mut *keep);
        }
        match read {
            DirectReadState::Truncated if to - from > MIN_CHUNK_MS => {
                let middle = from + (to - from) / 2;
                parts.push((middle, to));
                parts.push((from, middle));
            }
            DirectReadState::Failed(e) => {
                state = DirectReadState::Failed(e);
                break;
            }
            DirectReadState::Truncated => {
                // Reading it once more would end the same way; the state says that events are missing.
                state = DirectReadState::Truncated;
                read_through = Some(to);
            }
            read => {
                if state == DirectReadState::Complete {
                    state = read;
                }
                read_through = Some(to);
            }
        }
    }
    (state, read_through)
}

async fn read_pages(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    window: (i64, Option<i64>),
    page_limit: usize,
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> DirectReadState {
    let sub = target.subscription_id.trim();
    if !is_valid_subscription_id(sub) {
        return DirectReadState::Failed(String::from("invalid_subscription_id"));
    }
    let groups = activity_log_group_reads(target.resource_groups.as_deref());
    let paths = groups.into_iter().map(|group| first_page_path(sub, window, group.as_deref())).collect();
    match follow_pages(get, paths, page_limit, per_call, deadline, keep).await {
        DirectReadState::Complete if target.resource_groups.as_ref().is_some_and(|g| !g.is_empty()) => DirectReadState::Scoped,
        state => state,
    }
}

async fn follow_pages(
    get: &ReadPage<'_>,
    first_pages: Vec<Result<String, String>>,
    page_limit: usize,
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> DirectReadState {
    let mut truncated = false;
    for first in first_pages {
        let mut next = match first {
            Ok(p) => Some(p),
            Err(e) => return DirectReadState::Failed(e),
        };
        let mut pages = 0_usize;
        while let Some(path) = next.take() {
            if pages >= page_limit {
                truncated = true;
                break;
            }
            pages += 1;
            if Instant::now() >= deadline {
                return DirectReadState::Failed(String::from(TOO_LATE));
            }
            let page = match tokio::time::timeout(per_call, get(path)).await {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return DirectReadState::Failed(status_only(&e)),
                Err(_) => return DirectReadState::Failed(String::from(CALL_TIMEOUT)),
            };
            let Some(events) = page.get("value").and_then(Value::as_array) else {
                return DirectReadState::Failed(String::from("malformed_response"));
            };
            events.iter().for_each(&mut *keep);
            next = extract_safe_arm_next_link(&page, ARM_BASE_URL)
                .and_then(|u| u.strip_prefix(ARM_BASE_URL).map(String::from));
            // A present but rejected link means unread pages, not the end of the data.
            if next.is_none() && page.get("nextLink").and_then(Value::as_str).is_some_and(|l| !l.trim().is_empty()) {
                truncated = true;
            }
        }
    }
    if truncated {
        DirectReadState::Truncated
    } else {
        DirectReadState::Complete
    }
}

/// Which log a read is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogScope {
    Subscription(DirectReadTarget),
    /// The path of a management group, or `""` for the tenant.
    Above(String),
}

impl LogScope {
    /// Name under which read positions are kept.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Subscription(t) => t.subscription_id.trim().to_ascii_lowercase(),
            Self::Above(path) if path.is_empty() => String::from("tenant"),
            Self::Above(path) => path.trim().to_ascii_lowercase(),
        }
    }
}

/// Reads one log from `from_ms` to `to_ms`. An error means that nothing of the part counts as read; a
/// crowded part is read in halves.
pub async fn read_activity_log_part(
    src: &dyn MandatoryTelemetrySource,
    scope: &LogScope,
    (from_ms, to_ms): (i64, i64),
    per_call: Duration,
    deadline: Instant,
) -> Result<Vec<Value>, String> {
    let sub = match scope {
        LogScope::Subscription(t) => t.subscription_id.trim(),
        LogScope::Above(_) => "",
    };
    let mut builder = ActivityRowBuilder::new(sub);
    let get = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { src.arm_get(&path).await }) };
    let mut parts = vec![(from_ms, to_ms)];
    while let Some((from, to)) = parts.pop() {
        let mut keep = |event: &Value| builder.push(event);
        let state = match scope {
            LogScope::Subscription(t) => read_pages(&get, t, (from, Some(to)), MAX_ACTIVITY_LOG_PAGES, per_call, deadline, &mut keep).await,
            LogScope::Above(path) => follow_pages(&get, vec![log_path_above(path, (from, Some(to)))], MAX_ACTIVITY_LOG_PAGES, per_call, deadline, &mut keep).await,
        };
        match state {
            DirectReadState::Truncated if to - from > MIN_CHUNK_MS => {
                let middle = from + (to - from) / 2;
                parts.push((middle, to));
                parts.push((from, middle));
            }
            DirectReadState::Failed(e) => return Err(e),
            _ => {}
        }
    }
    Ok(builder.finish(&[]).rows)
}

/// A part of the past that is read once more.
pub(crate) struct PastPart {
    pub(crate) rows: Vec<Value>,
    pub(crate) installation: Vec<InstallRecord>,
    /// Time of every record, also of those that make no row.
    pub(crate) times: Vec<i64>,
}

/// Reads the past of one subscription in pieces of `piece_ms`, and leaves room for the present.
pub(crate) async fn read_past(
    src: &dyn MandatoryTelemetrySource,
    target: &DirectReadTarget,
    (from_ms, to_ms): (i64, i64),
    piece_ms: i64,
    per_call: Duration,
    within: Duration,
) -> Result<PastPart, String> {
    let deadline = Instant::now() + within;
    let get = |path: String| -> SourceFuture<'_, Value> {
        Box::pin(async move {
            crate::activity_log_pace::wait_for_room(&path).await;
            src.arm_get(&path).await
        })
    };
    let mut builder = ActivityRowBuilder::new(target.subscription_id.trim());
    let mut times = Vec::new();
    let mut from = from_ms;
    while from < to_ms {
        let to = from.saturating_add(piece_ms).min(to_ms);
        let mut keep = |event: &Value| {
            let before = builder.taken.len();
            builder.push(event);
            if builder.taken.len() > before {
                times.push(event_time_ms(event));
            }
        };
        read_events_between(&get, target, (from, to), per_call, deadline, &mut keep).await?;
        from = to;
    }
    let ActivityRows { rows, installation, .. } = builder.finish(&[]);
    Ok(PastPart { rows, installation, times })
}

/// Reads the events of one subscription between two times. An error means that some can be missing.
pub(crate) async fn read_events_between(
    get: &ReadPage<'_>,
    target: &DirectReadTarget,
    (from_ms, to_ms): (i64, i64),
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> Result<(), String> {
    let mut parts = vec![(from_ms, to_ms)];
    while let Some((from, to)) = parts.pop() {
        let read = read_pages(get, target, (from, Some(to)), MAX_ACTIVITY_LOG_PAGES, per_call, deadline, keep).await;
        halve_or_end(read, (from, to), &mut parts)?;
    }
    Ok(())
}

/// Like [`read_events_between`] for one resource and everything below it. `resource` is an ID in lower
/// case. However much happens elsewhere in the same resource group, this read stays short.
pub(crate) async fn read_resource_events(
    get: &ReadPage<'_>,
    resource: &str,
    (from_ms, to_ms): (i64, i64),
    per_call: Duration,
    deadline: Instant,
    keep: &mut (dyn FnMut(&Value) + Send),
) -> Result<(), String> {
    let mut parts = vec![(from_ms, to_ms)];
    while let Some((from, to)) = parts.pop() {
        let first = resource_page_path(resource, (from, Some(to)));
        let read = follow_pages(get, vec![first], MAX_ACTIVITY_LOG_PAGES, per_call, deadline, keep).await;
        halve_or_end(read, (from, to), &mut parts)?;
    }
    Ok(())
}

/// A part with more events than one read returns is read again in halves.
fn halve_or_end(read: DirectReadState, (from, to): (i64, i64), parts: &mut Vec<(i64, i64)>) -> Result<(), String> {
    match read {
        DirectReadState::Truncated if to - from > MIN_CHUNK_MS => {
            let middle = from + (to - from) / 2;
            parts.push((middle, to));
            parts.push((from, middle));
        }
        DirectReadState::Truncated => return Err(String::from("page_limit_reached")),
        DirectReadState::Failed(err) => return Err(err),
        _ => {}
    }
    Ok(())
}

/// ARM error bodies can echo principals and resource names, so only `http <status>` survives.
fn status_only(err: &str) -> String {
    if let Some(rest) = err.strip_prefix("http ") {
        let code: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !code.is_empty() {
            return format!("http_{code}");
        }
    }
    let short: String = err.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_')).take(60).collect();
    short.trim().replace(' ', "_")
}

/// Reads every target with bounded concurrency; one failing subscription never hides the others. The
/// newest part of every subscription comes before the past of any.
pub(crate) async fn read_activity_log_direct(
    src: &dyn MandatoryTelemetrySource,
    targets: &[DirectReadTarget],
    plans: &BTreeMap<String, ReadPlan>,
    unfinished: &mut UnfinishedReads,
    now_ms: i64,
    per_call: Duration,
    deadline: Instant,
) -> DirectActivityRead {
    // Whatever nobody watches any more is forgotten here.
    let mut before = std::mem::take(&mut unfinished.0);
    let targets: Vec<_> = targets.iter().map(|t| (t.clone(), before.remove(&t.subscription_id.trim().to_ascii_lowercase()))).collect();
    let newest: Vec<SubscriptionRead> = stream::iter(targets)
        .map(|(t, before)| {
            let first_read = || SourcePositions::default().plan("", "", now_ms, 0);
            let plan = plans.get(&t.subscription_id.trim().to_ascii_lowercase()).cloned().unwrap_or_else(first_read);
            SubscriptionRead::newest(src, t, plan, before, now_ms, per_call, deadline)
        })
        .buffered(COVERAGE_ARM_CONCURRENCY)
        .collect()
        .await;
    let reads: Vec<SubscriptionRead> = stream::iter(newest)
        .map(|read| read.go_on(src, now_ms, per_call, deadline))
        .buffered(COVERAGE_ARM_CONCURRENCY)
        .collect()
        .await;
    let mut out = DirectActivityRead::default();
    for read in reads {
        let sub = read.target.subscription_id.trim().to_ascii_lowercase();
        if read.is_behind {
            out.behind.insert(sub.clone());
        }
        out.covered.extend(read.covered.iter().map(|(from, to)| (sub.clone(), *from, *to)));
        out.is_present_unfinished |= read.read_ms.is_some();
        out.subscriptions.insert(sub.clone(), read.state.clone());
        let (rows, left) = read.finish();
        out.rows.extend(rows.rows);
        out.repeats.extend(rows.repeats);
        out.installation.extend(rows.installation);
        if let Some(left) = left {
            unfinished.0.insert(sub, left);
        }
    }
    out
}

impl DirectActivityRead {
    /// Rows of long operations are dated by their acceptance. One whose end was judged before its
    /// acceptance was read is not news: it moves to the repeats.
    pub(crate) fn set_aside_judged_ends(&mut self, is_judged: impl Fn(&Value) -> bool) {
        for mut row in std::mem::take(&mut self.rows) {
            let ended = row.as_object_mut().and_then(|r| r.remove(ENDED_AT));
            let is_known = ended.is_some_and(|at| {
                let mut end = row.clone();
                end["TimeGenerated"] = at;
                is_judged(&end)
            });
            if is_known { self.repeats.push(row) } else { self.rows.push(row) }
        }
    }
}

pub(crate) fn text(v: &Value, ptr: &str) -> String {
    match v.pointer(ptr) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(list @ Value::Array(_)) => list.to_string(),
        _ => String::new(),
    }
}

/// Request body as JSON: ARM returns it as a string inside `properties.requestbody`.
fn request_body(event: &Value) -> Value {
    let raw = event
        .pointer("/properties/requestbody")
        .or_else(|| event.pointer("/properties/requestBody"));
    match raw {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
        Some(v @ Value::Object(_)) => v.clone(),
        _ => Value::Null,
    }
}

type RequestColumns = Vec<(&'static str, String)>;

/// Whitelisted values of the request body; empty when the record carries no body.
fn request_columns(event: &Value) -> RequestColumns {
    let body = request_body(event);
    if body.as_object().is_none_or(Map::is_empty) {
        return Vec::new();
    }
    super::collectors::ACTIVITY_REQUEST_COLUMNS
        .iter()
        .map(|(column, pointer)| (*column, text(&body, pointer)))
        .filter(|(_, value)| !value.is_empty())
        .chain(std::iter::once(("HasRequestBody", String::from("true"))))
        .chain(super::resource_settings::digest_column(&text(event, "/operationName/value"), &body))
        .collect()
}

fn is_opening_status(status: &str) -> bool {
    ["start", "started", "accept", "accepted"].iter().any(|s| status.eq_ignore_ascii_case(s))
}

/// Records of one operation on one resource: `(correlation id, operation, resource)`, lowercase.
type OperationKey = (String, String, String);

fn operation_key(event: &Value) -> OperationKey {
    let id = match text(event, "/correlationId") {
        id if id.is_empty() => text(event, "/operationId"),
        id => id,
    };
    let resource = text(event, "/resourceId");
    (
        id.to_ascii_lowercase(),
        text(event, "/operationName/value").to_ascii_lowercase(),
        resource.trim_end_matches('/').to_ascii_lowercase(),
    )
}

fn event_time_ms(event: &Value) -> i64 {
    parse_iso8601_utc_ms(&text(event, "/eventTimestamp")).unwrap_or(0)
}

/// Azure accepts some requests and never writes how they ended. After this long without an end the
/// accepted request itself is judged.
const NO_END_MS: i64 = 15 * 60 * 1_000;
/// Operations that take this long are dated by their acceptance, because they may have been judged
/// before their end arrived.
const LONG_OPERATION_MS: i64 = 5 * 60 * 1_000;
/// When an operation ended that is dated by its acceptance.
const ENDED_AT: &str = "EndedAt";
/// Status of an accepted request without an end record.
const STATUS_NO_END: &str = "SuccessNotConfirmed";

#[derive(Clone)]
struct OpenedRequest {
    operation_id: String,
    at_ms: i64,
    columns: RequestColumns,
}

#[derive(Clone)]
struct AcceptedRequest {
    at_ms: i64,
    created: bool,
    row: Map<String, Value>,
}

/// Rows of one subscription: what happened, and repeated reports of the same thing.
#[derive(Debug, Default)]
struct ActivityRows {
    rows: Vec<Value>,
    repeats: Vec<Value>,
    installation: Vec<InstallRecord>,
}

/// Builds rows from the lifecycle records of one subscription, in any order and across pages.
#[derive(Clone)]
struct ActivityRowBuilder {
    subscription_id: String,
    /// Records so far. Parts of a read overlap, and a record that comes twice happened once.
    taken: BTreeSet<String>,
    started: BTreeMap<OperationKey, usize>,
    opened: BTreeMap<OperationKey, Vec<OpenedRequest>>,
    accepted: BTreeMap<OperationKey, Vec<AcceptedRequest>>,
    closed: Vec<ClosedOperation>,
    installation: BTreeMap<String, InstallRecord>,
}

#[derive(Clone)]
struct ClosedOperation {
    key: OperationKey,
    status: String,
    operation_id: String,
    at_ms: i64,
    row: Map<String, Value>,
}

impl ActivityRowBuilder {
    fn new(subscription_id: &str) -> Self {
        Self {
            subscription_id: subscription_id.to_string(),
            taken: BTreeSet::new(),
            started: BTreeMap::new(),
            opened: BTreeMap::new(),
            accepted: BTreeMap::new(),
            closed: Vec::new(),
            installation: BTreeMap::new(),
        }
    }

    fn push(&mut self, event: &Value) {
        let record = text(event, "/eventDataId").to_ascii_lowercase();
        if !record.is_empty() && !self.taken.insert(record) {
            return;
        }
        if let Some(record) = InstallRecord::read(event) {
            // Two parts of a read share the events at their border.
            self.installation.insert(text(event, "/eventDataId"), *record);
        }
        let operation_id = text(event, "/operationId").to_ascii_lowercase();
        let at_ms = event_time_ms(event);
        let status = text(event, "/status/value").to_ascii_lowercase();
        let key = operation_key(event);
        let Some(row) = event_row(event, &self.subscription_id) else {
            return;
        };
        if !is_opening_status(&status) {
            self.closed.push(ClosedOperation { key, status, operation_id, at_ms, row });
            return;
        }
        if key.0.is_empty() {
            return;
        }
        if status.starts_with("start") {
            *self.started.entry(key.clone()).or_default() += 1;
        } else {
            let created = text(event, "/subStatus/value").eq_ignore_ascii_case("created");
            self.accepted.entry(key.clone()).or_default().push(AcceptedRequest { at_ms, created, row });
        }
        let columns = request_columns(event);
        if !columns.is_empty() {
            self.opened.entry(key).or_default().push(OpenedRequest { operation_id, at_ms, columns });
        }
    }

    /// Leaves out the writes after `read_ms` whose start is not read yet. Only the start says what was
    /// written, and an act that was judged once is never judged again.
    fn leave_out_unexplained(&mut self, read_ms: i64) {
        let started = &self.started;
        self.closed.retain(|end| {
            end.at_ms <= read_ms || end.key.0.is_empty() || !end.key.1.ends_with("/write") || end.row.contains_key("HasRequestBody") || started.contains_key(&end.key)
        });
    }

    /// `whole` are the times that were read without a hole; only there a missing end is known to be missing.
    fn finish(self, whole: &[(i64, i64)]) -> ActivityRows {
        let Self { started, opened, mut accepted, mut closed, installation, .. } = self;
        closed.sort_by_key(|end| end.at_ms);
        let mut ends: BTreeMap<(OperationKey, String), usize> = BTreeMap::new();
        let mut out = ActivityRows { installation: installation.into_values().collect(), ..ActivityRows::default() };
        for mut end in closed {
            add_request(&opened, &end.key, &end.operation_id, end.at_ms, &mut end.row);
            // One request can report its end twice, minutes apart. Every request has one start.
            let seen = ends.entry((end.key.clone(), end.status.clone())).or_default();
            *seen += 1;
            if !end.key.0.is_empty() && *seen > started.get(&end.key).copied().unwrap_or(0).max(1) {
                out.repeats.push(Value::Object(end.row));
                continue;
            }
            let request = accepted
                .get(&end.key)
                .and_then(|all| all.iter().filter(|a| a.at_ms <= end.at_ms).max_by_key(|a| a.at_ms));
            if let Some(request) = request {
                // Only the acceptance says whether the resource is new.
                if request.created {
                    end.row.insert(String::from("StatusCode"), Value::String(String::from("Created")));
                }
                if end.at_ms - request.at_ms >= LONG_OPERATION_MS {
                    out.repeats.push(Value::Object(end.row.clone()));
                    if let Some(at) = request.row.get("TimeGenerated") {
                        if let Some(ended) = end.row.get("TimeGenerated").cloned() {
                            end.row.insert(String::from(ENDED_AT), ended);
                        }
                        end.row.insert(String::from("TimeGenerated"), at.clone());
                    }
                }
            }
            out.rows.push(Value::Object(end.row));
        }
        let ended: BTreeSet<&OperationKey> = ends.keys().map(|(key, _)| key).collect();
        accepted.retain(|key, _| !ended.contains(key));
        for (key, requests) in accepted {
            let Some(mut request) = requests.into_iter().max_by_key(|a| a.at_ms) else {
                continue;
            };
            if whole.iter().any(|(from, to)| *from <= request.at_ms && to - request.at_ms >= NO_END_MS) {
                add_request(&opened, &key, "", request.at_ms, &mut request.row);
                request.row.insert(String::from("ActivityStatusValue"), Value::String(String::from(STATUS_NO_END)));
                out.rows.push(Value::Object(request.row));
            }
        }
        out
    }
}

/// Adds the request values to a record that has none. A long operation can end under another
/// operation id, so the correlation id decides then: the newest request that began before the end.
fn add_request(
    opened: &BTreeMap<OperationKey, Vec<OpenedRequest>>,
    key: &OperationKey,
    operation_id: &str,
    at_ms: i64,
    row: &mut Map<String, Value>,
) {
    if row.contains_key("HasRequestBody") {
        return;
    }
    let request = opened.get(key).and_then(|requests| {
        requests
            .iter()
            .find(|r| !r.operation_id.is_empty() && r.operation_id == operation_id)
            .or_else(|| requests.iter().filter(|r| r.at_ms <= at_ms).max_by_key(|r| r.at_ms))
    });
    for (column, value) in request.into_iter().flat_map(|r| &r.columns) {
        row.insert((*column).to_string(), Value::String(value.clone()));
    }
}

/// Projects one ARM event to the shared row shape. `None` for non-terminal lifecycle records.
#[must_use]
pub fn activity_event_to_row(event: &Value, subscription_id: &str) -> Option<Value> {
    if is_opening_status(&text(event, "/status/value")) {
        return None;
    }
    event_row(event, subscription_id).map(Value::Object)
}

fn event_row(event: &Value, subscription_id: &str) -> Option<Map<String, Value>> {
    let operation = text(event, "/operationName/value");
    if operation.is_empty() {
        return None;
    }
    let mut row = Map::new();
    let mut put = |k: &str, v: String| {
        if !v.is_empty() {
            row.insert(k.to_string(), Value::String(v));
        }
    };
    put("TimeGenerated", text(event, "/eventTimestamp"));
    put("EventDataId", text(event, "/eventDataId"));
    put("SubscriptionId", subscription_id.trim().to_ascii_lowercase());
    put("Caller", text(event, "/caller"));
    put("CallerIpAddress", text(event, "/httpRequest/clientIpAddress"));
    put("CorrelationId", text(event, "/correlationId"));
    put("OperationNameValue", operation);
    put("ResourceId", text(event, "/resourceId"));
    put("ActivityStatusValue", text(event, "/status/value"));
    put(
        "CallerOid",
        event
            .get("claims")
            .and_then(|c| c.get(OID_CLAIM))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    );
    let status_code = text(event, "/properties/statusCode");
    put("StatusCode", if status_code.is_empty() { text(event, "/subStatus/value") } else { status_code });
    for (column, value) in request_columns(event) {
        put(column, value);
    }
    if keeps_installer(&text(event, "/operationName/value")) {
        for (column, value) in super::extension_installs::installer_columns(&event["claims"]) {
            put(column, value);
        }
    }
    Some(row)
}

#[cfg(test)]
#[path = "activity_log_direct_tests.rs"]
mod tests;
