// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Cross-File 3-Hop HOT × Pearl Causality Witness Synthesizer & Pearl Rung 3 Cut-Dominance Verifier (`hot_causal_crossfile.rs`).
//!
//! 1. `verify_chokepoint_cut_dominance`: proves Pearl `do(Sanitize(chokepoint))` severs 100% of dataflow paths `src -> dst`.
//! 2. `count_distinct_causal_paths`: quantifies `(unblocked_paths, blocked_paths)` so partial sanitizers NEVER suppress unblocked bypasses.
//! 3. `synthesize_cross_file_witness`: stitches caller witness (File A) with interprocedural wrapper summary (File B/C) into a verified 3-Hop+ chain.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

const MAX_CUT_EXPLORED: usize = 128;
const MAX_PATH_VISITS: usize = 96;
const MAX_PATH_DEPTH: usize = 10;
const MAX_WITNESS_CHAIN: usize = 64;

#[inline]
#[must_use]
pub fn is_trackable_file_path(path: &str) -> bool {
    !path.trim().is_empty()
}


pub fn verify_chokepoint_cut_dominance(
    edb: &analyzer_edb::CodeEdb,
    src_id: u32,
    dst_id: u32,
    chokepoint_id: u32,
) -> bool {
    if src_id == dst_id {
        return chokepoint_id == src_id;
    }
    if chokepoint_id == src_id || chokepoint_id == dst_id {
        return true;
    }
    let mut visited: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut q: std::collections::VecDeque<u32> = std::collections::VecDeque::new();
    visited.insert(src_id);
    q.push_back(src_id);
    let mut explored = 0usize;
    while let Some(u) = q.pop_front() {
        if u == dst_id {
            return false;
        }
        explored += 1;
        if explored > MAX_CUT_EXPLORED {
            return false;
        }
        let nbrs = edb.dfg_fwd_csr.neighbors(u);
        let eidxs = edb.dfg_fwd_csr.neighbor_edge_indices(u);
        for (&v, &eidx) in nbrs.iter().zip(eidxs.iter()) {
            if v == chokepoint_id {
                continue;
            }
            if edb.edges.get(eidx as usize).is_some_and(|e| !e.kind.is_dataflow()) {
                continue;
            }
            if visited.insert(v) {
                q.push_back(v);
            }
        }
    }
    true
}

pub fn count_distinct_causal_paths(
    edb: &analyzer_edb::CodeEdb,
    src_id: u32,
    dst_id: u32,
    cwe_id: &str,
) -> (usize, usize) {
    let mut unblocked = 0usize;
    let mut blocked = 0usize;
    let mut q: std::collections::VecDeque<(u32, usize, bool)> = std::collections::VecDeque::new();
    let mut vis_u: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut vis_b: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let src_blocked = edb.nodes.get(src_id as usize).is_some_and(|sn| {
        let (hb, sp) = crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, sn, cwe_id);
        hb && !sp
    });
    q.push_back((src_id, 0, src_blocked));
    if src_blocked {
        vis_b.insert(src_id);
    } else {
        vis_u.insert(src_id);
    }
    let mut visits = 0usize;
    while let Some((u, depth, is_blk)) = q.pop_front() {
        visits += 1;
        if visits > MAX_PATH_VISITS || depth > MAX_PATH_DEPTH {
            continue;
        }
        if u == dst_id {
            if is_blk { blocked += 1; } else { unblocked += 1; }
            continue;
        }
        let nbrs = edb.dfg_fwd_csr.neighbors(u);
        let eidxs = edb.dfg_fwd_csr.neighbor_edge_indices(u);
        for (&v, &eidx) in nbrs.iter().zip(eidxs.iter()) {
            if edb.edges.get(eidx as usize).is_some_and(|e| !e.kind.is_dataflow()) {
                continue;
            }
            let Some(vn) = edb.nodes.get(v as usize) else { continue; };
            let (hb, sp) = crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, vn, cwe_id);
            let nblk = is_blk || (hb && !sp);
            if v == dst_id {
                if nblk { blocked += 1; } else { unblocked += 1; }
                continue;
            }
            let set = if nblk { &mut vis_b } else { &mut vis_u };
            if set.insert(v) {
                q.push_back((v, depth + 1, nblk));
            }
        }
    }
    (unblocked, blocked)
}

