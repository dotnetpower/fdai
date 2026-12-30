// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Benchmark-Agnostic Sutton Temporal-Abstraction Option Catalog (`Option <I, pi, beta>`)
//! and Continuous Dynamic HOT/Causal State Encoder for FDAI's Universal Continual-RL Agent.
//!
//! Hard invariants:
//! - `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`.
//! - **Zero-Overfitting / Anti-Leakage**: `encode_agnostic_state_features` NEVER accepts or
//!   encodes `benchmark_id`, `task_id`, application names, or solver identifiers. All state
//!   buckets and option eligibility masks depend strictly on domain-neutral operational signals.
//! - **Fail-Closed Numerical Hygiene**: All non-finite (`NaN`/`Inf`) inputs are clamped cleanly
//!   to safe neutral defaults before any scoring or routing computation.
//! - `execution_authority` is ALWAYS `false`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub const OPTION_COUNT: usize = 7;
pub const STATE_BUCKET_COUNT: usize = 16;

/// Seven universal, benchmark-agnostic cognitive/operational temporal abstractions (`Options`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum CognitiveOption {
    /// O1: Broad cross-layer evidence sweep (cluster/source/logs/telemetry correlation).
    CrossLayerEvidenceSweep = 0,
    /// O2: Counterfactual root-cause elimination (baseline false-blame removal + multi-fault check).
    CounterfactualRootCauseElimination = 1,
    /// O3: Dynamic environment probing and corpus/seed extraction.
    DynamicProbeAndCorpusSeeding = 2,
    /// O4: Targeted mutation, patch, or structured hypothesis synthesis.
    TargetedMutationOrPatchSynthesis = 3,
    /// O5: Independent post-action effect verification (rollout/health/alert/test proof).
    PostActionEffectVerification = 4,
    /// O6: Stuck-loop escape and Pearl Rung-3 counterfactual strategy pivot.
    StuckLoopEscapeAndStrategyPivot = 5,
    /// O7: Selective model-tier / reasoning-depth escalation on persistent drift or stagnation.
    ModelTierEscalation = 6,
}

impl CognitiveOption {
    pub const ALL: [Self; OPTION_COUNT] = [
        Self::CrossLayerEvidenceSweep,
        Self::CounterfactualRootCauseElimination,
        Self::DynamicProbeAndCorpusSeeding,
        Self::TargetedMutationOrPatchSynthesis,
        Self::PostActionEffectVerification,
        Self::StuckLoopEscapeAndStrategyPivot,
        Self::ModelTierEscalation,
    ];

    #[must_use]
    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::CrossLayerEvidenceSweep),
            1 => Some(Self::CounterfactualRootCauseElimination),
            2 => Some(Self::DynamicProbeAndCorpusSeeding),
            3 => Some(Self::TargetedMutationOrPatchSynthesis),
            4 => Some(Self::PostActionEffectVerification),
            5 => Some(Self::StuckLoopEscapeAndStrategyPivot),
            6 => Some(Self::ModelTierEscalation),
            _ => None,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::CrossLayerEvidenceSweep => "O1_CROSS_LAYER_SWEEP",
            Self::CounterfactualRootCauseElimination => "O2_COUNTERFACTUAL_ELIMINATION",
            Self::DynamicProbeAndCorpusSeeding => "O3_DYNAMIC_PROBE_SEEDING",
            Self::TargetedMutationOrPatchSynthesis => "O4_TARGETED_SYNTHESIS",
            Self::PostActionEffectVerification => "O5_EFFECT_VERIFICATION",
            Self::StuckLoopEscapeAndStrategyPivot => "O6_STUCK_LOOP_PIVOT",
            Self::ModelTierEscalation => "O7_MODEL_TIER_ESCALATION",
        }
    }

    /// Relative normalized resource cost in `[0.0, 1.0]` used in utility = E[r_ext] - lambda * cost.
    #[must_use]
    pub const fn relative_cost(self) -> f64 {
        match self {
            Self::CrossLayerEvidenceSweep => 0.12,
            Self::CounterfactualRootCauseElimination => 0.15,
            Self::DynamicProbeAndCorpusSeeding => 0.25,
            Self::TargetedMutationOrPatchSynthesis => 0.30,
            Self::PostActionEffectVerification => 0.18,
            Self::StuckLoopEscapeAndStrategyPivot => 0.22,
            Self::ModelTierEscalation => 0.75,
        }
    }

    #[must_use]
    pub const fn directive_text(self) -> &'static str {
        match self {
            Self::CrossLayerEvidenceSweep => {
                "Perform a bounded cross-layer read-only sweep across independent telemetry, topology, logs, and resource states before narrowing to a single hypothesis."
            }
            Self::CounterfactualRootCauseElimination => {
                "Eliminate benign baseline configurations via Pearl Rung-2 counterfactual checks and inspect for independent co-occurring secondary faults before finalizing."
            }
            Self::DynamicProbeAndCorpusSeeding => {
                "Run bounded read-only dynamic probes, extract real input/runtime seeds or coverage deltas, and ground the next intervention in measured execution behavior."
            }
            Self::TargetedMutationOrPatchSynthesis => {
                "Synthesize the minimal surgical patch or structured candidate addressing every verified causal factor without broad destructive edits."
            }
            Self::PostActionEffectVerification => {
                "Independently verify operational effect after modification (consumer reload/rollout, health probes, alert clearance, or clean verifier exit) before concluding."
            }
            Self::StuckLoopEscapeAndStrategyPivot => {
                "Break repeated no-change or zero-progress streaks immediately; abandon the stalled hypothesis and pivot to an orthogonal causal branch via Pearl Rung-3."
            }
            Self::ModelTierEscalation => {
                "High epistemic drift or repeated stagnation detected; escalate reasoning budget or higher-capability model tier while preserving all safety boundaries."
            }
        }
    }
}

