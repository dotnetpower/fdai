// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What was already alerted, and what still has to be.
//!
//! A finding enters `pending` before the evidence behind it is marked as read, and leaves it only when
//! the alert is stored. A restart or a database outage in between therefore repeats the attempt
//! instead of losing the alert.
//!
//! Sources are read with an overlap, so the same act is judged more than once. An Activity Log event
//! is recognised by its exact identity. Findings from counted or repeated telemetry (sign-ins, vault
//! reads, traffic) change their numbers with every read, so they are compared by what they say.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    is_posture_finding, MandatoryControlFinding,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};

use super::finding_dispatch_digest;
use super::joined_alerts::{self, Added, ToldAct};

const HOUR_MS: i64 = 60 * 60 * 1_000;
const DAY_MS: i64 = 24 * HOUR_MS;
const MAX_DIGESTS: usize = 10_000;
const MAX_EPISODES: usize = 20_000;
/// Longer than the longest catch-up, so a repeated read never looks new.
const REMEMBER_EPISODES_MS: i64 = 9 * DAY_MS;
/// Counters of repeated telemetry. When one grows this much, the same is told again.
const COUNTERS: [&str; 7] = ["secret_reads", "tokens", "requests", "http_401", "http_429", "count", "bytes_sent"];
const MUCH_GROWN: f64 = 4.0;
/// Growth of small numbers says little.
const MANY: f64 = 20.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub struct DispatchLog {
    pub pending: Vec<MandatoryControlFinding>,
    /// Alerts that were sent and that another control completed since: the first finding, and the whole.
    pub completed: Vec<(MandatoryControlFinding, MandatoryControlFinding)>,
    /// Like `completed`, with something that a person who already checked the alert could not know.
    pub continued: Vec<(MandatoryControlFinding, MandatoryControlFinding)>,
    /// Like `continued`, and so much worse that a message goes out even while the alert is open.
    pub again: Vec<(MandatoryControlFinding, MandatoryControlFinding)>,
    /// Findings that wait some minutes, because they can still turn out to belong to an update of FDAI.
    pub held: Vec<MandatoryControlFinding>,
    /// What was alerted in the last hours, so that one act is one alert.
    acts: Vec<ToldAct>,
    digests: VecDeque<String>,
    /// `finding statement -> event times it was alerted for`.
    episodes: BTreeMap<String, Vec<i64>>,
    /// When the same was last found again. What goes on is not said again every hour.
    seen: BTreeMap<String, i64>,
    /// The same for a part of the past that is read after the present.
    seen_late: BTreeMap<String, i64>,
    /// `counter of a finding -> value when it was alerted`.
    counts: BTreeMap<String, f64>,
    /// Resource groups that are marked as production, by their ID in the inventory.
    #[serde(skip)]
    pub production: BTreeSet<String>,
    /// Findings of this cycle that were told before and still are there.
    #[serde(skip)]
    pub lasting: Vec<MandatoryControlFinding>,
    #[serde(skip)]
    known: BTreeSet<String>,
    /// When the findings that come next are told.
    #[serde(skip)]
    pub told_at_ms: i64,
    /// When the state of the resources was compared the last time. What a comparison finds now
    /// happened since then.
    #[serde(skip)]
    pub compared_since_ms: i64,
    /// Changes that are not saved yet.
    #[serde(skip)]
    pub unsaved: bool,
}

