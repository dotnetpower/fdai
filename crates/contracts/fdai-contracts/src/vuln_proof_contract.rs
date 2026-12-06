//! Canonical Proof-Carrying Vulnerability Finding & Fail-Closed Traversal Budget Contracts.
//!
//! Single source of truth shared across static analysis (`fdai-code-analyzer`), domain core
//! (`fdai-domain-core`), cloud formal verification, directed fuzzing, provenance anomaly
//! detection, and independent effect verification (`Vidar`).
//!
//! Hard Constitutional Invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0` and finite.
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
//! - `shadow_only` is ALWAYS `true` for emitted findings.
//! - Any traversal budget truncation (`truncated == true` or `omitted_count > 0`) fails closed
//!   and blocks autonomous promotion.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

use crate::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};

pub const VULN_PROOF_CONTRACT_SCHEMA_VERSION: &str = "1.0.0";
pub const DEFAULT_MAX_HOPS: usize = 6;
pub const DEFAULT_MAX_NODES: usize = 2048;
pub const DEFAULT_MAX_PATHS: usize = 128;

/// Configurable bounded traversal budget replacing hardcoded silent-cutoff constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraversalBudget {
    pub max_hops: usize,
    pub max_nodes: usize,
    pub max_paths: usize,
}

impl Default for TraversalBudget {
    fn default() -> Self {
        Self {
            max_hops: DEFAULT_MAX_HOPS,
            max_nodes: DEFAULT_MAX_NODES,
            max_paths: DEFAULT_MAX_PATHS,
        }
    }
}

impl TraversalBudget {
    #[must_use]
    pub const fn new(max_hops: usize, max_nodes: usize, max_paths: usize) -> Self {
        Self {
            max_hops,
            max_nodes,
            max_paths,
        }
    }

    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.max_hops > 0 && self.max_nodes > 0 && self.max_paths > 0
    }
}

/// Explicit Fail-Closed receipt emitted by every bounded graph/path traversal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruncatedBudgetReceipt {
    pub truncated: bool,
    pub omitted_count: usize,
    pub observed_hops: usize,
    pub observed_nodes: usize,
    pub observed_paths: usize,
    pub max_hops: usize,
    pub max_nodes: usize,
    pub max_paths: usize,
}

impl TruncatedBudgetReceipt {
    #[must_use]
    pub const fn complete(
        budget: TraversalBudget,
        observed_hops: usize,
        observed_nodes: usize,
        observed_paths: usize,
    ) -> Self {
        Self {
            truncated: false,
            omitted_count: 0,
            observed_hops,
            observed_nodes,
            observed_paths,
            max_hops: budget.max_hops,
            max_nodes: budget.max_nodes,
            max_paths: budget.max_paths,
        }
    }

    #[must_use]
    pub const fn is_complete(&self) -> bool {
        !self.truncated && self.omitted_count == 0
    }
}

/// Evaluates observed traversal counters against a configured `TraversalBudget`.
/// Fails closed (`truncated = true`) whenever any limit is invalid, exceeded, or items were omitted.
#[must_use]
pub const fn evaluate_traversal_budget(
    budget: TraversalBudget,
    observed_hops: usize,
    observed_nodes: usize,
    observed_paths: usize,
    omitted_count: usize,
) -> TruncatedBudgetReceipt {
    let invalid = !budget.is_valid();
    let exceeded = observed_hops > budget.max_hops
        || observed_nodes > budget.max_nodes
        || observed_paths > budget.max_paths
        || omitted_count > 0;
    TruncatedBudgetReceipt {
        truncated: invalid || exceeded,
        omitted_count,
        observed_hops,
        observed_nodes,
        observed_paths,
        max_hops: budget.max_hops,
        max_nodes: budget.max_nodes,
        max_paths: budget.max_paths,
    }
}

/// Detector domain classification for unified vulnerability proof reporting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VulnerabilityDomain {
    #[default]
    CodeSecurity,
    CloudFormal,
    CloudDrift,
    CicdTaint,
    SupplyChainReachability,
    DirectedFuzzing,
    ProvenanceAnomaly,
    UnknownInvariant,
}

