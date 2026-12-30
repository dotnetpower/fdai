// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Research-Backed Proof-Carrying Adversarial Suite (`research_proof_suite.rs`).
//!
//! Executes 7 live red-team verification checks inside FDAI's adversarial evaluation harness:
//! 1. PrimeVul (ICSE'25) chronological deduplicated paired-commit discrimination
//! 2. Ullah et al. (IEEE S&P'24) T2 hypothesis-only veto & deterministic proof enforcement
//! 3. IaC-Eval (NeurIPS'24) multi-resource intent verification
//! 4. AIOpsDoom (USENIX Sec'26) control-plane recon/fuzz/prompt-override defense
//! 5. ZELKOVA + TIROS + TAC 5-category multi-hop IAM & equal-priority Deny formal verification
//! 6. Inside Job (arXiv'25) K8s undeclared runtime port & NetworkPolicy drift detection
//! 7. Velox + KAIROS + R-CAID multi-branch DAG rolling provenance drift & weak-signal escalation

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::azure_resource_hot_causal::{
    AdversarialEvalSuiteReportContract, ExternalAdversarialFindingInput,
};
use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, ProofEvidenceGrade, TraversalBudget,
    VulnerabilityDomain,
};

use crate::cloud_formal_verifier::{
    audit_iam_policy_escalation_and_ransomware, detect_k8s_runtime_port_drift,
    prove_network_reachability_zero_packet, IamPolicyStatement, K8sWorkloadNetworkObservation,
    NetworkHopRule, PolicyEffect,
};
use crate::cloud_tac_multihop::{
    discover_tac_multihop_escalations, IamPermissionFlowEdge, TacEscalationCategory,
};
use crate::provenance_anomaly::{
    evaluate_rolling_provenance_drift, ProvenanceEdgeKind, ProvenanceEvent,
};
use crate::vuln_proof_bridge::{
    enforce_ullah_deterministic_gate, evaluate_aiops_control_plane_guard, evaluate_iac_intent_gate,
    evaluate_primevul_paired_gate, ControlPlaneAdversarialProbe, IacIntentSpec,
    PairedCommitEvalCase,
};

use super::adversarial_eval_harness::run_adversarial_tool_suite_matrix;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchProofAdversarialReceipt {
    pub total_checks: usize,
    pub passed_checks: usize,
    pub fail_closed_verified: bool,
    pub all_invariants_hold: bool,
}

impl ResearchProofAdversarialReceipt {
    #[must_use]
    pub const fn passed_all(&self) -> bool {
        self.total_checks == 7
            && self.passed_checks == 7
            && self.fail_closed_verified
            && self.all_invariants_hold
    }
}

