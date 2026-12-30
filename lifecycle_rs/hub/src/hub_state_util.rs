// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure Lifecycle Hub helpers: digests, RFC3339/semver parsing, strict JSON, and edition catalog math.

use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::hub_state::HubError;
use crate::hub_state_model::MaintenanceWindow;

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    fdai_contracts::digest::sha256_hex_raw(bytes)
}

#[must_use]
pub fn now_unix_secs() -> u64 {
    fdai_contracts::digest::now_unix_secs_or(1_700_000_000)
}

#[must_use]
pub fn format_unix_rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

#[must_use]
pub fn canonical_json_bytes(val: &Value) -> Vec<u8> {
    fdai_contracts::digest::canonical_json_bytes(val)
}

#[must_use]
pub fn is_valid_installation_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && b[0].is_ascii_lowercase()
        && b.iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

#[must_use]
pub fn parse_semver(s: &str) -> Option<(u64, u64, u64, String)> {
    let (core, pre) = match s.trim().split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (s.trim(), String::new()),
    };
    let mut parts = core.split('.');
    let maj = parts.next()?.parse::<u64>().ok()?;
    let min = parts.next()?.parse::<u64>().ok()?;
    let pat = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() { return None; }
    Some((maj, min, pat, pre))
}

#[must_use]
pub fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    match (parse_semver(a), parse_semver(b)) {
        (Some((a1, a2, a3, ap)), Some((b1, b2, b3, bp))) => {
            (a1, a2, a3).cmp(&(b1, b2, b3)).then_with(|| match (ap.is_empty(), bp.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => ap.cmp(&bp),
            })
        }
        _ => a.cmp(b),
    }
}

#[must_use]
pub fn semver_matches_range(version: &str, range: &str) -> bool {
    let trimmed = range.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return true;
    }
    let Some((v_maj, v_min, v_pat, _)) = parse_semver(version) else {
        return false;
    };
    for clause in trimmed.split(',').map(str::trim).filter(|c| !c.is_empty()) {
        let ok = if let Some(rest) = clause.strip_prefix(">=") {
            compare_semver(version, rest.trim()) != std::cmp::Ordering::Less
        } else if let Some(rest) = clause.strip_prefix("<=") {
            compare_semver(version, rest.trim()) != std::cmp::Ordering::Greater
        } else if let Some(rest) = clause.strip_prefix('>') {
            compare_semver(version, rest.trim()) == std::cmp::Ordering::Greater
        } else if let Some(rest) = clause.strip_prefix('<') {
            compare_semver(version, rest.trim()) == std::cmp::Ordering::Less
        } else if let Some(rest) = clause.strip_prefix('^') {
            parse_semver(rest.trim()).is_some_and(|(m, n, p, _)| {
                let ge = (v_maj, v_min, v_pat) >= (m, n, p);
                let lt = if m > 0 { v_maj == m } else if n > 0 { v_maj == 0 && v_min == n } else { v_maj == 0 && v_min == 0 && v_pat == p };
                ge && lt
            })
        } else if let Some(rest) = clause.strip_prefix('~') {
            parse_semver(rest.trim()).is_some_and(|(m, n, p, _)| v_maj == m && v_min == n && v_pat >= p)
        } else if let Some(rest) = clause.strip_prefix('=') {
            compare_semver(version, rest.trim()) == std::cmp::Ordering::Equal
        } else {
            compare_semver(version, clause) == std::cmp::Ordering::Equal
        };
        if !ok {
            return false;
        }
    }
    true
}

pub fn parse_strict_json_object(raw: &[u8]) -> Result<Map<String, Value>, HubError> {
    let text = std::str::from_utf8(raw).map_err(|_| HubError::unprocessable("invalid_json"))?;
    check_no_duplicate_json_keys(text)?;
    let parsed: Value = serde_json::from_str(text).map_err(|_| HubError::unprocessable("invalid_json"))?;
    match parsed {
        Value::Object(m) => Ok(m),
        _ => Err(HubError::unprocessable("invalid_json")),
    }
}

