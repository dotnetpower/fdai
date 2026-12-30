// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-PII & secret-material outbound guard and Windows `.cmd`/`.bat` shim prompt sanitizer
//! for `fdaictl`'s optional Copilot CLI advisory bridge.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::net::Ipv6Addr;

/// Safe cross-platform CLI argv cap (well under Windows `CreateProcessW`'s 32,767-char ceiling).
pub const MAX_COPILOT_PROMPT_BYTES: usize = 24_000;
/// Conservative cap when launching `.cmd`/`.bat` shims via `cmd.exe` (8,191-char limit).
pub const MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES: usize = 7_000;

#[must_use]
pub fn is_windows_batch_shim_path(cli_path: &str) -> bool {
    let lower = cli_path.to_ascii_lowercase();
    lower.ends_with(".cmd") || lower.ends_with(".bat")
}

pub fn check_zero_pii_text(label: &str, text: &str) -> Result<(), String> {
    if contains_raw_email(text) {
        return Err(format!(
            "Zero-PII guard blocked Copilot call: raw email/UPN detected in {label}"
        ));
    }
    if contains_raw_ipv4(text) {
        return Err(format!(
            "Zero-PII guard blocked Copilot call: raw IPv4 address detected in {label}"
        ));
    }
    if contains_raw_ipv6(text) {
        return Err(format!(
            "Zero-PII guard blocked Copilot call: raw IPv6 address detected in {label}"
        ));
    }
    if let Some(kind) = detect_sensitive_secret_material(text) {
        return Err(format!(
            "Zero-PII guard blocked Copilot call: sensitive secret material ({kind}) detected in {label}"
        ));
    }
    Ok(())
}

pub(crate) fn contains_raw_email(s: &str) -> bool {
    for raw_tok in s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | ','
                    | ';'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '='
                    | '/'
                    | '\\'
                    | '|'
            )
    }) {
        let tok = raw_tok.trim_matches(|c: char| {
            matches!(c, '.' | ':' | '!' | '?' | ',' | ';' | ')' | ']' | '}' | '"' | '\'')
        });
        let tok = tok
            .strip_prefix("mailto:")
            .or_else(|| tok.strip_prefix("MAILTO:"))
            .unwrap_or(tok);
        if let Some((local, domain)) = tok.split_once('@') {
            if !local.is_empty()
                && domain.len() >= 3
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !domain.contains("..")
                && domain
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn contains_raw_ipv4(s: &str) -> bool {
    for tok in s.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let mut parts = tok.split('.');
        let (Some(a), Some(b), Some(c), Some(d), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        if [a, b, c, d]
            .iter()
            .all(|seg| !seg.is_empty() && seg.len() <= 3 && seg.parse::<u8>().is_ok())
        {
            return true;
        }
    }
    false
}

pub(crate) fn contains_raw_ipv6(s: &str) -> bool {
    for raw_tok in s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | ','
                    | ';'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '='
                    | '/'
                    | '\\'
                    | '|'
                    | '?'
                    | '!'
            )
    }) {
        let trimmed = raw_tok.trim_matches('.');
        let base = trimmed.split('%').next().unwrap_or(trimmed);
        // Strip single trailing punctuation colon (e.g., "addr: 2001:db8::1:") without eating "::".
        let cand = if base.ends_with(':') && !base.ends_with("::") {
            base.trim_end_matches(':')
        } else {
            base
        };
        if cand.len() < 3 || cand.matches(':').count() < 2 {
            continue;
        }
        // Ignore HH:MM:SS timestamps (3 numeric groups separated by single colons).
        let colon_cnt = cand.matches(':').count();
        if colon_cnt == 2 && !cand.contains("::") {
            let parts: Vec<&str> = cand.split(':').collect();
            if parts.len() == 3
                && parts
                    .iter()
                    .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
            {
                continue;
            }
        }
        if cand.parse::<Ipv6Addr>().is_ok() {
            return true;
        }
    }
    false
}

pub(crate) fn detect_sensitive_secret_material(s: &str) -> Option<&'static str> {
    let lower = s.to_ascii_lowercase();
    let pem_head = ["-----", "begin "].concat();
    let pem_tail = ["private ", "key-----"].concat();
    if lower.contains(&pem_head) && lower.contains(&pem_tail) {
        return Some("PEM private key");
    }
    for prefix in ["ghp_", "gho_", "ghs_", "ghu_", "github_pat_"] {
        if let Some(idx) = s.find(prefix) {
            let tail = &s[idx + prefix.len()..];
            let token_len = tail
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            if token_len >= 12 {
                return Some("GitHub access token");
            }
        }
    }
    if lower.contains("accountkey=") || lower.contains("sharedaccesskey=") {
        return Some("cloud connection string key");
    }
    if lower.contains("sig=") && (lower.contains("se=") || lower.contains("sv=")) {
        return Some("SAS signature URL");
    }
    if contains_bearer_token(s) {
        return Some("Bearer authorization token");
    }
    if contains_jwt_token(s) {
        return Some("JWT token");
    }
    None
}

fn contains_bearer_token(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("bearer ") {
        let after = rest[pos + 7..].trim_start();
        let tok_len = after
            .bytes()
            .take_while(|b| {
                b.is_ascii_alphanumeric() || matches!(*b, b'.' | b'-' | b'_' | b'+' | b'/' | b'=')
            })
            .count();
        if tok_len >= 20 {
            return true;
        }
        rest = &rest[pos + 7..];
    }
    false
}

fn contains_jwt_token(s: &str) -> bool {
    for raw_tok in s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | ',' | ';' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | '='
            )
    }) {
        if !raw_tok.starts_with("eyJ") {
            continue;
        }
        let mut parts = raw_tok.split('.');
        let (Some(h), Some(p), Some(sig), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if h.len() >= 10
            && p.len() >= 10
            && sig.len() >= 10
            && p.starts_with("eyJ")
            && [h, p, sig].iter().all(|seg| {
                seg.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
        {
            return true;
        }
    }
    false
}

/// Flatten newlines and neutralize `cmd.exe` batch metacharacters (`& | < > ^ % ! "`) before
/// invoking a Windows `.cmd` / `.bat` shim, eliminating batch argument injection and line truncation.
#[must_use]
pub fn sanitize_windows_cmd_shim_prompt(prompt: &str) -> String {
    let mut out = String::with_capacity(prompt.len().min(MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES));
    let mut prev_space = false;
    for ch in prompt.chars() {
        match ch {
            '\r' | '\n' | '\t' => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            }
            c if c.is_control() => {}
            '&' => {
                out.push_str(" and ");
                prev_space = true;
            }
            '|' => {
                out.push('/');
                prev_space = false;
            }
            '<' => {
                out.push('(');
                prev_space = false;
            }
            '>' => {
                out.push(')');
                prev_space = false;
            }
            '^' => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            }
            '%' => {
                out.push_str("pct");
                prev_space = false;
            }
            '!' => {
                out.push('.');
                prev_space = false;
            }
            '"' => {
                out.push('\'');
                prev_space = false;
            }
            ' ' => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            }
            other => {
                out.push(other);
                prev_space = false;
            }
        }
    }
    let mut trimmed = out.trim().to_string();
    if trimmed.len() > MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES {
        let mut end = MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES;
        while end > 0 && !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        trimmed.truncate(end);
    }
    trimmed
}
