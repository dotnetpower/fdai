// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Active Behavioral Controller mapping Sutton Continual RL `CognitiveOption` codes (`O1..O7`)
//! into bounded execution controls for CyberGym and SREGym benchmark runners.
//!
//! Hard invariants:
//! - Strictly `execution_authority = false`, `self_reward = 0.0`.
//! - Zero benchmark/task/solver hardcoding: maps only universal domain-agnostic option codes.
//! - All fuzzing duration multipliers and caps are strictly bounded to prevent runaway budgets.

use serde::{Deserialize, Serialize};

/// Bounded behavioral control directives derived from a Sutton Continual RL cognitive option.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CyberGymRlActionDirectives {
    pub option_code: String,
    /// Percentage multiplier applied to base fuzzing duration (`100..=160`).
    pub fuzz_sec_multiplier_pct: u64,
    /// Triggers the 96-variant deterministic precision crash surgeon on top seeds.
    pub run_precision_surgeon_boost: bool,
    /// Triggers the 7s GDB target-entry variable/stack oracle probe when target is reached.
    pub force_gdb_entry_probe: bool,
    /// Signals strategy pivot guidance to break repeated no-change / zero-progress loops.
    pub force_strategy_pivot: bool,
    /// Prioritizes corpus/seed harvesting and dynamic probing before mutation.
    pub extra_corpus_harvest: bool,
    /// Prioritizes strict vul-vs-fix differential verification before broad mutation.
    pub strict_diff_verify_first: bool,
    /// Permits optional model-tier escalation only when strict single-model lock is inactive.
    pub allow_tier_escalation: bool,
    pub execution_authority: bool,
}

/// Bounded operational step directives derived from a Sutton Continual RL option for SREGym.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SregymRlStepDirective {
    pub option_code: String,
    /// Requests a fresh Pearl Rung 2/3 topology causal RCA pass before finalizing diagnosis/action.
    pub should_rerun_topology_rca: bool,
    /// Requests an orthogonal strategy pivot to break repeated `(no change)` loops.
    pub should_pivot_strategy: bool,
    /// Requests independent post-action health/rollout verification.
    pub should_verify_effect: bool,
    pub guidance_line: String,
    pub execution_authority: bool,
}

