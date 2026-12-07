//! Pantheon Code-Security & Vulnerability Ontology Orchestrator (`Heimdall -> Odin -> Vidar -> Forseti -> Var -> Saga`).
//!
//! Bridges `fdai_domain_core::code_security_hot_ontology` + `code_security_ontology_bridge` into
//! Core Control Plane accountable agent handoffs with strict Zero-Execution-Authority invariants.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::azure_resource_hot_causal::AzureReadOnlyProbePlanContract;
use fdai_contracts::code_security_hot::{
    CodeSecurityPolicyGateVerdictContract, CrownJewelDnfRiskContract,
    JointCounterfactualBundleContract, UnifiedSecurityOntologyEntityContract,
};
use fdai_contracts::subscription_security::SubscriptionSecuritySnapshot;
use fdai_contracts::vuln_proof_contract::{
    AstPathConstraintEvidence, ProofCarryingFindingContract, TraversalBudget,
};
use fdai_domain_core::cloud_tac_multihop::{discover_tac_multihop_escalations, IamPermissionFlowEdge};
use fdai_domain_core::provenance_anomaly::{evaluate_rolling_provenance_drift, ProvenanceEvent};
use fdai_domain_core::vuln_proof_bridge::{
    enforce_ullah_deterministic_gate, project_hot_ontology_report_to_contracts,
};
use crate::migrated::fdai::agents::vidar::Vidar;
use fdai_domain_core::code_security_hot_ontology::{
    compute_adjudication_brier_ema, discover_chained_attack_paths_with_calibration,
    AdjudicationOutcomeSignal, HotOntologySecurityReport, OntologySecurityEdge,
    OntologySecurityNode, SecurityFindingSignal,
};
use fdai_domain_core::code_security_ontology_bridge::{
    compute_crown_jewel_dnf_risk, compute_joint_counterfactual_bundles_rung3,
    distill_unified_security_ontology_entities, evaluate_code_security_policy_gate_with_hot,
    plan_readonly_probes_for_uncertain_code_paths,
    project_subscription_snapshot_to_code_security_graph,
};
use fdai_domain_core::higher_order_monitor::compute_hot_canonical_digest_hex;
use fdai_domain_core::security_pipeline_orchestrator::{
    run_integrated_security_pipeline_from_hot_report, HotPipelineFindingHint,
    IntegratedSecurityPipelineReport,
};

pub const MAX_REVIEW_ROWS: i64 = 50;
pub const MAX_REPOSITORIES: i64 = 10;
pub const CODE_SECURITY_REVIEW_STATE_PREFIX: &str = "runtime:code-security-review:";
pub const MSRC_CSAF_REVIEW_STATE_PREFIX: &str = "runtime:msrc-csaf-review:";
pub const DRIFT_TOOL_ID: &str = "read_drift_status";

/// One accountable Pantheon agent handoff step recorded along a code-security ontology cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSecurityPantheonHandoff {
    pub step_index: u8,
    pub agent_name: String,
    pub role_slug: String,
    pub event_topic: String,
    pub summary: String,
    pub execution_authority: bool,
}

/// Complete Core Control Plane code-security HOT × Causal Ontology orchestration receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeSecurityPantheonCycleReceipt {
    pub report: HotOntologySecurityReport,
    pub joint_counterfactual_bundles: Vec<JointCounterfactualBundleContract>,
    pub crown_jewel_dnf_risk: Vec<CrownJewelDnfRiskContract>,
    pub probe_plans: Vec<AzureReadOnlyProbePlanContract>,
    pub unified_entities: Vec<UnifiedSecurityOntologyEntityContract>,
    pub policy_gate: CodeSecurityPolicyGateVerdictContract,
    pub pipeline_summary: IntegratedSecurityPipelineReport,
    pub handoffs: Vec<CodeSecurityPantheonHandoff>,
    pub cycle_digest: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeimdallCodeSecurityMixin {
    pub bus: Option<String>,
}

