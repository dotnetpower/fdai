// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-hop ontology attack-path discovery, blast-radius analysis, drift diff, and Min-Cut remediation.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use fdai_contracts::code_security_hot::{
    AttackPathDriftReportContract, ChainedAttackPathContract, CodeSecurityHotVerdictContract,
    CounterfactualRemediationContract, CrownJewelBlastRadiusContract,
    HotVulnerabilityCalibrationContract, MinCutBundleContract,
};

use crate::causal_ontology::{evaluate_unless_inhibition, CausalEdge, UnlessVerdict};
use crate::code_security_ontology_bridge::{
    build_attack_precondition_hyperedge, compute_counterfactual_remediation_plan_rung3,
    compute_noisy_or_risk, is_attack_relevant_relation,
};
use crate::higher_order_monitor::{clamp01_finite, compute_hot_canonical_digest_hex, round4};

use super::{
    evaluate_finding_hot_verdict, is_crown_jewel_type, severity_weight,
    HotOntologySecurityReport, OntologyAnchorIndex, OntologySecurityEdge, OntologySecurityNode,
    SecurityFindingSignal, MAX_ATTACK_PATH_HOPS, MAX_PATHS_PER_FINDING, MAX_TOTAL_ATTACK_PATHS,
};

pub fn discover_chained_attack_paths(
    findings: &[SecurityFindingSignal],
    nodes: &[OntologySecurityNode],
    edges: &[OntologySecurityEdge],
    domain_brier_ema: f64,
) -> HotOntologySecurityReport {
    discover_chained_attack_paths_with_calibration(
        findings,
        nodes,
        edges,
        domain_brier_ema,
        0,
        "explicit_prior",
    )
}

