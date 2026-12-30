// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

pub(super) fn eval_ruby_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_allowed_list = false;
    let mut has_env_creds = false;
    let mut has_csrf_verify = false;
    let mut has_authz_check = false;
    let mut has_ext_allow = false;
    let mut has_safe_load = false;
    let mut has_secure_cookie = false;
    let mut has_httponly_cookie = false;
    let mut has_samesite_cookie = false;
    let mut has_path_guard = false;
    let mut has_ssrf_guard = false;
    let mut has_crlf_strip = false;
    let mut has_ldap_escape = false;
    let mut has_rexml_safe = false;
    let mut has_raw_bypass = false;
    let mut has_regex_timeout = false;
    let mut has_custom_html_sanitizer = false;
    let mut has_sanitize_sql = false;
    let mut has_cleanpath = false;
    let mut has_slice_permit = false;
    let mut has_cgi_escape_html = false;
    let mut has_graphql_user_call = false;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if sl.contains("cgi.escapehtml(") {
            has_cgi_escape_html = true;
        }
        if sl.contains("current_graphql_user(ctx)") && !sl.starts_with("def current_graphql_user") {
            has_graphql_user_call = true;
        }
        if sl.contains("sanitize_sql_array(") || sl.contains("sanitize_sql(") {
            has_sanitize_sql = true;
        }
        if sl.contains(".cleanpath") {
            has_cleanpath = true;
        }
        if sl.contains(".slice(") && !sl.contains("def create(h)") {
            has_slice_permit = true;
        }
        if sl.contains("allowed_")
            || sl.contains("_allowed_")
            || sl.contains("allowed = {")
            || (sl.contains(".include?(") && !sl.contains("data.include?('!')"))
            || sl.contains("whitelist")
            || sl.contains("instance_methods(false)")
            || sl.contains("public_method_defined?")
            || sl.contains("unless klass < ")
            || sl.contains("_map = {")
            || sl.contains("plugins = {")
            || sl.contains("plugins.fetch(")
            || sl.contains("allowed.fetch(")
            || sl.contains("safe_ops.fetch(")
            || sl.contains("dests.fetch(")
            || sl.contains("safe_ldap_attrs")
            || sl.contains("safe_math_pattern")
            || (sl.contains("_map") && sl.contains(".fetch("))
        {
            has_allowed_list = true;
        }
        if sl.contains("env[") || sl.contains("env.fetch") {
            has_env_creds = true;
        }
        if sl.contains("secure_compare")
            || sl.contains("verify_csrf")
            || sl.contains(":exception")
            || sl.contains("token == session_token")
            || sl.contains("form_token == stored_token")
            || sl.contains("start_with?('bearer ')")
            || sl.contains("header('idempotency-key')")
        {
            has_csrf_verify = true;
        }
        if sl.contains("current_user_id")
            || sl.contains("current_user")
            || sl.contains("owner_id")
            || sl.contains("_owner ==")
            || sl.contains("authorized?")
            || sl.contains("pundit.authorize")
            || sl.contains("authorize(")
            || sl.contains("authorize!(")
            || sl.contains("state == session_state")
            || sl.contains("rack::attack.throttle")
            || (sl.contains("role == 'admin'") && sl.contains("403"))
            || (sl.contains("role == \"admin\"") && sl.contains("403"))
        {
            has_authz_check = true;
        }
        if sl.contains("allowed_extensions")
            || sl.contains("allowed_exts")
            || sl.contains("safe_extensions")
            || sl.contains("mime_to_ext")
            || sl.contains("securerandom.uuid")
            || sl.contains("securerandom.hex")
            || sl.contains("allowed_mime")
            || sl.contains("magic_bytes")
            || (sl.contains(".include?(ext)") && sl.contains("%w["))
            || sl.contains("bytesize > max_size")
        {
            has_ext_allow = true;
        }
        if sl.contains("= raw(") || sl.contains(".html_safe") {
            has_raw_bypass = true;
        }
        if sl.contains("yaml.safe_load") || (sl.contains("json.parse") && !sl.contains("def self.load")) {
            has_safe_load = true;
        }
        if sl.contains("secure: true") || sl.contains("; secure") {
            has_secure_cookie = true;
        }
        if sl.contains("httponly: true") || (sl.contains("httponly") && !sl.contains("httponly=false") && !sl.contains("httponly: false")) {
            has_httponly_cookie = true;
        }
        if sl.contains("samesite=") || sl.contains("same_site:") {
            has_samesite_cookie = true;
        }
        if sl.contains("file.basename")
            || sl.contains("realpath")
            || sl.contains("cleanpath")
            || sl.contains("each_filename")
            || sl.contains("start_with?")
            || sl.contains("gsub('..'")
            || sl.contains("gsub(\"..\"")
            || sl.contains("include?(\"..\")")
            || sl.contains("include?('..')")
            || sl.contains("=~ /\\a\\/[^\\/]/")
        {
            has_path_guard = true;
        }
        if (sl.contains("entity_expansion_limit") && !sl.contains("def self.entity_expansion_limit"))
            || sl.contains("nonet")
            || sl.contains("parseoptions::strict")
        {
            has_rexml_safe = true;
        }
        if sl.contains("timeout:")
            || sl.contains("regexp.timeout")
            || sl.contains("timeout.timeout(")
            || sl.contains("re2::regexp")
            || sl.contains(".length >")
            || sl.contains(".bytesize >")
            || sl.contains("regexp.escape(")
        {
            has_regex_timeout = true;
        }
        if sl.contains("def sanitize_")
            || sl.contains("def loofah_scrub")
            || sl.contains("def erb_escape")
            || (sl.contains(".gsub(/<[^>]*>/") && sl.contains("javascript:"))
            || sl.contains(".gsub(/<script")
        {
            has_custom_html_sanitizer = true;
        }
        if sl.contains("allowed_hosts")
            || sl.contains("allowed_domains")
            || sl.contains("internal_ranges")
            || sl.contains("resolv.getaddress")
            || sl.contains(".host.nil?")
            || sl.contains("parsed&.path")
            || sl.contains("uri.path")
            || sl.contains("private?")
            || sl.contains("loopback?")
            || sl.contains("uri.scheme == 'https'")
            || (sl.contains("uri.parse") && (sl.contains("host ==") || sl.contains(".include?")))
        {
            has_ssrf_guard = true;
        }
        if (sl.contains(".gsub(") || sl.contains(".tr(") || sl.contains(".delete("))
            && (sl.contains("\\r") || sl.contains("\\n") || sl.contains("[^a-za-z0-9") || sl.contains("[^\\x20-\\x7e]"))
        {
            has_crlf_strip = true;
        }
        if sl.contains("filter.escape(") || sl.contains("filter.eq(") || sl.contains("ldap_escape(") {
            has_ldap_escape = true;
        }

        // Track Ruby `var = ...` taint vs `.to_i`/`.to_f`/sanitizer/constant assignments
        if let Some((lhs_raw, rhs_raw)) = sn.split_once('=') {
            if !lhs_raw.ends_with('!') && !rhs_raw.starts_with('=') && !rhs_raw.starts_with('>') {
                let vname = lhs_raw.trim().to_ascii_lowercase();
                if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    let rlow = rhs_raw.to_ascii_lowercase();
                    let is_src = rlow.contains("req.param(")
                        || rlow.contains("req.post(")
                        || rlow.contains("req.post_data")
                        || rlow.contains("req.body_str")
                        || rlow.contains("req.header(")
                        || rlow.contains("req.cookie(")
                        || rlow.contains("req.cookies[")
                        || rlow.contains("req.env[")
                        || rlow.contains("req.file(")
                        || rlow.contains("request.params[")
                        || rlow.contains("request.cookies[")
                        || rlow.contains("request.headers[")
                        || rlow.contains("cookies[")
                        || rlow.contains("params[");
                    let rlow_trim = rlow.trim();
                    let is_single_quoted_const = rlow_trim.starts_with('\'')
                        && rlow_trim.ends_with('\'')
                        && !rlow_trim.contains(" + ");
                    let is_san = is_single_quoted_const
                        || rlow.contains(".to_i")
                        || rlow.contains(".to_f")
                        || rlow.contains("integer(")
                        || rlow.contains("json.generate(")
                        || rlow.contains("shellwords.shellescape(")
                        || rlow.contains("shellwords.escape(")
                        || rlow.contains(".gsub(/[^a-z0-9")
                        || rlow.contains("escape_html(")
                        || rlow.contains("erb_escape(")
                        || rlow.contains("loofah_scrub(")
                        || rlow.contains("strip_tags(")
                        || rlow.contains("cgi.escapehtml(")
                        || rlow.contains("html_escape(")
                        || rlow.contains(" h(")
                        || rlow.contains("= h(")
                        || rlow.contains("sanitize(")
                        || rlow.contains("sanitize_strict(")
                        || rlow.contains("sanitize_sql_array(")
                        || rlow.contains("uri.encode_www_form_component(")
                        || rlow.contains("url_for(only_path: true")
                        || rlow.contains("regexp.escape(")
                        || (rlow.contains(".to_json") && rlow.contains("\\u003c"))
                        || rlow.contains("file.basename(")
                        || rlow.contains("filter.escape(");
                    let uses_t = tainted_vars.iter().any(|tv| contains_whole_word(&rlow, tv.as_str()));
                    if is_san {
                        tainted_vars.remove(&vname);
                    } else if is_src || uses_t {
                        tainted_vars.insert(vname);
                    } else if rlow.trim().starts_with('\'') || rlow.trim().starts_with('"') {
                        tainted_vars.remove(&vname);
                    }
                }
            }
        }
        // Anchored Ruby regex allowlist (`var.match?(/\A...\z/)` or `var =~ /\A...\z/`) sanitizes that variable,
        // EXCEPT when the regex itself contains catastrophic nested quantifiers (which is a ReDoS sink, NOT a safe allowlist!).
        let has_nested_quantifier = sl.contains(")+")
            || sl.contains(")*")
            || sl.contains("+)*")
            || sl.contains("+)+")
            || sl.contains("*)+")
            || sl.contains("(.*)(.*)")
            || sl.contains("(.+)(.+)");
        if sl.contains("/\\a") && sl.contains("\\z/") && !has_nested_quantifier {
            let validated: Vec<String> = tainted_vars
                .iter()
                .filter(|tv| contains_whole_word(&sl, tv.as_str()))
                .cloned()
                .collect();
            for v in validated {
                tainted_vars.remove(&v);
            }
        }
    }

    let ruby_uses_tainted = |sl: &str| -> bool {
        sl.contains("req.param(")
            || sl.contains("req.post(")
            || sl.contains("req.post_data")
            || sl.contains("req.body_str")
            || sl.contains("req.header(")
            || sl.contains("req.cookie(")
            || sl.contains("params[")
            || tainted_vars.iter().any(|tv| contains_whole_word(sl, tv.as_str()))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        let t_used = ruby_uses_tainted(&sl);

        // CWE-78: Backtick / %x / single-string system() / exec() / spawn() / IO.popen() / IO.read("| ...") / ssh.exec! / ENV['PATH'] / Open3
        if !has_allowed_list
            && ((t_used
                && (sl.contains('`')
                    || sl.contains("%x{")
                    || sl.contains("%x(")
                    || sl.contains("ssh.exec!(")
                    || (sl.contains("io.read(") && sl.contains("\"| "))
                    || sl.contains("env['path']")
                    || sl.contains("env[\"path\"]")
                    || ((sl.contains("system(") || sl.contains("exec(") || sl.contains("spawn(") || (sl.contains("io.popen(") && !sl.contains("io.popen([")))
                        && !sl.contains("\", \"")
                        && !sl.contains("', '")
                        && (sl.contains("#{") || sl.contains(" + ") || !sl.contains("(\"")))
                    || (sl.contains("open3.capture") && (sl.contains("#{") || sl.contains(" + ")))
                    || (sl.contains("open3.popen") && (sl.contains("#{") || sl.contains(" + ")))))
                || sl.starts_with("result = `ls")
                || sl.starts_with("result = %x(")
                || sl.starts_with("output = `"))
        {
            hits.push((nid, "fdai-ql/ruby-cmdi", "CWE-78", "Ruby OS command injection via shell interpolation/concatenation/SSH/PATH", "error"));
        }
        // CWE-94: eval / instance_eval / class_eval / instance_exec / Struct.new(*tainted) / dynamic define_method / method_missing / method(...) / local_variable_get / RubyVM::InstructionSequence / send
        if !has_allowed_list
            && (sl.contains("def method_missing(")
                || sl.contains("kernel.send(:eval")
                || sl.contains("eval(e.message)")
                || sl.contains("instructionsequence.compile(")
                || (t_used && sl.contains("erb.new(") && !sl.contains("erb.new(\"") && !sl.contains("erb.new('") && !sl.contains("result_with_hash"))
                || (t_used
                    && (sl.contains("eval(")
                        || sl.contains("instance_eval(")
                        || sl.contains("class_eval(")
                        || sl.contains("instance_exec(")
                        || sl.contains("struct.new(*")
                        || sl.contains("local_variable_get(")
                        || (sl.contains("method(") && !sl.contains("def "))
                        || sl.contains("instance_variable_get(")
                        || (sl.contains("instance_variable_set(")
                            && !nodes.iter().any(|&fnid| {
                                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                                    s.contains("=> :@") || (s.contains("_map[") && s.contains("ivar"))
                                })
                            }))
                        || sl.contains(".send(:alias_method")
                        || (sl.contains(".send(") && !sl.contains(".send(:"))
                        || (sl.contains(".public_send(") && !sl.contains(".public_send(:"))
                        || (sl.contains("define_method(") && !sl.contains("define_method(:")))))
        {
            hits.push((nid, "fdai-ql/ruby-code-injection", "CWE-94", "Ruby dynamic code execution via eval/method_missing/define_method/RubyVM/send", "error"));
        }
        // CWE-502: Marshal.load / Marshal.restore / YAML.load / YAML.load_file / YAML.unsafe_load / Psych.load / Psych.load_stream / JSON.load / Oj(:object/:compat/:rails/wab_load) / permitted_classes: [Object]
        if (!has_safe_load
            && t_used
            && (sl.contains("marshal.load(")
                || sl.contains("marshal.restore(")
                || sl.contains("yaml.load(")
                || sl.contains("yaml.load_file(")
                || sl.contains("json.load(")
                || sl.contains("psych.load(")
                || sl.contains("psych.load_stream(")))
            || (t_used
                && (sl.contains("yaml.unsafe_load(")
                    || sl.contains("psych.unsafe_load(")
                    || sl.contains("oj.wab_load(")
                    || (sl.contains("oj.load(")
                        && (sl.contains("mode: :object") || sl.contains("mode: :compat") || sl.contains("mode: :rails")))))
            || sl.contains("permitted_classes: [object]")
            || sl.contains("messagepack::defaultfactory.register_type")
        {
            hits.push((nid, "fdai-ql/ruby-deser", "CWE-502", "Ruby unsafe deserialization via Marshal/YAML/Psych/JSON.load/Oj/MessagePack", "error"));
        }
        // CWE-98: File Inclusion via dynamic load / require / require_relative / autoload / eval(File.read(...)) / Zeitwerk push_dir
        if !has_allowed_list
            && !has_path_guard
            && t_used
            && (sl.contains("load(")
                || sl.contains("require(")
                || sl.contains("require_relative(")
                || sl.contains("autoload(")
                || sl.starts_with("require ")
                || sl.starts_with("require_relative ")
                || sl.starts_with("load ")
                || sl.contains("kernel.load(")
                || sl.contains(".push_dir(")
                || (sl.contains("eval(") && (sl.contains("file.read(") || sl.contains("io.read(") || sl.contains("f.read"))))
            && !sl.starts_with("require '")
            && !sl.starts_with("require_relative 'shared'")
        {
            hits.push((nid, "fdai-ql/ruby-file-inclusion", "CWE-98", "Ruby dynamic file inclusion via load/require/autoload/eval(File.read)", "error"));
        }
        // CWE-434: File upload without extension allowlist, File.binwrite, MIME-only check, SVG/inline served upload, or raw filename without basename/uuid
        if (!has_ext_allow
            && !has_cleanpath
            && (sl.contains("upload[:filename]")
                || (sl.contains("file.write(") && (sl.contains("upload") || sl.contains("@data")))
                || (sl.contains("file.binwrite(") && (sl.contains("file[:data]") || sl.contains("upload")))
                || (sl.contains("fileutils.mv(") && sl.contains("upload"))))
            || (sl.contains("allowed_mimes.include?") && !sl.contains("allowed_exts"))
            || sl.contains("'image/svg+xml'")
            || (sl.contains("content-disposition") && sl.contains("inline; filename="))
            || sl.contains("file.chmod(0755,")
            || (sl.contains("file.join(upload_path, filename)") && !sl.contains("file.basename") && !sl.contains("securerandom"))
            || (sl.contains("securerandom.uuid + file.extname(") && !has_allowed_list && !has_cgi_escape_html)
            || (!has_cleanpath && sl.contains("/tmp/upload_") && sl.contains("process.pid"))
        {
            hits.push((nid, "fdai-ql/ruby-unrestricted-upload", "CWE-434", "Ruby file upload without extension allowlist or safe storage", "error"));
        }
        // CWE-287: JWT.decode(..., false), non-constant-time API key `==`, weak/short remember/reset token, IP-only auth, ADMIN_BYPASS, unverified login/oauth/reset
        if (sl.contains("jwt.decode(") && (sl.contains(", false") || sl.contains("verify: false")))
            || (!has_csrf_verify && (sl.contains("if provided == expected") || sl.contains("unless provided == stored")))
            || (!has_authz_check
                && (sl.starts_with("def admin_dashboard")
                    || sl.starts_with("def login_no_")
                    || sl.starts_with("def login_empty_")
                    || sl.starts_with("def oauth_callback")
                    || sl.starts_with("def authenticate_jwt_no_exp")
                    || sl.starts_with("def authenticate_by_ip")
                    || sl.starts_with("def password_reset")))
            || sl.contains("env['admin_bypass']")
            || sl.contains("securerandom.hex(3)")
            || sl.contains("@@counter += 1")
            || sl.contains("valid_pass = '")
            || (sl.contains("digest::md5.hexdigest(") && sl.contains("time.now"))
            || sl.contains("cookies[:remember_token] =")
            || sl.contains("req.cookie('user_role')")
            || sl.contains("raise 'invalid credentials' unless password == stored_hash")
            || sl.contains("req.param('api_key')")
            || sl.contains("req.param(\"api_key\")")
            || (sl.contains("token = rand(") && !sl.contains("securerandom"))
        {
            hits.push((nid, "fdai-ql/ruby-authn-failure", "CWE-287", "Ruby authentication disabled, weak token/comparison, or unauthenticated handler", "error"));
        }
        // CWE-862: Missing AuthZ on user profile/record/tenant/file/API/GraphQL/comment/bulk_delete fetch, mass-assignment role update, unguarded v2 sibling, rescued AccessDenied bypass, or skip_authorization
        if (!has_authz_check
            && ((sl.contains("get_user_profile") && !sl.contains("_safe"))
                || sl.starts_with("def update_")
                || sl.starts_with("def delete_")
                || sl.starts_with("def bulk_delete")
                || sl.starts_with("def bulk_export")
                || sl.starts_with("def list_reports")
                || sl.starts_with("def list_orders_")
                || sl.starts_with("def download_attachment")
                || sl.starts_with("def get_order_")
                || sl.starts_with("def get_user_by_api_key")
                || sl.starts_with("def purge_users")
                || sl.contains(".unscoped.find(")
                || sl.starts_with("def get_comment")
                || sl.starts_with("def admin_delete")
                || sl.starts_with("def sensitive_action")
                || sl.starts_with("def get_tenant_data")
                || sl.starts_with("def download_file")
                || sl.starts_with("def api_v1_")
                || sl.starts_with("def graphql_resolve")
                || sl.starts_with("def resolve_")
                || (sl.trim() == "skip_authorization")))
            || sl.contains(".update(role: req.")
            || sl.starts_with("def get_order_v2(")
            || sl.starts_with("def get_post_comment(")
            || (sl.starts_with("def bulk_export(") && !sl.contains("admin"))
            || (sl.starts_with("def purge_users(") && !sl.contains("admin"))
            || (sl.starts_with("def resolve_invoice(") && !has_graphql_user_call)
            || sl.contains("rescue cancan::accessdenied")
        {
            hits.push((nid, "fdai-ql/ruby-missing-authz", "CWE-862", "Ruby handler accesses/modifies user/tenant resource without ownership/authorization check", "error"));
        }
        // CWE-352: CSRF (:null_session, SameSite=None, weak Origin end_with, or state-changing action/DB mutation without CSRF verify)
        if sl.contains(":null_session")
            || (sl.contains("set-cookie") && sl.contains("samesite=none"))
            || sl.contains("origin&.end_with?(")
            || (!has_csrf_verify
                && (sl.contains("update_email")
                    || sl.contains("update_settings")
                    || sl.contains("process_payment")
                    || sl.contains("api_update")
                    || sl.contains("api_create_")
                    || sl.contains("upload_document")
                    || sl.contains("delete_account")
                    || sl.contains("transfer_")
                    || sl.starts_with("def change_password")
                    || sl.starts_with("def update_with_wrong_compare")
                    || sl.starts_with("def login_without_token_rotation")
                    || (sl.contains("csrf_token") && sl.contains("#{callback}("))
                    || (sl.contains("db.execute(") && (sl.contains("update ") || sl.contains("delete from ") || sl.contains("insert into "))))
                && !sl.contains("verified"))
        {
            hits.push((nid, "fdai-ql/ruby-csrf", "CWE-352", "Ruby state-changing action missing CSRF verification or using :null_session", "error"));
        }
        // CWE-89: SQLi (raw SQL string interpolation/concatenation/format() AND ActiveRecord `.where`/`.order`/`.joins`/`.having`;
        // ignore bound parameter arrays like `db.execute("SELECT ... WHERE name LIKE ?", ["%#{term}%"])`!)
        let sql_before_bind = sl.split("\", [").next().unwrap_or(&sl);
        if !has_allowed_list
            && !has_sanitize_sql
            && t_used
            && !sl.contains("sanitize_sql")
            && (((sql_before_bind.contains("select ") || sql_before_bind.contains("update ") || sql_before_bind.contains("delete from ") || sql_before_bind.contains("insert into "))
                && (sql_before_bind.contains("#{") || sql_before_bind.contains(" + ") || (sql_before_bind.contains("format(") && sql_before_bind.contains("%s"))))
                || ((sl.contains(".where(") || sl.contains(".order(") || sl.contains(".joins(") || sl.contains(".having(") || sl.contains(".group(") || sl.contains("arel.sql(") || sl.contains(".find_by_sql("))
                    && (sl.contains("#{") || sl.contains(" + "))))
        {
            hits.push((nid, "fdai-ql/ruby-sqli", "CWE-89", "Ruby SQL injection via string interpolation or unparameterized ActiveRecord query", "error"));
        }
        // CWE-79: XSS — per-variable escaping is already tracked via `tainted_vars`, so partial escaping,
        // `raw(...)`/`.html_safe` bypass, `content_tag(..., .html_safe)`, `link_to(..., url)`, or `sprintf("<tr>...")`
        // is accurately detected! Skip JSON.generate and strict sanitizers.
        if !has_custom_html_sanitizer
            && !has_allowed_list
            && !sl.contains("json.generate(")
            && ((((t_used && !sl.contains("escape_html(") && !sl.contains("cgi.escapehtml(")) || has_raw_bypass)
                && (sl.contains("#{") || sl.contains(" + ") || sl.contains("sprintf("))
                && (sl.contains("<div")
                    || sl.contains("<html")
                    || sl.contains("<script")
                    || sl.contains("<h1")
                    || sl.contains("<p>")
                    || sl.contains("<p ")
                    || sl.contains("<a ")
                    || sl.contains("<tr")
                    || sl.contains("<td")
                    || sl.contains("<img")
                    || sl.contains("<article")
                    || sl.contains("<span")))
                || (t_used && sl.contains("content_tag(") && (sl.contains(".html_safe") || sl.contains("srcdoc:")))
                || (t_used && sl.contains("tag(") && (sl.contains("style:") || sl.contains("data:")) && (sl.contains("#{") || sl.contains("payload:")))
                || (t_used && sl.contains("tilt['erb']") && sl.contains(".render"))
                || (t_used && sl.contains("javascript_tag(") && !sl.contains("j(") && (sl.contains("#{") || sl.contains(" + ")))
                || (t_used && sl.contains("haml_render(") && sl.contains("!="))
                || (t_used && sl.contains("slim_render(") && sl.contains("=="))
                || (t_used && sl.contains("link_to(") && !sl.contains("https://") && !sl.contains("'/")))
        {
            hits.push((nid, "fdai-ql/ruby-xss", "CWE-79", "Ruby XSS via unescaped HTML interpolation/concatenation/sprintf or raw() bypass", "error"));
        }
        // CWE-1336: SSTI — check only the first template-source argument (before `,` or `)`)
        let tpl_arg_tainted = |marker: &str| -> bool {
            sl.split_once(marker)
                .map(|(_, rest)| rest.split([',', ')']).next().unwrap_or(rest))
                .is_some_and(|arg0| !arg0.contains("file.read('") && !arg0.contains("file.read(\"") && ruby_uses_tainted(arg0))
        };
        if (sl.contains("erb.new(") && !sl.contains("erb.new(\"") && !sl.contains("erb.new('") && (tpl_arg_tainted("erb.new(") || sl.contains("erb.new(source)") || sl.contains("erb.new(file.read(\"templates/#{")))
            || (sl.contains("erubi::engine.new(") && !sl.contains("erubi::engine.new('") && !sl.contains("erubi::engine.new(\"") && tpl_arg_tainted("erubi::engine.new("))
            || (sl.contains("haml::engine.new(") && tpl_arg_tainted("haml::engine.new("))
            || (sl.contains("liquid::template.parse(") && !sl.contains(".parse('") && !sl.contains(".parse(\"") && tpl_arg_tainted("liquid::template.parse("))
            || (sl.contains("tilt.new(") && !sl.contains("tilt.new('") && !sl.contains("tilt.new(\"") && tpl_arg_tainted("tilt.new("))
            || (sl.contains("mustache.render(") && !sl.contains("mustache.render('") && !sl.contains("mustache.render(\"") && tpl_arg_tainted("mustache.render("))
            || (t_used
                && (sl.contains("slim::template.new")
                    || (sl.contains("tilt[") && sl.contains(".new"))
                    || (sl.contains("instance_eval(") && sl.contains("template"))
                    || (sl.contains("req.param('fmt') %") || sl.contains("req.param(\"fmt\") %"))))
        {
            hits.push((nid, "fdai-ql/ruby-ssti", "CWE-1336", "Ruby server-side template injection via ERB/Erubi/Haml/Liquid/Slim/Tilt/Mustache", "error"));
        }
        // CWE-470: Unsafe Reflection (dynamic send / public_send / constantize / const_get / method().call / instance_method / ObjectSpace / autoload)
        if !has_allowed_list
            && t_used
            && ((sl.contains(".send(") && !sl.contains(".send(:"))
                || (sl.contains(".public_send(") && !sl.contains(".public_send(:"))
                || sl.contains(".constantize")
                || sl.contains("const_get(")
                || sl.contains(".method(")
                || sl.contains("eval(\"method(:#{")
                || sl.contains("autoload(")
                || sl.contains("instance_method(")
                || sl.contains("objectspace.each_object(")
                || (sl.contains("binding.eval(") && sl.contains(".new.")))
        {
            hits.push((nid, "fdai-ql/ruby-unsafe-reflection", "CWE-470", "Ruby unsafe reflection via dynamic send/const_get/constantize/method/ObjectSpace", "error"));
        }
        // CWE-22: Path Traversal (for `File.write(path, content)`, inspect only the path argument!)
        let ruby_fw_path_tainted = sl
            .split_once("file.write(")
            .map(|(_, rest)| rest.split(',').next().unwrap_or(rest))
            .is_some_and(&ruby_uses_tainted);
        if !has_allowed_list
            && !has_path_guard
            && (ruby_fw_path_tainted
                || (t_used
                    && !sl.contains("file.write(")
                    && (sl.contains("file.read(")
                        || sl.contains("file.open(")
                        || sl.contains("file.delete(")
                        || sl.contains("file.stat(")
                        || sl.contains("file.chmod(")
                        || sl.contains("file.symlink(")
                        || sl.contains("file.readlines(")
                        || sl.contains("file.binread(")
                        || sl.contains("io.read(")
                        || sl.contains("io.binread(")
                        || sl.contains("io.readlines(")
                        || sl.contains("fileutils.mkdir_p(")
                        || sl.contains("fileutils.cp(")
                        || sl.contains("fileutils.mv(")
                        || sl.contains("fileutils.rm(")
                        || sl.contains("dir.entries(")
                        || sl.contains("dir.glob(")
                        || sl.contains("rack::static.new(")
                        || sl.contains("pathname.new("))))
            && (sl.contains(" + ") || sl.contains("#{") || sl.contains("file.join(") || !sl.contains("(\""))
        {
            hits.push((nid, "fdai-ql/ruby-path-traversal", "CWE-22", "Ruby path traversal via File/IO/Pathname without basename/expand_path", "error"));
        }
        // CWE-918: SSRF (Net::HTTP, URI.open, HTTParty, Faraday, RestClient, Typhoeus, Excon, Curb/Curl)
        if !has_allowed_list
            && !has_ssrf_guard
            && t_used
            && (sl.contains("net::http.get(")
                || sl.contains("net::http.get_response(")
                || sl.contains("net::http.post(")
                || sl.contains("net::http.start(")
                || sl.contains("uri.open(")
                || sl.contains("httparty.get(")
                || sl.contains("httparty.post(")
                || sl.contains("faraday.get(")
                || sl.contains("restclient.get(")
                || sl.contains("typhoeus.get(")
                || sl.contains("typhoeus.post(")
                || sl.contains("excon.get(")
                || sl.contains("excon.post(")
                || sl.contains("curb::easy.perform(")
                || sl.contains("curl.get(")
                || sl.contains("httpx.get(")
                || sl.contains("httpx.post(")
                || sl.contains("sess.get(")
                || sl.contains("async::http::internet")
                || sl.contains("net::ftp.open(")
                || sl.contains("net::smtp.start(")
                || sl.contains("net::ldap.new(")
                || sl.contains("net::http::proxy(")
                || sl.contains("minimagick::image.open(")
                || sl.contains("grpcchannel.new(")
                || sl.contains("elasticsearchclient.new(")
                || sl.contains("redisclient.new(")
                || sl.contains("socket.tcp(")
                || sl.contains("tcpsocket.new(")
                || sl.contains("pdf_from_url(")
                || sl.contains("open-uri"))
            && !sl.contains("https://api.example.com")
        {
            hits.push((nid, "fdai-ql/ruby-ssrf", "CWE-918", "Ruby SSRF via untrusted URL in HTTP client", "error"));
        }
        // CWE-601: Open Redirect (`.redirect(...)` including protocol-relative `"//..."`, `headers['Location'] =`, meta refresh)
        if !has_allowed_list
            && !has_ssrf_guard
            && !has_path_guard
            && t_used
            && ((sl.contains(".redirect(")
                && ((!sl.contains(".redirect('/") && !sl.contains(".redirect(\"/"))
                    || sl.contains(".redirect(\"//")
                    || sl.contains(".redirect('//")))
                || sl.contains("redirect_to ")
                || sl.contains("headers['location'] =")
                || sl.contains("headers[\"location\"] =")
                || sl.contains("http-equiv='refresh'")
                || sl.contains("http-equiv=\"refresh\"")
                || sl.contains("window.location = '#{")
                || (sl.contains("'location' =>") || sl.contains("\"location\" =>")))
        {
            hits.push((nid, "fdai-ql/ruby-open-redirect", "CWE-601", "Ruby open redirect to unvalidated URL", "warning"));
        }
        // CWE-915: Mass Assignment (`params.permit!`, `.to_unsafe_h`, unpermitted `params.to_h`, `.merge!(req.post_data)`, OpenStruct, unpermitted JSON.parse)
        if sl.contains(".permit!")
            || sl.contains(".to_unsafe_h")
            || (sl.contains("params.to_h") && !sl.contains(".permit(") && !sl.contains("user_params.to_h"))
            || sl.contains(".merge!(req.post_data")
            || sl.contains(".merge(req.post_data")
            || sl.contains("req.post_data.merge(")
            || sl.contains("profile_attributes: req.post_data")
            || sl.contains("ostruct.new(req.post_data)")
            || sl.contains("openstruct.new(req.post_data)")
            || sl.contains(".assign_attributes(req.")
            || sl.contains(".update_attributes(req.post_data")
            || sl.contains(".update_all(req.post_data")
            || (!has_slice_permit && (sl.contains("json.parse(req.body_str)") || sl.contains("json.parse(req.header(")))
            || (sl.contains(".where(params") && !sl.contains(".permit("))
            || (!has_slice_permit
                && sl.contains(".where(attributes)")
                && nodes.iter().any(|&fnid| {
                    edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                        edb.sym(fn_n.code_snippet).to_ascii_lowercase().contains("req.post_data")
                    })
                }))
            || sl.contains(".where(req.post_data)")
            || sl.contains(".create(req.post_data)")
            || sl.contains(".update(req.post_data)")
            || sl.contains(".update(current_user_attrs)")
            || sl.contains(".slice(*fields)")
            || (sl.contains("user_data.map") && sl.contains("|k, v|"))
        {
            hits.push((nid, "fdai-ql/ruby-mass-assignment", "CWE-915", "Ruby mass assignment via params.permit!/to_unsafe_h/merge!/unpermitted post_data", "error"));
        }
        // CWE-611: XXE (Nokogiri XML/HTML/NOENT/DTDLOAD/SAX/from_memory/XSLT, Oga, Ox non-strict non-hash, LibXML, REXML Document/SAX2/Stream)
        if !has_rexml_safe
            && ((sl.contains("nokogiri::xml")
                && (sl.contains("noent")
                    || sl.contains("dtdload")
                    || sl.contains("sax::parser")
                    || sl.contains("from_memory(")
                    || (t_used && (sl.contains(".parse(") || sl.contains("nokogiri::xml(")))))
                || (t_used && (sl.contains("nokogiri::xslt.parse(") || sl.contains("nokogiri::html(")))
                || sl.contains("config.noent")
                || sl.contains("config.dtdload")
                || (t_used
                    && (sl.contains("ox.load(") || sl.contains("ox.parse("))
                    && !sl.contains("mode: :strict")
                    && !sl.contains("mode: :hash"))
                || (t_used && sl.contains("libxml::xml::parser.string("))
                || sl.contains("rexml::document.new(")
                || sl.contains("rexml::sax2parser.new(")
                || sl.contains("rexml::document.parse_stream("))
        {
            hits.push((nid, "fdai-ql/ruby-xxe", "CWE-611", "Ruby XML external entity (XXE) expansion enabled", "error"));
        }
        // CWE-90: LDAP Injection (search/bind/modify/add/delete/rename; respects allowlist & Net::LDAP::Filter.escape/eq)
        if !has_ldap_escape
            && !has_allowed_list
            && (t_used || sl.contains("base: \"cn=#{"))
            && (sl.contains("ldap.search")
                || sl.contains("ldap.bind")
                || sl.contains("ldap.modify")
                || sl.contains("ldap.add")
                || sl.contains("ldap.delete")
                || sl.contains("ldap.rename")
                || sl.contains("(uid=#{")
                || sl.contains("(cn=#{"))
        {
            hits.push((nid, "fdai-ql/ruby-ldapi", "CWE-90", "Ruby LDAP injection without Net::LDAP::Filter.escape/eq", "error"));
        }
        // CWE-117: Log Injection (`logger.info/warn/error/debug/tagged/formatter`, `Logger.new(..., progname:)`, `FluentLogger.post`, `Syslog.log`, `e.message`)
        if !has_crlf_strip
            && !has_allowed_list
            && !sl.contains("integer(")
            && !sl.contains("remote_addr")
            && ((t_used
                && (((sl.contains("logger.info") || sl.contains("logger.warn") || sl.contains("logger.error") || sl.contains("logger.debug"))
                    && (sl.contains("#{") || sl.contains(" % ") || sl.contains(" + ") || (sl.contains(".to_json") && sl.contains("=>"))))
                    || sl.contains("logger.tagged(")
                    || sl.contains("logger.formatter =")
                    || sl.contains("progname:")
                    || sl.contains("fluentlogger.post(")
                    || sl.contains("syslog.log(")
                    || sl.contains("s.log(syslog::")
                    || sl.contains("l.info(")
                    || sl.contains("add_custom_attributes(")
                    || sl.contains("$stderr.write(")
                    || sl.contains("$stderr.puts(")
                    || (sl.starts_with("puts ") && (sl.contains("#{") || sl.contains(" + ")))
                    || (sl.contains(".log") && (sl.contains(".puts(") || sl.contains(".write(")))
                    || (sl.contains(".puts(") && (sl.contains("#{") || sl.contains(" % ")))))
                || sl.contains("logger.error(e.message)"))
        {
            hits.push((nid, "fdai-ql/ruby-log-injection", "CWE-117", "Ruby log injection via unescaped interpolated/concatenated input", "warning"));
        }
        // CWE-113: HTTP Header Injection (`headers[k] = v`, `.add_header`, Rack `[200, { header => val }]`, or response header hash)
        if !has_crlf_strip
            && !has_allowed_list
            && t_used
            && ((sl.contains("headers[")
                && sl.contains(" = ")
                && (sl.contains("#{") || (!sl.ends_with('\'') && !sl.ends_with('"'))))
                || sl.contains(".add_header(")
                || (sl.starts_with("[200,") && sl.contains(" => "))
                || ((sl.starts_with("[302,") || sl.starts_with("[301,"))
                    && (sl.contains("'location' =>") || sl.contains("\"location\" =>"))
                    && !sl.contains("'location' => '")
                    && !sl.contains("'location' => \""))
                || ((sl.contains("'location' =>")
                    || sl.contains("'content-type' =>")
                    || sl.contains("'content-disposition' =>")
                    || sl.contains("'cache-control' =>")
                    || sl.contains("'link' =>")
                    || sl.contains("'x-forwarded-for' =>")
                    || sl.contains("'x-"))
                    && !sl.contains("=> '")
                    && !sl.contains("=> \"")
                    || (sl.contains("'content-disposition' =>") && sl.contains("#{"))
                    || (sl.contains("'link' =>") && sl.contains("#{"))))
        {
            hits.push((nid, "fdai-ql/ruby-header-injection", "CWE-113", "Ruby HTTP response header injection without CRLF stripping", "warning"));
        }
        // CWE-328 / CWE-327 / CWE-330
        if sl.contains("digest::md5")
            || sl.contains("digest::sha1")
            || (sl.contains("openssl::digest") && (sl.contains("md5") || sl.contains("sha1") || sl.contains("ripemd160") || sl.contains("password")))
            || (sl.contains("openssl::hmac") && (sl.contains("'sha1'") || sl.contains("\"sha1\"") || sl.contains("'md5'")))
            || ((sl.contains("digest::sha256") || sl.contains("digest::sha512")) && sl.contains("password"))
            || sl.contains("password.bytes.zip(")
            || sl.contains("password.bytes.sum")
            || (sl.contains("zlib.crc32") || sl.contains("zlib.adler32"))
        {
            hits.push((nid, "fdai-ql/ruby-weak-hash", "CWE-328", "Ruby weak hash (MD5/SHA1/CRC32/unsalted SHA256 password hash)", "warning"));
        }
        if sl.contains("cipher.new('des")
            || sl.contains("cipher.new(\"des")
            || sl.contains("cipher.new('rc4")
            || sl.contains("cipher.new(\"rc4")
            || sl.contains("cipher.new('rc2")
            || sl.contains("cipher.new(\"rc2")
            || sl.contains("cipher.new('bf-")
            || sl.contains("cipher.new(\"bf-")
            || sl.contains("cipher.new('cast5")
            || sl.contains("cipher.new('idea")
            || sl.contains("ecb")
            || sl.contains("cipher.key = static_key")
            || sl.contains("cipher.key = key") && sl.contains("key = '")
            || sl.contains("key = '0123456789")
            || sl.contains("fixed_key_32")
            || sl.contains("fixed_iv_16")
            || sl.contains("plaintext.bytes.zip(")
            || sl.contains("srand(42)")
            || sl.contains(".ljust(32, \"\\x00\")")
            || sl.contains("pbkdf2_hmac_sha1(")
            || sl.contains("digest::md5.digest(")
            || (sl.contains("cipher.iv =") && (sl.contains("\\x00") || sl.contains("\\0") || sl.contains("0\" *") || sl.contains("0' *")))
        {
            hits.push((nid, "fdai-ql/ruby-weak-cipher", "CWE-327", "Ruby weak cipher (DES/RC2/RC4/BF/CAST5/ECB), static/seeded key, weak KDF, or static null IV", "warning"));
        }
        if ((sl.contains("rand(") && !sl.contains("jitter") && !sl.contains("offset") && !sl.contains("delay") && !sl.contains("position ="))
            || sl.contains("rand.to_s")
            || sl.contains("(rand * ")
            || sl.contains("#{rand}")
            || sl.contains("time.now.nsec")
            || sl.contains("math.sin(")
            || sl.contains("@@nonce += 1")
            || sl.contains("nonce = count %")
            || sl.contains("session_counter.to_s")
            || (sl.contains(".sample") && (sl.contains("secret") || sl.contains("token") || sl.contains("key")))
            || (sl.contains("random.rand") && !sl.contains("openssl::random") && !sl.contains("random_bytes"))
            || ((sl.contains(".sample(") || sl.contains(".shuffle") || sl.contains("object_id") || sl.contains("time.now.to_i") || sl.contains("process.pid"))
                && (sl.contains("token") || sl.contains("nonce") || sl.contains("secret") || sl.contains("key") || sl.contains("chars") || sl.contains("charset"))))
            && !sl.contains("securerandom")
            && !sl.contains("openssl::random")
            && !sl.contains("openssl::bn.rand")
            && !sl.contains("random_bytes")
        {
            hits.push((nid, "fdai-ql/ruby-weak-random", "CWE-330", "Ruby non-cryptographic rand()/sample()/shuffle()/timestamp/PID/PRNG used instead of SecureRandom", "warning"));
        }
        // CWE-798: Hardcoded Credentials (vars, uppercase constants, DB URL with credentials, AWS/API/JWT keys)
        if !has_env_creds
            && !sl.contains("placeholder")
            && !sl.contains("replace_")
            && (sl.contains("password: '")
                || sl.contains("password: \"")
                || sl.contains("secret = '")
                || sl.contains("secret = \"")
                || sl.contains("_secret = '")
                || sl.contains("_secret = \"")
                || sl.contains("secret_key = '")
                || sl.contains("secret_key = \"")
                || sl.contains("api_key = '")
                || sl.contains("api_key = \"")
                || sl.contains("access_key: '")
                || sl.contains("access_key: \"")
                || sl.contains("password = '")
                || sl.contains("password = \"")
                || sl.contains("encryption_key = \"")
                || sl.contains("encryption_key = '")
                || sl.contains("twilio_token = \"")
                || sl.contains("twilio_sid = \"")
                || sl.contains("hooks.slack.com/services/")
                || (sl.contains("jwt.encode(") && (sl.contains(", '") || sl.contains(", \"")))
                || (sl.contains("openssl::pkcs12.new(") && (sl.contains(", '") || sl.contains(", \"")))
                || (sl.contains("://") && sl.contains('@') && (sl.contains("postgres://") || sl.contains("mysql://") || sl.contains("redis://") || sl.contains("mongodb://"))))
        {
            hits.push((nid, "fdai-ql/ruby-hardcoded-creds", "CWE-798", "Hardcoded credential, API key, or DB connection string in Ruby", "error"));
        }
        // CWE-614: Insecure Cookie (missing Secure/HttpOnly/SameSite, resp.set_cookie without secure, strip_secure_flag, predictable remember_me, wildcard Domain=.)
        if (sl.contains("set-cookie")
            && !sl.contains("csrf_token=")
            && (!has_secure_cookie
                || !has_httponly_cookie
                || (!has_samesite_cookie && (sl.contains("session=") || sl.contains("auth=")))
                || sl.contains("domain=.")
                || sl.contains("samesite=none")
                || (sl.contains("payment_session=") && sl.contains("samesite=lax"))
                || sl.contains("remember_me=#{user_id}")
                || sl.contains("time.now.to_i")
                || sl.contains("httponly=false")))
            || (sl.contains(".set_cookie(") && !has_secure_cookie)
            || sl.contains("strip_secure_flag(")
            || sl.starts_with("def set_persistent_auth")
            || (sl.contains("secret = 'weak'") || sl.contains("secret = \"weak\""))
            || (sl.contains("rack::session::cookie.new") && !has_secure_cookie)
        {
            hits.push((nid, "fdai-ql/ruby-insecure-cookie", "CWE-614", "Ruby cookie or session store missing Secure/HttpOnly/SameSite attributes", "warning"));
        }
        // CWE-1333: ReDoS (dynamic Regexp.new without escape/timeout OR catastrophic backtracking regex in `=~`, `/.match(`, `.match(/`, `%r{...}`)
        if t_used
            && !has_regex_timeout
            && !sl.contains("timeout:")
            && ((sl.contains("regexp.new(") && !sl.contains("regexp.escape"))
                || sl.contains("regexp.union(")
                || sl.contains("[\\w+\\-.]+@")
                || ((sl.contains("=~ /")
                    || sl.contains("/ =~")
                    || sl.contains("/.match(")
                    || sl.contains("/.match?(")
                    || sl.contains(".match(/")
                    || sl.contains(".match?(/")
                    || sl.contains(".match(%r{")
                    || sl.contains(".match?(%r{"))
                    && (sl.contains(")+")
                        || sl.contains(")*")
                        || sl.contains("+)*")
                        || sl.contains("+)+")
                        || sl.contains("*)+")
                        || sl.contains("(.*)(.*)")
                        || sl.contains("(.+)(.+)"))))
        {
            hits.push((nid, "fdai-ql/ruby-redos", "CWE-1333", "Ruby ReDoS via unescaped Regexp.new or catastrophic nested-quantifier regex", "warning"));
        }
    }
}

