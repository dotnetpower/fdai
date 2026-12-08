//! Pure-Rust RFC3339/ISO-8601 UTC millisecond parser, bounded 2-pass URL percent-decoder,
//! obfuscated IMDS IP detector, ASCII word-boundary matcher, Log Analytics table normalizer,
//! and SSRF base-URL allowlists.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::serde_json::Value;

use super::{AZURE_GRAPH_BASE_URL, AZURE_LOG_ANALYTICS_BASE_URL, MAX_MULTI_SURFACE_SIGNALS};

/// Fail-closed Microsoft Graph base URL allowlist (SSRF defense).
pub fn validate_graph_base_url(
    base_url: &str,
    allow_loopback_test: bool,
) -> Result<String, &'static str> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case(AZURE_GRAPH_BASE_URL) {
        return Ok(String::from(AZURE_GRAPH_BASE_URL));
    }
    if allow_loopback_test
        && (trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://[::1]:"))
    {
        return Ok(String::from(trimmed));
    }
    Err("Graph base URL rejected: only https://graph.microsoft.com is allowed")
}

/// Fail-closed Azure Log Analytics base URL allowlist (SSRF defense).
pub fn validate_log_analytics_base_url(
    base_url: &str,
    allow_loopback_test: bool,
) -> Result<String, &'static str> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case(AZURE_LOG_ANALYTICS_BASE_URL) {
        return Ok(String::from(AZURE_LOG_ANALYTICS_BASE_URL));
    }
    if allow_loopback_test
        && (trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://[::1]:"))
    {
        return Ok(String::from(trimmed));
    }
    Err("Log Analytics base URL rejected: only https://api.loganalytics.io is allowed")
}

/// Validates that a Microsoft Graph `@odata.nextLink` stays strictly inside the validated
/// `graph_base` origin without authority confusion (`@`, `//`), whitespace, or control characters.
#[must_use]
pub fn is_safe_graph_next_link(graph_base: &str, next_link: &str) -> bool {
    let trimmed = next_link.trim();
    if trimmed.is_empty()
        || trimmed.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix(graph_base) else {
        return false;
    };
    if !rest.starts_with('/') || rest.starts_with("//") {
        return false;
    }
    let path_only = rest.split(['?', '#']).next().unwrap_or("");
    !path_only.contains('@') && !path_only.contains('\\')
}

