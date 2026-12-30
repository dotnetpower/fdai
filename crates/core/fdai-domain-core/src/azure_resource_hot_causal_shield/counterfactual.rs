// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dynamical security edge synthesis, Conformal prediction bounds,
//! and Pearl Rung-2 `do(guard = true)` Counterfactual ITE + Greedy K-Cut coverage planning.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::probes::action_type_for_guard;
use super::{node_kind_slug, DEFAULT_CONFORMAL_HALF_WIDTH};
use crate::causal_ontology::{
    CausalMechanismKind, CausalPolarity, DynamicalCausalEdge, FeedbackGraph, Spread, UnlessVerdict,
};
use crate::higher_order_monitor::{compute_hot_canonical_digest_hex, round4};
use fdai_contracts::azure_resource_hot_causal::{
    AzureCausalCoverageActionContract, AzureMinCutCoverageBundleContract,
    AzureUnknownVulnPredictionContract,
};
use fdai_contracts::subscription_security::{
    SecurityNode, SecurityNodeKind, SecurityRelation, SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn build_dynamical_security_edges(
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<DynamicalCausalEdge> {
    let node_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();

    let mut edges = Vec::with_capacity(snapshot.edges.len());
    for e in &snapshot.edges {
        // The simulation refuses a graph with such an edge, which would hide every other path.
        if e.from == e.to || e.from.is_empty() || e.to.is_empty() {
            continue;
        }
        let to_node = node_by_id.get(e.to.as_str()).copied();
        let (weight, mechanism, guard_suffix) = match e.relation {
            SecurityRelation::ExposesToInternet
            | SecurityRelation::ExposesToAzureCloud
            | SecurityRelation::UnrestrictedEgressToInternet => {
                let suffix = if let Some(tn) = to_node {
                    match tn.kind {
                        SecurityNodeKind::Database => "database_private_aad_only",
                        SecurityNodeKind::ContainerRegistry => "acr_signed_private_registry",
                        SecurityNodeKind::AiEndpoint => "ai_endpoint_private_managed_auth",
                        SecurityNodeKind::KeyVault => "kv_purge_protection_and_pe",
                        SecurityNodeKind::StorageAccount => "storage_worm_and_private_only",
                        SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot => {
                            "compute_disk_snapshot_locked"
                        }
                        _ => "nsg_deny_public_ingress",
                    }
                } else {
                    "nsg_deny_public_ingress"
                };
                (
                    0.85,
                    CausalMechanismKind::ThresholdBreaker { trip_point: 0.25 },
                    suffix,
                )
            }
            SecurityRelation::HasRoleOn | SecurityRelation::CanMutateRbac => (
                0.82,
                CausalMechanismKind::PiecewiseSaturation {
                    threshold: 0.55,
                    knee_gain: 1.35,
                },
                "rbac_least_privilege_abac",
            ),
            SecurityRelation::HasIdentity | SecurityRelation::ModifiedBy => (
                0.76,
                CausalMechanismKind::Linear,
                "single_scoped_managed_identity",
            ),
            SecurityRelation::CanReadSecret
            | SecurityRelation::CanWriteData
            | SecurityRelation::CanDeleteOrPurge => {
                let suffix = match to_node.map(|n| n.kind) {
                    Some(SecurityNodeKind::KeyVault) => "kv_purge_protection_and_pe",
                    Some(SecurityNodeKind::StorageAccount) => "storage_worm_and_private_only",
                    Some(SecurityNodeKind::Database) => "database_private_aad_only",
                    Some(SecurityNodeKind::ContainerRegistry) => "acr_signed_private_registry",
                    Some(SecurityNodeKind::AiEndpoint) => "ai_endpoint_private_managed_auth",
                    Some(SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot) => {
                        "compute_disk_snapshot_locked"
                    }
                    _ => "rbac_least_privilege_abac",
                };
                (
                    0.90,
                    CausalMechanismKind::PiecewiseSaturation {
                        threshold: 0.50,
                        knee_gain: 1.45,
                    },
                    suffix,
                )
            }
            SecurityRelation::CanRouteTo | SecurityRelation::SharesHostWith => (
                0.70,
                CausalMechanismKind::Linear,
                match to_node.map(|n| n.kind) {
                    Some(SecurityNodeKind::ContainerCluster) => "aks_rbac_workload_isolation",
                    Some(SecurityNodeKind::Database) => "database_private_aad_only",
                    Some(SecurityNodeKind::ContainerRegistry) => "acr_signed_private_registry",
                    Some(SecurityNodeKind::AiEndpoint) => "ai_endpoint_private_managed_auth",
                    Some(SecurityNodeKind::RunnerHost) => "runner_trusted_launch_ephemeral",
                    _ => "nsg_deny_public_ingress",
                },
            ),
            SecurityRelation::CanDisableGuardrail => (
                0.88,
                CausalMechanismKind::ThresholdBreaker { trip_point: 0.20 },
                "diagnostic_settings_and_defender_active",
            ),
            SecurityRelation::AuthenticatesViaLegacyRopc => (
                0.92,
                CausalMechanismKind::ThresholdBreaker { trip_point: 0.15 },
                "ca_block_legacy_ropc",
            ),
            SecurityRelation::MintsEphemeralCredential
            | SecurityRelation::UsesSurvivingTokenAfterRevoke => (
                0.90,
                CausalMechanismKind::PiecewiseSaturation {
                    threshold: 0.35,
                    knee_gain: 1.50,
                },
                "app_federated_identity_no_secret",
            ),
            SecurityRelation::ProvisionsAiResource => (
                0.88,
                CausalMechanismKind::ThresholdBreaker { trip_point: 0.20 },
                "azure_policy_aoai_kind_deny",
            ),
            SecurityRelation::ExtractsAiApiKey => (
                0.91,
                CausalMechanismKind::ThresholdBreaker { trip_point: 0.15 },
                "ai_endpoint_disable_local_auth",
            ),
            SecurityRelation::GrantsOAuthConsent => (
                0.84,
                CausalMechanismKind::PiecewiseSaturation {
                    threshold: 0.40,
                    knee_gain: 1.35,
                },
                "app_federated_identity_no_secret",
            ),
            SecurityRelation::BypassesPolicyViaMgRbac => (
                0.94,
                CausalMechanismKind::ThresholdBreaker { trip_point: 0.10 },
                "mg_rbac_policy_lock",
            ),
            SecurityRelation::LacksDataplaneDiagnosticSink => (
                0.86,
                CausalMechanismKind::ThresholdBreaker { trip_point: 0.20 },
                "ai_diagnostic_logs_enabled",
            ),
        };

        let mut inhibitors = vec![format!("{}::{guard_suffix}", e.to)];
        if e.relation == SecurityRelation::UnrestrictedEgressToInternet {
            if let Some(tn) = to_node {
                match tn.kind {
                    SecurityNodeKind::StorageAccount => {
                        inhibitors.push(format!("{}::storage_sas_and_cross_tenant_locked", e.to));
                    }
                    SecurityNodeKind::Database => {
                        inhibitors.push(format!("{}::db_backup_encryption_and_masking", e.to));
                    }
                    SecurityNodeKind::AiEndpoint | SecurityNodeKind::PublicEndpoint => {
                        inhibitors.push(format!("{}::api_rag_egress_and_pii_boundary", e.to));
                    }
                    SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot => {
                        inhibitors.push(format!("{}::compute_disk_snapshot_locked", e.to));
                    }
                    _ if tn.is_evidence_store => {
                        inhibitors.push(format!("{}::monitor_ampls_private_only", e.to));
                    }
                    _ => {}
                }
            }
        }

        edges.push(DynamicalCausalEdge {
            from: e.from.clone(),
            to: e.to.clone(),
            weight,
            polarity: CausalPolarity::Excitatory,
            mechanism,
            lag_steps: 1,
            unless_inhibitors: inhibitors,
        });
    }
    edges
}

pub(crate) fn conformal_half_width(historical_residuals: &[f64]) -> (f64, usize) {
    let mut clean: Vec<f64> = historical_residuals
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.clamp(0.0, 1.0))
        .collect();
    let conformal_sample_count = clean.len();
    if conformal_sample_count < 4 {
        return (DEFAULT_CONFORMAL_HALF_WIDTH, conformal_sample_count);
    }
    clean.sort_by(f64::total_cmp);
    // 90% finite-sample conformal quantile: ceil((n + 1) * 0.90) / n
    let idx = (((conformal_sample_count + 1) * 90) / 100)
        .min(conformal_sample_count.saturating_sub(1));
    (round4(clean[idx].clamp(0.03, 0.45)), conformal_sample_count)
}

pub(crate) fn compute_total_subscription_risk(
    predictions: &[AzureUnknownVulnPredictionContract],
) -> f64 {
    predictions
        .iter()
        .filter(|p| !p.probe_falsified && !p.suppressed_by_negative_conformance)
        .map(|p| p.dynamical_saturation_score * p.hot_binding.calibrated_confidence.max(0.15))
        .sum()
}


/// The own guards of a resource, whose names start with its id.
pub(crate) fn guards_of<'a>(
    resource: &str,
    guard_map: &'a BTreeMap<String, Option<bool>>,
) -> impl Iterator<Item = (&'a String, Option<bool>)> {
    let own = format!("{resource}::");
    guard_map.range(own.clone()..).take_while(move |(k, _)| k.starts_with(&own)).map(|(k, v)| (k, *v))
}

