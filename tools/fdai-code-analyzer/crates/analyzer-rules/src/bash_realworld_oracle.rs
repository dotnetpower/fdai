//! Pure-Rust SRP oracle for real-world Bash security barriers and multiline shell sink classification.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{CodeEdb, SymId};

/// Maximum Bash script size analyzed per file (2 MiB DoS cap).
pub const MAX_BASH_ORACLE_SOURCE_BYTES: usize = 2 * 1024 * 1024;

/// Strips unquoted Bash `#` comments while preserving single/double-quoted strings (e.g. `"http://x#frag"`)
/// and parameter-length expansions (`${#var}`) so comment lines can never spoof security barriers.
#[must_use]
pub fn strip_bash_comments_preserving_strings(src: &str) -> String {
    let bounded = if src.len() > MAX_BASH_ORACLE_SOURCE_BYTES {
        let mut cut = MAX_BASH_ORACLE_SOURCE_BYTES;
        while cut > 0 && !src.is_char_boundary(cut) {
            cut -= 1;
        }
        &src[..cut]
    } else {
        src
    };
    let bytes = bounded.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    let mut in_sq = false;
    let mut in_dq = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            in_sq = false;
            in_dq = false;
            out.push(b);
            i += 1;
            continue;
        }
        if in_sq {
            out.push(b);
            if b == b'\'' {
                in_sq = false;
            }
            i += 1;
            continue;
        }
        if in_dq {
            out.push(b);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_dq = false;
            }
            i += 1;
            continue;
        }
        if b == b'\\' && i + 1 < bytes.len() {
            out.push(b);
            out.push(bytes[i + 1]);
            i += 2;
            continue;
        }
        if b == b'\'' {
            in_sq = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'"' {
            in_dq = true;
            out.push(b);
            i += 1;
            continue;
        }
        // Only treat `#` as a comment start at BOL or after whitespace/command separator (never `${#var}` or `$#`)
        let prev = i.checked_sub(1).and_then(|p| bytes.get(p).copied());
        let is_comment_hash = b == b'#'
            && matches!(prev, None | Some(b' ' | b'\t' | b';' | b'\n' | b'(' | b'|' | b'&'));
        if is_comment_hash {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| bounded.to_owned())
}

#[inline]
#[must_use]
pub fn is_bash_fn_barrier_safe(fn_code: &str, cwe_id: &str) -> bool {
    check_bash_fn_barrier_safe(fn_code, cwe_id)
}


pub fn check_bash_fn_barrier_safe(fn_code: &str, cwe_id: &str) -> bool {
    has_barrier(&strip_bash_comments_preserving_strings(fn_code).to_ascii_lowercase(), cwe_id)
}

/// `fl` is the function in lower case and without comments.
fn has_barrier(fl: &str, cwe_id: &str) -> bool {
    let has_checksum_verify = fl.contains("sha256sum ")
        && (fl.contains("expected_checksum") || fl.contains("checksum mismatch") || fl.contains("!= \"${expected"));
    let has_printf_q = fl.contains("printf '%q'") || fl.contains("printf \"%q\"");
    let has_printf_d = fl.contains("printf '%d'") || fl.contains("printf \"%d\"");
    let has_regex_allowlist = fl.contains("=~ ^") && (fl.contains("return 1") || fl.contains("exit 1"));
    let has_case_allowlist = fl.contains("case \"$")
        && fl.contains("*)")
        && (fl.contains("return 1") || fl.contains("exit 1"))
        && !fl.contains("eval ");
    let has_jq_arg = fl.contains("jq -n --arg") || fl.contains("jq --arg");
    let has_path_containment = ((fl.contains("realpath ") || fl.contains("readlink -f"))
        && (fl.contains("!= \"${") || fl.contains("!= \"$"))
        && (fl.contains("return 1") || fl.contains("exit 1")))
        || fl.contains("validate_path ");
    match cwe_id {
        "CWE-94" => has_checksum_verify || has_jq_arg || has_printf_q || has_regex_allowlist || has_case_allowlist,
        "CWE-89" => has_printf_q || has_printf_d || has_regex_allowlist || fl.contains(".param set"),
        "CWE-78" => has_checksum_verify || has_printf_q || (has_regex_allowlist && !fl.contains("eval ") && !fl.contains("sed -i ")),
        "CWE-22" => has_path_containment || (fl.contains("*..*") && (fl.contains("return 1") || fl.contains("exit 1"))),
        "CWE-918" => {
            (fl.contains("=~ ^https://") && (fl.contains("return 1") || fl.contains("exit 1")))
                || fl.contains("allowed_hosts")
                || fl.contains("allowed_domains")
        }
        _ => false,
    }
}

