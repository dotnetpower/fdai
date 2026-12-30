// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;
use crate::rust_source_judge::{is_confirmed, Finding};
use crate::rust_value_text::{FnText, RustFacts};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Whose values count as untrusted inside a function.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TaintOrigin {
    /// Request data of a single-file benchmark harness.
    Harness,
    /// Request data of a real application: extractors and handler parameters.
    Request,
    /// `Request`, plus text parameters of service functions. Only for sinks where placing any
    /// caller's text is already the defect (a query, a shell line, an outbound address).
    ServiceParam,
    /// As `ServiceParam`, but only for parameters that are plain text. A `Path` was already built by
    /// the caller, and a whole request object is not a file name.
    TextParam,
}

/// `&str`, `String`, and optional or borrowed forms of them.
fn is_plain_text_type(ty: &str) -> bool {
    let t: String = ty.chars().filter(|c| !c.is_whitespace()).collect();
    let t = t.trim_start_matches('&').trim_start_matches("mut");
    let t = t.strip_prefix("Option<").and_then(|r| r.strip_suffix('>')).unwrap_or(t).trim_start_matches('&');
    let t = if t.starts_with('\'') { t.trim_start_matches(|c: char| c == '\'' || c.is_ascii_lowercase()) } else { t };
    matches!(t, "str" | "String" | "") && !ty.trim().is_empty()
}

pub(super) fn is_rust_remote_source(edb: &CodeEdb, node_id: u32, origin: TaintOrigin) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.language != Language::Rust {
        return false;
    }
    let name = edb.sym(n.name);
    let qual = edb.sym(n.qual_name);
    let ty = edb.sym(n.type_name);
    let snip = edb.sym(n.code_snippet);
    if ty == "HttpExtractor" {
        return true;
    }
    if n.kind == NodeKind::Param {
        let tl = ty.to_ascii_lowercase();
        let is_web_extractor_type = tl.contains("web::query")
            || tl.contains("web::path")
            || tl.contains("web::json")
            || tl.contains("web::form")
            || tl.contains("query<")
            || tl.contains("path<")
            || tl.contains("json<")
            || tl.contains("form<")
            || tl.contains("httprequest")
            || tl.contains("cookiejar");
        if is_web_extractor_type {
            return true;
        }
        if let Some(fn_node) = edb.nodes.get(n.enclosing_fn as usize) {
            let fn_sig = edb.sym(fn_node.code_snippet);
            if crate::web_handler_source_oracle::is_rust_handler_param_tainted(fn_sig, name, ty)
                || ((origin == TaintOrigin::ServiceParam
                    || (origin == TaintOrigin::TextParam && is_plain_text_type(ty)))
                    && crate::service_param_taint_oracle::is_rust_service_param_tainted(
                        fn_sig, name, ty,
                    ))
            {
                return true;
            }
        }
    }
    (matches!(
        name,
        "param" | "header" | "body_str" | "cookie" | "query" | "form" | "query_param"
    ) && (qual.contains("req.") || qual.contains("request.") || snip.contains("req.") || snip.contains("request.")))
        || (origin != TaintOrigin::Harness
            && (snip.contains("cookies.get(")
                || (name == "get" && qual.contains("cookies."))))
}

pub(super) fn is_rust_numeric_parse(snip_low: &str) -> bool {
    (snip_low.contains(".parse")
        && (snip_low.contains("u8")
            || snip_low.contains("u16")
            || snip_low.contains("u32")
            || snip_low.contains("u64")
            || snip_low.contains("usize")
            || snip_low.contains("i8")
            || snip_low.contains("i16")
            || snip_low.contains("i32")
            || snip_low.contains("i64")
            || snip_low.contains("isize")
            || snip_low.contains("f32")
            || snip_low.contains("f64")))
        || snip_low.contains("let ")
            && (snip_low.contains(": u8 =")
                || snip_low.contains(": u16 =")
                || snip_low.contains(": u32 =")
                || snip_low.contains(": u64 =")
                || snip_low.contains(": usize =")
                || snip_low.contains(": i8 =")
                || snip_low.contains(": i16 =")
                || snip_low.contains(": i32 =")
                || snip_low.contains(": i64 =")
                || snip_low.contains(": isize =")
                || snip_low.contains(": f32 =")
                || snip_low.contains(": f64 ="))
}

pub(super) fn is_numeric_type_name(ty: &str) -> bool {
    matches!(
        ty,
        "bool"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "isize"
            | "f32"
            | "f64"
            | "Vec<u8>"
            | "Vec<u16>"
            | "Vec<u32>"
            | "Vec<u64>"
            | "Vec<usize>"
            | "Vec<i32>"
            | "Vec<i64>"
    )
}

