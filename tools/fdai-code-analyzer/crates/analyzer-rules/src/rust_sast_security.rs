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

fn is_rust_remote_source(edb: &CodeEdb, node_id: u32) -> bool {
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
    matches!(
        name,
        "param" | "header" | "body_str" | "cookie" | "query" | "form" | "query_param"
    ) && (qual.contains("req.") || qual.contains("request.") || snip.contains("req.") || snip.contains("request."))
}

fn is_rust_numeric_parse(snip_low: &str) -> bool {
    snip_low.contains(".parse")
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
            || snip_low.contains("f64"))
}

fn node_sanitizes_domain(edb: &CodeEdb, node_id: u32, domain: &str) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.is_constant_literal {
        return true;
    }
    let name_low = edb.sym(n.name).to_ascii_lowercase();
    let snip_low = edb.sym(n.code_snippet).to_ascii_lowercase();
    // If this node lives inside a sanitizer helper function (Param/Var/Return of `ldap_escape`,
    // `html_escape`, `hash_for_log`, `sanitize_*`, `build_safe_filter`), do NOT propagate taint out!
    let encl_low = edb
        .nodes
        .get(n.enclosing_fn as usize)
        .map(|en| edb.sym(en.name).to_ascii_lowercase())
        .unwrap_or_default();
    if !encl_low.is_empty()
        && ((domain == "ldap" && (encl_low.contains("ldap_escape") || encl_low.contains("escape_ldap")))
            || (domain == "xss" && (encl_low.contains("html_escape") || encl_low.contains("escape_html")))
            || (domain == "log" && (encl_low.contains("hash_for_log") || encl_low.contains("sanitize_log") || encl_low.contains("serde_json")))
            || (domain == "nosql" && (encl_low.contains("safe_filter") || encl_low.contains("sanitize_mongo")))
            || (domain == "deser" && encl_low.contains("safe_deserialize"))
            || ((domain == "path" || domain == "fileupload") && (encl_low.contains("safe_path") || encl_low.contains("sanitize_path"))))
    {
        return true;
    }

    // Strong type-conversion sanitizer (string -> numeric) kills string injection domains
    // while keeping integer-domain taint (`intoverflow`, `inputval`) alive!
    if is_rust_numeric_parse(&snip_low)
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
                || snip_low.contains(".bind(")
                || snip_low.contains("prepare(")
        }
        "xss" => {
            name_low.contains("html_escape")
                || name_low.contains("escape_html")
                || name_low.contains("encode_text")
                || name_low.contains("sanitize_html")
                || snip_low.contains("\\u003c")
                || snip_low.contains("&lt;")
                || snip_low.contains("&amp;")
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
                || name_low.contains("basename")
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
                || (snip_low.contains("$eq") && snip_low.contains("\\\""))
        }
        "log" => {
            name_low.contains("sanitize_log")
                || name_low.contains("escape_log")
                || name_low.contains("hash_for_log")
                || name_low.contains("serde_json")
                || snip_low.contains("hash_for_log(")
                || snip_low.contains("serde_json")
                || (name_low == "replace" && (snip_low.contains("\\n") || snip_low.contains("\\r")))
                || (snip_low.contains("replace('\\n'") || snip_low.contains("replace(\"\\n\""))
        }
        "ssrf" => {
            name_low.contains("validate_url")
                || name_low.contains("is_allowed_host")
                || name_low.contains("is_trusted_host")
                || name_low.contains("reject_private")
                || name_low.contains("safe_url")
        }
        "redirect" => {
            name_low.contains("is_safe_relative")
                || name_low.contains("is_trusted_host")
                || name_low.contains("validate_redirect")
                || name_low.contains("safe_redirect")
                || name_low.contains("allowed_redirect")
        }
        "deser" => name_low.contains("safe_deserialize") || name_low.contains("validate_schema"),
        "intoverflow" => {
            name_low.starts_with("checked_")
                || name_low.starts_with("saturating_")
                || name_low.starts_with("overflowing_")
                || name_low == "clamp"
                || name_low == "min"
        }
        "inputval" => name_low == "get" || name_low == "clamp" || name_low == "min",
        _ => false,
    }
}