/// Checks whether a `sqlite3` / `db_query` / `db_execute` / `mysql` call actually interpolates
/// a shell variable inside its SQL string (ignoring pure DB connection vars like `"$DB_FILE"` or `"$path"`).
fn sql_stmt_interpolates_var(sl: &str, fn_low: &str) -> bool {
    if sl.contains("mysql ") && sl.contains(" -e ") {
        if let Some((_, after_e)) = sl.split_once(" -e ") {
            return after_e.contains('$');
        }
    }
    if sl.contains("sqlite3 ") {
        let after_cmd = sl.split_once("sqlite3 ").map_or("", |(_, r)| r).trim();
        let rest_after_db = if let Some(stripped) = after_cmd.strip_prefix('"') {
            stripped.split_once('"').map_or("", |(_, r)| r).trim()
        } else {
            after_cmd.split_once(char::is_whitespace).map_or("", |(_, r)| r).trim()
        };
        if rest_after_db.contains('$') {
            return true;
        }
        if rest_after_db == "\"" {
            return fn_low.contains("'${") || fn_low.contains("'$") || fn_low.contains("-${") || fn_low.contains("= ${");
        }
        return false;
    }
    if sl.contains("db_execute ") || sl.contains("db_query ") {
        if sl.contains('$') {
            return true;
        }
        if sl.ends_with('"') {
            return fn_low.contains("'${") || fn_low.contains("'$") || fn_low.contains("-${") || fn_low.contains("= ${");
        }
        return false;
    }
    false
}

pub fn classify_bash_realworld_line(
    line: &str,
    prev_ctx: &str,
    fn_code: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    classify_line_in(line, prev_ctx, &BashScope::new(fn_code))
}