fn check_no_duplicate_json_keys(src: &str) -> Result<(), HubError> {
    let bytes = src.as_bytes();
    let mut idx = 0_usize;
    skip_ws(bytes, &mut idx);
    scan_json_val(bytes, &mut idx, 0)
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\r' | b'\n') { *i += 1; }
}

fn scan_json_str(b: &[u8], i: &mut usize) -> Result<String, HubError> {
    if *i >= b.len() || b[*i] != b'"' { return Err(HubError::unprocessable("invalid_json")); }
    let start = *i;
    *i += 1;
    while *i < b.len() {
        match b[*i] {
            b'\\' => { *i += 2; }
            b'"' => {
                *i += 1;
                let slice = std::str::from_utf8(&b[start..*i]).map_err(|_| HubError::unprocessable("invalid_json"))?;
                return serde_json::from_str::<String>(slice).map_err(|_| HubError::unprocessable("invalid_json"));
            }
            _ => { *i += 1; }
        }
    }
    Err(HubError::unprocessable("invalid_json"))
}

fn scan_json_val(b: &[u8], i: &mut usize, depth: usize) -> Result<(), HubError> {
    if depth > 64 { return Err(HubError::unprocessable("json_too_deep")); }
    skip_ws(b, i);
    if *i >= b.len() { return Err(HubError::unprocessable("invalid_json")); }
    match b[*i] {
        b'{' => {
            *i += 1;
            skip_ws(b, i);
            let mut seen = BTreeSet::new();
            if *i < b.len() && b[*i] == b'}' { *i += 1; return Ok(()); }
            loop {
                skip_ws(b, i);
                let key = scan_json_str(b, i)?;
                if !seen.insert(key) {
                    return Err(HubError::unprocessable("duplicate_json_key"));
                }
                skip_ws(b, i);
                if *i >= b.len() || b[*i] != b':' { return Err(HubError::unprocessable("invalid_json")); }
                *i += 1;
                scan_json_val(b, i, depth + 1)?;
                skip_ws(b, i);
                if *i < b.len() && b[*i] == b',' { *i += 1; continue; }
                if *i < b.len() && b[*i] == b'}' { *i += 1; return Ok(()); }
                return Err(HubError::unprocessable("invalid_json"));
            }
        }
        b'[' => {
            *i += 1;
            skip_ws(b, i);
            if *i < b.len() && b[*i] == b']' { *i += 1; return Ok(()); }
            loop {
                scan_json_val(b, i, depth + 1)?;
                skip_ws(b, i);
                if *i < b.len() && b[*i] == b',' { *i += 1; continue; }
                if *i < b.len() && b[*i] == b']' { *i += 1; return Ok(()); }
                return Err(HubError::unprocessable("invalid_json"));
            }
        }
        b'"' => { let _ = scan_json_str(b, i)?; Ok(()) }
        _ => {
            while *i < b.len() && !matches!(b[*i], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                *i += 1;
            }
            Ok(())
        }
    }
}

pub const ALLOWED_STENCIL_ENV_KEYS: &[&str] = &[
    "FDAI_STENCIL_EDITION",
    "FDAI_STENCIL_ID",
    "FDAI_STENCIL_ENABLED_PANELS",
    "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS",
];

/// Returns `true` when the canonical edition requires an Ed25519-signed full entitlement
/// (or explicit trial/watermark acknowledgement) beyond the free watermark-free Lite scope.
#[must_use]
pub fn edition_requires_entitlement(edition_id: &str) -> bool {
    let canonical = fdai_contracts::console_menu_catalog::normalize_edition_id(edition_id)
        .unwrap_or(edition_id.trim());
    canonical != fdai_contracts::console_menu_catalog::EDITION_LITE_ID
}