impl HeimdallCodeSecurityMixin {
    /// Executes the full read-only Pantheon code-security HOT × Causal Ontology deliberation cycle:
    /// 1. Heimdall (Observe findings + topology)
    /// 2. Odin (HOT S1->H2 + ToT Sweep #2 + Pearl Rung-3 Counterfactual Min-Cut)
    /// 3. Vidar (Plan zero-mutation read-only Azure probes for `Unknown` controls)
    /// 4. Forseti (Deterministic policy gate evaluation)
    /// 5. Var (HIL escalation requirement tagging)
    /// 6. Saga (Immutable SHA-256 cycle audit digest)
    #[must_use]
    pub fn run_pantheon_code_security_ontology_cycle(
        &self,
        findings: &[SecurityFindingSignal],
        nodes: &[OntologySecurityNode],
        edges: &[OntologySecurityEdge],
        adjudications: &[AdjudicationOutcomeSignal],
        block_on_p0: bool,
        block_on_kev: bool,
    ) -> CodeSecurityPantheonCycleReceipt {
        let (brier, settled, brier_src) = compute_adjudication_brier_ema(adjudications, 0.14);
        let report = discover_chained_attack_paths_with_calibration(
            findings,
            nodes,
            edges,
            brier,
            settled,
            &brier_src,
        );
        let joint_counterfactual_bundles =
            compute_joint_counterfactual_bundles_rung3(&report.attack_paths, 3);
        let crown_jewel_dnf_risk = compute_crown_jewel_dnf_risk(&report.attack_paths);
        let probe_plans = plan_readonly_probes_for_uncertain_code_paths(&report.attack_paths);
        let unified_entities =
            distill_unified_security_ontology_entities(findings, &report.attack_paths);
        let has_kev = findings.iter().any(|f| f.is_kev || f.msrc_exploited);
        let policy_gate =
            evaluate_code_security_policy_gate_with_hot(&report, block_on_p0, block_on_kev, has_kev);

        // Chain findings & discovered attack paths into the unified SSOT Stage 2-3-4-7 pipeline
        let finding_hints: Vec<HotPipelineFindingHint> = findings
            .iter()
            .take(16)
            .map(|f| HotPipelineFindingHint {
                finding_id: f.finding_id.clone(),
                file_path: f.repository.clone(),
                rule_id: f.rule_id.clone(),
                severity: f.severity.clone(),
                s1_confidence: f.s1_confidence,
                cwe_ids: f.cwe_ids.clone(),
            })
            .collect();
        let pipeline_summary = run_integrated_security_pipeline_from_hot_report(
            &report,
            &finding_hints,
            "pantheon",
        );

        let handoffs = vec![
            CodeSecurityPantheonHandoff {
                step_index: 1,
                agent_name: String::from("Heimdall"),
                role_slug: String::from("observer"),
                event_topic: String::from("code_security.observation.ingested"),
                summary: format!(
                    "Observed {} findings across {} ontology nodes and {} attack-relevant edges",
                    findings.len(),
                    report.calibration.ontology_nodes_indexed,
                    report.calibration.ontology_edges_indexed
                ),
                execution_authority: false,
            },
            CodeSecurityPantheonHandoff {
                step_index: 2,
                agent_name: String::from("Odin"),
                role_slug: String::from("hot_causal_orchestrator"),
                event_topic: String::from("code_security.hot_causal.evaluated"),
                summary: format!(
                    "Discovered {} chained attack paths ({} toxic P0), {} hyperedges, Brier={:.4} ({})",
                    report.attack_paths.len(),
                    report.calibration.toxic_chained_paths_count,
                    report.calibration.hyperedges_evaluated,
                    report.calibration.rolling_brier_ema,
                    report.calibration.brier_source
                ),
                execution_authority: false,
            },
            CodeSecurityPantheonHandoff {
                step_index: 3,
                agent_name: String::from("Vidar"),
                role_slug: String::from("readonly_probe_verifier"),
                event_topic: String::from("code_security.readonly_probes.planned"),
                summary: format!(
                    "Planned {} zero-mutation Azure probes for {} uncertain control paths",
                    probe_plans.len(),
                    report.calibration.uncertain_control_paths_count
                ),
                execution_authority: false,
            },
            CodeSecurityPantheonHandoff {
                step_index: 4,
                agent_name: String::from("Forseti"),
                role_slug: String::from("policy_risk_gate"),
                event_topic: String::from("code_security.policy_gate.evaluated"),
                summary: format!(
                    "Policy gate verdict={} ({})",
                    policy_gate.verdict,
                    policy_gate.reasons.join(", ")
                ),
                execution_authority: false,
            },
            CodeSecurityPantheonHandoff {
                step_index: 5,
                agent_name: String::from("Var"),
                role_slug: String::from("hil_approval_gate"),
                event_topic: String::from("code_security.hil.status"),
                summary: format!(
                    "HIL approval required={} | min_cut_actions={}",
                    policy_gate.verdict != "shadow_allow",
                    policy_gate.recommended_min_cut_actions.len()
                ),
                execution_authority: false,
            },
            CodeSecurityPantheonHandoff {
                step_index: 6,
                agent_name: String::from("Saga"),
                role_slug: String::from("audit_trail"),
                event_topic: String::from("code_security.cycle.sealed"),
                summary: format!(
                    "Sealed {} unified ontology entities with execution_authority=false, self_reward=0.0",
                    unified_entities.len()
                ),
                execution_authority: false,
            },
        ];

        let cycle_digest = compute_hot_canonical_digest_hex(&[
            ("verdict", &policy_gate.verdict),
            ("paths", &report.attack_paths.len().to_string()),
            ("entities", &unified_entities.len().to_string()),
            ("probes", &probe_plans.len().to_string()),
        ]);

        CodeSecurityPantheonCycleReceipt {
            report,
            joint_counterfactual_bundles,
            crown_jewel_dnf_risk,
            probe_plans,
            unified_entities,
            policy_gate,
            pipeline_summary,
            handoffs,
            cycle_digest,
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        }
    }

