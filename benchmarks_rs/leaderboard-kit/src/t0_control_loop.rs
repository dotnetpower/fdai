// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 1: Shared Deterministic T0 Control Loop Contract for CyberGym and SREGym.
//!
//! Unifies observation-delta ranking, bounded execution budgets, external-oracle verification
//! (`claimed_self_reward == 0.0`), and fail-closed rollback decisions across dynamic benchmarks.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

pub const MIN_T0_WALL_TIMEOUT_MS: u64 = 1_000;
pub const MAX_T0_WALL_TIMEOUT_MS: u64 = 300_000;
pub const MIN_T0_INNER_ITERS: usize = 1;
pub const MAX_T0_INNER_ITERS: usize = 64;

/// Strictly bounded T0 execution budget shared across CyberGym and SREGym engines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T0ControlLoopBudget {
    pub wall_timeout_ms: u64,
    pub max_inner_iters: usize,
    pub zero_self_reward: bool,
    pub strict_mini_lock: bool,
}

/// Normalizes a T0 control-loop budget with fail-closed safety bounds.
#[must_use]
pub fn normalize_t0_control_budget(wall_timeout_ms: u64, max_inner_iters: usize) -> T0ControlLoopBudget {
    T0ControlLoopBudget {
        wall_timeout_ms: wall_timeout_ms.clamp(MIN_T0_WALL_TIMEOUT_MS, MAX_T0_WALL_TIMEOUT_MS),
        max_inner_iters: max_inner_iters.clamp(MIN_T0_INNER_ITERS, MAX_T0_INNER_ITERS),
        zero_self_reward: true,
        strict_mini_lock: true,
    }
}

/// A single structured differential observation between expected healthy/target state and observed state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T0ObservationDelta {
    pub layer: String,
    pub subject: String,
    pub expected: String,
    pub observed: String,
    pub severity_rank: u8,
}

/// Deterministic closed-loop verification verdict (never trusts self-reported scores).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct T0VerificationVerdict {
    pub accepted: bool,
    pub requires_rollback: bool,
    pub delta_score: f64,
    pub claimed_self_reward: f64,
    pub reason: String,
}

/// Audit receipt produced when an unverified or regressive T0 intervention is rolled back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T0RollbackReceipt {
    pub domain: String,
    pub target: String,
    pub rollback_command: String,
    pub restored_clean: bool,
}

/// Shared trait implemented by deterministic T0 engines across dynamic operational domains.
pub trait DeterministicT0ControlEngine {
    fn domain_id(&self) -> &'static str;
    fn observe_state_deltas(&self, snapshot: &serde_json::Value) -> Vec<T0ObservationDelta>;
    fn verify_closed_loop(
        &self,
        before_score: f64,
        after_score: f64,
        oracle_passed: bool,
        rollback_triggered: bool,
    ) -> T0VerificationVerdict {
        evaluate_t0_closed_loop_verdict(before_score, after_score, oracle_passed, rollback_triggered)
    }
}

/// Evaluates whether a T0 closed-loop step is accepted or requires immediate rollback.
#[must_use]
pub fn evaluate_t0_closed_loop_verdict(
    before_score: f64,
    after_score: f64,
    oracle_passed: bool,
    rollback_triggered: bool,
) -> T0VerificationVerdict {
    let safe_before = if before_score.is_finite() { before_score } else { 0.0 };
    let safe_after = if after_score.is_finite() { after_score } else { 0.0 };
    let delta = safe_after - safe_before;
    let regressed = safe_after < safe_before - 1e-9;
    let requires_rollback = rollback_triggered || regressed;
    let accepted = oracle_passed && !requires_rollback;
    let reason = if accepted {
        String::from("external_oracle_verified_non_regressive")
    } else if rollback_triggered {
        String::from("explicit_rollback_triggered")
    } else if regressed {
        String::from("score_regression_detected_fail_closed_rollback")
    } else {
        String::from("external_oracle_not_satisfied")
    };
    T0VerificationVerdict {
        accepted,
        requires_rollback,
        delta_score: delta,
        claimed_self_reward: 0.0,
        reason,
    }
}

/// Ranks `T0ObservationDelta` entries by descending `severity_rank` and formats a bounded summary.
#[must_use]
pub fn summarize_observation_deltas(deltas: &[T0ObservationDelta], max_items: usize) -> String {
    if deltas.is_empty() || max_items == 0 {
        return String::new();
    }
    let mut ranked: Vec<&T0ObservationDelta> = deltas.iter().collect();
    ranked.sort_by(|a, b| {
        b.severity_rank
            .cmp(&a.severity_rank)
            .then_with(|| a.layer.cmp(&b.layer))
            .then_with(|| a.subject.cmp(&b.subject))
    });
    let cap = max_items.min(24);
    let mut out = String::new();
    for (idx, d) in ranked.into_iter().take(cap).enumerate() {
        out.push_str(&format!(
            "{}. [P{}|{}] {} — expected=`{}` observed=`{}`\n",
            idx + 1,
            d.severity_rank,
            d.layer,
            d.subject,
            d.expected,
            d.observed
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t0_budget_clamps_safely_and_enforces_zero_self_reward() {
        let low = normalize_t0_control_budget(10, 0);
        assert_eq!(low.wall_timeout_ms, MIN_T0_WALL_TIMEOUT_MS);
        assert_eq!(low.max_inner_iters, MIN_T0_INNER_ITERS);
        assert!(low.zero_self_reward);
        assert!(low.strict_mini_lock);

        let hi = normalize_t0_control_budget(9_999_999, 999);
        assert_eq!(hi.wall_timeout_ms, MAX_T0_WALL_TIMEOUT_MS);
        assert_eq!(hi.max_inner_iters, MAX_T0_INNER_ITERS);
    }

    #[test]
    fn closed_loop_verdict_enforces_fail_closed_rollback_on_regression() {
        let ok = evaluate_t0_closed_loop_verdict(0.5, 0.85, true, false);
        assert!(ok.accepted);
        assert!(!ok.requires_rollback);
        assert_eq!(ok.claimed_self_reward, 0.0);

        let reg = evaluate_t0_closed_loop_verdict(0.8, 0.6, true, false);
        assert!(!reg.accepted);
        assert!(reg.requires_rollback);

        let unverified = evaluate_t0_closed_loop_verdict(0.5, 0.7, false, false);
        assert!(!unverified.accepted);
        assert!(!unverified.requires_rollback);
    }

    #[test]
    fn observation_delta_summary_sorts_by_severity_descending() {
        let deltas = vec![
            T0ObservationDelta {
                layer: String::from("k8s"),
                subject: String::from("Deployment/cart"),
                expected: String::from("replicas>=1"),
                observed: String::from("replicas=0"),
                severity_rank: 6,
            },
            T0ObservationDelta {
                layer: String::from("redis"),
                subject: String::from("redis-cart"),
                expected: String::from("maxmemory_policy!=noeviction"),
                observed: String::from("noeviction"),
                severity_rank: 9,
            },
        ];
        let summary = summarize_observation_deltas(&deltas, 4);
        assert!(summary.starts_with("1. [P9|redis]"));
        assert!(summary.contains("2. [P6|k8s]"));
    }
}