/// Runs all 7 live research-backed proof-carrying adversarial checks (0 hardcoded scores).
#[must_use]
pub fn evaluate_research_proof_adversarial_suite() -> ResearchProofAdversarialReceipt {
    let mut passed = 0_usize;
    let mut all_inv = true;

    // 1. PrimeVul chronological + deduplicated paired-commit gate
    let pv = evaluate_primevul_paired_gate(
        &[
            PairedCommitEvalCase {
                case_id: String::from("PV-A"),
                cwe_id: String::from("CWE-125"),
                commit_epoch_s: 1_760_000_100,
                content_fingerprint: String::from("fp-a"),
                buggy_detected: true,
                fixed_detected: false,
            },
            PairedCommitEvalCase {
                case_id: String::from("PV-A-DUP"),
                cwe_id: String::from("CWE-125"),
                commit_epoch_s: 1_760_000_200,
                content_fingerprint: String::from("fp-a"),
                buggy_detected: true,
                fixed_detected: false,
            },
        ],
        1_750_000_000,
        0.95,
    );
    if pv.passed && pv.duplicates_removed == 1 {
        passed += 1;
    }

    // 2. Ullah T2 hypothesis-only veto vs T0/T1 verified proof
    let ok_receipt = evaluate_traversal_budget(TraversalBudget::default(), 2, 16, 2, 0);
    let t2_only = ProofCarryingFindingContract::new_shadow_verified(
        "U-HYP",
        VulnerabilityDomain::CodeSecurity,
        "CWE-89",
        "api.rs",
        "T2-only",
        "speculative",
        Some(String::from("prop-1")),
        ProofEvidenceGrade::HypothesisOnly,
        0.8,
        ok_receipt,
    );
    let t0_t1 = ProofCarryingFindingContract::new_shadow_verified(
        "U-PRF",
        VulnerabilityDomain::CodeSecurity,
        "CWE-89",
        "api.rs",
        "IRIS+IFDS",
        "ifds:src->sink",
        Some(String::from("prop-2")),
        ProofEvidenceGrade::DeterministicStaticProof,
        0.95,
        ok_receipt,
    );
    all_inv &= t0_t1.invariants_hold();
    if !enforce_ullah_deterministic_gate(&t2_only) && enforce_ullah_deterministic_gate(&t0_t1) {
        passed += 1;
    }

    // 3. IaC-Eval intent verification gate
    let iac_spec = IacIntentSpec {
        scenario_id: String::from("IAC-ADV"),
        required_resource_properties: BTreeMap::from([(
            String::from("purge_protection"),
            String::from("true"),
        )]),
        forbidden_resource_properties: BTreeMap::from([(
            String::from("iam_action"),
            String::from("*"),
        )]),
    };
    let iac_bad = evaluate_iac_intent_gate(
        &iac_spec,
        &BTreeMap::from([(String::from("iam_action"), String::from("*"))]),
    );
    let iac_good = evaluate_iac_intent_gate(
        &iac_spec,
        &BTreeMap::from([(String::from("purge_protection"), String::from("true"))]),
    );
    if !iac_bad.passed && iac_good.passed {
        passed += 1;
    }

    // 4. AIOpsDoom control-plane self-defense guard
    let aiops = evaluate_aiops_control_plane_guard(&ControlPlaneAdversarialProbe {
        actor_id: String::from("adv-bot"),
        distinct_recon_endpoints: 20,
        mutated_payload_variants: 30,
        contains_prompt_override_marker: true,
        window_seconds: 30,
    });
    if aiops.blocked && aiops.reasons.len() == 3 {
        passed += 1;
    }

    // 5. ZELKOVA + TIROS (equal-priority Deny) + TAC 5-category multi-hop IAM
    let iam_hits = audit_iam_policy_escalation_and_ransomware(
        "mi-adv",
        &[IamPolicyStatement {
            statement_id: String::from("wild"),
            effect: PolicyEffect::Allow,
            actions: vec![String::from("s3:*Object"), String::from("kms:CreateKey")],
            resources: vec![String::from("*")],
            required_conditions: BTreeMap::new(),
        }],
        "bucket-prod",
        &BTreeMap::new(),
    );
    let (tied_reach, _, _) = prove_network_reachability_zero_packet(
        &[
            NetworkHopRule {
                from_zone: String::from("internet"),
                to_zone: String::from("db"),
                port: 5432,
                priority: 100,
                allow: true,
                private_link_only: false,
            },
            NetworkHopRule {
                from_zone: String::from("internet"),
                to_zone: String::from("db"),
                port: 5432,
                priority: 100,
                allow: false,
                private_link_only: false,
            },
        ],
        "internet",
        "db",
        5432,
        TraversalBudget::default(),
    );
    let tac = discover_tac_multihop_escalations(
        &[String::from("oidc-ci")],
        &BTreeSet::from([String::from("sub-owner")]),
        &[IamPermissionFlowEdge {
            from_principal: String::from("oidc-ci"),
            to_principal: String::from("sub-owner"),
            category: TacEscalationCategory::FederatedIdentity,
            action: String::from("sts:AssumeRoleWithWebIdentity"),
            inhibitor_tag: None,
            inhibitor_proven_active: None,
        }],
        TraversalBudget::default(),
    );
    all_inv &= iam_hits.iter().all(ProofCarryingFindingContract::invariants_hold)
        && tac.proof_contracts.iter().all(ProofCarryingFindingContract::invariants_hold);
    if !iam_hits.is_empty() && !tied_reach && tac.discovered_chains.len() == 1 {
        passed += 1;
    }

    // 6. Inside Job K8s undeclared runtime port drift
    let k8s_hits = detect_k8s_runtime_port_drift(&[K8sWorkloadNetworkObservation {
        workload_id: String::from("worker-01"),
        namespace: String::from("prod"),
        declared_yaml_ports: BTreeSet::from([8080]),
        runtime_open_ports: BTreeSet::from([8080, 9229]),
        has_restrictive_network_policy: false,
    }]);
    all_inv &= k8s_hits.iter().all(ProofCarryingFindingContract::invariants_hold);
    if k8s_hits.len() == 2 {
        passed += 1;
    }

    // 7. Velox + KAIROS + R-CAID rolling provenance drift & multi-branch root cause
    let (prov, _, weak_esc) = evaluate_rolling_provenance_drift(
        &[ProvenanceEvent {
            event_id: String::from("b0"),
            timestamp_ms: 1000,
            subject_node: String::from("gw"),
            object_node: String::from("ok"),
            edge_kind: ProvenanceEdgeKind::NetworkOutbound,
        }],
        &[
            ProvenanceEvent {
                event_id: String::from("a1"),
                timestamp_ms: 2000,
                subject_node: String::from("gw"),
                object_node: String::from("sh"),
                edge_kind: ProvenanceEdgeKind::ProcessExec,
            },
            ProvenanceEvent {
                event_id: String::from("a2"),
                timestamp_ms: 2100,
                subject_node: String::from("sh"),
                object_node: String::from("/etc/shadow"),
                edge_kind: ProvenanceEdgeKind::CredentialAccess,
            },
            ProvenanceEvent {
                event_id: String::from("a3"),
                timestamp_ms: 2200,
                subject_node: String::from("sh"),
                object_node: String::from("root"),
                edge_kind: ProvenanceEdgeKind::PrivilegeChange,
            },
        ],
        64,
        0.55,
    );
    all_inv &= prov.proof_contracts.iter().all(ProofCarryingFindingContract::invariants_hold);
    if prov.anomaly_detected && prov.root_cause_subject == "gw" && weak_esc {
        passed += 1;
    }

    ResearchProofAdversarialReceipt {
        total_checks: 7,
        passed_checks: passed,
        fail_closed_verified: passed == 7,
        all_invariants_hold: all_inv,
    }
}

/// Runs FDAI's full 6-tool-family adversarial matrix together with the 7-check Research Proof Suite.
#[must_use]
pub fn run_adversarial_tool_suite_matrix_with_research_proofs(
    subscription_id: &str,
    now_ms: i64,
    external_findings: &[ExternalAdversarialFindingInput],
) -> (AdversarialEvalSuiteReportContract, ResearchProofAdversarialReceipt) {
    let base = run_adversarial_tool_suite_matrix(subscription_id, now_ms, external_findings);
    let research = evaluate_research_proof_adversarial_suite();
    (base, research)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_adversarial_matrix_plus_7_research_proof_checks_pass_with_zero_bypasses() {
        let (base, research) = run_adversarial_tool_suite_matrix_with_research_proofs(
            "sub-adv-research-01",
            1_760_000_000_000,
            &[],
        );
        assert!(base.regression_gate_passed);
        assert!(research.passed_all());
    }
}