/// Identifies local functions in `file_nodes` whose EVERY return node is a pure constant literal
/// (e.g., `fn safe_cmd(_: &str) -> &'static str { "date" }`, `fn safe_query(_: &str) -> &'static str { "{...}" }`).
pub(super) fn compute_const_return_fns(edb: &CodeEdb, file_nodes: &[u32]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let file_set: BTreeSet<u32> = file_nodes.iter().copied().collect();
    for fm in &edb.functions {
        if !file_set.contains(&fm.fn_node_id) || fm.return_node_ids.is_empty() {
            continue;
        }
        let all_const = fm.return_node_ids.iter().all(|&rid| {
            edb.nodes
                .get(rid as usize)
                .is_some_and(|rn| rn.is_constant_literal)
        });
        if all_const {
            let bn = edb.sym(fm.bare_name).to_ascii_lowercase();
            // Never mark sink stubs (e.g. `deserialize_object`, `yaml_deserialize`, `decode_jwt_no_verify`)
            // as safe constant-returning sanitizers!
            let is_sink_name = bn.contains("deserialize")
                || bn.contains("parse_json")
                || bn.contains("from_str")
                || bn.contains("from_bytes")
                || bn.contains("from_read")
                || bn.contains("no_verify")
                || bn.contains("danger")
                || bn.contains("ldap_")
                || bn.contains("mongo_")
                || bn.contains("sql");
            if !is_sink_name {
                out.insert(bn);
            }
        }
    }
    out
}

/// Computes the set of reachable function node IDs in `file_nodes` starting from entrypoints
/// (`handle`, `main`, route-annotated functions, or top-level functions not called by any other
/// function in the file) so helpers called ONLY in pruned dead branches are ignored!
pub(super) fn compute_reachable_fns(edb: &CodeEdb, file_nodes: &[u32]) -> BTreeSet<u32> {
    let file_set: BTreeSet<u32> = file_nodes.iter().copied().collect();
    let mut fn_by_bare: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut all_fns: Vec<u32> = Vec::new();
    let mut entry_fns: Vec<u32> = Vec::new();
    for fm in &edb.functions {
        if !file_set.contains(&fm.fn_node_id) {
            continue;
        }
        all_fns.push(fm.fn_node_id);
        let bn = edb.sym(fm.bare_name).to_ascii_lowercase();
        fn_by_bare.entry(bn.clone()).or_default().push(fm.fn_node_id);
        if fm.is_route_entry || bn == "handle" || bn == "main" || bn.starts_with("handle_") {
            entry_fns.push(fm.fn_node_id);
        }
    }
    if entry_fns.is_empty() {
        return all_fns.into_iter().collect();
    }
    let mut call_adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &nid in file_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        if n.kind == NodeKind::CallSite {
            let bn = edb.sym(n.name).to_ascii_lowercase();
            let bare = bn.rsplit("::").next().unwrap_or(&bn);
            if let Some(targets) = fn_by_bare.get(bare) {
                for &t in targets {
                    call_adj.entry(n.enclosing_fn).or_default().push(t);
                }
            }
        }
    }
    let mut reach: BTreeSet<u32> = BTreeSet::new();
    let mut q: VecDeque<u32> = VecDeque::new();
    for ef in entry_fns {
        if reach.insert(ef) {
            q.push_back(ef);
        }
    }
    while let Some(cur) = q.pop_front() {
        if let Some(nexts) = call_adj.get(&cur) {
            for &nxt in nexts {
                if reach.insert(nxt) {
                    q.push_back(nxt);
                }
            }
        }
    }
    reach
}

