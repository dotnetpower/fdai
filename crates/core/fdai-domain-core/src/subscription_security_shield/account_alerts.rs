// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts about accounts and applications of the tenant.
//!
//! One event in the sign-in or directory log is seen by several rules and stays in the read window for
//! many polls. People should hear of it once: one alert for each account and kind of finding, the gravest
//! finding of an account first, and one alert for a joined attack that comes again only when it grew.
#![forbid(unsafe_code)]

use super::{build_finding, default_action_for_signature, AttackPathFinding, FindingSpec, IDENTITY_INCIDENT_NODE_PREFIX};
use crate::alert_words::{marked, words_of_account, words_of_account_attack, AlertWords};
use fdai_contracts::canonical_digest_fnv1a64;
use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, SecurityActivitySignal, SecurityAlertNotification, SecurityRelation,
    SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

/// Start of the key of every alert made here.
pub const ACCOUNT_ALERT_KEY_PREFIX: &str = "acct:";
const RULE_PREFIX: &str = "entra:rule:";
const INCIDENT_EN: &str = "ACCOUNT ATTACK IN PROGRESS: ";
const INCIDENT_KO: &str = "[계정 침해 진행 중] ";
/// Before the number of other accounts in the summary.
const MORE_START: &str = " (+";
/// Below it a finding is only recorded: a normal act of a help desk or a developer.
pub(super) const ALERT_SCORE: u32 = 500;
pub(super) const CRITICAL_SCORE: u32 = 650;
const HOUR: i64 = 3_600_000;
/// How long a finding about a setting of the tenant stays quiet, and how long told alerts are remembered.
pub const STANDING_QUIET_MS: i64 = 7 * 24 * HOUR;

/// A finding from the sign-in or directory log. Decoys and usage of AI services have their own alerts.
#[must_use]
pub fn is_account_signal(s: &SecurityActivitySignal) -> bool {
    !matches!(s.kind, ActivitySignalKind::CanaryHoneytokenTouched | ActivitySignalKind::AiEndpointUsageSpike)
        && (s.target_node_id.starts_with("entra:") || s.signal_id.starts_with("entra-"))
}

/// The findings the general rules judge: all of them, but account findings only of those who also did
/// something outside the directory. The rest is told by the alerts of this module.
#[must_use]
pub fn beyond_accounts(signals: &[SecurityActivitySignal]) -> Vec<SecurityActivitySignal> {
    let elsewhere: BTreeSet<String> =
        signals.iter().filter(|s| !is_account_signal(s)).map(|s| s.actor_id.trim().to_ascii_lowercase()).collect();
    signals
        .iter()
        .filter(|s| !is_account_signal(s) || elsewhere.contains(&s.actor_id.trim().to_ascii_lowercase()))
        .cloned()
        .collect()
}

/// The name of the rule in a finding id such as `entra-mfa-fatigue-ada@contoso.example-1773132000000`.
fn rule_of(s: &SecurityActivitySignal) -> String {
    let id = s.signal_id.to_ascii_lowercase();
    let id = id.split(s.actor_id.trim().to_ascii_lowercase().as_str()).next().unwrap_or(&id);
    let words: Vec<&str> = id
        .split('-')
        .take_while(|w| w.bytes().all(|b| b.is_ascii_lowercase()) || matches!(*w, "la" | "m365" | "wave1"))
        .filter(|w| !w.is_empty())
        .collect();
    words.join("-")
}

/// Guessing of passwords strikes the tenant, not one account; one alert speaks for all accounts it reached.
fn strikes_the_tenant(s: &SecurityActivitySignal, rule: &str) -> bool {
    s.kind == ActivitySignalKind::DeniedProbeAttempt || rule.contains("distributed-spray")
}

pub(super) fn findings(snapshot: &SubscriptionSecuritySnapshot, out: &mut Vec<AttackPathFinding>) {
    let mut gravest: BTreeMap<(String, String), &SecurityActivitySignal> = BTreeMap::new();
    let mut reached: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for s in snapshot.activity_signals.iter().filter(|s| is_account_signal(s) && s.anomaly_score_x100 >= ALERT_SCORE) {
        if s.target_node_id.starts_with(IDENTITY_INCIDENT_NODE_PREFIX) {
            // The joined finding alone speaks for its steps.
            if s.signal_id.starts_with("entra-identity-incident-") {
                let steps: u16 = s.detail.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(2);
                out.push(finding(
                    snapshot, s, AttackPathSeverity::Critical, s.target_node_id.clone(),
                    match steps { 0..=3 => 96, 4..=7 => 97, 8..=15 => 98, _ => 99 },
                    format!("{INCIDENT_EN}{}.", s.detail),
                    format!("{INCIDENT_KO}{}", super::identity_story_ko(&s.detail)),
                ));
            }
            continue;
        }
        let rule = rule_of(s);
        let who = if strikes_the_tenant(s, &rule) { String::new() } else { s.actor_id.trim().to_ascii_lowercase() };
        reached.entry(rule.clone()).or_default().insert(s.actor_id.as_str());
        let best = gravest.entry((who, rule)).or_insert(s);
        if s.anomaly_score_x100 > best.anomaly_score_x100 {
            *best = s;
        }
    }
    for ((who, rule), s) in gravest {
        let critical = s.anomaly_score_x100 >= CRITICAL_SCORE && s.kind != ActivitySignalKind::DeniedProbeAttempt;
        let n = reached.get(&rule).map_or(1, BTreeSet::len);
        let (more_en, more_ko) = if who.is_empty() && n > 1 {
            (format!("{MORE_START}{} more in the same wave)", n - 1), format!(" (같은 흐름에서 {}건 더 있음)", n - 1))
        } else {
            (String::new(), String::new())
        };
        out.push(finding(
            snapshot, s, if critical { AttackPathSeverity::Critical } else { AttackPathSeverity::High },
            format!("{RULE_PREFIX}{}{rule}", if who.is_empty() { "tenant:" } else { "" }),
            u16::try_from((s.anomaly_score_x100 / 8).min(95)).unwrap_or(95),
            format!("ACCOUNT RISK: {}{more_en}", s.detail),
            format!("[계정 위험] {}{more_ko}", s.detail),
        ));
    }
}

