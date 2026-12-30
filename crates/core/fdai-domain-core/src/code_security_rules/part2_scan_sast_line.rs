// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_scan_sast_line` split from `code_security_rules`.

#[allow(unused_imports)]
use super::*;


/// Returns `true` when `call_pat` (e.g. `"eval("`, `"exec("`) appears as a standalone function call
/// rather than a method (`.eval(`), suffix of another identifier (`safe_eval(`, `my_exec(`),
/// or function declaration (`def eval(`, `function eval(`).
fn has_standalone_call(low: &str, call_pat: &str) -> bool {
    let bytes = low.as_bytes();
    let mut offset = 0usize;
    while let Some(rel) = low[offset..].find(call_pat) {
        let start = offset + rel;
        let left_ok = if start == 0 {
            true
        } else {
            let prev = bytes[start - 1];
            !prev.is_ascii_alphanumeric() && prev != b'_' && prev != b'.'
        };
        if left_ok {
            let prefix = low[..start].trim_end();
            let is_decl = prefix.ends_with("def")
                || prefix.ends_with("function")
                || prefix.ends_with("fn");
            if !is_decl {
                return true;
            }
        }
        offset = start + call_pat.len();
    }
    false
}

/// Removes ASCII spaces/tabs immediately adjacent to `=` and `:` so whitespace variants like
/// `verify = False`, `shell = True`, `rejectUnauthorized:false`, or `innerHTML=` match deterministically.
fn compact_assign_ws(low: &str) -> String {
    let mut out = String::with_capacity(low.len());
    let chars: Vec<char> = low.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '=' || c == ':' {
            while out.ends_with(' ') || out.ends_with('\t') {
                out.pop();
            }
            out.push(c);
            i += 1;
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn scan_sast_line(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
    facts: &LineFacts,
) -> Option<RuleFinding> {
    let norm = compact_assign_ws(low);
    match lang {
        "Python" => {
            if (low.contains(".execute(f\"")
                || low.contains(".execute(f'")
                || low.contains(".executemany(f\""))
                && (low.contains("select ")
                    || low.contains("insert ")
                    || low.contains("update ")
                    || low.contains("delete "))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.sql-string-built-query",
                    "sql_injection",
                    &["CWE-89"],
                    format!("Python dynamic SQL string concatenation (CWE-89) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("subprocess.") && norm.contains("shell=true"))
                || low.contains("os.system(")
                || low.contains("os.popen(")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.subprocess-shell-true",
                    "command_injection",
                    &["CWE-78"],
                    format!("Python OS shell command injection risk (CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("pickle.loads(")
                || low.contains("pickle.load(")
                || low.contains("yaml.unsafe_load(")
                || (low.contains("yaml.load(")
                    && !low.contains("safeloader")
                    && !low.contains("baseloader"))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.unsafe-deserialization",
                    "unsafe_deserialization",
                    &["CWE-502"],
                    format!("Python unsafe deserialization (CWE-502) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if norm.contains("verify=false")
                && (low.contains("requests.") || low.contains("httpx.") || low.contains("session."))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.tls-verify-disabled",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Python TLS certificate verification disabled (CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if has_standalone_call(low, "eval(") || has_standalone_call(low, "exec(") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.eval-exec",
                    "code_injection",
                    &["CWE-95"],
                    format!("Python dynamic eval/exec execution (CWE-95) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("hashlib.md5(") || low.contains("hashlib.sha1("))
                && !norm.contains("usedforsecurity=false")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.weak-hash",
                    "weak_cryptography",
                    &["CWE-328"],
                    format!("Python weak hash (MD5/SHA-1) usage (CWE-328) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains(".run(") && norm.contains("debug=true") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.flask-debug",
                    "debug_mode_exposed",
                    &["CWE-489"],
                    format!("Python web debugger enabled (debug=True) (CWE-489) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "JavaScript" | "TypeScript" => {
            if (low.contains(".query(`") || low.contains(".execute(`"))
                && trimmed.contains("${")
                && (low.contains("select ")
                    || low.contains("insert ")
                    || low.contains("update ")
                    || low.contains("delete "))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.sql-template-query",
                    "sql_injection",
                    &["CWE-89"],
                    format!("{lang} template-literal SQL injection risk (CWE-89) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("exec(`") || low.contains("execsync(`")) && trimmed.contains("${") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.child-process-exec",
                    "command_injection",
                    &["CWE-78"],
                    format!("{lang} dynamic shell command execution (CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if let Some(value) = &facts.unsafe_html {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.inner-html",
                    "cross_site_scripting",
                    &["CWE-79"],
                    format!("{lang} unescaped value in innerHTML/outerHTML: `{value}` (CWE-79) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if norm.contains("dangerouslysetinnerhtml=")
                || norm.contains("dangerouslysetinnerhtml:")
                || low.contains("document.write(")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.unsafe-dom-sink",
                    "cross_site_scripting",
                    &["CWE-79"],
                    format!("{lang} dangerous DOM HTML injection sink (CWE-79) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if has_standalone_call(low, "eval(") || low.contains("new function(") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.eval",
                    "code_injection",
                    &["CWE-95"],
                    format!("{lang} dynamic eval/Function execution (CWE-95) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if norm.contains("rejectunauthorized:false")
                || norm.contains("node_tls_reject_unauthorized=\"0\"")
                || norm.contains("node_tls_reject_unauthorized='0'")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.tls-reject-unauthorized",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("{lang} TLS certificate verification disabled (CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Rust" => {
            if facts.tls_bypass {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.rust.tls-danger-accept-invalid",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Rust TLS certificate verification bypass (CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if facts.dynamic_shell {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.rust.shell-command-spawn",
                    "command_injection",
                    &["CWE-78"],
                    format!("Rust shell command built at run time (sh -c) (CWE-78) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if let Some(value) = &facts.unquoted_sql {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.rust.sql-format-string",
                    "sql_injection",
                    &["CWE-89"],
                    format!("Rust SQL text built from an unquoted value: `{value}` (CWE-89) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Go" => {
            if norm.contains("insecureskipverify:true") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.tls-insecure-skip-verify",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Go TLS InsecureSkipVerify enabled (CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains(".query(fmt.sprintf(")
                || low.contains(".exec(fmt.sprintf(")
                || low.contains(".queryrow(fmt.sprintf("))
                && !low.contains("placeholder")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.sql-sprintf-query",
                    "sql_injection",
                    &["CWE-89"],
                    format!("Go fmt.Sprintf SQL query construction (CWE-89) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("exec.command(\"sh\", \"-c\"")
                || low.contains("exec.command(\"bash\", \"-c\"")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.shell-command",
                    "command_injection",
                    &["CWE-78"],
                    format!("Go command execution via shell (CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Java" => {
            if low.contains("runtime.getruntime().exec(") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.java.runtime-exec",
                    "command_injection",
                    &["CWE-78"],
                    format!("Java Runtime.exec dynamic command execution (CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("objectinputstream(") && low.contains("readobject()") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.java.object-input-stream",
                    "unsafe_deserialization",
                    &["CWE-502"],
                    format!("Java ObjectInputStream unsafe deserialization (CWE-502) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Shell" => {
            if (low.contains("curl ") || low.contains("wget "))
                && (low.contains("| sh") || low.contains("| bash"))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.shell.curl-pipe-shell",
                    "command_injection",
                    &["CWE-829"],
                    format!("Shell remote script pipe execution (CWE-829) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.starts_with("eval ") || low.contains("; eval ") || low.contains("&& eval "))
                && trimmed.contains('$')
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.shell.dynamic-eval",
                    "command_injection",
                    &["CWE-78"],
                    format!("Shell dynamic variable eval execution (CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("curl ") && (low.contains(" -k ") || low.contains(" --insecure")) {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.shell.curl-insecure-tls",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Shell curl TLS certificate verification disabled (CWE-295) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }
    None
}

pub(super) fn scan_iac_line_all(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
) -> Vec<RuleFinding> {
    let mut out: Vec<RuleFinding> = Vec::new();
    if let Some(primary) = scan_iac_line(repo_id, commit_sha, rel_path, lang, line_no, trimmed, low)
    {
        out.push(primary);
    }
    match lang {
        "Kubernetes/IaC" => {
            if (low.contains("sys_admin")
                || low.contains("net_admin")
                || low.contains("sys_ptrace")
                || (low.contains("capabilities") && low.contains("all")))
                && !low.contains("drop:")
            {
                out.push(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.dangerous-capabilities",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes dangerous Linux capability (SYS_ADMIN/ALL) granted ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.starts_with("hostpath:") || low.contains(" hostpath:") {
                out.push(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.hostpath-volume",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes hostPath host filesystem mount ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "GitHub Actions" => {
            let untrusted_exprs = [
                "github.event.issue.title",
                "github.event.issue.body",
                "github.event.pull_request.title",
                "github.event.pull_request.body",
                "github.event.comment.body",
                "github.event.review.body",
                "github.head_ref",
            ];
            if trimmed.contains("${{") && untrusted_exprs.iter().any(|u| low.contains(u)) {
                out.push(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.expression-injection",
                    "command_injection",
                    &["CWE-78", "CWE-94"],
                    format!("GitHub Actions untrusted expression (${{{{ github.event.* }}}}) injection risk ({rel_path}:{line_no})"),
                    "critical",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn scan_sast_line_all(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
    facts: &LineFacts,
) -> Vec<RuleFinding> {
    let mut out: Vec<RuleFinding> = Vec::new();
    let mut seen_rules: BTreeSet<String> = BTreeSet::new();
    if let Some(primary) = scan_sast_line(
        repo_id,
        commit_sha,
        rel_path,
        lang,
        line_no,
        trimmed,
        low,
        facts,
    ) {
        seen_rules.insert(primary.rule_id.clone());
        out.push(primary);
    }

    // Collect additional independent high-impact SAST classes (SSRF CWE-918, Path Traversal CWE-22,
    // and multi-statement single-line sinks like `eval(x); el.innerHTML = y;` without shadowing).
    let mut push_unique = |finding: RuleFinding| {
        if seen_rules.insert(finding.rule_id.clone()) {
            out.push(finding);
        }
    };

    match lang {
        "Python" => {
            if (low.contains("requests.get(")
                || low.contains("requests.post(")
                || low.contains("httpx.get(")
                || low.contains("urlopen("))
                && (low.contains("request.args")
                    || low.contains("request.form")
                    || low.contains("request.json")
                    || low.contains("request.values"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.ssrf-user-url",
                    "ssrf",
                    &["CWE-918"],
                    format!("Python user-controlled URL request SSRF risk (CWE-918) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("open(") || low.contains("path("))
                && (low.contains("request.args")
                    || low.contains("request.form")
                    || low.contains("request.files"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.path-traversal",
                    "path_traversal",
                    &["CWE-22"],
                    format!("Python request-controlled path traversal risk (CWE-22) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "JavaScript" | "TypeScript" => {
            if (low.contains("fetch(") || low.contains("axios.get(") || low.contains("axios.post("))
                && (low.contains("req.query") || low.contains("req.body") || low.contains("req.params"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.ssrf-user-url",
                    "ssrf",
                    &["CWE-918"],
                    format!("{lang} request-controlled URL fetch SSRF risk (CWE-918) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("readfile(") || low.contains("readfilesync("))
                && (low.contains("req.query") || low.contains("req.body") || low.contains("req.params"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.path-traversal",
                    "path_traversal",
                    &["CWE-22"],
                    format!("{lang} request-controlled file path traversal risk (CWE-22) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if has_standalone_call(low, "eval(") || low.contains("new function(") {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.eval",
                    "code_injection",
                    &["CWE-95"],
                    format!("{lang} dynamic eval/Function execution (CWE-95) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if let Some(value) = &facts.unsafe_html {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.inner-html",
                    "cross_site_scripting",
                    &["CWE-79"],
                    format!("{lang} unescaped value in innerHTML/outerHTML: `{value}` (CWE-79) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Go" => {
            if (low.contains("http.get(") || low.contains("http.post("))
                && (low.contains("r.url.query()") || low.contains("r.formvalue("))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.ssrf-user-url",
                    "ssrf",
                    &["CWE-918"],
                    format!("Go request-controlled URL fetch SSRF risk (CWE-918) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("os.readfile(") || low.contains("ioutil.readfile("))
                && (low.contains("r.url.query()") || low.contains("r.formvalue("))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.path-traversal",
                    "path_traversal",
                    &["CWE-22"],
                    format!("Go request-controlled file path traversal risk (CWE-22) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }

    out
}

/// Scans a single source or configuration file deterministically with Pure-Rust
/// Secrets, IaC/CI, and Core SAST CWE rules.
#[must_use]
pub fn scan_file_deterministic(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    content: &str,
) -> Vec<RuleFinding> {
    scan_file_with_outcome(repo_id, commit_sha, rel_path, content).findings
}

/// Scans one file and also reports accepted findings and whether the per-file limit was reached.
#[must_use]
pub fn scan_file_with_outcome(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    content: &str,
) -> FileScanOutcome {
    if is_skippable_scan_path(rel_path) {
        return FileScanOutcome::default();
    }
    let lang = detect_language(rel_path);
    let mut findings: Vec<RuleFinding> = Vec::new();

    let lines: Vec<&str> = content.lines().collect();
    let flow = FileFlow::new(lang, content);
    let mut truncated = false;
    let mut in_cfg_test_pending = false;
    let mut cfg_test_brace_depth: usize = 0;

    for (idx, raw_line) in lines.iter().enumerate() {
        if findings.len() >= MAX_FINDINGS_PER_FILE {
            truncated = true;
            break;
        }
        let line_no = (idx + 1) as i64;
        let trimmed = raw_line.trim();

        // Scope-accurate Rust `#[cfg(test)]` skipping via brace-depth tracking so mid-file
        // test helpers never shadow production code below them.
        if lang == "Rust" {
            if cfg_test_brace_depth > 0 {
                for ch in trimmed.chars() {
                    if ch == '{' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_add(1);
                    } else if ch == '}' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_sub(1);
                    }
                }
                continue;
            }
            if in_cfg_test_pending {
                let mut opened = false;
                for ch in trimmed.chars() {
                    if ch == '{' {
                        opened = true;
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_add(1);
                    } else if ch == '}' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_sub(1);
                    }
                }
                if opened || trimmed.ends_with(';') {
                    in_cfg_test_pending = false;
                }
                continue;
            }
            if trimmed.starts_with("#[cfg(test)]") {
                let mut opened = false;
                for ch in trimmed.chars() {
                    if ch == '{' {
                        opened = true;
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_add(1);
                    } else if ch == '}' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_sub(1);
                    }
                }
                if !opened && !trimmed.ends_with(';') {
                    in_cfg_test_pending = true;
                }
                continue;
            }
        }

        if is_comment_line(trimmed, lang) {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();

        if let Some(sec) = scan_secrets_line(repo_id, commit_sha, rel_path, line_no, trimmed, &low)
            .filter(|f| f.rule_id != "fdai.secret.private-key-pem" || has_pem_body(trimmed, &lines[idx + 1..]))
        {
            findings.push(sec);
        }
        for iac in scan_iac_line_all(repo_id, commit_sha, rel_path, lang, line_no, trimmed, &low) {
            if findings.len() < MAX_FINDINGS_PER_FILE {
                findings.push(iac);
            }
        }
        let line_start = raw_line.as_ptr() as usize - content.as_ptr() as usize;
        let facts = flow.facts((line_start, line_start + raw_line.len()));
        for sast in scan_sast_line_all(
            repo_id,
            commit_sha,
            rel_path,
            lang,
            line_no,
            trimmed,
            &low,
            &facts,
        ) {
            if findings.len() < MAX_FINDINGS_PER_FILE {
                findings.push(sast);
            }
        }
    }

    let (suppressed, findings) = findings.into_iter().partition(|f| is_accepted(f, &lines));
    FileScanOutcome { findings, suppressed, truncated }
}

pub(super) fn sanitize_sarif_uri(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SARIF_URI_LEN
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
    {
        return Err("empty_or_invalid_path");
    }
    let low_raw = trimmed.to_ascii_lowercase();
    if low_raw.contains("%2e")
        || low_raw.contains("%25")
        || low_raw.contains("%2f")
        || low_raw.contains("%5c")
        || low_raw.contains("%00")
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err("unsafe_encoded_or_smuggled_path");
    }
    let stripped = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("file://"))
        .unwrap_or(trimmed);
    let norm = stripped.replace('\\', "/");
    let clean = norm.trim_start_matches("./");
    if clean.is_empty()
        || clean.len() > MAX_SARIF_URI_LEN
        || clean.starts_with('/')
        || clean.contains("..")
        || clean.contains(':')
    {
        return Err("unsafe_path_traversal");
    }
    for seg in clean.split('/') {
        if seg == ".." || seg == "." {
            return Err("unsafe_path_segment");
        }
    }
    Ok(clean.to_string())
}

pub(super) fn severity_rank(sev: &str) -> u8 {
    match sev.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" | "info" => 3,
        _ => 4,
    }
}

/// How the names of published vulnerabilities start. A notice of a distribution (DSA, DLA, USN) is left out on
/// purpose: it only repeats the vulnerabilities that an update fixes, and those have names of their own.
pub const VULNERABILITY_ID_STARTS: [&str; 7] = ["CVE-", "GHSA-", "RUSTSEC-", "GO-", "PYSEC-", "MAL-", "OSV-"];

/// Whether a name is the name of a published vulnerability.
#[must_use]
pub fn is_vulnerability_id(id: &str) -> bool {
    VULNERABILITY_ID_STARTS.iter().any(|start| id.get(..start.len()).is_some_and(|head| head.eq_ignore_ascii_case(start)))
}

/// The severity word that CVSS gives a score. A score of 0 or an impossible one has none.
pub fn severity_of_cvss(score: f64) -> Option<&'static str> {
    match score {
        s if !(s > 0.0 && s <= 10.0) => None,
        s if s >= 9.0 => Some("critical"),
        s if s >= 7.0 => Some("high"),
        s if s >= 4.0 => Some("medium"),
        _ => Some("low"),
    }
}

pub(super) fn map_sarif_severity(level: &str, security_severity: Option<f64>) -> &'static str {
    if let Some(word) = security_severity.and_then(severity_of_cvss) {
        return word;
    }
    match level.trim().to_ascii_lowercase().as_str() {
        "error" => "high",
        "warning" => "medium",
        "note" | "none" => "low",
        _ => "medium",
    }
}

pub(super) fn extract_cwe_from_tags(tags: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        if let Some(s) = tag.as_str() {
            let up = s.to_ascii_uppercase();
            if let Some(pos) = up.find("CWE-") {
                let digits: String = up
                    .get(pos + 4..)
                    .unwrap_or("")
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    let norm = format!("CWE-{}", digits.trim_start_matches('0'));
                    if norm != "CWE-" && !out.contains(&norm) {
                        out.push(norm);
                    }
                }
            }
        }
    }
    out
}

pub(super) fn classify_weakness_from_cwe_or_rule(cwe_ids: &[String], rule_id: &str) -> String {
    for cwe in cwe_ids {
        match cwe.as_str() {
            "CWE-89" => return String::from("sql_injection"),
            "CWE-78" | "CWE-77" => return String::from("command_injection"),
            "CWE-79" => return String::from("cross_site_scripting"),
            "CWE-22" => return String::from("path_traversal"),
            "CWE-95" | "CWE-94" => return String::from("code_injection"),
            "CWE-295" => return String::from("improper_certificate_validation"),
            "CWE-502" => return String::from("unsafe_deserialization"),
            "CWE-798" => return String::from("hardcoded-secret"),
            "CWE-327" | "CWE-328" => return String::from("weak_cryptography"),
            "CWE-918" => return String::from("ssrf"),
            _ => {}
        }
    }
    let r = rule_id.to_ascii_lowercase();
    if r.contains("sql") {
        String::from("sql_injection")
    } else if r.contains("xss") || r.contains("inner-html") {
        String::from("cross_site_scripting")
    } else if r.contains("command") || r.contains("exec") || r.contains("shell") {
        String::from("command_injection")
    } else if r.contains("secret") || r.contains("token") || r.contains("key") {
        String::from("hardcoded-secret")
    } else if r.contains("tls") || r.contains("cert") {
        String::from("improper_certificate_validation")
    } else if r.contains("path") || r.contains("traversal") {
        String::from("path_traversal")
    } else if r.contains("deserial") || r.contains("pickle") {
        String::from("unsafe_deserialization")
    } else {
        String::from("sast_finding")
    }
}

/// Parses a SARIF 2.1.0 JSON payload (for example, external CodeQL, GitHub Actions, Semgrep,
/// Gitleaks, or Trivy reports) into normalized bounded `RuleFinding` records without executing
/// any third-party scanner binary.
pub fn parse_sarif_2_1_0(
    sarif_json: &str,
    repo_id: &str,
    commit_sha: &str,
    max_results: usize,
) -> Result<SarifImportSummary, String> {
    if !max_json_nesting_depth(sarif_json, HARD_MAX_JSON_NESTING_DEPTH) {
        return Err(String::from("invalid_sarif_json_nesting_too_deep"));
    }
    let doc: Value =
        serde_json::from_str(sarif_json).map_err(|_| String::from("invalid_sarif_json"))?;
    let version = doc
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if !version.starts_with("2.1") {
        return Err(String::from("unsupported_sarif_version_expected_2_1_0"));
    }
    let runs = doc
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing_sarif_runs"))?;
    if runs.is_empty() {
        return Err(String::from("empty_sarif_runs"));
    }
    if runs.len() > HARD_MAX_SARIF_RUNS {
        return Err(String::from("invalid_sarif_too_many_runs"));
    }

    let cap = max_results.clamp(1, HARD_MAX_SARIF_RESULTS);
    let mut primary_tool = String::new();
    let mut total_raw_results: usize = 0;
    let mut rejected_count: usize = 0;
    let mut findings: Vec<RuleFinding> = Vec::new();
    let (mut hot_summary, mut causal_chokepoints, mut security_ontology) = (None, None, None);

    for run in runs.iter().take(HARD_MAX_SARIF_RUNS) {
        let driver = run.pointer("/tool/driver");
        let raw_tool_name = driver
            .and_then(|d| d.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("External-SARIF");
        let tool_name = sanitize_sarif_tool_name(raw_tool_name);
        if primary_tool.is_empty() {
            primary_tool = tool_name.clone();
        }

        // Index rule metadata (tags/CWE, security-severity, default level, shortDescription).
        let mut rule_meta: BTreeMap<String, (Vec<String>, Option<f64>, String, String)> =
            BTreeMap::new();
        if let Some(rules) = driver
            .and_then(|d| d.get("rules"))
            .and_then(Value::as_array)
        {
            for r in rules.iter().take(HARD_MAX_SARIF_RULES_PER_RUN) {
                let rid = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
                if rid.is_empty() {
                    continue;
                }
                let tags = r
                    .pointer("/properties/tags")
                    .and_then(Value::as_array)
                    .map(|arr| extract_cwe_from_tags(arr))
                    .unwrap_or_default();
                let sec_sev = r
                    .pointer("/properties/security-severity")
                    .and_then(|v| {
                        v.as_f64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                    });
                let def_lvl = r
                    .pointer("/defaultConfiguration/level")
                    .and_then(Value::as_str)
                    .unwrap_or("warning")
                    .to_string();
                let short_desc = r
                    .pointer("/shortDescription/text")
                    .and_then(Value::as_str)
                    .or_else(|| r.get("name").and_then(Value::as_str))
                    .unwrap_or(rid)
                    .to_string();
                rule_meta.insert(rid.to_string(), (tags, sec_sev, def_lvl, short_desc));
            }
        }

        if let Some(ip) = run.pointer("/invocations/0/properties") {
            if hot_summary.is_none() { hot_summary = ip.get("hotSummary").filter(|v| !v.is_null()).cloned(); }
            if causal_chokepoints.is_none() { causal_chokepoints = ip.get("causalChokepoints").filter(|v| !v.is_null()).cloned(); }
            if security_ontology.is_none() { security_ontology = ip.get("securityOntology").filter(|v| !v.is_null()).cloned(); }
        }
        let Some(results) = run.get("results").and_then(Value::as_array) else {
            continue;
        };
        for res in results {
            total_raw_results += 1;
            if findings.len() >= cap {
                rejected_count += 1;
                continue;
            }
            let rule_id = res
                .get("ruleId")
                .and_then(Value::as_str)
                .unwrap_or("sarif.rule")
                .trim()
                .to_string();
            let raw_uri = res
                .pointer("/locations/0/physicalLocation/artifactLocation/uri")
                .and_then(Value::as_str)
                .unwrap_or("");
            let file_path = match sanitize_sarif_uri(raw_uri) {
                Ok(p) => p,
                Err(_) => {
                    rejected_count += 1;
                    continue;
                }
            };
            let start_line = res
                .pointer("/locations/0/physicalLocation/region/startLine")
                .and_then(Value::as_i64)
                .unwrap_or(1)
                .max(1);
            let meta = rule_meta.get(&rule_id);
            let mut cwe_ids = meta.map(|m| m.0.clone()).unwrap_or_default();
            if let Some(res_tags) = res.pointer("/properties/tags").and_then(Value::as_array) {
                for cwe in extract_cwe_from_tags(res_tags) {
                    if !cwe_ids.contains(&cwe) {
                        cwe_ids.push(cwe);
                    }
                }
            }
            let res_sec_sev = res
                .pointer("/properties/security-severity")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                })
                .or_else(|| meta.and_then(|m| m.1));
            let level = res
                .get("level")
                .and_then(Value::as_str)
                .or_else(|| meta.map(|m| m.2.as_str()))
                .unwrap_or("warning");
            let explicit_sev = res
                .pointer("/properties/severity")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| matches!(s.as_str(), "critical" | "high" | "medium" | "low"));
            // A published vulnerability has a score, and its word must not say something else.
            let published = res.pointer("/properties/cvssScore").and_then(Value::as_f64);
            let severity = published
                .and_then(severity_of_cvss)
                .map(ToOwned::to_owned)
                .or(explicit_sev)
                .unwrap_or_else(|| map_sarif_severity(level, res_sec_sev).to_string());
            let msg = res
                .pointer("/message/text")
                .and_then(Value::as_str)
                .or_else(|| meta.map(|m| m.3.as_str()))
                .unwrap_or(&rule_id);
            let weakness_class = res
                .pointer("/properties/weaknessClass")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| classify_weakness_from_cwe_or_rule(&cwe_ids, &rule_id));
            let package_name = res
                .pointer("/properties/packageName")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let installed_version = res
                .pointer("/properties/installedVersion")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let fixed_version = res
                .pointer("/properties/fixedVersion")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let code_reachability = res
                .pointer("/properties/codeReachability")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let mut advisory_ids: Vec<String> = res
                .pointer("/properties/advisoryIds")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .take(8)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            if is_vulnerability_id(&rule_id)
                && !advisory_ids.contains(&rule_id)
            {
                advisory_ids.insert(0, rule_id.clone());
            }
            // For a package, the analyzer's other scores are only an estimate from the severity word.
            let published_only = tool_name.eq_ignore_ascii_case("fdai-sca");
            let cvss_tenths = res.pointer("/properties/cvssScore").and_then(Value::as_f64)
                .or_else(|| res.pointer("/properties/cvssV4/score").and_then(Value::as_f64).filter(|_| !published_only))
                .or(res_sec_sev.filter(|_| !published_only)).filter(|v| v.is_finite() && (0.0..=10.0).contains(v))
                .map(|v| (v * 10.0).round() as u16);
            let unmaintained = res.pointer("/properties/unmaintained").and_then(Value::as_bool).unwrap_or(false);
            let known_exploited = res.pointer("/properties/kevExploited").or_else(|| res.pointer("/properties/isKev")).or_else(|| res.pointer("/properties/knownExploited")).and_then(Value::as_bool).unwrap_or(false);
            let purl = res.pointer("/properties/purl").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(ToOwned::to_owned);
            let hot_monitor = res.pointer("/properties/hotMonitor").filter(|v| v.is_object()).cloned();
            let causal_scm = res.pointer("/properties/causalScm").filter(|v| v.is_object()).cloned();
            let epistemic_origin = String::from(if causal_scm.is_some() || hot_monitor.is_some() { "formal_ifds_scm" } else if tool_name.eq_ignore_ascii_case("fdai-sca") { "reachable_sca" } else { "external_sarif" });
            let lang = res
                .pointer("/properties/ecosystem")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| detect_language(&file_path).to_string());
            let pkg_for_fp = package_name.as_deref().unwrap_or("");
            // Another package moves the lines of a lock file. That must not make this finding a new
            // one, because the decision about it and the count of fixed findings hang on its identity.
            let place_for_fp = match installed_version.as_deref() {
                Some(version) if !pkg_for_fp.is_empty() => format!("version:{version}"),
                _ => start_line.to_string(),
            };
            let fp = deterministic_hex_digest(&[
                repo_id,
                &file_path,
                &rule_id,
                pkg_for_fp,
                &place_for_fp,
                &tool_name,
            ]);
            let snippet = res
                .pointer("/locations/0/physicalLocation/region/snippet/text")
                .and_then(Value::as_str)
                .map(truncate_snippet)
                .unwrap_or_default();

            let is_secret = canonical_weakness_class(&weakness_class) == "hardcoded_secret";
            let is_sca = canonical_weakness_class(&weakness_class) == "vulnerable_dependency"
                || tool_name.eq_ignore_ascii_case("fdai-sca");
            let safe_title = if is_secret {
                format!("[{tool_name}] Suspected hardcoded secret ({file_path}:{start_line})")
            } else {
                format!("[{tool_name}] {}", redact_secrets_in_text(&truncate_snippet(msg)))
            };
            let safe_snippet = if is_secret {
                String::from("[REDACTED: SARIF secret finding]")
            } else {
                redact_secrets_in_text(&snippet)
            };

            let mut flow_steps: Vec<FlowStep> = Vec::new();
            if let Some(tf_locs) = res
                .pointer("/codeFlows/0/threadFlows/0/locations")
                .and_then(Value::as_array)
            {
                let capped_len = tf_locs.len().min(16);
                for (step_idx, step) in tf_locs.iter().take(capped_len).enumerate() {
                    let loc = step.get("location").unwrap_or(step);
                    let raw_step_uri = loc
                        .pointer("/physicalLocation/artifactLocation/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let Ok(clean_step_path) = sanitize_sarif_uri(raw_step_uri) else {
                        continue;
                    };
                    let step_line = loc
                        .pointer("/physicalLocation/region/startLine")
                        .and_then(Value::as_i64)
                        .unwrap_or(1)
                        .max(1);
                    let raw_step_msg = loc
                        .pointer("/message/text")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let clean_step_msg = if is_secret {
                        String::from("[REDACTED: SARIF secret flow step]")
                    } else {
                        redact_secrets_in_text(&truncate_snippet(raw_step_msg))
                    };
                    let msg_low = raw_step_msg.to_ascii_lowercase();
                    let kind = if msg_low.starts_with("[source") || step_idx == 0 {
                        String::from("source")
                    } else if msg_low.starts_with("[sink") || step_idx + 1 == capped_len {
                        String::from("sink")
                    } else {
                        String::from("step")
                    };
                    flow_steps.push(FlowStep {
                        kind,
                        path: clean_step_path,
                        line: step_line,
                        message: clean_step_msg,
                    });
                }
            }

            findings.push(RuleFinding {
                issue_id: format!(
                    "{}-{}",
                    if is_sca { "CS-SCA" } else { "CS-SARIF" },
                    short_digest(&fp)
                ),
                fingerprint: fp,
                repo: repo_id.to_string(),
                commit_sha: commit_sha.to_string(),
                rule_id,
                weakness_class: canonical_weakness_class(&weakness_class),
                cwe_ids,
                title: safe_title,
                file_path,
                start_line,
                severity,
                confidence: String::from("reported"),
                language: lang,
                category: String::from(if is_sca { "sca" } else { "sarif_import" }),
                producers: vec![tool_name.clone()],
                active_secret: is_secret,
                requires_keyvault_rotation_hil: is_secret,
                snippet_preview: safe_snippet,
                flow_steps,
                package_name,
                installed_version,
                fixed_version,
                advisory_ids,
                cvss_tenths,
                unmaintained,
                code_reachability,
                known_exploited,
                purl,
                epistemic_origin,
                hot_monitor,
                causal_scm,
            });
        }
    }

    Ok(SarifImportSummary {
        tool_name: if primary_tool.is_empty() { String::from("External-SARIF") } else { primary_tool },
        sarif_version: version,
        total_raw_results,
        accepted_count: findings.len(),
        rejected_count,
        findings,
        hot_summary,
        causal_chokepoints,
        security_ontology,
    })
}

/// Merges findings from multiple independent scanners when they report the same
/// `(repo, file_path, start_line, weakness_class)`, preserving all distinct producers
/// and upgrading `confidence` from `"reported"` to `"corroborated"` when >= 2 producers agree.
#[must_use]
pub fn merge_and_corroborate_findings(findings: Vec<RuleFinding>) -> Vec<RuleFinding> {
    let mut order: Vec<String> = Vec::new();
    let mut by_key: BTreeMap<String, RuleFinding> = BTreeMap::new();

    for f in findings {
        let norm_wc = canonical_weakness_class(&f.weakness_class);
        let key = if !f.file_path.is_empty() && f.start_line > 0 && !norm_wc.is_empty() {
            if norm_wc == "vulnerable_dependency" {
                let adv = f
                    .advisory_ids
                    .first()
                    .map(String::as_str)
                    .unwrap_or(&f.rule_id)
                    .to_ascii_lowercase();
                let pkg = f
                    .package_name
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                format!(
                    "{}|{}|{}|{}|{}|{}",
                    f.repo.to_ascii_lowercase(),
                    f.file_path.replace('\\', "/"),
                    f.start_line,
                    norm_wc,
                    adv,
                    pkg
                )
            } else {
                format!(
                    "{}|{}|{}|{}",
                    f.repo.to_ascii_lowercase(),
                    f.file_path.replace('\\', "/"),
                    f.start_line,
                    norm_wc
                )
            }
        } else {
            f.fingerprint.clone()
        };

        if let Some(existing) = by_key.get_mut(&key) {
            for p in &f.producers {
                let exists = existing
                    .producers
                    .iter()
                    .any(|ep| ep.eq_ignore_ascii_case(p));
                if !exists {
                    existing.producers.push(p.clone());
                }
            }
            for cwe in &f.cwe_ids {
                if !existing.cwe_ids.contains(cwe) {
                    existing.cwe_ids.push(cwe.clone());
                }
            }
            if severity_rank(&f.severity) < severity_rank(&existing.severity) {
                existing.severity = f.severity;
            }
            if existing.producers.len() >= 2 && existing.confidence == "reported" {
                existing.confidence = String::from("corroborated");
            }
            if existing.snippet_preview.is_empty() && !f.snippet_preview.is_empty() {
                existing.snippet_preview = f.snippet_preview;
            }
            if f.flow_steps.len() > existing.flow_steps.len() {
                existing.flow_steps = f.flow_steps;
            }
            existing.active_secret = existing.active_secret || f.active_secret;
            existing.requires_keyvault_rotation_hil = existing.requires_keyvault_rotation_hil || f.requires_keyvault_rotation_hil;
            existing.known_exploited = existing.known_exploited || f.known_exploited;
            if existing.purl.is_none() { existing.purl = f.purl; }
            if existing.hot_monitor.is_none() { existing.hot_monitor = f.hot_monitor; }
            if existing.causal_scm.is_none() && f.causal_scm.is_some() { existing.causal_scm = f.causal_scm; existing.epistemic_origin = f.epistemic_origin; }
        } else {
            order.push(key.clone());
            by_key.insert(key, f);
        }
    }

    let mut merged: Vec<RuleFinding> = order
        .into_iter()
        .filter_map(|k| by_key.remove(&k))
        .collect();
    merged.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.file_path.cmp(&b.file_path))
            .then_with(|| a.start_line.cmp(&b.start_line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
    merged
}
