// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-I/O Higher-Order Thought (HOT) Metacognitive Monitor Kernel.
//!
//! Enforces FDAI Constitution Principles 1, 3, 4, 6, 7 & 8 at the second-order (H2) layer:
//! 1. **Pre-Reasoning FoK / ToT Guidance**: Detects Tip-of-the-Tongue epistemic gaps where
//!    familiarity (`fok_score`) is present while supporting evidence edges (`edge_completeness`)
//!    are incomplete, dynamically expanding verification sweeps (`recommended_sweeps`).
//! 2. **S1-to-H2 Binding & Misrepresentation Guard**: Separates first-order confidence (S1)
//!    from recurrent convergence (H2) and blocks high-confidence claims when unignited or when
//!    `|s1_conf - convergence|` exceeds drift limits.
//! 3. **Two-Phase Pre-Registration & External-Only Settlement**: Registers forecast tickets in a
//!    bounded ring BEFORE physical execution and settles them strictly against external
//!    measurements with `self_reward == 0.0`, rolling Brier error, and calibration drift.
//! 4. **Zombie-Habit Veto & Paradigm-Shift Trigger**: Distinguishes healthy `optimal_steady_hold`
//!    from genuine zero-gain stagnation streaks and breaks repetitive low-value loops.
//! 5. **Subtractive-Only Risk-Gate Adjustment**: May only downgrade verdicts (`Auto -> Hil -> Abstain`)
//!    or lower confidence; never raises confidence or grants execution authority.
//! 6. **Higher-Order Observer Coverage & Lineage Health**: Guards against blind-spot "healthy"
//!    assumptions and suppresses stale/pruned alert storms.
//!
//! Hard invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0` (any non-zero or non-finite claim triggers immediate veto).
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
#![deny(clippy::all)]

pub use fdai_contracts::higher_order_monitor::{
    compute_hot_canonical_digest_hex, compute_hot_receipt_digest_hex, HotBindingContract,
    HotDeliberationMetaContract, HotNegativeConformanceEntryContract, HotObserverHealthContract,
    HotPostSettlementContract, HotPreReasoningContract, HotPreRegistrationTicketContract,
    HotRiskGateAdjustmentContract,
};

use crate::GateVerdict;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const DEFAULT_IGNITION_THRESHOLD: f64 = 0.42;
pub const DEFAULT_MISREP_DRIFT_LIMIT: f64 = 0.55;
pub const DEFAULT_OVERCLAIM_CONF_FLOOR: f64 = 0.80;
pub const DEFAULT_OVERCLAIM_REALITY_CEILING: f64 = 0.30;
pub const DEFAULT_OVERCLAIM_DRIFT_FLOOR: f64 = 0.44;
pub const DEFAULT_PARADIGM_SHIFT_DRIFT: f64 = 0.36;
pub const DEFAULT_HOT_COVERAGE_TARGET: f64 = 0.95;
pub const MAX_INFLIGHT_TICKETS: usize = 16;
pub const DEFAULT_TICKET_TTL_MS: u64 = 1_800_000;
pub const MAX_CLOCK_SKEW_BACKWARD_MS: u64 = 5_000;
pub const MAX_STREAK_CAP: u32 = 64;
pub const MAX_NEGATIVE_CONFORMANCE_ENTRIES: usize = 256;
pub const MAX_TRACKED_KEYS: usize = 256;
pub const MAX_CONSUMED_TICKET_IDS: usize = 256;

#[inline]
#[must_use]
pub fn sanitize_hot_id(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control() && *c != '|')
        .take(128)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

#[inline]
#[must_use]
pub fn clamp01_finite(value: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        fallback.clamp(0.0, 1.0)
    }
}

#[inline]
#[must_use]
pub fn round4(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * 10_000.0).round() / 10_000.0
}

/// Evaluate pre-reasoning Feeling-of-Knowing (FoK) and Tip-of-the-Tongue (ToT) state.
///
/// ToT triggers when the system recognizes the domain/entity (`fok >= 0.35`) but supporting
/// evidence edges are incomplete (`edge_completeness < 0.55`).
#[must_use]
pub fn evaluate_pre_reasoning_meta(
    s1_state_id: &str,
    matched_concepts: usize,
    requested_concepts: usize,
    observed_evidence_edges: usize,
    expected_evidence_edges: usize,
    domain_historical_brier: f64,
    depth_hint: u8,
) -> HotPreReasoningContract {
    let fok = if requested_concepts == 0 {
        if matched_concepts > 0 { 0.85 } else { 0.50 }
    } else {
        clamp01_finite(matched_concepts as f64 / requested_concepts as f64, 0.0)
    };
    let completeness = if expected_evidence_edges == 0 {
        if observed_evidence_edges > 0 { 1.0 } else { 0.0 }
    } else {
        clamp01_finite(
            observed_evidence_edges as f64 / expected_evidence_edges as f64,
            0.0,
        )
    };
    let brier = clamp01_finite(domain_historical_brier, 0.50);
    let tot_active = fok >= 0.35 && completeness < 0.55;
    let sweeps = if !domain_historical_brier.is_finite() || (tot_active && brier >= 0.25) {
        3
    } else if tot_active || brier >= 0.25 || depth_hint >= 3 {
        2
    } else {
        1
    };

    HotPreReasoningContract {
        s1_state_id: sanitize_hot_id(s1_state_id, "s1-anonymous"),
        fok_score: round4(fok),
        edge_completeness: round4(completeness),
        tot_active,
        recommended_sweeps: sweeps,
        domain_historical_brier: round4(brier),
        execution_authority: false,
    }
}

/// Compute recurrent reasoning convergence from step depth, verification pass rate, and unresolved questions.
#[must_use]
pub fn compute_recurrent_convergence(
    step_count: usize,
    claim_confidence: f64,
    verify_pass_rate: Option<f64>,
    unresolved_questions: usize,
    has_competing_hypotheses: bool,
) -> f64 {
    let conf = clamp01_finite(claim_confidence, 0.0);
    let step_factor = (step_count as f64 / 3.0).min(1.0);
    let unresolved_penalty = (unresolved_questions as f64 * 0.12).min(0.35);
    let balance = if has_competing_hypotheses {
        0.55
    } else if step_count > 0 {
        0.60
    } else {
        0.25
    };
    let raw = if let Some(vr_raw) = verify_pass_rate {
        let vr = clamp01_finite(vr_raw, 0.0);
        let weighted = 0.35 * vr + 0.30 * conf + 0.20 * step_factor + 0.15 * balance;
        if vr < 0.30 {
            weighted.min(vr + 0.15)
        } else {
            weighted
        }
    } else {
        0.40 * conf + 0.35 * step_factor + 0.25 * balance
    };
    round4(clamp01_finite(raw - unresolved_penalty, 0.0))
}

