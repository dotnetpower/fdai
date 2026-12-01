//! FDAI Code & Container Security Higher-Order Thought (HOT) + Causal Ontology Wire Contracts.
//!
//! Constitutional invariants:
//! - `execution_authority` is ALWAYS `false` (advisory/subtractive/veto only)
//! - `self_reward` is ALWAYS `0.0` (internal grading never grants reward or promotion)
//! - `phenomenal_consciousness_proven` is ALWAYS `false` (functional epistemic monitor only)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

/// Second-order (H2) metacognitive verdict bound to an individual code/SCA/image vulnerability finding.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodeSecurityHotVerdictContract {
    pub finding_id: String,
    pub s1_confidence: f64,
    pub fok_score: f64,
    pub edge_completeness: f64,
    pub tot_active: bool,
    pub recommended_sweeps: u8,
    pub recurrent_convergence: f64,
    pub awareness_ignited: bool,
    pub live_state_drift_linf: f64,
    pub misrepresentation_blocked: bool,
    pub calibrated_confidence: f64,
    pub original_verdict: String,
    pub adjusted_verdict: String,
    pub downgraded: bool,
    pub reasons: Vec<String>,
    pub receipt_digest: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

/// Multi-hop Code -> Image -> Workload -> Identity -> RBAC -> Crown-Jewel attack path verified
/// against live ontology topology with Pearl 3-valued `unless` inhibition (`Allow`/`Inhibit`/`Unknown`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChainedAttackPathContract {
    pub path_id: String,
    pub finding_id: String,
    pub rule_id: String,
    pub base_severity: String,
    pub escalated_severity: String,
    pub escalated_to_toxic_p0: bool,
    pub hop_count: usize,
    pub node_chain: Vec<String>,
    pub edge_relations: Vec<String>,
    pub crown_jewel_target: String,
    pub internet_exposed_entry: bool,
    pub inhibited_controls: Vec<String>,
    pub uncertain_controls: Vec<String>,
    pub effective_exposure_score: f64,
    pub hot_verdict: CodeSecurityHotVerdictContract,
}

/// Pearl Rung-2 `do(fix)` / Rung-3 Counterfactual Minimum-Cut remediation ranking entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CounterfactualRemediationContract {
    pub action_id: String,
    pub action_kind: String,
    pub target_node: String,
    pub summary: String,
    pub paths_severed: usize,
    pub factual_crown_jewel_risk: f64,
    pub counterfactual_crown_jewel_risk: f64,
    pub risk_reduction_ite: f64,
    pub risk_reduction_pct: f64,
    pub uncertain_edges: usize,
    pub is_min_cut_candidate: bool,
    pub execution_authority: bool,
}

/// Greedy K-Cut multi-intervention remediation bundle (k = 1..3 actions combined).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MinCutBundleContract {
    pub k: usize,
    pub actions: Vec<String>,
    pub target_nodes: Vec<String>,
    pub total_paths_severed: usize,
    pub total_paths: usize,
    pub combined_risk_reduction_ite: f64,
    pub combined_risk_reduction_pct: f64,
    pub execution_authority: bool,
}

/// Reverse Crown-Jewel Blast Radius: starting FROM a high-value data/secret asset,
/// lists every reachable code finding, entry workload, and shortest attack hop count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrownJewelBlastRadiusContract {
    pub crown_jewel_name: String,
    pub total_attack_paths: usize,
    pub toxic_p0_paths: usize,
    pub min_hop_distance: usize,
    pub max_exposure_score: f64,
    pub exposed_finding_ids: Vec<String>,
    pub entry_workloads: Vec<String>,
    pub uncertain_controls_count: usize,
}

/// Temporal Attack-Path Drift comparing a baseline vs candidate HOT × Causal Ontology snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AttackPathDriftReportContract {
    pub base_paths_count: usize,
    pub head_paths_count: usize,
    pub newly_opened_paths: Vec<String>,
    pub newly_opened_toxic_p0_paths: Vec<String>,
    pub remediated_paths: Vec<String>,
    pub brier_delta: f64,
    pub security_posture_regressed: bool,
    pub execution_authority: bool,
}

/// Aggregate HOT metacognitive calibration & Zombie-Habit status for the code-security domain.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotVulnerabilityCalibrationContract {
    pub domain_slug: String,
    pub findings_evaluated: usize,
    pub ignited_count: usize,
    pub tot_triggered_count: usize,
    pub misrepresentation_blocked_count: usize,
    pub toxic_chained_paths_count: usize,
    pub uncertain_control_paths_count: usize,
    pub rolling_brier_ema: f64,
    pub zombie_habit_veto: bool,
    pub paradigm_shift_required: bool,
    pub settled_tickets_count: usize,
    pub negative_conformance_count: usize,
    #[serde(default)]
    pub brier_source: String,
    #[serde(default)]
    pub ontology_nodes_indexed: usize,
    #[serde(default)]
    pub ontology_edges_indexed: usize,
    #[serde(default)]
    pub anchored_findings_count: usize,
    #[serde(default)]
    pub evaluation_elapsed_us: u64,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let s = CodeSecurityHotVerdictContract::default();
        assert!(!s.execution_authority);
        assert_eq!(s.self_reward, 0.0);
        assert!(!s.phenomenal_consciousness_proven);
        let c = HotVulnerabilityCalibrationContract::default();
        assert!(!c.execution_authority);
        assert_eq!(c.self_reward, 0.0);
        assert!(!c.phenomenal_consciousness_proven);
    }
}
