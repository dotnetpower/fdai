//! FDAI Code & Container Security Higher-Order Thought (HOT) + Causal Ontology Wire Contracts.
//!
//! Constitutional invariants:
//! - `execution_authority` is ALWAYS `false` (advisory/subtractive/veto only)
//! - `self_reward` is ALWAYS `0.0` (internal grading never grants reward or promotion)
//! - `phenomenal_consciousness_proven` is ALWAYS `false` (functional epistemic monitor only)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

/// One atomic conjunctive (`AND`) precondition inside an N-ary attack hyperedge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HyperedgePreconditionContract {
    pub kind: String,
    pub label: String,
    /// Tri-state observation: `"true" | "false" | "unknown"` (Fail-Closed on `"unknown"`).
    pub state: String,
    pub evidence_ref: String,
}

/// Higher-Order N-ary conjunctive (`AND`) hyperedge representing simultaneous exploit preconditions
/// (`InternetExposed ∧ ReachableCode ∧ VulnerableSymbol ∧ IdentityPrivilege ∧ UninhibitedControl`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AttackPreconditionHyperedgeContract {
    pub hyperedge_id: String,
    pub path_id: String,
    pub finding_id: String,
    pub preconditions: Vec<HyperedgePreconditionContract>,
    pub conjunctive_probability: f64,
    pub fail_closed_upper_bound: f64,
    pub unknown_preconditions_count: usize,
    pub falsified_preconditions_count: usize,
}

/// Unified security ontology entity normalizing SAST (CWE), SCA (PURL), Container Image (Digest),
/// MSRC CSAF (CVE), and live Cloud Resource anchors into a single canonical graph record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedSecurityOntologyEntityContract {
    pub entity_id: String,
    pub entity_kind: String,
    pub canonical_key: String,
    pub cwe_ids: Vec<String>,
    pub cve_ids: Vec<String>,
    pub purls: Vec<String>,
    pub image_digests: Vec<String>,
    pub anchored_resources: Vec<String>,
    pub msrc_exploited: bool,
    pub execution_authority: bool,
}

/// Deterministic policy & HIL gate verdict derived from HOT calibration, Toxic P0 paths, and Min-Cut bundles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodeSecurityPolicyGateVerdictContract {
    /// `"block" | "hil_required" | "shadow_allow"`
    pub verdict: String,
    pub reasons: Vec<String>,
    pub toxic_p0_count: usize,
    pub downgraded_count: usize,
    pub zombie_habit_veto: bool,
    pub rolling_brier_ema: f64,
    pub recommended_min_cut_actions: Vec<String>,
    pub execution_authority: bool,
}

/// Second-order (H2) metacognitive verdict bound to an individual code/SCA/image vulnerability finding.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodeSecurityHotVerdictContract {
    pub finding_id: String,
    pub s1_confidence: f64,
    pub fok_score: f64,
    pub edge_completeness: f64,
    pub tot_active: bool,
    pub recommended_sweeps: u8,
    #[serde(default)]
    pub sweeps_executed: u8,
    #[serde(default)]
    pub tot_resweep_corroborated: bool,
    pub recurrent_convergence: f64,
    pub awareness_ignited: bool,
    pub live_state_drift_linf: f64,
    pub misrepresentation_blocked: bool,
    pub calibrated_confidence: f64,
    pub original_verdict: String,
    pub adjusted_verdict: String,
    pub downgraded: bool,
    #[serde(default)]
    pub bipolar_support_damped: f64,
    #[serde(default)]
    pub bipolar_refute_damped: f64,
    #[serde(default)]
    pub net_bipolar_margin: f64,
    #[serde(default)]
    pub distinct_support_lineages: u8,
    #[serde(default)]
    pub distinct_refute_lineages: u8,
    #[serde(default)]
    pub lexical_certain_blocked: bool,
    #[serde(default)]
    pub causal_pn: f64,
    #[serde(default)]
    pub causal_ps: f64,
    #[serde(default)]
    pub causal_verdict: String,
    #[serde(default)]
    pub chokepoint_id: String,
    #[serde(default)]
    pub cwe_pillar: String,
    #[serde(default)]
    pub unless_prevention_gap: String,
    #[serde(default)]
    pub spoofed_sanitizer_detected: bool,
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
    #[serde(default)]
    pub anchor_quality: String,
    #[serde(default)]
    pub hyperedge: Option<AttackPreconditionHyperedgeContract>,
    #[serde(default)]
    pub conformal_risk_interval: [f64; 2],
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
    #[serde(default)]
    pub counterfactual_method: String,
    #[serde(default)]
    pub abducted_exogenous_sum: f64,
    #[serde(default)]
    pub noisy_or_factual_risk: f64,
    #[serde(default)]
    pub noisy_or_counterfactual_risk: f64,
    #[serde(default)]
    pub noisy_or_risk_reduction_pct: f64,
    #[serde(default)]
    pub probability_of_necessity: f64,
    #[serde(default)]
    pub probability_of_sufficiency: f64,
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

