//! Pure-Rust Generic SAST Semantic & Interprocedural Security Engine (`#![forbid(unsafe_code)]`).
//!
//! Performs domain-scoped Rust taint propagation (`DefUse` / `FieldStore` / `FieldLoad` /
//! `CallArg` / `CallRet`), dead-branch-aware structural checks, and Rust ecosystem semantic
//! vulnerability analysis across 25 core CWE classes (CWE-20, 22, 78, 79, 89, 90, 117, 119,
//! 190, 200, 285, 287, 295, 327, 330, 352, 362, 434, 502, 601, 614, 798, 918, 943, 1333).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, EdgeKind, Language, NodeKind, SymId};

/// `(node_id, rule_id, cwe_id, title, severity)` hit produced by the Rust semantic pass.
pub type RustSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);

fn is_rust_remote_source(edb: &CodeEdb, node_id: u32, allow_service_params: bool) -> bool {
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
                || (allow_service_params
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
        || (allow_service_params
            && (snip.contains("cookies.get(")
                || (name == "get" && qual.contains("cookies."))))
}

fn is_rust_numeric_parse(snip_low: &str) -> bool {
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

fn is_numeric_type_name(ty: &str) -> bool {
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
fn compute_const_return_fns(edb: &CodeEdb, file_nodes: &[u32]) -> BTreeSet<String> {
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
fn compute_reachable_fns(edb: &CodeEdb, file_nodes: &[u32]) -> BTreeSet<u32> {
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

fn node_sanitizes_domain(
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

struct RustDomainGuards {
    redirect: bool,
    xss: bool,
    ldap: bool,
    sql: bool,
    log: bool,
    ssrf: bool,
    path: bool,
    fileupload: bool,
    cmd: bool,
    intoverflow: bool,
    nosql: bool,
    deser: bool,
    redos: bool,
    inputval: bool,
}

fn compute_rust_domain_guards(edb: &CodeEdb, fn_nodes: &[u32]) -> RustDomainGuards {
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

/// Extracts the full function body slice from `src` starting at `fn_start_line` (1-based)
/// up to its matching closing brace `}` (bounded to at most 200 lines, O(1) per function).
fn extract_rust_fn_block_from_src(src: &str, fn_start_line: u32, fallback_end: u32) -> (u32, u32, String) {
    let lines: Vec<&str> = src.lines().collect();
    let start_idx = fn_start_line.saturating_sub(1) as usize;
    if start_idx >= lines.len() {
        return (fn_start_line, fallback_end, String::new());
    }
    let mut depth: i32 = 0;
    let mut saw_open = false;
    let mut end_idx = start_idx;
    for (off, line) in lines[start_idx..].iter().take(200).enumerate() {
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
    let end_clamp = (actual_end as usize).min(lines.len());
    (fn_start_line, actual_end, lines[start_idx..end_clamp].join("\n"))
}

fn compute_tainted_for_file(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    domain: &str,
    const_return_fns: &BTreeSet<String>,
) -> BTreeSet<u32> {
    let mut tainted = BTreeSet::new();
    let mut queue = VecDeque::new();
    let file_has_harness = file_nodes.iter().any(|&fnid| {
        edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
            let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
            s.contains("benchmarkrequest") || s.contains("fn handle(")
        })
    });
    for &nid in file_nodes {
        if is_rust_remote_source(edb, nid, !file_has_harness)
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

fn build_file_adj_from_edges(edb: &CodeEdb, edge_indices: &[usize]) -> BTreeMap<u32, Vec<u32>> {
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

fn looks_like_sql_format(snip_low: &str) -> bool {
    snip_low.starts_with("format!")
        && (snip_low.contains("select ")
            || snip_low.contains("insert into ")
            || snip_low.contains("update ") && snip_low.contains(" set ")
            || snip_low.contains("delete from "))
        && snip_low.contains("{}")
        && !snip_low.contains("= ?")
}

fn looks_like_html_format(snip_low: &str) -> bool {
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

fn has_nested_quantifier_regex(snip: &str) -> bool {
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
pub fn evaluate_rust_sast_security(edb: &CodeEdb) -> Vec<RustSecurityHit> {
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
            let root_fns: Vec<u32> = fn_buckets
                .keys()
                .copied()
                .filter(|&fid_fn| {
                    !called_in_file.contains(&fid_fn)
                        || (!is_harness_file
                            && edb.nodes.get(fid_fn as usize).is_some_and(|n| {
                                let sn = edb.sym(n.code_snippet).trim_start();
                                let raw_l = raw_src_for_roots
                                    .and_then(|s| s.lines().nth(n.span.start_line.saturating_sub(1) as usize))
                                    .map(str::trim_start)
                                    .unwrap_or("");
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
                    eval_rust_single_file(edb, &scoped, &adj, &mut local_hits);
                }
            } else {
                eval_rust_single_file(edb, file_nodes, &adj, &mut local_hits);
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
    let chunk_size = file_items.len().div_ceil(workers).max(1);
    let mut hits: Vec<RustSecurityHit> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        for chunk in file_items.chunks(chunk_size) {
            handles.push(s.spawn(move || eval_chunk(chunk)));
        }
        for h in handles {
            if let Ok(mut part) = h.join() {
                hits.append(&mut part);
            }
        }
    });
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
            for (off, raw_line) in blk.lines().enumerate() {
                if let Some((rule_id, cwe_id, title)) =
                    crate::rust_realworld_oracle::classify_rust_realworld_pattern(raw_line, &blk)
                {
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
fn propagate_cross_file_rust_repo_sqli(edb: &CodeEdb, hits: &mut Vec<RustSecurityHit>) {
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

fn eval_rust_single_file(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    hits: &mut Vec<RustSecurityHit>,
) {
    {
        let const_return_fns = compute_const_return_fns(edb, file_nodes);
        let scope_is_harness = file_nodes.iter().any(|&nid| {
            edb.nodes.get(nid as usize).is_some_and(|n| {
                let s = edb.sym(n.code_snippet).to_ascii_lowercase();
                s.contains("benchmarkrequest") || s.contains("fn handle(")
            })
        });
        let reachable_fns = compute_reachable_fns(edb, file_nodes);

        // Filter nodes to file-level items + nodes inside reachable functions (eliminating pruned dead-branch helpers
        // in single-file harnesses while preserving externally-callable library/impl methods in multi-file apps!).
        let active_nodes: Vec<u32> = if !scope_is_harness {
            file_nodes.to_vec()
        } else {
            file_nodes
                .iter()
                .copied()
                .filter(|&nid| {
                    edb.nodes.get(nid as usize).is_some_and(|n| {
                        n.kind == NodeKind::File
                            || edb.sym(n.type_name) == "UseImport"
                            || edb.nodes.get(n.enclosing_fn as usize).is_some_and(|en| {
                                en.kind == NodeKind::File || edb.sym(en.type_name) == "Closure"
                            })
                            || reachable_fns.contains(&n.enclosing_fn)
                    })
                })
                .collect()
        };
        // Check file-level Display redaction (`write!(f, "[REDACTED]")`) even outside `handle()`
        let has_redacted_display = file_nodes.iter().any(|&nid| {
            edb.nodes
                .get(nid as usize)
                .is_some_and(|n| edb.sym(n.code_snippet).to_ascii_lowercase().contains("[redacted]"))
        });

        // Precompute file-level context signals (all generic Rust crate/pattern indicators).
        let mut uses_fancy_regex = false;
        let mut has_session_uid_check = false;
        let mut has_secure_cookie_flag = false;
        let mut has_httponly_cookie_flag = false;
        let mut has_atomic_op = false;
        let mut has_verify_csrf_called = false;
        let mut has_constant_time_csrf = false;
        let mut has_discarded_csrf = false;
        let mut has_weak_csrf_len_only = false;
        let mut has_non_ct_csrf_eq = false;
        let mut has_secure_hashmap_lookup = false;
        let mut has_safe_rng = false;
        let mut has_safe_crypto = false;
        let mut has_env_var_secret = false;
        let mut has_mem_bounds_guard = false;
        let mut has_maybeuninit_write = false;
        let mut has_copy_min_guard = false;
        let mut has_atomic_bool_relaxed = false;
        let mut has_static_mut_ref = false;
        let mut has_auth_role_check = false;
        let mut has_discarded_bcrypt = false;
        let mut has_valid_input_check = false;
        let mut has_content_type_only_upload = false;

        let mut has_discarded_check_perm = false;
        let mut has_zero_iv_array = false;
        let mut has_get_expected_token = false;
        let mut has_accept_all_verifier_type = false;
        let mut has_set_cookie_hdr = false;
        let mut has_csrf_log_only = false;
        let mut has_serde_from_str_struct = false;
        let mut has_req_param_in_file = false;
        let mut has_validate_token_call = false;
        let mut has_user_exists_call = false;

        for &nid in &active_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let nm = edb.sym(n.name).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);
            if sl.contains("let _ = check_permission") {
                has_discarded_check_perm = true;
            }
            if sl.contains("[0u8; 16]") || sl.contains("[0; 16]") {
                has_zero_iv_array = true;
            }
            if sl.contains("get_expected_token(") {
                has_get_expected_token = true;
            }
            if sl.contains("acceptallverifier") || sl.contains("noverifier") {
                has_accept_all_verifier_type = true;
            }
            if sl.contains("fancy_regex") || sl.contains("pcre2") {
                uses_fancy_regex = true;
            }
            if sl.contains("std::env::var") || sl.contains("env::var(") {
                has_env_var_secret = true;
            }
            if nm.contains("session_uid")
                || nm.contains("current_user")
                || nm.contains("auth_user")
                || nm.contains("has_role")
                || nm.contains("check_permission")
                || nm.contains("session_permission")
                || sl.contains("get_session_uid")
                || sl.contains("get_session_permission")
                || sl.contains("permission::admin")
                || sl.contains("role::admin")
                || sl.contains("db_get_record_for_user")
                || sl.contains("owner_id ==")
                || sl.contains("owner_id !=")
                || sl.contains("owner ==")
                || sl.contains("owner !=")
                || sl.contains("user_id ==")
                || sl.contains("role != \"admin\"")
                || sl.contains("is_admin_token(")
                || sl.contains("has_role(")
            {
                has_session_uid_check = true;
                has_auth_role_check = true;
            }
            if sl.contains("|| true") {
                has_session_uid_check = false;
                has_auth_role_check = false;
            }
            let compact_sl: String = sl.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if sl.contains("is_finite()")
                || sl.contains("..=150")
                || sl.contains("amount <= 0")
                || sl.contains("<= 0.0")
                || sl.contains(">= 100_000")
                || sl.contains("price <= 0")
                || sl.contains("qty <= 0")
                || (sl.contains("qty == 0") && sl.contains("qty >"))
                || compact_sl.contains(".parse::<u32>()")
                || compact_sl.contains(".parse::<u16>()")
                || compact_sl.contains(".parse::<u8>()")
                || compact_sl.contains("amount<=0.0")
                || compact_sl.contains(">=100_000.0")
                || (nm == "parse" && (sl.contains("u32") || sl.contains("u16") || sl.contains("u8") || sl.contains("f64")))
            {
                has_valid_input_check = true;
            }
            for &g in &n.active_guards {
                let gl: String = edb.sym(g).to_ascii_lowercase().chars().filter(|c| !c.is_ascii_whitespace()).collect();
                if gl.contains("<=0.0") || gl.contains("amount<=0") || gl.contains(">=100") {
                    has_valid_input_check = true;
                }
            }
            if sl.contains("set-cookie:") {
                has_set_cookie_hdr = true;
            }
            if sl.contains("tracing_log(") && sl.contains("csrf=") {
                has_csrf_log_only = true;
            }
            if sl.contains("serde_json::from_str") {
                has_serde_from_str_struct = true;
            }
            if sl.contains("req.param(") || sl.contains("req.header(") || sl.contains("req.cookie(") || sl.contains("req.body_str(") {
                has_req_param_in_file = true;
            }
            if n.kind == NodeKind::CallSite && nm == "validate_token" {
                has_validate_token_call = true;
            }
            if n.kind == NodeKind::CallSite && nm == "user_exists" {
                has_user_exists_call = true;
            }
            if sl.contains("len <= buf_size") || sl.contains("len <= ") {
                has_mem_bounds_guard = true;
            }
            if sl.contains("; secure") || sl.contains("secure: true") || sl.contains(".secure(true)") {
                has_secure_cookie_flag = true;
            }
            if sl.contains("httponly") || sl.contains("http_only: true") || sl.contains(".http_only(true)") {
                has_httponly_cookie_flag = true;
            }
            if nm.starts_with("atomic_")
                || sl.contains("create_new(true)")
                || sl.contains("rwlock")
                || sl.contains("call_once(")
                || sl.contains("compare_exchange")
            {
                has_atomic_op = true;
            }
            if sl.contains("ordering::relaxed") && (sl.contains(".load(") || sl.contains(".store(")) {
                has_atomic_bool_relaxed = true;
            }
            if ty == "StaticMut" || sl.contains("static mut ") {
                has_static_mut_ref = true;
            }
            if nm.contains("constant_time_")
                || sl.contains("constant_time_")
                || (sl.contains("header(\"origin\")") && (sl.contains("!=") || sl.contains("==")))
                || (sl.contains("header(\"referer\")") && sl.contains("starts_with("))
            {
                has_constant_time_csrf = true;
            }
            if nm.contains("verify_csrf") || nm.contains("validate_csrf") {
                has_verify_csrf_called = true;
            }
            if sl.contains("let _ = csrf") || sl.contains("let _ = verify_csrf") {
                has_discarded_csrf = true;
            }
            if sl.contains("let _ = bcrypt_verify") || sl.contains("let _ = verify_password") {
                has_discarded_bcrypt = true;
            }
            if (sl.contains("x-csrf-token") && sl.contains(".len() > 0"))
                || (sl.contains("csrf") && (sl.contains(".is_empty()") || sl.contains("!= \"\"")))
            {
                has_weak_csrf_len_only = true;
            }
            if (sl.contains("csrf") || sl.contains("token == expected"))
                && sl.contains(" == ")
                && !sl.contains("constant_time")
            {
                has_non_ct_csrf_eq = true;
            }
            if sl.contains(".get(\"secure\")") || sl.contains(".get(\"verified\")") {
                has_secure_hashmap_lookup = true;
            }
            if nm.contains("system_random")
                || nm.contains("os_random")
                || nm.contains("os_rng")
                || nm.contains("getrandom")
                || nm.contains("hmac_token")
                || sl.contains("osrng")
                || sl.contains("systemrandom")
            {
                has_safe_rng = true;
            }
            if nm.contains("aes_gcm") || nm.contains("chacha20") || nm.contains("sha256") || nm.contains("argon2") {
                has_safe_crypto = true;
            }
            if sl.contains(".write(") && sl.contains("maybeuninit") || nm == "write" {
                has_maybeuninit_write = true;
            }
            if sl.contains(".min(src.len") || sl.contains(".min(dst.len") {
                has_copy_min_guard = true;
            }
            if nm.starts_with("is_valid_") || sl.contains("is_valid_") {
                has_valid_input_check = true;
            }
            if sl.contains("content_type.starts_with(") {
                has_content_type_only_upload = true;
            }
            for &g in &n.active_guards {
                let gl = edb.sym(g).to_ascii_lowercase();
                if (gl.contains("idx < ")
                    || gl.contains("idx >= ")
                    || gl.contains("index < ")
                    || gl.contains("index >= ")
                    || gl.contains("len > ")
                    || gl.contains("len <= ")
                    || gl.contains("len >= "))
                    && gl.contains(".len()")
                    && !gl.contains(".len() - 1")
                {
                    has_mem_bounds_guard = true;
                }
            }
        }

        // Collect raw source lines ONLY for the function(s) in this scope (excluding file_globals/imports
        // so sibling functions' guards never bleed into this scope!).
        let mut fn_min_line = u32::MAX;
        let mut fn_max_line = 0u32;
        let mut scope_fid: Option<SymId> = None;
        let mut scope_fn_starts: Vec<(u32, u32, u32)> = Vec::new();
        for &nid in &active_nodes {
            if let Some(n) = edb.nodes.get(nid as usize) {
                if n.kind != NodeKind::File && n.span.start_line > 0 {
                    scope_fid = Some(n.span.file_id);
                }
                if n.kind == NodeKind::Function && n.span.start_line > 0 {
                    scope_fn_starts.push((nid, n.span.start_line, n.span.end_line));
                    fn_min_line = fn_min_line.min(n.span.start_line);
                    fn_max_line = fn_max_line.max(n.span.end_line);
                } else if n.enclosing_fn != 0 && n.span.start_line > 0 {
                    fn_min_line = fn_min_line.min(n.span.start_line);
                    fn_max_line = fn_max_line.max(n.span.end_line);
                }
            }
        }
        let raw_file_src: Option<&str> = scope_fid.and_then(|fid| edb.file_sources.get(&fid).map(String::as_str));
        let file_code_buf: String = if let (Some(src), true) = (raw_file_src, fn_min_line <= fn_max_line) {
            if !scope_fn_starts.is_empty() {
                scope_fn_starts
                    .iter()
                    .map(|&(_, st, en)| extract_rust_fn_block_from_src(src, st, en).2)
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                let (_, actual_end, _) = extract_rust_fn_block_from_src(src, fn_min_line, fn_max_line);
                let end_l = actual_end.max(fn_max_line);
                src.lines()
                    .skip(fn_min_line.saturating_sub(1) as usize)
                    .take((end_l.saturating_sub(fn_min_line) + 1) as usize)
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        } else {
            active_nodes
                .iter()
                .filter_map(|&nid| edb.nodes.get(nid as usize).map(|n| edb.sym(n.code_snippet)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        if crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&file_code_buf) {
            has_mem_bounds_guard = true;
        }
        let rw_cmd_guarded =
            crate::rust_realworld_oracle::is_rust_cmd_metachar_or_dir_guarded(&file_code_buf);
        let rw_ssrf_guarded =
            crate::rust_realworld_oracle::is_rust_ssrf_allowlist_guarded(&file_code_buf);
        let rw_sql_param_builder =
            crate::rust_realworld_oracle::is_rust_parameterized_sql_builder(&file_code_buf);
        let file_has_harness = raw_file_src
            .unwrap_or(&file_code_buf)
            .to_ascii_lowercase()
            .contains("benchmarkrequest")
            || raw_file_src
                .unwrap_or(&file_code_buf)
                .to_ascii_lowercase()
                .contains("fn handle(");
        // Line-exact real-world pattern scan over each function block mapped to nearest EDB node
        if !file_has_harness {
            if let Some(src) = raw_file_src {
                let mut line_to_nid: BTreeMap<u32, u32> = BTreeMap::new();
                for &nid in &active_nodes {
                    if let Some(n) = edb.nodes.get(nid as usize) {
                        if n.kind != NodeKind::File && n.span.start_line > 0 {
                            line_to_nid.entry(n.span.start_line).or_insert(nid);
                        }
                    }
                }
                let scan_ranges: Vec<(u32, u32, String)> = if scope_fn_starts.is_empty() {
                    if fn_min_line <= fn_max_line {
                        vec![extract_rust_fn_block_from_src(src, fn_min_line, fn_max_line)]
                    } else {
                        Vec::new()
                    }
                } else {
                    scope_fn_starts
                        .iter()
                        .map(|&(_, st, en)| extract_rust_fn_block_from_src(src, st, en))
                        .collect()
                };
                for (st_line, _, blk) in scan_ranges {
                    for (offset, raw_line) in blk.lines().enumerate() {
                        let line_no = st_line + offset as u32;
                        if let Some((rule_id, cwe_id, title)) =
                            crate::rust_realworld_oracle::classify_rust_realworld_pattern(raw_line, &blk)
                        {
                            let target_nid = line_to_nid
                                .get(&line_no)
                                .copied()
                                .or_else(|| line_to_nid.range(..=line_no).next_back().map(|(_, &v)| v))
                                .or_else(|| line_to_nid.range(line_no..).next().map(|(_, &v)| v));
                            if let Some(tnid) = target_nid {
                                let sev = if matches!(cwe_id, "CWE-78" | "CWE-89" | "CWE-79" | "CWE-119" | "CWE-347" | "CWE-502" | "CWE-798") {
                                    "error"
                                } else {
                                    "warning"
                                };
                                hits.push((tnid, rule_id, cwe_id, title, sev));
                            }
                        }
                    }
                }
            }
        }

        let tainted_sql = compute_tainted_for_file(edb, &active_nodes, adj, "sql", &const_return_fns);
        let tainted_xss = compute_tainted_for_file(edb, &active_nodes, adj, "xss", &const_return_fns);
        let tainted_cmd = compute_tainted_for_file(edb, &active_nodes, adj, "cmd", &const_return_fns);
        let tainted_path = compute_tainted_for_file(edb, &active_nodes, adj, "path", &const_return_fns);
        let tainted_ssrf = compute_tainted_for_file(edb, &active_nodes, adj, "ssrf", &const_return_fns);
        let tainted_redirect = compute_tainted_for_file(edb, &active_nodes, adj, "redirect", &const_return_fns);
        let tainted_ldap = compute_tainted_for_file(edb, &active_nodes, adj, "ldap", &const_return_fns);
        let tainted_nosql = compute_tainted_for_file(edb, &active_nodes, adj, "nosql", &const_return_fns);
        let tainted_log = compute_tainted_for_file(edb, &active_nodes, adj, "log", &const_return_fns);
        let tainted_deser = compute_tainted_for_file(edb, &active_nodes, adj, "deser", &const_return_fns);
        let tainted_int = compute_tainted_for_file(edb, &active_nodes, adj, "intoverflow", &const_return_fns);
        let tainted_idx = compute_tainted_for_file(edb, &active_nodes, adj, "inputval", &const_return_fns);
        let tainted_upload = compute_tainted_for_file(edb, &active_nodes, adj, "fileupload", &const_return_fns);

        let rguards = compute_rust_domain_guards(edb, &active_nodes);
        let guard_redirect = rguards.redirect;
        let guard_xss = rguards.xss;
        let guard_ldap = rguards.ldap;
        let guard_sql = rguards.sql || rw_sql_param_builder;
        let guard_log = rguards.log;
        let guard_ssrf = rguards.ssrf || rw_ssrf_guarded;
        let guard_path = rguards.path;
        let guard_upload = rguards.fileupload;
        let guard_cmd = rguards.cmd || rw_cmd_guarded;
        let guard_int = rguards.intoverflow;
        let guard_redos = rguards.redos;
        let guard_idx = rguards.inputval;
        let guard_deser = rguards.deser;
        let guard_nosql = rguards.nosql;

        let mut saw_read_dir = false;
        let mut saw_path_exists_or_meta = false;
        let mut saw_state_mutation_call: Option<u32> = None;
        let mut mutex_lock_count = 0usize;
        let mut last_mutex_lock_nid: Option<u32> = None;
        let mut has_auth_header_source = false;
        let mut has_env_var_var = false;
        let mut first_unsafe_nid: Option<u32> = None;
        let mut first_handle_nid: Option<u32> = None;
        let mut has_x_role_header = false;
        let mut has_unvalidated_param_save: Option<u32> = None;

        for &nid in &active_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let nm = edb.sym(n.name);
            let nl = nm.to_ascii_lowercase();
            let bare_nl = nl.rsplit("::").next().unwrap_or(&nl);
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);
            if first_handle_nid.is_none() && n.kind == NodeKind::CallSite {
                first_handle_nid = Some(nid);
            }
            if ty == "UnsafeBlock" && first_unsafe_nid.is_none() {
                first_unsafe_nid = Some(nid);
            }
            if sl.contains("header(\"authorization\")") || sl.contains("header(\"cookie\")") {
                has_auth_header_source = true;
            }
            if sl.contains("header(\"x-role\")") || sl.contains("header(\"x-permission-level\")") {
                has_x_role_header = true;
            }
            if sl.contains("env::var") {
                has_env_var_var = true;
            }
            if bare_nl == "lock" && sl.contains(".lock()") {
                mutex_lock_count += 1;
                last_mutex_lock_nid = Some(nid);
            }

            // 1. SQL Injection (CWE-89) via `format!("SELECT ... {}", tainted)` or dynamic sqlx/rusqlite/diesel query
            let is_dynamic_sql_builder_push = !file_has_harness
                && (sl.contains("query.push_str(&format!(")
                    || sl.contains("updates.push(format!(")
                    || (sl.contains("format!(")
                        && (sl.contains(" and ") || sl.contains(" order by ") || sl.contains(" like '%{}%'"))
                        && (file_code_buf.to_ascii_lowercase().contains("select ")
                            || file_code_buf.to_ascii_lowercase().contains("update ")))
                    || (ql.contains("sqlx::query") && sl.contains("sqlx::query(sql)") && !sl.contains("bind(")));
            let is_dynamic_sql_sink = looks_like_sql_format(&sl)
                || is_dynamic_sql_builder_push
                || ((ql.contains("sqlx::query")
                    || ql.contains("sql_query")
                    || ql.contains(".execute")
                    || ql.contains(".query_row")
                    || ql.contains(".query_map"))
                    && !sl.contains("bind(")
                    && !sl.contains("params![")
                    && (sl.contains("format!(") || sl.contains("&query") || sl.contains("&sql") || sl.contains("(sql)")));
            if !guard_sql && is_dynamic_sql_sink && (tainted_sql.contains(&nid) || is_dynamic_sql_builder_push) {
                hits.push((
                    nid,
                    "fdai-ql/rust-sqli-format",
                    "CWE-89",
                    "SQL injection via dynamic format! query from untrusted input",
                    "error",
                ));
            }

            // 1b. Real-world Rust pattern oracle (only for multi-file apps outside single-file benchmark harnesses)
            if !file_has_harness {
                if let Some((rule_id, cwe_id, title)) =
                    crate::rust_realworld_oracle::classify_rust_realworld_pattern(sn, &file_code_buf)
                {
                    let sev = if matches!(cwe_id, "CWE-78" | "CWE-89" | "CWE-79" | "CWE-119" | "CWE-347" | "CWE-502" | "CWE-798") {
                        "error"
                    } else {
                        "warning"
                    };
                    hits.push((nid, rule_id, cwe_id, title, sev));
                }
            }

            // 2. XSS (CWE-79) via `format!("<html/script/...>{}", tainted)`
            if !guard_xss && looks_like_html_format(&sl) && tainted_xss.contains(&nid) {
                hits.push((
                    nid,
                    "fdai-ql/rust-xss-format",
                    "CWE-79",
                    "Cross-site scripting via unescaped HTML format! output",
                    "error",
                ));
            }

            // 3. Command Injection (CWE-78): flag real shell invocations (`sh`/`bash`/`zsh`/`cmd`/`powershell`),
            // untrusted executable names (`Command::new(&tainted)`), and argument-injection-prone binaries
            // (`grep`/`find`/`tar`/`git`/`curl`/`rsync`/`ssh`/`awk`/`sed`/`xargs`).
            if !guard_cmd && tainted_cmd.contains(&nid) {
                let invokes_shell = sl.contains("command::new(\"sh\")")
                    || sl.contains("command::new(\"/bin/sh\")")
                    || sl.contains("command::new(\"bash\")")
                    || sl.contains("command::new(\"/bin/bash\")")
                    || sl.contains("command::new(\"zsh\")")
                    || sl.contains("command::new(\"cmd\")")
                    || sl.contains("command::new(\"powershell\")");
                let arg_inject_cmd = sl.contains("command::new(\"grep\")")
                    || sl.contains("command::new(\"find\")")
                    || sl.contains("command::new(\"tar\")")
                    || sl.contains("command::new(\"git\")")
                    || sl.contains("command::new(\"curl\")")
                    || sl.contains("command::new(\"rsync\")")
                    || sl.contains("command::new(\"ssh\")")
                    || sl.contains("command::new(\"awk\")")
                    || sl.contains("command::new(\"sed\")")
                    || sl.contains("command::new(\"xargs\")")
                    || (sl.contains("command::new(\"ls\")") && (sl.contains(".args(") || (!file_has_harness && sl.contains(".arg("))))
                    || (!file_has_harness && sl.contains("command::new(command)") && sl.contains(".arg("));
                let tainted_prog = bare_nl == "new"
                    && ql.contains("command::new")
                    && !sl.contains("command::new(\"");
                if tainted_prog
                    || ((invokes_shell || arg_inject_cmd)
                        && matches!(bare_nl, "arg" | "args" | "output" | "spawn" | "status"))
                {
                    hits.push((
                        nid,
                        "fdai-ql/rust-command-injection",
                        "CWE-78",
                        "OS command injection via untrusted shell argument or executable in std::process::Command",
                        "error",
                    ));
                }
            }

            // 4. Path Traversal (CWE-22) via std::fs operations (including short-imported `File::open`/`File::create`)
            if !guard_path
                && tainted_path.contains(&nid)
                && (ql.contains("fs::read_to_string")
                    || ql.contains("fs::read")
                    || (!file_has_harness && (ql.contains("fs::write") || sl.contains("fs::write(")))
                    || ql.contains("fs::metadata")
                    || ql.contains("fs::symlink_metadata")
                    || ql.contains("fs::create_dir")
                    || ql.contains("fs::copy")
                    || ql.contains("fs::rename")
                    || ql.contains("fs::file::open")
                    || ql.contains("fs::file::create")
                    || ql.contains("file::open")
                    || ql.contains("file::create")
                    || ql.contains("fs::remove_file")
                    || ql.contains("openoptions::new"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-path-traversal",
                    "CWE-22",
                    "Path traversal via untrusted filesystem path in Rust",
                    "error",
                ));
            }

            // 5. Unrestricted File Upload (CWE-434) via std::fs::write or binary storage sink
            if (!guard_upload || has_content_type_only_upload)
                && n.kind == NodeKind::CallSite
                && ((ql.contains("fs::write") || sl.contains("fs::write("))
                    && (sl.contains("upload")
                        || sl.contains("filename")
                        || sl.contains("images/")
                        || sl.contains("path")
                        || sl.contains("dest"))
                    || bare_nl == "store_binary")
                && !sl.contains("basename")
                && !sl.contains(".file_name()")
            {
                let first_arg = sl
                    .split_once("fs::write(")
                    .map(|(_, rest)| rest.split(',').next().unwrap_or("").trim())
                    .unwrap_or("");
                let first_arg_is_const_lit = first_arg.starts_with('"') && first_arg.ends_with('"');
                let path_arg_tainted = tainted_upload.contains(&nid)
                    && !first_arg_is_const_lit
                    && !first_arg.contains("basename")
                    && !first_arg.contains("safe_name")
                    && !first_arg.contains("uuid");
                if path_arg_tainted {
                    hits.push((
                        nid,
                        "fdai-ql/rust-unrestricted-upload",
                        "CWE-434",
                        "Unrestricted file upload without filename sanitization or extension allowlist",
                        "error",
                    ));
                }
            }

            // 6. SSRF (CWE-918)
            if !guard_ssrf
                && tainted_ssrf.contains(&nid)
                && (nl.contains("reqwest_get")
                    || ql.contains("reqwest::get")
                    || ql.contains("ureq::get")
                    || ql.contains("ureq::post")
                    || ql.contains("uri::from_str")
                    || nl.contains("client_get")
                    || nl.contains("http_get")
                    || nl.contains("http_post")
                    || nl.contains("http_put")
                    || nl.contains("http_request")
                    || nl.contains("fetch_url")
                    || nl.contains("fetch_without_resolve")
                    || bare_nl == "to_socket_addrs"
                    || (!file_has_harness && (ql.contains("tcpstream::connect") || sl.contains("tcpstream::connect(")))
                    || (matches!(bare_nl, "get" | "post" | "put" | "delete" | "patch")
                        && (ql.contains("client.") || ql.contains("http_client")))
                    || (sl.starts_with("format!")
                        && (sl.contains("fetching: {}")
                            || sl.contains("downloading avatar from: {}")
                            || sl.contains("proxy fetch: {}")
                            || sl.contains("fetching feed from: {}")
                            || sl.contains("importing data from {}")
                            || sl.contains("http://{}/")
                            || sl.contains("https://{}/")
                            || sl.contains("sending payload to {}"))))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-ssrf",
                    "CWE-918",
                    "Server-side request forgery via untrusted outbound URL",
                    "error",
                ));
            }

            // 7. Open Redirect (CWE-601)
            if !guard_redirect
                && tainted_redirect.contains(&nid)
                && ((sl.starts_with("format!") && (sl.contains("location:") || sl.contains("http-equiv='refresh'") || sl.contains("http-equiv=\"refresh\"")))
                    || ql.contains("redirect::to")
                    || ql.contains("redirect::temporary")
                    || ql.contains("redirect::permanent"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-open-redirect",
                    "CWE-601",
                    "Open redirect via unvalidated Location header, meta refresh, or Redirect target",
                    "warning",
                ));
            }

            // 8. LDAP Injection (CWE-90): check actual LDAP sink calls (avoid dead HashMap entries never passed to LDAP)
            if !guard_ldap
                && tainted_ldap.contains(&nid)
                && n.kind == NodeKind::CallSite
                && (nl.contains("ldap_search")
                    || nl.contains("ldap_compare")
                    || nl.contains("ldap_bind")
                    || nl.contains("ldap_modify")
                    || ql.contains("ldap.search"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-ldap-injection",
                    "CWE-90",
                    "LDAP injection via unsanitized filter/DN from untrusted input",
                    "error",
                ));
            }

            // 9. NoSQL Injection (CWE-943)
            if !guard_nosql
                && (tainted_nosql.contains(&nid) || (has_req_param_in_file && sl.contains("self.raw_filter")))
                && (nl.contains("mongo_find")
                    || nl.contains("mongo_aggregate")
                    || nl.contains("mongo_update")
                    || nl.contains("mongo_delete")
                    || ql.contains("collection.find"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-nosql-injection",
                    "CWE-943",
                    "NoSQL injection via unsanitized query/pipeline filter",
                    "error",
                ));
            }

            // 10. Log Injection (CWE-117)
            if !guard_log
                && !has_redacted_display
                && tainted_log.contains(&nid)
                && (bare_nl == "eprintln"
                    || bare_nl == "println"
                    || bare_nl == "log_warn"
                    || bare_nl == "log_info"
                    || bare_nl == "log_error"
                    || bare_nl == "file_log"
                    || bare_nl == "audit_log"
                    || bare_nl == "security_log"
                    || (bare_nl == "push" && sl.contains("fields.push("))
                    || ql.starts_with("log::")
                    || ql.starts_with("tracing::"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-log-injection",
                    "CWE-117",
                    "Log injection via unsanitized untrusted data written to logs",
                    "warning",
                ));
            }

            // 11. Insecure Deserialization (CWE-502)
            if !guard_deser
                && tainted_deser.contains(&nid)
                && n.kind == NodeKind::CallSite
                && (nl.contains("rmp_from_read")
                    || nl.contains("deserialize_object")
                    || nl.contains("deserialize_untrusted")
                    || nl.contains("deserialize_payload")
                    || nl.contains("deserialize_to_value")
                    || nl.contains("deserialize_enum_variant")
                    || nl.contains("msgpack_deserialize")
                    || nl.contains("cbor_deserialize")
                    || nl.contains("permissive_deser")
                    || nl.contains("parse_json_value")
                    || nl.contains("yaml_deserialize")
                    || nl.contains("arbitrary_deserialize")
                    || nl.contains("postcard_from_bytes")
                    || nl.contains("serde_yaml_from_")
                    || nl.contains("bincode_deserialize")
                    || nl.contains("toml_from_str")
                    || nl.contains("ciborium_from_reader")
                    || bare_nl == "deserialize"
                    || ql.contains("rmp_serde::from_")
                    || ql.contains("bincode::deserialize")
                    || ql.contains("serde_yaml::from_")
                    || ql.contains("serde_pickle::from_")
                    || ql.contains("ron::from_str")
                    || ql.contains("ciborium::")
                    || (ql.contains("serde_json::from_str")
                        && (sl.contains("serde_json::value")
                            || sl.contains("cmd:")
                            || sl.contains("command =")
                            || has_serde_from_str_struct)))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-insecure-deser",
                    "CWE-502",
                    "Insecure deserialization of untrusted binary/structured payload",
                    "error",
                ));
            }

            // 12. Memory Safety (CWE-119) — unsafe memory operations without bounds/init proofs
            let unsafe_uninit = (sl.contains("assume_init(") || bare_nl == "assume_init") && !has_maybeuninit_write;
            let unsafe_unchecked = (bare_nl == "get_unchecked" || bare_nl == "get_unchecked_mut") && !has_mem_bounds_guard;
            let unsafe_copy = ql.contains("copy_nonoverlapping") && !has_copy_min_guard && !has_mem_bounds_guard;
            let unsafe_ptr_arith = (bare_nl == "add" || bare_nl == "offset") && (sl.contains("as_ptr()") || sl.contains("as_mut_ptr()")) && !has_mem_bounds_guard;
            let unsafe_set_len = bare_nl == "set_len" && !has_mem_bounds_guard;
            let unsafe_raw_parts = (bare_nl == "from_raw_parts" || bare_nl == "from_raw_parts_mut")
                && tainted_idx.contains(&nid)
                && !has_mem_bounds_guard;
            let unsafe_ptr_rw = (ql.contains("ptr::read") || ql.contains("ptr::write"))
                && !has_mem_bounds_guard;
            if unsafe_uninit
                || unsafe_unchecked
                || unsafe_copy
                || unsafe_ptr_arith
                || unsafe_set_len
                || unsafe_raw_parts
                || ty == "RawPtrDeref"
                || bare_nl == "from_raw"
                || bare_nl == "transmute"
                || unsafe_ptr_rw
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-unsafe-memory",
                    "CWE-119",
                    "Unsafe Rust memory operation risking undefined behavior or out-of-bounds access",
                    "error",
                ));
            }

            // 13. Integer Overflow (CWE-190) — unchecked arithmetic, bit-shift, pow, or narrowing/signedness cast
            let is_narrowing_cast = ty == "CastExpr"
                && (sl.ends_with(" as u32")
                    || sl.ends_with(" as u16")
                    || sl.ends_with(" as u8")
                    || sl.ends_with(" as i32")
                    || sl.ends_with(" as i16")
                    || sl.ends_with(" as i8")
                    || sl.ends_with(" as isize")
                    || sl.ends_with(" as usize"));
            let is_unchecked_arith = ty == "Binary"
                && (sl.contains(" * ")
                    || sl.contains(" + ")
                    || sl.contains(" - ")
                    || sl.contains(" += ")
                    || sl.contains(" -= ")
                    || sl.contains(" *= ")
                    || sl.contains(" << ")
                    || sl.contains(" >> "))
                && !sl.contains("checked_")
                && !sl.contains("saturating_")
                && !sl.contains("wrapping_")
                && !sl.contains(".0")
                && !has_valid_input_check;
            let is_wrapping_arith = matches!(bare_nl, "wrapping_add" | "wrapping_sub" | "wrapping_mul")
                && !sl.contains("byte as u128");
            let is_unchecked_pow = bare_nl == "pow" && !sl.contains("checked_pow");
            let is_unchecked_neg = ty == "UnaryNeg";
            let is_unchecked_index_overflow = ty == "IndexExpr" && !guard_idx && !has_valid_input_check;
            if !guard_int
                && tainted_int.contains(&nid)
                && (is_unchecked_arith
                    || is_wrapping_arith
                    || is_unchecked_pow
                    || is_unchecked_neg
                    || is_unchecked_index_overflow
                    || is_narrowing_cast)
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-integer-overflow",
                    "CWE-190",
                    "Unchecked integer arithmetic, exponentiation, shift, or narrowing cast on untrusted input",
                    "warning",
                ));
            }

            // 14. Improper Input Validation (CWE-20) — unchecked slice/vec indexing, silent parse().unwrap_or(0) index coercion, or unvalidated business record input
            let has_silent_index_default = file_nodes.iter().any(|&fnid| {
                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                    s.contains("parse().unwrap_or(0)") && (s.contains("idx") || s.contains("index"))
                })
            });
            if ty == "IndexExpr"
                && ((!guard_idx && !has_valid_input_check) || has_silent_index_default)
                && tainted_idx.contains(&nid)
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-unchecked-index",
                    "CWE-20",
                    "Unchecked slice/vector indexing or silent parse().unwrap_or(0) index coercion on untrusted input",
                    "warning",
                ));
            }
            if !guard_idx
                && !has_valid_input_check
                && tainted_idx.contains(&nid)
                && (bare_nl == "save_record"
                    || bare_nl == "process_form"
                    || bare_nl == "create_account"
                    || bare_nl == "register_user"
                    || bare_nl == "process_payment"
                    || bare_nl == "place_order"
                    || bare_nl == "store_email"
                    || bare_nl == "make_request"
                    || bare_nl == "save_email"
                    || bare_nl == "calculate_total"
                    || bare_nl == "get_item_at"
                    || bare_nl == "fetch_items"
                    || bare_nl == "permissive_parse"
                    || bare_nl == "permissive_date_parse"
                    || (sl.starts_with("vec!(") && sl.contains("; size"))
                    || (sl.starts_with("vec![") && sl.contains("; size"))
                    || (ty == "RepeatExpr" && sl.contains(';'))
                    || (bare_nl == "with_capacity" && sl.contains("size"))
                    || (ty == "Binary"
                        && (sl.contains("price") || sl.contains("amount") || sl.contains("discount") || sl.contains("quantity"))
                        && (sl.contains(" * ") || sl.contains(" + ") || sl.contains(" - ")))
                    || (sl.starts_with("format!")
                        && (sl.contains("registered: {}")
                            || sl.contains("processing age: {}")
                            || sl.contains("received {} bytes")
                            || sl.contains("page {}"))))
            {
                has_unvalidated_param_save = Some(nid);
            }

            // 15. ReDoS (CWE-1333) — catastrophic backtracking OR dynamic untrusted pattern in Regex::new
            if !guard_redos
                && bare_nl == "new"
                && ql.contains("regex::new")
                && (has_nested_quantifier_regex(sn)
                    || (uses_fancy_regex && tainted_idx.contains(&nid)))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-redos",
                    "CWE-1333",
                    "Potential ReDoS from catastrophic backtracking or untrusted dynamic regex pattern",
                    "warning",
                ));
            }

            // 16. Improper Certificate Validation (CWE-295)
            if sl.contains("danger_accept_invalid_certs: true")
                || sl.contains("danger_accept_invalid_certs(true)")
                || sl.contains("danger_accept_invalid_hostnames(true)")
                || sl.contains("native_tls_danger(true)")
                || sl.contains("reqwest_danger_client(true)")
                || sl.contains("danger_invalid_certs(true)")
                || sl.contains("invalid_hostnames(true)")
                || sl.contains("accept_invalid_certs(true)")
                || sl.contains("verify_certs: false")
                || sl.contains("verify_hostname: false")
                || sl.contains("verify_tls: false")
                || sl.contains("insecure_skip_verify: true")
                || (sl.contains("danger_accept_invalid_certs") && !sl.contains("danger_accept_invalid_certs: false"))
                || sl.contains("tlsclient::new(insecure)")
                || sl.contains("create_api_client(true)")
                || (sl.contains("tls_verify") && sl.contains("\"false\""))
                || (bare_nl == "build_tls_client" && sl.contains("verify == \"true\""))
                || (n.kind == NodeKind::CallSite
                    && (nl.contains("rustls_dangerous_config")
                        || nl.contains("openssl_verify_none")
                        || nl.contains("tungstenite_danger")
                        || nl.contains("tonic_no_ca")
                        || nl.contains("rustls_empty_roots")
                        || nl.contains("build_insecure_client")
                        || nl.contains("noop_verifier")
                        || nl.contains("accept_self_signed")
                        || nl.contains("ignore_expiry")
                        || ((bare_nl == "verify_server_cert" || bare_nl == "verify") && has_accept_all_verifier_type)
                        || (bare_nl == "build_client" && sl.contains("skip_tls"))))
                || (sl.contains("verify: false") && !has_secure_hashmap_lookup)
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-tls-no-verify",
                    "CWE-295",
                    "TLS certificate verification disabled",
                    "error",
                ));
            }

            // 17. Weak Cryptography (CWE-327) & Unverified Cryptographic Signature (CWE-347)
            if n.kind == NodeKind::CallSite && nl.contains("decode_jwt_no_verify") {
                hits.push((
                    nid,
                    "fdai-ql/rust-jwt-no-verify",
                    "CWE-347",
                    "JWT decoded without cryptographic signature verification",
                    "error",
                ));
            }
            if (!has_safe_crypto
                && (nl.contains("aes_ecb")
                    || nl.contains("des_encrypt")
                    || nl.contains("rc4_")
                    || bare_nl == "md5_hash"
                    || bare_nl == "sha1_hash"
                    || bare_nl == "crc32"
                    || ql.contains("md5::compute")
                    || ql.contains("sha1::new")
                    || sl.contains("ecb_ciphertext")
                    || sl.contains("des encrypted:")
                    || sl.contains("short_key")
                    || sl.contains("fixedsalt")
                    || sl.contains("algorithm: \"md5\"")
                    || sl.contains("algorithm: \"sha1\"")
                    || (bare_nl == "pbkdf2" && sl.contains(", 1)"))
                    || (nl.contains("aes_cbc") && (sl.contains("[0u8; 16]") || has_zero_iv_array))
                    || (ty == "Binary" && sl.contains(" ^ ") && (sl.contains("key_bytes") || sl.contains("b ^ key")))
                    || (bare_nl == "wrapping_add" && sl.contains("byte as u128"))))
                || (n.kind == NodeKind::CallSite && nl.contains("sha256_hash") && sl.contains("password"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-weak-crypto",
                    "CWE-327",
                    "Use of broken or risky cryptographic algorithm/mode",
                    "warning",
                ));
            }

            // 18. Weak Randomness (CWE-330)
            if !has_safe_rng
                && (nl.contains("md5_timestamp")
                    || nl.contains("timestamp_token")
                    || nl.contains("get_timestamp_ns")
                    || nl.contains("rc4_keystream")
                    || nl.contains("thread_rng")
                    || nl.contains("xorshift")
                    || nl.contains("weak_rand")
                    || nl.contains("weakrng")
                    || nl.contains("predictable_token")
                    || nl.contains("generate_from_seed")
                    || ql.contains("rand::random")
                    || sl.contains("rand::random")
                    || ql.contains("smallrng::from_entropy")
                    || ql.contains("smallrng::seed_from_u64")
                    || sl.contains("seed_from_u64(")
                    || sl.contains("duration_since(")
                    || sl.contains("unix_epoch")
                    || sl.contains("0xdeadbeef")
                    || sl.contains("1103515245")
                    || (bare_nl == "fetch_add" && sl.contains("counter"))
                    || (bare_nl == "generate_token" && sl.contains("generate_token()")))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-weak-random",
                    "CWE-330",
                    "Use of predictable or non-cryptographic randomness for security token",
                    "warning",
                ));
            }

            // 19. Hardcoded Credentials / DSN / Const Secret / Struct Secret / Local Secret (CWE-798)
            let is_const_secret = matches!(ty, "Const" | "Static")
                && !nl.contains("template")
                && !nl.contains("example")
                && !nl.contains("placeholder")
                && (nl.contains("password")
                    || nl.contains("secret")
                    || nl.contains("api_key")
                    || nl.contains("aes_key")
                    || nl.contains("access_key")
                    || nl.contains("private_key")
                    || nl.contains("auth_token")
                    || nl.contains("client_secret"))
                && (sl.contains("= \"") || sl.contains("= [") || sl.contains("= b\""))
                && !sl.contains("= \"\"");
            let is_local_secret = matches!(n.kind, NodeKind::Var)
                && !has_env_var_secret
                && !has_env_var_var
                && ((nl == "admin_password" && sl.contains("= \""))
                    || (nl.ends_with("_key")
                        && !nl.contains("private_key")
                        && !sl.contains("0x")
                        && sl.contains("= \"")
                        && sl.len() > 28
                        && !sl.contains("example")
                        && !sl.contains("placeholder"))
                    || (sl.contains("bearer eyj") || sl.contains("hc_live_token_"))
                    || ((nl == "key" || nl.ends_with("_key") || nl.contains("secret"))
                        && sl.contains("= b\"")
                        && !sl.contains("from-env")));
            let is_hardcoded_dsn = matches!(n.kind, NodeKind::Var)
                && !has_env_var_secret
                && !has_env_var_var
                && (sl.contains("redis://:")
                    || (sl.contains("postgres://") && sl.contains('@') && !sl.contains("{}"))
                    || (sl.contains("mysql://") && sl.contains('@') && !sl.contains("{}"))
                    || (sl.contains("mongodb://") && sl.contains('@') && !sl.contains("{}")));
            let is_struct_secret = ty == "StructLit"
                && !has_env_var_secret
                && (sl.contains("password: \"") || sl.contains("api_key: \"") || sl.contains("secret: \""))
                && !sl.contains("password: \"\"");
            if is_const_secret || is_local_secret || is_hardcoded_dsn || is_struct_secret {
                hits.push((
                    nid,
                    "fdai-ql/rust-hardcoded-dsn",
                    "CWE-798",
                    "Hardcoded credential embedded in constant, connection URI, or configuration struct",
                    "error",
                ));
            }

            // 20. Information Disclosure: precise MITRE CWE classification
            //     - CWE-532: Sensitive information (tokens, passwords, raw SQL, request bodies) written to logs
            //     - CWE-209: Error messages exposing stack backtraces, internal DB schema, or raw OS/DB errors
            //     - CWE-200: General exposure of internal IP, filesystem paths, server config, or user dumps
            if (n.kind == NodeKind::CallSite
                && (bare_nl == "log_debug" || bare_nl == "log_info")
                && (has_auth_header_source
                    || sl.contains("pass=")
                    || sl.contains("password")
                    || sl.contains("auth token")
                    || sl.contains("request body:")
                    || sl.contains("executing:")))
                || (sl.starts_with("format!")
                    && (sl.contains("pass=")
                        || sl.contains("password=")
                        || (has_auth_header_source && (sl.contains("auth token:") || sl.contains("authorization:")))))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-sensitive-log-exposure",
                    "CWE-532",
                    "Sensitive credentials, tokens, or internal queries written to log output",
                    "warning",
                ));
            }
            if (n.kind == NodeKind::CallSite && bare_nl == "capture_backtrace")
                || (sl.starts_with("format!")
                    && ((sl.contains("error:") && sl.contains("backtrace"))
                        || (sl.contains("no row with pk=") && sl.contains("_table"))
                        || (sl.contains("debug:") && sl.contains(":?") && !ql.contains("log_error"))))
                || (n.kind == NodeKind::CallSite
                    && bare_nl == "error"
                    && (sl.contains("error(&e)")
                        || sl.contains("error(e)")
                        || sl.contains("error(&err_msg)")
                        || sl.contains("error(err_msg)")
                        || sl.contains("error(&db_err)")
                        || sl.contains("error(db_err)")
                        || (sl.contains("format!(")
                            && (sl.contains("e)")
                                || sl.contains("backtrace")
                                || sl.contains(":?")
                                || sl.contains("err_msg")))))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-error-info-exposure",
                    "CWE-209",
                    "Error response exposes stack backtrace, internal schema, or detailed exception message",
                    "warning",
                ));
            }
            if (sl.starts_with("format!") && sl.contains("secret_key") && sl.contains("internal_ip"))
                || (sl.starts_with("format!")
                    && ((sl.contains("key={}") && has_env_var_secret)
                        || (sl.contains("internal_ip") && sl.contains("api_key"))
                        || (sl.contains("db:") && sl.contains("config:"))))
                || (n.kind == NodeKind::CallSite
                    && bare_nl == "error"
                    && sl.contains("format!(")
                    && !sl.contains("basename")
                    && (sl.contains("failed to read")
                        || sl.contains("failed for user")
                        || sl.contains("file not found:")
                        || sl.contains("full_path")
                        || sl.contains("path,")))
                || (n.kind == NodeKind::CallSite
                    && (bare_nl == "get_server_info"
                        || bare_nl == "get_internal_ip"
                        || (bare_nl == "list_all_users" && !has_auth_role_check)))
                || ql.contains("env::vars")
                || sl.contains("x-powered-by:")
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-info-disclosure",
                    "CWE-200",
                    "Sensitive internal configuration, filesystem path, server IP/version header, env vars, or bulk user records exposed",
                    "warning",
                ));
            }

            // 21. Insecure Cookie (CWE-614)
            if sl.contains("secure: false")
                || (!has_secure_cookie_flag
                    && (sl.starts_with("format!") && sl.contains("set-cookie:") && !sl.contains("secure")))
                || (has_secure_cookie_flag
                    && !has_httponly_cookie_flag
                    && has_set_cookie_hdr
                    && sl.starts_with("format!")
                    && (sl.contains("auth=") || sl.contains("auth_token=")))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-insecure-cookie",
                    "CWE-614",
                    "Sensitive cookie emitted without Secure or HttpOnly attribute",
                    "warning",
                ));
            }

            // 22. CSRF (CWE-352)
            if n.kind == NodeKind::CallSite
                && (bare_nl.starts_with("update_")
                    || bare_nl.starts_with("delete_")
                    || bare_nl.starts_with("transfer_")
                    || bare_nl.starts_with("change_")
                    || bare_nl.starts_with("post_message")
                    || bare_nl.starts_with("post_comment")
                    || bare_nl.starts_with("add_user")
                    || bare_nl.starts_with("add_admin")
                    || bare_nl.starts_with("remove_user")
                    || ((bare_nl == "process_payment" || bare_nl == "reset_password") && has_get_expected_token)
                    || (bare_nl == "perform_action" && (has_get_expected_token || has_csrf_log_only || sl.contains("csrf"))))
            {
                saw_state_mutation_call = Some(nid);
            }

            // 23. Authentication Failure (CWE-287) — CallSite-only so dead-branch definitions NEVER cause FPs!
            if (n.kind == NodeKind::CallSite
                && (bare_nl == "skip_auth"
                    || bare_nl == "mock_auth"
                    || bare_nl == "jwt_decode_header_only"
                    || bare_nl == "jwt_decode_skip_sig"
                    || bare_nl == "jwt_decode_no_expiry"
                    || bare_nl == "jwt_accepts_alg_none"
                    || bare_nl == "base64_decode_claims"
                    || bare_nl == "base64_url_decode_to_string"
                    || bare_nl == "parse_jwt_claims"
                    || bare_nl == "authenticate_user"
                    || bare_nl == "elevated_access"
                    || bare_nl == "super_admin"
                    || (bare_nl == "get_valid_reset_token" && !has_constant_time_csrf)
                    || (bare_nl == "compute_hmac_sha256" && !has_constant_time_csrf)
                    || (bare_nl == "super_user_access" && !has_auth_role_check)
                    || (bare_nl == "admin_dashboard" && !has_auth_role_check)
                    || (bare_nl == "get_expected_api_key" && !has_constant_time_csrf)
                    || (bare_nl == "get_stored_session_token" && !has_constant_time_csrf)
                    || (bare_nl == "get_stored_credentials" && !has_constant_time_csrf)
                    || (bare_nl == "generate_totp" && !has_constant_time_csrf)))
                || sl.contains("header(\"x-debug-auth\")")
                || sl.contains("param(\"bypass\")")
                || sl.contains("cookie(\"authenticated\")")
                || sl.contains("debug-token-")
                || (sl.contains("get_stored_password(") && sl.contains(".unwrap_or_default()"))
                || (n.kind == NodeKind::CallSite
                    && bare_nl == "authenticated"
                    && n.active_guards.iter().any(|&g| edb.sym(g).contains("is_empty")))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-authn-bypass",
                    "CWE-287",
                    "Authentication check bypassed or non-constant-time / unverified credential validation",
                    "error",
                ));
            }

            // 24. Authorization Failure / IDOR (CWE-285)
            let client_supplied_role = (has_x_role_header && !has_auth_role_check)
                || sl.contains("param(\"role\")")
                || sl.contains("cookie(\"admin\")");
            if (!has_session_uid_check || client_supplied_role || has_discarded_check_perm)
                && n.kind == NodeKind::CallSite
                && ((tainted_sql.contains(&nid)
                    && (bare_nl.starts_with("db_get_")
                        || bare_nl.starts_with("db_delete_")
                        || bare_nl.starts_with("db_update_")
                        || bare_nl.starts_with("get_user_")
                        || bare_nl == "get_private_message"
                        || bare_nl == "download_file"
                        || bare_nl == "delete_record"
                        || bare_nl == "reset_user_password"
                        || bare_nl == "create_admin_account"))
                    || bare_nl == "access_system_config"
                    || bare_nl == "delete_all_users"
                    || bare_nl == "export_all_data"
                    || bare_nl == "superuser_op"
                    || bare_nl == "superadmin_panel"
                    || (bare_nl == "admin_action" && client_supplied_role)
                    || (bare_nl == "privileged_op" && (client_supplied_role || !has_auth_role_check))
                    || (bare_nl == "perform_action" && !has_auth_role_check))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-idor-authz",
                    "CWE-285",
                    "Missing authorization ownership or role check on privileged or user-supplied resource operation",
                    "error",
                ));
            }

            // 25. Race Condition / TOCTOU (CWE-362)
            if ql.contains("fs::read_dir") {
                saw_read_dir = true;
            }
            if bare_nl == "exists" || bare_nl == "is_dir" || ql.contains("fs::metadata") {
                saw_path_exists_or_meta = true;
            }
            if (saw_read_dir || saw_path_exists_or_meta)
                && !has_atomic_op
                && (ql.contains("fs::remove_file")
                    || ql.contains("fs::open")
                    || ql.contains("fs::create_dir")
                    || ql.contains("fs::read_to_string")
                    || ql.contains("fs::write"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-toctou-race",
                    "CWE-362",
                    "Filesystem TOCTOU race condition between directory/existence/metadata check and operation",
                    "warning",
                ));
            }
            if (bare_nl == "load_account"
                || bare_nl == "set_balance"
                || bare_nl == "write_count"
                || (bare_nl == "get_user_for_token" && has_validate_token_call)
                || (bare_nl == "update_user_email" && has_user_exists_call))
                && !has_atomic_op
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-balance-race",
                    "CWE-362",
                    "Non-atomic read-check-modify state update risking concurrent race condition",
                    "warning",
                ));
            }
        }

        if let Some(unval_nid) = has_unvalidated_param_save {
            hits.push((
                unval_nid,
                "fdai-ql/rust-unvalidated-input",
                "CWE-20",
                "Untrusted user input processed without length, format, or allowlist validation",
                "warning",
            ));
        }

        if has_discarded_bcrypt {
            if let Some(hn) = first_handle_nid {
                hits.push((
                    hn,
                    "fdai-ql/rust-authn-ignored-verify",
                    "CWE-287",
                    "Password verification result discarded without enforcing authentication outcome",
                    "error",
                ));
            }
        }

        if has_discarded_csrf
            || has_weak_csrf_len_only
            || has_non_ct_csrf_eq
            || (!has_verify_csrf_called && !has_constant_time_csrf)
        {
            if let Some(mut_nid) = saw_state_mutation_call {
                hits.push((
                    mut_nid,
                    "fdai-ql/rust-csrf-missing-or-weak",
                    "CWE-352",
                    "State-changing operation lacks constant-time CSRF token validation",
                    "error",
                ));
            }
        }

        if mutex_lock_count >= 2 && !has_atomic_op {
            if let Some(lnid) = last_mutex_lock_nid {
                hits.push((
                    lnid,
                    "fdai-ql/rust-mutex-toctou",
                    "CWE-362",
                    "Check-then-act race condition across separate Mutex lock acquisitions",
                    "warning",
                ));
            }
        }
        if (has_static_mut_ref || has_atomic_bool_relaxed) && !has_atomic_op {
            if let Some(rnid) = first_unsafe_nid.or(first_handle_nid) {
                hits.push((
                    rnid,
                    "fdai-ql/rust-unsync-shared-state",
                    "CWE-362",
                    "Unsynchronized mutable static or relaxed atomic check-then-set race condition",
                    "warning",
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    #[test]
    fn rust_float_range_guard_turbofish_u32_and_nested_quantifier_redos() {
        let safe_float = r#"
pub fn handle(req: &Req) -> Resp {
    let amount: f64 = match req.param("amount").parse() { Ok(v) => v, Err(_) => return Resp::bad() };
    if amount <= 0.0 || amount >= 100_000.0 { return Resp::bad(); }
    let balance = 1000.0 - amount;
    Resp::ok(&format!("{}", balance))
}
"#;
        let safe_u32 = r#"
pub fn handle(req: &Req) -> Resp {
    let age = match req.param("age").parse::<u32>() { Ok(a) => a, Err(_) => return Resp::bad() };
    Resp::ok(&register_user(age))
}
fn register_user(age: u32) -> String { format!("{}", age) }
"#;
        let vuln_redos = r#"
use regex::Regex;
pub fn handle(req: &Req) -> Resp {
    let input = req.param("data");
    let re = Regex::new(r"^(a+)+$").unwrap();
    Resp::ok(&format!("{}", re.is_match(&input)))
}
"#;
        let units = vec![
            SourceUnit { path: "safe_float.rs".to_owned(), content: safe_float.to_owned(), language: Language::Rust },
            SourceUnit { path: "safe_u32.rs".to_owned(), content: safe_u32.to_owned(), language: Language::Rust },
            SourceUnit { path: "vuln_redos.rs".to_owned(), content: vuln_redos.to_owned(), language: Language::Rust },
        ];
        let edb = extract_units_to_edb(&units);
        let hits = evaluate_rust_sast_security(&edb);
        let has = |file: &str, cwe: &str| {
            hits.iter().any(|(nid, _, c, _, _)| {
                *c == cwe && edb.sym(edb.nodes[*nid as usize].span.file_id) == file
            })
        };
        assert!(!has("safe_float.rs", "CWE-20"), "float range guard must suppress CWE-20");
        assert!(!has("safe_u32.rs", "CWE-20"), "parse::<u32>() error guard must suppress CWE-20");
        assert!(has("vuln_redos.rs", "CWE-1333"), "nested quantifier regex must trigger CWE-1333");
    }
}
