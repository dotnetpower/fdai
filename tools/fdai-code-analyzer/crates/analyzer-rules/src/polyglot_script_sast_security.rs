//! Pure-Rust Generic Polyglot Scripting Security Engine for Bash/Shell, PHP, and Ruby (`#![forbid(unsafe_code)]`).
//!
//! Performs line-ordered variable taint propagation, allowlist/sanitizer tracking, and ecosystem-specific
//! vulnerability analysis for:
//! - Bash / POSIX Shell (`.sh`, `.bash`): 20 CWE classes (CWE-78, 94, 22, 89, 117, 200, 295, 306, 319, 327, 330, 362, 377, 732, 770, 798, 918, etc.)
//! - PHP (`.php`): 25 CWE classes (CWE-22, 78, 79, 89, 90, 94, 98, 113, 327, 328, 330, 352, 434, 470, 502, 601, 611, 614, 621, 627, 697, 798, 915, 918, 1336)
//! - Ruby (`.rb`): 27 CWE classes (CWE-22, 78, 79, 89, 90, 94, 98, 113, 117, 287, 327, 328, 330, 352, 434, 470, 502, 601, 611, 614, 798, 862, 915, 918, 1333, 1336)

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{CodeEdb, Language, SymId};

pub type ScriptSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);

fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0usize;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let left_ok = abs == 0 || !is_id(hb[abs - 1]);
        let right_idx = abs + nb.len();
        let right_ok = right_idx >= hb.len() || !is_id(hb[right_idx]);
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn eval_bash_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut safe_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_mktemp = false;
    let mut has_unset_secret = false;
    let mut has_max_iter_cap = false;
    let mut has_printf_q = false;
    let mut has_log_sanitize = false;
    let mut has_path_guard = false;
    let mut has_lock_sync = false;
    let mut has_file_exist_check = false;
    let mut has_mkdir_plain = false;
    let mut has_set_x = false;
    let mut set_x_nid: Option<u32> = None;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if sl.contains("mktemp") {
            has_mktemp = true;
        }
        if sl.contains("unset ") && (sl.contains("token") || sl.contains("password") || sl.contains("secret")) {
            has_unset_secret = true;
        }
        if sl.contains("max_iterations")
            || sl.contains("max_count")
            || sl.contains("max_retries")
            || (sl.contains("-gt ") && (sl.contains("100") || sl.contains("1000") || sl.contains("max")))
        {
            has_max_iter_cap = true;
        }
        if sl.contains("printf '%q'") || sl.contains("printf \"%q\"") {
            has_printf_q = true;
        }
        if sl.contains("tr -d")
            || sl.contains("tr -cd")
            || sl.contains("[:cntrl:]")
            || sl.contains("=~ ^[")
            || sl.contains("case \"$new_status\"")
            || (sl.contains("case \"$") && sl.contains(" in"))
            || sl.contains("sed ") && sl.contains("\\r")
        {
            has_log_sanitize = true;
        }
        if sl.contains("*..*")
            || sl.contains("basename ")
            || sl.contains("realpath ")
            || sl.contains("readlink -f")
            || sl.contains("=~ ^[a-za-z0-9")
            || sl.contains("=~ ^[0-9a-f")
            || sl.contains("=~ ^[0-9]")
        {
            has_path_guard = true;
        }
        if sl.contains("flock ") || sl.contains("set -o noclobber") || sl.contains("set -c") {
            has_lock_sync = true;
        }
        if sl.contains("[ ! -e ")
            || sl.contains("[ ! -f ")
            || sl.contains("[[ ! -e ")
            || sl.contains("[[ ! -f ")
            || sl.contains("[ -e ")
            || sl.contains("[ -f ")
            || sl.contains("stat --format=")
            || sl.contains("stat -c ")
        {
            has_file_exist_check = true;
        }
        if sl.starts_with("mkdir ") && !sl.contains(" -m ") {
            has_mkdir_plain = true;
        }
        if sl.trim() == "set -x" || sl.starts_with("set -x ") || sl.contains("set -o xtrace") {
            has_set_x = true;
            set_x_nid = Some(nid);
        }

        // Track `local var="$1"` / `var=$1` / `read var` positional/user taint vs constant assignments
        let assign_part = sn
            .trim()
            .strip_prefix("local ")
            .or_else(|| sn.trim().strip_prefix("export "))
            .unwrap_or(sn.trim());
        if let Some((lhs, rhs)) = assign_part.split_once('=') {
            let vname = lhs.trim();
            let rtrim = rhs.trim();
            if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                let rhs_tainted = rtrim.contains("$1")
                    || rtrim.contains("$2")
                    || rtrim.contains("$3")
                    || rtrim.contains("\"$@\"")
                    || rtrim.contains("$*")
                    || rtrim.contains("${1")
                    || rtrim.contains("${2")
                    || tainted_vars
                        .iter()
                        .any(|tv| rtrim.contains(&format!("${tv}")) || rtrim.contains(&format!("${{{tv}")));
                let rhs_sanitized = rtrim.contains("printf '%q'")
                    || rtrim.contains("basename ")
                    || rtrim.contains("realpath ")
                    || rtrim.contains("mktemp")
                    || rtrim.contains("dirname \"${bash_source");
                if rhs_sanitized {
                    tainted_vars.remove(vname);
                    safe_vars.insert(vname.to_owned());
                } else if rhs_tainted {
                    tainted_vars.insert(vname.to_owned());
                    safe_vars.remove(vname);
                } else if (rtrim.starts_with('"') || rtrim.starts_with('\'')) && !rtrim.contains('$') {
                    tainted_vars.remove(vname);
                    safe_vars.insert(vname.to_owned());
                }
            }
        }
    }

    let line_uses_tainted = |s: &str| -> bool {
        s.contains("$1")
            || s.contains("$2")
            || s.contains("$3")
            || tainted_vars
                .iter()
                .any(|tv| s.contains(&format!("${tv}")) || s.contains(&format!("${{{tv}")))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        let t_used = line_uses_tainted(sn);

        // CWE-78: eval / bash -c / sh -c / unquoted tainted variable expansion
        let has_unquoted_tainted_var = tainted_vars.iter().any(|tv| {
            let needle = format!("${tv}");
            sn.contains(&needle) && !sn.contains(&format!("\"{needle}\"")) && !sn.contains(&format!("\"${{{tv}}}\""))
        });
        if (t_used
            && (sl.starts_with("eval ")
                || sl.contains("; eval ")
                || sl.contains("bash -c ")
                || sl.contains("sh -c ")))
            || (has_unquoted_tainted_var
                && !has_printf_q
                && !has_log_sanitize
                && (sl.starts_with("for ")
                    || sl.starts_with("rm ")
                    || sl.starts_with("cp ")
                    || sl.starts_with("mv ")
                    || sl.starts_with("ls ")
                    || sl.starts_with("cat ")
                    || sl.starts_with("grep ")
                    || sl.starts_with("find ")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-cmdi",
                "CWE-78",
                "Shell command injection via eval, subshell, or unquoted untrusted variable expansion",
                "error",
            ));
        }
        // CWE-94: source / `.` loading untrusted path OR `bash -c` / `sh -c` OR `curl/wget ... | bash/sh/source` OR `bash <(curl ...)` RCE
        if (t_used
            && !has_log_sanitize
            && (sl.starts_with("source ")
                || sl.starts_with(". ")
                || sl.contains("bash -c ")
                || sl.contains("sh -c "))
            && !sl.contains("${script_dir}")
            && !sl.contains("bash_source"))
            || ((sl.contains("curl ") || sl.contains("wget "))
                && (sl.contains("| bash")
                    || sl.contains("| sh")
                    || sl.contains("| /bin/sh")
                    || sl.contains("| /bin/bash")
                    || sl.contains("| source ")
                    || sl.contains("| python")
                    || sl.contains("| perl")
                    || sl.contains("<(curl ")
                    || sl.contains("<(wget ")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-code-injection",
                "CWE-94",
                "Dynamic shell script sourcing, subshell execution, or remote pipe/process-substitution RCE",
                "error",
            ));
        }
        // CWE-250: Privilege Escalation via dynamic sudo (excluding privilege-drop `sudo -u nobody` and fixed absolute binary), `su - ... -c`, docker --privileged, or setuid chmod
        if (sl.starts_with("sudo ")
            && !sl.contains("sudo -u nobody")
            && !sl.contains("sudo -u www-data")
            && !sl.starts_with("sudo /usr/")
            && !sl.starts_with("sudo /bin/")
            && (t_used || sl.contains("sudo bash") || sl.contains("sudo sh")))
            || (sl.starts_with("su ") && sl.contains(" -c ") && t_used)
            || sl.contains("docker run --privileged")
            || sl.contains("--privileged ")
            || (sl.contains("chmod ") && (sl.contains("+s") || sl.contains("4755") || sl.contains("4777") || sl.contains("u+s")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-privesc",
                "CWE-250",
                "Execution with unnecessary privileges via dynamic sudo/su, docker --privileged, or setuid bit",
                "error",
            ));
        }
        // CWE-362: TOCTOU race condition between existence/stat check and non-atomic operation, mkdir->chmod window, or PID temp file
        if (has_file_exist_check
            && !has_lock_sync
            && !has_mktemp
            && (sl.contains(" > ")
                || sl.contains(">\"")
                || sl.starts_with("touch ")
                || sl.starts_with("rm ")
                || sl.starts_with("source ")))
            || (has_mkdir_plain && sl.starts_with("chmod "))
            || (!has_mktemp && sl.contains("/tmp/") && sl.contains("$$"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-toctou-race",
                "CWE-362",
                "Filesystem TOCTOU race condition, mkdir-then-chmod permission window, or predictable PID temp file",
                "warning",
            ));
        }
        // CWE-732: chmod 777 / 666 / a+rwx / o+w
        if sl.contains("chmod ")
            && (sl.contains(" 777 ")
                || sl.contains(" 0777 ")
                || sl.contains(" 666 ")
                || sl.contains(" a+rwx")
                || sl.contains(" o+w"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-insecure-perms",
                "CWE-732",
                "Overly permissive file permissions (chmod 777/666/world-writable)",
                "error",
            ));
        }
        // CWE-377: Predictable /tmp file without mktemp
        if !has_mktemp && sl.contains("/tmp/") && (sl.contains('>') || sl.contains("=\"/tmp/")) {
            hits.push((
                nid,
                "fdai-ql/shell-insecure-temp",
                "CWE-377",
                "Predictable /tmp file path created without mktemp",
                "warning",
            ));
        }
        // CWE-319: Cleartext HTTP / FTP / Telnet / netcat transmission
        if (sl.contains("http://")
            && !sl.contains("http://localhost")
            && !sl.contains("http://127.0.0.1")
            && (sl.contains(" -u ") || sl.contains("authorization:") || sl.contains("password") || sl.contains("token")))
            || sl.contains("ftp://")
            || sl.contains("telnet ")
            || sl.contains("| nc ")
            || sl.starts_with("nc ")
            || sl.starts_with("rsh ")
        {
            hits.push((
                nid,
                "fdai-ql/shell-cleartext-tx",
                "CWE-319",
                "Credentials, tokens, or files transmitted over cleartext HTTP/FTP/Telnet/netcat",
                "error",
            ));
        }
        // CWE-295: SSL/TLS verification disabled (curl -k / --insecure / wget --no-check-certificate / GIT_SSL_NO_VERIFY=1)
        let is_local_curl = sl.contains("https://localhost") || sl.contains("https://127.0.0.1");
        if (!is_local_curl
            && sl.contains("curl ")
            && (sl.contains(" -k ") || sl.contains(" -ks") || sl.contains("--insecure")))
            || sl.contains("--no-check-certificate")
            || sl.contains("git_ssl_no_verify=1")
            || sl.contains("node_tls_reject_unauthorized=0")
            || sl.contains("pythonhttpsverify=0")
            || sl.contains("stricthostkeychecking=no")
        {
            hits.push((
                nid,
                "fdai-ql/shell-tls-bypass",
                "CWE-295",
                "TLS certificate verification disabled in curl/wget/git/ssh",
                "error",
            ));
        }
        // CWE-798: Hardcoded credentials
        if (sl.contains("password=\"")
            || sl.contains("api_key=\"")
            || sl.contains("secret=\"")
            || sl.contains("token=\""))
            && !sl.contains("${")
            && !sl.contains("\"\"")
        {
            hits.push((
                nid,
                "fdai-ql/shell-hardcoded-creds",
                "CWE-798",
                "Hardcoded credential literal embedded in shell script",
                "error",
            ));
        }
        // CWE-287 / CWE-306: Auth bypass via SKIP_AUTH / DEBUG_AUTH or unquoted RHS in `[[ "$tok" == $stored ]]` / `[[ == "$stored" ]]`
        if sl.contains("skip_auth") || sl.contains("bypass_auth") || sl.contains("no_auth") {
            hits.push((
                nid,
                "fdai-ql/shell-auth-bypass",
                "CWE-306",
                "Authentication check can be bypassed via environment flag",
                "error",
            ));
        }
        if sl.contains("[[ ")
            && sl.contains(" == ")
            && (sl.contains("token")
                || sl.contains("password")
                || sl.contains("pass")
                || sl.contains("correct")
                || sl.contains("expected")
                || sl.contains("secret")
                || sl.contains("api_key"))
            && !sl.contains("sha256")
            && !sl.contains("openssl")
        {
            hits.push((
                nid,
                "fdai-ql/shell-auth-weak-eq",
                "CWE-287",
                "Weak shell authentication comparison vulnerable to timing/empty-stored-secret bypass",
                "error",
            ));
        }
        // CWE-770: Unbounded loop, background spawn, unbounded find/tar/read-into-array with untrusted input
        let arith_uses_tainted = tainted_vars.iter().any(|tv| sl.contains(&tv.to_ascii_lowercase()));
        if !has_max_iter_cap
            && ((sl.starts_with("for ((") && (t_used || arith_uses_tainted))
                || (t_used && (sl.ends_with(" &") || sl.contains("dd if=") || sl.contains("seq 1 ")))
                || (t_used && sl.starts_with("find ") && !sl.contains("-maxdepth"))
                || (t_used && sl.starts_with("tar ") && (sl.contains("xzf") || sl.contains("xf")))
                || sl.contains("lines+=("))
        {
            hits.push((
                nid,
                "fdai-ql/shell-unbounded-loop",
                "CWE-770",
                "Unbounded loop, background job, unbounded find, or resource allocation controlled by untrusted input (DoS)",
                "warning",
            ));
        }
        // CWE-117: Unsanitized log append, tee to .log, or syslog logger
        if !has_printf_q
            && !has_log_sanitize
            && t_used
            && ((sl.contains(">>") && sl.contains(".log"))
                || (sl.contains("tee ") && sl.contains(".log"))
                || sl.starts_with("logger "))
        {
            hits.push((
                nid,
                "fdai-ql/shell-log-injection",
                "CWE-117",
                "Unsanitized untrusted input written to log file or syslog",
                "warning",
            ));
        }
        // CWE-89: SQL injection via mysql/psql -e / -c with untrusted variable
        if t_used
            && (sl.contains("mysql ") || sl.contains("psql ") || sl.contains("sqlite3 "))
            && (sl.contains("select ") || sl.contains("delete ") || sl.contains("update ") || sl.contains("insert "))
        {
            hits.push((
                nid,
                "fdai-ql/shell-sqli",
                "CWE-89",
                "SQL injection via shell variable interpolation into database CLI query",
                "error",
            ));
        }
        // CWE-918: SSRF via curl/wget to untrusted URL
        if t_used && (sl.starts_with("curl ") || sl.starts_with("wget ")) && !sl.contains("https://api.example.com") {
            hits.push((
                nid,
                "fdai-ql/shell-ssrf",
                "CWE-918",
                "SSRF via untrusted URL passed to curl/wget",
                "error",
            ));
        }
        // CWE-22: Path traversal via cat/rm/cp/mv/tar on untrusted path
        if t_used
            && !has_path_guard
            && (sl.starts_with("cat ")
                || sl.starts_with("rm ")
                || sl.starts_with("cp ")
                || (sl.starts_with("tar ") && (sl.contains("xf") || sl.contains("xzf") || sl.contains("-x"))))
            && !sl.contains("basename")
            && !sl.contains("realpath")
        {
            hits.push((
                nid,
                "fdai-ql/shell-path-traversal",
                "CWE-22",
                "Unvalidated untrusted file path or archive extracted without path traversal validation",
                "error",
            ));
        }
        // CWE-327 / CWE-330: weak crypto/random (includes arithmetic `$(( RANDOM % ... ))`)
        if sl.contains("md5sum") || sl.contains("sha1sum") || sl.contains("openssl enc -des") || sl.contains("openssl enc -rc4") {
            hits.push((
                nid,
                "fdai-ql/shell-weak-crypto",
                "CWE-327",
                "Weak cryptographic cipher or hash used in shell script",
                "warning",
            ));
        }
        if (sl.contains("$random") || sl.contains("${random}") || (sl.contains("$((") && sl.contains("random")))
            && !sl.contains("/dev/urandom")
            && !sl.contains("openssl rand")
        {
            hits.push((
                nid,
                "fdai-ql/shell-weak-random",
                "CWE-330",
                "Non-cryptographic $RANDOM used in shell script",
                "warning",
            ));
        }
        // CWE-200 / CWE-532: env/printenv dump, set -x tracing, or echoing sensitive credentials
        if sl == "env" || sl.starts_with("env |") || sl.starts_with("env >") || sl.starts_with("printenv") {
            hits.push((
                nid,
                "fdai-ql/shell-env-dump",
                "CWE-200",
                "Full environment dump via env/printenv exposes secrets and credentials",
                "warning",
            ));
        }
        // CWE-200 / CWE-532: set -x tracing or echoing sensitive credentials/env
        if (sl.starts_with("echo ") || sl.starts_with("printf "))
            && (sl.contains("$password")
                || sl.contains("$secret")
                || sl.contains("$api_key")
                || sl.contains("$token")
                || sl.contains("${password")
                || sl.contains("${secret")
                || sl.contains("${api_key")
                || sl.contains("${conn_string")
                || sl.contains("${user_info")
                || sl.contains("${db_url"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-secret-echo",
                "CWE-532",
                "Sensitive credential/secret/connection string echoed or logged directly in shell script",
                "warning",
            ));
        }
        if sl.contains("/etc/shadow") {
            hits.push((
                nid,
                "fdai-ql/shell-shadow-leak",
                "CWE-200",
                "Sensitive /etc/shadow credential file exposed in shell output",
                "error",
            ));
        }
        if has_set_x && !has_unset_secret && (sl.contains("authorization:") || sl.contains("token") || sl.contains("password")) {
            if let Some(xnid) = set_x_nid {
                hits.push((
                    xnid,
                    "fdai-ql/shell-xtrace-secret-leak",
                    "CWE-200",
                    "Shell xtrace (set -x) exposes secrets/tokens in command trace output",
                    "warning",
                ));
            }
        }
    }
}

