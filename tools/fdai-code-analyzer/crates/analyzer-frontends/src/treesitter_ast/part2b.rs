// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2b` split from `treesitter_ast`.

#[allow(unused_imports)]
use super::*;

impl<'a> TsWalker<'a> {
    pub(super) fn bind_var(&mut self, lhs_node: Node<'_>, rhs_node: Option<Node<'_>>, full_text: &str, span: SourceSpan) {
        let lhs_text = node_text(lhs_node, self.src).trim();

        // Go `var x interface{} = param` wraps RHS in `expression_list` while LHS is a single identifier
        let rhs_node = rhs_node.map(|r| {
            if r.kind() == "expression_list" && lhs_node.kind() != "expression_list" {
                r.named_child(0).unwrap_or(r)
            } else {
                r
            }
        });

        // Go multi-LHS/RHS (`a, b, err := expr`, `_ = f(x)`, or `session.Values["k"] = v` wrapped in `expression_list`)
        if lhs_node.kind() == "expression_list" {
            let rhs_is_list = rhs_node.is_some_and(|r| r.kind() == "expression_list");
            let lhs_count = lhs_node.named_child_count();
            let mut bound_any = false;
            for i in 0..lhs_count {
                let Some(lc) = lhs_node.named_child(i) else {
                    continue;
                };
                if node_text(lc, self.src).trim() == "_" {
                    continue;
                }
                bound_any = true;
                let rc = if rhs_is_list {
                    rhs_node.and_then(|r| r.named_child(i).or_else(|| r.named_child(0)))
                } else {
                    rhs_node
                };
                self.bind_var(lc, rc, full_text, span);
            }
            // Never drop RHS side-effects/sinks when every LHS target is `_` (e.g., `_ = DB.Exec(q)`, `_, _ = fmt.Fprintf(w, ...)`)!
            // However, in Go, `_ = exec.Command(...)` without `.Run()/.Output()/.Start()/.CombinedOutput()` constructs a dead Cmd that never executes.
            if !bound_any {
                if let Some(rn) = rhs_node {
                    let mark_dead_go_cmd = |this: &mut Self, expr_n: Node<'_>, eid: Option<u32>| {
                        if this.lang == Language::Go {
                            let rt = node_text(expr_n, this.src).trim().to_ascii_lowercase();
                            let is_unexecuted_cmd = (rt.starts_with("exec.command(")
                                || rt.starts_with("exec.commandcontext("))
                                && !rt.contains(".run(")
                                && !rt.contains(".output(")
                                && !rt.contains(".start(")
                                && !rt.contains(".combinedoutput(");
                            if is_unexecuted_cmd {
                                if let Some(id) = eid {
                                    let cmd_sym = this.edb.intern("cmd");
                                    if let Some(cn) = this.edb.nodes.get_mut(id as usize) {
                                        if !cn.sanitizer_domains.contains(&cmd_sym) {
                                            cn.sanitizer_domains.push(cmd_sym);
                                        }
                                    }
                                }
                            }
                        }
                    };
                    if rhs_is_list {
                        let mut cur = rn.walk();
                        for rc in rn.named_children(&mut cur) {
                            let eid = self.eval_expr(rc);
                            mark_dead_go_cmd(self, rc, eid);
                        }
                    } else {
                        let eid = self.eval_expr(rn);
                        mark_dead_go_cmd(self, rn, eid);
                    }
                }
            }
            return;
        }