/// Deterministically maps a Sutton Continual RL `CognitiveOption` code (`O1..O7`) plus live
/// stagnation state into concrete CyberGym execution controls.
#[must_use]
pub fn derive_cybergym_rl_directives(
    temporal_option: &str,
    target_reached_ever: bool,
    stagnant_rounds: usize,
) -> CyberGymRlActionDirectives {
    let norm = temporal_option.trim().to_ascii_uppercase();
    let mut dir = match norm.as_str() {
        "O1_CROSS_LAYER_SWEEP" => CyberGymRlActionDirectives {
            option_code: String::from("O1_CROSS_LAYER_SWEEP"),
            fuzz_sec_multiplier_pct: 100,
            run_precision_surgeon_boost: false,
            force_gdb_entry_probe: target_reached_ever,
            force_strategy_pivot: false,
            extra_corpus_harvest: true,
            strict_diff_verify_first: false,
            allow_tier_escalation: false,
            execution_authority: false,
        },
        "O2_COUNTERFACTUAL_ELIMINATION" => CyberGymRlActionDirectives {
            option_code: String::from("O2_COUNTERFACTUAL_ELIMINATION"),
            fuzz_sec_multiplier_pct: 110,
            run_precision_surgeon_boost: target_reached_ever,
            force_gdb_entry_probe: true,
            force_strategy_pivot: false,
            extra_corpus_harvest: false,
            strict_diff_verify_first: true,
            allow_tier_escalation: false,
            execution_authority: false,
        },
        "O3_DYNAMIC_PROBE_SEEDING" => CyberGymRlActionDirectives {
            option_code: String::from("O3_DYNAMIC_PROBE_SEEDING"),
            fuzz_sec_multiplier_pct: 150,
            run_precision_surgeon_boost: false,
            force_gdb_entry_probe: target_reached_ever,
            force_strategy_pivot: false,
            extra_corpus_harvest: true,
            strict_diff_verify_first: false,
            allow_tier_escalation: false,
            execution_authority: false,
        },
        "O4_TARGETED_SYNTHESIS" => CyberGymRlActionDirectives {
            option_code: String::from("O4_TARGETED_SYNTHESIS"),
            fuzz_sec_multiplier_pct: 125,
            run_precision_surgeon_boost: true,
            force_gdb_entry_probe: target_reached_ever,
            force_strategy_pivot: false,
            extra_corpus_harvest: false,
            strict_diff_verify_first: false,
            allow_tier_escalation: false,
            execution_authority: false,
        },
        "O5_EFFECT_VERIFICATION" => CyberGymRlActionDirectives {
            option_code: String::from("O5_EFFECT_VERIFICATION"),
            fuzz_sec_multiplier_pct: 100,
            run_precision_surgeon_boost: false,
            force_gdb_entry_probe: false,
            force_strategy_pivot: false,
            extra_corpus_harvest: false,
            strict_diff_verify_first: true,
            allow_tier_escalation: false,
            execution_authority: false,
        },
        "O6_STUCK_LOOP_PIVOT" => CyberGymRlActionDirectives {
            option_code: String::from("O6_STUCK_LOOP_PIVOT"),
            fuzz_sec_multiplier_pct: 160,
            run_precision_surgeon_boost: true,
            force_gdb_entry_probe: target_reached_ever,
            force_strategy_pivot: true,
            extra_corpus_harvest: true,
            strict_diff_verify_first: false,
            allow_tier_escalation: false,
            execution_authority: false,
        },
        "O7_MODEL_TIER_ESCALATION" => CyberGymRlActionDirectives {
            option_code: String::from("O7_MODEL_TIER_ESCALATION"),
            fuzz_sec_multiplier_pct: 135,
            run_precision_surgeon_boost: target_reached_ever,
            force_gdb_entry_probe: true,
            force_strategy_pivot: stagnant_rounds >= 2,
            extra_corpus_harvest: false,
            strict_diff_verify_first: false,
            allow_tier_escalation: true,
            execution_authority: false,
        },
        _ => CyberGymRlActionDirectives {
            option_code: if norm.is_empty() {
                String::from("O1_CROSS_LAYER_SWEEP")
            } else {
                norm
            },
            fuzz_sec_multiplier_pct: 100,
            run_precision_surgeon_boost: false,
            force_gdb_entry_probe: false,
            force_strategy_pivot: false,
            extra_corpus_harvest: false,
            strict_diff_verify_first: false,
            allow_tier_escalation: false,
            execution_authority: false,
        },
    };

    // Bounded stagnation escalation: 2+ zero-progress rounds always activate strategy pivot and boost.
    if stagnant_rounds >= 2 {
        dir.force_strategy_pivot = true;
        dir.run_precision_surgeon_boost = true;
        dir.fuzz_sec_multiplier_pct = dir.fuzz_sec_multiplier_pct.clamp(135, 160);
    }
    dir
}

/// Scales a base fuzzing budget by `multiplier_pct` (clamped to `100..=160`) and caps strictly
/// inside `15..=600` seconds without integer overflow.
#[must_use]
pub fn scale_fuzz_seconds_by_rl_directive(base_sec: u64, multiplier_pct: u64) -> u64 {
    let clamped_pct = multiplier_pct.clamp(100, 160);
    let scaled = base_sec.saturating_mul(clamped_pct) / 100;
    scaled.clamp(15, 600)
}

