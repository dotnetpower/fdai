//! One alert for one act, when several mandatory controls find the same act.
//!
//! The Activity Log names an act within minutes, and the comparison of two resource states finds its
//! result again (`pq-02`). One event can also break several controls, such as a key reading that is not
//! allowed and out of the ordinary. Every finding stays in the report and is judged on its own. Only the
//! alert is joined: it lists every control, and a control that finds the act later completes the alert.
//!
//! Acts of two persons, on two resources, or at two times stay apart. So does a mass deletion (`ex-12`)
//! from the deletion of one Key Vault or firewall, because those are two dangers.

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryControlFinding;
use fdai_http_runtime::serde::{Deserialize, Serialize};

const MINUTE_MS: i64 = 60 * 1_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
/// A state is compared every few minutes, and the comparison can wait for an outage to end.
const STATE_SEEN_AFTER_MS: i64 = HOUR_MS;
/// Azure lists a resource before the event of its creation is finished.
const STATE_SEEN_BEFORE_MS: i64 = 15 * MINUTE_MS;
const REPEATED_KEY_READING_MS: i64 = 10 * MINUTE_MS;
/// A mass deletion that grew this much is told again at once.
const MUCH_GROWN: u64 = 4;
/// The Activity Log can be hours late.
const REMEMBER_MS: i64 = 6 * HOUR_MS;
const MAX_ACTS: usize = 400;
const UNKNOWN_CALLER: &str = "unknown-caller";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct ToldAct {
    /// The findings of this act; the first one gave the alert its place in the Console.
    findings: Vec<MandatoryControlFinding>,
}

fn control(f: &MandatoryControlFinding) -> &str {
    f.control_id.strip_prefix("fdai.mon.").unwrap_or(&f.control_id)
}

fn evidence<'a>(f: &'a MandatoryControlFinding, key: &str) -> Option<&'a str> {
    f.evidence.iter().find_map(|item| item.split_once('=').filter(|(k, _)| *k == key).map(|(_, value)| value))
}

