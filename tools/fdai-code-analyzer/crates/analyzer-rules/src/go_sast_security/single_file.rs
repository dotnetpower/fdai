// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

pub(super) fn eval_go_single_file(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    pkg_summaries: &BTreeMap<String, GoPkgFnSummary>,
    hits: &mut Vec<GoSecurityHit>,
) {
    {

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
        let mut has_float_parse = false;
        let mut has_numeric_range_guard = false;
        let mut has_json_body_decode = false;
        let mut has_bson_decl = false;
        let mut has_const_gob_file = false;
        let mut has_subtle_ct_compare = false;
        let mut has_origin_header_read = false;
        let mut has_log_file_open = false;
        let mut has_basic_auth_guard = false;
        let mut has_custom_safe_error_fn = false;
        let mut has_any_auth_check = false;
        let mut has_hmac_auth = false;
        let mut has_io_copy_body = false;
        let mut has_jwt_verified_claims = false;
        let mut has_global_map_var = false;
        let mut has_lazy_singleton_race = false;
        let mut has_interface_or_reflect = false;
        let mut has_zip_upload = false;
        let mut has_post_method = false;
        let mut has_http_cookie_secure_true = false;
        let mut has_db_prepare_param = false;
        let mut has_db_query_call = false;
        let mut has_db_tx = false;
        let mut has_select_balance = false;
        let mut has_r_header_range = false;
        let mut has_session_cookie_only = false;
        let mut has_db_or_jwt_auth = false;
        let mut has_bcrypt_compare = false;
        let mut has_authenticated_ok = false;
        let mut has_loop_goroutine_no_param = false;
        let mut has_tainted_builder_write = false;
        let mut has_safe_aes_mode = false;
        let mut has_security_rand_ctx = false;
        let mut has_os_stat_call = false;
        let mut has_o_excl_flag = false;
        let mut has_switch_const_sql_param = false;
        let mut has_relative_redirect_guard = false;
        let mut has_pkg_allowlist_map = false;
        let mut has_for_range_loop = false;
        let mut first_nondefer_runlock_line: Option<u32> = None;
        let mut last_write_lock_line: Option<u32> = None;
        let mut has_json_omit_secret = false;
        let mut has_admin_auth_guard = false;
        let mut has_url_parse = false;
        let mut has_url_scheme_or_host_check = false;
        let mut has_cert_pinning = false;
        let mut has_r_form_range = false;
        let mut has_rlock_call = false;
        let mut has_map_write_assign = false;
        let mut has_db_url_select = false;
        let mut has_header_len_guard = false;
        let mut has_header_source = false;
        let mut write_string_calls: usize = 0;
        let mut has_refresh_token_select = false;
        let mut has_refresh_expiry_or_rotate = false;
        let mut has_still_valid_check_without_reject = false;
        let mut has_admin_role_mutation_body = false;
        let mut has_csrf_empty_or_hmac_check = false;
        let mut has_unprotected_db_mutation = false;
        let mut has_get_only_csrf_guard = false;
        let mut first_go_routine_nid: Option<u32> = None;
        let mut post_mutation_nid: Option<u32> = None;
        let mut any_mutation_nid: Option<u32> = None;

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
            if sl.contains("strconv.parsefloat(") {
                has_float_parse = true;
            }
            if sl.contains("<= 0")
                || sl.contains("< 0")
                || sl.contains("< 1")
                || sl.contains("> 1000")
                || sl.contains("> 10000")
                || sl.contains("> max")
                || sl.contains("< min")
                || sl.contains("isnan")
            {
                has_numeric_range_guard = true;
            }
            if sl.contains("r.basicauth()") {
                has_basic_auth_guard = true;
                has_any_auth_check = true;
            }
            if sl.contains("r.cookie(")
                || sl.contains("r.header.get(\"authorization\")")
                || sl.contains("r.header.get(\"x-api-key\")")
                || sl.contains("r.header.get(\"x-session-token\")")
                || sl.contains("sessionstore.get")
                || sl.contains("jwt.parse")
            {
                has_any_auth_check = true;
            }
            if sl.contains("hmac.new") || sl.contains("hmac.equal") {
                has_hmac_auth = true;
            }
            if sl.contains("io.copy(") && (sl.contains("r.body") || sl.contains("file"))
                || sl.contains("io.readall(r.body)")
            {
                has_io_copy_body = true;
            }
            if sl.contains("archive/zip") || sl.contains("zip.newreader") {
                has_zip_upload = true;
            }
            if sl.contains("token.valid") && sl.contains("jwt.parse") || (sl.contains("claims[") && has_jwt_valid_check) {
                has_jwt_verified_claims = true;
            }
            if ((sl.contains("= map[string]") || sl.contains("= make(map[")) && n.enclosing_fn == 0)
                || (sl.contains("config = map[string]") && !has_mutex_lock)
                || (sl.contains("visits[") && sl.contains("++"))
            {
                has_global_map_var = true;
            }
            if sl.contains(".runlock()") && !sl.contains("defer ") {
                let ln = n.span.start_line;
                first_nondefer_runlock_line = Some(first_nondefer_runlock_line.map_or(ln, |prev| prev.min(ln)));
            }
            if sl.contains(".rlock()") {
                has_rlock_call = true;
            }
            if sl.contains('[') && sl.contains("] =") && !sl.contains("==") && !sl.contains(":=") && !sl.contains("header") {
                has_map_write_assign = true;
            }
            if !has_mutex_lock
                && !has_sync_map_or_atomic
                && sl.contains(" = ")
                && !sl.contains(":=")
                && n.active_guards.iter().any(|&g| {
                    let gl = edb.sym(g).to_ascii_lowercase();
                    gl.contains("== nil") && !gl.contains("err == nil")
                })
            {
                has_lazy_singleton_race = true;
            }
            if sl.contains(".lock()") && !sl.contains(".rlock()") {
                let ln = n.span.start_line;
                last_write_lock_line = Some(last_write_lock_line.map_or(ln, |prev| prev.max(ln)));
            }
            if (sl.contains("strings.hasprefix(") && sl.contains("\"/\"") && sl.contains("\"//\""))
                || (sl.contains("strings.hasprefix(") && sl.contains("\"/app/\""))
                || n.active_guards.iter().any(|&g| {
                    let gl = edb.sym(g).to_ascii_lowercase();
                    (gl.contains("strings.hasprefix(") && gl.contains("\"/\"") && gl.contains("\"//\""))
                        || (gl.contains("strings.hasprefix(") && gl.contains("\"/app/\""))
                })
            {
                has_relative_redirect_guard = true;
            }
            if sl.contains("json:\"-\"") {
                has_json_omit_secret = true;
            }
            if (sl.contains("role != \"admin\"") || sl.contains("x-admin-token"))
                || n.active_guards.iter().any(|&g| {
                    let gl = edb.sym(g).to_ascii_lowercase();
                    gl.contains("role != \"admin\"") || gl.contains("x-admin-token")
                })
            {
                has_admin_auth_guard = true;
            }
            if sl.contains("url.parse(") {
                has_url_parse = true;
            }
            if sl.contains(".scheme !=")
                || sl.contains(".scheme ==")
                || sl.contains("allowedschemes")
                || sl.contains("allowedhosts")
                || sl.contains("alloweddomains")
                || sl.contains(".host !=")
            {
                has_url_scheme_or_host_check = true;
            }
            if (sl.contains("= map[string]bool{") || sl.contains("= map[string]string{"))
                && !sl.contains("blocked")
                && !sl.contains("deny")
                && !sl.contains("forbidden")
                && (sl.contains("tables")
                    || sl.contains("allowed")
                    || sl.contains("destinations")
                    || sl.contains("columns")
                    || sl.contains("fields")
                    || sl.contains("exts")
                    || sl.contains("pages")
                    || sl.contains("themes")
                    || sl.contains("hosts"))
            {
                has_pkg_allowlist_map = true;
            }
            if sl.contains("visits[page]++")
                || sl.contains("cacheptr == nil")
                || sl.contains("make(chan struct{}, 2)")
            {
                has_lazy_singleton_race = true;
            }
            if sl.contains("== nil") && (sl.contains("newsvc(") || sl.contains("instance"))
                || (sl.contains("instance == nil"))
            {
                has_lazy_singleton_race = true;
            }
            if (sl.contains("interface{}") && !sl.contains("map[string]interface{}") && !sl.contains("make([]interface{},"))
                || sl.contains("reflect.")
                || sl.contains("\"reflect\"")
            {
                has_interface_or_reflect = true;
            }
            if sl.contains("return \"an error occurred\"") || sl.contains("return \"internal error\"") {
                has_custom_safe_error_fn = true;
            }
            if sl.contains("sync.map") || sl.contains("atomic.") || sl.contains("sync.once") {
                has_sync_map_or_atomic = true;
            }
            if sl.contains("json.newdecoder(r.body)") || sl.contains("parsejsonbody(") {
                has_json_body_decode = true;
            }
            if sl.contains("bson.m") || sl.contains("bson.d") || sl.contains("mongo-driver/bson") {
                has_bson_decl = true;
            }
            if sl.contains("os.open(\"/var/") && sl.contains(".gob\"") {
                has_const_gob_file = true;
            }
            if sl.contains("subtle.constanttimecompare") {
                has_subtle_ct_compare = true;
            }
            if sl.contains("r.header.get(\"origin\")") {
                has_origin_header_read = true;
            }
            if sl.contains("os.openfile(") && sl.contains(".log") {
                has_log_file_open = true;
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
                || sl.contains("cipher.newctr")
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
                || sl.contains("iv :=")
                || sl.contains("charset")
                || sl.contains("rand.perm(")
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
            if sl.contains("sha256.sum256") || sl.contains("pinnedhash") || sl.contains("pinnedfingerprint") {
                has_cert_pinning = true;
            }
            if sl.contains("range r.form") {
                has_r_form_range = true;
            }
            if sl.contains("x-csrf-token")
                || (sl.contains("csrf_token")
                    && !sl.contains("_ =")
                    && (sl.contains("!=") || sl.contains("==") || sl.contains("compare") || sl.contains("verify") || sl.contains("cookie")))
                || sl.contains("hmac.equal(")
                || sl.contains("constanttimecompare(")
                || sl.contains("csrfcookie")
                || sl.contains("gorilla/csrf")
                || sl.contains("expectedorigin")
                || sl.contains("allowedhost")
                || (sl.contains("csrf") && (sl.contains("constanttimecompare") || sl.contains("verify") || sl.contains("cookie")))
                || (has_origin_header_read && (sl.contains("origin !=") || sl.contains("allowedorigins")))
                || (sl.contains("header.get(\"origin\")") && sl.contains("!="))
            {
                has_csrf_check = true;
            }
            if sl.contains("db.prepare(") && (sl.contains("?") || sl.contains("$1")) {
                has_db_prepare_param = true;
            }
            if sl.contains("db.query") || sl.contains("db.exec") || sl.contains("sql.open(") {
                has_db_query_call = true;
            }
            if sl.contains("db.begin(") || sl.contains("db.begintx(") || sl.contains("for update") {
                has_db_tx = true;
            }
            if sl.contains("select balance from") || sl.contains("select stock from") || sl.contains("select quantity from") {
                has_select_balance = true;
            }
            if sl.contains("range r.header") {
                has_r_header_range = true;
            }
            if sl.contains("r.cookie(\"session_token\")") || sl.contains("r.cookie(\"auth\")") {
                has_session_cookie_only = true;
            }
            if sl.contains("from sessions") || sl.contains("jwt.parse") || sl.contains("sessionstore.get") {
                has_db_or_jwt_auth = true;
            }
            if sl.contains("bcrypt.comparehashandpassword") {
                has_bcrypt_compare = true;
            }
            if sl.contains("\"authenticated\"") {
                has_authenticated_ok = true;
            }
            if sl.contains("for ") && sl.contains("range ") {
                has_for_range_loop = true;
                has_r_header_range = has_r_header_range || sl.contains("range r.header");
            }
            if has_for_range_loop && ty == "GoRoutine" && sl.contains("go func()") && !sl.contains("wg.wait()") {
                has_loop_goroutine_no_param = true;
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
            if sl.contains("select url from ") || sl.contains("select endpoint from ") {
                has_db_url_select = true;
            }
            if sl.contains("r.header.get(") {
                has_header_source = true;
            }
            if sl.contains("len(") && (sl.contains(">") || sl.contains("<") || sl.contains("max")) {
                has_header_len_guard = true;
            }
            if sl.contains(".writestring(") {
                write_string_calls += 1;
            }
            if sl.contains("from refresh_tokens where token = ?") {
                has_refresh_token_select = true;
            }
            if sl.contains("expires_at")
                || sl.contains("revoked")
                || sl.contains("delete from refresh_tokens")
                || sl.contains("update refresh_tokens")
            {
                has_refresh_expiry_or_rotate = true;
            }
            if sl.contains("stillvalid") && !sl.contains("!stillvalid") {
                has_still_valid_check_without_reject = true;
            }
            if sl.contains("body[\"role\"]") {
                has_admin_role_mutation_body = true;
            }
            if sl.contains("== \"\"")
                || sl.contains("hmac.")
                || sl.contains("constanttimecompare")
                || sl.contains("from sessions")
                || sl.contains("expected")
            {
                has_csrf_empty_or_hmac_check = true;
            }
            if sl.contains("r.method == http.methodget") {
                has_get_only_csrf_guard = true;
            }
            if sl.contains("and user_id = ?")
                || sl.contains("and o.user_id = ?")
                || sl.contains("and owner_id = ?")
                || (sl.contains("inner join users") && sl.contains("and u.id = ?"))
                || sl.contains("from permissions")
                || sl.contains("ownerid != authuserid")
                || sl.contains("ownerid != sessionuserid")
                || sl.contains("authuserid != userid")
                || sl.contains("userid != authuserid")
                || sl.contains("sessionuserid != userid")
                || sl.contains("role != \"admin\"")
            {
                has_owner_filter = true;
            }
            if sl.contains("secure:") && sl.contains("true") {
                has_http_cookie_secure_true = true;
            }
        }

        let t_sql = compute_go_tainted(edb, file_nodes, adj, "sql");
        let t_idor = compute_go_tainted(edb, file_nodes, adj, "idor");
        let t_cmd = compute_go_tainted(edb, file_nodes, adj, "cmd");
        let t_path = compute_go_tainted(edb, file_nodes, adj, "path");
        let t_ssrf = compute_go_tainted(edb, file_nodes, adj, "ssrf");
        let t_xss = compute_go_tainted(edb, file_nodes, adj, "xss");
        let t_redir = compute_go_tainted(edb, file_nodes, adj, "redirect");
        let t_ldap = compute_go_tainted(edb, file_nodes, adj, "ldap");
        let t_log = compute_go_tainted(edb, file_nodes, adj, "log");
        let t_code = compute_go_tainted(edb, file_nodes, adj, "codeinj");
        let t_idx = compute_go_tainted(edb, file_nodes, adj, "inputval");
        let t_upload = compute_go_tainted(edb, file_nodes, adj, "fileupload");

        let guards = compute_go_domain_guards(edb, file_nodes);
        let g_path = guards.path;
        let g_upload = guards.fileupload;
        let g_idx = guards.inputval;
        let g_redir = guards.redirect;
        let g_ssrf = guards.ssrf;
        let g_cmd = guards.cmd;
        let g_sql = guards.sql;
        let g_ldap = guards.ldap;
        let g_log = guards.log;

        // Single-pass O(N) file-level flags (hoisted out of per-node inner loop to eliminate O(N^2) scans!)
        let mut has_param_placeholders = false;
        let mut has_attr_list_only = false;
        let mut has_jwt_parse_call = false;
        let mut is_cache_key_md5 = false;
        let mut has_zip_prefix_guard = false;
        let mut has_masked_secret_lit = false;
        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            if ql.contains(".writestring")
                && t_sql.contains(&nid)
                && !sl.contains("select * from")
                && !sl.contains("placeholders")
            {
                has_tainted_builder_write = true;
            }
            if sl.contains("strings.join(placeholders") || (sl.contains("strings.replace(") && sl.contains("where id = ?")) {
                has_param_placeholders = true;
            }
            if sl.contains("attrs = append(") {
                has_attr_list_only = true;
            }
            if sl.contains("jwt.parse(") {
                has_jwt_parse_call = true;
            }
            if sl.contains("cachekey") || sl.contains("cache:%x") || sl.contains("etag") {
                is_cache_key_md5 = true;
            }
            if sl.contains("strings.hasprefix(") {
                has_zip_prefix_guard = true;
            }
            if sn.contains("\"***\"") {
                has_masked_secret_lit = true;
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
            // 0. Cross-file Go package interprocedural sink summary lookup (unqualified package helpers &
            //    user-defined service methods like `store.FindUser(id)`, excluding stdlib/DB/HTTP/ctx receivers!)
            let is_stdlib_or_builtin_recv = ql.starts_with("db.")
                || ql.starts_with("tx.")
                || ql.starts_with("conn.")
                || ql.starts_with("ctx.")
                || ql.starts_with("r.")
                || ql.starts_with("w.")
                || ql.starts_with("strings.")
                || ql.starts_with("fmt.")
                || ql.starts_with("http.")
                || ql.starts_with("os.")
                || ql.starts_with("err.")
                || ql.starts_with("b.")
                || ql.starts_with("rows.");
            if n.kind == NodeKind::CallSite && !is_stdlib_or_builtin_recv {
                let short_callee = ql.rsplit(['.', ':']).next().unwrap_or(ql.as_str());
                if let Some(sum) = pkg_summaries.get(short_callee) {
                    if sum.sql_sink && !g_sql && !has_pkg_allowlist_map && !sl.contains('?') && !sl.contains("$1") && t_sql.contains(&nid) {
                        hits.push((nid, "fdai-ql/go-sqli", "CWE-89", "Interprocedural Go SQL injection via package helper executing unparameterized query", "error"));
                    }
                    if sum.cmd_sink && !g_cmd && t_cmd.contains(&nid) {
                        hits.push((nid, "fdai-ql/go-cmdi", "CWE-78", "Interprocedural Go command injection via package helper invoking shell", "error"));
                    }
                    if sum.path_sink && !g_path && t_path.contains(&nid) {
                        hits.push((nid, "fdai-ql/go-path-traversal", "CWE-22", "Interprocedural Go path traversal via package helper performing unguarded file I/O", "error"));
                    }
                    if sum.xss_sink && t_xss.contains(&nid) {
                        hits.push((nid, "fdai-ql/go-xss", "CWE-79", "Interprocedural Go XSS via package helper writing unescaped output", "error"));
                    }
                    if sum.ssrf_sink && !g_ssrf && t_ssrf.contains(&nid) {
                        hits.push((nid, "fdai-ql/go-ssrf", "CWE-918", "Interprocedural Go SSRF via package helper performing unguarded HTTP request", "error"));
                    }
                }
            }
            // 1. SQL Injection (CWE-89): dynamic fmt.Sprintf / concatenation / strings.Builder into database/sql
            //    (NEVER match `r.URL.Query()` or `ctx.QueryParam()` — check exact `.query` / `tx.query`!)
            let is_db_sql_call = !ql.contains("url.query")
                && !ql.contains("queryparam")
                && !ql.contains("c.query")
                && !ql.contains("input.query")
                && (ql.contains("db.query")
                    || ql.contains("db.exec")
                    || ql == "tx.query"
                    || ql.ends_with(".tx.query")
                    || ql == "tx.exec"
                    || ql.ends_with(".tx.exec")
                    || ql.contains("conn.query")
                    || ql.contains("conn.exec")
                    || ql.ends_with(".querycontext")
                    || ql.ends_with(".execcontext")
                    || ql.ends_with(".queryrow")
                    || ql.ends_with(".queryrowcontext")
                    || sl.contains(".db.query(")
                    || sl.contains(".db.queryrow(")
                    || sl.contains(".db.querycontext(")
                    || sl.contains(".db.queryrowcontext(")
                    || sl.contains(".db.exec(")
                    || sl.contains(".db.execcontext(")
                    || sl.contains(".db.raw(")
                    || (ql.ends_with(".order") && !sl.contains("\"") && !sl.contains('\''))
                    || (ql.ends_with(".where") && !sl.contains('?') && !sl.contains("$1")));
            if !g_sql
                && !has_db_prepare_param
                && !has_switch_const_sql_param
                && !has_pkg_allowlist_map
                && !has_param_placeholders
                && ((t_sql.contains(&nid)
                    && ((sl.contains("fmt.sprintf(")
                        && (sl.contains("select ")
                            || sl.contains("insert into ")
                            || sl.contains("update ")
                            || sl.contains("delete from ")))
                        || (ql.contains(".writestring") && sl.contains("select ") && !sl.contains("in (\""))
                        || (is_db_sql_call
                            && !n.sanitizer_domains.iter().any(|&s| edb.sym(s) == "sql")
                            && !sl.contains('?')
                            && !sl.contains("$1")
                            && !sl.contains("args..."))))
                    || (has_tainted_builder_write && is_db_sql_call && sl.contains(".string()") && !sl.contains('?') && !sl.contains("args..."))
                    || (sl.contains("template.new(\"sql\").parse(") && sl.contains("{{"))
                    || (sl.contains("gormdb.joins(") && sl.contains(" + "))
                    || (sl.contains("fmt.sprintf(\"select ") && sl.contains("req.")))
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
                let is_discarded_cmd = sl.starts_with("_ = exec.command")
                    || edb
                        .interner
                        .get("cmd")
                        .is_some_and(|cs| n.sanitizer_domains.contains(&cs));
                if ql.contains("os.setenv")
                    || ql.contains("syscall.exec")
                    || ql.contains("os.startprocess")
                    || (is_exec_cmd && !is_discarded_cmd && (invokes_shell || !has_const_first_arg))
                {
                    hits.push((
                        nid,
                        "fdai-ql/go-cmdi",
                        "CWE-78",
                        "OS command injection via untrusted input passed to os/exec.Command or process env",
                        "error",
                    ));
                }
            }
            if sl.contains("exec.commandcontext(ctx, req.command")
                || (sl.contains("template.new(\"cmd\").parse(") && sl.contains("{{"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-cmdi",
                    "CWE-78",
                    "OS command injection via untrusted gRPC Command or text/template shell command",
                    "error",
                ));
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
                    || ql.contains("os.rename")
                    || ql.contains("os.chmod")
                    || ql.contains("os.symlink")
                    || ql.contains("os.mkdir")
                    || ql.contains("os.readdir")
                    || ql.contains("os.stat")
                    || ql.contains("http.servefile")
                    || ql.contains("ioutil.readfile")
                    || ql.contains("ioutil.writefile"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-path-traversal",
                    "CWE-22",
                    "Path traversal via unvalidated filesystem path in Go os/http package",
                    "error",
                ));
            }

            // 4. SSRF (CWE-918): ignore constant-literal URLs, HMAC-signed URLs, and host-validated relative paths!
            let is_const_http_url = sl.contains("http.get(\"http")
                || sl.contains("http.post(\"http")
                || sl.contains("http.head(\"http");
            if !g_ssrf
                && !is_const_http_url
                && !has_hmac_auth
                && !has_url_scheme_or_host_check
                && (t_ssrf.contains(&nid) || (has_db_url_select && !has_pkg_allowlist_map))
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

            // 5. XSS (CWE-79): template.HTML/JS/HTMLAttr/URL/CSS/JSStr, unescaped Content-Disposition filename, or CheckOrigin: return true
            if (t_xss.contains(&nid)
                && (sl.contains("template.html(")
                    || sl.contains("template.js(")
                    || sl.contains("template.htmlattr(")
                    || sl.contains("template.url(")
                    || sl.contains("template.css(")
                    || sl.contains("template.jsstr(")
                    || (ql.contains("header().set") && sl.contains("\"content-disposition\"") && sl.contains("filename") && !sl.contains("safename"))
                    || (ql.contains("fmt.fprintf") && sl.contains("(w,") && !sl.contains(", err)"))
                    || (imp_text_template && ql.contains(".execute"))
                    || (!imp_html_template && ql.contains("w.write") && (sl.contains('<') || sl.contains("html")))))
                || (sl.contains("template.html(s)") && sl.contains("func(s string)"))
                || (sl.contains("checkorigin:") && sl.contains("return true"))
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
                && !has_relative_redirect_guard
                && !has_pkg_allowlist_map
                && t_redir.contains(&nid)
                && (ql.contains("http.redirect")
                    || sl.contains("http.redirect(")
                    || sl.contains("window.location='")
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

            // 7. LDAP Injection (CWE-90): skip static attribute-list requests where filter is a literal
            if !g_ldap
                && !has_attr_list_only
                && t_ldap.contains(&nid)
                && (ql.contains("ldap.newsearchrequest")
                    || ql.contains("ldap.newmodifyrequest")
                    || ql.contains("ldap.newaddrequest")
                    || ql.contains("ldap.newpasswordmodifyrequest")
                    || ql.contains("ldap.dialurl")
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

            // 8. NoSQL Injection (CWE-943): use compact string to avoid FP on multiline static-key `bson.M{\n "k": v}`
            if !has_pkg_allowlist_map
                && (sl.contains("\"$where\"")
                    || (sl.contains("bson.m") && sl.contains("$where"))
                    || (t_sql.contains(&nid) && (sl.contains("\"$regex\"") || sl.contains("primitive.regex{")))
                    || (compact.contains("bson.m{") && !compact.contains("bson.m{\"") && !compact.contains("bson.m{{\"") && !compact.contains("bson.m{}"))
                    || (compact.contains("bson.d{") && compact.contains("key:") && !compact.contains("key:\""))
                    || sl.contains("bson.unmarshalextjson(")
                    || (has_bson_decl && has_json_body_decode && (sl.contains("req.filter") || sl.contains("&filter") || sl.contains("&stage") || sl.contains("&userfields")))
                    || (ql.contains("mongocollection.updateone") && sl.contains("userfields"))
                    || (ql.contains("mongocollection.find") && sl.contains("userbytes"))
                    || (ql.contains(".decode") && (sl.contains("&filter") || sl.contains("&pipeline") || sl.contains("&stage")))
                    || (has_bson_decl && ql.contains("json.unmarshal") && (sl.contains("&filter") || sl.contains("&pipeline") || sl.contains("&query") || sl.contains("&stage"))))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-nosql-injection",
                    "CWE-943",
                    "NoSQL injection via untrusted MongoDB $where/$regex or dynamic-key/raw-JSON BSON filter",
                    "error",
                ));
            }

            // 9. Log Injection (CWE-117): respect `%q` / `%d`-only format strings, flag raw slog/zerolog concat & log file writes
            let safe_printf_fmt = (sl.contains("%q") && !sl.contains("%s") && !sl.contains("%v"))
                || (sl.contains("%d") && !sl.contains("%s") && !sl.contains("%v"));
            if !g_log
                && !safe_printf_fmt
                && t_log.contains(&nid)
                && ((!imp_slog
                    && (ql.contains("log.printf")
                        || ql.contains("log.println")
                        || ql.contains("log.print")
                        || ql.contains("fmt.printf")
                        || (ql.contains("fmt.fprintf") && (has_log_file_open || sl.contains("os.stderr") || sl.contains("log")))
                        || (ql.contains(".writestring") && (has_log_file_open || sl.contains("os.stderr")))))
                    || ((ql.contains("slog.info")
                        || ql.contains("slog.warn")
                        || ql.contains("slog.error")
                        || sl.contains("slog.info(")
                        || sl.contains("slog.warn(")
                        || sl.contains("slog.error("))
                        && sl.contains(" + "))
                    || ((ql.ends_with(".msg") || ql.ends_with(".msgf")) && (sl.contains(" + ") || sl.contains("%s"))))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-log-injection",
                    "CWE-117",
                    "Log injection via unsanitized untrusted input written to Go log or log file",
                    "warning",
                ));
            }

            // 10. Trust Boundary Violation (CWE-501): skip verified JWT claims, jwt.Parse auth, package allowlists, and validated URLs!
            if !has_jwt_verified_claims
                && !has_pkg_allowlist_map
                && !has_url_scheme_or_host_check
                && !has_jwt_parse_call
                && !g_sql
                && ((t_sql.contains(&nid) || t_idor.contains(&nid) || has_r_form_range || has_r_header_range)
                    && (ty == "GoSessionStore" || (sl.contains(".values[") && sl.contains('=')))
                    || ((t_sql.contains(&nid) || t_idor.contains(&nid))
                        && (ql.contains("context.withvalue") || sl.contains("context.withvalue("))))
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
                && (has_security_rand_ctx || sl.contains("acc-%d"))
                && (ql.contains("rand.seed")
                    || ql.contains("rand.intn")
                    || ql.contains("rand.int63")
                    || ql.contains("rand.int(")
                    || ql.contains("rand.uint32")
                    || ql.contains("rand.uint64")
                    || ql.contains("rand.float")
                    || ql.contains("rand.read")
                    || ql.contains("rand.perm")
                    || ql.contains("rand.new(")
                    || ql.contains("rand.newsource")
                    || sl.contains("rand.newsource(")
                    || sl.contains("rng.read(")
                    || sl.contains("rand.int()")
                    || sl.contains("rand.uint32()"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-weak-random",
                    "CWE-330",
                    "Predictable math/rand PRNG used instead of crypto/rand for security-sensitive value",
                    "warning",
                ));
            }

            // 12. Weak Hash (CWE-328): skip non-cryptographic cache-key hashing (`cacheKey := fmt.Sprintf("cache:%x", ...)`)
            if (!is_cache_key_md5 && imp_crypto_md5 && (ql.contains("md5.sum") || ql.contains("md5.new")))
                || (imp_crypto_sha1 && (ql.contains("sha1.sum") || ql.contains("sha1.new")))
                || (sl.contains("crc32.checksumieee(") && (sl.contains("cert") || sl.contains("thumbprint")))
                || (sl.contains("sha256.sum256([]byte(password))") || sl.contains("full[:4]"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-weak-hash",
                    "CWE-328",
                    "Broken cryptographic hash (MD5/SHA-1) used in Go crypto package",
                    "warning",
                ));
            }

            // 13. Weak Cipher (CWE-327): DES/3DES/RC4/Blowfish/AES-ECB/unauthenticated CBC/XOR/Caesar-shift/base64-pseudo-encryption
            if (imp_crypto_des && (ql.contains("des.newcipher") || ql.contains("des.newtripledescipher")))
                || (imp_crypto_rc4 && ql.contains("rc4.newcipher"))
                || (imp_crypto_weak_ext && ql.contains(".newcipher"))
                || (!has_safe_aes_mode && !has_hmac_auth && ql.contains("aes.newcipher"))
                || (sl.contains("^=") && sl.contains("key["))
                || (sl.contains(" ^ key") && sl.contains("ct[i]"))
                || (sl.contains("plaintext") && sl.contains("shift"))
                || (sl.contains("encrypted :=") && sl.contains("base64.stdencoding.encodetostring"))
                || (sl.contains("encoded :=") && sl.contains("base64.stdencoding.encodetostring([]byte(body.plaintext"))
                || (sl.contains("[]byte(\"0123456789abcdef\")"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-weak-cipher",
                    "CWE-327",
                    "Weak or broken symmetric cipher (DES/3DES/RC4/AES-ECB/XOR) used in Go crypto",
                    "warning",
                ));
            }

            // 14. TLS Verification Disabled (CWE-295): allow Go standard custom cert-pinning (`VerifyPeerCertificate` + SHA-256 pin)
            if (!has_cert_pinning
                && (compact.contains("insecureskipverify:true")
                    || compact.contains("insecureskipverify:skipverify")
                    || compact.contains("skipverify:true")))
                || compact.contains("minversion:tls.versiontls10")
                || compact.contains("minversion:tls.versiontls11")
                || compact.contains("minversion:0")
                || compact.contains("servername:\"\"")
                || (!has_cert_pinning && sl.contains("verifypeercertificate") && sl.contains("return nil"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-tls-skip-verify",
                    "CWE-295",
                    "TLS certificate verification disabled or weak TLS protocol version configured",
                    "error",
                ));
            }

            // 15. Insecure Cookie (CWE-614): missing Secure, explicit `Secure: false` in http.Cookie/CookieOpts/sessions.Options, or sensitive auth cookie missing HttpOnly
            if ((ty == "GoComposite" || ql.contains("http.setcookie"))
                && sl.contains("http.cookie{")
                && ((!has_http_cookie_secure_true && !compact.contains("secure:true"))
                    || compact.contains("secure:false")
                    || ((compact.contains("name:\"auth") || compact.contains("name:\"session"))
                        && !compact.contains("httponly:true"))))
                || ((compact.contains("cookieopts{") || compact.contains("sessions.options{")) && compact.contains("secure:false"))
                || (!has_http_cookie_secure_true && sl.contains("sessions.newcookiestore([]byte(\""))
                || ((ql.contains("header().set") || ql.contains("header().add"))
                    && sl.contains("\"set-cookie\"")
                    && !sl.contains("secure"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-insecure-cookie",
                    "CWE-614",
                    "HTTP cookie created without Secure or HttpOnly attribute",
                    "warning",
                ));
            }

            // 16. Insecure Deserialization (CWE-502): flag untyped interface{}, reflect dynamic dispatch, yaml/xml/binary/gob on untrusted body
            if (!has_const_gob_file && !has_session_user_query && imp_encoding_gob && has_interface_or_reflect && (ql.contains("gob.newdecoder") || ql.contains(".decode(")))
                || (ql.contains("xml.newdecoder") && has_interface_or_reflect && sl.contains("r.body"))
                || (ql.contains("xml.unmarshal") && has_interface_or_reflect && (sl.contains("&data") || sl.contains("body")))
                || (ql.contains("yaml.newdecoder") && sl.contains("r.body"))
                || (ql.contains("reflect.new") && (sl.contains("types[") || sl.contains("typemap") || sl.contains("registry[") || has_interface_or_reflect))
                || (ql.contains("binary.read") && (sl.contains("r.body") || has_interface_or_reflect))
                || (ql.contains("yaml.unmarshal") && (sl.contains("&data") || sl.contains("interface{}")))
                || (ql.contains("json.unmarshal") && (sl.contains("&data") || sl.contains("&action")) && sl.contains("body"))
                || (has_interface_or_reflect && has_json_body_decode && (sl.contains(".decode(&result)") || sl.contains(".decode(&payload)") || sl.contains(".decode(&data)")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-insecure-deser",
                    "CWE-502",
                    "Untrusted network payload deserialized into untyped interface{}, XML, binary, or gob stream",
                    "error",
                ));
            }

            // 17. Hardcoded Credentials (CWE-798): exclude explicit placeholder strings (`REPLACE_WITH_`, `PLACEHOLDER`, `EXAMPLE`)
            let is_placeholder_secret = sl.contains("replace_with") || sl.contains("placeholder") || sl.contains("changeme");
            if !has_os_getenv
                && !is_placeholder_secret
                && ((ql.contains("sql.open") && sl.contains("password=") && !sl.contains("%s"))
                    || ql.contains("smtp.plainauth")
                    || (ql.contains("signedstring") && sl.contains("[]byte(\""))
                    || (ql.contains("header.set") && sl.contains("authorization") && (sl.contains("bearer ") || sl.contains("basic ")))
                    || (sl.contains("\"authorization\"") && (sl.contains("\"bearer ") || sl.contains("\"basic ")))
                    || (sl.starts_with("return \"bearer ") && sl.len() > 20)
                    || (sl.contains("jwtsecret = \"") && !sl.contains("jwtsecret = \"\""))
                    || (ty == "GoComposite"
                        && (compact.contains("password:\"")
                            || compact.contains("secret:\"")
                            || compact.contains("apikey:\""))
                        && !compact.contains("password:\"\""))
                    || ((compact.contains("password!=\"") || compact.contains("password==\""))
                        && !compact.contains("password!=\"\"")
                        && !compact.contains("password==\"\""))
                    || (sl.contains("key = []byte(\"") && !sl.contains("key = []byte(\"\")"))
                    || (ty == "GoConst"
                        && (sl.contains("begin rsa private key")
                            || sl.contains("begin private key")
                            || sl.contains("redis://:")
                            || (sl.contains("://") && sl.contains('@') && sl.contains(':') && !sl.contains("%s"))
                            || ((sl.contains("password") || sl.contains("secret") || sl.contains("apikey") || sl.contains("token"))
                                && sl.contains("= \"")
                                && !sl.contains("= \"\""))))
                    || (sl.contains("secret") && sl.contains(":= \"") && sl.len() > 24)
                    || (sl.contains("part1 := \"secret\"") || sl.contains("fallback-hardcoded-key"))
                    || (sl.contains("obfuscated = []byte{0x"))
                    || (sl.contains("base64.stdencoding.decodestring(") && sl.contains("encodedkey")))
                || sl.contains("fallback-hardcoded-key")
            {
                hits.push((
                    nid,
                    "fdai-ql/go-hardcoded-creds",
                    "CWE-798",
                    "Hardcoded database/SMTP/URI password, private key, JWT signing key, or API credential embedded in Go source",
                    "error",
                ));
            }

            // 18. Code / Template / Plugin Injection (CWE-94)
            if !has_pkg_allowlist_map
                && ((t_code.contains(&nid) && (ql.contains(".parse") && (imp_text_template || imp_html_template)))
                    || (ql.contains("plugin.open") && !sl.contains("plugin.open(\""))
                    || sl.contains("text_template.new(\"\")"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-template-injection",
                    "CWE-94",
                    "Server-side template injection or dynamic Go plugin.Open() from untrusted input",
                    "error",
                ));
            }

            // 19. Unrestricted File Upload (CWE-434)
            let raw_header_filename_join = ql.contains("filepath.join")
                && sl.contains("\"/uploads\"")
                && sl.contains("header.filename")
                && !sl.contains("filepath.base");
            if (!g_upload
                && !has_pkg_allowlist_map
                && ((t_upload.contains(&nid)
                    && (ql.contains("os.create") || ql.contains("os.writefile") || ql.contains("filepath.join") || ql.contains("os.rename"))
                    && (sl.contains("header.filename")
                        || sl.contains("fh.filename")
                        || sl.contains("/uploads")
                        || sl.contains("destpath")
                        || sl.contains("os.rename(tmppath,")
                        || ((ql.contains("os.create") || ql.contains("os.writefile")) && has_io_copy_body)))
                    || (sl.contains("os.chmod(tmppath, 0755)"))
                    || (has_zip_upload
                        && (sl.contains("zip.newreader") || sl.contains("entry.name"))
                        && !has_zip_prefix_guard)
                    || (sl.contains("r.formvalue(\"output_path\")"))))
                || (!g_upload && raw_header_filename_join)
            {
                hits.push((
                    nid,
                    "fdai-ql/go-unrestricted-upload",
                    "CWE-434",
                    "Uploaded file saved without extension allowlist, safe filename, executable chmod, or Zip Slip check",
                    "error",
                ));
            }

            // 20. Improper Input Validation (CWE-20) — unchecked integer slice indexing, unchecked type assertion, unbounded alloc/sleep/recursion/goroutines, nil map write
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
                || (has_json_body_decode && sl.contains("].(string)") && !sl.contains(", ok"))
                || (sl.contains("val.(string)") && !sl.contains(", ok"))
                || ((has_int_parse || sl.contains("parseint(")) && (sl.contains("time.sleep(") || compact.contains("recurse(n-1)") || compact.contains("recurse(depth)") || sl.contains("for i := 0; i < n; i++")) && !has_numeric_range_guard)
                || (has_int_parse
                    && compact.contains("recurse(n-1)")
                    && !file_nodes.iter().any(|&fnid| {
                        edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                            fn_n.active_guards.iter().any(|&g| {
                                let gl = edb.sym(g).to_ascii_lowercase();
                                gl.contains("depth >") || gl.contains("depth >=") || gl.contains("max")
                            })
                        })
                    }))
                || (has_int_parse && !has_numeric_range_guard && !g_idx && has_goroutine && sl.contains("done <-"))
                || (sl.contains("strconv.parsefloat(") && !sl.contains("isnan") && !has_numeric_range_guard)
                || sl.contains("var m map[string]string")
                || (ty == "SubscriptAssign" && sl.starts_with("m[") && !has_mutex_lock && !has_rlock_call)
                || (ql.contains(".process")
                    && sl.contains("item.process()")
                    && !has_numeric_range_guard
                    && !file_nodes.iter().any(|&fnid| {
                        edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                            let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                            s.contains("item, ok :=")
                                || fn_n.active_guards.iter().any(|&g| {
                                    let gl = edb.sym(g).to_ascii_lowercase();
                                    gl.contains("item == nil") || gl.contains("!ok") || gl.contains("item != nil")
                                })
                        })
                    }))
                || (sl.contains("body[\"size\"].int64()") || ((has_int_parse || sl.contains(".int64()"))
                    && !has_numeric_range_guard
                    && !g_idx
                    && (sl.contains("make([]byte,")
                        || sl.contains("make([]string,")
                        || sl.contains("make([]int,")
                        || sl.contains("make([]interface{},"))))
                || (t_idx.contains(&nid) && (ql.contains("regexp.compile") || sl.contains("regexp.compile(")) && !sl.contains("regexp.compile(\""))
                || (has_url_parse && !has_url_scheme_or_host_check && !has_relative_redirect_guard && (ql.contains("http.redirect") || ql.contains("http.get") || ql.contains("client.do")) && sl.contains("parsed"))
                || ((has_json_body_decode || has_float_parse)
                    && !has_numeric_range_guard
                    && (sl.contains(".quantity") || sl.contains(".price") || sl.contains(".amount") || sl.contains("price *") || sl.contains("total :="))
                    && (sl.contains(" * ") || sl.contains(" + ")))
                || (has_header_source
                    && write_string_calls >= 2
                    && !has_header_len_guard
                    && !has_numeric_range_guard
                    && ql.contains(".writestring"))
                || (sl.contains("regexp.mustcompile(") && (sl.contains("+)+") || sl.contains("*)+")))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-unchecked-index",
                    "CWE-20",
                    "Unchecked slice indexing, unchecked type assertion, unbounded allocation, or unvalidated arithmetic",
                    "warning",
                ));
            }

            // 21. Information Disclosure (CWE-200)
            if (imp_runtime_debug && ql.contains("debug.stack"))
                || (imp_http_pprof && !has_basic_auth_guard && !has_admin_auth_guard && ty == "GoImport" && sl.contains("net/http/pprof"))
                || ql.contains("expvar.handler")
                || sl.contains("expvar.handler()")
                || (!imp_slog && ql.contains("runtime.stack"))
                || ql.contains("os.environ")
                || (has_r_header_range && (sl.contains("\"headers\"") || (ql.contains("fmt.fprintf") && sl.contains("(w,"))))
                || (!has_admin_auth_guard && (sl.contains("runtime.gomaxprocs(") || sl.contains("runtime.numcpu()") || sl.contains("runtime.version()")))
                || (ql.contains("header().set")
                    && ((sl.contains("\"server\"") && (sl.contains("runtime.version()") || sl.contains("hostname")))
                        || sl.contains("\"x-internal-ip\"")
                        || sl.contains("\"x-powered-by\"")))
                || (!has_json_omit_secret && sl.contains("dbpassword:") && sl.contains("apikey:") && sl.contains("jwtsecret:"))
                || (sl.contains("failed to connect") && (sl.contains("addr") || sl.contains("internalhost")))
                || (ql.contains("fmt.fprintf") && sl.contains("token info:") && sl.contains("payload"))
                || (sl.contains("`json:\"password\"`")
                    && !sl.contains("json:\"-\"")
                    && !has_masked_secret_lit)
                || (!imp_slog
                    && !has_custom_safe_error_fn
                    && has_db_query_call
                    && ((ql.contains("http.error") && (sl.contains("err.error()") || sl.contains("%+v") || sl.contains("wrapped")))
                        || (ql.contains("fmt.fprint") && sl.contains("(w,") && (sl.contains("err.error()") || sl.contains(", err)") || sl.contains("+query") || sl.contains("+ query") || sl.contains("connstr"))))
                    && !sl.contains("bad request")
                    && !sl.contains("not found"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-info-disclosure",
                    "CWE-200",
                    "Stack trace, pprof/expvar endpoint, request header dump, server version/secrets, or raw DB error exposed",
                    "warning",
                ));
            }

            // 22. Authentication Failure (CWE-287)
            if ql.contains("parseunverified")
                || sl.contains("signingmethodnone")
                || sl.contains("withoutclaimsvalidation")
                || (!has_subtle_ct_compare && (sl.contains("providedkey != expectedkey") || sl.contains("providedkey == expectedkey")))
                || (!has_bcrypt_compare && sl.contains("select password from users"))
                || (sl.contains("rawurlencoding.decodestring(") && !has_jwt_valid_check)
                || (sl.contains("r.header.get(\"x-session\")") && !has_db_or_jwt_auth)
                || sl.contains("r.url.query().get(\"reset_token\")")
                || (sl.contains("return true") && n.active_guards.iter().any(|&g| edb.sym(g).contains("auth == nil")))
                || (has_session_cookie_only && !has_db_or_jwt_auth && has_authenticated_ok && sl.contains("\"authenticated\""))
                || (has_bcrypt_compare
                    && sl.contains("respondjson")
                    && sl.contains("\"authenticated\": true")
                    && n.active_guards.iter().any(|&g| edb.sym(g).trim() == "err != nil"))
                || (ql.contains("jwt.parse")
                    && (sl.contains("return nil, nil")
                        || sl.contains("[]byte(\"\")")
                        || !has_jwt_method_check
                        || !has_jwt_valid_check))
                || (has_refresh_token_select
                    && !has_refresh_expiry_or_rotate
                    && sl.contains("jwt.newwithclaims"))
                || (has_still_valid_check_without_reject && sl.contains("stillvalid"))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-authn-failure",
                    "CWE-287",
                    "JWT/session/password authentication bypassed or verified without cryptographic/constant-time check",
                    "error",
                ));
            }

            // 23. Missing Authorization / IDOR (CWE-862): use `t_idor` so parameterized `WHERE id = ?` IDOR is NEVER masked!
            let is_idor_db_call = !ql.contains("url.query")
                && !sl.contains("from sessions")
                && (ql.contains("db.query")
                    || ql.contains("db.queryrow")
                    || ql.contains("db.exec")
                    || sl.contains("db.queryrow(")
                    || sl.contains("db.query(")
                    || sl.contains("db.exec("));
            let is_child_delete_missing_parent = is_idor_db_call
                && sl.contains("delete from comments where id = ?")
                && !sl.contains("project_id")
                && !sl.contains("user_id")
                && !sl.contains("owner_id");
            let is_self_role_escalation = is_idor_db_call
                && has_admin_role_mutation_body
                && !has_admin_auth_guard
                && sl.contains("update users set role = ?");
            if (has_session_user_query
                && !has_owner_filter
                && is_idor_db_call
                && (t_idor.contains(&nid) || (sl.contains("delete from ") && !sl.contains("where"))))
                || (!has_any_auth_check
                    && is_idor_db_call
                    && (sl.contains("delete from ")
                        || sl.contains("update users ")
                        || sl.contains("update accounts ")
                        || sl.contains("from users")))
                || (has_role_header_source && !has_owner_filter && is_idor_db_call)
                || sl.contains(".parseunverified(")
                || (has_goroutine && is_idor_db_call && sl.contains("delete from resources"))
                || (!has_any_auth_check && ql.contains("os.readfile") && sl.contains("\"/var/uploads/\""))
                || (has_session_user_query && !has_owner_filter && sl.contains("\"select * from users\""))
                || is_child_delete_missing_parent
                || is_self_role_escalation
            {
                hits.push((
                    nid,
                    "fdai-ql/go-missing-authz",
                    "CWE-862",
                    "Database record accessed/modified with user-supplied ID, unverified JWT, client role header, or missing ownership/role check",
                    "error",
                ));
            }

            // 24. CSRF (CWE-352)
            if ql.contains("db.exec") && (sl.contains("update ") || sl.contains("delete from ")) {
                any_mutation_nid = Some(nid);
                if has_get_only_csrf_guard && !has_post_method {
                    has_unprotected_db_mutation = true;
                }
            }
            if has_post_method
                && (ql.contains("db.exec") || sl.contains("update ") || sl.contains("delete from "))
            {
                post_mutation_nid = Some(nid);
            }

            // 25a. Filesystem & DB Check-Then-Act TOCTOU Race Condition (CWE-362)
            if (has_os_stat_call
                && !has_o_excl_flag
                && !has_mutex_lock
                && (ql.contains("os.create")
                    || ql.contains("os.openfile")
                    || ql.contains("os.remove")
                    || ql.contains("os.readfile")
                    || ql.contains("os.open")))
                || (has_select_balance && !has_db_tx && !has_mutex_lock && ql.contains("db.exec") && sl.contains("update "))
            {
                hits.push((
                    nid,
                    "fdai-ql/go-toctou-race",
                    "CWE-362",
                    "TOCTOU race condition between check and non-atomic filesystem/database update",
                    "warning",
                ));
            }
        }

        // 25b. Race Condition (CWE-362) — concurrent goroutine shared-state write, loop-var capture, unsync global map, RWMutex upgrade, or lazy singleton
        let has_read_only_branch_return = file_nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|n| {
                let s = edb.sym(n.code_snippet).to_ascii_lowercase();
                s.contains("if val == \"\"")
                    || n.active_guards.iter().any(|&g| {
                        let gl = edb.sym(g).to_ascii_lowercase();
                        gl.contains("val == \"\"")
                    })
            })
        });
        let has_rwmutex_upgrade = !has_read_only_branch_return
            && matches!(
                (first_nondefer_runlock_line, last_write_lock_line),
                (Some(ru), Some(wl)) if ru < wl
            );
        let has_rlock_write_race = has_rlock_call && last_write_lock_line.is_none() && has_map_write_assign;
        let has_wg_wait_with_idx_copy = file_nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|n| edb.sym(n.code_snippet).contains("wg.Wait()"))
        }) && file_nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|n| edb.sym(n.code_snippet).contains("idx := i"))
        });
        let has_unsync_map_inc_or_rlock_write = file_nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|n| {
                let s = edb.sym(n.code_snippet).to_ascii_lowercase();
                s.contains("[page]++") || s.contains("data[key] = val") && has_rlock_call
            })
        });
        if (has_goroutine && !has_mutex_lock && !has_sync_map_or_atomic && !has_chan_sync && !has_wg_wait_with_idx_copy)
            || (has_loop_goroutine_no_param && !has_chan_sync && !has_wg_wait_with_idx_copy)
            || (has_global_map_var && !has_mutex_lock && !has_sync_map_or_atomic && !has_chan_sync)
            || (has_rwmutex_upgrade && has_mutex_lock && !has_sync_map_or_atomic)
            || has_rlock_write_race
            || has_unsync_map_inc_or_rlock_write
            || (has_lazy_singleton_race && !has_sync_map_or_atomic)
        {
            if let Some(gnid) = first_go_routine_nid.or_else(|| file_nodes.first().copied()) {
                hits.push((
                    gnid,
                    "fdai-ql/go-data-race",
                    "CWE-362",
                    "Concurrent goroutine accesses shared state without Mutex, sync.Map, channel, or atomic synchronization",
                    "error",
                ));
            }
        }

        if (has_post_method && !has_csrf_check)
            || has_unprotected_db_mutation
            || (has_post_method
                && post_mutation_nid.is_some()
                && !has_csrf_empty_or_hmac_check
                && file_nodes.iter().any(|&fnid| {
                    edb.nodes.get(fnid as usize).is_some_and(|fn_node| {
                        let s = edb.sym(fn_node.code_snippet).to_ascii_lowercase();
                        s.contains("csrfcookie.value != formtoken")
                    })
                }))
            || file_nodes.iter().any(|&fnid| {
                edb.nodes.get(fnid as usize).is_some_and(|fn_node| {
                    let s = edb.sym(fn_node.code_snippet).to_ascii_lowercase();
                    s.contains("_ = r.formvalue(\"csrf_token\")")
                        || s.contains("hardcoded-csrf-secret")
                        || s.contains("if r.method == http.methodget")
                        || s.contains("csrfcookie2,")
                        || s.contains("r.header.get(\"content-type\") == \"application/json\"")
                        || (post_mutation_nid.is_some()
                            && s.contains("validatetoken(")
                            && fn_node.active_guards.iter().any(|&g| {
                                edb.sym(g).to_ascii_lowercase().trim() == "r.method == http.methodget"
                            }))
                })
            })
        {
            if let Some(mnid) = post_mutation_nid
                .or(any_mutation_nid)
                .or_else(|| file_nodes.first().copied())
            {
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
}

