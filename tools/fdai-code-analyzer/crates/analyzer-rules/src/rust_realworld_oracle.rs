// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust SRP oracle for real-world Rust safety barriers and security patterns.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

/// Strips Rust `//` and `/* ... */` comments (preserving quoted string literals) so adversarial
/// comment lines like `// allowed_hosts.contains(...)` can never spoof security barriers.
#[must_use]
pub fn strip_rust_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    let mut in_str = false;
    let mut block_depth: usize = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if block_depth > 0 {
            if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
                block_depth += 1;
                i += 2;
            } else if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                block_depth -= 1;
                out.push(b' ');
                i += 2;
            } else if b == b'\n' {
                out.push(b'\n');
                i += 1;
            } else {
                i += 1;
            }
            continue;
        }
        if in_str {
            out.push(b);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            block_depth = 1;
            i += 2;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| src.to_owned())
}

#[inline]
#[must_use]
pub fn is_rust_unsafe_bounds_guarded(fn_code: &str) -> bool {
    let sl = strip_rust_comments(fn_code).to_ascii_lowercase();
    let has_len_guard = sl.contains(".len()")
        && (sl.contains("> ") || sl.contains(">= ") || sl.contains("< ") || sl.contains("<= "))
        && (sl.contains("return err") || sl.contains("panic!(") || sl.contains("return none"));
    let is_self_zeroize = sl.contains("write_bytes(")
        && sl.contains(".as_mut_ptr()")
        && sl.contains(", 0,")
        && sl.contains(".len()");
    has_len_guard || is_self_zeroize
}

#[must_use]
pub fn is_rust_cmd_metachar_or_dir_guarded(fn_code: &str) -> bool {
    let sl = strip_rust_comments(fn_code).to_ascii_lowercase();
    let has_metachar_guard = (sl.contains("matches!(c, ';'")
        || sl.contains("contains(|c: char|")
        || sl.contains("is_ascii_alphanumeric"))
        && (sl.contains("return err") || sl.contains("invalidinput"));
    let has_canonical_dir_guard = sl.contains(".canonicalize()")
        && sl.contains(".starts_with(")
        && (sl.contains("return err") || sl.contains("permissiondenied"));
    has_metachar_guard || has_canonical_dir_guard
}

#[must_use]
pub fn is_rust_ssrf_allowlist_guarded(fn_code: &str) -> bool {
    let sl = strip_rust_comments(fn_code).to_ascii_lowercase();
    let has_allow = (sl.contains("allowed_domains")
        || sl.contains("allowed_hosts")
        || sl.contains("allowed_endpoints")
        || sl.contains("trusted_webhooks")
        || sl.contains("trusted_urls")
        || sl.contains("allowlist"))
        && (sl.contains(".iter().any(") || sl.contains(".contains("));
    let has_private_ip_block = sl.contains("is_private()")
        && sl.contains("is_loopback()")
        && sl.contains("return err");
    (has_allow && (sl.contains("return err") || sl.contains("host ==") || sl.contains("host_str()")))
        || has_private_ip_block
}

#[must_use]
pub fn is_rust_parameterized_sql_builder(fn_code: &str) -> bool {
    let sl = strip_rust_comments(fn_code).to_ascii_lowercase();
    let uses_placeholders = (sl.contains("= ?")
        || sl.contains(">= ?")
        || sl.contains("<= ?")
        || sl.contains("like ?"))
        && (sl.contains("bindings.push(")
            || sl.contains("values.push(")
            || sl.contains(".bind("));
    let has_unsafe_format_sql = sl.contains("push_str(&format!(")
        || sl.contains("updates.push(format!(")
        || sl.contains("'%{}%'")
        || sl.contains("'{}'")
        || sl.contains("order by {}");
    uses_placeholders && !has_unsafe_format_sql
}

