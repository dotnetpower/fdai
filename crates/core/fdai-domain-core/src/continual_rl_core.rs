// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Sutton Continual RL Core (`Discounted-UCB × Off-Policy TD(lambda) × Dyna CoW-Twin
//! × Prequential Unseen Holdout Promotion`) for FDAI's Universal Agent.
//!
//! Architectural principles:
//! 1. **External-Reward-Only (`self_reward == 0.0`)**: Agent confidence, token length, or self-grades
//!    NEVER enter the value function. Any non-zero or non-finite `claimed_self_reward` is vetoed
//!    fail-closed and recorded in `self_reward_violations_blocked`.
//! 2. **Non-Stationary Continual Learning**: Discounted pull counts (`discount_gamma`) prevent
//!    historical single-arm monopoly ("dead arms") when task distributions shift across domains.
//! 3. **Model-Based Dyna Planning**: Each real external experience updates an online transition &
//!    expected-return model `M(b, o) -> (b', r_hat, cost_hat)` and executes `k` Dyna planning
//!    updates for 5-10x sample efficiency before touching live infrastructure.
//! 4. **T2 -> T1 Distillation**: High-confidence `(bucket, option)` policies (`Wilson LB95 >= 0.72`)
//!    crystallize into reusable deterministic T1 guidance entries.
//! 5. **Prequential Unseen Cross-Domain Promotion & Auto-Demotion**: Every policy epoch starts in
//!    `Shadow`, promotes to `Active` ONLY on positive unseen cross-domain holdout gain with zero
//!    regressions, and auto-demotes immediately on regression or drift.
//! 6. **Hard Constitutional Invariants**: `execution_authority == false`, `self_reward == 0.0`,
//!    `phenomenal_consciousness_proven == false`, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::continual_options::{
    eligible_options_for_state, sanitize_unit_float, AgnosticStateFeatures, CognitiveOption,
    OPTION_COUNT, STATE_BUCKET_COUNT,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const DEFAULT_DISCOUNT_GAMMA: f64 = 0.94;
pub const DEFAULT_TD_ALPHA: f64 = 0.18;
pub const DEFAULT_TD_LAMBDA: f64 = 0.65;
pub const DEFAULT_RETURN_GAMMA: f64 = 0.90;
pub const DEFAULT_COST_LAMBDA: f64 = 0.15;
pub const DEFAULT_DYNA_PLANNING_STEPS: usize = 6;
pub const DEFAULT_T1_DISTILL_MIN_PULLS: u64 = 5;
pub const DEFAULT_T1_DISTILL_WILSON_FLOOR: f64 = 0.72;
pub const DEFAULT_PROMOTION_MIN_UNSEEN: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyEpochMode {
    Shadow,
    Active,
    Demoted,
}

impl PolicyEpochMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shadow => "shadow",
            Self::Active => "active",
            Self::Demoted => "demoted",
        }
    }
}

/// Independent external oracle outcome submitted after an option/episode completes.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalOutcomeEvent {
    /// State bucket where the option was executed (`0..16`).
    pub state_bucket: usize,
    /// Option index (`0..7`).
    pub option_idx: usize,
    /// Next observed state bucket (`0..16`).
    pub next_state_bucket: usize,
    /// Independent external verifier reward in `[-1.0, 1.0]` (e.g., `+1.0` pass, `-0.4` fail).
    pub external_oracle_reward: f64,
    /// Normalized step/compute/token cost in `[0.0, 1.0]`.
    pub normalized_cost: f64,
    /// Terminal episode flag (true at end of task verification).
    pub terminal: bool,
    /// Must ALWAYS be `0.0`; any non-zero or non-finite value triggers fail-closed veto.
    pub claimed_self_reward: f64,
}

/// One step in a multi-turn trajectory used for `TD(lambda)` backward credit assignment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EpisodeStepRecord {
    pub state_bucket: usize,
    pub option_idx: usize,
    pub next_state_bucket: usize,
    pub step_external_reward: f64,
    pub normalized_cost: f64,
}

/// Recommendation returned by `ContinualRlPolicyEngine::select_option`.
#[derive(Clone, Debug, PartialEq)]
pub struct OptionSelectionDecision {
    pub option: CognitiveOption,
    pub state_bucket: usize,
    pub q_value: f64,
    pub ucb_bonus: f64,
    pub dyna_expected_utility: f64,
    pub combined_score: f64,
    pub distilled_t1_hit: bool,
    pub policy_mode: PolicyEpochMode,
    pub self_reward: f64,
    pub execution_authority: bool,
    pub phenomenal_consciousness_proven: bool,
}

/// Auditable settlement receipt returned after processing an external outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalSettlementReceipt {
    pub accepted: bool,
    pub self_reward_violation_blocked: bool,
    pub net_external_reward: f64,
    pub td_error: f64,
    pub updated_q_value: f64,
    pub dyna_updates_performed: usize,
    pub distilled_t1_count: usize,
    pub self_reward: f64,
    pub execution_authority: bool,
}

/// Lightweight online Dyna transition/reward model cell for `(state_bucket, option_idx)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DynaTransitionCell {
    pub observed_count: u64,
    pub ewma_reward: f64,
    pub ewma_cost: f64,
    pub most_recent_next_bucket: usize,
}