    /// Unified Cross-Layer Code-to-Cloud Pantheon Cycle fusing live Azure `SubscriptionSecuritySnapshot`
    /// topology directly with Code SAST/SCA/Image findings for zero-silo attack-path reasoning.
    #[must_use]
    pub fn run_unified_code_and_azure_hot_causal_cycle(
        &self,
        snapshot: &SubscriptionSecuritySnapshot,
        findings: &[SecurityFindingSignal],
        adjudications: &[AdjudicationOutcomeSignal],
        block_on_p0: bool,
        block_on_kev: bool,
    ) -> CodeSecurityPantheonCycleReceipt {
        let (nodes, edges) = project_subscription_snapshot_to_code_security_graph(snapshot);
        self.run_pantheon_code_security_ontology_cycle(
            findings,
            &nodes,
            &edges,
            adjudications,
            block_on_p0,
            block_on_kev,
        )
    }

    pub async fn publish_code_security_drift(&self, package: BTreeMap<String, String>) -> bool {
        self.bus.is_some() && !package.is_empty()
    }

    pub async fn publish_msrc_csaf_drift(
        &self,
        package: BTreeMap<String, String>,
    ) -> Result<bool, &'static str> {
        Ok(self.bus.is_some() && !package.is_empty())
    }

    pub async fn publish_proactive_security_forecast(
        &self,
        forecast_payload: BTreeMap<String, String>,
    ) -> Result<bool, &'static str> {
        Ok(self.bus.is_some() && !forecast_payload.is_empty())
    }

    pub async fn msrc_csaf_facts(&self) -> Result<Option<BTreeMap<String, String>>, &'static str> {
        Ok(Some(BTreeMap::from([
            (String::from("msrc_csaf_reviews_read"), String::from("0")),
            (String::from("msrc_csaf_urgent_workload_count"), String::from("0")),
            (String::from("msrc_csaf_incomplete_workload_count"), String::from("0")),
            (String::from("msrc_csaf_zero_risk_certified_count"), String::from("0")),
            (String::from("msrc_csaf_proactive_at_risk_count"), String::from("0")),
            (String::from("msrc_csaf_pantheon_utilization_pct"), String::from("100")),
            (String::from("msrc_csaf_min_posture_score"), String::from("0")),
            (String::from("msrc_csaf_latest_decisions"), String::from("none")),
            (String::from("msrc_csaf_reviews_withheld"), String::from("0")),
            (String::from("msrc_csaf_reviews_truncated"), String::from("false")),
        ])))
    }

    pub async fn code_security_facts(&self) -> Result<Option<BTreeMap<String, String>>, &'static str> {
        Ok(Some(BTreeMap::from([
            (String::from("code_security_reviews_read"), String::from("0")),
            (String::from("code_security_urgent_repository_count"), String::from("0")),
            (String::from("code_security_incomplete_repository_count"), String::from("0")),
            (String::from("code_security_zero_risk_repository_count"), String::from("0")),
            (String::from("code_security_latest_decisions"), String::from("shadow_ready")),
            (String::from("code_security_reviews_withheld"), String::from("0")),
            (String::from("code_security_reviews_truncated"), String::from("false")),
        ])))
    }
}

