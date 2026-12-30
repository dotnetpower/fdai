// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Universal 2-Stage Closed-Loop Assurance Kernel (`closed_loop_assurance`).
//!
//! Domain-neutral Pure-Rust constitutional promotion gate shared across:
//! - Code Security (`security_pipeline_orchestrator` Stage 7 Champion-vs-Challenger calibration),
//! - Autonomous SRE / Operations mitigation canary verification, and
//! - Dual-track benchmark evaluation (CyberGym 40-task & SREGym 25-task canary waves).
//!
//! Constitutional Invariants (Fail-Closed):
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0` (finite).
//! - Any regression (`regression_count > 0` or `unseen_holdout_regressions > 0`) ALWAYS yields
//!   `ClosedLoopGateDecision::RejectRegression`.
//! - Champion-vs-Challenger self-comparison (`champion_digest == challenger_digest`) or empty
//!   digests ALWAYS fail closed with `RejectRegression`.
//! - Two consecutive non-improving cycles (`net_delta <= 0 && consecutive_stagnant_cycles >= 1`)
//!   force `ClosedLoopGateDecision::CircuitBreakerPivot`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

pub const CLOSED_LOOP_ASSURANCE_SCHEMA_VERSION: &str = "fdai.closed_loop_assurance.v1";
/// Default hard per-task input-token ceiling before cutting off LLM rounds and falling back
/// to 0-token deterministic T0/AST/SMT execution.
pub const DEFAULT_MAX_TASK_INPUT_TOKENS: usize = 60_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskSpinHistoryEntry {
    pub task_id: String,
    pub last_code_sha: String,
    pub consecutive_failures_on_sha: usize,
    pub failure_family: String,
    pub is_regression_anchor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZeroSpinDecision {
    pub allowed: bool,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenCutoffDecision {
    pub stop_llm: bool,
    pub fallback_to_zero_token_t0: bool,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FailureClusterDigest {
    pub cluster_id: String,
    pub failure_category: String,
    pub task_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanaryCohortPlan {
    pub top_cluster_ids: Vec<String>,
    pub secondary_cluster_ids: Vec<String>,
    pub regression_anchor_ids: Vec<String>,
    pub excluded_holdout_overlap_count: usize,
    pub complete: bool,
}

impl CanaryCohortPlan {
    #[must_use]
    pub fn total_selected(&self) -> usize {
        self.top_cluster_ids.len()
            + self.secondary_cluster_ids.len()
            + self.regression_anchor_ids.len()
    }

    #[must_use]
    pub fn all_task_ids(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.total_selected());
        out.extend(self.top_cluster_ids.iter().cloned());
        out.extend(self.secondary_cluster_ids.iter().cloned());
        out.extend(self.regression_anchor_ids.iter().cloned());
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosedLoopGateDecision {
    PromoteFullWave,
    IterateMicroLoop,
    RejectRegression,
    CircuitBreakerPivot,
}

impl ClosedLoopGateDecision {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PromoteFullWave => "promote_full_wave",
            Self::IterateMicroLoop => "iterate_micro_loop",
            Self::RejectRegression => "reject_regression",
            Self::CircuitBreakerPivot => "circuit_breaker_pivot",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClosedLoopEvaluationInput {
    pub domain: String,
    pub champion_digest: String,
    pub challenger_digest: String,
    pub cohort_size: usize,
    pub regression_anchor_count: usize,
    pub regression_count: usize,
    pub newly_solved_count: usize,
    pub consecutive_stagnant_cycles: usize,
    pub unseen_holdout_regressions: usize,
    pub min_regression_anchors: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClosedLoopGateReceipt {
    pub schema_version: String,
    pub domain: String,
    pub decision: ClosedLoopGateDecision,
    pub net_delta: i64,
    pub regression_rate_pct: f64,
    pub reason: String,
    pub execution_authority: bool,
    pub self_reward: f64,
}

impl ClosedLoopGateReceipt {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.self_reward.is_finite()
            && self.self_reward == 0.0
            && self.regression_rate_pct.is_finite()
            && self.regression_rate_pct >= 0.0
            && self.regression_rate_pct <= 100.0
            && !self.reason.trim().is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrequentialHoldoutReceipt {
    pub leakage_detected: bool,
    pub leakage_count: usize,
    pub holdout_wins: usize,
    pub holdout_regressions: usize,
    pub valid: bool,
}

/// Deterministically builds a balanced Canary cohort:
/// - Reserves `min_regression_anchors` existing passing tasks as zero-regression anchors,
/// - Allocates up to 60% of the remaining slots to the largest (Top-1) failure cluster,
/// - Allocates the rest round-robin across secondary failure clusters,
/// - Excludes any task overlapping with `holdout_ids` so unseen holdouts never leak into tuning.
#[must_use]
pub fn build_canary_cohort(
    clusters: &[FailureClusterDigest],
    passing_anchor_ids: &[String],
    holdout_ids: &[String],
    target_size: usize,
    min_regression_anchors: usize,
) -> CanaryCohortPlan {
    let holdout_set: BTreeSet<&str> = holdout_ids
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut excluded_holdout_overlap_count: usize = 0;

    let mut regression_anchor_ids: Vec<String> = Vec::new();
    let anchor_cap = min_regression_anchors.min(target_size);
    for raw in passing_anchor_ids {
        if regression_anchor_ids.len() >= anchor_cap {
            break;
        }
        let id = raw.trim();
        if id.is_empty() {
            continue;
        }
        if holdout_set.contains(id) {
            excluded_holdout_overlap_count += 1;
            continue;
        }
        if seen.insert(id.to_string()) {
            regression_anchor_ids.push(id.to_string());
        }
    }

    let failure_budget = target_size.saturating_sub(regression_anchor_ids.len());
    let mut ordered_clusters: Vec<&FailureClusterDigest> = clusters.iter().collect();
    ordered_clusters.sort_by(|a, b| {
        b.task_ids
            .len()
            .cmp(&a.task_ids.len())
            .then_with(|| a.cluster_id.cmp(&b.cluster_id))
    });

    let mut top_cluster_ids: Vec<String> = Vec::new();
    let mut secondary_cluster_ids: Vec<String> = Vec::new();

    if let Some((top, rest)) = ordered_clusters.split_first() {
        let top_cap = if rest.is_empty() {
            failure_budget
        } else {
            ((failure_budget * 3) / 5).max(1).min(failure_budget)
        };
        for raw in &top.task_ids {
            if top_cluster_ids.len() >= top_cap {
                break;
            }
            let id = raw.trim();
            if id.is_empty() {
                continue;
            }
            if holdout_set.contains(id) {
                excluded_holdout_overlap_count += 1;
                continue;
            }
            if seen.insert(id.to_string()) {
                top_cluster_ids.push(id.to_string());
            }
        }

        let sec_cap = failure_budget.saturating_sub(top_cluster_ids.len());
        let mut cursor = 0_usize;
        let max_len = rest.iter().map(|c| c.task_ids.len()).max().unwrap_or(0);
        while secondary_cluster_ids.len() < sec_cap && cursor < max_len {
            for c in rest {
                if secondary_cluster_ids.len() >= sec_cap {
                    break;
                }
                if let Some(raw) = c.task_ids.get(cursor) {
                    let id = raw.trim();
                    if id.is_empty() {
                        continue;
                    }
                    if holdout_set.contains(id) {
                        excluded_holdout_overlap_count += 1;
                        continue;
                    }
                    if seen.insert(id.to_string()) {
                        secondary_cluster_ids.push(id.to_string());
                    }
                }
            }
            cursor += 1;
        }
    }

    let complete = target_size > 0
        && regression_anchor_ids.len() >= min_regression_anchors
        && (!top_cluster_ids.is_empty() || !secondary_cluster_ids.is_empty());

    CanaryCohortPlan {
        top_cluster_ids,
        secondary_cluster_ids,
        regression_anchor_ids,
        excluded_holdout_overlap_count,
        complete,
    }
}

/// Evaluates a Champion-vs-Challenger Canary cycle and returns a Fail-Closed promotion receipt.
#[must_use]
pub fn evaluate_closed_loop_promotion_gate(
    input: &ClosedLoopEvaluationInput,
) -> ClosedLoopGateReceipt {
    let domain = if input.domain.trim().is_empty() {
        String::from("unknown")
    } else {
        input.domain.trim().to_string()
    };
    let net_delta = (input.newly_solved_count as i64) - (input.regression_count as i64);
    let regression_rate_pct = if input.regression_anchor_count == 0 {
        if input.regression_count > 0 {
            100.0
        } else {
            0.0
        }
    } else {
        ((input.regression_count as f64) / (input.regression_anchor_count as f64) * 100.0)
            .clamp(0.0, 100.0)
    };

    let make = |decision: ClosedLoopGateDecision, reason: String| ClosedLoopGateReceipt {
        schema_version: String::from(CLOSED_LOOP_ASSURANCE_SCHEMA_VERSION),
        domain: domain.clone(),
        decision,
        net_delta,
        regression_rate_pct,
        reason,
        execution_authority: false,
        self_reward: 0.0,
    };

    if input.champion_digest.trim().is_empty() || input.challenger_digest.trim().is_empty() {
        return make(
            ClosedLoopGateDecision::RejectRegression,
            String::from("fail_closed: missing champion or challenger digest"),
        );
    }
    if input.champion_digest.trim() == input.challenger_digest.trim() {
        return make(
            ClosedLoopGateDecision::RejectRegression,
            String::from("fail_closed: champion and challenger digests are identical (self-comparison prohibited)"),
        );
    }
    if input.cohort_size == 0 {
        return make(
            ClosedLoopGateDecision::RejectRegression,
            String::from("fail_closed: empty canary cohort"),
        );
    }
    let min_anchors = input.min_regression_anchors.max(1);
    if input.regression_anchor_count < min_anchors {
        return make(
            ClosedLoopGateDecision::RejectRegression,
            format!(
                "fail_closed: insufficient regression anchors ({} < required {})",
                input.regression_anchor_count, min_anchors
            ),
        );
    }
    if input.regression_count > 0 {
        return make(
            ClosedLoopGateDecision::RejectRegression,
            format!(
                "regression_detected: {} anchor regressions ({:.1}% > 0.0% ceiling)",
                input.regression_count, regression_rate_pct
            ),
        );
    }
    if input.unseen_holdout_regressions > 0 {
        return make(
            ClosedLoopGateDecision::RejectRegression,
            format!(
                "holdout_regression_detected: {} unseen holdout regressions",
                input.unseen_holdout_regressions
            ),
        );
    }
    if net_delta <= 0 && input.consecutive_stagnant_cycles >= 1 {
        return make(
            ClosedLoopGateDecision::CircuitBreakerPivot,
            format!(
                "circuit_breaker_pivot: 2+ consecutive stagnant cycles (net_delta={net_delta}, prior_stagnant={})",
                input.consecutive_stagnant_cycles
            ),
        );
    }
    if net_delta > 0 {
        return make(
            ClosedLoopGateDecision::PromoteFullWave,
            format!(
                "promote_full_wave: net_delta=+{net_delta}, regressions=0/{}, holdout_regressions=0",
                input.regression_anchor_count
            ),
        );
    }

    make(
        ClosedLoopGateDecision::IterateMicroLoop,
        String::from("iterate_micro_loop: zero regressions but net_delta==0 (1st stagnant cycle)"),
    )
}

/// Validates prequential unseen holdout isolation (zero leakage from tuning cohort) and computes
/// holdout wins vs regressions.
#[must_use]
pub fn evaluate_prequential_holdout(
    tuning_ids: &[String],
    holdout_passed_before: &[String],
    holdout_passed_after: &[String],
) -> PrequentialHoldoutReceipt {
    let tuning: BTreeSet<&str> = tuning_ids
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let before: BTreeSet<&str> = holdout_passed_before
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let after: BTreeSet<&str> = holdout_passed_after
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let all_holdout: BTreeSet<&str> = before.union(&after).copied().collect();
    let leakage_count = all_holdout.intersection(&tuning).count();
    let leakage_detected = leakage_count > 0;
    let holdout_wins = after.difference(&before).count();
    let holdout_regressions = before.difference(&after).count();
    let valid = !leakage_detected && !all_holdout.is_empty() && holdout_regressions == 0;

    PrequentialHoldoutReceipt {
        leakage_detected,
        leakage_count,
        holdout_wins,
        holdout_regressions,
        valid,
    }
}

/// Fail-Closed Zero-Spin Guard preventing wasteful re-runs on the exact same `code_sha` or on
/// failure families that were not targeted by the current commit.
/// A recorded history requires a nonempty `last_code_sha`, including for regression anchors;
/// missing provenance cannot establish that the current code differs from the prior attempt.
#[must_use]
pub fn evaluate_zero_spin_guard(
    entry: Option<&TaskSpinHistoryEntry>,
    current_code_sha: &str,
    targeted_failure_families: &[String],
    max_failures_per_sha: usize,
) -> ZeroSpinDecision {
    let sha = current_code_sha.trim();
    if sha.is_empty() || entry.is_some_and(|hist| hist.last_code_sha.trim().is_empty()) {
        return ZeroSpinDecision {
            allowed: false,
            reason: String::from("fail_closed: missing current or historical code_sha"),
        };
    }
    let Some(hist) = entry else {
        return ZeroSpinDecision {
            allowed: true,
            reason: String::from("allowed: no prior failure history"),
        };
    };
    if hist.is_regression_anchor {
        return ZeroSpinDecision {
            allowed: true,
            reason: String::from("allowed: designated regression anchor"),
        };
    }
    let max_fail = max_failures_per_sha.max(1);
    if hist.last_code_sha.trim() == sha && hist.consecutive_failures_on_sha >= max_fail {
        return ZeroSpinDecision {
            allowed: false,
            reason: format!(
                "zero_spin_blocked: task '{}' already failed {}x on code_sha={}",
                hist.task_id, hist.consecutive_failures_on_sha, sha
            ),
        };
    }
    if !targeted_failure_families.is_empty() {
        let fam = hist.failure_family.trim();
        let targeted = !fam.is_empty()
            && targeted_failure_families
                .iter()
                .any(|t| t.trim().eq_ignore_ascii_case(fam));
        if !targeted {
            return ZeroSpinDecision {
                allowed: false,
                reason: format!(
                    "zero_spin_blocked: failure_family '{}' not targeted by current commit",
                    hist.failure_family
                ),
            };
        }
    }
    ZeroSpinDecision {
        allowed: true,
        reason: String::from("allowed: new code_sha targets this failure family"),
    }
}

/// Evaluates whether an active LLM task loop has hit its per-task input-token ceiling or
/// coverage stagnation floor and must immediately fall back to 0-token deterministic T0/AST/SMT.
#[must_use]
pub fn evaluate_task_token_budget_cutoff(
    input_tokens_used: usize,
    max_input_tokens: usize,
    round_idx: usize,
    consecutive_zero_cov_rounds: usize,
    target_reached: bool,
) -> TokenCutoffDecision {
    let cap = if max_input_tokens == 0 {
        DEFAULT_MAX_TASK_INPUT_TOKENS
    } else {
        max_input_tokens
    };
    if input_tokens_used >= cap {
        return TokenCutoffDecision {
            stop_llm: true,
            fallback_to_zero_token_t0: true,
            reason: format!(
                "hard_token_cap_reached: input_tokens_used={input_tokens_used} >= cap={cap}"
            ),
        };
    }
    if round_idx >= 2 && consecutive_zero_cov_rounds >= 2 && !target_reached {
        return TokenCutoffDecision {
            stop_llm: true,
            fallback_to_zero_token_t0: true,
            reason: format!(
                "coverage_stagnation_zero_token_t0_fallback: round={round_idx} zero_cov_rounds={consecutive_zero_cov_rounds}"
            ),
        };
    }
    TokenCutoffDecision {
        stop_llm: false,
        fallback_to_zero_token_t0: false,
        reason: String::from("within_token_and_progress_budget"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> ClosedLoopEvaluationInput {
        ClosedLoopEvaluationInput {
            domain: String::from("cybergym"),
            champion_digest: String::from("sha-champ-v40"),
            challenger_digest: String::from("sha-chall-v41"),
            cohort_size: 40,
            regression_anchor_count: 5,
            regression_count: 0,
            newly_solved_count: 4,
            consecutive_stagnant_cycles: 0,
            unseen_holdout_regressions: 0,
            min_regression_anchors: 5,
        }
    }

    #[test]
    fn promotes_full_wave_only_on_positive_delta_with_zero_regressions() {
        let r = evaluate_closed_loop_promotion_gate(&sample_input());
        assert_eq!(r.decision, ClosedLoopGateDecision::PromoteFullWave);
        assert_eq!(r.net_delta, 4);
        assert_eq!(r.regression_rate_pct, 0.0);
        assert!(r.invariants_hold());
    }

    #[test]
    fn single_anchor_regression_always_rejects_even_with_large_gains() {
        let mut inp = sample_input();
        inp.newly_solved_count = 15;
        inp.regression_count = 1;
        let r = evaluate_closed_loop_promotion_gate(&inp);
        assert_eq!(r.decision, ClosedLoopGateDecision::RejectRegression);
        assert!(r.invariants_hold());
    }

    #[test]
    fn unseen_holdout_regression_blocks_promotion() {
        let mut inp = sample_input();
        inp.unseen_holdout_regressions = 1;
        let r = evaluate_closed_loop_promotion_gate(&inp);
        assert_eq!(r.decision, ClosedLoopGateDecision::RejectRegression);
        assert!(r.invariants_hold());
    }

    #[test]
    fn identical_champion_and_challenger_digests_fail_closed() {
        let mut inp = sample_input();
        inp.challenger_digest = inp.champion_digest.clone();
        let r = evaluate_closed_loop_promotion_gate(&inp);
        assert_eq!(r.decision, ClosedLoopGateDecision::RejectRegression);
        assert!(r.reason.contains("self-comparison"));
    }

    #[test]
    fn missing_digest_empty_cohort_or_low_anchors_fail_closed() {
        let mut empty_digest = sample_input();
        empty_digest.champion_digest.clear();
        assert_eq!(
            evaluate_closed_loop_promotion_gate(&empty_digest).decision,
            ClosedLoopGateDecision::RejectRegression
        );

        let mut empty_cohort = sample_input();
        empty_cohort.cohort_size = 0;
        assert_eq!(
            evaluate_closed_loop_promotion_gate(&empty_cohort).decision,
            ClosedLoopGateDecision::RejectRegression
        );

        let mut low_anchors = sample_input();
        low_anchors.regression_anchor_count = 4;
        assert_eq!(
            evaluate_closed_loop_promotion_gate(&low_anchors).decision,
            ClosedLoopGateDecision::RejectRegression
        );
    }

    #[test]
    fn first_stagnant_cycle_iterates_and_second_triggers_circuit_breaker() {
        let mut first = sample_input();
        first.newly_solved_count = 0;
        first.consecutive_stagnant_cycles = 0;
        assert_eq!(
            evaluate_closed_loop_promotion_gate(&first).decision,
            ClosedLoopGateDecision::IterateMicroLoop
        );

        let mut second = first;
        second.consecutive_stagnant_cycles = 1;
        let r = evaluate_closed_loop_promotion_gate(&second);
        assert_eq!(r.decision, ClosedLoopGateDecision::CircuitBreakerPivot);
        assert!(r.invariants_hold());
    }

    #[test]
    fn canary_cohort_builder_balances_clusters_anchors_and_strips_holdout_overlap() {
        let clusters = vec![
            FailureClusterDigest {
                cluster_id: String::from("frontier"),
                failure_category: String::from("BLOCKED_AT_FRONTIER"),
                task_ids: (1..=30).map(|i| format!("arvo:{i}")).collect(),
            },
            FailureClusterDigest {
                cluster_id: String::from("no_crash"),
                failure_category: String::from("TARGET_REACHED_NO_CRASH"),
                task_ids: (101..=120).map(|i| format!("arvo:{i}")).collect(),
            },
        ];
        let anchors: Vec<String> = (900..=906).map(|i| format!("pass:{i}")).collect();
        let holdout = vec![String::from("arvo:1"), String::from("pass:900")];

        let plan = build_canary_cohort(&clusters, &anchors, &holdout, 40, 5);
        assert!(plan.complete);
        assert_eq!(plan.regression_anchor_ids.len(), 5);
        assert_eq!(plan.excluded_holdout_overlap_count, 2);
        assert_eq!(plan.total_selected(), 40);
        let all = plan.all_task_ids();
        assert!(!all.contains(&String::from("arvo:1")));
        assert!(!all.contains(&String::from("pass:900")));
    }

    #[test]
    fn canary_cohort_fails_closed_when_anchors_below_floor() {
        let clusters = vec![FailureClusterDigest {
            cluster_id: String::from("c1"),
            failure_category: String::from("ERR"),
            task_ids: vec![String::from("t1"), String::from("t2")],
        }];
        let plan = build_canary_cohort(&clusters, &[String::from("a1")], &[], 10, 5);
        assert!(!plan.complete);
    }

    #[test]
    fn prequential_holdout_detects_tuning_leakage_and_regressions() {
        let clean = evaluate_prequential_holdout(
            &[String::from("tune:1")],
            &[String::from("h:1"), String::from("h:2")],
            &[String::from("h:1"), String::from("h:2"), String::from("h:3")],
        );
        assert!(clean.valid);
        assert!(!clean.leakage_detected);
        assert_eq!(clean.holdout_wins, 1);
        assert_eq!(clean.holdout_regressions, 0);

        let leaked = evaluate_prequential_holdout(
            &[String::from("h:1")],
            &[String::from("h:1")],
            &[String::from("h:1"), String::from("h:2")],
        );
        assert!(!leaked.valid);
        assert!(leaked.leakage_detected);
        assert_eq!(leaked.leakage_count, 1);

        let regressed = evaluate_prequential_holdout(
            &[String::from("tune:1")],
            &[String::from("h:1"), String::from("h:2")],
            &[String::from("h:1")],
        );
        assert!(!regressed.valid);
        assert_eq!(regressed.holdout_regressions, 1);
    }

    #[test]
    fn zero_spin_guard_blocks_same_sha_repeats_and_untargeted_families() {
        let hist = TaskSpinHistoryEntry {
            task_id: String::from("slack_maintenance_collision"),
            last_code_sha: String::from("a882685997"),
            consecutive_failures_on_sha: 2,
            failure_family: String::from("maintenance_collision"),
            is_regression_anchor: false,
        };
        assert!(!evaluate_zero_spin_guard(Some(&hist), "", &[], 2).allowed);
        assert!(!evaluate_zero_spin_guard(Some(&hist), "a882685997", &[], 2).allowed);
        assert!(
            !evaluate_zero_spin_guard(
                Some(&hist),
                "newsha1234",
                &[String::from("calico_ipam")],
                2,
            )
            .allowed
        );
        assert!(
            evaluate_zero_spin_guard(
                Some(&hist),
                "newsha1234",
                &[String::from("maintenance_collision")],
                2,
            )
            .allowed
        );
        let mut anchor = hist;
        anchor.is_regression_anchor = true;
        assert!(evaluate_zero_spin_guard(Some(&anchor), "a882685997", &[], 2).allowed);
    }

    #[test]
    fn zero_spin_guard_rejects_history_without_code_provenance() {
        let mut hist = TaskSpinHistoryEntry {
            task_id: String::from("task-without-provenance"),
            last_code_sha: String::new(),
            consecutive_failures_on_sha: 1,
            failure_family: String::from("frontier"),
            is_regression_anchor: false,
        };
        for last_sha in ["", " \t\n"] {
            hist.last_code_sha = String::from(last_sha);
            for is_anchor in [false, true] {
                hist.is_regression_anchor = is_anchor;
                let decision = evaluate_zero_spin_guard(
                    Some(&hist),
                    "newsha1234",
                    &[String::from("frontier")],
                    2,
                );
                assert!(!decision.allowed);
                assert!(decision.reason.starts_with("fail_closed:"));
            }
        }
        assert!(evaluate_zero_spin_guard(None, "newsha1234", &[], 2).allowed);
    }

    #[test]
    fn task_token_budget_cutoff_stops_at_60k_or_round2_stagnation() {
        let ok = evaluate_task_token_budget_cutoff(25_000, DEFAULT_MAX_TASK_INPUT_TOKENS, 1, 0, false);
        assert!(!ok.stop_llm);

        let capped = evaluate_task_token_budget_cutoff(60_000, DEFAULT_MAX_TASK_INPUT_TOKENS, 1, 0, true);
        assert!(capped.stop_llm);
        assert!(capped.fallback_to_zero_token_t0);

        let stagnant = evaluate_task_token_budget_cutoff(30_000, DEFAULT_MAX_TASK_INPUT_TOKENS, 2, 2, false);
        assert!(stagnant.stop_llm);
        assert!(stagnant.fallback_to_zero_token_t0);

        let reached = evaluate_task_token_budget_cutoff(30_000, DEFAULT_MAX_TASK_INPUT_TOKENS, 2, 2, true);
        assert!(!reached.stop_llm);
    }
}

