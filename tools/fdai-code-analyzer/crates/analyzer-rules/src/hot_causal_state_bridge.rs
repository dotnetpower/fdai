// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stateful Object/Class Field Multi-Method Causal Bridge (`hot_causal_state_bridge.rs`, HOT ToT Sweep 3).
//!
//! Connects 2-method stateful object flows across unseen OOP frameworks and SDKs (Java/Spring,
//! TypeScript/NestJS, Python classes, Go struct methods, Rust impl blocks):
//! - Method A (constructor/setter): `this.cmd = req.query.cmd` / `self.target = user_input`
//! - Method B (executor): `exec(this.cmd)` / `os.system(self.target)`
//!
//! Enforces Pearl Alternate-Path Sufficiency across all writes to the same field in the file/class:
//! if ANY unblocked write originates from an untrusted Tier-1 or Tier-2 root, returns a genuine
//! 3-Hop multi-method witness `[SetterRoot -> FieldWrite -> Sink]` (`PN == 1.0`).
//! Only when EVERY write is dominated by a domain-exact, non-spoofed `unless` barrier does it report
//! `all_paths_blocked = true`.
//!
//! Constitutional invariants: `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, O(N) bounded budgets.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use analyzer_edb::{CodeEdb, EdbNode, NodeKind, SymId};

use crate::hot_causal_bridge::{
    extract_bridge_identifiers, is_conditional_library_api_root, run_symbol_alias_tot_sweep2,
};
use crate::hot_causal_generalizer::{
    is_domain_exact_causal_barrier, is_universal_untrusted_root,
};

/// Bounded per-file node scan cap ensuring strict O(1) per sink / O(N) whole-repository complexity.
const MAX_FILE_STATE_SCAN: usize = 256;

/// Builds a bounded `file_id -> Vec<node_id>` index once per report for O(1) Sweep 3 lookups.
#[must_use]
pub fn build_nodes_by_file(edb: &CodeEdb) -> BTreeMap<SymId, Vec<u32>> {
    let mut map: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    for node in &edb.nodes {
        if node.kind == NodeKind::File {
            continue;
        }
        let entry = map.entry(node.span.file_id).or_default();
        if entry.len() < MAX_FILE_STATE_SCAN {
            entry.push(node.id);
        }
    }
    map
}

/// Extracts `this.<field>` / `self.<field>` / `s.<field>` object-field names from a snippet slice.
#[must_use]
pub fn extract_object_field_names(snippet: &str) -> Vec<String> {
    let mut out = Vec::new();
    for prefix in ["this.", "self.", "this->", "self->"] {
        let mut start = 0usize;
        while let Some(pos) = snippet[start..].find(prefix) {
            let abs = start + pos + prefix.len();
            let rest = &snippet[abs..];
            let field: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let after = rest.as_bytes().get(field.len()).copied();
            // Skip method calls like `this.execute(...)`; capture only state fields!
            if field.len() >= 2 && after != Some(b'(') && !out.contains(&field) {
                out.push(field);
            }
            start = abs;
        }
    }
    out
}