/// Sanitize an arbitrary `f64` into `[lo, hi]` with fail-closed `0.0` fallback for `NaN`/`Inf`.
#[inline]
#[must_use]
pub fn sanitize_unit_float(val: f64, lo: f64, hi: f64) -> f64 {
    if !val.is_finite() {
        0.0_f64.clamp(lo, hi)
    } else {
        val.clamp(lo, hi)
    }
}

/// Domain-neutral, benchmark-agnostic agent state vector (`phi(s)`).
///
/// Explicitly strips `benchmark_id`, `task_id`, and application names so learned option values
/// transfer across unseen operational and security domains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgnosticStateFeatures {
    /// Normalized density of observed error/anomaly signals in `[0.0, 1.0]`.
    pub obs_error_density: f64,
    /// Normalized progress delta since previous step in `[-1.0, 1.0]` (`> 0` improving, `<= 0` stalled).
    pub delta_obs_progress: f64,
    /// Consecutive steps with zero external progress or `(no change)`.
    pub no_change_streak: u32,
    /// Higher-Order Thought (H2) calibration drift in `[0.0, 1.0]`.
    pub hot_drift: f64,
    /// Estimated Pearl Probability of Necessity (`PN`) in `[0.0, 1.0]`.
    pub causal_pn: f64,
    /// Remaining step/time budget fraction in `[0.0, 1.0]`.
    pub remaining_budget_ratio: f64,
    /// Deterministic 4-bit state bucket in `0..16` for tabular TD/UCB + Dyna lookup.
    pub state_bucket: usize,
    /// Explicit marker confirming zero benchmark/task identifier leakage.
    pub benchmark_id_stripped: bool,
}

/// Encodes domain-neutral operational observations into `AgnosticStateFeatures`.
#[must_use]
pub fn encode_agnostic_state_features(
    obs_error_density: f64,
    delta_obs_progress: f64,
    no_change_streak: u32,
    hot_drift: f64,
    causal_pn: f64,
    remaining_budget_ratio: f64,
) -> AgnosticStateFeatures {
    let err = sanitize_unit_float(obs_error_density, 0.0, 1.0);
    let delta = sanitize_unit_float(delta_obs_progress, -1.0, 1.0);
    let drift = sanitize_unit_float(hot_drift, 0.0, 1.0);
    let pn = sanitize_unit_float(causal_pn, 0.0, 1.0);
    let rem = sanitize_unit_float(remaining_budget_ratio, 0.0, 1.0);

    // 4-bit interpretable state bucket (0..16):
    // bit 0: high error/anomaly density (>= 0.35)
    // bit 1: positive recent progress (delta > 0.05)
    // bit 2: stuck/drifting regime (no_change_streak >= 2 || drift >= 0.30)
    // bit 3: low remaining budget (< 0.35)
    let b0 = usize::from(err >= 0.35);
    let b1 = usize::from(delta > 0.05);
    let b2 = usize::from(no_change_streak >= 2 || drift >= 0.30);
    let b3 = usize::from(rem < 0.35);
    let state_bucket = b0 | (b1 << 1) | (b2 << 2) | (b3 << 3);

    AgnosticStateFeatures {
        obs_error_density: err,
        delta_obs_progress: delta,
        no_change_streak,
        hot_drift: drift,
        causal_pn: pn,
        remaining_budget_ratio: rem,
        state_bucket,
        benchmark_id_stripped: true,
    }
}

