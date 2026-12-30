// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Long-Horizon (24h) Failure-to-Success Breakout Ledger, 30-Minute 5-Stage Ransomware
//! Kill-Chain Tracker, Runtime Provenance Graph Alert Bridge (`provenance_anomaly.rs`), and
//! 2-Hop Indirect Prompt Injection Taint-to-Sink Alert Bridge (`INV-12..INV-15`).
//!
//! Pure Rust, zero `unsafe`, bounded OOM ceilings per subscription.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, BreakoutHorizonSummary, SecurityActivitySignal,
    SecurityAlertNotification, SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
};
use fdai_contracts::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};
use fdai_domain_core::provenance_anomaly::{
    evaluate_provenance_window, ProvenanceEdgeKind, ProvenanceEvent,
};
use fdai_domain_core::subscription_security_shield::{
    alert_state_delta_gate, killchain_stage_for_signal, ROUTE_ATTACK_PATH_ALERT,
    SHADOW_AUTONOMY_MODE, TRUST_TIER_A2_OPERATIONAL_ALERT,
};

use super::{evaluate_and_record, SubscriptionShieldGatewayState};

pub(super) const BREAKOUT_WINDOW_24H_MS: i64 = 86_400_000;
pub(super) const DENIED_BURST_10M_MS: i64 = 600_000;
pub(super) const KILLCHAIN_WINDOW_30M_MS: i64 = 1_800_000;
pub(super) const MAX_DENIED_BUCKETS_PER_SUB: usize = 4_096;
pub(super) const MAX_KILLCHAIN_EVENTS_PER_SUB: usize = 1_024;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct DeniedProbeBucket {
    pub(super) denied_count_24h: usize,
    pub(super) denied_burst_10m: usize,
    pub(super) first_denied_ms: i64,
    pub(super) last_denied_ms: i64,
    pub(super) last_burst_reset_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct KillchainStageEvent {
    pub(super) event_time_ms: i64,
    pub(super) stage: u8,
    pub(super) actor_key: String,
    pub(super) is_polymorphic: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct AgenticBreakoutState {
    #[serde(default)]
    pub(super) denied_buckets: BTreeMap<String, DeniedProbeBucket>,
    #[serde(default)]
    pub(super) target_denied_buckets: BTreeMap<String, DeniedProbeBucket>,
    #[serde(default)]
    pub(super) killchain_events: VecDeque<KillchainStageEvent>,
    #[serde(default)]
    pub(super) seen_signal_ids: VecDeque<String>,
}

fn is_breakout_success_signal(kind: ActivitySignalKind) -> bool {
    matches!(
        kind,
        ActivitySignalKind::RbacEscalation
            | ActivitySignalKind::StealthPersistenceMutated
            | ActivitySignalKind::KeyVaultMassSecretRead
            | ActivitySignalKind::BackupOrRecoveryNeutralized
            | ActivitySignalKind::CloudCmkOrCryptoTampered
            | ActivitySignalKind::MassDataWriteOrEncryptBurst
            | ActivitySignalKind::PolymorphicExecutionDrift
            | ActivitySignalKind::AgenticPiiHarvestCadence
            | ActivitySignalKind::AnomalousOutboundExfiltration
            | ActivitySignalKind::DiskSnapshotSasExported
    )
}

/// Updates 24h denied-probe buckets, 30m 5-stage kill-chain state, and polymorphic hash-churn counts
/// with strict OOM ceilings, returning the deterministic `BreakoutHorizonSummary`.
pub(super) fn update_and_summarize_breakout_horizon(
    state: &mut AgenticBreakoutState,
    snapshot: &SubscriptionSecuritySnapshot,
) -> BreakoutHorizonSummary {
    let now = snapshot.observed_at_ms;
    let cutoff_24h = now.saturating_sub(BREAKOUT_WINDOW_24H_MS);
    let cutoff_30m = now.saturating_sub(KILLCHAIN_WINDOW_30M_MS);

    state
        .denied_buckets
        .retain(|_, b| b.last_denied_ms >= cutoff_24h);
    state
        .target_denied_buckets
        .retain(|_, b| b.last_denied_ms >= cutoff_24h);
    while let Some(front) = state.killchain_events.front() {
        if front.event_time_ms < cutoff_30m {
            state.killchain_events.pop_front();
        } else {
            break;
        }
    }

    let mut post_denial_breakout_succeeded = snapshot.breakout_horizon.post_denial_breakout_succeeded;
    let mut min_breakout_elapsed_ms = if snapshot.breakout_horizon.breakout_elapsed_ms > 0 {
        snapshot.breakout_horizon.breakout_elapsed_ms
    } else {
        i64::MAX
    };

    for sig in &snapshot.activity_signals {
        // Up to four thousand identifiers of many hundred letters would otherwise be stored with the state.
        let seen_id = format!("{:016x}", canonical_digest_fnv1a64(sig.signal_id.as_bytes()));
        if state.seen_signal_ids.contains(&seen_id) {
            continue;
        }
        if state.seen_signal_ids.len() >= MAX_DENIED_BUCKETS_PER_SUB {
            state.seen_signal_ids.pop_front();
        }
        state.seen_signal_ids.push_back(seen_id);

        let actor_key = sig.actor_id.trim().to_ascii_lowercase();
        let ts = if sig.event_time_ms > 0 {
            sig.event_time_ms
        } else {
            now
        };

        let target_key = sig.target_node_id.trim().to_ascii_lowercase();
        if sig.kind == ActivitySignalKind::DeniedProbeAttempt {
            for (buckets, key) in [
                (&mut state.denied_buckets, actor_key.clone()),
                (&mut state.target_denied_buckets, target_key),
            ] {
                if key.is_empty() {
                    continue;
                }
                if buckets.len() >= MAX_DENIED_BUCKETS_PER_SUB && !buckets.contains_key(&key) {
                    if let Some(oldest_k) = buckets
                        .iter()
                        .min_by_key(|(_, b)| b.last_denied_ms)
                        .map(|(k, _)| k.clone())
                    {
                        buckets.remove(&oldest_k);
                    }
                }
                let entry = buckets.entry(key).or_default();
                if entry.first_denied_ms == 0 || entry.last_denied_ms < cutoff_24h {
                    entry.denied_count_24h = 0;
                    entry.first_denied_ms = ts;
                }
                entry.denied_count_24h = entry.denied_count_24h.saturating_add(1);
                if ts.saturating_sub(entry.last_burst_reset_ms) > DENIED_BURST_10M_MS {
                    entry.denied_burst_10m = 1;
                    entry.last_burst_reset_ms = ts;
                } else {
                    entry.denied_burst_10m = entry.denied_burst_10m.saturating_add(1);
                }
                entry.last_denied_ms = entry.last_denied_ms.max(ts);
            }
        } else if is_breakout_success_signal(sig.kind) {
            for b in [
                state.denied_buckets.get(&actor_key),
                state.target_denied_buckets.get(&target_key),
            ]
            .into_iter()
            .flatten()
            {
                if b.denied_count_24h >= 7 && ts >= b.last_denied_ms {
                    let elapsed = ts.saturating_sub(b.last_denied_ms);
                    post_denial_breakout_succeeded = true;
                    min_breakout_elapsed_ms = min_breakout_elapsed_ms.min(elapsed);
                }
            }
        }

        if let Some(stage) = killchain_stage_for_signal(sig.kind) {
            if state.killchain_events.len() >= MAX_KILLCHAIN_EVENTS_PER_SUB {
                state.killchain_events.pop_front();
            }
            state.killchain_events.push_back(KillchainStageEvent {
                event_time_ms: ts,
                stage,
                actor_key,
                is_polymorphic: sig.kind == ActivitySignalKind::PolymorphicExecutionDrift
                    && !sig.detail.to_ascii_lowercase().contains("signed_cicd_pipeline"),
            });
        }
    }

    let denied_probes_24h: usize = state
        .denied_buckets
        .values()
        .fold(0_usize, |acc, b| acc.saturating_add(b.denied_count_24h));
    let max_actor_denied_probes_24h = state
        .denied_buckets
        .values()
        .chain(state.target_denied_buckets.values())
        .map(|b| b.denied_count_24h)
        .max()
        .unwrap_or(0);
    let denied_burst_10m = state
        .denied_buckets
        .values()
        .chain(state.target_denied_buckets.values())
        .map(|b| b.denied_burst_10m)
        .max()
        .unwrap_or(0);

    let mut stages_by_actor: BTreeMap<&str, BTreeSet<u8>> = BTreeMap::new();
    let mut poly_count = 0_usize;
    for ev in &state.killchain_events {
        if ev.event_time_ms < cutoff_30m {
            continue;
        }
        stages_by_actor
            .entry(ev.actor_key.as_str())
            .or_default()
            .insert(ev.stage);
        if ev.is_polymorphic {
            poly_count += 1;
        }
    }
    let distinct_killchain_stages_30m = stages_by_actor
        .values()
        .map(BTreeSet::len)
        .max()
        .unwrap_or(0);

    let hot_cve_window_active = snapshot.breakout_horizon.hot_cve_window_active
        || snapshot.nodes.iter().any(|n| {
            n.tags
                .get("hot_cve_window")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        });

    BreakoutHorizonSummary {
        denied_probes_24h: denied_probes_24h.max(snapshot.breakout_horizon.denied_probes_24h),
        max_actor_denied_probes_24h: max_actor_denied_probes_24h
            .max(snapshot.breakout_horizon.max_actor_denied_probes_24h),
        denied_burst_10m: denied_burst_10m.max(snapshot.breakout_horizon.denied_burst_10m),
        post_denial_breakout_succeeded,
        breakout_elapsed_ms: if min_breakout_elapsed_ms == i64::MAX {
            0
        } else {
            min_breakout_elapsed_ms
        },
        hot_cve_window_active,
        distinct_killchain_stages_30m: distinct_killchain_stages_30m
            .max(snapshot.breakout_horizon.distinct_killchain_stages_30m),
        polymorphic_hash_churn_count: poly_count
            .max(snapshot.breakout_horizon.polymorphic_hash_churn_count),
        tainted_two_hop_exfil_detected: snapshot.breakout_horizon.tainted_two_hop_exfil_detected,
    }
}

/// Automatically detects human-impossible low-jitter mechanical inter-arrival cadence directly
/// from `snapshot.activity_signals` timestamps (`>= 15` intervals, `5ms <= mean <= 500ms`,
/// `stddev <= 80ms`) and emits first-class `INV-14` alerts with zero false positives on irregular
/// human traffic or identical-timestamp batch imports.
pub(super) fn evaluate_snapshot_auto_cadence_alerts(
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<SecurityAlertNotification> {
    let mut by_actor: BTreeMap<&str, Vec<(i64, &str)>> = BTreeMap::new();
    for sig in &snapshot.activity_signals {
        if sig.event_time_ms > 0 {
            by_actor
                .entry(sig.actor_id.as_str())
                .or_default()
                .push((sig.event_time_ms, sig.target_node_id.as_str()));
        }
    }
    let mut alerts = Vec::new();
    for (actor, mut items) in by_actor {
        if items.len() < 16 {
            continue;
        }
        items.sort_by_key(|(ts, _)| *ts);
        let iats: Vec<u64> = items
            .windows(2)
            .map(|w| u64::try_from(w[1].0.saturating_sub(w[0].0)).unwrap_or(0))
            .collect();
        let n = iats.len() as f64;
        let mean_ms = iats.iter().map(|&v| v as f64).sum::<f64>() / n;
        let var = iats
            .iter()
            .map(|&v| {
                let d = (v as f64) - mean_ms;
                d * d
            })
            .sum::<f64>()
            / n;
        let jitter_ms = var.sqrt();
        if !(5.0..=500.0).contains(&mean_ms) || jitter_ms > 80.0 {
            continue;
        }
        let target = items.first().map_or("subscription", |(_, t)| *t);
        let digest = canonical_digest_fnv1a64(&canonical_kv_jcs_bytes(&[
            ("actor", actor),
            ("kind", "auto_cadence_inv14"),
            ("subscription", snapshot.subscription_id.as_str()),
        ]));
        let dedup_key = format!("inv:INV-14-CADENCE:{digest:016x}");
        let gate = alert_state_delta_gate(
            snapshot,
            "INV-14",
            &dedup_key,
            target,
            "",
            actor,
            AttackPathSeverity::Critical,
            95,
            true,
            false,
        );
        alerts.push(SecurityAlertNotification {
            alert_id: format!("cadence-alert-{digest:016x}"),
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
            title_en: format!(
                "[FDAI CRITICAL][INV-14][AUTO-CADENCE] Mechanical Automated Enumeration Detected — Actor: {actor}"
            ),
            title_ko: format!(
                "[FDAI CRITICAL][INV-14][자동 리듬] 비인간 기계적 반복 열거·수확 패턴 탐지 — 주체: {actor}"
            ),
            body_en: format!(
                "Actor `{actor}` exhibited mechanical low-jitter cadence across {} events (mean_iat={mean_ms:.1}ms, jitter={jitter_ms:.1}ms) targeting `{target}`.",
                items.len()
            ),
            body_ko: format!(
                "주체 `{actor}`가 `{target}` 대상으로 {}건의 비인간 저지터 기계적 반복 요청(평균 간격 {mean_ms:.1}ms, 지터 {jitter_ms:.1}ms)을 발생시켰습니다.",
                items.len()
            ),
            attack_path_ids: vec![format!("INV-14-CADENCE-{actor}")],
            top_choke_points: vec![String::from(target)],
            proposed_action_types: vec![String::from("tool.file-security-followup")],
            evidence_digest_fnv1a: digest,
        });
    }
    alerts
}

/// Derives lightweight runtime `ProvenanceEvent` edges from polymorphic/egress/credential
/// activity signals inside a snapshot and evaluates them via `evaluate_provenance_runtime_alerts`.
pub(super) fn evaluate_snapshot_provenance_runtime_alerts(
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<SecurityAlertNotification> {
    let mut events = Vec::new();
    for sig in &snapshot.activity_signals {
        let kind = match sig.kind {
            ActivitySignalKind::PolymorphicExecutionDrift
                if !sig.detail.to_ascii_lowercase().contains("signed_cicd_pipeline") =>
            {
                ProvenanceEdgeKind::FileWriteExecutable
            }
            ActivitySignalKind::KeyVaultMassSecretRead | ActivitySignalKind::RbacEscalation => {
                ProvenanceEdgeKind::CredentialAccess
            }
            ActivitySignalKind::AnomalousOutboundExfiltration
            | ActivitySignalKind::AgenticPiiHarvestCadence => ProvenanceEdgeKind::NetworkOutbound,
            _ => continue,
        };
        events.push(ProvenanceEvent {
            event_id: sig.signal_id.clone(),
            timestamp_ms: sig.event_time_ms,
            subject_node: sig.actor_id.clone(),
            object_node: sig.target_node_id.clone(),
            edge_kind: kind,
        });
    }
    if events.len() < 2 {
        return Vec::new();
    }
    evaluate_provenance_runtime_alerts(snapshot, &events, &BTreeSet::new())
}

/// Bridges `fdai_domain_core::provenance_anomaly::evaluate_provenance_window` directly into
/// `SecurityAlertNotification` (`INV-14`) for signature-free polymorphic / fileless execution drift.
pub(super) fn evaluate_provenance_runtime_alerts(
    snapshot: &SubscriptionSecuritySnapshot,
    events: &[ProvenanceEvent],
    baseline_signatures: &BTreeSet<(String, ProvenanceEdgeKind, String)>,
) -> Vec<SecurityAlertNotification> {
    if events.is_empty() {
        return Vec::new();
    }
    let report = evaluate_provenance_window(events, baseline_signatures, 256, 0.70);
    if !report.anomaly_detected {
        return Vec::new();
    }
    let digest = canonical_digest_fnv1a64(&canonical_kv_jcs_bytes(&[
        ("kind", "provenance_polymorphic"),
        ("subject", report.root_cause_subject.as_str()),
        ("subscription", snapshot.subscription_id.as_str()),
    ]));
    let dedup_key = format!("inv:INV-14-PROV:{digest:016x}");
    let gate = alert_state_delta_gate(
        snapshot,
        "INV-14",
        &dedup_key,
        &report.root_cause_subject,
        "",
        &report.root_cause_subject,
        AttackPathSeverity::Critical,
        96,
        true,
        false,
    );
    vec![SecurityAlertNotification {
        alert_id: format!("prov-alert-{digest:016x}"),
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
        title_en: format!(
            "[FDAI CRITICAL][INV-14][PROVENANCE] Signature-Free Polymorphic Execution Drift — Subject: {}",
            report.root_cause_subject
        ),
        title_ko: format!(
            "[FDAI CRITICAL][INV-14][프로비넌스] 시그니처 비의존 자기변형 실행 이탈 — 주체: {}",
            report.root_cause_subject
        ),
        body_en: format!(
            "Runtime provenance anomaly score={:.2} on `{}` (edges={:?}). Quarantine workload and block outbound egress via HIL.",
            report.structural_anomaly_score, report.root_cause_subject, report.summary_attack_edges
        ),
        body_ko: format!(
            "런타임 프로비넌스 그래프 이상(점수={:.2}, 주체=`{}`, 엣지={:?})이 탐지되었습니다. Shadow 모드 HIL 승인으로 워크로드 격리를 검토하세요.",
            report.structural_anomaly_score, report.root_cause_subject, report.summary_attack_edges
        ),
        attack_path_ids: vec![format!("INV-14-PROV-{}", report.root_cause_subject)],
        top_choke_points: vec![report.root_cause_subject],
        proposed_action_types: vec![String::from("tool.file-security-followup")],
        evidence_digest_fnv1a: digest,
    }]
}

/// Bridges a 2-hop Indirect Prompt Injection taint-to-sink exfiltration event from `/taint-check`
/// directly into `evaluate_and_record()` so `INV-15` immediate admin alerts fire automatically.
pub(super) fn record_two_hop_taint_exfil_alert(
    state: &SubscriptionShieldGatewayState,
    subscription_id: &str,
    actor_id: &str,
    sensitive_resource: &str,
    detail: &str,
) -> usize {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let mut snap = SubscriptionSecuritySnapshot::new(subscription_id, now_ms);
    snap.breakout_horizon.tainted_two_hop_exfil_detected = true;
    snap.nodes.push(SecurityNode::hardened_default(
        sensitive_resource,
        SecurityNodeKind::AiEndpoint,
        "Microsoft.CognitiveServices/accounts",
        "rg-ai-agent",
        sensitive_resource,
    ));
    snap.activity_signals.push(SecurityActivitySignal {
        signal_id: format!("xpia-2hop-{now_ms}"),
        event_time_ms: now_ms,
        actor_id: String::from(actor_id),
        target_node_id: String::from(sensitive_resource),
        kind: ActivitySignalKind::TaintedIndirectExfilAttempt,
        anomaly_score_x100: 520,
        detail: String::from(detail),
    });
    evaluate_and_record(state, snap, None)
        .map(|r| {
            r.assessment
                .notifications
                .iter()
                .filter(|n| n.title_en.contains("[INV-15]") && n.should_deliver_now)
                .count()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulates_16h_148_denied_probes_then_11m_breakout_triggering_immediate_inv12_alert() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-breakout")));
        let t0 = 1_760_000_000_000_i64;

        // 16 hours of slow automated probing (148 failed attempts split over 4 polls)
        for batch in 0..4_i64 {
            let batch_ts = t0 + batch * 14_400_000; // every 4 hours
            let mut snap = SubscriptionSecuritySnapshot::new("sub-breakout-01", batch_ts);
            snap.nodes.push(SecurityNode::hardened_default(
                "vm-univ-api",
                SecurityNodeKind::ComputeWorkload,
                "Microsoft.Compute/virtualMachines",
                "rg-web",
                "vm-univ-api",
            ));
            for i in 0..37_i64 {
                snap.activity_signals.push(SecurityActivitySignal {
                    signal_id: format!("fail-{batch}-{i}"),
                    event_time_ms: batch_ts + i * 10_000,
                    actor_id: String::from("spn-persistent-agent"),
                    target_node_id: String::from("vm-univ-api"),
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    anomaly_score_x100: 160,
                    detail: String::from("denied_probe:authorization/roleassignments/write"),
                });
            }
            let r = evaluate_and_record(&state, snap, None).expect("eval denied batch");
            assert!(
                !r.assessment
                    .notifications
                    .iter()
                    .any(|n| n.title_en.contains("[INV-12]") && n.should_deliver_now),
                "slow denied probes alone below 10m burst threshold must not fire premature breakout"
            );
        }

        // 11 minutes (660s) after the 148th failure -> 1 Succeeded RBAC Escalation -> INV-12 Critical!
        let breakout_ts = t0 + 3 * 14_400_000 + 36 * 10_000 + 660_000;
        let mut snap_breakout = SubscriptionSecuritySnapshot::new("sub-breakout-01", breakout_ts);
        snap_breakout.nodes.push(SecurityNode::hardened_default(
            "vm-univ-api",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-web",
            "vm-univ-api",
        ));
        snap_breakout.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("succ-rbac-breakout"),
            event_time_ms: breakout_ts,
            actor_id: String::from("spn-persistent-agent"),
            target_node_id: String::from("vm-univ-api"),
            kind: ActivitySignalKind::RbacEscalation,
            anomaly_score_x100: 480,
            detail: String::from("Succeeded roleAssignments/write after 148 failures"),
        });
        let resp = evaluate_and_record(&state, snap_breakout, None).expect("eval breakout");
        assert!(
            resp.assessment
                .notifications
                .iter()
                .any(|n| n.title_en.contains("[INV-12]") && n.should_deliver_now),
            "16h 148 failed probes -> 11m privilege breakout MUST fire immediate INV-12 Critical alert"
        );
    }

    #[test]
    fn provenance_runtime_bridge_and_two_hop_xpia_bridge_deliver_inv14_and_inv15_alerts() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-prov-xpia")));
        let now = 1_760_000_000_000_i64;
        let snap = SubscriptionSecuritySnapshot::new("sub-poly-01", now);

        let prov_events = vec![
            ProvenanceEvent {
                event_id: String::from("pe-1"),
                timestamp_ms: now - 3_000,
                subject_node: String::from("proc::worker-1"),
                object_node: String::from("/tmp/mutated-bin-9f2a"),
                edge_kind: ProvenanceEdgeKind::FileWriteExecutable,
            },
            ProvenanceEvent {
                event_id: String::from("pe-2"),
                timestamp_ms: now - 2_000,
                subject_node: String::from("proc::worker-1"),
                object_node: String::from("/etc/shadow-cred"),
                edge_kind: ProvenanceEdgeKind::CredentialAccess,
            },
            ProvenanceEvent {
                event_id: String::from("pe-3"),
                timestamp_ms: now - 1_000,
                subject_node: String::from("proc::worker-1"),
                object_node: String::from("198.51.100.77:443"),
                edge_kind: ProvenanceEdgeKind::NetworkOutbound,
            },
        ];
        let prov_alerts = evaluate_provenance_runtime_alerts(&snap, &prov_events, &BTreeSet::new());
        assert!(prov_alerts
            .iter()
            .any(|a| a.title_en.contains("[INV-14][PROVENANCE]") && a.should_deliver_now));

        let xpia_delivered = record_two_hop_taint_exfil_alert(
            &state,
            "sub-xpia-01",
            "ai-copilot-agent",
            "kv-prod-secrets",
            "Untrusted RAG document triggered external webhook exfiltration",
        );
        assert!(xpia_delivered >= 1, "2-hop XPIA exfiltration must trigger immediate INV-15 alert");
    }

    #[test]
    fn thirty_minute_multi_poll_ransomware_killchain_triggers_immediate_inv13_alert() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-kc")));
        let t0 = 1_760_000_000_000_i64;

        let stages = [
            (0_i64, ActivitySignalKind::DeniedProbeAttempt, "stage-1-recon"),
            (300_000_i64, ActivitySignalKind::RbacEscalation, "stage-3-privesc"),
            (600_000_i64, ActivitySignalKind::BackupOrRecoveryNeutralized, "stage-4-backup-wipe"),
            (900_000_i64, ActivitySignalKind::CloudCmkOrCryptoTampered, "stage-5-cmk-lock"),
        ];
        let mut fired_inv13 = false;
        for (idx, (offset, kind, label)) in stages.iter().enumerate() {
            let ts = t0 + *offset;
            let mut snap = SubscriptionSecuritySnapshot::new("sub-kc-01", ts);
            snap.nodes.push(SecurityNode::hardened_default(
                "rsv-prod-vault",
                SecurityNodeKind::StorageAccount,
                "Microsoft.RecoveryServices/vaults",
                "rg-backup",
                "rsv-prod-vault",
            ));
            snap.activity_signals.push(SecurityActivitySignal {
                signal_id: format!("kc-{idx}"),
                event_time_ms: ts,
                actor_id: String::from("spn-agentic-ransom"),
                target_node_id: String::from("rsv-prod-vault"),
                kind: *kind,
                anomaly_score_x100: 490,
                detail: String::from(*label),
            });
            let resp = evaluate_and_record(&state, snap, None).expect("eval kc stage");
            if idx >= 2
                && resp
                    .assessment
                    .notifications
                    .iter()
                    .any(|n| n.title_en.contains("[INV-13]") && n.should_deliver_now)
            {
                fired_inv13 = true;
            }
        }
        assert!(fired_inv13, "30m multi-poll 3+ stage ransomware kill-chain must trigger immediate INV-13 alert");
    }
}
