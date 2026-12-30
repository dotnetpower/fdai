// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Explosion-Proof IFDS / IDE Summary Tabulation + Access-Path Field-Sensitivity
//! + Compressed Proof DAG + Salsa-style Incremental Function Summary Cache.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{
    fnv1a64, sha256_hex, BudgetGuard, BudgetViolation, CodeEdb, CoverageLimit, EdgeKind,
    SparseBitset, SymId,
};
use serde::{Deserialize, Serialize};

use crate::stage1_prune::{prune_forward_backward, Stage1PruneStats};

/// Extracts ALL callee identifiers invoked on `san_node` (including RHS calls when `san_node` is an
/// assignment LHS variable like `q = str("SELECT ") + sql_escape(u)` — `Project Aegis Core 9.0` / `R2A-03`).
fn extract_sanitizer_callee_candidates<'a>(
    edb: &'a CodeEdb,
    san_node: &analyzer_edb::EdbNode,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let raw_name = edb.sym(san_node.name);
    let raw_qual = edb.sym(san_node.qual_name);
    let direct = raw_qual
        .rsplit(['.', ':', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(raw_name);
    if !direct.is_empty() && !matches!(san_node.kind, analyzer_edb::NodeKind::Var) {
        out.push(direct);
    }
    let sn = edb.sym(san_node.code_snippet);
    let rhs = sn.split_once('=').map_or(sn, |(_, r)| r);
    // Scan every `ident(` call occurrence on the RHS instead of stopping at the first `(` (`R2A-03`).
    let bytes = rhs.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let mut end = i;
            while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            let mut start = end;
            while start > 0
                && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_')
            {
                start -= 1;
            }
            if start < end {
                let cand = &rhs[start..end];
                if !out.contains(&cand) {
                    out.push(cand);
                }
            }
        }
        i += 1;
    }
    if out.is_empty() && !direct.is_empty() {
        out.push(direct);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SanitizerBindingStatus {
    Clean,
    LocallyImported,
    AliasedOrRebound,
}

/// Checks whether `callee` is aliased/rebound or imported from a local/unverified module (`R2A-03` + `R3-03`):
/// - `AliasedOrRebound`: same-file `import ... as <callee>` or same-file/module-top-level rebinding (`sql_escape = noop`) -> always spoofed.
/// - `LocallyImported`: same-file `from <local_mod> import <callee>` -> must have a verified in-repo definition in `matching_fns` (otherwise fail-closed spoofed).
// Returns the contiguous slice of `edb.nodes` belonging to `target_file` around `anchor_id`.
// Since frontend extraction appends nodes per file contiguously, this turns O(V) function scans into O(file_nodes).
fn file_node_slice(edb: &CodeEdb, anchor_id: u32, target_file: SymId) -> &[analyzer_edb::EdbNode] {
    let idx = anchor_id as usize;
    if edb.nodes.get(idx).is_none_or(|n| n.span.file_id != target_file) {
        return &edb.nodes;
    }
    let mut start = idx;
    while start > 0 && edb.nodes[start - 1].span.file_id == target_file {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < edb.nodes.len() && edb.nodes[end].span.file_id == target_file {
        end += 1;
    }
    &edb.nodes[start..end]
}

fn classify_sanitizer_callee_binding(
    edb: &CodeEdb,
    callee: &str,
    san_node_id: u32,
    san_file_id: SymId,
) -> SanitizerBindingStatus {
    if callee.len() < 4 {
        return SanitizerBindingStatus::Clean;
    }
    if edb.top_level_rebound_aliases.contains(callee) {
        return SanitizerBindingStatus::AliasedOrRebound;
    }
    let pat_eq = format!("{callee}=");
    let pat_as = format!(" as {callee}");
    let pat_import = format!("import {callee}");
    let mut locally_imported = false;
    // O(file_nodes) contiguous slice scan instead of O(V) full-EDB scan (eliminates O(V^2) blowup on large repos!).
    for n in file_node_slice(edb, san_node_id, san_file_id) {
        let sn = edb.sym(n.code_snippet);
        if !sn.contains(callee) {
            continue;
        }
        let is_trusted_framework_import = sn.contains("from html ")
            || sn.contains("from shlex ")
            || sn.contains("from markupsafe ")
            || sn.contains("from bleach ")
            || sn.contains("from flask ")
            || sn.contains("from django.")
            || sn.contains("from werkzeug.")
            || sn.contains("from urllib.")
            || sn.contains("from xml.")
            || sn.contains("from defusedxml")
            || sn.contains("from sqlalchemy")
            || sn.contains("from os.path ");
        if sn.contains(&pat_as) {
            return SanitizerBindingStatus::AliasedOrRebound;
        }
        if sn.contains("from ") && sn.contains(&pat_import) && !is_trusted_framework_import {
            locally_imported = true;
        }
        if sn.contains('=') {
            let compact: String = sn.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if let Some(idx) = compact.find(&pat_eq) {
                let prev_ok = idx == 0
                    || (!compact.as_bytes()[idx - 1].is_ascii_alphanumeric()
                        && compact.as_bytes()[idx - 1] != b'_');
                let after = &compact[idx + pat_eq.len()..];
                if prev_ok
                    && !after.starts_with('=')
                    && !compact[..idx].ends_with('(')
                    && !compact[..idx].ends_with(',')
                {
                    let rhs_is_fn_alias = after.starts_with("lambda")
                        || after.contains("=>")
                        || after.starts_with("function(")
                        || (!after.is_empty()
                            && !after.contains('(')
                            && !after.starts_with('"')
                            && !after.starts_with('\'')
                            && after
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.'));
                    if rhs_is_fn_alias {
                        return SanitizerBindingStatus::AliasedOrRebound;
                    }
                }
            }
        }
    }
    if locally_imported {
        SanitizerBindingStatus::LocallyImported
    } else {
        SanitizerBindingStatus::Clean
    }
}

/// Extracts ONLY the outermost qualified callee identifier strictly before the first `(` on `expr`
/// (stripping any leading `return ` / LHS `var = `). Rejects any callee containing quotes, commas,
/// whitespace, or operators so string-literal arguments (`sql_escape(u, "setstring(")`) and nested
/// arguments (`id_fn(x, dummy.setstring())`) can NEVER spoof a stdlib sanitizer (`R5-01`)!
fn extract_outermost_callee(expr: &str) -> Option<&str> {
    let code_only = expr
        .split("//")
        .next()
        .and_then(|s| s.split('#').next())
        .unwrap_or(expr)
        .trim();
    let no_ret = code_only
        .strip_prefix("return ")
        .unwrap_or(code_only)
        .trim()
        .trim_end_matches(';')
        .trim();
    // Strip optional LHS assignment `s = ...` ONLY if `=` occurs before the first `(`.
    let rhs = match (no_ret.find('='), no_ret.find('(')) {
        (Some(eq_i), Some(lp_i)) if eq_i < lp_i => no_ret[eq_i + 1..].trim(),
        _ => no_ret,
    };
    let (callee_raw, _) = rhs.split_once('(')?;
    let callee = callee_raw.trim();
    if callee.is_empty()
        || !callee
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':'))
    {
        return None;
    }
    Some(callee)
}

/// Checks whether the exact outermost qualified `callee` matches a verified stdlib/framework
/// sanitizer API for `domain` (`R4-01` + `R5-01`).
fn is_verified_stdlib_callee_for_domain(callee_low: &str, domain: &str) -> bool {
    let allowed: &[&str] = match domain {
        "sql" => &["setstring", "addwithvalue", "sqlx::query"],
        "xss" => &[
            "html.escape",
            "markupsafe.escape",
            "dompurify.sanitize",
            "bleach.clean",
            "encodeuricomponent",
            "encodeforhtml",
            "escapehtml4",
        ],
        "cmd" => &["shlex.quote"],
        "path" => &[
            "filepath.base",
            "os.path.basename",
            "canonicalize",
            "realpath",
        ],
        "ssrf" | "redirect" => &["url_for", "encodeuricomponent"],
        _ => &[],
    };
    allowed
        .iter()
        .any(|p| callee_low == *p || callee_low.ends_with(&format!(".{p}")))
}

/// Returns true ONLY when the ENTIRE return expression is a direct call whose outermost callee
/// matches a domain-verified stdlib/framework sanitizer API with zero pass-through operators (`R4-01` + `R5-01`).
fn is_return_verified_stdlib_sanitizer_expr(ret_low: &str, domain: &str) -> bool {
    let code_only = ret_low
        .split("//")
        .next()
        .and_then(|s| s.split('#').next())
        .unwrap_or(ret_low)
        .trim();
    let expr = code_only
        .strip_prefix("return ")
        .unwrap_or(code_only)
        .trim()
        .trim_end_matches(';')
        .trim();
    if expr.contains(" or ")
        || expr.contains(" and ")
        || expr.contains(" if ")
        || expr.contains(" else ")
        || expr.contains("||")
        || expr.contains("&&")
        || expr.contains(" + ")
        || expr.contains('?')
    {
        return false;
    }
    extract_outermost_callee(expr)
        .is_some_and(|callee| is_verified_stdlib_callee_for_domain(callee, domain))
}

/// Checks whether a directly called node's outermost callee (NEVER arguments or string literals!)
/// invokes a verified stdlib/framework sanitizer matching `domain` (`R4-01` + `R5-01`).
fn is_direct_verified_stdlib_call_for_domain(node_snip_low: &str, domain: &str) -> bool {
    extract_outermost_callee(node_snip_low)
        .is_some_and(|callee| is_verified_stdlib_callee_for_domain(callee, domain))
}

/// Verifies a genuine character-by-character allowlist HTML entity encoder (ESAPI pattern) strictly
/// for `domain == "xss"`:
/// - Initializes a fresh empty accumulator variable (`<acc> = ''` / `""`),
/// - Appends encoded pieces into `<acc>` (`<acc> += ...` / `<acc>.push...` / `<acc>.append...`),
/// - Checks an alphanumeric allowlist (`isalnum()` / `is_ascii_alphanumeric()`) AND encodes non-allowlisted
///   characters into numeric/named HTML entities (`&#x` / `&amp;` / `&lt;`),
/// - EVERY return statement in `fm` returns ONLY that exact accumulator identifier (never a parameter or boolean expression).
fn is_verified_char_allowlist_html_encoder(
    edb: &CodeEdb,
    fm: &analyzer_edb::FunctionMeta,
    domain: &str,
) -> bool {
    if domain != "xss" || fm.return_node_ids.is_empty() {
        return false;
    }
    let mut empty_inits: Vec<String> = Vec::new();
    let mut has_alnum_check = false;
    let mut has_html_entity_encode = false;
    let mut acc_appends: Vec<String> = Vec::new();
    for n in file_node_slice(edb, fm.fn_node_id, fm.file_id) {
        if n.enclosing_fn != fm.fn_node_id || n.id == fm.fn_node_id {
            continue;
        }
        let sn = edb.sym(n.code_snippet);
        let low = sn.to_ascii_lowercase();
        let code = low
            .split("//")
            .next()
            .and_then(|s| s.split('#').next())
            .unwrap_or(&low)
            .trim();
        if let Some((lhs, rhs)) = code.split_once('=') {
            if !lhs.ends_with('+') && !rhs.starts_with('=') {
                let lhs_id = lhs
                    .trim()
                    .trim_start_matches("let ")
                    .trim_start_matches("mut ")
                    .trim_start_matches("var ")
                    .trim();
                let rhs_t = rhs.trim().trim_end_matches(';').trim();
                if !lhs_id.is_empty()
                    && lhs_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && matches!(rhs_t, "''" | "\"\"" | "string::new()")
                {
                    empty_inits.push(lhs_id.to_owned());
                }
            }
        }
        if let Some((lhs, _)) = code.split_once("+=") {
            let lhs_id = lhs.trim();
            if !lhs_id.is_empty() {
                acc_appends.push(lhs_id.to_owned());
            }
        }
        if code.contains(".isalnum()") || code.contains(".is_ascii_alphanumeric()") {
            has_alnum_check = true;
        }
        // Check HTML entity literals on `low` BEFORE `#`-comment splitting because numeric
        // HTML entities like `'&#xfffd;'` and `f'&#x{...};'` contain `#` inside string literals!
        if low.contains("'&#x")
            || low.contains("\"&#x")
            || low.contains("&#x")
            || low.contains("&amp;")
            || low.contains("&lt;")
        {
            has_html_entity_encode = true;
        }
    }
    if !(has_alnum_check && has_html_entity_encode) || empty_inits.is_empty() {
        return false;
    }
    fm.return_node_ids.iter().all(|&ret_id| {
        edb.nodes.get(ret_id as usize).is_some_and(|rn| {
            let rlow = edb.sym(rn.code_snippet).to_ascii_lowercase();
            let expr = rlow
                .split("//")
                .next()
                .and_then(|s| s.split('#').next())
                .unwrap_or(&rlow)
                .trim()
                .strip_prefix("return ")
                .unwrap_or("")
                .trim()
                .trim_end_matches(';')
                .trim();
            !expr.is_empty()
                && empty_inits.iter().any(|acc| acc == expr)
                && acc_appends.iter().any(|acc| acc == expr)
        })
    })
}

/// Project Aegis Core 9.5 (`WB-02` + `R2A-03` + `R3-03` + `R4-01` Domain-Exact Fail-Closed Allowlist):
/// Verifies sanitizer nodes against the exact active `domain` (`sql`/`xss`/`cmd`/`path`/`ssrf`),
/// requiring EVERY return path of a user-defined wrapper to directly return a domain-matched stdlib
/// sanitizer call or verified character-allowlist HTML entity encoder (blocking `return html.escape(x)`
/// for SQLi, `return x or html.escape("")`, `replace("__NEVER__","Z")`, `allowlist = x`, dead calls,
/// and unresolved bare wrappers).
#[must_use]
pub fn is_spoofed_noop_sanitizer_node(
    edb: &CodeEdb,
    san_node: &analyzer_edb::EdbNode,
    domain: &str,
) -> bool {
    let node_snip_low = edb.sym(san_node.code_snippet).to_ascii_lowercase();
    if !domain.is_empty() && is_direct_verified_stdlib_call_for_domain(&node_snip_low, domain) {
        return false;
    }
    let candidates = extract_sanitizer_callee_candidates(edb, san_node);
    if candidates.is_empty() {
        return false;
    }
    for callee in candidates {
        let binding =
            classify_sanitizer_callee_binding(edb, callee, san_node.id, san_node.span.file_id);
        if binding == SanitizerBindingStatus::AliasedOrRebound {
            return true;
        }
        let mut matching_fns: Vec<&analyzer_edb::FunctionMeta> = if !edb.fn_indices_by_bare_name.is_empty() {
            edb.interner
                .get(callee)
                .and_then(|sym| edb.fn_indices_by_bare_name.get(&sym))
                .map(|idxs| {
                    idxs.iter()
                        .filter_map(|&idx| edb.functions.get(idx))
                        .filter(|fm| fm.fn_node_id != san_node.enclosing_fn)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            edb.functions
                .iter()
                .filter(|fm| edb.sym(fm.bare_name) == callee && fm.fn_node_id != san_node.enclosing_fn)
                .collect()
        };
        if matching_fns.is_empty() {
            if binding == SanitizerBindingStatus::LocallyImported
                || callee.eq_ignore_ascii_case("sql_escape")
            {
                return true;
            }
            continue;
        }
        let same_file: Vec<&analyzer_edb::FunctionMeta> = matching_fns
            .iter()
            .copied()
            .filter(|fm| fm.file_id == san_node.span.file_id)
            .collect();
        if !same_file.is_empty() {
            matching_fns = same_file;
        }
        for fm in matching_fns {
            if is_verified_char_allowlist_html_encoder(edb, fm, domain) {
                continue;
            }
            // Require EVERY return path in `fm` to directly invoke a domain-matched stdlib sanitizer (`R4-01`)!
            let mut all_returns_verified = !fm.return_node_ids.is_empty();
            for &ret_id in &fm.return_node_ids {
                let ok = edb.nodes.get(ret_id as usize).is_some_and(|rn| {
                    let rlow = edb.sym(rn.code_snippet).to_ascii_lowercase();
                    is_return_verified_stdlib_sanitizer_expr(&rlow, domain)
                });
                if !ok {
                    all_returns_verified = false;
                    break;
                }
            }
            if fm.return_node_ids.is_empty() {
                for n in file_node_slice(edb, fm.fn_node_id, fm.file_id) {
                    if n.enclosing_fn == fm.fn_node_id && n.id != fm.fn_node_id {
                        let rlow = edb.sym(n.code_snippet).to_ascii_lowercase();
                        if is_return_verified_stdlib_sanitizer_expr(&rlow, domain) {
                            all_returns_verified = true;
                            break;
                        }
                    }
                }
            }
            if !all_returns_verified {
                return true;
            }
        }
    }
    false
}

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
        self.push_field_within(field, MAX_ACCESS_PATH_DEPTH)
    }

    /// Keeps at most `max_fields` fields; the wildcard then stands for the rest.
    fn push_field_within(&self, field: SymId, max_fields: usize) -> Self {
        if self.fields.len() >= max_fields {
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

    pub fn merge_from(&mut self, other: Self) {
        self.entries.extend(other.entries);
        self.hits = self.hits.saturating_add(other.hits);
        self.misses = self.misses.saturating_add(other.misses);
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
                    if san_sym.is_some_and(|s| node.sanitizer_domains.contains(&s))
                        && !is_spoofed_noop_sanitizer_node(edb, node, sanitizer_context)
                    {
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
    run_ifds_taint_analysis_with_fwd(edb, config, None, summary_cache, guard)
}

/// Same as [`run_ifds_taint_analysis`], reusing an optional precomputed `ForwardReach(sources)`
/// bitset across rules to eliminate redundant O(V+E) forward traversals.
pub fn run_ifds_taint_analysis_with_fwd(
    edb: &CodeEdb,
    config: &IfdsQueryConfig,
    precomputed_fwd: Option<&SparseBitset>,
    summary_cache: &mut IncrementalSummaryCache,
    guard: &mut BudgetGuard,
) -> IfdsAnalysisResult {
    let exact = search_flows(edb, config, precomputed_fwd, summary_cache, guard, MAX_ACCESS_PATH_DEPTH);
    if !matches!(exact.violation, Some(BudgetViolation::MaxFacts { .. })) {
        return exact;
    }
    // Nested fields multiply the states. With one field kept, the search follows the same flows and
    // maybe more, so when it ends by itself no flow is left out.
    let mut whole = search_flows(edb, config, precomputed_fwd, summary_cache, guard, 1);
    if whole.violation.is_some() {
        return exact;
    }
    // Where both searches reach a sink, the exact one has the better evidence.
    let sinks: BTreeSet<u32> = exact.paths.iter().map(|path| path.sink_node).collect();
    whole.paths.retain(|path| !sinks.contains(&path.sink_node));
    whole.paths.extend(exact.paths);
    whole.coverage_limits.push(CoverageLimit::new(
        "analysis.nested_fields_merged",
        format!(
            "rule {} had too many states with nested fields, so it was checked again to the end \
             with only the outermost field of each value",
            config.rule_id
        ),
    ));
    whole
}

/// One search over the flow graph that keeps at most `max_fields` fields of a value apart.
fn search_flows(
    edb: &CodeEdb,
    config: &IfdsQueryConfig,
    precomputed_fwd: Option<&SparseBitset>,
    summary_cache: &mut IncrementalSummaryCache,
    guard: &mut BudgetGuard,
    max_fields: usize,
) -> IfdsAnalysisResult {
    let mut coverage_limits = Vec::new();
    let stage1 = if config.use_stage1_pruning {
        if let Some(fwd) = precomputed_fwd {
            crate::stage1_prune::prune_with_precomputed_forward(edb, fwd, &config.sinks, guard)
        } else {
            prune_forward_backward(edb, &config.sources, &config.sinks, guard)
        }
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
    // Project Aegis Core 9.0 (`WB-04` + `R2A-08`): Per-File Round-Robin BFS Queues + Dynamic Fair
    // Quota (`max(1, max_paths / unique_source_files)`), ensuring 128+ decoy files with 1-hop dummy
    // flows can NEVER starve a 2-hop/interprocedural vulnerability in `zzz_auth.py`!
    type IfdsWorkItem = (u32, Vec<u32>, AccessPath, u32, bool);
    let mut file_queues: BTreeMap<SymId, VecDeque<IfdsWorkItem>> = BTreeMap::new();
    let mut source_origin_fns: BTreeSet<u32> = BTreeSet::new();

    for &src in &config.sources {
        if !stage1.surviving.contains(src) || barrier_set.contains(&src) {
            continue;
        }
        let fid = edb.nodes.get(src as usize).map_or(SymId(0), |n| n.span.file_id);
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
            file_queues
                .entry(fid)
                .or_default()
                .push_back((src, Vec::new(), ap, pidx, false));
        }
    }

    let max_paths = guard.budget().max_paths_per_rule;
    let unique_source_files = file_queues.len();
    let per_file_path_cap = if unique_source_files >= 2 {
        (max_paths / unique_source_files).clamp(1, 64)
    } else {
        max_paths
    };
    let max_steps = guard.budget().max_path_steps;
    let mut found_paths = Vec::new();
    let mut seen_path_ids: BTreeSet<String> = BTreeSet::new();
    let mut sink_hit_counts: BTreeMap<u32, usize> = BTreeMap::new();
    let mut per_file_path_counts: BTreeMap<SymId, usize> = BTreeMap::new();
    let mut per_file_quota_notified: BTreeSet<SymId> = BTreeSet::new();
    let mut san_spoof_memo: BTreeMap<u32, bool> = BTreeMap::new();
    let mut per_sink_truncated_notified = false;
    let mut max_steps_notified = false;
    let mut max_call_depth_notified = false;
    let mut violation: Option<BudgetViolation> = None;
    let mut steps_explored = 0_usize;
    let mut summary_jumps_applied = 0_usize;

    let mut active_files: VecDeque<SymId> = file_queues.keys().copied().collect();

    while let Some(cur_fid) = active_files.pop_front() {
        let Some((u, call_stack, ap, proof_idx, stack_truncated)) =
            file_queues.get_mut(&cur_fid).and_then(VecDeque::pop_front)
        else {
            continue;
        };
        if file_queues.get(&cur_fid).is_some_and(|q| !q.is_empty()) {
            active_files.push_back(cur_fid);
        }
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
            if !max_steps_notified {
                coverage_limits.push(
                    BudgetViolation::MaxPathSteps {
                        rule_id: config.rule_id.clone(),
                        limit: max_steps,
                    }
                    .to_coverage_limit(),
                );
                max_steps_notified = true;
            }
            continue;
        }

        // Check context-specific sanitizer on current node.
        if barrier_set.contains(&u) {
            continue;
        }
        if let Some(node) = edb.nodes.get(u as usize) {
            if san_sym.is_some_and(|s| node.sanitizer_domains.contains(&s)) {
                let is_spoofed = *san_spoof_memo
                    .entry(u)
                    .or_insert_with(|| is_spoofed_noop_sanitizer_node(edb, node, &config.sanitizer_context));
                if !is_spoofed {
                    continue;
                }
            }
        }

        // Sink hit (must traverse >=1 flow edge so a node never self-matches as both source & sink,
        // and access path must be empty or wildcard to prevent disjoint-field FP).
        if sink_set.contains(&u)
            && current_depth > 0
            && (ap.fields.is_empty() || ap.wildcard_tail)
        {
            let sink_file_id = edb.nodes.get(u as usize).map_or(SymId(0), |n| n.span.file_id);
            let file_hits = per_file_path_counts.entry(sink_file_id).or_insert(0);
            if *file_hits >= per_file_path_cap {
                if per_file_quota_notified.insert(sink_file_id) {
                    coverage_limits.push(CoverageLimit::new(
                        "budget.per_file_quota_reached",
                        format!(
                            "rule {} capped decoy/dense file {} at per_file_quota={per_file_path_cap} to preserve fairness",
                            config.rule_id,
                            edb.sym(sink_file_id)
                        ),
                    ));
                }
                continue;
            }
            let per_sink = sink_hit_counts.entry(u).or_insert(0);
            if *per_sink >= 2 {
                if !per_sink_truncated_notified {
                    coverage_limits.push(CoverageLimit::new(
                        "budget.per_sink_paths_truncated",
                        format!(
                            "rule {} capped alternate paths to same sink at 2 (fail-closed audit)",
                            config.rule_id
                        ),
                    ));
                    per_sink_truncated_notified = true;
                }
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
                *file_hits += 1;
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
                                            let q = file_queues.entry(cur_fid).or_default();
                                            let was_empty = q.is_empty();
                                            q.push_back((
                                                ret_dst,
                                                call_stack.clone(),
                                                ap.clone(),
                                                next_pidx,
                                                stack_truncated,
                                            ));
                                            if was_empty && !active_files.contains(&cur_fid) {
                                                active_files.push_back(cur_fid);
                                            }
                                        }
                                    }
                                }
                                continue;
                            }
                        }
                    }
                }
            }

            // Context-sensitive call/return matching (IFDS matched-parentheses rule + sound k-CFA
            // sliding window at depth >= 8 with `stack_truncated` unwinding — `R2A-07` + `R3-09`).
            const MAX_CALL_STACK_DEPTH: usize = 8;
            let mut next_stack = call_stack.clone();
            let mut next_truncated = stack_truncated;
            match edge.kind {
                EdgeKind::ArgToParam => {
                    if edge.call_site_id != 0 {
                        if next_stack.contains(&edge.call_site_id) {
                            continue;
                        }
                        if next_stack.len() >= MAX_CALL_STACK_DEPTH {
                            next_stack.remove(0);
                            next_truncated = true;
                            if !max_call_depth_notified {
                                coverage_limits.push(CoverageLimit::new(
                                    "budget.max_call_depth_reached",
                                    format!(
                                        "rule {} switched to k-CFA sliding call-string window at depth={MAX_CALL_STACK_DEPTH}",
                                        config.rule_id
                                    ),
                                ));
                                max_call_depth_notified = true;
                            }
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
                    } else if edge.call_site_id != 0
                        && !next_truncated
                        && !source_origin_fns.contains(&u_fn)
                    {
                        continue;
                    }
                }
                _ => {}
            }

            // Access-path field sensitivity (`FieldStore` pushes field, `FieldLoad` pops matching field).
            let next_ap = match edge.kind {
                EdgeKind::FieldStore | EdgeKind::ContainerPut => {
                    if !edb.sym(edge.field_key).is_empty() {
                        ap.push_field_within(edge.field_key, max_fields)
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
                let q = file_queues.entry(cur_fid).or_default();
                let was_empty = q.is_empty();
                q.push_back((v, next_stack, next_ap, next_pidx, next_truncated));
                if was_empty && !active_files.contains(&cur_fid) {
                    active_files.push_back(cur_fid);
                }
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