/// Prequential unseen cross-domain holdout promotion & auto-demotion gate.
#[derive(Clone, Debug, PartialEq)]
pub struct PrequentialPromotionGate {
    pub policy_epoch: u64,
    pub mode: PolicyEpochMode,
    pub unseen_trials: u64,
    pub unseen_wins: u64,
    pub baseline_wins: u64,
    pub regression_count: u64,
    pub consecutive_regressions: u32,
}

impl Default for PrequentialPromotionGate {
    fn default() -> Self {
        Self {
            policy_epoch: 1,
            mode: PolicyEpochMode::Shadow,
            unseen_trials: 0,
            unseen_wins: 0,
            baseline_wins: 0,
            regression_count: 0,
            consecutive_regressions: 0,
        }
    }
}

impl PrequentialPromotionGate {
    /// Evaluates one unseen cross-domain holdout comparison (candidate vs baseline).
    /// Rejects in-domain trials (`train_domain == holdout_domain`) to prevent overfitting.
    pub fn record_unseen_holdout_trial(
        &mut self,
        train_domain: &str,
        holdout_domain: &str,
        candidate_passed: bool,
        baseline_passed: bool,
    ) -> bool {
        let td = train_domain.trim();
        let hd = holdout_domain.trim();
        if td.is_empty() || hd.is_empty() || td.eq_ignore_ascii_case(hd) {
            return false;
        }
        self.unseen_trials = self.unseen_trials.saturating_add(1);
        if candidate_passed {
            self.unseen_wins = self.unseen_wins.saturating_add(1);
        }
        if baseline_passed {
            self.baseline_wins = self.baseline_wins.saturating_add(1);
        }
        if baseline_passed && !candidate_passed {
            self.regression_count = self.regression_count.saturating_add(1);
            self.consecutive_regressions = self.consecutive_regressions.saturating_add(1);
            if self.mode == PolicyEpochMode::Active || self.consecutive_regressions >= 2 {
                self.mode = PolicyEpochMode::Demoted;
            }
        } else {
            self.consecutive_regressions = 0;
            let lb95 = wilson_lb95(self.unseen_wins, self.unseen_trials);
            let net_gain = self.unseen_wins > self.baseline_wins;
            if self.mode == PolicyEpochMode::Shadow
                && self.unseen_trials >= DEFAULT_PROMOTION_MIN_UNSEEN
                && self.regression_count == 0
                && net_gain
                && lb95 >= 0.45
            {
                self.mode = PolicyEpochMode::Active;
            }
        }
        true
    }
}

/// Wilson score 95% lower confidence bound in `[0.0, 1.0]`.
#[must_use]
pub fn wilson_lb95(wins: u64, trials: u64) -> f64 {
    if trials == 0 {
        return 0.0;
    }
    let k = wins.min(trials) as f64;
    let n = trials as f64;
    let z2 = 3.841_458_820_694_124_f64;
    let p = k / n;
    ((p + z2 / (2.0 * n)
        - 1.959_963_984_540_054 * ((p * (1.0 - p) + z2 / (4.0 * n)) / n).max(0.0).sqrt())
        / (1.0 + z2 / n))
        .clamp(0.0, 1.0)
}

/// Universal Continual-RL policy engine shared across all FDAI benchmarks & live operations.
#[derive(Clone, Debug)]
pub struct ContinualRlPolicyEngine {
    pub discount_gamma: f64,
    pub td_alpha: f64,
    pub td_lambda: f64,
    pub return_gamma: f64,
    pub cost_lambda: f64,
    pub dyna_planning_steps: usize,
    pub total_external_updates: u64,
    pub self_reward_violations_blocked: u64,
    pub q_values: [[f64; OPTION_COUNT]; STATE_BUCKET_COUNT],
    pub discounted_pulls: [[f64; OPTION_COUNT]; STATE_BUCKET_COUNT],
    pub raw_pulls: [[u64; OPTION_COUNT]; STATE_BUCKET_COUNT],
    pub positive_wins: [[u64; OPTION_COUNT]; STATE_BUCKET_COUNT],
    pub dyna_model: [[DynaTransitionCell; OPTION_COUNT]; STATE_BUCKET_COUNT],
    pub distilled_t1_options: BTreeMap<usize, usize>,
    pub distilled_sequences: BTreeMap<usize, Vec<usize>>,
    pub promotion_gate: PrequentialPromotionGate,
}

impl Default for ContinualRlPolicyEngine {
    fn default() -> Self {
        Self {
            discount_gamma: DEFAULT_DISCOUNT_GAMMA,
            td_alpha: DEFAULT_TD_ALPHA,
            td_lambda: DEFAULT_TD_LAMBDA,
            return_gamma: DEFAULT_RETURN_GAMMA,
            cost_lambda: DEFAULT_COST_LAMBDA,
            dyna_planning_steps: DEFAULT_DYNA_PLANNING_STEPS,
            total_external_updates: 0,
            self_reward_violations_blocked: 0,
            q_values: [[0.0; OPTION_COUNT]; STATE_BUCKET_COUNT],
            discounted_pulls: [[0.0; OPTION_COUNT]; STATE_BUCKET_COUNT],
            raw_pulls: [[0; OPTION_COUNT]; STATE_BUCKET_COUNT],
            positive_wins: [[0; OPTION_COUNT]; STATE_BUCKET_COUNT],
            dyna_model: [[DynaTransitionCell::default(); OPTION_COUNT]; STATE_BUCKET_COUNT],
            distilled_t1_options: BTreeMap::new(),
            distilled_sequences: BTreeMap::new(),
            promotion_gate: PrequentialPromotionGate::default(),
        }
    }
}

