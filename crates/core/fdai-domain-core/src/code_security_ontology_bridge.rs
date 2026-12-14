//! Higher-Order Security Ontology Bridge: N-ary Attack Hyperedges, Noisy-OR Multi-Path Risk,
//! Pearl Rung-3 Abduction-Action-Prediction Counterfactual Min-Cut, Azure Shield Projection,
//! Read-Only Probe Planning, Unified Security Entity Distillation, Policy/HIL Gating, and
//! Deterministic Ground-Truth Evaluation Benchmark.
//!
//! Constitutional invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0`.
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::azure_resource_hot_causal::{
    AzureReadOnlyProbeKind, AzureReadOnlyProbePlanContract,
};
use fdai_contracts::code_security_hot::{
    AttackPreconditionHyperedgeContract, ChainedAttackPathContract,
    CodeSecurityPolicyGateVerdictContract, CounterfactualRemediationContract,
    CrownJewelDnfRiskContract, HyperedgePreconditionContract, JointCounterfactualBundleContract,
    PreconditionAttributionContract, UnifiedSecurityOntologyEntityContract,
};
use fdai_contracts::subscription_security::{
    SecurityNodeKind, SecurityRelation, SubscriptionSecuritySnapshot,
};

use crate::causal_ontology::CausalGraph;
use crate::code_security_hot_ontology::{
    compute_adjudication_brier_ema, discover_chained_attack_paths_with_calibration,
    AdjudicationOutcomeSignal, HotOntologySecurityReport, OntologySecurityEdge,
    OntologySecurityNode, SecurityFindingSignal,
};
use crate::higher_order_monitor::{clamp01_finite, compute_hot_canonical_digest_hex, round4};

#[must_use]
pub fn is_attack_relevant_relation(relation_type: &str) -> bool {
    let low = relation_type.trim().to_ascii_lowercase();
    if low.is_empty()
        || matches!(
            low.as_str(),
            "contains"
                | "contained_in"
                | "in_resource_group"
                | "resource_group_contains"
                | "owned_by"
                | "monitored_by"
                | "tagged_with"
                | "billed_to"
                | "belongs_to_subscription"
                | "environment_contains_resource"
        )
    {
        return false;
    }
    low.contains("deploy")
        || low.contains("run")
        || low.contains("image")
        || low.contains("ident")
        || low.contains("role")
        || low.contains("rbac")
        || low.contains("secret")
        || low.contains("keyvault")
        || low.contains("access")
        || low.contains("read")
        || low.contains("write")
        || low.contains("delete")
        || low.contains("purge")
        || low.contains("route")
        || low.contains("connect")
        || low.contains("call")
        || low.contains("depend")
        || low.contains("expos")
        || low.contains("egress")
        || low.contains("ingress")
        || low.contains("share")
        || low.contains("target")
        || low.contains("enable")
        || low.contains("cause")
        || low.contains("mutate")
        || low.contains("bind")
        || low.contains("mount")
        || low.contains("exec")
        || low.contains("assume")
        || low.contains("trust")
        || low.contains("network")
}

#[must_use]
pub fn is_non_workload_scope_type(resource_type: &str, resource_id: &str) -> bool {
    let rlow = resource_type.trim().to_ascii_lowercase();
    let idlow = resource_id.trim().to_ascii_lowercase();
    rlow == "resourcegroup"
        || rlow == "resource_group"
        || rlow.contains("microsoft.resources/resourcegroups")
        || rlow.contains("microsoft.resources/subscriptions")
        || rlow == "subscription"
        || rlow.contains("microsoft.compute/images")
        || (idlow.contains("/resource-group/") && !idlow.contains("/providers/"))
}

#[must_use]
pub fn compute_noisy_or_risk(path_probs: &[f64]) -> f64 {
    if path_probs.is_empty() {
        return 0.0;
    }
    let mut survival = 1.0_f64;
    for &p in path_probs {
        survival *= 1.0 - clamp01_finite(p, 0.0);
    }
    round4(clamp01_finite(1.0 - survival, 0.0))
}

#[must_use]
pub fn build_attack_precondition_hyperedge(
    path_id: &str,
    sig: &SecurityFindingSignal,
    anchor: &OntologySecurityNode,
    crown_jewel_name: &str,
    inhibited_controls: &[String],
    uncertain_controls: &[String],
) -> AttackPreconditionHyperedgeContract {
    let exposure_state = if anchor.internet_exposed {
        "true"
    } else if anchor.waf_protected.is_none() {
        "unknown"
    } else {
        "false"
    };
    let reach_state = if sig.code_or_elf_reachable || sig.code_flow_steps >= 2 {
        "true"
    } else if sig.code_flow_steps == 1 {
        "unknown"
    } else {
        "false"
    };
    let causal_state = if sig.causal_verdict.eq_ignore_ascii_case("spurious_confounded") {
        "false"
    } else if sig.smt_verified
        || sig.causal_verdict.eq_ignore_ascii_case("verified_causal")
        || sig.is_kev
        || sig.causal_pn >= 0.80
    {
        "true"
    } else {
        "unknown"
    };
    let control_state = if !inhibited_controls.is_empty() {
        "false"
    } else if !uncertain_controls.is_empty() {
        "unknown"
    } else {
        "true"
    };
    let preconditions = vec![
        HyperedgePreconditionContract {
            kind: String::from("entry_exposure"),
            label: format!("workload_exposed:{}", anchor.name),
            state: String::from(exposure_state),
            evidence_ref: anchor.resource_id.clone(),
        },
        HyperedgePreconditionContract {
            kind: String::from("code_reachability"),
            label: format!("reachable_finding:{}", sig.finding_id),
            state: String::from(reach_state),
            evidence_ref: sig.rule_id.clone(),
        },
        HyperedgePreconditionContract {
            kind: String::from("causal_necessity"),
            label: format!("scm_verified:{}", sig.finding_id),
            state: String::from(causal_state),
            evidence_ref: if sig.chokepoint_id.is_empty() { sig.finding_id.clone() } else { sig.chokepoint_id.clone() },
        },
        HyperedgePreconditionContract {
            kind: String::from("control_uninhibited"),
            label: format!("unless_guards_absent:{}", anchor.name),
            state: String::from(control_state),
            evidence_ref: uncertain_controls.first().or_else(|| inhibited_controls.first()).cloned().unwrap_or_else(|| String::from("proven_unprotected")),
        },
        HyperedgePreconditionContract {
            kind: String::from("crown_jewel_reach"),
            label: format!("reaches_asset:{crown_jewel_name}"),
            state: String::from("true"),
            evidence_ref: crown_jewel_name.to_owned(),
        },
    ];

    let (mut unknown_cnt, mut falsified_cnt, mut conj_prob, mut upper_bound) = (0_usize, 0_usize, 1.0_f64, 1.0_f64);
    for pre in &preconditions {
        match pre.state.as_str() {
            "true" => { conj_prob *= 0.94; upper_bound *= 0.98; }
            "unknown" => { unknown_cnt += 1; conj_prob *= 0.65; upper_bound *= 0.95; }
            _ => { falsified_cnt += 1; conj_prob *= 0.15; upper_bound *= 0.25; }
        }
    }
    AttackPreconditionHyperedgeContract {
        hyperedge_id: format!("he-{}", compute_hot_canonical_digest_hex(&[("path", path_id), ("finding", &sig.finding_id)])),
        path_id: path_id.to_owned(),
        finding_id: sig.finding_id.clone(),
        preconditions,
        conjunctive_probability: round4(clamp01_finite(conj_prob, 0.0)),
        fail_closed_upper_bound: round4(clamp01_finite(upper_bound, 0.0)),
        unknown_preconditions_count: unknown_cnt,
        falsified_preconditions_count: falsified_cnt,
    }
}

