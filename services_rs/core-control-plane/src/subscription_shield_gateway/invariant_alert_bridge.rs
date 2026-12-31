// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invariant (`INV-01..INV-11`) & Discovery (`first_seen_novelty`, `silent_disappearance`,
//! `correlate_multilayer_weak_signals`) Immediate Admin Alert Bridge + Active-Incident State
//! Tracker + Generalized Cloud Anomaly Ontology Hint Builder.
//!
//! Ensures Zero-Day invariant violations are promoted directly to first-class
//! `SecurityAlertNotification` items gated by `alert_state_delta_gate` (0s first/escalation
//! delivery, 60..300s identical-repeat coalescing in 5s polling, Fail-Closed Change Window,
//! Shadow-mode HIL boundary).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::{
    AttackPathFinding,
    ActiveIncidentAlertState, ActivitySignalKind, AttackPathSeverity, RollingProvisioningVelocity,
    SecurityAlertNotification, SubscriptionSecuritySnapshot,
};
use fdai_contracts::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};
use fdai_domain_core::alert_words::{gap_of, marked, others_of, words, AlertWords, Told};
use fdai_domain_core::subscription_security_shield::{
    alert_state_delta_gate, correlate_multilayer_weak_signals, detect_silent_disappearance,
    evaluate_first_seen_novelty, is_off_hours_local, posture_gap, ActivityFiveTuple, InvariantViolationRecord,
    SensorHeartbeatObservation, WeakSignalEvent, ACCOUNT_ALERT_KEY_PREFIX, STANDING_QUIET_MS, ROUTE_ATTACK_PATH_ALERT, SHADOW_AUTONOMY_MODE,
    TRUST_TIER_A2_OPERATIONAL_ALERT,
};

pub(super) const ROLLING_PROVISION_WINDOW_MS: i64 = 3_600_000;
pub(super) const MAX_ROLLING_PROVISION_EVENTS_PER_SUB: usize = 2_048;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct RollingProvisionEvent {
    pub(super) signal_id: String,
    pub(super) event_time_ms: i64,
    pub(super) is_account_create: bool,
    pub(super) is_deployment_create: bool,
    pub(super) account_key: String,
    pub(super) capacity: u64,
    pub(super) off_hours: bool,
}

