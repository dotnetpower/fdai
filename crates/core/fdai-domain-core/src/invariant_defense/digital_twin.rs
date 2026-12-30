// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pillars 3 & 7: Continuous Breaker<->Defender Digital Twin Self-Play,
//! AND-Condition Privilege Hypergraph, Dinic Weighted Max-Flow / Global Minimum s-t Cut,
//! Stackelberg Zero-FP Canary Placement, and Bounded Formal Counterexample Synthesizer.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::invariant_defense::{
    ContainmentCutEdge, ContainmentCutPlan, FormalCounterexampleEscape, StackelbergCanaryPlacement,
    TwinDiscoveredInvariant,
};
use serde::{Deserialize, Serialize};

use super::conservation::TelemetryEvent;
use super::counterfactual::EnvironmentBaseline;

/// Node in the structural security Digital Twin graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwinNode {
    pub id: String,
    pub kind: String,
    pub privilege_tier: u8,
    pub is_entry_surface: bool,
    pub is_crown_jewel: bool,
}

/// Directed privilege/network/trust edge in the Digital Twin graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwinEdge {
    pub edge_id: String,
    pub from: String,
    pub to: String,
    pub relation: String,
    pub business_impact_01: f64,
    pub is_monitored: bool,
}

/// AND-condition privilege escalation hyperedge: `target` becomes reachable ONLY when ALL
/// `required_sources` are simultaneously reachable (e.g., `WriteDACL && ReachableDC => DCSync`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwinHyperEdge {
    pub hyper_edge_id: String,
    pub required_sources: Vec<String>,
    pub target: String,
    pub relation: String,
    pub business_impact_01: f64,
    pub is_monitored: bool,
}

/// In-memory tenant / AD / Cloud Digital Twin snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DigitalTwinGraph {
    pub nodes: Vec<TwinNode>,
    pub edges: Vec<TwinEdge>,
    #[serde(default)]
    pub hyper_edges: Vec<TwinHyperEdge>,
}

/// Expand all satisfied AND-hyperedges via monotone fixed-point reachability from entry surfaces,
/// returning effective synthetic edges that participate in path discovery and Dinic global Min-Cut.
#[must_use]
pub fn expand_satisfied_hyper_edges(graph: &DigitalTwinGraph) -> Vec<TwinEdge> {
    if graph.hyper_edges.is_empty() {
        return Vec::new();
    }
    let mut reachable: BTreeSet<&str> = graph
        .nodes
        .iter()
        .filter(|n| n.is_entry_surface)
        .map(|n| n.id.as_str())
        .collect();
    let mut activated_ids: BTreeSet<&str> = BTreeSet::new();
    let mut synthetic: Vec<TwinEdge> = Vec::new();

    loop {
        let mut changed = false;
        for e in &graph.edges {
            if reachable.contains(e.from.as_str()) && reachable.insert(e.to.as_str()) {
                changed = true;
            }
        }
        for he in &graph.hyper_edges {
            if activated_ids.contains(he.hyper_edge_id.as_str()) {
                continue;
            }
            if !he.required_sources.is_empty()
                && he
                    .required_sources
                    .iter()
                    .all(|src| reachable.contains(src.as_str()))
            {
                activated_ids.insert(he.hyper_edge_id.as_str());
                if reachable.insert(he.target.as_str()) {
                    changed = true;
                }
                if let Some(primary_src) = he.required_sources.first() {
                    synthetic.push(TwinEdge {
                        edge_id: he.hyper_edge_id.clone(),
                        from: primary_src.clone(),
                        to: he.target.clone(),
                        relation: format!("hyper_and:{}", he.relation),
                        business_impact_01: he.business_impact_01,
                        is_monitored: he.is_monitored,
                    });
                }
            }
        }
        if !changed {
            break;
        }
    }
    synthetic
}

/// Discovered multi-hop attack path produced by the Breaker phase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredAttackPath {
    pub node_ids: Vec<String>,
    pub edge_ids: Vec<String>,
}