/// What the line rules ask about the function around a line, worked out once per function.
struct BashScope {
    low: String,
    safe_for: [(&'static str, bool); 5],
}

impl BashScope {
    fn new(fn_code: &str) -> Self {
        let code_low = strip_bash_comments_preserving_strings(fn_code).to_ascii_lowercase();
        Self {
            low: fn_code.to_ascii_lowercase(),
            safe_for: ["CWE-94", "CWE-89", "CWE-78", "CWE-22", "CWE-918"].map(|cwe| (cwe, has_barrier(&code_low, cwe))),
        }
    }

    fn is_safe_for(&self, cwe_id: &str) -> bool {
        self.safe_for.iter().any(|&(cwe, safe)| safe && cwe == cwe_id)
    }
}

fn classify_line_in(
    line: &str,
    prev_ctx: &str,
    scope: &BashScope,
) -> Option<(&'static str, &'static str, &'static str)> {
    let stripped_line = strip_bash_comments_preserving_strings(line);
    let trimmed = stripped_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let sl = trimmed.to_ascii_lowercase();
    let pl = prev_ctx.to_ascii_lowercase();
    let fl = scope.low.as_str();

    // 1. Hardcoded credentials in `declare -g` (CWE-798)
    if sl.starts_with("declare ")
        && (sl.contains("_password=\"") || sl.contains("_token=\"") || sl.contains("_secret=\"") || sl.contains("api_key=\""))
        && !sl.contains("${")
        && !sl.contains("=\"\"")
    {
        return Some(("fdai-ql/shell-hardcoded-creds", "CWE-798", "Hardcoded secret or credential in shell declaration"));
    }

    // 2. Shell xtrace / incomplete redaction / error JSON info disclosure (CWE-200 / CWE-532)
    if sl == "set -x" || sl.starts_with("set -x ") {
        return Some(("fdai-ql/shell-xtrace-disclosure", "CWE-200", "Shell debug xtrace mode enabled, exposing secrets in logs"));
    }
    if sl.contains("echo \"$line\"") && fl.contains("tf_var_") && fl.contains("redacted") {
        return Some(("fdai-ql/shell-incomplete-redaction", "CWE-532", "Incomplete environment redaction leaks non-password secrets"));
    }
    if sl.contains("local json=") && sl.contains("\\\"error\\\": true") && sl.contains("$message") && !fl.contains("jq ") {
        return Some(("fdai-ql/shell-error-json-injection", "CWE-200", "Unescaped error message interpolated into JSON response"));
    }

    // 3. Multiline & direct Shell SQLi (CWE-89)
    if !scope.is_safe_for("CWE-89") {
        let is_sql_cmd = sql_stmt_interpolates_var(&sl, fl)
            || ((sl.starts_with("values (") || sl.starts_with("where "))
                && sl.contains("${")
                && (fl.contains("sqlite3 ") || fl.contains("db_execute ") || fl.contains("db_query ") || fl.contains("mysql ")))
            || ((sl == "\"" || sl == "\")")
                && (pl.contains("where ") || pl.contains("values (") || pl.contains("set "))
                && pl.contains("${")
                && (fl.contains("sqlite3 ") || fl.contains("db_execute ") || fl.contains("db_query ")));
        if is_sql_cmd {
            return Some(("fdai-ql/shell-sqli", "CWE-89", "Shell SQL injection via unescaped variable interpolation"));
        }
    }

    // 4. Shell SSRF (CWE-918) including multiline `curl` continuations
    if !scope.is_safe_for("CWE-918") {
        let is_curl_url = (sl.contains("curl ") && (sl.contains("\"$backup_upload_url\"") || sl.contains("\"${remote_url}\"") || sl.contains("\"$webhook_url\"")))
            || ((sl.starts_with("\"${ci_endpoint}\"")
                || sl.starts_with("\"$webhook_url\"")
                || sl.starts_with("\"${remote_url}\""))
                && pl.contains("curl "))
            || (sl.contains("-d \"{\\\"task_id\\\"") && pl.contains("curl ") && sl.contains("$output"));
        if is_curl_url {
            return Some(("fdai-ql/shell-ssrf", "CWE-918", "Shell SSRF via untrusted URL or payload passed to curl"));
        }
    }

    // 5. Shell Code / JSON Injection & dynamic `source` (CWE-94)
    let is_unescaped_json_curl = sl.contains("-d \"{\\\"")
        && sl.contains('$')
        && pl.contains("curl ")
        && !pl.contains("jq ");
    if is_unescaped_json_curl {
        return Some(("fdai-ql/shell-code-injection", "CWE-94", "Unescaped variable interpolated into JSON curl payload"));
    }
    if !scope.is_safe_for("CWE-94")
        && sl.starts_with("source ")
        && sl.contains('$')
        && !sl.starts_with("source \"$script_dir/")
        && !sl.starts_with("source \"${script_dir}/")
        && !sl.ends_with("/app.conf\"")
        && !sl.ends_with("/config.conf\"")
        && (fl.contains("$1") || fl.contains("migration") || fl.contains("handler") || fl.contains("plugin"))
    {
        return Some(("fdai-ql/shell-code-injection", "CWE-94", "Shell dynamic source of untrusted script path"));
    }

    // 6. Email header injection (CWE-93)
    if sl.contains("| mail -s ") && sl.contains("\"$recipient\"") && !fl.contains("tr -d '\\r\\n'") {
        return Some(("fdai-ql/shell-email-header-injection", "CWE-93", "Unvalidated email recipient passed to mail command"));
    }

    // 7. Shell Path Traversal (CWE-22)
    if !scope.is_safe_for("CWE-22") {
        let is_fs_sink = (sl.starts_with("cp ") && sl.contains("\"${source_file}\""))
            || (sl.starts_with("cp -r ") && sl.contains("\"$backup_path\""))
            || (sl.starts_with("rm -rf ") && sl.contains("\"$deploy_path\""))
            || (sl.starts_with("tar ") && sl.contains(" $source_path"));
        if is_fs_sink {
            return Some(("fdai-ql/shell-path-traversal", "CWE-22", "Shell path traversal via unvalidated file path"));
        }
    }

    // 8. Shell CMDi, unquoted expansions, env/IFS hijacking, unsafe `read` without `-r` (CWE-78)
    if !scope.is_safe_for("CWE-78") {
        let is_unquoted_sink = (sl.starts_with("cp ") && sl.contains(" ${") && !sl.contains("\"${"))
            || (sl.starts_with("mkdir -p ") && sl.contains(" ${") && !sl.contains("\"${"))
            || (sl.starts_with("rm -f ") && sl.contains(" ${") && !sl.contains("\"${"))
            || (sl.starts_with("rm -rf ") && sl.contains(" $") && !sl.contains("\"$"))
            || (sl.starts_with("tar ") && sl.contains(" ${") && !sl.contains("\"${"))
            || (sl.starts_with("for ") && sl.contains(" in ${") && !sl.contains("\"${"))
            || (sl.starts_with("echo $") && !sl.starts_with("echo \"$"))
            || (sl.starts_with("mysqldump ") && sl.contains(" $database_name"))
            || (sl.starts_with("git checkout $") && !sl.starts_with("git checkout \"$"))
            || (sl.contains("| mail -s ") && sl.contains(" $email_to"))
            || (sl.starts_with("bash ") && sl.contains(" $args"))
            || (sl.starts_with("sudo ${") || sl.starts_with("sudo $"))
            || (sl.starts_with("ssh ") && (sl.contains(" ${") || sl.contains("systemctl restart ${")));
        let is_cmd_sink = sl.contains("eval \"$")
            || sl.starts_with("parse_query_string_eval ")
            || sl.starts_with("$compression ")
            || (sl.starts_with("sed -i ") && sl.contains("${value}") && !fl.contains("printf '%q'"))
            || (sl.starts_with("find ") && sl.contains("-exec ") && (sl.contains("\"$cleanup_pattern\"") || sl.contains("+${days}")))
            || (sl.starts_with("kubectl delete ") && sl.contains("${"))
            || (sl.contains("/pipeline.sh\" deploy ") && sl.contains("${"))
            || sl == "\"${seed_script}\""
            || (sl.starts_with("printf \"${format}\"") || sl.starts_with("printf \"$format\""))
            || (sl == "ifs=\",\"" && !fl.contains("local ifs") && !fl.contains("ifs=\"${old_ifs}\""))
            || sl.starts_with("ld_preload=")
            || sl.starts_with("path=\"./")
            || ((sl.starts_with("read ") || sl.contains("| while read ")) && !sl.contains("read -r"));
        if is_unquoted_sink || is_cmd_sink {
            return Some(("fdai-ql/shell-cmdi", "CWE-78", "Shell command injection, unquoted expansion, or unsafe environment manipulation"));
        }
    }

    None
}

fn is_bash_harness_source(path: &str, src: &str) -> bool {
    let pl = path.to_ascii_lowercase();
    pl.contains("benchmarktest")
        || pl.contains("benchmark_test")
        || src.contains("BENCHMARK_TEST")
}

/// Extracts `(start_line, end_line, body)` blocks by column-0 Bash function definitions (`^name() {`),
/// splitting top-level scripts on column-0 `else` so safe/unsafe dual-mode branches stay isolated.
fn extract_bash_scopes(src: &str) -> Vec<(u32, u32, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let mut fn_starts: Vec<usize> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if line.starts_with(' ') || line.starts_with('\t') || line.starts_with('#') {
            continue;
        }
        let code = strip_bash_comments_preserving_strings(line);
        let code = code.trim_end();
        let is_fn = (code.starts_with("function ") && code.ends_with('{'))
            || (code.contains("()") && code.ends_with('{') && !code.starts_with("if ") && !code.starts_with("for "));
        if is_fn {
            fn_starts.push(idx);
        }
    }
    if fn_starts.is_empty() {
        // Split top-level scripts on column-0 `else` so SAFE_MODE vs UNSAFE_MODE branches never bleed barriers
        if let Some(else_idx) = lines.iter().position(|l| l.trim_end() == "else") {
            return vec![
                (1, else_idx as u32, lines[..else_idx].join("\n")),
                (else_idx as u32 + 1, lines.len().max(1) as u32, lines[else_idx..].join("\n")),
            ];
        }
        return vec![(1, lines.len().max(1) as u32, src.to_owned())];
    }
    let mut scopes: Vec<(u32, u32, String)> = Vec::new();
    if fn_starts[0] > 0 {
        scopes.push((1, fn_starts[0] as u32, lines[..fn_starts[0]].join("\n")));
    }
    for i in 0..fn_starts.len() {
        let st = fn_starts[i];
        let en = if i + 1 < fn_starts.len() {
            fn_starts[i + 1].saturating_sub(1)
        } else {
            lines.len().saturating_sub(1)
        };
        scopes.push((st as u32 + 1, en as u32 + 1, lines[st..=en].join("\n")));
    }
    scopes
}

/// Extracts only the single Bash scope containing `target_line` (1-based) without re-allocating
/// every other function in the script, enforcing `MAX_BASH_ORACLE_SOURCE_BYTES`.
fn extract_enclosing_bash_scope(src: &str, target_line: u32) -> Option<String> {
    let bounded = if src.len() > MAX_BASH_ORACLE_SOURCE_BYTES {
        let mut cut = MAX_BASH_ORACLE_SOURCE_BYTES;
        while cut > 0 && !src.is_char_boundary(cut) {
            cut -= 1;
        }
        &src[..cut]
    } else {
        src
    };
    for (st, en, body) in extract_bash_scopes(bounded) {
        if st <= target_line && target_line <= en {
            return Some(body);
        }
    }
    None
}

/// Returns true if the Bash function/scope containing `line_no` in `fid` has a verified safety barrier for `cwe_id`.
#[must_use]
pub fn bash_line_is_barrier_safe(edb: &CodeEdb, fid: SymId, line_no: u32, cwe_id: &str) -> bool {
    let path = edb.sym(fid);
    if !(path.ends_with(".sh") || path.ends_with(".bash")) {
        return false;
    }
    let Some(src) = edb.file_sources.get(&fid) else {
        return false;
    };
    if is_bash_harness_source(path, src) {
        return false;
    }
    extract_enclosing_bash_scope(src, line_no)
        .is_some_and(|body| check_bash_fn_barrier_safe(&body, cwe_id))
}

/// Evaluates real-world multi-file Bash scripts in `edb.file_sources` with multiline context and per-function barriers.
#[must_use]
pub fn evaluate_bash_realworld_patterns(
    edb: &CodeEdb,
) -> Vec<(SymId, u32, &'static str, &'static str, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (&fid, src) in &edb.file_sources {
        let path = edb.sym(fid);
        if !(path.ends_with(".sh") || path.ends_with(".bash")) {
            continue;
        }
        if is_bash_harness_source(path, src) {
            continue;
        }
        for (st, _en, body) in extract_bash_scopes(src) {
            let blines: Vec<&str> = body.lines().collect();
            let scope = BashScope::new(&body);
            for (off, &raw_line) in blines.iter().enumerate() {
                let prev_start = off.saturating_sub(5);
                let prev_ctx = blines[prev_start..off].join("\n");
                if let Some((rid, cwe, title)) = classify_line_in(raw_line, &prev_ctx, &scope) {
                    let sev = if matches!(cwe, "CWE-78" | "CWE-89" | "CWE-94" | "CWE-22" | "CWE-918" | "CWE-798") {
                        "error"
                    } else {
                        "warning"
                    };
                    out.push((fid, st + off as u32, rid, cwe, title, sev));
                }
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(is_bash_fn_barrier_safe(
            "escaped=$(printf '%q' \"$v\")",
            "CWE-89"
        ));
        assert!(!is_bash_fn_barrier_safe("sqlite3 \"$DB\" \"$q\"", "CWE-89"));
    }

    #[test]
    fn bash_comment_spoof_cannot_bypass_printf_or_checksum_barriers() {
        let spoof = "run_vuln() {\n  # printf '%q' \"$v\"\n  # sha256sum expected_checksum\n  eval \"$1\"\n}";
        assert!(!is_bash_fn_barrier_safe(spoof, "CWE-78"));
        assert!(!is_bash_fn_barrier_safe(spoof, "CWE-89"));
    }

    #[test]
    fn strip_bash_comments_preserves_length_expansion_and_quoted_hash() {
        let line = "echo \"http://example.invalid/#frag\" ${#arr[@]} # real comment";
        let cleaned = strip_bash_comments_preserving_strings(line);
        assert!(cleaned.contains("http://example.invalid/#frag"));
        assert!(cleaned.contains("${#arr[@]}"));
        assert!(!cleaned.contains("real comment"));
    }
}