fn parse_capacity_from_detail(detail: &str) -> u64 {
    detail
        .split("cap=")
        .nth(1)
        .and_then(|tail| tail.split([',', ')', ' ']).next())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn extract_account_key(target_node_id: &str) -> String {
    let parts: Vec<&str> = target_node_id.split('/').collect();
    for i in 0..parts.len().saturating_sub(2) {
        if parts[i].eq_ignore_ascii_case("microsoft.cognitiveservices")
            && parts[i + 1].eq_ignore_ascii_case("accounts")
        {
            let acct = parts[i + 2].trim();
            if !acct.is_empty() {
                return acct.to_ascii_lowercase();
            }
        }
    }
    target_node_id.trim().to_ascii_lowercase()
}

/// Records AI provisioning signals into a bounded 1-hour sliding ledger window and returns the
/// aggregated subscription-wide `RollingProvisioningVelocity` (catching multi-wave, slow-drip,
/// and multi-actor account sprawl across 5-second polls).
pub(super) fn update_and_summarize_rolling_provisioning(
    window: &mut VecDeque<RollingProvisionEvent>,
    snapshot: &SubscriptionSecuritySnapshot,
) -> RollingProvisioningVelocity {
    let cutoff = snapshot
        .observed_at_ms
        .saturating_sub(ROLLING_PROVISION_WINDOW_MS);
    while let Some(front) = window.front() {
        if front.event_time_ms < cutoff {
            window.pop_front();
        } else {
            break;
        }
    }

    for sig in &snapshot.activity_signals {
        let is_acct = sig.kind == ActivitySignalKind::UnapprovedAiResourceCreated;
        let is_dep = sig.kind == ActivitySignalKind::UnauthorizedModelDeploymentBurst;
        if !is_acct && !is_dep {
            continue;
        }
        if window.iter().any(|e| e.signal_id == sig.signal_id) {
            continue;
        }
        if window.len() >= MAX_ROLLING_PROVISION_EVENTS_PER_SUB {
            window.pop_front();
        }
        let ts = if sig.event_time_ms > 0 {
            sig.event_time_ms
        } else {
            snapshot.observed_at_ms
        };
        window.push_back(RollingProvisionEvent {
            signal_id: sig.signal_id.clone(),
            event_time_ms: ts,
            is_account_create: is_acct,
            is_deployment_create: is_dep,
            account_key: extract_account_key(&sig.target_node_id),
            capacity: parse_capacity_from_detail(&sig.detail),
            off_hours: is_off_hours_local(ts, &snapshot.off_hours_policy),
        });
    }

    let mut distinct_accounts: BTreeSet<&str> = BTreeSet::new();
    let mut ai_account_creates_1h = 0_usize;
    let mut ai_deployment_creates_1h = 0_usize;
    let mut aggregate_ai_capacity_1h = 0_u64;
    let mut off_hours_creates_1h = 0_usize;

    for ev in window.iter() {
        if ev.event_time_ms < cutoff {
            continue;
        }
        if ev.is_account_create {
            ai_account_creates_1h += 1;
        }
        if ev.is_deployment_create {
            ai_deployment_creates_1h += 1;
        }
        if !ev.account_key.is_empty() {
            distinct_accounts.insert(ev.account_key.as_str());
        }
        aggregate_ai_capacity_1h = aggregate_ai_capacity_1h.saturating_add(ev.capacity);
        if ev.off_hours {
            off_hours_creates_1h += 1;
        }
    }

    RollingProvisioningVelocity {
        ai_account_creates_1h: ai_account_creates_1h
            .max(snapshot.rolling_provisioning_velocity.ai_account_creates_1h),
        ai_deployment_creates_1h: ai_deployment_creates_1h
            .max(snapshot.rolling_provisioning_velocity.ai_deployment_creates_1h),
        distinct_ai_accounts_1h: distinct_accounts
            .len()
            .max(snapshot.rolling_provisioning_velocity.distinct_ai_accounts_1h),
        aggregate_ai_capacity_1h: aggregate_ai_capacity_1h
            .max(snapshot.rolling_provisioning_velocity.aggregate_ai_capacity_1h),
        off_hours_creates_1h: off_hours_creates_1h
            .max(snapshot.rolling_provisioning_velocity.off_hours_creates_1h),
    }
}
use fdai_domain_core::unified_vuln_ontology_causality::CloudAnomalyAbuseHint;

fn layer_for_signal_kind(kind: ActivitySignalKind) -> &'static str {
    match kind {
        ActivitySignalKind::UnapprovedAiResourceCreated
        | ActivitySignalKind::UnauthorizedModelDeploymentBurst
        | ActivitySignalKind::HighCostResourceProvisioned
        | ActivitySignalKind::RareRegionDeployment
        | ActivitySignalKind::OffHoursMassProvisioningBurst
        | ActivitySignalKind::PublicAccessEnabled => "control_plane",
        ActivitySignalKind::AiEndpointUsageSpike
        | ActivitySignalKind::DataPlaneConsumptionSurge
        | ActivitySignalKind::AnomalousOutboundExfiltration
        | ActivitySignalKind::KeyVaultMassSecretRead
        | ActivitySignalKind::DiskSnapshotCreated
        | ActivitySignalKind::DiskSnapshotSasExported
        | ActivitySignalKind::DiskImageOrGalleryExported => "data_plane",
        ActivitySignalKind::RbacEscalation | ActivitySignalKind::StealthPersistenceMutated => {
            "identity"
        }
        ActivitySignalKind::PolicyAssignmentDeleted
        | ActivitySignalKind::ResourceLockDeleted
        | ActivitySignalKind::PolicyExemptionOrBypassRegistered
        | ActivitySignalKind::QuotaIncreaseRequested
        | ActivitySignalKind::GuardrailOrResourceDeleted
        | ActivitySignalKind::LogQuotaExhausted => "governance",
        ActivitySignalKind::SuspiciousPromptInjectionAttempt
        | ActivitySignalKind::AutonomousAgentRecursionBurst
        | ActivitySignalKind::UnsignedImageDeployed
        | ActivitySignalKind::CanaryHoneytokenTouched
        | ActivitySignalKind::PolymorphicExecutionDrift
        | ActivitySignalKind::TaintedIndirectExfilAttempt => "agent_runtime",
        ActivitySignalKind::DeniedProbeAttempt => "recon",
        ActivitySignalKind::BackupOrRecoveryNeutralized
        | ActivitySignalKind::CloudCmkOrCryptoTampered => "recovery_crypto",
        ActivitySignalKind::MassDataWriteOrEncryptBurst
        | ActivitySignalKind::AgenticPiiHarvestCadence => "data_plane",
    }
}

fn recommended_action_for_invariant(inv_id: &str) -> &'static str {
    match inv_id {
        "INV-01" => "remediate.disable-public-access",
        "INV-02" => "remediate.enable-purge-protection",
        "INV-03" => "remediate.enable-rbac",
        "INV-04" | "INV-10" => "remediate.azure-policy-managed",
        "INV-05" => "remediate.restrict-network-access",
        _ => "tool.file-security-followup",
    }
}

fn severity_for_score(score: u16) -> AttackPathSeverity {
    if score >= 90 {
        AttackPathSeverity::Critical
    } else if score >= 75 {
        AttackPathSeverity::High
    } else {
        AttackPathSeverity::Medium
    }
}

fn digest_hex(pairs: &[(&str, &str)]) -> u64 {
    let bytes = canonical_kv_jcs_bytes(pairs);
    canonical_digest_fnv1a64(&bytes)
}

