// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Closure & Outer-Scope Lexical Capture Causal Bridge (`hot_causal_closure.rs`, HOT ToT Sweep 4).
//!
//! Bridges lexical captures where an inner arrow function, callback, or nested closure invokes a sink
//! using a variable bound in an enclosing outer function or module top-level scope (`enclosing_fn` differs).
//! Enforces Pearl Alternate-Path Sufficiency and bounded O(N) traversal (`depth <= 4`, `visits <= 48`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[inline]
#[must_use]
pub fn is_capturable_outer_ident(ident: &str) -> bool {
    !ident.trim().is_empty()
}


pub fn run_closure_outer_scope_tot_sweep4(
    edb: &analyzer_edb::CodeEdb,
    sink_node: &analyzer_edb::EdbNode,
    cwe_id: &str,
    file_nodes: &[u32],
) -> (Option<Vec<u32>>, bool, bool) {
    let (sbar, ssp) = crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, sink_node, cwe_id);
    if sbar && !ssp { return (None, true, false); }
    let ssnip = edb.sym(sink_node.code_snippet);
    // Never confuse object-field accesses (`self.target`, `this.cmd`) with outer-scope lexical variables
    // (those are handled exclusively by Sweep 3 `hot_causal_state_bridge`).
    if ssnip.contains("self.") || ssnip.contains("this.") {
        return (None, false, ssp);
    }
    let seeds = crate::hot_causal_bridge::extract_bridge_identifiers(
        ssnip.find('(').map_or(ssnip, |i| &ssnip[i + 1..]),
    );
    if seeds.is_empty() { return (None, false, ssp); }
    let sink_fn_parent = edb
        .nodes
        .get(sink_node.enclosing_fn as usize)
        .map(|n| n.enclosing_fn)
        .unwrap_or(0);
    const MAX_CLOSURE_FILE_SCAN: usize = 512;
    const MAX_CLOSURE_VISITS: usize = 48;
    let mut outer_defs: std::collections::BTreeMap<String, Vec<u32>> = std::collections::BTreeMap::new();
    for &nid in file_nodes.iter().take(MAX_CLOSURE_FILE_SCAN) {
        if nid == sink_node.id { continue; }
        let Some(n) = edb.nodes.get(nid as usize) else { continue; };
        if n.span.start_line > sink_node.span.start_line { continue; }
        if n.enclosing_fn == sink_node.enclosing_fn && sink_node.enclosing_fn != 0 { continue; }
        // Only capture from true outer lexical scopes (module top-level `0` OR enclosing parent function,
        // NEVER from unrelated sibling class methods!).
        if n.enclosing_fn != 0 && n.enclosing_fn != sink_fn_parent {
            let enclosing_covers_sink = edb.nodes.get(n.enclosing_fn as usize).is_some_and(|fn_n| {
                fn_n.span.start_line <= sink_node.span.start_line
                    && fn_n.span.end_line >= sink_node.span.start_line
            });
            if !enclosing_covers_sink {
                continue;
            }
        }
        let n_name = edb.sym(n.name);
        if n.kind == analyzer_edb::NodeKind::Param && n_name.len() >= 2 {
            outer_defs.entry(n_name.to_owned()).or_default().push(nid);
        }
        let sn = edb.sym(n.code_snippet);
        if let Some((lhs, rhs)) = sn.split_once('=') {
            if !lhs.ends_with(['!', '<', '>']) && !rhs.starts_with('=') {
                for id in crate::hot_causal_bridge::extract_bridge_identifiers(lhs) {
                    outer_defs.entry(id).or_default().push(nid);
                }
            }
        }
    }
    let mut q: std::collections::VecDeque<(String, u32, usize, bool)> = std::collections::VecDeque::new();
    let mut vis_u: std::collections::BTreeSet<(String, u32)> = std::collections::BTreeSet::new();
    let mut vis_b: std::collections::BTreeSet<(String, u32)> = std::collections::BTreeSet::new();
    let mut next_hop: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    for id in seeds {
        if vis_u.insert((id.clone(), sink_node.id)) { q.push_back((id, sink_node.id, 0, false)); }
    }
    let (mut uroot, mut saw_b, mut saw_sp, mut visits) = (None, false, ssp, 0usize);
    while let Some((id, cid, depth, blk)) = q.pop_front() {
        visits += 1;
        if visits > MAX_CLOSURE_VISITS || depth >= 4 { continue; }
        let Some(dnids) = outer_defs.get(&id) else { continue; };
        for &dnid in dnids {
            if dnid == cid { continue; }
            let Some(dn) = edb.nodes.get(dnid as usize) else { continue; };
            let (hb, sp) = crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, dn, cwe_id);
            if sp { saw_sp = true; }
            let nblk = blk || (hb && !sp);
            let is_r = crate::hot_causal_generalizer::is_universal_untrusted_root(edb, dn)
                || crate::hot_causal_bridge::is_conditional_library_api_root(edb, dn);
            if is_r {
                if nblk { saw_b = true; } else {
                    next_hop.entry(dnid).or_insert(cid);
                    if uroot.is_none() { uroot = Some(dnid); }
                }
                continue;
            }
            let dsn = edb.sym(dn.code_snippet);
            if (dn.is_constant_literal || dn.const_str.is_some()) && !dsn.contains('+') && !dsn.contains("${") {
                continue;
            }
            let rhs = match dsn.split_once('=') { Some((_, r)) if !r.starts_with('=') => r, _ => dsn };
            for rid in crate::hot_causal_bridge::extract_bridge_identifiers(rhs) {
                if rid == id { continue; }
                let set = if nblk { &mut vis_b } else { &mut vis_u };
                if set.insert((rid.clone(), dnid)) {
                    if !nblk { next_hop.entry(dnid).or_insert(cid); }
                    q.push_back((rid, dnid, depth + 1, nblk));
                }
            }
        }
    }
    if let Some(root_id) = uroot {
        let mut chain = vec![root_id];
        let mut cur = root_id;
        for _ in 0..6 {
            if cur == sink_node.id { break; }
            if let Some(&nx) = next_hop.get(&cur) {
                if chain.contains(&nx) { break; }
                chain.push(nx);
                cur = nx;
            } else { break; }
        }
        if chain.last().copied() == Some(sink_node.id) && chain.len() >= 2 {
            return (Some(chain), false, saw_sp);
        }
        return (Some(vec![root_id, sink_node.id]), false, saw_sp);
    }
    (None, saw_b && !saw_sp, saw_sp)
}
#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{CodeEdb, Language, NodeKind, SourceSpan};

    #[test]
    fn test_module_invariants() {
        assert!(is_capturable_outer_ident("cmd_in"));
        assert!(!is_capturable_outer_ident("   "));
    }

    #[test]
    fn sweep4_bridges_outer_scope_closure_capture_and_enforces_domain_barrier() {
        // 1. JS/TS outer-scope `req.query.cmd` captured inside inner arrow callback -> `cp.exec(cmd_in)`
        let mut edb = CodeEdb::new();
        let f = edb.intern("cb.ts");
        let sp = |ln: u32| SourceSpan { file_id: f, start_line: ln, start_col: 1, end_line: ln, end_col: 45 };
        let outer = edb.add_node(NodeKind::Function, Language::TypeScript, "setup", "cb.setup", "fn", 0, sp(1), "export function setup(req)");
        let v = edb.add_node(NodeKind::Var, Language::TypeScript, "cmd_in", "cb.cmd_in", "str", outer, sp(2), "const cmd_in = req.query.cmd");
        let inner = edb.add_node(NodeKind::Function, Language::TypeScript, "cb", "cb.inner", "fn", outer, sp(3), "() => {");
        let sink = edb.add_node(NodeKind::CallSite, Language::TypeScript, "exec", "cp.exec", "any", inner, sp(4), "cp.exec(cmd_in)");
        edb.finalize();
        let (w, blk, _) = run_closure_outer_scope_tot_sweep4(&edb, &edb.nodes[sink as usize], "CWE-78", &[outer, v, inner, sink]);
        assert!(!blk && w == Some(vec![v, sink]));

        // 2. Safe-Twin: outer scope sanitizes with domain-exact `shlex.quote` -> blocked!
        let mut edb_s = CodeEdb::new();
        let fs = edb_s.intern("cb_safe.py");
        let sps = |ln: u32| SourceSpan { file_id: fs, start_line: ln, start_col: 1, end_line: ln, end_col: 50 };
        let fo = edb_s.add_node(NodeKind::Function, Language::Python, "outer", "cb.outer", "fn", 0, sps(1), "def outer(request):");
        let vs = edb_s.add_node(NodeKind::Var, Language::Python, "cmd_in", "cb.cmd_in", "str", fo, sps(2), "cmd_in = shlex.quote(request.args.get('c'))");
        let fi = edb_s.add_node(NodeKind::Function, Language::Python, "inner", "cb.inner", "fn", fo, sps(3), "def inner():");
        let ss = edb_s.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", fi, sps(4), "os.system(cmd_in)");
        edb_s.finalize();
        let (ws, blks, _) = run_closure_outer_scope_tot_sweep4(&edb_s, &edb_s.nodes[ss as usize], "CWE-78", &[fo, vs, fi, ss]);
        assert!(ws.is_none() && blks);
    }
}
