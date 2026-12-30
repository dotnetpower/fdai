// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Generalized Agentic-AI Kill-Chain & Breakout Security Invariants (`INV-12..INV-15`):
//! - `INV-12`: Long-Horizon (24h) Failure-to-Success Breakout & Hot-CVE Adaptive Sensitivity Guard
//! - `INV-13`: Agentic Ransomware 5-Stage Kill-Chain & Cloud Backup/CMK Crypto-Lock Guard
//! - `INV-14`: Signature-Free Polymorphic Runtime Drift (Hash-Churn) & Agentic PII Cadence Guard
//! - `INV-15`: 2-Hop Indirect Prompt Injection Taint-to-Sink Exfiltration Guard
//!
//! Pure Rust, zero I/O, zero `unsafe`, zero panics, deterministic evaluation.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use crate::azure_resource_hot_causal_shield::is_trusted_azure_backup_actor;
use fdai_contracts::subscription_security::{ActivitySignalKind, SubscriptionSecuritySnapshot};

use super::{InvariantViolationRecord, SecurityInvariantDsl};

pub const STANDARD_DENIED_BREAKOUT_THRESHOLD: usize = 20;
pub const HOT_CVE_DENIED_BREAKOUT_THRESHOLD: usize = 7;
pub const RAPID_DENIED_BURST_10M_THRESHOLD: usize = 50;
pub const BREAKOUT_TRANSITION_WINDOW_MS: i64 = 900_000;
pub const KILLCHAIN_ACCEL_STAGE_THRESHOLD: usize = 3;
pub const POLYMORPHIC_HASH_CHURN_THRESHOLD: usize = 3;

/// Classifies an `ActivitySignalKind` into one of the 5 canonical Agentic Ransomware Kill-Chain stages:
/// `1=Recon`, `2=InitialFoothold`, `3=PrivEsc`, `4=BackupOrGuardrailNeutralization`, `5=MassEncryptOrExfil`.
#[must_use]
pub const fn killchain_stage_for_signal(kind: ActivitySignalKind) -> Option<u8> {
    match kind {
        ActivitySignalKind::DeniedProbeAttempt
        | ActivitySignalKind::CanaryHoneytokenTouched => Some(1),
        ActivitySignalKind::PublicAccessEnabled
        | ActivitySignalKind::UnsignedImageDeployed
        | ActivitySignalKind::SuspiciousPromptInjectionAttempt
        | ActivitySignalKind::PolymorphicExecutionDrift
        | ActivitySignalKind::RareRegionDeployment => Some(2),
        ActivitySignalKind::RbacEscalation
        | ActivitySignalKind::StealthPersistenceMutated
        | ActivitySignalKind::QuotaIncreaseRequested => Some(3),
        ActivitySignalKind::ResourceLockDeleted
        | ActivitySignalKind::PolicyAssignmentDeleted
        | ActivitySignalKind::PolicyExemptionOrBypassRegistered
        | ActivitySignalKind::GuardrailOrResourceDeleted
        | ActivitySignalKind::LogQuotaExhausted
        | ActivitySignalKind::BackupOrRecoveryNeutralized => Some(4),
        ActivitySignalKind::CloudCmkOrCryptoTampered
        | ActivitySignalKind::MassDataWriteOrEncryptBurst
        | ActivitySignalKind::KeyVaultMassSecretRead
        | ActivitySignalKind::AnomalousOutboundExfiltration
        | ActivitySignalKind::DiskSnapshotSasExported
        | ActivitySignalKind::DiskImageOrGalleryExported
        | ActivitySignalKind::AgenticPiiHarvestCadence
        | ActivitySignalKind::TaintedIndirectExfilAttempt => Some(5),
        _ => None,
    }
}