fn primary_actor_and_target(snapshot: &SubscriptionSecuritySnapshot) -> (String, String, String) {
    if let Some(sig) = snapshot
        .activity_signals
        .iter()
        .max_by_key(|s| s.anomaly_score_x100)
    {
        let rg = snapshot
            .nodes
            .iter()
            .find(|n| n.node_id.eq_ignore_ascii_case(&sig.target_node_id))
            .map(|n| n.resource_group.clone())
            .unwrap_or_default();
        return (sig.actor_id.clone(), sig.target_node_id.clone(), rg);
    }
    if let Some(node) = snapshot.nodes.first() {
        return (
            String::from("subscription-posture"),
            node.node_id.clone(),
            node.resource_group.clone(),
        );
    }
    (
        String::from("subscription-posture"),
        snapshot.subscription_id.clone(),
        String::new(),
    )
}

/// The words of an alert. The marks stay in both languages, because the rule switches read them.
pub(super) fn told(marks: &str, gap: &str, target: &str, actor: &str, others: usize) -> AlertWords {
    let words = words(&Told { gap, target, actor, others, ..Told::default() });
    let unknown = || AlertWords {
        title_ko: String::from("보안 점검에서 문제 발견"),
        title_en: String::from("A security check found a problem"),
        body_ko: String::from("대상 리소스의 상태와 최근 변경을 확인하세요."),
        body_en: String::from("Check the state and the latest changes of the resource."),
    };
    marked(marks, words.unwrap_or_else(unknown))
}