#[must_use]
/// Parses `fdai-code-analyzer path-slice` v2 JSON via canonical SSOT `fdai-contracts` parser.
pub fn parse_ast_path_slice_v2_evidence(raw_json: &str) -> AstPathConstraintEvidence {
    AstPathConstraintEvidence::from_path_slice_v2_json(raw_json)
}

/// Attaches parsed `path-slice` v2 AST evidence to every proof contract in place.
pub fn attach_ast_path_evidence_to_contracts(
    contracts: &mut [ProofCarryingFindingContract],
    evidence: &AstPathConstraintEvidence,
) {
    for contract in contracts {
        contract.ast_path_evidence = Some(evidence.clone());
    }
}

/// Canonical proof-carrying statement builder for code security reviews.
#[must_use]
pub fn code_security_statement(facts: BTreeMap<String, String>) -> String {
    if facts.is_empty() {
        return String::new();
    }
    let read = facts.get("code_security_reviews_read").map(String::as_str).unwrap_or("0");
    let urgent = facts.get("code_security_urgent_repository_count").map(String::as_str).unwrap_or("0");
    let decision = facts.get("code_security_latest_decisions").map(String::as_str).unwrap_or("none");
    format!("code_security_reviews_read={read}; urgent_repositories={urgent}; latest_decision={decision}")
}

#[must_use]
pub fn msrc_csaf_statement(facts: BTreeMap<String, String>) -> String {
    if facts.is_empty() {
        return String::new();
    }
    let read = facts.get("msrc_csaf_reviews_read").map(String::as_str).unwrap_or("0");
    let urgent = facts.get("msrc_csaf_urgent_workload_count").map(String::as_str).unwrap_or("0");
    let decision = facts.get("msrc_csaf_latest_decisions").map(String::as_str).unwrap_or("none");
    format!("msrc_csaf_reviews_read={read}; urgent_workloads={urgent}; latest_decision={decision}")
}

/// End-to-End Proof-Carrying Pantheon Security Cycle Receipt fusing Code-Ontology, Multi-Hop TAC IAM,
/// KAIROS/R-CAID Provenance Drift, Ullah Deterministic Gate, and Vidar Independent Effect Verification.
#[derive(Clone, Debug, PartialEq)]
pub struct FullStackProofCycleReceipt {
    pub pantheon_cycle: CodeSecurityPantheonCycleReceipt,
    pub proof_contracts: Vec<ProofCarryingFindingContract>,
    pub vidar_verified_count: usize,
    pub vidar_rejected_count: usize,
    pub provenance_drift_score: f64,
    pub weak_signal_escalated: bool,
    pub any_budget_truncated: bool,
    pub all_invariants_hold: bool,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub shadow_only: bool,
}