impl VulnerabilityDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CodeSecurity => "code_security",
            Self::CloudFormal => "cloud_formal",
            Self::CloudDrift => "cloud_drift",
            Self::CicdTaint => "cicd_taint",
            Self::SupplyChainReachability => "supply_chain_reachability",
            Self::DirectedFuzzing => "directed_fuzzing",
            Self::ProvenanceAnomaly => "provenance_anomaly",
            Self::UnknownInvariant => "unknown_invariant",
        }
    }
}

/// Evidence verification tier enforcing Deterministic-First (T0/T1) over T2 proposals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofEvidenceGrade {
    #[default]
    HypothesisOnly,
    DeterministicStaticProof,
    FormalSmtDatalogProof,
    SanitizerPrePostPatchPoc,
    RuntimeProvenanceAttributed,
}

/// Canonical proof-carrying finding contract bridging all vulnerability detection subsystems.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProofCarryingFindingContract {
    pub schema_version: String,
    pub finding_id: String,
    pub domain: VulnerabilityDomain,
    pub cwe_id: String,
    pub target_resource_id: String,
    pub rule_or_paper_basis: String,
    pub t0_t1_verified: bool,
    pub t0_t1_proof_digest: String,
    pub t2_spec_proposal_id: Option<String>,
    pub evidence_grade: ProofEvidenceGrade,
    pub confidence_score: f64,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
    pub shadow_only: bool,
    pub vidar_effect_verified: Option<bool>,
    pub budget_receipt: TruncatedBudgetReceipt,
}

impl ProofCarryingFindingContract {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new_shadow_verified(
        finding_id: impl Into<String>,
        domain: VulnerabilityDomain,
        cwe_id: impl Into<String>,
        target_resource_id: impl Into<String>,
        rule_or_paper_basis: impl Into<String>,
        proof_summary: &str,
        t2_spec_proposal_id: Option<String>,
        evidence_grade: ProofEvidenceGrade,
        confidence_score: f64,
        budget_receipt: TruncatedBudgetReceipt,
    ) -> Self {
        let finding_id = finding_id.into();
        let cwe_id = cwe_id.into();
        let target_resource_id = target_resource_id.into();
        let rule_or_paper_basis = rule_or_paper_basis.into();
        let digest = compute_proof_digest_hex(
            &finding_id,
            domain.as_str(),
            &cwe_id,
            &target_resource_id,
            proof_summary,
        );
        let bounded_conf = if confidence_score.is_finite() {
            confidence_score.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            schema_version: String::from(VULN_PROOF_CONTRACT_SCHEMA_VERSION),
            finding_id,
            domain,
            cwe_id,
            target_resource_id,
            rule_or_paper_basis,
            t0_t1_verified: !proof_summary.trim().is_empty()
                && evidence_grade != ProofEvidenceGrade::HypothesisOnly,
            t0_t1_proof_digest: digest,
            t2_spec_proposal_id,
            evidence_grade,
            confidence_score: bounded_conf,
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
            shadow_only: true,
            vidar_effect_verified: None,
            budget_receipt,
        }
    }

    /// Constitutional invariant gate: MUST hold for every emitted finding across all phases.
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        if self.execution_authority || self.phenomenal_consciousness_proven || !self.shadow_only {
            return false;
        }
        if !self.self_reward.is_finite() || self.self_reward != 0.0 {
            return false;
        }
        if !self.confidence_score.is_finite()
            || self.confidence_score < 0.0
            || self.confidence_score > 1.0
        {
            return false;
        }
        if self.finding_id.trim().is_empty() || self.target_resource_id.trim().is_empty() {
            return false;
        }
        if self.t0_t1_verified
            && (self.t0_t1_proof_digest.trim().is_empty()
                || self.evidence_grade == ProofEvidenceGrade::HypothesisOnly)
        {
            return false;
        }
        true
    }

    /// Promotion gate: requires all constitutional invariants, deterministic T0/T1 verification,
    /// complete non-truncated traversal, and independent Vidar effect verification (`Some(true)`).
    #[must_use]
    pub fn eligible_for_promotion(&self) -> bool {
        self.invariants_hold()
            && self.t0_t1_verified
            && self.budget_receipt.is_complete()
            && self.vidar_effect_verified == Some(true)
    }
}