/// Scopes a defensive control inhibitor (`waf:<node>`, `netpol:<src>`, or generic entry control)
/// strictly to the causal hop edge where that control physically acts, preventing over-inhibition
/// on shared downstream edges belonging to unrelated sibling attack paths.
fn inhibitor_applies_to_hop(
    inh: &str,
    hop_idx: usize,
    prev_raw_node: Option<&str>,
    curr_raw_node: &str,
) -> bool {
    let matches_node = |target: &str, node: &str| -> bool {
        if target.is_empty() {
            return true;
        }
        node.eq_ignore_ascii_case(target)
            || node
                .rsplit('/')
                .next()
                .is_some_and(|seg| seg.eq_ignore_ascii_case(target))
    };
    if let Some(target) = inh.strip_prefix("waf:") {
        return hop_idx == 0 && matches_node(target.trim(), curr_raw_node);
    }
    if let Some(target) = inh.strip_prefix("netpol:") {
        let t = target.trim();
        return prev_raw_node.is_some_and(|p| matches_node(t, p))
            || (hop_idx == 0 && matches_node(t, curr_raw_node));
    }
    hop_idx == 0
}

/// Flow-conserving Pearl Rung-3 Abduction-Action-Prediction counterfactual remediation planner.
#[must_use]
pub fn compute_counterfactual_remediation_plan_rung3(
    paths: &[ChainedAttackPathContract],
) -> Vec<CounterfactualRemediationContract> {
    if paths.is_empty() {
        return Vec::new();
    }
    let sink = "CROWN_JEWEL_RISK";
    let mut node_inflow: BTreeMap<String, f64> = BTreeMap::new();
    let mut edge_flow: BTreeMap<(String, String), (f64, BTreeSet<String>)> = BTreeMap::new();
    let mut candidate_nodes: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    let mut active_inh: BTreeMap<String, Option<bool>> = BTreeMap::new();
    let mut all_probs: Vec<f64> = Vec::with_capacity(paths.len());

    let mut factual_risk = 0.0_f64;
    for p in paths {
        let score = clamp01_finite(p.effective_exposure_score, 0.0);
        if score <= 0.0 {
            continue;
        }
        factual_risk += score;
        all_probs.push(score);
        let f_node = format!("finding:{}", p.finding_id);
        *node_inflow.entry(f_node.clone()).or_insert(0.0) += score;
        candidate_nodes
            .entry(f_node.clone())
            .or_insert_with(|| (String::from("patch_code_or_pkg"), BTreeSet::new()))
            .1
            .insert(p.path_id.clone());

        let mut prev = f_node;
        let mut prev_raw: Option<&str> = None;
        for (idx, nid) in p.node_chain.iter().enumerate() {
            let layered = format!("hop{idx}:{nid}");
            *node_inflow.entry(layered.clone()).or_insert(0.0) += score;
            let entry = edge_flow
                .entry((prev.clone(), layered.clone()))
                .or_insert_with(|| (0.0, BTreeSet::new()));
            entry.0 += score;
            for u in &p.uncertain_controls {
                active_inh.insert(u.clone(), None);
                if inhibitor_applies_to_hop(u, idx, prev_raw, nid) {
                    entry.1.insert(u.clone());
                }
            }
            let kind = if idx == 0 {
                "harden_workload_or_base_image"
            } else if idx + 1 == p.node_chain.len() {
                "restrict_crown_jewel_policy"
            } else {
                "narrow_identity_or_netpol"
            };
            candidate_nodes
                .entry(layered.clone())
                .or_insert_with(|| (kind.to_owned(), BTreeSet::new()))
                .1
                .insert(p.path_id.clone());
            prev = layered;
            prev_raw = Some(nid.as_str());
        }
        *node_inflow.entry(sink.to_owned()).or_insert(0.0) += score;
        edge_flow
            .entry((prev, sink.to_owned()))
            .or_insert_with(|| (0.0, BTreeSet::new()))
            .0 += score;
    }

    if !factual_risk.is_finite() || factual_risk <= 0.0 {
        return Vec::new();
    }

    let mut g = CausalGraph::default();
    for ((src, dst), (flow, inhs)) in &edge_flow {
        let src_total = node_inflow.get(src).copied().unwrap_or(1.0).max(1e-9);
        let weight = (*flow / src_total).clamp(0.0, 1.0);
        let refs: Vec<&str> = inhs.iter().map(String::as_str).collect();
        g.add_edge(src, dst, weight, &refs);
    }

    let noisy_or_factual = compute_noisy_or_risk(&all_probs);
    let mut out: Vec<CounterfactualRemediationContract> = Vec::new();
    for (target_node, (action_kind, covered_paths)) in &candidate_nodes {
        let unsevered_probs: Vec<f64> = paths
            .iter()
            .filter(|p| !covered_paths.contains(&p.path_id))
            .map(|p| clamp01_finite(p.effective_exposure_score, 0.0))
            .collect();
        let noisy_or_cf = compute_noisy_or_risk(&unsevered_probs);
        let noisy_or_pct = if noisy_or_factual > 1e-9 {
            round4((((noisy_or_factual - noisy_or_cf).max(0.0) / noisy_or_factual) * 100.0).clamp(0.0, 100.0))
        } else {
            0.0
        };

        let (uncertain_edges, cf_risk, abducted_sum) = match g.evaluate_counterfactual(
            &node_inflow,
            target_node,
            0.0,
            sink,
            &active_inh,
        ) {
            Ok(receipt) => {
                let u_sum: f64 = receipt.abducted_exogenous.values().filter(|v| v.is_finite()).sum();
                (
                    receipt.uncertain_edges.max(active_inh.len()),
                    receipt.counterfactual_outcome.max(0.0),
                    round4(u_sum),
                )
            }
            Err(_) => (active_inh.len(), unsevered_probs.iter().sum(), round4(factual_risk)),
        };
        let ite = round4((factual_risk - cf_risk).max(0.0));
        let pct = round4(((ite / factual_risk) * 100.0).clamp(0.0, 100.0));
        let pn = round4(clamp01_finite(ite / factual_risk, 0.0));
        let ps = round4(clamp01_finite(covered_paths.len() as f64 / paths.len() as f64, 0.0));
        let clean_target = target_node.split_once(':').map_or(target_node.as_str(), |(_, rhs)| rhs);
        let aid = format!("rem-{}", compute_hot_canonical_digest_hex(&[("kind", action_kind), ("target", target_node)]));
        out.push(CounterfactualRemediationContract {
            action_id: aid,
            action_kind: action_kind.clone(),
            target_node: clean_target.to_owned(),
            summary: format!(
                "do({action_kind} on {clean_target}) severs {} attack path(s), reducing crown-jewel risk by {pct:.1}% (Noisy-OR -{noisy_or_pct:.1}%)",
                covered_paths.len()
            ),
            paths_severed: covered_paths.len(),
            factual_crown_jewel_risk: round4(factual_risk),
            counterfactual_crown_jewel_risk: round4(cf_risk),
            risk_reduction_ite: ite,
            risk_reduction_pct: pct,
            counterfactual_method: String::from("pearl_rung3_abduction_action_prediction"),
            abducted_exogenous_sum: abducted_sum,
            noisy_or_factual_risk: noisy_or_factual,
            noisy_or_counterfactual_risk: noisy_or_cf,
            noisy_or_risk_reduction_pct: noisy_or_pct,
            probability_of_necessity: pn,
            probability_of_sufficiency: ps,
            uncertain_edges,
            is_min_cut_candidate: false,
            execution_authority: false,
        });
    }

    // Also evaluate Pearl Rung-3 defensive control activation (`do(enable_control = true)`)
    // for every uncertain/absent control inhibitor so operators can compare control activation
    // directly against code patching and workload hardening on the same SCM.
    for inh_key in active_inh.keys() {
        let covered_by_control: BTreeSet<String> = paths
            .iter()
            .filter(|p| p.uncertain_controls.iter().any(|u| u == inh_key))
            .map(|p| p.path_id.clone())
            .collect();
        if covered_by_control.is_empty() {
            continue;
        }
        let unsevered_probs: Vec<f64> = paths
            .iter()
            .filter(|p| !covered_by_control.contains(&p.path_id))
            .map(|p| clamp01_finite(p.effective_exposure_score, 0.0))
            .collect();
        let noisy_or_cf = compute_noisy_or_risk(&unsevered_probs);
        let noisy_or_pct = if noisy_or_factual > 1e-9 {
            round4((((noisy_or_factual - noisy_or_cf).max(0.0) / noisy_or_factual) * 100.0).clamp(0.0, 100.0))
        } else {
            0.0
        };
        let Ok(receipt) = g.evaluate_control_activation_counterfactual(
            &node_inflow,
            std::slice::from_ref(inh_key),
            sink,
            &active_inh,
        ) else {
            continue;
        };
        let cf_risk = receipt.counterfactual_outcome.max(0.0);
        let ite = round4((factual_risk - cf_risk).max(0.0));
        if ite <= 1e-6 {
            continue;
        }
        let pct = round4(((ite / factual_risk) * 100.0).clamp(0.0, 100.0));
        let pn = round4(clamp01_finite(ite / factual_risk, 0.0));
        let ps = round4(clamp01_finite(covered_by_control.len() as f64 / paths.len() as f64, 0.0));
        let abducted_sum = round4(receipt.abducted_exogenous.values().filter(|v| v.is_finite()).sum());
        let aid = format!(
            "rem-{}",
            compute_hot_canonical_digest_hex(&[("kind", "enable_defensive_control"), ("target", inh_key)])
        );
        out.push(CounterfactualRemediationContract {
            action_id: aid,
            action_kind: String::from("enable_defensive_control"),
            target_node: inh_key.clone(),
            summary: format!(
                "do(enable_defensive_control on {inh_key}) inhibits {} attack path(s), reducing crown-jewel risk by {pct:.1}% (Noisy-OR -{noisy_or_pct:.1}%)",
                covered_by_control.len()
            ),
            paths_severed: covered_by_control.len(),
            factual_crown_jewel_risk: round4(factual_risk),
            counterfactual_crown_jewel_risk: round4(cf_risk),
            risk_reduction_ite: ite,
            risk_reduction_pct: pct,
            counterfactual_method: String::from("pearl_rung3_control_activation"),
            abducted_exogenous_sum: abducted_sum,
            noisy_or_factual_risk: noisy_or_factual,
            noisy_or_counterfactual_risk: noisy_or_cf,
            noisy_or_risk_reduction_pct: noisy_or_pct,
            probability_of_necessity: pn,
            probability_of_sufficiency: ps,
            uncertain_edges: receipt.uncertain_edges,
            is_min_cut_candidate: false,
            execution_authority: false,
        });
    }

    out.sort_by(|a, b| {
        b.risk_reduction_ite
            .total_cmp(&a.risk_reduction_ite)
            .then_with(|| b.paths_severed.cmp(&a.paths_severed))
            .then_with(|| a.target_node.cmp(&b.target_node))
    });
    if let Some(best) = out.first_mut() {
        best.is_min_cut_candidate = true;
    }
    out.truncate(12);
    out
}