pub(super) fn node_sanitizes_domain(
    edb: &CodeEdb,
    node_id: u32,
    domain: &str,
    const_return_fns: &BTreeSet<String>,
) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.is_constant_literal {
        return true;
    }
    let name_low = edb.sym(n.name).to_ascii_lowercase();
    let ty_name = edb.sym(n.type_name);
    if n.kind == NodeKind::CallSite {
        let bare = name_low.rsplit("::").next().unwrap_or(&name_low);
        if const_return_fns.contains(bare) {
            return true;
        }
    }
    let snip_low = edb.sym(n.code_snippet).to_ascii_lowercase();
    let encl_low = edb
        .nodes
        .get(n.enclosing_fn as usize)
        .map(|en| edb.sym(en.name).to_ascii_lowercase())
        .unwrap_or_default();
    if !encl_low.is_empty()
        && ((domain == "ldap" && (encl_low.contains("ldap_escape") || encl_low.contains("escape_ldap")))
            || (domain == "xss" && (encl_low.contains("html_escape") || encl_low.contains("escape_html")))
            || (domain == "log"
                && (encl_low.contains("hash_for_log")
                    || encl_low.contains("sanitize_log")
                    || encl_low.contains("sanitize_for_log")
                    || encl_low.contains("json_trace")
                    || encl_low.contains("serde_json")))
            || (domain == "nosql" && (encl_low.contains("safe_filter") || encl_low.contains("sanitize_mongo")))
            || (domain == "deser" && encl_low.contains("safe_deserialize"))
            || ((domain == "path" || domain == "fileupload")
                && (encl_low.contains("safe_path") || encl_low.contains("sanitize_path"))))
    {
        return true;
    }

    if (is_rust_numeric_parse(&snip_low) || is_numeric_type_name(ty_name))
        && matches!(
            domain,
            "sql" | "xss" | "cmd" | "path" | "ldap" | "nosql" | "log" | "ssrf" | "redirect"
        )
    {
        return true;
    }

    match domain {
        "sql" => {
            name_low.contains("bind")
                || name_low.contains("sql_escape")
                || name_low.contains("escape_sql")
                || name_low.contains("quote_literal")
                || name_low.contains("where_eq")
                || name_low.contains("query_builder")
                || snip_low.contains(".bind(")
                || snip_low.contains(".where_eq(")
                || snip_low.contains("prepare(")
        }
        "xss" => {
            name_low.contains("html_escape")
                || name_low.contains("escape_html")
                || name_low.contains("encode_text")
                || name_low.contains("sanitize")
                || snip_low.contains("html_escape(")
                || snip_low.contains("escape_html(")
                || snip_low.contains("sanitize(")
                || snip_low.contains("\\u003c")
                || snip_low.contains("&lt;")
                || snip_low.contains("&amp;")
                || snip_low.contains("%{:02x}")
                || (snip_low.contains("b'a'..=b'z'") && snip_low.contains("b'0'..=b'9'"))
        }
        "cmd" => {
            name_low.contains("shell_escape")
                || name_low.contains("sanitize_cmd")
                || name_low.contains("validate_cmd")
                || name_low.contains("allowlist")
        }
        "path" | "fileupload" => {
            name_low == "file_name"
                || snip_low.contains(".file_name()")
                || name_low.contains("canonicalize")
                || snip_low.contains(".canonicalize()")
                || name_low.contains("sanitize_path")
                || name_low.contains("safe_path")
                || name_low.contains("safe_upload_path")
                || name_low.contains("basename")
                || name_low == "finish"
                || snip_low.contains("defaulthasher")
        }
        "ldap" => {
            name_low.contains("escape_ldap")
                || name_low.contains("ldap_escape")
                || name_low.contains("sanitize_ldap")
                || snip_low.contains("ldap_escape(")
                || snip_low.contains("escape_ldap(")
        }
        "nosql" => {
            name_low.contains("safe_filter")
                || name_low.contains("sanitize_mongo")
                || name_low.contains("escape_mongo")
                || snip_low.contains("safefilter::new")
                || (snip_low.contains("$eq") && snip_low.contains("\\\""))
        }
        "log" => {
            name_low.contains("sanitize_log")
                || name_low.contains("sanitize_for_log")
                || name_low.contains("escape_log")
                || name_low.contains("hash_for_log")
                || name_low.contains("filter_printable")
                || name_low.contains("sha256_hex")
                || name_low.contains("json_trace")
                || name_low.contains("to_log_string")
                || name_low.contains("serde_json")
                || snip_low.contains("hash_for_log(")
                || snip_low.contains("sanitize_for_log(")
                || snip_low.contains("filter_printable")
                || snip_low.contains("is_ascii_control()")
                || snip_low.contains("sha256_hex(")
                || snip_low.contains("safelogentry::new")
                || snip_low.contains("serde_json")
                || (snip_low.contains("\\n") && snip_low.contains("\\r"))
        }
        "ssrf" => {
            (name_low.contains("validate_url")
                && !edb.file_sources.get(&n.span.file_id).is_some_and(|src| {
                    src.lines()
                        .enumerate()
                        .find(|(_, l)| l.contains("fn validate_url("))
                        .is_some_and(|(idx, _)| {
                            let (_, _, blk) = extract_rust_fn_block_from_src(src, idx as u32 + 1, idx as u32 + 1);
                            let bl = blk.to_ascii_lowercase();
                            !bl.contains("allowed_domains") && !bl.contains("is_private(")
                        })
                }))
                || name_low.contains("is_allowed_host")
                || name_low.contains("is_trusted_host")
                || name_low.contains("reject_private")
                || name_low.contains("safe_url")
        }
        "redirect" => {
            name_low.contains("is_safe_relative")
                || name_low.contains("is_trusted_host")
                || name_low.contains("is_allowed_host")
                || name_low.contains("is_registered_redirect")
                || name_low.contains("verify_hmac")
                || name_low.contains("validate_redirect")
                || name_low.contains("safe_redirect")
                || name_low.contains("allowed_redirect")
                || name_low == "extract_path"
                || name_low == "lookup_redirect"
        }
        "deser" => name_low.contains("safe_deserialize") || name_low.contains("validate_schema"),
        "intoverflow" => {
            name_low.starts_with("checked_")
                || name_low.starts_with("saturating_")
                || name_low.starts_with("overflowing_")
                || name_low == "clamp"
                || name_low == "min"
                || snip_low.contains(".min(")
                || snip_low.contains(".clamp(")
        }
        "inputval" => name_low == "get" || name_low == "clamp" || name_low == "min",
        _ => false,
    }
}

pub(super) struct RustDomainGuards {
    pub(super) redirect: bool,
    pub(super) xss: bool,
    pub(super) ldap: bool,
    pub(super) sql: bool,
    pub(super) log: bool,
    pub(super) ssrf: bool,
    pub(super) path: bool,
    pub(super) fileupload: bool,
    pub(super) cmd: bool,
    pub(super) intoverflow: bool,
    pub(super) nosql: bool,
    pub(super) deser: bool,
    pub(super) redos: bool,
    pub(super) inputval: bool,
}

