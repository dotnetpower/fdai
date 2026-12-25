//! Product Chat Pre-Flight Ontology-Causal, Higher-Order Thought (HOT), and Sutton Continual RL Bridge.
//!
//! Closes three cognitive wiring gaps in FDAI Console Chat (`/api/v1/chat`):
//! 1. Direct live 3-hop `ontology_link` (`multihop_graph`) -> `fdai_domain_core::causal_ontology::CausalGraph`
//!    Pearl Rung 2 (`do_intervention`) + Rung 3 (`evaluate_counterfactual`) inference.
//! 2. Pre-Flight HOT (`evaluate_pre_reasoning_meta` + `bind_higher_order_thought`) executed BEFORE
//!    LLM generation to actively trigger deeper 3-hop ontology expansion and emit structured guidance.
//! 3. Read-only Sutton Continual RL (`ContinualRlPolicyEngine`, `self_reward = 0.0`,
//!    `execution_authority = false`) cognitive option recommendation injected into pre-LLM context
//!    and surfaced in the SSE `constitutional` receipt.

use super::*;
use fdai_domain_core::causal_ontology::CausalGraph;
use fdai_domain_core::continual_options::{
    compute_dynamic_hot_and_causal_signals, encode_agnostic_state_features,
};
use fdai_domain_core::higher_order_monitor::{
    bind_higher_order_thought, compute_recurrent_convergence, evaluate_pre_reasoning_meta,
    DEFAULT_IGNITION_THRESHOLD,
};
use std::collections::{BTreeMap, BTreeSet};

/// Result of running Pearl Rung 2/3 causal inference directly over live Postgres 3-hop `ontology_link` edges.
#[derive(Clone, Debug)]
pub(super) struct OntologyGraphCausalReceipt {
    pub source: &'static str,
    pub live_node_count: usize,
    pub live_edge_count: usize,
    pub treatment_node: String,
    pub outcome_node: String,
    pub rung2_severed_edges: usize,
    pub rung2_post_intervention_outcome: f64,
    pub rung3_factual_outcome: f64,
    pub rung3_counterfactual_outcome: f64,
    pub rung3_ite: f64,
    pub pn_est: f64,
    pub ps_est: f64,
    pub empirical_coverage_ratio: f64,
    pub empirical_pn_verified: Option<f64>,
    pub evidence_basis: &'static str,
    pub requires_telemetry_corroboration: bool,
    pub feedback_loops_detected: usize,
    pub feedback_converged: Option<bool>,
    pub feedback_final_pressure: Option<f64>,
    pub whitelist_ids: Vec<String>,
}

impl OntologyGraphCausalReceipt {
    #[must_use]
    pub(super) fn to_json(&self) -> Value {
        json!({
            "source": self.source,
            "evidence_basis": self.evidence_basis,
            "requires_telemetry_corroboration": self.requires_telemetry_corroboration,
            "feedback_loops_detected": self.feedback_loops_detected,
            "feedback_converged": self.feedback_converged,
            "feedback_final_pressure": self.feedback_final_pressure.map(|v| (v * 10_000.0).round() / 10_000.0),
            "live_node_count": self.live_node_count,
            "live_edge_count": self.live_edge_count,
            "treatment_node": self.treatment_node,
            "outcome_node": self.outcome_node,
            "rung2_severed_edges": self.rung2_severed_edges,
            "rung2_post_intervention_outcome": (self.rung2_post_intervention_outcome * 10_000.0).round() / 10_000.0,
            "rung3_factual_outcome": (self.rung3_factual_outcome * 10_000.0).round() / 10_000.0,
            "rung3_counterfactual_outcome": (self.rung3_counterfactual_outcome * 10_000.0).round() / 10_000.0,
            "rung3_ite": (self.rung3_ite * 10_000.0).round() / 10_000.0,
            "pn_est": (self.pn_est * 10_000.0).round() / 10_000.0,
            "ps_est": (self.ps_est * 10_000.0).round() / 10_000.0,
            "empirical_coverage_ratio": (self.empirical_coverage_ratio * 10_000.0).round() / 10_000.0,
            "empirical_pn_verified": self.empirical_pn_verified.map(|v| (v * 10_000.0).round() / 10_000.0),
            "execution_authority": false,
        })
    }
}

/// Complete pre-flight cognitive bundle computed BEFORE calling the upstream LLM.
#[derive(Clone, Debug)]
pub(super) struct ChatPreflightCognitiveReceipt {
    pub prompt_block: String,
    pub whitelist_ids: Vec<String>,
    pub needs_deep_ontology_sweep: bool,
    pub ontology_causal: OntologyGraphCausalReceipt,
    pub preflight_hot_json: Value,
    pub sutton_rl_json: Value,
}

fn short_ontology_node_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .chars()
        .take(64)
        .collect()
}

fn causal_weight_for_link_type(link_type: &str) -> f64 {
    let lt = link_type.trim().to_ascii_lowercase();
    if lt.contains("depends") || lt.contains("attached") || lt.contains("uses") {
        0.78
    } else if lt.contains("route") || lt.contains("peer") || lt.contains("connect") {
        0.70
    } else if lt.contains("protect") || lt.contains("guard") || lt.contains("policy") {
        0.62
    } else if lt.contains("contain") {
        0.48
    } else {
        0.58
    }
}

