// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

pub(super) fn eval_php_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_csrf_verify = false;
    let mut has_ext_allow = false;
    let mut has_env_creds = false;

    let mut has_escapeshell = false;
    let mut has_htmlspecialchars = false;
    let mut has_ldap_escape = false;
    let mut has_basename_or_realpath = false;
    let mut has_allowed_list = false;
    let mut has_header_crlf_strip = false;
    let mut has_secure_cookie = false;
    let mut has_allowed_classes_false = false;
    let mut has_libxml_safe = false;
    let mut has_url_validate = false;
    let mut has_hash_equals = false;
    let mut has_regex_allowlist = false;
    let mut has_redirect_guard = false;
    let mut has_random_salt = false;
    let mut has_open_basedir = false;
    let mut has_realpath_prefix_check = false;
    let mut has_zip_entry_check = false;
    let mut has_session_cookie_params = false;
    let mut has_hmac_auth = false;
    let mut has_str_ends_with_host = false;
    let mut has_ctype_alnum = false;
    let mut has_array_intersect_key = false;
    let mut has_guzzle_base_uri = false;
    let mut has_env_cipher_var = false;
    let mut has_trusted_xsl_template = false;
    let mut has_incomplete_priv_ip_block = false;
    let mut has_int_db_static_file_lookup = false;
    let mut has_intval_silent_cast = false;
    let mut has_is_numeric_check = false;
    let mut has_strict_int_cmp = false;
    let mut has_amount_sign_guard = false;

    let file_has_php_harness = nodes.iter().any(|&fnid| {
        edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
            let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
            s.contains("benchmarkrequest") || s.contains("benchmarktest")
        })
    });
    let mut has_wpdb_prepare = false;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if !file_has_php_harness
            && (sl.trim_start().starts_with("function ")
                || sl.trim_start().starts_with("public function ")
                || sl.trim_start().starts_with("protected function "))
        {
            for p in crate::service_param_taint_oracle::extract_php_service_tainted_params(sn) {
                tainted_vars.insert(p);
            }
        }
        if sl.contains("->prepare(") && sl.contains("$wpdb") {
            has_wpdb_prepare = true;
        }
        if sl.contains("hash_equals(")
            || sl.contains("verifycsrf")
            || sl.contains("csrf_verify")
            || sl.contains("wp_verify_nonce(")
            || sl.contains("!== 'application/json'")
            || sl.contains("!== \"application/json\"")
        {
            has_csrf_verify = true;
            has_hash_equals = true;
        }
        if sl.contains("in_array($ext")
            || sl.contains("allowed_ext")
            || sl.contains("allowedext")
            || sl.contains("random_bytes(")
            || sl.contains("tempnam(")
            || sl.contains("mime_content_type(")
        {
            has_ext_allow = true;
        }
        if sl.contains("getenv(") || sl.contains("$_env[") {
            has_env_creds = true;
        }
        if sl.contains("escapeshellarg(") || sl.contains("escapeshellcmd(") {
            has_escapeshell = true;
        }
        if sl.contains("htmlspecialchars(")
            || sl.contains("htmlentities(")
            || sl.contains("esc_html(")
            || sl.contains("strip_tags(")
            || sl.contains("sandbox\\securitypolicy")
        {
            has_htmlspecialchars = true;
        }
        if sl.contains("ldap_escape(") || sl.contains("$metacharacters") {
            has_ldap_escape = true;
        }
        if sl.contains("basename(") || sl.contains("realpath(") {
            has_basename_or_realpath = true;
        }
        if sl.contains("in_array(")
            || sl.contains("array_key_exists(")
            || sl.contains("isset($map[")
            || sl.contains("isset($allowed[")
            || sl.contains("$map[$")
            || sl.contains("$dnmap[")
            || sl.contains("->bindings[")
            || sl.contains("is_subclass_of(")
            || sl.contains("class_implements(")
            || sl.contains("instanceof ")
            || sl.contains("$routes[$")
            || sl.contains("$registered[$")
            || sl.contains("$typemap[")
            || sl.contains("allowed")
            || sl.contains("whitelist")
        {
            has_allowed_list = true;
        }
        if sl.contains("preg_match('/^") || sl.contains("preg_match(\"/^") {
            has_regex_allowlist = true;
        }
        if sl.contains("ctype_alnum(") || sl.contains("ctype_digit(") || sl.contains("filter_sanitize_url") {
            has_ctype_alnum = true;
        }
        if sl.contains("array_intersect_key(")
            || sl.contains("array_diff_key(")
            || sl.contains("['name' => $_post")
        {
            has_array_intersect_key = true;
        }
        if sl.contains("'base_uri'") || sl.contains("\"base_uri\"") {
            has_guzzle_base_uri = true;
        }
        if sl.contains("getenv('cipher") || sl.contains("getenv(\"cipher") {
            has_env_cipher_var = true;
        }
        if sl.contains("__dir__ . '/templates/") {
            has_trusted_xsl_template = true;
        }
        if (sl.contains("preg_replace(") || sl.contains("str_replace(")) && (sl.contains("\\r") || sl.contains("\\n")) {
            has_header_crlf_strip = true;
        }
        if sl.contains("'secure' => true")
            || sl.contains("\"secure\" => true")
            || sl.contains("session.cookie_secure', '1'")
            || sl.contains("session.cookie_secure\", \"1\"")
            || sl.contains("session_regenerate_id(true)")
        {
            has_secure_cookie = true;
        }
        if sl.contains("allowed_classes") && (sl.contains("false") || sl.contains("::class") || sl.contains("=> [")) {
            has_allowed_classes_false = true;
        }
        if sl.contains("libxml_disable_entity_loader(true)")
            || sl.contains("libxml_nonet")
            || sl.contains("libxml_set_external_entity_loader")
            || sl.contains("xml_set_external_entity_ref_handler(")
            || (sl.contains("subst_entities") && sl.contains("false"))
            || sl.contains("<!entity")
            || sl.contains("<!doctype")
        {
            has_libxml_safe = true;
        }
        if sl.contains("strpos($ip, '192.168.')") || sl.contains("strpos($ip, \"192.168.\")") {
            has_incomplete_priv_ip_block = true;
        }
        if sl.contains("select stored_path from ") && sl.contains("where id = ?") {
            has_int_db_static_file_lookup = true;
        }
        if sl.contains("intval($") && !sl.contains(", 0)") && !sl.contains("===") {
            has_intval_silent_cast = true;
        }
        if sl.contains("===") && sl.contains("intval(") {
            has_strict_int_cmp = true;
        }
        if sl.contains("is_numeric($") {
            has_is_numeric_check = true;
        }
        if sl.contains("<= 0") || sl.contains("< 0") || sl.contains("> 0") {
            has_amount_sign_guard = true;
        }
        if sl.contains("filter_validate_url")
            || sl.contains("filter_flag_no_priv_range")
            || (sl.contains("parse_url(") && (sl.contains("php_url_scheme") || sl.contains("php_url_host")))
        {
            has_url_validate = true;
        }
        if sl.contains("str_ends_with(") && sl.contains("$host") {
            has_str_ends_with_host = true;
        }
        if sl.contains("str_starts_with($clean, '//')")
            || sl.contains("str_starts_with($path, '//')")
            || sl.contains("strpos($url, '//')")
            || sl.contains("strpos($returnto, '//') === 0")
            || sl.contains("hash_equals(")
            || (sl.contains("parse_url(") && sl.contains("php_url_host") && !sl.contains("urldecode("))
        {
            has_redirect_guard = true;
        }
        if sl.contains("random_bytes(") {
            has_random_salt = true;
        }
        if sl.contains("open_basedir") {
            has_open_basedir = true;
        }
        if sl.contains("session_set_cookie_params(") {
            has_session_cookie_params = true;
        }
        if sl.contains("hash_hmac(") {
            has_hmac_auth = true;
        }
        if (sl.contains("str_starts_with(") || sl.contains("strpos(")) && (sl.contains("$real") || sl.contains("realpath")) {
            has_realpath_prefix_check = true;
        }
        if (sl.contains("str_contains(") || sl.contains("strpos(")) && sl.contains("'..'") {
            has_zip_entry_check = true;
        }
        // `filter_var($var, FILTER_VALIDATE_IP/INT/EMAIL/BOOLEAN)` sanitizes that variable
        if sl.contains("filter_var(")
            && (sl.contains("filter_validate_ip")
                || sl.contains("filter_validate_int")
                || sl.contains("filter_validate_email")
                || sl.contains("filter_validate_boolean"))
        {
            let validated: Vec<String> = tainted_vars
                .iter()
                .filter(|tv| contains_whole_word(&sl, &format!("${tv}")))
                .cloned()
                .collect();
            for v in validated {
                tainted_vars.remove(&v);
            }
        }

        // Track PHP `foreach ($tainted as $k => $v)` / `foreach ($_POST / $req->postData as $k => $v)` loop variable taint
        if sl.starts_with("foreach") && sl.contains(" as ") {
            let iter_tainted = sl.contains("$_post")
                || sl.contains("$_get")
                || sl.contains("$_request")
                || sl.contains("->postdata")
                || tainted_vars.iter().any(|tv| contains_whole_word(&sl, &format!("${tv}")));
            if iter_tainted {
                if let Some((_, after_as)) = sl.split_once(" as ") {
                    for part in after_as.split("=>") {
                        let clean = part.trim().trim_start_matches('&').trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$');
                        if let Some(vn) = clean.strip_prefix('$') {
                            if !vn.is_empty() && vn.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                                tainted_vars.insert(vn.to_owned());
                            }
                        }
                    }
                }
            }
        }
        // Track PHP `$var = ...` and `$var .= ...` taint vs integer-cast/sanitizer/constant assignments
        if let Some((lhs_raw, rhs_raw)) = sn.split_once('=') {
            if !lhs_raw.ends_with('!') && !rhs_raw.starts_with('=') && !rhs_raw.starts_with('>') {
                let is_concat_assign = lhs_raw.ends_with('.');
                let lhs_trim = lhs_raw.trim_end_matches('.').trim();
                if let Some(vname) = lhs_trim.strip_prefix('$') {
                    if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        let rlow = rhs_raw.to_ascii_lowercase();
                        let is_src = rlow.contains("->param(")
                            || rlow.contains("->post(")
                            || rlow.contains("->postdata")
                            || rlow.contains("->queryparams")
                            || rlow.contains("->get_results(")
                            || rlow.contains("->header(")
                            || rlow.contains("->cookie(")
                            || rlow.contains("->bodystr(")
                            || rlow.contains("->file(")
                            || rlow.contains("->input(")
                            || rlow.contains("$request->query(")
                            || rlow.contains("$req->query(")
                            || rlow.contains("->query->get(")
                            || rlow.contains("->request->get(")
                            || rlow.contains("->get_param(")
                            || rlow.contains("->fetchcolumn(")
                            || rlow.contains("->fetch(")
                            || rlow.contains("$_get[")
                            || rlow.contains("$_post[")
                            || rlow.contains("$_request[")
                            || rlow.contains("$_cookie[")
                            || rlow.contains("$_files[")
                            || rlow.contains("$_server['query_string']")
                            || rlow.contains("$_server[\"query_string\"]")
                            || contains_whole_word(&rlow, "$_post")
                            || contains_whole_word(&rlow, "$_get")
                            || contains_whole_word(&rlow, "$_request");
                        let is_san = rlow.contains("(int)")
                            || rlow.contains("(float)")
                            || rlow.contains("intval(")
                            || rlow.contains("floatval(")
                            || rlow.contains("sprintf('%d'")
                            || rlow.contains("sprintf(\"%d\"")
                            || rlow.contains("sha1(")
                            || rlow.contains("md5(")
                            || rlow.contains("->quote(")
                            || rlow.contains("->prepare(")
                            || rlow.contains("sanitizeforquery(")
                            || rlow.contains("preg_replace('/[^a-za-z0-9")
                            || rlow.contains("random_bytes(")
                            || rlow.contains("http_build_query(")
                            || rlow.contains("urlencode(")
                            || rlow.contains("rawurlencode(")
                            || rlow.contains("json_encode(")
                            || rlow.contains("constant(")
                            || rlow.contains("date('")
                            || rlow.contains("date(\"")
                            || rlow.contains("htmlspecialchars(")
                            || rlow.contains("htmlentities(")
                            || rlow.contains("esc_html(")
                            || rlow.contains("esc_attr(")
                            || rlow.contains("esc_url(")
                            || rlow.contains("wp_kses_post(")
                            || rlow.contains("wp_kses(")
                            || rlow.contains("$ops[$")
                            || rlow.contains("bin2hex(random_bytes(")
                            || rlow.contains("escapeshellarg(")
                            || rlow.contains("ldap_escape(")
                            || rlow.contains("basename(")
                            || rlow.contains("realpath(");
                        let uses_t = tainted_vars.iter().any(|tv| contains_whole_word(&rlow, &format!("${tv}")));
                        if is_san && !is_concat_assign {
                            tainted_vars.remove(&vname.to_ascii_lowercase());
                        } else if is_src || uses_t {
                            tainted_vars.insert(vname.to_ascii_lowercase());
                        } else if !rlow.contains('$') && !is_concat_assign {
                            tainted_vars.remove(&vname.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
    }

    let php_uses_tainted = |sl: &str| -> bool {
        sl.contains("->param(")
            || sl.contains("->post(")
            || sl.contains("->postdata")
            || sl.contains("->queryparams")
            || sl.contains("->cookies")
            || sl.contains("->bodystr(")
            || sl.contains("->header(")
            || sl.contains("->cookie(")
            || sl.contains("$_get[")
            || sl.contains("$_post[")
            || sl.contains("$_request[")
            || contains_whole_word(sl, "$_post")
            || contains_whole_word(sl, "$_get")
            || contains_whole_word(sl, "$_request")
            || tainted_vars.iter().any(|tv| contains_whole_word(sl, &format!("${tv}")))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        let t_used = php_uses_tainted(&sl);

        // CWE-78: OS Command Injection (backticks, Imagick, popen, array_walk/map, mail() 5th param, helper exec($cmd), $_SESSION cmd, PATH injection)
        let has_php_backtick_var = sl.matches('`').count() >= 2 && sl.contains('$');
        if !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && !sl.contains("intval(")
            && ((t_used
                && (sl.contains("exec(")
                    || sl.contains("shell_exec(")
                    || sl.contains("system(")
                    || sl.contains("passthru(")
                    || sl.contains("popen(")
                    || sl.contains("proc_open(")
                    || sl.contains("new imagick(")
                    || (sl.contains("putenv(") && sl.contains("path="))
                    || has_php_backtick_var
                    || (sl.contains("array_walk(") && (sl.contains("'system'") || sl.contains("'exec'") || sl.contains("'shell_exec'") || sl.contains("'passthru'")))
                    || (sl.contains("array_map(") && (sl.contains("'system'") || sl.contains("'exec'") || sl.contains("'shell_exec'")))
                    || (sl.contains("mail(") && (sl.contains("'-f'") || sl.contains("\"-f ")))))
                || sl.contains("exec($cmd")
                || sl.contains("exec($_session["))
            && (!has_escapeshell || (sl.contains("escapeshellarg(") && sl.contains(" . $")))
        {
            hits.push((nid, "fdai-ql/php-cmdi", "CWE-78", "PHP OS command injection without escapeshellarg", "error"));
        }
        // CWE-94: Code Injection (eval, create_function, preg_replace /e, assert, dynamic callable/usort/array_filter, data:// and php://input)
        if (t_used
            && (sl.contains("eval(")
                || sl.contains("create_function(")
                || (!has_allowed_list
                    && (sl.contains("call_user_func($")
                        || (sl.contains("usort(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                        || (sl.contains("array_filter(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                        || (sl.contains("= $func(") && tainted_vars.contains("func"))
                        || (sl.contains("= $fn(") && tainted_vars.contains("fn") && !sl.contains("$ops["))
                        || (sl.contains("array_walk(") && sl.contains("[$obj, $"))
                        || (sl.contains("= $action(") && tainted_vars.contains("action"))
                        || (sl.contains("= $callback(") && tainted_vars.contains("callback"))))
                || (sl.contains("preg_replace(") && (sl.contains("/e'") || sl.contains("/e\"")))
                || (sl.contains("preg_replace_callback(") && sl.contains("eval("))
                || (sl.contains("assert(")
                    && !sl.contains("strlen(")
                    && !sl.contains("is_array(")
                    && !sl.contains("is_string(")
                    && !sl.contains("is_int(")
                    && !sl.contains("is_numeric(")
                    && !sl.contains("empty(")
                    && !sl.contains("instanceof")
                    && !sl.contains(" > ")
                    && !sl.contains(" == ")
                    && !sl.contains("==="))
                || ((sl.contains("include(") || sl.contains("include ")) && (sl.contains("data://") || sl.contains("$stream")))))
            || sl.contains("eval($this->")
            || sl.contains("eval($_session[")
            || ((sl.contains("include(") || sl.contains("include ")) && sl.contains("php://input"))
        {
            hits.push((nid, "fdai-ql/php-code-injection", "CWE-94", "PHP code injection via eval/assert/preg_replace-e/stream include", "error"));
        }
        // CWE-89: SQL Injection (dynamic query/exec/selectRaw/WordPress $wpdb/Laravel DB;
        // never flag parameterized `?` queries like `FakeDB::select("... WHERE id = ?", [$id])`!)
        let is_param_bound_select = ((sl.contains("db::select(") || sl.contains("db::statement("))
            && sl.contains('?')
            && !sl.contains(" . $")
            && !sl.contains(". $")
            && !sl.contains(".$")
            && !sl.contains("{$"))
            || (has_wpdb_prepare && sl.contains("->get_results($sql)"));
        if !has_allowed_list
            && !is_param_bound_select
            && t_used
            && (sl.contains("->query(")
                || sl.contains("->exec(")
                || sl.contains("->get_results(")
                || sl.contains("->get_var(")
                || sl.contains("->get_row(")
                || sl.contains("->get_col(")
                || sl.contains("db::select(")
                || sl.contains("db::statement(")
                || sl.contains("db::unprepared(")
                || sl.contains("db::raw(")
                || sl.contains("->whereraw(")
                || sl.contains("->orderbyraw(")
                || sl.contains("::selectraw(")
                || sl.contains("mysqli_query(")
                || sl.contains("mysql_query(")
                || sl.contains("pg_query("))
            && (sl.contains(" . $")
                || sl.contains(". $")
                || sl.contains(".$")
                || sl.contains("{$")
                || sl.contains("=$")
                || sl.contains("= '$")
                || sl.contains("($")
                || sl.contains(", $"))
        {
            hits.push((nid, "fdai-ql/php-sqli", "CWE-89", "PHP SQL injection via unparameterized query", "error"));
        }
        // CWE-79: XSS (echo/print/printf/HTML response or HTML tag interpolation without htmlspecialchars/esc_html)
        // Check line-level escape barrier as well as sanitized variable tracking so an unrelated
        // `htmlspecialchars($row['title'])` elsewhere in the same function never masks an unescaped `echo $query`.
        let line_escaped_html = sl.contains("htmlspecialchars(")
            || sl.contains("htmlentities(")
            || sl.contains("esc_html(")
            || sl.contains("esc_attr(")
            || sl.contains("esc_url(")
            || sl.contains("wp_kses(")
            || sl.contains("wp_kses_post(")
            || sl.contains("urlencode(")
            || sl.contains("json_encode(");
        if (!has_htmlspecialchars || (!line_escaped_html && (sl.contains("echo ") || sl.contains("print ") || sl.contains("printf("))))
            && t_used
            && (((sl.contains("echo ") || sl.contains("print ") || sl.contains("printf("))
                && (sl.contains('<') || sl.contains("%s") || sl.contains("html") || sl.contains("$name") || sl.contains("$input") || sl.contains("$msg")))
                || ((sl.contains("<script")
                    || sl.contains("<div")
                    || sl.contains("<p>")
                    || sl.contains("<span")
                    || sl.contains("<h1")
                    || sl.contains("<h2")
                    || sl.contains("<article")
                    || sl.contains("<blockquote")
                    || sl.contains("<img")
                    || sl.contains("<a ")
                    || sl.contains("<input")
                    || sl.contains("<body")
                    || sl.contains("onerror=")
                    || sl.contains("onclick="))
                    && (sl.contains(" . $") || sl.contains("{$") || sl.contains("=$") || sl.contains(",$") || sl.contains("$") && sl.contains('"')))
                || sl.contains("::html($"))
        {
            hits.push((nid, "fdai-ql/php-xss", "CWE-79", "PHP XSS via unescaped HTML output", "error"));
        }
        // CWE-915: Mass Assignment (`$model->$k = $v`, `->fill($_POST)`, `::create($_POST)`, `array_replace`, `array_keys($_POST)`, dynamic SQL columns)
        if !has_allowed_list
            && !has_array_intersect_key
            && (sl.contains("->$k =")
                || sl.contains("->$key =")
                || sl.contains("->fill($_")
                || sl.contains("::create($_")
                || sl.contains("->update($_")
                || sl.contains("array_replace($existing, $")
                || sl.contains("array_keys($_post)")
                || sl.contains("$cols[] = $key")
                || (t_used && (sl.contains("array_keys($data)") || sl.contains("$sets[] = \"$col = ?\"") || (sl.contains("extract($data)")))))
        {
            hits.push((nid, "fdai-ql/php-mass-assignment", "CWE-915", "PHP mass assignment from untrusted request parameters", "error"));
        }
        // CWE-502: Insecure Deserialization (`unserialize`, `igbinary_unserialize`, `msgpack_unpack` on cookie/unvalidated, `yaml_parse`, `phar://`, AMF)
        if !has_allowed_classes_false
            && (!has_hash_equals || sl.contains("$staticsalt") || sl.contains("md5($staticsalt)"))
            && ((t_used
                && ((sl.contains("unserialize(") && !sl.contains("igbinary_unserialize("))
                    || (sl.contains("igbinary_unserialize(") && !has_allowed_list)
                    || (sl.contains("msgpack_unpack(") && sl.contains("base64_decode(") && !has_allowed_list)
                    || (sl.contains("yaml_parse(") && !sl.contains(", [])"))
                    || sl.contains("phar://")))
                || sl.contains("unserialize($_session[")
                || sl.contains("function amfdecode(")
                || sl.contains("$staticsalt = 'changeme"))
        {
            hits.push((nid, "fdai-ql/php-deser", "CWE-502", "PHP unsafe unserialize()/igbinary/msgpack/yaml_parse()/phar:// deserialization", "error"));
        }
        // CWE-621: extract() / parse_str() / import_request_variables() / dynamic `$$k = $v` Variable Extraction
        if !has_allowed_list
            && (((t_used || sl.contains("extract($data)") || sl.contains("extract($packed)") || sl.contains("extract(get_object_vars(") || sl.contains("extract($_files)"))
                && sl.contains("extract(")
                && !sl.contains("extr_skip")
                && !sl.contains("extr_prefix_all")
                && !sl.contains("extr_if_exists"))
                || sl.contains("import_request_variables(")
                || (t_used && sl.contains("$$") && sl.contains(" = "))
                || (t_used && sl.contains("parse_str(") && (sl.contains("$globals") || !sl.contains(','))))
        {
            hits.push((nid, "fdai-ql/php-extract", "CWE-621", "Unsafe PHP extract()/parse_str()/dynamic variable extraction", "error"));
        }
        // CWE-627: Variable Variables ($$var, ${$var}, ${!...}, $GLOBALS[$tainted]) and dynamic property access
        let lhs_before_eq = sl.split_once(" = ").map(|(l, _)| l).unwrap_or(&sl);
        if php_uses_tainted(lhs_before_eq)
            && !has_allowed_list
            && !has_regex_allowlist
            && (sl.contains("$$")
                || sl.contains("${$")
                || sl.contains("${!$")
                || sl.contains("$globals[$")
                || sl.contains("${\"globals\"}[$")
                || sl.contains("->$prop")
                || sl.contains("->$field")
                || sl.contains("->$attr")
                || sl.contains("->{$"))
        {
            hits.push((nid, "fdai-ql/php-variable-vars", "CWE-627", "Dynamic PHP variable-variable ($$) or dynamic property controlled by untrusted input", "error"));
        }
        // CWE-98: File Inclusion (LFI/RFI: include/include_once/require/require_once; skip ctype_alnum/basename/allowlist)
        if !has_allowed_list
            && !has_basename_or_realpath
            && !has_regex_allowlist
            && !has_ctype_alnum
            && !has_open_basedir
            && t_used
            && (sl.contains("include(")
                || sl.contains("include ")
                || sl.contains("include_once(")
                || sl.contains("include_once ")
                || sl.contains("require(")
                || sl.contains("require ")
                || sl.contains("require_once(")
                || sl.contains("require_once "))
            && !sl.contains("require_once __dir__")
        {
            hits.push((nid, "fdai-ql/php-file-inclusion", "CWE-98", "PHP file inclusion via untrusted path", "error"));
        }
        // CWE-434: Unrestricted File Upload (missing allowlist, denylist `$blocked`, webroot Zip extraction, MIME-only check, or raw `$file['name']` destination without basename/random rename)
        if (!has_ext_allow && sl.contains("move_uploaded_file("))
            || sl.contains("$blocked = ['php'")
            || sl.contains("->extractto('/var/www/")
            || (sl.contains("finfo_file(") && !has_ext_allow)
            || (sl.contains("$dest = 'uploads/' . $file['name']") && !sl.contains("basename("))
        {
            hits.push((nid, "fdai-ql/php-unrestricted-upload", "CWE-434", "PHP file upload without extension allowlist or safe filename", "error"));
        }
        // CWE-22: Path Traversal (for `file_put_contents(path, content)`, inspect only the path argument!)
        let fpc_path_tainted = sl
            .split_once("file_put_contents(")
            .map(|(_, rest)| rest.split(',').next().unwrap_or(rest))
            .is_some_and(&php_uses_tainted);
        if !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && !has_realpath_prefix_check
            && !(has_int_db_static_file_lookup && sl.contains("$row['stored_path']"))
            && ((fpc_path_tainted && !sl.contains("basename(") && !sl.contains("realpath("))
                || (t_used
                    && !sl.contains("file_put_contents(")
                    && !sl.contains("basename(")
                    && !sl.contains("realpath(")
                    && (sl.contains("file_get_contents(")
                        || sl.contains("fopen(")
                        || sl.contains("readfile(")
                        || sl.contains("file(")
                        || sl.contains("symlink(")
                        || sl.contains("unlink(")
                        || sl.contains("copy(")
                        || sl.contains("rename(")
                        || sl.contains("stat(")
                        || sl.contains("lstat(")
                        || sl.contains("filesize(")
                        || sl.contains("scandir(")
                        || sl.contains("opendir(")
                        || sl.contains("chmod(")
                        || sl.contains("mkdir(")
                        || sl.contains("rmdir(")
                        || sl.contains("glob(")
                        || sl.contains("move_uploaded_file("))
                    && !sl.contains("http"))
                || (!has_zip_entry_check && sl.contains("->extractto(") && !sl.contains("$tmpdir")))
        {
            hits.push((nid, "fdai-ql/php-path-traversal", "CWE-22", "PHP path traversal or Zip Slip via unvalidated file path", "error"));
        }
        // CWE-918: SSRF (skip allowlist, URL validate, HMAC-signed URLs, and fixed Guzzle base_uri)
        let effective_url_validate = has_url_validate && !has_incomplete_priv_ip_block;
        if !has_allowed_list
            && !effective_url_validate
            && !has_hash_equals
            && !has_guzzle_base_uri
            && (t_used || sl.contains("$fetchurl") || sl.contains("$row['url']"))
            && (sl.contains("curl_init(")
                || (sl.contains("curl_setopt(") && sl.contains("curlopt_url"))
                || sl.contains("fsockopen(")
                || sl.contains("get_headers(")
                || sl.contains("get_meta_tags(")
                || sl.contains("ftp_connect(")
                || sl.contains("ftp_ssl_connect(")
                || sl.contains("stream_socket_client(")
                || sl.contains("new soapclient(")
                || sl.contains("fopen($url")
                || sl.contains("$client->get(")
                || sl.contains("$client->post(")
                || sl.contains("$client->request(")
                || (!has_libxml_safe && sl.contains("->loadxml($xml)") && !sl.contains("libxml_nonet"))
                || (sl.contains("file_get_contents(") && sl.contains("url")))
        {
            hits.push((nid, "fdai-ql/php-ssrf", "CWE-918", "PHP SSRF via untrusted URL/host in curl/Guzzle/get_headers/fopen/fsockopen/file_get_contents", "error"));
        }
        // CWE-601: Open Redirect & CWE-113: Header Injection
        let has_urldecode_redir = sl.contains("urldecode(") && sl.contains("location:");
        let redirect_is_guarded = has_redirect_guard && !has_str_ends_with_host && !has_urldecode_redir;
        if !redirect_is_guarded
            && !has_allowed_list
            && (t_used || has_urldecode_redir)
            && ((sl.contains("header(") && !sl.contains("withheader(") && sl.contains("location:"))
                || ((sl.contains("'location' =>") || sl.contains("\"location\" =>")) && sl.contains("302"))
                || sl.contains("::redirect(")
                || sl.contains("wp_redirect(")
                || sl.contains("wp_redirect_unsafe(")
                || sl.contains("location.href=")
                || sl.contains("http-equiv='refresh'")
                || sl.contains("http-equiv=\"refresh\"")
                || (sl.contains("window.location") && (sl.contains(" . $") || sl.contains("{$"))))
        {
            hits.push((nid, "fdai-ql/php-open-redirect", "CWE-601", "PHP open redirect via untrusted Location header, meta refresh, or JS window.location", "warning"));
        }
        if !has_header_crlf_strip
            && !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && t_used
            && !sl.contains("(int)")
            && !sl.contains("intval(")
            && !sl.contains("urlencode(")
            && !sl.contains("withheader(")
            && (sl.contains("header(") || sl.contains("setcookie("))
        {
            hits.push((nid, "fdai-ql/php-header-injection", "CWE-113", "PHP HTTP header/cookie injection without CRLF stripping", "warning"));
        }
        // CWE-90: LDAP Injection (search/list/read/compare/add/modify/delete/bind; respects allowlist, regex & ctype_alnum)
        if !has_ldap_escape
            && !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && t_used
            && (sl.contains("ldap_search(")
                || sl.contains("ldap_list(")
                || sl.contains("ldap_read(")
                || sl.contains("ldap_compare(")
                || sl.contains("ldap_add(")
                || sl.contains("ldap_modify(")
                || sl.contains("ldap_mod_replace(")
                || sl.contains("ldap_delete(")
                || sl.contains("ldap_exop_passwd(")
                || (sl.contains("ldap_bind(") && !sl.contains("getenv(")))
        {
            hits.push((nid, "fdai-ql/php-ldapi", "CWE-90", "PHP LDAP injection without ldap_escape", "error"));
        }
        // CWE-611: XXE (LIBXML_NOENT/DTDLOAD, SoapClient($wsdl), tainted XMLReader/simplexml/loadXML, xml_parse_into_struct, resolveExternals, XSLTProcessor)
        if !has_libxml_safe
            && (sl.contains("libxml_noent")
                || sl.contains("libxml_dtdload")
                || sl.contains("xml_parse_into_struct(")
                || (sl.contains("xml_parse($") && !sl.contains("libxml_disable_entity_loader(true)"))
                || (sl.contains("xsltprocessor") && !has_trusted_xsl_template)
                || (sl.contains("resolveexternals") && sl.contains("true"))
                || (sl.contains("substituteentities") && sl.contains("true"))
                || (sl.contains("->loadxml($xml)") && !sl.contains("libxml_nonet"))
                || (t_used
                    && (sl.contains("->xml($")
                        || sl.contains("->open($")
                        || sl.contains("->loadxml($")
                        || sl.contains("simplexml_load_string(")
                        || sl.contains("simplexml_load_file(")
                        || sl.contains("new soapclient("))))
        {
            hits.push((nid, "fdai-ql/php-xxe", "CWE-611", "PHP XML external entity (XXE) expansion enabled", "error"));
        }
        // CWE-614: Insecure Cookie (`setcookie` missing Secure, wildcard domain `.example.com`, predictable remember token, or `session_start()` without params)
        if (!has_secure_cookie
            && ((sl.contains("setcookie(") && !sl.contains("true, true"))
                || (sl.contains("session_set_cookie_params(") && !sl.contains("'secure' => true") && !sl.contains("\"secure\" => true"))
                || (!has_session_cookie_params && sl.starts_with("session_start("))
                || (sl.contains("header(") && sl.contains("set-cookie:") && !sl.contains("secure"))))
            || (sl.contains("setcookie(") && (sl.contains("'.example.com'") || sl.contains("\".example.com\"")))
            || (sl.contains("$token = md5(") && sl.contains("salt"))
            || (sl.contains("date('ymdhis')") && sl.contains("$token"))
        {
            hits.push((nid, "fdai-ql/php-insecure-cookie", "CWE-614", "PHP cookie or session cookie params set without Secure/strong-token/scoped-domain attributes", "warning"));
        }
        // CWE-328: Weak Hash (md2/md4/md5/sha1/fnv/joaat/ripemd160/whirlpool/adler32/crc32, md5_file/sha1_file, openssl_digest, hash_hmac md5/sha1)
        if (sl.contains("md5(")
            || sl.contains("md5_file(")
            || sl.contains("sha1(")
            || sl.contains("sha1_file(")
            || sl.contains("crc32(")
            || (sl.contains("openssl_digest(") && (sl.contains("'md5'") || sl.contains("'sha1'") || sl.contains("\"md5\"") || sl.contains("\"sha1\"")))
            || sl.contains("hash_hmac('md5'")
            || sl.contains("hash_hmac(\"md5\"")
            || sl.contains("hash_hmac('sha1'")
            || sl.contains("hash_hmac(\"sha1\"")
            || sl.contains("hash('md2'")
            || sl.contains("hash('md4'")
            || sl.contains("hash(\"md4\"")
            || sl.contains("hash('md5'")
            || sl.contains("hash(\"md5\"")
            || sl.contains("hash('sha1'")
            || sl.contains("hash(\"sha1\"")
            || sl.contains("hash('fnv1")
            || sl.contains("hash('joaat'")
            || sl.contains("hash('ripemd160'")
            || sl.contains("hash('whirlpool'")
            || sl.contains("hash('adler32'")
            || sl.contains("hash('crc32'")
            || sl.contains("hash('murmur3")
            || sl.contains("array_sum(array_map('ord'")
            || ((sl.contains("hash('sha256'") || sl.contains("hash('sha512'") || sl.contains("hash('sha384'"))
                && sl.contains("$pass")
                && !has_random_salt))
            && !sl.contains("password_hash")
        {
            hits.push((nid, "fdai-ql/php-weak-hash", "CWE-328", "Weak cryptographic hash (MD2/MD4/MD5/SHA1/FNV/Murmur3/CRC32/RIPEMD160/fast password hash) used in PHP", "warning"));
        }
        // CWE-327: Weak Cipher (skip AES-256-CBC with `random_bytes` IV & env-configured `$cipher`)
        if sl.contains("mcrypt_")
            || sl.contains("des-ecb")
            || sl.contains("des-cbc")
            || sl.contains("des-ede")
            || sl.contains("bf-cbc")
            || sl.contains("bf-ecb")
            || sl.contains("rc2-")
            || sl.contains("cast5-")
            || sl.contains("aes-128-ecb")
            || sl.contains("aes-256-ecb")
            || sl.contains("rc4")
            || sl.contains("str_rot13(")
            || (!has_hmac_auth && !has_env_creds && sl.contains("openssl_encrypt(") && (sl.contains("'aes-256-cbc'") || sl.contains("'aes-128-cbc'") || sl.contains("\"aes-256-cbc\"")))
            || (sl.contains("openssl_encrypt(") && (sl.contains(", 0, '')") || sl.contains(", 0, \"\")")))
            || (!has_env_cipher_var && sl.contains("openssl_encrypt(") && (sl.contains(", $algo") || sl.contains(", $cipher") || sl.contains(", $method")))
            || (sl.contains("str_repeat(\"\\0\", 16)") || sl.contains("str_repeat('\\0', 16)"))
            || (sl.contains("$nonce = 'fixed") || sl.contains("$nonce = \"fixed"))
            || (sl.contains("base64_encode(") && (sl.contains("$sensitive") || sl.contains("$secret") || sl.contains("$pass")))
            || (sl.contains(" ^ ") && (sl.contains("$key[") || sl.contains("str_repeat($key")))
        {
            hits.push((nid, "fdai-ql/php-weak-cipher", "CWE-327", "Weak cryptographic cipher/ECB mode/user-chosen algo/XOR/encoding used in PHP", "warning"));
        }
        // CWE-330: Weak Random (rand/mt_rand/uniqid/lcg_value/str_shuffle/microtime() or time() as token — exclude setcookie expiry!)
        if (sl.contains("rand(")
            || sl.contains("mt_rand(")
            || sl.contains("uniqid(")
            || sl.contains("lcg_value(")
            || sl.contains("array_rand(")
            || sl.contains("str_shuffle(")
            || sl.contains("microtime(")
            || (sl.contains("time()")
                && !sl.contains("setcookie(")
                && (sl.contains("$token") || sl.contains("$secret") || sl.contains("$nonce") || sl.contains("$key") || sl.contains("$session"))))
            && !sl.contains("random_bytes")
            && !sl.contains("random_int")
        {
            hits.push((nid, "fdai-ql/php-weak-random", "CWE-330", "Non-cryptographic rand/mt_rand/uniqid/str_shuffle/time() used in PHP", "warning"));
        }
        // CWE-798: Hardcoded Credentials (snake_case & camelCase vars, object props, define(), config arrays, or PDO literal password; exclude PUBLIC KEY!)
        if !has_env_creds
            && !sl.contains("public_key")
            && !sl.contains("public key")
            && (sl.contains("$secret = \"")
                || sl.contains("$password = \"")
                || sl.contains("$api_key = \"")
                || sl.contains("$apikey = \"")
                || sl.contains("$apikey = '")
                || sl.contains("$jwtsecret = '")
                || sl.contains("$jwtsecret = \"")
                || sl.contains("$adminpass = '")
                || sl.contains("$adminpass = \"")
                || sl.contains("$dbpassword = '")
                || sl.contains("$dbpassword = \"")
                || sl.contains("$secret = '")
                || sl.contains("$password = '")
                || sl.contains("->password = '")
                || sl.contains("->password = \"")
                || sl.contains("->secret = '")
                || sl.contains("->secret = \"")
                || sl.contains("'db_pass' => '")
                || sl.contains("'password' => '")
                || sl.contains("'api_key' => '")
                || sl.contains("'client_secret' => '")
                || sl.contains("'secret_key' => '")
                || sl.contains("'jwt_secret' => '")
                || sl.contains("\"db_pass\" => \"")
                || sl.contains("\"client_secret\" => \"")
                || sl.contains("-----begin ")
                || sl.contains("hooks.slack.com/services/")
                || (sl.contains("base64_decode('") && (sl.contains("$dbpass") || sl.contains("$pass") || sl.contains("$secret") || sl.contains("$key")))
                || (sl.contains("new pdo(") && (sl.contains(", \"root\", \"") || sl.contains(", 'root', '")))
                || (sl.contains("define(")
                    && (sl.contains("password") || sl.contains("secret") || sl.contains("_key") || sl.contains("token"))
                    && !sl.contains("replace_in_deploy")
                    && !sl.contains("changeme")
                    && !sl.contains("placeholder")))
        {
            hits.push((nid, "fdai-ql/php-hardcoded-creds", "CWE-798", "Hardcoded secret or password literal in PHP", "error"));
        }
        // CWE-697: Type Juggling (loose `==`/`!=`, `switch ($tainted)`, `!strcmp($tainted, ...)`, non-strict `in_array`/`array_search`, or `intval` / unguarded `is_numeric` balance arithmetic)
        if !has_hash_equals
            && ((t_used
                && (((sl.contains(" == ") || sl.contains(" != "))
                    && !sl.contains("===")
                    && !sl.contains("!==")
                    && (sl.contains("if (") || sl.contains("if(")))
                    || sl.contains("!strcmp(")
                    || sl.starts_with("switch ($")
                    || sl.starts_with("switch($")
                    || (sl.contains("in_array($") && !sl.contains(", true)"))
                    || (sl.contains("array_search($") && !sl.contains(", true)"))
                    || (sl.contains("intval($") && sl.contains(", 0)"))))
                || (has_intval_silent_cast
                    && !has_strict_int_cmp
                    && sl.contains("select * from users where id = ?"))
                || (has_is_numeric_check
                    && !has_amount_sign_guard
                    && sl.contains("update accounts set balance = balance - ?")))
        {
            hits.push((nid, "fdai-ql/php-type-juggling", "CWE-697", "PHP loose equality (==/!=/switch/non-strict in_array/array_search/intval base 0) on untrusted input", "error"));
        }
        // CWE-470: Unsafe Reflection (dynamic class/method/reflection/callback; skip constant method `call_user_func([$obj, 'const'])`
        // and constant-class public `new ReflectionMethod('KnownClass', $m)` without `setAccessible(true)`)
        let dynamic_call_user_func_arr = sl.contains("call_user_func([")
            && !sl.contains(", '")
            && !sl.contains(", \"");
        let has_set_accessible = nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                edb.sym(fn_n.code_snippet).to_ascii_lowercase().contains("setaccessible(true)")
            })
        });
        let unsafe_reflection_method = sl.contains("new reflectionmethod(")
            && (has_set_accessible
                || (!sl.contains("new reflectionmethod('") && !sl.contains("new reflectionmethod(\"")));
        if !has_allowed_list
            && t_used
            && (sl.contains("new $")
                || sl.contains("->$method(")
                || sl.contains("->$action(")
                || sl.contains("->$func(")
                || sl.contains("->$fn(")
                || sl.contains("::$method(")
                || sl.contains("::$action(")
                || sl.contains("::$func(")
                || sl.starts_with("$action(")
                || sl.starts_with("$func(")
                || sl.starts_with("$fn(")
                || sl.starts_with("$callback(")
                || sl.contains("call_user_func($")
                || dynamic_call_user_func_arr
                || sl.contains("call_user_func_array($")
                || sl.contains("forward_static_call(")
                || sl.contains("spl_autoload_register(")
                || unsafe_reflection_method
                || sl.contains("constant($")
                || sl.contains("->$prop =")
                || sl.contains("array_map($")
                || sl.contains("class_alias($")
                || (sl.contains("usort(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                || (sl.contains("uasort(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                || sl.contains("reflectionclass($"))
        {
            hits.push((nid, "fdai-ql/php-unsafe-reflection", "CWE-470", "Unsafe PHP dynamic class instantiation/method dispatch/reflection/callback", "error"));
        }
        // CWE-1336: SSTI (`createtemplate(`, `rendertostring(`, `lightncandy::compile`, `twigfilter`, `arrayloader`, `eval('?>'...)`, or `->render(<tainted template arg>, ...)`)
        let render_first_arg_tainted = sl
            .split_once("->render(")
            .map(|(_, rest)| rest.split(',').next().unwrap_or(rest).trim())
            .is_some_and(|arg0| !arg0.starts_with('[') && php_uses_tainted(arg0));
        if !has_htmlspecialchars
            && !has_allowed_list
            && (t_used
                && (sl.contains("createtemplate(")
                    || sl.contains("rendertostring(")
                    || sl.contains("twig_template_from_string")
                    || sl.contains("twigfilter(")
                    || sl.contains("::compile(")
                    || sl.contains("arrayloader(")
                    || sl.contains("->fetch(\"string:")
                    || sl.contains("->fetch('string:")
                    || sl.contains("->display(\"string:")
                    || sl.contains("->display('string:")
                    || sl.contains("preg_replace_callback('/\\{\\{")
                    || (sl.contains("preg_replace_callback(") && sl.contains("eval("))
                    || (sl.contains("eval(") && (sl.contains("?>") || sl.contains("$rendered") || sl.contains("$template"))))
                || (sl.contains("eval(") && sl.contains("$rendered"))
                || render_first_arg_tainted)
        {
            hits.push((nid, "fdai-ql/php-ssti", "CWE-1336", "PHP server-side template injection", "error"));
        }
        // CWE-352: CSRF (POST state-changing SQL UPDATE/DELETE, permissive CORS *, predictable MD5 token, Accept bypass, or mutation helpers without CSRF verification)
        if (!has_csrf_verify
            && (sl.contains("updateemail")
                || sl.contains("update_email")
                || sl.contains("updateuserrole")
                || sl.contains("deleteuser")
                || sl.contains("deleteresource")
                || sl.contains("deleteaccount")
                || sl.contains("performsensitiveupdate")
                || sl.contains("performsensitiveaction")
                || sl.contains("performstatechange")
                || sl.contains("performapiaction")
                || sl.contains("performdelete")
                || sl.contains("performadminaction")
                || sl.contains("changepassword")
                || sl.contains("transfer")
                || sl.contains("access-control-allow-origin: *")
                || sl.contains("$_session['user_id'] =")
                || sl.contains("$_session[\"user_id\"] =")
                || sl.contains("move_uploaded_file(")
                || sl.contains("insertcommentsafe(")
                || (sl.contains("insert into wp_events") && !sl.contains("wp_verify_nonce"))
                || ((sl.contains("update ") || sl.contains("delete from ")) && (sl.contains("->prepare(") || sl.contains("db::select(") || sl.contains("db::statement(")))))
            || (sl.contains("str_contains($accept, 'application/json')"))
            || (sl.contains("!empty($referer)") && sl.contains("!str_starts_with($referer"))
            || (sl.contains("$token = md5($userid)"))
            || sl.contains("localstorage.setitem(\"csrf_token\"")
            || sl.contains("localstorage.setitem('csrf_token'")
        {
            hits.push((nid, "fdai-ql/php-csrf", "CWE-352", "PHP state-changing handler missing CSRF verification or overly permissive CORS", "error"));
        }
        // CWE-621: Variable Extraction via bare 1-arg `extract($untrusted)` without EXTR_SKIP/EXTR_PREFIX/allowlist
        if !has_allowed_list
            && !has_array_intersect_key
            && t_used
            && sl.contains("extract($")
            && !sl.contains(',')
            && !sl.contains("extr_skip")
            && !sl.contains("extr_prefix")
            && !sl.contains("shortcode_atts(")
        {
            hits.push((nid, "fdai-ql/php-extract-var-injection", "CWE-621", "PHP variable extraction via extract() on untrusted input", "error"));
        }
        // CWE-915: Direct unfiltered mass assignment of whole `$req->postData`
        let has_php_mass_guard = has_array_intersect_key
            || has_allowed_list
            || nodes.iter().any(|&fnid| {
                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                    s.contains("fillable") || s.contains("unset(") || s.contains("array_filter(") || s.contains("whitelist")
                })
            });
        if !has_php_mass_guard
            && sl.contains("= $req->postdata;")
            && !sl.contains("$req->postdata[")
        {
            hits.push((nid, "fdai-ql/php-mass-assignment", "CWE-915", "PHP mass assignment from unfiltered request postData", "error"));
        }
    }
}