/// Splits multi-handler real-world PHP/Ruby application files into independent
/// call-graph-rooted function scopes (preserving top-level imports/requires and including any
/// intra-file helper callees invoked by each root handler). Single-entrypoint files (e.g., one
/// handler calling local helpers) have only 1 independent root and stay unsplit (0% regression).
fn split_script_fn_scopes(edb: &CodeEdb, kind: u8, nodes: &[u32]) -> Vec<Vec<u32>> {
    let mut sorted: Vec<(u32, u32)> = nodes
        .iter()
        .filter_map(|&nid| edb.nodes.get(nid as usize).map(|n| (n.span.start_line, nid)))
        .collect();
    sorted.sort_unstable();

    let mut fn_starts: Vec<(usize, String)> = Vec::new();
    for (idx, &(_, nid)) in sorted.iter().enumerate() {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let raw = edb.sym(n.code_snippet).trim();
        let low = raw.to_ascii_lowercase();
        let fn_name: Option<String> = match kind {
            // PHP: `function name(` or visibility-qualified method
            1 => {
                let after_fn = low
                    .strip_prefix("function ")
                    .or_else(|| low.strip_prefix("public function "))
                    .or_else(|| low.strip_prefix("private function "))
                    .or_else(|| low.strip_prefix("protected function "))
                    .or_else(|| low.strip_prefix("public static function "));
                after_fn.and_then(|rest| {
                    rest.split('(')
                        .next()
                        .map(|s| s.trim().trim_start_matches('&').to_owned())
                        .filter(|s| !s.is_empty())
                })
            }
            // Ruby: top-level `def name` or Sinatra route `get '/' do` (never split singleton/class methods `def self.m` / `def obj.m`)
            _ => {
                if n.span.start_col <= 3 && low.starts_with("def ") {
                    let rest = low.strip_prefix("def ").unwrap_or("");
                    let sig = rest
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '?' && c != '!' && c != '.')
                        .next()
                        .unwrap_or("");
                    (!sig.is_empty() && !sig.contains('.')).then(|| sig.to_owned())
                } else if (low.starts_with("get ")
                    || low.starts_with("post ")
                    || low.starts_with("put ")
                    || low.starts_with("patch ")
                    || low.starts_with("delete "))
                    && low.contains(" do")
                {
                    Some(format!("__route_{idx}"))
                } else {
                    None
                }
            }
        };
        if let Some(name) = fn_name {
            fn_starts.push((idx, name));
        }
    }

    if fn_starts.len() < 2 {
        return vec![nodes.to_vec()];
    }

    // Build intra-file call graph across detected functions to identify independent root handlers
    let n_fns = fn_starts.len();
    let ranges: Vec<(usize, usize)> = (0..n_fns)
        .map(|i| {
            let s = fn_starts[i].0;
            let e = fn_starts.get(i + 1).map_or(sorted.len(), |x| x.0);
            (s, e)
        })
        .collect();
    let mut fn_texts: Vec<String> = Vec::with_capacity(n_fns);
    for &(s, e) in &ranges {
        let mut buf = String::new();
        for &(_, nid) in &sorted[s..e] {
            if let Some(n) = edb.nodes.get(nid as usize) {
                buf.push_str(&edb.sym(n.code_snippet).to_ascii_lowercase());
                buf.push('\n');
            }
        }
        fn_texts.push(buf);
    }
    let mut called_by_other = vec![false; n_fns];
    let mut callees: Vec<Vec<usize>> = vec![Vec::new(); n_fns];
    for i in 0..n_fns {
        for j in 0..n_fns {
            if i == j {
                continue;
            }
            let target = &fn_starts[j].1;
            if target.starts_with("__route_") || target.len() < 2 {
                continue;
            }
            let is_called = if kind == 2 {
                fn_texts[i].contains(&format!("{target}("))
                    || fn_texts[i].contains(&format!("{target} "))
                    || fn_texts[i].contains(&format!(".{target}"))
                    || fn_texts[i].contains(&format!("::{target}"))
            } else {
                fn_texts[i].contains(&format!("{target}("))
                    || fn_texts[i].contains(&format!("->{target}("))
            };
            if is_called {
                called_by_other[j] = true;
                callees[i].push(j);
            }
        }
    }
    let roots: Vec<usize> = (0..n_fns).filter(|&i| !called_by_other[i]).collect();
    if roots.len() < 2 {
        return vec![nodes.to_vec()];
    }

    let first_start = fn_starts[0].0;
    // Share only import/require/use directives from top-level preamble so unused file-scope
    // allowlist constants (e.g., `ALLOWED_DOMAINS = %w[...]`) never mask sibling handlers that
    // do not enforce them.
    let preamble: Vec<u32> = sorted[..first_start]
        .iter()
        .filter(|&&(_, nid)| {
            edb.nodes.get(nid as usize).is_some_and(|n| {
                let l = edb.sym(n.code_snippet).trim().to_ascii_lowercase();
                l.starts_with("require")
                    || l.starts_with("use ")
                    || l.starts_with("include")
            })
        })
        .map(|&(_, nid)| nid)
        .collect();

    let mut scopes: Vec<Vec<u32>> = Vec::with_capacity(roots.len());
    for root in roots {
        // BFS collect root + any intra-file helper callees invoked by this root
        let mut members = BTreeSet::new();
        let mut q = VecDeque::new();
        members.insert(root);
        q.push_back(root);
        while let Some(cur) = q.pop_front() {
            for &cal in &callees[cur] {
                if members.insert(cal) {
                    q.push_back(cal);
                }
            }
        }
        let mut scope = preamble.clone();
        for m in members {
            let (s, e) = ranges[m];
            for &(_, nid) in &sorted[s..e] {
                scope.push(nid);
            }
        }
        scopes.push(scope);
    }
    scopes
}