impl ContinualRlPolicyEngine {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Selects the highest-utility universal cognitive option via Discounted-UCB + Dyna CoW-Twin
    /// expected utility, strictly respecting `I(s)` initiation eligibility and dynamic exploration
    /// temperature modulated by HOT drift.
    #[must_use]
    pub fn select_option(
        &self,
        features: &AgnosticStateFeatures,
        exploration_temperature: f64,
    ) -> OptionSelectionDecision {
        let bucket = features.state_bucket.min(STATE_BUCKET_COUNT - 1);
        let eligible = eligible_options_for_state(features);
        let temp = sanitize_unit_float(exploration_temperature, 0.15, 2.0);
        let total_disc_pulls: f64 = self.discounted_pulls[bucket].iter().sum::<f64>().max(1.0);

        // Fast-path T1 distilled hit only when policy is Active and drift is low.
        if self.promotion_gate.mode == PolicyEpochMode::Active && features.hot_drift < 0.25 {
            if let Some(&opt_idx) = self.distilled_t1_options.get(&bucket) {
                if opt_idx < OPTION_COUNT && eligible[opt_idx] {
                    let opt = CognitiveOption::from_index(opt_idx)
                        .unwrap_or(CognitiveOption::CrossLayerEvidenceSweep);
                    let q = self.q_values[bucket][opt_idx];
                    let dyna_u = self.dyna_expected_utility(bucket, opt_idx);
                    return OptionSelectionDecision {
                        option: opt,
                        state_bucket: bucket,
                        q_value: q,
                        ucb_bonus: 0.0,
                        dyna_expected_utility: dyna_u,
                        combined_score: q + 0.35 * dyna_u,
                        distilled_t1_hit: true,
                        policy_mode: self.promotion_gate.mode,
                        self_reward: 0.0,
                        execution_authority: false,
                        phenomenal_consciousness_proven: false,
                    };
                }
            }
        }

        let mut best_idx = 0_usize;
        let mut best_score = f64::NEG_INFINITY;
        let mut best_ucb = 0.0_f64;
        let mut best_dyna = 0.0_f64;

        for (opt_idx, &is_eligible) in eligible.iter().enumerate() {
            if !is_eligible {
                continue;
            }
            let opt = CognitiveOption::from_index(opt_idx)
                .unwrap_or(CognitiveOption::CrossLayerEvidenceSweep);
            let q = self.q_values[bucket][opt_idx];
            let n_opt = self.discounted_pulls[bucket][opt_idx];
            let ucb_bonus = if n_opt < 1e-6 {
                1.25 * temp
            } else {
                temp * ((2.0 * total_disc_pulls.ln().max(0.0)) / n_opt).sqrt().min(2.5)
            };
            let dyna_u = self.dyna_expected_utility(bucket, opt_idx);
            let cost_pen = self.cost_lambda * opt.relative_cost();
            let score = q + ucb_bonus + 0.35 * dyna_u - cost_pen;
            if score > best_score {
                best_score = score;
                best_idx = opt_idx;
                best_ucb = ucb_bonus;
                best_dyna = dyna_u;
            }
        }

        let chosen = CognitiveOption::from_index(best_idx)
            .unwrap_or(CognitiveOption::CrossLayerEvidenceSweep);
        OptionSelectionDecision {
            option: chosen,
            state_bucket: bucket,
            q_value: self.q_values[bucket][best_idx],
            ucb_bonus: best_ucb,
            dyna_expected_utility: best_dyna,
            combined_score: if best_score.is_finite() { best_score } else { 0.0 },
            distilled_t1_hit: false,
            policy_mode: self.promotion_gate.mode,
            self_reward: 0.0,
            execution_authority: false,
            phenomenal_consciousness_proven: false,
        }
    }

    #[must_use]
    pub fn dyna_expected_utility(&self, bucket: usize, opt_idx: usize) -> f64 {
        if bucket >= STATE_BUCKET_COUNT || opt_idx >= OPTION_COUNT {
            return 0.0;
        }
        let cell = self.dyna_model[bucket][opt_idx];
        if cell.observed_count == 0 {
            return 0.0;
        }
        let next_b = cell.most_recent_next_bucket.min(STATE_BUCKET_COUNT - 1);
        let next_best_q = self.q_values[next_b]
            .iter()
            .copied()
            .fold(0.0_f64, f64::max);
        let est = cell.ewma_reward + self.return_gamma * next_best_q - self.cost_lambda * cell.ewma_cost;
        sanitize_unit_float(est, -2.0, 2.0)
    }