fn has_directed_path(adj: &BTreeMap<String, Vec<String>>, start: &str, target: &str) -> bool {
    if start == target {
        return true;
    }
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut stack: Vec<&str> = vec![start];
    while let Some(cur) = stack.pop() {
        if cur == target {
            return true;
        }
        if !visited.insert(cur) {
            continue;
        }
        if let Some(nexts) = adj.get(cur) {
            for nxt in nexts {
                if !visited.contains(nxt.as_str()) {
                    stack.push(nxt.as_str());
                }
            }
        }
    }
    false
}

fn find_deepest_reachable_sink(
    adj: &BTreeMap<String, Vec<String>>,
    out_degree: &BTreeMap<String, usize>,
    root: &str,
) -> Option<String> {
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut queue: std::collections::VecDeque<(&str, usize)> = std::collections::VecDeque::new();
    visited.insert(root);
    queue.push_back((root, 0));
    let mut best: Option<(usize, usize, &str)> = None;
    while let Some((cur, depth)) = queue.pop_front() {
        if depth > 0 {
            let is_sink = usize::from(out_degree.get(cur).copied().unwrap_or(0) == 0);
            let cand = (depth, is_sink, cur);
            if best.is_none_or(|b| (cand.0, cand.1) > (b.0, b.1)) {
                best = Some(cand);
            }
        }
        if depth < 4 {
            if let Some(nexts) = adj.get(cur) {
                for nxt in nexts {
                    if visited.insert(nxt.as_str()) {
                        queue.push_back((nxt.as_str(), depth + 1));
                    }
                }
            }
        }
    }
    best.map(|(_, _, n)| n.to_string())
}

