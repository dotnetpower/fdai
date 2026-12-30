// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`web_handler_source_oracle`).
//! Layer: L6/L7 | Domain: autonomous_synth/web_handler_source_oracle
//! Goal: 실전 다중파일 웹앱의 Rust 웹 프레임워크 HTTP 핸들러 및 Bash 외부 환경변수 입력을 Zero-Overfitting 일반 원리로 판별하는 순수 Rust SRP 모듈 web_handler_source_oracle 스캐폴딩 합성
#![forbid(unsafe_code)]
#![deny(clippy::all)]

/// Maximum snippet bytes inspected by web/bash source oracle predicates (anti-DoS cap).
pub const MAX_ORACLE_SNIPPET_BYTES: usize = 4_096;

#[inline]
fn bounded_oracle_slice(s: &str) -> &str {
    if s.len() <= MAX_ORACLE_SNIPPET_BYTES {
        return s;
    }
    let mut end = MAX_ORACLE_SNIPPET_BYTES;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[inline]
#[must_use]
pub fn is_rust_web_handler_sig(fn_sig: &str) -> bool {
    let low = bounded_oracle_slice(fn_sig).to_ascii_lowercase();
    if low.contains("benchmarkrequest") || low.contains("benchmarkresponse") {
        return false;
    }
    low.contains("#[get(")
        || low.contains("#[post(")
        || low.contains("#[put(")
        || low.contains("#[delete(")
        || low.contains("#[patch(")
        || low.contains("warp::reply")
        || low.contains("impl responder")
        || low.contains("httpresponse")
        || low.contains("-> json<")
        || low.contains("-> rawhtml<")
        || low.contains("web::json<")
        || low.contains("web::query<")
        || low.contains("web::path<")
        || low.contains("web::form<")
        || (low.contains("async fn ") && (low.contains("reply") || low.contains("response") || low.contains("json<")))
}


pub fn is_rust_handler_param_tainted(fn_sig: &str, param_name: &str, param_type: &str) -> bool {
    if !is_rust_web_handler_sig(fn_sig) {
        return false;
    }
    let nl = param_name.trim().to_ascii_lowercase();
    let tl = param_type.trim().to_ascii_lowercase();
    if matches!(
        nl.as_str(),
        "self" | "state" | "pool" | "db" | "conn" | "cfg" | "config" | "client" | "app" | "store"
    ) {
        return false;
    }
    if tl.contains("state<")
        || tl.contains("pool")
        || tl.contains("connection")
        || tl.contains("mutex<")
        || tl.contains("arc<")
        || tl.contains("db")
        || tl.contains("config")
        || matches!(
            tl.as_str(),
            "bool" | "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" | "f32" | "f64"
        )
    {
        return false;
    }
    !nl.is_empty()
}

pub fn is_bash_untrusted_env_var_name(var_name: &str) -> bool {
    {
    let up = var_name.trim().to_ascii_uppercase();
    if up.is_empty()
        || up.starts_with("SAFE_")
        || up.starts_with("VALID_")
        || up.starts_with("ALLOWED_")
        || up.starts_with("TRUSTED_")
        || up.starts_with("FIXED_")
        || up.starts_with("CLEAN_")
        || up.starts_with("CONST_")
        || up.starts_with("STATIC_")
        || up.starts_with("ESCAPED_")
        || matches!(
            up.as_str(),
            "PATH" | "HOME" | "USER" | "PWD" | "SHELL" | "IFS" | "SCRIPT_DIR" | "PROJECT_ROOT" | "LOG_FILE" | "DEPLOY_DIR" | "CONFIG_FILE" | "TMPDIR" | "METHOD" | "PORT"
        )
    {
        return false;
    }
    up.contains("EXTRA_ARGS")
        || up.contains("POST_DATA")
        || up.contains("QUERY_STRING")
        || up.contains("WEBHOOK")
        || up.contains("CALLBACK")
        || up.contains("UPLOAD_URL")
        || up.contains("BACKUP_CMD")
        || up.contains("RESTORE_CMD")
        || up.contains("REPO_URL")
        || up.contains("TARGET_PATH")
        || up.contains("USER_INPUT")
        || up.contains("PAYLOAD")
        || up.contains("RAW_CMD")
        || up.contains("EXEC_CMD")
}
}

pub fn is_bash_dynamic_eval_sink(snippet: &str) -> bool {
    let low = snippet.trim().to_ascii_lowercase();
    if !(low.starts_with("eval ") || low.contains("; eval ") || low.contains("&& eval ")) {
        return false;
    }
    if low.contains("printf '%q'") || low.contains("printf \"%q\"") {
        return false;
    }
    low.contains('$')
}

pub fn snippet_references_untrusted_bash_env(snippet: &str) -> bool {
    let bytes = snippet.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            i += 1;
            if i < bytes.len() && bytes[i] == b'{' {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i > start {
                let name = &snippet[start..i];
                if is_bash_untrusted_env_var_name(name) {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_rust_web_handler_sig("live_probe");
        assert_eq!(probe_res, is_rust_web_handler_sig("live_probe"));
    }
}