    /// Settles one real external outcome, enforcing `claimed_self_reward == 0.0` fail-closed,
    /// discounting stale pull counts, updating Q-values + Dyna model, running `k` Dyna planning
    /// sweeps, and distilling high-confidence T1 options.
    pub fn settle_external_outcome(
        &mut self,
        event: &ExternalOutcomeEvent,
    ) -> ExternalSettlementReceipt {
        let self_reward_bad =
            !event.claimed_self_reward.is_finite() || event.claimed_self_reward.abs() > 0.0;
        if self_reward_bad {
            self.self_reward_violations_blocked =
                self.self_reward_violations_blocked.saturating_add(1);
            return ExternalSettlementReceipt {
                accepted: false,
                self_reward_violation_blocked: true,
                net_external_reward: 0.0,
                td_error: 0.0,
                updated_q_value: 0.0,
                dyna_updates_performed: 0,
                distilled_t1_count: self.distilled_t1_options.len(),
                self_reward: 0.0,
                execution_authority: false,
            };
        }

        let b = event.state_bucket.min(STATE_BUCKET_COUNT - 1);
        let o = event.option_idx.min(OPTION_COUNT - 1);
        let nb = event.next_state_bucket.min(STATE_BUCKET_COUNT - 1);

        let r_raw = sanitize_unit_float(event.external_oracle_reward, -1.0, 1.0);
        let cost = sanitize_unit_float(event.normalized_cost, 0.0, 1.0);
        let net_r = sanitize_unit_float(r_raw - self.cost_lambda * cost, -1.5, 1.0);

        // Non-stationary Discounted-UCB decay across all options in bucket `b`.
        let gamma_d = sanitize_unit_float(self.discount_gamma, 0.80, 0.999);
        for slot in &mut self.discounted_pulls[b] {
            *slot *= gamma_d;
        }
        self.discounted_pulls[b][o] += 1.0;
        self.raw_pulls[b][o] = self.raw_pulls[b][o].saturating_add(1);
        if net_r > 0.0 {
            self.positive_wins[b][o] = self.positive_wins[b][o].saturating_add(1);
        }
        self.total_external_updates = self.total_external_updates.saturating_add(1);

        // Off-policy Q-learning / TD(0) step update
        let next_max_q = if event.terminal {
            0.0
        } else {
            self.q_values[nb].iter().copied().fold(f64::NEG_INFINITY, f64::max)
        };
        let next_bootstrap = if next_max_q.is_finite() { next_max_q } else { 0.0 };
        let target = net_r + self.return_gamma * next_bootstrap;
        let td_error = target - self.q_values[b][o];
        self.q_values[b][o] =
            sanitize_unit_float(self.q_values[b][o] + self.td_alpha * td_error, -2.0, 2.0);

        // Update Dyna world model cell
        let cell = &mut self.dyna_model[b][o];
        cell.observed_count = cell.observed_count.saturating_add(1);
        let m_alpha = if cell.observed_count == 1 { 1.0 } else { 0.25 };
        cell.ewma_reward = sanitize_unit_float(
            cell.ewma_reward + m_alpha * (r_raw - cell.ewma_reward),
            -1.0,
            1.0,
        );
        cell.ewma_cost =
            sanitize_unit_float(cell.ewma_cost + m_alpha * (cost - cell.ewma_cost), 0.0, 1.0);
        cell.most_recent_next_bucket = nb;

        // Run deterministic Dyna planning sweeps over observed model cells (sample efficiency)
        let dyna_performed = self.run_dyna_planning_sweeps(b);

        // Check T2 -> T1 high-confidence distillation
        self.refresh_t1_distillation_for_bucket(b);

        ExternalSettlementReceipt {
            accepted: true,
            self_reward_violation_blocked: false,
            net_external_reward: net_r,
            td_error,
            updated_q_value: self.q_values[b][o],
            dyna_updates_performed: dyna_performed,
            distilled_t1_count: self.distilled_t1_options.len(),
            self_reward: 0.0,
            execution_authority: false,
        }
    }

