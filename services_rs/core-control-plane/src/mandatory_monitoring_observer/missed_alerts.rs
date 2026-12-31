// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One look back, after an update, for alerts that an earlier version lost.
//!
//! Until this version a crowded read of the Activity Log could count acts as judged that nobody had
//! judged. The read positions are past those acts, so no later read finds them. This work reads up to
//! seven days once more, judges only the times that were crowded enough for the fault, and sends one
//! alert for each subscription about what was never told.
//!
//! It stands beside the running monitoring: it changes no position, no learned value, and no setting.
//! It waits until the monitoring itself has caught up, and leaves room for it at the Activity Log.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring, MandatoryArmEvent, MandatoryControlFinding, MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryPriority,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json;

use super::activity_log_direct::{read_past, DirectReadTarget, SOURCE_ACTIVITY_LOG_DIRECT};
use super::attack_chain::{alert_kind_of, alert_resource_of};
use super::collectors::{format_iso_utc, map_activity_rows_to_arm_events};
use super::joined_alerts::{control, evidence, target};
use super::own_installation::own_acts;
use super::persistence::MISSED_ALERTS_BLOB_KEY;
use super::source_windows::MAX_CATCH_UP_MS;
use super::{current_unix_ms, finding_dispatch_digest, MandatoryMonitoringObserverState, MandatoryTelemetrySource, ROLLING_ARM_EVENT_TTL_MS};
use crate::operational_alert_dispatcher::{dispatch_security_alert, AlertSeverity, OperationalAlertEvent};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

pub(crate) const MISSED_ALERT_KIND: &str = "fdai_missed_alerts";
const MINUTE_MS: i64 = 60 * 1_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
/// The longest time that one read of the earlier versions covered.
const PART_MS: i64 = 6 * HOUR_MS;
/// The fault needed more than 25 pages in one read. Azure puts 140 or more records on a page.
const CROWDED: usize = 2_500;
/// Azure and this machine can differ a little.
const CLOCK_MS: i64 = 15 * MINUTE_MS;
const MAX_FOUND: usize = 500;
/// So many acts are named in the alert. The gravest and newest come first.
const NAMED: usize = 20;
/// After so many failed reads in a row the subscription is left out.
const MAX_FAILURES: u32 = 24;
const PAUSE: Duration = Duration::from_secs(300);
const PER_CALL: Duration = Duration::from_secs(90);
const PER_PART: Duration = Duration::from_secs(30 * 60);

/// What is still to be read again of one subscription, and what was found so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Open {
    /// Nothing before this is judged: monitoring began here, or it is too long ago.
    from_ms: i64,
    next_ms: i64,
    /// When this version began. The earlier one also judged acts after the position that it saved.
    until_ms: i64,
    failures: u32,
    found: Vec<MandatoryControlFinding>,
}

/// Saved when an installation starts this version for the first time, so it happens only once.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(super) struct Recheck {
    /// The first versions with this work stopped at the saved position and missed what came after it.
    /// Where one of them ran, everything is looked at once more.
    is_up_to_start: bool,
    open: BTreeMap<String, Open>,
}

/// What one turn did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Done,
    Went,
    /// Nothing can be done now, or a read failed.
    Waits,
}

/// An alert that the Console has.
struct Told {
    kind: String,
    resource: String,
    text: String,
    last_ms: i64,
}

/// Times that lie in a stretch of at most [`PART_MS`] with `least` records or more.
fn crowded(mut times: Vec<i64>, least: usize) -> Vec<(i64, i64)> {
    times.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for run in times.windows(least.max(1)) {
        let (first, last) = (run[0], run[run.len() - 1]);
        if last - first > PART_MS {
            continue;
        }
        match out.last_mut() {
            Some(before) if first <= before.1 => before.1 = last,
            _ => out.push((first, last)),
        }
    }
    out
}

