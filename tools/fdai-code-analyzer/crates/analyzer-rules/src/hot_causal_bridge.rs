// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! HOT ToT Multi-Sweep Reverse Symbol-Alias Causal Bridge & 2-Tier Public Library API Root Classifier (`hot_causal_bridge.rs`).
//!
//! Bridges disconnected DFG edges in unseen libraries/frameworks via bounded symbol-alias/field/container
//! reverse traversal (`depth <= 6`, `visits <= 64`, cycle-safe) and enforces Pearl Alternate-Path Sufficiency.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[inline]
#[must_use]
pub fn classify_causal_family(_cwe_id: &str) -> &'static str {
    match _cwe_id {
        "CWE-78" | "CWE-79" | "CWE-89" | "CWE-90" | "CWE-94" | "CWE-95" | "CWE-113"
        | "CWE-134" | "CWE-502" | "CWE-601" | "CWE-611" | "CWE-643" | "CWE-918"
        | "CWE-1321" | "CWE-1336" => "injection",
        "CWE-22" | "CWE-23" | "CWE-36" => "path",
        "CWE-120" | "CWE-121" | "CWE-122" | "CWE-126" | "CWE-127" | "CWE-190" | "CWE-191"
        | "CWE-369" | "CWE-476" | "CWE-789" => "numeric_bounds",
        "CWE-401" | "CWE-415" | "CWE-416" => "resource_lifecycle",
        "CWE-269" | "CWE-287" | "CWE-352" | "CWE-384" | "CWE-862" | "CWE-915" => "authz_boundary",
        _ => "generic",
    }
}

#[inline]
#[must_use]
pub fn is_public_api_param_name(param_name: &str) -> bool {
    {
        let p = param_name.trim().to_ascii_lowercase();
        if p.len() < 2 {
            return false;
        }
        if matches!(
            p.as_str(),
            "res" | "resp" | "response" | "writer" | "out" | "self" | "this" | "ctx" | "context"
                | "cb" | "callback" | "next" | "done" | "err" | "error" | "logger" | "log"
                | "db" | "conn" | "pool" | "tx" | "app" | "router" | "server"
        ) {
            return false;
        }
        matches!(
            p.as_str(),
            "target" | "src" | "source" | "dst" | "dest" | "obj" | "object" | "key" | "keys"
                | "val" | "value" | "file" | "filename" | "filepath" | "path" | "dir" | "opts"
                | "options" | "cfg" | "config" | "str" | "text" | "expr" | "code" | "script"
                | "tmpl" | "tpl" | "template" | "cmd" | "command" | "url" | "uri" | "href"
                | "sql" | "query" | "xml" | "html" | "body" | "data" | "input" | "payload"
                | "arg" | "args" | "param" | "params" | "name" | "id" | "token" | "header"
                | "host" | "addr" | "msg" | "message" | "buf" | "buffer" | "size" | "len"
                | "count" | "num" | "raw" | "content" | "patch" | "props" | "fields"
        ) || p.contains("user")
            || p.contains("input")
            || p.contains("payload")
            || p.contains("path")
            || p.contains("file")
            || p.contains("cmd")
            || p.contains("url")
            || p.contains("sql")
            || p.contains("query")
            || p.contains("tmpl")
            || p.contains("expr")
    }
}


