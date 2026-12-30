// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2` split from `treesitter_ast`.

#[allow(unused_imports)]
use super::*;


impl<'a> TsWalker<'a> {
    pub(super) fn span_for(&self, node: Node<'_>) -> SourceSpan {
        if let Some(map) = self.line_map {
            let s = node.start_position();
            let e = node.end_position();
            let (file_id, start_line) = map
                .get(s.row)
                .copied()
                .or_else(|| map.last().copied())
                .unwrap_or((self.file_id, u32::try_from(s.row + 1).unwrap_or(1)));
            let end_line = map
                .get(e.row)
                .copied()
                .filter(|(fid, _)| *fid == file_id)
                .map_or(start_line, |(_, ln)| ln.max(start_line));
            return SourceSpan {
                file_id,
                start_line,
                start_col: u32::try_from(s.column + 1).unwrap_or(1),
                end_line,
                end_col: u32::try_from(e.column + 1).unwrap_or(1),
            };
        }
        node_span(node, self.file_id)
    }

    pub(super) fn extract_callee_name(&self, call_node: Node<'_>) -> String {
        if let Some(func) = call_node.child_by_field_name("function") {
            return node_text(func, self.src).trim().to_owned();
        }
        if call_node.kind() == "method_invocation" {
            let obj = call_node
                .child_by_field_name("object")
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            let name = call_node
                .child_by_field_name("name")
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            return if obj.is_empty() {
                name.to_owned()
            } else {
                format!("{obj}.{name}")
            };
        }
        if call_node.kind() == "object_creation_expression" {
            if let Some(ty) = call_node.child_by_field_name("type") {
                return node_text(ty, self.src).trim().to_owned();
            }
        }
        node_text(call_node, self.src)
            .split('(')
            .next()
            .unwrap_or("")
            .trim()
            .to_owned()
    }

    pub(super) fn collect_arg_nodes(&mut self, call_node: Node<'_>) -> Vec<u32> {
        let mut arg_ids = Vec::new();
        let args_container = call_node
            .child_by_field_name("arguments")
            .or_else(|| {
                let mut cur = call_node.walk();
                let found = call_node
                    .children(&mut cur)
                    .find(|c| matches!(c.kind(), "argument_list" | "arguments"));
                found
            });
        let Some(ac) = args_container else {
            return arg_ids;
        };
        let mut cur = ac.walk();
        for child in ac.named_children(&mut cur) {
            if let Some(aid) = self.eval_expr(child) {
                arg_ids.push(aid);
            }
        }
        arg_ids
    }

