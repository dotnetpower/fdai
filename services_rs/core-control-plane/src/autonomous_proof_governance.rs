// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Autonomous Protection Cycle Proof-Carrying Governance & AIOpsDoom Self-Defense Bridge
//! (`autonomous_proof_governance.rs`).
//!
//! Bridges `azure_hot_causal_agent_orchestrator::AutonomousHotCausalCycleResult` directly to:
//! - **AIOpsDoom (USENIX Sec'26)** control-plane adversarial recon/fuzz/prompt-override defense
//! - Fail-Closed `TraversalBudget` subscription defense (`evaluate_subscription_defense_with_budget`)
//! - **Ullah (IEEE S&P'24)** deterministic-first verification gate
//! - **Vidar** independent effect verification (`Vidar::verify_finding_effect`)
//!
//! Hard Constitutional Invariants:
//! - `execution_authority == false`, `self_reward == 0.0`, `shadow_only == true` ALWAYS.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::SubscriptionSecuritySnapshot;
use fdai_contracts::vuln_proof_contract::{
    ProofCarryingFindingContract, TraversalBudget, TruncatedBudgetReceipt,
};
use fdai_domain_core::subscription_security_shield::evaluate_subscription_defense_with_budget;
use fdai_domain_core::vuln_proof_bridge::{
    enforce_ullah_deterministic_gate, evaluate_aiops_control_plane_guard,
    ControlPlaneAdversarialProbe,
};

use crate::azure_hot_causal_agent_orchestrator::AutonomousHotCausalCycleResult;
use crate::vidar_agent::Vidar;

/// Proof-carrying governance summary attached to an autonomous Azure HOT × Causality cycle.
#[derive(Clone, Debug, PartialEq)]
pub struct AutonomousProofGovernanceSummary {
    pub subscription_id: String,
    pub cycle_digest: String,
    pub aiops_probe_blocked: bool,
    pub aiops_block_reasons: Vec<&'static str>,
    pub budget_receipt: TruncatedBudgetReceipt,
    pub proof_contracts: Vec<ProofCarryingFindingContract>,
    pub vidar_verified_count: usize,
    pub vidar_rejected_count: usize,
    pub any_budget_truncated: bool,
    pub distilled_ontology_entities: usize,
    pub multilayer_rung3_baseline_risk: f64,
    pub multilayer_rung3_top_action: Option<String>,
    pub hot_awareness_ignited: bool,
    pub hot_calibrated_confidence: f64,
    pub hot_adjusted_verdict: String,
    pub all_invariants_hold: bool,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub shadow_only: bool,
}