fn finding(
    snapshot: &SubscriptionSecuritySnapshot, s: &SecurityActivitySignal, severity: AttackPathSeverity, target: String,
    blast_radius_score: u16, summary_en: String, summary_ko: String,
) -> AttackPathFinding {
    build_finding(snapshot, FindingSpec {
        signature_id: "AP-12",
        severity,
        confidence_bps: if severity == AttackPathSeverity::Critical { 9600 } else { 8700 },
        is_active_attack_chain: true,
        is_canary_tripwire: false,
        hop_node_ids: vec![s.actor_id.clone(), target],
        hop_relations: vec![SecurityRelation::ModifiedBy],
        mitre_techniques: &["T1078.004", "T1098"],
        blast_radius_score,
        choke_point_node_id: s.actor_id.clone(),
        recommended_action_type: default_action_for_signature("AP-12", None),
        summary_en,
        summary_ko,
    })
}

pub(super) fn is_finding(f: &AttackPathFinding) -> bool {
    f.target_crown_jewel_id.starts_with(RULE_PREFIX) || f.target_crown_jewel_id.starts_with(IDENTITY_INCIDENT_NODE_PREFIX)
}

/// `told` holds the accounts this poll already spoke of. Findings arrive the gravest first.
pub(super) fn notification(
    snapshot: &SubscriptionSecuritySnapshot, f: &AttackPathFinding, told: &mut BTreeSet<String>,
) -> SecurityAlertNotification {
    let incident = f.target_crown_jewel_id.starts_with(IDENTITY_INCIDENT_NODE_PREFIX);
    let tenant = f.target_crown_jewel_id.starts_with("entra:rule:tenant:");
    let actor = f.entry_node_id.trim().to_ascii_lowercase();
    // The tenant is the same for every subscription, so its alert has one key for all of them.
    let source = if incident {
        format!("{}|{}", f.target_crown_jewel_id, f.blast_radius_score)
    } else if tenant {
        f.target_crown_jewel_id.clone()
    } else {
        format!("{}|{actor}", f.target_crown_jewel_id)
    };
    let dedup_key = format!("{ACCOUNT_ALERT_KEY_PREFIX}{:016x}", canonical_digest_fnv1a64(source.as_bytes()));
    // A setting that nobody changes is no news every day.
    let is_setting = f.target_crown_jewel_id.contains(":wave1-");
    let quiet_for = if tenant { 6 * HOUR } else if is_setting { STANDING_QUIET_MS } else { 24 * HOUR };
    let known = snapshot
        .active_incident_states
        .get(&dedup_key)
        .is_some_and(|st| snapshot.observed_at_ms.saturating_sub(st.last_emitted_at_ms) < quiet_for && st.last_severity <= f.severity);
    let group = if tenant { String::from("tenant") } else { actor };
    let suppressed_by_cooldown = known || (!incident && told.contains(&group));
    if !suppressed_by_cooldown {
        told.insert(group);
    }
    let told_words = if incident {
        let story = |text: &str, start: &str| String::from(text.strip_prefix(start).unwrap_or(text).trim_end_matches('.'));
        words_of_account_attack(&f.entry_node_id, (&story(&f.summary_ko, INCIDENT_KO), &story(&f.summary_en, INCIDENT_EN)))
    } else {
        let rule = f.target_crown_jewel_id.trim_start_matches(RULE_PREFIX).trim_start_matches("tenant:");
        let more = f.summary_en.split_once(MORE_START).and_then(|(_, tail)| tail.split(' ').next()?.parse().ok()).unwrap_or(0);
        words_of_account(rule, &f.entry_node_id, &f.summary_en, more)
    };
    let AlertWords { title_ko, title_en, body_ko, body_en } = marked(
        &format!("[FDAI {}][{}]", f.severity.label(), f.signature_id),
        told_words.unwrap_or(AlertWords { title_ko: String::from("계정의 위험한 활동"), title_en: String::from("Risky activity of an account"), body_ko: f.summary_ko.clone(), body_en: f.summary_en.clone() }),
    );
    SecurityAlertNotification {
        alert_id: format!("sec-alert-{}-{:016x}", &dedup_key[ACCOUNT_ALERT_KEY_PREFIX.len()..], f.evidence_digest_fnv1a),
        route_name: String::from(super::ROUTE_ATTACK_PATH_ALERT),
        trust_tier: String::from(super::TRUST_TIER_A2_OPERATIONAL_ALERT),
        severity: f.severity,
        dedup_key,
        suppressed_by_cooldown,
        suppressed_by_exemption: false,
        held_by_change_window: false,
        should_deliver_now: !suppressed_by_cooldown,
        requires_hil_approval: true,
        autonomy_mode: String::from(super::SHADOW_AUTONOMY_MODE),
        title_en,
        title_ko,
        body_en,
        body_ko,
        attack_path_ids: vec![f.finding_id.clone()],
        top_choke_points: vec![f.choke_point_node_id.clone()],
        proposed_action_types: vec![f.recommended_action_type.clone()],
        evidence_digest_fnv1a: f.evidence_digest_fnv1a,
    }
}
