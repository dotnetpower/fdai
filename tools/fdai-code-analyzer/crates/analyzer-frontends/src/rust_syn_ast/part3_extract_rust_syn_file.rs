// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_extract_rust_syn_file` split from `rust_syn_ast`.

#[allow(unused_imports)]
use super::*;


impl<'ast, 'a> Visit<'ast> for RustAstContext<'a> {
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let prev = self.in_test_scope;
        if has_cfg_test_attr(&node.attrs) || node.ident == "tests" {
            self.in_test_scope = true;
        }
        visit::visit_item_mod(self, node);
        self.in_test_scope = prev;
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        if self.in_test_scope || has_cfg_test_attr(&node.attrs) {
            return;
        }
        let path_str = use_tree_to_string(&node.tree);
        let snip = format!("use {path_str};");
        let line = span_line(node.use_token.span).unwrap_or(1);
        let _ = self.edb.add_node(
            NodeKind::Expr,
            Language::Rust,
            &path_str,
            &path_str,
            "UseImport",
            self.file_node,
            self.span_here(line),
            &snip,
        );
    }

    fn visit_item_const(&mut self, node: &'ast ItemConst) {
        if self.in_test_scope || has_cfg_test_attr(&node.attrs) {
            return;
        }
        let name = node.ident.to_string();
        let line = span_line(node.ident.span()).unwrap_or(1);
        let rhs = expr_to_compact_str(&node.expr);
        let snip = format!("const {name} = {rhs}");
        let c_node = self.edb.add_node(
            NodeKind::Var,
            Language::Rust,
            &name,
            &format!("{}::{name}", self.file_path),
            "Const",
            self.file_node,
            self.span_here(line),
            &snip,
        );
        self.var_env.insert(name, c_node);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if self.in_test_scope || has_cfg_test_attr(&node.attrs) {
            return;
        }
        let name = node.ident.to_string();
        let is_mut = matches!(node.mutability, syn::StaticMutability::Mut(_));
        let line = span_line(node.ident.span()).unwrap_or(1);
        let rhs = expr_to_compact_str(&node.expr);
        let snip = if is_mut {
            format!("static mut {name} = {rhs}")
        } else {
            format!("static {name} = {rhs}")
        };
        let s_node = self.edb.add_node(
            NodeKind::Var,
            Language::Rust,
            &name,
            &format!("{}::{name}", self.file_path),
            if is_mut { "StaticMut" } else { "Static" },
            self.file_node,
            self.span_here(line),
            &snip,
        );
        self.var_env.insert(name, s_node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let name = node.sig.ident.to_string();
        let real_line = span_line(node.sig.ident.span()).unwrap_or(1);
        self.ingest_fn(&name, &node.attrs, &node.sig, &node.block, real_line);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let prev_ty = self.current_impl_type.clone();
        let prev_trait = std::mem::replace(
            &mut self.current_impl_trait,
            node.trait_
                .as_ref()
                .and_then(|(_, path, _)| path.segments.last())
                .map(|seg| seg.ident.to_string()),
        );
        if let syn::Type::Path(tp) = node.self_ty.as_ref() {
            if let Some(seg) = tp.path.segments.last() {
                self.current_impl_type = Some(seg.ident.to_string());
            }
        }
        visit::visit_item_impl(self, node);
        self.current_impl_type = prev_ty;
        self.current_impl_trait = prev_trait;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        let name = node.sig.ident.to_string();
        let real_line = span_line(node.sig.ident.span()).unwrap_or(1);
        self.ingest_fn(&name, &node.attrs, &node.sig, &node.block, real_line);
    }
}