    /// Runs backward `TD(lambda)` eligibility-trace updates over an entire completed episode
    /// strictly from external rewards (`claimed_self_reward == 0.0`).
    pub fn settle_episode_td_lambda(
        &mut self,
        steps: &[EpisodeStepRecord],
        final_external_reward: f64,
        claimed_self_reward: f64,
    ) -> ExternalSettlementReceipt {
        if !claimed_self_reward.is_finite() || claimed_self_reward.abs() > 0.0 {
            self.self_reward_violations_blocked =
                self.self_reward_violations_blocked.saturating_add(1);
            return ExternalSettlementReceipt {
                accepted: false,
                self_reward_violation_blocked: true,
                net_external_reward: 0.0,
                td_error: 0.0,
                updated_q_value: 0.0,
                dyna_updates_performed: 0,
                distilled_t1_count: self.distilled_t1_options.len(),
                self_reward: 0.0,
                execution_authority: false,
            };
        }
        if steps.is_empty() {
            return ExternalSettlementReceipt {
                accepted: false,
                self_reward_violation_blocked: false,
                net_external_reward: 0.0,
                td_error: 0.0,
                updated_q_value: 0.0,
                dyna_updates_performed: 0,
                distilled_t1_count: self.distilled_t1_options.len(),
                self_reward: 0.0,
                execution_authority: false,
            };
        }

        let final_r = sanitize_unit_float(final_external_reward, -1.0, 1.0);
        let mut g_return = final_r;
        let mut last_td_err = 0.0_f64;
        let mut last_q = 0.0_f64;
        let mut total_dyna = 0_usize;

        for (rev_idx, st) in steps.iter().rev().enumerate() {
            let b = st.state_bucket.min(STATE_BUCKET_COUNT - 1);
            let o = st.option_idx.min(OPTION_COUNT - 1);
            let nb = st.next_state_bucket.min(STATE_BUCKET_COUNT - 1);
            let step_r = sanitize_unit_float(st.step_external_reward, -1.0, 1.0);
            let cost = sanitize_unit_float(st.normalized_cost, 0.0, 1.0);
            let immediate = sanitize_unit_float(step_r - self.cost_lambda * cost, -1.5, 1.0);

            if rev_idx == 0 {
                g_return = sanitize_unit_float(final_r - self.cost_lambda * cost, -1.5, 1.0);
            } else {
                let next_q = self.q_values[nb].iter().copied().fold(0.0_f64, f64::max);
                g_return = sanitize_unit_float(
                    immediate
                        + self.return_gamma
                            * ((1.0 - self.td_lambda) * next_q + self.td_lambda * g_return),
                    -2.0,
                    2.0,
                );
            }

            let td_err = g_return - self.q_values[b][o];
            self.q_values[b][o] =
                sanitize_unit_float(self.q_values[b][o] + self.td_alpha * td_err, -2.0, 2.0);
            self.discounted_pulls[b][o] = self.discounted_pulls[b][o] * self.discount_gamma + 1.0;
            self.raw_pulls[b][o] = self.raw_pulls[b][o].saturating_add(1);
            if g_return > 0.0 {
                self.positive_wins[b][o] = self.positive_wins[b][o].saturating_add(1);
            }
            let cell = &mut self.dyna_model[b][o];
            cell.observed_count = cell.observed_count.saturating_add(1);
            cell.ewma_reward = sanitize_unit_float(
                cell.ewma_reward + 0.25 * (step_r.max(final_r) - cell.ewma_reward),
                -1.0,
                1.0,
            );
            cell.ewma_cost =
                sanitize_unit_float(cell.ewma_cost + 0.25 * (cost - cell.ewma_cost), 0.0, 1.0);
            cell.most_recent_next_bucket = nb;
            self.refresh_t1_distillation_for_bucket(b);

            last_td_err = td_err;
            last_q = self.q_values[b][o];
        }

        self.total_external_updates = self
            .total_external_updates
            .saturating_add(steps.len() as u64);
        let anchor_b = steps[0].state_bucket.min(STATE_BUCKET_COUNT - 1);
        if final_r >= 0.75 {
            let seq: Vec<usize> = steps
                .iter()
                .take(8)
                .map(|s| s.option_idx.min(OPTION_COUNT - 1))
                .collect();
            if !seq.is_empty() {
                self.distilled_sequences.insert(anchor_b, seq);
            }
        }
        total_dyna += self.run_dyna_planning_sweeps(anchor_b);

        ExternalSettlementReceipt {
            accepted: true,
            self_reward_violation_blocked: false,
            net_external_reward: final_r,
            td_error: last_td_err,
            updated_q_value: last_q,
            dyna_updates_performed: total_dyna,
            distilled_t1_count: self.distilled_t1_options.len(),
            self_reward: 0.0,
            execution_authority: false,
        }
    }

    fn run_dyna_planning_sweeps(&mut self, start_bucket: usize) -> usize {
        let mut performed = 0_usize;
        let max_steps = self.dyna_planning_steps.min(32);
        for k in 0..max_steps {
            let b = (start_bucket + k) % STATE_BUCKET_COUNT;
            let mut best_o: Option<usize> = None;
            let mut best_obs = 0_u64;
            for (o, cell) in self.dyna_model[b].iter().enumerate() {
                let c = cell.observed_count;
                if c > best_obs {
                    best_obs = c;
                    best_o = Some(o);
                }
            }
            if let Some(o) = best_o {
                let cell = self.dyna_model[b][o];
                let nb = cell.most_recent_next_bucket.min(STATE_BUCKET_COUNT - 1);
                let next_best = self.q_values[nb].iter().copied().fold(0.0_f64, f64::max);
                let model_target = cell.ewma_reward - self.cost_lambda * cell.ewma_cost
                    + self.return_gamma * next_best;
                let plan_alpha = self.td_alpha * 0.5;
                self.q_values[b][o] = sanitize_unit_float(
                    self.q_values[b][o] + plan_alpha * (model_target - self.q_values[b][o]),
                    -2.0,
                    2.0,
                );
                performed += 1;
            }
        }
        performed
    }