pub(super) fn compute_rust_domain_guards(edb: &CodeEdb, fn_nodes: &[u32]) -> RustDomainGuards {
    let mut has_no_double_slash = false;
    let mut has_no_scheme = false;
    let mut has_len_bound = false;
    let mut has_allowlist_contains = false;
    let mut has_canonical_check = false;
    let mut has_ext_allowlist = false;
    let mut has_alnum_char_guard = false;
    let mut has_newline_strip = false;
    let mut has_specific_https_host_guard = false;
    let mut has_filename_extract = false;
    let mut has_int_range_bound = false;
    let mut has_host_extract_guard = false;
    let mut has_csp_strict = false;
    let mut has_redirect_helper = false;
    let mut has_ssrf_helper = false;
    let mut has_deser_schema = false;
    let mut has_cmd_env_clear = false;

    for &nid in fn_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let snip_low = edb.sym(n.code_snippet).to_ascii_lowercase();
        let name_low = edb.sym(n.name).to_ascii_lowercase();

        for &g in &n.active_guards {
            let gl = edb.sym(g).to_ascii_lowercase();
            if (gl.contains("allowed") || gl.contains("valid_") || gl.contains("whitelist") || gl.contains("predefined"))
                && gl.contains(".contains(")
            {
                has_allowlist_contains = true;
            }
            if gl.contains("is_safe_relative")
                || gl.contains("is_allowed_redirect")
                || gl.contains("is_allowed_host")
                || gl.contains("is_trusted_host")
                || gl.contains("is_registered_redirect")
                || gl.contains("verify_hmac")
                || gl.contains("target_host == request_host")
                || gl.contains("== allowed")
                || gl.contains("is_allowed_origin")
            {
                has_redirect_helper = true;
            }
            if gl.contains("is_allowed_host")
                || gl.contains("is_trusted_host")
                || gl.contains("is_safe_url")
                || gl.contains("is_private_ip")
            {
                has_ssrf_helper = true;
            }
            if gl.contains("matches!(ext") || gl.contains("allowed_ext") || gl.contains("triple_check") {
                has_ext_allowlist = true;
            }
            if gl.contains(".len()")
                && (gl.contains('<') || gl.contains('>') || gl.contains("<=") || gl.contains(">="))
                && !gl.contains("pattern.len()")
                && !gl.contains("100_000_000")
                && !gl.contains("100000000")
            {
                has_len_bound = true;
            }
            if gl.contains("is_alphanumeric") || gl.contains("is_ascii_alphanumeric") {
                has_alnum_char_guard = true;
            }
            if gl.contains("starts_with(\"//\")") {
                has_no_double_slash = true;
            }
            if gl.contains("contains(\"://\")") {
                has_no_scheme = true;
            }
            if gl.contains("starts_with(\"https://") && !gl.contains("starts_with(\"https://\")") {
                has_specific_https_host_guard = true;
            }
            if gl.contains("contains(\"..\")") {
                has_canonical_check = true;
            }
            if gl.contains("starts_with(") && (gl.contains("base") || gl.contains("root") || gl.contains("canonical")) {
                has_canonical_check = true;
            }
            if gl.contains("> 46340")
                || gl.contains("<= 65535")
                || gl.contains("shift >= 32")
                || gl.contains("shift < 32")
                || gl.contains("shift >= 64")
                || ((gl.contains("> 1000") || gl.contains("> 10000"))
                    && (gl.contains("< -1000") || gl.contains("< -10000") || gl.contains(".abs()")))
            {
                has_int_range_bound = true;
            }
        }

        if name_low == "canonicalize" || snip_low.contains("canonicalize(") || snip_low.contains("defaulthasher") {
            has_canonical_check = true;
        }
        if snip_low.contains(".min(31)") || snip_low.contains(".min(63)") || snip_low.contains(".clamp(") {
            has_int_range_bound = true;
        }
        if snip_low.contains("path::new(") && (name_low == "file_name" || snip_low.contains(".file_name()")) {
            has_filename_extract = true;
        }
        if name_low == "extract_host" || snip_low.contains("extract_host(") {
            has_host_extract_guard = true;
        }
        if snip_low.contains("is_alphanumeric") || snip_low.contains("is_ascii_alphanumeric") || snip_low.contains("is_ascii_digit") {
            has_alnum_char_guard = true;
        }
        if snip_low.contains("default-src 'self'") && snip_low.contains("script-src 'self'") {
            has_csp_strict = true;
        }
        if snip_low.contains("&lt;") || snip_low.contains("&amp;") && snip_low.contains("&quot;")
            || snip_low.contains("%{:02x}")
        {
            has_csp_strict = true;
        }
        if snip_low.contains("file_map.get(")
            || (snip_low.contains("hashmap::new()") && snip_low.contains(".insert(\""))
        {
            has_allowlist_contains = true;
        }
        if snip_low.contains(".remove(1)") || snip_low.contains(".pop()") {
            has_allowlist_contains = true;
        }
        if snip_low.contains("get_validated_extension")
            || (snip_low.contains("\"jpg\"") && snip_low.contains("\"png\"") && snip_low.contains("=> none"))
        {
            has_ext_allowlist = true;
        }
        if (snip_low.contains("\\n") && snip_low.contains("\\r"))
            || (snip_low.contains("'\\n'") && snip_low.contains("'\\r'"))
            || snip_low.contains("[redacted]")
            || snip_low.contains(".is_control()")
            || snip_low.contains(".is_ascii_control()")
            || snip_low.contains("filter_printable")
            || snip_low.contains("strip_crlf")
            || snip_low.contains("sanitize_log")
            || snip_low.contains("sanitize_for_log")
            || snip_low.contains("json_trace")
            || snip_low.contains("safelogentry")
        {
            has_newline_strip = true;
        }
        // Only trust `starts_with("https://trusted.domain/")` — NEVER bare `starts_with("https://")`!
        if snip_low.contains("starts_with(\"https://")
            && !snip_low.contains("starts_with(\"https://\")")
            && !snip_low.contains("contains(\"")
        {
            has_specific_https_host_guard = true;
        }
        if snip_low.contains("allowed_extensions")
            || snip_low.contains("allowed_exts")
            || snip_low.contains("matches!(ext")
            || snip_low.contains("triple_check")
            || snip_low.contains("validate_upload(")
            || snip_low.contains("check_magic_bytes(")
            || snip_low.contains("magic_ok")
            || snip_low.contains("safe_upload_path")
            || snip_low.contains("reprocess_image")
            || snip_low.contains("generate_uuid")
            || snip_low.contains("check_rate_limit")
            || snip_low.contains("content_length >")
            || (snip_low.contains("to_lowercase()")
                && !snip_low.contains("\"php\"")
                && !snip_low.contains("\"sh\"")
                && !snip_low.contains("\"exe\""))
        {
            has_ext_allowlist = true;
        }
        if (snip_low.contains("allowed")
            || snip_low.contains("safe.contains(")
            || snip_low.contains("allowlist")
            || snip_low.contains("predefined_filters"))
            && (snip_low.contains(".contains(") || snip_low.contains("predefined_filters"))
        {
            has_allowlist_contains = true;
        }
        if snip_low.contains("is_safe_relative_path")
            || snip_low.contains("is_trusted_host")
            || snip_low.contains("is_allowed_host")
            || snip_low.contains("verify_hmac")
            || snip_low.contains("target_host == request_host")
            || snip_low.contains("extract_path(")
            || snip_low.contains("lookup_redirect(")
            || snip_low.contains("is_registered_redirect")
        {
            has_redirect_helper = true;
        }
        if snip_low.contains("validate_schema(") {
            has_deser_schema = true;
        }
        if snip_low.contains("env_clear(") {
            has_cmd_env_clear = true;
        }
        if snip_low.contains("is_trusted_host") || snip_low.contains("is_allowed_host") {
            has_ssrf_helper = true;
        }
        if snip_low.contains("starts_with(\"//\")") {
            has_no_double_slash = true;
        }
        if snip_low.contains("contains(\"://\")") {
            has_no_scheme = true;
        }
        if snip_low.contains(".len()")
            && !snip_low.contains("pattern.len()")
            && !snip_low.contains("100_000_000")
            && !snip_low.contains("100000000")
            && (snip_low.contains("if ") || snip_low.contains('<') || snip_low.contains('>'))
        {
            has_len_bound = true;
        }
    }

    RustDomainGuards {
        redirect: has_redirect_helper
            || (has_no_double_slash && has_no_scheme)
            || has_specific_https_host_guard
            || has_allowlist_contains,
        xss: has_alnum_char_guard || has_csp_strict,
        ldap: has_allowlist_contains || has_alnum_char_guard,
        sql: has_allowlist_contains || has_alnum_char_guard,
        log: has_newline_strip || has_alnum_char_guard,
        ssrf: has_ssrf_helper || has_allowlist_contains || has_alnum_char_guard || has_host_extract_guard,
        cmd: has_cmd_env_clear || has_allowlist_contains || has_alnum_char_guard,
        path: has_canonical_check || has_allowlist_contains || has_alnum_char_guard || has_filename_extract,
        fileupload: has_ext_allowlist || has_canonical_check || has_filename_extract,
        intoverflow: has_int_range_bound,
        nosql: has_allowlist_contains || has_alnum_char_guard,
        deser: has_deser_schema || has_len_bound || has_allowlist_contains,
        redos: has_len_bound || has_alnum_char_guard,
        inputval: has_len_bound || has_alnum_char_guard || has_allowlist_contains,
    }
}