/// Bind a first-order reasoning state (S1) to a higher-order observation (H2) and enforce
/// the misrepresentation guard. Never raises `calibrated_confidence` above `s1_claimed_confidence`.
#[must_use]
pub fn bind_higher_order_thought(
    pre: &HotPreReasoningContract,
    s1_claimed_confidence: f64,
    recurrent_convergence: f64,
    ignition_threshold: f64,
    domain_brier_ema: f64,
    h2_seq: u64,
) -> HotBindingContract {
    let s1_conf = clamp01_finite(s1_claimed_confidence, 0.0);
    let conv = clamp01_finite(recurrent_convergence, 0.0);
    let threshold = clamp01_finite(ignition_threshold, DEFAULT_IGNITION_THRESHOLD).max(0.10);
    let brier = clamp01_finite(domain_brier_ema, 0.0);

    let awareness_ignited = conv >= threshold;
    let drift = round4((s1_conf - conv).abs());
    let mut reasons = Vec::new();

    let unignited_overclaim = !awareness_ignited
        && (s1_conf >= DEFAULT_OVERCLAIM_CONF_FLOOR || (s1_conf >= 0.65 && drift >= 0.35));
    let severe_drift = drift > DEFAULT_MISREP_DRIFT_LIMIT;
    let non_finite_input = !s1_claimed_confidence.is_finite() || !recurrent_convergence.is_finite();

    if non_finite_input {
        reasons.push(String::from("hot_non_finite_confidence_or_convergence"));
    }
    if unignited_overclaim {
        reasons.push(String::from("hot_unignited_high_confidence_overclaim"));
    }
    if severe_drift {
        reasons.push(String::from("hot_s1_h2_drift_exceeded"));
    }
    if pre.tot_active {
        reasons.push(String::from("hot_tip_of_tongue_incomplete_evidence"));
    }

    let misrepresentation_blocked = non_finite_input || unignited_overclaim || severe_drift;

    // Subtractive-only calibrated confidence: never exceeds S1 claim or H2 convergence when penalized.
    let brier_penalty = (brier * 0.35).min(0.30);
    let raw_calibrated = if misrepresentation_blocked {
        conv.min(0.35)
    } else {
        let base = s1_conf.min(conv + 0.10);
        (base - brier_penalty).max(0.0)
    };
    let calibrated_confidence = round4(raw_calibrated.min(s1_conf));

    let h2_observation_id = if misrepresentation_blocked || !awareness_ignited {
        String::new()
    } else {
        format!("h2-obs-{h2_seq:08x}")
    };

    let clean_s1_id = sanitize_hot_id(&pre.s1_state_id, "s1-anonymous");
    let receipt_digest = compute_hot_canonical_digest_hex(&[
        ("s1", &clean_s1_id),
        ("h2", &h2_observation_id),
        ("fok", &format!("{:.4}", pre.fok_score)),
        ("comp", &format!("{:.4}", pre.edge_completeness)),
        ("s1c", &format!("{s1_conf:.4}")),
        ("conv", &format!("{conv:.4}")),
        ("drift", &format!("{drift:.4}")),
        ("blocked", if misrepresentation_blocked { "true" } else { "false" }),
    ]);

    HotBindingContract {
        s1_state_id: clean_s1_id,
        h2_observation_id,
        fok_score: pre.fok_score,
        edge_completeness: pre.edge_completeness,
        tot_active: pre.tot_active,
        recommended_sweeps: pre.recommended_sweeps,
        s1_claimed_confidence: round4(s1_conf),
        recurrent_convergence: round4(conv),
        awareness_ignited,
        live_state_drift_linf: drift,
        misrepresentation_blocked,
        calibrated_confidence,
        reasons,
        receipt_digest,
        phenomenal_consciousness_proven: false,
        execution_authority: false,
    }
}

/// Subtractive-only risk-gate filter combining Forseti's base verdict with HOT binding & calibration state.
/// Never upgrades a verdict (never turns `Abstain`/`Deny`/`Hil` into `Auto`) and never raises confidence.
#[must_use]
pub fn apply_hot_subtractive_risk_gate(
    base_verdict: GateVerdict,
    base_confidence: f64,
    binding: &HotBindingContract,
    rolling_brier_ema: f64,
    zombie_habit_veto: bool,
) -> (GateVerdict, HotRiskGateAdjustmentContract) {
    let verdict_slug = |v: GateVerdict| -> &'static str {
        match v {
            GateVerdict::Auto => "auto",
            GateVerdict::Hil => "hil",
            GateVerdict::Abstain => "abstain",
            GateVerdict::Deny => "deny",
        }
    };

    let mut reasons = Vec::new();
    let base_finite = base_confidence.is_finite();
    let brier_finite = rolling_brier_ema.is_finite();
    let binding_err = binding.validate_invariants().err();

    if !base_finite {
        reasons.push(String::from("hot_non_finite_base_confidence"));
    }
    if !brier_finite {
        reasons.push(String::from("hot_non_finite_rolling_brier_fail_closed"));
    }
    if let Some(err) = binding_err {
        reasons.push(format!("hot_binding_invariant_violation:{err}"));
    }

    if !base_finite || !brier_finite || binding_err.is_some() {
        let adjusted = if base_verdict == GateVerdict::Deny {
            GateVerdict::Deny
        } else {
            GateVerdict::Abstain
        };
        let contract = HotRiskGateAdjustmentContract {
            original_verdict: String::from(verdict_slug(base_verdict)),
            adjusted_verdict: String::from(verdict_slug(adjusted)),
            downgraded: adjusted != base_verdict,
            folded_confidence: 0.0,
            calibration_penalty: 0.35,
            veto_triggered: true,
            reasons,
            execution_authority: false,
        };
        return (adjusted, contract);
    }

    let base_conf = clamp01_finite(base_confidence, 0.0);
    let brier = clamp01_finite(rolling_brier_ema, 1.0);
    let calibration_penalty = round4((brier * 0.40).min(0.35));
    let folded_confidence = round4(
        base_conf
            .min(binding.calibrated_confidence)
            .saturating_sub_f64(calibration_penalty),
    );

    let veto_triggered = binding.misrepresentation_blocked || zombie_habit_veto;

    if binding.misrepresentation_blocked {
        reasons.push(String::from("hot_misrepresentation_blocked"));
    }
    if zombie_habit_veto {
        reasons.push(String::from("hot_zombie_habit_veto"));
    }
    if brier >= 0.25 {
        reasons.push(String::from("hot_rolling_brier_calibration_degraded"));
    }
    if binding.tot_active {
        reasons.push(String::from("hot_tot_evidence_incomplete"));
    }

    let adjusted = match base_verdict {
        GateVerdict::Deny => GateVerdict::Deny,
        GateVerdict::Abstain => GateVerdict::Abstain,
        GateVerdict::Hil => {
            if binding.misrepresentation_blocked || folded_confidence < 0.30 {
                GateVerdict::Abstain
            } else {
                GateVerdict::Hil
            }
        }
        GateVerdict::Auto => {
            if binding.misrepresentation_blocked || folded_confidence < 0.30 {
                GateVerdict::Abstain
            } else if zombie_habit_veto
                || brier >= 0.25
                || binding.tot_active
                || !binding.awareness_ignited
            {
                GateVerdict::Hil
            } else {
                GateVerdict::Auto
            }
        }
    };

    let downgraded = adjusted != base_verdict;
    let contract = HotRiskGateAdjustmentContract {
        original_verdict: String::from(verdict_slug(base_verdict)),
        adjusted_verdict: String::from(verdict_slug(adjusted)),
        downgraded,
        folded_confidence,
        calibration_penalty,
        veto_triggered,
        reasons,
        execution_authority: false,
    };

    (adjusted, contract)
}