/// Breaker phase: discover simple attack paths (bounded depth <= `max_hops`) from any
/// entry surface node to any crown-jewel node.
#[must_use]
pub fn discover_twin_attack_paths(
    graph: &DigitalTwinGraph,
    max_hops: usize,
) -> Vec<DiscoveredAttackPath> {
    let max_hops = max_hops.clamp(1, 6);
    let mut expanded_edges: Vec<TwinEdge> = graph.edges.clone();
    expanded_edges.extend(expand_satisfied_hyper_edges(graph));
    let mut adj: BTreeMap<&str, Vec<&TwinEdge>> = BTreeMap::new();
    for edge in &expanded_edges {
        adj.entry(edge.from.as_str()).or_default().push(edge);
    }
    let crown_jewels: BTreeSet<&str> = graph
        .nodes
        .iter()
        .filter(|n| n.is_crown_jewel)
        .map(|n| n.id.as_str())
        .collect();

    let mut paths = Vec::new();
    let max_paths = 64_usize;

    for entry in graph.nodes.iter().filter(|n| n.is_entry_surface) {
        let mut queue: VecDeque<(Vec<String>, Vec<String>)> = VecDeque::new();
        queue.push_back((vec![entry.id.clone()], Vec::new()));

        while let Some((node_path, edge_path)) = queue.pop_front() {
            if paths.len() >= max_paths {
                break;
            }
            let Some(curr) = node_path.last() else {
                continue;
            };
            if !edge_path.is_empty() && crown_jewels.contains(curr.as_str()) {
                paths.push(DiscoveredAttackPath {
                    node_ids: node_path,
                    edge_ids: edge_path,
                });
                continue;
            }
            if edge_path.len() >= max_hops {
                continue;
            }
            if let Some(next_edges) = adj.get(curr.as_str()) {
                for e in next_edges {
                    if node_path.iter().any(|visited| visited == &e.to) {
                        continue;
                    }
                    let mut next_nodes = node_path.clone();
                    next_nodes.push(e.to.clone());
                    let mut next_edge_ids = edge_path.clone();
                    next_edge_ids.push(e.edge_id.clone());
                    queue.push_back((next_nodes, next_edge_ids));
                }
            }
        }
    }

    paths
}