fn target(f: &MandatoryControlFinding) -> String {
    f.target_resource.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn is_unknown(actor: &str) -> bool {
    actor.trim().is_empty() || actor.trim().eq_ignore_ascii_case(UNKNOWN_CALLER)
}

fn same_actor(a: &MandatoryControlFinding, b: &MandatoryControlFinding) -> bool {
    a.actor.trim().eq_ignore_ascii_case(b.actor.trim())
}

fn deleted(f: &MandatoryControlFinding) -> u64 {
    evidence(f, "distinct_deletes_10m").and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Whether the state change that `state` reports is what `event` did.
fn event_made_state(event: &MandatoryControlFinding, state: &MandatoryControlFinding) -> bool {
    let after = state.event_time_ms.saturating_sub(event.event_time_ms);
    if !(is_unknown(&state.actor) || same_actor(event, state)) || !(-STATE_SEEN_BEFORE_MS..=STATE_SEEN_AFTER_MS).contains(&after) {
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

/// `is_waiting` means that the alert about `told` is not sent yet, so both came with one read.
fn is_same_act(told: &MandatoryControlFinding, new: &MandatoryControlFinding, is_waiting: bool) -> bool {
    if target(new).is_empty() {
        return false;
    }
    let is_event = |f: &MandatoryControlFinding| control(f).starts_with("al-") || control(f) == "ex-03";
    match (control(told), control(new)) {
        ("pq-02", "pq-02") => false,
        ("pq-02", _) => is_event(new) && event_made_state(new, told),
        (_, "pq-02") => is_event(told) && event_made_state(told, new),
        ("ex-12", "ex-12") => {
            same_actor(told, new)
                && told.subscription_id.eq_ignore_ascii_case(&new.subscription_id)
                && told.source_ip.trim() == new.source_ip.trim()
                && told.event_time_ms.abs_diff(new.event_time_ms) < HOUR_MS.unsigned_abs()
                && deleted(new) < deleted(told).saturating_mul(MUCH_GROWN)
        }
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

/// Only findings of these controls can share an act.
pub(super) fn can_join(f: &MandatoryControlFinding) -> bool {
    let by = control(f);
    by.starts_with("al-") || matches!(by, "pq-02" | "ex-03" | "ex-12")
}

impl ToldAct {
    pub(super) fn new(first: &MandatoryControlFinding) -> Self {
        Self { findings: vec![first.clone()] }
    }

    /// The finding under which the Console keeps the alert.
    pub(super) fn first(&self) -> &MandatoryControlFinding {
        &self.findings[0]
    }

    /// The Console keeps an alert under its actor, which a finding of the same read can still name.
    pub(super) fn sent_as(&mut self, alert: &MandatoryControlFinding) {
        self.findings[0].actor.clone_from(&alert.actor);
        self.findings[0].source_ip.clone_from(&alert.source_ip);
    }

    /// `false` for another act, and for a graver finding, which has to be sent.
    pub(super) fn takes(&self, new: &MandatoryControlFinding, is_waiting: bool) -> bool {
        let is_deletion = control(new) == "ex-12";
        self.findings.first().is_some_and(|first| first.priority <= new.priority)
            // The same control finds one act once; a second time is another act.
            && (is_deletion || self.findings.iter().all(|f| f.control_id != new.control_id))
            && self.findings.iter().any(|told| is_same_act(told, new, is_waiting))
    }

    /// `false` when the alert already says all of it.
    pub(super) fn add(&mut self, new: &MandatoryControlFinding) -> bool {
        if control(new) == "ex-12" {
            return false;
        }
        self.findings.push(new.clone());
        true
    }

    /// The alert about the whole act.
    pub(super) fn alert(&self) -> MandatoryControlFinding {
        let mut out = self.first().clone();
        if is_unknown(&out.actor) {
            if let Some(known) = self.findings.iter().find(|f| !is_unknown(&f.actor)) {
                out.actor.clone_from(&known.actor);
                out.source_ip.clone_from(&known.source_ip);
            }
        }
        let others = &self.findings[1..];
        if others.is_empty() {
            return out;
        }
        for other in others {
            if !out.title_ko.contains(other.title_ko.as_str()) {
                out.title_ko.push_str(&format!(" 함께 확인된 내용: {}", other.title_ko));
            }
        }
        out.evidence.push(format!("also_controls={}", others.iter().map(control).collect::<Vec<_>>().join(",")));
        out
    }
}

pub(super) fn forget_old(acts: &mut Vec<ToldAct>) {
    let newest = acts.iter().filter_map(|act| act.findings.first()).map(|f| f.event_time_ms).max().unwrap_or(0);
    acts.retain(|act| act.findings.first().is_some_and(|f| f.event_time_ms >= newest.saturating_sub(REMEMBER_MS)));
    let extra = acts.len().saturating_sub(MAX_ACTS);
    acts.drain(..extra);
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

    #[test]
    fn a_long_deletion_is_told_once_an_hour_and_when_it_grows_much() {
        let deletion = |minute: i64, count: u64, who: &str| {
            finding("ex-12", &format!("/subscriptions/s/resourceGroups/g{minute}"), who, minute, &[&format!("distinct_deletes_10m={count}")])
        };
        assert_eq!(sent(&[deletion(0, 24, WHO), deletion(5, 60, WHO), deletion(10, 90, WHO)]), 1);
        assert_eq!(sent(&[deletion(0, 24, WHO), deletion(5, 96, WHO), deletion(10, 120, WHO)]), 2, "much grown");
        assert_eq!(sent(&[deletion(0, 24, WHO), deletion(5, 24, "other@example.invalid")]), 2, "another person");
        assert_eq!(sent(&[deletion(0, 24, WHO), deletion(61, 24, WHO)]), 2, "still going on after an hour");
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