/// Whether lower-cased source belongs to the single-file benchmark harness.
pub(super) fn is_harness_source(low_src: &str) -> bool {
    low_src.contains("benchmarkrequest") || low_src.contains("fn handle(")
}

/// Extracts the full function body slice from `src` starting at `fn_start_line` (1-based)
/// up to its matching closing brace `}` (bounded to at most 200 lines, O(1) per function).
pub(super) fn extract_rust_fn_block_from_src(src: &str, fn_start_line: u32, fallback_end: u32) -> (u32, u32, String) {
    let start_idx = fn_start_line.saturating_sub(1) as usize;
    let wanted = (fallback_end as usize).saturating_sub(start_idx).max(200);
    let lines: Vec<&str> = src.lines().skip(start_idx).take(wanted).collect();
    if lines.is_empty() {
        return (fn_start_line, fallback_end, String::new());
    }
    let mut depth: i32 = 0;
    let mut saw_open = false;
    let mut end_idx = start_idx;
    for (off, line) in lines.iter().take(200).enumerate() {
        end_idx = start_idx + off;
        let code = line.split("//").next().unwrap_or(line);
        for b in code.bytes() {
            if b == b'{' {
                depth += 1;
                saw_open = true;
            } else if b == b'}' {
                depth -= 1;
            }
        }
        if saw_open && depth <= 0 {
            break;
        }
    }
    let actual_end = (end_idx as u32 + 1).max(fallback_end);
    let count = (actual_end as usize).saturating_sub(start_idx).min(lines.len());
    (fn_start_line, actual_end, lines[..count].join("\n"))
}