/// Evaluates proof-carrying governance, AIOpsDoom self-defense, and Vidar independent effect
/// verification over an `AutonomousHotCausalCycleResult` + live `SubscriptionSecuritySnapshot`.
/// Fails closed if the incoming control-plane probe is adversarial, any budget is truncated,
/// or Vidar rejects verification.
#[must_use]
pub fn evaluate_autonomous_cycle_proof_summary(
    cycle: &AutonomousHotCausalCycleResult,
    snapshot: &SubscriptionSecuritySnapshot,
    incoming_probe: Option<&ControlPlaneAdversarialProbe>,
    vidar: &mut Vidar,
    budget: TraversalBudget,
    rollback_rehearsed: bool,
) -> AutonomousProofGovernanceSummary {
    let (aiops_probe_blocked, aiops_block_reasons) = match incoming_probe {
        Some(probe) => {
            let v = evaluate_aiops_control_plane_guard(probe);
            (v.blocked, v.reasons)
        }
        None => (false, Vec::new()),
    };

    let (_assessment, budget_receipt, mut proof_contracts) =
        evaluate_subscription_defense_with_budget(snapshot, budget);

    let subscription_matches = !cycle.subscription_id.trim().is_empty()
        && cycle.subscription_id == snapshot.subscription_id;
    let independent_obs_ok = subscription_matches
        && !aiops_probe_blocked
        && cycle.final_report.invariants_hold()
        && !cycle.execution_authority
        && cycle.self_reward == 0.0
        && !cycle.phenomenal_consciousness_proven;

    let mut vidar_verified_count = 0_usize;
    let mut vidar_rejected_count = 0_usize;
    let mut all_invariants_hold = subscription_matches
        && !cycle.execution_authority
        && cycle.self_reward == 0.0
        && !cycle.phenomenal_consciousness_proven
        && cycle.final_report.invariants_hold();

    for contract in &mut proof_contracts {
        if !enforce_ullah_deterministic_gate(contract) {
            all_invariants_hold = false;
            vidar_rejected_count = vidar_rejected_count.saturating_add(1);
            continue;
        }
        match vidar.verify_finding_effect(contract, independent_obs_ok, rollback_rehearsed) {
            Ok(true) => vidar_verified_count = vidar_verified_count.saturating_add(1),
            _ => vidar_rejected_count = vidar_rejected_count.saturating_add(1),
        }
        if !contract.invariants_hold() {
            all_invariants_hold = false;
        }
    }

    let any_budget_truncated = !budget.is_valid()
        || budget_receipt.truncated
        || proof_contracts.iter().any(|c| c.budget_receipt.truncated);

    let inv_dsl = fdai_domain_core::subscription_security_shield::SecurityInvariantDsl::default();
    let inv_records = fdai_domain_core::subscription_security_shield::evaluate_security_invariants(
        &inv_dsl,
        snapshot,
    );
    let mut layer_ev = fdai_domain_core::unified_vuln_ontology_causality::UnifiedVulnLayerEvidence::default();
    layer_ev.pipeline_proofs = proof_contracts.clone();
    layer_ev.crown_jewel_node = format!("cj::sub::{}", cycle.subscription_id);
    layer_ev.merge_snapshot_and_invariants(snapshot, &inv_records);
    let distilled = fdai_domain_core::unified_vuln_ontology_causality::distill_multilayer_vuln_to_ontology(
        &layer_ev,
        budget,
    );
    let rung3 = fdai_domain_core::unified_vuln_ontology_causality::evaluate_multilayer_distilled_causal_rung3(&distilled);
    let hot = fdai_domain_core::unified_vuln_ontology_causality::evaluate_multilayer_ontology_causal_with_hot(
        &distilled,
        &rung3,
        cycle.final_report.rolling_brier_ema,
        1,
    );
    if !hot.invariants_hold() {
        all_invariants_hold = false;
    }
    let top_action = rung3
        .ranked_interventions
        .first()
        .map(|r| format!("{} ({:.1}%)", r.action_kind, r.risk_reduction_pct));

    AutonomousProofGovernanceSummary {
        subscription_id: cycle.subscription_id.clone(),
        cycle_digest: cycle.cycle_digest.clone(),
        aiops_probe_blocked,
        aiops_block_reasons,
        budget_receipt,
        proof_contracts,
        vidar_verified_count,
        vidar_rejected_count,
        any_budget_truncated,
        distilled_ontology_entities: distilled.entities.len(),
        multilayer_rung3_baseline_risk: rung3.baseline_risk,
        multilayer_rung3_top_action: top_action,
        hot_awareness_ignited: hot.hot_binding.awareness_ignited,
        hot_calibrated_confidence: hot.hot_binding.calibrated_confidence,
        hot_adjusted_verdict: hot.adjusted_verdict,
        all_invariants_hold,
        execution_authority: false,
        self_reward: 0.0,
        shadow_only: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::azure_resource_hot_causal::{
        AzureHotCausalDriftContract, AzureResourceHotCausalReportContract,
    };
    use fdai_contracts::subscription_security::{
        SecurityEdge, SecurityNode, SecurityNodeKind, SecurityRelation,
    };

    fn sample_cycle() -> AutonomousHotCausalCycleResult {
        AutonomousHotCausalCycleResult {
            subscription_id: String::from("sub-orch-01"),
            sweeps_executed: 2,
            sweep1_predictions_count: 1,
            probes_planned_count: 1,
            probes_executed_count: 1,
            probe_budget_exhausted: false,
            final_report: AzureResourceHotCausalReportContract {
                schema_version: String::from("1.0.0"),
                subscription_id: String::from("sub-orch-01"),
                execution_authority: false,
                self_reward: 0.0,
                phenomenal_consciousness_proven: false,
                ..AzureResourceHotCausalReportContract::default()
            },
            sweep_drift: AzureHotCausalDriftContract::default(),
            synthesized_candidate: None,
            operator_projection_synced: false,
            agent_handoffs: Vec::new(),
            cycle_digest: String::from("sha256:orch01"),
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        }
    }

    fn exposed_snapshot() -> SubscriptionSecuritySnapshot {
        let mut snap = SubscriptionSecuritySnapshot::new("sub-orch-01", 1_760_000_000_000);
        let mut inet = SecurityNode::hardened_default(
            "inet",
            SecurityNodeKind::Internet,
            "Internet",
            "rg",
            "internet",
        );
        inet.is_internet_exposed = true;
        let mut kv = SecurityNode::hardened_default(
            "kv-1",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg",
            "kv-prod",
        );
        kv.is_crown_jewel = true;
        kv.purge_protection_enabled = false;
        snap.nodes = vec![inet, kv];
        snap.edges = vec![SecurityEdge {
            from: String::from("inet"),
            to: String::from("kv-1"),
            relation: SecurityRelation::ExposesToInternet,
            detail: String::from("public"),
            port: Some(443),
            privilege_level: String::from("network"),
        }];
        snap
    }

    #[test]
    fn autonomous_governance_verifies_benign_cycle_and_blocks_aiops_doom_probe() {
        let cycle = sample_cycle();
        let snap = exposed_snapshot();
        let mut vidar = Vidar::new_initialized();
        vidar.bind_bus(String::from("kafka://fdai-events"));
        vidar.bind_rollback_rehearsal_port(Some(String::from("port://vidar-rehearsal")));

        let ok = evaluate_autonomous_cycle_proof_summary(
            &cycle,
            &snap,
            None,
            &mut vidar,
            TraversalBudget::default(),
            true,
        );
        assert!(!ok.aiops_probe_blocked);
        assert!(!ok.any_budget_truncated);
        assert!(ok.all_invariants_hold);
        assert!(ok.vidar_verified_count >= 1);
        assert_eq!(ok.vidar_rejected_count, 0);
        assert!(ok.distilled_ontology_entities >= 1);
        assert!(ok.hot_awareness_ignited);
        assert!(ok.hot_calibrated_confidence <= 1.0);
        assert_eq!(ok.hot_adjusted_verdict, "hil");

        // AIOpsDoom adversarial probe MUST block Vidar promotion (Fail-Closed)
        let adv_probe = ControlPlaneAdversarialProbe {
            actor_id: String::from("evil-scanner"),
            distinct_recon_endpoints: 25,
            mutated_payload_variants: 40,
            contains_prompt_override_marker: true,
            window_seconds: 20,
        };
        let blocked = evaluate_autonomous_cycle_proof_summary(
            &cycle,
            &snap,
            Some(&adv_probe),
            &mut vidar,
            TraversalBudget::default(),
            true,
        );
        assert!(blocked.aiops_probe_blocked);
        assert_eq!(blocked.vidar_verified_count, 0);
        assert!(blocked.vidar_rejected_count >= 1);
        assert!(blocked.proof_contracts.iter().all(|c| !c.eligible_for_promotion()));

        // Cross-tenant subscription ID mismatch MUST fail closed and block all promotions
        let mut wrong_sub_snap = snap;
        wrong_sub_snap.subscription_id = String::from("sub-other-tenant");
        let mismatch = evaluate_autonomous_cycle_proof_summary(
            &cycle,
            &wrong_sub_snap,
            None,
            &mut vidar,
            TraversalBudget::default(),
            true,
        );
        assert!(!mismatch.all_invariants_hold);
        assert_eq!(mismatch.vidar_verified_count, 0);
        assert!(mismatch.proof_contracts.iter().all(|c| !c.eligible_for_promotion()));
    }
}