#[must_use]
pub fn project_subscription_snapshot_to_code_security_graph(
    snapshot: &SubscriptionSecuritySnapshot,
) -> (Vec<OntologySecurityNode>, Vec<OntologySecurityEdge>) {
    let mut nodes = Vec::with_capacity(snapshot.nodes.len());
    for n in &snapshot.nodes {
        let is_cj = n.is_crown_jewel
            || matches!(
                n.kind,
                SecurityNodeKind::KeyVault
                    | SecurityNodeKind::Database
                    | SecurityNodeKind::StorageAccount
                    | SecurityNodeKind::ContainerRegistry
            );
        let internet_exposed = n.is_internet_exposed
            || n.public_network_access_enabled
            || matches!(n.kind, SecurityNodeKind::PublicEndpoint);
        let repo_hint = n
            .tags
            .get("repository")
            .or_else(|| n.tags.get("repo"))
            .cloned()
            .unwrap_or_else(|| n.name.clone());
        let image_digest = n.tags.get("image_digest").cloned().unwrap_or_default();
        nodes.push(OntologySecurityNode {
            resource_id: n.node_id.clone(),
            name: n.name.clone(),
            resource_type: if n.resource_type.is_empty() {
                format!("AzureSecurity::{:?}", n.kind)
            } else {
                n.resource_type.clone()
            },
            internet_exposed,
            waf_protected: if internet_exposed { None } else { Some(false) },
            network_policy_enforced: Some(!n.public_network_access_enabled),
            is_crown_jewel: is_cj,
            repo_hint,
            image_digest,
        });
    }
    let mut edges = Vec::with_capacity(snapshot.edges.len());
    for e in &snapshot.edges {
        let rel = match e.relation {
            SecurityRelation::ExposesToInternet => "EXPOSES_TO_INTERNET",
            SecurityRelation::ExposesToAzureCloud => "EXPOSES_TO_AZURE_CLOUD",
            SecurityRelation::UnrestrictedEgressToInternet => "UNRESTRICTED_EGRESS",
            SecurityRelation::HasRoleOn => "HAS_ROLE",
            SecurityRelation::CanMutateRbac => "CAN_MUTATE_RBAC",
            SecurityRelation::HasIdentity => "USES_IDENTITY",
            SecurityRelation::ModifiedBy => "MODIFIED_BY",
            SecurityRelation::CanReadSecret => "CAN_READ_SECRET",
            SecurityRelation::CanWriteData => "CAN_WRITE_DATA",
            SecurityRelation::CanDeleteOrPurge => "CAN_DELETE_OR_PURGE",
            SecurityRelation::CanRouteTo => "CAN_ROUTE_TO",
            SecurityRelation::SharesHostWith => "SHARES_HOST_WITH",
            SecurityRelation::CanDisableGuardrail => "CAN_DISABLE_GUARDRAIL",
            SecurityRelation::AuthenticatesViaLegacyRopc => "AUTHENTICATES_VIA_LEGACY_ROPC",
            SecurityRelation::MintsEphemeralCredential => "MINTS_EPHEMERAL_CREDENTIAL",
            SecurityRelation::UsesSurvivingTokenAfterRevoke => "USES_SURVIVING_TOKEN_AFTER_REVOKE",
            SecurityRelation::ProvisionsAiResource => "PROVISIONS_AI_RESOURCE",
            SecurityRelation::ExtractsAiApiKey => "EXTRACTS_AI_API_KEY",
            SecurityRelation::GrantsOAuthConsent => "GRANTS_OAUTH_CONSENT",
            SecurityRelation::BypassesPolicyViaMgRbac => "BYPASSES_POLICY_VIA_MG_RBAC",
            SecurityRelation::LacksDataplaneDiagnosticSink => "LACKS_DATAPLANE_DIAGNOSTIC_SINK",
        };
        let inh = match e.relation {
            SecurityRelation::ExposesToInternet
            | SecurityRelation::ExposesToAzureCloud
            | SecurityRelation::CanRouteTo => Some(format!("netpol:{}", e.from)),
            _ => None,
        };
        edges.push(OntologySecurityEdge {
            src_id: e.from.clone(),
            dst_id: e.to.clone(),
            relation_type: String::from(rel),
            inhibitor_key: inh,
        });
    }
    (nodes, edges)
}

#[must_use]
pub fn plan_readonly_probes_for_uncertain_code_paths(
    paths: &[ChainedAttackPathContract],
) -> Vec<AzureReadOnlyProbePlanContract> {
    let mut plans = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for p in paths {
        let target_res = p.node_chain.first().cloned().unwrap_or_else(|| p.crown_jewel_target.clone());
        for unc in &p.uncertain_controls {
            let low = unc.to_ascii_lowercase();
            let probe_kind = if low.contains("waf") || low.contains("netpol") {
                AzureReadOnlyProbeKind::EffectiveNsgRules
            } else if low.contains("kv") || low.contains("secret") {
                AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint
            } else {
                AzureReadOnlyProbeKind::ArmCheckAccess
            };
            if !seen.insert(format!("{target_res}|{}|{unc}", probe_kind.guard_key())) {
                continue;
            }
            plans.push(AzureReadOnlyProbePlanContract {
                probe_id: format!("cs-probe-{}", compute_hot_canonical_digest_hex(&[("path", &p.path_id), ("unc", unc), ("res", &target_res)])),
                hypothesis_id: p.path_id.clone(),
                target_resource_id: target_res.clone(),
                target_resource_kind: String::from("code_security_anchored_workload"),
                probe_kind,
                guard_predicate: unc.clone(),
                expected_evidence_signal: format!("Verify tri-state guard `{unc}` for finding `{}`", p.finding_id),
                reason_ko: format!("코드보안 공격경로({})의 미관측 제어({})를 읽기 전용 프로브로 실증 검증", p.path_id, unc),
                read_only_guaranteed: true,
                execution_authority: false,
            });
        }
    }
    plans
}

