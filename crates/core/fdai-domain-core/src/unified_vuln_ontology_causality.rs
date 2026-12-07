//! Unified Multi-Layer Security Ontology Distillation & Pearl Rung-3 Causal Inference.
//!
//! Bridges the 7-stage code-security pipeline (`ProofCarryingFindingContract` + patch clusters +
//! proven PoCs) and sub-session multi-layer vulnerability signals (TAC multi-hop IAM, KAIROS
//! provenance drift, CI/CD taint flow, and container image symbol reachability) into:
//! 1. Canonical `UnifiedSecurityOntologyEntityContract` entities + `DistilledCausalEdge` relations
//! 2. A flow-conserving Pearl Rung-3 `CausalGraph` DAG with per-hop `unless` inhibitors
//!    (`lsp_refuted_fp`, `PackageLoadedSymbolUnused`) and counterfactual `do()` intervention ranking.
//!
//! Constitutional invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0`.
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::code_security_hot::UnifiedSecurityOntologyEntityContract;
use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, TraversalBudget,
    TruncatedBudgetReceipt,
};

use crate::causal_ontology::CausalGraph;
use crate::cloud_tac_multihop::TacMultihopReport;
use crate::higher_order_monitor::compute_hot_canonical_digest_hex;
use crate::provenance_anomaly::ProvenanceAnomalyReport;
use crate::security_pipeline_orchestrator::IntegratedSecurityPipelineReport;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CicdTaintEdgeHint {
    pub workflow_id: String,
    pub trigger_source: String,
    pub sink_step: String,
    pub cwe_id: String,
    pub target_artifact: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSymbolReachabilityClass {
    SymbolReachable,
    PackageLoadedSymbolUnused,
    InstalledUnused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageSymbolReachabilityHint {
    pub image_digest: String,
    pub cve_id: String,
    pub package_name: String,
    pub symbol_name: String,
    pub workload_target: String,
    pub reachability: ImageSymbolReachabilityClass,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProvenPocHint {
    pub finding_id: String,
    pub cwe_id: String,
    pub target_symbol: String,
    pub sanitizer_kind: String,
    pub dynamically_proven: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShadowAiAgentAbuseHint {
    pub account_id: String,
    pub actor_id: String,
    pub model_deployments_count: usize,
    pub usage_z_score: f64,
    pub is_malicious_pattern: bool,
    pub local_auth_enabled: bool,
    pub public_exposed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CloudAnomalyAbuseHint {
    pub anomaly_axis: String,
    pub invariant_id: String,
    pub actor_id: String,
    pub target_resource_id: String,
    pub usage_z_score: f64,
    pub estimated_hourly_cost_cents: u64,
    pub mitre_technique: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnifiedVulnLayerEvidence {
    pub pipeline_proofs: Vec<ProofCarryingFindingContract>,
    pub proven_pocs: Vec<ProvenPocHint>,
    pub tac_multihop: Option<TacMultihopReport>,
    pub provenance_drift: Option<ProvenanceAnomalyReport>,
    pub cicd_taint_edges: Vec<CicdTaintEdgeHint>,
    pub image_symbol_hints: Vec<ImageSymbolReachabilityHint>,
    pub shadow_ai_hints: Vec<ShadowAiAgentAbuseHint>,
    pub cloud_anomaly_hints: Vec<CloudAnomalyAbuseHint>,
    pub crown_jewel_node: String,
}

impl UnifiedVulnLayerEvidence {
    #[must_use]
    pub fn from_pipeline_report(
        report: &IntegratedSecurityPipelineReport,
        crown_jewel_node: impl Into<String>,
    ) -> Self {
        Self {
            pipeline_proofs: report.proof_contracts.clone(),
            crown_jewel_node: crown_jewel_node.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DistilledCausalEdge {
    pub edge_id: String,
    pub layer: String,
    pub from_node: String,
    pub to_node: String,
    pub relation: String,
    pub weight: f64,
    pub unless_inhibitor: Option<String>,
    pub inhibitor_proven_active: Option<bool>,
    pub confirmed_by_proof: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MultilayerOntologyDistillationReport {
    pub entities: Vec<UnifiedSecurityOntologyEntityContract>,
    pub causal_edges: Vec<DistilledCausalEdge>,
    pub crown_jewel_node: String,
    pub layers_present: Vec<String>,
    pub budget_receipt: TruncatedBudgetReceipt,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MultilayerCausalIntervention {
    pub target_node: String,
    pub layer: String,
    pub action_kind: String,
    pub factual_risk: f64,
    pub counterfactual_risk: f64,
    pub individual_treatment_effect: f64,
    pub risk_reduction_pct: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MultilayerCausalRung3Report {
    pub crown_jewel_node: String,
    pub baseline_risk: f64,
    pub nodes_projected: usize,
    pub edges_projected: usize,
    pub inhibited_edges_count: usize,
    pub ranked_interventions: Vec<MultilayerCausalIntervention>,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

fn push_entity(
    out: &mut BTreeMap<String, UnifiedSecurityOntologyEntityContract>,
    kind: &str,
    canonical_key: String,
    cwe_id: Option<&str>,
    cve_id: Option<&str>,
    anchor: &str,
) {
    let entry = out.entry(canonical_key.clone()).or_insert_with(|| {
        UnifiedSecurityOntologyEntityContract {
            entity_id: format!(
                "umlo-{}",
                compute_hot_canonical_digest_hex(&[("k", &canonical_key)])
            ),
            entity_kind: String::from(kind),
            canonical_key,
            cwe_ids: Vec::new(),
            cve_ids: Vec::new(),
            purls: Vec::new(),
            image_digests: Vec::new(),
            anchored_resources: Vec::new(),
            msrc_exploited: false,
            execution_authority: false,
        }
    });
    if let Some(cwe) = cwe_id {
        if !cwe.is_empty() && !entry.cwe_ids.iter().any(|x| x == cwe) {
            entry.cwe_ids.push(String::from(cwe));
        }
    }
    if let Some(cve) = cve_id {
        if !cve.is_empty() && !entry.cve_ids.iter().any(|x| x == cve) {
            entry.cve_ids.push(String::from(cve));
        }
    }
    if !anchor.is_empty() && !entry.anchored_resources.iter().any(|x| x == anchor) {
        entry.anchored_resources.push(String::from(anchor));
    }
}

/// Distills 7-stage code-security proof contracts + sub-session multi-layer evidence
/// (TAC multi-hop IAM, KAIROS provenance drift, CI/CD taint, image symbol reachability,
/// and proven PoCs) into canonical ontology entities and scoped causal edges.
#[must_use]
pub fn distill_multilayer_vuln_to_ontology(
    evidence: &UnifiedVulnLayerEvidence,
    budget: TraversalBudget,
) -> MultilayerOntologyDistillationReport {
    let cj = if evidence.crown_jewel_node.trim().is_empty() {
        String::from("crown_jewel::prod_secret_store")
    } else {
        evidence.crown_jewel_node.clone()
    };

    let mut entity_map: BTreeMap<String, UnifiedSecurityOntologyEntityContract> = BTreeMap::new();
    let mut edges: Vec<DistilledCausalEdge> = Vec::new();
    let mut layers: BTreeSet<String> = BTreeSet::new();

    let proven_lookup: BTreeMap<&str, &ProvenPocHint> = evidence
        .proven_pocs
        .iter()
        .map(|p| (p.finding_id.as_str(), p))
        .collect();

    for pf in &evidence.pipeline_proofs {
        layers.insert(String::from("code_7stage"));
        let node = format!("patch_cluster::{}", pf.finding_id);
        let poc_proven = proven_lookup
            .get(pf.finding_id.as_str())
            .is_some_and(|p| p.dynamically_proven);
        let kind = if poc_proven { "ProvenPoc" } else { "PatchCluster" };
        push_entity(
            &mut entity_map,
            kind,
            format!("cluster:{}:{}", pf.finding_id, pf.target_resource_id),
            Some(&pf.cwe_id),
            None,
            &pf.target_resource_id,
        );
        let weight = if poc_proven {
            0.95
        } else {
            pf.confidence_score.clamp(0.20, 0.85)
        };
        let to_node = if let Some(img) = evidence.image_symbol_hints.first() {
            format!("image_symbol::{}::{}", img.package_name, img.symbol_name)
        } else {
            cj.clone()
        };
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-code-{}", pf.finding_id),
            layer: String::from("code_7stage"),
            from_node: node,
            to_node,
            relation: String::from("patch_cluster_exposes"),
            weight,
            unless_inhibitor: None,
            inhibitor_proven_active: None,
            confirmed_by_proof: pf.t0_t1_verified || poc_proven,
        });
    }

    for poc in &evidence.proven_pocs {
        layers.insert(String::from("stage5_prove"));
        push_entity(
            &mut entity_map,
            "ProvenPoc",
            format!("poc:{}:{}", poc.finding_id, poc.target_symbol),
            Some(&poc.cwe_id),
            None,
            &poc.target_symbol,
        );
    }

    for ci in &evidence.cicd_taint_edges {
        layers.insert(String::from("cicd_taint"));
        let from_n = format!("cicd_step::{}::{}", ci.workflow_id, ci.sink_step);
        let to_n = if ci.target_artifact.is_empty() {
            cj.clone()
        } else {
            format!("artifact::{}", ci.target_artifact)
        };
        push_entity(
            &mut entity_map,
            "CicdTaintEdge",
            format!("cicd:{}:{}", ci.workflow_id, ci.sink_step),
            Some(&ci.cwe_id),
            None,
            &ci.target_artifact,
        );
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-cicd-{}", ci.workflow_id),
            layer: String::from("cicd_taint"),
            from_node: from_n,
            to_node: to_n.clone(),
            relation: String::from("cicd_taints_artifact"),
            weight: 0.78,
            unless_inhibitor: None,
            inhibitor_proven_active: None,
            confirmed_by_proof: true,
        });
        if to_n != cj {
            edges.push(DistilledCausalEdge {
                edge_id: format!("e-art-{}", ci.workflow_id),
                layer: String::from("cicd_taint"),
                from_node: to_n,
                to_node: cj.clone(),
                relation: String::from("artifact_deploys_to"),
                weight: 0.70,
                unless_inhibitor: None,
                inhibitor_proven_active: None,
                confirmed_by_proof: true,
            });
        }
    }

    for img in &evidence.image_symbol_hints {
        layers.insert(String::from("image_symbol"));
        let from_n = format!("image_symbol::{}::{}", img.package_name, img.symbol_name);
        let to_n = if img.workload_target.is_empty() {
            cj.clone()
        } else {
            img.workload_target.clone()
        };
        push_entity(
            &mut entity_map,
            "ImageSymbolReachability",
            format!("imgsym:{}:{}:{}", img.image_digest, img.cve_id, img.symbol_name),
            None,
            Some(&img.cve_id),
            &to_n,
        );
        let (weight, inh_tag, inh_active, confirmed) = match img.reachability {
            ImageSymbolReachabilityClass::SymbolReachable => (0.90, None, None, true),
            ImageSymbolReachabilityClass::PackageLoadedSymbolUnused => (
                0.45,
                Some(format!("sym_unused::{}::{}", img.package_name, img.symbol_name)),
                Some(true),
                false,
            ),
            ImageSymbolReachabilityClass::InstalledUnused => (
                0.20,
                Some(format!("pkg_unused::{}", img.package_name)),
                Some(true),
                false,
            ),
        };
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-img-{}-{}", img.cve_id, img.symbol_name),
            layer: String::from("image_symbol"),
            from_node: from_n,
            to_node: to_n.clone(),
            relation: String::from("image_symbol_reaches_workload"),
            weight,
            unless_inhibitor: inh_tag,
            inhibitor_proven_active: inh_active,
            confirmed_by_proof: confirmed,
        });
        if to_n != cj {
            edges.push(DistilledCausalEdge {
                edge_id: format!("e-wk-{}", img.cve_id),
                layer: String::from("image_symbol"),
                from_node: to_n,
                to_node: cj.clone(),
                relation: String::from("workload_accesses_crown_jewel"),
                weight: 0.80,
                unless_inhibitor: None,
                inhibitor_proven_active: None,
                confirmed_by_proof: confirmed,
            });
        }
    }

    if let Some(tac) = &evidence.tac_multihop {
        layers.insert(String::from("cloud_tac_iam"));
        for (c_idx, chain) in tac.discovered_chains.iter().enumerate() {
            for win in chain.windows(2) {
                let src = format!("iam::{}", win[0]);
                let dst = format!("iam::{}", win[1]);
                push_entity(
                    &mut entity_map,
                    "TacIamHop",
                    format!("tac:{}:{}", win[0], win[1]),
                    Some("CWE-269"),
                    None,
                    &win[1],
                );
                edges.push(DistilledCausalEdge {
                    edge_id: format!("e-tac-{c_idx}-{}-{}", win[0], win[1]),
                    layer: String::from("cloud_tac_iam"),
                    from_node: src,
                    to_node: dst,
                    relation: String::from("tac_iam_escalates"),
                    weight: 0.85,
                    unless_inhibitor: None,
                    inhibitor_proven_active: None,
                    confirmed_by_proof: true,
                });
            }
            if let Some(last) = chain.last() {
                edges.push(DistilledCausalEdge {
                    edge_id: format!("e-tac-cj-{c_idx}-{last}"),
                    layer: String::from("cloud_tac_iam"),
                    from_node: format!("iam::{last}"),
                    to_node: cj.clone(),
                    relation: String::from("iam_reaches_crown_jewel"),
                    weight: 0.90,
                    unless_inhibitor: None,
                    inhibitor_proven_active: None,
                    confirmed_by_proof: true,
                });
            }
        }
    }

    if let Some(prov) = &evidence.provenance_drift {
        if prov.anomaly_detected {
            layers.insert(String::from("runtime_provenance"));
            let subj = if prov.root_cause_subject.is_empty() {
                String::from("prov::unknown_subject")
            } else {
                format!("prov::{}", prov.root_cause_subject)
            };
            push_entity(
                &mut entity_map,
                "ProvenanceDriftEdge",
                format!("prov:{}", prov.root_cause_subject),
                Some("CWE-284"),
                None,
                &cj,
            );
            edges.push(DistilledCausalEdge {
                edge_id: format!("e-prov-{}", prov.root_cause_subject),
                layer: String::from("runtime_provenance"),
                from_node: subj,
                to_node: cj.clone(),
                relation: String::from("provenance_drift_threatens"),
                weight: prov.structural_anomaly_score.clamp(0.25, 0.95),
                unless_inhibitor: None,
                inhibitor_proven_active: None,
                confirmed_by_proof: true,
            });
        }
    }

    for sai in &evidence.shadow_ai_hints {
        layers.insert(String::from("shadow_ai_agent"));
        let actor_n = format!("agent_principal::{}", sai.actor_id);
        let aoai_n = format!("aoai_account::{}", sai.account_id);
        push_entity(
            &mut entity_map,
            "ShadowAiDeployment",
            format!("shadowai:{}:{}", sai.actor_id, sai.account_id),
            Some("CWE-284"),
            None,
            &sai.account_id,
        );
        push_entity(
            &mut entity_map,
            "LlmUsageBurst",
            format!("llmburst:{}:{:.1}", sai.account_id, sai.usage_z_score),
            Some("CWE-400"),
            None,
            &cj,
        );
        let w_prov = if sai.model_deployments_count >= 3 || sai.public_exposed || sai.local_auth_enabled {
            0.92
        } else {
            0.78
        };
        let w_burst = (sai.usage_z_score / 5.0).clamp(0.45, 0.96);
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-sai-prov-{}-{}", sai.actor_id, sai.account_id),
            layer: String::from("shadow_ai_agent"),
            from_node: actor_n,
            to_node: aoai_n.clone(),
            relation: String::from("agent_provisions_shadow_aoai"),
            weight: w_prov,
            unless_inhibitor: None,
            inhibitor_proven_active: None,
            confirmed_by_proof: true,
        });
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-sai-burst-{}", sai.account_id),
            layer: String::from("shadow_ai_agent"),
            from_node: aoai_n,
            to_node: cj.clone(),
            relation: if sai.is_malicious_pattern {
                String::from("malicious_agent_aoai_abuse")
            } else {
                String::from("runaway_agent_llm_spend_burst")
            },
            weight: w_burst,
            unless_inhibitor: None,
            inhibitor_proven_active: None,
            confirmed_by_proof: true,
        });
    }

    for ca in &evidence.cloud_anomaly_hints {
        let layer_name = format!("cloud_anomaly_{}", ca.anomaly_axis);
        layers.insert(layer_name.clone());
        let actor_n = format!("agent_principal::{}", ca.actor_id);
        let prefix = match ca.anomaly_axis.as_str() {
            "cost_velocity" => "cost_resource",
            "stealth_persistence" => "stealth_persistence",
            "governance_bypass" => "governance_bypass",
            "agent_recursion" => "agent_budget",
            "breakout_phase_transition" => "breakout_principal",
            "agentic_ransomware" => "ransomware_vault",
            "polymorphic_drift" => "polymorphic_workload",
            "tainted_two_hop_exfil" => "tainted_session",
            _ => "cost_resource",
        };
        let target_n = format!("{prefix}::{}", ca.target_resource_id);
        push_entity(
            &mut entity_map,
            "CloudZeroDayAnomaly",
            format!("cloudanom:{}:{}:{}", ca.invariant_id, ca.actor_id, ca.target_resource_id),
            Some("CWE-400"),
            None,
            &ca.target_resource_id,
        );
        let cost_weight = if ca.estimated_hourly_cost_cents >= 100_000 {
            0.94
        } else if ca.estimated_hourly_cost_cents >= 25_000 {
            0.86
        } else {
            0.82
        };
        let impact_weight = if ca.usage_z_score > 0.0 {
            (ca.usage_z_score / 5.0).clamp(0.55, 0.96)
        } else {
            cost_weight
        };
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-ca-act-{}-{}", ca.invariant_id, ca.target_resource_id),
            layer: layer_name.clone(),
            from_node: actor_n,
            to_node: target_n.clone(),
            relation: format!("{}_triggers_{}", ca.invariant_id, ca.anomaly_axis),
            weight: cost_weight,
            unless_inhibitor: None,
            inhibitor_proven_active: None,
            confirmed_by_proof: true,
        });
        edges.push(DistilledCausalEdge {
            edge_id: format!("e-ca-imp-{}-{}", ca.invariant_id, ca.target_resource_id),
            layer: layer_name,
            from_node: target_n,
            to_node: cj.clone(),
            relation: format!("{}_impacts_budget_or_sovereignty", ca.mitre_technique),
            weight: impact_weight,
            unless_inhibitor: None,
            inhibitor_proven_active: None,
            confirmed_by_proof: true,
        });
    }

    let raw_edge_count = edges.len();
    let max_edges = budget.max_nodes.max(1);
    let truncated_edges = raw_edge_count.saturating_sub(max_edges);
    if raw_edge_count > max_edges {
        edges.truncate(max_edges);
    }
    let receipt = evaluate_traversal_budget(
        budget,
        1,
        entity_map.len(),
        edges.len(),
        truncated_edges,
    );

    MultilayerOntologyDistillationReport {
        entities: entity_map.into_values().collect(),
        causal_edges: edges,
        crown_jewel_node: cj,
        layers_present: layers.into_iter().collect(),
        budget_receipt: receipt,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

/// Projects distilled multi-layer ontology edges into a flow-conserving Pearl Rung-3
/// `CausalGraph` DAG, honoring per-hop `unless` inhibitors (`PackageLoadedSymbolUnused`,
/// `InstalledUnused`) and ranking multi-layer `do(node = 0.0)` counterfactual interventions by ITE.
#[must_use]
pub fn evaluate_multilayer_distilled_causal_rung3(
    distilled: &MultilayerOntologyDistillationReport,
) -> MultilayerCausalRung3Report {
    let mut g = CausalGraph::default();
    let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    let mut incoming: BTreeSet<String> = BTreeSet::new();
    let mut all_nodes: BTreeSet<String> = BTreeSet::new();
    let mut node_layer: BTreeMap<String, String> = BTreeMap::new();
    let mut inhibited_count = 0_usize;

    for e in &distilled.causal_edges {
        all_nodes.insert(e.from_node.clone());
        all_nodes.insert(e.to_node.clone());
        incoming.insert(e.to_node.clone());
        node_layer
            .entry(e.from_node.clone())
            .or_insert_with(|| e.layer.clone());
        if let Some(inh) = &e.unless_inhibitor {
            inhibitors.insert(inh.clone(), e.inhibitor_proven_active);
            if e.inhibitor_proven_active == Some(true) {
                inhibited_count = inhibited_count.saturating_add(1);
            }
            g.add_edge(&e.from_node, &e.to_node, e.weight, &[inh.as_str()]);
        } else {
            g.add_edge(&e.from_node, &e.to_node, e.weight, &[]);
        }
    }

    if all_nodes.is_empty() || !all_nodes.contains(&distilled.crown_jewel_node) {
        return MultilayerCausalRung3Report {
            crown_jewel_node: distilled.crown_jewel_node.clone(),
            baseline_risk: 0.0,
            nodes_projected: all_nodes.len(),
            edges_projected: distilled.causal_edges.len(),
            inhibited_edges_count: inhibited_count,
            ranked_interventions: Vec::new(),
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        };
    }

    let mut observed: BTreeMap<String, f64> = BTreeMap::new();
    let Ok(order) = g.topological_order() else {
        return MultilayerCausalRung3Report {
            crown_jewel_node: distilled.crown_jewel_node.clone(),
            baseline_risk: 0.0,
            nodes_projected: all_nodes.len(),
            edges_projected: distilled.causal_edges.len(),
            inhibited_edges_count: inhibited_count,
            ranked_interventions: Vec::new(),
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        };
    };

    for node in &order {
        if !incoming.contains(node) {
            observed.insert(node.clone(), 1.0);
        } else {
            let mut sum = 0.0_f64;
            for e in distilled.causal_edges.iter().filter(|ed| &ed.to_node == node) {
                let blocked = e
                    .unless_inhibitor
                    .as_ref()
                    .is_some_and(|k| inhibitors.get(k) == Some(&Some(true)));
                if !blocked {
                    let pv = observed.get(&e.from_node).copied().unwrap_or(0.0);
                    sum += e.weight * pv;
                }
            }
            observed.insert(node.clone(), sum);
        }
    }

    let baseline_risk = observed
        .get(&distilled.crown_jewel_node)
        .copied()
        .unwrap_or(0.0);

    let mut ranked: Vec<MultilayerCausalIntervention> = Vec::new();
    for node in &order {
        if node == &distilled.crown_jewel_node {
            continue;
        }
        if let Ok(cf) = g.evaluate_counterfactual(
            &observed,
            node,
            0.0,
            &distilled.crown_jewel_node,
            &inhibitors,
        ) {
            let ite = (cf.factual_outcome - cf.counterfactual_outcome).max(0.0);
            let red_pct = if cf.factual_outcome > 1e-9 {
                ((ite / cf.factual_outcome) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let layer = node_layer
                .get(node)
                .cloned()
                .unwrap_or_else(|| String::from("unified"));
            let action_kind = if node.starts_with("patch_cluster::") {
                String::from("do(apply_patch_cluster)")
            } else if node.starts_with("iam::") {
                String::from("do(revoke_tac_iam_hop)")
            } else if node.starts_with("cicd_step::") {
                String::from("do(block_cicd_taint_step)")
            } else if node.starts_with("image_symbol::") {
                String::from("do(rebuild_image_strip_symbol)")
            } else if node.starts_with("prov::") {
                String::from("do(isolate_provenance_subject)")
            } else if node.starts_with("agent_principal::") {
                String::from("do(revoke_agent_principal)")
            } else if node.starts_with("aoai_account::") {
                String::from("do(disable_unapproved_aoai_deployment)")
            } else if node.starts_with("cost_resource::") {
                String::from("do(cap_cost_velocity_and_sku)")
            } else if node.starts_with("stealth_persistence::") {
                String::from("do(revoke_stealth_persistence_credential)")
            } else if node.starts_with("governance_bypass::") {
                String::from("do(remove_unauthorized_policy_exemption_or_quota)")
            } else if node.starts_with("agent_budget::") {
                String::from("do(quarantine_runaway_agent_budget)")
            } else if node.starts_with("breakout_principal::") {
                String::from("do(isolate_breakout_principal_and_patch_cve)")
            } else if node.starts_with("ransomware_vault::") {
                String::from("do(freeze_backup_vault_and_revoke_principal)")
            } else if node.starts_with("polymorphic_workload::") {
                String::from("do(quarantine_polymorphic_workload_and_block_egress)")
            } else if node.starts_with("tainted_session::") {
                String::from("do(downgrade_tainted_agent_tools_and_revoke_egress)")
            } else {
                String::from("do(sever_causal_node)")
            };
            ranked.push(MultilayerCausalIntervention {
                target_node: node.clone(),
                layer,
                action_kind,
                factual_risk: cf.factual_outcome,
                counterfactual_risk: cf.counterfactual_outcome,
                individual_treatment_effect: ite,
                risk_reduction_pct: (red_pct * 100.0).round() / 100.0,
            });
        }
    }

    ranked.sort_by(|a, b| {
        b.individual_treatment_effect
            .total_cmp(&a.individual_treatment_effect)
            .then_with(|| a.target_node.cmp(&b.target_node))
    });

    MultilayerCausalRung3Report {
        crown_jewel_node: distilled.crown_jewel_node.clone(),
        baseline_risk,
        nodes_projected: all_nodes.len(),
        edges_projected: distilled.causal_edges.len(),
        inhibited_edges_count: inhibited_count,
        ranked_interventions: ranked,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_tac_multihop::TacEscalationCategory;
    use fdai_contracts::vuln_proof_contract::{ProofEvidenceGrade, VulnerabilityDomain};

    #[test]
    fn multilayer_distillation_and_rung3_causal_honors_symbol_unused_inhibitor_and_ranks_tac_code() {
        let ok_budget = evaluate_traversal_budget(TraversalBudget::new(8, 64, 32), 1, 1, 1, 0);
        let pf = ProofCarryingFindingContract::new_shadow_verified(
            "CL-IKE-1",
            VulnerabilityDomain::CodeSecurity,
            "CWE-415",
            "drivers/ike.c:42",
            "fdai.7stage.patch_cluster:cp-ike",
            "verified double-free cluster",
            None,
            ProofEvidenceGrade::DeterministicStaticProof,
            0.90,
            ok_budget.clone(),
        );
        let tac = TacMultihopReport {
            discovered_chains: vec![vec![String::from("mi-web"), String::from("role-kv-admin")]],
            categories_triggered: BTreeSet::from([TacEscalationCategory::AssumeRole]),
            budget_receipt: ok_budget.clone(),
            proof_contracts: Vec::new(),
        };
        let prov = ProvenanceAnomalyReport {
            anomaly_detected: true,
            structural_anomaly_score: 0.75,
            root_cause_subject: String::from("pod-api-7"),
            summary_attack_edges: vec![String::from("pod-api-7 -> kv-prod")],
            budget_receipt: ok_budget,
            proof_contracts: Vec::new(),
        };

        let ev_reachable = UnifiedVulnLayerEvidence {
            pipeline_proofs: vec![pf.clone()],
            proven_pocs: vec![ProvenPocHint {
                finding_id: String::from("CL-IKE-1"),
                cwe_id: String::from("CWE-415"),
                target_symbol: String::from("IkeReinject"),
                sanitizer_kind: String::from("ASan:double-free"),
                dynamically_proven: true,
            }],
            tac_multihop: Some(tac.clone()),
            provenance_drift: Some(prov),
            cicd_taint_edges: vec![CicdTaintEdgeHint {
                workflow_id: String::from("deploy.yml"),
                trigger_source: String::from("pull_request_target"),
                sink_step: String::from("helm_push"),
                cwe_id: String::from("CWE-94"),
                target_artifact: String::from("img-prod"),
            }],
            image_symbol_hints: vec![ImageSymbolReachabilityHint {
                image_digest: String::from("sha256:abc"),
                cve_id: String::from("CVE-2026-0001"),
                package_name: String::from("libxml2"),
                symbol_name: String::from("xmlParseDoc"),
                workload_target: String::from("wk::api"),
                reachability: ImageSymbolReachabilityClass::SymbolReachable,
            }],
            shadow_ai_hints: Vec::new(),
            cloud_anomaly_hints: Vec::new(),
            crown_jewel_node: String::from("cj::prod_kv"),
        };

        let dist = distill_multilayer_vuln_to_ontology(&ev_reachable, TraversalBudget::new(8, 128, 64));
        assert!(dist.layers_present.len() >= 5);
        assert!(dist.entities.iter().any(|e| e.entity_kind == "ProvenPoc"));
        assert!(dist.entities.iter().any(|e| e.entity_kind == "TacIamHop"));
        assert!(dist.entities.iter().any(|e| e.entity_kind == "CicdTaintEdge"));
        assert!(dist.entities.iter().any(|e| e.entity_kind == "ImageSymbolReachability"));
        assert!(!dist.execution_authority && dist.self_reward == 0.0);

        let rung3 = evaluate_multilayer_distilled_causal_rung3(&dist);
        assert!(rung3.baseline_risk > 1.5);
        assert_eq!(rung3.inhibited_edges_count, 0);
        assert!(!rung3.ranked_interventions.is_empty());
        assert!(rung3.ranked_interventions[0].individual_treatment_effect > 0.0);

        let ev_unused = UnifiedVulnLayerEvidence {
            pipeline_proofs: vec![pf],
            tac_multihop: Some(tac),
            image_symbol_hints: vec![ImageSymbolReachabilityHint {
                image_digest: String::from("sha256:abc"),
                cve_id: String::from("CVE-2026-0001"),
                package_name: String::from("libxml2"),
                symbol_name: String::from("xmlParseDoc"),
                workload_target: String::from("wk::api"),
                reachability: ImageSymbolReachabilityClass::PackageLoadedSymbolUnused,
            }],
            crown_jewel_node: String::from("cj::prod_kv"),
            ..UnifiedVulnLayerEvidence::default()
        };
        let dist_u = distill_multilayer_vuln_to_ontology(&ev_unused, TraversalBudget::new(8, 128, 64));
        let rung3_u = evaluate_multilayer_distilled_causal_rung3(&dist_u);
        assert_eq!(rung3_u.inhibited_edges_count, 1);
        assert!(rung3_u.baseline_risk < rung3.baseline_risk);
        assert!(rung3_u.baseline_risk > 0.5, "unrelated TAC IAM chain must remain active");

        // Verify Shadow-AI + Runaway/Malicious Agent distillation & Pearl Rung-3 counterfactual actions
        let ev_sai = UnifiedVulnLayerEvidence {
            shadow_ai_hints: vec![ShadowAiAgentAbuseHint {
                account_id: String::from("aoai-shadow-9"),
                actor_id: String::from("spn-rogue-agent"),
                model_deployments_count: 4,
                usage_z_score: 5.1,
                is_malicious_pattern: true,
                local_auth_enabled: true,
                public_exposed: true,
            }],
            crown_jewel_node: String::from("cj::tenant_budget_and_data"),
            ..UnifiedVulnLayerEvidence::default()
        };
        let dist_sai = distill_multilayer_vuln_to_ontology(&ev_sai, TraversalBudget::new(8, 64, 32));
        assert!(dist_sai.entities.iter().any(|e| e.entity_kind == "ShadowAiDeployment"));
        assert!(dist_sai.entities.iter().any(|e| e.entity_kind == "LlmUsageBurst"));
        let rung3_sai = evaluate_multilayer_distilled_causal_rung3(&dist_sai);
        assert!(rung3_sai.baseline_risk > 0.7);
        assert!(rung3_sai
            .ranked_interventions
            .iter()
            .any(|r| r.action_kind == "do(revoke_agent_principal)" && r.risk_reduction_pct >= 99.0));
        assert!(rung3_sai
            .ranked_interventions
            .iter()
            .any(|r| r.action_kind == "do(disable_unapproved_aoai_deployment)" && r.risk_reduction_pct >= 99.0));

        // Verify generalized CloudAnomalyAbuseHint (INV-07..11) Pearl Rung-3 counterfactual actions
        let ev_ca = UnifiedVulnLayerEvidence {
            cloud_anomaly_hints: vec![
                CloudAnomalyAbuseHint {
                    anomaly_axis: String::from("cost_velocity"),
                    invariant_id: String::from("INV-07"),
                    actor_id: String::from("spn-gpu-miner"),
                    target_resource_id: String::from("vm-h100-99"),
                    usage_z_score: 4.8,
                    estimated_hourly_cost_cents: 980_000,
                    mitre_technique: String::from("T1496"),
                },
                CloudAnomalyAbuseHint {
                    anomaly_axis: String::from("governance_bypass"),
                    invariant_id: String::from("INV-10"),
                    actor_id: String::from("spn-gpu-miner"),
                    target_resource_id: String::from("exemption-prod-01"),
                    usage_z_score: 0.0,
                    estimated_hourly_cost_cents: 0,
                    mitre_technique: String::from("T1562.001"),
                },
            ],
            crown_jewel_node: String::from("cj::tenant_budget_and_data"),
            ..UnifiedVulnLayerEvidence::default()
        };
        let dist_ca = distill_multilayer_vuln_to_ontology(&ev_ca, TraversalBudget::new(8, 64, 32));
        let rung3_ca = evaluate_multilayer_distilled_causal_rung3(&dist_ca);
        assert!(rung3_ca.baseline_risk > 1.0);
        assert!(rung3_ca
            .ranked_interventions
            .iter()
            .any(|r| r.action_kind == "do(cap_cost_velocity_and_sku)"));
        assert!(rung3_ca
            .ranked_interventions
            .iter()
            .any(|r| r.action_kind == "do(remove_unauthorized_policy_exemption_or_quota)"));
    }
}