/// Evaluates `INV-12..INV-15` deterministically against a subscription snapshot.
#[must_use]
pub fn evaluate_agentic_killchain_invariants(
    _dsl: &SecurityInvariantDsl,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<InvariantViolationRecord> {
    let mut out = Vec::with_capacity(4);
    let bh = &snapshot.breakout_horizon;

    // INV-12: Long-Horizon (24h) Failure-to-Success Breakout & Hot-CVE Adaptive Sensitivity
    let burst_10m_cutoff = snapshot.observed_at_ms.saturating_sub(600_000);
    let inline_denied = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::DeniedProbeAttempt)
        .count();
    let inline_denied_10m = snapshot
        .activity_signals
        .iter()
        .filter(|s| {
            s.kind == ActivitySignalKind::DeniedProbeAttempt
                && (s.event_time_ms == 0 || s.event_time_ms >= burst_10m_cutoff)
        })
        .count();
    let denied_24h = bh.max_actor_denied_probes_24h.max(inline_denied);
    let denied_burst_10m = bh.denied_burst_10m.max(inline_denied_10m);
    let breakout_threshold = if bh.hot_cve_window_active {
        HOT_CVE_DENIED_BREAKOUT_THRESHOLD
    } else {
        STANDARD_DENIED_BREAKOUT_THRESHOLD
    };
    let fast_post_denial_breakout = bh.post_denial_breakout_succeeded
        && denied_24h >= breakout_threshold
        && (bh.breakout_elapsed_ms <= BREAKOUT_TRANSITION_WINDOW_MS || bh.breakout_elapsed_ms == 0);
    let rapid_denied_flood = denied_burst_10m >= RAPID_DENIED_BURST_10M_THRESHOLD;
    let inv12_violated = fast_post_denial_breakout || rapid_denied_flood;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-12"),
        violated: inv12_violated,
        severity_score: if fast_post_denial_breakout {
            98
        } else if rapid_denied_flood {
            92
        } else {
            0
        },
        evidence_summary: format!(
            "max_actor_denied_24h={denied_24h}, threshold={breakout_threshold}, hot_cve={}, post_denial_breakout={}, breakout_elapsed_ms={}, denied_burst_10m={denied_burst_10m}",
            bh.hot_cve_window_active,
            bh.post_denial_breakout_succeeded,
            bh.breakout_elapsed_ms,
        ),
    });

    // INV-13: Agentic Ransomware 5-Stage Kill-Chain & Cloud Backup/CMK Crypto-Lock Guard
    let mut observed_stages: BTreeSet<u8> = BTreeSet::new();
    let mut untrusted_backup_neutralized = 0_usize;
    let mut crypto_or_mass_write = 0_usize;
    for sig in &snapshot.activity_signals {
        let trusted_backup = is_trusted_azure_backup_actor(&sig.actor_id);
        if sig.kind == ActivitySignalKind::BackupOrRecoveryNeutralized && !trusted_backup {
            untrusted_backup_neutralized += 1;
        }
        if matches!(
            sig.kind,
            ActivitySignalKind::CloudCmkOrCryptoTampered
                | ActivitySignalKind::MassDataWriteOrEncryptBurst
        ) && !trusted_backup
        {
            crypto_or_mass_write += 1;
        }
        if !trusted_backup {
            if let Some(st) = killchain_stage_for_signal(sig.kind) {
                observed_stages.insert(st);
            }
        }
    }
    let stage_count = observed_stages.len().max(bh.distinct_killchain_stages_30m);
    let crypto_ransomware_combo = untrusted_backup_neutralized > 0 && crypto_or_mass_write > 0;
    let cmk_tamper_alone = snapshot.activity_signals.iter().any(|s| {
        s.kind == ActivitySignalKind::CloudCmkOrCryptoTampered
            && !is_trusted_azure_backup_actor(&s.actor_id)
            && s.anomaly_score_x100 >= 450
    });
    let inv13_violated =
        stage_count >= KILLCHAIN_ACCEL_STAGE_THRESHOLD || crypto_ransomware_combo || cmk_tamper_alone;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-13"),
        violated: inv13_violated,
        severity_score: if crypto_ransomware_combo || stage_count >= 4 {
            99
        } else if inv13_violated {
            95
        } else {
            0
        },
        evidence_summary: format!(
            "killchain_stages_30m={stage_count}, untrusted_backup_neutralized={untrusted_backup_neutralized}, crypto_or_mass_write={crypto_or_mass_write}, cmk_tamper_alone={cmk_tamper_alone}"
        ),
    });

    // INV-14: Signature-Free Polymorphic Runtime Drift (Hash-Churn) & Agentic PII Cadence Guard
    let poly_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| {
            s.kind == ActivitySignalKind::PolymorphicExecutionDrift
                && !super::declarative_pattern_eval::has_verified_signed_cicd_marker(&s.detail)
        })
        .count();
    let pii_cadence_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::AgenticPiiHarvestCadence)
        .count();
    let hash_churn = bh.polymorphic_hash_churn_count.max(poly_signals);
    let inv14_violated =
        hash_churn >= POLYMORPHIC_HASH_CHURN_THRESHOLD || poly_signals > 0 || pii_cadence_signals > 0;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-14"),
        violated: inv14_violated,
        severity_score: if (hash_churn >= POLYMORPHIC_HASH_CHURN_THRESHOLD && pii_cadence_signals > 0)
            || hash_churn >= 5
        {
            97
        } else if inv14_violated {
            93
        } else {
            0
        },
        evidence_summary: format!(
            "polymorphic_hash_churn={hash_churn}, polymorphic_signals={poly_signals}, pii_cadence_signals={pii_cadence_signals}"
        ),
    });

    // INV-15: 2-Hop Indirect Prompt Injection Taint-to-Sink Exfiltration Guard
    let tainted_exfil_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::TaintedIndirectExfilAttempt)
        .count();
    let inv15_violated = bh.tainted_two_hop_exfil_detected || tainted_exfil_signals > 0;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-15"),
        violated: inv15_violated,
        severity_score: if inv15_violated { 96 } else { 0 },
        evidence_summary: format!(
            "tainted_two_hop_exfil_detected={}, tainted_exfil_signals={tainted_exfil_signals}",
            bh.tainted_two_hop_exfil_detected
        ),
    });

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::SecurityActivitySignal;

    #[test]
    fn inv12_catches_16h_148_denied_probes_then_11m_breakout_and_hot_cve_with_zero_fp_on_benign_retries() {
        let dsl = SecurityInvariantDsl::default();
        let now = 1_760_000_000_000_i64;

        // Negative calibration: 3 benign deployment retries -> 0 FP
        let mut benign = SubscriptionSecuritySnapshot::new("sub-benign-retry", now);
        benign.breakout_horizon.max_actor_denied_probes_24h = 3;
        benign.breakout_horizon.post_denial_breakout_succeeded = true;
        benign.breakout_horizon.breakout_elapsed_ms = 60_000;
        let b_res = evaluate_agentic_killchain_invariants(&dsl, &benign);
        assert!(b_res.iter().all(|r| !r.violated));

        // Positive calibration #1: 16h 148 failed probes -> 11m (660s) privilege breakout
        let mut breakout = SubscriptionSecuritySnapshot::new("sub-agentic-breakout", now);
        breakout.breakout_horizon.max_actor_denied_probes_24h = 148;
        breakout.breakout_horizon.post_denial_breakout_succeeded = true;
        breakout.breakout_horizon.breakout_elapsed_ms = 660_000;
        let r1 = evaluate_agentic_killchain_invariants(&dsl, &breakout);
        assert!(r1.iter().any(|r| r.invariant_id == "INV-12" && r.violated && r.severity_score == 98));

        // Positive calibration #2: Hot-CVE 72h window tightens threshold to 7 failed probes
        let mut hot = SubscriptionSecuritySnapshot::new("sub-hot-cve", now);
        hot.breakout_horizon.hot_cve_window_active = true;
        hot.breakout_horizon.max_actor_denied_probes_24h = 8;
        hot.breakout_horizon.post_denial_breakout_succeeded = true;
        hot.breakout_horizon.breakout_elapsed_ms = 120_000;
        let r2 = evaluate_agentic_killchain_invariants(&dsl, &hot);
        assert!(r2.iter().any(|r| r.invariant_id == "INV-12" && r.violated));
    }

    #[test]
    fn inv13_inv14_inv15_detect_ransomware_polymorphic_pii_and_two_hop_xpia_with_clean_negative_calibration() {
        let dsl = SecurityInvariantDsl::default();
        let now = 1_760_000_000_000_i64;

        // Negative calibration: Trusted 1st-party AzureBackup + signed CI/CD + benign external summary
        let mut clean = SubscriptionSecuritySnapshot::new("sub-clean-agentic", now);
        clean.activity_signals = vec![
            SecurityActivitySignal {
                signal_id: String::from("ok-bak"),
                event_time_ms: now,
                actor_id: String::from("AzureBackup"),
                target_node_id: String::from("rsv-prod"),
                kind: ActivitySignalKind::BackupOrRecoveryNeutralized,
                anomaly_score_x100: 300,
                detail: String::from("scheduled backup rotation"),
            },
            SecurityActivitySignal {
                signal_id: String::from("ok-cicd"),
                event_time_ms: now,
                actor_id: String::from("spn-release-bot"),
                target_node_id: String::from("func-prod"),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 200,
                detail: String::from("signed_cicd_pipeline canary rollout"),
            },
        ];
        assert!(evaluate_agentic_killchain_invariants(&dsl, &clean)
            .iter()
            .all(|r| !r.violated));

        // Positive calibration: INV-13 ransomware combo, INV-14 polymorphic + PII cadence, INV-15 2-hop XPIA
        let mut attack = SubscriptionSecuritySnapshot::new("sub-agentic-attack", now);
        attack.breakout_horizon.polymorphic_hash_churn_count = 10;
        attack.breakout_horizon.tainted_two_hop_exfil_detected = true;
        attack.activity_signals = vec![
            SecurityActivitySignal {
                signal_id: String::from("r1"),
                event_time_ms: now - 300_000,
                actor_id: String::from("spn-ransom-agent"),
                target_node_id: String::from("rsv-prod"),
                kind: ActivitySignalKind::BackupOrRecoveryNeutralized,
                anomaly_score_x100: 490,
                detail: String::from("RecoveryServices protectedItems/delete"),
            },
            SecurityActivitySignal {
                signal_id: String::from("r2"),
                event_time_ms: now - 120_000,
                actor_id: String::from("spn-ransom-agent"),
                target_node_id: String::from("st-prod"),
                kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
                anomaly_score_x100: 510,
                detail: String::from("CMK replaced with external vault key"),
            },
            SecurityActivitySignal {
                signal_id: String::from("p1"),
                event_time_ms: now - 60_000,
                actor_id: String::from("spn-artex-bot"),
                target_node_id: String::from("api-pii"),
                kind: ActivitySignalKind::AgenticPiiHarvestCadence,
                anomaly_score_x100: 470,
                detail: String::from("low-jitter sequential PII enumeration 1200 req/min"),
            },
        ];
        let res = evaluate_agentic_killchain_invariants(&dsl, &attack);
        for id in ["INV-13", "INV-14", "INV-15"] {
            assert!(
                res.iter().any(|r| r.invariant_id == id && r.violated),
                "expected {id} violated"
            );
        }
    }

    #[test]
    fn round4_inv12_respects_10m_window_and_inv14_blocks_negated_signed_cicd_bypass() {
        let now = 1_760_000_000_000_i64;
        let dsl = SecurityInvariantDsl::default();
        let mut snap = SubscriptionSecuritySnapshot::new("sub-r4-inv", now);
        // 55 denied probes spread over 20 hours (all > 10 minutes old) must NOT trigger 10m rapid flood.
        for i in 0..55_i64 {
            snap.activity_signals.push(SecurityActivitySignal {
                signal_id: format!("old-deny-{i}"),
                event_time_ms: now - (i + 1) * 1_200_000,
                actor_id: String::from("user@contoso.example"),
                target_node_id: String::from("api-prod"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 150,
                detail: String::from("403 forbidden"),
            });
        }
        let res_benign = evaluate_agentic_killchain_invariants(&dsl, &snap);
        assert!(
            res_benign
                .iter()
                .any(|r| r.invariant_id == "INV-12" && !r.violated),
            "20h-spread denied probes must not FP as 10m burst flood"
        );

        // Polymorphic drift with negated `unsigned_cicd_pipeline` or `signed_cicd_pipeline=false`
        // MUST trigger INV-14 (cannot bypass via substring match).
        let mut poly_snap = SubscriptionSecuritySnapshot::new("sub-r4-poly", now);
        poly_snap.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("poly-1"),
            event_time_ms: now - 5_000,
            actor_id: String::from("spn-rogue"),
            target_node_id: String::from("func-app-1"),
            kind: ActivitySignalKind::PolymorphicExecutionDrift,
            anomaly_score_x100: 480,
            detail: String::from("deploy source=unsigned_cicd_pipeline signed_cicd_pipeline=false"),
        });
        let res_poly = evaluate_agentic_killchain_invariants(&dsl, &poly_snap);
        assert!(
            res_poly
                .iter()
                .any(|r| r.invariant_id == "INV-14" && r.violated),
            "negated signed_cicd_pipeline marker must NOT suppress INV-14"
        );
    }
}