/// Findings that carry the identity of one act in the Activity Log. Only these can be compared.
fn is_about_an_act(f: &MandatoryControlFinding) -> bool {
    f.status == MandatoryEvaluationStatus::Violated && (control(f).starts_with("al-") || matches!(control(f), "ex-03" | "ex-12"))
}

/// Caller, begin, and end of the deletions that one finding counts. Its resource is only the one that
/// was deleted last, so the same deletions can carry another resource in another read.
fn deletions(f: &MandatoryControlFinding) -> Option<(String, i64, i64)> {
    let value = |key| evidence(f, key);
    let from = value("run_start_ms").or_else(|| value("window_start_ms")).and_then(|at| at.parse().ok());
    (control(f) == "ex-12").then(|| {
        let caller = value("caller").unwrap_or(&f.actor).trim().to_lowercase();
        (caller, from.unwrap_or(f.event_time_ms), f.event_time_ms)
    })
}

fn is_same_act(a: &MandatoryControlFinding, b: &MandatoryControlFinding) -> bool {
    if let (Some((who, from, to)), Some((other, since, until))) = (deletions(a), deletions(b)) {
        return who == other && from <= until && since <= to;
    }
    a.control_id == b.control_id
        && target(a) == target(b)
        && a.actor.trim().eq_ignore_ascii_case(b.actor.trim())
        && a.event_time_ms.abs_diff(b.event_time_ms) <= HOUR_MS.unsigned_abs()
}

impl Told {
    /// A value in the lowercase text.
    fn value(&self, key: &str) -> Option<&str> {
        let rest = self.text.split(&format!("; {key}=")).nth(1)?;
        rest.split([';', ']']).next().map(str::trim)
    }

    fn names(&self, key: &str, name: &str) -> bool {
        !name.is_empty() && self.value(key).is_some_and(|list| list.split(',').any(|other| other.trim() == name))
    }

    /// Rather too often than too seldom: an act that was told must not be told again.
    fn covers(&self, f: &MandatoryControlFinding) -> bool {
        let is_kind = self.kind.eq_ignore_ascii_case(&alert_kind_of(f));
        if let Some((caller, from, to)) = deletions(f).filter(|_| is_kind) {
            // Deletions that go on are told while they go on, so the time of the alert says little.
            if let Some(began) = self.value("window_start_ms").and_then(|at| at.parse::<i64>().ok()) {
                return (from..=to).contains(&began) && self.value("caller").is_none_or(|who| who == caller);
            }
        }
        if self.last_ms < f.event_time_ms - CLOCK_MS {
            return false;
        }
        let by = control(f);
        // The comparison of two states says the same about these.
        let is_told = is_kind
            || (self.kind == "fdai.mon.pq-02" && matches!(by, "al-08" | "al-09" | "al-10" | "al-18"))
            || self.names("also_controls", by);
        let place = target(f);
        let name = place.rsplit('/').next().unwrap_or_default();
        let actor = f.actor.trim().to_lowercase();
        // Refused attempts of one account share an alert that lists where else they were made.
        let is_listed = || self.names("also_attempted_on", name) && self.text.contains(&format!("[actor={actor};"));
        is_told && (self.resource == alert_resource_of(f).trim().trim_end_matches('/').to_lowercase() || self.resource == place || is_listed())
    }
}

async fn load_told(client: &mut PgWireClient, subscription: &str) -> Result<Vec<Told>, String> {
    let sub = pg_quote_literal(subscription);
    let sql = format!(
        "SELECT value->>'category', lower(COALESCE(value->>'resource', '')), lower(COALESCE(value->>'observation', '')), value->>'detected_at' \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'source_table' = 'mandatory_monitoring_observer' \
           AND (lower(COALESCE(value->>'subscription', '')) IN ('', {sub}) OR strpos(lower(COALESCE(value->>'resource', '')), {sub}) > 0)"
    );
    let rows = client.simple_query(&sql).await?.rows;
    Ok(rows
        .into_iter()
        .map(|row| {
            let mut cells = row.into_iter().map(Option::unwrap_or_default);
            let mut next = || cells.next().unwrap_or_default();
            let (kind, resource, text, at) = (next(), next(), next(), next());
            // An unreadable time must not lead to a second alert.
            let last_ms = parse_iso8601_utc_ms(&at).unwrap_or(i64::MAX);
            Told { kind, resource: resource.trim().trim_end_matches('/').to_string(), text, last_ms }
        })
        .collect())
}