/// Converts violated `INV-01..INV-11` records AND multilayer weak-signal chains into first-class
/// bilingual `SecurityAlertNotification` items gated by `alert_state_delta_gate`.
pub(super) fn build_invariant_and_discovery_notifications(
    snapshot: &SubscriptionSecuritySnapshot,
    invariants: &[InvariantViolationRecord],
    novelty_observations: &[(ActivityFiveTuple, BTreeSet<ActivityFiveTuple>)],
    sensor_heartbeats: &[SensorHeartbeatObservation],
) -> Vec<SecurityAlertNotification> {
    let mut alerts = Vec::new();
    let (primary_actor, primary_target, primary_rg) = primary_actor_and_target(snapshot);

    // 1. Direct INV-01..INV-11 invariant violation alerts
    for inv in invariants.iter().filter(|r| r.violated) {
        let sev = severity_for_score(inv.severity_score);
        // An unprotected resource has nothing to do with the loudest act of the moment.
        let (primary_actor, primary_target, primary_rg) = match posture_gap(snapshot, &inv.invariant_id) {
            Some(gap) if gap.actor.is_empty() => (String::from("subscription-posture"), gap.target, gap.resource_group),
            Some(gap) => (gap.actor, gap.target, gap.resource_group),
            None => (primary_actor.clone(), primary_target.clone(), primary_rg.clone()),
        };
        let is_zero_day_active = matches!(
            inv.invariant_id.as_str(),
            "INV-06"
                | "INV-07"
                | "INV-08"
                | "INV-09"
                | "INV-10"
                | "INV-11"
                | "INV-12"
                | "INV-13"
                | "INV-14"
                | "INV-15"
        );
        let d_digest = digest_hex(&[
            ("invariant", inv.invariant_id.as_str()),
            ("subscription", snapshot.subscription_id.as_str()),
            ("target", primary_target.as_str()),
        ]);
        let dedup_key = format!("inv:{}:{d_digest:016x}", inv.invariant_id);
        let gate = alert_state_delta_gate(
            snapshot,
            &inv.invariant_id,
            &dedup_key,
            &primary_target,
            &primary_rg,
            &primary_actor,
            sev,
            inv.severity_score,
            is_zero_day_active,
            false,
        );
        let action = recommended_action_for_invariant(&inv.invariant_id);
        let alert_digest = digest_hex(&[
            ("dedup_key", dedup_key.as_str()),
            ("evidence", inv.evidence_summary.as_str()),
            ("route", ROUTE_ATTACK_PATH_ALERT),
        ]);
        let AlertWords { title_ko, title_en, body_ko, body_en } = told(
            &format!("[FDAI {}][{}]", sev.label(), inv.invariant_id),
            gap_of(&inv.invariant_id, &inv.evidence_summary),
            &primary_target,
            &primary_actor,
            others_of(&inv.evidence_summary),
        );
        alerts.push(SecurityAlertNotification {
            alert_id: format!("inv-alert-{alert_digest:016x}"),
            route_name: String::from(ROUTE_ATTACK_PATH_ALERT),
            trust_tier: String::from(TRUST_TIER_A2_OPERATIONAL_ALERT),
            severity: sev,
            dedup_key,
            suppressed_by_cooldown: gate.suppressed_by_cooldown,
            suppressed_by_exemption: gate.suppressed_by_exemption,
            held_by_change_window: gate.held_by_change_window,
            should_deliver_now: gate.should_deliver_now,
            requires_hil_approval: true,
            autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
            title_en,
            title_ko,
            body_en,
            body_ko,
            attack_path_ids: vec![format!("{}-{}", inv.invariant_id, snapshot.subscription_id)],
            top_choke_points: vec![primary_target.clone()],
            proposed_action_types: vec![String::from(action)],
            evidence_digest_fnv1a: alert_digest,
        });
    }

    // 2. Auto-correlate multi-layer weak signals across control/data/identity/governance/agent layers
    let weak_events: Vec<WeakSignalEvent> = snapshot
        .activity_signals
        .iter()
        .map(|s| WeakSignalEvent {
            layer: String::from(layer_for_signal_kind(s.kind)),
            actor_id: s.actor_id.clone(),
            target_id: s.target_node_id.clone(),
            event_time_ms: s.event_time_ms,
            risk_points: u16::try_from((s.anomaly_score_x100 / 4).clamp(25, 180)).unwrap_or(180),
            description: s.detail.clone(),
        })
        .collect();
    for chain in correlate_multilayer_weak_signals(&weak_events, snapshot.correlation_window_ms, 150) {
        let d_digest = digest_hex(&[
            ("actor", chain.actor_id.as_str()),
            ("kind", "multilayer_weak_signal"),
            ("subscription", snapshot.subscription_id.as_str()),
        ]);
        let dedup_key = format!("inv:MULTILAYER:{d_digest:016x}");
        let gate = alert_state_delta_gate(
            snapshot,
            "INV-06",
            &dedup_key,
            &primary_target,
            &primary_rg,
            &chain.actor_id,
            AttackPathSeverity::Critical,
            chain.cumulative_risk.min(100),
            true,
            false,
        );
        let AlertWords { title_ko, title_en, body_ko, body_en } = told("[FDAI CRITICAL][MULTILAYER-CHAIN]", "linked_acts", "", &chain.actor_id, 0);
        alerts.push(SecurityAlertNotification {
            alert_id: format!("mlws-alert-{d_digest:016x}"),
            route_name: String::from(ROUTE_ATTACK_PATH_ALERT),
            trust_tier: String::from(TRUST_TIER_A2_OPERATIONAL_ALERT),
            severity: AttackPathSeverity::Critical,
            dedup_key,
            suppressed_by_cooldown: gate.suppressed_by_cooldown,
            suppressed_by_exemption: gate.suppressed_by_exemption,
            held_by_change_window: gate.held_by_change_window,
            should_deliver_now: gate.should_deliver_now,
            requires_hil_approval: true,
            autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
            title_en,
            title_ko,
            body_en,
            body_ko,
            attack_path_ids: vec![format!("MULTILAYER-{}", chain.actor_id)],
            top_choke_points: vec![primary_target.clone()],
            proposed_action_types: vec![String::from("tool.file-security-followup")],
            evidence_digest_fnv1a: d_digest,
        });
    }

    // 3. First-seen 5-tuple novelty detections (`evaluate_first_seen_novelty`)
    for (observed, baseline) in novelty_observations {
        let eval = evaluate_first_seen_novelty(observed, baseline);
        if eval.is_first_seen && eval.novelty_risk_score >= 80 {
            let d_digest = digest_hex(&[
                ("actor", observed.actor_id.as_str()),
                ("action", observed.action.as_str()),
                ("kind", "first_seen_novelty"),
                ("subscription", snapshot.subscription_id.as_str()),
            ]);
            let dedup_key = format!("inv:NOVELTY:{d_digest:016x}");
            let gate = alert_state_delta_gate(
                snapshot,
                "INV-09",
                &dedup_key,
                &observed.resource_group,
                &observed.resource_group,
                &observed.actor_id,
                AttackPathSeverity::High,
                eval.novelty_risk_score,
                true,
                false,
            );
            let AlertWords { title_ko, title_en, body_ko, body_en } = told("[FDAI HIGH][INV-09][NOVELTY]", "new_account", &observed.resource_group, &observed.actor_id, 0);
            alerts.push(SecurityAlertNotification {
                alert_id: format!("nov-alert-{d_digest:016x}"),
                route_name: String::from(ROUTE_ATTACK_PATH_ALERT),
                trust_tier: String::from(TRUST_TIER_A2_OPERATIONAL_ALERT),
                severity: AttackPathSeverity::High,
                dedup_key,
                suppressed_by_cooldown: gate.suppressed_by_cooldown,
                suppressed_by_exemption: gate.suppressed_by_exemption,
                held_by_change_window: gate.held_by_change_window,
                should_deliver_now: gate.should_deliver_now,
                requires_hil_approval: true,
                autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
                title_en,
                title_ko,
                body_en,
                body_ko,
                attack_path_ids: vec![format!("NOVELTY-{}", observed.actor_id)],
                // Joins the message about the resource that this account touched.
                top_choke_points: vec![observed.actor_id.clone()],
                proposed_action_types: vec![String::from("tool.file-security-followup")],
                evidence_digest_fnv1a: d_digest,
            });
        }
    }

    // 4. Silent disappearance / heartbeat loss detections (`detect_silent_disappearance`)
    for silent in detect_silent_disappearance(sensor_heartbeats, snapshot.observed_at_ms) {
        let d_digest = digest_hex(&[
            ("kind", "silent_disappearance"),
            ("sensor", silent.sensor_id.as_str()),
            ("subscription", snapshot.subscription_id.as_str()),
        ]);
        let dedup_key = format!("inv:SILENT:{d_digest:016x}");
        let gate = alert_state_delta_gate(
            snapshot,
            "INV-10",
            &dedup_key,
            &silent.sensor_id,
            &primary_rg,
            &silent.sensor_id,
            AttackPathSeverity::Critical,
            98,
            true,
            false,
        );
        let AlertWords { title_ko, title_en, body_ko, body_en } = told("[FDAI CRITICAL][INV-04/10][SILENT-LOSS]", "watch_silent", if silent.sensor_id.starts_with("/subscriptions/") { &silent.sensor_id } else { "subscription" }, "", 0);
        alerts.push(SecurityAlertNotification {
            alert_id: format!("silent-alert-{d_digest:016x}"),
            route_name: String::from(ROUTE_ATTACK_PATH_ALERT),
            trust_tier: String::from(TRUST_TIER_A2_OPERATIONAL_ALERT),
            severity: AttackPathSeverity::Critical,
            dedup_key,
            suppressed_by_cooldown: gate.suppressed_by_cooldown,
            suppressed_by_exemption: gate.suppressed_by_exemption,
            held_by_change_window: gate.held_by_change_window,
            should_deliver_now: gate.should_deliver_now,
            requires_hil_approval: true,
            autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
            title_en,
            title_ko,
            body_en,
            body_ko,
            attack_path_ids: vec![format!("SILENT-{}", silent.sensor_id)],
            top_choke_points: vec![silent.sensor_id],
            proposed_action_types: vec![String::from("remediate.enable-diagnostic-settings")],
            evidence_digest_fnv1a: d_digest,
        });
    }

    alerts
}

