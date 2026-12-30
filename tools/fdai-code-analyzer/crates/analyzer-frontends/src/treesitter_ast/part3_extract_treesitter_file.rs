// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_extract_treesitter_file` split from `treesitter_ast`.

#[allow(unused_imports)]
use super::*;


/// Parses one source file using official `tree-sitter` grammar into `CodeEdb`.
#[allow(clippy::too_many_arguments)]
pub fn extract_treesitter_file(
    path: &str,
    content: &str,
    lang: Language,
    file_id: SymId,
    file_node: u32,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<TsPendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    next_call_site_id: &mut u32,
    resource_props: &BTreeMap<String, String>,
) -> bool {
    let Some(mut parser) = configure_parser(lang, path) else {
        return false;
    };
    let effective_src = if lang == Language::CCpp {
        normalize_c_preprocessor_macros(content)
    } else {
        std::borrow::Cow::Borrowed(content)
    };
    let Some(tree) = parser.parse(effective_src.as_ref(), None) else {
        edb.add_coverage_limit(
            "frontend.treesitter_parse_failed",
            format!("tree-sitter failed to parse {path}"),
        );
        return false;
    };
    let root = tree.root_node();
    if root.has_error() {
        edb.add_coverage_limit(
            "frontend.treesitter_syntax_error",
            format!("partial syntax error in {path}; extracted best-effort AST"),
        );
    }
    let mut walker = TsWalker {
        src: effective_src.as_ref(),
        path,
        lang,
        file_id,
        file_node,
        edb,
        pending_calls,
        fn_by_bare,
        fn_by_qual,
        next_call_site_id,
        current_fn_node: file_node,
        current_fn_idx: None,
        var_env: BTreeMap::new(),
        const_ints: BTreeMap::new(),
        const_strs: BTreeMap::new(),
        map_entries: BTreeMap::new(),
        list_entries: BTreeMap::new(),
        guard_stack: Vec::new(),
        allocated_vars: BTreeMap::new(),
        freed_vars: BTreeSet::new(),
        resource_props,
        ast_depth: 0,
        depth_exceeded: false,
        line_map: None,
    };
    walker.walk_children(root);
    true
}

/// Fast syntax-error check for a single source unit without mutating `CodeEdb`.
#[must_use]
pub fn has_treesitter_syntax_error(content: &str, lang: Language) -> bool {
    has_treesitter_syntax_error_for_path(content, lang, "")
}

/// Path-aware syntax-error check (activates `LANGUAGE_TSX` for `.tsx`/`.jsx` files and C macro normalization).
#[must_use]
pub fn has_treesitter_syntax_error_for_path(content: &str, lang: Language, path: &str) -> bool {
    let Some(mut parser) = configure_parser(lang, path) else {
        return false;
    };
    let effective = if lang == Language::CCpp {
        normalize_c_preprocessor_macros(content)
    } else {
        std::borrow::Cow::Borrowed(content)
    };
    let Some(tree) = parser.parse(effective.as_ref(), None) else {
        return true;
    };
    tree.root_node().has_error()
}

/// Parses a concatenated ordered JS fragment bundle (e.g. numbered `00-*.js`..`09-*.js` template
/// includes sharing one IIFE scope) into `CodeEdb`, remapping every emitted node span back to its
/// original `(file_id, 1-based line)` via `line_map`. Returns `false` if the combined bundle still
/// contains syntax errors so the caller falls back to fail-closed per-file parsing.
#[allow(clippy::too_many_arguments)]
pub fn extract_treesitter_js_bundle(
    bundle_path: &str,
    combined_content: &str,
    line_map: &[(SymId, u32)],
    fallback_file_id: SymId,
    bundle_file_node: u32,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<TsPendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    next_call_site_id: &mut u32,
    resource_props: &BTreeMap<String, String>,
) -> bool {
    let Some(mut parser) = configure_parser(Language::TypeScript, bundle_path) else {
        return false;
    };
    let Some(tree) = parser.parse(combined_content, None) else {
        return false;
    };
    let root = tree.root_node();
    if root.has_error() {
        return false;
    }
    let mut walker = TsWalker {
        src: combined_content,
        path: bundle_path,
        lang: Language::TypeScript,
        file_id: fallback_file_id,
        file_node: bundle_file_node,
        edb,
        pending_calls,
        fn_by_bare,
        fn_by_qual,
        next_call_site_id,
        current_fn_node: bundle_file_node,
        current_fn_idx: None,
        var_env: BTreeMap::new(),
        const_ints: BTreeMap::new(),
        const_strs: BTreeMap::new(),
        map_entries: BTreeMap::new(),
        list_entries: BTreeMap::new(),
        guard_stack: Vec::new(),
        allocated_vars: BTreeMap::new(),
        freed_vars: BTreeSet::new(),
        resource_props,
        ast_depth: 0,
        depth_exceeded: false,
        line_map: Some(line_map),
    };
    walker.walk_children(root);
    true
}