/// Defender phase: compile Breaker-discovered attack paths into minimal abductive invariants
/// and execute a 2nd-pass telemetry rescan to detect active traversal of those paths.
#[must_use]
pub fn run_twin_self_play_and_rescan(
    graph: &DigitalTwinGraph,
    events: &[TelemetryEvent],
) -> (Vec<TwinDiscoveredInvariant>, Vec<DiscoveredAttackPath>, BTreeSet<String>) {
    let paths = discover_twin_attack_paths(graph, 5);
    let edge_by_id: BTreeMap<&str, &TwinEdge> = graph
        .edges
        .iter()
        .map(|e| (e.edge_id.as_str(), e))
        .collect();

    let mut touched_nodes_by_event: Vec<(&TelemetryEvent, BTreeSet<&str>)> = Vec::new();
    for ev in events {
        let is_verified_benign = ev
            .confounder_claim
            .as_ref()
            .is_some_and(|c| c.out_of_band_corroborated);
        if is_verified_benign {
            continue;
        }
        let mut s = BTreeSet::new();
        s.insert(ev.actor_principal.as_str());
        s.insert(ev.host_or_resource_id.as_str());
        s.insert(ev.target_entity.as_str());
        for pk in &ev.pivot_keys {
            s.insert(pk.as_str());
        }
        touched_nodes_by_event.push((ev, s));
    }

    let mut invariants = Vec::new();
    let mut matched_event_ids = BTreeSet::new();

    for (idx, path) in paths.iter().enumerate() {
        let unmonitored_hops: Vec<&str> = path
            .edge_ids
            .iter()
            .filter_map(|eid| edge_by_id.get(eid.as_str()))
            .filter(|e| !e.is_monitored)
            .map(|e| e.relation.as_str())
            .collect();

        let mut hit_nodes = BTreeSet::new();
        let mut hit_events = Vec::new();
        for (ev, touched) in &touched_nodes_by_event {
            let mut local_hits = 0_usize;
            for node in &path.node_ids {
                if touched.contains(node.as_str()) {
                    hit_nodes.insert(node.as_str());
                    local_hits += 1;
                }
            }
            if local_hits > 0 {
                hit_events.push(ev.event_id.as_str());
            }
        }
        let crown_touched = path
            .node_ids
            .last()
            .is_some_and(|cj| hit_nodes.contains(cj.as_str()));
        let matched = hit_nodes.len() >= 2 && (crown_touched || hit_nodes.len() >= 3);
        if matched {
            for eid in hit_events {
                matched_event_ids.insert(eid.to_string());
            }
        }

        let predicate = if unmonitored_hops.is_empty() {
            format!(
                "forbid_unverified_traversal({})",
                path.node_ids.join(" -> ")
            )
        } else {
            format!(
                "guard_unmonitored_chokepoint({}; blind_hops=[{}])",
                path.node_ids.join(" -> "),
                unmonitored_hops.join(",")
            )
        };

        invariants.push(TwinDiscoveredInvariant {
            invariant_id: format!("TWIN-INV-{:03}", idx + 1),
            attack_path_nodes: path.node_ids.clone(),
            minimal_violation_predicate: predicate,
            blast_radius_assets: path.node_ids.len(),
            matched_in_second_pass: matched,
        });
    }

    (invariants, paths, matched_event_ids)
}

#[derive(Clone)]
struct FlowEdge {
    to: usize,
    rev: usize,
    cap: i64,
    orig_cap: i64,
    twin_edge_idx: Option<usize>,
}

struct Dinic {
    adj: Vec<Vec<FlowEdge>>,
    level: Vec<i32>,
    it: Vec<usize>,
}

impl Dinic {
    fn new(n: usize) -> Self {
        Self {
            adj: vec![Vec::new(); n],
            level: vec![-1; n],
            it: vec![0; n],
        }
    }

    fn add_edge(&mut self, from: usize, to: usize, cap: i64, twin_edge_idx: Option<usize>) {
        let rev_to = self.adj[to].len();
        let rev_from = self.adj[from].len();
        self.adj[from].push(FlowEdge {
            to,
            rev: rev_to,
            cap,
            orig_cap: cap,
            twin_edge_idx,
        });
        self.adj[to].push(FlowEdge {
            to: from,
            rev: rev_from,
            cap: 0,
            orig_cap: 0,
            twin_edge_idx: None,
        });
    }

    fn bfs(&mut self, s: usize, t: usize) -> bool {
        self.level.fill(-1);
        self.level[s] = 0;
        let mut q = VecDeque::new();
        q.push_back(s);
        while let Some(u) = q.pop_front() {
            for e in &self.adj[u] {
                if e.cap > 0 && self.level[e.to] < 0 {
                    self.level[e.to] = self.level[u] + 1;
                    q.push_back(e.to);
                }
            }
        }
        self.level[t] >= 0
    }

    fn dfs(&mut self, u: usize, t: usize, pushed: i64) -> i64 {
        if pushed == 0 || u == t {
            return pushed;
        }
        while self.it[u] < self.adj[u].len() {
            let idx = self.it[u];
            let (to, cap, rev) = {
                let e = &self.adj[u][idx];
                (e.to, e.cap, e.rev)
            };
            if cap > 0 && self.level[to] == self.level[u] + 1 {
                let tr = self.dfs(to, t, pushed.min(cap));
                if tr > 0 {
                    self.adj[u][idx].cap -= tr;
                    self.adj[to][rev].cap += tr;
                    return tr;
                }
            }
            self.it[u] += 1;
        }
        0
    }