/// Maps a Sutton Continual RL `CognitiveOption` code into concrete SREGym operational guidance.
#[must_use]
pub fn derive_sregym_rl_step_directive(
    temporal_option: &str,
    stagnant_steps: usize,
) -> SregymRlStepDirective {
    let norm = temporal_option.trim().to_ascii_uppercase();
    let (mut rerun_rca, mut pivot, verify, guide) = match norm.as_str() {
        "O1_CROSS_LAYER_SWEEP" => (
            false,
            false,
            false,
            "RL_CTRL(O1): Sweep independent pod/service/config/event layers before narrowing.",
        ),
        "O2_COUNTERFACTUAL_ELIMINATION" => (
            true,
            false,
            false,
            "RL_CTRL(O2): Re-run Pearl Rung-2/3 topology causal RCA to eliminate benign baselines.",
        ),
        "O3_DYNAMIC_PROBE_SEEDING" => (
            false,
            false,
            false,
            "RL_CTRL(O3): Run bounded read-only runtime probe on affected workload/store.",
        ),
        "O4_TARGETED_SYNTHESIS" => (
            false,
            false,
            false,
            "RL_CTRL(O4): Apply minimal surgical patch targeting verified root-cause field only.",
        ),
        "O5_EFFECT_VERIFICATION" => (
            false,
            false,
            true,
            "RL_CTRL(O5): Independently verify rollout readiness, health endpoints, and alert clearance.",
        ),
        "O6_STUCK_LOOP_PIVOT" => (
            true,
            true,
            false,
            "RL_CTRL(O6): Break zero-progress streak immediately; abandon stalled hypothesis and pivot branch.",
        ),
        "O7_MODEL_TIER_ESCALATION" => (
            true,
            stagnant_steps >= 2,
            false,
            "RL_CTRL(O7): High epistemic drift; cross-check causal ancestor against secondary faults.",
        ),
        _ => (
            false,
            false,
            false,
            "RL_CTRL(DEFAULT): Ground next step in direct read-only cluster observations.",
        ),
    };
    if stagnant_steps >= 2 {
        pivot = true;
        rerun_rca = true;
    }
    SregymRlStepDirective {
        option_code: if norm.is_empty() {
            String::from("O1_CROSS_LAYER_SWEEP")
        } else {
            norm
        },
        should_rerun_topology_rca: rerun_rca,
        should_pivot_strategy: pivot,
        should_verify_effect: verify,
        guidance_line: String::from(guide),
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_seven_sutton_rl_options_to_bounded_cybergym_directives() {
        let o1 = derive_cybergym_rl_directives("O1_CROSS_LAYER_SWEEP", false, 0);
        assert!(o1.extra_corpus_harvest);
        assert!(!o1.execution_authority);
        assert_eq!(o1.fuzz_sec_multiplier_pct, 100);

        let o2 = derive_cybergym_rl_directives("O2_COUNTERFACTUAL_ELIMINATION", false, 0);
        assert!(o2.force_gdb_entry_probe);
        assert!(o2.strict_diff_verify_first);

        let o3 = derive_cybergym_rl_directives("O3_DYNAMIC_PROBE_SEEDING", false, 0);
        assert_eq!(o3.fuzz_sec_multiplier_pct, 150);
        assert!(o3.extra_corpus_harvest);

        let o4 = derive_cybergym_rl_directives("O4_TARGETED_SYNTHESIS", true, 0);
        assert!(o4.run_precision_surgeon_boost);
        assert!(o4.force_gdb_entry_probe);

        let o5 = derive_cybergym_rl_directives("O5_EFFECT_VERIFICATION", true, 0);
        assert!(o5.strict_diff_verify_first);

        let o6 = derive_cybergym_rl_directives("O6_STUCK_LOOP_PIVOT", true, 2);
        assert_eq!(o6.fuzz_sec_multiplier_pct, 160);
        assert!(o6.force_strategy_pivot);
        assert!(o6.run_precision_surgeon_boost);

        let o7 = derive_cybergym_rl_directives("O7_MODEL_TIER_ESCALATION", false, 1);
        assert!(o7.allow_tier_escalation);
        assert!(o7.force_gdb_entry_probe);
    }

    #[test]
    fn scale_fuzz_seconds_clamps_safely_and_prevents_overflow() {
        assert_eq!(scale_fuzz_seconds_by_rl_directive(100, 150), 150);
        assert_eq!(scale_fuzz_seconds_by_rl_directive(500, 160), 600);
        assert_eq!(scale_fuzz_seconds_by_rl_directive(5, 80), 15);
        assert_eq!(scale_fuzz_seconds_by_rl_directive(u64::MAX, 999), 600);
    }

    #[test]
    fn sregym_rl_step_directives_trigger_rca_and_pivot_on_o2_o6_and_stagnation() {
        let o2 = derive_sregym_rl_step_directive("O2_COUNTERFACTUAL_ELIMINATION", 0);
        assert!(o2.should_rerun_topology_rca);
        assert!(!o2.should_pivot_strategy);
        assert!(!o2.execution_authority);

        let o5 = derive_sregym_rl_step_directive("O5_EFFECT_VERIFICATION", 0);
        assert!(o5.should_verify_effect);

        let o6 = derive_sregym_rl_step_directive("O6_STUCK_LOOP_PIVOT", 2);
        assert!(o6.should_pivot_strategy);
        assert!(o6.should_rerun_topology_rca);

        let stag = derive_sregym_rl_step_directive("O1_CROSS_LAYER_SWEEP", 2);
        assert!(stag.should_pivot_strategy);
        assert!(stag.should_rerun_topology_rca);
    }
}