/// Builds the canonical runtime `FDAI_STENCIL_*` environment map for an approved edition.
/// Clears `FDAI_STENCIL_ENABLED_PANELS` to `""` so Console v1 resolves the full canonical
/// edition-track allowlist without intersecting stale narrower Lite/custom panel lists.
pub fn build_canonical_stencil_env(edition_id: &str) -> Result<BTreeMap<String, String>, HubError> {
    let canonical = fdai_contracts::console_menu_catalog::normalize_edition_id(edition_id)
        .ok_or_else(|| HubError::unprocessable("invalid_edition"))?;
    let mut env = BTreeMap::new();
    env.insert(String::from("FDAI_STENCIL_EDITION"), String::from(canonical));
    env.insert(String::from("FDAI_STENCIL_ID"), String::from(canonical));
    env.insert(String::from("FDAI_STENCIL_ENABLED_PANELS"), String::new());
    env.insert(String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1"));
    Ok(env)
}

/// Returns the canonical required workloads for an edition, aligned with Release Hub stencil presets.
#[must_use]
pub fn required_workloads_for_edition(edition_id: &str) -> Vec<&'static str> {
    let canon = fdai_contracts::console_menu_catalog::normalize_edition_id(edition_id)
        .unwrap_or(edition_id.trim());
    if let Some(tpl) = fdai_contracts::console_menu_catalog::find_edition_template(canon) {
        let mut out: Vec<&'static str> = vec!["console-v1"];
        for w in &tpl.workloads {
            let static_w = match w.as_str() {
                "core-control-plane" => "core-control-plane",
                "operator-service" => "operator-service",
                "isolated-executor" => "isolated-executor",
                "document-ingestion-api" => "document-ingestion-api",
                "document-processing-worker" => "document-processing-worker",
                _ => continue,
            };
            if !out.contains(&static_w) {
                out.push(static_w);
            }
        }
        return out;
    }
    match canon {
        fdai_contracts::console_menu_catalog::EDITION_LITE_ID => {
            vec!["core-control-plane", "operator-service", "console-v1"]
        }
        fdai_contracts::console_menu_catalog::EDITION_STANDARD_ID => vec![
            "core-control-plane",
            "operator-service",
            "console-v1",
            "isolated-executor",
        ],
        fdai_contracts::console_menu_catalog::EDITION_ENTERPRISE_ID => vec![
            "core-control-plane",
            "operator-service",
            "console-v1",
            "isolated-executor",
            "document-ingestion-api",
            "document-processing-worker",
        ],
        _ => vec!["core-control-plane", "operator-service", "console-v1"],
    }
}

/// Returns the canonical required scheduled jobs for an edition.
#[must_use]
pub fn required_jobs_for_edition(edition_id: &str) -> Vec<&'static str> {
    let canon = fdai_contracts::console_menu_catalog::normalize_edition_id(edition_id)
        .unwrap_or(edition_id.trim());
    match canon {
        fdai_contracts::console_menu_catalog::EDITION_LITE_ID => vec!["inventory", "analyzer"],
        fdai_contracts::console_menu_catalog::EDITION_STANDARD_ID => {
            vec!["inventory", "analyzer", "canary"]
        }
        fdai_contracts::console_menu_catalog::EDITION_ENTERPRISE_ID => {
            vec!["inventory", "analyzer", "canary", "cost-collector"]
        }
        fdai_contracts::console_menu_catalog::ROLE_FINOPS_COST_ID => {
            vec!["inventory", "analyzer", "cost-collector"]
        }
        _ => vec!["inventory", "analyzer"],
    }
}

