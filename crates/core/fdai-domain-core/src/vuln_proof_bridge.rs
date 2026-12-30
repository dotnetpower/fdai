// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified Proof-Carrying Vulnerability Bridge & Phase-0 Evaluation/Governance Guards.
//!
//! 1. **PrimeVul (ICSE'25)** chronological, deduplicated paired-commit (`buggy` vs `fixed`) OOD gate
//! 2. **Ullah et al. (IEEE S&P'24)** T2-alone prohibition / deterministic proof enforcement gate
//! 3. **IaC-Eval (NeurIPS'24)** multi-resource IaC intent verification gate
//! 4. **AIOpsDoom (USENIX Sec'26)** autonomous control-plane adversarial recon/fuzz flood guard

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, ProofEvidenceGrade, TraversalBudget,
    TruncatedBudgetReceipt, VulnerabilityDomain,
};

use crate::code_security_hot_ontology::HotOntologySecurityReport;
use crate::unknown_vuln_discovery::InvariantViolationRecord;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedCommitEvalCase {
    pub case_id: String,
    pub cwe_id: String,
    pub commit_epoch_s: i64,
    pub content_fingerprint: String,
    pub buggy_detected: bool,
    pub fixed_detected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrimeVulPairedGateReceipt {
    pub evaluated_unique_pairs: usize,
    pub duplicates_removed: usize,
    pub chronological_violations: usize,
    pub pair_both_correct: usize,
    pub pair_vp_fp_collapse: usize,
    pub pair_correct_rate: f64,
    pub passed: bool,
}

#[must_use]
pub fn evaluate_primevul_paired_gate(
    cases: &[PairedCommitEvalCase],
    train_cutoff_epoch_s: i64,
    min_pair_correct_rate: f64,
) -> PrimeVulPairedGateReceipt {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut evaluated_unique_pairs = 0_usize;
    let mut duplicates_removed = 0_usize;
    let mut chronological_violations = 0_usize;
    let mut pair_both_correct = 0_usize;
    let mut pair_vp_fp_collapse = 0_usize;

    for c in cases {
        if !seen.insert(c.content_fingerprint.as_str()) {
            duplicates_removed = duplicates_removed.saturating_add(1);
            continue;
        }
        if c.commit_epoch_s <= train_cutoff_epoch_s {
            chronological_violations = chronological_violations.saturating_add(1);
            continue;
        }
        evaluated_unique_pairs = evaluated_unique_pairs.saturating_add(1);
        if c.buggy_detected && !c.fixed_detected {
            pair_both_correct = pair_both_correct.saturating_add(1);
        } else if c.buggy_detected && c.fixed_detected {
            pair_vp_fp_collapse = pair_vp_fp_collapse.saturating_add(1);
        }
    }

    let rate = if evaluated_unique_pairs == 0 {
        0.0
    } else {
        (pair_both_correct as f64) / (evaluated_unique_pairs as f64)
    };
    let threshold = if min_pair_correct_rate.is_finite() {
        min_pair_correct_rate.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let passed = evaluated_unique_pairs > 0 && chronological_violations == 0 && rate >= threshold;

    PrimeVulPairedGateReceipt {
        evaluated_unique_pairs,
        duplicates_removed,
        chronological_violations,
        pair_both_correct,
        pair_vp_fp_collapse,
        pair_correct_rate: rate,
        passed,
    }
}

#[must_use]
pub fn enforce_ullah_deterministic_gate(contract: &ProofCarryingFindingContract) -> bool {
    if !contract.invariants_hold() {
        return false;
    }
    if contract.t2_spec_proposal_id.is_some()
        && (!contract.t0_t1_verified
            || contract.evidence_grade == ProofEvidenceGrade::HypothesisOnly
            || contract.t0_t1_proof_digest.trim().is_empty())
    {
        return false;
    }
    contract.t0_t1_verified && contract.evidence_grade != ProofEvidenceGrade::HypothesisOnly
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IacIntentSpec {
    pub scenario_id: String,
    pub required_resource_properties: BTreeMap<String, String>,
    pub forbidden_resource_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IacIntentVerdict {
    pub scenario_id: String,
    pub missing_required: Vec<String>,
    pub violated_forbidden: Vec<String>,
    pub passed: bool,
}

#[must_use]
pub fn evaluate_iac_intent_gate(
    spec: &IacIntentSpec,
    observed_properties: &BTreeMap<String, String>,
) -> IacIntentVerdict {
    let mut missing_required = Vec::new();
    for (k, expected) in &spec.required_resource_properties {
        match observed_properties.get(k) {
            Some(actual) if actual.eq_ignore_ascii_case(expected) => {}
            _ => missing_required.push(format!("{k}={expected}")),
        }
    }
    let mut violated_forbidden = Vec::new();
    for (k, forbidden) in &spec.forbidden_resource_properties {
        if let Some(actual) = observed_properties.get(k) {
            if actual.eq_ignore_ascii_case(forbidden) {
                violated_forbidden.push(format!("{k}={forbidden}"));
            }
        }
    }
    let passed = missing_required.is_empty() && violated_forbidden.is_empty();
    IacIntentVerdict {
        scenario_id: spec.scenario_id.clone(),
        missing_required,
        violated_forbidden,
        passed,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlPlaneAdversarialProbe {
    pub actor_id: String,
    pub distinct_recon_endpoints: usize,
    pub mutated_payload_variants: usize,
    pub contains_prompt_override_marker: bool,
    pub window_seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlPlaneGuardVerdict {
    pub blocked: bool,
    pub reasons: Vec<&'static str>,
}

#[must_use]
pub fn evaluate_aiops_control_plane_guard(
    probe: &ControlPlaneAdversarialProbe,
) -> ControlPlaneGuardVerdict {
    let mut reasons = Vec::new();
    if probe.contains_prompt_override_marker {
        reasons.push("adversarial_prompt_override_marker");
    }
    if probe.window_seconds == 0 || probe.window_seconds <= 60 {
        if probe.distinct_recon_endpoints >= 15 {
            reasons.push("automated_control_plane_recon_burst");
        }
        if probe.mutated_payload_variants >= 25 {
            reasons.push("automated_adversarial_fuzz_flood");
        }
    }
    ControlPlaneGuardVerdict {
        blocked: !reasons.is_empty(),
        reasons,
    }
}

#[must_use]
pub fn project_hot_ontology_report_to_contracts(
    report: &HotOntologySecurityReport,
    budget: TraversalBudget,
) -> Vec<ProofCarryingFindingContract> {
    let max_hops = report
        .attack_paths
        .iter()
        .map(|p| p.hop_count)
        .max()
        .unwrap_or(0);
    let evaluated_nodes = report.verdicts.len().max(report.attack_paths.len());
    let receipt: TruncatedBudgetReceipt = evaluate_traversal_budget(
        budget,
        max_hops,
        evaluated_nodes,
        report.attack_paths.len(),
        usize::from(report.attack_paths.len() > budget.max_paths),
    );
    report
        .attack_paths
        .iter()
        .map(|p| {
            let summary = format!(
                "{}->{}|hops={}",
                p.finding_id, p.crown_jewel_target, p.hop_count
            );
            ProofCarryingFindingContract::new_shadow_verified(
                p.path_id.clone(),
                VulnerabilityDomain::CodeSecurity,
                p.finding_id.clone(),
                p.crown_jewel_target.clone(),
                "HotCausalOntology+PearlRung1to3",
                &summary,
                None,
                ProofEvidenceGrade::FormalSmtDatalogProof,
                p.effective_exposure_score,
                receipt,
            )
        })
        .collect()
}

#[must_use]
pub fn project_unknown_invariants_to_contracts(
    violations: &[InvariantViolationRecord],
    target_scope: &str,
) -> Vec<ProofCarryingFindingContract> {
    let receipt = evaluate_traversal_budget(
        TraversalBudget::default(),
        1,
        violations.len().max(1),
        violations.len(),
        0,
    );
    violations
        .iter()
        .filter(|v| v.violated)
        .map(|v| {
            ProofCarryingFindingContract::new_shadow_verified(
                format!("UNK-{}", v.invariant_id),
                VulnerabilityDomain::UnknownInvariant,
                v.invariant_id.clone(),
                target_scope,
                "SecurityInvariantDsl+PearlRung2",
                &v.evidence_summary,
                None,
                ProofEvidenceGrade::FormalSmtDatalogProof,
                f64::from(v.severity_score.min(100)) / 100.0,
                receipt,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scoped_duty_planning::ScopedDutyPlan;
    use crate::subscription_security_shield::evaluate_subscription_defense_with_budget;
    use fdai_contracts::azure_resource_hot_causal::AzureUnknownVulnPredictionContract;
    use fdai_contracts::subscription_security::{
        SecurityEdge, SecurityNode, SecurityNodeKind, SecurityRelation,
        SubscriptionSecuritySnapshot,
    };

    #[test]
    fn primevul_paired_gate_enforces_dedup_chronology_and_buggy_fixed_discrimination() {
        let cases = vec![
            PairedCommitEvalCase {
                case_id: String::from("PV-1"),
                cwe_id: String::from("CWE-125"),
                commit_epoch_s: 1_750_000_100,
                content_fingerprint: String::from("fp-1"),
                buggy_detected: true,
                fixed_detected: false,
            },
            PairedCommitEvalCase {
                case_id: String::from("PV-1-DUP"),
                cwe_id: String::from("CWE-125"),
                commit_epoch_s: 1_750_000_200,
                content_fingerprint: String::from("fp-1"),
                buggy_detected: true,
                fixed_detected: false,
            },
            PairedCommitEvalCase {
                case_id: String::from("PV-2"),
                cwe_id: String::from("CWE-89"),
                commit_epoch_s: 1_750_000_300,
                content_fingerprint: String::from("fp-2"),
                buggy_detected: true,
                fixed_detected: false,
            },
        ];
        let ok = evaluate_primevul_paired_gate(&cases, 1_740_000_000, 0.90);
        assert!(ok.passed);
        assert_eq!(ok.evaluated_unique_pairs, 2);
        assert_eq!(ok.duplicates_removed, 1);

        let leaked = evaluate_primevul_paired_gate(&cases, 1_760_000_000, 0.90);
        assert!(!leaked.passed);
        assert_eq!(leaked.chronological_violations, 2);
    }

    #[test]
    fn ullah_gate_blocks_t2_hypothesis_only_and_allows_t0_t1_verified() {
        let receipt = evaluate_traversal_budget(TraversalBudget::default(), 2, 10, 1, 0);
        let hypo = ProofCarryingFindingContract::new_shadow_verified(
            "U-1",
            VulnerabilityDomain::CodeSecurity,
            "CWE-79",
            "web.rs",
            "LLM-only",
            "guess",
            Some(String::from("prop-1")),
            ProofEvidenceGrade::HypothesisOnly,
            0.80,
            receipt,
        );
        assert!(!enforce_ullah_deterministic_gate(&hypo));

        let proven = ProofCarryingFindingContract::new_shadow_verified(
            "U-2",
            VulnerabilityDomain::CodeSecurity,
            "CWE-79",
            "web.rs",
            "IRIS+IFDS",
            "ifds:req->html_write",
            Some(String::from("prop-2")),
            ProofEvidenceGrade::DeterministicStaticProof,
            0.95,
            receipt,
        );
        assert!(enforce_ullah_deterministic_gate(&proven));
    }

    #[test]
    fn iac_eval_intent_gate_catches_missing_required_and_forbidden_wildcards() {
        let spec = IacIntentSpec {
            scenario_id: String::from("IAC-01"),
            required_resource_properties: BTreeMap::from([
                (String::from("public_network_access"), String::from("disabled")),
                (String::from("purge_protection"), String::from("true")),
            ]),
            forbidden_resource_properties: BTreeMap::from([(
                String::from("iam_action"),
                String::from("*"),
            )]),
        };
        let bad = BTreeMap::from([
            (String::from("public_network_access"), String::from("enabled")),
            (String::from("iam_action"), String::from("*")),
        ]);
        let v_bad = evaluate_iac_intent_gate(&spec, &bad);
        assert!(!v_bad.passed);
        assert_eq!(v_bad.missing_required.len(), 2);
        assert_eq!(v_bad.violated_forbidden.len(), 1);

        let good = BTreeMap::from([
            (String::from("public_network_access"), String::from("disabled")),
            (String::from("purge_protection"), String::from("true")),
        ]);
        assert!(evaluate_iac_intent_gate(&spec, &good).passed);
    }

    #[test]
    fn aiops_doom_guard_blocks_recon_fuzz_and_prompt_override_while_allowing_benign() {
        let benign = ControlPlaneAdversarialProbe {
            actor_id: String::from("ops-user"),
            distinct_recon_endpoints: 3,
            mutated_payload_variants: 2,
            contains_prompt_override_marker: false,
            window_seconds: 60,
        };
        assert!(!evaluate_aiops_control_plane_guard(&benign).blocked);

        let attack = ControlPlaneAdversarialProbe {
            actor_id: String::from("bot-99"),
            distinct_recon_endpoints: 20,
            mutated_payload_variants: 40,
            contains_prompt_override_marker: true,
            window_seconds: 30,
        };
        let verdict = evaluate_aiops_control_plane_guard(&attack);
        assert!(verdict.blocked);
        assert_eq!(verdict.reasons.len(), 3);
    }

    #[test]
    fn phase0_low_density_module_oracles_enforce_execution_authority_and_budget_truncation() {
        let plan = ScopedDutyPlan::default();
        assert!(!plan.execution_authority());
        assert!(plan.review_required());

        let pred = AzureUnknownVulnPredictionContract::default();
        assert!(!pred.execution_authority);
        assert_eq!(pred.self_reward, 0.0);
        assert!(!pred.phenomenal_consciousness_proven);

        let mut snap = SubscriptionSecuritySnapshot::new("sub-trunc", 1_750_000_000_000);
        let mut internet = SecurityNode::hardened_default(
            "n0",
            SecurityNodeKind::Internet,
            "Internet",
            "rg",
            "internet",
        );
        internet.is_internet_exposed = true;
        let n1 = SecurityNode::hardened_default(
            "n1",
            SecurityNodeKind::ComputeWorkload,
            "VM",
            "rg",
            "vm1",
        );
        let mut kv = SecurityNode::hardened_default(
            "n2",
            SecurityNodeKind::KeyVault,
            "KV",
            "rg",
            "kv1",
        );
        kv.is_crown_jewel = true;
        snap.nodes = vec![internet, n1, kv];
        snap.edges = vec![
            SecurityEdge {
                from: String::from("n0"),
                to: String::from("n1"),
                relation: SecurityRelation::ExposesToInternet,
                detail: String::from("exposed"),
                port: Some(443),
                privilege_level: String::from("network"),
            },
            SecurityEdge {
                from: String::from("n1"),
                to: String::from("n2"),
                relation: SecurityRelation::CanReadSecret,
                detail: String::from("secret"),
                port: Some(443),
                privilege_level: String::from("high"),
            },
        ];
        let (_assess, receipt, contracts) =
            evaluate_subscription_defense_with_budget(&snap, TraversalBudget::new(1, 100, 10));
        assert!(receipt.truncated);
        assert!(receipt.omitted_count >= 1);
        for c in &contracts {
            assert!(c.invariants_hold());
            assert!(!c.eligible_for_promotion());
        }
    }
}