/// A value inside the list of an alert.
fn plain(value: &str) -> String {
    value.trim().chars().filter(|c| !c.is_control() && !matches!(c, ',' | '|' | ';' | '[' | ']')).collect()
}

fn alert_about(subscription: &str, missed: &mut [MandatoryControlFinding]) -> OperationalAlertEvent {
    missed.sort_by_key(|f| (f.priority as u8, std::cmp::Reverse(f.event_time_ms)));
    let mut checks: BTreeMap<&str, usize> = BTreeMap::new();
    for f in missed.iter() {
        *checks.entry(control(f)).or_default() += 1;
    }
    let mut checks: Vec<(&str, usize)> = checks.into_iter().collect();
    checks.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let checks: Vec<String> = checks.into_iter().map(|(by, count)| format!("{by}:{count}")).collect();
    let items: Vec<String> =
        missed.iter().take(NAMED).map(|f| format!("{}|{}|{}|{}", control(f), f.event_time_ms, plain(&f.actor), plain(&target(f)))).collect();
    let times = || missed.iter().map(|f| f.event_time_ms);
    let (first, last) = (times().min().unwrap_or_default(), times().max().unwrap_or_default());
    let count = missed.len();
    let mut digests: Vec<String> = missed.iter().map(finding_dispatch_digest).collect();
    digests.sort();
    // What happened days ago may be settled by now, so it is not critical.
    let is_grave = missed.iter().any(|f| f.priority == MandatoryPriority::High);
    OperationalAlertEvent {
        source: String::from("mandatory_monitoring_observer"),
        alert_kind: String::from(MISSED_ALERT_KIND),
        severity: if is_grave { AlertSeverity::High } else { AlertSeverity::Medium },
        subscription_id: subscription.to_string(),
        resource_id: format!("/subscriptions/{subscription}"),
        title: format!("{count} acts of the last days that an earlier version of FDAI did not report"),
        summary: format!(
            "The Activity Log was read once more after the update [missed={count}; from_ms={first}; to_ms={last}; checks={}; items={}]",
            checks.join(","),
            items.join(",")
        ),
        recommended_guard: None,
        evidence_digest: format!("sha256:{}", fdai_contracts::digest::sha256_hex_raw(digests.join("\n").as_bytes())),
        observed_at: format_iso_utc(current_unix_ms()),
    }
}

impl MandatoryMonitoringObserverState {
    /// Notes, before anything is read, what an earlier version may have judged. An installation that never
    /// read the log has nothing to look for.
    pub(super) async fn prepare_recheck(&self, now_ms: i64) -> Result<(), String> {
        let saved = self.persistence.load_state_blobs(MISSED_ALERTS_BLOB_KEY, false, now_ms).await?;
        if let Some((_, blob)) = saved.into_iter().next() {
            let recheck: Recheck = serde_json::from_value(blob).unwrap_or_default();
            if recheck.is_up_to_start {
                *self.recheck.lock().await = recheck;
                return Ok(());
            }
        }
        let began_ms = match self.persistence.checkout_client().await {
            Some(mut client) => crate::azure_log_observer::install_roles::database_since(&mut client).await,
            None => return Err(String::from("pg_connect_failed")),
        };
        let from_ms = now_ms.saturating_sub(MAX_CATCH_UP_MS).max(began_ms.unwrap_or(0)).max(self.learned.read().await.learning_started_ms);
        let read = self.source_positions.read().await.read_through_all(SOURCE_ACTIVITY_LOG_DIRECT);
        let open = read
            .into_iter()
            .filter(|(_, position_ms)| *position_ms > from_ms)
            .map(|(sub, _)| (sub, Open { from_ms, next_ms: from_ms, until_ms: now_ms, ..Open::default() }))
            .collect();
        let recheck = Recheck { is_up_to_start: true, open };
        if !self.save_recheck(&recheck).await {
            return Err(String::from("missed_alerts_not_saved"));
        }
        *self.recheck.lock().await = recheck;
        Ok(())
    }