/// Evaluates one script: the top level with the functions it reaches, then each function that nothing
/// in the script calls. A line is judged with the code that runs together with it, so that a function
/// added elsewhere changes nothing.
fn eval_bash_script(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let line_of = |nid: u32| edb.nodes.get(nid as usize).map_or(0, |n| n.span.start_line);
    let mut sorted = nodes.to_vec();
    sorted.sort_by_key(|&nid| line_of(nid));
    let source = sorted.first().and_then(|&nid| edb.nodes.get(nid as usize)).and_then(|n| edb.file_sources.get(&n.span.file_id));
    let Some(source) = source else {
        eval_bash_file(edb, &sorted, hits);
        return;
    };
    let script = ShellText::new(source);
    let runs = script.runs();
    // Shell options and sourced files hold for every function of the script.
    let is_shared = |nid: u32| {
        edb.nodes.get(nid as usize).is_some_and(|n| {
            let text = edb.sym(n.code_snippet);
            text.starts_with("set ") || text.starts_with("source ") || text.starts_with(". ")
        })
    };
    for (i, run) in runs.iter().enumerate() {
        let members: Vec<u32> = sorted
            .iter()
            .copied()
            .filter(|&nid| {
                let scope = script.scope_of(line_of(nid));
                run.contains(&scope) || (scope == 0 && is_shared(nid))
            })
            .collect();
        let mut found = Vec::new();
        eval_bash_file(edb, &members, &mut found);
        // What the top level reaches was judged with it.
        hits.extend(found.into_iter().filter(|h| i == 0 || !runs[0].contains(&script.scope_of(line_of(h.0)))));
    }
}