pub fn extract_bridge_identifiers(snippet: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_s = false;
    let mut in_d = false;
    let mut esc = false;
    for ch in snippet.chars() {
        if esc {
            esc = false;
            continue;
        }
        if ch == '\\' && (in_s || in_d) {
            esc = true;
            continue;
        }
        if ch == '\'' && !in_d {
            in_s = !in_s;
            continue;
        }
        if ch == '"' && !in_s {
            in_d = !in_d;
            continue;
        }
        if in_s || in_d {
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if cur.len() >= 2
                && cur.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && !matches!(
                    cur.to_ascii_lowercase().as_str(),
                    "let" | "const" | "var" | "return" | "if" | "else" | "for" | "while"
                        | "true" | "false" | "null" | "none" | "nil" | "undefined" | "new"
                        | "await" | "async" | "def" | "function" | "public" | "private"
                        | "static" | "final" | "void" | "int" | "char" | "str" | "string"
                        | "auto" | "mut" | "pub" | "fn" | "this" | "self" | "sizeof"
                )
                && !out.contains(&cur)
            {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.len() >= 2
        && cur.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && !out.contains(&cur)
    {
        out.push(cur);
    }
    out
}

pub fn is_conditional_library_api_root(edb: &analyzer_edb::CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
    if node.kind != analyzer_edb::NodeKind::Param || node.is_constant_literal {
        return false;
    }
    let pname = edb.sym(node.name);
    if !is_public_api_param_name(pname) {
        return false;
    }
    let Some(fn_node) = edb.nodes.get(node.enclosing_fn as usize) else {
        return true;
    };
    let fn_name = edb.sym(fn_node.name).to_ascii_lowercase();
    let fn_snip = edb.sym(fn_node.code_snippet).to_ascii_lowercase();
    if fn_name.starts_with("sanitize")
        || fn_name.starts_with("escape")
        || fn_name.starts_with("validate")
        || fn_name.starts_with("verify")
        || fn_name.starts_with("test_")
        || fn_name.starts_with("good")
        || fn_name.starts_with("safe_")
        || fn_name.starts_with("log_")
        || fn_name.starts_with("format_")
    {
        return false;
    }
    let is_exported_surface = fn_node.kind == analyzer_edb::NodeKind::Function
        || fn_snip.contains("export ")
        || fn_snip.contains("module.exports")
        || fn_snip.contains("exports.")
        || fn_snip.contains("public ")
        || fn_snip.contains("pub fn ")
        || fn_snip.contains("def ")
        || fn_snip.contains("function ")
        || fn_snip.contains("func ")
        || fn_node.is_route_entry;
    is_exported_surface && !fn_name.starts_with('_')
}

pub fn build_fn_def_index(
    edb: &analyzer_edb::CodeEdb,
    sink_node: &analyzer_edb::EdbNode,
    fn_nodes: &[u32],
    allow_tier2: bool,
) -> (std::collections::BTreeMap<String, Vec<u32>>, bool) {
    const MAX_BRIDGE_FN_SCAN: usize = 256;
    let mut defs: std::collections::BTreeMap<String, Vec<u32>> = std::collections::BTreeMap::new();
    let mut any_root = false;
    for &nid in fn_nodes.iter().take(MAX_BRIDGE_FN_SCAN) {
        if nid == sink_node.id {
            continue;
        }
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        if n.span.file_id != sink_node.span.file_id || n.span.start_line > sink_node.span.start_line {
            continue;
        }
        let is_untrusted = crate::hot_causal_generalizer::is_universal_untrusted_root(edb, n);
        if is_untrusted || (allow_tier2 && is_conditional_library_api_root(edb, n)) {
            any_root = true;
        }
        let n_name = edb.sym(n.name);
        if n.kind == analyzer_edb::NodeKind::Param && n_name.len() >= 2 {
            defs.entry(n_name.to_owned()).or_default().push(nid);
        }
        let sn = edb.sym(n.code_snippet);
        if let Some((lhs, rhs)) = sn.split_once('=') {
            if !lhs.ends_with(['!', '<', '>']) && !rhs.starts_with('=') {
                for id in extract_bridge_identifiers(lhs) {
                    defs.entry(id).or_default().push(nid);
                }
            }
        } else if n_name.len() >= 2 {
            defs.entry(n_name.to_owned()).or_default().push(nid);
        }
        if is_untrusted {
            if let Some(open) = sn.find('(') {
                for id in extract_bridge_identifiers(&sn[open + 1..]) {
                    defs.entry(id).or_default().push(nid);
                }
            }
        }
    }
    (defs, any_root)
}

pub fn run_symbol_alias_tot_sweep2(
    edb: &analyzer_edb::CodeEdb,
    sink_node: &analyzer_edb::EdbNode,
    cwe_id: &str,
    fn_nodes: &[u32],
    allow_tier2: bool,
) -> (Option<Vec<u32>>, bool, bool, bool) {
    let (sbar, ssp) = crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, sink_node, cwe_id);
    if sbar && !ssp { return (None, true, false, false); }
    let ssnip = edb.sym(sink_node.code_snippet);
    let seeds = extract_bridge_identifiers(ssnip.find('(').map_or(ssnip, |i| &ssnip[i + 1..]));
    if seeds.is_empty() { return (None, false, ssp, false); }
    let (defs, any_root) = build_fn_def_index(edb, sink_node, fn_nodes, allow_tier2);
    let mut q: std::collections::VecDeque<(String, u32, usize, bool)> = std::collections::VecDeque::new();
    let mut vis_u: std::collections::BTreeSet<(String, u32)> = std::collections::BTreeSet::new();
    let mut vis_b: std::collections::BTreeSet<(String, u32)> = std::collections::BTreeSet::new();
    let mut next_hop: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    for id in seeds {
        if vis_u.insert((id.clone(), sink_node.id)) { q.push_back((id, sink_node.id, 0, false)); }
    }
    let (mut uroot, mut saw_b, mut saw_sp, mut saw_c, mut vis) = (None, false, ssp, false, 0usize);
    const MAX_BRIDGE_VISITS: usize = 64;
    const MAX_BRIDGE_DEPTH: usize = 6;
    while let Some((id, cid, depth, blk)) = q.pop_front() {
        vis += 1;
        if vis > MAX_BRIDGE_VISITS || depth >= MAX_BRIDGE_DEPTH { continue; }
        let Some(dnids) = defs.get(&id) else { continue; };
        for &dnid in dnids {
            if dnid == cid { continue; }
            let Some(dn) = edb.nodes.get(dnid as usize) else { continue; };
            let (hb, sp) = crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, dn, cwe_id);
            if sp { saw_sp = true; }
            let nblk = blk || (hb && !sp);
            let is_r = crate::hot_causal_generalizer::is_universal_untrusted_root(edb, dn)
                || (allow_tier2 && is_conditional_library_api_root(edb, dn));
            if is_r {
                if nblk { saw_b = true; } else {
                    next_hop.entry(dnid).or_insert(cid);
                    if uroot.is_none() { uroot = Some(dnid); }
                }
                continue;
            }
            let dsn = edb.sym(dn.code_snippet);
            if (dn.is_constant_literal || dn.const_str.is_some())
                && !dsn.contains('+') && !dsn.contains("${") && !dsn.contains("#{")
            {
                saw_c = true;
                continue;
            }
            let rhs = match dsn.split_once('=') { Some((_, r)) if !r.starts_with('=') => r, _ => dsn };
            for rid in extract_bridge_identifiers(rhs) {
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
        for _ in 0..8 {
            if cur == sink_node.id { break; }
            if let Some(&nx) = next_hop.get(&cur) {
                if chain.contains(&nx) { break; }
                chain.push(nx);
                cur = nx;
            } else { break; }
        }
        if chain.last().copied() == Some(sink_node.id) && chain.len() >= 2 {
            return (Some(chain), false, saw_sp, false);
        }
        return (Some(vec![root_id, sink_node.id]), false, saw_sp, false);
    }
    (None, saw_b && !saw_sp, saw_sp, !any_root && !saw_b && saw_c && !saw_sp)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(is_public_api_param_name("target"));
        assert!(!is_public_api_param_name("res"));
        assert_eq!(classify_causal_family("CWE-89"), "injection");
        assert_eq!(classify_causal_family("CWE-23"), "path");
        assert_eq!(classify_causal_family("CWE-191"), "numeric_bounds");
        assert!(extract_bridge_identifiers("exec(cmd_buf, obj.prop)").contains(&String::from("cmd_buf")));

        use analyzer_edb::{CodeEdb, EdgeKind, Language, NodeKind, SemanticTier, SourceSpan};
        // 1. Pearl Alternate-Path Sufficiency: partial sanitizer must NEVER suppress unblocked branch!
        let mut edb = CodeEdb::new();
        let f = edb.intern("alt.py");
        let sp = |ln: u32| SourceSpan { file_id: f, start_line: ln, start_col: 1, end_line: ln, end_col: 45 };
        let fn_id = edb.add_node(NodeKind::Function, Language::Python, "dispatch", "alt.dispatch", "fn", 0, sp(1), "def dispatch(target):");
        let p = edb.add_node(NodeKind::Param, Language::Python, "target", "alt.dispatch.target", "str", fn_id, sp(1), "target");
        let safe_b = edb.add_node(NodeKind::Var, Language::Python, "cmd_arg", "alt.dispatch.cmd_arg", "str", fn_id, sp(2), "cmd_arg = shlex.quote(target)");
        let raw_b = edb.add_node(NodeKind::Var, Language::Python, "cmd_arg", "alt.dispatch.cmd_arg2", "str", fn_id, sp(3), "cmd_arg = target");
        let sink = edb.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", fn_id, sp(4), "os.system(cmd_arg)");
        edb.finalize();
        let (w, blk, _, _) = run_symbol_alias_tot_sweep2(&edb, &edb.nodes[sink as usize], "CWE-78", &[p, safe_b, raw_b, sink], true);
        assert!(!blk && w.is_some());

        // 2. Cross-domain sanitizer (`html.escape` on `CWE-89`) MUST NOT block SQLi!
        let mut edb_x = CodeEdb::new();
        let fx = edb_x.intern("xdom.py");
        let spx = |ln: u32| SourceSpan { file_id: fx, start_line: ln, start_col: 1, end_line: ln, end_col: 45 };
        let fn_x = edb_x.add_node(NodeKind::Function, Language::Python, "find", "xdom.find", "fn", 0, spx(1), "def find(query):");
        let px = edb_x.add_node(NodeKind::Param, Language::Python, "query", "xdom.find.query", "str", fn_x, spx(1), "query");
        let ws = edb_x.add_node(NodeKind::Var, Language::Python, "sql_q", "xdom.find.sql_q", "str", fn_x, spx(2), "sql_q = html.escape(query)");
        let sx = edb_x.add_node(NodeKind::CallSite, Language::Python, "raw_sql", "db.raw_sql", "any", fn_x, spx(3), "db.raw_sql(sql_q)");
        edb_x.finalize();
        let (wx, blkx, _, _) = run_symbol_alias_tot_sweep2(&edb_x, &edb_x.nodes[sx as usize], "CWE-89", &[px, ws, sx], true);
        assert!(!blkx && wx.is_some());

        // 3. C out-param (`fscanf(stdin, "%d", &data)`) -> `data - 1` witness recovery!
        let mut edb2 = CodeEdb::new();
        let f2 = edb2.intern("num.c");
        let sp2 = |ln: u32| SourceSpan { file_id: f2, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let fc = edb2.add_node(NodeKind::Function, Language::CCpp, "bad_num", "num.bad_num", "fn", 0, sp2(1), "void bad_num()");
        let src2 = edb2.add_node(NodeKind::CallSite, Language::CCpp, "fscanf", "fscanf", "int", fc, sp2(2), "fscanf(stdin, \"%d\", &data)");
        let sink2 = edb2.add_node(NodeKind::Expr, Language::CCpp, "sub", "sub", "int", fc, sp2(3), "int res = data - 1;");
        edb2.finalize();
        let (w2, blk2, _, _) = run_symbol_alias_tot_sweep2(&edb2, &edb2.nodes[sink2 as usize], "CWE-191", &[src2, sink2], false);
        assert!(!blk2 && w2.as_ref().is_some_and(|v| v[0] == src2 && v.last() == Some(&sink2)));

        // 4. `ReturnToCall` edge at sink MUST NOT pollute reverse sweep + non-shell `execFileSync` MUST NOT fire!
        let mut edb3 = CodeEdb::new();
        let f3 = edb3.intern("ret.ts");
        let sp3 = |ln: u32| SourceSpan { file_id: f3, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let r_param = edb3.add_node(NodeKind::Param, Language::TypeScript, "query", "ret.helper.query", "str", 1, sp3(1), "query");
        let r_ret = edb3.add_node(NodeKind::Return, Language::TypeScript, "ret", "ret.helper.ret", "str", 1, sp3(2), "return cache.get(query)");
        let r_call = edb3.add_node(NodeKind::CallSite, Language::TypeScript, "helper", "ret.helper", "str", 2, sp3(5), "helper(\"const\")");
        edb3.add_edge(r_param, r_ret, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb3.add_edge(r_ret, r_call, EdgeKind::ReturnToCall, "", 0, "", SemanticTier::TierAPureRust);
        edb3.finalize();
        let sw3 = crate::hot_causal_generalizer::run_real_tot_reverse_sweep(&edb3, r_call, "CWE-78");
        assert_ne!(sw3.verdict, "verified_causal");
        assert!(crate::interproc_sink_summary::classify_primitive_sink_callee("execFileSync", "cp.execFileSync", "cp.execFileSync(bin, ['--help'])").is_none());
        assert!(crate::interproc_sink_summary::classify_primitive_sink_callee("execFileSync", "cp.execFileSync", "cp.execFileSync(bin, args, { shell: true })").is_some());

        // 5. Cyclic symbol-alias graph (`aa = bb; bb = aa`) terminates cleanly with zero FP!
        let mut edb_c = CodeEdb::new();
        let fc2 = edb_c.intern("cyc.js");
        let spc = |ln: u32| SourceSpan { file_id: fc2, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let fn_c = edb_c.add_node(NodeKind::Function, Language::TypeScript, "loop_fn", "cyc.loop_fn", "fn", 0, spc(1), "function loop_fn()");
        let na = edb_c.add_node(NodeKind::Var, Language::TypeScript, "aa", "cyc.aa", "str", fn_c, spc(2), "aa = bb");
        let nb = edb_c.add_node(NodeKind::Var, Language::TypeScript, "bb", "cyc.bb", "str", fn_c, spc(3), "bb = aa");
        let sc = edb_c.add_node(NodeKind::CallSite, Language::TypeScript, "exec", "cp.exec", "any", fn_c, spc(4), "cp.exec(aa)");
        edb_c.finalize();
        let (wc, blkc, _, _) = run_symbol_alias_tot_sweep2(&edb_c, &edb_c.nodes[sc as usize], "CWE-78", &[na, nb, sc], true);
        assert!(wc.is_none() && !blkc);
    }
}