/// Build a real `fdai_domain_core::causal_ontology::CausalGraph` directly from live Postgres
/// 3-hop `ontology_link` JSON (`multihop_graph`) and run Pearl Rung 2 (`do_intervention`)
/// + Rung 3 (`evaluate_counterfactual`). Falls back to `run_causal_and_twin_analysis` only when
/// zero live ontology edges are present.
#[must_use]
pub(super) fn run_ontology_graph_causal_analysis(
    prompt: &str,
    multihop_graph: &Value,
    overlap_count: usize,
    failed_pe_count: usize,
    unprotected_subnet_count: usize,
) -> OntologyGraphCausalReceipt {
    let edges_arr = multihop_graph
        .get("edges")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut graph = CausalGraph::default();
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut out_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cycle_edges: Vec<(String, String, f64)> = Vec::new();
    let mut whitelist_ids: Vec<String> = Vec::new();
    let mut first_edge_pair: Option<(String, String)> = None;

    for e in edges_arr.iter().take(32) {
        let raw_from = e.get("from_id").and_then(Value::as_str).unwrap_or("");
        let raw_to = e.get("to_id").and_then(Value::as_str).unwrap_or("");
        let link_type = e
            .get("link_type")
            .and_then(Value::as_str)
            .unwrap_or("linked_to");
        // A workload links to what it depends on, and trouble there is what reaches the workload.
        let (cause, effect) = if crate::repos::governance::impact_runs_to_holder(link_type) {
            (raw_to, raw_from)
        } else {
            (raw_from, raw_to)
        };
        let src = short_ontology_node_label(cause);
        let dst = short_ontology_node_label(effect);
        if src.is_empty() || dst.is_empty() || src == dst {
            continue;
        }
        if seen_edges.contains(&(src.clone(), dst.clone())) {
            continue;
        }
        // Strict k-hop DAG acyclicity guard: route cycle-closing edges to dynamical feedback solver
        // instead of discarding feedback-loop topology signal.
        if has_directed_path(&adj, &dst, &src) {
            let cyc_w = e
                .get("granger_r2_gain")
                .or_else(|| e.get("causal_weight"))
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1.0)
                .unwrap_or_else(|| causal_weight_for_link_type(link_type));
            cycle_edges.push((src, dst, cyc_w));
            continue;
        }
        let empirical_w = e
            .get("granger_r2_gain")
            .or_else(|| e.get("causal_weight"))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 10.0);
        let w = empirical_w.unwrap_or_else(|| causal_weight_for_link_type(link_type));
        let edge_inh_owned: Vec<String> = e
            .get("unless_inhibitors")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec![String::from("zero_trust_nsg_guard")]);
        let edge_inh_refs: Vec<&str> = edge_inh_owned.iter().map(String::as_str).collect();
        graph.add_edge(&src, &dst, w, &edge_inh_refs);
        adj.entry(src.clone()).or_default().push(dst.clone());
        seen_edges.insert((src.clone(), dst.clone()));
        *out_degree.entry(src.clone()).or_insert(0) += 1;
        *in_degree.entry(dst.clone()).or_insert(0) += 1;
        if first_edge_pair.is_none() {
            first_edge_pair = Some((src.clone(), dst.clone()));
        }
        if whitelist_ids.len() < 16 {
            if !whitelist_ids.contains(&src) {
                whitelist_ids.push(src);
            }
            if !whitelist_ids.contains(&dst) {
                whitelist_ids.push(dst);
            }
        }
    }

    if seen_edges.is_empty() {
        let fb = run_causal_and_twin_analysis(
            prompt,
            overlap_count,
            failed_pe_count,
            unprotected_subnet_count,
        );
        let mut wl = vec![fb.treatment_node.clone(), fb.outcome_node.clone()];
        for b in &fb.twin_simulation.branches {
            wl.push(b.branch_id.clone());
            wl.push(b.action_type_id.clone());
        }
        return OntologyGraphCausalReceipt {
            source: "network_posture_fallback",
            live_node_count: 0,
            live_edge_count: 0,
            treatment_node: fb.treatment_node,
            outcome_node: fb.outcome_node,
            rung2_severed_edges: fb.rung2_severed_edges,
            rung2_post_intervention_outcome: fb.rung2_post_intervention_outcome,
            rung3_factual_outcome: fb.rung3_factual_outcome,
            rung3_counterfactual_outcome: fb.rung3_counterfactual_outcome,
            rung3_ite: fb.rung3_individual_treatment_effect,
            pn_est: fb.probability_of_necessity_est,
            ps_est: fb.probability_of_sufficiency_est,
            empirical_coverage_ratio: 0.0,
            empirical_pn_verified: None,
            evidence_basis: "network_posture_fallback_unverified",
            requires_telemetry_corroboration: true,
            feedback_loops_detected: 0,
            feedback_converged: None,
            feedback_final_pressure: None,
            whitelist_ids: wl,
        };
    }

    let prompt_low = prompt.to_ascii_lowercase();
    let treatment_node = out_degree
        .iter()
        .max_by_key(|(node, deg)| {
            let prompt_hit = usize::from(prompt_low.contains(&node.to_ascii_lowercase()));
            (prompt_hit, **deg)
        })
        .map(|(n, _)| n.clone())
        .or_else(|| first_edge_pair.as_ref().map(|(s, _)| s.clone()))
        .unwrap_or_else(|| String::from("ontology_root"));

    // Pick the deepest reachable downstream sink from treatment_node for multi-hop blast-radius Rung 2/3.
    let outcome_node = find_deepest_reachable_sink(&adj, &out_degree, &treatment_node)
        .or_else(|| {
            in_degree
                .iter()
                .filter(|(n, _)| *n != &treatment_node)
                .max_by_key(|(_, deg)| **deg)
                .map(|(n, _)| n.clone())
        })
        .unwrap_or_else(|| String::from("ontology_target"));

    let telemetry_map = multihop_graph
        .get("node_telemetry")
        .and_then(Value::as_object);
    let has_empirical_edge_weights = edges_arr.iter().take(32).any(|e| {
        e.get("granger_r2_gain")
            .or_else(|| e.get("causal_weight"))
            .and_then(Value::as_f64)
            .is_some_and(|v| v.is_finite() && v > 0.0)
    });
    let mut empirical_nodes_matched = 0usize;
    let anomaly_pressure = ((overlap_count + failed_pe_count + unprotected_subnet_count) as f64
        * 0.18)
        .clamp(0.15, 0.90);
    let mut observed: BTreeMap<String, f64> = BTreeMap::new();
    for node in &graph.nodes {
        if let Some(tv) = telemetry_map
            .and_then(|m| m.get(node))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            empirical_nodes_matched += 1;
            observed.insert(node.clone(), tv.clamp(0.0, 1.0));
            continue;
        }
        let v = if node == &treatment_node {
            (0.45 + anomaly_pressure * 0.5).clamp(0.10, 0.95)
        } else if node == &outcome_node {
            (0.35 + anomaly_pressure * 0.55).clamp(0.10, 0.95)
        } else {
            0.30
        };
        observed.insert(node.clone(), v);
    }
    let empirically_grounded = has_empirical_edge_weights && empirical_nodes_matched >= 2;

    let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    if let Some(obs_inh) = multihop_graph
        .get("observed_inhibitor_states")
        .and_then(Value::as_object)
    {
        for (k, v) in obs_inh {
            inhibitors.insert(k.clone(), v.as_bool());
        }
    }
    let guard_state = if overlap_count == 0 && failed_pe_count == 0 && unprotected_subnet_count == 0
    {
        None
    } else {
        Some(unprotected_subnet_count == 0 && failed_pe_count == 0)
    };
    inhibitors
        .entry(String::from("zero_trust_nsg_guard"))
        .or_insert(guard_state);

    let empty_exog = BTreeMap::new();
    let (severed, post_outcome) = match graph.do_intervention(
        &treatment_node,
        0.05,
        Some(&outcome_node),
        &empty_exog,
        &inhibitors,
    ) {
        Ok(r) => (
            r.severed_incoming_edges,
            r.post_intervention_values
                .get(&outcome_node)
                .copied()
                .unwrap_or(0.0),
        ),
        Err(_) => (0, 0.0),
    };

    let (factual, counterfactual, ite, pn_est, ps_est) = match graph.evaluate_counterfactual(
        &observed,
        &treatment_node,
        0.05,
        &outcome_node,
        &inhibitors,
    ) {
        Ok(c) => {
            let f = c.factual_outcome;
            let cf = c.counterfactual_outcome;
            let ite = c.individual_treatment_effect;
            let pn = (ite.abs() / f.max(0.15)).clamp(0.05, 0.99);
            let ps = ((f - cf).max(0.0) / f.max(0.15)).clamp(0.05, 0.99);
            (f, cf, ite, pn, ps)
        }
        Err(_) => (0.0, 0.0, 0.0, 0.0, 0.0),
    };

    let (feedback_converged, feedback_final_pressure) = if cycle_edges.is_empty() {
        (None, None)
    } else {
        let mut dyn_edges: Vec<fdai_domain_core::causal_ontology::DynamicalCausalEdge> = graph
            .edges
            .iter()
            .map(|e| fdai_domain_core::causal_ontology::DynamicalCausalEdge {
                from: e.from.clone(),
                to: e.to.clone(),
                weight: e.weight,
                polarity: fdai_domain_core::causal_ontology::CausalPolarity::Excitatory,
                mechanism: fdai_domain_core::causal_ontology::CausalMechanismKind::Linear,
                lag_steps: 1,
                unless_inhibitors: e.unless_inhibitors.clone(),
            })
            .collect();
        for (cs, cd, cw) in &cycle_edges {
            dyn_edges.push(fdai_domain_core::causal_ontology::DynamicalCausalEdge {
                from: cs.clone(),
                to: cd.clone(),
                weight: *cw,
                polarity: fdai_domain_core::causal_ontology::CausalPolarity::Excitatory,
                mechanism:
                    fdai_domain_core::causal_ontology::CausalMechanismKind::PiecewiseSaturation {
                        threshold: 0.80,
                        knee_gain: 0.35,
                    },
                lag_steps: 1,
                unless_inhibitors: vec![String::from("zero_trust_nsg_guard")],
            });
        }
        match fdai_domain_core::causal_ontology::simulate_time_unrolled_feedback(
            &dyn_edges,
            &observed,
            &treatment_node,
            0.05,
            6,
            0.65,
            &inhibitors,
        ) {
            Ok(fb) => (
                Some(fb.converged),
                fb.final_values
                    .get(&outcome_node)
                    .copied()
                    .filter(|v| v.is_finite()),
            ),
            Err(_) => (None, None),
        }
    };

    OntologyGraphCausalReceipt {
        source: "live_ontology_3hop_graph",
        live_node_count: graph.nodes.len(),
        live_edge_count: seen_edges.len(),
        treatment_node,
        outcome_node,
        rung2_severed_edges: severed,
        rung2_post_intervention_outcome: post_outcome,
        rung3_factual_outcome: factual,
        rung3_counterfactual_outcome: counterfactual,
        rung3_ite: ite,
        pn_est,
        ps_est,
        empirical_coverage_ratio: if graph.nodes.is_empty() {
            0.0
        } else {
            (empirical_nodes_matched as f64 / graph.nodes.len() as f64).clamp(0.0, 1.0)
        },
        empirical_pn_verified: if empirically_grounded {
            Some(pn_est)
        } else {
            None
        },
        evidence_basis: if empirically_grounded {
            "empirical_telemetry_and_causal_evidence"
        } else {
            "structural_topology_prior_unverified"
        },
        requires_telemetry_corroboration: !empirically_grounded,
        feedback_loops_detected: cycle_edges.len(),
        feedback_converged,
        feedback_final_pressure,
        whitelist_ids,
    }
}

