// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Decides which alerts of one evaluation are sent: one message per resource, and not again for what was told.
//!
//! The evaluation repeats every two minutes over log lines that stay in the read window for an hour, and one act
//! can break ten rules. Every finding stays in the assessment; only the messages are joined here.

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{AttackPathSeverity, SecurityActivitySignal, SecurityAlertNotification};
use fdai_domain_core::alert_words::{is_azure_address, others_on_resource, words_of_end};
use fdai_domain_core::subscription_security_shield::{ACCOUNT_ALERT_KEY_PREFIX, ROUTE_POSTURE_DIGEST_DAILY};

use crate::realtime_admin_alert_bridge::AdminAlertSignal;

/// Longer than any read window, so that a finding missing from one round is not taken for ended.
const ENDED_AFTER_MS: i64 = 3_600_000;
const MAX_TOLD_PER_SUBSCRIPTION: usize = 4_096;
const MAX_ACTORS: usize = 32;
/// A decoy that was touched is no false alarm, so it comes first.
const DECOY: &str = "[AP-13]";
/// Earlier versions named the loudest act of the moment as the target of these checks of a setting.
const MOVED: [&str; 3] = ["[INV-01]", "[INV-04]", "[INV-05]"];
const OLD_INVARIANT: &str = "] Zero-Day Invariant Violated";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToldAlert {
    target: String,
    title: String,
    /// Records of earlier versions have none.
    #[serde(default)]
    title_ko: String,
    told_at_ms: i64,
    last_seen_ms: i64,
    severity: AttackPathSeverity,
    /// It rests on a setting, so its absence means that someone corrected it.
    is_setting: bool,
    actors: Vec<String>,
}

impl ToldAlert {
    pub(super) fn seen(&mut self, now_ms: i64) {
        self.last_seen_ms = now_ms;
    }

    #[cfg(test)]
    pub(super) fn told_at_ms(&self) -> i64 {
        self.told_at_ms
    }
}

fn severity_name(severity: AttackPathSeverity) -> &'static str {
    match severity {
        AttackPathSeverity::Critical => "critical",
        AttackPathSeverity::High => "high",
        AttackPathSeverity::Medium => "medium",
        AttackPathSeverity::Low => "low",
    }
}

/// Recommendations of Defender for Cloud and Azure Policy: a state of today, not something that happened.
pub(super) fn is_setting_signal(signal: &SecurityActivitySignal) -> bool {
    signal.signal_id.starts_with("defender:") || signal.signal_id.starts_with("policy-nc:")
}

/// The resource itself for its child records, such as a run command of a virtual machine.
fn resource_of(id: &str) -> String {
    address_of(id).to_ascii_lowercase()
}

/// The same with its own letters, for a screen.
fn address_of(id: &str) -> String {
    let id = id.trim().trim_end_matches('/');
    if !is_azure_address(id) {
        return String::from(id);
    }
    let parts: Vec<&str> = id.split('/').collect();
    match parts.iter().position(|part| part.eq_ignore_ascii_case("providers")) {
        Some(at) if parts.len() > at + 4 => parts[..at + 4].join("/"),
        _ => String::from(id),
    }
}

/// What an earlier version told about the same setting under another target counts as told, so an update
/// neither repeats it nor calls it ended.
fn take_over(told: &mut BTreeMap<String, ToldAlert>, alert: &SecurityAlertNotification, target: &str, actors: Option<&BTreeSet<String>>, now_ms: i64) {
    let Some(code) = MOVED.into_iter().find(|code| alert.title_en.contains(code)) else { return };
    let is_old = |entry: &ToldAlert| entry.title.contains(code) && entry.title.contains(OLD_INVARIANT);
    let old: Vec<String> = told.iter().filter(|(_, entry)| is_old(entry)).map(|(key, _)| key.clone()).collect();
    let Some(newest) = old.iter().filter_map(|key| told.remove(key)).max_by_key(|entry| entry.told_at_ms) else { return };
    told.entry(alert.dedup_key.clone()).or_insert_with(|| ToldAlert {
        target: String::from(target),
        title: alert.title_en.clone(),
        title_ko: alert.title_ko.clone(),
        told_at_ms: newest.told_at_ms,
        last_seen_ms: now_ms,
        // The earlier version rated these higher. What becomes graver than today is told again.
        severity: newest.severity.max(alert.severity),
        is_setting: actors.is_none(),
        actors: actors.into_iter().flatten().take(MAX_ACTORS).cloned().collect(),
    });
}