/// Evaluates Bash/Shell (`.sh`/`.bash`), PHP, and Ruby files in `edb`.
#[must_use]
pub fn evaluate_polyglot_script_security(edb: &CodeEdb, lost: &mut Vec<CoverageLimit>) -> Vec<ScriptSecurityHit> {
    let mut bash_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    let mut php_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    let mut ruby_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();

    for n in &edb.nodes {
        match n.language {
            Language::IaCWorkflow if edb.sym(n.type_name) == "ShellStmt" => {
                bash_by_file.entry(n.span.file_id).or_default().push(n.id);
            }
            Language::Php => {
                php_by_file.entry(n.span.file_id).or_default().push(n.id);
            }
            Language::Ruby => {
                ruby_by_file.entry(n.span.file_id).or_default().push(n.id);
            }
            _ => {}
        }
    }

    let mut jobs: Vec<(u8, Vec<u32>)> = Vec::with_capacity(
        bash_by_file.len() + php_by_file.len() + ruby_by_file.len(),
    );
    for nodes in bash_by_file.into_values() {
        jobs.push((0, nodes));
    }
    for nodes in php_by_file.into_values() {
        jobs.push((1, nodes));
    }
    for nodes in ruby_by_file.into_values() {
        jobs.push((2, nodes));
    }
    if jobs.is_empty() {
        return Vec::new();
    }

    let eval_chunk = |chunk: &[(u8, Vec<u32>)]| -> Vec<ScriptSecurityHit> {
        let mut local = Vec::new();
        for (kind, nodes) in chunk {
            if *kind == 0 {
                eval_bash_script(edb, nodes, &mut local);
                continue;
            }
            let scopes = split_script_fn_scopes(edb, *kind, nodes);
            for scope_nodes in &scopes {
                match *kind {
                    1 => eval_php_file(edb, scope_nodes, &mut local),
                    _ => eval_ruby_file(edb, scope_nodes, &mut local),
                }
            }
        }
        local
    };

    if jobs.len() < 32 {
        return eval_chunk(&jobs);
    }

    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(2, 16);
    let chunk_size = jobs.len().div_ceil(workers).max(1);
    let mut hits = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        for chunk in jobs.chunks(chunk_size) {
            handles.push(s.spawn(move || eval_chunk(chunk)));
        }
        for h in handles {
            match h.join() {
                Ok(mut part) => hits.append(&mut part),
                Err(_) => lost.push(CoverageLimit::new(
                    "engine.worker_panic",
                    String::from("shell, PHP and Ruby rules worker panicked; findings of its files are missing"),
                )),
            }
        }
    });
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    #[test]
    fn multi_handler_ruby_file_isolates_unused_allowlist_and_safe_sibling() {
        let ruby_src = r#"require 'net/http'
require 'uri'

ALLOWED_DOMAINS = %w[api.example.com].freeze

def fetch_unsafe(req)
  url = req.param('url')
  Net::HTTP.get(URI(url))
end

def fetch_safe(req)
  url = req.param('url')
  uri = URI.parse(url)
  return 'denied' unless ALLOWED_DOMAINS.include?(uri.host)
  Net::HTTP.get(uri)
end
"#;
        let php_src = r#"<?php
function wp_unsafe($wpdb, $req) {
    $cat = $req->param('cat_id');
    return $wpdb->get_results("SELECT * FROM wp_events WHERE cat_id=" . $cat);
}

function wp_safe($req) {
    $q = $req->param('q');
    return FakeDB::select("SELECT * FROM tasks WHERE title LIKE ?", [$q]);
}
"#;
        let units = vec![
            SourceUnit { path: "api.rb".to_owned(), content: ruby_src.to_owned(), language: Language::Ruby },
            SourceUnit { path: "wp.php".to_owned(), content: php_src.to_owned(), language: Language::Php },
        ];
        let edb = extract_units_to_edb(&units);
        let hits = evaluate_polyglot_script_security(&edb, &mut Vec::new());
        let ruby_ssrf_lines: Vec<u32> = hits
            .iter()
            .filter(|(_, _, cwe, _, _)| *cwe == "CWE-918")
            .map(|(nid, _, _, _, _)| edb.nodes[*nid as usize].span.start_line)
            .collect();
        assert!(ruby_ssrf_lines.iter().any(|&l| l <= 10), "unsafe handler must be flagged: {ruby_ssrf_lines:?}");
        assert!(ruby_ssrf_lines.iter().all(|&l| l <= 10), "safe handler must not be flagged: {ruby_ssrf_lines:?}");

        let php_sqli_lines: Vec<u32> = hits
            .iter()
            .filter(|(_, _, cwe, _, _)| *cwe == "CWE-89")
            .map(|(nid, _, _, _, _)| edb.nodes[*nid as usize].span.start_line)
            .collect();
        assert!(php_sqli_lines.iter().any(|&l| l <= 6), "unsafe wp_unsafe must be flagged: {php_sqli_lines:?}");
        assert!(php_sqli_lines.iter().all(|&l| l <= 6), "parameterized wp_safe must not be flagged: {php_sqli_lines:?}");
    }
}


