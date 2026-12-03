//! Explosion-Proof IFDS / IDE Summary Tabulation + Access-Path Field-Sensitivity
//! + Compressed Proof DAG + Salsa-style Incremental Function Summary Cache.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{
    fnv1a64, sha256_hex, BudgetGuard, BudgetViolation, CodeEdb, CoverageLimit, EdgeKind,
    SparseBitset, SymId,
};
use serde::{Deserialize, Serialize};

use crate::stage1_prune::{prune_forward_backward, Stage1PruneStats};

/// Bounded field access path (`k <= 4` prevents infinite recursive field chains).
pub const MAX_ACCESS_PATH_DEPTH: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AccessPath {
    pub fields: Vec<SymId>,
    pub wildcard_tail: bool,
}

impl AccessPath {
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn push_field(&self, field: SymId) -> Self {
        if self.fields.len() >= MAX_ACCESS_PATH_DEPTH {
            return Self {
                fields: self.fields.clone(),
                wildcard_tail: true,
            };
        }
        let mut next = self.fields.clone();
        next.push(field);
        Self {
            fields: next,
            wildcard_tail: self.wildcard_tail,
        }
    }

    /// Pops matching leading/trailing field when traversing `FieldLoad` / `ContainerGet`.
    #[must_use]
    pub fn pop_field(&self, field: SymId) -> Option<Self> {
        if let Some(&last) = self.fields.last() {
            if last == field {
                let mut next = self.fields.clone();
                next.pop();
                return Some(Self {
                    fields: next,
                    wildcard_tail: self.wildcard_tail,
                });
            }
            if self.wildcard_tail {
                return Some(self.clone());
            }
            return None;
        }
        // Tainted whole object flows to any loaded field.
        Some(Self::empty())
    }
}

/// Reusable function summary (`param_idx -> return_idx`) cached by content SHA-256.
/// Stores relative `(param_index, return_index)` into `FunctionMeta::return_node_ids` so
/// identical-body functions across different files safely share one summary without node-ID collision!
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionFlowSummary {
    pub fn_node_id: u32,
    pub cache_key: String,
    /// `(param_index, return_index_in_fn_meta)`
    pub param_to_returns: Vec<(usize, usize)>,
    /// True when the function invokes another user-defined function (`ArgToParam` inside body).
    #[serde(default)]
    pub has_nested_calls: bool,
}

/// Salsa-style incremental summary cache keyed by `SHA-256(fn_body + rule_context)`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IncrementalSummaryCache {
    entries: BTreeMap<String, FunctionFlowSummary>,
    pub hits: usize,
    pub misses: usize,
}

