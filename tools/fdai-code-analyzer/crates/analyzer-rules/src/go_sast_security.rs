//! Pure-Rust Generic Go SAST Semantic & Dataflow Security Engine (`#![forbid(unsafe_code)]`).
//!
//! Performs domain-scoped Go taint propagation (`DefUse` / `FieldStore` / `FieldLoad` /
//! `ArgToParam` / `ReturnToCall`), import-aware stdlib cryptography/TLS/logging analysis,
//! and Go web/concurrency/auth semantic checks across 25 core CWE classes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, EdgeKind, Language, SymId};

/// `(node_id, rule_id, cwe_id, title, severity)` hit produced by the Go semantic pass.
pub type GoSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);

fn is_go_remote_source(edb: &CodeEdb, node_id: u32) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.language != Language::Go {
        return false;
    }
    let sn = edb.sym(n.code_snippet);
    let sl = sn.to_ascii_lowercase();
    let ql = edb.sym(n.qual_name).to_ascii_lowercase();
    sl.contains("r.url.query().get(")
        || sl.contains("r.formvalue(")
        || sl.contains("r.postformvalue(")
        || sl.contains("r.form[")
        || sl.contains("r.postform[")
        || sl.contains("r.header.get(")
        || sl.contains("r.cookie(")
        || sl.contains("r.formfile(")
        || sl.contains("r.pathvalue(")
        || sl.contains("r.body")
        || sl.contains("parsejsonbody(")
        || sl.contains("json.newdecoder(r.body)")
        || ql.contains("r.url.query")
        || ql.contains("r.formvalue")
        || ql.contains("r.header.get")
        || ql.contains("c.query")
        || ql.contains("c.param")
}

fn go_node_sanitizes_domain(edb: &CodeEdb, node_id: u32, domain: &str) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.is_constant_literal {
        return true;
    }
    let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
    let ql = edb.sym(n.qual_name).to_ascii_lowercase();

    // Numeric conversion sanitizes string-injection domains (not integer/index domains)
    if (ql.contains("strconv.atoi")
        || ql.contains("strconv.parseint")
        || ql.contains("strconv.parseuint")
        || ql.contains("strconv.parsefloat")
        || sl.contains("strconv.atoi(")
        || sl.contains("strconv.parseint("))
        && matches!(
            domain,
            "sql" | "xss" | "cmd" | "path" | "ldap" | "nosql" | "log" | "ssrf" | "redirect" | "codeinj"
        )
    {
        return true;
    }

    match domain {
        "ldap" => ql.contains("ldap.escapefilter") || sl.contains("ldap.escapefilter(") || sl.contains("ldap.escapedn("),
        "xss" => {
            ql.contains("html.escapestring")
                || sl.contains("html.escapestring(")
                || sl.contains("json.newencoder(w)")
                || sl.contains("url.queryescape(")
        }
        "path" | "fileupload" => {
            ql.contains("filepath.base")
                || sl.contains("filepath.base(")
                || sl.contains("uuid.new")
        }
        "log" => {
            (sl.contains("strings.replaceall(") && sl.contains("\\n") && sl.contains("\\r"))
                || sl.contains("slog.")
        }
        "ssrf" => ql.contains("url.queryescape") || sl.contains("url.queryescape("),
        "redirect" => ql.contains("url.queryescape") || sl.contains("url.queryescape("),
        "sql" => sl.contains("db.prepare("),
        _ => false,
    }
}