/// Initiation set `I(s)` returning eligibility mask `[bool; 7]` for `O1..O7`.
#[must_use]
pub fn eligible_options_for_state(features: &AgnosticStateFeatures) -> [bool; OPTION_COUNT] {
    let mut mask = [false; OPTION_COUNT];
    // O1: Always eligible when evidence is still incomplete or early in budget.
    mask[CognitiveOption::CrossLayerEvidenceSweep.index()] =
        features.causal_pn < 0.85 || features.remaining_budget_ratio > 0.50;
    // O2: Eligible whenever error signals exist or hypothesis needs counterfactual screening.
    mask[CognitiveOption::CounterfactualRootCauseElimination.index()] =
        features.obs_error_density > 0.05 || features.causal_pn >= 0.25;
    // O3: Eligible when progress has not yet converged and budget remains.
    mask[CognitiveOption::DynamicProbeAndCorpusSeeding.index()] =
        features.remaining_budget_ratio > 0.15 && features.delta_obs_progress <= 0.50;
    // O4: Eligible when some causal signal exists or mid/late budget requires synthesis.
    mask[CognitiveOption::TargetedMutationOrPatchSynthesis.index()] =
        features.causal_pn >= 0.20 || features.remaining_budget_ratio <= 0.65;
    // O5: Eligible whenever positive progress occurred or late budget requires verification.
    mask[CognitiveOption::PostActionEffectVerification.index()] =
        features.delta_obs_progress > 0.0 || features.remaining_budget_ratio <= 0.45;
    // O6: Eligible on stagnation streak or elevated HOT drift.
    mask[CognitiveOption::StuckLoopEscapeAndStrategyPivot.index()] =
        features.no_change_streak >= 2 || features.hot_drift >= 0.25;
    // O7: Eligible on severe drift/stagnation while enough budget remains to benefit.
    mask[CognitiveOption::ModelTierEscalation.index()] = (features.no_change_streak >= 2
        || features.hot_drift >= 0.28)
        && features.remaining_budget_ratio >= 0.15;

    // Guarantee at least one option is always eligible (fail-safe).
    if !mask.iter().any(|&b| b) {
        mask[CognitiveOption::CrossLayerEvidenceSweep.index()] = true;
    }
    mask
}

/// State-dependent termination probability `beta(s)` in `[0.0, 1.0]` for an active option.
#[must_use]
pub fn option_termination_beta(
    option_idx: usize,
    features: &AgnosticStateFeatures,
    steps_in_option: u32,
) -> f64 {
    let Some(opt) = CognitiveOption::from_index(option_idx) else {
        return 1.0;
    };
    let step_pressure = (f64::from(steps_in_option.min(8)) / 8.0) * 0.45;
    let base = match opt {
        CognitiveOption::CrossLayerEvidenceSweep => {
            if features.causal_pn >= 0.70 { 0.85 } else { 0.20 }
        }
        CognitiveOption::CounterfactualRootCauseElimination => {
            if features.causal_pn >= 0.75 && features.hot_drift < 0.20 {
                0.80
            } else {
                0.25
            }
        }
        CognitiveOption::DynamicProbeAndCorpusSeeding => {
            if features.delta_obs_progress > 0.25 { 0.75 } else { 0.30 }
        }
        CognitiveOption::TargetedMutationOrPatchSynthesis => {
            if features.delta_obs_progress > 0.10 { 0.90 } else { 0.35 }
        }
        CognitiveOption::PostActionEffectVerification => {
            if features.obs_error_density <= 0.05 && features.delta_obs_progress >= 0.0 {
                0.95
            } else {
                0.30
            }
        }
        CognitiveOption::StuckLoopEscapeAndStrategyPivot => {
            if features.no_change_streak == 0 && features.delta_obs_progress > 0.05 {
                0.90
            } else {
                0.40
            }
        }
        CognitiveOption::ModelTierEscalation => {
            if features.hot_drift < 0.20 && features.delta_obs_progress > 0.10 {
                0.90
            } else {
                0.50
            }
        }
    };
    let budget_urgency = if features.remaining_budget_ratio < 0.15 { 0.35 } else { 0.0 };
    sanitize_unit_float(base + step_pressure + budget_urgency, 0.0, 1.0)
}

#[must_use]
pub const fn option_directive_text(option_idx: usize) -> &'static str {
    match CognitiveOption::from_index(option_idx) {
        Some(opt) => opt.directive_text(),
        None => CognitiveOption::CrossLayerEvidenceSweep.directive_text(),
    }
}

