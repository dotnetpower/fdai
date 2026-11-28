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