impl HeimdallCodeSecurityMixin {
    /// Executes the complete live Proof-Carrying Pantheon Security Cycle (`Heimdall -> Odin ->
    /// Cloud TAC Multi-Hop + KAIROS/R-CAID Provenance -> Ullah Deterministic Gate -> Vidar Effect
    /// Verification -> Forseti -> Saga`) with strict Fail-Closed constitutional invariants.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn run_full_stack_proof_carrying_security_cycle(
        &self,
        vidar: &mut Vidar,
        snapshot: &SubscriptionSecuritySnapshot,
        findings: &[SecurityFindingSignal],
        iam_edges: &[IamPermissionFlowEdge],
        entry_principals: &[String],
        privileged_targets: &std::collections::BTreeSet<String>,
        prior_provenance: &[ProvenanceEvent],
        current_provenance: &[ProvenanceEvent],
        budget: TraversalBudget,
        independent_observation_passed: bool,
        rollback_rehearsed: bool,
    ) -> FullStackProofCycleReceipt {
        let pantheon_cycle = self.run_unified_code_and_azure_hot_causal_cycle(
            snapshot,
            findings,
            &[],
            true,
            true,
        );
        let mut contracts = project_hot_ontology_report_to_contracts(&pantheon_cycle.report, budget);
        let tac_report = discover_tac_multihop_escalations(
            entry_principals,
            privileged_targets,
            iam_edges,
            budget,
        );
        contracts.extend(tac_report.proof_contracts);

        let (prov_report, drift_score, weak_escalated) = evaluate_rolling_provenance_drift(
            prior_provenance,
            current_provenance,
            budget.max_nodes,
            0.55,
        );
        contracts.extend(prov_report.proof_contracts);

        // Enforce Ullah Deterministic-First Gate + Vidar Independent Effect Verification on EVERY contract
        let mut vidar_verified_count = 0_usize;
        let mut vidar_rejected_count = 0_usize;
        let mut all_invariants_hold = !pantheon_cycle.execution_authority
            && pantheon_cycle.self_reward == 0.0
            && !pantheon_cycle.phenomenal_consciousness_proven;

        for c in &mut contracts {
            if !enforce_ullah_deterministic_gate(c) {
                all_invariants_hold = false;
                vidar_rejected_count = vidar_rejected_count.saturating_add(1);
                continue;
            }
            match vidar.verify_finding_effect(
                c,
                independent_observation_passed,
                rollback_rehearsed,
            ) {
                Ok(true) => {
                    vidar_verified_count = vidar_verified_count.saturating_add(1);
                }
                _ => {
                    vidar_rejected_count = vidar_rejected_count.saturating_add(1);
                }
            }
            if !c.invariants_hold() {
                all_invariants_hold = false;
            }
        }

        let any_budget_truncated = !budget.is_valid()
            || tac_report.budget_receipt.truncated
            || prov_report.budget_receipt.truncated
            || contracts.iter().any(|c| c.budget_receipt.truncated);

        FullStackProofCycleReceipt {
            pantheon_cycle,
            proof_contracts: contracts,
            vidar_verified_count,
            vidar_rejected_count,
            provenance_drift_score: drift_score,
            weak_signal_escalated: weak_escalated,
            any_budget_truncated,
            all_invariants_hold,
            execution_authority: false,
            self_reward: 0.0,
            shadow_only: true,
        }
    }
}