pub fn synthesize_cross_file_witness(
    edb: &analyzer_edb::CodeEdb,
    caller_witness: &[u32],
    wrapper_fn_id: u32,
    wrapper_sink_id: u32,
) -> Option<Vec<u32>> {
    if caller_witness.len() < 2 {
        return None;
    }
    let cap = caller_witness.len().min(MAX_WITNESS_CHAIN);
    let mut chain: Vec<u32> = Vec::with_capacity(cap + 2);
    for &nid in caller_witness.iter().take(MAX_WITNESS_CHAIN) {
        if edb.nodes.get(nid as usize).is_some() && !chain.contains(&nid) {
            chain.push(nid);
        }
    }
    if wrapper_fn_id != 0
        && edb.nodes.get(wrapper_fn_id as usize).is_some()
        && !chain.contains(&wrapper_fn_id)
    {
        chain.push(wrapper_fn_id);
    }
    if wrapper_sink_id != 0
        && edb.nodes.get(wrapper_sink_id as usize).is_some()
        && !chain.contains(&wrapper_sink_id)
    {
        chain.push(wrapper_sink_id);
    }
    if chain.len() >= 3 {
        Some(chain)
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan};

    #[test]
    fn test_module_invariants() {
        assert!(is_trackable_file_path("src/controller.py"));
        assert!(!is_trackable_file_path("   "));
    }

    #[test]
    fn pearl_rung3_cut_dominance_multipath_sufficiency_and_crossfile_3hop_witness() {
        // 1. Diamond graph: one path sanitized, one path unblocked -> Pearl Rung 3 MUST preserve risk!
        let mut edb = CodeEdb::new();
        let f = edb.intern("diamond.py");
        let sp = SourceSpan { file_id: f, start_line: 1, start_col: 1, end_line: 1, end_col: 40 };
        let src = edb.add_node(NodeKind::Param, Language::Python, "req", "d.req", "str", 1, sp, "req.args");
        let san = edb.add_node(NodeKind::Var, Language::Python, "clean", "d.clean", "str", 1, sp, "clean = shlex.quote(req)");
        let raw = edb.add_node(NodeKind::Var, Language::Python, "raw", "d.raw", "str", 1, sp, "raw = req");
        let sink = edb.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", 1, sp, "os.system(x)");
        edb.add_edge(src, san, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(san, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(src, raw, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(raw, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let (unblocked, blocked) = count_distinct_causal_paths(&edb, src, sink, "CWE-78");
        assert!(unblocked >= 1 && blocked >= 1, "diamond must show both unblocked and blocked paths");
        assert!(!verify_chokepoint_cut_dominance(&edb, src, sink, san), "non-dominating branch node is NOT a cut vertex");

        // 2. Linear chain: middle node IS a dominant cut vertex under `do(Sanitize(mid))`
        let mut edb2 = CodeEdb::new();
        let f2 = edb2.intern("linear.java");
        let sp2 = SourceSpan { file_id: f2, start_line: 1, start_col: 1, end_line: 1, end_col: 40 };
        let a = edb2.add_node(NodeKind::Param, Language::Java, "expr", "a.expr", "String", 1, sp2, "expr");
        let m = edb2.add_node(NodeKind::Var, Language::Java, "parsed", "a.parsed", "String", 1, sp2, "parsed = expr.trim()");
        let z = edb2.add_node(NodeKind::CallSite, Language::Java, "parseExpression", "spel.parseExpression", "any", 1, sp2, "parser.parseExpression(parsed)");
        edb2.add_edge(a, m, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb2.add_edge(m, z, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb2.finalize();
        assert!(verify_chokepoint_cut_dominance(&edb2, a, z, m));

        // 3. Cross-file 3-Hop+ zero-shot discovery (`ctrl.py` -> `svc.py::run_custom_job` -> `os.system`)
        let mut edb3 = CodeEdb::new();
        let fa = edb3.intern("ctrl.py");
        let fb = edb3.intern("svc.py");
        let sa = |ln: u32| SourceSpan { file_id: fa, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let sb = |ln: u32| SourceSpan { file_id: fb, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let f_ctrl = edb3.add_node(NodeKind::Function, Language::Python, "handle", "ctrl.handle", "fn", 0, sa(1), "def handle(req):");
        let p_req = edb3.add_node(NodeKind::Param, Language::Python, "req", "ctrl.handle.req", "any", f_ctrl, sa(1), "u = request.args.get('job')");
        let call_svc = edb3.add_node(NodeKind::CallSite, Language::Python, "run_custom_job", "svc.run_custom_job", "any", f_ctrl, sa(2), "run_custom_job(u)");
        edb3.add_edge(p_req, call_svc, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);

        let f_svc = edb3.add_node(NodeKind::Function, Language::Python, "run_custom_job", "svc.run_custom_job", "fn", 0, sb(1), "def run_custom_job(job_cmd):");
        let p_job = edb3.add_node(NodeKind::Param, Language::Python, "job_cmd", "svc.run_custom_job.job_cmd", "str", f_svc, sb(1), "job_cmd");
        let s_sys = edb3.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", f_svc, sb(2), "os.system(job_cmd)");
        edb3.add_edge(p_job, s_sys, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let b_svc = edb3.intern("run_custom_job");
        let q_svc = edb3.intern("svc.run_custom_job");
        edb3.functions.push(FunctionMeta {
            fn_node_id: f_svc,
            language: Language::Python,
            qual_name: q_svc,
            bare_name: b_svc,
            file_id: fb,
            body_digest: String::new(),
            param_node_ids: vec![p_job],
            return_node_ids: vec![],
            is_route_entry: false,
            has_auth_guard: false,
        });
        edb3.finalize();

        let hits = crate::hot_causal_generalizer::discover_hot_causal_unseen_findings(
            &edb3,
            &std::collections::BTreeSet::new(),
        );
        assert!(
            hits.iter().any(|h| h.cwe_id == "CWE-78" && h.steps.len() >= 3),
            "expected cross-file 3-hop+ witness for custom wrapper; got {:?}",
            hits.iter().map(|h| (h.cwe_id, h.steps.len())).collect::<Vec<_>>()
        );
    }
}