/// Joint multi-intervention Pearl Rung-3 counterfactual bundle (`do(S = 0.0)` over `k = 1..=3`
/// simultaneous targets) with Noisy-OR joint risk reduction and interaction synergy delta.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JointCounterfactualBundleContract {
    pub k: usize,
    pub target_nodes: Vec<String>,
    pub actions: Vec<String>,
    pub paths_severed: usize,
    pub total_paths: usize,
    pub factual_risk: f64,
    pub joint_counterfactual_risk: f64,
    pub joint_ite: f64,
    pub joint_reduction_pct: f64,
    pub noisy_or_joint_reduction_pct: f64,
    /// `joint_ite - sum(single_ites)`: detects super-additive synergy (>0) vs overlapping redundancy (<0).
    pub synergy_delta: f64,
    pub counterfactual_method: String,
    pub execution_authority: bool,
}

/// Leave-One-Out counterfactual attribution for one conjunctive precondition kind inside a
/// Crown-Jewel DNF (`OR` of `AND`-hyperedges) compromise model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PreconditionAttributionContract {
    pub precondition_kind: String,
    pub baseline_dnf_risk: f64,
    pub counterfactual_risk_if_eliminated: f64,
    pub marginal_risk_reduction: f64,
    #[serde(default)]
    pub exact_shapley_value: f64,
    pub attribution_share_pct: f64,
}

/// Crown-Jewel DNF (`OR` of N-ary `AND`-hyperedges) compromise probability & precondition sensitivity.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrownJewelDnfRiskContract {
    pub crown_jewel_name: String,
    pub hyperedges_count: usize,
    pub dnf_compromise_probability: f64,
    pub dnf_fail_closed_upper_bound: f64,
    #[serde(default)]
    pub shapley_efficiency_residual: f64,
    pub dominant_precondition_kind: String,
    pub precondition_attributions: Vec<PreconditionAttributionContract>,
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
    #[serde(default)]
    pub noisy_or_compromise_probability: f64,
    #[serde(default)]
    pub conformal_risk_interval: [f64; 2],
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
    pub unanchored_findings_count: usize,
    #[serde(default)]
    pub signals_truncated: bool,
    #[serde(default)]
    pub omitted_signals_count: usize,
    #[serde(default)]
    pub topology_source: String,
    #[serde(default)]
    pub bitemporal_as_of_iso: String,
    #[serde(default)]
    pub adjudication_query_status: String,
    #[serde(default)]
    pub tot_resweep_executed_count: usize,
    #[serde(default)]
    pub tot_resweep_corroborated_count: usize,
    #[serde(default)]
    pub hyperedges_evaluated: usize,
    #[serde(default)]
    pub evaluation_elapsed_us: u64,
    #[serde(default)]
    pub topology_freshness_seconds: Option<u64>,
    #[serde(default)]
    pub topology_stale: bool,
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