/// The messages to send for this round, first the ones about new findings, then about corrected settings.
pub(super) fn messages(
    told: &mut BTreeMap<String, ToldAlert>,
    subscription_id: &str,
    notifications: &[SecurityAlertNotification],
    signals: &[SecurityActivitySignal],
    now_ms: i64,
) -> Vec<AdminAlertSignal> {
    let mut events: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut strongest: BTreeMap<String, (u32, String)> = BTreeMap::new();
    for signal in signals.iter().filter(|signal| !is_setting_signal(signal)) {
        let target = resource_of(&signal.target_node_id);
        let actor = signal.actor_id.trim().to_ascii_lowercase();
        // Every address of a web attack would count as a new person.
        if !actor.is_empty() && actor.parse::<std::net::IpAddr>().is_err() {
            events.entry(target.clone()).or_default().insert(actor.clone());
        } else {
            events.entry(target.clone()).or_default();
        }
        let score = signal.anomaly_score_x100;
        let best = strongest.entry(actor).or_insert_with(|| (score, target.clone()));
        if score > best.0 {
            *best = (score, target);
        }
    }

    let mut groups: BTreeMap<String, Vec<&SecurityAlertNotification>> = BTreeMap::new();
    let mut out = Vec::new();
    for alert in notifications {
        if alert.dedup_key.starts_with(ACCOUNT_ALERT_KEY_PREFIX) {
            // Account alerts are already joined per account, with one key for the whole tenant.
            if alert.should_deliver_now {
                out.push(message(subscription_id, alert, alert.dedup_key.clone(), &[]));
            }
            continue;
        }
        if alert.suppressed_by_exemption || alert.held_by_change_window {
            continue;
        }
        let point = resource_of(alert.top_choke_points.first().map_or(alert.dedup_key.as_str(), String::as_str));
        // A finding about a person joins the resource that the person touched.
        let group = match strongest.get(&point) {
            Some((_, target)) if !point.starts_with("/subscriptions/") => target.clone(),
            _ => point,
        };
        // Advice about a setting stays on the screen; nobody has to act on it at once.
        if alert.route_name == ROUTE_POSTURE_DIGEST_DAILY && !events.contains_key(&group) {
            continue;
        }
        groups.entry(group).or_default().push(alert);
    }

    for (target, mut alerts) in groups {
        alerts.sort_by(|a, b| {
            let rank = |alert: &SecurityAlertNotification| (alert.severity, !alert.title_en.contains(DECOY), alert.dedup_key.clone());
            rank(a).cmp(&rank(b))
        });
        let actors = events.get(&target);
        for alert in &alerts {
            take_over(told, alert, &target, actors, now_ms);
        }
        let is_due = |alert: &SecurityAlertNotification| match told.get(&alert.dedup_key) {
            None => alert.should_deliver_now,
            Some(before) => {
                // What only stays is listed in the daily summary.
                alert.severity < before.severity
                    || (before.actors.len() < MAX_ACTORS
                        && actors.is_some_and(|now| now.iter().any(|actor| !before.actors.contains(actor))))
            }
        };
        let due: Vec<&SecurityAlertNotification> = alerts.iter().copied().filter(|alert| is_due(alert)).collect();
        if let Some(first) = due.first() {
            out.push(message(subscription_id, first, format!("{subscription_id}:{}", first.dedup_key), &due[1..]));
        }
        let due: BTreeSet<&str> = due.iter().map(|alert| alert.dedup_key.as_str()).collect();
        for alert in &alerts {
            if let Some(before) = told.get_mut(&alert.dedup_key) {
                before.last_seen_ms = now_ms;
            }
            if !due.contains(alert.dedup_key.as_str()) {
                continue;
            }
            let again = told.get(&alert.dedup_key).is_none_or(|entry| entry.told_at_ms == now_ms);
            let entry = told.entry(alert.dedup_key.clone()).or_insert_with(|| ToldAlert {
                target: target.clone(),
                title: alert.title_en.clone(),
                title_ko: alert.title_ko.clone(),
                told_at_ms: now_ms,
                last_seen_ms: now_ms,
                severity: alert.severity,
                is_setting: actors.is_none(),
                actors: Vec::new(),
            });
            entry.told_at_ms = now_ms;
            // Two findings can share a key; the graver one comes first.
            entry.severity = if again { entry.severity.min(alert.severity) } else { alert.severity };
            for actor in actors.into_iter().flatten() {
                if entry.actors.len() < MAX_ACTORS && !entry.actors.contains(actor) {
                    entry.actors.push(actor.clone());
                }
            }
        }
    }

    out.extend(corrected(told, subscription_id, now_ms));
    while told.len() > MAX_TOLD_PER_SUBSCRIPTION {
        let Some(oldest) = told.iter().min_by_key(|(_, entry)| entry.last_seen_ms).map(|(key, _)| key.clone()) else {
            break;
        };
        told.remove(&oldest);
    }
    out
}