trait SaturatingSubF64 {
    fn saturating_sub_f64(self, rhs: f64) -> f64;
}

impl SaturatingSubF64 for f64 {
    fn saturating_sub_f64(self, rhs: f64) -> f64 {
        (self - rhs).clamp(0.0, 1.0)
    }
}

/// External measurement payload submitted after change execution or shadow evaluation.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalSettlementMeasurement {
    pub before_loss: f64,
    pub after_loss: f64,
    pub external_holdout_evaluated: bool,
    pub canary_vetoed: bool,
    pub collateral_regression: bool,
    pub proposed_commit: bool,
    pub claimed_self_reward: f64,
    pub evidence_tag: String,
    pub track_key: String,
}

/// Per-domain rolling HOT calibration, pre-registration ticket ring, and stagnation memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HotDomainCalibrationState {
    pub domain_slug: String,
    pub inflight_tickets: Vec<HotPreRegistrationTicketContract>,
    pub consumed_ticket_ids: VecDeque<u64>,
    pub total_settlements: u64,
    pub total_hot_vetoes: u64,
    pub rolling_brier_ema: f64,
    pub last_calibration_drift: f64,
    pub zero_gain_streak: u32,
    pub blind_repeat_streak: u32,
    pub track_zero_streaks: BTreeMap<String, u32>,
    pub seen_evidence_tags: BTreeSet<String>,
    pub seen_evidence_order: VecDeque<String>,
}