/// Full HOT + Causal Ontology discovery with explicit external adjudication calibration metadata.
#[must_use]
pub fn discover_chained_attack_paths_with_calibration(
    findings: &[SecurityFindingSignal],
    nodes: &[OntologySecurityNode],
    edges: &[OntologySecurityEdge],
    domain_brier_ema: f64,
    settled_tickets_count: usize,
    brier_source: &str,
) -> HotOntologySecurityReport {
    let started = Instant::now();
    let anchor_index = OntologyAnchorIndex::build(nodes);
    let mut node_map: BTreeMap<&str, &OntologySecurityNode> = BTreeMap::new();
    for &n in &anchor_index.nodes {
        node_map.insert(n.resource_id.as_str(), n);
    }

    let mut adj: BTreeMap<&str, Vec<&OntologySecurityEdge>> = BTreeMap::new();
    let mut indexed_edges = 0_usize;
    for e in edges {
        if is_attack_relevant_relation(&e.relation_type)
            && node_map.contains_key(e.src_id.as_str())
            && node_map.contains_key(e.dst_id.as_str())
            && e.src_id != e.dst_id
        {
            adj.entry(e.src_id.as_str()).or_default().push(e);
            indexed_edges += 1;
        }
    }

    let hops_to_crown_jewel = hops_to_nearest_crown_jewel(&node_map, &adj);

    let mut active_inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    for (&rid, &n) in &node_map {
        active_inhibitors.insert(format!("waf:{rid}"), n.waf_protected);
        active_inhibitors.insert(format!("netpol:{rid}"), n.network_policy_enforced);
    }

    let mut verdicts: Vec<CodeSecurityHotVerdictContract> = Vec::with_capacity(findings.len());
    let mut attack_paths: Vec<ChainedAttackPathContract> = Vec::new();
    let mut seen_path_ids: BTreeSet<String> = BTreeSet::new();
    let mut anchored_findings_count = 0_usize;
    let mut seq = 1_u64;

    for sig in findings {
        let anchors = anchor_index.find_anchors(sig);
        if !anchors.is_empty() {
            anchored_findings_count += 1;
        }

        let mut found_for_sig: Vec<ChainedAttackPathContract> = Vec::new();
        for &(anchor, anchor_quality) in &anchors {
            if attack_paths.len() + found_for_sig.len() >= MAX_TOTAL_ATTACK_PATHS {
                break;
            }
            type AttackBfsEntry = (Vec<String>, Vec<String>, Vec<String>, Vec<String>);
            let mut queue: VecDeque<AttackBfsEntry> = VecDeque::new();
            let mut init_inhibited = Vec::new();
            let mut init_uncertain = Vec::new();
            match anchor.waf_protected {
                Some(true) => init_inhibited.push(format!("waf:{}", anchor.name)),
                None if anchor.internet_exposed => {
                    init_uncertain.push(format!("waf_unobserved:{}", anchor.name));
                }
                _ => {}
            }
            match anchor.network_policy_enforced {
                Some(true) => init_inhibited.push(format!("netpol:{}", anchor.name)),
                None => init_uncertain.push(format!("netpol_unobserved:{}", anchor.name)),
                Some(false) => {}
            }
            queue.push_back((
                vec![anchor.resource_id.clone()],
                vec![String::from("CODE_ANCHOR")],
                init_inhibited,
                init_uncertain,
            ));

            while let Some((chain, rels, inh, unc)) = queue.pop_front() {
                if found_for_sig.len() >= MAX_PATHS_PER_FINDING
                    || attack_paths.len() + found_for_sig.len() >= MAX_TOTAL_ATTACK_PATHS
                {
                    break;
                }
                let Some(cur_id) = chain.last() else {
                    continue;
                };
                let Some(&cur_node) = node_map.get(cur_id.as_str()) else {
                    continue;
                };
                let cur_is_cj =
                    cur_node.is_crown_jewel || is_crown_jewel_type(&cur_node.resource_type, &cur_node.name);
                if cur_is_cj && (chain.len() >= 2 || anchor.internet_exposed) {
                    let pid = format!(
                        "ap-{}",
                        compute_hot_canonical_digest_hex(&[
                            ("finding", &sig.finding_id),
                            ("chain", &chain.join("->")),
                        ])
                    );
                    if !seen_path_ids.insert(pid.clone()) {
                        continue;
                    }
                    let base_w = severity_weight(&sig.severity, sig.cvss_score, sig.is_kev);
                    let exposure_boost = if anchor.internet_exposed { 0.25 } else { 0.10 };
                    let reach_boost = if sig.code_or_elf_reachable { 0.15 } else { 0.0 };
                    // Fail-Closed: ONLY proven `Inhibit` controls reduce exposure; `Unknown` NEVER reduces risk!
                    let control_discount = (inh.len() as f64 * 0.18).min(0.45);
                    let eff_score = round4(clamp01_finite(
                        base_w + exposure_boost + reach_boost - control_discount,
                        base_w,
                    ));
                    let escalated_to_toxic_p0 = (eff_score >= 0.80 || sig.is_kev)
                        && inh.is_empty()
                        && (anchor.internet_exposed || chain.len() >= 2);
                    let escalated_severity = if escalated_to_toxic_p0 {
                        String::from("critical")
                    } else if eff_score >= 0.65 {
                        String::from("high")
                    } else {
                        sig.severity.clone()
                    };
                    let hot_v = evaluate_finding_hot_verdict(sig, chain.len(), domain_brier_ema, seq);
                    seq = seq.saturating_add(1);
                    let hyperedge = build_attack_precondition_hyperedge(&pid, sig, anchor, &cur_node.name, &inh, &unc);
                    let conformal_low = round4(clamp01_finite(eff_score * hyperedge.conjunctive_probability, 0.0));
                    let conformal_high = round4(clamp01_finite(eff_score.max(hyperedge.fail_closed_upper_bound * eff_score), eff_score));
                    found_for_sig.push(ChainedAttackPathContract {
                        path_id: pid,
                        finding_id: sig.finding_id.clone(),
                        rule_id: sig.rule_id.clone(),
                        base_severity: sig.severity.clone(),
                        escalated_severity,
                        escalated_to_toxic_p0,
                        hop_count: chain.len(),
                        node_chain: chain.clone(),
                        edge_relations: rels.clone(),
                        crown_jewel_target: cur_node.name.clone(),
                        internet_exposed_entry: anchor.internet_exposed,
                        inhibited_controls: inh.clone(),
                        uncertain_controls: unc.clone(),
                        effective_exposure_score: eff_score,
                        anchor_quality: String::from(anchor_quality),
                        hyperedge: Some(hyperedge),
                        conformal_risk_interval: [conformal_low, conformal_high],
                        hot_verdict: hot_v,
                    });
                    continue;
                }
                if chain.len() >= MAX_ATTACK_PATH_HOPS {
                    continue;
                }
                if let Some(out_edges) = adj.get(cur_id.as_str()) {
                    for edge in out_edges {
                        // Follow only links from which a crown jewel is still within reach.
                        let in_reach = hops_to_crown_jewel
                            .get(edge.dst_id.as_str())
                            .is_some_and(|hops| chain.len() + 1 + hops <= MAX_ATTACK_PATH_HOPS);
                        if !in_reach || chain.contains(&edge.dst_id) {
                            continue;
                        }
                        let mut next_inh = inh.clone();
                        let mut next_unc = unc.clone();
                        if let Some(ref ikey) = edge.inhibitor_key {
                            let ce = CausalEdge {
                                from: edge.src_id.clone(),
                                to: edge.dst_id.clone(),
                                weight: 1.0,
                                unless_inhibitors: vec![ikey.clone()],
                            };
                            match evaluate_unless_inhibition(&ce, &active_inhibitors) {
                                UnlessVerdict::Inhibit => next_inh.push(ikey.clone()),
                                UnlessVerdict::Unknown => next_unc.push(format!("unknown:{ikey}")),
                                UnlessVerdict::Allow => {}
                            }
                        }
                        let mut next_chain = chain.clone();
                        next_chain.push(edge.dst_id.clone());
                        let mut next_rels = rels.clone();
                        next_rels.push(edge.relation_type.clone());
                        queue.push_back((next_chain, next_rels, next_inh, next_unc));
                    }
                }
            }
        }

        let obs_edges = found_for_sig.iter().map(|p| p.hop_count).max().unwrap_or(anchors.len());
        let verdict = evaluate_finding_hot_verdict(sig, obs_edges, domain_brier_ema, seq);
        seq = seq.saturating_add(1);
        verdicts.push(verdict);
        attack_paths.extend(found_for_sig);
    }

    attack_paths.sort_by(|a, b| {
        b.escalated_to_toxic_p0
            .cmp(&a.escalated_to_toxic_p0)
            .then_with(|| b.effective_exposure_score.total_cmp(&a.effective_exposure_score))
            .then_with(|| a.path_id.cmp(&b.path_id))
    });

    let counterfactual_remediations = compute_counterfactual_remediation_plan(&attack_paths);
    let min_cut_bundles = compute_greedy_k_cut_bundles(&attack_paths, 3);
    let crown_jewel_blast_radius = compute_crown_jewel_blast_radius(&attack_paths);

    let ignited_count = verdicts.iter().filter(|v| v.awareness_ignited).count();
    let tot_triggered_count = verdicts.iter().filter(|v| v.tot_active).count();
    let misrepresentation_blocked_count = verdicts
        .iter()
        .filter(|v| v.misrepresentation_blocked)
        .count();
    let toxic_chained_paths_count = attack_paths
        .iter()
        .filter(|p| p.escalated_to_toxic_p0)
        .count();
    let uncertain_control_paths_count = attack_paths
        .iter()
        .filter(|p| !p.uncertain_controls.is_empty())
        .count();
    let zombie_habit_veto = findings.iter().any(|f| f.repeated_unimproved_scans >= 3);
    let brier_clamped = round4(clamp01_finite(domain_brier_ema, 0.25));
    let paradigm_shift_required = zombie_habit_veto || brier_clamped >= 0.36;

    let calibration = HotVulnerabilityCalibrationContract {
        domain_slug: String::from("code-security-hot-ontology"),
        findings_evaluated: verdicts.len(),
        ignited_count,
        tot_triggered_count,
        misrepresentation_blocked_count,
        toxic_chained_paths_count,
        uncertain_control_paths_count,
        rolling_brier_ema: brier_clamped,
        zombie_habit_veto,
        paradigm_shift_required,
        settled_tickets_count,
        negative_conformance_count: misrepresentation_blocked_count,
        brier_source: brier_source.to_owned(),
        ontology_nodes_indexed: anchor_index.nodes.len(),
        ontology_edges_indexed: indexed_edges,
        anchored_findings_count,
        unanchored_findings_count: verdicts.len().saturating_sub(anchored_findings_count),
        signals_truncated: false,
        omitted_signals_count: 0,
        topology_source: String::from("live_ontology_subgraph"),
        bitemporal_as_of_iso: String::new(),
        adjudication_query_status: String::from(if settled_tickets_count > 0 { "ok" } else { "empty" }),
        tot_resweep_executed_count: verdicts.iter().filter(|v| v.sweeps_executed >= 2).count(),
        tot_resweep_corroborated_count: verdicts.iter().filter(|v| v.tot_resweep_corroborated).count(),
        hyperedges_evaluated: attack_paths.iter().filter(|p| p.hyperedge.is_some()).count(),
        evaluation_elapsed_us: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
        topology_freshness_seconds: None,
        topology_stale: false,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    };

    HotOntologySecurityReport {
        verdicts,
        attack_paths,
        counterfactual_remediations,
        min_cut_bundles,
        crown_jewel_blast_radius,
        calibration,
    }
}