    async fn save_recheck(&self, recheck: &Recheck) -> bool {
        match serde_json::to_value(recheck) {
            Ok(blob) => self.save_blob(MISSED_ALERTS_BLOB_KEY, &blob, current_unix_ms()).await,
            Err(_) => false,
        }
    }

    /// Runs until everything was looked at once, also across restarts.
    pub(super) async fn look_for_missed_alerts(self) {
        let Some(src) = self.telemetry_source.clone().filter(|_| self.persistence.is_pg_configured() && self.collection.activity_log_direct) else {
            return;
        };
        loop {
            match self.recheck_once(src.as_ref(), CROWDED).await {
                Turn::Done => return,
                Turn::Went => {}
                Turn::Waits => tokio::time::sleep(PAUSE).await,
            }
        }
    }

    /// Reads and judges one part of one subscription, or sends the alert about it.
    pub(super) async fn recheck_once(&self, src: &dyn MandatoryTelemetrySource, least: usize) -> Turn {
        let mut recheck = self.recheck.lock().await;
        if recheck.open.is_empty() {
            return Turn::Done;
        }
        // The present and an unfinished stop come first. They also tell some of the same acts.
        if !self.activity_borders.read().await.is_empty() {
            return Turn::Waits;
        }
        let scopes = self.monitored_scopes(current_unix_ms()).await;
        let mut work = None;
        {
            let positions = self.source_positions.read().await;
            for (sub, open) in &recheck.open {
                let scope = scopes.iter().find(|t| t.subscription_id.trim().eq_ignore_ascii_case(sub));
                let is_ready = positions.read_through(SOURCE_ACTIVITY_LOG_DIRECT, sub).is_some_and(|at| at > open.until_ms);
                if scope.is_none() || is_ready {
                    // One that fails lets the others go first.
                    let turn = (open.failures, sub.clone(), scope.cloned());
                    if work.as_ref().is_none_or(|(failures, _, _)| turn.0 < *failures) {
                        work = Some(turn);
                    }
                }
            }
        }
        let Some((_, sub, scope)) = work else { return Turn::Waits };
        let mut next = recheck.clone();
        let turn = match (scope, next.open.get_mut(&sub)) {
            (Some(scope), Some(open)) if open.next_ms < open.until_ms => match self.judge_part(src, &scope, open, least).await {
                Ok(()) => {
                    open.failures = 0;
                    Turn::Went
                }
                Err(err) => {
                    open.failures += 1;
                    if open.failures >= MAX_FAILURES {
                        eprintln!("[mandatory-monitoring-observer] a subscription was not searched for lost alerts to the end: {err}");
                        open.next_ms = open.until_ms;
                        open.failures = 0;
                    }
                    Turn::Waits
                }
            },
            (Some(_), Some(open)) => {
                if let Err(err) = self.tell_missed(&sub, std::mem::take(&mut open.found)).await {
                    eprintln!("[mandatory-monitoring-observer] the alert about lost alerts was not stored: {err}");
                    return Turn::Waits;
                }
                next.open.remove(&sub);
                Turn::Went
            }
            // Nobody watches this subscription any more, or the saved scope could not be read just now.
            (_, open) => {
                let failures = open.map_or(MAX_FAILURES, |open| {
                    open.failures += 1;
                    open.failures
                });
                if failures >= MAX_FAILURES {
                    next.open.remove(&sub);
                }
                Turn::Waits
            }
        };
        if !self.save_recheck(&next).await {
            return Turn::Waits;
        }
        *recheck = next;
        turn
    }

