// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Static Analysis Core 2.0: Steensgaard Alias Equivalence, Async/Promise/Closure/Middleware
//! Propagation Overlay, and Generic Finite-State Typestate Automaton (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{CodeEdb, EdgeKind, Language, NodeKind, SemanticTier};

/// Summary receipt produced by `apply_alias_and_async_overlay`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AliasAsyncOverlay {
    pub alias_groups: usize,
    pub async_edges_added: usize,
    pub closure_edges_added: usize,
    pub middleware_edges_added: usize,
}

/// Violation emitted by the generic finite-state typestate automaton.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypestateViolation {
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
    pub alloc_node_id: u32,
    pub violation_node_id: u32,
}

/// Compact Steensgaard-style Union-Find over node IDs for O(alpha(N)) alias grouping.
struct UnionFind {
    parent: BTreeMap<u32, u32>,
}

impl UnionFind {
    fn new() -> Self {
        Self {
            parent: BTreeMap::new(),
        }
    }

    fn find(&mut self, x: u32) -> u32 {
        let mut root = x;
        while let Some(&p) = self.parent.get(&root) {
            if p == root {
                break;
            }
            root = p;
        }
        let mut cur = x;
        while let Some(&p) = self.parent.get(&cur) {
            if p == root {
                break;
            }
            self.parent.insert(cur, root);
            cur = p;
        }
        self.parent.entry(root).or_insert(root);
        root
    }

    fn union(&mut self, a: u32, b: u32) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent.insert(rb, ra);
            } else {
                self.parent.insert(ra, rb);
            }
        }
    }
}

/// Non-mutating analysis summary of alias groups and async/closure/middleware links.
#[must_use]
pub fn build_alias_and_async_overlay(edb: &CodeEdb) -> AliasAsyncOverlay {
    let mut clone = edb.clone();
    apply_alias_and_async_overlay(&mut clone)
}

