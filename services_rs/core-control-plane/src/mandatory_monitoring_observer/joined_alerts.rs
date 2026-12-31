// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One alert for one act, when several mandatory controls find the same act.
//!
//! The Activity Log names an act within minutes, and the comparison of two resource states finds its
//! result again (`pq-02`). One event can also break several controls, such as a key reading that is not
//! allowed and out of the ordinary. Every finding stays in the report and is judged on its own. Only the
//! alert is joined: it lists every control, and a control that finds the act later completes the alert.
//!
//! Acts of two persons, on two resources, or at two times stay apart. So does a mass deletion (`ex-12`)
//! from the deletion of one Key Vault or firewall, because those are two dangers. An act that goes on for
//! a while is one act as well; `act_course` tells when it has to be said again.

use std::collections::BTreeSet;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryControlFinding;
use fdai_http_runtime::serde::{Deserialize, Serialize};

use super::act_course::{is_counted, Course};

const MINUTE_MS: i64 = 60 * 1_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
/// A state is compared every few minutes, and the comparison can wait for an outage to end.
const STATE_SEEN_AFTER_MS: i64 = HOUR_MS;
/// Azure lists a resource before the event of its creation is finished.
const STATE_SEEN_BEFORE_MS: i64 = 15 * MINUTE_MS;
const REPEATED_KEY_READING_MS: i64 = 10 * MINUTE_MS;
/// The Activity Log can be hours late.
const REMEMBER_MS: i64 = 6 * HOUR_MS;
const MAX_ACTS: usize = 400;
const UNKNOWN_CALLER: &str = "unknown-caller";
const ALSO_CHANGED_BY: &str = "also_changed_by";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct ToldAct {
    /// The findings of this act; the first one gave the alert its place in the Console.
    findings: Vec<MandatoryControlFinding>,
    /// How far the act has come, when a rule that counts within minutes found it.
    #[serde(default)]
    course: Option<Course>,
    /// When it was told. The act itself can be days older after a stop.
    #[serde(default)]
    told_at_ms: i64,
    /// For a state: the comparison before the one that found it.
    #[serde(default)]
    compared_since_ms: i64,
}

pub(super) fn control(f: &MandatoryControlFinding) -> &str {
    f.control_id.strip_prefix("fdai.mon.").unwrap_or(&f.control_id)
}

pub(super) fn evidence<'a>(f: &'a MandatoryControlFinding, key: &str) -> Option<&'a str> {
    f.evidence.iter().find_map(|item| item.split_once('=').filter(|(k, _)| *k == key).map(|(_, value)| value))
}