/// Parses a Rust source file with `syn::parse_file` into `CodeEdb`.
/// Returns `true` if parsed by full `syn` AST, `false` if syntax error (caller records coverage limit).
#[allow(clippy::too_many_arguments)]
pub fn extract_rust_syn_file(
    path: &str,
    content: &str,
    file_id: SymId,
    file_node: u32,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<RustPendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    next_call_site_id: &mut u32,
) -> bool {
    // Spans live in a per-thread source map. Only the current file is ever looked up, so drop
    // the earlier ones instead of holding every scanned file in memory.
    proc_macro2::extra::invalidate_current_thread_spans();
    let Ok(parsed) = syn::parse_file(content) else {
        edb.add_coverage_limit(
            "frontend.rust_syn_parse_error",
            format!("syn::parse_file could not parse {path}; fell back to bounded extractor"),
        );
        return false;
    };
    let mut ctx = RustAstContext {
        edb,
        file_id,
        file_path: path.to_owned(),
        file_node,
        current_fn_node: file_node,
        current_fn_idx: None,
        var_env: BTreeMap::new(),
        bool_consts: BTreeMap::new(),
        int_consts: BTreeMap::new(),
        str_consts: BTreeMap::new(),
        map_key_nodes: BTreeMap::new(),
        vec_elem_nodes: BTreeMap::new(),
        guard_stack: Vec::new(),
        pending_calls,
        fn_by_bare,
        fn_by_qual,
        next_call_site_id,
        in_test_scope: false,
        ast_depth: 0,
        depth_exceeded: false,
        current_impl_type: None,
        current_impl_trait: None,
    };
    ctx.visit_file(&parsed);

    // Pure const-return local function barrier: if a local helper ignores its inputs and only returns
    // compile-time constants (e.g., `fn safe_cmd(_: &str) -> &'static str { "date" }`), cut argument
    // DefUse edges into its CallSites and mark them constant-safe so generic IFDS never false-positives!
    let mut const_ret_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for fm in &edb.functions {
        if fm.return_node_ids.is_empty() {
            continue;
        }
        let Some(fnode) = edb.nodes.get(fm.fn_node_id as usize) else {
            continue;
        };
        if fnode.span.file_id != file_id {
            continue;
        }
        let fname = edb.sym(fnode.name).to_ascii_lowercase();
        let is_sink_stub = fname.contains("deserial")
            || fname.contains("from_str")
            || fname.contains("from_read")
            || fname.contains("from_bytes")
            || fname.contains("no_verify")
            || fname.contains("skip_sig")
            || fname.contains("header_only")
            || fname.contains("decode_claims")
            || fname.contains("authenticate")
            || fname.contains("parse_json")
            || fname.contains("execute_sql")
            || fname.contains("mongo_")
            || fname.contains("ldap_")
            || fname.contains("reqwest_")
            || fname.contains("fetch_")
            || fname.contains("http_");
        if is_sink_stub {
            continue;
        }
        let all_const = fm.return_node_ids.iter().all(|&rnid| {
            edb.nodes
                .get(rnid as usize)
                .is_some_and(|rn| rn.is_constant_literal)
        });
        if all_const {
            const_ret_names.insert(fname);
        }
    }
    if !const_ret_names.is_empty() {
        let barrier_syms: Vec<SymId> = ["path", "sql", "xss", "cmd", "ldap", "ssrf", "redirect"]
            .iter()
            .map(|d| edb.intern(d))
            .collect();
        let const_call_nids: std::collections::BTreeSet<u32> = edb
            .nodes
            .iter()
            .filter(|n| {
                n.span.file_id == file_id
                    && n.kind == NodeKind::CallSite
                    && const_ret_names.contains(
                        &edb.sym(n.name)
                            .rsplit("::")
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                    )
            })
            .map(|n| n.id)
            .collect();
        for &cid in &const_call_nids {
            if let Some(n) = edb.nodes.get_mut(cid as usize) {
                n.is_constant_literal = true;
                for &ds in &barrier_syms {
                    if !n.sanitizer_domains.contains(&ds) {
                        n.sanitizer_domains.push(ds);
                    }
                }
            }
        }
        if !const_call_nids.is_empty() {
            edb.edges
                .retain(|e| !(e.kind == EdgeKind::DefUse && const_call_nids.contains(&e.dst)));
        }
    }
    true
}