#[must_use]
pub fn distill_unified_security_ontology_entities(
    findings: &[SecurityFindingSignal],
    paths: &[ChainedAttackPathContract],
) -> Vec<UnifiedSecurityOntologyEntityContract> {
    let mut anchors_by_finding: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for p in paths {
        let entry = anchors_by_finding.entry(p.finding_id.as_str()).or_default();
        for n in &p.node_chain {
            entry.insert(n.clone());
        }
    }
    let mut grouped: BTreeMap<String, UnifiedSecurityOntologyEntityContract> = BTreeMap::new();
    for sig in findings {
        let canonical_key = if let Some(cve) = sig.cve_ids.first() {
            format!("cve:{}", cve.to_ascii_uppercase())
        } else if !sig.purl.is_empty() {
            format!("purl:{}", sig.purl)
        } else if !sig.image_digest.is_empty() {
            format!("image:{}", sig.image_digest)
        } else if let Some(cwe) = sig.cwe_ids.first() {
            format!("cwe:{}:{}", cwe.to_ascii_uppercase(), sig.repository)
        } else {
            format!("rule:{}:{}", sig.rule_id, sig.repository)
        };
        let entity_kind = if !sig.cve_ids.is_empty() {
            "UnifiedVulnerabilityCve"
        } else if !sig.purl.is_empty() {
            "SoftwareComponent"
        } else if !sig.image_digest.is_empty() {
            "ContainerImage"
        } else {
            "WeaknessFinding"
        };
        let entry = grouped.entry(canonical_key.clone()).or_insert_with(|| UnifiedSecurityOntologyEntityContract {
            entity_id: format!("uso-{}", compute_hot_canonical_digest_hex(&[("key", &canonical_key)])),
            entity_kind: String::from(entity_kind),
            canonical_key: canonical_key.clone(),
            cwe_ids: Vec::new(),
            cve_ids: Vec::new(),
            purls: Vec::new(),
            image_digests: Vec::new(),
            anchored_resources: Vec::new(),
            msrc_exploited: false,
            execution_authority: false,
        });
        for cwe in &sig.cwe_ids {
            if !cwe.is_empty() && !entry.cwe_ids.contains(cwe) { entry.cwe_ids.push(cwe.clone()); }
        }
        for cve in &sig.cve_ids {
            if !cve.is_empty() && !entry.cve_ids.contains(cve) { entry.cve_ids.push(cve.clone()); }
        }
        if !sig.purl.is_empty() && !entry.purls.contains(&sig.purl) { entry.purls.push(sig.purl.clone()); }
        if !sig.image_digest.is_empty() && !entry.image_digests.contains(&sig.image_digest) { entry.image_digests.push(sig.image_digest.clone()); }
        if let Some(res_set) = anchors_by_finding.get(sig.finding_id.as_str()) {
            for r in res_set {
                if !entry.anchored_resources.contains(r) { entry.anchored_resources.push(r.clone()); }
            }
        }
        entry.msrc_exploited = entry.msrc_exploited || sig.msrc_exploited || sig.is_kev;
        entry.execution_authority = false;
    }
    grouped.into_values().collect()
}