/// Drops the state of Critical/High incidents that the latest evaluation no longer finds.
pub(super) fn forget_ended_incidents(
    state_map: &mut BTreeMap<String, ActiveIncidentAlertState>,
    notifications: &[SecurityAlertNotification],
) {
    let still_active: BTreeSet<&str> = notifications.iter().map(|n| n.dedup_key.as_str()).collect();
    state_map.retain(|key, st| {
        !matches!(st.last_severity, AttackPathSeverity::Critical | AttackPathSeverity::High)
            || still_active.contains(key.as_str())
            // An account is not safe again because its log lines left the read window.
            || key.starts_with(ACCOUNT_ALERT_KEY_PREFIX)
    });
}

/// Updates `active_incident_states` in the gateway ledger after alert evaluation so rapid 5s
/// polling tracks delivered timestamps, severity/blast escalation, known actors, and coalescing.
pub(super) fn record_active_incident_states(
    state_map: &mut BTreeMap<String, ActiveIncidentAlertState>,
    notifications: &[SecurityAlertNotification],
    findings: &[AttackPathFinding],
    observed_at_ms: i64,
    actor_hint: &str,
    max_entries: usize,
) {
    state_map.retain(|k, st| {
        !k.starts_with(ACCOUNT_ALERT_KEY_PREFIX) || observed_at_ms.saturating_sub(st.last_emitted_at_ms) < STANDING_QUIET_MS
    });
    // Something that happens, in contrast to a setting.
    let in_progress: BTreeSet<&str> = findings.iter().filter(|f| f.is_active_attack_chain || f.is_canary_tripwire).map(|f| f.finding_id.as_str()).collect();
    for alert in notifications {
        let on_account = alert.dedup_key.starts_with(ACCOUNT_ALERT_KEY_PREFIX);
        // A lesser finding told together with a graver one of the same account counts as told.
        let told_along = on_account && !state_map.contains_key(&alert.dedup_key);
        let is_active_key = on_account
            || alert.dedup_key.starts_with("inv:")
            || alert.attack_path_ids.iter().any(|id| in_progress.contains(id.as_str()));
        if !is_active_key {
            continue;
        }
        let blast_est = match alert.severity {
            AttackPathSeverity::Critical => 96,
            AttackPathSeverity::High => 85,
            AttackPathSeverity::Medium => 60,
            AttackPathSeverity::Low => 30,
        };
        if alert.should_deliver_now || told_along {
            if state_map.len() >= max_entries.max(1) && !state_map.contains_key(&alert.dedup_key) {
                if let Some(oldest_k) = state_map
                    .iter()
                    .min_by_key(|(_, st)| st.last_emitted_at_ms)
                    .map(|(k, _)| k.clone())
                {
                    state_map.remove(&oldest_k);
                }
            }
            let entry = state_map
                .entry(alert.dedup_key.clone())
                .or_insert_with(|| ActiveIncidentAlertState {
                    last_emitted_at_ms: observed_at_ms,
                    last_severity: alert.severity,
                    last_blast_radius: blast_est,
                    known_actors: Vec::new(),
                    coalesced_count: 0,
                });
            entry.last_emitted_at_ms = observed_at_ms;
            entry.last_severity = alert.severity;
            entry.last_blast_radius = entry.last_blast_radius.max(blast_est);
            entry.coalesced_count = 0;
            let trimmed = actor_hint.trim();
            if !trimmed.is_empty()
                && !entry
                    .known_actors
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(trimmed))
            {
                entry.known_actors.push(String::from(trimmed));
            }
        } else if alert.suppressed_by_cooldown {
            if let Some(entry) = state_map.get_mut(&alert.dedup_key) {
                entry.coalesced_count = entry.coalesced_count.saturating_add(1);
            }
        }
    }
}