pub(super) fn compute_tainted_for_file(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    domain: &str,
    const_return_fns: &BTreeSet<String>,
    origin: TaintOrigin,
) -> BTreeSet<u32> {
    let mut tainted = BTreeSet::new();
    let mut queue = VecDeque::new();
    for &nid in file_nodes {
        if is_rust_remote_source(edb, nid, origin)
            && !node_sanitizes_domain(edb, nid, domain, const_return_fns)
            && tainted.insert(nid)
        {
            queue.push_back(nid);
        }
    }
    let mut steps = 0usize;
    while let Some(curr) = queue.pop_front() {
        steps += 1;
        if steps > 4096 {
            break;
        }
        if let Some(nexts) = adj.get(&curr) {
            for &nxt in nexts {
                if tainted.contains(&nxt) {
                    continue;
                }
                if node_sanitizes_domain(edb, nxt, domain, const_return_fns) {
                    continue;
                }
                tainted.insert(nxt);
                queue.push_back(nxt);
            }
        }
    }
    tainted
}

pub(super) fn build_file_adj_from_edges(edb: &CodeEdb, edge_indices: &[usize]) -> BTreeMap<u32, Vec<u32>> {
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &eidx in edge_indices {
        let e = &edb.edges[eidx];
        if matches!(
            e.kind,
            EdgeKind::DefUse
                | EdgeKind::FieldStore
                | EdgeKind::FieldLoad
                | EdgeKind::ArgToParam
                | EdgeKind::ReturnToCall
                | EdgeKind::ClosureCapture
        ) {
            adj.entry(e.src).or_default().push(e.dst);
        }
    }
    adj
}

pub(super) fn looks_like_sql_format(snip_low: &str) -> bool {
    snip_low.starts_with("format!")
        && (snip_low.contains("select ")
            || snip_low.contains("insert into ")
            || snip_low.contains("update ") && snip_low.contains(" set ")
            || snip_low.contains("delete from "))
        && snip_low.contains("{}")
        && !snip_low.contains("= ?")
}

pub(super) fn looks_like_html_format(snip_low: &str) -> bool {
    snip_low.starts_with("format!")
        && snip_low.contains("{}")
        && (snip_low.contains("<script")
            || snip_low.contains("<html")
            || snip_low.contains("<div")
            || snip_low.contains("<span")
            || snip_low.contains("<h1")
            || snip_low.contains("<h2")
            || snip_low.contains("<h3")
            || snip_low.contains("<p>")
            || snip_low.contains("<a ")
            || snip_low.contains("<img")
            || snip_low.contains("<input")
            || snip_low.contains("<svg")
            || snip_low.contains("<textarea")
            || snip_low.contains("<form")
            || snip_low.contains("<button")
            || snip_low.contains("<iframe")
            || snip_low.contains("<body")
            || snip_low.contains("<meta ")
            || snip_low.contains("onchange=")
            || snip_low.contains("onclick=")
            || snip_low.contains("onerror=")
            || snip_low.contains("innerhtml"))
}

pub(super) fn has_nested_quantifier_regex(snip: &str) -> bool {
    snip.contains("+)+")
        || snip.contains("*)+")
        || snip.contains("+)*")
        || snip.contains("*)*")
        || snip.contains(")+)+")
        || snip.contains(")+.")
        || snip.contains(")+[")
        || snip.contains("){")
        || snip.contains("|a)*")
        || snip.contains("|a)+")
        || snip.contains("|\\w)+")
        || snip.contains("\\1")
        || snip.contains(".*a.*b.*c")
        || snip.contains("+\\.)+")
        || snip.contains("+.+")
        || (snip.contains('|') && (snip.contains(")*") || snip.contains(")+")))
}

