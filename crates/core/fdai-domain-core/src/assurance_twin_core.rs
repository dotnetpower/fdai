// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Native Pure-Rust Assurance Twin Copy-on-Write Branch Simulator.
//!
//! Evaluates candidate `ActionType` interventions over a nonlinear/time-unrolled dynamical causal
//! ontology with Conformal uncertainty intervals and strict `execution_authority = false`.

use crate::causal_ontology::{
    simulate_time_unrolled_feedback, ConformalInterval, DynamicalCausalEdge,
    TimeUnrolledFeedbackReceipt,
};
use crate::ontology_catalog::canonical_json_digest;
use serde_json::json;
use std::collections::BTreeMap;

pub const MAX_TWIN_BRANCHES: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct TwinBranchSpec {
    pub branch_id: String,
    pub action_type_id: String,
    pub treatment_node: String,
    pub do_value: f64,
    pub outcome_node: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TwinBranchOutcome {
    pub branch_id: String,
    pub action_type_id: String,
    pub predicted_outcome: f64,
    pub conformal_interval: ConformalInterval,
    pub converged: bool,
    pub steps_executed: usize,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
    pub scenario_digest: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TwinSimulationReport {
    pub objective: String,
    pub branches: Vec<TwinBranchOutcome>,
    pub recommended_branch_id: Option<String>,
    pub comparison_digest: String,
    pub execution_authority: bool,
}

/// Simulate up to `MAX_TWIN_BRANCHES` Copy-on-Write interventions over a shared dynamical graph.
#[allow(clippy::too_many_arguments)]
pub fn simulate_twin_branches(
    edges: &[DynamicalCausalEdge],
    initial_state: &BTreeMap<String, f64>,
    branches: &[TwinBranchSpec],
    inhibitors: &BTreeMap<String, Option<bool>>,
    steps: usize,
    damping: f64,
    conformal_half_width: f64,
    target_coverage: f64,
    minimize_outcome: bool,
) -> Result<TwinSimulationReport, &'static str> {
    if branches.is_empty() || branches.len() > MAX_TWIN_BRANCHES {
        return Err("twin branches count must be within 1..=32");
    }
    if !conformal_half_width.is_finite() || conformal_half_width < 0.0 {
        return Err("conformal_half_width must be finite and >= 0");
    }

    let mut outcomes = Vec::with_capacity(branches.len());
    for b in branches {
        let sim: TimeUnrolledFeedbackReceipt = simulate_time_unrolled_feedback(
            edges,
            initial_state,
            &b.treatment_node,
            b.do_value,
            steps,
            damping,
            inhibitors,
        )?;
        let predicted = sim
            .final_values
            .get(&b.outcome_node)
            .copied()
            .ok_or("outcome node missing in twin simulation result")?;
        let interval = ConformalInterval {
            lower: predicted - conformal_half_width,
            point: predicted,
            upper: predicted + conformal_half_width,
            target_coverage: target_coverage.clamp(0.5, 0.999),
        };
        let scenario_digest = canonical_json_digest(&json!({
            "branch_id": b.branch_id,
            "action_type_id": b.action_type_id,
            "treatment": b.treatment_node,
            "do_value": format!("{:.6}", b.do_value),
            "outcome": b.outcome_node,
            "predicted": format!("{:.6}", predicted),
            "converged": sim.converged,
        }));
        outcomes.push(TwinBranchOutcome {
            branch_id: b.branch_id.clone(),
            action_type_id: b.action_type_id.clone(),
            predicted_outcome: predicted,
            conformal_interval: interval,
            converged: sim.converged,
            steps_executed: sim.steps_executed,
            inhibited_edges: sim.inhibited_edges,
            uncertain_edges: sim.uncertain_edges,
            scenario_digest,
        });
    }

    outcomes.sort_by(|a, b| {
        if minimize_outcome {
            a.predicted_outcome.total_cmp(&b.predicted_outcome)
        } else {
            b.predicted_outcome.total_cmp(&a.predicted_outcome)
        }
    });
    let recommended_branch_id = outcomes
        .first()
        .filter(|o| o.converged && o.uncertain_edges == 0)
        .map(|o| o.branch_id.clone());
    let comparison_digest = canonical_json_digest(&json!({
        "objective": if minimize_outcome { "minimize" } else { "maximize" },
        "digests": outcomes.iter().map(|o| o.scenario_digest.as_str()).collect::<Vec<_>>(),
    }));

    Ok(TwinSimulationReport {
        objective: String::from(if minimize_outcome { "minimize" } else { "maximize" }),
        branches: outcomes,
        recommended_branch_id,
        comparison_digest,
        execution_authority: false,
    })
}

/// Build a two-phase HOT pre-registration forecast ticket from an Assurance Twin branch outcome
/// BEFORE physical change execution (`execution_authority = false`).
#[must_use]
pub fn build_twin_preregistration_ticket(
    ticket_id: u64,
    domain_slug: &str,
    target_scope: &str,
    outcome: &TwinBranchOutcome,
    baseline_metric: f64,
    minimize_outcome: bool,
    now_unix_ms: u64,
) -> crate::higher_order_monitor::HotPreRegistrationTicketContract {
    if !outcome.predicted_outcome.is_finite()
        || !outcome.conformal_interval.lower.is_finite()
        || !outcome.conformal_interval.upper.is_finite()
        || !outcome.conformal_interval.target_coverage.is_finite()
        || outcome.conformal_interval.upper < outcome.conformal_interval.lower
    {
        return crate::higher_order_monitor::HotPreRegistrationTicketContract {
            ticket_id: 0,
            domain_slug: domain_slug.trim().to_string(),
            target_scope: target_scope.trim().to_string(),
            action_type_id: outcome.action_type_id.clone(),
            pre_registered_s1_conf: 0.05,
            predicted_rel_gain: 0.0,
            scenario_digest: outcome.scenario_digest.clone(),
            registered_unix_ms: now_unix_ms,
            ttl_ms: crate::higher_order_monitor::DEFAULT_TICKET_TTL_MS,
            execution_authority: false,
        };
    }
    let half_width = ((outcome.conformal_interval.upper - outcome.conformal_interval.lower) / 2.0)
        .abs();
    let uncertainty_penalty = if baseline_metric.is_finite() && baseline_metric.abs() > 1e-6 {
        (half_width / baseline_metric.abs()).clamp(0.0, 0.55)
    } else {
        half_width.clamp(0.0, 0.55)
    };
    let edge_penalty = (outcome.uncertain_edges as f64 * 0.12).min(0.45);
    let base_conf = if outcome.converged {
        outcome.conformal_interval.target_coverage
    } else {
        0.35
    };
    let pre_conf = (base_conf - uncertainty_penalty - edge_penalty).clamp(0.05, 0.99);

    let predicted_rel_gain = if !baseline_metric.is_finite() || baseline_metric.abs() <= 1e-9 {
        0.0
    } else {
        let improvement = if minimize_outcome {
            baseline_metric - outcome.predicted_outcome
        } else {
            outcome.predicted_outcome - baseline_metric
        };
        (improvement / baseline_metric.abs()).clamp(0.0, 1.0)
    };

    crate::higher_order_monitor::HotPreRegistrationTicketContract {
        ticket_id,
        domain_slug: domain_slug.trim().to_string(),
        target_scope: target_scope.trim().to_string(),
        action_type_id: outcome.action_type_id.clone(),
        pre_registered_s1_conf: crate::higher_order_monitor::round4(pre_conf),
        predicted_rel_gain: crate::higher_order_monitor::round4(predicted_rel_gain),
        scenario_digest: outcome.scenario_digest.clone(),
        registered_unix_ms: now_unix_ms,
        ttl_ms: crate::higher_order_monitor::DEFAULT_TICKET_TTL_MS,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::causal_ontology::{CausalMechanismKind, CausalPolarity};

    #[test]
    fn simulate_twin_branches_ranks_interventions_with_conformal_bounds_and_no_authority() -> Result<(), &'static str> {
        let edges = vec![DynamicalCausalEdge {
            from: String::from("pool_cap"),
            to: String::from("latency_ms"),
            weight: 0.8,
            polarity: CausalPolarity::Inhibitory,
            mechanism: CausalMechanismKind::Linear,
            lag_steps: 1,
            unless_inhibitors: vec![],
        }];
        let mut init = BTreeMap::new();
        init.insert(String::from("pool_cap"), 1.0);
        init.insert(String::from("latency_ms"), 0.5);
        let branches = vec![
            TwinBranchSpec {
                branch_id: String::from("scale_small"),
                action_type_id: String::from("ops.scale-out"),
                treatment_node: String::from("pool_cap"),
                do_value: 2.0,
                outcome_node: String::from("latency_ms"),
            },
            TwinBranchSpec {
                branch_id: String::from("scale_large"),
                action_type_id: String::from("ops.scale-out"),
                treatment_node: String::from("pool_cap"),
                do_value: 4.0,
                outcome_node: String::from("latency_ms"),
            },
        ];
        let report = simulate_twin_branches(
            &edges,
            &init,
            &branches,
            &BTreeMap::new(),
            12,
            0.7,
            0.15,
            0.90,
            true,
        )?;
        assert!(!report.execution_authority);
        assert_eq!(report.branches.len(), 2);
        assert_eq!(report.branches[0].branch_id, "scale_large");
        assert!(report.branches[0].conformal_interval.lower < report.branches[0].conformal_interval.upper);
        assert!(report.comparison_digest.starts_with("sha256:"));
        Ok(())
    }
}