/// The number of links from each resource to the nearest crown jewel. A resource that reaches
/// none within the path limit is absent.
fn hops_to_nearest_crown_jewel<'a>(
    node_map: &BTreeMap<&'a str, &'a OntologySecurityNode>,
    adj: &BTreeMap<&'a str, Vec<&'a OntologySecurityEdge>>,
) -> BTreeMap<&'a str, usize> {
    let mut sources: BTreeMap<&str, Vec<&'a str>> = BTreeMap::new();
    for (&src, edges) in adj {
        for edge in edges {
            sources.entry(edge.dst_id.as_str()).or_default().push(src);
        }
    }
    let mut hops: BTreeMap<&'a str, usize> = BTreeMap::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();
    for (&id, node) in node_map {
        if node.is_crown_jewel || is_crown_jewel_type(&node.resource_type, &node.name) {
            hops.insert(id, 0);
            queue.push_back(id);
        }
    }
    while let Some(id) = queue.pop_front() {
        let next = hops[id] + 1;
        if next >= MAX_ATTACK_PATH_HOPS {
            continue;
        }
        for &src in sources.get(id).into_iter().flatten() {
            if !hops.contains_key(src) {
                hops.insert(src, next);
                queue.push_back(src);
            }
        }
    }
    hops
}

/// Computes Reverse Crown-Jewel Blast Radius: aggregates all discovered attack paths BY target
/// Crown Jewel (`KeyVault`, `Postgres`, `Storage`) so security leaders immediately see which
/// code findings and entry workloads threaten each crown-jewel asset.
#[must_use]
pub fn compute_crown_jewel_blast_radius(
    paths: &[ChainedAttackPathContract],
) -> Vec<CrownJewelBlastRadiusContract> {
    let mut grouped: BTreeMap<String, Vec<&ChainedAttackPathContract>> = BTreeMap::new();
    for p in paths {
        grouped
            .entry(p.crown_jewel_target.clone())
            .or_default()
            .push(p);
    }
    let mut out: Vec<CrownJewelBlastRadiusContract> = Vec::with_capacity(grouped.len());
    for (cj, items) in grouped {
        let toxic_p0_paths = items.iter().filter(|p| p.escalated_to_toxic_p0).count();
        let min_hop_distance = items.iter().map(|p| p.hop_count).min().unwrap_or(0);
        let max_exposure_score = items
            .iter()
            .map(|p| p.effective_exposure_score)
            .fold(0.0_f64, f64::max);
        let uncertain_controls_count: usize = items.iter().map(|p| p.uncertain_controls.len()).sum();
        let mut fids: BTreeSet<String> = BTreeSet::new();
        let mut entries: BTreeSet<String> = BTreeSet::new();
        for p in &items {
            fids.insert(p.finding_id.clone());
            if let Some(first) = p.node_chain.first() {
                entries.insert(first.clone());
            }
        }
        let probs: Vec<f64> = items.iter().map(|p| p.effective_exposure_score).collect();
        let low_probs: Vec<f64> = items.iter().map(|p| p.conformal_risk_interval[0]).collect();
        let high_probs: Vec<f64> = items.iter().map(|p| p.conformal_risk_interval[1]).collect();
        out.push(CrownJewelBlastRadiusContract {
            crown_jewel_name: cj,
            total_attack_paths: items.len(),
            toxic_p0_paths,
            min_hop_distance,
            max_exposure_score: round4(max_exposure_score),
            noisy_or_compromise_probability: compute_noisy_or_risk(&probs),
            conformal_risk_interval: [compute_noisy_or_risk(&low_probs), compute_noisy_or_risk(&high_probs)],
            exposed_finding_ids: fids.into_iter().take(20).collect(),
            entry_workloads: entries.into_iter().take(12).collect(),
            uncertain_controls_count,
        });
    }
    out.sort_by(|a, b| {
        b.toxic_p0_paths
            .cmp(&a.toxic_p0_paths)
            .then_with(|| b.max_exposure_score.total_cmp(&a.max_exposure_score))
            .then_with(|| a.crown_jewel_name.cmp(&b.crown_jewel_name))
    });
    out
}