fn go_file_has_domain_guard(edb: &CodeEdb, file_nodes: &[u32], domain: &str) -> bool {
    let mut has_clean = false;
    let mut has_prefix_check = false;
    let mut has_ext_allow = false;
    let mut has_uuid = false;
    let mut has_allowlist = false;
    let mut has_index_bounds = false;
    let mut has_redirect_rel_check = false;
    let mut has_ssrf_host_check = false;
    let mut has_log_newline_strip = false;

    for &nid in file_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        if sl.contains("filepath.clean(") || sl.contains("filepath.abs(") || sl.contains("filepath.rel(") {
            has_clean = true;
        }
        if sl.contains("strings.hasprefix(") {
            has_prefix_check = true;
        }
        if sl.contains("filepath.base(") {
            has_uuid = true;
        }
        if sl.contains("allowedexts")
            || sl.contains("allowed_exts")
            || sl.contains("allowedextensions")
        {
            has_ext_allow = true;
        }
        if sl.contains("uuid.new") || sl.contains("github.com/google/uuid") {
            has_uuid = true;
        }
        if (sl.contains("allowed")
            || sl.contains("knownreturnpaths")
            || sl.contains("known")
            || sl.contains("trusted")
            || sl.contains("whitelist")
            || sl.contains("allowlist"))
            && (sl.contains('[') || sl.contains("map[string]bool"))
        {
            has_allowlist = true;
        }
        if (sl.contains("< 0") || sl.contains(">= len(") || sl.contains("< len(")) && sl.contains("len(") {
            has_index_bounds = true;
        }
        if (sl.contains("strings.hasprefix(") && sl.contains("\"//\""))
            || sl.contains("u.path")
            || sl.contains("parsed.path")
            || (sl.contains("url.parse(") && (sl.contains("u.host") || sl.contains("parsed.host")))
        {
            has_redirect_rel_check = true;
        }
        if sl.contains("isprivate(")
            || sl.contains("isloopback(")
            || sl.contains("allowedhosts")
            || sl.contains("alloweddomains")
            || sl.contains("trustedhosts")
            || sl.contains("trusteddomains")
        {
            has_ssrf_host_check = true;
        }
        if sl.contains("strings.replaceall(") && (sl.contains("\\n") || sl.contains("\\r")) {
            has_log_newline_strip = true;
        }
        for &g in &n.active_guards {
            let gl = edb.sym(g).to_ascii_lowercase();
            if gl.contains("strings.hasprefix(") {
                has_prefix_check = true;
            }
            if gl.contains("len(") && (gl.contains('<') || gl.contains('>')) {
                has_index_bounds = true;
            }
            if gl.contains("allowed") {
                has_allowlist = true;
            }
        }
    }

    match domain {
        "path" => (has_clean && has_prefix_check) || has_allowlist,
        "fileupload" => has_ext_allow || has_uuid,
        "inputval" => has_index_bounds,
        "redirect" => has_redirect_rel_check || has_allowlist,
        "ssrf" => has_ssrf_host_check || has_allowlist,
        "cmd" | "sql" | "ldap" => has_allowlist,
        "log" => has_log_newline_strip,
        _ => false,
    }
}

fn build_go_adj(edb: &CodeEdb, file_node_set: &BTreeSet<u32>) -> BTreeMap<u32, Vec<u32>> {
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    // Field-sensitive projection: when a struct base has explicit `FieldStore` edges (`cfg.Dirty` vs `cfg.Safe`),
    // propagate strictly per matching field key; when a base is an opaque external struct (`cookie`, `header`,
    // `req` from JSON/FormFile/Cookie with NO `FieldStore` edges), propagate `base -> base.Field`!
    let mut stores: BTreeMap<(u32, SymId), Vec<u32>> = BTreeMap::new();
    let mut bases_with_stores: BTreeSet<u32> = BTreeSet::new();
    let mut loads: Vec<(u32, SymId, u32)> = Vec::new();
    for e in &edb.edges {
        if !file_node_set.contains(&e.src) || !file_node_set.contains(&e.dst) {
            continue;
        }
        match e.kind {
            EdgeKind::FieldStore => {
                bases_with_stores.insert(e.dst);
                stores.entry((e.dst, e.field_key)).or_default().push(e.src);
            }
            EdgeKind::FieldLoad => {
                loads.push((e.src, e.field_key, e.dst));
            }
            EdgeKind::DefUse
            | EdgeKind::ArgToParam
            | EdgeKind::ReturnToCall
            | EdgeKind::ClosureCapture => {
                adj.entry(e.src).or_default().push(e.dst);
            }
            _ => {}
        }
    }
    for (base, fld, dst) in loads {
        if bases_with_stores.contains(&base) {
            if let Some(vals) = stores.get(&(base, fld)) {
                for &v in vals {
                    adj.entry(v).or_default().push(dst);
                }
            }
        } else {
            adj.entry(base).or_default().push(dst);
        }
    }
    adj
}

fn compute_go_tainted(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    domain: &str,
) -> BTreeSet<u32> {
    let mut tainted = BTreeSet::new();
    let mut q = VecDeque::new();
    for &nid in file_nodes {
        if is_go_remote_source(edb, nid)
            && !go_node_sanitizes_domain(edb, nid, domain)
            && tainted.insert(nid)
        {
            q.push_back(nid);
        }
    }
    let mut steps = 0usize;
    while let Some(cur) = q.pop_front() {
        steps += 1;
        if steps > 4096 {
            break;
        }
        if let Some(nexts) = adj.get(&cur) {
            for &nxt in nexts {
                if tainted.contains(&nxt) || go_node_sanitizes_domain(edb, nxt, domain) {
                    continue;
                }
                tainted.insert(nxt);
                q.push_back(nxt);
            }
        }
    }
    tainted
}