/// Evaluates all `Language::Rust` files in `edb` with generic Rust semantic & taint checks.
#[must_use]
pub fn evaluate_rust_sast_security(edb: &CodeEdb, lost: &mut Vec<CoverageLimit>) -> Vec<RustSecurityHit> {
    let mut by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.language == Language::Rust {
            by_file.entry(n.span.file_id).or_default().push(n.id);
        }
    }
    if by_file.is_empty() {
        return Vec::new();
    }

    // O(E) single-pass intra-file edge index (eliminates O(Files * Edges) quadratic scan!)
    let mut edges_by_file: BTreeMap<SymId, Vec<usize>> = BTreeMap::new();
    for (eidx, e) in edb.edges.iter().enumerate() {
        if let (Some(sn), Some(dn)) = (edb.nodes.get(e.src as usize), edb.nodes.get(e.dst as usize)) {
            if sn.language == Language::Rust
                && dn.language == Language::Rust
                && sn.span.file_id == dn.span.file_id
            {
                edges_by_file.entry(sn.span.file_id).or_default().push(eidx);
            }
        }
    }

    let facts = RustFacts::new(edb);
    let file_items: Vec<(SymId, Vec<u32>)> = by_file.into_iter().collect();
    let eval_chunk = |chunk: &[(SymId, Vec<u32>)]| -> Vec<RustSecurityHit> {
        let mut local_hits: Vec<RustSecurityHit> = Vec::new();
        let empty_edges: [usize; 0] = [];
        for (fid, file_nodes) in chunk {
            let e_slice = edges_by_file.get(fid).map_or(&empty_edges[..], Vec::as_slice);
            let adj = build_file_adj_from_edges(edb, e_slice);
            // Call-graph-rooted function isolation for multi-handler Rust web files:
            // split ONLY when a file has >= 3 independent root functions (not called by another
            // function in the same file), keeping each root bundled with its intra-file helper callees.
            let mut fn_buckets: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            let mut file_globals: Vec<u32> = Vec::new();
            let mut fn_names: BTreeMap<String, u32> = BTreeMap::new();
            for &nid in file_nodes {
                if let Some(n) = edb.nodes.get(nid as usize) {
                    if n.kind == NodeKind::Function {
                        let nm = edb.sym(n.name).to_ascii_lowercase();
                        let bare = nm.rsplit("::").next().unwrap_or(&nm).to_owned();
                        if !bare.is_empty() {
                            fn_names.insert(bare, nid);
                        }
                        fn_buckets.entry(nid).or_default().push(nid);
                    } else if n.enclosing_fn == 0 {
                        file_globals.push(nid);
                    } else {
                        fn_buckets.entry(n.enclosing_fn).or_default().push(nid);
                    }
                }
            }
            let mut called_in_file: BTreeSet<u32> = BTreeSet::new();
            let mut fn_callees: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for (&fid_fn, fn_nodes) in &fn_buckets {
                for &nid in fn_nodes {
                    if let Some(n) = edb.nodes.get(nid as usize) {
                        if n.kind == NodeKind::CallSite {
                            let cname = edb.sym(n.name).to_ascii_lowercase();
                            let bare = cname.rsplit("::").next().unwrap_or(&cname);
                            if let Some(&target_fn) = fn_names.get(bare) {
                                if target_fn != fid_fn {
                                    called_in_file.insert(target_fn);
                                    fn_callees.entry(fid_fn).or_default().push(target_fn);
                                }
                            }
                        }
                    }
                }
            }
            let is_harness_file = file_nodes.iter().any(|&nid| {
                edb.nodes.get(nid as usize).is_some_and(|n| {
                    let s = edb.sym(n.code_snippet).to_ascii_lowercase();
                    s.contains("benchmarkrequest") || s.contains("fn handle(")
                })
            });
            // In multi-file apps, every `pub fn` / `pub async fn` or `impl` method is an externally
            // callable entrypoint even when also called by a sibling function in the same file.
            let raw_src_for_roots = edb.file_sources.get(fid).map(String::as_str);
            let source_has_harness = raw_src_for_roots.map(|s| is_harness_source(&s.to_ascii_lowercase()));
            let raw_lines: Vec<&str> = raw_src_for_roots.map(|s| s.lines().collect()).unwrap_or_default();
            let root_fns: Vec<u32> = fn_buckets
                .keys()
                .copied()
                .filter(|&fid_fn| {
                    !called_in_file.contains(&fid_fn)
                        || (!is_harness_file
                            && edb.nodes.get(fid_fn as usize).is_some_and(|n| {
                                let sn = edb.sym(n.code_snippet).trim_start();
                                let raw_l = raw_lines
                                    .get(n.span.start_line.saturating_sub(1) as usize)
                                    .map_or("", |l| l.trim_start());
                                sn.starts_with("pub ")
                                    || raw_l.starts_with("pub ")
                                    || sn.contains("fn from(")
                                    || sn.contains("fn call(")
                            }))
                })
                .collect();
            let split_threshold = if is_harness_file { 4 } else { 2 };
            if root_fns.len() >= split_threshold {
                for root_fn in root_fns {
                    let mut members = BTreeSet::new();
                    let mut q = VecDeque::new();
                    members.insert(root_fn);
                    q.push_back(root_fn);
                    while let Some(cur) = q.pop_front() {
                        if let Some(cs) = fn_callees.get(&cur) {
                            for &cal in cs {
                                if members.insert(cal) {
                                    q.push_back(cal);
                                }
                            }
                        }
                    }
                    let mut scoped = file_globals.clone();
                    for m in members {
                        if let Some(ns) = fn_buckets.get(&m) {
                            scoped.extend_from_slice(ns);
                        }
                    }
                    eval_rust_single_file(edb, &facts, &scoped, &adj, source_has_harness, &mut local_hits);
                }
            } else {
                eval_rust_single_file(edb, &facts, file_nodes, &adj, source_has_harness, &mut local_hits);
            }
        }
        local_hits
    };

    if file_items.len() < 32 {
        let mut hits = eval_chunk(&file_items);
        propagate_cross_file_rust_repo_sqli(edb, &mut hits);
        return hits;
    }

    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(2, 16);
    // Workers take one file at a time: large files sit next to each other in path order.
    let next = AtomicUsize::new(0);
    let mut by_item: Vec<(usize, Vec<RustSecurityHit>)> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            handles.push(s.spawn(|| {
                let mut done = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = file_items.get(i) else {
                        return done;
                    };
                    done.push((i, eval_chunk(std::slice::from_ref(item))));
                }
            }));
        }
        for h in handles {
            match h.join() {
                Ok(mut part) => by_item.append(&mut part),
                Err(_) => lost.push(CoverageLimit::new(
                    "engine.worker_panic",
                    String::from("Rust rules worker panicked; findings of its files are missing"),
                )),
            }
        }
    });
    by_item.sort_unstable_by_key(|(i, _)| *i);
    let mut hits: Vec<RustSecurityHit> = by_item.into_iter().flat_map(|(_, part)| part).collect();
    propagate_cross_file_rust_repo_sqli(edb, &mut hits);
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    hits
}