pub(super) fn target(f: &MandatoryControlFinding) -> String {
    f.target_resource.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn rule_name(f: &MandatoryControlFinding) -> Option<String> {
    let id = f.target_resource.trim().trim_end_matches('/');
    let is_rule = id.to_ascii_lowercase().contains("/securityrules/");
    id.rsplit('/').next().filter(|_| is_rule).map(String::from)
}

pub(super) fn is_unknown(actor: &str) -> bool {
    actor.trim().is_empty() || actor.trim().eq_ignore_ascii_case(UNKNOWN_CALLER)
}

pub(super) fn same_actor(a: &MandatoryControlFinding, b: &MandatoryControlFinding) -> bool {
    a.actor.trim().eq_ignore_ascii_case(b.actor.trim())
}

/// Whether the state change that `state` reports is what `event` did. A state that nobody compared since
/// `compared_since_ms` can have changed at any time after that.
fn event_made_state(event: &MandatoryControlFinding, state: &MandatoryControlFinding, compared_since_ms: i64) -> bool {
    let after = state.event_time_ms.saturating_sub(event.event_time_ms);
    let unseen = if compared_since_ms > 0 { state.event_time_ms.saturating_sub(compared_since_ms) } else { 0 };
    let longest = STATE_SEEN_AFTER_MS.max(unseen);
    if !(is_unknown(&state.actor) || same_actor(event, state)) || !(-STATE_SEEN_BEFORE_MS..=longest).contains(&after) {
        return false;
    }
    let (made, seen) = (target(event), target(state));
    let is_same = made == seen;
    let by = control(event);
    if evidence(state, "slot").is_some() {
        by == "al-09" && is_same
    } else if let Some(channel) = evidence(state, "channel") {
        by == "al-18" && made.strip_prefix(&seen).is_some_and(|rest| rest.ends_with(&format!("/{}", channel.to_ascii_lowercase())))
    } else if evidence(state, "subnet").is_some() {
        false
    } else if let Some(source) = evidence(state, "source") {
        // One write of a whole security group can hold several rules.
        let in_group = seen.strip_prefix(&made).is_some_and(|rest| rest.starts_with('/'))
            && evidence(event, "source").is_some_and(|opened| opened.eq_ignore_ascii_case(source));
        by == "al-10" && (is_same || in_group)
    } else if evidence(state, "resource_type").is_some() {
        matches!(by, "al-08" | "al-10") && is_same
    } else {
        by == "al-10" && is_same
    }
}

/// The rules of one security group that a single write opened; each is a state change of its own.
fn is_rule_of_same_write(told: &[MandatoryControlFinding], new: &MandatoryControlFinding) -> bool {
    let group = |f: &MandatoryControlFinding| target(f).split_once("/securityrules/").map(|(group, _)| group.to_string());
    let Some(of) = group(new).filter(|_| control(new) == "pq-02" && evidence(new, "source").is_some()) else {
        return false;
    };
    let is_other_rule = |f: &MandatoryControlFinding| group(f).as_deref() == Some(of.as_str()) && target(f) != target(new);
    let rules = || told.iter().filter(|f| control(f) == "pq-02");
    told.iter().any(|f| control(f) == "al-10" && target(f) == of)
        && rules().all(is_other_rule)
        && rules().any(|f| {
            f.event_time_ms == new.event_time_ms && (is_unknown(&f.actor) || is_unknown(&new.actor) || same_actor(f, new))
        })
}

/// The first alert named who wrote the settings first, but only the result of both writes could be read.
fn corrects(told: &MandatoryControlFinding, new: &MandatoryControlFinding) -> bool {
    told.control_id == new.control_id
        && target(told) == target(new)
        && evidence(new, ALSO_CHANGED_BY).is_some_and(|other| other.trim().eq_ignore_ascii_case(told.actor.trim()))
        && (0..=HOUR_MS).contains(&new.event_time_ms.saturating_sub(told.event_time_ms))
}

/// `is_waiting` means that the alert about `told` is not sent yet, so both came with one read.
fn is_same_act(told: &MandatoryControlFinding, new: &MandatoryControlFinding, is_waiting: bool, compared_since_ms: i64) -> bool {
    if target(new).is_empty() {
        return false;
    }
    let is_event = |f: &MandatoryControlFinding| control(f).starts_with("al-") || control(f) == "ex-03";
    match (control(told), control(new)) {
        ("pq-02", "pq-02") => false,
        ("pq-02", _) => is_event(new) && event_made_state(new, told, compared_since_ms),
        (_, "pq-02") => is_event(told) && event_made_state(told, new, compared_since_ms),
        (a, b) if a != b && is_event(told) && is_event(new) => {
            let apart = told.event_time_ms.abs_diff(new.event_time_ms);
            let is_key_reading = is_waiting && (a == "ex-03" || b == "ex-03");
            same_actor(told, new)
                && target(told) == target(new)
                && (apart == 0 || (is_key_reading && apart <= REPEATED_KEY_READING_MS.unsigned_abs()))
        }
        _ => false,
    }
}

/// The finding that explains an act best comes first and gives the alert its title.
pub(super) fn rank(f: &MandatoryControlFinding) -> (u8, u8, i64) {
    let priority = f.priority as u8;
    let by = match control(f) {
        "ex-03" => 0,
        "pq-02" => 2,
        _ => 1,
    };
    (priority, by, f.event_time_ms)
}

/// The comparison of two states repeats what the Activity Log said. Every other control that finds the
/// same act names another danger.
fn is_same_statement(a: &MandatoryControlFinding, b: &MandatoryControlFinding) -> bool {
    let repeats = |state: &str, event: &str| state == "pq-02" && matches!(event, "al-09" | "al-10" | "al-18");
    repeats(control(a), control(b)) || repeats(control(b), control(a))
}

/// What a finding adds to an alert about the same act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Added {
    /// The alert already says all of it.
    Nothing,
    /// More about what the alert said.
    Detail,
    /// Something that a person who already checked the alert could not know.
    News,
    /// The act became so much worse that it has to be told again.
    Again,
}

/// Only findings of these controls can share an act.
pub(super) fn can_join(f: &MandatoryControlFinding) -> bool {
    let by = control(f);
    by.starts_with("al-") || matches!(by, "pq-02" | "ex-03" | "ex-12")
}

impl ToldAct {
    pub(super) fn new(first: &MandatoryControlFinding, production: &BTreeSet<String>, told_at_ms: i64, compared_since_ms: i64) -> Self {
        Self { findings: vec![first.clone()], course: Course::of(first, production), told_at_ms, compared_since_ms }
    }

    /// The finding under which the Console keeps the alert.
    pub(super) fn first(&self) -> &MandatoryControlFinding {
        &self.findings[0]
    }

    /// The alert that still waits says everything now. The Console keeps it under its actor, which a
    /// finding of the same read can still name.
    pub(super) fn sent_as(&mut self, alert: &MandatoryControlFinding) {
        self.findings[0].actor.clone_from(&alert.actor);
        self.findings[0].source_ip.clone_from(&alert.source_ip);
        if let Some(course) = &mut self.course {
            course.tell();
        }
    }

    /// Acts that an earlier version saved do not know their course.
    pub(super) fn complete(&mut self) {
        if self.course.is_none() && self.findings.first().is_some_and(is_counted) {
            let nothing = BTreeSet::new();
            self.course = Course::of(&self.findings[0], &nothing);
            if let Some(course) = &mut self.course {
                let first = &self.findings[0];
                for f in self.findings[1..].iter().filter(|f| f.control_id == first.control_id) {
                    course.add(f, &nothing);
                }
                course.tell();
            }
            let first = self.findings[0].control_id.clone();
            let mut is_first = true;
            self.findings.retain(|f| std::mem::take(&mut is_first) || f.control_id != first);
        }
    }