/// Compares baseline vs candidate attack-path snapshots to isolate newly opened Toxic P0 paths,
/// remediated paths, Brier calibration drift, and posture regressions.
#[must_use]
pub fn diff_hot_attack_paths(
    base_paths: &[ChainedAttackPathContract],
    head_paths: &[ChainedAttackPathContract],
    base_brier: f64,
    head_brier: f64,
) -> AttackPathDriftReportContract {
    let base_ids: BTreeSet<String> = base_paths.iter().map(|p| p.path_id.clone()).collect();
    let head_ids: BTreeSet<String> = head_paths.iter().map(|p| p.path_id.clone()).collect();
    let newly_opened_paths: Vec<String> = head_ids.difference(&base_ids).cloned().collect();
    let newly_opened_toxic_p0_paths: Vec<String> = head_paths
        .iter()
        .filter(|p| p.escalated_to_toxic_p0 && !base_ids.contains(&p.path_id))
        .map(|p| p.path_id.clone())
        .collect();
    let remediated_paths: Vec<String> = base_ids.difference(&head_ids).cloned().collect();
    let brier_delta = round4(clamp01_finite(head_brier, 0.0) - clamp01_finite(base_brier, 0.0));
    let security_posture_regressed = !newly_opened_toxic_p0_paths.is_empty()
        || head_paths.len() > base_paths.len();

    AttackPathDriftReportContract {
        base_paths_count: base_paths.len(),
        head_paths_count: head_paths.len(),
        newly_opened_paths,
        newly_opened_toxic_p0_paths,
        remediated_paths,
        brier_delta,
        security_posture_regressed,
        execution_authority: false,
    }
}