/// Computes the deterministic panel, workload, and prerequisite diff between two canonical editions.
#[must_use]
pub fn compute_edition_diff(from_edition: Option<&str>, to_edition: &str) -> Value {
    let from_canon = from_edition
        .and_then(fdai_contracts::console_menu_catalog::normalize_edition_id)
        .unwrap_or(fdai_contracts::console_menu_catalog::EDITION_LITE_ID);
    let to_canon = fdai_contracts::console_menu_catalog::normalize_edition_id(to_edition)
        .unwrap_or(to_edition);
    let from_panels: BTreeSet<&str> = fdai_contracts::console_menu_catalog::panel_ids_for_edition(from_canon)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let to_panels: BTreeSet<&str> = fdai_contracts::console_menu_catalog::panel_ids_for_edition(to_canon)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let added: Vec<&str> = to_panels.difference(&from_panels).copied().collect();
    let removed: Vec<&str> = from_panels.difference(&to_panels).copied().collect();
    let required_workloads = required_workloads_for_edition(to_canon);
    let required_jobs = required_jobs_for_edition(to_canon);
    let requires_executor_identity = required_workloads.contains(&"isolated-executor");
    json!({
        "from_edition": from_canon,
        "to_edition": to_canon,
        "from_panel_count": from_panels.len(),
        "to_panel_count": to_panels.len(),
        "added_panels": added,
        "removed_panels": removed,
        "requires_entitlement": edition_requires_entitlement(to_canon),
        "managed_db_recommended": edition_requires_entitlement(to_canon),
        "required_workloads": required_workloads,
        "required_jobs": required_jobs,
        "requires_executor_identity": requires_executor_identity,
    })
}

pub(crate) fn encode_ed25519_spki_pem(pub_bytes: &[u8]) -> String {
    if pub_bytes.len() != 32 { return String::new(); }
    const SPKI_PREFIX: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];
    let mut der = Vec::with_capacity(44);
    der.extend_from_slice(&SPKI_PREFIX);
    der.extend_from_slice(pub_bytes);
    let b64 = B64.encode(&der);
    format!("-----BEGIN PUBLIC KEY-----\n{b64}\n-----END PUBLIC KEY-----\n")
}

#[must_use]
pub fn parse_rfc3339_to_unix(s: &str) -> Option<u64> {
    crate::hub_security_helpers::parse_rfc3339_strict(s)
}

#[must_use]
pub fn add_minutes_rfc3339(start: &str, mins: u32) -> String {
    match parse_rfc3339_to_unix(start) {
        Some(u) => format_unix_rfc3339(u.saturating_add(u64::from(mins) * 60)),
        None => start.to_string(),
    }
}

#[must_use]
pub fn detect_dev_channel_enabled_with(
    env_override: Option<&str>,
    integrity_key_env: Option<&str>,
    cwd: &Path,
) -> bool {
    if let Some(raw) = env_override.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.eq_ignore_ascii_case("1")
            || raw.eq_ignore_ascii_case("true")
            || raw.eq_ignore_ascii_case("yes")
            || raw.eq_ignore_ascii_case("on")
        {
            return true;
        }
        if raw.eq_ignore_ascii_case("0")
            || raw.eq_ignore_ascii_case("false")
            || raw.eq_ignore_ascii_case("no")
            || raw.eq_ignore_ascii_case("off")
        {
            return false;
        }
    }
    if let Some(key_path) = integrity_key_env.map(str::trim).filter(|s| !s.is_empty()) {
        return Path::new(key_path).is_file();
    }
    let mut cur = Some(cwd);
    for _ in 0..6 {
        let Some(dir) = cur else { break };
        if dir.join("secrets/integrity-signing-key.pem").is_file() {
            return true;
        }
        if dir.join(".git").exists() {
            break;
        }
        cur = dir.parent();
    }
    false
}

#[must_use]
pub fn detect_dev_channel_enabled() -> bool {
    let env_override = std::env::var("FDAI_LIFECYCLE_HUB_ALLOW_DEV_CHANNEL").ok();
    let key_env = std::env::var("FDAI_INTEGRITY_KEY").ok();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    detect_dev_channel_enabled_with(env_override.as_deref(), key_env.as_deref(), &cwd)
}

#[must_use]
pub fn compute_settings_digest(product: Option<&str>, windows: &[MaintenanceWindow], plan_dur: u32) -> String {
    let val = json!({"product": product, "windows": windows, "plan_duration_minutes": plan_dur});
    sha256_hex(&canonical_json_bytes(&val))
}

pub use crate::hub_security_helpers::detect_workstation_accounts;