    fn goes_on_with(&self, new: &MandatoryControlFinding) -> bool {
        self.course.as_ref().is_some_and(|course| course.goes_on_with(self.first(), new))
    }

    /// Another control found the newest event of an act that goes on, or an earlier one read late. A control that is already named
    /// has to say the same as before.
    fn is_at_known_event(&self, new: &MandatoryControlFinding) -> bool {
        let first = self.first();
        let is_known = self
            .course
            .as_ref()
            .is_some_and(|course| course.has_event_at(new.event_time_ms) && first.event_time_ms != new.event_time_ms);
        is_known
            && first.control_id != new.control_id
            && control(first) != "ex-12"
            && !is_unknown(&new.actor)
            && same_actor(first, new)
            && target(first) == target(new)
            && self.findings.iter().all(|f| f.control_id != new.control_id || evidence(f, "op") == evidence(new, "op"))
    }

    /// `false` for another act, and for a graver finding, which has to be sent.
    pub(super) fn takes(&self, new: &MandatoryControlFinding, is_waiting: bool, compared_since_ms: i64) -> bool {
        // A state remembers its own comparison; one that is found now belongs to the current one.
        let compared_since = if control(new) == "pq-02" { compared_since_ms } else { self.compared_since_ms };
        self.findings.first().is_some_and(|first| first.priority <= new.priority)
            && (self.goes_on_with(new)
                || self.is_at_known_event(new)
                || is_rule_of_same_write(&self.findings, new)
                || self.is_corrected_by(new)
                // The same control finds one act once; a second time is another act.
                || (self.findings.iter().all(|f| f.control_id != new.control_id)
                    && self.findings.iter().any(|told| is_same_act(told, new, is_waiting, compared_since))))
    }

    /// Only the newest writer is corrected, so a third person's write is an act of its own.
    fn is_corrected_by(&self, new: &MandatoryControlFinding) -> bool {
        self.findings.iter().rev().find(|f| f.control_id == new.control_id).is_some_and(|told| corrects(told, new))
    }

    pub(super) fn add(&mut self, new: &MandatoryControlFinding, production: &BTreeSet<String>) -> Added {
        if self.goes_on_with(new) {
            return self.course.as_mut().map_or(Added::Nothing, |course| course.add(new, production));
        }
        if is_rule_of_same_write(&self.findings, new) || self.is_corrected_by(new) {
            self.findings.push(new.clone());
            return Added::News;
        }
        if self.findings.iter().any(|f| f.control_id == new.control_id) {
            return Added::Nothing;
        }
        let is_known = self.findings.iter().any(|told| is_same_statement(told, new));
        self.findings.push(new.clone());
        if is_known { Added::Detail } else { Added::News }
    }

    /// The alert about the whole act.
    pub(super) fn alert(&self) -> MandatoryControlFinding {
        let mut out = self.course.as_ref().map_or_else(|| self.first().clone(), |course| course.alert(self.first()));
        if is_unknown(&out.actor) {
            if let Some(known) = self.findings.iter().find(|f| !is_unknown(&f.actor)) {
                out.actor.clone_from(&known.actor);
                out.source_ip.clone_from(&known.source_ip);
            }
        }
        let others = &self.findings[1..];
        if let Some(last) = others.iter().rev().find(|f| control(f) == control(self.first()) && evidence(f, ALSO_CHANGED_BY).is_some()) {
            out.actor.clone_from(&last.actor);
            out.source_ip.clone_from(&last.source_ip);
            out.evidence.extend(evidence(last, ALSO_CHANGED_BY).map(|other| format!("{ALSO_CHANGED_BY}={other}")));
        }
        if others.is_empty() {
            return out;
        }
        for other in others {
            if !out.title_ko.contains(other.title_ko.as_str()) {
                out.title_ko.push_str(&format!(" 함께 확인된 내용: {}", other.title_ko));
            }
        }
        let rules: Vec<String> = self.findings.iter().filter(|f| control(f) == "pq-02").filter_map(rule_name).collect();
        if rules.len() > 1 {
            out.evidence.push(format!("rules={}", rules.join(",")));
        }
        let mut controls: Vec<&str> = Vec::new();
        for by in others.iter().map(control).filter(|by| *by != control(self.first())) {
            if !controls.contains(&by) {
                controls.push(by);
            }
        }
        if !controls.is_empty() {
            out.evidence.push(format!("also_controls={}", controls.join(",")));
        }
        out
    }

    /// Time of the newest event of the act.
    fn last_ms(&self) -> i64 {
        let first = self.findings.first().map_or(0, |f| f.event_time_ms);
        self.course.as_ref().map_or(first, |course| course.last_ms().max(first))
    }
}