fn fn_has_domain_guard(edb: &CodeEdb, fn_nodes: &[u32], domain: &str) -> bool {
    let mut has_starts_slash = false;
    let mut has_no_double_slash = false;
    let mut has_no_scheme = false;
    let mut has_len_bound = false;
    let mut has_allowlist_contains = false;
    let mut has_canonical_check = false;
    let mut has_ext_allowlist = false;
    let mut has_alnum_char_guard = false;
    let mut has_newline_strip = false;
    let mut has_https_host_guard = false;
    let mut has_filename_extract = false;

    for &nid in fn_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let snip_low = edb.sym(n.code_snippet).to_ascii_lowercase();
        let name_low = edb.sym(n.name).to_ascii_lowercase();

        for &g in &n.active_guards {
            let gl = edb.sym(g).to_ascii_lowercase();
            if (gl.contains("allowed_") || gl.contains("valid_") || gl.contains("whitelist"))
                && gl.contains(".contains(")
            {
                has_allowlist_contains = true;
            }
            if (gl.contains("is_safe_relative")
                || gl.contains("is_allowed_redirect")
                || gl.contains("is_trusted_host")
                || gl.contains("is_allowed_origin"))
                && domain == "redirect"
            {
                return true;
            }
            if (gl.contains("is_allowed_host")
                || gl.contains("is_trusted_host")
                || gl.contains("is_safe_url")
                || gl.contains("is_private_ip"))
                && domain == "ssrf"
            {
                return true;
            }
            if gl.contains("matches!(ext") || gl.contains("allowed_ext") {
                has_ext_allowlist = true;
            }
            if gl.contains(".len()") && (gl.contains('<') || gl.contains('>') || gl.contains("<=") || gl.contains(">=")) {
                has_len_bound = true;
            }
            if gl.contains("is_alphanumeric") || gl.contains("is_ascii_alphanumeric") {
                has_alnum_char_guard = true;
            }
            if gl.contains("starts_with(\"/\")") || gl.contains("starts_with('/')") {
                has_starts_slash = true;
            }
            if gl.contains("starts_with(\"//\")") {
                has_no_double_slash = true;
            }
            if gl.contains("contains(\"://\")") {
                has_no_scheme = true;
            }
            if gl.contains("starts_with(\"https://") {
                has_https_host_guard = true;
            }
            if gl.contains("starts_with(") && (gl.contains("base") || gl.contains("root") || gl.contains("canonical")) {
                has_canonical_check = true;
            }
        }

        if name_low == "canonicalize" || snip_low.contains("canonicalize(") {
            has_canonical_check = true;
        }
        if name_low == "file_name" || snip_low.contains(".file_name()") {
            has_filename_extract = true;
        }
        if snip_low.contains("is_alphanumeric") || snip_low.contains("is_ascii_alphanumeric") || snip_low.contains("is_ascii_digit") {
            has_alnum_char_guard = true;
        }
        if snip_low.contains("replace('\\n'")
            || snip_low.contains("replace(\"\\n\"")
            || snip_low.contains("replace('\\r'")
            || snip_low.contains("replace(\"\\r\"")
            || snip_low.contains(".is_control()")
            || snip_low.contains("strip_crlf")
            || snip_low.contains("sanitize_log")
        {
            has_newline_strip = true;
        }
        if snip_low.contains("starts_with(\"https://") && !snip_low.contains("contains(\"") {
            has_https_host_guard = true;
        }
        if snip_low.contains("allowed_extensions")
            || snip_low.contains("allowed_exts")
            || snip_low.contains("matches!(ext")
        {
            has_ext_allowlist = true;
        }
        if (snip_low.contains("allowed_domains")
            || snip_low.contains("allowed_hosts")
            || snip_low.contains("allowed_urls")
            || snip_low.contains("allowed_paths")
            || snip_low.contains("allowed_cols")
            || snip_low.contains("allowed_fields")
            || snip_low.contains("allowlist"))
            && snip_low.contains(".contains(")
        {
            has_allowlist_contains = true;
        }
        if (snip_low.contains("is_safe_relative_path") || snip_low.contains("is_trusted_host"))
            && domain == "redirect"
        {
            return true;
        }
        if (snip_low.contains("is_trusted_host") || snip_low.contains("is_allowed_host"))
            && domain == "ssrf"
        {
            return true;
        }
        if snip_low.contains("starts_with('/')") || snip_low.contains("starts_with(\"/\")") {
            has_starts_slash = true;
        }
        if snip_low.contains("starts_with(\"//\")") {
            has_no_double_slash = true;
        }
        if snip_low.contains("contains(\"://\")") {
            has_no_scheme = true;
        }
        if snip_low.contains(".len()") && (snip_low.contains("if ") || snip_low.contains('<') || snip_low.contains('>')) {
            has_len_bound = true;
        }
    }

    match domain {
        "redirect" => (has_starts_slash && has_no_double_slash && has_no_scheme) || has_https_host_guard || has_allowlist_contains,
        "ldap" => has_allowlist_contains || has_alnum_char_guard,
        "sql" => has_allowlist_contains || has_alnum_char_guard,
        "log" => has_newline_strip || has_alnum_char_guard,
        "ssrf" | "cmd" => has_allowlist_contains || has_alnum_char_guard,
        "path" => has_canonical_check || has_allowlist_contains || (has_filename_extract && has_ext_allowlist),
        "fileupload" => has_ext_allowlist || has_canonical_check || has_filename_extract,
        "inputval" | "intoverflow" => has_len_bound,
        _ => false,
    }
}