/// Spreads one compromised resource over the graph and finds the crown jewel that it reaches most.
pub(crate) struct CompromiseSimulator<'a> {
    graph: FeedbackGraph<'a>,
    verdicts: Vec<UnlessVerdict>,
    /// In the order of the snapshot, so the first of equal values wins.
    jewels: Vec<(usize, &'a str)>,
    size: usize,
}

impl<'a> CompromiseSimulator<'a> {
    /// `None` when the graph has no usable edge. Then nothing spreads.
    pub(crate) fn new(
        snapshot: &'a SubscriptionSecuritySnapshot,
        edges: &'a [DynamicalCausalEdge],
        guards: &BTreeMap<String, Option<bool>>,
    ) -> Option<Self> {
        let graph = FeedbackGraph::new(edges, snapshot.nodes.iter().map(|n| n.node_id.as_str())).ok()?;
        let jewels = snapshot
            .nodes
            .iter()
            .filter(|n| n.is_crown_jewel || n.is_evidence_store)
            .filter_map(|n| Some((graph.position(&n.node_id)?, n.node_id.as_str())))
            .collect();
        Some(Self { verdicts: graph.verdicts(guards), jewels, size: graph.size(), graph })
    }

    pub(crate) fn spread(&self, resource: &str) -> Option<Spread> {
        Some(self.graph.spread(self.graph.position(resource)?, true))
    }