pub(super) fn forget_old(acts: &mut Vec<ToldAct>) {
    let newest = acts.iter().map(ToldAct::last_ms).max().unwrap_or(0);
    let told = acts.iter().map(|act| act.told_at_ms).max().unwrap_or(0);
    acts.retain(|act| {
        act.last_ms() >= newest.saturating_sub(REMEMBER_MS)
            // An act of the past that was told just now goes on with what is read next.
            || (act.told_at_ms > 0 && act.told_at_ms >= told.saturating_sub(REMEMBER_MS))
    });
    // After a stop the newest acts are told first and the past from its oldest part on, so what happened
    // first is needed least, not what was told first.
    let mut times: Vec<i64> = acts.iter().map(ToldAct::last_ms).collect();
    times.sort_unstable();
    let mut extra = acts.len().saturating_sub(MAX_ACTS);
    let limit = times.get(extra).copied().unwrap_or(i64::MAX);
    acts.retain(|act| {
        let is_over = extra > 0 && act.last_ms() <= limit;
        extra -= usize::from(is_over);
        !is_over
    });
}

#[cfg(test)]
mod tests {
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{MandatoryEvaluationStatus, MandatoryPriority};

    use super::super::dispatch_log::DispatchLog;
    use super::*;

    const T: i64 = 1_798_500_000_000;
    const NET: &str = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Network";
    const WHO: &str = "someone@example.invalid";

    fn finding(control: &str, target: &str, actor: &str, minute: i64, evidence: &[&str]) -> MandatoryControlFinding {
        let blank = fdai_http_runtime::serde_json::json!({
            "control_id": format!("fdai.mon.{control}"), "priority": "high", "severity": "critical", "channel": "teams_sms",
            "direct_azure_alert_sms": false, "status": "violated", "actor": actor, "source_ip": "", "target_resource": target,
            "subscription_id": "s", "event_time_ms": T + minute * MINUTE_MS, "title_en": "", "title_ko": format!("found by {control}"),
            "evidence": evidence, "governance_proposal_hint": null
        });
        let f: MandatoryControlFinding = fdai_http_runtime::serde_json::from_value(blank).expect("finding");
        assert_eq!(f.status, MandatoryEvaluationStatus::Violated);
        f
    }

    /// Alerts that go out when each finding comes with a read of its own.
    fn sent(findings: &[MandatoryControlFinding]) -> usize {
        let mut log = DispatchLog::default();
        findings.iter().map(|f| {
            assert!(log.enqueue(f), "every finding is new");
            std::mem::take(&mut log.pending).len()
        }).sum()
    }

    #[test]
    fn a_new_public_address_is_one_alert_in_both_orders() {
        let ip = format!("{NET}/publicIPAddresses/pip");
        let act = finding("al-10", &ip, WHO, 0, &["op=Microsoft.Network/publicIPAddresses/write", "is_new=true"]);
        let state = finding("pq-02", &ip.to_uppercase(), "unknown-caller", 5, &["is_ci=false"]);

        let mut log = DispatchLog::default();
        assert!(log.enqueue(&act) && log.enqueue(&state));
        assert_eq!(log.pending.len(), 1);
        assert!(log.pending[0].evidence.contains(&String::from("also_controls=pq-02")));
        assert!(log.pending[0].title_ko.contains("found by pq-02"));

        // The state was seen first, and nobody knew who did it.
        let mut log = DispatchLog::default();
        log.enqueue(&state);
        assert_eq!(std::mem::take(&mut log.pending).len(), 1);
        log.enqueue(&act);
        assert!(log.pending.is_empty());
        let (first, whole) = &log.completed[0];
        assert_eq!((first.actor.as_str(), whole.actor.as_str()), ("unknown-caller", WHO));
        assert!(!log.enqueue(&act), "the same record again is a repetition");
    }

    #[test]
    fn another_person_resource_time_or_repetition_is_another_alert() {
        let ip = format!("{NET}/publicIPAddresses/pip");
        let state = finding("pq-02", &ip, WHO, 5, &["is_ci=false"]);
        for (other, why) in [
            (finding("al-10", &ip, "other@example.invalid", 0, &[]), "person"),
            (finding("al-10", &format!("{ip}2"), WHO, 0, &[]), "resource"),
            (finding("al-10", &ip, WHO, 30, &[]), "later act"),
            (finding("al-10", &ip, WHO, -90, &[]), "earlier act"),
            (finding("al-14", &ip, WHO, 0, &[]), "danger"),
        ] {
            assert_eq!(sent(&[state.clone(), other]), 2, "another {why}");
        }
        let again = [state.clone(), finding("al-10", &ip, WHO, 0, &[]), finding("al-10", &ip, WHO, 8, &[])];
        assert_eq!(sent(&again), 2, "a second act of the same kind");
    }

