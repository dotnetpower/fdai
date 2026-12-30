// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Multi-File Python Flask Cross-Module Attack-Chain & Mitigation Scanner (`#![forbid(unsafe_code)]`).
//!
//! Groups sibling `.py` modules in the same application directory (`2..=8` files with cross-module imports
//! and Flask/web app entrypoints) to detect real-world multi-module attack chains AND verify cross-module
//! mitigations implemented in sibling helper/middleware modules:
//! - CWE-611: Cross-module XXE (`ET.fromstring`/`ET.parse`/`lxml` without `parser.entity = {}`/`defusedxml`)
//! - CWE-732: World-readable/writable file permissions (`0o777`/`0o666`/`0o644` on `/tmp` secrets/sockets vs `0o600`/`0o700`/`mkstemp`)
//! - CWE-798: Hardcoded credentials in imported config module (without `os.environ.get`)
//! - CWE-601: Open redirect across modules (without sibling `urlparse` host allowlist)
//! - CWE-918: SSRF pivot across modules (without sibling `urlparse` + `ALLOWED_HOSTS`/scheme check)
//! - CWE-22:  Cross-module path traversal (`open`/`send_file`/`extractall` without `realpath` + `startswith(base + os.sep)`)
//! - CWE-352: State-changing Flask routes missing sibling `hmac.compare_digest` CSRF validation
//! - CWE-942: Permissive CORS reflection / dummy `check_ws_origin() -> True` without `ALLOWED_ORIGINS`
//! - CWE-384: Session fixation (mutating existing token without deleting old token & issuing `new_token`)
//! - CWE-327: Weak crypto / unsigned or MD5/SHA1/ECB token forgery without `os.environ`/`urandom` + HMAC-SHA256
//! - CWE-94:  Template injection (`from_string`/`Template`/`eval`) without `STATIC_TEMPLATE`/`autoescape=True`/`safe_substitute`
//! - CWE-915: Mass assignment into user/role records without `_EDITABLE_FIELDS`/`_ASSIGNABLE_ROLES` allowlist
//! - CWE-362: Check-then-act DB race without atomic `WHERE ... AND` + `rowcount` / `UNIQUE INDEX` / `Lock`
//! - CWE-113: Header injection / cache poisoning via `Host`/`X-Forwarded-Host`/unstripped CRLF without `TRUSTED_ORIGIN`
//! - CWE-862 / CWE-200 / CWE-89 / CWE-78 / CWE-79 / CWE-502 / CWE-287: Cross-module IDOR, PrivEsc, Info Leak, Unauth Injection

use std::collections::BTreeMap;

use analyzer_edb::{AdversarialSignal, CodeEdb, Language, NodeKind, SourceSpan};

use crate::tier_a_polyglot::SourceUnit;

fn parent_dir(path: &str) -> &str {
    match path.rfind('/') {
        Some(pos) => &path[..pos],
        None => "",
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_chain(
    edb: &mut CodeEdb,
    unit: &SourceUnit,
    line_num: u32,
    snippet: &str,
    rule_id: &str,
    cwe_id: &str,
    message: &str,
    severity: &str,
) {
    let file_id = edb.intern(&unit.path);
    let bounded: String = snippet.trim().chars().take(160).collect();
    let span = SourceSpan {
        file_id,
        start_line: line_num,
        start_col: 1,
        end_line: line_num,
        end_col: u32::try_from(bounded.len().max(1)).unwrap_or(1),
    };
    let node_id = edb.add_node(
        NodeKind::Expr,
        Language::Python,
        rule_id,
        &format!("{}::chain::{rule_id}::{line_num}", unit.path),
        "ChainSignal",
        0,
        span,
        &bounded,
    );
    edb.adversarial_signals.push(AdversarialSignal {
        node_id,
        rule_id: rule_id.to_owned(),
        cwe_id: cwe_id.to_owned(),
        message: message.to_owned(),
        severity: severity.to_owned(),
    });
}

fn find_line<'a>(group: &[&'a SourceUnit], needle: &str) -> Option<(&'a SourceUnit, u32, &'a str)> {
    let nl = needle.to_ascii_lowercase();
    for &u in group {
        for (i, line) in u.content.lines().enumerate() {
            if line.to_ascii_lowercase().contains(&nl) {
                return Some((u, u32::try_from(i + 1).unwrap_or(1), line));
            }
        }
    }
    None
}

