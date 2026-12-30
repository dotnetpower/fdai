// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

/// Entrypoint input contract extracted from Tree-sitter AST for both general product
/// entrypoints (HTTP/gRPC/CLI/main) and fuzz harnesses (`LLVMFuzzerTestOneInput`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AstEntrypointInputProfile {
    pub entrypoint_name: String,
    pub input_kind: String,
    #[serde(default)]
    pub script_language_hint: Option<String>,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub magic_literals: Vec<String>,
    #[serde(default)]
    pub switch_constants: Vec<String>,
    #[serde(default)]
    pub struct_field_hints: Vec<String>,
}

/// AST reachability, blocking guard, abstract-interpretation boundary predicate, IFDS flow,
/// typestate alert, and causal chokepoint evidence emitted by `fdai-code-analyzer path-slice` v2.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AstPathConstraintEvidence {
    #[serde(default)]
    pub schema_version: String,
    #[serde(default)]
    pub frontier_guards: Vec<String>,
    #[serde(default)]
    pub boundary_predicates: Vec<String>,
    #[serde(default)]
    pub ifds_flow_paths: Vec<String>,
    #[serde(default)]
    pub typestate_alerts: Vec<String>,
    #[serde(default)]
    pub causal_chokepoints: Vec<String>,
    #[serde(default)]
    pub entrypoint_profile: Option<AstEntrypointInputProfile>,
    #[serde(default)]
    pub coverage_incomplete: bool,
    #[serde(default)]
    pub truncated_receipt: Option<TruncatedBudgetReceipt>,
}

impl AstPathConstraintEvidence {
    /// Parses `fdai-code-analyzer path-slice` v2 JSON into a canonical `AstPathConstraintEvidence`.
    /// Fail-Closed: malformed JSON or missing/incomplete coverage flags set `coverage_incomplete = true`
    /// so promotion gates never promote findings backed by degraded AST slices.
    #[must_use]
    pub fn from_path_slice_v2_json(raw_json: &str) -> Self {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(raw_json) else {
            return Self {
                schema_version: String::from("fdai.code_analyzer.path_slice.degraded"),
                coverage_incomplete: true,
                truncated_receipt: Some(evaluate_traversal_budget(
                    TraversalBudget::default(),
                    0,
                    0,
                    0,
                    1,
                )),
                ..Default::default()
            };
        };

        let str_list = |key: &str| -> Vec<String> {
            v.get(key)
                .and_then(serde_json::Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default()
        };

        let entrypoint_profile = v
            .get("entrypoint_profile")
            .and_then(|ep| serde_json::from_value::<AstEntrypointInputProfile>(ep.clone()).ok());
        let coverage_incomplete = v
            .get("coverage_incomplete")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let omitted = v
            .get("truncated_receipt")
            .and_then(|tr| tr.get("omitted_count"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(u64::from(coverage_incomplete)) as usize;
        let units_parsed = v
            .get("units_parsed")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize;
        let truncated_receipt = Some(evaluate_traversal_budget(
            TraversalBudget::default(),
            1,
            units_parsed,
            units_parsed,
            if coverage_incomplete || omitted > 0 {
                omitted.max(1)
            } else {
                0
            },
        ));

        Self {
            schema_version: v
                .get("schema")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("fdai.code_analyzer.path_slice.v2")
                .to_string(),
            frontier_guards: str_list("frontier_guards"),
            boundary_predicates: str_list("boundary_predicates"),
            ifds_flow_paths: str_list("ifds_flow_paths"),
            typestate_alerts: str_list("typestate_alerts"),
            causal_chokepoints: str_list("causal_chokepoints"),
            entrypoint_profile,
            coverage_incomplete,
            truncated_receipt,
        }
    }

    /// Fail-Closed completeness check: any incomplete coverage flag or truncated budget receipt
    /// prevents promotion claims.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        if self.coverage_incomplete {
            return false;
        }
        if let Some(receipt) = &self.truncated_receipt {
            if !receipt.is_complete() {
                return false;
            }
        }
        if let Some(profile) = &self.entrypoint_profile {
            if !profile.confidence.is_finite()
                || profile.confidence < 0.0
                || profile.confidence > 1.0
            {
                return false;
            }
        }
        true
    }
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
    #[serde(default)]
    pub ast_path_evidence: Option<AstPathConstraintEvidence>,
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
            ast_path_evidence: None,
        }
    }

    /// Attaches AST path/constraint evidence from `fdai-code-analyzer path-slice` v2 while
    /// preserving all constitutional shadow-only invariants.
    #[must_use]
    pub fn with_ast_path_evidence(mut self, evidence: AstPathConstraintEvidence) -> Self {
        self.ast_path_evidence = Some(evidence);
        self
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
        if let Some(ev) = &self.ast_path_evidence {
            if let Some(profile) = &ev.entrypoint_profile {
                if !profile.confidence.is_finite()
                    || profile.confidence < 0.0
                    || profile.confidence > 1.0
                {
                    return false;
                }
            }
        }
        true
    }

    /// Promotion gate: requires all constitutional invariants, deterministic T0/T1 verification,
    /// complete non-truncated traversal (including any attached AST path evidence), and
    /// independent Vidar effect verification (`Some(true)`).
    #[must_use]
    pub fn eligible_for_promotion(&self) -> bool {
        let ast_complete = self
            .ast_path_evidence
            .as_ref()
            .is_none_or(AstPathConstraintEvidence::is_complete);
        self.invariants_hold()
            && self.t0_t1_verified
            && self.budget_receipt.is_complete()
            && ast_complete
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