/// Validates a Log Analytics workspace ID (alphanumeric/hyphen GUID, 8..=64 chars).
#[must_use]
pub fn is_valid_log_analytics_workspace_id(ws_id: &str) -> bool {
    let s = ws_id.trim();
    (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Deterministic zero-dependency RFC3339 / ISO-8601 UTC timestamp parser returning Unix epoch ms.
/// Supports `YYYY-MM-DDTHH:MM:SS[.frac](Z|+HH:MM|-HH:MM)` emitted by Azure Log Analytics
/// (`TimeGenerated`) and Microsoft Graph (`createdDateTime`, `activityDateTime`, `detectedDateTime`).
#[must_use]
pub fn parse_iso8601_utc_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 19 || !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || !(b[10] == b'T' || b[10] == b't' || b[10] == b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let minute: i64 = s[14..16].parse().ok()?;
    let second: i64 = s[17..19].parse().ok()?;
    if !(1970..=2200).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }

    let mut rest = &s[19..];
    let mut millis: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        if frac_len == 0 {
            return None;
        }
        let frac = &after_dot[..frac_len];
        let mut scaled = [b'0'; 3];
        for (i, ch) in frac.bytes().take(3).enumerate() {
            scaled[i] = ch;
        }
        millis = std::str::from_utf8(&scaled).ok()?.parse::<i64>().ok()?;
        rest = &after_dot[frac_len..];
    }

    let tz_offset_secs: i64 = if rest.is_empty() || rest.eq_ignore_ascii_case("Z") {
        0
    } else if rest.len() == 6
        && (rest.starts_with('+') || rest.starts_with('-'))
        && rest.as_bytes()[3] == b':'
    {
        let sign = if rest.starts_with('-') { -1_i64 } else { 1_i64 };
        let oh: i64 = rest[1..3].parse().ok()?;
        let om: i64 = rest[4..6].parse().ok()?;
        if !(0..=23).contains(&oh) || !(0..=59).contains(&om) {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    } else {
        return None;
    };

    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_epoch = era * 146_097 + doe - 719_468;

    let total_secs = days_since_epoch
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second.min(59))?
        .checked_sub(tz_offset_secs)?;
    total_secs.checked_mul(1_000)?.checked_add(millis)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_url_single_pass(raw: &str, max_bytes: usize) -> String {
    let bytes = raw.as_bytes();
    let limit = bytes.len().min(max_bytes);
    let mut out = Vec::with_capacity(limit);
    let mut i = 0_usize;
    while i < limit {
        if bytes[i] == b'%' && i + 2 < limit {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                let decoded = (hi << 4) | lo;
                if decoded == 0 {
                    i += 3;
                    continue;
                }
                if decoded.is_ascii() {
                    out.push(decoded);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Bounded 2-pass URL percent-decoder defeating single/double URL-encoding and `%00` NUL-byte splitting.
#[must_use]
pub fn decode_url_bounded_2pass(raw: &str, max_bytes: usize) -> String {
    let pass1 = decode_url_single_pass(raw, max_bytes);
    decode_url_single_pass(&pass1, max_bytes)
}

/// Collapses SQL inline comments (`/*...*/`) and ASCII control/whitespace (`\t`, `\r`, `\n`) into
/// single spaces so payloads like `UNION/**/SELECT` or `UNION%09SELECT` cannot evade L7 rules.
#[must_use]
pub fn normalize_l7_evasion_payload(decoded_low: &str) -> String {
    let bytes = decoded_low.as_bytes();
    let mut out = String::with_capacity(decoded_low.len());
    let mut i = 0_usize;
    let mut prev_space = false;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            } else {
                i = bytes.len();
            }
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        let ch = bytes[i] as char;
        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            i += 1;
            continue;
        }
        if let Some(c) = decoded_low[i..].chars().next() {
            out.push(c);
            prev_space = false;
            i += c.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Detects Cloud IMDS (`169.254.169.254`) across standard, 2/3-octet shorthand (`169.254.43518`),
/// decimal, hex, octal, and IPv6-mapped forms.
#[must_use]
pub fn contains_obfuscated_imds_target(text_low: &str) -> bool {
    text_low.contains("169.254.169.254")
        || text_low.contains("169.254.43518")
        || text_low.contains("169.16689662")
        || text_low.contains("2852039166")
        || text_low.contains("0xa9fea9fe")
        || text_low.contains("0xa9.0xfe.0xa9.0xfe")
        || text_low.contains("0251.0376.0251.0376")
        || text_low.contains("::ffff:169.254.169.254")
        || text_low.contains("::ffff:a9fe:a9fe")
        || text_low.contains("metadata/identity")
        || text_low.contains("metadata/instance")
}

/// Strict ASCII alphanumeric token-boundary matcher preventing substring false positives.
#[must_use]
pub fn contains_ascii_token(haystack_low: &str, token_low: &str) -> bool {
    if token_low.is_empty() || haystack_low.len() < token_low.len() {
        return false;
    }
    let bytes = haystack_low.as_bytes();
    let n = token_low.len();
    let mut off = 0_usize;
    while let Some(pos) = haystack_low[off..].find(token_low) {
        let s = off + pos;
        let e = s + n;
        let prev_ok = s == 0 || !bytes[s - 1].is_ascii_alphanumeric();
        let next_ok = e == bytes.len() || !bytes[e].is_ascii_alphanumeric();
        if prev_ok && next_ok {
            return true;
        }
        off = s + 1;
    }
    false
}

/// Normalizes either Azure Log Analytics `tables[0].{columns,rows}` or flat JSON arrays.
#[must_use]
pub fn normalize_telemetry_rows(payload: &Value) -> Vec<Value> {
    if let Some(tables) = payload.get("tables").and_then(Value::as_array) {
        let mut out = Vec::new();
        for table in tables {
            let Some(cols) = table.get("columns").and_then(Value::as_array) else {
                continue;
            };
            let Some(rows) = table.get("rows").and_then(Value::as_array) else {
                continue;
            };
            let col_names: Vec<&str> = cols
                .iter()
                .map(|c| c.get("name").and_then(Value::as_str).unwrap_or(""))
                .collect();
            for row in rows {
                let Some(cells) = row.as_array() else {
                    continue;
                };
                let mut obj = fdai_http_runtime::serde_json::Map::new();
                for (col_name, cell) in col_names.iter().zip(cells.iter()) {
                    if !col_name.is_empty() {
                        obj.insert((*col_name).to_string(), cell.clone());
                    }
                }
                out.push(Value::Object(obj));
                if out.len() >= MAX_MULTI_SURFACE_SIGNALS {
                    return out;
                }
            }
        }
        return out;
    }

    for key in ["value", "data", "rows", "signInLogs", "auditLogs", "alerts", "events"] {
        if let Some(arr) = payload.get(key).and_then(Value::as_array) {
            return arr.iter().take(MAX_MULTI_SURFACE_SIGNALS).cloned().collect();
        }
    }
    if let Some(arr) = payload.as_array() {
        return arr.iter().take(MAX_MULTI_SURFACE_SIGNALS).cloned().collect();
    }
    Vec::new()
}

pub(super) fn str_field<'a>(row: &'a Value, keys: &[&str]) -> &'a str {
    for k in keys {
        if let Some(s) = row.get(*k).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    ""
}

pub(super) fn u64_field(row: &Value, keys: &[&str]) -> u64 {
    for k in keys {
        if let Some(v) = row.get(*k) {
            if let Some(n) = v.as_u64() {
                return n;
            }
            if let Some(n) = v.as_i64() {
                if n >= 0 {
                    return n as u64;
                }
            }
            if let Some(s) = v.as_str() {
                if let Ok(n) = s.trim().parse::<u64>() {
                    return n;
                }
            }
        }
    }
    0
}

pub(super) fn ts_ms_field(row: &Value, default_ts_ms: i64) -> i64 {
    for k in ["eventTimestampMs", "timestampMs", "timeGeneratedMs", "ts_ms"] {
        if let Some(n) = row.get(k).and_then(Value::as_i64) {
            if n > 0 {
                return n;
            }
        }
    }
    for k in [
        "TimeGenerated",
        "timeGenerated",
        "createdDateTime",
        "activityDateTime",
        "detectedDateTime",
        "eventTime",
        "Timestamp",
    ] {
        if let Some(s) = row.get(k).and_then(Value::as_str) {
            if let Some(ms) = parse_iso8601_utc_ms(s) {
                return ms;
            }
        }
    }
    default_ts_ms
}