fn short_hash(input: &str) -> String {
    digest(&SHA256, input.as_bytes()).as_ref().iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// Findings that carry the identity of one event, or of one day for a posture.
fn has_exact_identity(f: &MandatoryControlFinding) -> bool {
    f.control_id.starts_with("fdai.mon.al-")
        || matches!(f.control_id.as_str(), "fdai.mon.ex-03" | "fdai.mon.ex-12" | "fdai.mon.pq-02")
        || is_posture_finding(f)
}

/// How long a repeated statement about the same person, target, and address stays one alert.
fn episode_ms(f: &MandatoryControlFinding) -> i64 {
    let break_glass = f.evidence.iter().any(|e| e == "break_glass=true");
    match f.control_id.as_str() {
        // A missing MFA rule, an unapproved destination, or an address that is not yet known stays
        // true all day; it is one thing to fix, not one alert per sign-in.
        "fdai.mon.ex-02" if !break_glass => DAY_MS,
        "fdai.mon.ex-04" | "fdai.mon.ex-08" => DAY_MS,
        _ => HOUR_MS,
    }
}

/// A state that lasts, which a person can accept once. Every other finding is an act of its own, and a
/// person who checked an earlier one has not seen it.
pub(super) fn is_lasting(f: &MandatoryControlFinding) -> bool {
    is_posture_finding(f) || episode_ms(f) == DAY_MS
}

fn starts_with_number(value: &str) -> bool {
    value
        .split_whitespace()
        .next()
        .is_some_and(|w| w.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%').parse::<f64>().is_ok())
}

/// The evidence without its counters.
pub(super) fn statements(f: &MandatoryControlFinding) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for item in &f.evidence {
        match item.split_once('=') {
            Some((key, _)) if key == "suppressed_duplicates" || key.starts_with("baseline") => {}
            Some((key, value)) if !key.contains(char::is_whitespace) => {
                if starts_with_number(value) {
                    out.insert(key.to_string());
                } else {
                    out.extend(value.split(',').map(|v| format!("{key}={}", v.trim())));
                }
            }
            _ => {
                out.insert(item.chars().filter(|c| !c.is_ascii_digit()).collect());
            }
        }
    }
    if out.is_empty() {
        out.insert(String::new());
    }
    out
}

impl DispatchLog {
    #[must_use]
    pub fn knows(&self, identity: &str) -> bool {
        self.known.contains(&short_hash(identity))
    }

    /// Remembers an exact identity; `false` when it was known.
    pub fn first_time(&mut self, identity: &str) -> bool {
        let key = short_hash(identity);
        if !self.known.insert(key.clone()) {
            return false;
        }
        self.digests.push_back(key);
        while self.digests.len() > MAX_DIGESTS {
            if let Some(old) = self.digests.pop_front() {
                self.known.remove(&old);
            }
        }
        self.unsaved = true;
        true
    }

    /// Whether the same was told before `at` and goes on since then. However long it lasts, it is told once.
    pub(super) fn goes_on(&self, key: &str, at: i64, span: u64) -> bool {
        let Some(told) = self.episodes.get(key) else {
            return false;
        };
        told.iter().any(|t| t.abs_diff(at) < span)
            || ([&self.seen, &self.seen_late].iter().any(|seen| seen.get(key).is_some_and(|last| last.abs_diff(at) < span))
                && told.iter().any(|t| *t <= at))
    }

    /// Whether `at` is after everything that was noted about the same.
    pub(super) fn is_later(&self, key: &str, at: i64) -> bool {
        self.seen.get(key).is_none_or(|last| at > *last)
    }

    /// Notes that the same was found at `at`, and that it was told when `is_told`.
    pub(super) fn note(&mut self, key: String, at: i64, is_told: bool) {
        if is_told {
            self.episodes.entry(key.clone()).or_default().push(at);
        }
        self.unsaved |= is_told;
        if let Some(newest) = self.seen.get(&key).copied().filter(|newest| at < *newest) {
            // The past is read from its oldest part on, so this moves towards the newest.
            if newest - at >= HOUR_MS && self.seen_late.insert(key, at) != Some(at) {
                self.unsaved = true;
            }
            return;
        }
        self.unsaved |= self.seen.insert(key, at) != Some(at);
    }

    fn first_statement(&mut self, f: &MandatoryControlFinding) -> bool {
        let span = episode_ms(f).unsigned_abs();
        let base = [&f.control_id, &f.target_resource, &f.actor, &f.source_ip]
            .map(|s| s.trim().to_ascii_lowercase())
            .join("|");
        let at = f.event_time_ms;
        let mut is_new = false;
        for statement in statements(f) {
            let key = short_hash(&format!("{base}|{statement}"));
            let is_told = !self.goes_on(&key, at, span);
            is_new |= is_told;
            self.note(key, at, is_told);
        }
        if is_lasting(f) {
            return is_new;
        }
        let counters: Vec<(String, f64)> = f
            .evidence
            .iter()
            .filter_map(|e| e.split_once('='))
            .filter(|(key, _)| COUNTERS.contains(key))
            .filter_map(|(key, value)| Some((short_hash(&format!("{base}|{key}#")), value.trim().parse().ok()?)))
            .collect();
        is_new |= counters.iter().any(|(key, now)| self.counts.get(key).is_some_and(|told| *now >= (told * MUCH_GROWN).max(MANY)));
        for (key, now) in counters {
            // The counts of a new finding are told with it; zero is told by no number.
            if is_new || !self.counts.contains_key(&key) {
                self.counts.insert(key.clone(), now.max(1.0));
                self.unsaved = true;
            }
            let last = self.seen.entry(key).or_insert(at);
            *last = at.max(*last);
        }
        is_new
    }

    /// A state that every check finds again is told once, and again when it was gone for a day.
    fn first_posture(&mut self, f: &MandatoryControlFinding) -> bool {
        let at = f.event_time_ms;
        let evidence = f.evidence.join(",");
        let key = short_hash(&format!("posture|{}|{}|{}|{evidence}", f.control_id, f.target_resource, f.actor));
        let is_told = !self.goes_on(&key, at, DAY_MS.unsigned_abs());
        self.note(key, at, is_told);
        // Earlier versions noted it under its day.
        let yesterday = MandatoryControlFinding { event_time_ms: at - DAY_MS, ..f.clone() };
        let was_told = self.knows(&finding_dispatch_digest(&yesterday));
        self.first_time(&finding_dispatch_digest(f)) && is_told && !was_told
    }

    /// Queues a finding unless it was alerted before. `false` means it is a repetition.
    pub fn enqueue(&mut self, f: &MandatoryControlFinding) -> bool {
        let is_new = if is_posture_finding(f) {
            self.first_posture(f)
        } else if has_exact_identity(f) {
            self.first_time(&finding_dispatch_digest(f))
        } else {
            self.first_statement(f)
        };
        if !is_new && is_lasting(f) {
            self.lasting.push(f.clone());
        }
        if is_new && !(joined_alerts::can_join(f) && self.join(f)) {
            let alert = self.acts.last().filter(|act| joined_alerts::can_join(f) && act.first() == f);
            self.pending.push(alert.map_or_else(|| f.clone(), ToldAct::alert));
        }
        is_new
    }

    /// `true` when an alert about the same act takes this finding, so that it needs no message.
    fn join(&mut self, f: &MandatoryControlFinding) -> bool {
        self.unsaved = true;
        for act in self.acts.iter_mut().rev() {
            let before = act.alert();
            let waiting = self.pending.iter().position(|p| *p == before);
            if !act.takes(f, waiting.is_some(), self.compared_since_ms) {
                continue;
            }
            let added = act.add(f, &self.production);
            if added != Added::Nothing {
                let whole = act.alert();
                match waiting {
                    Some(at) => {
                        act.sent_as(&whole);
                        self.pending[at] = whole;
                    }
                    None => {
                        let first = act.first().clone();
                        // The newest text says everything, so an older one that still waits is not needed,
                        // but its weight stays.
                        let mut weight = added;
                        for (list, of) in [
                            (&mut self.completed, Added::Detail),
                            (&mut self.continued, Added::News),
                            (&mut self.again, Added::Again),
                        ] {
                            let before = list.len();
                            list.retain(|(waits, _)| *waits != first);
                            if list.len() < before {
                                weight = weight.max(of);
                            }
                        }
                        match weight {
                            Added::Again => self.again.push((first, whole)),
                            Added::News => self.continued.push((first, whole)),
                            Added::Detail | Added::Nothing => self.completed.push((first, whole)),
                        }
                    }
                }
            }
            return true;
        }
        self.acts.push(ToldAct::new(f, &self.production, self.told_at_ms, self.compared_since_ms));
        joined_alerts::forget_old(&mut self.acts);
        false
    }

    pub fn prune(&mut self, now_ms: i64) {
        let cutoff = now_ms.saturating_sub(REMEMBER_EPISODES_MS);
        self.seen.retain(|_, at| *at >= cutoff);
        self.seen_late.retain(|_, at| *at >= cutoff);
        // What still goes on keeps the time at which it was told, however long ago that is.
        let seen = &self.seen;
        self.episodes.retain(|key, times| {
            let newest = times.iter().max().copied();
            times.retain(|at| *at >= cutoff || (seen.contains_key(key) && Some(*at) == newest));
            !times.is_empty()
        });
        if self.episodes.len() > MAX_EPISODES {
            let last = |key: &String, times: &[i64]| times.iter().chain(seen.get(key)).max().copied().unwrap_or(i64::MIN);
            let mut newest: Vec<i64> = self.episodes.iter().map(|(key, times)| last(key, times)).collect();
            newest.sort_unstable();
            let keep_from = newest[newest.len() - MAX_EPISODES];
            self.episodes.retain(|key, times| last(key, times) >= keep_from);
            self.seen.retain(|_, at| *at >= keep_from);
        }
        let seen = &self.seen;
        self.counts.retain(|key, _| seen.contains_key(key));
    }

    /// Takes over what an earlier process had recorded.
    pub fn hydrate(&mut self, saved: Self) {
        let own = std::mem::take(&mut self.digests);
        self.digests = saved.digests.into_iter().chain(own).collect();
        self.known = self.digests.iter().cloned().collect();
        for (key, times) in saved.episodes {
            self.episodes.entry(key).or_default().extend(times);
        }
        for (key, at) in saved.seen {
            let last = self.seen.entry(key).or_insert(at);
            *last = at.max(*last);
        }
        for (key, at) in saved.seen_late {
            self.seen_late.entry(key).or_insert(at);
        }
        for (key, told) in saved.counts {
            self.counts.entry(key).or_insert(told);
        }
        self.pending.splice(0..0, saved.pending);
        self.held.splice(0..0, saved.held);
        self.completed.splice(0..0, saved.completed);
        self.continued.splice(0..0, saved.continued);
        self.again.splice(0..0, saved.again);
        self.acts.splice(0..0, saved.acts.into_iter().map(|mut act| {
            act.complete();
            act
        }));
    }
}

#[cfg(test)]
mod tests {
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryEvaluationStatus;

    use super::*;

    const T: i64 = 1_780_272_000_000;

    fn finding(control: &str, evidence: &[&str], at: i64) -> MandatoryControlFinding {
        let blank = fdai_http_runtime::serde_json::json!({
            "control_id": control, "priority": "high", "severity": "critical", "channel": "teams_sms",
            "direct_azure_alert_sms": false, "status": "violated", "actor": "a@example.invalid",
            "source_ip": "203.0.113.1", "target_resource": "t", "subscription_id": "", "event_time_ms": at,
            "title_en": "", "title_ko": "", "evidence": evidence, "governance_proposal_hint": null
        });
        let f: MandatoryControlFinding = fdai_http_runtime::serde_json::from_value(blank).expect("finding");
        assert_eq!(f.status, MandatoryEvaluationStatus::Violated);
        f
    }

    #[test]
    fn growing_counters_are_one_alert_and_new_content_is_another() {
        let mut log = DispatchLog::default();
        assert!(log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=60"], T)));
        assert!(!log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=95"], T + 60_000)));
        assert!(log.enqueue(&finding("fdai.mon.ex-09", &["operation=KeyBackup", "secret_reads=95"], T + 60_000)));
        // What goes on is not said every hour, but it is said when it grew much.
        for half_hour in 1..=6 {
            let f = finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=70"], T + half_hour * HOUR_MS / 2);
            assert!(!log.enqueue(&f), "{half_hour}");
        }
        assert!(log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=380"], T + 3 * HOUR_MS + 1)));
        assert!(!log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=400"], T + 3 * HOUR_MS + 2)));
        assert!(log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=70"], T + 5 * HOUR_MS)), "it was over");
        // From 1 to 4 is no news.
        assert!(log.enqueue(&finding("fdai.mon.ex-01", &["http_401=1"], T)));
        assert!(!log.enqueue(&finding("fdai.mon.ex-01", &["http_401=4"], T + 1)));
        assert!(log.enqueue(&finding("fdai.mon.ex-01", &["http_401=20"], T + 2)));
        // Reading the first one again must not wake it up.
        assert!(!log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet", "secret_reads=60"], T)));
        assert_eq!(log.pending.len(), 6);
    }

    #[test]
    fn an_act_that_never_ends_is_told_once() {
        let mut log = DispatchLog::default();
        let at = |half_hour: i64| finding("fdai.mon.ex-09", &["operation=SecretGet"], T + half_hour * HOUR_MS / 2);
        let told: Vec<i64> = (0..=48 * 12)
            .filter(|h| {
                log.prune(T + h * HOUR_MS / 2);
                log.enqueue(&at(*h))
            })
            .collect();
        assert_eq!(told, [0], "also after the time for which old alerts are kept");
        assert!(log.enqueue(&at(48 * 12 + 4)), "it had stopped");
    }

    #[test]
    fn a_missing_mfa_rule_is_one_alert_and_break_glass_is_not_held_back() {
        let mut log = DispatchLog::default();
        let auth = "auth_req=singleFactorAuthentication";
        assert!(log.enqueue(&finding("fdai.mon.ex-02", &[auth], T)));
        assert!(!log.enqueue(&finding("fdai.mon.ex-02", &[auth], T + 5 * HOUR_MS)));
        assert!(!log.enqueue(&finding("fdai.mon.ex-02", &[auth], T + DAY_MS)), "still the same");
        assert_eq!(log.lasting.len(), 2);
        assert!(log.enqueue(&finding("fdai.mon.ex-02", &[auth], T + 2 * DAY_MS)), "gone for a day");
        assert!(log.enqueue(&finding("fdai.mon.ex-02", &["break_glass=true", "succeeded=true"], T)));
        assert!(log.enqueue(&finding("fdai.mon.ex-02", &["break_glass=true", "succeeded=true"], T + 2 * HOUR_MS)));
    }

    #[test]
    fn two_activity_log_events_a_second_apart_are_two_alerts() {
        let mut log = DispatchLog::default();
        assert!(log.enqueue(&finding("fdai.mon.al-04", &[], T)));
        assert!(log.enqueue(&finding("fdai.mon.al-04", &[], T + 1_000)));
        assert!(!log.enqueue(&finding("fdai.mon.al-04", &[], T)));
    }

    #[test]
    fn a_restart_keeps_what_is_known_and_what_is_pending() {
        let mut log = DispatchLog::default();
        log.enqueue(&finding("fdai.mon.al-04", &[], T));
        log.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet"], T));
        let saved = fdai_http_runtime::serde_json::to_value(&log).expect("json");
        let mut next = DispatchLog::default();
        next.hydrate(fdai_http_runtime::serde_json::from_value(saved).expect("log"));
        assert_eq!(next.pending.len(), 2);
        assert!(!next.enqueue(&finding("fdai.mon.al-04", &[], T)));
        assert!(!next.enqueue(&finding("fdai.mon.ex-09", &["operation=SecretGet"], T)));
        next.prune(T + 10 * DAY_MS);
        assert!(next.episodes.is_empty());
    }
}