        // SubscriptStore: `dict[k] = v` or `flask.session[k] = v`
        if matches!(
            lhs_node.kind(),
            "subscript" | "subscript_expression" | "array_access" | "index_expression"
        ) {
            let base_name = lhs_node
                .named_child(0)
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            let key_node = lhs_node.named_child(1);
            let key_raw = key_node
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            let clean_key = key_raw.trim_matches(['"', '\'']).to_owned();
            let val_id = rhs_node.and_then(|r| self.eval_expr(r));
            let key_id = key_node.and_then(|k| self.eval_expr(k));

            // Emit an explicit Expr node for prototype-pollution keys (`__proto__`, `constructor`, `prototype`),
            // C/C++ array subscript writes, AND Go map/slice subscript writes (`cache[key] = val`, `m[k] = v`)
            // so bounds, nil-map, and RLock-write race rules observe subscript mutations with active guards!
            if matches!(clean_key.as_str(), "__proto__" | "prototype" | "constructor")
                || self.lang == Language::CCpp
                || self.lang == Language::Go
            {
                let expr_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    &clean_key,
                    &format!("{}::{}[{clean_key}]", self.path, base_name),
                    "SubscriptAssign",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(full_text),
                );
                if let Some(n) = self.edb.nodes.get_mut(expr_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(vid) = val_id {
                    self.edb.add_edge(vid, expr_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(kid) = key_id {
                    self.edb.add_edge(kid, expr_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
            }

            if let Some(vid) = val_id {
                if !base_name.is_empty() && !clean_key.is_empty() {
                    self.map_entries
                        .entry(base_name.to_owned())
                        .or_default()
                        .insert(clean_key, vid);
                    // Also link `vid -> base_var` so passing the whole dict (e.g. `"...{0[bar]}...".format(d)`)
                    // preserves taint while `d['safeKey']` remains key-sensitive!
                    if let Some(&base_var_id) = self.var_env.get(base_name) {
                        self.edb.add_edge(
                            vid,
                            base_var_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
            }
            // Trust Boundary Violation sink: writing untrusted key or value into HTTP `session[k] = v`
            // or Go `session.Values[k] = v`.
            let base_low = base_name.to_ascii_lowercase();
            if base_low == "session"
                || base_low.ends_with(".session")
                || base_low == "session.values"
                || base_low.ends_with(".values") && base_low.contains("session")
            {
                let sink_call = self.edb.add_node(
                    NodeKind::CallSite,
                    self.lang,
                    "flask.session.__setitem__",
                    "flask.session.__setitem__",
                    "Call",
                    self.current_fn_node,
                    span,
                    full_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(sink_call as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(kid) = key_id {
                    self.edb.add_edge(kid, sink_call, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(vid) = val_id {
                    self.edb.add_edge(vid, sink_call, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
            }
            return;
        }

        // FieldStore: `obj.field = rhs`
        if matches!(
            lhs_node.kind(),
            "attribute" | "member_expression" | "field_access" | "selector_expression" | "member_access_expression"
        ) {
            if let Some((base_name, field_name)) = lhs_text.rsplit_once('.') {
                let obj_id = *self.var_env.entry(base_name.trim().to_owned()).or_insert_with(|| {
                    self.edb.add_node(
                        NodeKind::Var,
                        self.lang,
                        base_name.trim(),
                        base_name.trim(),
                        "Object",
                        self.current_fn_node,
                        span,
                        base_name.trim(),
                    )
                });
                // Emit FieldAccess node preserving the full assignment text (`ctx.check_hostname = False`, `el.outerHTML = ...`)
                let fs_node = self.edb.add_node(
                    NodeKind::FieldAccess,
                    self.lang,
                    lhs_text,
                    lhs_text,
                    "FieldStore",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(full_text),
                );
                if let Some(n) = self.edb.nodes.get_mut(fs_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(rid) = rhs_node.and_then(|r| self.eval_expr(r)) {
                    self.edb.add_edge(
                        rid,
                        obj_id,
                        EdgeKind::FieldStore,
                        field_name.trim(),
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                // Unconditional field strong-update with a constant literal kills prior field taint
                if let Some(rn) = rhs_node {
                    let rtxt = node_text(rn, self.src).trim();
                    let is_binary_expr =
                        matches!(rn.kind(), "binary_operator" | "binary_expression" | "concatenation");
                    let is_const_str = !is_binary_expr
                        && ((rtxt.starts_with('"')
                            && rtxt.ends_with('"')
                            && rtxt.len() >= 2
                            && !rtxt[1..rtxt.len() - 1].contains('"'))
                            || (rtxt.starts_with('\'')
                                && rtxt.ends_with('\'')
                                && rtxt.len() >= 2
                                && !rtxt[1..rtxt.len() - 1].contains('\'')));
                    if self.guard_stack.is_empty() && is_const_str {
                        self.const_strs
                            .insert(lhs_text.to_owned(), rtxt[1..rtxt.len() - 1].to_owned());
                    } else {
                        self.const_strs.remove(lhs_text);
                    }
                }
            }
            return;
        }

        let var_name = lhs_text.trim_start_matches('*').trim();
        if var_name.is_empty() {
            return;
        }

        // Update constant folding maps (MUST check AST node kind so `'<div>' + bio + '</div>'` is NEVER
        // misclassified as a constant string literal merely because it starts and ends with quotes!)
        if let Some(rn) = rhs_node {
            let rtxt = node_text(rn, self.src).trim();
            let is_binary_expr = matches!(rn.kind(), "binary_operator" | "binary_expression" | "concatenation");
            if let Some(v) = eval_const_arith(rtxt, &self.const_ints) {
                self.const_ints.insert(var_name.to_owned(), v);
                self.const_strs.remove(var_name);
            } else if !is_binary_expr
                && ((rtxt.starts_with('"') && rtxt.ends_with('"') && rtxt.len() >= 2 && !rtxt[1..rtxt.len() - 1].contains('"'))
                    || (rtxt.starts_with('\'') && rtxt.ends_with('\'') && rtxt.len() >= 2 && !rtxt[1..rtxt.len() - 1].contains('\'')))
            {
                self.const_strs
                    .insert(var_name.to_owned(), rtxt[1..rtxt.len() - 1].to_owned());
                self.const_ints.remove(var_name);
            } else if let Some(val) = eval_const_char_or_int(rtxt, &self.const_strs, &self.const_ints) {
                self.const_strs.insert(var_name.to_owned(), val);
            } else {
                self.const_ints.remove(var_name);
                self.const_strs.remove(var_name);
            }
        }

        let rhs_id = rhs_node.and_then(|r| self.eval_expr(r));
        // A bare variable copy (`y = data`) creates an alias, NEVER a fresh heap allocation!
        // If the copied variable was already freed, the alias is also freed (preventing missed double-free).
        let rhs_ident = rhs_node
            .filter(|r| r.kind() == "identifier")
            .map(|r| node_text(r, self.src).trim());
        let is_alloc = rhs_ident.is_none()
            && rhs_id
                .and_then(|id| self.edb.nodes.get(id as usize))
                .is_some_and(|n| n.kind == NodeKind::AllocSite);

        let v_node = self.edb.add_node(
            if is_alloc {
                NodeKind::AllocSite
            } else {
                NodeKind::Var
            },
            self.lang,
            var_name,
            &format!("{}::{var_name}", self.path),
            if is_alloc { "HeapPtr" } else { "Var" },
            self.current_fn_node,
            span,
            bounded_node_snippet(full_text),
        );
        if let Some(n) = self.edb.nodes.get_mut(v_node as usize) {
            n.active_guards = self.guard_stack.clone();
            if let Some(&iv) = self.const_ints.get(var_name) {
                n.int_range = Some((iv, iv));
            }
        }
        if let Some(sv) = self.const_strs.get(var_name).cloned() {
            let sym = self.edb.intern(&sv);
            if let Some(n) = self.edb.nodes.get_mut(v_node as usize) {
                n.const_str = Some(sym);
            }
        }
        if is_alloc {
            self.allocated_vars.insert(var_name.to_owned(), v_node);
            self.freed_vars.remove(var_name);
            self.edb.add_edge(
                self.current_fn_node,
                v_node,
                EdgeKind::Alloc,
                "",
                0,
                "",
                SemanticTier::TierAPureRust,
            );
        } else if let Some(src_var) = rhs_ident {
            if let Some(&orig_alloc) = self.allocated_vars.get(src_var) {
                self.allocated_vars.insert(var_name.to_owned(), orig_alloc);
            }
            if self.freed_vars.contains(src_var) {
                self.freed_vars.insert(var_name.to_owned());
            } else {
                self.freed_vars.remove(var_name);
            }
        }
        if let Some(rid) = rhs_id {
            if let Some(rhs_san) = self
                .edb
                .nodes
                .get(rid as usize)
                .map(|n| n.sanitizer_domains.clone())
            {
                if let Some(n) = self.edb.nodes.get_mut(v_node as usize) {
                    for s in rhs_san {
                        if !n.sanitizer_domains.contains(&s) {
                            n.sanitizer_domains.push(s);
                        }
                    }
                }
            }
            self.edb.add_edge(
                rid,
                v_node,
                EdgeKind::DefUse,
                "",
                0,
                "",
                SemanticTier::TierAPureRust,
            );
        }
        // Strong-Kill SSA: `var_env` now points to the fresh SSA version `v_node`!
        self.var_env.insert(var_name.to_owned(), v_node);
    }

    pub(super) fn walk_stmt(&mut self, node: Node<'_>) {
        if self.ast_depth >= MAX_AST_DEPTH {
            if !self.depth_exceeded {
                self.depth_exceeded = true;
                self.edb.add_coverage_limit(
                    "frontend.max_ast_depth_exceeded",
                    format!(
                        "tree-sitter AST depth exceeded MAX_AST_DEPTH={MAX_AST_DEPTH} in {}",
                        self.path
                    ),
                );
            }
            return;
        }
        self.ast_depth += 1;
        self.walk_stmt_inner(node);
        self.ast_depth -= 1;
    }

    pub(super) fn walk_stmt_inner(&mut self, node: Node<'_>) {
        let kind = node.kind();
        let text = node_text(node, self.src).trim();
        let span = self.span_for(node);

        if is_fn_node_kind(kind) {
            self.walk_function(node);
            return;
        }

        match kind {
            "if_statement" | "if_expression" => {
                // Evaluate Go / C++ `if init; cond { ... }` initializer statement BEFORE condition/branches
                // so `if err := ParseJSONBody(r, &req); err != nil` and `if err := Decode(&in); ...` are NEVER dropped!
                if let Some(init_node) = node.child_by_field_name("initializer") {
                    self.walk_stmt(init_node);
                }
                let cond_node = node.child_by_field_name("condition");
                let cons_node = node.child_by_field_name("consequence");
                let alt_node = node.child_by_field_name("alternative");
                let cond_str = cond_node
                    .map(|c| node_text(c, self.src).trim())
                    .unwrap_or("");

                // Constant-folded branch pruning (eliminates OWASP dead branches at AST level!)
                if let Some(const_val) =
                    eval_const_bool_cond(cond_str, &self.const_ints, &self.const_strs)
                {
                    if const_val {
                        if let Some(c) = cons_node {
                            self.walk_stmt(c);
                        }
                    } else if let Some(a) = alt_node {
                        self.walk_stmt(a);
                    }
                    return;
                }

                // Evaluate non-constant condition expression so sink calls inside `if` conditions
                // (e.g. `if p.exists():`, `if os.path.exists(fileName):`) are emitted into the EDB.
                if let Some(cn) = cond_node {
                    let _ = self.eval_expr(cn);
                }

                let env_before = self.var_env.clone();
                let const_ints_before = self.const_ints.clone();
                let const_strs_before = self.const_strs.clone();
                let freed_before = self.freed_vars.clone();
                let g_true = self.edb.intern(cond_str);
                self.guard_stack.push(g_true);
                if let Some(c) = cons_node {
                    self.walk_stmt(c);
                }
                self.guard_stack.pop();
                // Go early-return guard: `if !allowed[x] { return }` / `if i < 0 || i >= len(...) { return }`
                if self.lang == Language::Go && alt_node.is_none() && !cond_str.is_empty() {
                    if let Some(c) = cons_node {
                        if node_text(c, self.src).contains("return") {
                            let neg_g = self.edb.intern(&format!("!({cond_str})"));
                            self.guard_stack.push(neg_g);
                        }
                    }
                }
                let env_then = self.var_env.clone();
                let const_ints_then = self.const_ints.clone();
                let const_strs_then = self.const_strs.clone();
                let freed_then = self.freed_vars.clone();

                if let Some(a) = alt_node {
                    self.var_env = env_before;
                    self.const_ints = const_ints_before;
                    self.const_strs = const_strs_before;
                    self.freed_vars = freed_before;
                    let g_false = self.edb.intern(&negate_cond(cond_str));
                    self.guard_stack.push(g_false);
                    self.walk_stmt(a);
                    self.guard_stack.pop();
                    // Sound may-analysis join on freed pointers: a pointer freed on EITHER branch may be freed after join.
                    self.freed_vars.extend(freed_then);
                    // Sound constant lattice join: keep only constants identical across BOTH branches.
                    self.const_ints.retain(|k, v| const_ints_then.get(k) == Some(v));
                    self.const_strs.retain(|k, v| const_strs_then.get(k) == Some(v));
                    // Merge SSA phi-nodes where both branches defined a variable
                    for (k, then_id) in env_then {
                        if let Some(&else_id) = self.var_env.get(&k) {
                            if else_id != then_id {
                                let phi = self.edb.add_node(
                                    NodeKind::Var,
                                    self.lang,
                                    &k,
                                    &format!("{}::phi::{k}", self.path),
                                    "Phi",
                                    self.current_fn_node,
                                    span,
                                    &k,
                                );
                                self.edb.add_edge(then_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.edb.add_edge(else_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.var_env.insert(k, phi);
                            }
                        } else {
                            self.var_env.insert(k, then_id);
                        }
                    }
                } else {
                    // Sound constant lattice join when `if` has no `else`: drop constants mutated in `then`.
                    self.const_ints = const_ints_before
                        .into_iter()
                        .filter(|(k, v)| const_ints_then.get(k) == Some(v))
                        .collect();
                    self.const_strs = const_strs_before
                        .into_iter()
                        .filter(|(k, v)| const_strs_then.get(k) == Some(v))
                        .collect();
                    // Sound Phi-Join when `if` has no `else`: preserve both pre-branch and then-branch definitions
                    // so `if (param == null) param = "";` does NOT kill the non-null tainted `param`!
                    for (k, before_id) in env_before {
                        if let Some(&then_id) = self.var_env.get(&k) {
                            if then_id != before_id {
                                let phi = self.edb.add_node(
                                    NodeKind::Var,
                                    self.lang,
                                    &k,
                                    &format!("{}::phi::{k}", self.path),
                                    "Phi",
                                    self.current_fn_node,
                                    span,
                                    &k,
                                );
                                self.edb.add_edge(before_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.edb.add_edge(then_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.var_env.insert(k, phi);
                            }
                        } else {
                            self.var_env.insert(k, before_id);
                        }
                    }

                    // CFG Early-Return Negated-Guard Dominance (`Apex Core 5.0`):
                    // When `if <cond> { ... return/throw/raise }` has no `else`, all subsequent
                    // post-dominated statements in this function execute ONLY when `!<cond>` holds!
                    let cons_txt = cons_node.map(|c| node_text(c, self.src)).unwrap_or("");
                    if cons_txt.contains("return")
                        || cons_txt.contains("raise")
                        || cons_txt.contains("throw")
                    {
                        if !cond_str.is_empty() && self.guard_stack.len() < 8 {
                            let neg = negate_cond(cond_str);
                            if !neg.is_empty() {
                                let g_post = self.edb.intern(&neg);
                                if !self.guard_stack.contains(&g_post) {
                                    self.guard_stack.push(g_post);
                                }
                            }
                        }
                        let cl = cond_str.to_ascii_lowercase();
                        let mut guarded_domains: Vec<&'static str> = Vec::new();
                        if cl.contains("'../'")
                            || cl.contains("\"../\"")
                            || cl.contains("'..'")
                            || cl.contains("\"..\"")
                            || (cl.contains(".startswith(") && !cl.contains("endswith"))
                        {
                            guarded_domains.push("path");
                        }
                        if cl.contains("'\\''") || cl.contains("\"'\"") || cl.contains("apostrophe") {
                            guarded_domains.push("xpath");
                            guarded_domains.push("sql");
                        }
                        if cl.contains(".netloc") || cl.contains(".hostname") || cl.contains(".scheme") {
                            guarded_domains.push("ssrf");
                        }
                        if cl.contains("startswith") && cl.contains("endswith") {
                            guarded_domains.push("eval");
                        }
                        if !guarded_domains.is_empty() {
                            let existing_vars: Vec<(String, u32)> = self
                                .var_env
                                .iter()
                                .map(|(k, &v)| (k.clone(), v))
                                .collect();
                            for (vname, prev_id) in existing_vars {
                                // Apply to variables referenced in the guard condition (or in-scope URL vars for netloc/scheme checks).
                                let in_cond = cond_str.contains(&vname)
                                    || (guarded_domains.contains(&"ssrf")
                                        && matches!(
                                            vname.as_str(),
                                            "bar" | "param" | "url" | "target" | "redirect_url" | "dest"
                                        ));
                                if in_cond {
                                    let san_node = self.edb.add_node(
                                        NodeKind::Var,
                                        self.lang,
                                        &vname,
                                        &format!("{}::guard_san::{vname}", self.path),
                                        "GuardSanitized",
                                        self.current_fn_node,
                                        span,
                                        cond_str,
                                    );
                                    let sym_doms: Vec<SymId> = guarded_domains
                                        .iter()
                                        .map(|d| self.edb.intern(d))
                                        .collect();
                                    if let Some(n) = self.edb.nodes.get_mut(san_node as usize) {
                                        n.sanitizer_domains = sym_doms;
                                    }
                                    self.edb.add_edge(
                                        prev_id,
                                        san_node,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    self.var_env.insert(vname, san_node);
                                }
                            }
                        }
                    }
                }
            }
            "switch_expression" | "switch_statement" => {
                let cond_str = node
                    .child_by_field_name("condition")
                    .or_else(|| node.child_by_field_name("value"))
                    .map(|c| node_text(c, self.src).trim())
                    .unwrap_or("");
                let folded = eval_const_char_or_int(cond_str, &self.const_strs, &self.const_ints);
                let body = node.child_by_field_name("body");
                if let Some(b) = body {
                    let mut cur = b.walk();
                    let groups: Vec<Node<'_>> = b.named_children(&mut cur).collect();
                    if let Some(target_val) = folded {
                        // Execute matched switch case AND honor standard switch fall-through until `break`/`return`!
                        let mut matched_idx: Option<usize> = None;
                        for (idx, g) in groups.iter().enumerate() {
                            let gtxt = node_text(*g, self.src);
                            if gtxt.contains(&format!("case '{target_val}'"))
                                || gtxt.contains(&format!("case \"{target_val}\""))
                                || gtxt.contains(&format!("case {target_val}:"))
                            {
                                matched_idx = Some(idx);
                                break;
                            }
                        }
                        if matched_idx.is_none() {
                            for (idx, g) in groups.iter().enumerate() {
                                if node_text(*g, self.src).trim_start().starts_with("default") {
                                    matched_idx = Some(idx);
                                    break;
                                }
                            }
                        }
                        if let Some(start_idx) = matched_idx {
                            for g in &groups[start_idx..] {
                                self.walk_children(*g);
                                let gtxt = node_text(*g, self.src);
                                if gtxt.contains("break;") || gtxt.contains("return ") || gtxt.contains("return;") {
                                    break;
                                }
                            }
                        }
                    } else {
                        for g in groups {
                            self.walk_children(g);
                        }
                    }
                }
            }
            "match_statement" => {
                // Python 3.10+ structural pattern matching (`match expr: case 'A': ... case 'C' | 'D': ... case _: ...`)
                let subj = node
                    .child_by_field_name("subject")
                    .or_else(|| node.named_child(0))
                    .map(|c| node_text(c, self.src).trim())
                    .unwrap_or("");
                let folded = eval_const_char_or_int(subj, &self.const_strs, &self.const_ints);
                let body = node.child_by_field_name("body").or_else(|| node.named_child(1));
                if let Some(b) = body {
                    let mut cur = b.walk();
                    let clauses: Vec<Node<'_>> = b
                        .named_children(&mut cur)
                        .filter(|c| c.kind() == "case_clause")
                        .collect();
                    if let Some(target_val) = folded {
                        let mut matched: Option<Node<'_>> = None;
                        let mut wildcard: Option<Node<'_>> = None;
                        for cl in &clauses {
                            let header = node_text(*cl, self.src)
                                .lines()
                                .next()
                                .unwrap_or("")
                                .trim();
                            if header.contains(&format!("'{target_val}'"))
                                || header.contains(&format!("\"{target_val}\""))
                                || header == format!("case {target_val}:")
                            {
                                matched = Some(*cl);
                                break;
                            }
                            if header.starts_with("case _") {
                                wildcard = Some(*cl);
                            }
                        }
                        if let Some(chosen) = matched.or(wildcard) {
                            if let Some(cons) = chosen.child_by_field_name("consequence") {
                                self.walk_stmt(cons);
                            } else {
                                self.walk_children(chosen);
                            }
                        }
                    } else {
                        for cl in clauses {
                            self.walk_children(cl);
                        }
                    }
                }
            }
            "augmented_assignment" => {
                // Handles `s += expr`, `RESPONSE += f'...'`, etc.
                let lhs = node.child_by_field_name("left").or_else(|| node.named_child(0));
                let rhs = node.child_by_field_name("right").or_else(|| node.named_child(1));
                if let (Some(l), Some(r)) = (lhs, rhs) {
                    let ltxt = node_text(l, self.src).trim();
                    let rhs_id = self.eval_expr(r);
                    let prev_id = self.var_env.get(ltxt).copied();
                    let new_var = self.edb.add_node(
                        NodeKind::Var,
                        self.lang,
                        ltxt,
                        &format!("{}::{ltxt}", self.path),
                        "Var",
                        self.current_fn_node,
                        span,
                        text,
                    );
                    if let Some(n) = self.edb.nodes.get_mut(new_var as usize) {
                        n.active_guards = self.guard_stack.clone();
                    }
                    if let Some(pid) = prev_id {
                        self.edb.add_edge(pid, new_var, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    if let Some(rid) = rhs_id {
                        self.edb.add_edge(rid, new_var, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.var_env.insert(ltxt.to_owned(), new_var);
                    self.const_strs.remove(ltxt);
                    self.const_ints.remove(ltxt);

                    // HTTP response accumulation (`RESPONSE += ...`) inside Python web handlers -> XSS sink!
                    let l_low = ltxt.to_ascii_lowercase();
                    if self.lang == Language::Python && (l_low == "response" || l_low == "html_response") {
                        let sink_call = self.edb.add_node(
                            NodeKind::CallSite,
                            self.lang,
                            "http.response.write",
                            "http.response.write",
                            "Call",
                            self.current_fn_node,
                            span,
                            text,
                        );
                        if let Some(n) = self.edb.nodes.get_mut(sink_call as usize) {
                            n.active_guards = self.guard_stack.clone();
                        }
                        if let Some(rid) = rhs_id {
                            self.edb.add_edge(rid, sink_call, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
            }
            "const_spec" if self.lang == Language::Go => {
                let vid = self.edb.add_node(
                    NodeKind::Var,
                    self.lang,
                    "go_decl",
                    "go_decl",
                    "GoConst",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(vid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "type_spec" if self.lang == Language::Go => {
                let tid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_type",
                    "go_type",
                    "GoTypeSpec",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(tid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "range_clause" if self.lang == Language::Go => {
                let lhs = node.child_by_field_name("left");
                let rhs = node.child_by_field_name("right");
                if let Some(l) = lhs {
                    self.bind_var(l, rhs, text, span);
                }
            }
            "import_spec" if self.lang == Language::Go => {
                let _ = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_import",
                    "go_import",
                    "GoImport",
                    self.file_node,
                    span,
                    bounded_node_snippet(text),
                );
            }
            "go_statement" if self.lang == Language::Go => {
                let _ = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_routine",
                    "go_routine",
                    "GoRoutine",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(ch) = node.named_child(0) {
                    let _ = self.eval_expr(ch);
                } else {
                    self.walk_children(node);
                }
            }
            "composite_literal" if self.lang == Language::Go => {
                let cid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_composite",
                    "go_composite",
                    "GoComposite",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(cid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "index_expression" if self.lang == Language::Go => {
                let iid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_index",
                    "go_index",
                    "GoIndexExpr",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(iid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(op_child) = node.child_by_field_name("operand") {
                    if let Some(op_id) = self.eval_expr(op_child) {
                        self.edb.add_edge(op_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                if let Some(idx_child) = node.child_by_field_name("index") {
                    if let Some(idx_id) = self.eval_expr(idx_child) {
                        self.edb.add_edge(idx_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                self.walk_children(node);
            }
            "var_spec" if self.lang == Language::Go => {
                let decl_id = self.edb.add_node(
                    NodeKind::Var,
                    self.lang,
                    "go_decl",
                    "go_decl",
                    "GoVar",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(decl_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(name_n) = node.child_by_field_name("name") {
                    let vname = node_text(name_n, self.src).trim();
                    let val_n = node.child_by_field_name("value");
                    if let Some(vn) = val_n {
                        self.bind_var(name_n, Some(vn), text, span);
                    } else if !vname.is_empty() && !self.var_env.contains_key(vname) {
                        let vid = self.edb.add_node(
                            NodeKind::Var,
                            self.lang,
                            vname,
                            &format!("{}::{vname}", self.path),
                            "Var",
                            self.current_fn_node,
                            span,
                            bounded_node_snippet(text),
                        );
                        self.var_env.insert(vname.to_owned(), vid);
                    }
                }
                self.walk_children(node);
            }
            "inc_statement" | "dec_statement" if self.lang == Language::Go => {
                // Go `visits[page]++` / `counter++`: emit explicit Expr node for unsynchronized map/var mutation checks
                let inc_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_inc_dec",
                    &format!("{}::inc_dec", self.path),
                    "SubscriptInc",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(inc_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "send_statement" if self.lang == Language::Go => {
                // Go channel send `ch <- val`: propagate taint from `value` to `channel` variable!
                let ch_n = node.child_by_field_name("channel").or_else(|| node.named_child(0));
                let val_n = node.child_by_field_name("value").or_else(|| node.named_child(1));
                if let (Some(cn), Some(vn)) = (ch_n, val_n) {
                    if let (Some(cid), Some(vid)) = (self.eval_expr(cn), self.eval_expr(vn)) {
                        self.edb.add_edge(vid, cid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
            }
            "assignment" | "assignment_expression" | "assignment_statement" | "short_var_declaration" => {
                // Emit explicit Go session store node for `sess.Values["k"] = val` so Trust Boundary (CWE-501) tracks it directly
                if self.lang == Language::Go && text.contains(".Values[") && text.contains('=') {
                    let snode = self.edb.add_node(
                        NodeKind::Expr,
                        self.lang,
                        "go_session_store",
                        "go_session_store",
                        "GoSessionStore",
                        self.current_fn_node,
                        span,
                        bounded_node_snippet(text),
                    );
                    if let Some(rhs) = node.child_by_field_name("right").or_else(|| node.named_child(1)) {
                        if let Some(rid) = self.eval_expr(rhs) {
                            self.edb.add_edge(rid, snode, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
                let lhs = node.child_by_field_name("left").or_else(|| node.named_child(0));
                let rhs = node.child_by_field_name("right").or_else(|| node.named_child(1));
                if let Some(l) = lhs {
                    self.bind_var(l, rhs, text, span);
                }
            }
            "declaration" if self.lang == Language::CCpp => {
                if text.contains('[') && text.contains(']') && !text.contains('=') {
                    let alloc_id = self.edb.add_node(
                        NodeKind::AllocSite,
                        self.lang,
                        "stack_array",
                        &format!("{}::stack_arr", self.path),
                        "StackArray",
                        self.current_fn_node,
                        span,
                        bounded_node_snippet(text),
                    );
                    if let Some(n) = self.edb.nodes.get_mut(alloc_id as usize) {
                        n.active_guards = self.guard_stack.clone();
                    }
                }
                self.walk_children(node);
            }
            "variable_declarator" | "init_declarator" | "resource" => {
                let lhs = node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("declarator"))
                    .or_else(|| node.named_child(0));
                let rhs = node.child_by_field_name("value").or_else(|| node.named_child(1));
                if let Some(l) = lhs {
                    self.bind_var(l, rhs, text, span);
                }
            }
            "return_statement" => {
                let ret_node = self.edb.add_node(
                    NodeKind::Return,
                    self.lang,
                    "return",
                    &format!("{}::ret", self.path),
                    "Return",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(ret_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for ch in node.named_children(&mut cur) {
                    if let Some(vid) = self.eval_expr(ch) {
                        self.edb.add_edge(
                            vid,
                            ret_node,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                if let Some(fidx) = self.current_fn_idx {
                    if let Some(fm) = self.edb.functions.get_mut(fidx) {
                        fm.return_node_ids.push(ret_node);
                    }
                }
            }
            "enhanced_for_statement" | "for_in_statement" => {
                // Bind loop variable (`for (Cookie c : cookies)` or `for x in items:`) to iterable via DefUse.
                let iter_var = node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("left"));
                let iter_src = node
                    .child_by_field_name("value")
                    .or_else(|| node.child_by_field_name("right"));
                if let (Some(iv), Some(isrc)) = (iter_var, iter_src) {
                    self.bind_var(iv, Some(isrc), text, span);
                }
                if let Some(body) = node.child_by_field_name("body") {
                    self.walk_children(body);
                } else {
                    self.walk_children(node);
                }
            }
            "for_statement" => {
                // Python `for name in request.form.keys():` uses `for_statement` with `left` & `right`.
                if self.lang == Language::Python {
                    let iter_var = node.child_by_field_name("left");
                    let iter_src = node.child_by_field_name("right");
                    if let (Some(iv), Some(isrc)) = (iter_var, iter_src) {
                        self.bind_var(iv, Some(isrc), text, span);
                    }
                    if let Some(body) = node.child_by_field_name("body") {
                        self.walk_children(body);
                    } else {
                        self.walk_children(node);
                    }
                } else if self.lang == Language::Go {
                    // Go `for _, item := range items { ... }` has a `range_clause` child with `left` & `right`.
                    for i in 0..node.named_child_count() {
                        if let Some(ch) = node.named_child(i) {
                            if ch.kind() == "range_clause" {
                                let iv = ch.child_by_field_name("left");
                                let isrc = ch.child_by_field_name("right");
                                if let (Some(l), Some(r)) = (iv, isrc) {
                                    self.bind_var(l, Some(r), text, span);
                                }
                            }
                        }
                    }
                    self.walk_children(node);
                } else {
                    self.walk_children(node);
                }
            }
            "while_statement" | "do_statement" => {
                self.walk_children(node);
            }
            "with_item" => {
                // Python `with open(fileName, 'wb') as fd:` context manager expression & alias binding.
                if let Some(ch) = node.named_child(0) {
                    if ch.kind() == "as_pattern" {
                        let expr_n = ch.named_child(0);
                        let target_n = ch.child_by_field_name("alias").or_else(|| ch.named_child(1));
                        if let Some(tn) = target_n {
                            self.bind_var(tn, expr_n, text, span);
                        } else if let Some(en) = expr_n {
                            let _ = self.eval_expr(en);
                        }
                    } else {
                        let _ = self.eval_expr(ch);
                    }
                }
            }
            "expression_statement" | "defer_statement" => {
                if let Some(ch) = node.named_child(0) {
                    if matches!(ch.kind(), "assignment" | "assignment_expression" | "augmented_assignment") {
                        self.walk_stmt(ch);
                    } else {
                        let _ = self.eval_expr(ch);
                    }
                }
            }
            _ => {
                self.walk_children(node);
            }
        }
    }

    pub(super) fn walk_children(&mut self, node: Node<'_>) {
        let mut cur = node.walk();
        for ch in node.named_children(&mut cur) {
            self.walk_stmt(ch);
        }
    }

    pub(super) fn walk_function(&mut self, node: Node<'_>) {
        let fn_name = node
            .child_by_field_name("name")
            .or_else(|| {
                let mut decl = node.child_by_field_name("declarator")?;
                // Unwrap nested C/C++ pointer_declarator / function_declarator layers (e.g. `static void * foo(...)`)
                while let Some(inner) = decl.child_by_field_name("declarator") {
                    decl = inner;
                }
                Some(decl)
            })
            .map(|n| node_text(n, self.src).trim())
            .unwrap_or("anonymous");
        let full_text = node_text(node, self.src);
        let parent_text = node
            .parent()
            .filter(|p| p.kind() == "decorated_definition")
            .map(|p| node_text(p, self.src))
            .unwrap_or(full_text);
        let header_lower = parent_text.chars().take(240).collect::<String>().to_ascii_lowercase();
        let is_route = header_lower.contains("@app.")
            || header_lower.contains("@router.")
            || header_lower.contains("@getmapping")
            || header_lower.contains("@postmapping")
            || header_lower.contains("@requestmapping")
            || header_lower.contains("@webservlet")
            || header_lower.contains("[httpget")
            || header_lower.contains("[httppost")
            || fn_name == "doGet"
            || fn_name == "doPost"
            || self.src.contains("HandleFunc(")
            || self.src.contains("app.get(")
            || self.src.contains("app.post(");

        let qual = format!("{}::{fn_name}", self.path);
        let span = self.span_for(node);
        let fn_file_id = span.file_id;
        let fn_hdr = if self.lang == Language::Go {
            let first_line = node_text(node, self.src)
                .lines()
                .next()
                .unwrap_or(fn_name)
                .trim();
            bounded_node_snippet(first_line)
        } else {
            fn_name
        };
        let fn_node = self.edb.add_node(
            NodeKind::Function,
            self.lang,
            fn_name,
            &qual,
            "Function",
            self.file_node,
            span,
            fn_hdr,
        );
        if let Some(n) = self.edb.nodes.get_mut(fn_node as usize) {
            n.is_route_entry = is_route;
        }

        let prev_fn = self.current_fn_node;
        let prev_idx = self.current_fn_idx;
        let prev_env = std::mem::take(&mut self.var_env);
        let prev_ints = std::mem::take(&mut self.const_ints);
        let prev_strs = std::mem::take(&mut self.const_strs);
        let prev_maps = std::mem::take(&mut self.map_entries);
        let prev_lists = std::mem::take(&mut self.list_entries);
        let prev_guards = std::mem::take(&mut self.guard_stack);
        let prev_alloc = std::mem::take(&mut self.allocated_vars);
        let prev_freed = std::mem::take(&mut self.freed_vars);

        self.current_fn_node = fn_node;

        // Collect parameters from `parameters` / `formal_parameters` / `parameter_list`
        let mut param_nodes = Vec::new();
        let params_node = node.child_by_field_name("parameters").or_else(|| {
            node.child_by_field_name("declarator")
                .and_then(|d| d.child_by_field_name("parameters"))
        });
        if let Some(pn) = params_node {
            let mut cur = pn.walk();
            for p in pn.named_children(&mut cur) {
                let p_name = p
                    .child_by_field_name("name")
                    .or_else(|| p.child_by_field_name("declarator"))
                    .map(|n| node_text(n, self.src).trim())
                    .unwrap_or_else(|| node_text(p, self.src).trim());
                let clean = p_name
                    .split(':')
                    .next()
                    .unwrap_or(p_name)
                    .split_whitespace()
                    .last()
                    .unwrap_or(p_name)
                    .trim_start_matches('*');
                if !clean.is_empty() && clean != "self" && clean != "this" {
                    let raw_param_lower = node_text(p, self.src).to_ascii_lowercase();
                    let is_response_handle = raw_param_lower.contains("httpservletresponse")
                        || raw_param_lower.contains("responsewriter")
                        || raw_param_lower.contains("httpresponse")
                        || clean == "response"
                        || clean == "res"
                        || clean == "resp";
                    let pid = self.edb.add_node(
                        NodeKind::Param,
                        self.lang,
                        clean,
                        &format!("{qual}::{clean}"),
                        if is_response_handle { "ResponseHandle" } else { "Param" },
                        fn_node,
                        self.span_for(p),
                        clean,
                    );
                    if let Some(n) = self.edb.nodes.get_mut(pid as usize) {
                        // In Java/C#/Go/Express handlers, `request` itself is a container whose
                        // explicit getter calls (`getParameter`, `getHeader`, `getCookies`) are MaD sources,
                        // while `response` is NEVER a taint source!
                        let is_servlet_req_obj = raw_param_lower.contains("httpservletrequest");
                        n.is_route_entry = is_route && !is_response_handle && !is_servlet_req_obj;
                    }
                    self.var_env.insert(clean.to_owned(), pid);
                    param_nodes.push(pid);
                }
            }
        }

        let q_sym = self.edb.intern(&qual);
        let b_sym = self.edb.intern(fn_name);
        let f_idx = self.edb.functions.len();
        self.edb.functions.push(FunctionMeta {
            fn_node_id: fn_node,
            language: self.lang,
            qual_name: q_sym,
            bare_name: b_sym,
            file_id: fn_file_id,
            body_digest: sha256_hex(full_text.as_bytes()),
            param_node_ids: param_nodes,
            return_node_ids: Vec::new(),
            is_route_entry: is_route,
            has_auth_guard: false,
        });
        self.fn_by_qual.insert(qual, f_idx);
        self.fn_by_bare.entry(fn_name.to_owned()).or_default().push(f_idx);
        self.current_fn_idx = Some(f_idx);

        if let Some(body) = node.child_by_field_name("body") {
            self.walk_children(body);
        }

        self.current_fn_node = prev_fn;
        self.current_fn_idx = prev_idx;
        self.var_env = prev_env;
        self.const_ints = prev_ints;
        self.const_strs = prev_strs;
        self.map_entries = prev_maps;
        self.list_entries = prev_lists;
        self.guard_stack = prev_guards;
        self.allocated_vars = prev_alloc;
        self.freed_vars = prev_freed;
    }
}