impl IncrementalSummaryCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn compute_key(fn_body_digest: &str, sanitizer_context: &str) -> String {
        sha256_hex(format!("{fn_body_digest}|{sanitizer_context}").as_bytes())
    }

    pub fn get_or_compute(
        &mut self,
        edb: &CodeEdb,
        fn_idx: usize,
        sanitizer_context: &str,
    ) -> Option<FunctionFlowSummary> {
        let fmeta = edb.functions.get(fn_idx)?;
        let key = Self::compute_key(&fmeta.body_digest, sanitizer_context);
        if let Some(hit) = self.entries.get(&key) {
            self.hits = self.hits.saturating_add(1);
            return Some(hit.clone());
        }
        self.misses = self.misses.saturating_add(1);

        let san_sym = edb.interner.get(sanitizer_context);
        let return_idx_by_node: BTreeMap<u32, usize> = fmeta
            .return_node_ids
            .iter()
            .enumerate()
            .map(|(idx, &nid)| (nid, idx))
            .collect();
        let mut param_to_returns = Vec::new();
        let mut has_nested_calls = false;

        for (p_idx, &p_node) in fmeta.param_node_ids.iter().enumerate() {
            let mut visited = SparseBitset::new();
            let mut q = VecDeque::new();
            visited.insert(p_node);
            q.push_back(p_node);

            while let Some(u) = q.pop_front() {
                if let Some(&r_idx) = return_idx_by_node.get(&u) {
                    if !param_to_returns.contains(&(p_idx, r_idx)) {
                        param_to_returns.push((p_idx, r_idx));
                    }
                }
                if let Some(node) = edb.nodes.get(u as usize) {
                    if san_sym.is_some_and(|s| node.sanitizer_domains.contains(&s)) {
                        continue;
                    }
                }
                let nbrs = edb.dfg_fwd_csr.neighbors(u);
                let e_idxs = edb.dfg_fwd_csr.neighbor_edge_indices(u);
                for (&v, &e_idx) in nbrs.iter().zip(e_idxs.iter()) {
                    let Some(edge) = edb.edges.get(e_idx as usize) else {
                        continue;
                    };
                    if edge.kind == EdgeKind::ArgToParam {
                        has_nested_calls = true;
                        continue;
                    }
                    if edge.kind == EdgeKind::ReturnToCall {
                        continue;
                    }
                    if san_sym.is_some_and(|s| edge.sanitizer_domain == s) {
                        continue;
                    }
                    if edb
                        .nodes
                        .get(v as usize)
                        .is_some_and(|n| n.enclosing_fn == fmeta.fn_node_id)
                        && visited.insert(v)
                    {
                        q.push_back(v);
                    }
                }
            }
        }

        let summary = FunctionFlowSummary {
            fn_node_id: fmeta.fn_node_id,
            cache_key: key.clone(),
            param_to_returns,
            has_nested_calls,
        };
        self.entries.insert(key, summary.clone());
        Some(summary)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Compressed Proof DAG entry representing one reachable state `(node, access_path, call_site_ctx)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofNode {
    pub node_id: u32,
    pub edge_kind: Option<EdgeKind>,
    pub call_site_id: u32,
    pub parent: Option<u32>,
    pub depth: u16,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProofDag {
    pub entries: Vec<ProofNode>,
}

impl ProofDag {
    pub fn push(&mut self, node: ProofNode) -> u32 {
        let id = u32::try_from(self.entries.len()).unwrap_or(u32::MAX);
        self.entries.push(node);
        id
    }

    /// Reconstructs the ordered `[source -> ... -> sink]` step chain from a Proof DAG leaf.
    #[must_use]
    pub fn reconstruct_path(&self, leaf_idx: u32, max_steps: usize) -> Vec<ProofNode> {
        let mut rev = Vec::new();
        let mut cursor = Some(leaf_idx);
        while let Some(idx) = cursor {
            if rev.len() >= max_steps {
                break;
            }
            let Some(entry) = self.entries.get(idx as usize) else {
                break;
            };
            rev.push(entry.clone());
            cursor = entry.parent;
        }
        rev.reverse();
        rev
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterializedFlowPath {
    pub path_id: String,
    pub rule_id: String,
    pub source_node: u32,
    pub sink_node: u32,
    pub steps: Vec<ProofNode>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IfdsQueryConfig {
    pub rule_id: String,
    pub sanitizer_context: String,
    pub sources: Vec<u32>,
    pub sinks: Vec<u32>,
    pub barriers: Vec<u32>,
    pub use_stage1_pruning: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IfdsAnalysisResult {
    pub paths: Vec<MaterializedFlowPath>,
    pub stage1_stats: Stage1PruneStats,
    pub proof_nodes_explored: usize,
    pub summary_cache_hits: usize,
    pub summary_cache_misses: usize,
    #[serde(default)]
    pub summary_jumps_applied: usize,
    pub violation: Option<BudgetViolation>,
    pub coverage_limits: Vec<CoverageLimit>,
}

/// Executes 2-stage Context-Sensitive & Field-Sensitive IFDS Taint Analysis:
/// 1) Stage-1 `SparseBitset` Forward ∩ Backward pruning
/// 2) Stage-2 Call-Site Context-Matched & Access-Path Field-Sensitive IFDS with Proof DAG compression.
pub fn run_ifds_taint_analysis(
    edb: &CodeEdb,
    config: &IfdsQueryConfig,
    summary_cache: &mut IncrementalSummaryCache,
    guard: &mut BudgetGuard,
) -> IfdsAnalysisResult {
    let mut coverage_limits = Vec::new();
    let stage1 = if config.use_stage1_pruning {
        prune_forward_backward(edb, &config.sources, &config.sinks, guard)
    } else {
        let mut all = SparseBitset::new();
        for i in 0..edb.nodes.len() {
            if let Ok(id) = u32::try_from(i) {
                all.insert(id);
            }
        }
        crate::stage1_prune::Stage1PruneResult {
            surviving: all,
            stats: Stage1PruneStats {
                total_nodes: edb.nodes.len(),
                forward_reached: edb.nodes.len(),
                backward_reached: edb.nodes.len(),
                surviving_nodes: edb.nodes.len(),
                pruned_pct: 0.0,
                elapsed_ms: 0.0,
            },
            violation: None,
        }
    };

    if let Some(v) = stage1.violation {
        coverage_limits.push(v.to_coverage_limit());
        return IfdsAnalysisResult {
            stage1_stats: stage1.stats,
            violation: Some(v),
            coverage_limits,
            ..IfdsAnalysisResult::default()
        };
    }

    if stage1.surviving.is_empty() {
        return IfdsAnalysisResult {
            stage1_stats: stage1.stats,
            ..IfdsAnalysisResult::default()
        };
    }

    // Warm and index incremental summaries for functions touching surviving nodes (Reps-Horwitz-Sagiv O(1) jump table).
    let sink_set: BTreeSet<u32> = config.sinks.iter().copied().collect();
    let barrier_set: BTreeSet<u32> = config.barriers.iter().copied().collect();
    let san_sym = edb.interner.get(&config.sanitizer_context);

    let mut touched_fns: BTreeSet<u32> = BTreeSet::new();
    let mut sink_fns: BTreeSet<u32> = BTreeSet::new();
    for nid in stage1.surviving.to_vec() {
        if let Some(n) = edb.nodes.get(nid as usize) {
            touched_fns.insert(n.enclosing_fn);
            if sink_set.contains(&nid) {
                sink_fns.insert(n.enclosing_fn);
            }
        }
    }
    let fn_id_to_idx: BTreeMap<u32, usize> = edb
        .functions
        .iter()
        .enumerate()
        .map(|(i, f)| (f.fn_node_id, i))
        .collect();
    let mut param_to_fn_idx: BTreeMap<u32, (u32, usize)> = BTreeMap::new();
    for f in &edb.functions {
        if touched_fns.contains(&f.fn_node_id) {
            for (p_idx, &p_node) in f.param_node_ids.iter().enumerate() {
                param_to_fn_idx.insert(p_node, (f.fn_node_id, p_idx));
            }
        }
    }
    let hits_before = summary_cache.hits;
    let misses_before = summary_cache.misses;
    let mut summaries_by_fn: BTreeMap<u32, FunctionFlowSummary> = BTreeMap::new();
    for fn_id in touched_fns {
        if let Some(&idx) = fn_id_to_idx.get(&fn_id) {
            if let Some(sum) = summary_cache.get_or_compute(edb, idx, &config.sanitizer_context) {
                summaries_by_fn.insert(fn_id, sum);
            }
        }
    }

    // State key: `(node_id, full_call_stack_hash, access_path_hash)` prevents both exponential
    // context cloning AND 2-hop call-stack collisions (`CA-RT-06`).
    let mut visited_states: BTreeSet<(u32, u64, u64)> = BTreeSet::new();
    let mut proof_dag = ProofDag::default();
    let mut queue: VecDeque<(u32, Vec<u32>, AccessPath, u32)> = VecDeque::new();
    let mut source_origin_fns: BTreeSet<u32> = BTreeSet::new();

    for &src in &config.sources {
        if !stage1.surviving.contains(src) || barrier_set.contains(&src) {
            continue;
        }
        if let Some(n) = edb.nodes.get(src as usize) {
            source_origin_fns.insert(n.enclosing_fn);
        }
        let ap = AccessPath::empty();
        let ap_hash = fnv1a64(&[]);
        let empty_stack_hash = fnv1a64(&[]);
        if visited_states.insert((src, empty_stack_hash, ap_hash)) {
            let pidx = proof_dag.push(ProofNode {
                node_id: src,
                edge_kind: None,
                call_site_id: 0,
                parent: None,
                depth: 0,
            });
            queue.push_back((src, Vec::new(), ap, pidx));
        }
    }

    let max_paths = guard.budget().max_paths_per_rule;
    let max_steps = guard.budget().max_path_steps;
    let mut found_paths = Vec::new();
    let mut seen_path_ids: BTreeSet<String> = BTreeSet::new();
    let mut sink_hit_counts: BTreeMap<u32, usize> = BTreeMap::new();
    let mut violation: Option<BudgetViolation> = None;
    let mut steps_explored = 0_usize;
    let mut summary_jumps_applied = 0_usize;

    while let Some((u, call_stack, ap, proof_idx)) = queue.pop_front() {
        steps_explored = steps_explored.saturating_add(1);
        if (steps_explored & 0x3FF) == 0 {
            if let Err(v) = guard.check(proof_dag.entries.len(), steps_explored >> 10) {
                coverage_limits.push(v.to_coverage_limit());
                violation = Some(v);
                break;
            }
        }

        if found_paths.len() >= max_paths {
            coverage_limits.push(CoverageLimit::new(
                "budget.max_paths_per_rule",
                format!(
                    "rule {} reached max_paths_per_rule={max_paths}",
                    config.rule_id
                ),
            ));
            break;
        }

        let current_depth = proof_dag
            .entries
            .get(proof_idx as usize)
            .map_or(0, |p| usize::from(p.depth));
        if current_depth >= max_steps {
            continue;
        }

        // Check context-specific sanitizer on current node.
        if barrier_set.contains(&u) {
            continue;
        }
        if let Some(node) = edb.nodes.get(u as usize) {
            if san_sym.is_some_and(|s| node.sanitizer_domains.contains(&s)) {
                continue;
            }
        }

        // Sink hit (must traverse >=1 flow edge so a node never self-matches as both source & sink,
        // and access path must be empty or wildcard to prevent disjoint-field FP).
        if sink_set.contains(&u)
            && current_depth > 0
            && (ap.fields.is_empty() || ap.wildcard_tail)
        {
            let per_sink = sink_hit_counts.entry(u).or_insert(0);
            if *per_sink >= 2 {
                continue;
            }
            let steps = proof_dag.reconstruct_path(proof_idx, max_steps);
            let src_node = steps.first().map_or(u, |s| s.node_id);
            let canonical_sig = steps
                .iter()
                .map(|s| format!("{}:{}", s.node_id, s.call_site_id))
                .collect::<Vec<_>>()
                .join("->");
            let path_id = format!(
                "path:{}",
                sha256_hex(format!("{}|{}", config.rule_id, canonical_sig).as_bytes())
            );
            if seen_path_ids.insert(path_id.clone()) {
                *per_sink += 1;
                found_paths.push(MaterializedFlowPath {
                    path_id,
                    rule_id: config.rule_id.clone(),
                    source_node: src_node,
                    sink_node: u,
                    steps,
                });
            }
            continue;
        }

        let u_fn = edb.nodes.get(u as usize).map_or(0, |n| n.enclosing_fn);
        let nbrs = edb.dfg_fwd_csr.neighbors(u);
        let e_idxs = edb.dfg_fwd_csr.neighbor_edge_indices(u);

        for (&v, &e_idx) in nbrs.iter().zip(e_idxs.iter()) {
            if !stage1.surviving.contains(v) || barrier_set.contains(&v) {
                continue;
            }
            let Some(edge) = edb.edges.get(e_idx as usize) else {
                continue;
            };
            if san_sym.is_some_and(|s| edge.sanitizer_domain == s) {
                continue;
            }

            // O(1) Reps-Horwitz-Sagiv Summary Jump Edge when entering a pure helper function
            // (no internal sinks, no nested user calls, empty access-path): avoids O(N^2) re-exploration.
            if edge.kind == EdgeKind::ArgToParam && edge.call_site_id != 0 && ap.fields.is_empty() {
                if let Some(&(callee_fn, p_idx)) = param_to_fn_idx.get(&v) {
                    if !sink_fns.contains(&callee_fn) {
                        if let Some(sum) = summaries_by_fn.get(&callee_fn) {
                            if !sum.has_nested_calls {
                                let mut stack_bytes = Vec::with_capacity(call_stack.len() * 4);
                                for &cs in &call_stack {
                                    stack_bytes.extend_from_slice(&cs.to_le_bytes());
                                }
                                let stack_hash = fnv1a64(&stack_bytes);
                                let ap_hash = fnv1a64(&[u8::from(ap.wildcard_tail)]);
                                let callee_returns: &[u32] = fn_id_to_idx
                                    .get(&callee_fn)
                                    .and_then(|&fi| edb.functions.get(fi))
                                    .map_or(&[], |fm| fm.return_node_ids.as_slice());
                                for &(sp_idx, ret_idx) in &sum.param_to_returns {
                                    if sp_idx != p_idx {
                                        continue;
                                    }
                                    let Some(&ret_node) = callee_returns.get(ret_idx) else {
                                        continue;
                                    };
                                    let r_nbrs = edb.dfg_fwd_csr.neighbors(ret_node);
                                    let r_eidxs = edb.dfg_fwd_csr.neighbor_edge_indices(ret_node);
                                    for (&ret_dst, &re_idx) in r_nbrs.iter().zip(r_eidxs.iter()) {
                                        if !stage1.surviving.contains(ret_dst)
                                            || barrier_set.contains(&ret_dst)
                                        {
                                            continue;
                                        }
                                        let Some(re) = edb.edges.get(re_idx as usize) else {
                                            continue;
                                        };
                                        if re.kind == EdgeKind::ReturnToCall
                                            && re.call_site_id == edge.call_site_id
                                            && visited_states.insert((ret_dst, stack_hash, ap_hash))
                                        {
                                            // Preserve 2-step `ArgToParam -> ReturnToCall` proof chain for SARIF codeFlows (`RT-SG-06`).
                                            let arg_depth =
                                                u16::try_from(current_depth + 1).unwrap_or(u16::MAX);
                                            let arg_pidx = proof_dag.push(ProofNode {
                                                node_id: v,
                                                edge_kind: Some(EdgeKind::ArgToParam),
                                                call_site_id: edge.call_site_id,
                                                parent: Some(proof_idx),
                                                depth: arg_depth,
                                            });
                                            let next_depth =
                                                u16::try_from(current_depth + 2).unwrap_or(u16::MAX);
                                            let next_pidx = proof_dag.push(ProofNode {
                                                node_id: ret_dst,
                                                edge_kind: Some(EdgeKind::ReturnToCall),
                                                call_site_id: edge.call_site_id,
                                                parent: Some(arg_pidx),
                                                depth: next_depth,
                                            });
                                            summary_jumps_applied =
                                                summary_jumps_applied.saturating_add(1);
                                            queue.push_back((
                                                ret_dst,
                                                call_stack.clone(),
                                                ap.clone(),
                                                next_pidx,
                                            ));
                                        }
                                    }
                                }
                                continue;
                            }
                        }
                    }
                }
            }

            // Context-sensitive call/return matching (IFDS matched-parentheses rule + empty-stack guard).
            let mut next_stack = call_stack.clone();
            match edge.kind {
                EdgeKind::ArgToParam => {
                    if edge.call_site_id != 0 {
                        if next_stack.contains(&edge.call_site_id) || next_stack.len() >= 4 {
                            continue;
                        }
                        next_stack.push(edge.call_site_id);
                    }
                }
                EdgeKind::ReturnToCall => {
                    if let Some(&top) = next_stack.last() {
                        if edge.call_site_id != 0 && top != edge.call_site_id {
                            continue;
                        }
                        next_stack.pop();
                    } else if edge.call_site_id != 0 && !source_origin_fns.contains(&u_fn) {
                        continue;
                    }
                }
                _ => {}
            }

            // Access-path field sensitivity (`FieldStore` pushes field, `FieldLoad` pops matching field).
            let next_ap = match edge.kind {
                EdgeKind::FieldStore | EdgeKind::ContainerPut => {
                    if !edb.sym(edge.field_key).is_empty() {
                        ap.push_field(edge.field_key)
                    } else {
                        ap.clone()
                    }
                }
                EdgeKind::FieldLoad | EdgeKind::ContainerGet => {
                    if !edb.sym(edge.field_key).is_empty() {
                        match ap.pop_field(edge.field_key) {
                            Some(popped) => popped,
                            None => continue, // Disjoint field access — 0 false positive!
                        }
                    } else {
                        ap.clone()
                    }
                }
                _ => ap.clone(),
            };

            let mut ap_bytes = Vec::with_capacity(next_ap.fields.len() * 4 + 1);
            for f in &next_ap.fields {
                ap_bytes.extend_from_slice(&f.as_u32().to_le_bytes());
            }
            ap_bytes.push(u8::from(next_ap.wildcard_tail));
            let ap_hash = fnv1a64(&ap_bytes);
            let mut stack_bytes = Vec::with_capacity(next_stack.len() * 4);
            for &cs in &next_stack {
                stack_bytes.extend_from_slice(&cs.to_le_bytes());
            }
            let stack_hash = fnv1a64(&stack_bytes);

            if visited_states.insert((v, stack_hash, ap_hash)) {
                let next_depth = u16::try_from(current_depth + 1).unwrap_or(u16::MAX);
                let next_pidx = proof_dag.push(ProofNode {
                    node_id: v,
                    edge_kind: Some(edge.kind),
                    call_site_id: edge.call_site_id,
                    parent: Some(proof_idx),
                    depth: next_depth,
                });
                queue.push_back((v, next_stack, next_ap, next_pidx));
            }
        }
    }

    IfdsAnalysisResult {
        paths: found_paths,
        stage1_stats: stage1.stats,
        proof_nodes_explored: proof_dag.entries.len(),
        summary_cache_hits: summary_cache.hits.saturating_sub(hits_before),
        summary_cache_misses: summary_cache.misses.saturating_sub(misses_before),
        summary_jumps_applied,
        violation,
        coverage_limits,
    }
}