/// Forgets what was not seen for an hour, and says so once per resource when it was a grave setting. Log lines
/// that left the read window are no sign that an attack ended.
fn corrected(told: &mut BTreeMap<String, ToldAlert>, subscription_id: &str, now_ms: i64) -> Vec<AdminAlertSignal> {
    let mut by_target: BTreeMap<String, Vec<(String, ToldAlert)>> = BTreeMap::new();
    told.retain(|key, entry| {
        if now_ms.saturating_sub(entry.last_seen_ms) < ENDED_AFTER_MS {
            return true;
        }
        if entry.is_setting && matches!(entry.severity, AttackPathSeverity::Critical | AttackPathSeverity::High) {
            by_target.entry(entry.target.clone()).or_default().push((key.clone(), entry.clone()));
        }
        false
    });
    by_target
        .into_iter()
        .map(|(target, entries)| {
            let (key, first) = &entries[0];
            let words = words_of_end(&first.title, &first.title_ko, &target);
            AdminAlertSignal {
                dedup_key: format!("{subscription_id}:{key}:resolved"),
                source: String::from("subscription_shield"),
                severity: String::from("resolved"),
                scope: String::from(subscription_id),
                title: format!("[FDAI RESOLVED] {}", words.title_en),
                body: words.body_en,
                korean: Some((words.title_ko, words.body_ko)).filter(|(title, _)| !title.is_empty()),
                target: if is_azure_address(&target) { target } else { String::new() },
                recommended_action: String::from("verify_recovery_and_archive"),
                requires_hil_approval: false,
            }
        })
        .collect()
}