/// Builds generalized `CloudAnomalyAbuseHint`s for Pearl Rung-3 ontology distillation from any
/// violated `INV-07..INV-11` invariant.
pub(super) fn build_cloud_anomaly_hints(
    snapshot: &SubscriptionSecuritySnapshot,
    invariants: &[InvariantViolationRecord],
) -> Vec<CloudAnomalyAbuseHint> {
    let (actor_id, target_resource_id, _) = primary_actor_and_target(snapshot);
    let max_z = snapshot
        .activity_signals
        .iter()
        .map(|s| f64::from(s.anomaly_score_x100) / 100.0)
        .fold(0.0_f64, f64::max);
    let total_cost = snapshot
        .nodes
        .iter()
        .fold(0_u64, |acc, n| acc.saturating_add(n.estimated_hourly_cost_cents));

    let mut hints = Vec::new();
    for inv in invariants.iter().filter(|r| r.violated) {
        let (axis, mitre) = match inv.invariant_id.as_str() {
            "INV-07" => ("cost_velocity", "T1496"),
            "INV-08" => ("consumption_surge", "AML.T0048"),
            "INV-09" => ("stealth_persistence", "T1535/T1098.001"),
            "INV-10" => ("governance_bypass", "T1562.001"),
            "INV-11" => ("agent_recursion", "AML.T0103"),
            "INV-12" => ("breakout_phase_transition", "T1110/T1190"),
            "INV-13" => ("agentic_ransomware", "T1486/T1490"),
            "INV-14" => ("polymorphic_drift", "T1027/T1530"),
            "INV-15" => ("tainted_two_hop_exfil", "AML.T0051.001"),
            _ => continue,
        };
        hints.push(CloudAnomalyAbuseHint {
            anomaly_axis: String::from(axis),
            invariant_id: inv.invariant_id.clone(),
            actor_id: actor_id.clone(),
            target_resource_id: target_resource_id.clone(),
            usage_z_score: max_z,
            estimated_hourly_cost_cents: total_cost,
            mitre_technique: String::from(mitre),
        });
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::{evaluate_and_record, SubscriptionShieldGatewayState};
    use fdai_contracts::subscription_security::{
        ActiveChangeWindow, SecurityActivitySignal, SecurityNode, SecurityNodeKind,
        DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS,
    };

    #[test]
    fn a_missing_protection_names_its_resource_and_not_the_loudest_act() {
        let now = 1_750_000_000_000_i64;
        let make_snap = |score: u32, act_on: &str| {
            let mut snap = SubscriptionSecuritySnapshot::new("sub-bridge-gap", now);
            let node = |id: &str| SecurityNode::hardened_default(id, SecurityNodeKind::KeyVault, "Microsoft.KeyVault/vaults", "rg-a", id);
            let mut open = node("kv-open");
            open.purge_protection_enabled = false;
            snap.nodes = vec![node("kv-safe"), open];
            snap.activity_signals = vec![SecurityActivitySignal {
                signal_id: String::from("sig-1"),
                event_time_ms: now,
                actor_id: String::from("someone"),
                target_node_id: String::from(act_on),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: score,
                detail: String::from("denied"),
            }];
            snap
        };
        let of = |snap: &SubscriptionSecuritySnapshot| {
            let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-bridge-gap")));
            let result = evaluate_and_record(&state, snap.clone(), None).expect("eval");
            let found = result.assessment.notifications.into_iter().find(|n| n.title_en.contains("[INV-02]"));
            found.map(|n| (n.top_choke_points, n.dedup_key, n.body_en.contains("someone"))).expect("INV-02 is told")
        };
        let (first, second) = (of(&make_snap(160, "job-a")), of(&make_snap(200, "job-b")));
        assert_eq!(first, second, "another act is no other gap");
        assert_eq!((first.0, first.2), (vec![String::from("kv-open")], false));
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-bridge-gap")));
        let told = |act_on: &str| {
            let result = evaluate_and_record(&state, make_snap(160, act_on), None).expect("eval");
            let of = |code: &str| result.assessment.notifications.iter().find(|n| n.title_en.contains(code)).map(|n| (n.severity, n.title_ko.clone(), n.body_ko.clone()));
            (of("[INV-02]").expect("INV-02"), of("[AP-02]").expect("AP-02"))
        };
        let (invariant, rule) = told("job-a");
        assert_eq!((invariant.0, rule.0), (AttackPathSeverity::High, AttackPathSeverity::High), "the same setting, the same severity");
        assert_eq!(invariant.1, "[FDAI HIGH][INV-02] Key Vault 영구 삭제 방지 꺼짐: kv-open");
        assert_eq!((rule.1.replace("AP-02", "INV-02"), rule.2), (invariant.1, invariant.2));
        let (invariant, rule) = told("kv-open");
        assert_eq!((invariant.0, rule.0), (AttackPathSeverity::Critical, AttackPathSeverity::Critical), "someone acts on it");
    }

    #[test]
    fn inv07_to_11_bridge_delivers_immediately_coalesces_5s_repeats_escalates_on_new_actor_and_ignores_change_window() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-bridge-test")));
        let t0 = 1_750_000_000_000_i64;

        let make_snap = |ts: i64, actor: &str, extra_cost: u64| {
            let mut snap = SubscriptionSecuritySnapshot::new("sub-bridge-01", ts);
            snap.active_incident_coalesce_seconds = DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS;
            snap.allowed_regions = vec![String::from("koreacentral")];
            // Disguised attack inside an active change window -> MUST NOT be suppressed!
            snap.active_change_window = Some(ActiveChangeWindow {
                window_id: String::from("cw-disguise"),
                scoped_resource_groups: vec![String::from("rg-prod")],
                starts_at_ms: ts - 60_000,
                ends_at_ms: ts + 60_000,
            });
            let mut gpu = SecurityNode::hardened_default(
                "vm-h100-01",
                SecurityNodeKind::ComputeWorkload,
                "Microsoft.Compute/virtualMachines",
                "rg-prod",
                "vm-h100-01",
            );
            gpu.location = String::from("brazilsouth");
            gpu.sku_tier = String::from("Standard_ND96isr_H100_v5");
            gpu.estimated_hourly_cost_cents = 980_000 + extra_cost;
            snap.nodes.push(gpu);
            snap.activity_signals = vec![
                SecurityActivitySignal {
                    signal_id: format!("sig-cost-{ts}"),
                    event_time_ms: ts - 2_000,
                    actor_id: String::from(actor),
                    target_node_id: String::from("vm-h100-01"),
                    kind: ActivitySignalKind::HighCostResourceProvisioned,
                    anomaly_score_x100: 480,
                    detail: String::from("H100 GPU provisioned in rare region"),
                },
                SecurityActivitySignal {
                    signal_id: format!("sig-dp-{ts}"),
                    event_time_ms: ts - 1_000,
                    actor_id: String::from(actor),
                    target_node_id: String::from("vm-h100-01"),
                    kind: ActivitySignalKind::DataPlaneConsumptionSurge,
                    anomaly_score_x100: 470,
                    detail: String::from("GPUUtilization z=4.70"),
                },
                SecurityActivitySignal {
                    signal_id: format!("sig-ex-{ts}"),
                    event_time_ms: ts - 1_500,
                    actor_id: String::from(actor),
                    target_node_id: String::from("vm-h100-01"),
                    kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                    anomaly_score_x100: 490,
                    detail: String::from("policyExemptions/write"),
                },
            ];
            snap
        };

        // Poll #1 (t = 0s): MUST deliver immediately despite active change window!
        let r1 = evaluate_and_record(&state, make_snap(t0, "spn-rogue-1", 0), None)
            .expect("eval 1");
        assert!(r1.invariant_violations_count >= 4);
        let delivered_1: Vec<_> = r1
            .assessment
            .notifications
            .iter()
            .filter(|n| n.should_deliver_now)
            .collect();
        assert!(
            delivered_1.iter().any(|n| n.title_en.contains("[INV-07]")),
            "INV-07 must deliver immediately"
        );
        assert!(
            delivered_1.iter().any(|n| n.title_en.contains("[INV-09]")),
            "INV-09 must deliver immediately"
        );
        assert!(
            delivered_1.iter().any(|n| n.title_en.contains("[INV-10]")),
            "INV-10 must deliver immediately"
        );
        assert!(
            delivered_1.iter().any(|n| n.title_en.contains("[MULTILAYER-CHAIN]")),
            "multilayer weak-signal chain must deliver immediately"
        );
        assert!(delivered_1
            .iter()
            .all(|n| !n.held_by_change_window && n.requires_hil_approval && n.autonomy_mode == "shadow"));

        // Poll #2 (t = +5s, identical actor & state): MUST coalesce -> 0 alert storm!
        let r2 = evaluate_and_record(&state, make_snap(t0 + 5_000, "spn-rogue-1", 0), None)
            .expect("eval 2");
        let delivered_2 = r2
            .assessment
            .notifications
            .iter()
            .filter(|n| n.should_deliver_now)
            .count();
        assert_eq!(delivered_2, 0, "identical 5s repeat must coalesce with zero alert storm");

        // Poll #3 (t = +10s, NEW actor spreads into incident): MUST bypass coalesce & deliver immediately!
        let r3 = evaluate_and_record(&state, make_snap(t0 + 10_000, "spn-rogue-2", 0), None)
            .expect("eval 3");
        let delivered_3 = r3
            .assessment
            .notifications
            .iter()
            .filter(|n| n.should_deliver_now && n.title_en.contains("[INV-07]"))
            .count();
        assert!(delivered_3 >= 1, "new actor spread must re-deliver in 0s");
    }

    #[test]
    fn first_seen_novelty_and_silent_disappearance_emit_immediate_notifications() {
        let now = 1_750_000_000_000_i64;
        let snap = SubscriptionSecuritySnapshot::new("sub-disc-01", now);
        let obs = ActivityFiveTuple {
            actor_id: String::from("spn-never-seen"),
            action: String::from("Microsoft.Quota/quotas/write"),
            resource_group: String::from("rg-prod"),
            asn: String::from("AS99999"),
            user_agent: String::from("python-requests/2.32"),
        };
        let baseline = BTreeSet::new();
        let sensors = vec![SensorHeartbeatObservation {
            sensor_id: String::from("defender-agent-01"),
            sensor_kind: String::from("defender_for_cloud"),
            last_seen_ms: now - 900_000,
            max_silence_ms: 120_000,
            expected_active: true,
        }];
        let alerts = build_invariant_and_discovery_notifications(
            &snap,
            &[],
            &[(obs, baseline)],
            &sensors,
        );
        assert!(alerts
            .iter()
            .any(|a| a.title_en.contains("[NOVELTY]") && a.should_deliver_now));
        assert!(alerts
            .iter()
            .any(|a| a.title_en.contains("[SILENT-LOSS]") && a.should_deliver_now));
    }

    #[test]
    fn severity_escalation_within_5s_coalesce_window_bypasses_suppression_immediately() {
        let now = 1_750_000_000_000_i64;
        let mut snap = SubscriptionSecuritySnapshot::new("sub-esc-01", now + 5_000);
        snap.active_incident_coalesce_seconds = DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS;
        snap.active_incident_states.insert(
            String::from("inv:INV-07:deadbeef"),
            ActiveIncidentAlertState {
                last_emitted_at_ms: now,
                last_severity: AttackPathSeverity::High,
                last_blast_radius: 82,
                known_actors: vec![String::from("spn-same")],
                coalesced_count: 0,
            },
        );
        // Same severity (High) & same actor within 5s -> coalesced
        let same_gate = alert_state_delta_gate(
            &snap,
            "INV-07",
            "inv:INV-07:deadbeef",
            "vm-1",
            "rg-1",
            "spn-same",
            AttackPathSeverity::High,
            82,
            true,
            false,
        );
        assert!(!same_gate.should_deliver_now && same_gate.suppressed_by_cooldown);

        // Escalated severity (High -> Critical) within 5s -> 0s immediate delivery!
        let esc_gate = alert_state_delta_gate(
            &snap,
            "INV-07",
            "inv:INV-07:deadbeef",
            "vm-1",
            "rg-1",
            "spn-same",
            AttackPathSeverity::Critical,
            97,
            true,
            false,
        );
        assert!(esc_gate.should_deliver_now && esc_gate.escalated_state_delta);
    }

    #[test]
    fn rolling_1h_slow_drip_multi_actor_overnight_ai_deployments_trigger_immediate_inv07_and_inv09_alert() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-roll-test")));
        // 2026-10-01T16:10:00Z = local 01:10 at UTC+9 (+540m) -> inside 00:00..06:00 off-hours
        let base_ts = 1_790_871_000_000_i64;
        let policy = fdai_contracts::subscription_security::OffHoursWindowPolicy {
            enabled: true,
            utc_offset_minutes: 540,
            start_hour: 0,
            end_hour: 6,
        };

        // 3 separate 5-minute-spaced polls by 3 DIFFERENT actors (slow-drip + multi-actor)
        for wave in 0..3_i64 {
            let ts = base_ts + wave * 300_000;
            let mut snap = SubscriptionSecuritySnapshot::new("sub-roll-01", ts);
            snap.off_hours_policy = policy.clone();
            snap.active_incident_coalesce_seconds = DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS;
            let rid = format!(
                "/subscriptions/sub-roll-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/synth-acct-{wave}/deployments/synth-dep-{wave}"
            );
            snap.nodes.push(SecurityNode::hardened_default(
                rid.clone(),
                SecurityNodeKind::AiEndpoint,
                "Microsoft.CognitiveServices/accounts/deployments",
                "rg-ai",
                format!("synth-dep-{wave}"),
            ));
            snap.activity_signals.push(SecurityActivitySignal {
                signal_id: format!("wave-sig-{wave}"),
                event_time_ms: ts,
                actor_id: format!("spn-actor-{wave}"),
                target_node_id: rid,
                kind: ActivitySignalKind::UnauthorizedModelDeploymentBurst,
                anomaly_score_x100: 450,
                detail: String::from("ARG 5s delta detected new LLM deployment (sku=GlobalStandard, cap=10000)"),
            });

            let resp = evaluate_and_record(&state, snap, None).expect("eval wave");
            if wave == 2 {
                assert!(resp
                    .assessment
                    .notifications
                    .iter()
                    .any(|n| n.title_en.contains("[INV-07]") && n.should_deliver_now));
                assert!(resp
                    .assessment
                    .notifications
                    .iter()
                    .any(|n| n.title_en.contains("[INV-09]") && n.should_deliver_now));
            }
        }
    }
}