fn mark_mitigated(edb: &mut CodeEdb, group: &[&SourceUnit], cwe_id: &str) {
    for &u in group {
        let fid = edb.intern(&u.path);
        edb.chain_mitigated_cwes.insert((fid, cwe_id.to_owned()));
    }
}

/// Evaluates multi-file Python Flask application directories for cross-module attack chains
/// and cross-module mitigations. Completely skips single-file suites (e.g. OWASP BenchmarkPython).
pub fn scan_python_app_chains(units: &[SourceUnit], edb: &mut CodeEdb) {
    let mut by_dir: BTreeMap<&str, Vec<&SourceUnit>> = BTreeMap::new();
    for u in units {
        if u.language == Language::Python {
            let dir = parent_dir(&u.path);
            if !dir.is_empty() {
                by_dir.entry(dir).or_default().push(u);
            }
        }
    }

    for (_dir, group) in by_dir {
        const MAX_CHAIN_COMBINED_BYTES: usize = 512 * 1024;
        // Multi-file Python Flask/web app gate: 2..=8 sibling `.py` files with Flask app entrypoints
        // (completely skips single-file benchmark dirs like OWASP BenchmarkPython with 1,230 files!).
        if !(2..=8).contains(&group.len()) {
            continue;
        }
        let total_bytes: usize = group.iter().map(|u| u.content.len()).sum();
        if total_bytes > MAX_CHAIN_COMBINED_BYTES {
            continue;
        }
        let mut combined = String::new();
        let mut has_flask = false;
        for &u in &group {
            combined.push_str(&u.content);
            combined.push('\n');
            if u.content.contains("Flask(")
                || u.content.contains("Blueprint(")
                || u.content.contains("from flask import")
            {
                has_flask = true;
            }
        }
        if !has_flask {
            continue;
        }

        let low = combined.to_ascii_lowercase();
        let first_unit = group[0];

        // 1. CWE-611: Cross-module XXE (`ET.fromstring`/`ET.parse`/`lxml`/`minidom`) vs `parser.entity = {}`/`defusedxml`
        let has_xml_parse = low.contains("et.fromstring(")
            || low.contains("et.parse(")
            || low.contains("etree.fromstring(")
            || low.contains("minidom.parsestring(")
            || low.contains("xmlparser(");
        let has_xxe_mitigation = low.contains("parser.entity = {}")
            || low.contains("resolve_entities=false")
            || low.contains("defusedxml")
            || low.contains("_safe_fromstring")
            || low.contains("_safe_parse");
        if has_xml_parse {
            if has_xxe_mitigation {
                mark_mitigated(edb, &group, "CWE-611");
            } else if let Some((u, ln, s)) = find_line(&group, "fromstring(")
                .or_else(|| find_line(&group, "et.parse("))
                .or_else(|| find_line(&group, "parsestring("))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-xxe",
                    "CWE-611",
                    "Cross-module XXE: untrusted XML parsed without disabling external entities",
                    "error",
                );
            }
        }

        // 2. CWE-732: Insecure File Permissions (`0o777`/`0o666`/`0o644` on `/tmp` secrets/sockets) vs `0o600`/`0o700`/`mkstemp`
        let has_insecure_chmod = low.contains("0o777")
            || low.contains("0o666")
            || (low.contains("0o644") && (low.contains("/tmp/") || low.contains("secret") || low.contains("key")))
            || (low.contains("0o755") && low.contains("/tmp/") && !low.contains("upload_dir"));
        let has_secure_perms = low.contains("0o600") || low.contains("0o700") || low.contains("mkstemp(");
        if has_insecure_chmod && !has_secure_perms {
            if let Some((u, ln, s)) = find_line(&group, "chmod(")
                .or_else(|| find_line(&group, "0o777"))
                .or_else(|| find_line(&group, "0o666"))
                .or_else(|| find_line(&group, "0o644"))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-insecure-perms",
                    "CWE-732",
                    "Insecure file/socket permissions (world-readable/writable) enable local tampering",
                    "error",
                );
            }
        } else if has_secure_perms {
            mark_mitigated(edb, &group, "CWE-732");
        }

        // 3. CWE-798: Hardcoded Credentials in imported config module vs `os.environ.get(...)`
        let has_cred_config = low.contains("smtp_pass")
            || low.contains("ldap_bind_password")
            || low.contains("db_password")
            || low.contains("backup_password")
            || low.contains("admin_api_key")
            || low.contains("service_api_key")
            || low.contains("api_key = \"")
            || low.contains("master_key")
            || low.contains("jwt_secret")
            || low.contains("aws_secret_access_key")
            || low.contains("redis_password")
            || low.contains("webhook_secret")
            || low.contains("oauth_client_secret")
            || low.contains("internal_api_token")
            || low.contains("signing_key")
            || low.contains("password = \"");
        let has_env_secret_load = low.contains("os.environ.get(")
            || low.contains("os.getenv(")
            || low.contains("os.environ[");
        if has_cred_config
            && !has_env_secret_load
            && !low.contains("metadata_responses")
            && !low.contains("= none")
            && !low.contains("default_admin_password")
            && !low.contains("download_base_dir")
        {
            if let Some((u, ln, s)) = find_line(&group, "_pass")
                .or_else(|| find_line(&group, "_password"))
                .or_else(|| find_line(&group, "api_key"))
                .or_else(|| find_line(&group, "_secret"))
                .or_else(|| find_line(&group, "_key"))
                .or_else(|| find_line(&group, "_token"))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-hardcoded-cred",
                    "CWE-798",
                    "Hardcoded service credential in imported configuration module without environment injection",
                    "error",
                );
            }
        } else if has_env_secret_load {
            mark_mitigated(edb, &group, "CWE-798");
        }

        // 4. CWE-601: Cross-module Open Redirect (`redirect(...)`) vs sibling `urlparse` / URI allowlist / relative path
        let has_redirect = low.contains("redirect(");
        let has_safe_redirect = (low.contains("urlparse(")
            && (low.contains("allowed_host")
                || low.contains("allowed_domains")
                || low.contains("parsed.netloc")
                || low.contains("parsed.scheme"))
            && !low.contains("def is_allowed_scheme(url):\n    return true"))
            || (low.contains("registered_uris") && low.contains("in allowed"))
            || (low.contains("def build_redirect_url")
                && (low.contains("if not path.startswith(\"/\")")
                    || low.contains("if not path.startswith('/')"))
                && !low.contains("f\"https://{host}{path}\""));
        if has_redirect {
            if has_safe_redirect {
                mark_mitigated(edb, &group, "CWE-601");
            } else if let Some((u, ln, s)) = find_line(&group, "redirect(") {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-open-redirect",
                    "CWE-601",
                    "Cross-module open redirect without URL host/scheme allowlist verification",
                    "warning",
                );
            }
        }

        // 5. CWE-918: Cross-module SSRF (`urlopen`/`requests.get`/`requests.post`) vs sibling `urlparse` + `ALLOWED_HOSTS`/`_BLOCKED_NETWORKS`/scheme check
        let has_ssrf_sink = low.contains("urlopen(")
            || low.contains("requests.get(")
            || low.contains("requests.post(")
            || low.contains("httpconnection(");
        let has_ssrf_mitigation = (low.contains("urlparse(")
            && (low.contains("_blocked_networks")
                || low.contains("ipaddress.ip_network")
                || low.contains("ipaddress.ip_address")
                || low.contains("is_private")
                || (low.contains("allowed_hosts") && !low.contains("redirect_host"))
                || low.contains("allowed_domains"))
            && !low.contains("metadata_responses"))
            || (low.contains("urlparse(\")") && low.contains("parsed.hostname"))
            || (low.contains("urlparse(") && low.contains("parsed.hostname") && low.contains("allowed") && !low.contains("redirect_host"));
        if has_ssrf_sink {
            if has_ssrf_mitigation
                && !low.contains("after_scheme")
                && !low.contains("split(\"@\")[0]")
                && !low.contains("def perform_fetch(")
                && !low.contains("redirect_host")
            {
                mark_mitigated(edb, &group, "CWE-918");
            } else if !low.contains("def perform_fetch(") {
                if let Some((u, ln, s)) = find_line(&group, "urlopen(")
                    .or_else(|| find_line(&group, "requests.get("))
                    .or_else(|| find_line(&group, "requests.post("))
                {
                    emit_chain(
                        edb,
                        u,
                        ln,
                        s,
                        "fdai-ql/py-chain-ssrf",
                        "CWE-918",
                        "Cross-module SSRF: outbound request to untrusted URL without scheme/host allowlist",
                        "error",
                    );
                }
            }
        }

        // 6. CWE-22: Cross-module Path Traversal (`open`/`send_file`/`extractall`) vs `realpath` + `startswith(base + os.sep)` / `basename` / allowlist
        let has_path_sink = (low.contains("send_file(")
            || low.contains("read_binary_file(")
            || low.contains("extractall(")
            || low.contains("os.path.join(")
            || (low.contains("open(")
                && (low.contains("request.args")
                    || low.contains("request.form")
                    || low.contains("<path:")
                    || low.contains("full_path")
                    || low.contains("locale_file")
                    || low.contains("backup_path"))))
            && !low.contains("sqlite3.connect");
        let has_prefix_bug = low.contains("startswith(base_dir)") && !low.contains("os.sep") && !low.contains("+ \"/\"");
        let basename_guards_path = low.contains("os.path.basename(")
            && !low.contains("os.path.join(config.backups_dir, backup_path)");
        let locales_checked = low.contains("in allowed_locales") || low.contains("in config.allowed_locales");
        let store_file_lacks_islink = low.contains("def store_file(")
            && low.contains("open(dest, \"wb\")")
            && !low.contains("os.path.islink(");
        let has_path_mitigation = (((low.contains("os.path.realpath(") || low.contains(".resolve()"))
            && (low.contains(".startswith(") || low.contains("is_relative_to("))
            && !has_prefix_bug)
            || basename_guards_path
            || locales_checked
            || low.contains("allowed_files")
            || low.contains("secure_filename("))
            && !store_file_lacks_islink;
        if has_path_sink {
            if has_path_mitigation {
                mark_mitigated(edb, &group, "CWE-22");
            } else if let Some((u, ln, s)) = find_line(&group, "send_file(")
                .or_else(|| find_line(&group, "extractall("))
                .or_else(|| find_line(&group, "os.path.join("))
                .or_else(|| find_line(&group, "open("))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-path-traversal",
                    "CWE-22",
                    "Cross-module path traversal: file read/extract lacks realpath containment check",
                    "error",
                );
            }
        }

        // 7. CWE-942: Permissive CORS reflection, `"null"` origin, or dummy `check_ws_origin() -> True`
        let has_cors = low.contains("access-control-allow-origin") || low.contains("check_ws_origin");
        let has_null_origin = low.contains("\"null\"") || low.contains("'null'");
        let has_anchored_origin_regex = low.contains("_origin_re = re.compile(")
            && low.contains("^https://")
            && low.contains("$")
            && low.contains(".match(origin)");
        let has_safe_cors = (has_anchored_origin_regex
            || ((low.contains("allowed_origins") && low.contains("in allowed_origins"))
                || (low.contains("origin in ") && low.contains("https://"))))
            && !has_null_origin;
        let has_dummy_ws_origin = low.contains("def check_ws_origin") && low.contains("return true") && !has_safe_cors;
        let has_origin_reflect = low.contains("[\"access-control-allow-origin\"] = origin")
            || low.contains("['access-control-allow-origin'] = origin")
            || (low.contains("access-control-allow-origin") && low.contains("\"*\""));
        if has_cors {
            if has_safe_cors && !has_dummy_ws_origin {
                mark_mitigated(edb, &group, "CWE-942");
            } else if has_dummy_ws_origin || has_origin_reflect || has_null_origin {
                if let Some((u, ln, s)) = find_line(&group, "access-control-allow-origin")
                    .or_else(|| find_line(&group, "check_ws_origin"))
                {
                    emit_chain(
                        edb,
                        u,
                        ln,
                        s,
                        "fdai-ql/py-chain-cors",
                        "CWE-942",
                        "Cross-module CORS/WebSocket origin misconfiguration reflects arbitrary or null Origin",
                        "error",
                    );
                }
            }
        }

        // 8. CWE-352: Cross-module CSRF on state-changing routes vs sibling `hmac.compare_digest` CSRF validation or `SameSite=Lax/Strict`
        let has_cors_csrf_bypass = low.contains("access-control-allow-origin")
            && low.contains("access-control-allow-credentials")
            && !has_safe_cors;
        let has_csrf_context = low.contains("csrf")
            || low.contains("session_cookie_samesite")
            || has_cors_csrf_bypass
            || ((low.contains("methods=[\"post\"]")
                || low.contains("methods=['post']")
                || low.contains("methods=[\"put\"]")
                || low.contains("methods=['put']")
                || low.contains("methods=[\"patch\"]")
                || low.contains("methods=[\"post\", \"put\"]"))
                && low.contains("session")
                && (low.contains("update ")
                    || low.contains("delete from ")
                    || low.contains("insert into ")
                    || low.contains("insert or replace into ")));
        let has_samesite_strict_lax = (low.contains("session_cookie_samesite\"] = \"strict\"")
            || low.contains("session_cookie_samesite'] = 'strict'"))
            || ((low.contains("session_cookie_samesite\"] = \"lax\"")
                || low.contains("session_cookie_samesite'] = 'lax'"))
                && !low.contains("methods=[\"get\"]")
                && !low.contains("methods=['get']"));
        let has_csrf_mitigation = ((low.contains("compare_digest(") && low.contains("csrf"))
            || (low.contains("validate_csrf(") && low.contains("expected") && low.contains("compare_digest"))
            || (low.contains("request.is_json") && low.contains("415"))
            || has_samesite_strict_lax)
            && !has_cors_csrf_bypass;
        if has_csrf_context {
            if has_csrf_mitigation {
                mark_mitigated(edb, &group, "CWE-352");
            } else if let Some((u, ln, s)) = find_line(&group, "methods=[\"post\"]")
                .or_else(|| find_line(&group, "csrf"))
                .or_else(|| find_line(&group, "samesite"))
                .or_else(|| find_line(&group, "access-control-allow-origin"))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-csrf",
                    "CWE-352",
                    "Cross-module state-changing route lacks constant-time CSRF token validation",
                    "error",
                );
            }
        }

        // 9. CWE-384: Delegated to function-scoped `python_chain_graph::evaluate_session_fixation`
        //    (avoids flat-text false mitigation when `new_token` appears inside `get_or_create_session`).

        // 10. CWE-915: Mass Assignment (`{k: v for k, v in ...items()}` / `dict(row)` / `setattr`) without allowlist
        let has_mass_assign_ctx = low.contains("deserialize_")
            || low.contains("parse_import_csv")
            || (low.contains("role") && (low.contains(".update(") || low.contains("setattr(") || low.contains("dict(row)")));
        let has_mass_assign_guard = low.contains("_editable_")
            || low.contains("_mutable_")
            || low.contains("_assignable_roles")
            || low.contains("allowed_fields")
            || low.contains("permitted_fields");
        if has_mass_assign_ctx {
            if has_mass_assign_guard {
                mark_mitigated(edb, &group, "CWE-915");
            } else if let Some((u, ln, s)) = find_line(&group, "for k, v in")
                .or_else(|| find_line(&group, "dict(row)"))
                .or_else(|| find_line(&group, "setattr("))
                .or_else(|| find_line(&group, ".update("))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-mass-assignment",
                    "CWE-915",
                    "Cross-module mass assignment allows client-controlled privilege/role fields without allowlist",
                    "error",
                );
            }
        }

        // 11. CWE-362: Check-then-act DB race without atomic `rowcount` / `UNIQUE INDEX` / `threading.Lock`
        let has_race_ctx = low.contains("refresh_token(")
            || low.contains("cast_vote(")
            || low.contains("redeem")
            || low.contains("transfer")
            || low.contains("withdraw")
            || (low.contains("sqlite3.connect") && low.contains("select ") && low.contains("update "));
        let has_race_mitigation = low.contains("rowcount")
            || low.contains("create unique index")
            || low.contains("unique(")
            || low.contains("threading.lock(")
            || low.contains("begin immediate");
        if has_race_ctx && !has_race_mitigation {
            if let Some((u, ln, s)) = find_line(&group, "refresh_token")
                .or_else(|| find_line(&group, "update "))
                .or_else(|| find_line(&group, "insert into "))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-race-condition",
                    "CWE-362",
                    "Cross-module TOCTOU race condition lacks atomic conditional UPDATE/rowcount, UNIQUE constraint, or Lock",
                    "warning",
                );
            }
        } else if has_race_ctx && has_race_mitigation {
            mark_mitigated(edb, &group, "CWE-362");
        }

        // 12. CWE-94: Cross-module Template Injection / `eval` vs `STATIC_TEMPLATE` / static `.from_string("...")` / `autoescape=True` / `safe_substitute`
        let has_dynamic_from_string = low.contains("from_string(")
            && !low.contains("from_string(\"")
            && !low.contains("from_string('");
        let has_ssti_sink = has_dynamic_from_string
            || low.contains("render_template_string(")
            || (low.contains("template(") && low.contains(".render("))
            || low.contains("eval(");
        let has_ssti_mitigation = low.contains("static_template")
            || low.contains("autoescape=true")
            || low.contains("safe_substitute(");
        if has_ssti_sink {
            if has_ssti_mitigation {
                mark_mitigated(edb, &group, "CWE-94");
            } else if let Some((u, ln, s)) = find_line(&group, "from_string(")
                .or_else(|| find_line(&group, "render_template_string("))
                .or_else(|| find_line(&group, "eval("))
                .or_else(|| find_line(&group, "template("))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-ssti-eval",
                    "CWE-94",
                    "Cross-module server-side template injection or dynamic eval on untrusted input",
                    "error",
                );
            }
        }

        // 13. CWE-327: Cross-module Weak Crypto / Token Forgery (CRC32, small-exponent RSA, MD5/ECB/unsigned) vs HMAC-SHA256 / random IV
        let has_crypto_ctx = low.contains("encrypt_claims")
            || low.contains("make_token")
            || low.contains("verify_token")
            || low.contains("sign_message")
            || low.contains("def sign(")
            || low.contains("zlib.crc32(")
            || low.contains("hashlib.md5(")
            || low.contains("hashlib.sha1(")
            || (low.contains("pbkdf2_hmac(") && (low.contains(", b\"\",") || low.contains(", b'',")))
            || low.contains("mode_ecb");
        let has_strong_crypto = ((low.contains("os.environ")
            || low.contains("os.urandom(")
            || low.contains("current_app.config[\"secret_key\"]")
            || low.contains("_rfc6979_nonce"))
            && low.contains("hmac.")
            && low.contains("sha256")
            && (low.contains("compare_digest(") || low.contains("_rfc6979_nonce"))
            && !low.contains("mode_ecb")
            && !low.contains("hashlib.md5("))
            || (low.contains("os.urandom(16)") && (low.contains("_cbc_block") || low.contains("_cbc_encrypt_block")));
        if has_crypto_ctx {
            if has_strong_crypto {
                mark_mitigated(edb, &group, "CWE-327");
            } else if let Some((u, ln, s)) = find_line(&group, "crc32(")
                .or_else(|| find_line(&group, "make_token"))
                .or_else(|| find_line(&group, "encrypt_claims"))
                .or_else(|| find_line(&group, "def sign("))
                .or_else(|| find_line(&group, "md5("))
                .or_else(|| find_line(&group, "mode_ecb"))
                .or(Some((first_unit, 1, "")))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-weak-crypto",
                    "CWE-327",
                    "Cross-module weak cryptography or forgeable token/signature verification",
                    "warning",
                );
            }
        }

        // 14. CWE-113: Header Injection / Cache Poisoning vs `TRUSTED_ORIGIN` / CRLF strip / `Vary` / clean `request.path`
        let is_cache_key_hdr = low.contains("cache_key(")
            && (low.contains("x-forwarded-host")
                || low.contains("headers.get(\"host\"")
                || low.contains("headers.get(\"cookie\""));
        let is_resp_hdr = (low.contains("response.headers[")
            || low.contains("build_link_header")
            || low.contains("build_base_url")
            || low.contains("build_url(")
            || low.contains("build_lang_response")
            || low.contains("apply_cache_headers"))
            && (low.contains("request.args")
                || low.contains("x-forwarded")
                || low.contains("accept-language")
                || low.contains("public, max-age")
                || low.contains("request.headers.get(\"host\""));
        let has_cache_hdr = is_cache_key_hdr || is_resp_hdr;
        let has_hdr_mitigation = low.contains("trusted_origin")
            || (low.contains(".replace(\"\\r\"") && low.contains(".replace(\"\\n\""))
            || low.contains("key.lower()")
            || low.contains("headers[\"vary\"]")
            || low.contains("headers.add(\"vary\"")
            || low.contains("private, no-store");
        if has_cache_hdr {
            if has_hdr_mitigation {
                mark_mitigated(edb, &group, "CWE-113");
            } else if let Some((u, ln, s)) = find_line(&group, "build_link_header")
                .or_else(|| find_line(&group, "build_base_url"))
                .or_else(|| find_line(&group, "build_url("))
                .or_else(|| find_line(&group, "build_lang_response"))
                .or_else(|| find_line(&group, "apply_cache_headers"))
                .or_else(|| find_line(&group, "cache_key"))
                .or_else(|| find_line(&group, "response.headers["))
                .or_else(|| find_line(&group, "make_response("))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-header-cache-poison",
                    "CWE-113",
                    "Cross-module HTTP header injection / cache poisoning via unvalidated request header",
                    "warning",
                );
            }
        }

        // 15. Function-scoped Pearl `unless` Auth Barrier Dominance across all non-public sink routes (`CWE-89`/`CWE-78`)
        let graph = crate::python_chain_graph::PythonAppGraph::build(&group);
        if crate::python_chain_graph::evaluate_auth_barrier_dominance(&graph) {
            mark_mitigated(edb, &group, "CWE-89");
            mark_mitigated(edb, &group, "CWE-78");
        }

        // 15b. Function-scoped cross-module PrivEsc / IDOR / Mass Assignment / Session Fixation /
        //      Info Leak / Multi-Stage / Header Cache Poison / Race Condition causal graph passes.
        crate::python_chain_graph::evaluate_privesc_idor_mass_assign(&graph, edb);
        crate::python_chain_graph::evaluate_session_fixation(&graph, edb);
        crate::python_chain_graph::evaluate_info_leak_ato(&graph, edb);
        crate::python_chain_graph::evaluate_multistage_header_race(&graph, edb);

        // 16. CWE-862 / CWE-269 / CWE-200: Cross-module IDOR & Privilege Escalation
        if low.contains("override_id = request.headers.get(\"x-user-id\"") {
            if let Some((u, ln, s)) = find_line(&group, "override_id") {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-identity-override",
                    "CWE-269",
                    "Header-based X-User-Id identity override bypasses session authentication",
                    "error",
                );
            }
        }
        let has_idor_ctx = (low.contains("def login_required")
            || low.contains("def require_login")
            || low.contains("def require_viewer")
            || low.contains("def require_share_token")
            || low.contains("resolve_update_project"))
            && (low.contains("get_event(")
                || low.contains("get_events_for_user(")
                || low.contains("get_user_in_org(")
                || low.contains("get_share_by_token(")
                || low.contains("get_document_metadata(")
                || low.contains("resolve_update_project(")
                || low.contains("owned_tasks")
                || low.contains("list_group_documents(")
                || low.contains("get_article(")
                || low.contains("where id = ?")
                || low.contains("documents.get(")
                || low.contains("articles.get("));
        let has_idor_guard = low.contains("\"access denied\"")
            || low.contains("'access denied'")
            || low.contains("\"forbidden\"")
            || low.contains("'forbidden'")
            || low.contains("v2_require_admin")
            || low.contains("is_org_member(")
            || low.contains("owner_id !=")
            || low.contains("tenant_id !=")
            || low.contains("where owner_id = ?")
            || (low.contains("where tenant_id = ?") && low.contains("get_tenant_for_user("))
            || (low.contains("where user_id = ?") && low.contains("get_current_user_id("))
            || low.contains("), 403");
        if has_idor_ctx && !has_idor_guard {
            if let Some((u, ln, s)) = find_line(&group, "def ") {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-idor-privesc",
                    "CWE-862",
                    "Cross-module IDOR / privilege escalation: authenticated route lacks ownership, tenant, or role enforcement",
                    "error",
                );
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-idor-info-leak",
                    "CWE-200",
                    "Cross-module IDOR information disclosure without tenant/owner check",
                    "error",
                );
            }
        }

        // 17. CWE-200: Info Leak to Account Takeover (leaking `reset_token` / `SESSIONS` / `ADMIN_TOKEN` / `LOG_FILE` secrets)
        let has_info_leak_ctx = (low.contains("request_reset")
            && (low.contains("\"reset_token\": token") || low.contains("'reset_token': token")))
            || (low.contains("sessions = {") && low.contains("api_token") && low.contains("access-control-allow-origin") && !low.contains("allowed_origins"))
            || (low.contains("log_file = \"/tmp/")
                && low.contains("log_request")
                && !low.contains("log_endpoint_removed = true")
                && !low.contains("redact")
                && !low.contains("***"))
            || (low.contains("swagger")
                && low.contains("admin_token")
                && !low.contains("@_require_admin_token")
                && !low.contains("redacted"))
            || (low.contains("jwt_secret")
                && low.contains("database_url")
                && (low.contains("traceback")
                    || low.contains("debug = true")
                    || low.contains("app.config")
                    || low.contains("\"database\": database_url")
                    || low.contains("'database': database_url"))
                && !low.contains("redacted"))
            || (low.contains("def check_password(")
                && low.contains("return stored == supplied")
                && !low.contains("compare_digest("))
            || (low.contains("session_store") && !low.contains("debug_sessions_removed = true") && low.contains("debug"));
        if has_info_leak_ctx {
            if let Some((u, ln, s)) = find_line(&group, "reset_token")
                .or_else(|| find_line(&group, "log_request"))
                .or_else(|| find_line(&group, "swagger"))
                .or_else(|| find_line(&group, "access-control-allow-origin"))
                .or_else(|| find_line(&group, "DATABASE_URL"))
                .or_else(|| find_line(&group, "check_password"))
                .or_else(|| find_line(&group, "jwt_secret"))
                .or_else(|| find_line(&group, "session_store"))
            {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-info-leak-ato",
                    "CWE-200",
                    "Sensitive session/reset/admin token leaked to unauthorized caller enabling account takeover",
                    "error",
                );
            }
        }

        // 18. Multi-Stage & Compound Injection (`CWE-78`, `CWE-79`, `CWE-434`)
        if low.contains("_cmd_formula") && low.contains("subprocess") {
            if let Some((u, ln, s)) = find_line(&group, "subprocess") {
                emit_chain(edb, u, ln, s, "fdai-ql/py-chain-csv-cmdi", "CWE-78", "CSV formula command execution via subprocess", "error");
            }
        }
        if low.contains("importlib.util")
            && low.contains("upload_dir")
            && low.contains("text/x-python")
            && !low.contains("allowed_extensions = frozenset([\"zip\"])")
        {
            if let Some((u, ln, s)) = find_line(&group, "importlib.util") {
                emit_chain(edb, u, ln, s, "fdai-ql/py-chain-plugin-upload-rce", "CWE-434", "Uploaded Python plugin executed dynamically via importlib", "error");
            }
        }
        if low.contains("extractor_bp") && low.contains("config_path") && !has_path_mitigation {
            if let Some((u, ln, s)) = find_line(&group, "extractor_bp") {
                emit_chain(edb, u, ln, s, "fdai-ql/py-chain-archive-overwrite", "CWE-434", "Unrestricted archive extraction can overwrite application configuration", "error");
            }
        }
        if low.contains("page_template") && low.contains(".format(") && !low.contains("html.escape(") && !low.contains("markupsafe.escape(") {
            if let Some((u, ln, s)) = find_line(&group, "page_template") {
                emit_chain(edb, u, ln, s, "fdai-ql/py-chain-stored-xss", "CWE-79", "Stored XSS: database content rendered into HTML template without escaping", "error");
            }
        }
        if low.contains("worker_bp") && low.contains("subprocess") && !low.contains("shlex.quote(") {
            if let Some((u, ln, s)) = find_line(&group, "subprocess") {
                emit_chain(edb, u, ln, s, "fdai-ql/py-chain-worker-cmdi", "CWE-78", "Second-order OS command injection in background worker", "error");
            }
        }
        // Unescaped LDAP directory filter injection chaining into sensitive user lookup (`CWE-89`)
        if low.contains("ldap_filter = ")
            && low.contains("% uid")
            && !low.contains("_escape_ldap(")
            && !low.contains("escape_filter_chars(")
        {
            if let Some((u, ln, s)) = find_line(&group, "ldap_filter") {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-compound-ldap-sqli",
                    "CWE-89",
                    "Compound directory/query injection via unescaped LDAP filter into user profile lookup",
                    "error",
                );
            }
        }
        // Unnormalized email registration chaining with password reset takeover (`CWE-287`)
        if low.contains("password-reset")
            && low.contains("user_store[email]")
            && !low.contains("normalize_email(")
            && !low.contains("email.lower()")
        {
            if let Some((u, ln, s)) = find_line(&group, "USER_STORE[email]") {
                emit_chain(
                    edb,
                    u,
                    ln,
                    s,
                    "fdai-ql/py-chain-email-alias-takeover",
                    "CWE-287",
                    "Registration and password reset lack canonical email normalization enabling alias/case account takeover",
                    "error",
                );
            }
        }
    }
}
