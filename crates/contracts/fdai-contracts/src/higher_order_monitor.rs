//! FDAI Higher-Order Thought (HOT) Metacognitive Monitor Contracts.
//!
//! Defines serialization-safe wire contracts for FDAI's second-order reasoning and epistemic
//! safety layer across the 15-agent Pantheon:
//! - Pre-reasoning Feeling-of-Knowing (FoK) & Tip-of-the-Tongue (ToT) depth guidance
//! - First-order (S1) to second-order (H2) binding & misrepresentation blocking
//! - Two-phase pre-registration forecast tickets and external-only post-step settlement
//! - Calibration drift / Brier error tracking and subtractive risk-gate adjustment
//! - Zombie-habit stagnation veto, paradigm-shift trigger, and negative conformance ledger
//! - Higher-order observer coverage & lineage health assessment
//!
//! Constitutional invariants:
//! - `execution_authority` is always `false` (advisory/subtractive/veto only)
//! - `self_reward` is always `0.0` (internal self-grading can never grant reward or promotion)
//! - `phenomenal_consciousness_proven` is always `false` (functional epistemic monitor only)
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

/// Deterministic FNV-1a 64-bit hex digest for HOT tickets, bindings, and audit receipts.
#[inline]
#[must_use]
pub fn compute_hot_receipt_digest_hex(payload: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in payload.as_bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Length-prefixed canonical FNV-1a 64-bit hex digest eliminating delimiter ambiguity.
#[must_use]
pub fn compute_hot_canonical_digest_hex(fields: &[(&str, &str)]) -> String {
    let mut payload = String::new();
    for (k, v) in fields {
        payload.push_str(&format!("{}:{}={}:{};", k.len(), k, v.len(), v));
    }
    compute_hot_receipt_digest_hex(&payload)
}

#[inline]
fn is_valid_hex_digest16(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[inline]
fn is_unit_finite(v: f64) -> bool {
    v.is_finite() && (0.0..=1.0).contains(&v)
}

/// Pre-reasoning metacognitive assessment (Bragi / Odin entry gate).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotPreReasoningContract {
    pub s1_state_id: String,
    pub fok_score: f64,
    pub edge_completeness: f64,
    pub tot_active: bool,
    pub recommended_sweeps: u8,
    pub domain_historical_brier: f64,
    pub execution_authority: bool,
}

/// S1-to-H2 higher-order binding & misrepresentation guard receipt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotBindingContract {
    pub s1_state_id: String,
    pub h2_observation_id: String,
    pub fok_score: f64,
    pub edge_completeness: f64,
    pub tot_active: bool,
    pub recommended_sweeps: u8,
    pub s1_claimed_confidence: f64,
    pub recurrent_convergence: f64,
    pub awareness_ignited: bool,
    pub live_state_drift_linf: f64,
    pub misrepresentation_blocked: bool,
    pub calibrated_confidence: f64,
    pub reasons: Vec<String>,
    pub receipt_digest: String,
    pub phenomenal_consciousness_proven: bool,
    pub execution_authority: bool,
}

/// Two-phase pre-registration forecast ticket recorded BEFORE physical change execution.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotPreRegistrationTicketContract {
    pub ticket_id: u64,
    pub domain_slug: String,
    pub target_scope: String,
    pub action_type_id: String,
    pub pre_registered_s1_conf: f64,
    pub predicted_rel_gain: f64,
    pub scenario_digest: String,
    pub registered_unix_ms: u64,
    pub ttl_ms: u64,
    pub execution_authority: bool,
}

/// External-measurement settlement receipt comparing a pre-registered ticket with real outcomes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotPostSettlementContract {
    pub ticket_id: u64,
    pub domain_slug: String,
    pub pre_registration_verified: bool,
    pub external_holdout_evaluated: bool,
    pub optimal_steady_hold: bool,
    pub verified_gain: bool,
    pub hot_s1_claimed_conf: f64,
    pub hot_external_reality_score: f64,
    pub hot_calibration_drift: f64,
    pub hot_brier_error: f64,
    pub rolling_brier_ema: f64,
    pub hot_misrep_veto: bool,
    pub hot_zombie_habit_veto: bool,
    pub paradigm_shift_required: bool,
    pub self_reward: f64,
    pub self_reward_violation_blocked: bool,
    pub zero_gain_streak: u32,
    pub blind_repeat_streak: u32,
    pub verdict_summary: String,
    pub receipt_digest: String,
    pub phenomenal_consciousness_proven: bool,
    pub execution_authority: bool,
}

/// Subtractive-only risk-gate adjustment emitted by HOT for Forseti.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotRiskGateAdjustmentContract {
    pub original_verdict: String,
    pub adjusted_verdict: String,
    pub downgraded: bool,
    pub folded_confidence: f64,
    pub calibration_penalty: f64,
    pub veto_triggered: bool,
    pub reasons: Vec<String>,
    pub execution_authority: bool,
}