    #[test]
    fn a_security_group_written_with_two_open_rules_is_one_alert() {
        let nsg = format!("{NET}/networkSecurityGroups/nsg");
        let rule = |name: &str, who: &str, minute| finding("pq-02", &format!("{nsg}/securityRules/{name}"), who, minute, &["source=*"]);
        let act = finding("al-10", &nsg, WHO, 0, &["source=*"]);
        let mut log = DispatchLog::default();
        for f in [act.clone(), rule("ssh", WHO, 5), rule("rdp", "unknown-caller", 5)] {
            assert!(log.enqueue(&f));
        }
        assert_eq!(log.pending.len(), 1);
        let evidence = &log.pending[0].evidence;
        assert!(evidence.contains(&String::from("rules=ssh,rdp")), "{evidence:?}");
        assert_eq!(evidence.last().map(String::as_str), Some("also_controls=pq-02"));
        assert_eq!(sent(&[act.clone(), rule("ssh", WHO, 5), rule("rdp", "other@example.invalid", 5)]), 2, "another person");
        assert_eq!(sent(&[act.clone(), rule("ssh", WHO, 5), rule("rdp", WHO, 10)]), 2, "opened later");
        assert_eq!(sent(&[rule("ssh", WHO, 5), rule("rdp", WHO, 5)]), 2, "nothing shows that it was one write");
    }

    #[test]
    fn the_last_writer_corrects_the_alert_that_named_the_one_before() {
        let plan = "/subscriptions/s/providers/Microsoft.Security/pricings/KeyVaults";
        let first = finding("al-17", plan, "policy", 0, &["pricing_tier=Free"]);
        let last = finding("al-17", plan, WHO, 3, &["pricing_tier=Free", "also_changed_by=policy"]);
        let mut log = DispatchLog::default();
        log.enqueue(&first);
        assert_eq!(std::mem::take(&mut log.pending).len(), 1);
        log.enqueue(&last);
        assert!(log.pending.is_empty());
        let (shown, whole) = &log.continued[0];
        assert_eq!((shown.actor.as_str(), whole.actor.as_str()), ("policy", WHO));
        assert!(whole.evidence.contains(&String::from("also_changed_by=policy")));
        assert!(!whole.evidence.iter().any(|item| item.starts_with("also_controls=")));
        for (other, why) in [
            (finding("al-17", plan, WHO, 3, &[]), "no sign that both wrote"),
            (finding("al-17", plan, WHO, 360, &["also_changed_by=policy"]), "the next round"),
            (finding("al-17", plan, WHO, 3, &["also_changed_by=somebody"]), "after another person"),
        ] {
            assert_eq!(sent(&[first.clone(), other]), 2, "{why}");
        }
    }

    #[test]
    fn a_graver_finding_is_sent_although_the_act_is_known() {
        let ip = format!("{NET}/publicIPAddresses/pip");
        let mut changed = finding("al-10", &ip, WHO, 0, &["is_new=false"]);
        changed.priority = MandatoryPriority::Medium;
        assert_eq!(sent(&[changed, finding("pq-02", &ip, WHO, 5, &["is_ci=false"])]), 2);
    }

    #[test]
    fn each_kind_of_state_change_joins_only_its_own_control() {
        let nsg = format!("{NET}/networkSecurityGroups/nsg");
        let rule = format!("{nsg}/securityRules/ssh");
        let app = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Web/sites/app";
        let slot = format!("{app}/slots/blue");
        let scm = format!("{app}/basicPublishingCredentialsPolicies/scm");
        let ai = "/subscriptions/s/resourceGroups/g/providers/Microsoft.CognitiveServices/accounts/ai";
        for (control, made, seen, event, state, expected) in [
            ("al-10", &rule, &rule, "source=*", "source=*", 1),
            ("al-10", &nsg, &rule, "source=Internet", "source=internet", 1),
            ("al-10", &nsg, &rule, "source=*", "source=Internet", 2),
            ("al-09", &slot, &slot, "slot=blue", "slot=blue", 1),
            ("al-01", &slot, &slot, "op=x", "slot=blue", 2),
            ("al-18", &scm, &app.to_string(), "allow=Some(true)", "channel=scm", 1),
            ("al-18", &scm, &app.to_string(), "allow=Some(true)", "channel=ftp", 2),
            ("al-10", &ai.to_string(), &ai.to_string(), "op=x", "resource_type=x", 1),
            ("al-08", &ai.to_string(), &ai.to_string(), "sub=s", "resource_type=x", 1),
            ("al-20", &format!("{ai}/deployments/m"), &ai.to_string(), "model=m", "resource_type=x", 2),
        ] {
            let pair = [finding(control, made, WHO, 0, &[event]), finding("pq-02", seen, WHO, 5, &[state])];
            assert_eq!(sent(&pair), expected, "{control} {event} {state}");
        }
    }

    #[test]
    fn one_event_that_breaks_two_controls_is_one_alert_but_two_dangers_are_two() {
        let store = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Storage/storageAccounts/st";
        let reading = finding("al-21", store, WHO, 0, &["op=listKeys"]);
        assert_eq!(sent(&[finding("ex-03", store, WHO, 0, &["count_10m=5"]), reading.clone()]), 1);
        // A further reading that has become unusual is news.
        assert_eq!(sent(&[reading, finding("ex-03", store, WHO, 4, &["count_10m=5"])]), 2);
        let vault = "/subscriptions/s/resourceGroups/g/providers/Microsoft.KeyVault/vaults/kv";
        let many = finding("ex-12", vault, WHO, 0, &["distinct_deletes_10m=26"]);
        assert_eq!(sent(&[finding("al-25", vault, WHO, 0, &["op=delete"]), many]), 2);
    }