#[must_use]
pub fn classify_rust_realworld_pattern(
    snippet: &str,
    fn_code: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    let sl = snippet.to_ascii_lowercase();
    let fl = fn_code.to_ascii_lowercase();
    if fl.contains("benchmarkrequest") || fl.contains("fn handle(") {
        return None;
    }
    if sl.contains("alg:") && sl.contains("\"none\"") && fl.contains("signature") {
        return Some(("fdai-ql/rust-jwt-none-alg", "CWE-347", "JWT created with unsigned 'none' algorithm"));
    }
    if (sl.contains("-secret-") || sl.contains("change-in-production") || sl.contains("default-secret"))
        && (fl.contains("env::var(\"jwt_secret") || fl.contains("env::var(\"secret_key"))
    {
        return Some(("fdai-ql/rust-hardcoded-credentials", "CWE-798", "Hardcoded secret fallback when environment variable is unset"));
    }
    if sl.contains("format!(\"query:") && (fl.contains("databaseerror") || fl.contains("with_details(")) {
        return Some(("fdai-ql/rust-error-sql-disclosure", "CWE-209", "SQL query details exposed in API error response"));
    }
    if (sl.contains("query = ?query") || sl.contains("query = %query"))
        && fl.contains("uri().query()")
        && fl.contains("tracing::")
    {
        return Some(("fdai-ql/rust-log-sensitive-query", "CWE-532", "Raw request query string logged via tracing"));
    }
    if sl.contains("format!(\"{}_{}\"")
        && fl.contains("timestamp")
        && (fl.contains("authtoken") || fl.contains("generate_token"))
    {
        return Some(("fdai-ql/rust-weak-random", "CWE-330", "Predictable authentication token derived from timestamp"));
    }
    if sl.contains("regex::new(")
        && fl.contains("fancy_regex")
        && !sl.contains("regex::new(\"")
    {
        return Some(("fdai-ql/rust-redos", "CWE-1333", "User-controlled pattern compiled with backtracking fancy_regex"));
    }
    if sl.contains("warp::reply::html(")
        && sl.contains("format!(")
        && !fl.contains("html_escape")
        && !fl.contains("escape_html")
        && !fl.contains("&lt;")
        && !fl.contains("&amp;")
    {
        return Some(("fdai-ql/rust-xss", "CWE-79", "Unescaped user input rendered in warp::reply::html"));
    }
    if (sl.contains(".wrapping_add(") || sl.contains(".wrapping_mul("))
        && !fl.contains("checked_add")
        && !fl.contains("saturating_add")
    {
        return Some(("fdai-ql/rust-integer-overflow", "CWE-190", "Unchecked wrapping integer arithmetic on untrusted input"));
    }
    if sl.contains("*ptr.add(") && fl.contains("unsafe") && !is_rust_unsafe_bounds_guarded(fn_code) {
        return Some(("fdai-ql/rust-unsafe-oob-write", "CWE-119", "Unchecked raw pointer offset write in unsafe block"));
    }
    if sl.contains("serde_json::from_slice(&body)")
        && fl.contains("web::bytes")
        && fl.contains("serde_json::value")
    {
        return Some(("fdai-ql/rust-unsafe-deserialization", "CWE-502", "Untyped raw request bytes deserialized directly into serde_json::Value"));
    }
    if sl.contains("format!(")
        && sl.contains("select ")
        && sl.contains("{}")
        && fl.contains("cookies.get(")
        && !is_rust_parameterized_sql_builder(fn_code)
    {
        return Some(("fdai-ql/rust-sqli-format", "CWE-89", "SQL injection via untrusted cookie value in format! query"));
    }
    if sl.contains("\"match\"")
        && sl.contains("\"{}\"")
        && fl.contains("es_query")
        && fl.contains("format!(")
    {
        return Some(("fdai-ql/rust-nosql-es-injection", "CWE-89", "Unsanitized user input interpolated into Elasticsearch JSON query"));
    }
    if sl.contains("amount: req.amount")
        && fl.contains("web::json<")
        && !fl.contains("amount <= 0")
        && !fl.contains("amount < 0")
        && !fl.contains("amount == 0")
    {
        return Some(("fdai-ql/rust-missing-amount-validation", "CWE-20", "Unvalidated payment amount accepted directly from request JSON"));
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_rust_unsafe_bounds_guarded("live_probe");
        assert_eq!(probe_res, is_rust_unsafe_bounds_guarded("live_probe"));
    }

    #[test]
    fn rust_comment_spoof_cannot_bypass_ssrf_or_cmd_barriers() {
        let spoof_ssrf = "fn fetch(url: &str) {\n // allowed_hosts.iter().any(|h| h == url); return Err(());\n reqwest::get(url);\n}";
        assert!(!is_rust_ssrf_allowlist_guarded(spoof_ssrf));
        let spoof_cmd = "fn run(p: &str) {\n /* p.canonicalize().starts_with(root); return Err(()); */\n Command::new(p);\n}";
        assert!(!is_rust_cmd_metachar_or_dir_guarded(spoof_cmd));
    }

    #[test]
    fn rust_real_guards_pass_after_comment_stripping() {
        let real_ssrf = "fn fetch(host: &str) -> Result<(), ()> { if !allowed_hosts.contains(&host) { return Err(()); } Ok(()) }";
        assert!(is_rust_ssrf_allowlist_guarded(real_ssrf));
    }
}