    pub(super) fn eval_expr(&mut self, node: Node<'_>) -> Option<u32> {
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
            return None;
        }
        self.ast_depth += 1;
        let out = self.eval_expr_inner(node);
        self.ast_depth -= 1;
        out
    }

    pub(super) fn eval_expr_inner(&mut self, node: Node<'_>) -> Option<u32> {
        let kind = node.kind();
        if is_fn_node_kind(kind) {
            self.walk_function(node);
            return None;
        }
        let text = node_text(node, self.src).trim();
        let span = self.span_for(node);
        let bounded_text = bounded_node_snippet(text);

        match kind {
            "identifier" => {
                if self.lang == Language::CCpp && self.freed_vars.contains(text) {
                    // Taking the address of a pointer variable (`&data`) does NOT dereference the freed heap block.
                    let is_addr_of = node.parent().is_some_and(|p| {
                        p.kind() == "pointer_expression" && node_text(p, self.src).trim_start().starts_with('&')
                    });
                    if !is_addr_of {
                        if let Some(&alloc_id) = self.allocated_vars.get(text) {
                            let uaf = self.edb.add_node(
                                NodeKind::Expr,
                                self.lang,
                                text,
                                &format!("{}::uaf::{text}", self.path),
                                "PointerUse",
                                self.current_fn_node,
                                span,
                                text,
                            );
                            if let Some(n) = self.edb.nodes.get_mut(uaf as usize) {
                                n.active_guards = self.guard_stack.clone();
                            }
                            self.edb.add_edge(
                                alloc_id,
                                uaf,
                                EdgeKind::UseAfter,
                                "use_after_free",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                }
                self.var_env.get(text).copied()
            }
            "interpolation" => node.named_child(0).and_then(|c| self.eval_expr(c)),
            "concatenated_string" => {
                let expr_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "concat_str",
                    bounded_text,
                    "Expr",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(expr_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for ch in node.named_children(&mut cur) {
                    if let Some(cid) = self.eval_expr(ch) {
                        self.edb.add_edge(
                            cid,
                            expr_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(expr_id)
            }
            "string" | "string_literal" | "template_string" | "interpreted_string_literal"
            | "integer" | "decimal_integer_literal" | "number" | "number_literal"
            | "int_literal" | "character_literal" | "true" | "false" | "null_literal" => {
                let is_interp_str = kind == "template_string"
                    || text.starts_with("f\"")
                    || text.starts_with("f'")
                    || text.starts_with("F\"")
                    || text.starts_with("F'")
                    || text.starts_with("rf\"")
                    || text.starts_with("rf'");
                let lit_id = self.edb.add_node(
                    if is_interp_str {
                        NodeKind::Expr
                    } else {
                        NodeKind::Literal
                    },
                    self.lang,
                    if is_interp_str { "fstring" } else { "lit" },
                    bounded_text,
                    if is_interp_str { "Expr" } else { "Literal" },
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Ok(v) = text.parse::<i64>() {
                    if let Some(n) = self.edb.nodes.get_mut(lit_id as usize) {
                        n.int_range = Some((v, v));
                    }
                }
                if (text.starts_with('"') && text.ends_with('"') && text.len() >= 2)
                    || (text.starts_with('\'') && text.ends_with('\'') && text.len() >= 2)
                {
                    let unq = self.edb.intern(&text[1..text.len() - 1]);
                    if let Some(n) = self.edb.nodes.get_mut(lit_id as usize) {
                        n.const_str = Some(unq);
                    }
                }
                if is_interp_str {
                    let mut cur = node.walk();
                    for ch in node.named_children(&mut cur) {
                        if let Some(inner) = self.eval_expr(ch) {
                            self.edb.add_edge(
                                inner,
                                lit_id,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                }
                Some(lit_id)
            }
            "attribute" | "member_expression" | "field_access" | "member_access_expression"
            | "selector_expression" | "field_expression" => {
                if let Some(cv) = self.const_strs.get(text).cloned() {
                    let lit_id = self.edb.add_node(
                        NodeKind::Literal,
                        self.lang,
                        &cv,
                        &cv,
                        "ConstStr",
                        self.current_fn_node,
                        span,
                        bounded_text,
                    );
                    return Some(lit_id);
                }
                let obj = node
                    .child_by_field_name("object")
                    .or_else(|| node.child_by_field_name("operand"))
                    .or_else(|| node.child_by_field_name("argument"))
                    .or_else(|| node.named_child(0));
                let fld = node
                    .child_by_field_name("attribute")
                    .or_else(|| node.child_by_field_name("property"))
                    .or_else(|| node.child_by_field_name("field"))
                    .or_else(|| node.child_by_field_name("name"))
                    .or_else(|| node.named_child(1));
                let field_name = fld.map(|n| node_text(n, self.src).trim()).unwrap_or("");
                let fa = self.edb.add_node(
                    NodeKind::FieldAccess,
                    self.lang,
                    bounded_text,
                    bounded_text,
                    "FieldAccess",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(fa as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(o_node) = obj {
                    if let Some(base_id) = self.eval_expr(o_node) {
                        self.edb.add_edge(
                            base_id,
                            fa,
                            EdgeKind::FieldLoad,
                            field_name,
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(fa)
            }
            "object" | "dictionary" => {
                let obj_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "object_literal",
                    bounded_text,
                    "Object",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(obj_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for child in node.named_children(&mut cur) {
                    if child.kind() == "pair" {
                        let k_node = child
                            .child_by_field_name("key")
                            .or_else(|| child.named_child(0));
                        let v_node = child
                            .child_by_field_name("value")
                            .or_else(|| child.named_child(1));
                        if let (Some(kn), Some(vn)) = (k_node, v_node) {
                            let key = node_text(kn, self.src).trim().trim_matches(['"', '\'']);
                            if !key.is_empty() {
                                if let Some(val_id) = self.eval_expr(vn) {
                                    self.edb.add_edge(
                                        val_id,
                                        obj_id,
                                        EdgeKind::FieldStore,
                                        key,
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                }
                            }
                        }
                    } else if child.kind() == "shorthand_property_identifier" {
                        let key = node_text(child, self.src).trim();
                        if let Some(&val_id) = self.var_env.get(key) {
                            self.edb.add_edge(
                                val_id,
                                obj_id,
                                EdgeKind::FieldStore,
                                key,
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    } else if matches!(child.kind(), "spread_element" | "dictionary_splat") {
                        // Propagate `{ ...req.query }` / `{**request.args}` object spread taint (`RT-SG-07`).
                        if let Some(inner) = child.named_child(0) {
                            if let Some(val_id) = self.eval_expr(inner) {
                                self.edb.add_edge(
                                    val_id,
                                    obj_id,
                                    EdgeKind::DefUse,
                                    "",
                                    0,
                                    "",
                                    SemanticTier::TierAPureRust,
                                );
                            }
                        }
                    }
                }
                Some(obj_id)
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
                if let Some(body) = node.child_by_field_name("body") {
                    let mut cur = body.walk();
                    for ch in body.named_children(&mut cur) {
                        let inner = if ch.kind() == "literal_element" {
                            ch.named_child(0).unwrap_or(ch)
                        } else {
                            ch
                        };
                        if let Some(eid) = self.eval_expr(inner) {
                            self.edb.add_edge(eid, cid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
                Some(cid)
            }
            "slice_expression" if self.lang == Language::Go => {
                node.child_by_field_name("operand")
                    .or_else(|| node.named_child(0))
                    .and_then(|c| self.eval_expr(c))
            }
            "unary_expression" if self.lang == Language::Go => {
                // Go channel receive `<-ch` or address-of `&x` propagates operand taint!
                node.child_by_field_name("operand")
                    .or_else(|| node.named_child(0))
                    .and_then(|c| self.eval_expr(c))
            }
            "type_assertion_expression" if self.lang == Language::Go => {
                node.child_by_field_name("operand")
                    .or_else(|| node.named_child(0))
                    .and_then(|c| self.eval_expr(c))
            }
            "func_literal" if self.lang == Language::Go => {
                // Go closure `buildQuery := func() string { return "SELECT ..." + param }`:
                // capture any tainted variables referenced in the closure body into the closure node!
                let cid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_closure",
                    "go_closure",
                    "GoClosure",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(cid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                for (vname, &vid) in &self.var_env {
                    if text.contains(vname.as_str()) {
                        self.edb.add_edge(vid, cid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                if let Some(body) = node.child_by_field_name("body") {
                    self.walk_stmt(body);
                }
                Some(cid)
            }
            "subscript" | "subscript_expression" | "array_access" | "index_expression"
            | "element_access_expression" => {
                let base_name = node.named_child(0).map(|n| node_text(n, self.src).trim()).unwrap_or("");
                let idx_txt = node.named_child(1).map(|n| node_text(n, self.src).trim()).unwrap_or("");
                // Index-sensitive list/array lookup
                if let Some(idx_val) = eval_const_arith(idx_txt, &self.const_ints) {
                    if let Ok(ui) = usize::try_from(idx_val) {
                        if let Some(elem_id) = self.list_entries.get(base_name).and_then(|v| v.get(ui)).copied() {
                            return Some(elem_id);
                        }
                    }
                }
                // Key-sensitive map lookup
                let clean_key = idx_txt.trim_matches(['"', '\'']);
                let is_lit_key = (idx_txt.starts_with('"') && idx_txt.ends_with('"'))
                    || (idx_txt.starts_with('\'') && idx_txt.ends_with('\''));
                if let Some(m) = self.map_entries.get(base_name) {
                    if let Some(&val_id) = m.get(clean_key) {
                        return Some(val_id);
                    }
                    if is_lit_key {
                        // Disjoint literal key lookup on a locally populated map (`m["tainted"]=x; m["clean"]`):
                        // does not alias entries stored under other keys.
                        return None;
                    }
                }
                if self.lang == Language::Go {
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
                    if let Some(op_id) = node.named_child(0).and_then(|c| self.eval_expr(c)) {
                        self.edb.add_edge(op_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    if let Some(idx_id) = node.named_child(1).and_then(|c| self.eval_expr(c)) {
                        self.edb.add_edge(idx_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    return Some(iid);
                }
                node.named_child(0).and_then(|c| self.eval_expr(c))
            }
            k if is_call_node_kind(k) => {
                let callee = self.extract_callee_name(node);

                // Special container semantics: `map.put(k, v)`, `map.get(k)`, `list.add(v)`, `list.get(i)`, `list.remove(i)`
                if let Some((recv, mname)) = callee.rsplit_once('.') {
                    let args_container = node.child_by_field_name("arguments").or_else(|| {
                        let mut cur = node.walk();
                        let found = node
                            .children(&mut cur)
                            .find(|c| matches!(c.kind(), "argument_list" | "arguments"));
                        found
                    });
                    if let Some(ac) = args_container {
                        let mut cur = ac.walk();
                        let arg_ast: Vec<Node<'_>> = ac.named_children(&mut cur).collect();
                        if mname == "put" && arg_ast.len() >= 2 {
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\''])
                                .to_owned();
                            if let Some(val_id) = self.eval_expr(arg_ast[1]) {
                                self.map_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .insert(key, val_id);
                                return Some(val_id);
                            }
                        } else if mname == "set" && arg_ast.len() >= 3 {
                            // Python `configparser.ConfigParser().set(section, key, value)`
                            let sec = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let k = node_text(arg_ast[1], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            if let Some(val_id) = self.eval_expr(arg_ast[2]) {
                                self.map_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .insert(format!("{sec}::{k}"), val_id);
                                return Some(val_id);
                            }
                        } else if mname == "get" && arg_ast.len() == 2 {
                            // Python `conf.get(section, key)` or `dict.get(key, default)`
                            let a0 = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let a1 = node_text(arg_ast[1], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let sec_key = format!("{a0}::{a1}");
                            if let Some(&val_id) = self
                                .map_entries
                                .get(recv)
                                .and_then(|m| m.get(&sec_key).or_else(|| m.get(a0)))
                            {
                                return Some(val_id);
                            }
                        } else if mname == "get" && arg_ast.len() == 1 {
                            let arg0_txt = node_text(arg_ast[0], self.src).trim();
                            let key = arg0_txt.trim_matches(['"', '\'']);
                            if let Some(&val_id) = self.map_entries.get(recv).and_then(|m| m.get(key)) {
                                return Some(val_id);
                            }
                            if let Some(idx_v) = eval_const_arith(arg0_txt, &self.const_ints) {
                                if let Ok(ui) = usize::try_from(idx_v) {
                                    if let Some(&val_id) =
                                        self.list_entries.get(recv).and_then(|l| l.get(ui))
                                    {
                                        return Some(val_id);
                                    }
                                }
                            }
                        } else if (mname == "add" || mname == "push") && arg_ast.len() == 1 {
                            if let Some(val_id) = self.eval_expr(arg_ast[0]) {
                                self.list_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .push(val_id);
                                if let Some(&list_var_id) = self.var_env.get(recv) {
                                    self.edb.add_edge(
                                        val_id,
                                        list_var_id,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                }
                                return Some(val_id);
                            }
                        } else if mname == "write" && arg_ast.len() == 1 && self.lang == Language::Python {
                            // Python `io.StringIO().write(x)` mutates buffer `recv` so `recv.getvalue()` preserves taint.
                            if let Some(aid) = self.eval_expr(arg_ast[0]) {
                                if let Some(&recv_id) = self.var_env.get(recv) {
                                    self.edb.add_edge(
                                        aid,
                                        recv_id,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    return Some(recv_id);
                                }
                            }
                        } else if mname == "append" && arg_ast.len() == 1 {
                            // Handles BOTH Python `list.append(x)` (index-sensitive) AND Java `StringBuilder.append(x)`.
                            let arg_id = self.eval_expr(arg_ast[0]);
                            if let Some(aid) = arg_id {
                                self.list_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .push(aid);
                                if let Some(&recv_id) = self.var_env.get(recv) {
                                    self.edb.add_edge(
                                        aid,
                                        recv_id,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    return Some(recv_id);
                                }
                                return Some(aid);
                            }
                        } else if mname == "pop" && arg_ast.len() <= 1 {
                            if let Some(list) = self.list_entries.get_mut(recv) {
                                if arg_ast.is_empty() {
                                    if let Some(removed) = list.pop() {
                                        return Some(removed);
                                    }
                                } else {
                                    let arg0_txt = node_text(arg_ast[0], self.src).trim();
                                    if let Some(idx_v) = eval_const_arith(arg0_txt, &self.const_ints) {
                                        if let Ok(ui) = usize::try_from(idx_v) {
                                            if ui < list.len() {
                                                let removed = list.remove(ui);
                                                return Some(removed);
                                            }
                                        }
                                    }
                                }
                            }
                        } else if mname == "getProperty" && !arg_ast.is_empty() {
                            // Static `.properties` resource resolution (IDE constant propagation!)
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let default_val = arg_ast.get(1).map(|n| {
                                node_text(*n, self.src)
                                    .trim()
                                    .trim_matches(['"', '\''])
                                    .to_owned()
                            });
                            let resolved = self
                                .resource_props
                                .get(key)
                                .cloned()
                                .or(default_val);
                            if let Some(val_str) = resolved {
                                let lit_id = self.edb.add_node(
                                    NodeKind::Literal,
                                    self.lang,
                                    "prop_const",
                                    &val_str,
                                    "PropertyConst",
                                    self.current_fn_node,
                                    span,
                                    &val_str,
                                );
                                let sym = self.edb.intern(&val_str);
                                if let Some(n) = self.edb.nodes.get_mut(lit_id as usize) {
                                    n.const_str = Some(sym);
                                }
                                return Some(lit_id);
                            }
                        } else if self.lang == Language::Go && mname == "Set" && arg_ast.len() == 2 {
                            // Go `w.Header().Set(k, v)` -> record in `map_entries` for subsequent `.Get(k)` round-trip taint
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\''])
                                .to_owned();
                            if let Some(val_id) = self.eval_expr(arg_ast[1]) {
                                self.map_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .insert(key, val_id);
                            }
                        } else if self.lang == Language::Go && mname == "Get" && arg_ast.len() == 1 {
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            if let Some(&val_id) = self.map_entries.get(recv).and_then(|m| m.get(key)) {
                                return Some(val_id);
                            }
                        } else if mname == "remove" && arg_ast.len() == 1 {
                            let arg0_txt = node_text(arg_ast[0], self.src).trim();
                            if let Some(idx_v) = eval_const_arith(arg0_txt, &self.const_ints) {
                                if let Ok(ui) = usize::try_from(idx_v) {
                                    if let Some(list) = self.list_entries.get_mut(recv) {
                                        if ui < list.len() {
                                            let removed = list.remove(ui);
                                            return Some(removed);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // C/C++ `free(ptr)`
                if self.lang == Language::CCpp && callee == "free" {
                    if let Some(ac) = node.child_by_field_name("arguments") {
                        if let Some(a0) = ac.named_child(0) {
                            let vname = node_text(a0, self.src).trim();
                            if let Some(&alloc_id) = self.allocated_vars.get(vname) {
                                let free_node = self.edb.add_node(
                                    NodeKind::CallSite,
                                    self.lang,
                                    "free",
                                    "libc::free",
                                    "void",
                                    self.current_fn_node,
                                    span,
                                    text,
                                );
                                if let Some(n) = self.edb.nodes.get_mut(free_node as usize) {
                                    n.active_guards = self.guard_stack.clone();
                                }
                                if self.freed_vars.contains(vname) {
                                    self.edb.add_edge(
                                        alloc_id,
                                        free_node,
                                        EdgeKind::UseAfter,
                                        "double_free",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                } else {
                                    self.edb.add_edge(
                                        alloc_id,
                                        free_node,
                                        EdgeKind::Free,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    self.freed_vars.insert(vname.to_owned());
                                }
                                return Some(free_node);
                            }
                        }
                    }
                }

                let is_alloc = self.lang == Language::CCpp
                    && (callee == "malloc" || callee == "calloc" || callee == "realloc");
                let cs_id = *self.next_call_site_id;
                *self.next_call_site_id = self.next_call_site_id.saturating_add(1);
                let call_edb_id = self.edb.add_node(
                    if is_alloc {
                        NodeKind::AllocSite
                    } else {
                        NodeKind::CallSite
                    },
                    self.lang,
                    &callee,
                    &callee,
                    if is_alloc { "HeapPtr" } else { "Call" },
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                // Go local closure invocation (`buildQuery()`): propagate captured closure taint into call result
                if self.lang == Language::Go {
                    if let Some(&fn_vid) = self.var_env.get(&callee) {
                        self.edb.add_edge(fn_vid, call_edb_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                let mut sans: Vec<SymId> = detect_sanitizers_by_callee(&callee, text)
                    .into_iter()
                    .map(|s| self.edb.intern(s))
                    .collect();
                // Python 3.7+ `xml.dom.minidom.parseString` / `xml.sax.parseString` disable external
                // entities by default unless `feature_external_ges, True` or `resolve_entities=True` is set.
                if self.lang == Language::Python {
                    let cl = callee.to_ascii_lowercase();
                    if cl.ends_with(".parsestring") || cl == "parsestring" {
                        let fn_enables_xxe = self.edb.nodes.iter().any(|n| {
                            n.enclosing_fn == self.current_fn_node && {
                                let sn = self.edb.sym(n.code_snippet).to_ascii_lowercase();
                                (sn.contains("feature_external_ges") && sn.contains("true"))
                                    || sn.replace(' ', "").contains("resolve_entities=true")
                            }
                        });
                        if !fn_enables_xxe {
                            sans.push(self.edb.intern("xml"));
                        }
                    }
                }
                if let Some(n) = self.edb.nodes.get_mut(call_edb_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                    n.sanitizer_domains = sans;
                }

                // Link receiver ONLY for pure value-transforming method chains (e.g. `s.trim()`,
                // `sb.append(x)`, `cookie.getValue()`, `arr.toString()`), NOT for output/session
                // handles or statement/context sinks (`response.getWriter()`, `request.getSession()`,
                // `stmt.executeQuery(sql)`, `ctx.search(...)`, `session.setAttribute(...)`).
                let m_short = callee.rsplit('.').next().unwrap_or(&callee);
                let receiver_is_sink_or_handle = matches!(
                    m_short,
                    "getWriter"
                        | "getOutputStream"
                        | "getSession"
                        | "println"
                        | "print"
                        | "printf"
                        | "format"
                        | "write"
                        | "sendError"
                        | "sendRedirect"
                        | "setAttribute"
                        | "putValue"
                        | "setHeader"
                        | "addCookie"
                        | "setContentType"
                        | "execute"
                        | "executeQuery"
                        | "executeUpdate"
                        | "executeBatch"
                        | "prepareStatement"
                        | "prepareCall"
                        | "queryForObject"
                        | "queryForList"
                        | "queryForRowSet"
                        | "queryForMap"
                        | "update"
                        | "search"
                        | "evaluate"
                        | "compile"
                        | "exec"
                );
                // ALWAYS evaluate the receiver expression first so chained inner calls like
                // `xp.compile(expr).evaluate(doc)` or `new FileInputStream(p).getFD()` still emit EDB nodes!
                // Then link `oid -> call_edb_id` ONLY when the receiver is a value propagator (not an output/sink handle).
                let receiver_id = node
                    .child_by_field_name("object")
                    .or_else(|| {
                        node.child_by_field_name("function").and_then(|f| {
                            f.child_by_field_name("object")
                                .or_else(|| f.child_by_field_name("operand"))
                        })
                    })
                    .and_then(|obj| self.eval_expr(obj));
                if !receiver_is_sink_or_handle {
                    if let Some(oid) = receiver_id {
                        self.edb.add_edge(
                            oid,
                            call_edb_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }

                // Traverse IIFE callees such as `(function () { ... })()`, `(() => { ... })()`, or Go `go func(data string) { ... }(input)`
                // so the entire body inside the invoked function expression is analyzed and args flow into params!
                let arg_nodes = self.collect_arg_nodes(node);
                // Address-of out-parameter invalidation (`fscanf(..., &data)`, `recv(..., &x, ...)`, `json.Unmarshal(..., &v)`):
                // passing `&var` to a callee can mutate `var`, so invalidate stale compile-time constants!
                if matches!(self.lang, Language::CCpp | Language::Go) {
                    if let Some(ac) = node.child_by_field_name("arguments") {
                        let mut cur = ac.walk();
                        for arg in ac.named_children(&mut cur) {
                            let at = node_text(arg, self.src).trim();
                            if let Some(target) = at.strip_prefix('&') {
                                let v = target.trim();
                                if !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                                    self.const_ints.remove(v);
                                    self.const_strs.remove(v);
                                }
                            }
                        }
                    }
                }
                if let Some(fn_child) = node.child_by_field_name("function") {
                    if matches!(
                        fn_child.kind(),
                        "parenthesized_expression" | "function_expression" | "arrow_function" | "func_literal"
                    ) {
                        let prev_fn_cnt = self.edb.functions.len();
                        let _ = self.eval_expr(fn_child);
                        if self.lang == Language::Go && self.edb.functions.len() > prev_fn_cnt {
                            let param_ids = self.edb.functions[prev_fn_cnt].param_node_ids.clone();
                            for (&aid, &pid) in arg_nodes.iter().zip(param_ids.iter()) {
                                self.edb.add_edge(aid, pid, EdgeKind::ArgToParam, "", 0, "", SemanticTier::TierAPureRust);
                            }
                        }
                    }
                }
                if self.lang == Language::Go {
                    let bare_c = callee.rsplit('.').next().unwrap_or(&callee);
                    if matches!(bare_c, "WriteString" | "Write") {
                        if let Some(oid) = receiver_id {
                            for &aid in &arg_nodes {
                                self.edb.add_edge(
                                    aid,
                                    oid,
                                    EdgeKind::DefUse,
                                    "",
                                    0,
                                    "",
                                    SemanticTier::TierAPureRust,
                                );
                            }
                        }
                    }
                    if bare_c == "QueryEscape" || bare_c == "PathEscape" {
                        for dom in ["ssrf", "redirect", "xss"] {
                            let ds = self.edb.intern(dom);
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&ds) {
                                    cn.sanitizer_domains.push(ds);
                                }
                            }
                        }
                    }
                    // Go safe comma-ok map allowlist (`val, ok := allowedMap[k]`): `val` is a static constant from a map!
                    if matches!(bare_c, "Command" | "CommandContext")
                        && (callee.contains("exec.") || text.contains("exec.Command"))
                    {
                        let low = text.to_ascii_lowercase();
                        let invokes_shell = low.contains("\"sh\"")
                            || low.contains("\"/bin/sh\"")
                            || low.contains("\"bash\"")
                            || low.contains("\"/bin/bash\"")
                            || low.contains("\"zsh\"")
                            || low.contains("\"cmd\"")
                            || low.contains("\"powershell\"");
                        let first_is_const = low.contains("exec.command(\"")
                            || low.contains("exec.commandcontext(r.context(), \"")
                            || low.contains("exec.commandcontext(ctx, \"");
                        let guarded_cmd = self.guard_stack.iter().any(|&g| {
                            let gl = self.edb.sym(g).to_ascii_lowercase();
                            gl.contains("allowed") || gl.contains("!ok") || gl.contains("trusted")
                        });
                        if (first_is_const && !invokes_shell) || guarded_cmd {
                            let cmd_sym = self.edb.intern("cmd");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&cmd_sym) {
                                    cn.sanitizer_domains.push(cmd_sym);
                                }
                            }
                        }
                    }
                    // Go guarded filesystem sinks (`os.Open`, `os.ReadFile`, `http.ServeFile`) after `..` or prefix check
                    if matches!(bare_c, "Open" | "ReadFile" | "Create" | "WriteFile" | "Remove" | "ServeFile")
                        && (callee.contains("os.") || callee.contains("http.") || text.contains("os."))
                    {
                        let guard_path = self.guard_stack.iter().any(|&g| {
                            let gl = self.edb.sym(g).to_ascii_lowercase();
                            gl.contains("hasprefix(")
                                || gl.contains("contains(") && gl.contains("..")
                                || gl.contains("allowed")
                        });
                        if guard_path {
                            let p_sym = self.edb.intern("path");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&p_sym) {
                                    cn.sanitizer_domains.push(p_sym);
                                }
                            }
                        }
                    }
                    // Go guarded `http.Redirect` / `http.Get`/`Post`/`Do`/`NewRequest`
                    if bare_c == "Redirect" && (callee.contains("http.") || text.contains("http.Redirect")) {
                        let low = text.to_ascii_lowercase();
                        let guard_allows = low.contains(".path")
                            || low.contains("u.string()")
                            || self.guard_stack.iter().any(|&g| {
                                let gl = self.edb.sym(g).to_ascii_lowercase();
                                gl.contains("allowed")
                                    || gl.contains("known")
                                    || gl.contains("trusted")
                                    || gl.contains("valid")
                                    || gl.contains("hmac")
                                    || gl.contains("!ok")
                                    || gl.contains("hasprefix(")
                                    || gl.contains(".host")
                            });
                        if guard_allows {
                            for dom in ["ssrf", "redirect"] {
                                let r_sym = self.edb.intern(dom);
                                if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                    if !cn.sanitizer_domains.contains(&r_sym) {
                                        cn.sanitizer_domains.push(r_sym);
                                    }
                                }
                            }
                        }
                    }
                    if matches!(bare_c, "Get" | "Post" | "Head" | "Do" | "NewRequest" | "NewRequestWithContext")
                        && (callee.contains("http.")
                            || callee.contains("client.")
                            || text.contains("http.")
                            || text.contains("client."))
                    {
                        let low = text.to_ascii_lowercase();
                        let const_url_arg = low.contains("http.get(\"http")
                            || low.contains("http.post(\"http")
                            || low.contains("http.head(\"http");
                        let guard_ssrf = const_url_arg
                            || self.guard_stack.iter().any(|&g| {
                                let gl = self.edb.sym(g).to_ascii_lowercase();
                                gl.contains("allowed")
                                    || gl.contains("safehosts")
                                    || gl.contains("trusted")
                                    || gl.contains("!ok")
                                    || gl.contains("hassuffix(")
                                    || gl.contains("hasprefix(path")
                                    || gl.contains("isloopback")
                                    || gl.contains("isprivate")
                                    || gl.contains("islinklocal")
                                    || gl.contains("isunspecified")
                                    || gl.contains("block")
                            });
                        if guard_ssrf {
                            let s_sym = self.edb.intern("ssrf");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&s_sym) {
                                    cn.sanitizer_domains.push(s_sym);
                                }
                            }
                        }
                    }
                    // Go parameterized SQL queries (`DB.Query("SELECT ... ?", id)`, `DB.QueryContext(ctx, "SELECT ... $1", id)`):
                    // when the SQL format argument is a constant literal (including switch-assigned literal),
                    // bind args are safe parameterized values, NEVER SQL injection!
                    if matches!(
                        bare_c,
                        "Query" | "Exec" | "QueryRow" | "QueryContext" | "ExecContext" | "QueryRowContext"
                    ) {
                        let sql_arg_idx = if bare_c.ends_with("Context") { 1 } else { 0 };
                        let is_param_sql = arg_nodes
                            .get(sql_arg_idx)
                            .and_then(|&aid| self.edb.nodes.get(aid as usize))
                            .is_some_and(|an| {
                                let s = self.edb.sym(an.code_snippet);
                                an.is_constant_literal && (s.contains('?') || s.contains("$1"))
                            });
                        if is_param_sql {
                            let sql_sym = self.edb.intern("sql");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&sql_sym) {
                                    cn.sanitizer_domains.push(sql_sym);
                                }
                            }
                        }
                    }
                    // Go out-param JSON/body decoders (`ParseJSONBody(r, &req)`, `Decode(&payload)`, `Unmarshal(body, &v)`):
                    // bind `&target` identifier to the call node so `req.Field` propagates remote taint!
                    if matches!(bare_c, "ParseJSONBody" | "Decode" | "Unmarshal") {
                        if let Some(args_n) = node.child_by_field_name("arguments") {
                            for i in 0..args_n.named_child_count() {
                                if let Some(ac) = args_n.named_child(i) {
                                    let at = node_text(ac, self.src).trim();
                                    if let Some(vname) = at.strip_prefix('&') {
                                        let vname = vname.trim();
                                        if !vname.is_empty()
                                            && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                                        {
                                            let vid = if let Some(&existing) = self.var_env.get(vname) {
                                                existing
                                            } else {
                                                let nv = self.edb.add_node(
                                                    NodeKind::Var,
                                                    self.lang,
                                                    vname,
                                                    &format!("{}::{vname}", self.path),
                                                    "Var",
                                                    self.current_fn_node,
                                                    span,
                                                    vname,
                                                );
                                                self.var_env.insert(vname.to_owned(), nv);
                                                nv
                                            };
                                            self.edb.add_edge(
                                                call_edb_id,
                                                vid,
                                                EdgeKind::DefUse,
                                                "",
                                                0,
                                                "",
                                                SemanticTier::TierAPureRust,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // For Go, always preserve intra-file `arg -> call_edb_id` DefUse edges even when the callee is
                // resolved interprocedurally to another file/helper, so `go_sast_security.rs` package summaries
                // and helper return-value propagators (`Transform(id)`, `BuildQuery(...)`, `BuildPath(...)`) see
                // tainted arguments on the call site itself.
                if self.lang == Language::Go {
                    for &aid in &arg_nodes {
                        self.edb.add_edge(
                            aid,
                            call_edb_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                self.pending_calls.push(TsPendingCall {
                    call_node_id: call_edb_id,
                    call_site_id: cs_id,
                    callee_name: callee,
                    arg_nodes,
                    lhs_node: Some(call_edb_id),
                    enclosing_fn: self.current_fn_node,
                });
                Some(call_edb_id)
            }
            "binary_operator" | "binary_expression" | "boolean_operator" | "array_initializer"
            | "array_creation_expression" | "array" | "list" | "tuple" => {
                let expr_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    if matches!(kind, "array_initializer" | "array_creation_expression" | "array" | "list" | "tuple") {
                        "array_init"
                    } else {
                        "binexpr"
                    },
                    bounded_text,
                    "Expr",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(expr_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for ch in node.named_children(&mut cur) {
                    if let Some(cid) = self.eval_expr(ch) {
                        self.edb.add_edge(
                            cid,
                            expr_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(expr_id)
            }
            "cast_expression" => node
                .child_by_field_name("value")
                .or_else(|| node.named_child(1))
                .or_else(|| node.named_child(0))
                .and_then(|c| self.eval_expr(c)),
            "parenthesized_expression" | "await_expression" | "await"
            | "as_expression" | "argument" => node.named_child(0).and_then(|c| self.eval_expr(c)),
            "ternary_expression" | "conditional_expression" => {
                // Python `conditional_expression` is `then_expr if cond else else_expr`!
                // C/Java/JS `ternary_expression` is `cond ? then_expr : else_expr`.
                let (cond_n, then_n, else_n) =
                    if kind == "conditional_expression" && self.lang == Language::Python {
                        (node.named_child(1), node.named_child(0), node.named_child(2))
                    } else {
                        (node.named_child(0), node.named_child(1), node.named_child(2))
                    };
                if let Some(cn) = cond_n {
                    let ctxt = node_text(cn, self.src);
                    if let Some(bval) = eval_const_bool_cond(ctxt, &self.const_ints, &self.const_strs)
                    {
                        return if bval {
                            then_n.and_then(|n| self.eval_expr(n))
                        } else {
                            else_n.and_then(|n| self.eval_expr(n))
                        };
                    }
                }
                let join = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "ternary",
                    text,
                    "Expr",
                    self.current_fn_node,
                    span,
                    text,
                );
                if let Some(n) = self.edb.nodes.get_mut(join as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(cn) = cond_n {
                    let ctxt = node_text(cn, self.src).trim();
                    let g_true = self.edb.intern(ctxt);
                    self.guard_stack.push(g_true);
                    if let Some(t) = then_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(t, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.guard_stack.pop();

                    let g_false = self.edb.intern(&negate_cond(ctxt));
                    self.guard_stack.push(g_false);
                    if let Some(e) = else_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(e, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.guard_stack.pop();
                } else {
                    if let Some(t) = then_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(t, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    if let Some(e) = else_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(e, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                Some(join)
            }
            _ => {
                // Fallback: collect child expressions so nested calls/identifiers are never missed.
                let mut cur = node.walk();
                let mut last = None;
                for ch in node.named_children(&mut cur) {
                    if let Some(id) = self.eval_expr(ch) {
                        last = Some(id);
                    }
                }
                last
            }
        }
    }

}