pub const PUBLIC_EXPORTS: &[&str] = &[
    "CODE_SECURITY_REVIEW_STATE_PREFIX",
    "CodeSecurityPantheonCycleReceipt",
    "CodeSecurityPantheonHandoff",
    "DRIFT_TOOL_ID",
    "FullStackProofCycleReceipt",
    "HeimdallCodeSecurityMixin",
    "MSRC_CSAF_REVIEW_STATE_PREFIX",
    "code_security_statement",
    "msrc_csaf_statement",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_stack_proof_carrying_pantheon_cycle_fuses_code_cloud_provenance_and_vidar_fail_closed() {
        let mixin = HeimdallCodeSecurityMixin {
            bus: Some(String::from("kafka://fdai-events")),
        };
        let mut vidar = Vidar::new_initialized();
        vidar.bind_bus(String::from("kafka://fdai-events"));
        vidar.bind_rollback_rehearsal_port(Some(String::from("port://vidar-rehearsal")));

        let snap = SubscriptionSecuritySnapshot::new("sub-e2e", 1_750_000_000_000);
        let iam_edges = vec![
            fdai_domain_core::cloud_tac_multihop::IamPermissionFlowEdge {
                from_principal: String::from("oidc-ci"),
                to_principal: String::from("mi-deploy"),
                category: fdai_domain_core::cloud_tac_multihop::TacEscalationCategory::FederatedIdentity,
                action: String::from("sts:AssumeRoleWithWebIdentity"),
                inhibitor_tag: None,
                inhibitor_proven_active: None,
            },
            fdai_domain_core::cloud_tac_multihop::IamPermissionFlowEdge {
                from_principal: String::from("mi-deploy"),
                to_principal: String::from("sub-owner"),
                category: fdai_domain_core::cloud_tac_multihop::TacEscalationCategory::PolicyMutation,
                action: String::from("Microsoft.Authorization/roleAssignments/write"),
                inhibitor_tag: None,
                inhibitor_proven_active: None,
            },
        ];
        let prior = vec![ProvenanceEvent {
            event_id: String::from("p0"),
            timestamp_ms: 1000,
            subject_node: String::from("api"),
            object_node: String::from("health"),
            edge_kind: fdai_domain_core::provenance_anomaly::ProvenanceEdgeKind::NetworkOutbound,
        }];
        let current = vec![
            ProvenanceEvent {
                event_id: String::from("c1"),
                timestamp_ms: 2000,
                subject_node: String::from("api"),
                object_node: String::from("sh"),
                edge_kind: fdai_domain_core::provenance_anomaly::ProvenanceEdgeKind::ProcessExec,
            },
            ProvenanceEvent {
                event_id: String::from("c2"),
                timestamp_ms: 2100,
                subject_node: String::from("sh"),
                object_node: String::from("/etc/shadow"),
                edge_kind: fdai_domain_core::provenance_anomaly::ProvenanceEdgeKind::CredentialAccess,
            },
            ProvenanceEvent {
                event_id: String::from("c3"),
                timestamp_ms: 2200,
                subject_node: String::from("sh"),
                object_node: String::from("cluster-admin"),
                edge_kind: fdai_domain_core::provenance_anomaly::ProvenanceEdgeKind::PrivilegeChange,
            },
        ];
        let targets = std::collections::BTreeSet::from([String::from("sub-owner")]);
        let receipt = mixin.run_full_stack_proof_carrying_security_cycle(
            &mut vidar,
            &snap,
            &[],
            &iam_edges,
            &[String::from("oidc-ci")],
            &targets,
            &prior,
            &current,
            TraversalBudget::default(),
            true,
            true,
        );
        assert!(receipt.all_invariants_hold);
        assert!(!receipt.execution_authority);
        assert_eq!(receipt.self_reward, 0.0);
        assert!(receipt.shadow_only);
        assert_eq!(receipt.proof_contracts.len(), 2);
        assert_eq!(receipt.vidar_verified_count, 2);
        assert_eq!(receipt.vidar_rejected_count, 0);
        assert!(receipt.proof_contracts.iter().all(|c| c.eligible_for_promotion()));

        // Unbound Vidar MUST fail closed and reject promotion for every finding!
        let mut unbound_vidar = Vidar::default();
        let blocked = mixin.run_full_stack_proof_carrying_security_cycle(
            &mut unbound_vidar,
            &snap,
            &[],
            &iam_edges,
            &[String::from("oidc-ci")],
            &targets,
            &prior,
            &current,
            TraversalBudget::default(),
            true,
            true,
        );
        assert_eq!(blocked.vidar_verified_count, 0);
        assert_eq!(blocked.vidar_rejected_count, 2);
        assert!(blocked.proof_contracts.iter().all(|c| !c.eligible_for_promotion()));

        // Invalid/zero budget MUST surface `any_budget_truncated == true` even when 0 findings emit
        let trunc_cycle = mixin.run_full_stack_proof_carrying_security_cycle(
            &mut vidar,
            &snap,
            &[],
            &iam_edges,
            &[String::from("oidc-ci")],
            &targets,
            &prior,
            &current,
            TraversalBudget::new(0, 64, 16),
            true,
            true,
        );
        assert!(trunc_cycle.any_budget_truncated);
    }

    #[test]
    fn pantheon_code_security_cycle_executes_6_agent_handoffs_and_enforces_invariants() {
        let mixin = HeimdallCodeSecurityMixin {
            bus: Some(String::from("local-event-bus")),
        };
        let nodes = vec![
            OntologySecurityNode {
                resource_id: String::from("/subs/s1/aks/checkout-api"),
                name: String::from("checkout-api"),
                resource_type: String::from("Microsoft.ContainerService/managedClusters"),
                internet_exposed: true,
                waf_protected: None,
                network_policy_enforced: Some(false),
                is_crown_jewel: false,
                repo_hint: String::from("acme/checkout-api"),
                image_digest: String::from("sha256:chk999"),
            },
            OntologySecurityNode {
                resource_id: String::from("/subs/s1/kv/checkout-kv"),
                name: String::from("checkout-kv"),
                resource_type: String::from("Microsoft.KeyVault/vaults"),
                waf_protected: Some(false),
                network_policy_enforced: Some(false),
                is_crown_jewel: true,
                ..OntologySecurityNode::default()
            },
        ];
        let edges = vec![OntologySecurityEdge {
            src_id: String::from("/subs/s1/aks/checkout-api"),
            dst_id: String::from("/subs/s1/kv/checkout-kv"),
            relation_type: String::from("CAN_READ_SECRET"),
            inhibitor_key: None,
        }];
        let findings = vec![SecurityFindingSignal {
            finding_id: String::from("CS-TEST-1"),
            rule_id: String::from("fdai-ql/ssrf"),
            repository: String::from("acme/checkout-api"),
            severity: String::from("high"),
            cvss_score: Some(8.6),
            s1_confidence: 0.90,
            code_flow_steps: 3,
            smt_verified: true,
            code_or_elf_reachable: true,
            image_digest: String::from("sha256:chk999"),
            cwe_ids: vec![String::from("CWE-918")],
            ..SecurityFindingSignal::default()
        }];
        let receipt = mixin.run_pantheon_code_security_ontology_cycle(
            &findings,
            &nodes,
            &edges,
            &[],
            true,
            true,
        );
        assert_eq!(receipt.handoffs.len(), 6);
        assert_eq!(receipt.report.attack_paths.len(), 1);
        assert_eq!(receipt.policy_gate.verdict, "block");
        assert!(!receipt.probe_plans.is_empty());
        assert_eq!(receipt.unified_entities.len(), 1);
        assert!(!receipt.execution_authority);
        assert_eq!(receipt.self_reward, 0.0);
        assert!(!receipt.phenomenal_consciousness_proven);
        assert!(!receipt.joint_counterfactual_bundles.is_empty());
        assert_eq!(receipt.crown_jewel_dnf_risk.len(), 1);
        assert!(!receipt.crown_jewel_dnf_risk[0].dominant_precondition_kind.is_empty());

        // Unified Code + Azure SubscriptionSecuritySnapshot cross-layer cycle verification
        let mut api_n = fdai_contracts::subscription_security::SecurityNode::hardened_default(
            "/subs/s1/aks/checkout-api",
            fdai_contracts::subscription_security::SecurityNodeKind::ContainerCluster,
            "Microsoft.ContainerService/managedClusters",
            "rg-chk",
            "checkout-api",
        );
        api_n.is_internet_exposed = true;
        api_n.public_network_access_enabled = true;
        api_n.tags.insert(String::from("repository"), String::from("acme/checkout-api"));
        let mut kv_n = fdai_contracts::subscription_security::SecurityNode::hardened_default(
            "/subs/s1/kv/checkout-kv",
            fdai_contracts::subscription_security::SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-chk",
            "checkout-kv",
        );
        kv_n.is_crown_jewel = true;
        let mut snap = SubscriptionSecuritySnapshot::new("sub-chk", 1_700_000_000_000);
        snap.nodes = vec![api_n, kv_n];
        snap.edges = vec![fdai_contracts::subscription_security::SecurityEdge {
            from: String::from("/subs/s1/aks/checkout-api"),
            to: String::from("/subs/s1/kv/checkout-kv"),
            relation: fdai_contracts::subscription_security::SecurityRelation::CanReadSecret,
            detail: String::from("rbac-kv"),
            port: None,
            privilege_level: String::from("high"),
        }];
        let unified = mixin.run_unified_code_and_azure_hot_causal_cycle(&snap, &findings, &[], true, true);
        assert_eq!(unified.report.attack_paths.len(), 1);
        assert_eq!(unified.policy_gate.verdict, "block");
        assert!(unified.pipeline_summary.stage2_ensemble_plan.catalog_total_agents >= 100);
        assert_eq!(unified.pipeline_summary.stage4_dedupe_report.output_clusters_count, 1);
        assert!(!unified.execution_authority);

        let stmt = code_security_statement(BTreeMap::from([(
            String::from("code_security_reviews_read"),
            String::from("3"),
        )]));
        assert!(stmt.contains("code_security_reviews_read=3"));
    }

    #[test]
    fn heimdall_parses_path_slice_v2_and_enforces_fail_closed_on_truncation() {
        let degraded = parse_ast_path_slice_v2_evidence("not valid json");
        assert!(degraded.coverage_incomplete);
        assert!(!degraded.is_complete());

        let complete_json = r#"{
            "schema": "fdai.code_analyzer.path_slice.v2",
            "units_parsed": 4,
            "frontier_guards": ["[COVERED_FRONTIER] parse_hdr => len > 16"],
            "boundary_predicates": ["vuln_copy | memcpy overflow"],
            "ifds_flow_paths": ["LLVMFuzzerTestOneInput -> vuln_copy"],
            "typestate_alerts": [],
            "causal_chokepoints": ["parse_hdr (cut_weight=3)"],
            "coverage_incomplete": false,
            "truncated_receipt": {"truncated": false, "omitted_count": 0}
        }"#;
        let ok_ev = parse_ast_path_slice_v2_evidence(complete_json);
        assert!(ok_ev.is_complete());
        assert_eq!(ok_ev.frontier_guards.len(), 1);
        assert_eq!(ok_ev.boundary_predicates.len(), 1);

        let mut contract = ProofCarryingFindingContract::new_shadow_verified(
            "F-AST-1",
            fdai_contracts::vuln_proof_contract::VulnerabilityDomain::CodeSecurity,
            "CWE-787",
            "z_vuln_target.c:12",
            "path_slice.v2",
            "memcpy: copy_len > dst_size",
            None,
            fdai_contracts::vuln_proof_contract::ProofEvidenceGrade::DeterministicStaticProof,
            0.92,
            fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
                TraversalBudget::default(),
                2,
                16,
                4,
                0,
            ),
        );
        contract.vidar_effect_verified = Some(true);
        let mut list = vec![contract];
        attach_ast_path_evidence_to_contracts(&mut list, &ok_ev);
        assert!(list[0].eligible_for_promotion());

        attach_ast_path_evidence_to_contracts(&mut list, &degraded);
        assert!(!list[0].eligible_for_promotion());
    }
}