/// Computes a deterministic canonical FNV-1a 64-bit hex digest over finding proof fields.
#[must_use]
pub fn compute_proof_digest_hex(
    finding_id: &str,
    domain: &str,
    cwe_id: &str,
    target_resource_id: &str,
    proof_summary: &str,
) -> String {
    let bytes = canonical_kv_jcs_bytes(&[
        ("cwe_id", cwe_id.trim()),
        ("domain", domain.trim()),
        ("finding_id", finding_id.trim()),
        ("proof_summary", proof_summary.trim()),
        ("target_resource_id", target_resource_id.trim()),
    ]);
    format!("{:016x}", canonical_digest_fnv1a64(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_verified_finding() -> ProofCarryingFindingContract {
        let receipt = evaluate_traversal_budget(TraversalBudget::default(), 4, 128, 12, 0);
        ProofCarryingFindingContract::new_shadow_verified(
            "VPF-001",
            VulnerabilityDomain::CodeSecurity,
            "CWE-89",
            "src/api/query.rs",
            "IRIS+LLMDFA",
            "ifds:req.param->sql.exec",
            Some(String::from("t2-spec-42")),
            ProofEvidenceGrade::DeterministicStaticProof,
            0.94,
            receipt,
        )
    }

    #[test]
    fn traversal_budget_fails_closed_on_exceeded_or_invalid_limits() {
        let ok = evaluate_traversal_budget(TraversalBudget::default(), 6, 2048, 128, 0);
        assert!(ok.is_complete());

        let hop_exceeded = evaluate_traversal_budget(TraversalBudget::default(), 7, 100, 10, 2);
        assert!(hop_exceeded.truncated);
        assert_eq!(hop_exceeded.omitted_count, 2);
        assert!(!hop_exceeded.is_complete());

        let omitted_only = evaluate_traversal_budget(TraversalBudget::default(), 2, 10, 3, 1);
        assert!(omitted_only.truncated);

        let zero_budget = evaluate_traversal_budget(TraversalBudget::new(0, 100, 10), 0, 0, 0, 0);
        assert!(zero_budget.truncated);
    }

    #[test]
    fn constitutional_invariants_reject_authority_reward_nan_and_non_shadow() {
        let base = sample_verified_finding();
        assert!(base.invariants_hold());
        assert!(!base.eligible_for_promotion());

        let mut with_exec = base.clone();
        with_exec.execution_authority = true;
        assert!(!with_exec.invariants_hold());

        let mut with_reward = base.clone();
        with_reward.self_reward = 0.01;
        assert!(!with_reward.invariants_hold());

        let mut with_nan_reward = base.clone();
        with_nan_reward.self_reward = f64::NAN;
        assert!(!with_nan_reward.invariants_hold());

        let mut non_shadow = base.clone();
        non_shadow.shadow_only = false;
        assert!(!non_shadow.invariants_hold());

        let mut hypothesis_claimed_verified = base.clone();
        hypothesis_claimed_verified.evidence_grade = ProofEvidenceGrade::HypothesisOnly;
        assert!(!hypothesis_claimed_verified.invariants_hold());
    }

    #[test]
    fn promotion_requires_vidar_verification_and_non_truncated_budget() {
        let mut finding = sample_verified_finding();
        assert!(!finding.eligible_for_promotion());

        finding.vidar_effect_verified = Some(false);
        assert!(!finding.eligible_for_promotion());

        finding.vidar_effect_verified = Some(true);
        assert!(finding.eligible_for_promotion());

        finding.budget_receipt =
            evaluate_traversal_budget(TraversalBudget::default(), 6, 2048, 129, 1);
        assert!(!finding.eligible_for_promotion());
    }

    #[test]
    fn proof_digest_is_deterministic_and_sensitive_to_proof_changes() {
        let d1 = compute_proof_digest_hex("F1", "cloud_formal", "CWE-284", "kv-prod", "smt:allow");
        let d2 = compute_proof_digest_hex("F1", "cloud_formal", "CWE-284", "kv-prod", "smt:allow");
        let d3 = compute_proof_digest_hex("F1", "cloud_formal", "CWE-284", "kv-prod", "smt:deny");
        assert_eq!(d1.len(), 16);
        assert_eq!(d1, d2);
        assert_ne!(d1, d3);
    }
}