fn message(
    subscription_id: &str,
    alert: &SecurityAlertNotification,
    dedup_key: String,
    others: &[&SecurityAlertNotification],
) -> AdminAlertSignal {
    let titles: Vec<&str> = others.iter().map(|other| other.title_en.as_str()).collect();
    let (more_ko, more_en) = others_on_resource(&alert.title_en, &titles);
    AdminAlertSignal {
        dedup_key,
        source: String::from("subscription_shield"),
        severity: String::from(severity_name(alert.severity)),
        scope: String::from(subscription_id),
        title: alert.title_en.clone(),
        body: format!("{}{more_en}", alert.body_en),
        target: alert.top_choke_points.first().filter(|point| is_azure_address(point)).map(|point| address_of(point)).unwrap_or_default(),
        korean: Some((alert.title_ko.clone(), format!("{}{more_ko}", alert.body_ko))),
        recommended_action: if alert.proposed_action_types.is_empty() {
            String::from("inspect_and_contain")
        } else {
            alert.proposed_action_types.join(", ")
        },
        requires_hil_approval: alert.requires_hil_approval,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::ActivitySignalKind;

    const SUB: &str = "sub-out";
    const VM: &str = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Compute/virtualMachines/vm1";
    const MINUTE: i64 = 60_000;

    fn alert(code: &str, target: &str, severity: AttackPathSeverity) -> SecurityAlertNotification {
        SecurityAlertNotification {
            alert_id: String::new(),
            route_name: String::new(),
            trust_tier: String::new(),
            severity,
            dedup_key: format!("inv:{code}:{target}"),
            suppressed_by_cooldown: false,
            suppressed_by_exemption: false,
            held_by_change_window: false,
            should_deliver_now: true,
            requires_hil_approval: true,
            autonomy_mode: String::new(),
            title_en: format!("[FDAI {}][{code}] Found by {code}", severity.label()),
            title_ko: String::new(),
            body_en: String::from("body"),
            body_ko: String::new(),
            attack_path_ids: Vec::new(),
            top_choke_points: vec![String::from(target)],
            proposed_action_types: Vec::new(),
            evidence_digest_fnv1a: 0,
        }
    }

    fn act(actor: &str, target: &str) -> SecurityActivitySignal {
        SecurityActivitySignal {
            signal_id: String::from("arm-act-1"),
            event_time_ms: 0,
            actor_id: String::from(actor),
            target_node_id: String::from(target),
            kind: ActivitySignalKind::PolymorphicExecutionDrift,
            anomaly_score_x100: 465,
            detail: String::new(),
        }
    }

    #[test]
    fn one_act_that_breaks_many_rules_is_one_message() {
        let alerts = [
            alert("INV-03", VM, AttackPathSeverity::High),
            alert("INV-01", &VM.to_uppercase().replace("/SUBSCRIPTIONS", "/subscriptions"), AttackPathSeverity::Critical),
            alert("AP-22", &format!("{VM}/runCommands/rc1"), AttackPathSeverity::Critical),
            alert("INV-14", "Someone@Example.com", AttackPathSeverity::Critical),
        ];
        let mut told = BTreeMap::new();
        let sent = messages(&mut told, SUB, &alerts, &[act("someone@example.com", VM)], 0);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].severity, "critical");
        assert!(sent[0].body.contains("3 more finding(s) on the same resource"), "{}", sent[0].body);
        assert!(sent[0].body.contains("Weak sign-in settings") && !sent[0].body.contains("INV-"), "{}", sent[0].body);
        assert_eq!(sent[0].target.to_lowercase(), VM.to_lowercase());
    }

    #[test]
    fn a_setting_that_an_earlier_version_told_under_another_target_is_not_told_again() {
        let mut told = BTreeMap::new();
        for (n, at) in [("vm-a", 5), ("vm-b", 60)] {
            // As an earlier version recorded it: under the loudest target of that round.
            let target = VM.replace("vm1", n);
            told.insert(format!("INV-04:{n}"), ToldAlert {
                target,
                title: format!("[FDAI CRITICAL][INV-04] Zero-Day Invariant Violated — Target: {n}"),
                title_ko: String::new(),
                told_at_ms: at * MINUTE,
                last_seen_ms: 60 * MINUTE,
                severity: AttackPathSeverity::Critical,
                is_setting: true,
                actors: Vec::new(),
            });
        }
        let today = |severity| [alert("INV-04", "subscription", severity)];
        // An hour later the old targets would have been called ended.
        for minute in [62, 125, 190] {
            assert!(messages(&mut told, SUB, &today(AttackPathSeverity::High), &[], minute * MINUTE).is_empty(), "{minute}");
        }
        assert_eq!(told.len(), 1);
        assert_eq!(messages(&mut told, SUB, &today(AttackPathSeverity::Critical), &[], 192 * MINUTE).len(), 1, "graver than what was told");
        assert!(messages(&mut told, SUB, &today(AttackPathSeverity::Critical), &[], 193 * MINUTE).is_empty());
        // Another check of an earlier version stays apart.
        let mut other = alert("INV-07", VM, AttackPathSeverity::High);
        other.title_en = String::from("[FDAI HIGH][INV-07] Zero-Day Invariant Violated — Target: vm1");
        let later = 194 * MINUTE;
        assert_eq!(messages(&mut told, SUB, &[other], &[], later).len(), 1);
        assert_eq!(messages(&mut told, SUB, &[alert("INV-01", "subscription", AttackPathSeverity::High)], &[], later).len(), 1);
    }

    #[test]
    fn a_repeat_is_silent_while_new_facts_are_told() {
        let mut told = BTreeMap::new();
        let high = [alert("INV-03", VM, AttackPathSeverity::High)];
        let mut round = |minute: i64, alerts: &[SecurityAlertNotification], who: &str| {
            messages(&mut told, SUB, alerts, &[act(who, VM)], minute * MINUTE).len()
        };
        assert_eq!(round(0, &high, "a"), 1);
        assert_eq!(round(2, &high, "a"), 0);
        assert_eq!(round(4, &high, "b"), 1, "another person");
        assert_eq!(round(6, &high, "20.1.2.3"), 0, "another address");
        let worse = [alert("INV-03", VM, AttackPathSeverity::Critical)];
        assert_eq!(round(8, &worse, "a"), 1, "graver");
        let other = [alert("INV-03", VM, AttackPathSeverity::Critical), alert("INV-07", VM, AttackPathSeverity::High)];
        assert_eq!(round(10, &other, "a"), 1, "another rule");
        // The lines leave the read window, and the same person comes back later.
        assert_eq!(round(80, &[], "a"), 0, "no message that an attack ended");
        assert_eq!(round(82, &worse, "a"), 1);
    }

    #[test]
    fn advice_about_a_setting_is_no_message_until_someone_acts_there() {
        let mut advice = alert("AP-02", VM, AttackPathSeverity::Medium);
        advice.route_name = String::from(ROUTE_POSTURE_DIGEST_DAILY);
        let mut told = BTreeMap::new();
        assert!(messages(&mut told, SUB, &[advice.clone()], &[], 0).is_empty());
        assert_eq!(messages(&mut told, SUB, &[advice], &[act("a", VM)], MINUTE).len(), 1);
    }

    #[test]
    fn a_setting_is_told_once_while_it_stays_and_so_is_its_correction() {
        let mut told = BTreeMap::new();
        let open = [alert("INV-02", VM, AttackPathSeverity::Critical), alert("INV-04", VM, AttackPathSeverity::High)];
        let mut sent = 0;
        for minute in (0..3 * 24 * 60 + 4).step_by(2) {
            sent += messages(&mut told, SUB, &open, &[], minute * MINUTE).len();
        }
        assert_eq!(sent, 1);
        let end = 3 * 24 * 60 + 2;
        assert!(messages(&mut told, SUB, &[], &[], (end + 30) * MINUTE).is_empty(), "one round without it is not enough");
        let ended = messages(&mut told, SUB, &[], &[], (end + 60) * MINUTE);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].severity, "resolved");
        assert_eq!((ended[0].title.as_str(), ended[0].target.is_empty()), ("[FDAI RESOLVED] No longer found: Found by INV-02", false));
        assert!(messages(&mut told, SUB, &[], &[], (end + 62) * MINUTE).is_empty());
    }

    #[test]
    fn a_disk_is_exposed_only_while_an_export_link_is_active() {
        let exposed = |state: &str| {
            let bundle = fdai_http_runtime::serde_json::from_value(fdai_http_runtime::serde_json::json!({
                "subscription_id": "s", "observed_at_ms": 0, "resources": [{
                    "id": "/subscriptions/s/resourceGroups/g/providers/Microsoft.Compute/disks/os1",
                    "resource_type": "microsoft.compute/disks", "name": "os1", "resource_group": "g",
                    "properties": { "networkAccessPolicy": "AllowAll", "publicNetworkAccess": "Enabled", "diskState": state },
                }],
            }))
            .expect("bundle");
            let snap = crate::subscription_shield_gateway::project_azure_inventory_to_snapshot(&bundle);
            snap.nodes.iter().any(|node| node.name == "os1" && node.is_internet_exposed)
        };
        assert!(!exposed("Attached") && !exposed("Reserved") && !exposed("Unattached"));
        assert!(exposed("ActiveSAS") && exposed("ActiveSASFrozen") && exposed("ReadyToUpload"));
    }

    #[test]
    fn exempted_findings_stay_silent_and_resources_stay_apart() {
        let mut exempted = alert("AP-01", VM, AttackPathSeverity::High);
        exempted.suppressed_by_exemption = true;
        exempted.should_deliver_now = false;
        let other = alert("AP-01", &VM.replace("vm1", "vm2"), AttackPathSeverity::High);
        let third = alert("AP-01", &VM.replace("vm1", "vm3"), AttackPathSeverity::High);
        assert_eq!(messages(&mut BTreeMap::new(), SUB, &[exempted, other, third], &[], 0).len(), 2);
    }
}