    async fn judge_part(&self, src: &dyn MandatoryTelemetrySource, scope: &DirectReadTarget, open: &mut Open, least: usize) -> Result<(), String> {
        let to = open.next_ms.saturating_add(PART_MS).min(open.until_ms);
        // A crowded stretch can begin a part earlier, and an act can belong to one shortly before it.
        let begins = open.next_ms - PART_MS;
        let part = read_past(src, scope, (begins - ROLLING_ARM_EVENT_TTL_MS, to), PART_MS, PER_CALL, PER_PART).await?;
        let stretches = crowded(part.times, least);
        if !stretches.is_empty() {
            let now_ms = current_unix_ms();
            let mut events = map_activity_rows_to_arm_events(&part.rows, now_ms);
            // On a copy, so the running monitoring learns nothing from the past. Without the settings that
            // were known, every repeated write would look like a new opening.
            let mut known = self.known_settings.read().await.clone();
            let _ = known.mark_repeats(&mut events, &*self.previous_arg_by_sub.read().await, true);
            let is_judged = |ev: &MandatoryArmEvent| {
                let at = ev.timestamp_ms;
                at >= open.from_ms.max(begins) && stretches.iter().any(|(from, to)| (*from..=*to).contains(&at))
            };
            let current: BTreeSet<(i64, String, String)> = events
                .iter()
                .filter(|ev| is_judged(ev))
                .map(|ev| (ev.timestamp_ms, ev.caller.trim().to_ascii_lowercase(), ev.resource_id.trim().trim_end_matches('/').to_ascii_lowercase()))
                .collect();
            if !current.is_empty() {
                let mut policy = self.learned.read().await.merge_into_policy(&self.policy(), now_ms);
                // Joined findings would not have the identity under which they were told.
                policy.dedup_window_ms = 0;
                let input = MandatoryMonitoringInput {
                    now_ms,
                    arm_events: events,
                    activity_log_direct_read: true,
                    activity_log_observed: true,
                    current_arm_event_keys: Some(current),
                    ..MandatoryMonitoringInput::default()
                };
                let mut findings = evaluate_mandatory_monitoring(&input, &policy).findings;
                findings.retain(is_about_an_act);
                let own = own_acts(self.persistence.pg_config(), &part.installation, &findings, now_ms).await;
                let log = self.dispatch_log.lock().await;
                let told: Vec<MandatoryControlFinding> = findings.iter().filter(|f| log.knows(&finding_dispatch_digest(f))).cloned().collect();
                drop(log);
                for (at, f) in findings.into_iter().enumerate() {
                    if own.contains(&at) || told.iter().any(|known| is_same_act(known, &f)) {
                        continue;
                    }
                    if let Some(known) = open.found.iter_mut().find(|known| is_same_act(known, &f)) {
                        if known.event_time_ms < f.event_time_ms {
                            *known = f;
                        }
                    } else if open.found.len() < MAX_FOUND {
                        open.found.push(f);
                    }
                }
            }
        }
        open.next_ms = to;
        Ok(())
    }

    /// Sends one alert about everything that nobody was told of.
    async fn tell_missed(&self, sub: &str, mut missed: Vec<MandatoryControlFinding>) -> Result<(), String> {
        if missed.is_empty() {
            return Ok(());
        }
        let mut client = self.persistence.checkout_client().await.ok_or("no_database")?;
        let told = load_told(&mut client, sub).await?;
        // Nobody else tells anything until this is settled.
        let mut log = self.dispatch_log.lock().await;
        missed.retain(|f| !log.knows(&finding_dispatch_digest(f)) && !told.iter().any(|alert| alert.covers(f)));
        if missed.is_empty() {
            return Ok(());
        }
        dispatch_security_alert(Some(&mut client), alert_about(sub, &mut missed), "").await?;
        for f in &missed {
            log.first_time(&finding_dispatch_digest(f));
        }
        self.save_dispatch_log(&mut log).await;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn recheck_blob(&self) -> serde_json::Value {
        serde_json::to_value(&*self.recheck.lock().await).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "missed_alerts_tests.rs"]
mod tests;