/// Computes Greedy K-Cut multi-intervention bundles (`k = 1..=max_k`) that maximize cumulative
/// crown-jewel risk reduction across all discovered attack paths.
#[must_use]
pub fn compute_greedy_k_cut_bundles(
    paths: &[ChainedAttackPathContract],
    max_k: usize,
) -> Vec<MinCutBundleContract> {
    if paths.is_empty() || max_k == 0 {
        return Vec::new();
    }
    let total_risk: f64 = paths.iter().map(|p| p.effective_exposure_score).sum();
    if !total_risk.is_finite() || total_risk <= 0.0 {
        return Vec::new();
    }

    // Build candidate node -> (action_kind, set of path indices covered).
    let mut cands: BTreeMap<String, (String, BTreeSet<usize>)> = BTreeMap::new();
    for (pidx, p) in paths.iter().enumerate() {
        for (hidx, nid) in p.node_chain.iter().enumerate() {
            let kind = if hidx == 0 {
                "harden_workload_or_base_image"
            } else if hidx + 1 == p.node_chain.len() {
                "restrict_crown_jewel_policy"
            } else {
                "narrow_identity_or_netpol"
            };
            cands
                .entry(nid.clone())
                .or_insert_with(|| (kind.to_owned(), BTreeSet::new()))
                .1
                .insert(pidx);
        }
    }

    let mut covered: BTreeSet<usize> = BTreeSet::new();
    let mut chosen_actions: Vec<String> = Vec::new();
    let mut chosen_targets: Vec<String> = Vec::new();
    let mut bundles: Vec<MinCutBundleContract> = Vec::new();

    for k in 1..=max_k {
        let mut best_choice: Option<(String, String, f64, Vec<usize>)> = None;
        for (target, (kind, pset)) in &cands {
            if chosen_targets.contains(target) {
                continue;
            }
            let newly_covered: Vec<usize> = pset
                .iter()
                .copied()
                .filter(|idx| !covered.contains(idx))
                .collect();
            if newly_covered.is_empty() {
                continue;
            }
            let gain: f64 = newly_covered
                .iter()
                .map(|&idx| paths[idx].effective_exposure_score)
                .sum();
            let replace = match &best_choice {
                None => true,
                Some((bt, _, bg, _)) => gain > *bg || ((gain - *bg).abs() < 1e-9 && target < bt),
            };
            if replace {
                best_choice = Some((target.clone(), kind.clone(), gain, newly_covered));
            }
        }
        let Some((target, kind, _gain, newly_covered)) = best_choice else {
            break;
        };
        for idx in newly_covered {
            covered.insert(idx);
        }
        chosen_actions.push(format!("do({kind} on {target})"));
        chosen_targets.push(target);
        let cum_ite: f64 = covered
            .iter()
            .map(|&idx| paths[idx].effective_exposure_score)
            .sum();
        let cum_pct = round4(((cum_ite / total_risk) * 100.0).clamp(0.0, 100.0));
        bundles.push(MinCutBundleContract {
            k,
            actions: chosen_actions.clone(),
            target_nodes: chosen_targets.clone(),
            total_paths_severed: covered.len(),
            total_paths: paths.len(),
            combined_risk_reduction_ite: round4(cum_ite),
            combined_risk_reduction_pct: cum_pct,
            execution_authority: false,
        });
        if covered.len() >= paths.len() {
            break;
        }
    }
    bundles
}

/// Projects discovered multi-hop attack paths into a flow-conserving Pearl `CausalGraph` DAG and
/// executes Pearl Rung-3 Abduction-Action-Prediction (`evaluate_counterfactual`) plus Noisy-OR
/// multi-path risk reduction to rank Minimum-Cut remediations by exact ITE.
#[must_use]
pub fn compute_counterfactual_remediation_plan(
    paths: &[ChainedAttackPathContract],
) -> Vec<CounterfactualRemediationContract> {
    compute_counterfactual_remediation_plan_rung3(paths)
}