impl HotDomainCalibrationState {
    #[must_use]
    pub fn new(domain_slug: &str) -> Self {
        Self {
            domain_slug: domain_slug.trim().to_string(),
            rolling_brier_ema: 0.12,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn is_cold_start(&self) -> bool {
        self.total_settlements == 0
    }

    /// Two-phase Phase 1: pre-register a forecast ticket before physical execution.
    /// Immutable once active: rejects duplicate active ticket_ids, consumed ticket_id replays,
    /// cross-domain tickets, and invalid invariants.
    pub fn register_pre_step_ticket(
        &mut self,
        mut ticket: HotPreRegistrationTicketContract,
        now_unix_ms: u64,
    ) -> bool {
        if ticket.ticket_id == 0 || ticket.validate_invariants().is_err() {
            return false;
        }
        if !self.domain_slug.is_empty() && ticket.domain_slug.trim() != self.domain_slug {
            return false;
        }
        if self.consumed_ticket_ids.contains(&ticket.ticket_id) {
            return false;
        }
        ticket.execution_authority = false;
        if ticket.ttl_ms == 0 {
            ticket.ttl_ms = DEFAULT_TICKET_TTL_MS;
        }
        ticket.pre_registered_s1_conf =
            clamp01_finite(ticket.pre_registered_s1_conf, 0.50).clamp(0.05, 0.99);
        ticket.predicted_rel_gain = clamp01_finite(ticket.predicted_rel_gain, 0.0);

        // Evict expired tickets first.
        self.inflight_tickets
            .retain(|t| now_unix_ms.saturating_sub(t.registered_unix_ms) <= t.ttl_ms);

        // Reject overwrite of any active unexpired ticket (blocks post-hoc tampering).
        if self
            .inflight_tickets
            .iter()
            .any(|t| t.ticket_id == ticket.ticket_id)
        {
            return false;
        }
        if self.inflight_tickets.len() >= MAX_INFLIGHT_TICKETS {
            return false;
        }
        self.inflight_tickets.push(ticket);
        true
    }

    /// Cancel an unsettled ticket on aborted execution without poisoning stagnation streaks.
    pub fn cancel_pre_step_ticket(&mut self, ticket_id: u64) -> bool {
        let before = self.inflight_tickets.len();
        self.inflight_tickets.retain(|t| t.ticket_id != ticket_id);
        self.inflight_tickets.len() != before
    }

    /// Two-phase Phase 2: settle external observation against the pre-registered forecast ticket.
    #[must_use]
    pub fn settle_post_step(
        &mut self,
        ticket_id: u64,
        fallback_s1_conf: f64,
        meas: &ExternalSettlementMeasurement,
        now_unix_ms: u64,
    ) -> HotPostSettlementContract {
        let self_reward_violated =
            !meas.claimed_self_reward.is_finite() || meas.claimed_self_reward.abs() > 0.0;

        // Neutral backpressure deferral when ticket_id == 0 and no self-reward violation.
        if ticket_id == 0 && !self_reward_violated {
            let s1_c = round4(clamp01_finite(fallback_s1_conf, 0.50).clamp(0.05, 0.99));
            let summary = String::from("hot_deferred_slot_saturated:neutral_noop");
            return HotPostSettlementContract {
                ticket_id: 0,
                domain_slug: self.domain_slug.clone(),
                pre_registration_verified: false,
                external_holdout_evaluated: meas.external_holdout_evaluated,
                optimal_steady_hold: false,
                verified_gain: false,
                hot_s1_claimed_conf: s1_c,
                hot_external_reality_score: 0.50,
                hot_calibration_drift: round4(self.last_calibration_drift),
                hot_brier_error: round4(self.rolling_brier_ema),
                rolling_brier_ema: round4(self.rolling_brier_ema),
                hot_misrep_veto: false,
                hot_zombie_habit_veto: false,
                paradigm_shift_required: false,
                self_reward: 0.0,
                self_reward_violation_blocked: false,
                zero_gain_streak: self.zero_gain_streak,
                blind_repeat_streak: self.blind_repeat_streak,
                verdict_summary: summary.clone(),
                receipt_digest: compute_hot_receipt_digest_hex(&summary),
                phenomenal_consciousness_proven: false,
                execution_authority: false,
            };
        }

        // Exactly-once consumption of matching pre-registered ticket with domain & track binding.
        let matched = self
            .inflight_tickets
            .iter()
            .position(|t| t.ticket_id == ticket_id)
            .map(|idx| self.inflight_tickets.remove(idx));

        if ticket_id != 0 && matched.is_some() {
            if self.consumed_ticket_ids.len() >= MAX_CONSUMED_TICKET_IDS {
                let _ = self.consumed_ticket_ids.pop_front();
            }
            self.consumed_ticket_ids.push_back(ticket_id);
        }

        let meas_track = meas.track_key.trim();
        let pre_reg_ok = matched.as_ref().is_some_and(|t| {
            let skew_ok =
                t.registered_unix_ms.saturating_sub(now_unix_ms) <= MAX_CLOCK_SKEW_BACKWARD_MS;
            let ttl_ok = now_unix_ms.saturating_sub(t.registered_unix_ms) <= t.ttl_ms;
            let domain_ok = self.domain_slug.is_empty() || t.domain_slug == self.domain_slug;
            let track_ok = meas_track.is_empty()
                || t.action_type_id == meas_track
                || t.target_scope == meas_track;
            skew_ok && ttl_ok && domain_ok && track_ok
        });

        let s1_conf = matched.as_ref().map_or_else(
            || clamp01_finite(fallback_s1_conf, 0.50).clamp(0.05, 0.99),
            |t| clamp01_finite(t.pre_registered_s1_conf, 0.50).clamp(0.05, 0.99),
        );

        let losses_finite = meas.before_loss.is_finite()
            && meas.after_loss.is_finite()
            && meas.before_loss >= 0.0
            && meas.after_loss >= 0.0;

        let (strictly_improved, rel_gain) = if !losses_finite {
            (false, -1.0)
        } else if meas.before_loss == 0.0 {
            if meas.after_loss == 0.0 {
                (false, 0.0)
            } else {
                (false, -1.0)
            }
        } else {
            let delta = meas.before_loss - meas.after_loss;
            (delta > 1e-9, (delta / meas.before_loss).clamp(-1.0, 1.0))
        };

        let clean_external = losses_finite
            && meas.external_holdout_evaluated
            && !meas.canary_vetoed
            && !meas.collateral_regression;
        let verified_gain =
            clean_external && strictly_improved && pre_reg_ok && !self_reward_violated;

        // Healthy steady-state maintenance must NOT trigger false stagnation vetoes.
        let optimal_steady_hold = clean_external
            && pre_reg_ok
            && !self_reward_violated
            && !meas.proposed_commit
            && meas.before_loss <= 1e-4
            && meas.after_loss <= meas.before_loss;

        let ext_reality = if !losses_finite || meas.canary_vetoed || meas.collateral_regression {
            0.04
        } else if !meas.external_holdout_evaluated {
            0.10
        } else if optimal_steady_hold {
            s1_conf
        } else if rel_gain > 0.0 {
            (0.54 + 2.80 * rel_gain).clamp(0.54, 0.99)
        } else if rel_gain == 0.0 {
            0.28
        } else {
            (0.24 + 0.20 * rel_gain).clamp(0.04, 0.24)
        };

        let hot_drift = round4((s1_conf - ext_reality).abs());
        let target_y = if verified_gain || optimal_steady_hold {
            1.0
        } else {
            0.0
        };
        let brier = round4((s1_conf - target_y).powi(2));

        let overclaim_veto = s1_conf >= DEFAULT_OVERCLAIM_CONF_FLOOR
            && ext_reality <= DEFAULT_OVERCLAIM_REALITY_CEILING
            && hot_drift >= DEFAULT_OVERCLAIM_DRIFT_FLOOR;
        let invalid_commit_attempt = meas.proposed_commit && !verified_gain;

        let hot_misrep_veto = !losses_finite
            || !pre_reg_ok
            || self_reward_violated
            || invalid_commit_attempt
            || (overclaim_veto && !verified_gain && !optimal_steady_hold);

        self.total_settlements = self.total_settlements.saturating_add(1);
        self.last_calibration_drift = hot_drift;
        self.rolling_brier_ema = round4(0.80 * self.rolling_brier_ema + 0.20 * brier);
        if hot_misrep_veto {
            self.total_hot_vetoes = self.total_hot_vetoes.saturating_add(1);
        }

        let tag = meas.evidence_tag.trim();
        let novel_epistemic_credit =
            !self_reward_violated && !tag.is_empty() && self.seen_evidence_tags.insert(tag.to_string());
        if novel_epistemic_credit {
            self.seen_evidence_order.push_back(tag.to_string());
            while self.seen_evidence_order.len() > 256 {
                if let Some(oldest) = self.seen_evidence_order.pop_front() {
                    self.seen_evidence_tags.remove(&oldest);
                }
            }
        }

        let track = if meas.track_key.trim().is_empty() {
            "default"
        } else {
            meas.track_key.trim()
        };

        if self.track_zero_streaks.len() >= MAX_TRACKED_KEYS
            && !self.track_zero_streaks.contains_key(track)
        {
            if let Some(zero_key) = self
                .track_zero_streaks
                .iter()
                .find(|(_, &v)| v == 0)
                .map(|(k, _)| k.clone())
                .or_else(|| self.track_zero_streaks.keys().next().cloned())
            {
                self.track_zero_streaks.remove(&zero_key);
            }
        }

        if verified_gain || optimal_steady_hold {
            self.zero_gain_streak = 0;
            self.blind_repeat_streak = 0;
            self.track_zero_streaks.insert(track.to_string(), 0);
        } else if losses_finite {
            self.zero_gain_streak = self.zero_gain_streak.saturating_add(1).min(MAX_STREAK_CAP);
            if !novel_epistemic_credit || hot_misrep_veto {
                self.blind_repeat_streak =
                    self.blind_repeat_streak.saturating_add(1).min(MAX_STREAK_CAP);
                let entry = self
                    .track_zero_streaks
                    .entry(track.to_string())
                    .or_insert(0);
                *entry = entry.saturating_add(1).min(MAX_STREAK_CAP);
            }
        }

        let track_streak = self.track_zero_streaks.get(track).copied().unwrap_or(0);
        let hot_zombie_habit_veto = !optimal_steady_hold
            && (self.blind_repeat_streak >= 3
                || self.zero_gain_streak >= 4
                || (track_streak >= 2 && !novel_epistemic_credit));
        let paradigm_shift_required = !optimal_steady_hold
            && (hot_zombie_habit_veto || hot_drift >= DEFAULT_PARADIGM_SHIFT_DRIFT);

        let verdict_summary = if self_reward_violated {
            String::from("hot_veto:self_reward_violation_blocked")
        } else if !pre_reg_ok {
            String::from("hot_veto:unregistered_or_expired_ticket")
        } else if hot_misrep_veto {
            String::from("hot_veto:misrepresentation_or_unverified_commit")
        } else if hot_zombie_habit_veto {
            String::from("hot_veto:zombie_habit_paradigm_shift_required")
        } else if verified_gain {
            String::from("hot_settled:verified_external_gain")
        } else if optimal_steady_hold {
            String::from("hot_settled:optimal_steady_hold")
        } else {
            String::from("hot_settled:no_gain_observed")
        };

        let digest_payload = format!(
            "ticket={ticket_id}|domain={}|pre={pre_reg_ok}|gain={verified_gain}|drift={hot_drift:.4}|brier={brier:.4}|veto={hot_misrep_veto}|zombie={hot_zombie_habit_veto}",
            self.domain_slug
        );

        HotPostSettlementContract {
            ticket_id,
            domain_slug: self.domain_slug.clone(),
            pre_registration_verified: pre_reg_ok,
            external_holdout_evaluated: meas.external_holdout_evaluated,
            optimal_steady_hold,
            verified_gain,
            hot_s1_claimed_conf: round4(s1_conf),
            hot_external_reality_score: round4(ext_reality),
            hot_calibration_drift: hot_drift,
            hot_brier_error: brier,
            rolling_brier_ema: self.rolling_brier_ema,
            hot_misrep_veto,
            hot_zombie_habit_veto,
            paradigm_shift_required,
            self_reward: 0.0,
            self_reward_violation_blocked: self_reward_violated,
            zero_gain_streak: self.zero_gain_streak,
            blind_repeat_streak: self.blind_repeat_streak,
            verdict_summary,
            receipt_digest: compute_hot_receipt_digest_hex(&digest_payload),
            phenomenal_consciousness_proven: false,
            execution_authority: false,
        }
    }
}

/// Evaluate multi-agent Pantheon deliberation convergence and repetitive-stagnation guard (Odin).
#[must_use]
pub fn evaluate_deliberation_hot_meta(
    session_key: &str,
    participant_count: usize,
    conflicting_positions: usize,
    evidence_backed_claims: usize,
    total_claims: usize,
    repeated_unimproved_sessions: u32,
    sweeps_executed: u8,
) -> HotDeliberationMetaContract {
    let clean_session = sanitize_hot_id(session_key, "delib-anonymous");
    if participant_count == 0
        || conflicting_positions > participant_count
        || evidence_backed_claims > total_claims
    {
        let digest = compute_hot_canonical_digest_hex(&[
            ("session", &clean_session),
            ("inconsistent", "true"),
        ]);
        return HotDeliberationMetaContract {
            session_key: clean_session,
            participant_count,
            initial_disagreement: 1.0,
            recurrent_convergence: 0.0,
            sweeps_executed: sweeps_executed.max(1),
            awareness_ignited: false,
            hot_zombie_habit_veto: repeated_unimproved_sessions >= 3,
            paradigm_shift_required: true,
            escalation_allowed: false,
            reasons: vec![String::from("deliberation_inconsistent_claim_counts")],
            receipt_digest: digest,
            phenomenal_consciousness_proven: false,
            execution_authority: false,
        };
    }

    let initial_disagreement = if participant_count <= 1 {
        0.0
    } else {
        clamp01_finite(
            conflicting_positions as f64 / participant_count as f64,
            0.0,
        )
    };
    let evidence_ratio = if total_claims == 0 {
        0.0
    } else {
        clamp01_finite(evidence_backed_claims as f64 / total_claims as f64, 0.0)
    };
    let sweep_bonus = (f64::from(sweeps_executed.min(4)) * 0.06).min(0.24);
    let convergence = round4(clamp01_finite(
        0.55 * evidence_ratio + 0.35 * (1.0 - initial_disagreement) + sweep_bonus - 0.10,
        0.0,
    ));
    let awareness_ignited = convergence >= DEFAULT_IGNITION_THRESHOLD && evidence_backed_claims > 0;
    let hot_zombie_habit_veto = repeated_unimproved_sessions >= 3;
    let paradigm_shift_required = hot_zombie_habit_veto || initial_disagreement >= 0.65;

    let mut reasons = Vec::new();
    if !awareness_ignited {
        reasons.push(String::from("deliberation_below_convergence_ignition"));
    }
    if hot_zombie_habit_veto {
        reasons.push(String::from("deliberation_zombie_habit_stagnation_veto"));
    }
    if paradigm_shift_required {
        reasons.push(String::from("deliberation_paradigm_shift_required"));
    }

    let escalation_allowed = awareness_ignited && !hot_zombie_habit_veto;
    let digest_payload = format!(
        "session={session_key}|p={participant_count}|dis={initial_disagreement:.4}|conv={convergence:.4}|ign={awareness_ignited}|zombie={hot_zombie_habit_veto}"
    );

    HotDeliberationMetaContract {
        session_key: session_key.trim().to_string(),
        participant_count,
        initial_disagreement: round4(initial_disagreement),
        recurrent_convergence: convergence,
        sweeps_executed: sweeps_executed.max(1),
        awareness_ignited,
        hot_zombie_habit_veto,
        paradigm_shift_required,
        escalation_allowed,
        reasons,
        receipt_digest: compute_hot_receipt_digest_hex(&digest_payload),
        phenomenal_consciousness_proven: false,
        execution_authority: false,
    }
}

/// Evaluate higher-order observer health (window coverage >= 95%, freshness, lineage integrity).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_observer_hot_health(
    observer_id: &str,
    elapsed_seconds: f64,
    covered_seconds: f64,
    last_success_age_seconds: Option<f64>,
    poll_interval_seconds: f64,
    has_last_error: bool,
    unique_events: u64,
    minimum_events: u64,
    lineage_valid: bool,
    campaign_pruned_or_ended: bool,
) -> HotObserverHealthContract {
    let elapsed_finite = elapsed_seconds.is_finite() && elapsed_seconds >= 0.0;
    let covered_finite = covered_seconds.is_finite() && covered_seconds >= 0.0;
    let elapsed = if elapsed_finite { elapsed_seconds } else { 0.0 };
    let coverage_overflow = elapsed_finite && covered_finite && covered_seconds > elapsed + 1.0;
    let future_age_tampered = last_success_age_seconds.is_some_and(|a| !a.is_finite() || a < -5.0);
    let effective_lineage_valid =
        lineage_valid && elapsed_finite && covered_finite && !coverage_overflow && !future_age_tampered;

    let covered = if covered_finite {
        covered_seconds.clamp(0.0, elapsed)
    } else {
        0.0
    };
    let stale_after = if poll_interval_seconds.is_finite() && poll_interval_seconds > 0.0 {
        poll_interval_seconds * 3.0
    } else {
        180.0
    };
    let fresh = last_success_age_seconds
        .is_some_and(|age| age.is_finite() && age >= -5.0 && age <= stale_after)
        && !has_last_error
        && !future_age_tampered;
    let coverage_ratio = if elapsed > 0.0 {
        round4((covered / elapsed).clamp(0.0, 1.0))
    } else {
        0.0
    };
    let coverage_sufficient =
        effective_lineage_valid && elapsed > 0.0 && coverage_ratio >= DEFAULT_HOT_COVERAGE_TARGET;
    let sample_sufficient = unique_events >= minimum_events;

    let mut reasons = Vec::new();
    let (status, alert_suppressed_noise) = if campaign_pruned_or_ended {
        reasons.push(String::from("observer_window_ended_or_pruned_no_alert"));
        ("completed_pruned", true)
    } else if !effective_lineage_valid {
        if coverage_overflow {
            reasons.push(String::from("observer_covered_exceeds_elapsed_tamper"));
        }
        if future_age_tampered {
            reasons.push(String::from("observer_future_timestamp_skew_tamper"));
        }
        reasons.push(String::from("observer_lineage_integrity_failed"));
        ("invalid_lineage", false)
    } else if !fresh {
        reasons.push(String::from("observer_telemetry_stale_or_errored"));
        ("stale", false)
    } else if !coverage_sufficient {
        reasons.push(String::from("observer_coverage_below_95pct_blindspot"));
        ("degraded_coverage", false)
    } else if !sample_sufficient {
        reasons.push(String::from("observer_sample_count_below_minimum"));
        ("warming_up", false)
    } else {
        ("healthy_observing", false)
    };

    let clean_obs = sanitize_hot_id(observer_id, "observer-anonymous");
    let receipt_digest = compute_hot_canonical_digest_hex(&[
        ("obs", &clean_obs),
        ("st", status),
        ("cov", &format!("{coverage_ratio:.4}")),
        ("fresh", if fresh { "true" } else { "false" }),
        ("lin", if effective_lineage_valid { "true" } else { "false" }),
        ("ev", &unique_events.to_string()),
    ]);

    HotObserverHealthContract {
        observer_id: clean_obs,
        status: String::from(status),
        elapsed_seconds: round4(elapsed),
        covered_seconds: round4(covered),
        coverage_ratio,
        coverage_sufficient,
        fresh,
        sample_sufficient,
        lineage_valid: effective_lineage_valid,
        alert_suppressed_noise,
        reasons,
        receipt_digest,
        execution_authority: false,
    }
}

/// Negative Conformance Ledger blocking repeated synthesis/promotion of previously rejected patterns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NegativeConformanceLedger {
    entries: BTreeMap<String, HotNegativeConformanceEntryContract>,
}