/// Expands fallback ontology seed IDs for a bounded 2nd-pass Pre-Flight HOT deep sweep
/// whenever the initial 3-hop query returned 0 live edges and HOT demands deeper coverage.
#[must_use]
pub(super) fn expand_preflight_ontology_seeds(
    ev: &ChatDbEvidence,
    existing_seeds: &[String],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = existing_seeds
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut push_candidate = |raw_id: &str, raw_name: &str| {
        if out.len() >= 6 {
            return;
        }
        let cand = if !raw_id.trim().is_empty() {
            raw_id.trim()
        } else {
            raw_name.trim()
        };
        if cand.is_empty() {
            return;
        }
        let key = cand.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(cand.to_string());
        }
    };
    for r in &ev.state_anomalies {
        push_candidate(&r.id, &r.name);
    }
    for r in &ev.scoped_rg_resources {
        push_candidate(&r.id, &r.name);
    }
    for r in &ev.matched_resources {
        push_candidate(&r.id, &r.name);
    }
    for r in &ev.key_workload_states {
        push_candidate(&r.id, &r.name);
    }
    out
}

/// Decides whether the expensive pre-flight 3-hop recursive ontology walk + empirical enrichment
/// (`query_multihop_ontology_graph`) is warranted for this turn.
/// Simple read-only inventory/list/summary queries and non-resource ledger focus queries (such as
/// detection-readiness, policy evaluation, HIL, code security, or audit items) already have complete
/// measured data from Step 2; running 2x 3-hop DB sweeps there adds 1.0-1.5s of latency with zero
/// topology edges.
#[must_use]
pub(super) fn prompt_needs_preflight_multihop_graph(
    prompt: &str,
    semantic_form: Option<&fdai_domain_core::conversation_grounding::SemanticQuestionForm>,
    tool_bundle: &AutonomousToolBundle,
    is_non_resource_focus: bool,
) -> bool {
    if tool_bundle.network_report.is_some() {
        return true;
    }
    let p_lc = prompt.to_ascii_lowercase();
    let explicit_topology_ask = prompt.contains("계통")
        || prompt.contains("의존")
        || prompt.contains("연결")
        || prompt.contains("파급")
        || prompt.contains("토폴로지")
        || prompt.contains("전파")
        || p_lc.contains("topology")
        || p_lc.contains("dependenc")
        || p_lc.contains("blast")
        || p_lc.contains("lineage")
        || p_lc.contains("propagat");
    if is_non_resource_focus {
        return explicit_topology_ask;
    }
    if semantic_form.is_some_and(|f| f.needs_inference || f.needs_forecast) {
        return true;
    }
    explicit_topology_ask
        || prompt.contains("영향")
        || prompt.contains("원인")
        || prompt.contains("인과")
        || prompt.contains("예측")
        || prompt.contains("상관")
        || p_lc.contains("causal")
        || p_lc.contains("root cause")
        || p_lc.contains("forecast")
        || p_lc.contains("correlat")
}