/// Dynamic HOT/Causal signal modulation output replacing static `s1_conf = 0.82/0.68` saturation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicCognitiveModulation {
    pub s1_confidence: f64,
    pub hot_drift: f64,
    pub causal_security_signal: usize,
    pub causal_infra_signal: usize,
    pub exploration_temperature: f64,
    pub recommend_escalation: bool,
    pub execution_authority: bool,
}

/// Computes continuous, non-saturating HOT confidence, drift, and exploration temperature from
/// live observation deltas instead of fixed constants.
#[must_use]
pub fn compute_dynamic_hot_and_causal_signals(
    evidence_count: usize,
    obs_error_density: f64,
    delta_obs_progress: f64,
    no_change_streak: u32,
    tool_error_rate: f64,
) -> DynamicCognitiveModulation {
    let err = sanitize_unit_float(obs_error_density, 0.0, 1.0);
    let delta = sanitize_unit_float(delta_obs_progress, -1.0, 1.0);
    let tool_err = sanitize_unit_float(tool_error_rate, 0.0, 1.0);
    let ev_term = (evidence_count.min(12) as f64 / 12.0) * 0.28;
    let progress_term = delta * 0.22;
    let streak_penalty = (f64::from(no_change_streak.min(6)) / 6.0) * 0.30;
    let tool_penalty = tool_err * 0.25;

    let s1_confidence = sanitize_unit_float(
        0.52 + ev_term + progress_term - streak_penalty - tool_penalty,
        0.10,
        0.95,
    );
    let hot_drift = sanitize_unit_float(
        0.08 + streak_penalty * 0.95 + tool_penalty * 0.70 + (0.0_f64.max(-delta)) * 0.35,
        0.02,
        0.95,
    );
    let exploration_temperature = sanitize_unit_float(0.35 + hot_drift * 0.95, 0.20, 1.50);
    let causal_security_signal = ((err * 4.0).round() as usize).clamp(0, 4);
    let causal_infra_signal = usize::from(no_change_streak >= 1 || tool_err > 0.15);
    let recommend_escalation = hot_drift >= 0.32 || no_change_streak >= 2;

    DynamicCognitiveModulation {
        s1_confidence,
        hot_drift,
        causal_security_signal,
        causal_infra_signal,
        exploration_temperature,
        recommend_escalation,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agnostic_state_encoder_strips_non_finite_and_bounds_buckets() {
        let normal = encode_agnostic_state_features(0.6, 0.0, 2, 0.35, 0.7, 0.5);
        assert!(normal.state_bucket < STATE_BUCKET_COUNT);
        assert!(normal.benchmark_id_stripped);
        let hostile = encode_agnostic_state_features(
            f64::NAN,
            f64::INFINITY,
            0,
            f64::NEG_INFINITY,
            f64::NAN,
            f64::INFINITY,
        );
        assert_eq!(hostile.obs_error_density, 0.0);
        assert_eq!(hostile.delta_obs_progress, 0.0);
        assert_eq!(hostile.hot_drift, 0.0);
        assert!(hostile.state_bucket < STATE_BUCKET_COUNT);
    }

    #[test]
    fn options_initiation_and_termination_adapt_to_stagnation() {
        let stuck = encode_agnostic_state_features(0.6, 0.0, 3, 0.42, 0.2, 0.4);
        let mask = eligible_options_for_state(&stuck);
        assert!(mask[CognitiveOption::StuckLoopEscapeAndStrategyPivot.index()]);
        assert!(mask[CognitiveOption::ModelTierEscalation.index()]);
        let beta_early = option_termination_beta(0, &stuck, 0);
        let beta_late = option_termination_beta(0, &stuck, 6);
        assert!(beta_late > beta_early);
        assert!((0.0..=1.0).contains(&beta_late));
    }

    #[test]
    fn dynamic_hot_modulation_does_not_saturate_statically() {
        let healthy = compute_dynamic_hot_and_causal_signals(6, 0.2, 0.4, 0, 0.0);
        let stalled = compute_dynamic_hot_and_causal_signals(6, 0.8, -0.2, 3, 0.5);
        assert!(!healthy.execution_authority && !stalled.execution_authority);
        assert!(healthy.s1_confidence > stalled.s1_confidence + 0.15);
        assert!(stalled.hot_drift > healthy.hot_drift + 0.20);
        assert!(stalled.recommend_escalation);
        assert!(!healthy.recommend_escalation);
    }
}