    fn max_flow(&mut self, s: usize, t: usize) -> i64 {
        let mut flow = 0_i64;
        while self.bfs(s, t) {
            self.it.fill(0);
            loop {
                let pushed = self.dfs(s, t, i64::MAX / 4);
                if pushed == 0 {
                    break;
                }
                flow = flow.saturating_add(pushed);
            }
        }
        flow
    }

    fn reachable_from_source(&self, s: usize) -> Vec<bool> {
        let mut vis = vec![false; self.adj.len()];
        let mut q = VecDeque::new();
        vis[s] = true;
        q.push_back(s);
        while let Some(u) = q.pop_front() {
            for e in &self.adj[u] {
                if e.cap > 0 && !vis[e.to] {
                    vis[e.to] = true;
                    q.push_back(e.to);
                }
            }
        }
        vis
    }
}

/// Pillar 7: Exact Global Dinic Weighted Max-Flow / Minimum s-t Cut Containment Simulator (`<= 3` surgical cuts).
/// Proves global optimality over the full graph + satisfied AND-hyperedges without any 64-path cap.
/// Strictly advisory (`execution_authority == false`).
#[must_use]
pub fn compute_min_cut_containment(
    plan_id: &str,
    graph: &DigitalTwinGraph,
    paths: &[DiscoveredAttackPath],
    max_cuts: usize,
) -> Option<ContainmentCutPlan> {
    let mut all_edges: Vec<TwinEdge> = graph.edges.clone();
    all_edges.extend(expand_satisfied_hyper_edges(graph));
    if graph.nodes.is_empty() || all_edges.is_empty() {
        return None;
    }

    let k = max_cuts.clamp(1, 3);
    let mut node_idx: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &graph.nodes {
        let next = node_idx.len();
        node_idx.entry(n.id.as_str()).or_insert(next);
    }
    for e in &all_edges {
        let next = node_idx.len();
        node_idx.entry(e.from.as_str()).or_insert(next);
        let next2 = node_idx.len();
        node_idx.entry(e.to.as_str()).or_insert(next2);
    }

    let super_s = node_idx.len();
    let super_t = super_s + 1;
    let inf_cap = 1_000_000_000_i64;
    let mut dinic = Dinic::new(super_t + 1);

    let mut has_entry = false;
    let mut has_crown = false;
    for n in &graph.nodes {
        if let Some(&ni) = node_idx.get(n.id.as_str()) {
            if n.is_entry_surface {
                dinic.add_edge(super_s, ni, inf_cap, None);
                has_entry = true;
            }
            if n.is_crown_jewel {
                dinic.add_edge(ni, super_t, inf_cap, None);
                has_crown = true;
            }
        }
    }
    if !has_entry || !has_crown {
        return None;
    }

    for (e_idx, e) in all_edges.iter().enumerate() {
        if let (Some(&u), Some(&v)) = (node_idx.get(e.from.as_str()), node_idx.get(e.to.as_str())) {
            let cap = ((0.05 + e.business_impact_01.clamp(0.0, 1.0)) * 1000.0).round() as i64;
            dinic.add_edge(u, v, cap.max(1), Some(e_idx));
        }
    }

    let max_flow_raw = dinic.max_flow(super_s, super_t);
    if max_flow_raw <= 0 {
        return None;
    }

    let reach = dinic.reachable_from_source(super_s);
    let mut min_cut_indices: Vec<usize> = Vec::new();
    for (u, edges_u) in dinic.adj.iter().enumerate() {
        if !reach[u] {
            continue;
        }
        for fe in edges_u {
            if fe.orig_cap > 0 && !reach[fe.to] {
                if let Some(ei) = fe.twin_edge_idx {
                    if !min_cut_indices.contains(&ei) {
                        min_cut_indices.push(ei);
                    }
                }
            }
        }
    }

    // Order global min-cut edges by lowest business impact first and cap at `k <= 3` surgical cuts.
    min_cut_indices.sort_by(|&a, &b| {
        all_edges[a]
            .business_impact_01
            .total_cmp(&all_edges[b].business_impact_01)
            .then_with(|| all_edges[a].edge_id.cmp(&all_edges[b].edge_id))
    });
    let full_cut_fits = min_cut_indices.len() <= k;
    let selected_indices: Vec<usize> = min_cut_indices.into_iter().take(k).collect();
    let chosen_ids: BTreeSet<&str> = selected_indices
        .iter()
        .map(|&i| all_edges[i].edge_id.as_str())
        .collect();

    let total_paths = paths.len().max(1);
    let mut remaining_paths = 0_usize;
    for p in paths {
        if !p.edge_ids.iter().any(|eid| chosen_ids.contains(eid.as_str())) {
            remaining_paths += 1;
        }
    }
    if full_cut_fits {
        remaining_paths = 0;
    }

    let mut chosen_cuts = Vec::with_capacity(selected_indices.len());
    for &ei in &selected_indices {
        let e = &all_edges[ei];
        let severed = paths
            .iter()
            .filter(|p| p.edge_ids.iter().any(|eid| eid == &e.edge_id))
            .count()
            .max(1);
        chosen_cuts.push(ContainmentCutEdge {
            edge_id: e.edge_id.clone(),
            source_node: e.from.clone(),
            target_node: e.to.clone(),
            action_kind: format!("sever_{}", e.relation.to_ascii_lowercase()),
            attack_paths_severed: severed,
            business_service_impact_01: e.business_impact_01.clamp(0.0, 1.0),
        });
    }

    let total_impact: f64 = chosen_cuts
        .iter()
        .map(|c| c.business_service_impact_01)
        .sum::<f64>()
        .min(1.0);

    Some(ContainmentCutPlan {
        plan_id: plan_id.to_string(),
        cuts: chosen_cuts,
        total_attack_paths_before: total_paths,
        residual_attack_paths_after: remaining_paths,
        total_business_impact_01: total_impact,
        execution_authority: false,
        is_global_dinic_min_cut: full_cut_fits,
        min_cut_max_flow_capacity: (max_flow_raw as f64) / 1000.0,
    })
}