/// Evaluates Pre-Flight HOT + live Ontology-Graph Causality + read-only Sutton Continual RL
/// BEFORE calling the upstream LLM in Product Chat (`/api/v1/chat`).
#[must_use]
pub(super) fn evaluate_chat_preflight_hot_and_rl(
    workspace_root: Option<&std::path::Path>,
    req: &ParsedStreamRequest,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
    multihop_graph: &Value,
) -> ChatPreflightCognitiveReceipt {
    let overlap_count = tools
        .network_report
        .as_ref()
        .map(|n| n.cidr_overlaps.len())
        .unwrap_or(0);
    let failed_pe_count = tools
        .network_report
        .as_ref()
        .map(|n| n.pe_failed.len() + n.pe_disconnected.len())
        .unwrap_or(0);
    let unprotected_subnet_count = tools
        .network_report
        .as_ref()
        .map(|n| {
            n.subnets_without_nsg
                .iter()
                .filter(|s| !s.is_azure_exempt)
                .count()
        })
        .unwrap_or(0);

    let ontology_causal = run_ontology_graph_causal_analysis(
        &req.prompt,
        multihop_graph,
        overlap_count,
        failed_pe_count,
        unprotected_subnet_count,
    );

    let resources_total = ev.map(|e| e.resources_total as usize).unwrap_or(0);
    let anomalies = ev.map(|e| e.state_anomalies.len()).unwrap_or(0)
        + overlap_count
        + failed_pe_count
        + unprotected_subnet_count;
    let observed_edges = ontology_causal.live_edge_count + tools.tool_cards.len();
    let err_density = if resources_total == 0 {
        0.50
    } else {
        ((anomalies as f64) / (resources_total.min(40) as f64)).clamp(0.05, 0.95)
    };
    let delta_obs = if ontology_causal.live_edge_count > 0 {
        0.25
    } else if resources_total > 0 {
        0.10
    } else {
        -0.15
    };
    let dyn_mod = compute_dynamic_hot_and_causal_signals(
        resources_total.min(16),
        err_density,
        delta_obs,
        u32::from(ontology_causal.live_edge_count == 0 && resources_total == 0),
        0.0,
    );

    // Independent empirical verification rate (eliminates `s1_confidence + 0.04` self-echo)
    // and real Postgres `hot_domain_calibration_state` Brier EMA when settled history exists.
    let empirical_tel_nodes = multihop_graph
        .get("empirical_telemetry_nodes")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let total_graph_nodes = ontology_causal.live_node_count.max(1);
    let empirical_verify_rate = if !ontology_causal.requires_telemetry_corroboration {
        ((empirical_tel_nodes as f64 / total_graph_nodes as f64) * 0.65 + 0.30).clamp(0.25, 0.95)
    } else if empirical_tel_nodes > 0 {
        ((empirical_tel_nodes as f64 / total_graph_nodes as f64) * 0.55).clamp(0.15, 0.70)
    } else if ontology_causal.live_edge_count > 0 {
        0.35
    } else {
        0.10
    };
    let domain_brier_ema = multihop_graph
        .get("hot_calibration_brier_ema")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .unwrap_or_else(|| dyn_mod.hot_drift.clamp(0.06, 0.45));
    let open_preventive_gaps = multihop_graph
        .get("open_preventive_guard_gaps")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let active_operational_alerts = multihop_graph
        .get("active_operational_alerts")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let unauthorized_changes_open = multihop_graph
        .get("unauthorized_changes_open")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let hot_pre = evaluate_pre_reasoning_meta(
        &format!("s1-preflight-{}", req.session_id),
        usize::from(resources_total > 0) + usize::from(empirical_tel_nodes > 0),
        2,
        observed_edges.min(4),
        4,
        domain_brier_ema,
        if req.tier.eq_ignore_ascii_case("t2") {
            3
        } else {
            1
        },
    );
    let convergence = compute_recurrent_convergence(
        observed_edges.min(4),
        dyn_mod.s1_confidence,
        Some(empirical_verify_rate),
        usize::from(hot_pre.tot_active)
            + usize::from(ontology_causal.requires_telemetry_corroboration),
        true,
    );
    let binding = bind_higher_order_thought(
        &hot_pre,
        dyn_mod.s1_confidence,
        convergence,
        DEFAULT_IGNITION_THRESHOLD,
        domain_brier_ema.min(0.45),
        1,
    );
    let needs_deep_ontology_sweep =
        hot_pre.tot_active || hot_pre.recommended_sweeps >= 2 || !binding.awareness_ignited;

    let rl_features = encode_agnostic_state_features(
        err_density,
        delta_obs,
        u32::from(ontology_causal.live_edge_count == 0),
        dyn_mod.hot_drift,
        ontology_causal.pn_est,
        0.50,
    );
    let (rl_decision, distilled_seq) = chat_benchmark::select_shared_continual_rl_option(
        workspace_root,
        &rl_features,
        dyn_mod.exploration_temperature,
    );

    let preflight_hot_json = json!({
        "phase": "pre_flight_before_llm",
        "s1_state_id": hot_pre.s1_state_id,
        "fok_score": hot_pre.fok_score,
        "edge_completeness": hot_pre.edge_completeness,
        "tot_active": hot_pre.tot_active,
        "recommended_sweeps": hot_pre.recommended_sweeps,
        "needs_deep_ontology_sweep": needs_deep_ontology_sweep,
        "recurrent_convergence": convergence,
        "calibrated_confidence": binding.calibrated_confidence,
        "hot_drift": dyn_mod.hot_drift,
        "domain_brier_ema": domain_brier_ema,
        "independent_verify_rate": (empirical_verify_rate * 10_000.0).round() / 10_000.0,
        "open_preventive_guard_gaps": open_preventive_gaps,
        "active_operational_alerts": active_operational_alerts,
        "unauthorized_changes_open": unauthorized_changes_open,
        "awareness_ignited": binding.awareness_ignited,
        "misrepresentation_blocked": binding.misrepresentation_blocked,
        "self_reward": 0.0,
        "execution_authority": false,
    });

    let sutton_rl_json = json!({
        "schema": "fdai.continual_sutton_rl.v1",
        "mode": "read_only_advisory",
        "option_code": rl_decision.option.code(),
        "option_idx": rl_decision.option.index(),
        "state_bucket": rl_decision.state_bucket,
        "q_value": (rl_decision.q_value * 10_000.0).round() / 10_000.0,
        "discounted_ucb": (rl_decision.combined_score * 10_000.0).round() / 10_000.0,
        "dyna_expected_utility": (rl_decision.dyna_expected_utility * 10_000.0).round() / 10_000.0,
        "policy_mode": rl_decision.policy_mode.as_str(),
        "distilled_sequence": distilled_seq,
        "directive": rl_decision.option.directive_text(),
        "self_reward": 0.0,
        "execution_authority": false,
    });

    let prompt_block = format!(
        "[PRE-FLIGHT ONTOLOGY CAUSAL, HOT & SUTTON RL GUIDANCE (execution_authority=false, self_reward=0.0)]\n\
         - Ontology Causal Source: {} (basis={}, needs_telemetry_corroboration={}, nodes={}, live_edges={})\n\
         - Pearl Rung 2 do({}=0.05) -> {}: severed_edges={}, post_outcome={:.4}\n\
         - Pearl Rung 3 Counterfactual: factual={:.4} -> counterfactual={:.4} (ITE={:.4}, PN_est={:.4}, PS_est={:.4})\n\
         - Dynamical Feedback Loops: detected={}, converged={:?}, final_pressure={:?}\n\
         - Pre-Flight HOT: FoK={:.4}, edge_completeness={:.4}, ToT_active={}, recommended_sweeps={}, ignition={}, deep_sweep={}, brier_ema={:.4}, open_preventive_gaps={}\n\
         - Sutton Continual RL Advisory: {} (bucket={}, Q={:.4}, Dyna_E[r]={:.4}, mode={})\n\
         - Cognitive Guidance: {}",
        ontology_causal.source,
        ontology_causal.evidence_basis,
        ontology_causal.requires_telemetry_corroboration,
        ontology_causal.live_node_count,
        ontology_causal.live_edge_count,
        ontology_causal.treatment_node,
        ontology_causal.outcome_node,
        ontology_causal.rung2_severed_edges,
        ontology_causal.rung2_post_intervention_outcome,
        ontology_causal.rung3_factual_outcome,
        ontology_causal.rung3_counterfactual_outcome,
        ontology_causal.rung3_ite,
        ontology_causal.pn_est,
        ontology_causal.ps_est,
        ontology_causal.feedback_loops_detected,
        ontology_causal.feedback_converged,
        ontology_causal.feedback_final_pressure,
        hot_pre.fok_score,
        hot_pre.edge_completeness,
        hot_pre.tot_active,
        hot_pre.recommended_sweeps,
        binding.awareness_ignited,
        needs_deep_ontology_sweep,
        domain_brier_ema,
        open_preventive_gaps,
        rl_decision.option.code(),
        rl_decision.state_bucket,
        rl_decision.q_value,
        rl_decision.dyna_expected_utility,
        rl_decision.policy_mode.as_str(),
        rl_decision.option.directive_text(),
    );

    let whitelist_ids = ontology_causal.whitelist_ids.clone();
    ChatPreflightCognitiveReceipt {
        prompt_block,
        whitelist_ids,
        needs_deep_ontology_sweep,
        ontology_causal,
        preflight_hot_json,
        sutton_rl_json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_3hop_ontology_links_build_real_causal_graph_and_compute_rung2_rung3() {
        let multihop = json!({
            "available": true,
            "node_count": 3,
            "edge_count": 2,
            "edges": [
                {
                    "from_id": "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.ContainerService/managedClusters/aks-prod",
                    "to_id": "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Network/virtualNetworks/vnet-core",
                    "link_type": "routes_to",
                    "hop_depth": 1
                },
                {
                    "from_id": "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.DBforPostgreSQL/flexibleServers/psql-orders",
                    "to_id": "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.ContainerService/managedClusters/aks-prod",
                    "link_type": "depends_on",
                    "hop_depth": 2
                }
            ]
        });

        let res = run_ontology_graph_causal_analysis(
            "What is the blast radius if vnet-core degrades?",
            &multihop,
            1,
            0,
            1,
        );
        assert_eq!(res.source, "live_ontology_3hop_graph");
        assert_eq!(res.live_node_count, 3);
        assert_eq!(res.live_edge_count, 2);
        assert_eq!(res.treatment_node, "vnet-core");
        assert_eq!(res.outcome_node, "psql-orders");
        assert!(res.rung3_ite.is_finite());
        assert!(res.pn_est >= 0.0 && res.pn_est <= 1.0);
        assert!(res.whitelist_ids.iter().any(|x| x == "vnet-core"));
        assert!(res.whitelist_ids.iter().any(|x| x == "aks-prod"));
    }

    #[test]
    fn three_node_ontology_cycle_is_broken_strictly_to_preserve_dag_acyclicity() {
        let cyclic = json!({
            "available": true,
            "node_count": 3,
            "edge_count": 3,
            "edges": [
                { "from_id": "a/aks-b", "to_id": "a/vnet-a", "link_type": "routes_to", "hop_depth": 1 },
                { "from_id": "a/psql-c", "to_id": "a/aks-b", "link_type": "depends_on", "hop_depth": 2 },
                { "from_id": "a/psql-c", "to_id": "a/vnet-a", "link_type": "peered_with", "hop_depth": 3 }
            ]
        });
        let res = run_ontology_graph_causal_analysis("impact of vnet-a", &cyclic, 1, 0, 1);
        assert_eq!(res.source, "live_ontology_3hop_graph");
        assert_eq!(res.live_edge_count, 2);
        assert_eq!(res.feedback_loops_detected, 1);
        assert!(res.feedback_converged.is_some());
        assert!(res.feedback_final_pressure.is_some_and(f64::is_finite));
        assert_eq!(res.treatment_node, "vnet-a");
        assert_eq!(res.outcome_node, "psql-c");
        assert!(res.rung3_ite.is_finite());
        assert!(res.pn_est > 0.0);
    }

    #[test]
    fn empty_multihop_graph_falls_back_cleanly_to_network_posture_scm() {
        let empty = json!({ "available": false, "edges": [], "node_count": 0, "edge_count": 0 });
        let res = run_ontology_graph_causal_analysis("Check CIDR overlap impact", &empty, 2, 0, 0);
        assert_eq!(res.source, "network_posture_fallback");
        assert_eq!(res.evidence_basis, "network_posture_fallback_unverified");
        assert!(res.requires_telemetry_corroboration);
        assert_eq!(res.live_edge_count, 0);
        assert_eq!(res.treatment_node, "cidr_overlap_pressure");
    }

    #[test]
    fn empirical_granger_and_node_telemetry_upgrade_evidence_basis_honestly() {
        let empirical = json!({
            "available": true,
            "edges": [
                {
                    "from_id": "scope-1/aks-b",
                    "to_id": "scope-1/vnet-a",
                    "link_type": "depends_on",
                    "granger_r2_gain": 0.62,
                    "unless_inhibitors": ["zero_trust_nsg_guard", "private_endpoint_isolation"]
                },
                {
                    "from_id": "scope-1/psql-c",
                    "to_id": "scope-1/aks-b",
                    "link_type": "depends_on",
                    "granger_r2_gain": 0.54
                }
            ],
            "node_telemetry": {
                "vnet-a": 0.81,
                "aks-b": 0.72,
                "psql-c": 0.68
            }
        });
        let emp_res = run_ontology_graph_causal_analysis(
            "Analyze vnet-a impact on psql-c",
            &empirical,
            1,
            0,
            0,
        );
        assert_eq!(
            emp_res.evidence_basis,
            "empirical_telemetry_and_causal_evidence"
        );
        assert!(!emp_res.requires_telemetry_corroboration);
        assert!((emp_res.empirical_coverage_ratio - 1.0).abs() < 1e-6);
        assert!(emp_res.empirical_pn_verified.is_some());

        let prior_only = json!({
            "available": true,
            "edges": [
                { "from_id": "scope-1/psql-c", "to_id": "scope-1/vnet-a", "link_type": "depends_on" }
            ]
        });
        let prior_res =
            run_ontology_graph_causal_analysis("Analyze vnet-a impact", &prior_only, 0, 0, 0);
        assert_eq!(
            prior_res.evidence_basis,
            "structural_topology_prior_unverified"
        );
        assert!(prior_res.requires_telemetry_corroboration);
        assert_eq!(prior_res.empirical_coverage_ratio, 0.0);
        assert!(prior_res.empirical_pn_verified.is_none());
    }

    #[test]
    fn preflight_hot_requests_deep_sweep_when_evidence_is_sparse_and_sutton_rl_is_readonly() {
        let req = ParsedStreamRequest {
            request_id: String::from("req-preflight-1"),
            session_id: String::from("sess-preflight-1"),
            prompt: String::from("Analyze aks-prod cascading failure risk"),
            raw_prompt: String::from("Analyze aks-prod cascading failure risk"),
            typo_corrections: Vec::new(),
            mode: String::from("operator"),
            tier: String::from("t1"),
            context: String::from("ops"),
            selected_node: String::new(),
            busy_mode: String::from("normal"),
            attachments: Vec::new(),
            attachment_analysis_token: None,
            mutation_blocked: false,
            include_visuals: true,
            focus_context: None,
            prior_user_prompt: None,
            viewer: PrivateDataViewer::default(),
        };
        let empty = json!({ "available": false, "edges": [], "node_count": 0, "edge_count": 0 });
        let tools = AutonomousToolBundle::default();
        let rec = evaluate_chat_preflight_hot_and_rl(None, &req, None, &tools, &empty);
        assert!(rec.needs_deep_ontology_sweep);
        assert_eq!(rec.preflight_hot_json["execution_authority"], false);
        assert_eq!(rec.preflight_hot_json["self_reward"], 0.0);
        assert_eq!(rec.sutton_rl_json["execution_authority"], false);
        assert_eq!(rec.sutton_rl_json["self_reward"], 0.0);
        assert!(rec
            .prompt_block
            .contains("PRE-FLIGHT ONTOLOGY CAUSAL, HOT & SUTTON RL"));
        assert!(rec
            .prompt_block
            .contains("basis=network_posture_fallback_unverified"));
        assert!(rec
            .prompt_block
            .contains("Dynamical Feedback Loops: detected=0"));
    }

    #[test]
    fn expand_preflight_ontology_seeds_deduplicates_and_caps_at_six_for_hot_2nd_sweep() {
        use crate::repos::chat::{ChatResourceRow, ChatResourceStateRow};
        let mut ev = ChatDbEvidence::default();
        ev.state_anomalies.push(ChatResourceStateRow {
            id: String::from("/subs/1/rg/a/aks-bad"),
            resource_type: String::from("Microsoft.ContainerService/managedClusters"),
            name: String::from("aks-bad"),
            resource_group: String::from("a"),
            location: String::from("eastus2"),
            state: String::from("Failed"),
            sku: String::new(),
            updated_at: String::new(),
        });
        for idx in 0..8 {
            ev.matched_resources.push(ChatResourceRow {
                id: format!("/subs/1/rg/a/res-{idx}"),
                object_type: String::from("azure_resource"),
                name: format!("res-{idx}"),
                location: String::from("eastus2"),
                revision: 1,
                updated_at: String::new(),
            });
        }
        let existing = vec![String::from("/subs/1/rg/a/res-0")];
        let expanded = expand_preflight_ontology_seeds(&ev, &existing);
        assert_eq!(expanded.len(), 6);
        assert_eq!(expanded[0], "/subs/1/rg/a/aks-bad");
        assert!(!expanded.iter().any(|s| s == "/subs/1/rg/a/res-0"));
    }

    #[test]
    fn preflight_hot_uses_independent_empirical_verify_rate_and_db_brier_ema() {
        let req = ParsedStreamRequest {
            request_id: String::from("req-hot-hardening"),
            session_id: String::from("sess-hot-hardening"),
            prompt: String::from("vm-a failure root cause analysis"),
            raw_prompt: String::from("vm-a failure root cause analysis"),
            typo_corrections: Vec::new(),
            mode: String::from("operator"),
            tier: String::from("t2"),
            context: String::from("ops"),
            selected_node: String::new(),
            busy_mode: String::from("normal"),
            attachments: Vec::new(),
            attachment_analysis_token: None,
            mutation_blocked: false,
            include_visuals: true,
            focus_context: None,
            prior_user_prompt: None,
            viewer: PrivateDataViewer::default(),
        };
        let tools = AutonomousToolBundle::default();
        let ungrounded_graph = json!({
            "edges": [{"from_id": "scope-1/db-b", "to_id": "scope-1/vm-a", "link_type": "depends_on"}],
            "empirical_telemetry_nodes": 0,
            "node_telemetry": {},
            "hot_calibration_brier_ema": 0.27,
            "open_preventive_guard_gaps": 5
        });
        let r_ungrounded =
            evaluate_chat_preflight_hot_and_rl(None, &req, None, &tools, &ungrounded_graph);
        assert_eq!(
            r_ungrounded.preflight_hot_json["open_preventive_guard_gaps"],
            5
        );
        assert!(
            (r_ungrounded.preflight_hot_json["domain_brier_ema"]
                .as_f64()
                .unwrap()
                - 0.27)
                .abs()
                < 1e-6
        );
        assert!(r_ungrounded.prompt_block.contains("open_preventive_gaps=5"));

        let grounded_graph = json!({
            "edges": [{"from_id": "scope-1/db-b", "to_id": "scope-1/vm-a", "link_type": "depends_on", "granger_r2_gain": 0.65}],
            "empirical_telemetry_nodes": 2,
            "node_telemetry": {"vm-a": 0.85, "db-b": 0.72},
            "observed_inhibitor_states": {"zero_trust_nsg_guard": true},
            "hot_calibration_brier_ema": 0.09,
            "open_preventive_guard_gaps": 0
        });
        let r_grounded =
            evaluate_chat_preflight_hot_and_rl(None, &req, None, &tools, &grounded_graph);
        let rate_un = r_ungrounded.preflight_hot_json["independent_verify_rate"]
            .as_f64()
            .unwrap();
        let rate_gr = r_grounded.preflight_hot_json["independent_verify_rate"]
            .as_f64()
            .unwrap();
        assert!(rate_gr > rate_un + 0.30, "grounded empirical verify rate ({rate_gr}) must strictly exceed ungrounded ({rate_un})");
    }
}