    fn deletion(minute: i64, group: &str, count: u64) -> MandatoryControlFinding {
        let target = format!("/subscriptions/s/resourceGroups/{group}/providers/Microsoft.Compute/disks/d{minute}");
        finding("ex-12", &target, WHO, minute, &[&format!("distinct_deletes_10m={count}")])
    }

    /// Messages: new alerts, and alerts that are told again.
    fn told(findings: &[MandatoryControlFinding]) -> (usize, usize) {
        let mut log = DispatchLog::default();
        findings.iter().fold((0, 0), |(new, again), f| {
            log.enqueue(f);
            (new + std::mem::take(&mut log.pending).len(), again + std::mem::take(&mut log.again).len())
        })
    }

    #[test]
    fn an_act_of_the_past_completes_the_alert_about_the_state_it_made() {
        let ip = format!("{NET}/publicIPAddresses/pip");
        let state = finding("pq-02", &ip, "unknown-caller", 0, &["is_ci=false"]);
        let act = |minute| finding("al-10", &ip, WHO, minute, &["op=Microsoft.Network/publicIPAddresses/write", "is_new=true"]);
        // The state was compared the last time 30 hours before, and is told before its act is read.
        for (minute, expected) in [(-20 * 60, 0), (-40 * 60, 1)] {
            let mut log = DispatchLog::default();
            (log.compared_since_ms, log.told_at_ms) = (T - 30 * HOUR_MS, T);
            log.enqueue(&state);
            assert_eq!(std::mem::take(&mut log.pending).len(), 1);
            // Meanwhile the comparison goes on, and other acts are told.
            log.compared_since_ms = T;
            log.told_at_ms = T + 10 * MINUTE_MS;
            log.enqueue(&finding("al-10", &format!("{ip}2"), WHO, 5, &["op=x", "is_new=true"]));
            log.pending.clear();
            log.enqueue(&act(minute));
            assert_eq!(log.pending.len(), expected, "{minute}");
        }
    }

    #[test]
    fn a_long_catch_up_does_not_forget_the_newest_act() {
        let app = |n: i64| format!("{NET}/sites/app-{n}");
        let act = |control: &str, n: i64, minute| finding(control, &app(n), WHO, minute, &["op=x"]);
        let mut log = DispatchLog::default();
        log.told_at_ms = T;
        log.enqueue(&act("al-14", 0, 0));
        for n in 1..=600 {
            log.enqueue(&act("al-14", n, n - 4000));
        }
        log.pending.clear();
        log.enqueue(&act("al-21", 0, 0));
        assert!(log.pending.is_empty(), "it belongs to the alert that was told first");
        log.enqueue(&act("al-21", 600, 600 - 4000));
        assert!(log.pending.is_empty(), "so does the act that was read last");
    }

    #[test]
    fn a_reading_that_is_found_again_at_an_earlier_time_is_the_same_act() {
        let app = format!("{NET}/sites/app");
        let reading = |minute, count: &str| finding("al-04", &app, WHO, minute, &["op=x", &format!("count_10m={count}")]);
        let correlated = |minute, count: &str| finding("ex-03", &app, WHO, minute, &[&format!("count_10m={count}")]);
        let findings = [reading(7, "1"), correlated(7, "3"), reading(2, "1"), correlated(6, "6")];
        assert_eq!(told(&findings).0, 1);
        let long_before = [reading(7, "1"), correlated(7, "3"), correlated(-90, "6")];
        assert_eq!(told(&long_before).0, 2, "a reading long before is an act of its own");
    }