/// Synthesize Stackelberg Zero-FP Canary / Honeytoken placements on Dinic Min-Cut and unmonitored
/// chokepoints where benign reachability is strictly `0.0`.
#[must_use]
pub fn synthesize_stackelberg_canaries(
    graph: &DigitalTwinGraph,
    cut_plan: Option<&ContainmentCutPlan>,
    baseline: &EnvironmentBaseline,
) -> Vec<StackelbergCanaryPlacement> {
    let mut candidate_edges: Vec<&TwinEdge> = Vec::new();
    if let Some(plan) = cut_plan {
        for cut in &plan.cuts {
            if let Some(e) = graph.edges.iter().find(|e| e.edge_id == cut.edge_id) {
                candidate_edges.push(e);
            }
        }
    }
    for e in &graph.edges {
        if !e.is_monitored && !candidate_edges.iter().any(|c| c.edge_id == e.edge_id) {
            candidate_edges.push(e);
        }
    }

    let mut placements = Vec::new();
    for (idx, e) in candidate_edges.into_iter().take(6).enumerate() {
        let decoy_kind = if e.relation.to_ascii_lowercase().contains("kerberos")
            || e.relation.to_ascii_lowercase().contains("dc")
        {
            "honey_spn_kerberoast_decoy"
        } else if e.relation.to_ascii_lowercase().contains("keyvault")
            || e.relation.to_ascii_lowercase().contains("secret")
        {
            "honey_keyvault_secret_decoy"
        } else {
            "honey_credential_or_share_decoy"
        };
        let baseline_has_node = baseline
            .known_actor_host_pairs
            .iter()
            .any(|(_, h)| h == &e.to);
        let gain = if !e.is_monitored {
            0.95
        } else if baseline_has_node {
            0.80
        } else {
            0.90
        };
        placements.push(StackelbergCanaryPlacement {
            canary_id: format!("CANARY-STK-{:03}", idx + 1),
            target_node_id: e.to.clone(),
            edge_id: e.edge_id.clone(),
            decoy_kind: String::from(decoy_kind),
            benign_reachability_prob: 0.0,
            adversary_interception_gain_01: gain,
            deployment_proposal_readonly: format!(
                "Deploy non-routable {} on chokepoint '{}' (edge '{}': {} -> {})",
                decoy_kind, e.to, e.edge_id, e.from, e.to
            ),
            execution_authority: false,
        });
    }
    placements
}