/// Higher-order observer coverage, freshness, and lineage integrity receipt (Heimdall -> Saga).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotObserverHealthContract {
    pub observer_id: String,
    pub status: String,
    pub elapsed_seconds: f64,
    pub covered_seconds: f64,
    pub coverage_ratio: f64,
    pub coverage_sufficient: bool,
    pub fresh: bool,
    pub sample_sufficient: bool,
    pub lineage_valid: bool,
    pub alert_suppressed_noise: bool,
    pub reasons: Vec<String>,
    pub receipt_digest: String,
    pub execution_authority: bool,
}

/// Deliberation convergence and stagnation guard receipt (Odin off-path deliberation).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotDeliberationMetaContract {
    pub session_key: String,
    pub participant_count: usize,
    pub initial_disagreement: f64,
    pub recurrent_convergence: f64,
    pub sweeps_executed: u8,
    pub awareness_ignited: bool,
    pub hot_zombie_habit_veto: bool,
    pub paradigm_shift_required: bool,
    pub escalation_allowed: bool,
    pub reasons: Vec<String>,
    pub receipt_digest: String,
    pub phenomenal_consciousness_proven: bool,
    pub execution_authority: bool,
}

/// Negative-conformance failure fingerprint blocking duplicate rejected rule candidates (Norns/Mimir).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotNegativeConformanceEntryContract {
    pub pattern_fingerprint: String,
    pub invariant_id: String,
    pub rejection_reason: String,
    pub observed_false_positive_bps: u16,
    pub recorded_unix_ms: u64,
}

impl HotBindingContract {
    /// Fail-closed validation for deserialized or external HOT binding receipts.
    pub fn validate_invariants(&self) -> Result<(), &'static str> {
        if self.execution_authority {
            return Err("hot_binding_execution_authority_must_be_false");
        }
        if self.phenomenal_consciousness_proven {
            return Err("hot_binding_phenomenal_consciousness_must_be_false");
        }
        if self.s1_state_id.trim().is_empty() || self.s1_state_id.len() > 128 {
            return Err("hot_binding_invalid_s1_state_id");
        }
        if !is_unit_finite(self.fok_score)
            || !is_unit_finite(self.edge_completeness)
            || !is_unit_finite(self.s1_claimed_confidence)
            || !is_unit_finite(self.recurrent_convergence)
            || !is_unit_finite(self.live_state_drift_linf)
            || !is_unit_finite(self.calibrated_confidence)
        {
            return Err("hot_binding_non_finite_or_out_of_range_score");
        }
        if self.calibrated_confidence > self.s1_claimed_confidence + 1e-6 {
            return Err("hot_binding_calibrated_confidence_exceeds_s1_claim");
        }
        if !is_valid_hex_digest16(&self.receipt_digest) {
            return Err("hot_binding_invalid_receipt_digest");
        }
        Ok(())
    }
}

impl HotPreRegistrationTicketContract {
    /// Fail-closed validation for pre-registration forecast tickets.
    pub fn validate_invariants(&self) -> Result<(), &'static str> {
        if self.execution_authority {
            return Err("hot_ticket_execution_authority_must_be_false");
        }
        if self.ticket_id == 0 {
            return Err("hot_ticket_id_zero");
        }
        if self.domain_slug.trim().is_empty() || self.domain_slug.len() > 128 {
            return Err("hot_ticket_invalid_domain_slug");
        }
        if !is_unit_finite(self.pre_registered_s1_conf)
            || !is_unit_finite(self.predicted_rel_gain)
        {
            return Err("hot_ticket_non_finite_forecast");
        }
        Ok(())
    }
}

impl HotPostSettlementContract {
    /// Fail-closed validation for settled external measurement receipts.
    pub fn validate_invariants(&self) -> Result<(), &'static str> {
        if self.execution_authority {
            return Err("hot_settlement_execution_authority_must_be_false");
        }
        if self.phenomenal_consciousness_proven {
            return Err("hot_settlement_phenomenal_consciousness_must_be_false");
        }
        if !self.self_reward.is_finite() || self.self_reward.abs() > 0.0 {
            return Err("hot_settlement_self_reward_must_be_zero");
        }
        if !is_unit_finite(self.hot_s1_claimed_conf)
            || !is_unit_finite(self.hot_external_reality_score)
            || !is_unit_finite(self.hot_calibration_drift)
            || !is_unit_finite(self.hot_brier_error)
            || !is_unit_finite(self.rolling_brier_ema)
        {
            return Err("hot_settlement_non_finite_metric");
        }
        if !is_valid_hex_digest16(&self.receipt_digest) {
            return Err("hot_settlement_invalid_receipt_digest");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_contracts_preserve_digest_determinism_and_no_authority_defaults() {
        let binding = HotBindingContract::default();
        assert!(!binding.execution_authority);
        assert!(!binding.phenomenal_consciousness_proven);

        let d1 = compute_hot_receipt_digest_hex("s1:001|drift:0.12");
        let d2 = compute_hot_receipt_digest_hex("s1:001|drift:0.12");
        let d3 = compute_hot_receipt_digest_hex("s1:002|drift:0.12");
        assert_eq!(d1.len(), 16);
        assert_eq!(d1, d2);
        assert_ne!(d1, d3);

        let settlement = HotPostSettlementContract::default();
        assert_eq!(settlement.self_reward, 0.0);
        assert!(!settlement.execution_authority);
    }
}