    #[test]
    fn a_deletion_that_goes_on_is_one_alert_until_it_pauses_or_grows_much() {
        let same = |minutes: &[i64]| told(&minutes.iter().map(|m| deletion(*m, "g", 24)).collect::<Vec<_>>());
        assert_eq!(same(&[0, 5, 10]), (1, 0));
        assert_eq!(same(&[0, 25, 50, 75, 100]), (1, 1), "never paused, and 120 deletions are five times 24");
        assert_eq!(same(&[0, 31]), (2, 0), "it was over, and another one began");
        assert_eq!(told(&[deletion(0, "g", 24), deletion(5, "g", 95)]), (1, 0));
        assert_eq!(told(&[deletion(0, "g", 24), deletion(5, "g", 96), deletion(8, "g", 300)]), (1, 1), "four times what was told last");
        let by = |who: &str, ip: &str, subscription: &str| MandatoryControlFinding {
            actor: who.to_string(),
            source_ip: ip.to_string(),
            subscription_id: subscription.to_string(),
            ..deletion(5, "g", 24)
        };
        let elsewhere = MandatoryControlFinding { event_time_ms: T + 6 * MINUTE_MS, ..by(WHO, "192.0.2.2", "s") };
        assert_eq!(told(&[deletion(0, "g", 24), by("other@example.invalid", "", "s")]), (2, 0), "another person");
        assert_eq!(told(&[deletion(0, "g", 24), by(WHO, "", "t")]), (2, 0), "another subscription");
        assert_eq!(told(&[deletion(0, "g", 24), by(WHO, "192.0.2.1", "s"), by(WHO, "", "s")]), (1, 0), "Azure does not always record the address");
        assert_eq!(told(&[deletion(0, "g", 24), by(WHO, "192.0.2.1", "s"), elsewhere]), (2, 0), "another address");
        // Windows that overlap hold the same deletions, so their numbers are not added up.
        let overlapping = [0, 4, 8, 12, 16].map(|m| deletion(m, "g", 24 + m as u64));
        assert_eq!(told(&overlapping), (1, 0));
        let mut log = DispatchLog::default();
        overlapping.iter().for_each(|f| { log.enqueue(f); });
        assert_eq!(log.pending[0].evidence, ["distinct_deletes_10m=24", "most_deletes_10m=40"]);
        // The count of deletions between two findings keeps the act together as well.
        let mut late = deletion(70, "g", 24);
        late.evidence.push(format!("run_start_ms={}", T - MINUTE_MS));
        assert_eq!(told(&[deletion(0, "g", 24), late]), (1, 0));
    }

    #[test]
    fn a_deletion_that_reaches_production_is_told_again_once() {
        let mut log = DispatchLog::default();
        let id = |group: &str| crate::azure_inventory_observer::to_neutral_id(&format!("/subscriptions/s/resourceGroups/{group}"));
        log.production.extend([id("shop"), id("pay")]);
        log.enqueue(&deletion(0, "test-a", 24));
        log.pending.clear();
        log.enqueue(&deletion(2, "test-b", 24));
        assert_eq!((log.pending.len(), log.again.len()), (0, 0));
        log.enqueue(&deletion(4, "Shop", 24));
        let (_, whole) = log.again.pop().expect("told again");
        assert!(whole.title_ko.contains("운영 환경으로 표시된 리소스 그룹: shop."), "{}", whole.title_ko);
        log.enqueue(&deletion(6, "pay", 24));
        assert_eq!((log.pending.len(), log.again.len()), (0, 0));
    }

    #[test]
    fn a_deletion_that_goes_on_elsewhere_completes_the_alert() {
        let mut log = DispatchLog::default();
        log.enqueue(&deletion(0, "rg-a", 24));
        assert_eq!(std::mem::take(&mut log.pending).len(), 1);
        log.enqueue(&deletion(5, "RG-A", 20));
        assert!(log.completed.is_empty(), "nothing new to say");
        log.enqueue(&deletion(20, "rg-b", 22));
        log.enqueue(&deletion(25, "rg-b", 40));
        assert!(log.pending.is_empty() && log.again.is_empty(), "no further message");
        let (first, whole) = log.continued.last().expect("continued");
        assert_eq!(first, &deletion(0, "rg-a", 24));
        assert_eq!(whole.evidence[1..], ["also_deleted_in=rg-b", "most_deletes_10m=40", "total_deletes=64"]);
        assert!(whole.title_ko.starts_with("한 호출자가 10분 안에 서로 다른 리소스 40개를 삭제했습니다."), "{}", whole.title_ko);
        assert!(whole.title_ko.contains("다른 리소스 그룹에서도 삭제했습니다: rg-b.") && whole.title_ko.contains("모두 합하면 64개"));
        log.enqueue(&deletion(50, "rg-c", 40));
        assert_eq!((log.continued.len(), log.again.len()), (0, 1), "104 is more than four times 24, so the waiting text is told");
    }

    #[test]
    fn refused_attempts_on_many_resources_are_one_alert_and_a_success_is_another() {
        let account = |name: &str| format!("/subscriptions/s/resourceGroups/g/providers/Microsoft.Storage/storageAccounts/{name}");
        let refused = |minute: i64, name: &str, count: u64| {
            finding("al-21", &account(name), WHO, minute, &["op=x", &format!("recon_failed_attempts_10m={count}")])
        };
        let mut log = DispatchLog::default();
        log.enqueue(&refused(0, "a", 3));
        assert_eq!(std::mem::take(&mut log.pending).len(), 1);
        log.enqueue(&refused(4, "b", 5));
        assert!(log.pending.is_empty());
        assert!(log.continued[0].1.title_ko.contains("다른 리소스에도 시도했습니다: b."));
        log.enqueue(&finding("al-21", &account("b"), WHO, 5, &["op=x"]));
        assert_eq!(log.pending.len(), 1, "one attempt succeeded");
    }