/// HOT ToT Sweep 3 — Stateful Object/Class Field 2-Method Causal Bridge.
///
/// Returns `(Option<witness_path>, all_paths_blocked_by_barrier, spoofed_barrier_detected)`.
#[must_use]
pub fn run_object_field_tot_sweep3(
    edb: &CodeEdb,
    sink_node: &EdbNode,
    cwe_id: &str,
    file_nodes: &[u32],
    nodes_by_fn: &BTreeMap<u32, Vec<u32>>,
) -> (Option<Vec<u32>>, bool, bool) {
    let (sbar, ssp) = is_domain_exact_causal_barrier(edb, sink_node, cwe_id);
    if sbar && !ssp {
        return (None, true, false);
    }
    let sink_snip = edb.sym(sink_node.code_snippet);
    let target_fields = extract_object_field_names(sink_snip);
    if target_fields.is_empty() {
        return (None, false, ssp);
    }

    let mut saw_unblocked_witness: Option<Vec<u32>> = None;
    let mut saw_blocked_write = false;
    let mut saw_spoofed = ssp;

    for &nid in file_nodes {
        if nid == sink_node.id {
            continue;
        }
        let Some(wn) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let wsnip = edb.sym(wn.code_snippet);
        let Some((lhs, rhs)) = wsnip.split_once('=') else {
            continue;
        };
        if lhs.ends_with(['!', '<', '>']) || rhs.starts_with('=') {
            continue;
        }
        let written_fields = extract_object_field_names(lhs);
        if !written_fields.iter().any(|wf| target_fields.contains(wf)) {
            continue;
        }

        let (wbar, wsp) = is_domain_exact_causal_barrier(edb, wn, cwe_id);
        if wsp {
            saw_spoofed = true;
        }
        if wbar && !wsp {
            saw_blocked_write = true;
            continue;
        }

        // Case 1: RHS itself is directly an untrusted expression (e.g., `this.cmd = req.query.cmd`)
        if is_universal_untrusted_root(edb, wn) {
            saw_unblocked_witness = Some(vec![nid, sink_node.id]);
            break;
        }

        // Case 2: Trace RHS identifiers back inside the setter/constructor function via Sweep 2
        let setter_nodes_owned: Vec<u32>;
        let setter_nodes: &[u32] = if let Some(v) = nodes_by_fn.get(&wn.enclosing_fn) {
            v.as_slice()
        } else {
            setter_nodes_owned = file_nodes
                .iter()
                .copied()
                .filter(|&id| {
                    edb.nodes
                        .get(id as usize)
                        .is_some_and(|n| n.enclosing_fn == wn.enclosing_fn)
                })
                .collect();
            setter_nodes_owned.as_slice()
        };
        if !setter_nodes.is_empty() {
            let (sw2_w, sw2_blk, sw2_sp, _sw2_const) =
                run_symbol_alias_tot_sweep2(edb, wn, cwe_id, setter_nodes, true);
            if sw2_sp {
                saw_spoofed = true;
            }
            if let Some(mut w) = sw2_w {
                if !w.contains(&sink_node.id) {
                    w.push(sink_node.id);
                }
                if w.len() >= 2 {
                    saw_unblocked_witness = Some(w);
                    break;
                }
            } else if sw2_blk && !sw2_sp {
                saw_blocked_write = true;
                continue;
            }
            // Direct setter param match fallback when `wn` snippet is `self.cmd = cmd_in`
            let rhs_idents = extract_bridge_identifiers(rhs);
            for &snid in setter_nodes {
                let Some(sn) = edb.nodes.get(snid as usize) else {
                    continue;
                };
                if sn.kind == NodeKind::Param
                    && rhs_idents.iter().any(|id| id == edb.sym(sn.name))
                    && (is_universal_untrusted_root(edb, sn)
                        || is_conditional_library_api_root(edb, sn))
                {
                    saw_unblocked_witness = Some(vec![snid, nid, sink_node.id]);
                    break;
                }
            }
            if saw_unblocked_witness.is_some() {
                break;
            }
        }
    }

    if let Some(w) = saw_unblocked_witness {
        return (Some(w), false, saw_spoofed);
    }
    (None, saw_blocked_write && !saw_spoofed, saw_spoofed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan};

    #[test]
    fn bridges_two_method_object_field_flow_and_respects_setter_barrier() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("service.py");
        let sp = |ln: u32| SourceSpan {
            file_id: f,
            start_line: ln,
            start_col: 1,
            end_line: ln,
            end_col: 45,
        };
        let f_set = edb.add_node(NodeKind::Function, Language::Python, "set_target", "svc.set_target", "fn", 0, sp(1), "def set_target(self, target):");
        let p_t = edb.add_node(NodeKind::Param, Language::Python, "target", "svc.set_target.target", "str", f_set, sp(1), "target");
        let w_f = edb.add_node(NodeKind::Expr, Language::Python, "self.target", "svc.self.target", "str", f_set, sp(2), "self.target = target");
        let f_run = edb.add_node(NodeKind::Function, Language::Python, "run", "svc.run", "fn", 0, sp(4), "def run(self):");
        let sink = edb.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", f_run, sp(5), "os.system(self.target)");
        edb.finalize();

        let by_file = build_nodes_by_file(&edb);
        let by_fn = crate::hot_causal_promoter::build_nodes_by_enclosing_fn(&edb);
        let (w, blk, _) = run_object_field_tot_sweep3(
            &edb,
            &edb.nodes[sink as usize],
            "CWE-78",
            &by_file[&f],
            &by_fn,
        );
        assert!(!blk);
        assert_eq!(w, Some(vec![p_t, w_f, sink]));

        // Safe-Twin: setter applies domain-exact `shlex.quote` -> blocked!
        let mut edb_s = CodeEdb::new();
        let fs = edb_s.intern("safe_svc.py");
        let sps = |ln: u32| SourceSpan { file_id: fs, start_line: ln, start_col: 1, end_line: ln, end_col: 50 };
        let fs_set = edb_s.add_node(NodeKind::Function, Language::Python, "set_target", "svc.set_target", "fn", 0, sps(1), "def set_target(self, target):");
        let _ps_t = edb_s.add_node(NodeKind::Param, Language::Python, "target", "svc.set_target.target", "str", fs_set, sps(1), "target");
        let _ws_f = edb_s.add_node(NodeKind::Expr, Language::Python, "self.target", "svc.self.target", "str", fs_set, sps(2), "self.target = shlex.quote(target)");
        let fs_run = edb_s.add_node(NodeKind::Function, Language::Python, "run", "svc.run", "fn", 0, sps(4), "def run(self):");
        let sink_s = edb_s.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", fs_run, sps(5), "os.system(self.target)");
        edb_s.finalize();
        let by_file_s = build_nodes_by_file(&edb_s);
        let by_fn_s = crate::hot_causal_promoter::build_nodes_by_enclosing_fn(&edb_s);
        let (ws, blks, _) = run_object_field_tot_sweep3(
            &edb_s,
            &edb_s.nodes[sink_s as usize],
            "CWE-78",
            &by_file_s[&fs],
            &by_fn_s,
        );
        assert!(ws.is_none() && blks, "domain-exact shlex.quote in setter must block CWE-78");
    }
}