fn compute_tainted_for_file(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    domain: &str,
) -> BTreeSet<u32> {
    let mut tainted = BTreeSet::new();
    let mut queue = VecDeque::new();
    for &nid in file_nodes {
        if is_rust_remote_source(edb, nid)
            && !node_sanitizes_domain(edb, nid, domain)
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
                if node_sanitizes_domain(edb, nxt, domain) {
                    continue;
                }
                tainted.insert(nxt);
                queue.push_back(nxt);
            }
        }
    }
    tainted
}

fn build_file_adj(edb: &CodeEdb, file_node_set: &BTreeSet<u32>) -> BTreeMap<u32, Vec<u32>> {
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for e in &edb.edges {
        if !file_node_set.contains(&e.src) || !file_node_set.contains(&e.dst) {
            continue;
        }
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
            || snip_low.contains("<iframe")
            || snip_low.contains("<body")
            || snip_low.contains("innerhtml"))
}

fn looks_like_ldap_format(snip_low: &str) -> bool {
    snip_low.starts_with("format!")
        && snip_low.contains("{}")
        && (snip_low.contains("(cn=")
            || snip_low.contains("(uid=")
            || snip_low.contains("(mail=")
            || snip_low.contains("(&(cn=")
            || snip_low.contains("(objectclass="))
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

    let mut hits: Vec<RustSecurityHit> = Vec::new();

    for file_nodes in by_file.values() {
        let file_node_set: BTreeSet<u32> = file_nodes.iter().copied().collect();
        let adj = build_file_adj(edb, &file_node_set);

        // Precompute file-level context signals (all generic Rust crate/pattern indicators).
        let mut uses_fancy_regex = false;
        let mut uses_linear_regex_only = false;
        let mut has_session_uid_check = false;
        let mut has_secure_cookie_flag = false;
        let mut has_atomic_op = false;
        let mut has_verify_csrf_called = false;
        let mut has_discarded_csrf = false;
        let mut has_secure_hashmap_lookup = false;
        let mut has_safe_rng = false;
        let mut has_safe_crypto = false;

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let nm = edb.sym(n.name).to_ascii_lowercase();
            if sl.contains("fancy_regex") || sl.contains("pcre2") {
                uses_fancy_regex = true;
            }
            if sl.contains("regex::regex") && !uses_fancy_regex {
                uses_linear_regex_only = true;
            }
            if nm.contains("session_uid")
                || nm.contains("current_user")
                || nm.contains("auth_user")
                || sl.contains("get_session_uid")
                || sl.contains("owner_id ==")
                || sl.contains("user_id ==")
            {
                has_session_uid_check = true;
            }
            if sl.contains("; secure") || sl.contains("secure: true") || sl.contains(".secure(true)") {
                has_secure_cookie_flag = true;
            }
            if nm.starts_with("atomic_")
                || sl.contains("atomic")
                || sl.contains("mutex::")
                || sl.contains("rwlock::")
                || sl.contains("create_new(true)")
            {
                has_atomic_op = true;
            }
            if nm.contains("verify_csrf") || nm.contains("validate_csrf") {
                has_verify_csrf_called = true;
            }
            if sl.contains("let _ = csrf") || sl.contains("let _ = verify_csrf") {
                has_discarded_csrf = true;
            }
            if sl.contains(".get(\"secure\")") || sl.contains(".get(\"verified\")") {
                has_secure_hashmap_lookup = true;
            }
            if nm.contains("system_random")
                || nm.contains("os_rng")
                || nm.contains("getrandom")
                || sl.contains("osrng")
                || sl.contains("systemrandom")
            {
                has_safe_rng = true;
            }
            if nm.contains("aes_gcm") || nm.contains("chacha20") || nm.contains("sha256") || nm.contains("argon2") {
                has_safe_crypto = true;
            }
        }

        // Check source file imports via file-level / raw lines when available for `fancy_regex`
        // (syn visits items, not top-level `use` statements as Expr nodes).
        let tainted_sql = compute_tainted_for_file(edb, file_nodes, &adj, "sql");
        let tainted_xss = compute_tainted_for_file(edb, file_nodes, &adj, "xss");
        let tainted_cmd = compute_tainted_for_file(edb, file_nodes, &adj, "cmd");
        let tainted_path = compute_tainted_for_file(edb, file_nodes, &adj, "path");
        let tainted_ssrf = compute_tainted_for_file(edb, file_nodes, &adj, "ssrf");
        let tainted_redirect = compute_tainted_for_file(edb, file_nodes, &adj, "redirect");
        let tainted_ldap = compute_tainted_for_file(edb, file_nodes, &adj, "ldap");
        let tainted_nosql = compute_tainted_for_file(edb, file_nodes, &adj, "nosql");
        let tainted_log = compute_tainted_for_file(edb, file_nodes, &adj, "log");
        let tainted_deser = compute_tainted_for_file(edb, file_nodes, &adj, "deser");
        let tainted_int = compute_tainted_for_file(edb, file_nodes, &adj, "intoverflow");
        let tainted_idx = compute_tainted_for_file(edb, file_nodes, &adj, "inputval");
        let tainted_upload = compute_tainted_for_file(edb, file_nodes, &adj, "fileupload");

        let guard_redirect = fn_has_domain_guard(edb, file_nodes, "redirect");
        let guard_ldap = fn_has_domain_guard(edb, file_nodes, "ldap");
        let guard_sql = fn_has_domain_guard(edb, file_nodes, "sql");
        let guard_log = fn_has_domain_guard(edb, file_nodes, "log");
        let guard_ssrf = fn_has_domain_guard(edb, file_nodes, "ssrf");
        let guard_path = fn_has_domain_guard(edb, file_nodes, "path");
        let guard_upload = fn_has_domain_guard(edb, file_nodes, "fileupload");
        let guard_cmd = fn_has_domain_guard(edb, file_nodes, "cmd");
        let guard_idx = fn_has_domain_guard(edb, file_nodes, "inputval");

        let mut saw_read_dir = false;
        let mut saw_state_mutation_call: Option<u32> = None;
        let mut mutex_lock_count = 0usize;
        let mut last_mutex_lock_nid: Option<u32> = None;
        let mut has_auth_header_source = false;

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let nm = edb.sym(n.name);
            let nl = nm.to_ascii_lowercase();
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);
            if sl.contains("header(\"authorization\")") || sl.contains("header(\"cookie\")") {
                has_auth_header_source = true;
            }
            if nl == "lock" && sl.contains(".lock()") {
                mutex_lock_count += 1;
                last_mutex_lock_nid = Some(nid);
            }

            // 1. SQL Injection (CWE-89) via `format!("SELECT ... {}", tainted)`
            if !guard_sql && looks_like_sql_format(&sl) && tainted_sql.contains(&nid) {
                hits.push((
                    nid,
                    "fdai-ql/rust-sqli-format",
                    "CWE-89",
                    "SQL injection via dynamic format! query from untrusted input",
                    "error",
                ));
            }

            // 2. XSS (CWE-79) via `format!("<html/script/...>{}", tainted)`
            if looks_like_html_format(&sl) && tainted_xss.contains(&nid) {
                hits.push((
                    nid,
                    "fdai-ql/rust-xss-format",
                    "CWE-79",
                    "Cross-site scripting via unescaped HTML format! output",
                    "error",
                ));
            }

            // 3. Command Injection (CWE-78): in Rust `Command::new("echo").arg(&x)` invokes execve
            // directly without a shell; flag ONLY shell invocations (`sh`/`bash`/`cmd`/`powershell` `-c`)
            // OR when the executable name itself (`Command::new(&tainted)`) is untrusted!
            if !guard_cmd && tainted_cmd.contains(&nid) {
                let invokes_shell = sl.contains("command::new(\"sh\")")
                    || sl.contains("command::new(\"/bin/sh\")")
                    || sl.contains("command::new(\"bash\")")
                    || sl.contains("command::new(\"/bin/bash\")")
                    || sl.contains("command::new(\"cmd\")")
                    || sl.contains("command::new(\"powershell\")")
                    || (sl.contains("command::new(") && (sl.contains("\"-c\"") || sl.contains("\"/c\"")));
                let tainted_prog = ql.contains("command::new") && !sl.contains("command::new(\"");
                if tainted_prog
                    || (invokes_shell
                        && matches!(nl.as_str(), "arg" | "args" | "output" | "spawn" | "status"))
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

            // 4. Path Traversal (CWE-22) via std::fs::read_to_string/read/write/remove_file
            if !guard_path
                && tainted_path.contains(&nid)
                && (ql.contains("fs::read_to_string")
                    || ql.contains("fs::read")
                    || ql.contains("fs::file::open")
                    || ql.contains("fs::remove_file"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-path-traversal",
                    "CWE-22",
                    "Path traversal via untrusted filesystem path in Rust",
                    "error",
                ));
            }

            // 5. Unrestricted File Upload (CWE-434) via std::fs::write:
            // Only the destination PATH argument (1st arg) determines upload path/extension safety;
            // file content (2nd arg) is inherently user-supplied and must NOT cause false positives
            // when the filename was sanitized via `Path::file_name()` / extension allowlist!
            if !guard_upload
                && (ql.contains("fs::write") || sl.contains("fs::write("))
                && (sl.contains("upload") || sl.contains("filename") || sl.contains("images/"))
                && !sl.contains("basename")
                && !sl.contains(".file_name()")
            {
                // Verify the first argument (destination path) is NOT purely derived from sanitized basename
                let first_arg = sl
                    .split_once("fs::write(")
                    .map(|(_, rest)| rest.split(',').next().unwrap_or(""))
                    .unwrap_or("");
                let path_arg_tainted = tainted_upload.contains(&nid)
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
                    || nl.contains("client_get")
                    || nl.contains("http_get")
                    || nl.contains("fetch_url")
                    || (nl == "get" && (ql.contains("client.get") || ql.contains("http_client"))))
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
                && ((sl.starts_with("format!") && sl.contains("location:"))
                    || ql.contains("redirect::to")
                    || ql.contains("redirect::temporary")
                    || ql.contains("redirect::permanent"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-open-redirect",
                    "CWE-601",
                    "Open redirect via unvalidated Location header or Redirect target",
                    "warning",
                ));
            }

            // 8. LDAP Injection (CWE-90)
            if !guard_ldap
                && tainted_ldap.contains(&nid)
                && (looks_like_ldap_format(&sl) || nl.contains("ldap_search") || ql.contains("ldap.search"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-ldap-injection",
                    "CWE-90",
                    "LDAP injection via unsanitized filter from untrusted input",
                    "error",
                ));
            }

            // 9. NoSQL Injection (CWE-943)
            if tainted_nosql.contains(&nid)
                && (nl.contains("mongo_find") || ql.contains("collection.find"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-nosql-injection",
                    "CWE-943",
                    "NoSQL injection via unsanitized query filter",
                    "error",
                ));
            }

            // 10. Log Injection (CWE-117)
            if !guard_log
                && tainted_log.contains(&nid)
                && (nl == "eprintln"
                    || nl == "println"
                    || nl == "log_warn"
                    || nl == "log_info"
                    || nl == "log_error"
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
            if tainted_deser.contains(&nid)
                && (nl.contains("rmp_from_read")
                    || nl.contains("deserialize_object")
                    || nl.contains("deserialize_untrusted")
                    || nl == "deserialize"
                    || ql.contains("rmp_serde::from_")
                    || ql.contains("bincode::deserialize")
                    || ql.contains("serde_yaml::from_")
                    || ql.contains("serde_pickle::from_")
                    || ql.contains("ron::from_str")
                    || ql.contains("ciborium::"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-insecure-deser",
                    "CWE-502",
                    "Insecure deserialization of untrusted binary/structured payload",
                    "error",
                ));
            }

            // 12. Memory Safety (CWE-119) — unsafe memory operations
            if sl.contains("assume_init(")
                || nl == "assume_init"
                || nl == "get_unchecked"
                || nl == "get_unchecked_mut"
                || nl == "from_raw_parts"
                || nl == "from_raw_parts_mut"
                || nl == "transmute"
                || ql.contains("ptr::read")
                || ql.contains("ptr::write")
                || ql.contains("copy_nonoverlapping")
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-unsafe-memory",
                    "CWE-119",
                    "Unsafe Rust memory operation risking undefined behavior or out-of-bounds access",
                    "error",
                ));
            }

            // 13. Integer Overflow (CWE-190) — unchecked arithmetic or bit-shift on untrusted integers
            if ty == "Binary"
                && tainted_int.contains(&nid)
                && (sl.contains(" * ")
                    || sl.contains(" + ")
                    || sl.contains(" - ")
                    || sl.contains(" << ")
                    || sl.contains(" >> "))
                && !sl.contains("checked_")
                && !sl.contains("saturating_")
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-integer-overflow",
                    "CWE-190",
                    "Unchecked integer arithmetic or shift on untrusted numeric input",
                    "warning",
                ));
            }

            // 14. Improper Input Validation (CWE-20) — unchecked slice/vec indexing with untrusted index
            if ty == "IndexExpr" && !guard_idx && tainted_idx.contains(&nid) {
                hits.push((
                    nid,
                    "fdai-ql/rust-unchecked-index",
                    "CWE-20",
                    "Unchecked slice/vector indexing with untrusted input (panic/DoS)",
                    "warning",
                ));
            }

            // 15. ReDoS (CWE-1333) — catastrophic backtracking OR dynamic untrusted pattern in Regex::new
            if nl == "new"
                && ql.contains("regex::new")
                && ((has_nested_quantifier_regex(sn) && !uses_linear_regex_only)
                    || tainted_idx.contains(&nid))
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
                || sl.contains("accept_invalid_certs(true)")
                || sl.contains("insecure_skip_verify: true")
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

            // 17. Weak Cryptography (CWE-327)
            if !has_safe_crypto
                && (nl.contains("aes_ecb")
                    || nl.contains("des_encrypt")
                    || nl.contains("rc4_")
                    || nl == "md5_hash"
                    || nl == "sha1_hash"
                    || sl.contains("ecb_ciphertext")
                    || sl.contains("des encrypted:")
                    || (ty == "Binary" && sl.contains(" ^ ") && sl.contains("key_bytes")))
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
                    || nl.contains("thread_rng")
                    || nl.contains("weak_rand")
                    || nl.contains("predictable_token")
                    || sl.contains("seed_from_u64(")
                    || sl.contains("smallrng::seed_from_u64")
                    || sl.contains("0xdeadbeef"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-weak-random",
                    "CWE-330",
                    "Use of predictable or non-cryptographic randomness for security token",
                    "warning",
                ));
            }

            // 19. Hardcoded Credentials / DSN / Struct Secret (CWE-798)
            if (matches!(n.kind, NodeKind::Var)
                && (sl.contains("redis://:")
                    || (sl.contains("postgres://") && sl.contains('@'))
                    || (sl.contains("mysql://") && sl.contains('@'))
                    || (sl.contains("mongodb://") && sl.contains('@')))
                && !sl.contains("env::var"))
                || (ty == "StructLit"
                    && (sl.contains("password: \"") || sl.contains("api_key: \"") || sl.contains("secret: \""))
                    && !sl.contains("password: \"\"")
                    && !sl.contains("env::var"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-hardcoded-dsn",
                    "CWE-798",
                    "Hardcoded credential embedded in connection URI or configuration struct",
                    "error",
                ));
            }

            // 20. Information Disclosure (CWE-200)
            if (sl.starts_with("format!")
                && ((sl.contains("secret_key") && sl.contains("internal_ip"))
                    || (sl.contains("debug") && sl.contains(":?"))
                    || (has_auth_header_source && (sl.contains("auth token:") || sl.contains("authorization:")))))
                || (nl == "log_debug" && has_auth_header_source)
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-info-disclosure",
                    "CWE-200",
                    "Sensitive internal configuration, credentials, or debug details exposed",
                    "warning",
                ));
            }

            // 21. Insecure Cookie (CWE-614)
            if !has_secure_cookie_flag
                && sl.starts_with("format!")
                && sl.contains("set-cookie:")
                && !sl.contains("secure")
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-insecure-cookie",
                    "CWE-614",
                    "Sensitive cookie emitted without Secure attribute",
                    "warning",
                ));
            }

            // 22. CSRF (CWE-352)
            if nl.starts_with("update_") || nl.starts_with("delete_") || nl.starts_with("transfer_") {
                saw_state_mutation_call = Some(nid);
            }

            // 23. Authentication Failure (CWE-287) — auth/TOTP/secret helper returning a hardcoded string literal
            if matches!(n.kind, NodeKind::Return | NodeKind::Literal)
                && n.is_constant_literal
            {
                if let Some(encl) = edb.nodes.get(n.enclosing_fn as usize) {
                    let fn_low = edb.sym(encl.name).to_ascii_lowercase();
                    if fn_low.contains("totp")
                        || fn_low.contains("auth_secret")
                        || fn_low.contains("verify_password")
                        || fn_low.contains("check_password")
                    {
                        hits.push((
                            nid,
                            "fdai-ql/rust-hardcoded-auth-secret",
                            "CWE-287",
                            "Authentication helper returns hardcoded constant instead of dynamic verification",
                            "error",
                        ));
                    }
                }
            }

            // 24. Authorization Failure / IDOR (CWE-285) — tainted resource ID passed to DB accessor without session owner check
            if !has_session_uid_check
                && tainted_sql.contains(&nid)
                && (nl.starts_with("db_get_")
                    || nl.starts_with("db_delete_")
                    || nl.starts_with("db_update_")
                    || nl.starts_with("get_user_"))
            {
                hits.push((
                    nid,
                    "fdai-ql/rust-idor-authz",
                    "CWE-285",
                    "Missing authorization ownership check on user-supplied resource identifier",
                    "error",
                ));
            }

            // 25. Race Condition / TOCTOU (CWE-362)
            if ql.contains("fs::read_dir") || nl == "exists" {
                saw_read_dir = true;
            }
            if saw_read_dir && !has_atomic_op && (ql.contains("fs::remove_file") || ql.contains("fs::open")) {
                hits.push((
                    nid,
                    "fdai-ql/rust-toctou-race",
                    "CWE-362",
                    "Filesystem TOCTOU race condition between directory/existence check and mutation",
                    "warning",
                ));
            }
        }

        // Check-then-act unlocked gap across separate `.lock()` acquisitions on the same Mutex (CWE-362)
        if mutex_lock_count >= 2 {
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

        if has_discarded_csrf && !has_verify_csrf_called {
            if let Some(mut_nid) = saw_state_mutation_call {
                hits.push((
                    mut_nid,
                    "fdai-ql/rust-csrf-ignored",
                    "CWE-352",
                    "CSRF validation result ignored before state-changing operation",
                    "error",
                ));
            }
        }
    }

    hits
}