/// Mutates `CodeEdb` (before or after CSR rebuild) to materialize Steensgaard alias links,
/// async/Promise/await propagation, closure/higher-order callback capture edges, and web
/// middleware pipeline flow edges, then rebuilds the CSR adjacency index if edges were added.
pub fn apply_alias_and_async_overlay(edb: &mut CodeEdb) -> AliasAsyncOverlay {
    let mut uf = UnionFind::new();
    let mut existing_df: BTreeSet<(u32, u32)> = BTreeSet::new();
    for e in &edb.edges {
        if matches!(
            e.kind,
            EdgeKind::DefUse | EdgeKind::FieldStore | EdgeKind::FieldLoad | EdgeKind::ClosureCapture
        ) {
            existing_df.insert((e.src, e.dst));
            if e.kind == EdgeKind::DefUse {
                uf.union(e.src, e.dst);
            }
        }
    }

    // Group nodes per enclosing function and per file for bounded O(N) linking.
    let mut by_fn: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut by_file: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        by_fn.entry(n.enclosing_fn).or_default().push(n.id);
        by_file.entry(n.span.file_id.0).or_default().push(n.id);
    }

    let mut new_edges: Vec<(u32, u32)> = Vec::new();
    let mut async_edges_added = 0_usize;
    let mut closure_edges_added = 0_usize;
    let mut middleware_edges_added = 0_usize;
    let mut capped_functions = 0_usize;

    // 1. Alias & Async/Promise/Closure propagation within each function (bounded <= 64 edges/fn).
    for node_ids in by_fn.values() {
        if node_ids.len() < 2 || node_ids.len() > 2048 {
            continue;
        }
        let mut var_defs: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        let mut async_producers: Vec<(u32, String)> = Vec::new();
        let mut closure_consumers: Vec<(u32, String)> = Vec::new();

        for &nid in node_ids {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let name = edb.sym(n.name);
            let snip = edb.sym(n.code_snippet);
            let low = snip.to_ascii_lowercase();

            if matches!(n.kind, NodeKind::Var | NodeKind::Param) && !name.is_empty() {
                var_defs.entry(name.to_owned()).or_default().push(nid);
            }

            // Detect pure pointer/reference/await alias assignments (`&x`, `*p`, `let alias = orig`, `b = await a`).
            // Preserve AST container/field precision: never clobber subscript (`lst[1]`), field (`obj.safe`), or call (`map.get(...)`).
            if n.kind == NodeKind::Var && !name.is_empty() {
                if let Some((_, rhs)) = snip.split_once('=') {
                    let rhs_clean = rhs
                        .trim()
                        .trim_start_matches('&')
                        .trim_start_matches("mut ")
                        .trim_start_matches('*')
                        .trim_start_matches("await ")
                        .trim_end_matches(';');
                    let rhs_ident: String = rhs_clean
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    let rhs_rest = rhs_clean[rhs_ident.len()..].trim();
                    if rhs_rest.is_empty() && !rhs_ident.is_empty() && rhs_ident != name {
                        if let Some(prev_ids) = var_defs.get(&rhs_ident) {
                            if let Some(&src_id) = prev_ids.last() {
                                uf.union(src_id, nid);
                                if existing_df.insert((src_id, nid)) {
                                    new_edges.push((src_id, nid));
                                    if low.contains("await ") || low.contains("promise") {
                                        async_edges_added += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Async/Promise producer: `await ...`, `Promise.resolve(...)`, `.then(...)`, `tokio::spawn`
            if low.contains("await ")
                || low.contains(".then(")
                || low.contains("promise.resolve(")
                || low.contains("tokio::spawn")
                || low.contains("asyncio.create_task")
            {
                async_producers.push((nid, low.clone()));
            }

            // Higher-order closure/callback consumer: `.map(`, `.forEach(`, `.filter(`, `=>`, `move |`
            if low.contains(".map(")
                || low.contains(".foreach(")
                || low.contains(".filter(")
                || low.contains(".flatmap(")
                || low.contains("=>")
                || low.contains("move |")
                || low.contains("lambda ")
            {
                closure_consumers.push((nid, low));
            }
        }

        // Link captured variable definitions into async/closure consumers referencing the identifier.
        let mut fn_added = 0_usize;
        for (cid, clow) in &closure_consumers {
            if fn_added >= 32 {
                break;
            }
            for (vname, vnodes) in &var_defs {
                if vname.len() >= 2 && clow.contains(&vname.to_ascii_lowercase()) {
                    if let Some(&src_id) = vnodes.last() {
                        if src_id != *cid && existing_df.insert((src_id, *cid)) {
                            new_edges.push((src_id, *cid));
                            closure_edges_added += 1;
                            fn_added += 1;
                            if fn_added >= 32 {
                                break;
                            }
                        }
                    }
                }
            }
        }
        for (aid, alow) in &async_producers {
            if fn_added >= 64 {
                break;
            }
            for (vname, vnodes) in &var_defs {
                if vname.len() >= 2 && alow.contains(&vname.to_ascii_lowercase()) {
                    if let Some(&src_id) = vnodes.last() {
                        if src_id != *aid && existing_df.insert((src_id, *aid)) {
                            new_edges.push((src_id, *aid));
                            async_edges_added += 1;
                            fn_added += 1;
                            if fn_added >= 64 {
                                capped_functions += 1;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    if capped_functions > 0 {
        edb.add_coverage_limit(
            "analysis.alias_overlay_capped",
            format!("{capped_functions} function(s) reached per-function alias/async edge cap (64)"),
        );
    }

    // 2. Middleware pipeline flow (`app.use(mw)` / `router.use(mw)` -> subsequent route handlers in file).
    for file_nodes in by_file.values() {
        let mut mw_nodes: Vec<u32> = Vec::new();
        let mut route_nodes: Vec<u32> = Vec::new();
        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let low = edb.sym(n.code_snippet).to_ascii_lowercase();
            if low.contains("app.use(")
                || low.contains("router.use(")
                || low.contains("@app.before_request")
            {
                mw_nodes.push(nid);
            } else if low.contains("app.get(")
                || low.contains("app.post(")
                || low.contains("router.get(")
                || low.contains("router.post(")
                || low.contains("@app.route(")
            {
                route_nodes.push(nid);
            }
        }
        for &mw in mw_nodes.iter().take(8) {
            for &rt in route_nodes.iter().take(16) {
                if mw != rt && existing_df.insert((mw, rt)) {
                    new_edges.push((mw, rt));
                    middleware_edges_added += 1;
                }
            }
        }
    }

    let mut roots: BTreeSet<u32> = BTreeSet::new();
    let keys: Vec<u32> = uf.parent.keys().copied().collect();
    for k in keys {
        roots.insert(uf.find(k));
    }

    if !new_edges.is_empty() {
        for (src, dst) in new_edges {
            edb.add_edge(src, dst, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        }
        edb.finalize();
    }

    AliasAsyncOverlay {
        alias_groups: roots.len(),
        async_edges_added,
        closure_edges_added,
        middleware_edges_added,
    }
}

/// Evaluates generic finite-state typestate automata over every function in `CodeEdb`:
/// 1. Resource lifecycle (`open/fopen/socket/connect` -> missing `close/fclose/with/defer/RAII`) -> `CWE-775`
/// 2. Mutex/lock lifecycle (`pthread_mutex_lock/lock.acquire` -> missing `unlock/release/defer/with`) -> `CWE-667`
/// 3. Privileged admin route missing authorization guard (`admin`/`delete_user` route without authz check) -> `CWE-862`
#[must_use]
pub fn evaluate_generic_typestate(edb: &CodeEdb) -> Vec<TypestateViolation> {
    let mut out = Vec::new();
    let mut by_fn: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.enclosing_fn != 0 {
            by_fn.entry(n.enclosing_fn).or_default().push(n.id);
        }
    }

    for (&fn_id, nids) in &by_fn {
        let Some(fn_node) = edb.nodes.get(fn_id as usize) else {
            continue;
        };
        if fn_node.language == Language::IaCWorkflow {
            continue;
        }
        let fn_name = edb.sym(fn_node.name).to_ascii_lowercase();
        let fn_snip = edb.sym(fn_node.code_snippet).to_ascii_lowercase();

        // Skip test functions or analyzer self-inspection matchers.
        if fn_name.starts_with("test_")
            || fn_name.contains("_test")
            || fn_snip.contains("fdai-ql/")
            || fn_snip.contains("contains(")
        {
            continue;
        }

        let mut open_site: Option<(u32, u32)> = None;
        let mut close_line: Option<u32> = None;
        let mut has_close_or_raii = fn_snip.contains("with ")
            || fn_snip.contains("defer ")
            || fn_snip.contains("using (")
            || fn_snip.contains("try (");

        let mut lock_site: Option<(u32, u32)> = None;
        let mut unlock_line: Option<u32> = None;
        let mut has_unlock_or_guard = fn_snip.contains("defer ")
            || fn_snip.contains("with ")
            || fn_snip.contains("lock_guard")
            || fn_snip.contains("scoped_lock")
            || fn_snip.contains("unique_lock");

        let mut return_lines: Vec<u32> = Vec::new();
        let mut error_guard_return_lines: BTreeSet<u32> = BTreeSet::new();
        let mut has_privileged_op: Option<u32> = None;
        let mut has_authz_guard = false;

        let is_admin_route = fn_snip.contains("/admin/")
            || fn_snip.contains("\"/admin")
            || fn_snip.contains("'/admin")
            || fn_name.contains("admin_delete")
            || fn_name.contains("admin_reset");

        for &nid in nids {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let line_no = n.span.start_line;
            let low = edb.sym(n.code_snippet).to_ascii_lowercase();
            let callee = edb.sym(n.name).to_ascii_lowercase();
            if n.kind == NodeKind::Return || low.starts_with("return") {
                return_lines.push(line_no);
                // Error-Guard Dominance (`Apex Core 5.0`): `if err != nil { return }` / `if !fp { return }`
                // means the open/acquire itself failed, so there is NO acquired handle to leak on this path!
                let is_open_fail_guard = n.active_guards.iter().any(|&g| {
                    let gs = edb.sym(g).to_ascii_lowercase();
                    gs.contains("err != nil")
                        || gs.contains("err!=nil")
                        || gs.contains("== null")
                        || gs.contains("== nil")
                        || gs.contains("== nullptr")
                        || gs.starts_with('!')
                        || gs.contains("is none")
                }) || low.contains("err") && low.contains("return");
                if is_open_fail_guard {
                    error_guard_return_lines.insert(line_no);
                }
            }

            // Typestate 1: Manual resource open vs close (C/C++/Python/Java/Go explicit leak pattern)
            if (low.contains("fopen(") || low.contains("os.open(") || low.contains("fileinputstream("))
                && !low.contains("with ")
                && !low.contains("defer ")
                && open_site.is_none()
            {
                open_site = Some((nid, line_no));
            }
            if low.contains("fclose(")
                || low.contains(".close(")
                || low.contains("defer ")
                || low.contains("with ")
                || callee == "fclose"
                || callee == "close"
            {
                has_close_or_raii = true;
                close_line = Some(close_line.map_or(line_no, |c| c.min(line_no)));
            }

            // Typestate 2: Manual mutex acquire vs release
            // In Rust `acquire()` returns a permit that is released when it goes out of scope.
            if (low.contains("pthread_mutex_lock(")
                || (low.contains(".acquire(") && fn_node.language != Language::Rust)
                || low.contains("mu.lock()"))
                && !low.contains("with ")
                && !low.contains("defer ")
                && lock_site.is_none()
            {
                lock_site = Some((nid, line_no));
            }
            if low.contains("pthread_mutex_unlock(")
                || low.contains(".release(")
                || low.contains("mu.unlock()")
                || low.contains("defer ")
                || callee.contains("unlock")
                || callee.contains("release")
            {
                has_unlock_or_guard = true;
                unlock_line = Some(unlock_line.map_or(line_no, |u| u.min(line_no)));
            }

            // Typestate 3: Privileged admin route missing authorization check
            if is_admin_route
                && (low.contains("delete_user")
                    || low.contains("drop_table")
                    || low.contains("grant_role")
                    || low.contains("reset_tenant")
                    || low.contains("update_billing"))
                && has_privileged_op.is_none()
            {
                has_privileged_op = Some(nid);
            }
            if low.contains("require_admin")
                || low.contains("is_admin")
                || low.contains("hasrole")
                || low.contains("has_role")
                || low.contains("authorize")
                || low.contains("check_permission")
                || low.contains("verify_rbac")
                || low.contains("current_admin")
            {
                has_authz_guard = true;
            }
        }

        if let Some((alloc_id, open_ln)) = open_site {
            let early_return_before_cleanup = close_line.is_some_and(|cl| {
                return_lines
                    .iter()
                    .any(|&rl| rl > open_ln && rl < cl && !error_guard_return_lines.contains(&rl))
            });
            if (!has_close_or_raii || early_return_before_cleanup) && fn_node.language != Language::Rust {
                out.push(TypestateViolation {
                    rule_id: String::from("fdai-ql/typestate-unclosed-resource-leak"),
                    cwe_id: String::from("CWE-775"),
                    title: String::from(
                        "File/stream resource opened without matching close/defer/RAII cleanup on all paths",
                    ),
                    severity: String::from("warning"),
                    alloc_node_id: alloc_id,
                    violation_node_id: fn_id,
                });
            }
        }

        if let Some((lock_id, lock_ln)) = lock_site {
            let early_return_before_cleanup = unlock_line.is_some_and(|ul| {
                return_lines.iter().any(|&rl| rl > lock_ln && rl < ul)
            });
            let released_in_finally = has_unlock_or_guard && releases_in_finally(edb, fn_node);
            if (!has_unlock_or_guard || early_return_before_cleanup) && !released_in_finally {
                out.push(TypestateViolation {
                    rule_id: String::from("fdai-ql/typestate-unreleased-mutex-lock"),
                    cwe_id: String::from("CWE-667"),
                    title: String::from(
                        "Mutex lock acquired without guaranteed unlock/release or RAII lock guard",
                    ),
                    severity: String::from("error"),
                    alloc_node_id: lock_id,
                    violation_node_id: fn_id,
                });
            }
        }

        if let Some(op_id) = has_privileged_op {
            if is_admin_route && !has_authz_guard {
                out.push(TypestateViolation {
                    rule_id: String::from("fdai-ql/typestate-missing-authz-guard"),
                    cwe_id: String::from("CWE-862"),
                    title: String::from(
                        "Privileged admin route executes sensitive mutation without authorization guard",
                    ),
                    severity: String::from("error"),
                    alloc_node_id: fn_id,
                    violation_node_id: op_id,
                });
            }
        }
    }

    out
}

/// `try { return work() } finally { lock.release() }` releases on every path, also on a `return` that
/// is written before the release.
fn releases_in_finally(edb: &CodeEdb, fn_node: &analyzer_edb::EdbNode) -> bool {
    let span = &fn_node.span;
    edb.file_sources.get(&span.file_id).is_some_and(|src| {
        let body = src.lines().skip(span.start_line.saturating_sub(1) as usize);
        let body: Vec<&str> = body.take((span.end_line.saturating_sub(span.start_line) + 1) as usize).collect();
        body.join("\n").to_ascii_lowercase().split_once("finally").is_some_and(|(_, f)| {
            f.contains("release(") || f.contains("unlock(")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::SourceSpan;

    #[test]
    fn alias_async_overlay_and_generic_typestate_detect_violations_with_safe_twins() {
        let mut edb = CodeEdb::new();
        let fid = edb.intern("app.py");
        let sp = |line: u32| SourceSpan {
            file_id: fid,
            start_line: line,
            start_col: 1,
            end_line: line,
            end_col: 40,
        };
        let file_node = edb.add_node(
            NodeKind::File,
            Language::Python,
            "app.py",
            "app.py",
            "File",
            0,
            sp(1),
            "app.py",
        );
        let fnode = edb.add_node(
            NodeKind::Function,
            Language::Python,
            "admin_delete_handler",
            "app::admin_delete_handler",
            "Function",
            file_node,
            sp(1),
            "@app.post('/admin/users/delete')\ndef admin_delete_handler(req):",
        );
        let op = edb.add_node(
            NodeKind::CallSite,
            Language::Python,
            "delete_user",
            "delete_user",
            "Call",
            fnode,
            sp(4),
            "delete_user(req.args['id'])",
        );
        let lock_fn = edb.add_node(
            NodeKind::Function,
            Language::CCpp,
            "critical_section",
            "critical_section",
            "Function",
            0,
            sp(20),
            "void critical_section(pthread_mutex_t *m) {",
        );
        let _lk = edb.add_node(
            NodeKind::CallSite,
            Language::CCpp,
            "pthread_mutex_lock",
            "pthread_mutex_lock",
            "Call",
            lock_fn,
            sp(21),
            "pthread_mutex_lock(m);",
        );
        let _fo = edb.add_node(
            NodeKind::CallSite,
            Language::CCpp,
            "fopen",
            "fopen",
            "Call",
            lock_fn,
            sp(22),
            "FILE *fp = fopen(\"/tmp/a\", \"r\");",
        );
        let safe_fn = edb.add_node(
            NodeKind::Function,
            Language::CCpp,
            "safe_section",
            "safe_section",
            "Function",
            0,
            sp(30),
            "void safe_section(pthread_mutex_t *m) {",
        );
        let _slk = edb.add_node(
            NodeKind::CallSite,
            Language::CCpp,
            "pthread_mutex_lock",
            "pthread_mutex_lock",
            "Call",
            safe_fn,
            sp(31),
            "pthread_mutex_lock(m);",
        );
        let _sulk = edb.add_node(
            NodeKind::CallSite,
            Language::CCpp,
            "pthread_mutex_unlock",
            "pthread_mutex_unlock",
            "Call",
            safe_fn,
            sp(33),
            "pthread_mutex_unlock(m);",
        );
        let _sfo = edb.add_node(
            NodeKind::CallSite,
            Language::CCpp,
            "fopen",
            "fopen",
            "Call",
            safe_fn,
            sp(32),
            "FILE *fp = fopen(\"/tmp/b\", \"r\");",
        );
        let _sfc = edb.add_node(
            NodeKind::CallSite,
            Language::CCpp,
            "fclose",
            "fclose",
            "Call",
            safe_fn,
            sp(34),
            "fclose(fp);",
        );
        let _ = op;
        edb.finalize();

        let ov = apply_alias_and_async_overlay(&mut edb);
        assert_eq!(ov.middleware_edges_added, 0);

        let viols = evaluate_generic_typestate(&edb);
        let ids: BTreeSet<&str> = viols.iter().map(|v| v.rule_id.as_str()).collect();
        assert!(ids.contains("fdai-ql/typestate-missing-authz-guard"));
        assert!(ids.contains("fdai-ql/typestate-unreleased-mutex-lock"));
        assert!(ids.contains("fdai-ql/typestate-unclosed-resource-leak"));
        assert!(!viols.iter().any(|v| v.violation_node_id == safe_fn));
    }
}