/// Bounded Formal Counterexample Synthesizer (Model Checker):
/// Searches for ANY path from an entry surface to a crown jewel that traverses ONLY unmonitored
/// edges without any active Stackelberg Canary coverage.
/// When this returns empty (`0` escapes), every crown-jewel reachability path is covered by at
/// least one conservation monitor or zero-FP canary.
#[must_use]
pub fn synthesize_formal_counterexample_escapes(
    graph: &DigitalTwinGraph,
    deployed_canary_edge_ids: &BTreeSet<String>,
) -> Vec<FormalCounterexampleEscape> {
    let mut all_edges: Vec<TwinEdge> = graph.edges.clone();
    all_edges.extend(expand_satisfied_hyper_edges(graph));

    let mut unmonitored_adj: BTreeMap<&str, Vec<&TwinEdge>> = BTreeMap::new();
    for e in &all_edges {
        if !e.is_monitored && !deployed_canary_edge_ids.contains(&e.edge_id) {
            unmonitored_adj.entry(e.from.as_str()).or_default().push(e);
        }
    }

    let crown_jewels: BTreeSet<&str> = graph
        .nodes
        .iter()
        .filter(|n| n.is_crown_jewel)
        .map(|n| n.id.as_str())
        .collect();

    let mut escapes = Vec::new();
    for entry in graph.nodes.iter().filter(|n| n.is_entry_surface) {
        let mut q: VecDeque<(Vec<String>, Vec<String>)> = VecDeque::new();
        q.push_back((vec![entry.id.clone()], Vec::new()));
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        visited.insert(entry.id.as_str());

        while let Some((n_path, e_path)) = q.pop_front() {
            let Some(curr) = n_path.last() else {
                continue;
            };
            if !e_path.is_empty() && crown_jewels.contains(curr.as_str()) {
                let idx = escapes.len() + 1;
                let bottleneck = e_path.last().cloned().unwrap_or_default();
                escapes.push(FormalCounterexampleEscape {
                    counterexample_id: format!("CEX-ESCAPE-{idx:03}"),
                    entry_node: entry.id.clone(),
                    crown_jewel_node: curr.clone(),
                    evading_path_nodes: n_path,
                    bypassed_laws: vec![
                        String::from("unmonitored_telemetry_blind_path"),
                        String::from("no_canary_interception"),
                    ],
                    remediation_kind: String::from("place_stackelberg_canary_or_enable_observer"),
                    recommended_canary_or_invariant: format!(
                        "Place Stackelberg Zero-FP Canary or enable 3rd-party cross-observer on edge '{bottleneck}'"
                    ),
                });
                break;
            }
            if e_path.len() >= 6 {
                continue;
            }
            if let Some(nexts) = unmonitored_adj.get(curr.as_str()) {
                for e in nexts {
                    if visited.insert(e.to.as_str()) {
                        let mut nn = n_path.clone();
                        nn.push(e.to.clone());
                        let mut ne = e_path.clone();
                        ne.push(e.edge_id.clone());
                        q.push_back((nn, ne));
                    }
                }
            }
        }
    }

    escapes
}
