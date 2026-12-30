// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`change_verification`).
//! Layer: L6/L7 | Domain: autonomous_synth/change_verification
//! Goal: FDAI Change Management Phase 3 — Heimdall Continuous Verification(CV),
//! Vidar 자동 롤백 트리거, Azure ARG 기반 Unauthorized/Out-of-Band Change 탐지,
//! Saga 자동 PIR(Post-Implementation Review) 생성 엔진.
#![deny(clippy::all)]

use fdai_contracts::change_management::{
    compute_change_contract_digest_hex, ChangeRequestContract, ChangeVerificationReceiptContract,
    PostImplementationReviewContract, UnauthorizedChangeFindingContract,
};

use crate::change_management::normalize_change_scope_key;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContinuousVerificationSample {
    pub stage_label: String,
    pub traffic_pct: u8,
    pub slo_delta_bps: i32,
    pub max_slo_drop_bps: i32,
    pub error_rate_delta_bps: i32,
    pub max_error_spike_bps: i32,
    pub drift_detected: bool,
    pub telemetry_fresh: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContinuousVerificationDecision {
    pub passed: bool,
    pub trigger_rollback: bool,
    pub verdict: String,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservedResourceChangeEvent {
    pub event_id: String,
    pub resource_id: String,
    pub actor_principal: String,
    pub observed_at_utc: String,
    pub source_feed: String,
}

#[inline]
#[must_use]
pub fn normalize_verification_stage(stage: &str) -> String {
    stage.trim().to_ascii_lowercase()
}

/// Heimdall post-execution Continuous Verification (5m / 15m / 30m canary & rollout checks).
/// Fail-closed: stale telemetry holds promotion; SLO drop, error spike, or drift triggers Vidar rollback.
#[must_use]
pub fn evaluate_continuous_verification(
    sample: &ContinuousVerificationSample,
) -> ContinuousVerificationDecision {
    let mut reasons = Vec::new();
    let mut trigger_rollback = false;

    if !sample.telemetry_fresh {
        reasons.push("verification_telemetry_stale".to_string());
        return ContinuousVerificationDecision {
            passed: false,
            trigger_rollback: false,
            verdict: "hold_stale_telemetry".to_string(),
            reasons,
        };
    }

    if sample.slo_delta_bps < -sample.max_slo_drop_bps.abs() {
        reasons.push("slo_regression_threshold_breached".to_string());
        trigger_rollback = true;
    }
    if sample.error_rate_delta_bps > sample.max_error_spike_bps.abs() {
        reasons.push("error_rate_spike_threshold_breached".to_string());
        trigger_rollback = true;
    }
    if sample.drift_detected {
        reasons.push("post_change_configuration_drift_detected".to_string());
        trigger_rollback = true;
    }

    if trigger_rollback {
        ContinuousVerificationDecision {
            passed: false,
            trigger_rollback: true,
            verdict: "rollback_required".to_string(),
            reasons,
        }
    } else {
        ContinuousVerificationDecision {
            passed: true,
            trigger_rollback: false,
            verdict: "verified_healthy".to_string(),
            reasons,
        }
    }
}

/// Converts a Continuous Verification sample + decision into an immutable receipt for Saga audit.
#[must_use]
pub fn build_verification_receipt(
    verification_id: &str,
    change_id: &str,
    sample: &ContinuousVerificationSample,
    decision: &ContinuousVerificationDecision,
    verified_at_utc: &str,
) -> ChangeVerificationReceiptContract {
    ChangeVerificationReceiptContract {
        verification_id: verification_id.trim().to_string(),
        change_id: change_id.trim().to_string(),
        stage_label: normalize_verification_stage(&sample.stage_label),
        traffic_pct: sample.traffic_pct.min(100),
        slo_delta_bps: sample.slo_delta_bps,
        error_rate_delta_bps: sample.error_rate_delta_bps,
        drift_detected: sample.drift_detected,
        verdict: decision.verdict.clone(),
        rollback_triggered: decision.trigger_rollback,
        verified_at_utc: verified_at_utc.trim().to_string(),
    }
}

/// Settle a pre-registered Assurance Twin forecast ticket against Heimdall's post-change
/// Continuous Verification sample (`self_reward == 0.0`, external measurement only).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn settle_continuous_verification_hot(
    calibration: &mut crate::higher_order_monitor::HotDomainCalibrationState,
    ticket_id: u64,
    fallback_s1_conf: f64,
    change_id: &str,
    track_key: &str,
    sample: &ContinuousVerificationSample,
    decision: &ContinuousVerificationDecision,
    proposed_commit: bool,
    now_unix_ms: u64,
) -> crate::higher_order_monitor::HotPostSettlementContract {
    // Map BPS telemetry deltas onto a zero-deficit steady baseline so healthy zero-regression
    // changes settle as `optimal_steady_hold` rather than tripping false zombie-habit vetoes.
    let net_regression_bps =
        (-f64::from(sample.slo_delta_bps)) + f64::from(sample.error_rate_delta_bps);
    let (baseline_loss, after_loss) = if sample.drift_detected || decision.trigger_rollback {
        (0.0_f64, net_regression_bps.max(10.0) / 100.0)
    } else if net_regression_bps < -1.0 {
        // Verified positive improvement (SLO up and/or error rate down).
        ((-net_regression_bps) / 100.0, 0.0_f64)
    } else if net_regression_bps > 1.0 {
        // Mild regression without rollback trigger.
        (0.0_f64, net_regression_bps / 100.0)
    } else {
        // Healthy steady-state maintenance (zero deficit before and after).
        (0.0_f64, 0.0_f64)
    };

    let meas = crate::higher_order_monitor::ExternalSettlementMeasurement {
        before_loss: baseline_loss,
        after_loss,
        external_holdout_evaluated: sample.telemetry_fresh,
        canary_vetoed: decision.trigger_rollback,
        collateral_regression: sample.drift_detected,
        proposed_commit,
        claimed_self_reward: 0.0,
        evidence_tag: format!("{}:{}", change_id.trim(), normalize_verification_stage(&sample.stage_label)),
        track_key: track_key.trim().to_string(),
    };

    calibration.settle_post_step(ticket_id, fallback_s1_conf, &meas, now_unix_ms)
}

/// Cross-checks an observed cloud resource mutation against approved Change Requests.
/// Unmatched out-of-band mutations emit an `UnauthorizedChangeFindingContract` with High severity.
#[must_use]
pub fn detect_unauthorized_change(
    event: &ObservedResourceChangeEvent,
    approved_changes: &[ChangeRequestContract],
) -> Option<UnauthorizedChangeFindingContract> {
    let target_norm = normalize_change_scope_key(&event.resource_id);
    for cr in approved_changes {
        if !matches!(cr.state.as_str(), "approved" | "implementing" | "verifying" | "closed") {
            continue;
        }
        let resource_hit = cr
            .affected_resources
            .iter()
            .any(|r| normalize_change_scope_key(r) == target_norm);
        if !resource_hit {
            continue;
        }
        let in_window = cr.planned_start_utc.is_empty()
            || cr.planned_end_utc.is_empty()
            || (event.observed_at_utc >= cr.planned_start_utc
                && event.observed_at_utc <= cr.planned_end_utc);
        if in_window {
            return None;
        }
    }

    Some(UnauthorizedChangeFindingContract {
        finding_id: format!("UNAUTH-{}", event.event_id.trim()),
        resource_id: event.resource_id.clone(),
        actor_principal: event.actor_principal.clone(),
        source_feed: event.source_feed.clone(),
        detected_at_utc: event.observed_at_utc.clone(),
        matched_change_id: None,
        severity: "high".to_string(),
        remediation_pr_ref: None,
    })
}

/// Generates an immutable Saga Post-Implementation Review (PIR) summary from change + CV receipts.
#[must_use]
pub fn generate_post_implementation_review(
    req: &ChangeRequestContract,
    receipts: &[ChangeVerificationReceiptContract],
    generated_at_utc: &str,
) -> PostImplementationReviewContract {
    let rollback_executed =
        req.state == "rolled_back" || receipts.iter().any(|r| r.rollback_triggered);
    let worst_slo_delta = receipts
        .iter()
        .map(|r| r.slo_delta_bps)
        .min()
        .unwrap_or(0);
    let peak_error_delta = receipts
        .iter()
        .map(|r| r.error_rate_delta_bps)
        .max()
        .unwrap_or(0);

    let outcome = if rollback_executed {
        "rolled_back"
    } else if receipts.is_empty() {
        "completed_unverified"
    } else if receipts.iter().all(|r| r.verdict == "verified_healthy") {
        "verified_success"
    } else {
        "degraded_review_required"
    };

    let mut lessons = Vec::new();
    if rollback_executed {
        lessons.push("Vidar rollback triggered during Continuous Verification; retain shadow mode until root cause is fixed.".to_string());
    }
    if req.change_model == "emergency" {
        lessons.push("Emergency change executed; review whether a Standard Change template or pre-approved runbook can eliminate future ad-hoc intervention.".to_string());
    }
    if receipts.is_empty() {
        lessons.push("Attach Heimdall Continuous Verification telemetry before promoting this ActionType.".to_string());
    }
    if lessons.is_empty() {
        lessons.push("Change completed within planned window and SLO guardrails; eligible to strengthen Change Success Score.".to_string());
    }

    let digest_input = format!(
        "{}|{}|{}|{}|{}",
        req.change_id,
        outcome,
        req.canonical_digest_hex(),
        worst_slo_delta,
        peak_error_delta
    );

    PostImplementationReviewContract {
        pir_id: format!("PIR-{}", req.change_id),
        change_id: req.change_id.clone(),
        outcome: outcome.to_string(),
        planned_vs_actual_summary: format!(
            "Model={} Risk={} Scope={} StagesVerified={}",
            req.change_model,
            req.risk_tier,
            req.target_scope,
            receipts.len()
        ),
        slo_impact_summary: format!(
            "worst_slo_delta_bps={worst_slo_delta}, peak_error_rate_delta_bps={peak_error_delta}"
        ),
        rollback_executed,
        evidence_digest: compute_change_contract_digest_hex(&digest_input),
        lessons_learned: lessons,
        generated_at_utc: generated_at_utc.trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_verification_triggers_rollback_on_slo_or_drift() {
        let healthy = ContinuousVerificationSample {
            stage_label: "canary-25".to_string(),
            traffic_pct: 25,
            slo_delta_bps: -5,
            max_slo_drop_bps: 20,
            error_rate_delta_bps: 3,
            max_error_spike_bps: 15,
            drift_detected: false,
            telemetry_fresh: true,
        };
        let ok = evaluate_continuous_verification(&healthy);
        assert!(ok.passed);
        assert!(!ok.trigger_rollback);

        let degraded = ContinuousVerificationSample {
            slo_delta_bps: -45,
            ..healthy
        };
        let fail = evaluate_continuous_verification(&degraded);
        assert!(!fail.passed);
        assert!(fail.trigger_rollback);
        assert_eq!(fail.verdict, "rollback_required");
    }

    #[test]
    fn detects_unauthorized_out_of_band_change_and_generates_pir() {
        let cr = ChangeRequestContract {
            change_id: "CHG-2026-0099".to_string(),
            change_model: "normal".to_string(),
            state: "implementing".to_string(),
            risk_tier: "A3".to_string(),
            promotion_mode: "enforce".to_string(),
            target_scope: "sub-prod/rg-app".to_string(),
            affected_resources: vec!["aks-app-01".to_string()],
            summary: "Upgrade ingress controller".to_string(),
            requested_by: "ops@example.com".to_string(),
            planned_start_utc: "2026-11-28T01:00:00Z".to_string(),
            planned_end_utc: "2026-11-28T02:00:00Z".to_string(),
            rollback_ref: "git:revert/99".to_string(),
            idempotency_key: "idem-99".to_string(),
            evidence_digest: "ev-99".to_string(),
            quorum_required: 1,
            quorum_approved: 1,
            external_ticket_ref: None,
        };

        let matching_evt = ObservedResourceChangeEvent {
            event_id: "arg-1".to_string(),
            resource_id: "aks-app-01".to_string(),
            actor_principal: "sp-thor-executor".to_string(),
            observed_at_utc: "2026-11-28T01:30:00Z".to_string(),
            source_feed: "azure.resource_graph_change_feed".to_string(),
        };
        assert!(detect_unauthorized_change(&matching_evt, std::slice::from_ref(&cr)).is_none());

        let rogue_evt = ObservedResourceChangeEvent {
            event_id: "arg-2".to_string(),
            resource_id: "nsg-prod-edge".to_string(),
            actor_principal: "manual-portal-user".to_string(),
            observed_at_utc: "2026-11-28T01:40:00Z".to_string(),
            source_feed: "azure.resource_graph_change_feed".to_string(),
        };
        let finding = detect_unauthorized_change(&rogue_evt, std::slice::from_ref(&cr));
        assert!(finding.is_some());

        let receipt = build_verification_receipt(
            "VER-1",
            &cr.change_id,
            &ContinuousVerificationSample {
                stage_label: "canary-100".to_string(),
                traffic_pct: 100,
                slo_delta_bps: -2,
                max_slo_drop_bps: 20,
                error_rate_delta_bps: 1,
                max_error_spike_bps: 15,
                drift_detected: false,
                telemetry_fresh: true,
            },
            &ContinuousVerificationDecision {
                passed: true,
                trigger_rollback: false,
                verdict: "verified_healthy".to_string(),
                reasons: Vec::new(),
            },
            "2026-11-28T01:55:00Z",
        );
        let pir = generate_post_implementation_review(&cr, &[receipt], "2026-11-28T02:00:00Z");
        assert_eq!(pir.outcome, "verified_success");
        assert!(!pir.rollback_executed);
        assert_eq!(pir.evidence_digest.len(), 16);
    }
}