    /// Value of the most affected crown jewel, and its id when anything reaches one.
    pub(crate) fn peak(&self, spread: &Spread, verdicts: Option<&[UnlessVerdict]>) -> (f64, Option<&'a str>) {
        let verdicts = verdicts.unwrap_or(&self.verdicts);
        let run = self.graph.run(spread, vec![0.0; self.size], 1.0, 10, 0.75, verdicts);
        let Ok(run) = run else { return (0.0, None) };
        self.jewels.iter().fold((0.0, None), |best, (jewel, id)| {
            let value = run.values[*jewel].abs();
            if value > best.0 { (value, Some(*id)) } else { best }
        })
    }
}

/// True Pearl Rung-2 `do(guards = Some(true))` dynamical re-simulation (`AZHC-RT-02`) over the Azure
/// resource graph with intervened guards enforced, accurately accounting for surviving alternate
/// lateral-movement paths rather than multiplying by a hardcoded constant.
struct GuardTrials<'a> {
    simulator: Option<CompromiseSimulator<'a>>,
    edges_of_guard: BTreeMap<&'a str, Vec<usize>>,
    /// Each prediction with what its resource reaches, and the peak without an intervention.
    predictions: Vec<(&'a AzureUnknownVulnPredictionContract, Option<Spread>, f64)>,
    guard_map: &'a BTreeMap<String, Option<bool>>,
}