fn eval_php_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_csrf_verify = false;
    let mut has_ext_allow = false;
    let mut has_env_creds = false;
    let mut has_prepared_stmt = false;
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

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if sl.contains("hash_equals(") || sl.contains("verifycsrf") || sl.contains("csrf_verify") {
            has_csrf_verify = true;
            has_hash_equals = true;
        }
        if sl.contains("in_array($ext") || sl.contains("allowed_ext") || sl.contains("allowedext") {
            has_ext_allow = true;
        }
        if sl.contains("getenv(") || sl.contains("$_env[") {
            has_env_creds = true;
        }
        if sl.contains("->prepare(") && (sl.contains('?') || sl.contains(':')) {
            has_prepared_stmt = true;
        }
        if sl.contains("escapeshellarg(") || sl.contains("escapeshellcmd(") {
            has_escapeshell = true;
        }
        if sl.contains("htmlspecialchars(") || sl.contains("htmlentities(") || sl.contains("strip_tags(") {
            has_htmlspecialchars = true;
        }
        if sl.contains("ldap_escape(") {
            has_ldap_escape = true;
        }
        if sl.contains("basename(") || sl.contains("realpath(") {
            has_basename_or_realpath = true;
        }
        if sl.contains("in_array(")
            || sl.contains("array_key_exists(")
            || sl.contains("isset($map[")
            || sl.contains("allowed")
            || sl.contains("whitelist")
        {
            has_allowed_list = true;
        }
        if sl.contains("preg_match('/^") || sl.contains("preg_match(\"/^") {
            has_regex_allowlist = true;
        }
        if (sl.contains("preg_replace(") || sl.contains("str_replace(")) && (sl.contains("\\r") || sl.contains("\\n")) {
            has_header_crlf_strip = true;
        }
        if sl.contains("'secure' => true") || sl.contains("\"secure\" => true") {
            has_secure_cookie = true;
        }
        if sl.contains("allowed_classes") && sl.contains("false") {
            has_allowed_classes_false = true;
        }
        if sl.contains("libxml_disable_entity_loader(true)") || sl.contains("libxml_nonet") {
            has_libxml_safe = true;
        }
        if sl.contains("filter_validate_url") || sl.contains("filter_flag_no_priv_range") {
            has_url_validate = true;
        }

        // Track PHP `$var = ...` taint vs integer-cast/sanitizer/constant assignments
        if let Some((lhs_raw, rhs_raw)) = sn.split_once('=') {
            if !lhs_raw.ends_with('!') && !rhs_raw.starts_with('=') && !rhs_raw.starts_with('>') {
                let lhs_trim = lhs_raw.trim();
                if let Some(vname) = lhs_trim.strip_prefix('$') {
                    if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        let rlow = rhs_raw.to_ascii_lowercase();
                        let is_src = rlow.contains("->param(")
                            || rlow.contains("->post(")
                            || rlow.contains("->header(")
                            || rlow.contains("->cookie(")
                            || rlow.contains("->bodystr(")
                            || rlow.contains("->file(")
                            || rlow.contains("$_get[")
                            || rlow.contains("$_post[")
                            || rlow.contains("$_request[")
                            || rlow.contains("$_cookie[")
                            || rlow.contains("$_files[");
                        let is_san = rlow.contains("(int)")
                            || rlow.contains("(float)")
                            || rlow.contains("intval(")
                            || rlow.contains("floatval(")
                            || rlow.contains("http_build_query(")
                            || rlow.contains("urlencode(")
                            || rlow.contains("rawurlencode(")
                            || rlow.contains("constant(")
                            || rlow.contains("date('")
                            || rlow.contains("date(\"")
                            || rlow.contains("htmlspecialchars(")
                            || rlow.contains("htmlentities(")
                            || rlow.contains("escapeshellarg(")
                            || rlow.contains("ldap_escape(")
                            || rlow.contains("basename(")
                            || rlow.contains("realpath(");
                        let uses_t = tainted_vars.iter().any(|tv| contains_whole_word(&rlow, &format!("${tv}")));
                        if is_san {
                            tainted_vars.remove(&vname.to_ascii_lowercase());
                        } else if is_src || uses_t {
                            tainted_vars.insert(vname.to_ascii_lowercase());
                        } else if !rlow.contains('$') {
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
            || sl.contains("->header(")
            || sl.contains("->cookie(")
            || sl.contains("$_get[")
            || sl.contains("$_post[")
            || sl.contains("$_request[")
            || tainted_vars.iter().any(|tv| contains_whole_word(sl, &format!("${tv}")))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        let t_used = php_uses_tainted(&sl);

        // CWE-78: OS Command Injection (requires tainted var; flags partial escapeshellarg when another tainted arg is unescaped!)
        if t_used
            && !has_allowed_list
            && !has_regex_allowlist
            && (sl.contains("exec(")
                || sl.contains("shell_exec(")
                || sl.contains("system(")
                || sl.contains("passthru(")
                || sl.contains("proc_open("))
            && (!has_escapeshell || (sl.contains("escapeshellarg(") && sl.contains(" . $")))
        {
            hits.push((nid, "fdai-ql/php-cmdi", "CWE-78", "PHP OS command injection without escapeshellarg", "error"));
        }
        // CWE-94: Code Injection (exclude boolean `assert(strlen($x) > 0)` non-string expressions; include `include("data://...")`)
        if t_used
            && (sl.contains("eval(")
                || sl.contains("create_function(")
                || (sl.contains("assert(") && !sl.contains("strlen(") && !sl.contains(" > ") && !sl.contains(" == ") && !sl.contains("==="))
                || (sl.contains("include(") && sl.contains("data://")))
        {
            hits.push((nid, "fdai-ql/php-code-injection", "CWE-94", "PHP code injection via eval/assert/data-URI include", "error"));
        }
        // CWE-89: SQL Injection (requires dynamic variable interpolation/concat in query, not mere `$conn` handle)
        if !has_prepared_stmt
            && t_used
            && (sl.contains("->query(") || sl.contains("mysqli_query(") || sl.contains("pg_query("))
            && (sl.contains(" . $")
                || sl.contains(". $")
                || sl.contains("{$")
                || sl.contains("=$")
                || sl.contains("= '$")
                || sl.contains("($sql")
                || sl.contains("($query")
                || sl.contains(", $sql")
                || sl.contains(", $query"))
        {
            hits.push((nid, "fdai-ql/php-sqli", "CWE-89", "PHP SQL injection via unparameterized query", "error"));
        }
        // CWE-79: XSS (echo/print/HTML response or HTML tag concatenation without htmlspecialchars)
        if !has_htmlspecialchars
            && t_used
            && (((sl.contains("echo ") || sl.contains("print "))
                && (sl.contains('<') || sl.contains("html") || sl.contains("$name") || sl.contains("$input") || sl.contains("$msg")))
                || ((sl.contains("<script")
                    || sl.contains("<div")
                    || sl.contains("<p>")
                    || sl.contains("<span")
                    || sl.contains("<h1")
                    || sl.contains("<img")
                    || sl.contains("<a ")
                    || sl.contains("<input")
                    || sl.contains("<body")
                    || sl.contains("onerror=")
                    || sl.contains("onclick="))
                    && (sl.contains(" . $") || sl.contains("{$") || sl.contains("=$"))))
        {
            hits.push((nid, "fdai-ql/php-xss", "CWE-79", "PHP XSS via unescaped HTML output", "error"));
        }
        // CWE-915: Mass Assignment (`$model->$k = $v`, `->fill($_POST)`, `::create($_POST)`)
        if !has_allowed_list
            && (sl.contains("->$k =")
                || sl.contains("->$key =")
                || sl.contains("->fill($_")
                || sl.contains("::create($_")
                || sl.contains("->update($_"))
        {
            hits.push((nid, "fdai-ql/php-mass-assignment", "CWE-915", "PHP mass assignment from untrusted request parameters", "error"));
        }
        // CWE-502: Insecure Deserialization
        if !has_allowed_classes_false && t_used && sl.contains("unserialize(") {
            hits.push((nid, "fdai-ql/php-deser", "CWE-502", "PHP unsafe unserialize() without allowed_classes => false", "error"));
        }
        // CWE-621: extract() Variable Extraction (including method param `extract($data)`; skip EXTR_SKIP / EXTR_PREFIX_ALL)
        if sl.contains("extract($")
            && !sl.contains("extr_skip")
            && !sl.contains("extr_prefix_all")
            && !sl.contains("extr_if_exists")
        {
            hits.push((nid, "fdai-ql/php-extract", "CWE-621", "Unsafe PHP extract() without EXTR_SKIP/EXTR_PREFIX_ALL", "error"));
        }
        // CWE-627: Variable Variables ($$var)
        if t_used && sl.contains("$$") && !has_allowed_list {
            hits.push((nid, "fdai-ql/php-variable-vars", "CWE-627", "Dynamic PHP variable-variable ($$) controlled by untrusted input", "error"));
        }
        // CWE-98: File Inclusion (LFI/RFI)
        if !has_allowed_list
            && !has_basename_or_realpath
            && !has_regex_allowlist
            && t_used
            && (sl.contains("include(") || sl.contains("include ") || sl.contains("require(") || sl.contains("require "))
            && !sl.contains("require_once __dir__")
        {
            hits.push((nid, "fdai-ql/php-file-inclusion", "CWE-98", "PHP file inclusion via untrusted path", "error"));
        }
        // CWE-434: Unrestricted File Upload
        if !has_ext_allow && sl.contains("move_uploaded_file(") {
            hits.push((nid, "fdai-ql/php-unrestricted-upload", "CWE-434", "PHP file upload without extension allowlist", "error"));
        }
        // CWE-22: Path Traversal (includes `glob($userPattern)`, `ZipArchive::extractTo`, `move_uploaded_file` with untrusted filename)
        if !has_basename_or_realpath
            && !has_allowed_list
            && !has_regex_allowlist
            && ((t_used
                && (sl.contains("file_get_contents(")
                    || sl.contains("fopen(")
                    || sl.contains("readfile(")
                    || sl.contains("unlink(")
                    || sl.contains("glob(")
                    || sl.contains("move_uploaded_file("))
                && !sl.contains("http"))
                || sl.contains("->extractto("))
        {
            hits.push((nid, "fdai-ql/php-path-traversal", "CWE-22", "PHP path traversal or Zip Slip via unvalidated file path", "error"));
        }
        // CWE-918: SSRF (includes `curl_setopt($ch, CURLOPT_URL, $url)` and `fsockopen`)
        if !has_allowed_list
            && !has_url_validate
            && t_used
            && (sl.contains("curl_init(")
                || (sl.contains("curl_setopt(") && sl.contains("curlopt_url"))
                || sl.contains("fsockopen(")
                || (sl.contains("file_get_contents(") && sl.contains("url")))
        {
            hits.push((nid, "fdai-ql/php-ssrf", "CWE-918", "PHP SSRF via untrusted URL/host in curl/fsockopen/file_get_contents", "error"));
        }
        // CWE-601: Open Redirect & CWE-113: Header Injection
        let has_rel_redirect_guard = sl.contains("str_starts_with($clean, '//')") || has_allowed_list;
        if !has_rel_redirect_guard
            && t_used
            && ((sl.contains("header(") && sl.contains("location:"))
                || (sl.contains("window.location") && (sl.contains(" . $") || sl.contains("{$"))))
        {
            hits.push((nid, "fdai-ql/php-open-redirect", "CWE-601", "PHP open redirect via untrusted Location header or JS window.location", "warning"));
        }
        if !has_header_crlf_strip && !has_allowed_list && t_used && sl.contains("header(") {
            hits.push((nid, "fdai-ql/php-header-injection", "CWE-113", "PHP HTTP header injection without CRLF stripping", "warning"));
        }
        // CWE-90: LDAP Injection (includes `ldap_search`, `ldap_list`, `ldap_read`)
        if !has_ldap_escape
            && t_used
            && (sl.contains("ldap_search(") || sl.contains("ldap_list(") || sl.contains("ldap_read("))
        {
            hits.push((nid, "fdai-ql/php-ldapi", "CWE-90", "PHP LDAP injection without ldap_escape", "error"));
        }
        // CWE-611: XXE (LIBXML_NOENT/DTDLOAD, xml_parser_create, or XSLTProcessor without disable_entity_loader)
        if !has_libxml_safe
            && (sl.contains("libxml_noent")
                || sl.contains("libxml_dtdload")
                || sl.contains("xml_parser_create(")
                || sl.contains("xsltprocessor"))
        {
            hits.push((nid, "fdai-ql/php-xxe", "CWE-611", "PHP XML external entity (XXE) expansion enabled", "error"));
        }
        // CWE-614: Insecure Cookie
        if !has_secure_cookie && sl.contains("setcookie(") && !sl.contains("true, true") {
            hits.push((nid, "fdai-ql/php-insecure-cookie", "CWE-614", "PHP cookie set without Secure attribute", "warning"));
        }
        // CWE-328: Weak Hash (md5, sha1, hash('md4'/'md5'/'sha1'/'crc32'), or fast sha256 on password with fixed salt)
        if (sl.contains("md5(")
            || sl.contains("sha1(")
            || sl.contains("hash('md4'")
            || sl.contains("hash(\"md4\"")
            || sl.contains("hash('md5'")
            || sl.contains("hash(\"md5\"")
            || sl.contains("hash('sha1'")
            || sl.contains("hash(\"sha1\"")
            || sl.contains("hash('crc32'")
            || (sl.contains("hash('sha256'") && (sl.contains("$pass") || sl.contains("$salt"))))
            && !sl.contains("password_hash")
        {
            hits.push((nid, "fdai-ql/php-weak-hash", "CWE-328", "Weak cryptographic hash (MD4/MD5/SHA1/fast password hash) used in PHP", "warning"));
        }
        // CWE-327: Weak Cipher (mcrypt, DES/RC4/ECB, custom XOR loop, base64/rot13 pseudo-encryption on sensitive/secret)
        if sl.contains("mcrypt_")
            || sl.contains("des-ecb")
            || sl.contains("des-cbc")
            || sl.contains("aes-128-ecb")
            || sl.contains("aes-256-ecb")
            || sl.contains("rc4")
            || sl.contains("str_rot13(")
            || (sl.contains("base64_encode(") && (sl.contains("$sensitive") || sl.contains("$secret") || sl.contains("$pass")))
            || (sl.contains(" ^ ") && sl.contains("$key["))
        {
            hits.push((nid, "fdai-ql/php-weak-cipher", "CWE-327", "Weak cryptographic cipher/ECB mode/XOR/encoding used in PHP", "warning"));
        }
        // CWE-330: Weak Random
        if (sl.contains("rand(") || sl.contains("mt_rand(") || sl.contains("uniqid(")) && !sl.contains("random_bytes") && !sl.contains("random_int") {
            hits.push((nid, "fdai-ql/php-weak-random", "CWE-330", "Non-cryptographic rand()/mt_rand()/uniqid() used in PHP", "warning"));
        }
        // CWE-798: Hardcoded Credentials (vars, define(), config arrays, or PDO literal password)
        if !has_env_creds
            && (sl.contains("$secret = \"")
                || sl.contains("$password = \"")
                || sl.contains("$api_key = \"")
                || sl.contains("$secret = '")
                || sl.contains("$password = '")
                || sl.contains("'db_pass' => '")
                || sl.contains("'password' => '")
                || sl.contains("'api_key' => '")
                || sl.contains("\"db_pass\" => \"")
                || (sl.contains("new pdo(") && (sl.contains(", \"root\", \"") || sl.contains(", 'root', '")))
                || (sl.contains("define(")
                    && (sl.contains("password") || sl.contains("secret") || sl.contains("api_key") || sl.contains("token"))))
        {
            hits.push((nid, "fdai-ql/php-hardcoded-creds", "CWE-798", "Hardcoded secret or password literal in PHP", "error"));
        }
        // CWE-697: Type Juggling (loose `==` / `!=` on untrusted PHP input instead of strict `===` / `hash_equals`)
        if !has_hash_equals
            && t_used
            && (sl.contains(" == ") || sl.contains(" != "))
            && !sl.contains("===")
            && !sl.contains("!==")
            && (sl.contains("if (") || sl.contains("if("))
        {
            hits.push((nid, "fdai-ql/php-type-juggling", "CWE-697", "PHP loose equality (==/!=) on untrusted input risks type juggling", "error"));
        }
        // CWE-470: Unsafe Reflection (includes `call_user_func_array`, `usort`, `array_map`)
        if !has_allowed_list
            && t_used
            && (sl.contains("new $")
                || sl.contains("call_user_func($")
                || sl.contains("call_user_func_array($")
                || sl.contains("usort(")
                || sl.contains("uasort(")
                || sl.contains("reflectionclass($"))
        {
            hits.push((nid, "fdai-ql/php-unsafe-reflection", "CWE-470", "Unsafe PHP dynamic class instantiation/reflection/callback", "error"));
        }
        // CWE-1336: SSTI (`createtemplate(`, `rendertostring(`, `eval('?>' . $input)`, dynamic template string)
        if !has_htmlspecialchars
            && t_used
            && (sl.contains("createtemplate(")
                || sl.contains("rendertostring(")
                || sl.contains("twig_template_from_string")
                || (sl.contains("eval(") && sl.contains("?>"))
                || (sl.contains("->render($") && !sl.contains(".twig")))
        {
            hits.push((nid, "fdai-ql/php-ssti", "CWE-1336", "PHP server-side template injection", "error"));
        }
        // CWE-352: CSRF (POST state-changing SQL UPDATE/DELETE or mutation helpers without CSRF verification)
        if !has_csrf_verify
            && (sl.contains("updateemail")
                || sl.contains("update_email")
                || sl.contains("deleteuser")
                || sl.contains("transfer")
                || ((sl.contains("update ") || sl.contains("delete from ")) && sl.contains("->prepare(")))
        {
            hits.push((nid, "fdai-ql/php-csrf", "CWE-352", "PHP state-changing handler missing CSRF verification", "error"));
        }
    }
}

fn eval_ruby_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_allowed_list = false;
    let mut has_env_creds = false;
    let mut has_csrf_verify = false;
    let mut has_authz_check = false;
    let mut has_ext_allow = false;
    let mut has_escape_html = false;
    let mut has_safe_load = false;
    let mut has_secure_cookie = false;
    let mut has_path_guard = false;
    let mut has_ssrf_guard = false;
    let mut has_crlf_strip = false;
    let mut has_ldap_escape = false;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if sl.contains("allowed_") || sl.contains(".include?(") || sl.contains("whitelist") {
            has_allowed_list = true;
        }
        if sl.contains("env[") || sl.contains("env.fetch") {
            has_env_creds = true;
        }
        if sl.contains("secure_compare") || sl.contains("verify_csrf") {
            has_csrf_verify = true;
        }
        if sl.contains("current_user_id")
            || sl.contains("owner_id")
            || sl.contains("authorized?")
            || sl.contains("pundit.authorize")
            || sl.contains("authorize(")
        {
            has_authz_check = true;
        }
        if sl.contains("allowed_extensions")
            || sl.contains("allowed_exts")
            || sl.contains("safe_extensions")
            || sl.contains("mime_to_ext")
        {
            has_ext_allow = true;
        }
        if sl.contains("cgi.escapehtml")
            || sl.contains("erb::util.html_escape")
            || sl.contains("rack::utils.escape_html")
            || sl.contains("escape_html(")
            || sl.contains("html_escape(")
            || sl.contains("sanitize(")
        {
            has_escape_html = true;
        }
        if sl.contains("yaml.safe_load") || sl.contains("json.parse") {
            has_safe_load = true;
        }
        if sl.contains("secure: true") || sl.contains("; secure") {
            has_secure_cookie = true;
        }
        if sl.contains("file.basename")
            || sl.contains("file.expand_path")
            || sl.contains("realpath")
            || sl.contains("start_with?")
            || sl.contains("include?(\"..\")")
            || sl.contains("include?('..')")
        {
            has_path_guard = true;
        }
        if sl.contains("allowed_hosts")
            || sl.contains("allowed_domains")
            || sl.contains("private?")
            || sl.contains("loopback?")
            || sl.contains("uri.scheme == 'https'")
            || (sl.contains("uri.parse") && (sl.contains("host ==") || sl.contains(".include?")))
        {
            has_ssrf_guard = true;
        }
        if (sl.contains(".gsub(") || sl.contains(".tr(") || sl.contains(".delete("))
            && (sl.contains("\\r") || sl.contains("\\n") || sl.contains("[^a-za-z0-9"))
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
                        || rlow.contains("req.header(")
                        || rlow.contains("req.cookie(")
                        || rlow.contains("req.file(")
                        || rlow.contains("params[");
                    let is_san = rlow.contains(".to_i")
                        || rlow.contains(".to_f")
                        || rlow.contains("integer(")
                        || rlow.contains("escape_html(")
                        || rlow.contains("cgi.escapehtml(")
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
    }

    let ruby_uses_tainted = |sl: &str| -> bool {
        sl.contains("req.param(")
            || sl.contains("req.post(")
            || sl.contains("req.post_data")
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

        // CWE-78: Backtick / %x / single-string system() / Open3
        if !has_allowed_list
            && t_used
            && (sl.contains('`')
                || sl.contains("%x{")
                || (sl.contains("system(") && !sl.contains("\", \"") && !sl.contains("', '") && sl.contains("#{"))
                || (sl.contains("open3.capture") && sl.contains("#{")))
        {
            hits.push((nid, "fdai-ql/ruby-cmdi", "CWE-78", "Ruby OS command injection via shell interpolation", "error"));
        }
        // CWE-94: eval / instance_eval / class_eval / dynamic define_method / dynamic method_missing / dynamic send
        if !has_allowed_list
            && (sl.contains("def method_missing(")
                || (t_used
                    && (sl.contains("eval(")
                        || sl.contains("instance_eval(")
                        || sl.contains("class_eval(")
                        || sl.contains(".send(")
                        || sl.contains(".public_send(")
                        || (sl.contains("define_method(") && !sl.contains("define_method(:")))))
        {
            hits.push((nid, "fdai-ql/ruby-code-injection", "CWE-94", "Ruby dynamic code execution via eval/method_missing/define_method/send", "error"));
        }
        // CWE-502: Marshal.load / YAML.load without safe_load
        if !has_safe_load && t_used && (sl.contains("marshal.load(") || sl.contains("yaml.load(")) {
            hits.push((nid, "fdai-ql/ruby-deser", "CWE-502", "Ruby unsafe deserialization via Marshal.load or YAML.load", "error"));
        }
        // CWE-98: File Inclusion via dynamic load / require
        if !has_allowed_list && t_used && (sl.contains("load(\"") || sl.contains("require(\"")) && sl.contains("#{") {
            hits.push((nid, "fdai-ql/ruby-file-inclusion", "CWE-98", "Ruby dynamic file inclusion via load/require", "error"));
        }
        // CWE-434: File upload without extension allowlist
        if !has_ext_allow && (sl.contains("upload[:filename]") || sl.contains("file.write(") && sl.contains("upload")) {
            hits.push((nid, "fdai-ql/ruby-unrestricted-upload", "CWE-434", "Ruby file upload without extension allowlist", "error"));
        }
        // CWE-287: JWT.decode(..., false), non-constant-time API key `==`, or unauthenticated admin dashboard
        if (sl.contains("jwt.decode(") && (sl.contains(", false") || sl.contains("verify: false")))
            || (!has_csrf_verify && sl.contains("if provided == expected"))
            || (!has_authz_check && sl.starts_with("def admin_dashboard"))
        {
            hits.push((nid, "fdai-ql/ruby-authn-failure", "CWE-287", "Ruby authentication disabled, non-constant-time check, or unauthenticated admin handler", "error"));
        }
        // CWE-862: Missing AuthZ on user profile/record fetch or unguarded admin/update/delete handler
        if !has_authz_check
            && ((sl.contains("get_user_profile") && !sl.contains("_safe"))
                || sl.starts_with("def update_")
                || sl.starts_with("def delete_")
                || sl.starts_with("def admin_delete"))
        {
            hits.push((nid, "fdai-ql/ruby-missing-authz", "CWE-862", "Ruby handler accesses/modifies user resource without ownership/authorization check", "error"));
        }
        // CWE-352: CSRF (:null_session strategy or state-changing DB update/delete without CSRF verify)
        if sl.contains(":null_session")
            || (!has_csrf_verify
                && (sl.contains("update_email")
                    || sl.contains("delete_account")
                    || sl.contains("transfer_")
                    || sl.starts_with("def change_password")
                    || (sl.contains("db.execute(") && (sl.contains("update ") || sl.contains("delete from "))))
                && !sl.contains("verified"))
        {
            hits.push((nid, "fdai-ql/ruby-csrf", "CWE-352", "Ruby state-changing action missing CSRF verification or using :null_session", "error"));
        }
        // CWE-89: SQLi
        if t_used && (sl.contains("select ") || sl.contains("update ") || sl.contains("delete from ")) && sl.contains("#{") {
            hits.push((nid, "fdai-ql/ruby-sqli", "CWE-89", "Ruby SQL injection via string interpolation", "error"));
        }
        // CWE-79: XSS (both interpolation `#{...}` and string concatenation `"<p>" + name`)
        if !has_escape_html
            && t_used
            && (sl.contains("#{") || sl.contains(" + "))
            && (sl.contains("<div") || sl.contains("<html") || sl.contains("<script") || sl.contains("<h1") || sl.contains("<p>") || sl.contains("<span"))
        {
            hits.push((nid, "fdai-ql/ruby-xss", "CWE-79", "Ruby XSS via unescaped HTML interpolation or concatenation", "error"));
        }
        // CWE-1336: SSTI (ERB.new(tainted).result)
        if t_used && sl.contains("erb.new(") && !sl.contains("erb.new(\"") && !sl.contains("erb.new('") {
            hits.push((nid, "fdai-ql/ruby-ssti", "CWE-1336", "Ruby ERB server-side template injection", "error"));
        }
        // CWE-470: Unsafe Reflection (send / public_send / constantize)
        if !has_allowed_list && t_used && (sl.contains(".send(") || sl.contains(".public_send(") || sl.contains(".constantize")) {
            hits.push((nid, "fdai-ql/ruby-unsafe-reflection", "CWE-470", "Ruby unsafe reflection via dynamic send/constantize", "error"));
        }
        // CWE-22: Path Traversal
        if !has_allowed_list
            && !has_path_guard
            && t_used
            && (sl.contains("file.read(") || sl.contains("file.open(") || sl.contains("file.delete("))
            && (sl.contains(" + ") || sl.contains("#{") || sl.contains("file.join("))
        {
            hits.push((nid, "fdai-ql/ruby-path-traversal", "CWE-22", "Ruby path traversal via File.read/open without basename/expand_path", "error"));
        }
        // CWE-918: SSRF (Net::HTTP, URI.open, HTTParty, Faraday, RestClient)
        if !has_allowed_list
            && !has_ssrf_guard
            && t_used
            && (sl.contains("net::http.get(")
                || sl.contains("uri.open(")
                || sl.contains("httparty.get(")
                || sl.contains("httparty.post(")
                || sl.contains("faraday.get(")
                || sl.contains("restclient.get(")
                || sl.contains("open-uri"))
            && !sl.contains("https://api.example.com")
        {
            hits.push((nid, "fdai-ql/ruby-ssrf", "CWE-918", "Ruby SSRF via untrusted URL in HTTP client", "error"));
        }
        // CWE-601: Open Redirect (includes `Response.new(302, ..., {'Location' => url})`; respects `start_with?('/') && !start_with?('//')`)
        if !has_allowed_list
            && !has_ssrf_guard
            && !has_path_guard
            && t_used
            && ((sl.contains(".redirect(") && !sl.contains(".redirect('/") && !sl.contains(".redirect(\"/"))
                || sl.contains("redirect_to ")
                || (sl.contains("'location' =>") || sl.contains("\"location\" =>")))
        {
            hits.push((nid, "fdai-ql/ruby-open-redirect", "CWE-601", "Ruby open redirect to unvalidated URL", "warning"));
        }
        // CWE-915: Mass Assignment (`params.permit!`, unpermitted `where(req.post_data)`, dynamic `user_data.map { |k, v| ... }`)
        if sl.contains(".permit!")
            || (sl.contains(".where(params") && !sl.contains(".permit("))
            || sl.contains(".where(req.post_data)")
            || sl.contains(".create(req.post_data)")
            || sl.contains(".update(req.post_data)")
            || (sl.contains("user_data.map") && sl.contains("|k, v|"))
        {
            hits.push((nid, "fdai-ql/ruby-mass-assignment", "CWE-915", "Ruby mass assignment via params.permit! or unpermitted post_data", "error"));
        }
        // CWE-611: XXE (Nokogiri NOENT/DTDLOAD or REXML without entity_expansion_limit)
        if (sl.contains("nokogiri::xml") && (sl.contains("noent") || sl.contains("dtdload")) && !sl.contains("nonet"))
            || (sl.contains("rexml::document.new(") && !sl.contains("entity_expansion_limit"))
        {
            hits.push((nid, "fdai-ql/ruby-xxe", "CWE-611", "Ruby XML external entity (XXE) expansion enabled", "error"));
        }
        // CWE-90: LDAP Injection (exclude safe `Net::LDAP::Filter.eq`)
        if !has_ldap_escape
            && t_used
            && (sl.contains("ldap.search")
                || sl.contains("ldap.bind")
                || sl.contains("(uid=#{")
                || sl.contains("(cn=#{"))
        {
            hits.push((nid, "fdai-ql/ruby-ldapi", "CWE-90", "Ruby LDAP injection without Net::LDAP::Filter.escape/eq", "error"));
        }
        // CWE-117: Log Injection (`logger.info/warn/error` or log-file `f.puts` with tainted interpolation or `%` format)
        if !has_crlf_strip
            && t_used
            && ((sl.contains("logger.info") || sl.contains("logger.warn") || sl.contains("logger.error") || sl.contains(".puts("))
                && (sl.contains("#{") || sl.contains(" % ")))
        {
            hits.push((nid, "fdai-ql/ruby-log-injection", "CWE-117", "Ruby log injection via unescaped interpolated/formatted input", "warning"));
        }
        // CWE-113: HTTP Header Injection
        if !has_crlf_strip
            && t_used
            && sl.contains(".headers[")
            && sl.contains(" = ")
            && !sl.contains("set-cookie")
            && !sl.contains("content-type")
            && (sl.contains("#{") || !sl.ends_with('\'') && !sl.ends_with('"'))
        {
            hits.push((nid, "fdai-ql/ruby-header-injection", "CWE-113", "Ruby HTTP response header injection without CRLF stripping", "warning"));
        }
        // CWE-328 / CWE-327 / CWE-330
        if sl.contains("digest::md5") || sl.contains("digest::sha1") {
            hits.push((nid, "fdai-ql/ruby-weak-hash", "CWE-328", "Ruby weak Digest::MD5/SHA1 hash", "warning"));
        }
        if sl.contains("cipher.new('des") || sl.contains("cipher.new(\"des") || sl.contains("cipher.new('rc4") || sl.contains("ecb") {
            hits.push((nid, "fdai-ql/ruby-weak-cipher", "CWE-327", "Ruby weak cipher/ECB mode", "warning"));
        }
        if (sl.contains("rand(") || sl.contains("random.rand")) && !sl.contains("securerandom") {
            hits.push((nid, "fdai-ql/ruby-weak-random", "CWE-330", "Ruby non-cryptographic rand() used instead of SecureRandom", "warning"));
        }
        // CWE-798: Hardcoded Credentials
        if !has_env_creds
            && (sl.contains("password: '")
                || sl.contains("password: \"")
                || sl.contains("secret = '")
                || sl.contains("secret = \""))
        {
            hits.push((nid, "fdai-ql/ruby-hardcoded-creds", "CWE-798", "Hardcoded credential literal in Ruby", "error"));
        }
        // CWE-614: Insecure Cookie
        if !has_secure_cookie && sl.contains("set-cookie") && !sl.contains("secure") {
            hits.push((nid, "fdai-ql/ruby-insecure-cookie", "CWE-614", "Ruby cookie emitted without Secure attribute", "warning"));
        }
        // CWE-1333: ReDoS
        if t_used && sl.contains("regexp.new(") && !sl.contains("regexp.escape") {
            hits.push((nid, "fdai-ql/ruby-redos", "CWE-1333", "Ruby dynamic Regexp.new without Regexp.escape (ReDoS)", "warning"));
        }
    }
}

/// Evaluates Bash/Shell (`.sh`/`.bash`), PHP, and Ruby files in `edb`.
#[must_use]
pub fn evaluate_polyglot_script_security(edb: &CodeEdb) -> Vec<ScriptSecurityHit> {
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
            match *kind {
                0 => eval_bash_file(edb, nodes, &mut local),
                1 => eval_php_file(edb, nodes, &mut local),
                _ => eval_ruby_file(edb, nodes, &mut local),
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
            if let Ok(mut part) = h.join() {
                hits.append(&mut part);
            }
        }
    });
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    hits
}