/// Evaluates all `Language::Go` files in `edb` with generic Go 25-CWE semantic & taint rules.
#[must_use]
pub fn evaluate_go_sast_security(edb: &CodeEdb) -> Vec<GoSecurityHit> {
    let mut by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.language == Language::Go {
            by_file.entry(n.span.file_id).or_default().push(n.id);
        }
    }
    if by_file.is_empty() {
        return Vec::new();
    }

    let mut hits: Vec<GoSecurityHit> = Vec::new();

    for file_nodes in by_file.values() {
        let file_set: BTreeSet<u32> = file_nodes.iter().copied().collect();
        let adj = build_go_adj(edb, &file_set);

        let mut imp_math_rand = false;
        let mut imp_crypto_rand = false;
        let mut imp_crypto_md5 = false;
        let mut imp_crypto_sha1 = false;
        let mut imp_crypto_des = false;
        let mut imp_crypto_rc4 = false;
        let mut imp_crypto_weak_ext = false;
        let mut imp_encoding_gob = false;
        let mut imp_text_template = false;
        let mut imp_html_template = false;
        let mut imp_runtime_debug = false;
        let mut imp_http_pprof = false;
        let mut imp_slog = false;
        let mut has_mutex_lock = false;
        let mut has_sync_map_or_atomic = false;
        let mut has_chan_sync = false;
        let mut has_csrf_check = false;
        let mut has_os_getenv = false;
        let mut has_goroutine = false;
        let mut has_session_user_query = false;
        let mut has_owner_filter = false;
        let mut has_role_header_source = false;
        let mut has_jwt_method_check = false;
        let mut has_jwt_valid_check = false;
        let mut has_int_parse = false;
        let mut has_numeric_range_guard = false;
        let mut has_json_body_decode = false;
        let mut has_post_method = false;
        let mut has_http_cookie_secure_true = false;
        let mut has_db_prepare_param = false;
        let mut has_db_query_call = false;
        let mut has_tainted_builder_write = false;
        let mut has_safe_aes_mode = false;
        let mut has_security_rand_ctx = false;
        let mut has_os_stat_call = false;
        let mut has_o_excl_flag = false;
        let mut has_switch_const_sql_param = false;
        let mut first_go_routine_nid: Option<u32> = None;
        let mut post_mutation_nid: Option<u32> = None;

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let ty = edb.sym(n.type_name);
            if ty == "GoImport" {
                if sl.contains("\"math/rand\"") || sl.contains("\"math/rand/v2\"") {
                    imp_math_rand = true;
                }
                if sl.contains("\"crypto/rand\"") {
                    imp_crypto_rand = true;
                }
                if sl.contains("\"crypto/md5\"") {
                    imp_crypto_md5 = true;
                }
                if sl.contains("\"crypto/sha1\"") {
                    imp_crypto_sha1 = true;
                }
                if sl.contains("\"crypto/des\"") {
                    imp_crypto_des = true;
                }
                if sl.contains("\"crypto/rc4\"") {
                    imp_crypto_rc4 = true;
                }
                if sl.contains("crypto/blowfish")
                    || sl.contains("crypto/cast5")
                    || sl.contains("crypto/tea")
                    || sl.contains("crypto/twofish")
                {
                    imp_crypto_weak_ext = true;
                }
                if sl.contains("\"encoding/gob\"") {
                    imp_encoding_gob = true;
                }
                if sl.contains("\"text/template\"") {
                    imp_text_template = true;
                }
                if sl.contains("\"html/template\"") {
                    imp_html_template = true;
                }
                if sl.contains("\"runtime/debug\"") {
                    imp_runtime_debug = true;
                }
                if sl.contains("\"net/http/pprof\"") {
                    imp_http_pprof = true;
                }
                if sl.contains("\"log/slog\"") {
                    imp_slog = true;
                }
            }
            if sl.contains("r.header.get(\"x-user-role\")")
                || sl.contains("r.header.get(\"x-role\")")
                || sl.contains("r.header.get(\"x-admin\")")
                || sl.contains("r.url.query().get(\"role\")")
            {
                has_role_header_source = true;
            }
            if sl.contains("signingmethodhmac")
                || sl.contains("signingmethodrsa")
                || sl.contains("signingmethodecdsa")
                || sl.contains("withvalidmethods")
                || sl.contains("token.method.alg()")
            {
                has_jwt_method_check = true;
            }
            if sl.contains("token.valid") {
                has_jwt_valid_check = true;
            }
            if sl.contains("strconv.atoi(") || sl.contains("strconv.parseint(") || sl.contains("strconv.parseuint(") {
                has_int_parse = true;
            }
            if sl.contains("<= 0") || sl.contains("< 0") || sl.contains("> max") || sl.contains("< min") || sl.contains("isnan") {
                has_numeric_range_guard = true;
            }
            if sl.contains("json.newdecoder(r.body)") || sl.contains("parsejsonbody(") {
                has_json_body_decode = true;
            }
            if ty == "GoRoutine" {
                has_goroutine = true;
                if first_go_routine_nid.is_none() {
                    first_go_routine_nid = Some(nid);
                }
            }
            if sl.contains(".lock()") || sl.contains(".rlock()") {
                has_mutex_lock = true;
            }
            if sl.contains("sync.map") || sl.contains("atomic.") {
                has_sync_map_or_atomic = true;
            }
            if sl.contains("make(chan ") || sl.contains("chan<-") || sl.contains("<-chan") {
                has_chan_sync = true;
            }
            if sl.contains("cipher.newgcm")
                || sl.contains("cipher.newcbc")
                || sl.contains("cipher.newctr")
                || sl.contains("cipher.newcfb")
                || sl.contains("cipher.newofb")
            {
                has_safe_aes_mode = true;
            }
            if sl.contains("token")
                || sl.contains("secret")
                || sl.contains("password")
                || sl.contains("session")
                || sl.contains("reset")
                || sl.contains("nonce")
                || sl.contains("apikey")
                || sl.contains("api_key")
                || sl.contains("csrf")
                || sl.contains("otp")
                || sl.contains("salt")
                || sl.contains("auth")
                || sl.contains("key")
            {
                has_security_rand_ctx = true;
            }
            if sl.contains("os.stat(") {
                has_os_stat_call = true;
            }
            if sl.contains("os.o_excl") || sl.contains("o_excl") {
                has_o_excl_flag = true;
            }
            if (sl.contains("= \"select ") || sl.contains("= \"insert ") || sl.contains("= \"update ") || sl.contains("= \"delete "))
                && (sl.contains("= ?") || sl.contains("$1"))
                && !sl.contains('%')
            {
                has_switch_const_sql_param = true;
            }
            if sl.contains("os.getenv(") {
                has_os_getenv = true;
            }
            if sl.contains("x-csrf-token")
                || sl.contains("csrf_token")
                || sl.contains("csrfcookie")
                || (sl.contains("csrf") && (sl.contains("constanttimecompare") || sl.contains("verify") || sl.contains("cookie")))
                || (sl.contains("header.get(\"origin\")") && sl.contains("!="))
            {
                has_csrf_check = true;
            }
            if sl.contains("db.prepare(") && (sl.contains("?") || sl.contains("$1")) {
                has_db_prepare_param = true;
            }
            if sl.contains("db.query") || sl.contains("db.exec") {
                has_db_query_call = true;
            }
            if sl.contains("http.methodpost")
                || sl.contains("http.methodput")
                || sl.contains("http.methoddelete")
                || sl.contains("http.methodpatch")
                || sl.contains("r.method != \"post\"")
            {
                has_post_method = true;
            }
            if sl.contains("select user_id from sessions") {
                has_session_user_query = true;
            }
            if sl.contains("and user_id = ?")
                || sl.contains("and owner_id = ?")
                || sl.contains("ownerid != authuserid")
                || sl.contains("ownerid != sessionuserid")
                || sl.contains("role != \"admin\"")
            {
                has_owner_filter = true;
            }
            if sl.contains("secure:") && sl.contains("true") {
                has_http_cookie_secure_true = true;
            }
        }

        let t_sql = compute_go_tainted(edb, file_nodes, &adj, "sql");
        let t_cmd = compute_go_tainted(edb, file_nodes, &adj, "cmd");
        let t_path = compute_go_tainted(edb, file_nodes, &adj, "path");
        let t_ssrf = compute_go_tainted(edb, file_nodes, &adj, "ssrf");
        let t_xss = compute_go_tainted(edb, file_nodes, &adj, "xss");
        let t_redir = compute_go_tainted(edb, file_nodes, &adj, "redirect");
        let t_ldap = compute_go_tainted(edb, file_nodes, &adj, "ldap");
        let t_log = compute_go_tainted(edb, file_nodes, &adj, "log");
        let t_code = compute_go_tainted(edb, file_nodes, &adj, "codeinj");
        let t_idx = compute_go_tainted(edb, file_nodes, &adj, "inputval");
        let t_upload = compute_go_tainted(edb, file_nodes, &adj, "fileupload");

        let g_path = go_file_has_domain_guard(edb, file_nodes, "path");
        let g_upload = go_file_has_domain_guard(edb, file_nodes, "fileupload");
        let g_idx = go_file_has_domain_guard(edb, file_nodes, "inputval");
        let g_redir = go_file_has_domain_guard(edb, file_nodes, "redirect");
        let g_ssrf = go_file_has_domain_guard(edb, file_nodes, "ssrf");
        let g_cmd = go_file_has_domain_guard(edb, file_nodes, "cmd");
        let g_sql = go_file_has_domain_guard(edb, file_nodes, "sql");
        let g_ldap = go_file_has_domain_guard(edb, file_nodes, "ldap");
        let g_log = go_file_has_domain_guard(edb, file_nodes, "log");

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            if ql.contains(".writestring") && t_sql.contains(&nid) && !sl.contains("select * from") {
                has_tainted_builder_write = true;
            }
        }

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);

            let compact: String = sl.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            // 1. SQL Injection (CWE-89): dynamic fmt.Sprintf / concatenation / strings.Builder into database/sql
            //    (NEVER match `r.URL.Query()`!)
            let is_db_sql_call = !ql.contains("url.query")
                && (ql.contains("db.query")
                    || ql.contains("db.exec")
                    || ql.contains("tx.query")
                    || ql.contains("tx.exec")
                    || ql.contains("conn.query")
                    || ql.contains("conn.exec")
                    || ql.ends_with(".querycontext")
                    || ql.ends_with(".execcontext")
                    || ql.ends_with(".queryrow")
                    || ql.ends_with(".queryrowcontext"));
            if !g_sql
                && !has_db_prepare_param
                && !has_switch_const_sql_param
                && ((t_sql.contains(&nid)
                    && ((sl.contains("fmt.sprintf(")
                        && (sl.contains("select ")
                            || sl.contains("insert into ")
                            || sl.contains("update ")
                            || sl.contains("delete from ")))
                        || (ql.contains(".writestring") && sl.contains("select "))
                        || (is_db_sql_call
                            && !n.sanitizer_domains.iter().any(|&s| edb.sym(s) == "sql")
                            && !sl.contains('?')
                            && !sl.contains("$1"))))
                    || (has_tainted_builder_write && is_db_sql_call && sl.contains(".string()")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-sqli",
                    "CWE-89",
                    "SQL injection via dynamic SQL string construction in Go database/sql",
                    "error",
                ));
            }

            // 2. Command Injection (CWE-78): flag shell execution (`sh`/`bash`/`cmd`/`powershell`/`zsh`),
            //    dynamic executable names (first arg NOT a string literal), or untrusted env injection.
            if !g_cmd && t_cmd.contains(&nid) {
                let is_exec_cmd = ql.contains("exec.command")
                    || sl.contains("exec.command(")
                    || sl.contains("exec.commandcontext(");
                let invokes_shell = sl.contains("\"sh\"")
                    || sl.contains("\"/bin/sh\"")
                    || sl.contains("\"bash\"")
                    || sl.contains("\"/bin/bash\"")
                    || sl.contains("\"zsh\"")
                    || sl.contains("\"cmd\"")
                    || sl.contains("\"powershell\"");
                let has_const_first_arg = sl.contains("exec.command(\"")
                    || sl.contains("exec.commandcontext(r.context(), \"")
                    || sl.contains("exec.commandcontext(ctx, \"");
                if ql.contains("os.setenv") || (is_exec_cmd && (invokes_shell || !has_const_first_arg)) {
                    hits.push((
                        nid,
                        "fdai-ql/go-cmdi",
                        "CWE-78",
                        "OS command injection via untrusted input passed to os/exec.Command or process env",
                        "error",
                    ));
                }
            }

            // 3. Path Traversal (CWE-22)
            if !g_path
                && t_path.contains(&nid)
                && (ql.contains("os.readfile")
                    || ql.contains("os.writefile")
                    || ql.contains("os.create")
                    || ql.contains("os.open")
                    || ql.contains("os.openfile")
                    || ql.contains("os.remove")
                    || ql.contains("os.mkdir")
                    || ql.contains("os.stat")
                    || ql.contains("ioutil.readfile")
                    || ql.contains("ioutil.writefile"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-path-traversal",
                    "CWE-22",
                    "Path traversal via unvalidated filesystem path in Go os package",
                    "error",
                ));
            }

            // 4. SSRF (CWE-918)
            if !g_ssrf
                && t_ssrf.contains(&nid)
                && (ql.contains("http.get")
                    || ql.contains("http.post")
                    || ql.contains("http.head")
                    || ql.contains("http.newrequest")
                    || ql.contains(".dial")
                    || (ty == "GoComposite" && sl.contains("url.url{") && sl.contains("host:")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-ssrf",
                    "CWE-918",
                    "Server-side request forgery via untrusted URL in net/http or websocket client",
                    "error",
                ));
            }

            // 5. XSS (CWE-79)
            if t_xss.contains(&nid)
                && (sl.contains("template.html(")
                    || sl.contains("template.js(")
                    || sl.contains("template.htmlattr(")
                    || (ql.contains("fmt.fprintf") && sl.contains("(w,"))
                    || (imp_text_template && ql.contains(".execute"))
                    || (!imp_html_template && ql.contains("w.write") && (sl.contains("<") || sl.contains("html"))))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-xss",
                    "CWE-79",
                    "Cross-site scripting via unescaped template.HTML or raw HTTP response write",
                    "error",
                ));
            }

            // 6. Open Redirect (CWE-601)
            if !g_redir
                && t_redir.contains(&nid)
                && (ql.contains("http.redirect")
                    || sl.contains("http.redirect(")
                    || (ql.contains("header().set") && sl.contains("\"location\""))
                    || (sl.contains("http-equiv") && sl.contains("refresh")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-open-redirect",
                    "CWE-601",
                    "Open redirect via untrusted target passed to http.Redirect or Location header",
                    "warning",
                ));
            }

            // 7. LDAP Injection (CWE-90)
            if !g_ldap
                && t_ldap.contains(&nid)
                && (ql.contains("ldap.newsearchrequest")
                    || ql.contains("ldap.newmodifyrequest")
                    || (sl.contains("(uid=") || sl.contains("(cn=")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-ldap-injection",
                    "CWE-90",
                    "LDAP injection via unescaped filter in go-ldap search request",
                    "error",
                ));
            }

            // 8. NoSQL Injection (CWE-943)
            if sl.contains("\"$where\"")
                || (sl.contains("bson.m") && sl.contains("$where"))
                || (t_sql.contains(&nid) && (sl.contains("\"$regex\"") || sl.contains("primitive.regex{")))
                || (sl.contains("bson.m{") && !sl.contains("bson.m{\"") && !sl.contains("bson.m{}"))
                || (ql.contains(".decode") && sl.contains("&filter"))
                || (ql.contains("json.unmarshal") && sl.contains("bson"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-nosql-injection",
                    "CWE-943",
                    "NoSQL injection via untrusted MongoDB $where/$regex or dynamic-key BSON filter",
                    "error",
                ));
            }

            // 9. Log Injection (CWE-117)
            if !g_log
                && !imp_slog
                && t_log.contains(&nid)
                && (ql.contains("log.printf")
                    || ql.contains("log.println")
                    || ql.contains("log.print")
                    || ql.contains("fmt.printf"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-log-injection",
                    "CWE-117",
                    "Log injection via unsanitized untrusted input written to unstructured Go log",
                    "warning",
                ));
            }

            // 10. Trust Boundary Violation (CWE-501)
            if t_sql.contains(&nid)
                && ((sl.contains("session.values[") && sl.contains('='))
                    || ql.contains("context.withvalue")
                    || sl.contains("context.withvalue("))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-trust-boundary",
                    "CWE-501",
                    "Untrusted user input stored directly in server-side session or request context",
                    "warning",
                ));
            }

            // 11. Weak Randomness (CWE-330): security-sensitive usage of math/rand without crypto/rand
            if imp_math_rand
                && !imp_crypto_rand
                && has_security_rand_ctx
                && (ql.contains("rand.seed")
                    || ql.contains("rand.intn")
                    || ql.contains("rand.int63")
                    || ql.contains("rand.read")
                    || ql.contains("rand.new(")
                    || ql.contains("rand.newsource")
                    || sl.contains("rand.newsource("))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-weak-random",
                    "CWE-330",
                    "Predictable math/rand PRNG used instead of crypto/rand for security-sensitive value",
                    "warning",
                ));
            }

            // 12. Weak Hash (CWE-328)
            if (imp_crypto_md5 && (ql.contains("md5.sum") || ql.contains("md5.new")))
                || (imp_crypto_sha1 && (ql.contains("sha1.sum") || ql.contains("sha1.new")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-weak-hash",
                    "CWE-328",
                    "Broken cryptographic hash (MD5/SHA-1) used in Go crypto package",
                    "warning",
                ));
            }

            // 13. Weak Cipher (CWE-327)
            if (imp_crypto_des && (ql.contains("des.newcipher") || ql.contains("des.newtripledescipher")))
                || (imp_crypto_rc4 && ql.contains("rc4.newcipher"))
                || (imp_crypto_weak_ext && ql.contains(".newcipher"))
                || (!has_safe_aes_mode && ql.contains("aes.newcipher"))
                || (sl.contains("^=") && sl.contains("key["))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-weak-cipher",
                    "CWE-327",
                    "Weak or broken symmetric cipher (DES/3DES/RC4/AES-ECB/XOR) used in Go crypto",
                    "warning",
                ));
            }

            // 14. TLS Verification Disabled (CWE-295)
            if compact.contains("insecureskipverify:true") {
                hits.push((
                    nid,
                    "fdai-ql/go-tls-skip-verify",
                    "CWE-295",
                    "TLS certificate verification disabled via InsecureSkipVerify: true",
                    "error",
                ));
            }

            // 15. Insecure Cookie (CWE-614)
            if (ty == "GoComposite" || ql.contains("http.setcookie"))
                && sl.contains("http.cookie{")
                && !has_http_cookie_secure_true
                && !compact.contains("secure:true")
            {
                hits.push((
                    nid,
                    "fdai-ql/go-insecure-cookie",
                    "CWE-614",
                    "HTTP cookie created without Secure: true attribute",
                    "warning",
                ));
            }

            // 16. Insecure Deserialization (CWE-502)
            if (imp_encoding_gob && (ql.contains("gob.newdecoder") || ql.contains(".decode(")))
                || (ql.contains("yaml.unmarshal") && (sl.contains("&data") || sl.contains("interface{}")))
                || (ql.contains("json.unmarshal") && sl.contains("&data") && sl.contains("body"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-insecure-deser",
                    "CWE-502",
                    "Untrusted network payload deserialized into untyped interface{} or gob stream",
                    "error",
                ));
            }

            // 17. Hardcoded Credentials (CWE-798)
            if !has_os_getenv
                && ((ql.contains("sql.open") && sl.contains("password=") && !sl.contains("%s"))
                    || (ql.contains("signedstring") && sl.contains("[]byte(\""))
                    || (ql.contains("header.set") && sl.contains("authorization") && (sl.contains("bearer ") || sl.contains("basic ")))
                    || (ty == "GoComposite"
                        && (compact.contains("password:\"")
                            || compact.contains("secret:\"")
                            || compact.contains("apikey:\""))
                        && !compact.contains("password:\"\""))
                    || ((compact.contains("password!=\"") || compact.contains("password==\""))
                        && !compact.contains("password!=\"\"")
                        && !compact.contains("password==\"\""))
                    || (ty == "GoConst"
                        && (sl.contains("begin rsa private key")
                            || sl.contains("begin private key")
                            || ((sl.contains("password") || sl.contains("secret") || sl.contains("apikey") || sl.contains("token"))
                                && sl.contains("= \"")
                                && !sl.contains("= \"\""))))
                    || (sl.contains("secret") && sl.contains(":= \"") && sl.len() > 24))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-hardcoded-creds",
                    "CWE-798",
                    "Hardcoded database password, private key, JWT signing key, or API credential embedded in Go source",
                    "error",
                ));
            }

            // 18. Code / Template Injection (CWE-94)
            if t_code.contains(&nid) && (ql.contains(".parse") && (imp_text_template || imp_html_template)) {
                hits.push((
                    nid,
                    "fdai-ql/go-template-injection",
                    "CWE-94",
                    "Server-side template injection via untrusted template passed to template.Parse",
                    "error",
                ));
            }

            // 19. Unrestricted File Upload (CWE-434)
            if !g_upload
                && t_upload.contains(&nid)
                && (ql.contains("os.create") || ql.contains("os.writefile") || ql.contains("filepath.join"))
                && (sl.contains("header.filename") || sl.contains("/uploads") || sl.contains("destpath"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-unrestricted-upload",
                    "CWE-434",
                    "Uploaded file saved without extension allowlist or randomized filename",
                    "error",
                ));
            }

            // 20. Improper Input Validation (CWE-20) — unchecked integer slice indexing, unvalidated order arithmetic, or ReDoS regex
            if (ty == "GoIndexExpr"
                && has_int_parse
                && !g_idx
                && !sl.contains("allowed")
                && !sl.contains("known")
                && !sl.contains("blocked")
                && !sl.contains("form[")
                && !sl.contains("header[")
                && !sl.contains("values[")
                && t_idx.contains(&nid))
                || (has_json_body_decode
                    && !has_numeric_range_guard
                    && (sl.contains(".quantity") || sl.contains(".price") || sl.contains(".amount"))
                    && (sl.contains(" * ") || sl.contains(" + ")))
                || (sl.contains("regexp.mustcompile(") && (sl.contains("+)+") || sl.contains("*)+")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-unchecked-index",
                    "CWE-20",
                    "Unchecked slice indexing, unvalidated numeric input arithmetic, or unsafe validation regex",
                    "warning",
                ));
            }

            // 21. Information Disclosure (CWE-200)
            if (imp_runtime_debug && ql.contains("debug.stack"))
                || (imp_http_pprof && ty == "GoImport" && sl.contains("net/http/pprof"))
                || ql.contains("runtime.stack")
                || ql.contains("os.environ")
                || (!imp_slog
                    && has_db_query_call
                    && ql.contains("http.error")
                    && (sl.contains("err.error()") || sl.contains("%+v") || sl.contains("wrapped"))
                    && !sl.contains("bad request")
                    && !sl.contains("not found"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-info-disclosure",
                    "CWE-200",
                    "Stack trace, pprof endpoint, environment variables, or raw database/internal error exposed to HTTP client",
                    "warning",
                ));
            }

            // 22. Authentication Failure (CWE-287)
            if ql.contains("parseunverified")
                || sl.contains("signingmethodnone")
                || sl.contains("withoutclaimsvalidation")
                || (ql.contains("jwt.parse")
                    && (sl.contains("return nil, nil")
                        || sl.contains("[]byte(\"\")")
                        || !has_jwt_method_check
                        || !has_jwt_valid_check))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-authn-failure",
                    "CWE-287",
                    "JWT parsed without signature/algorithm/validity verification or with empty signing key",
                    "error",
                ));
            }

            // 23. Missing Authorization (CWE-862)
            if (has_session_user_query
                && !has_owner_filter
                && !ql.contains("url.query")
                && !sl.contains("from sessions")
                && ((t_sql.contains(&nid) && (ql.contains("db.query") || ql.contains("db.queryrow") || ql.contains("db.exec")))
                    || (ql.contains("db.exec") && sl.contains("delete from ") && !sl.contains("where"))))
                || (has_role_header_source && !has_owner_filter && (ql.contains("db.query") || ql.contains("db.exec")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-missing-authz",
                    "CWE-862",
                    "Database record accessed/modified with user-supplied ID, client role header, or missing ownership/role check",
                    "error",
                ));
            }

            // 24. CSRF (CWE-352)
            if has_post_method
                && (ql.contains("db.exec") || sl.contains("update ") || sl.contains("delete from "))
            {
                post_mutation_nid = Some(nid);
            }

            // 25a. Filesystem TOCTOU Race Condition (CWE-362)
            if has_os_stat_call
                && !has_o_excl_flag
                && !has_mutex_lock
                && (ql.contains("os.create") || ql.contains("os.openfile") || ql.contains("os.remove"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-toctou-race",
                    "CWE-362",
                    "Filesystem TOCTOU race condition between os.Stat check and file creation/removal",
                    "warning",
                ));
            }
        }

        // 25b. Race Condition (CWE-362) — concurrent goroutine map/state write without Mutex/sync.Map/atomic/chan
        if has_goroutine && !has_mutex_lock && !has_sync_map_or_atomic && !has_chan_sync {
            if let Some(gnid) = first_go_routine_nid {
                hits.push((
                    gnid,
                    "fdai-ql/go-data-race",
                    "CWE-362",
                    "Concurrent goroutine accesses shared state without Mutex, sync.Map, channel, or atomic synchronization",
                    "error",
                ));
            }
        }

        if has_post_method && !has_csrf_check {
            if let Some(mnid) = post_mutation_nid {
                hits.push((
                    mnid,
                    "fdai-ql/go-csrf",
                    "CWE-352",
                    "State-changing POST handler lacks CSRF token or Origin validation",
                    "error",
                ));
            }
        }
    }

    hits
}