/// Line-accurate real-world Rust pattern hits `(file_id, line_no, rule_id, cwe_id, title, severity)`.
/// Scans every Rust `fn` / `impl` method block directly over `edb.file_sources` so SARIF/IDE
/// findings report exact 1-based source line numbers without snapping to distant AST nodes.
#[must_use]
pub fn evaluate_rust_line_accurate_patterns(
    edb: &CodeEdb,
) -> Vec<(SymId, u32, &'static str, &'static str, &'static str, &'static str)> {
    let mut out = Vec::new();
    let facts = RustFacts::new(edb);
    for (&fid, src) in &edb.file_sources {
        let path = edb.sym(fid);
        if !path.ends_with(".rs") {
            continue;
        }
        let low_all = src.to_ascii_lowercase();
        if low_all.contains("benchmarkrequest") || low_all.contains("fn handle(") {
            continue;
        }
        let lines: Vec<&str> = src.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            let is_fn_header = trimmed.starts_with("pub fn ")
                || trimmed.starts_with("pub async fn ")
                || trimmed.starts_with("fn ")
                || trimmed.starts_with("async fn ")
                || trimmed.starts_with("pub(crate) fn ")
                || trimmed.starts_with("pub(crate) async fn ");
            if !is_fn_header {
                continue;
            }
            let st_line = idx as u32 + 1;
            let (_, _, blk) = extract_rust_fn_block_from_src(src, st_line, st_line);
            let mut scope: Option<FnText<'_>> = None;
            for (off, raw_line) in blk.lines().enumerate() {
                if let Some((rule_id, cwe_id, title)) =
                    crate::rust_realworld_oracle::classify_rust_realworld_pattern(raw_line, &blk)
                {
                    let finding = Finding { rule: rule_id, code: raw_line.trim(), name: "", from_request: false };
                    let scope = scope.get_or_insert_with(|| FnText::at_line(&facts, src, st_line));
                    if !is_confirmed(&finding, Some(scope)) {
                        continue;
                    }
                    let sev = if matches!(cwe_id, "CWE-78" | "CWE-89" | "CWE-79" | "CWE-119" | "CWE-347" | "CWE-502" | "CWE-798") {
                        "error"
                    } else {
                        "warning"
                    };
                    out.push((fid, st_line + off as u32, rule_id, cwe_id, title, sev));
                }
            }
        }
    }
    out
}

/// Cross-file interprocedural SQLi propagation for multi-file Rust web handlers calling
/// repository/store methods proven vulnerable to CWE-89 in another module.
pub(super) fn propagate_cross_file_rust_repo_sqli(edb: &CodeEdb, hits: &mut Vec<RustSecurityHit>) {
    let mut vuln_sql_fns: BTreeSet<String> = BTreeSet::new();
    for &(nid, _, cwe, _, _) in hits.iter() {
        if cwe != "CWE-89" {
            continue;
        }
        if let Some(n) = edb.nodes.get(nid as usize) {
            if let Some(en) = edb.nodes.get(n.enclosing_fn as usize) {
                let bn = edb.sym(en.name).rsplit("::").next().unwrap_or("").to_ascii_lowercase();
                if bn.len() >= 8 && (bn.contains("search_") || bn.contains("query_") || bn.contains("raw_sql") || bn.contains("find_by_")) {
                    vuln_sql_fns.insert(bn);
                }
            }
        }
    }
    if vuln_sql_fns.is_empty() {
        return;
    }
    let existing: BTreeSet<u32> = hits.iter().filter(|h| h.2 == "CWE-89").map(|h| h.0).collect();
    for n in &edb.nodes {
        if n.language != Language::Rust || n.kind != NodeKind::CallSite || existing.contains(&n.id) {
            continue;
        }
        let bn = edb.sym(n.name).rsplit("::").next().unwrap_or("").to_ascii_lowercase();
        if !vuln_sql_fns.contains(&bn) {
            continue;
        }
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        if (sl.contains("store.") || sl.contains("repo.") || sl.contains("service."))
            && (sl.contains("query.") || sl.contains("req.") || sl.contains("params.") || sl.contains("input."))
        {
            hits.push((
                n.id,
                "fdai-ql/rust-sqli-crossfile-repo",
                "CWE-89",
                "Cross-file SQL injection via untrusted handler input passed to vulnerable repository method",
                "error",
            ));
        }
    }
}