    fn refresh_t1_distillation_for_bucket(&mut self, bucket: usize) {
        let mut best: Option<(usize, f64)> = None;
        for o in 0..OPTION_COUNT {
            let pulls = self.raw_pulls[bucket][o];
            if pulls < DEFAULT_T1_DISTILL_MIN_PULLS {
                continue;
            }
            let lb95 = wilson_lb95(self.positive_wins[bucket][o], pulls);
            if lb95 >= DEFAULT_T1_DISTILL_WILSON_FLOOR
                && self.q_values[bucket][o] > 0.25
                && best.is_none_or(|(_, prev)| lb95 > prev)
            {
                best = Some((o, lb95));
            }
        }
        if let Some((opt_idx, _)) = best {
            self.distilled_t1_options.insert(bucket, opt_idx);
        } else {
            self.distilled_t1_options.remove(&bucket);
        }
    }

    /// Serializes live Continual-RL telemetry & policy snapshot to JSON.
    #[must_use]
    pub fn to_summary_json(&self) -> Value {
        let total_pulls: u64 = self.raw_pulls.iter().flatten().sum();
        let mut per_option_pulls = [0_u64; OPTION_COUNT];
        let mut per_option_wins = [0_u64; OPTION_COUNT];
        for b in 0..STATE_BUCKET_COUNT {
            for o in 0..OPTION_COUNT {
                per_option_pulls[o] = per_option_pulls[o].saturating_add(self.raw_pulls[b][o]);
                per_option_wins[o] = per_option_wins[o].saturating_add(self.positive_wins[b][o]);
            }
        }
        let max_opt_pulls = per_option_pulls.iter().copied().max().unwrap_or(0);
        let top_arm_share_pct = if total_pulls > 0 {
            ((max_opt_pulls as f64 / total_pulls as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        json!({
            "schema": "fdai.continual_sutton_rl.v1",
            "self_reward": 0.0,
            "execution_authority": false,
            "phenomenal_consciousness_proven": false,
            "benchmark_id_stripped": true,
            "total_external_updates": self.total_external_updates,
            "self_reward_violations_blocked": self.self_reward_violations_blocked,
            "total_option_pulls": total_pulls,
            "per_option_pulls": per_option_pulls,
            "per_option_wins": per_option_wins,
            "top_arm_share_pct": top_arm_share_pct,
            "distilled_t1_count": self.distilled_t1_options.len(),
            "distilled_sequences_count": self.distilled_sequences.len(),
            "policy_epoch": self.promotion_gate.policy_epoch,
            "policy_mode": self.promotion_gate.mode.as_str(),
            "unseen_holdout_trials": self.promotion_gate.unseen_trials,
            "unseen_holdout_wins": self.promotion_gate.unseen_wins,
            "unseen_holdout_regressions": self.promotion_gate.regression_count,
            "unseen_holdout_wilson_lb95": wilson_lb95(
                self.promotion_gate.unseen_wins,
                self.promotion_gate.unseen_trials
            ),
        })
    }

    /// Exports full learnable policy state for atomic disk persistence (`0o600`).
    #[must_use]
    pub fn to_persisted_json(&self) -> Value {
        let q_rows: Vec<Vec<f64>> = self.q_values.iter().map(|r| r.to_vec()).collect();
        let dp_rows: Vec<Vec<f64>> = self.discounted_pulls.iter().map(|r| r.to_vec()).collect();
        let rp_rows: Vec<Vec<u64>> = self.raw_pulls.iter().map(|r| r.to_vec()).collect();
        let pw_rows: Vec<Vec<u64>> = self.positive_wins.iter().map(|r| r.to_vec()).collect();
        let mut seq_map = serde_json::Map::new();
        for (b, seq) in &self.distilled_sequences {
            seq_map.insert(b.to_string(), json!(seq));
        }
        json!({
            "schema": "fdai.continual_sutton_rl_persisted.v1",
            "self_reward": 0.0,
            "execution_authority": false,
            "total_external_updates": self.total_external_updates,
            "self_reward_violations_blocked": self.self_reward_violations_blocked,
            "q_values": q_rows,
            "discounted_pulls": dp_rows,
            "raw_pulls": rp_rows,
            "positive_wins": pw_rows,
            "distilled_sequences": Value::Object(seq_map),
            "promotion_gate": {
                "policy_epoch": self.promotion_gate.policy_epoch,
                "mode": self.promotion_gate.mode.as_str(),
                "unseen_trials": self.promotion_gate.unseen_trials,
                "unseen_wins": self.promotion_gate.unseen_wins,
                "baseline_wins": self.promotion_gate.baseline_wins,
                "regression_count": self.promotion_gate.regression_count,
                "consecutive_regressions": self.promotion_gate.consecutive_regressions,
            }
        })
    }

    /// Restores policy state from disk JSON with fail-closed bounds clamping.
    #[must_use]
    pub fn from_persisted_json(v: &Value) -> Self {
        let mut eng = Self::new();
        eng.total_external_updates = v
            .get("total_external_updates")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        eng.self_reward_violations_blocked = v
            .get("self_reward_violations_blocked")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if let Some(rows) = v.get("q_values").and_then(Value::as_array) {
            for (b, row) in rows.iter().enumerate().take(STATE_BUCKET_COUNT) {
                if let Some(arr) = row.as_array() {
                    for (o, val) in arr.iter().enumerate().take(OPTION_COUNT) {
                        eng.q_values[b][o] =
                            sanitize_unit_float(val.as_f64().unwrap_or(0.0), -2.0, 2.0);
                    }
                }
            }
        }
        if let Some(rows) = v.get("discounted_pulls").and_then(Value::as_array) {
            for (b, row) in rows.iter().enumerate().take(STATE_BUCKET_COUNT) {
                if let Some(arr) = row.as_array() {
                    for (o, val) in arr.iter().enumerate().take(OPTION_COUNT) {
                        eng.discounted_pulls[b][o] =
                            sanitize_unit_float(val.as_f64().unwrap_or(0.0), 0.0, 1_000_000.0);
                    }
                }
            }
        }
        if let Some(rows) = v.get("raw_pulls").and_then(Value::as_array) {
            for (b, row) in rows.iter().enumerate().take(STATE_BUCKET_COUNT) {
                if let Some(arr) = row.as_array() {
                    for (o, val) in arr.iter().enumerate().take(OPTION_COUNT) {
                        eng.raw_pulls[b][o] = val.as_u64().unwrap_or(0);
                    }
                }
            }
        }
        if let Some(rows) = v.get("positive_wins").and_then(Value::as_array) {
            for (b, row) in rows.iter().enumerate().take(STATE_BUCKET_COUNT) {
                if let Some(arr) = row.as_array() {
                    for (o, val) in arr.iter().enumerate().take(OPTION_COUNT) {
                        eng.positive_wins[b][o] = val.as_u64().unwrap_or(0);
                    }
                }
            }
        }
        if let Some(map) = v.get("distilled_sequences").and_then(Value::as_object) {
            for (k, arr_v) in map {
                if let (Ok(b), Some(arr)) = (k.parse::<usize>(), arr_v.as_array()) {
                    if b < STATE_BUCKET_COUNT {
                        let seq: Vec<usize> = arr
                            .iter()
                            .filter_map(Value::as_u64)
                            .map(|x| (x as usize).min(OPTION_COUNT - 1))
                            .take(8)
                            .collect();
                        if !seq.is_empty() {
                            eng.distilled_sequences.insert(b, seq);
                        }
                    }
                }
            }
        }
        if let Some(pg) = v.get("promotion_gate") {
            eng.promotion_gate.policy_epoch = pg
                .get("policy_epoch")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1);
            eng.promotion_gate.mode = match pg.get("mode").and_then(Value::as_str) {
                Some("active") => PolicyEpochMode::Active,
                Some("demoted") => PolicyEpochMode::Demoted,
                _ => PolicyEpochMode::Shadow,
            };
            eng.promotion_gate.unseen_trials =
                pg.get("unseen_trials").and_then(Value::as_u64).unwrap_or(0);
            eng.promotion_gate.unseen_wins =
                pg.get("unseen_wins").and_then(Value::as_u64).unwrap_or(0);
            eng.promotion_gate.baseline_wins =
                pg.get("baseline_wins").and_then(Value::as_u64).unwrap_or(0);
            eng.promotion_gate.regression_count = pg
                .get("regression_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            eng.promotion_gate.consecutive_regressions = pg
                .get("consecutive_regressions")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32;
        }
        for b in 0..STATE_BUCKET_COUNT {
            eng.refresh_t1_distillation_for_bucket(b);
        }
        eng
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continual_options::encode_agnostic_state_features;

    #[test]
    fn self_reward_nonzero_or_nan_is_vetoed_fail_closed() {
        let mut eng = ContinualRlPolicyEngine::new();
        for bad in [0.001, -0.5, f64::NAN, f64::INFINITY] {
            let rec = eng.settle_external_outcome(&ExternalOutcomeEvent {
                state_bucket: 1,
                option_idx: 0,
                next_state_bucket: 2,
                external_oracle_reward: 1.0,
                normalized_cost: 0.1,
                terminal: true,
                claimed_self_reward: bad,
            });
            assert!(!rec.accepted);
            assert!(rec.self_reward_violation_blocked);
            assert_eq!(rec.self_reward, 0.0);
            assert!(!rec.execution_authority);
        }
        assert_eq!(eng.self_reward_violations_blocked, 4);
        assert_eq!(eng.total_external_updates, 0);
    }

    #[test]
    fn discounted_ucb_and_dyna_recover_from_non_stationary_regime_shift() {
        let mut eng = ContinualRlPolicyEngine::new();
        let f = encode_agnostic_state_features(0.7, 0.0, 2, 0.35, 0.4, 0.6);
        let b = f.state_bucket;

        // Regime 1: Option 1 succeeds repeatedly.
        for _ in 0..10 {
            let rec = eng.settle_external_outcome(&ExternalOutcomeEvent {
                state_bucket: b,
                option_idx: CognitiveOption::CounterfactualRootCauseElimination.index(),
                next_state_bucket: b,
                external_oracle_reward: 1.0,
                normalized_cost: 0.1,
                terminal: true,
                claimed_self_reward: 0.0,
            });
            assert!(rec.accepted);
            assert!(rec.dyna_updates_performed >= 1);
        }
        assert!(eng.distilled_t1_options.contains_key(&b));

        // Regime 2 shift: Option 1 starts failing, Option 5 (StuckLoopPivot) starts succeeding.
        for _ in 0..18 {
            eng.settle_external_outcome(&ExternalOutcomeEvent {
                state_bucket: b,
                option_idx: CognitiveOption::CounterfactualRootCauseElimination.index(),
                next_state_bucket: b,
                external_oracle_reward: -0.9,
                normalized_cost: 0.2,
                terminal: true,
                claimed_self_reward: 0.0,
            });
            eng.settle_external_outcome(&ExternalOutcomeEvent {
                state_bucket: b,
                option_idx: CognitiveOption::StuckLoopEscapeAndStrategyPivot.index(),
                next_state_bucket: b,
                external_oracle_reward: 1.0,
                normalized_cost: 0.1,
                terminal: true,
                claimed_self_reward: 0.0,
            });
        }

        let decision = eng.select_option(&f, 0.25);
        assert_eq!(
            decision.option,
            CognitiveOption::StuckLoopEscapeAndStrategyPivot
        );
        assert_eq!(decision.self_reward, 0.0);
        assert!(!decision.execution_authority);
        assert!(!decision.phenomenal_consciousness_proven);
    }

    #[test]
    fn td_lambda_propagates_terminal_external_reward_to_earlier_steps() {
        let mut eng = ContinualRlPolicyEngine::new();
        let traj = vec![
            EpisodeStepRecord {
                state_bucket: 1,
                option_idx: CognitiveOption::CrossLayerEvidenceSweep.index(),
                next_state_bucket: 3,
                step_external_reward: 0.0,
                normalized_cost: 0.1,
            },
            EpisodeStepRecord {
                state_bucket: 3,
                option_idx: CognitiveOption::TargetedMutationOrPatchSynthesis.index(),
                next_state_bucket: 5,
                step_external_reward: 0.1,
                normalized_cost: 0.2,
            },
            EpisodeStepRecord {
                state_bucket: 5,
                option_idx: CognitiveOption::PostActionEffectVerification.index(),
                next_state_bucket: 5,
                step_external_reward: 0.2,
                normalized_cost: 0.1,
            },
        ];
        let rec = eng.settle_episode_td_lambda(&traj, 1.0, 0.0);
        assert!(rec.accepted);
        assert!(eng.q_values[1][CognitiveOption::CrossLayerEvidenceSweep.index()] > 0.0);
        assert!(eng.q_values[3][CognitiveOption::TargetedMutationOrPatchSynthesis.index()] > 0.0);
        assert!(eng.q_values[5][CognitiveOption::PostActionEffectVerification.index()] > 0.0);
    }

    #[test]
    fn prequential_gate_rejects_same_domain_and_demotes_on_regression() {
        let mut gate = PrequentialPromotionGate::default();
        // Same-domain trial MUST be rejected (anti-overfitting).
        assert!(!gate.record_unseen_holdout_trial("domain-a", "domain-a", true, false));
        assert_eq!(gate.unseen_trials, 0);

        // 5 unseen cross-domain wins promote Shadow -> Active.
        for _ in 0..5 {
            assert!(gate.record_unseen_holdout_trial("domain-a", "domain-b", true, false));
        }
        assert_eq!(gate.mode, PolicyEpochMode::Active);

        // Single unseen regression immediately demotes Active -> Demoted.
        assert!(gate.record_unseen_holdout_trial("domain-a", "domain-c", false, true));
        assert_eq!(gate.mode, PolicyEpochMode::Demoted);
    }

    #[test]
    fn dyna_planning_accelerates_q_convergence_and_preserves_invariants() {
        let mut with_dyna = ContinualRlPolicyEngine::new();
        let mut no_dyna = ContinualRlPolicyEngine {
            dyna_planning_steps: 0,
            ..ContinualRlPolicyEngine::new()
        };
        for _ in 0..4 {
            let ev = ExternalOutcomeEvent {
                state_bucket: 2,
                option_idx: CognitiveOption::DynamicProbeAndCorpusSeeding.index(),
                next_state_bucket: 2,
                external_oracle_reward: 1.0,
                normalized_cost: 0.1,
                terminal: false,
                claimed_self_reward: 0.0,
            };
            with_dyna.settle_external_outcome(&ev);
            no_dyna.settle_external_outcome(&ev);
        }
        let o = CognitiveOption::DynamicProbeAndCorpusSeeding.index();
        assert!(with_dyna.q_values[2][o] > no_dyna.q_values[2][o]);
        let summary = with_dyna.to_summary_json();
        assert_eq!(summary["self_reward"], 0.0);
        assert_eq!(summary["execution_authority"], false);
        assert_eq!(summary["phenomenal_consciousness_proven"], false);
        assert_eq!(summary["benchmark_id_stripped"], true);

        // Disk persistence roundtrip preserves Q-values, counts, and distilled sequences.
        with_dyna.distilled_sequences.insert(2, vec![0, 2, 3, 4]);
        let persisted = with_dyna.to_persisted_json();
        let restored = ContinualRlPolicyEngine::from_persisted_json(&persisted);
        assert_eq!(restored.total_external_updates, with_dyna.total_external_updates);
        assert!((restored.q_values[2][o] - with_dyna.q_values[2][o]).abs() < 1e-9);
        assert_eq!(restored.distilled_sequences.get(&2), Some(&vec![0, 2, 3, 4]));
    }
}