#[must_use]
pub fn evaluate_code_security_policy_gate_with_hot(
    report: &HotOntologySecurityReport,
    block_on_p0: bool,
    block_on_kev: bool,
    has_kev: bool,
) -> CodeSecurityPolicyGateVerdictContract {
    let toxic_p0_count = report.calibration.toxic_chained_paths_count;
    let downgraded_count = report.verdicts.iter().filter(|v| v.downgraded).count();
    let zombie = report.calibration.zombie_habit_veto;
    let brier = report.calibration.rolling_brier_ema;
    let mut reasons = Vec::new();
    let verdict = if (block_on_p0 && toxic_p0_count > 0) || (block_on_kev && has_kev) {
        if toxic_p0_count > 0 { reasons.push(format!("toxic_p0_chained_attack_paths={toxic_p0_count}")); }
        if has_kev { reasons.push(String::from("known_exploited_vulnerability_present")); }
        "block"
    } else if downgraded_count > 0
        || zombie
        || brier >= 0.30
        || report.calibration.uncertain_control_paths_count > 0
        || report.calibration.topology_stale
        || report.calibration.topology_freshness_seconds.is_some_and(|age| age > 900)
    {
        if downgraded_count > 0 { reasons.push(format!("hot_subtractive_downgraded={downgraded_count}")); }
        if zombie { reasons.push(String::from("zombie_habit_veto_active")); }
        if brier >= 0.30 { reasons.push(format!("brier_calibration_drift={brier:.4}")); }
        if report.calibration.uncertain_control_paths_count > 0 {
            reasons.push(format!("uncertain_control_paths={}", report.calibration.uncertain_control_paths_count));
        }
        if report.calibration.topology_stale
            || report.calibration.topology_freshness_seconds.is_some_and(|age| age > 900)
        {
            let age = report.calibration.topology_freshness_seconds.unwrap_or(901);
            reasons.push(format!("topology_evidence_stale={age}s"));
        }
        "hil_required"
    } else {
        reasons.push(String::from("no_toxic_p0_or_epistemic_veto"));
        "shadow_allow"
    };
    let recommended_min_cut_actions: Vec<String> = report
        .min_cut_bundles
        .first()
        .map(|b| b.actions.clone())
        .unwrap_or_else(|| {
            report
                .counterfactual_remediations
                .iter()
                .take(3)
                .map(|r| format!("do({} on {})", r.action_kind, r.target_node))
                .collect()
        });
    CodeSecurityPolicyGateVerdictContract {
        verdict: String::from(verdict),
        reasons,
        toxic_p0_count,
        downgraded_count,
        zombie_habit_veto: zombie,
        rolling_brier_ema: brier,
        recommended_min_cut_actions,
        execution_authority: false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundTruthSecurityBenchReceipt {
    pub total_checks: usize,
    pub passed_checks: usize,
    pub precision: f64,
    pub recall: f64,
    pub f1_score: f64,
    pub partial_patch_ite_pct: f64,
    pub shared_chokepoint_ite_pct: f64,
    pub fail_closed_unknown_preserved: bool,
    pub rg_contains_false_positive_rejected: bool,
    pub brier_converged: bool,
    pub execution_authority: bool,
}

#[must_use]
pub fn run_ontology_causality_hot_ground_truth_benchmark() -> GroundTruthSecurityBenchReceipt {
    let nodes = vec![
        OntologySecurityNode {
            resource_id: String::from("scope-1/resource-group/rg-fdai-runner-image"),
            name: String::from("rg-fdai-runner-image"),
            resource_type: String::from("Microsoft.Resources/resourceGroups"),
            ..OntologySecurityNode::default()
        },
        OntologySecurityNode {
            resource_id: String::from("scope-1/resource-group/rg-fdai-runner-image/providers/microsoft.compute/images/img-runner"),
            name: String::from("img-runner"),
            resource_type: String::from("Microsoft.Compute/images"),
            ..OntologySecurityNode::default()
        },
        OntologySecurityNode {
            resource_id: String::from("/subs/s1/aks/prod-payments-api"),
            name: String::from("prod-payments-api"),
            resource_type: String::from("Microsoft.ContainerService/managedClusters"),
            internet_exposed: true,
            waf_protected: None,
            network_policy_enforced: Some(false),
            is_crown_jewel: false,
            repo_hint: String::from("acme/payments-api"),
            image_digest: String::from("sha256:pay123"),
        },
        OntologySecurityNode {
            resource_id: String::from("/subs/s1/mi/payments-mi"),
            name: String::from("payments-mi"),
            resource_type: String::from("Microsoft.ManagedIdentity/userAssignedIdentities"),
            waf_protected: Some(false),
            network_policy_enforced: Some(false),
            ..OntologySecurityNode::default()
        },
        OntologySecurityNode {
            resource_id: String::from("/subs/s1/kv/payments-secrets-kv"),
            name: String::from("payments-secrets-kv"),
            resource_type: String::from("Microsoft.KeyVault/vaults"),
            waf_protected: Some(false),
            network_policy_enforced: Some(false),
            is_crown_jewel: true,
            ..OntologySecurityNode::default()
        },
    ];
    let edges = vec![
        OntologySecurityEdge {
            src_id: String::from("scope-1/resource-group/rg-fdai-runner-image"),
            dst_id: String::from("scope-1/resource-group/rg-fdai-runner-image/providers/microsoft.compute/images/img-runner"),
            relation_type: String::from("contains"),
            inhibitor_key: None,
        },
        OntologySecurityEdge {
            src_id: String::from("/subs/s1/aks/prod-payments-api"),
            dst_id: String::from("/subs/s1/mi/payments-mi"),
            relation_type: String::from("USES_IDENTITY"),
            inhibitor_key: Some(String::from("netpol:/subs/s1/aks/prod-payments-api")),
        },
        OntologySecurityEdge {
            src_id: String::from("/subs/s1/mi/payments-mi"),
            dst_id: String::from("/subs/s1/kv/payments-secrets-kv"),
            relation_type: String::from("HAS_KEYVAULT_SECRETS_OFFICER"),
            inhibitor_key: None,
        },
    ];
    let findings = vec![
        SecurityFindingSignal {
            finding_id: String::from("GT-SSRF-1"),
            rule_id: String::from("fdai-ql/ssrf"),
            repository: String::from("acme/payments-api"),
            severity: String::from("high"),
            cvss_score: Some(8.2),
            s1_confidence: 0.88,
            code_flow_steps: 3,
            smt_verified: true,
            code_or_elf_reachable: true,
            image_digest: String::from("sha256:pay123"),
            package_name: String::from("reqwest"),
            cwe_ids: vec![String::from("CWE-918")],
            causal_verdict: String::from("verified_causal"),
            causal_pn: 1.0,
            causal_ps: 0.9,
            ..SecurityFindingSignal::default()
        },
        SecurityFindingSignal {
            finding_id: String::from("GT-SCA-2"),
            rule_id: String::from("CVE-2025-10001"),
            repository: String::from("acme/payments-api"),
            severity: String::from("high"),
            cvss_score: Some(8.2),
            s1_confidence: 0.86,
            code_flow_steps: 2,
            smt_verified: true,
            code_or_elf_reachable: true,
            image_digest: String::from("sha256:pay123"),
            package_name: String::from("openssl"),
            cve_ids: vec![String::from("CVE-2025-10001")],
            purl: String::from("pkg:cargo/openssl@0.10.55"),
            ..SecurityFindingSignal::default()
        },
        SecurityFindingSignal {
            finding_id: String::from("GT-UNANCHORED-3"),
            rule_id: String::from("CVE-2025-71330"),
            repository: String::from("fdai"),
            severity: String::from("high"),
            cvss_score: Some(7.5),
            s1_confidence: 0.80,
            code_flow_steps: 1,
            code_or_elf_reachable: true,
            ..SecurityFindingSignal::default()
        },
    ];
    let outcomes = vec![
        AdjudicationOutcomeSignal { predicted_confidence: 0.90, confirmed_true_positive: true },
        AdjudicationOutcomeSignal { predicted_confidence: 0.88, confirmed_true_positive: true },
        AdjudicationOutcomeSignal { predicted_confidence: 0.85, confirmed_true_positive: true },
    ];
    let (brier, settled, _) = compute_adjudication_brier_ema(&outcomes, 0.14);
    let rep = discover_chained_attack_paths_with_calibration(&findings, &nodes, &edges, brier, settled, "live_adjudication_holdout");
    let tp = rep.attack_paths.iter().filter(|p| p.finding_id == "GT-SSRF-1" || p.finding_id == "GT-SCA-2").count();
    let fp = rep.attack_paths.iter().filter(|p| p.finding_id == "GT-UNANCHORED-3" || p.crown_jewel_target == "img-runner").count();
    let fn_cnt = 2_usize.saturating_sub(tp);
    let precision = if tp + fp == 0 { 0.0 } else { tp as f64 / (tp + fp) as f64 };
    let recall = if tp + fn_cnt == 0 { 0.0 } else { tp as f64 / (tp + fn_cnt) as f64 };
    let f1 = if precision + recall == 0.0 { 0.0 } else { 2.0 * precision * recall / (precision + recall) };
    let partial_pct = rep.counterfactual_remediations.iter().find(|r| r.target_node == "GT-SSRF-1").map(|r| r.risk_reduction_pct).unwrap_or(0.0);
    let shared_pct = rep.counterfactual_remediations.iter().find(|r| r.target_node.contains("payments-mi") || r.target_node.contains("prod-payments-api")).map(|r| r.risk_reduction_pct).unwrap_or(0.0);
    let fail_closed_ok = rep.attack_paths.iter().all(|p| !p.uncertain_controls.is_empty() && p.hyperedge.is_some());
    let rg_rejected = fp == 0 && rep.calibration.unanchored_findings_count >= 1;
    let brier_converged = brier < 0.05 && settled == 3;
    let checks = [
        (precision - 1.0).abs() < 1e-9,
        (recall - 1.0).abs() < 1e-9,
        (45.0..=55.0).contains(&partial_pct),
        shared_pct >= 99.0,
        fail_closed_ok,
        rg_rejected,
        brier_converged,
    ];
    GroundTruthSecurityBenchReceipt {
        total_checks: checks.len(),
        passed_checks: checks.iter().filter(|&&ok| ok).count(),
        precision: round4(precision),
        recall: round4(recall),
        f1_score: round4(f1),
        partial_patch_ite_pct: round4(partial_pct),
        shared_chokepoint_ite_pct: round4(shared_pct),
        fail_closed_unknown_preserved: fail_closed_ok,
        rg_contains_false_positive_rejected: rg_rejected,
        brier_converged,
        execution_authority: false,
    }
}

/// Computes simultaneous multi-target Pearl Rung-3 counterfactual bundles (`do(S = 0.0)`, `k = 1..=max_k`)
/// using `CausalGraph::evaluate_joint_counterfactual`, Noisy-OR joint reduction, and synergy delta.
#[must_use]
pub fn compute_joint_counterfactual_bundles_rung3(
    paths: &[ChainedAttackPathContract],
    max_k: usize,
) -> Vec<JointCounterfactualBundleContract> {
    if paths.is_empty() || max_k == 0 {
        return Vec::new();
    }
    let sink = "CROWN_JEWEL_RISK";
    let mut node_inflow: BTreeMap<String, f64> = BTreeMap::new();
    let mut edge_flow: BTreeMap<(String, String), (f64, BTreeSet<String>)> = BTreeMap::new();
    let mut cands: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    let mut active_inh: BTreeMap<String, Option<bool>> = BTreeMap::new();
    let mut all_probs: Vec<f64> = Vec::with_capacity(paths.len());
    let mut factual_risk = 0.0_f64;

    for p in paths {
        let score = clamp01_finite(p.effective_exposure_score, 0.0);
        if score <= 0.0 { continue; }
        factual_risk += score;
        all_probs.push(score);
        let f_node = format!("finding:{}", p.finding_id);
        *node_inflow.entry(f_node.clone()).or_insert(0.0) += score;
        cands.entry(f_node.clone()).or_insert_with(|| (String::from("patch_code_or_pkg"), BTreeSet::new())).1.insert(p.path_id.clone());
        let mut prev = f_node;
        let mut prev_raw: Option<&str> = None;
        for (idx, nid) in p.node_chain.iter().enumerate() {
            let layered = format!("hop{idx}:{nid}");
            *node_inflow.entry(layered.clone()).or_insert(0.0) += score;
            let entry = edge_flow.entry((prev.clone(), layered.clone())).or_insert_with(|| (0.0, BTreeSet::new()));
            entry.0 += score;
            for u in &p.uncertain_controls {
                active_inh.insert(u.clone(), None);
                if inhibitor_applies_to_hop(u, idx, prev_raw, nid) {
                    entry.1.insert(u.clone());
                }
            }
            let kind = if idx == 0 { "harden_workload_or_base_image" } else if idx + 1 == p.node_chain.len() { "restrict_crown_jewel_policy" } else { "narrow_identity_or_netpol" };
            cands.entry(layered.clone()).or_insert_with(|| (kind.to_owned(), BTreeSet::new())).1.insert(p.path_id.clone());
            prev = layered;
            prev_raw = Some(nid.as_str());
        }
        *node_inflow.entry(sink.to_owned()).or_insert(0.0) += score;
        edge_flow.entry((prev, sink.to_owned())).or_insert_with(|| (0.0, BTreeSet::new())).0 += score;
    }
    if !factual_risk.is_finite() || factual_risk <= 0.0 {
        return Vec::new();
    }
    let mut g = CausalGraph::default();
    for ((src, dst), (flow, inhs)) in &edge_flow {
        let src_total = node_inflow.get(src).copied().unwrap_or(1.0).max(1e-9);
        let refs: Vec<&str> = inhs.iter().map(String::as_str).collect();
        g.add_edge(src, dst, (*flow / src_total).clamp(0.0, 1.0), &refs);
    }

    // Precompute single-target Pearl Rung-3 ITE for synergy delta computation.
    let mut single_ite: BTreeMap<String, f64> = BTreeMap::new();
    for target in cands.keys() {
        let ite = g.evaluate_counterfactual(&node_inflow, target, 0.0, sink, &active_inh)
            .map(|r| (factual_risk - r.counterfactual_outcome.max(0.0)).max(0.0))
            .unwrap_or(0.0);
        single_ite.insert(target.clone(), ite);
    }

    let noisy_or_factual = compute_noisy_or_risk(&all_probs);
    let mut chosen: Vec<String> = Vec::new();
    let mut chosen_clean: Vec<String> = Vec::new();
    let mut chosen_actions: Vec<String> = Vec::new();
    let mut covered_pids: BTreeSet<String> = BTreeSet::new();
    let mut bundles: Vec<JointCounterfactualBundleContract> = Vec::new();
    let limit_k = max_k.clamp(1, 3);

    for k in 1..=limit_k {
        let mut best: Option<(String, String, f64, f64, BTreeSet<String>)> = None;
        for (cand_node, (kind, pids)) in &cands {
            if chosen.contains(cand_node) { continue; }
            let mut inter = BTreeMap::new();
            for c in &chosen { inter.insert(c.clone(), 0.0); }
            inter.insert(cand_node.clone(), 0.0);
            let Ok(rec) = g.evaluate_joint_counterfactual(&node_inflow, &inter, sink, &active_inh) else { continue };
            let cf = rec.counterfactual_outcome.max(0.0);
            let j_ite = (factual_risk - cf).max(0.0);
            let mut next_cov = covered_pids.clone();
            next_cov.extend(pids.iter().cloned());
            let better = match &best {
                None => true,
                Some((bn, _, _, bi, bc)) => {
                    j_ite > *bi + 1e-9
                        || ((j_ite - *bi).abs() <= 1e-9 && next_cov.len() > bc.len())
                        || ((j_ite - *bi).abs() <= 1e-9 && next_cov.len() == bc.len() && cand_node < bn)
                }
            };
            if better {
                best = Some((cand_node.clone(), kind.clone(), cf, j_ite, next_cov));
            }
        }
        let Some((win_node, win_kind, cf_risk, j_ite, next_cov)) = best else { break };
        if let Some(prev_b) = bundles.last() {
            if j_ite <= prev_b.joint_ite + 1e-6 && next_cov.len() <= prev_b.paths_severed {
                break;
            }
        }
        let clean = win_node.split_once(':').map_or(win_node.as_str(), |(_, rhs)| rhs).to_owned();
        chosen.push(win_node);
        chosen_actions.push(format!("do({win_kind} on {clean})"));
        chosen_clean.push(clean);
        covered_pids = next_cov;

        let unsevered_probs: Vec<f64> = paths
            .iter()
            .filter(|p| !covered_pids.contains(&p.path_id))
            .map(|p| clamp01_finite(p.effective_exposure_score, 0.0))
            .collect();
        let noisy_cf = compute_noisy_or_risk(&unsevered_probs);
        let noisy_pct = if noisy_or_factual > 1e-9 {
            round4((((noisy_or_factual - noisy_cf).max(0.0) / noisy_or_factual) * 100.0).clamp(0.0, 100.0))
        } else { 0.0 };
        let sum_singles: f64 = chosen.iter().map(|n| single_ite.get(n).copied().unwrap_or(0.0)).sum();
        let synergy = round4(j_ite - sum_singles);
        bundles.push(JointCounterfactualBundleContract {
            k,
            target_nodes: chosen_clean.clone(),
            actions: chosen_actions.clone(),
            paths_severed: covered_pids.len(),
            total_paths: paths.len(),
            factual_risk: round4(factual_risk),
            joint_counterfactual_risk: round4(cf_risk),
            joint_ite: round4(j_ite),
            joint_reduction_pct: round4(((j_ite / factual_risk) * 100.0).clamp(0.0, 100.0)),
            noisy_or_joint_reduction_pct: noisy_pct,
            synergy_delta: synergy,
            counterfactual_method: String::from("pearl_rung3_joint_abduction_action_prediction"),
            execution_authority: false,
        });
        if cf_risk <= 1e-6 && covered_pids.len() >= paths.len() {
            break;
        }
    }
    bundles
}

/// Evaluates Crown-Jewel DNF (`OR` of N-ary `AND`-hyperedges) compromise probability and
/// Leave-One-Out counterfactual precondition sensitivity attribution across all attack paths.
#[must_use]
pub fn compute_crown_jewel_dnf_risk(
    paths: &[ChainedAttackPathContract],
) -> Vec<CrownJewelDnfRiskContract> {
    let mut by_cj: BTreeMap<String, Vec<&AttackPreconditionHyperedgeContract>> = BTreeMap::new();
    for p in paths {
        if let Some(ref he) = p.hyperedge {
            by_cj.entry(p.crown_jewel_target.clone()).or_default().push(he);
        }
    }
    let kinds = ["entry_exposure", "code_reachability", "causal_necessity", "control_uninhibited"];
    let eval_he_for_active_mask = |he: &AttackPreconditionHyperedgeContract, active_mask: u8| -> f64 {
        let mut prob = 1.0_f64;
        for pre in &he.preconditions {
            let eliminated = kinds
                .iter()
                .position(|k| *k == pre.kind)
                .is_some_and(|idx| (active_mask & (1_u8 << idx)) == 0);
            if eliminated {
                prob *= 0.15;
            } else {
                match pre.state.as_str() {
                    "true" => prob *= 0.94,
                    "unknown" => prob *= 0.65,
                    _ => prob *= 0.15,
                }
            }
        }
        clamp01_finite(prob, 0.0)
    };
    let fact = |k: usize| -> f64 { (1..=k).map(|x| x as f64).product::<f64>().max(1.0) };
    let n_players = kinds.len();
    let n_fact = fact(n_players);

    let mut out = Vec::with_capacity(by_cj.len());
    for (cj, hes) in by_cj {
        let base_probs: Vec<f64> = hes.iter().map(|h| h.conjunctive_probability).collect();
        let upper_probs: Vec<f64> = hes.iter().map(|h| h.fail_closed_upper_bound).collect();
        let dnf_base = compute_noisy_or_risk(&base_probs);
        let dnf_upper = compute_noisy_or_risk(&upper_probs);

        // Exact 4-player cooperative game characteristic function v(S) over all 2^4 = 16 subsets.
        let mut v_coalition = [0.0_f64; 16];
        for (mask, slot) in v_coalition.iter_mut().enumerate() {
            let probs: Vec<f64> = hes.iter().map(|h| eval_he_for_active_mask(h, mask as u8)).collect();
            *slot = compute_noisy_or_risk(&probs);
        }
        let mut shapley = [0.0_f64; 4];
        for (i, slot) in shapley.iter_mut().enumerate().take(n_players) {
            let bit = 1_usize << i;
            let mut phi = 0.0_f64;
            for mask in 0..(1_usize << n_players) {
                if (mask & bit) != 0 {
                    continue;
                }
                let s = mask.count_ones() as usize;
                let w = fact(s) * fact(n_players - s - 1) / n_fact;
                phi += w * (v_coalition[mask | bit] - v_coalition[mask]);
            }
            *slot = phi;
        }
        let shapley_sum: f64 = shapley.iter().sum();
        let efficiency_residual = (shapley_sum - (v_coalition[15] - v_coalition[0])).abs();
        let total_pos_shapley: f64 = shapley.iter().map(|v| v.max(0.0)).sum();

        let mut attributions: Vec<PreconditionAttributionContract> = Vec::with_capacity(n_players);
        for (idx, &kind) in kinds.iter().enumerate() {
            let cf_dnf = v_coalition[15 & !(1_usize << idx)];
            let loo_delta = (v_coalition[15] - cf_dnf).max(0.0);
            let phi = shapley[idx];
            attributions.push(PreconditionAttributionContract {
                precondition_kind: String::from(kind),
                baseline_dnf_risk: dnf_base,
                counterfactual_risk_if_eliminated: cf_dnf,
                marginal_risk_reduction: round4(loo_delta),
                exact_shapley_value: round4(phi),
                attribution_share_pct: if total_pos_shapley > 1e-9 {
                    round4(((phi.max(0.0) / total_pos_shapley) * 100.0).clamp(0.0, 100.0))
                } else { 0.0 },
            });
        }
        attributions.sort_by(|a, b| {
            b.exact_shapley_value
                .total_cmp(&a.exact_shapley_value)
                .then_with(|| b.marginal_risk_reduction.total_cmp(&a.marginal_risk_reduction))
                .then_with(|| a.precondition_kind.cmp(&b.precondition_kind))
        });
        let dominant = attributions.first().map(|a| a.precondition_kind.clone()).unwrap_or_default();
        out.push(CrownJewelDnfRiskContract {
            crown_jewel_name: cj,
            hyperedges_count: hes.len(),
            dnf_compromise_probability: dnf_base,
            dnf_fail_closed_upper_bound: dnf_upper,
            shapley_efficiency_residual: (efficiency_residual * 1_000_000.0).round() / 1_000_000.0,
            dominant_precondition_kind: dominant,
            precondition_attributions: attributions,
            execution_authority: false,
        });
    }
    out.sort_by(|a, b| {
        b.dnf_compromise_probability
            .total_cmp(&a.dnf_compromise_probability)
            .then_with(|| a.crown_jewel_name.cmp(&b.crown_jewel_name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_truth_benchmark_passes_all_7_invariants() {
        let receipt = run_ontology_causality_hot_ground_truth_benchmark();
        assert_eq!(receipt.passed_checks, receipt.total_checks, "{receipt:?}");
        assert_eq!(receipt.precision, 1.0);
        assert_eq!(receipt.recall, 1.0);
        assert!((45.0..=55.0).contains(&receipt.partial_patch_ite_pct));
        assert!(receipt.shared_chokepoint_ite_pct >= 99.0);
        assert!(receipt.fail_closed_unknown_preserved);
        assert!(receipt.rg_contains_false_positive_rejected);
        assert!(receipt.brier_converged);
        assert!(!receipt.execution_authority);
    }

    #[test]
    fn noisy_or_and_hyperedge_falsification_behave_monotonically() {
        assert!((compute_noisy_or_risk(&[0.5]) - 0.5).abs() < 1e-6);
        assert!((compute_noisy_or_risk(&[0.5, 0.5]) - 0.75).abs() < 1e-6);
        assert!(!is_attack_relevant_relation("contains"));
        assert!(is_attack_relevant_relation("USES_IDENTITY"));
        assert!(is_non_workload_scope_type("Microsoft.Resources/resourceGroups", "scope-1/resource-group/rg-1"));
    }

    #[test]
    fn end_to_end_sarif_hot_causal_azure_bridge_and_adversarial_fail_closed() {
        use crate::code_security_rules::parse_sarif_2_1_0;
        use fdai_contracts::subscription_security::{SecurityEdge, SecurityNode};

        let sarif = r#"{
            "version": "2.1.0",
            "runs": [{
                "tool": { "driver": { "name": "fdai-code-analyzer", "rules": [{ "id": "fdai-ql/ssrf", "properties": { "tags": ["external/cwe/cwe-918"] } }] } },
                "invocations": [{
                    "executionSuccessful": true,
                    "properties": {
                        "hotSummary": { "findings_evaluated": 1 },
                        "causalChokepoints": { "total_chokepoints": 1 },
                        "securityOntology": { "compound_attack_chains": [{ "chain_id": "chain:abc" }] }
                    }
                }],
                "results": [{
                    "ruleId": "fdai-ql/ssrf",
                    "level": "error",
                    "message": { "text": "SSRF to IMDS" },
                    "locations": [{ "physicalLocation": { "artifactLocation": { "uri": "src/api.rs" }, "region": { "startLine": 42 } } }],
                    "properties": {
                        "kevExploited": true,
                        "purl": "pkg:cargo/reqwest@0.12.0",
                        "hotMonitor": {
                            "calibratedConfidence": 0.91,
                            "bipolarSupportDamped": 0.84,
                            "bipolarRefuteDamped": 0.10,
                            "netBipolarMargin": 0.74,
                            "distinctSupportLineages": 3,
                            "distinctRefuteLineages": 1,
                            "lexicalCertainBlocked": false,
                            "competingSanitizerDetected": false
                        },
                        "causalScm": {
                            "verdict": "verified_causal",
                            "probabilityOfNecessity": 1.0,
                            "probabilityOfSufficiency": 0.92,
                            "chokepointId": "cp-ssrf-01",
                            "cwePillar": "CWE-664:ResourceControl",
                            "unlessPreventionGap": "unless parsed_host_scheme_allowlist_dominates_egress",
                            "spoofedSanitizerDetected": true
                        }
                    }
                }]
            }]
        }"#;
        let parsed = parse_sarif_2_1_0(sarif, "acme/payments-api", "deadbeef", 100).expect("sarif parses");
        assert!(parsed.hot_summary.is_some());
        assert!(parsed.causal_chokepoints.is_some());
        assert!(parsed.security_ontology.is_some());
        assert_eq!(parsed.findings.len(), 1);
        let rf = &parsed.findings[0];
        assert!(rf.known_exploited);
        assert_eq!(rf.epistemic_origin, "formal_ifds_scm");
        assert!(rf.hot_monitor.is_some());
        assert!(rf.causal_scm.is_some());
        let rf_json = rf.to_json("2026-12-06T00:00:00Z");
        assert!(rf_json.get("hotMonitor").is_some());
        assert!(rf_json.get("causalScm").is_some());

        let mut api_node = SecurityNode::hardened_default(
            "/subs/s1/aks/payments-api",
            SecurityNodeKind::ContainerCluster,
            "Microsoft.ContainerService/managedClusters",
            "rg-pay",
            "payments-api",
        );
        api_node.is_internet_exposed = true;
        api_node.public_network_access_enabled = true;
        api_node.tags.insert(String::from("repository"), String::from("acme/payments-api"));
        let mut kv_node = SecurityNode::hardened_default(
            "/subs/s1/kv/payments-kv",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-pay",
            "payments-kv",
        );
        kv_node.is_crown_jewel = true;
        let mut snap = SubscriptionSecuritySnapshot::new("sub-1", 1_700_000_000_000);
        snap.nodes = vec![api_node, kv_node];
        snap.edges = vec![SecurityEdge {
            from: String::from("/subs/s1/aks/payments-api"),
            to: String::from("/subs/s1/kv/payments-kv"),
            relation: SecurityRelation::CanReadSecret,
            detail: String::from("rbac-keyvault-secrets-user"),
            port: None,
            privilege_level: String::from("high"),
        }];
        let (nodes, edges) = project_subscription_snapshot_to_code_security_graph(&snap);
        let sig = SecurityFindingSignal {
            finding_id: rf.issue_id.clone(),
            rule_id: rf.rule_id.clone(),
            repository: rf.repo.clone(),
            severity: String::from("high"),
            cvss_score: Some(8.8),
            is_kev: rf.known_exploited,
            s1_confidence: 0.91,
            code_flow_steps: 2,
            smt_verified: true,
            code_or_elf_reachable: true,
            causal_verdict: String::from("verified_causal"),
            causal_pn: 1.0,
            causal_ps: 0.92,
            bipolar_support_damped: 0.84,
            bipolar_refute_damped: 0.10,
            net_bipolar_margin: 0.74,
            distinct_support_lineages: 3,
            distinct_refute_lineages: 1,
            chokepoint_id: String::from("cp-ssrf-01"),
            cwe_pillar: String::from("CWE-664:ResourceControl"),
            spoofed_sanitizer_detected: true,
            cwe_ids: vec![String::from("CWE-918")],
            purl: String::from("pkg:cargo/reqwest@0.12.0"),
            ..SecurityFindingSignal::default()
        };
        let rep = discover_chained_attack_paths_with_calibration(&[sig.clone()], &nodes, &edges, 0.08, 10, "live_adjudication_holdout");
        assert_eq!(rep.attack_paths.len(), 1);
        assert_eq!(rep.attack_paths[0].anchor_quality, "explicit_repo_binding");
        assert!(rep.attack_paths[0].hot_verdict.spoofed_sanitizer_detected);
        assert_eq!(rep.attack_paths[0].hot_verdict.chokepoint_id, "cp-ssrf-01");
        assert!(rep.attack_paths[0].hot_verdict.bipolar_support_damped > 0.8);
        assert_eq!(rep.counterfactual_remediations[0].counterfactual_method, "pearl_rung3_abduction_action_prediction");

        let probes = plan_readonly_probes_for_uncertain_code_paths(&rep.attack_paths);
        assert!(!probes.is_empty());
        assert!(probes.iter().all(|p| p.read_only_guaranteed && !p.execution_authority));

        let entities = distill_unified_security_ontology_entities(&[sig], &rep.attack_paths);
        assert_eq!(entities.len(), 1);
        assert!(entities[0].msrc_exploited);

        let gate = evaluate_code_security_policy_gate_with_hot(&rep, true, true, true);
        assert_eq!(gate.verdict, "block");
        assert!(!gate.execution_authority);

        // Adversarial Fail-Closed `Unknown` vs Proven `Inhibit` on CausalGraph
        let mut cg = CausalGraph::default();
        cg.add_edge("x", "y", 1.0, &["waf_guard"]);
        let mut inh_unknown = BTreeMap::new();
        inh_unknown.insert(String::from("waf_guard"), None);
        let r_unk = cg.do_intervention("x", 1.0, Some("y"), &BTreeMap::new(), &inh_unknown).expect("unk");
        assert_eq!(r_unk.uncertain_edges, 1);
        assert!((r_unk.post_intervention_values["y"] - 1.0).abs() < 1e-9, "Unknown MUST propagate Fail-Closed");

        let mut inh_proven = BTreeMap::new();
        inh_proven.insert(String::from("waf_guard"), Some(true));
        let r_inh = cg.do_intervention("x", 1.0, Some("y"), &BTreeMap::new(), &inh_proven).expect("inh");
        assert_eq!(r_inh.inhibited_edges, 1);
        assert!((r_inh.post_intervention_values["y"] - 0.0).abs() < 1e-9, "Proven Inhibit MUST block");

        // 4. Joint Multi-Intervention Pearl Rung-3 (`do(S=0)`) & Crown-Jewel DNF Precondition Sensitivity
        let p1 = rep.attack_paths[0].clone();
        let mut p2 = p1.clone();
        p2.path_id = String::from("ap-second-disjoint");
        p2.finding_id = String::from("CS-SECOND-2");
        p2.node_chain = vec![String::from("/subs/s1/aks/billing-api"), String::from("/subs/s1/kv/payments-kv")];
        if let Some(ref mut he) = p2.hyperedge {
            he.path_id = p2.path_id.clone();
            he.finding_id = p2.finding_id.clone();
        }
        let joint = compute_joint_counterfactual_bundles_rung3(&[p1.clone(), p2.clone()], 3);
        assert!(!joint.is_empty());
        assert_eq!(joint[0].counterfactual_method, "pearl_rung3_joint_abduction_action_prediction");
        assert!(joint.last().is_some_and(|b| b.joint_reduction_pct >= 99.0 && !b.execution_authority));

        let dnf = compute_crown_jewel_dnf_risk(&[p1, p2]);
        assert_eq!(dnf.len(), 1);
        assert_eq!(dnf[0].hyperedges_count, 2);
        assert!(dnf[0].dnf_compromise_probability > 0.0 && dnf[0].dnf_fail_closed_upper_bound >= dnf[0].dnf_compromise_probability);
        assert!(dnf[0].shapley_efficiency_residual < 1e-5, "exact 4-player Shapley efficiency must hold");
        assert!(!dnf[0].dominant_precondition_kind.is_empty());
        assert_eq!(dnf[0].precondition_attributions.len(), 4);
        assert!(dnf[0].precondition_attributions.iter().any(|a| a.exact_shapley_value > 0.0));
        assert!(!dnf[0].execution_authority);

        // 5. Pearl Rung-3 defensive control activation (`do(enable_defensive_control)`) ranked alongside node cuts
        assert!(
            rep.counterfactual_remediations
                .iter()
                .any(|r| r.action_kind == "enable_defensive_control"
                    && r.counterfactual_method == "pearl_rung3_control_activation"
                    && r.risk_reduction_ite > 0.0),
            "control activation counterfactual must evaluate uncertain WAF/NetPol inhibitors"
        );

        // 6. Fail-Closed Topology Freshness Staleness Gate (> 900s -> hil_required even with 0 toxic P0)
        let mut stale_rep = HotOntologySecurityReport::default();
        stale_rep.calibration.topology_freshness_seconds = Some(1800);
        stale_rep.calibration.topology_stale = true;
        let stale_gate = evaluate_code_security_policy_gate_with_hot(&stale_rep, true, true, false);
        assert_eq!(stale_gate.verdict, "hil_required");
        assert!(stale_gate.reasons.iter().any(|r| r.contains("topology_evidence_stale=1800s")));

        // 7. Per-hop inhibitor scoping: enabling waf:aks-a MUST block only branch A (~50%),
        //    NEVER leaking onto the shared downstream edge `shared-mi -> kv` of sibling branch B.
        let mut pa = rep.attack_paths[0].clone();
        pa.path_id = String::from("ap-branch-a");
        pa.finding_id = String::from("F-A");
        pa.effective_exposure_score = 0.80;
        pa.node_chain = vec![
            String::from("/subs/s1/aks/aks-a"),
            String::from("/subs/s1/mi/shared-mi"),
            String::from("/subs/s1/kv/prod-kv"),
        ];
        pa.uncertain_controls = vec![String::from("waf:aks-a")];

        let mut pb = pa.clone();
        pb.path_id = String::from("ap-branch-b");
        pb.finding_id = String::from("F-B");
        pb.node_chain = vec![
            String::from("/subs/s1/aks/aks-b"),
            String::from("/subs/s1/mi/shared-mi"),
            String::from("/subs/s1/kv/prod-kv"),
        ];
        pb.uncertain_controls = Vec::new();

        let rems_ab = compute_counterfactual_remediation_plan_rung3(&[pa, pb]);
        let waf_a = rems_ab
            .iter()
            .find(|r| r.action_kind == "enable_defensive_control" && r.target_node == "waf:aks-a")
            .expect("waf:aks-a control activation candidate must exist");
        assert!(
            (45.0..=55.0).contains(&waf_a.risk_reduction_pct),
            "waf:aks-a must cut only branch A (~50%), got {:.2}% (over-inhibition leak onto shared edge!)",
            waf_a.risk_reduction_pct
        );
    }
}