    #[test]
    fn the_same_reading_again_is_one_alert_and_a_different_one_is_not() {
        let app = |name: &str| format!("/subscriptions/s/resourceGroups/g/providers/Microsoft.Web/sites/{name}");
        let read = |minute: i64, name: &str, count: u64, more: &str| {
            finding("al-03", &app(name), WHO, minute, &["op=list", &format!("count_10m={count}"), more])
        };
        let known = "non_allowed=true";
        assert_eq!(told(&[read(0, "a", 1, known), read(8, "a", 2, known), read(35, "a", 1, known)]), (1, 0));
        assert_eq!(told(&[read(0, "a", 1, known), read(8, "b", 2, known)]), (2, 0), "another app");
        assert_eq!(told(&[read(0, "a", 1, "non_allowed=false"), read(8, "a", 2, known)]), (2, 0), "another reason");
        assert_eq!(told(&[read(0, "a", 1, known), read(8, "a", 20, known)]), (1, 1), "much more of it");
        // The control that names every reading joins the alert about the repeated ones.
        let key = |control: &str, minute: i64, op: &str| finding(control, &app("a"), WHO, minute, &[op, if control == "ex-03" { "count_10m=3" } else { "x=y" }]);
        let acts = [key("ex-03", 0, "z=1"), key("al-29", 0, "op=list"), key("ex-03", 9, "z=1"), key("al-29", 9, "op=list")];
        assert_eq!(sent(&acts), 1);
        assert_eq!(sent(&[&acts[..3], &[key("al-29", 9, "op=regenerate")]].concat()), 2, "a new key is another act");
    }

    #[test]
    fn an_act_that_an_earlier_version_saved_goes_on() {
        let saved = fdai_http_runtime::serde_json::json!({"acts": [{"findings": [deletion(0, "a", 24), deletion(4, "b", 30)]}]});
        let mut log = DispatchLog::default();
        log.hydrate(fdai_http_runtime::serde_json::from_value(saved).expect("log"));
        log.enqueue(&deletion(8, "b", 30));
        assert!(log.pending.is_empty() && log.continued.is_empty() && log.completed.is_empty(), "nothing new");
        log.enqueue(&deletion(12, "c", 30));
        assert_eq!(log.pending.len(), 0);
        assert!(log.continued[0].1.title_ko.contains("b, c"));
    }

    #[test]
    fn only_what_nobody_could_know_is_news() {
        let app = "/subscriptions/s/resourceGroups/g/providers/Microsoft.CognitiveServices/accounts/ai";
        let news = |first: MandatoryControlFinding, later: MandatoryControlFinding| {
            let mut log = DispatchLog::default();
            log.enqueue(&first);
            log.pending.clear();
            log.enqueue(&later);
            assert!(log.pending.is_empty());
            (log.completed.len(), log.continued.len())
        };
        let ip = format!("{NET}/publicIPAddresses/pip");
        assert_eq!(news(finding("pq-02", &ip, "unknown-caller", 5, &["is_ci=false"]), finding("al-10", &ip, WHO, 0, &[])), (1, 0), "who did it");
        assert_eq!(news(finding("al-08", app, WHO, 0, &[]), finding("pq-02", app, WHO, 5, &["resource_type=x"])), (0, 1), "another danger");
        let deletion = |group: &str, minute: i64, count: u64| {
            finding("ex-12", &format!("/subscriptions/s/resourceGroups/{group}"), WHO, minute, &[&format!("distinct_deletes_10m={count}")])
        };
        assert_eq!(news(deletion("a", 0, 24), deletion("b", 5, 30)), (0, 1), "another resource group");
        assert_eq!(news(deletion("a", 0, 24), deletion("a", 5, 30)), (1, 0), "more in the same group");
        assert_eq!(news(deletion("a", 0, 24), deletion("a", 5, 24)), (0, 0));
    }

    #[test]
    fn news_that_waits_keeps_its_weight_and_no_place_is_dropped() {
        let deletion = |group: i64, minute: i64, count: i64| {
            finding("ex-12", &format!("/subscriptions/s/resourceGroups/g{group}"), WHO, minute, &[&format!("distinct_deletes_10m={count}")])
        };
        let mut log = DispatchLog::default();
        log.enqueue(&deletion(0, 0, 24));
        log.pending.clear();
        log.enqueue(&deletion(1, 1, 24));
        log.enqueue(&deletion(1, 2, 40));
        assert_eq!((log.completed.len(), log.continued.len()), (0, 1), "the newest text waits once, as news");
        for group in 2..=60 {
            log.enqueue(&deletion(group, 3, 24));
        }
        assert_eq!(log.pending.len(), 1, "a full alert is followed by another one");
    }

    #[test]
    fn a_restart_keeps_the_told_acts() {
        let ip = format!("{NET}/publicIPAddresses/pip");
        let mut log = DispatchLog::default();
        log.enqueue(&finding("pq-02", &ip, "unknown-caller", 5, &["is_ci=false"]));
        log.pending.clear();
        let saved = fdai_http_runtime::serde_json::to_value(&log).expect("json");
        let mut next = DispatchLog::default();
        next.hydrate(fdai_http_runtime::serde_json::from_value(saved).expect("log"));
        next.enqueue(&finding("al-10", &ip, WHO, 0, &[]));
        assert!(next.pending.is_empty());
        assert_eq!(next.completed.len(), 1);
    }
}