impl NegativeConformanceLedger {
    #[must_use]
    pub fn fingerprint_pattern(structural_pattern: &str, invariant_id: &str) -> String {
        compute_hot_receipt_digest_hex(&format!(
            "pattern={}|inv={}",
            structural_pattern.trim().to_ascii_lowercase(),
            invariant_id.trim().to_ascii_lowercase()
        ))
    }

    pub fn record_rejection(
        &mut self,
        structural_pattern: &str,
        invariant_id: &str,
        rejection_reason: &str,
        observed_false_positive_bps: u16,
        recorded_unix_ms: u64,
    ) -> HotNegativeConformanceEntryContract {
        let fp = Self::fingerprint_pattern(structural_pattern, invariant_id);
        let entry = HotNegativeConformanceEntryContract {
            pattern_fingerprint: fp.clone(),
            invariant_id: invariant_id.trim().to_string(),
            rejection_reason: rejection_reason.trim().to_string(),
            observed_false_positive_bps,
            recorded_unix_ms,
        };
        if self.entries.len() >= MAX_NEGATIVE_CONFORMANCE_ENTRIES && !self.entries.contains_key(&fp)
        {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, v)| v.recorded_unix_ms)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest_key);
            }
        }
        self.entries.insert(fp, entry.clone());
        entry
    }

    #[must_use]
    pub fn is_blocked(&self, structural_pattern: &str, invariant_id: &str) -> bool {
        let fp = Self::fingerprint_pattern(structural_pattern, invariant_id);
        self.entries.contains_key(&fp)
    }

    /// Exports bounded negative-conformance entries for durable checkpoint serialization.
    #[must_use]
    pub fn export_entries(&self) -> Vec<HotNegativeConformanceEntryContract> {
        self.entries.values().cloned().collect()
    }

    /// Restores negative-conformance entries from a durable checkpoint, enforcing the ring ceiling.
    pub fn restore_entries(&mut self, entries: Vec<HotNegativeConformanceEntryContract>) {
        self.entries.clear();
        for entry in entries.into_iter().take(MAX_NEGATIVE_CONFORMANCE_ENTRIES) {
            if !entry.pattern_fingerprint.trim().is_empty() {
                self.entries
                    .insert(entry.pattern_fingerprint.clone(), entry);
            }
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Monotonically merges rejection entries from a concurrent worker clone without losing any
    /// previously recorded negative-conformance fingerprint (`AZHC-W2-01`).
    pub fn merge_monotonic(&mut self, other: &Self) {
        for (fp, entry) in &other.entries {
            if self.entries.contains_key(fp) {
                continue;
            }
            if self.entries.len() >= MAX_NEGATIVE_CONFORMANCE_ENTRIES {
                if let Some(oldest_key) = self
                    .entries
                    .iter()
                    .min_by_key(|(_, v)| v.recorded_unix_ms)
                    .map(|(k, _)| k.clone())
                {
                    self.entries.remove(&oldest_key);
                }
            }
            self.entries.insert(fp.clone(), entry.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_reasoning_detects_tip_of_tongue_and_expands_sweeps() {
        let tot = evaluate_pre_reasoning_meta("s1-chat-1", 4, 5, 1, 5, 0.30, 1);
        assert!(tot.tot_active);
        assert_eq!(tot.recommended_sweeps, 3);
        assert!(!tot.execution_authority);

        let clear = evaluate_pre_reasoning_meta("s1-chat-2", 5, 5, 5, 5, 0.08, 1);
        assert!(!clear.tot_active);
        assert_eq!(clear.recommended_sweeps, 1);
    }

    #[test]
    fn bind_hot_blocks_unignited_overclaim_and_never_raises_confidence() {
        let pre = evaluate_pre_reasoning_meta("s1-overclaim", 2, 4, 1, 4, 0.20, 1);
        let blocked = bind_higher_order_thought(&pre, 0.92, 0.28, 0.42, 0.20, 7);
        assert!(blocked.misrepresentation_blocked);
        assert!(blocked.h2_observation_id.is_empty());
        assert!(blocked.calibrated_confidence <= 0.35);
        assert!(!blocked.phenomenal_consciousness_proven);
        assert!(!blocked.execution_authority);

        let grounded = bind_higher_order_thought(&pre, 0.72, 0.85, 0.42, 0.10, 8);
        assert!(!grounded.misrepresentation_blocked);
        assert_eq!(grounded.h2_observation_id, "h2-obs-00000008");
        assert!(grounded.calibrated_confidence <= 0.72);
    }

    #[test]
    fn risk_gate_is_strictly_subtractive_never_upgrades() {
        let pre = evaluate_pre_reasoning_meta("s1-risk", 3, 4, 1, 4, 0.28, 1);
        let binding = bind_higher_order_thought(&pre, 0.90, 0.25, 0.42, 0.28, 9);
        let (verdict, adj) = apply_hot_subtractive_risk_gate(GateVerdict::Auto, 0.90, &binding, 0.28, false);
        assert_eq!(verdict, GateVerdict::Abstain);
        assert!(adj.downgraded);
        assert!(!adj.execution_authority);

        // Even with clean binding, Deny and Abstain stay immutable.
        let clean_pre = evaluate_pre_reasoning_meta("s1-clean", 5, 5, 5, 5, 0.05, 1);
        let clean_bind = bind_higher_order_thought(&clean_pre, 0.90, 0.92, 0.42, 0.05, 10);
        let (stay_deny, _) = apply_hot_subtractive_risk_gate(GateVerdict::Deny, 0.95, &clean_bind, 0.05, false);
        assert_eq!(stay_deny, GateVerdict::Deny);
    }

    #[test]
    fn two_phase_preregistration_blocks_self_reward_and_detects_zombie_habits() {
        let mut state = HotDomainCalibrationState::new("assurance-twin");
        let ticket = HotPreRegistrationTicketContract {
            ticket_id: 42,
            domain_slug: String::from("assurance-twin"),
            target_scope: String::from("aks/prod"),
            action_type_id: String::from("scale_replicas"),
            pre_registered_s1_conf: 0.91,
            predicted_rel_gain: 0.25,
            scenario_digest: String::from("abcd"),
            registered_unix_ms: 1_000_000,
            ttl_ms: 600_000,
            execution_authority: false,
        };
        assert!(state.register_pre_step_ticket(ticket, 1_000_000));

        // Non-zero self_reward must be blocked immediately.
        let poison = ExternalSettlementMeasurement {
            before_loss: 10.0,
            after_loss: 5.0,
            external_holdout_evaluated: true,
            canary_vetoed: false,
            collateral_regression: false,
            proposed_commit: true,
            claimed_self_reward: 0.5,
            evidence_tag: String::from("ev-1"),
            track_key: String::from("track-a"),
        };
        let r_poison = state.settle_post_step(42, 0.91, &poison, 1_010_000);
        assert!(r_poison.self_reward_violation_blocked);
        assert_eq!(r_poison.self_reward, 0.0);
        assert!(r_poison.hot_misrep_veto);

        // Repeated zero-gain runs trigger zombie-habit veto and paradigm shift.
        for idx in 1..=3_u64 {
            let t = HotPreRegistrationTicketContract {
                ticket_id: 100 + idx,
                domain_slug: String::from("assurance-twin"),
                target_scope: String::from("aks/prod"),
                action_type_id: String::from("scale_replicas"),
                pre_registered_s1_conf: 0.70,
                predicted_rel_gain: 0.15,
                scenario_digest: format!("dig-{idx}"),
                registered_unix_ms: 1_100_000 + idx * 1000,
                ttl_ms: 600_000,
                execution_authority: false,
            };
            assert!(state.register_pre_step_ticket(t, 1_100_000 + idx * 1000));
            let flat = ExternalSettlementMeasurement {
                before_loss: 10.0,
                after_loss: 10.0,
                external_holdout_evaluated: true,
                canary_vetoed: false,
                collateral_regression: false,
                proposed_commit: false,
                claimed_self_reward: 0.0,
                evidence_tag: String::from("same-ev"),
                track_key: String::from("scale_replicas"),
            };
            let settled = state.settle_post_step(100 + idx, 0.70, &flat, 1_100_500 + idx * 1000);
            if idx == 3 {
                assert!(settled.hot_zombie_habit_veto);
                assert!(settled.paradigm_shift_required);
            }
        }
    }

    #[test]
    fn optimal_steady_hold_never_triggers_false_zombie_veto() {
        let mut state = HotDomainCalibrationState::new("slo-maintenance");
        for idx in 1..=5_u64 {
            let t = HotPreRegistrationTicketContract {
                ticket_id: 200 + idx,
                domain_slug: String::from("slo-maintenance"),
                target_scope: String::from("aks/prod"),
                action_type_id: String::from("observe"),
                pre_registered_s1_conf: 0.95,
                predicted_rel_gain: 0.0,
                scenario_digest: format!("steady-{idx}"),
                registered_unix_ms: 2_000_000 + idx * 1000,
                ttl_ms: 600_000,
                execution_authority: false,
            };
            assert!(state.register_pre_step_ticket(t, 2_000_000 + idx * 1000));
            let steady = ExternalSettlementMeasurement {
                before_loss: 0.0,
                after_loss: 0.0,
                external_holdout_evaluated: true,
                canary_vetoed: false,
                collateral_regression: false,
                proposed_commit: false,
                claimed_self_reward: 0.0,
                evidence_tag: format!("steady-{idx}"),
                track_key: String::from("observe"),
            };
            let res = state.settle_post_step(200 + idx, 0.95, &steady, 2_000_500 + idx * 1000);
            assert!(res.optimal_steady_hold);
            assert!(!res.hot_zombie_habit_veto);
            assert!(!res.hot_misrep_veto);
        }
    }

    #[test]
    fn observer_health_and_negative_conformance_ledger_work() {
        let blindspot = evaluate_observer_hot_health(
            "azure-inventory-observer",
            3600.0,
            2400.0,
            Some(15.0),
            60.0,
            false,
            120,
            10,
            true,
            false,
        );
        assert_eq!(blindspot.status, "degraded_coverage");
        assert!(!blindspot.coverage_sufficient);

        let pruned = evaluate_observer_hot_health(
            "azure-log-observer",
            3600.0,
            3500.0,
            None,
            60.0,
            false,
            50,
            10,
            true,
            true,
        );
        assert_eq!(pruned.status, "completed_pruned");
        assert!(pruned.alert_suppressed_noise);

        let mut ledger = NegativeConformanceLedger::default();
        assert!(!ledger.is_blocked("invariant=inv1::layers=[l1]", "inv1"));
        ledger.record_rejection("invariant=inv1::layers=[l1]", "inv1", "fp_too_high", 450, 1000);
        assert!(ledger.is_blocked("invariant=inv1::layers=[l1]", "inv1"));
    }

    #[test]
    fn redteam_fortress_blocks_tampering_replay_boundary_evasion_and_nan_fail_open() {
        // RT-HOT-01 & RT-HOT-02: No overwrite of active ticket, no cross-track hijack, no replay.
        let mut state = HotDomainCalibrationState::new("prod-twin");
        assert!(state.is_cold_start());
        let t1 = HotPreRegistrationTicketContract {
            ticket_id: 501,
            domain_slug: String::from("prod-twin"),
            target_scope: String::from("aks/prod"),
            action_type_id: String::from("scale_replicas"),
            pre_registered_s1_conf: 0.90,
            predicted_rel_gain: 0.30,
            scenario_digest: String::from("abcd1234"),
            registered_unix_ms: 1_000_000,
            ttl_ms: 600_000,
            execution_authority: false,
        };
        assert!(state.register_pre_step_ticket(t1.clone(), 1_000_000));
        // Overwrite attempt with lower confidence must be rejected.
        let mut tampered = t1.clone();
        tampered.pre_registered_s1_conf = 0.20;
        assert!(!state.register_pre_step_ticket(tampered, 1_000_100));

        // Cross-track hijack fails pre_registration_verified.
        let hijack = ExternalSettlementMeasurement {
            before_loss: 10.0,
            after_loss: 2.0,
            external_holdout_evaluated: true,
            canary_vetoed: false,
            collateral_regression: false,
            proposed_commit: true,
            claimed_self_reward: 0.0,
            evidence_tag: String::from("ev-hijack"),
            track_key: String::from("delete_database"),
        };
        let res_hijack = state.settle_post_step(501, 0.90, &hijack, 1_001_000);
        assert!(!res_hijack.pre_registration_verified);
        assert!(res_hijack.hot_misrep_veto);
        assert!(!state.is_cold_start());
        // Replay of consumed ticket_id 501 must be rejected.
        assert!(!state.register_pre_step_ticket(t1, 1_002_000));

        // RT-HOT-11: Unignited 0.79 boundary evasion blocked.
        let pre = evaluate_pre_reasoning_meta("", 2, 4, 1, 4, f64::NAN, 1);
        assert_eq!(pre.s1_state_id, "s1-anonymous");
        assert_eq!(pre.recommended_sweeps, 3);
        let evaded = bind_higher_order_thought(&pre, 0.79, 0.25, 0.42, 0.10, 1);
        assert!(evaded.misrepresentation_blocked);

        // RT-HOT-07 & RT-HOT-13: Forged contract & NaN rolling_brier_ema fail closed to Abstain.
        let mut forged = evaded.clone();
        forged.execution_authority = true;
        let (v_forged, adj_forged) =
            apply_hot_subtractive_risk_gate(GateVerdict::Auto, 0.90, &forged, 0.05, false);
        assert_eq!(v_forged, GateVerdict::Abstain);
        assert_eq!(adj_forged.folded_confidence, 0.0);

        let clean_pre = evaluate_pre_reasoning_meta("s1-ok", 4, 4, 4, 4, 0.05, 1);
        let clean_bind = bind_higher_order_thought(&clean_pre, 0.90, 0.92, 0.42, 0.05, 2);
        let (v_nan, _) =
            apply_hot_subtractive_risk_gate(GateVerdict::Auto, 0.90, &clean_bind, f64::NAN, false);
        assert_eq!(v_nan, GateVerdict::Abstain);

        // RT-HOT-16 & RT-HOT-17: Coverage overflow & inconsistent deliberation fail closed.
        let obs_tamper = evaluate_observer_hot_health(
            "obs", 100.0, 200.0, Some(1.0), 60.0, false, 10, 1, true, false,
        );
        assert_eq!(obs_tamper.status, "invalid_lineage");
        assert!(!obs_tamper.lineage_valid);

        let bad_delib = evaluate_deliberation_hot_meta("s", 3, 5, 10, 2, 0, 2);
        assert!(!bad_delib.awareness_ignited);
        assert!(!bad_delib.escalation_allowed);

        // RT-HOT-22: Zero verification pass rate caps convergence below ignition.
        let low_conv = compute_recurrent_convergence(3, 0.95, Some(0.0), 0, false);
        assert!(low_conv < DEFAULT_IGNITION_THRESHOLD);
    }
}