impl<'a> GuardTrials<'a> {
    fn new(
        snapshot: &'a SubscriptionSecuritySnapshot,
        edges: &'a [DynamicalCausalEdge],
        active: &[&'a AzureUnknownVulnPredictionContract],
        guard_map: &'a BTreeMap<String, Option<bool>>,
    ) -> Self {
        let simulator = CompromiseSimulator::new(snapshot, edges, guard_map);
        let mut edges_of_guard: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (index, edge) in edges.iter().enumerate() {
            for guard in &edge.unless_inhibitors {
                edges_of_guard.entry(guard).or_default().push(index);
            }
        }
        let predictions = active
            .iter()
            .map(|p| {
                let spread = simulator.as_ref().and_then(|s| s.spread(&p.target_resource_id));
                let peak = match (&simulator, &spread) {
                    (Some(simulator), Some(spread)) => simulator.peak(spread, None).0,
                    _ => 0.0,
                };
                (*p, spread, peak)
            })
            .collect();
        Self { simulator, edges_of_guard, predictions, guard_map }
    }

    /// Remaining risk with the guards in place, the predictions they weaken, and how many unknown
    /// guards they settle.
    fn risk_with(&self, intervened_guards: &[String]) -> (f64, BTreeSet<String>, usize) {
        let stopped: Vec<usize> = intervened_guards
            .iter()
            .filter_map(|guard| self.edges_of_guard.get(guard.as_str()))
            .flatten()
            .copied()
            .collect();
        let verdicts = self.simulator.as_ref().map(|simulator| {
            let mut verdicts = simulator.verdicts.clone();
            for edge in &stopped {
                verdicts[*edge] = UnlessVerdict::Inhibit;
            }
            verdicts
        });
        let mut total_cf_risk = 0.0_f64;
        let mut severed_ids = BTreeSet::new();
        let mut uncertain_resolved = 0_usize;

        for (p, spread, known_peak) in &self.predictions {
            let base_risk = p.dynamical_saturation_score * p.hot_binding.calibrated_confidence.max(0.15);
            let touches_node = intervened_guards.iter().any(|g| {
                let target_res = g.split("::").next().unwrap_or("");
                target_res == p.target_resource_id
                    || target_res == p.crown_jewel_target
                    || p.uncertain_guards.iter().any(|u| u == g)
            });
            for g in intervened_guards {
                if p.uncertain_guards.iter().any(|u| u == g) {
                    uncertain_resolved = uncertain_resolved.saturating_add(1);
                }
            }

            // A guard on edges that this resource cannot reach changes nothing for it.
            let cf_peak = match (&self.simulator, spread, &verdicts) {
                (Some(simulator), Some(spread), Some(verdicts))
                    if stopped.iter().any(|edge| {
                        simulator.verdicts[*edge] != UnlessVerdict::Inhibit && spread.uses(*edge)
                    }) =>
                {
                    simulator.peak(spread, Some(verdicts)).0
                }
                _ => *known_peak,
            };

            let remaining = |state: Option<bool>| {
                guards_of(&p.target_resource_id, self.guard_map)
                    .filter(|(k, v)| *v == state && !intervened_guards.contains(k))
                    .count()
            };
            let (remaining_absent, remaining_uncertain) = (remaining(Some(false)), remaining(None));

            let cf_sat = if !touches_node && cf_peak > 0.0 {
                p.dynamical_saturation_score
            } else {
                let simulated_sat = (cf_peak.min(1.5) / 1.5 * 0.55
                    + (remaining_absent as f64 * 0.14).min(0.30)
                    + (remaining_uncertain as f64 * 0.08).min(0.16))
                .clamp(0.0, 1.0);
                if touches_node {
                    simulated_sat
                        .min(p.dynamical_saturation_score * 0.65)
                        .max(p.dynamical_saturation_score * 0.05)
                } else {
                    simulated_sat.min(p.dynamical_saturation_score)
                }
            };

            let cf_risk = cf_sat * p.hot_binding.calibrated_confidence.max(0.15);
            if cf_risk + 1e-4 < base_risk {
                severed_ids.insert(p.prediction_id.clone());
            }
            total_cf_risk += cf_risk;
        }

        (total_cf_risk, severed_ids, uncertain_resolved)
    }
}

/// Pearl Rung-2 `do(enable_guard = true)` Counterfactual ITE & Greedy K-Cut (`k = 1..=3`)
/// defensive coverage optimizer over Azure deployed resources.
#[must_use]
pub fn compute_azure_counterfactual_coverage_plan(
    snapshot: &SubscriptionSecuritySnapshot,
    predictions: &[AzureUnknownVulnPredictionContract],
    guard_map: &BTreeMap<String, Option<bool>>,
) -> (
    Vec<AzureCausalCoverageActionContract>,
    Vec<AzureMinCutCoverageBundleContract>,
) {
    let active: Vec<&AzureUnknownVulnPredictionContract> = predictions
        .iter()
        .filter(|p| !p.probe_falsified && !p.suppressed_by_negative_conformance)
        .collect();
    if active.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let factual_risk = compute_total_subscription_risk(predictions).max(1e-6);
    let dynamical_edges = build_dynamical_security_edges(snapshot);
    let node_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();

    let mut candidate_guards: BTreeSet<String> = BTreeSet::new();
    for p in &active {
        for g in &p.uncertain_guards {
            candidate_guards.insert(g.clone());
        }
        candidate_guards.extend(
            guards_of(&p.target_resource_id, guard_map).filter(|(_, v)| *v != Some(true)).map(|(k, _)| k.clone()),
        );
    }

    let trials = GuardTrials::new(snapshot, &dynamical_edges, &active, guard_map);
    let mut actions: Vec<(AzureCausalCoverageActionContract, BTreeSet<String>)> = Vec::new();

    for guard_pred in &candidate_guards {
        let target_res = guard_pred.split("::").next().unwrap_or("").to_string();
        let res_kind = node_by_id
            .get(target_res.as_str())
            .map_or("azure_resource", |n| node_kind_slug(n.kind));

        let (counterfactual_risk, severed_ids, uncertain_resolved) =
            trials.risk_with(std::slice::from_ref(guard_pred));

        if severed_ids.is_empty() {
            continue;
        }
        let ite = (factual_risk - counterfactual_risk).max(0.0);
        let pct = ((ite / factual_risk) * 100.0).clamp(0.0, 100.0);
        let action_type = action_type_for_guard(guard_pred);
        let action_id = format!(
            "az-cov-{}",
            compute_hot_canonical_digest_hex(&[("guard", guard_pred), ("act", action_type)])
        );

        actions.push((
            AzureCausalCoverageActionContract {
                action_id,
                action_type_id: action_type.to_string(),
                guard_predicate: guard_pred.clone(),
                target_resource_id: target_res.clone(),
                target_resource_kind: res_kind.to_string(),
                summary_ko: format!(
                    "Pearl Rung-2 do({guard_pred}=true) 동역학 재시뮬레이션: `{target_res}` 연관 미지 취약점 {}건 차단 (위험 {:.1}% 감축)",
                    severed_ids.len(),
                    pct
                ),
                predictions_severed: severed_ids.len(),
                factual_subscription_risk: round4(factual_risk),
                counterfactual_subscription_risk: round4(counterfactual_risk),
                risk_reduction_ite: round4(ite),
                risk_reduction_pct: round4(pct),
                uncertain_edges_resolved: uncertain_resolved,
                is_min_cut_candidate: false,
                requires_hil_approval: true,
                execution_authority: false,
            },
            severed_ids,
        ));
    }

    actions.sort_by(|a, b| {
        b.0.risk_reduction_ite
            .total_cmp(&a.0.risk_reduction_ite)
            .then_with(|| b.0.predictions_severed.cmp(&a.0.predictions_severed))
            .then_with(|| a.0.action_id.cmp(&b.0.action_id))
    });
    if let Some((top, _)) = actions.first_mut() {
        top.is_min_cut_candidate = true;
    }

    let mut bundles = Vec::new();
    let max_k = actions.len().min(3);
    for k in 1..=max_k {
        let mut chosen_indices: Vec<usize> = Vec::with_capacity(k);
        let mut covered_preds: BTreeSet<String> = BTreeSet::new();

        for _ in 0..k {
            let mut best_idx: Option<usize> = None;
            let mut best_gain = 0_usize;
            for (idx, (_, sev_set)) in actions.iter().enumerate() {
                if chosen_indices.contains(&idx) {
                    continue;
                }
                let marginal = sev_set.difference(&covered_preds).count();
                if marginal > best_gain || (best_idx.is_none() && marginal == best_gain) {
                    best_gain = marginal;
                    best_idx = Some(idx);
                }
            }
            if let Some(bi) = best_idx {
                chosen_indices.push(bi);
                covered_preds.extend(actions[bi].1.iter().cloned());
            } else {
                break;
            }
        }

        let bundle_guards: Vec<String> = chosen_indices
            .iter()
            .map(|&i| actions[i].0.guard_predicate.clone())
            .collect();
        let (cf_risk, joint_severed, _) = trials.risk_with(&bundle_guards);
        let comb_ite = (factual_risk - cf_risk).max(0.0);
        let comb_pct = ((comb_ite / factual_risk) * 100.0).clamp(0.0, 100.0);

        bundles.push(AzureMinCutCoverageBundleContract {
            k: chosen_indices.len(),
            action_ids: chosen_indices
                .iter()
                .map(|&i| actions[i].0.action_id.clone())
                .collect(),
            guard_predicates: bundle_guards,
            target_resources: chosen_indices
                .iter()
                .map(|&i| actions[i].0.target_resource_id.clone())
                .collect(),
            total_predictions_severed: joint_severed.len(),
            total_predictions: active.len(),
            combined_risk_reduction_ite: round4(comb_ite),
            combined_risk_reduction_pct: round4(comb_pct),
            execution_authority: false,
        });
    }

    let final_actions: Vec<AzureCausalCoverageActionContract> =
        actions.into_iter().map(|(a, _)| a).collect();
    (final_actions, bundles)
}

