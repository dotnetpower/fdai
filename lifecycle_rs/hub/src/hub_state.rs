//! Lifecycle Hub transactional state, Ed25519 plan signing, append-only plan events, and hash-chained audit.

use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::format_utc_rfc3339_now;

use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub const DEFAULT_RELEASE_HUB_ENDPOINT: &str = "http://127.0.0.1:8022";
pub const MAX_REPORT_BYTES: usize = 16 * 1024;
pub const MAX_ENROLLMENT_BYTES: usize = 64 * 1024;
pub const MAX_STATE_BYTES: usize = 64 * 1024;
pub const MAX_APPROVAL_BYTES: usize = 4 * 1024;
pub const MAX_CATALOG_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HubError {
    pub status: u16,
    pub code: String,
}

impl HubError {
    #[must_use]
    pub fn new(status: u16, code: impl Into<String>) -> Self {
        Self { status, code: code.into() }
    }
    #[must_use] pub fn not_found(code: impl Into<String>) -> Self { Self::new(404, code) }
    #[must_use] pub fn conflict(code: impl Into<String>) -> Self { Self::new(409, code) }
    #[must_use] pub fn unprocessable(code: impl Into<String>) -> Self { Self::new(422, code) }
    #[must_use] pub fn unavailable(code: impl Into<String>) -> Self { Self::new(503, code) }
}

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaintenanceWindow {
    pub start: String,
    pub duration_minutes: u32,
    pub timezone: String,
    pub allows_downtime: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntityRecord {
    pub entity_id: String,
    pub kind: String,
    pub managed: bool,
    pub ownership_gap: Option<String>,
    pub release_id: Option<String>,
    pub health: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SuppressionRecord {
    pub scope: String,
    pub starts_at: String,
    pub ends_at: String,
    pub origin: String,
    pub failed_plan_id: Option<String>,
    #[serde(default)]
    pub lifted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanEventRecord {
    pub kind: String,
    pub recorded_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CandidateCheckRecord {
    pub release_id: String,
    pub blocks: Vec<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvaluationRecord {
    pub outcome: String,
    pub target_release_id: Option<String>,
    pub plan_id: Option<String>,
    pub checks: Vec<CandidateCheckRecord>,
    pub evaluated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerifiedRollbackReadback {
    pub release_id: String,
    pub image_digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanReportRecord {
    pub plan_id: String,
    pub attempt: u64,
    pub outcome: String,
    pub reason_code: String,
    pub exact_plan_digest: Option<String>,
    pub summary: String,
    pub reported_at: String,
    pub received_at: String,
    #[serde(default)]
    pub authenticated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_readback: Option<VerifiedRollbackReadback>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stencil_rollback_readback: Option<Value>,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanRecord {
    pub plan_id: String,
    pub installation_id: String,
    pub sequence: u64,
    pub plan_type: String,
    pub target_release_id: String,
    #[serde(default)]
    pub target_release_digest: String,
    #[serde(default)]
    pub target_images: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_source_registry: Option<String>,
    #[serde(default)]
    pub target_schema_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_edition: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub target_stencil_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlement_carrier_handoff: Option<Value>,
    pub source_state_digest: String,
    pub configuration_digest: String,
    pub hub_key_id: String,
    pub entity_ids: Vec<String>,
    pub expires_at: String,
    pub exact_plan_digest: String,
    pub signature: String,
    pub events: Vec<PlanEventRecord>,
    pub evaluations: Vec<EvaluationRecord>,
    pub reports: Vec<PlanReportRecord>,
}

impl PlanRecord {
    /// A Plan is open if and only if it has NO `SUPERSEDED` event (append-only event invariant).
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.events.iter().any(|e| e.kind == "SUPERSEDED")
    }

    #[must_use]
    pub fn derived_status(&self) -> &'static str {
        if self.is_open() { "open" } else { "superseded" }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingEnrollmentRecord {
    pub installation_id: String,
    pub installation_key_id: String,
    #[serde(default)]
    pub installation_public_key_b64: Option<String>,
    pub requested_at: String,
    pub request_id: Option<String>,
    pub requested_by: Option<String>,
    pub requested_via: Option<String>,
    pub channel: String,
    pub version_range: String,
    pub region: String,
    pub allowed_regions: Vec<String>,
    pub entities: Vec<EntityRecord>,
    pub reported_at: String,
    pub schema_revision: u64,
    pub configuration_digest: String,
    #[serde(default)]
    pub console_url: Option<String>,
    #[serde(default)]
    pub current_edition: Option<String>,
    #[serde(default)]
    pub database_mode: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallationRecord {
    pub installation_id: String,
    pub enrollment: String,
    pub installation_key_id: String,
    #[serde(default)]
    pub installation_public_key_b64: Option<String>,
    pub channel: String,
    pub version_range: String,
    pub region: String,
    pub allowed_regions: Vec<String>,
    pub windows: Vec<MaintenanceWindow>,
    pub plan_duration_minutes: u32,
    #[serde(default)]
    pub upgrade_policy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_target_release: Option<String>,
    pub product: Option<String>,
    pub settings_digest: String,
    pub configuration_digest: String,
    pub reported_at: String,
    pub schema_revision: u64,
    pub current_release: Option<String>,
    pub health: Option<String>,
    pub entities: Vec<EntityRecord>,
    pub suppressions: Vec<SuppressionRecord>,
    pub last_evaluation: Option<EvaluationRecord>,
    pub plan_sequence: u64,
    #[serde(default)]
    pub console_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desired_edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_target_edition: Option<String>,
    #[serde(default)]
    pub allow_trial_watermark_upgrade: bool,
    #[serde(default)]
    pub override_maintenance_window: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desired_stencil_panels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlement_status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed_workloads: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditRecord {
    pub sequence: u64,
    pub recorded_at: String,
    pub action: String,
    pub installation_id: String,
    pub subject: String,
    pub previous_hash: String,
    pub record_hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LifecycleCommandRecord {
    pub command_id: String,
    pub installation_id: String,
    pub kind: String,
    pub actor: String,
    pub reason: String,
    pub scope: String,
    pub starts_at: String,
    pub expires_at: String,
    pub target_action_type: Option<String>,
    pub target_mode: Option<String>,
    pub target_autonomy: Option<String>,
    pub engage_kill_switch: bool,
    pub bypass_scopes: Vec<String>,
    pub override_count: u64,
    /// SHA-256 of the canonical request body (idempotent `command_id` replay detection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_digest: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DestructiveConfirmationRecord {
    pub installation_id: String,
    pub plan_id: String,
    pub exact_plan_digest: String,
    pub change_kind: String,
    pub title: String,
    pub summary: String,
    pub impact: String,
    pub replace_count: u64,
    pub delete_count: u64,
    pub affected_addresses: Vec<String>,
    pub foundation_ownership_verified: bool,
    pub within_local_envelope: bool,
    pub dry_run_succeeded: bool,
    pub status: String,
    pub created_at: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BundleImportRecord {
    pub bundle_id: String,
    pub extends_bundle_id: Option<String>,
    pub catalog_export_sha256: String,
    pub imported_at: String,
    pub operator: String,
    pub verification: Value,
    pub contents: Value,
    pub recall_sequence_end: u64,
    pub metadata_expiry_days: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AcceptedCatalogRelease {
    pub release_id: String,
    pub digest: String,
    pub source_commit: String,
    pub platform_tag: String,
    pub channels: Vec<String>,
    pub schema_target: Option<u64>,
    pub schema_range: Option<Value>,
    pub images: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_registry: Option<String>,
    pub recall_notices: Vec<Value>,
    #[serde(default)]
    pub recalled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CatalogTrustState {
    pub trusted_key_id: Option<String>,
    pub trusted_public_key_b64: Option<String>,
    pub approved_by: Option<String>,
    pub approved_at: Option<String>,
    pub root_version: u64,
    pub snapshot_version: u64,
    pub timestamp_version: u64,
    pub max_recall_sequence: u64,
    #[serde(default)]
    pub approved_revision: u64,
    #[serde(default)]
    pub approved_sha256: Option<String>,
    #[serde(default)]
    pub approval_reason: Option<String>,
    /// Anti-rollback floors ratcheted only from verified TUF metadata (W2-9).
    #[serde(default)]
    pub tuf_floors: crate::hub_catalog_tuf::TufFloors,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AcceptedCatalogState {
    pub revision: u64,
    pub sha256: String,
    pub expires_at: String,
    pub releases: Vec<AcceptedCatalogRelease>,
    pub channels: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseHubConnectionState {
    pub endpoint: String,
    pub configured_endpoint: Option<String>,
    pub revision: u64,
    pub source: String,
    pub editable: bool,
    pub requires_migration: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedLifecycleHubData {
    #[serde(default)]
    pub state_version: u64,
    pub installations: BTreeMap<String, InstallationRecord>,
    pub pending_enrollments: BTreeMap<String, PendingEnrollmentRecord>,
    pub plans: BTreeMap<String, PlanRecord>,
    pub audit_records: Vec<AuditRecord>,
    pub commands: Vec<LifecycleCommandRecord>,
    pub confirmations: Vec<DestructiveConfirmationRecord>,
    pub bundle_imports: Vec<BundleImportRecord>,
    pub release_connection: ReleaseHubConnectionState,
    pub catalog_trust: CatalogTrustState,
    pub accepted_catalog: Option<AcceptedCatalogState>,
    pub pending_candidate_export: Option<Value>,
    pub last_update_check: Option<Value>,
    pub update_events: Vec<Value>,
    pub local_channels: BTreeMap<String, Vec<String>>,
    pub configuration_keys: BTreeMap<String, Value>,
    pub configurations: BTreeMap<String, Value>,
    pub native_ownership: BTreeMap<String, Value>,
    pub stencil_states: BTreeMap<String, Value>,
    #[serde(default)]
    pub entitlement_handoffs: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub azure_direct_installations: BTreeMap<String, crate::hub_azure_update::AzureDirectInstallationRecord>,
}

impl PersistedLifecycleHubData {
    #[must_use]
    pub fn fresh(default_endpoint: String, source: String) -> Self {
        Self {
            state_version: 0,
            installations: BTreeMap::new(),
            pending_enrollments: BTreeMap::new(),
            plans: BTreeMap::new(),
            audit_records: Vec::new(),
            commands: Vec::new(),
            confirmations: Vec::new(),
            bundle_imports: Vec::new(),
            release_connection: ReleaseHubConnectionState {
                endpoint: default_endpoint,
                configured_endpoint: None,
                revision: 0,
                source,
                editable: true,
                requires_migration: false,
            },
            catalog_trust: CatalogTrustState::default(),
            accepted_catalog: None,
            pending_candidate_export: None,
            last_update_check: None,
            update_events: Vec::new(),
            local_channels: BTreeMap::new(),
            configuration_keys: BTreeMap::new(),
            configurations: BTreeMap::new(),
            native_ownership: BTreeMap::new(),
            stencil_states: BTreeMap::new(),
            entitlement_handoffs: BTreeMap::new(),
            azure_direct_installations: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveEntraSession {
    pub principal: String,
    pub display_name: String,
    pub tenant_id: String,
    pub auth_method: String,
    pub signed_in_at: String,
}

fn encode_ed25519_spki_pem(pub_bytes: &[u8]) -> String {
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

pub struct LifecycleHubState {
    pub state_path: Option<PathBuf>,
    pub pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
    pub pg_hydrated: AtomicBool,
    pg_write_tx: Mutex<Option<tokio::sync::mpsc::Sender<(u64, String)>>>,
    pg_writer_handle: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub poller_started: AtomicBool,
    pub audit_chain_intact: AtomicBool,
    pub remote_policy: fdai_http_runtime::HubRemotePolicy,
    pub authenticator: fdai_http_runtime::OperatorAuthenticator,
    pub op_semaphore: Arc<tokio::sync::Semaphore>,
    pub update_check_lock: tokio::sync::Mutex<()>,
    pub dev_channel_enabled: bool,
    pub hub_key_id: String,
    pub hub_public_key_b64: String,
    pub hub_public_key_pem: String,
    pub hub_public_key_bytes: Vec<u8>,
    keypair: Ed25519KeyPair,
    pub data: RwLock<PersistedLifecycleHubData>,
    pub entra_session: RwLock<Option<ActiveEntraSession>>,
    pub azure_update_runtime: RwLock<crate::hub_azure_update::AzureDirectUpdateRuntime>,
}

impl LifecycleHubState {
    #[must_use]
    pub fn allowed_channels(&self) -> Vec<&'static str> {
        if self.dev_channel_enabled {
            vec!["DEV", "RELEASE_CANDIDATE", "RELEASE"]
        } else {
            vec!["RELEASE_CANDIDATE", "RELEASE"]
        }
    }

    #[must_use]
    pub fn is_channel_allowed(&self, channel: &str) -> bool {
        self.dev_channel_enabled || !channel.eq_ignore_ascii_case("DEV")
    }

    #[must_use]
    pub fn open_from_env() -> Arc<Self> {
        let state_path = std::env::var("FDAI_LIFECYCLE_HUB_STATE_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(".fdai/lifecycle-hub-state.json")));
        let key_path = std::env::var("FDAI_LIFECYCLE_HUB_KEY_FILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(".fdai/lifecycle-hub-ed25519.pkcs8")));
        let (ep, src) = match std::env::var("FDAI_RELEASE_HUB_ENDPOINT") {
            Ok(v) if !v.trim().is_empty() => (v.trim().trim_end_matches('/').to_string(), String::from("environment")),
            _ => (String::from(DEFAULT_RELEASE_HUB_ENDPOINT), String::from("local-default")),
        };
        let pg_ledger = fdai_http_runtime::HubPgLedger::from_env("hub");
        let remote_policy = fdai_http_runtime::HubRemotePolicy::from_env("hub");
        let st = Self::open_with_config(state_path, key_path, ep, src, pg_ledger, remote_policy);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            if st.pg_ledger.is_some() {
                let st_bg = Arc::clone(&st);
                handle.spawn(async move {
                    st_bg.hydrate_from_pg_if_configured().await;
                });
            }
            let _ = crate::hub_routes::spawn_catalog_update_poller(Arc::clone(&st));
        }
        st
    }

    #[must_use]
    pub fn open_ephemeral(release_hub_endpoint: &str) -> Arc<Self> {
        Self::open_ephemeral_with_dev_channel(release_hub_endpoint, false)
    }

    #[must_use]
    pub fn open_ephemeral_with_dev_channel(
        release_hub_endpoint: &str,
        dev_channel_enabled: bool,
    ) -> Arc<Self> {
        Self::open_with_config_and_dev_channel(
            None,
            None,
            release_hub_endpoint.to_string(),
            String::from("local-default"),
            None,
            fdai_http_runtime::HubRemotePolicy::from_env("hub"),
            dev_channel_enabled,
        )
    }

    #[must_use]
    pub fn open_with_paths(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
    ) -> Arc<Self> {
        Self::open_with_config(
            state_path,
            key_path,
            default_endpoint,
            source,
            None,
            fdai_http_runtime::HubRemotePolicy::from_env("hub"),
        )
    }

    #[must_use]
    pub fn open_with_config(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
        pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
        remote_policy: fdai_http_runtime::HubRemotePolicy,
    ) -> Arc<Self> {
        Self::open_with_config_and_dev_channel(
            state_path,
            key_path,
            default_endpoint,
            source,
            pg_ledger,
            remote_policy,
            detect_dev_channel_enabled(),
        )
    }

    #[must_use]
    pub fn open_with_config_and_dev_channel(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
        pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
        remote_policy: fdai_http_runtime::HubRemotePolicy,
        dev_channel_enabled: bool,
    ) -> Arc<Self> {
        match Self::try_open_with_config_and_dev_channel(
            state_path,
            key_path,
            default_endpoint,
            source,
            pg_ledger,
            remote_policy,
            dev_channel_enabled,
        ) {
            Ok(st) => st,
            Err(err) => panic!("Lifecycle Hub failed closed during Ed25519 key initialization: {err}"),
        }
    }

    pub fn try_open_with_config_and_dev_channel(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
        pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
        remote_policy: fdai_http_runtime::HubRemotePolicy,
        dev_channel_enabled: bool,
    ) -> Result<Arc<Self>, String> {
        let keypair = load_or_generate_ed25519(key_path.as_deref())?;
        let pub_bytes = keypair.public_key().as_ref().to_vec();
        let hub_key_id = sha256_hex(&pub_bytes).chars().take(16).collect::<String>();
        let hub_public_key_b64 = B64.encode(&pub_bytes);
        let hub_public_key_pem = encode_ed25519_spki_pem(&pub_bytes);
        let data = match state_path.as_deref() {
            Some(p) => match fs::read(p) {
                Ok(b) => match serde_json::from_slice::<PersistedLifecycleHubData>(&b) {
                    Ok(loaded) => loaded,
                    Err(err) => {
                        let backup = p.with_extension(format!("json.corrupt.{}", now_unix_secs()));
                        if fs::rename(p, &backup).is_ok() {
                            #[cfg(unix)]
                            {
                                use std::os::unix::fs::PermissionsExt as _;
                                let _ = fs::set_permissions(&backup, fs::Permissions::from_mode(0o600));
                            }
                            eprintln!(
                                "WARN: Lifecycle Hub state JSON '{}' was corrupt ({err}); quarantined to '{}'.",
                                p.display(),
                                backup.display()
                            );
                        }
                        PersistedLifecycleHubData::fresh(default_endpoint, source)
                    }
                },
                Err(_) => PersistedLifecycleHubData::fresh(default_endpoint, source),
            },
            None => PersistedLifecycleHubData::fresh(default_endpoint, source),
        };
        let initial_chain_ok = Self::verify_audit_chain(&data.audit_records);
        let pg_hydrated = pg_ledger.is_none();
        let (pg_tx, pg_handle) = if let Some(ref pg) = pg_ledger {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let (tx, mut rx) = tokio::sync::mpsc::channel::<(u64, String)>(64);
                let pg_clone = pg.clone();
                let jh = handle.spawn(async move {
                    while let Some((rev, json_str)) = rx.recv().await {
                        if let Err(err) = pg_clone.save_state_json(rev, &json_str).await {
                            fdai_http_runtime::log_structured_hub_event(
                                "hub",
                                "error",
                                "pg_state_save_failed",
                                "pg-writer",
                                &err,
                            );
                        }
                    }
                });
                (Some(tx), Some(jh))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };
        let authenticator = fdai_http_runtime::OperatorAuthenticator::from_env()
            .unwrap_or_else(|_| fdai_http_runtime::OperatorAuthenticator::new(fdai_http_runtime::AuthMode::FailClosedUnconfigured));
        Ok(Arc::new(Self {
            state_path,
            pg_ledger,
            pg_hydrated: AtomicBool::new(pg_hydrated),
            pg_write_tx: Mutex::new(pg_tx),
            pg_writer_handle: Mutex::new(pg_handle),
            poller_started: AtomicBool::new(false),
            audit_chain_intact: AtomicBool::new(initial_chain_ok),
            remote_policy,
            authenticator,
            op_semaphore: Arc::new(tokio::sync::Semaphore::new(16)),
            update_check_lock: tokio::sync::Mutex::new(()),
            dev_channel_enabled,
            hub_key_id,
            hub_public_key_b64,
            hub_public_key_pem,
            hub_public_key_bytes: pub_bytes,
            keypair,
            data: RwLock::new(data),
            entra_session: RwLock::new(None),
            azure_update_runtime: RwLock::new(crate::hub_azure_update::AzureDirectUpdateRuntime::default()),
        }))
    }

    pub async fn hydrate_from_pg_if_configured(&self) {
        let Some(ref pg) = self.pg_ledger else {
            self.pg_hydrated.store(true, Ordering::Release);
            return;
        };
        match pg.load_state_json().await {
            Ok(Some(raw)) => match serde_json::from_str::<PersistedLifecycleHubData>(&raw) {
                Ok(loaded) => {
                    if let Ok(mut guard) = self.data.write() {
                        let newer = if loaded.state_version > 0 || guard.state_version > 0 {
                            loaded.state_version >= guard.state_version
                        } else {
                            loaded.audit_records.len() >= guard.audit_records.len()
                        };
                        if newer {
                            let chain_ok = Self::verify_audit_chain(&loaded.audit_records);
                            *guard = loaded;
                            self.audit_chain_intact.store(chain_ok, Ordering::Release);
                        }
                    }
                    self.pg_hydrated.store(true, Ordering::Release);
                }
                Err(err) => {
                    fdai_http_runtime::log_structured_hub_event(
                        "hub",
                        "error",
                        "pg_hydrate_decode_failed",
                        "pg-hydrate",
                        &err.to_string(),
                    );
                }
            },
            Ok(None) => {
                self.pg_hydrated.store(true, Ordering::Release);
            }
            Err(err) => {
                fdai_http_runtime::log_structured_hub_event(
                    "hub",
                    "error",
                    "pg_hydrate_failed",
                    "pg-hydrate",
                    &err,
                );
            }
        }
    }

    pub async fn drain_pg_writes(&self) {
        if let Ok(mut tx) = self.pg_write_tx.lock() {
            *tx = None;
        }
        let handle = self.pg_writer_handle.lock().ok().and_then(|mut h| h.take());
        if let Some(jh) = handle {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), jh).await;
        }
    }

    pub fn spawn_background_update_poller(st: Arc<Self>) {
        let _ = crate::hub_routes::spawn_catalog_update_poller(st);
    }

    #[must_use]
    pub fn sign_b64(&self, msg: &[u8]) -> String {
        B64.encode(self.keypair.sign(msg).as_ref())
    }

    /// Atomically apply a state transition on a cloned draft, persist it, and commit to memory
    /// only if both validation and persistence succeed (zero partial in-memory mutations).
    pub fn mutate_and_persist<T, F>(&self, f: F) -> Result<T, HubError>
    where
        F: FnOnce(&mut PersistedLifecycleHubData) -> Result<T, HubError>,
    {
        let mut guard = self
            .data
            .write()
            .map_err(|_| HubError::unavailable("storage_unavailable"))?;
        let mut draft = guard.clone();
        let out = f(&mut draft)?;
        draft.state_version = draft.state_version.saturating_add(1);
        self.persist(&draft)?;
        let chain_ok = if draft.audit_records.len() >= guard.audit_records.len()
            && self.audit_chain_intact.load(Ordering::Acquire)
        {
            true
        } else {
            Self::verify_audit_chain(&draft.audit_records)
        };
        *guard = draft;
        self.audit_chain_intact.store(chain_ok, Ordering::Release);
        Ok(out)
    }

    pub fn verify_ed25519_b64(pub_b64: &str, msg: &[u8], sig_b64: &str) -> bool {
        let (Ok(pk), Ok(sig)) = (B64.decode(pub_b64), B64.decode(sig_b64)) else {
            return false;
        };
        UnparsedPublicKey::new(&ED25519, &pk).verify(msg, &sig).is_ok()
    }

    pub fn persist(&self, data: &PersistedLifecycleHubData) -> Result<(), HubError> {
        if let Some(ref path) = self.state_path {
            let encoded = serde_json::to_vec_pretty(data)
                .map_err(|_| HubError::unavailable("storage_unavailable"))?;
            crate::hub_security_helpers::write_file_atomic_0600(path, &encoded, false)
                .map_err(|_| HubError::unavailable("storage_unavailable"))?;
        }
        if self.pg_ledger.is_some() {
            let rev = data.state_version.max(data.audit_records.len() as u64);
            if let Ok(json_str) = serde_json::to_string(data) {
                if let Ok(tx_guard) = self.pg_write_tx.lock() {
                    if let Some(ref tx) = *tx_guard {
                        if let Err(err) = tx.try_send((rev, json_str)) {
                            fdai_http_runtime::log_structured_hub_event(
                                "hub",
                                "error",
                                "pg_state_enqueue_failed",
                                "pg-writer",
                                &err.to_string(),
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub fn append_audit(
        data: &mut PersistedLifecycleHubData,
        action: &str,
        installation_id: &str,
        subject: &str,
    ) {
        let seq = data.audit_records.len() as u64 + 1;
        let prev = data
            .audit_records
            .last()
            .map_or_else(|| "0".repeat(64), |r| r.record_hash.clone());
        let now_s = format_utc_rfc3339_now();
        let material = format!("{seq}|{now_s}|{action}|{installation_id}|{subject}|{prev}");
        let rec_hash = sha256_hex(material.as_bytes());
        data.audit_records.push(AuditRecord {
            sequence: seq,
            recorded_at: now_s,
            action: action.to_string(),
            installation_id: installation_id.to_string(),
            subject: subject.to_string(),
            previous_hash: prev,
            record_hash: rec_hash,
        });
    }

    #[must_use]
    pub fn verify_audit_chain(records: &[AuditRecord]) -> bool {
        let mut expected_prev = "0".repeat(64);
        for (idx, r) in records.iter().enumerate() {
            if r.sequence != (idx as u64 + 1) || r.previous_hash != expected_prev {
                return false;
            }
            let mat = format!("{}|{}|{}|{}|{}|{}", r.sequence, r.recorded_at, r.action, r.installation_id, r.subject, r.previous_hash);
            if sha256_hex(mat.as_bytes()) != r.record_hash {
                return false;
            }
            expected_prev.clone_from(&r.record_hash);
        }
        true
    }

    #[must_use]
    pub fn current_actor(&self) -> String {
        self.entra_session
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.principal.clone()))
            .unwrap_or_else(|| String::from("local-operator"))
    }

    /// Supersede any open plans for an installation by appending a `SUPERSEDED` event (never mutating status).
    pub fn supersede_open_plans(data: &mut PersistedLifecycleHubData, installation_id: &str, now_s: &str) -> usize {
        let mut count = 0_usize;
        for plan in data.plans.values_mut() {
            if plan.installation_id == installation_id && plan.is_open() {
                plan.events.push(PlanEventRecord {
                    kind: String::from("SUPERSEDED"),
                    recorded_at: now_s.to_string(),
                });
                count += 1;
            }
        }
        count
    }

    /// Deterministically evaluate eligible releases and issue or withdraw plans for an installation.
    pub fn evaluate_and_plan_locked(
        &self,
        data: &mut PersistedLifecycleHubData,
        installation_id: &str,
    ) -> Result<EvaluationRecord, HubError> {
        let Some(inst) = data.installations.get(installation_id).cloned() else {
            return Err(HubError::not_found("unknown_installation"));
        };
        let now_u = now_unix_secs();
        let now_s = format_unix_rfc3339(now_u);
        let managed_ids: Vec<String> = inst.entities.iter().filter(|e| e.managed).map(|e| e.entity_id.clone()).collect();
        if managed_ids.is_empty() {
            Self::supersede_open_plans(data, installation_id, &now_s);
            let eval = EvaluationRecord {
                outcome: String::from("no-managed-entity"),
                target_release_id: None,
                plan_id: None,
                checks: Vec::new(),
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        }

        let active_suppression = inst.suppressions.iter().any(|s| !s.lifted && s.ends_at.as_str() > now_s.as_str());
        let window_open = inst.windows.is_empty()
            || inst.windows.iter().any(|w| {
                let end = add_minutes_rfc3339(&w.start, w.duration_minutes);
                w.start.as_str() <= now_s.as_str() && now_s.as_str() < end.as_str()
            });
        let policy = match inst.upgrade_policy.trim() {
            "manual" => "manual",
            "patch-only-auto" => "patch-only-auto",
            _ => "auto",
        };
        let mut checks = Vec::new();
        let mut chosen: Option<AcceptedCatalogRelease> = None;
        let mut waiting_gate_blocked = active_suppression;

        if let Some(ref cat) = data.accepted_catalog {
            let mut candidates: Vec<AcceptedCatalogRelease> = cat
                .releases
                .iter()
                .filter(|r| {
                    r.channels.iter().any(|c| c == &inst.channel)
                        || data.local_channels.get(&inst.channel).is_some_and(|ids| ids.contains(&r.release_id))
                })
                .cloned()
                .collect();
            candidates.sort_by(|a, b| compare_semver(&b.release_id, &a.release_id));
            for cand in candidates {
                let mut blocks = Vec::new();
                let explicitly_approved =
                    inst.approved_target_release.as_deref() == Some(cand.release_id.as_str());
                let already_running =
                    inst.current_release.as_deref() == Some(cand.release_id.as_str());
                if cand.recalled {
                    blocks.push(json!({"reason_code": "release_recalled", "details": [cand.release_id]}));
                }
                if !semver_matches_range(&cand.release_id, &inst.version_range) {
                    blocks.push(json!({"reason_code": "version_range_mismatch", "details": [format!("{} not in {}", cand.release_id, inst.version_range)]}));
                }
                if active_suppression {
                    blocks.push(json!({"reason_code": "suppression_active", "details": ["active suppression window"]}));
                }
                if !inst.allowed_regions.is_empty() && !inst.allowed_regions.contains(&inst.region) {
                    blocks.push(json!({"reason_code": "region_not_allowed", "details": [inst.region]}));
                }
                if let Some(target_schema) = cand.schema_target {
                    if target_schema < inst.schema_revision {
                        blocks.push(json!({"reason_code": "schema_downgrade_blocked", "details": [format!("{target_schema} < {}", inst.schema_revision)]}));
                    }
                }
                if !cand.images.iter().all(|img| {
                    img.get("image_digest")
                        .or_else(|| img.get("digest"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .is_some_and(crate::hub_catalog::is_valid_sha256_digest)
                }) {
                    blocks.push(json!({"reason_code": "invalid_image_digest", "details": [cand.release_id]}));
                }
                if !already_running && !explicitly_approved {
                    if !window_open {
                        waiting_gate_blocked = true;
                        blocks.push(json!({"reason_code": "outside_maintenance_window", "details": ["no configured maintenance window is currently open"]}));
                    }
                    if policy == "manual" {
                        waiting_gate_blocked = true;
                        blocks.push(json!({"reason_code": "operator_approval_required", "details": [format!("release {} requires explicit operator approval", cand.release_id)]}));
                    } else if policy == "patch-only-auto" {
                        if let Some(cur) = inst.current_release.as_deref() {
                            let same_track = match (parse_semver(cur), parse_semver(&cand.release_id)) {
                                (Some((cm, cn, _, _)), Some((tm, tn, _, _))) => cm == tm && cn == tn,
                                _ => false,
                            };
                            if !same_track {
                                waiting_gate_blocked = true;
                                blocks.push(json!({"reason_code": "minor_or_major_approval_required", "details": [format!("upgrade {cur} -> {} crosses major/minor boundary", cand.release_id)]}));
                            }
                        }
                    }
                }
                let ok = blocks.is_empty();
                checks.push(CandidateCheckRecord { release_id: cand.release_id.clone(), blocks });
                if ok && chosen.is_none() {
                    chosen = Some(cand);
                }
            }
        }

        let Some(target) = chosen else {
            if let Some(edition_eval) = self.evaluate_edition_upgrade_locked(
                data,
                installation_id,
                &inst,
                &managed_ids,
                active_suppression,
                window_open,
                now_u,
                &now_s,
                &mut checks,
            ) {
                return Ok(edition_eval);
            }
            if active_suppression {
                Self::supersede_open_plans(data, installation_id, &now_s);
            }
            let outcome = if waiting_gate_blocked { "waiting" } else { "no-eligible-release" };
            let eval = EvaluationRecord {
                outcome: String::from(outcome),
                target_release_id: None,
                plan_id: None,
                checks,
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        };

        if inst.current_release.as_deref() == Some(target.release_id.as_str()) {
            if let Some(edition_eval) = self.evaluate_edition_upgrade_locked(
                data,
                installation_id,
                &inst,
                &managed_ids,
                active_suppression,
                window_open,
                now_u,
                &now_s,
                &mut checks,
            ) {
                return Ok(edition_eval);
            }
            Self::supersede_open_plans(data, installation_id, &now_s);
            let eval = EvaluationRecord {
                outcome: String::from("up-to-date"),
                target_release_id: Some(target.release_id),
                plan_id: None,
                checks,
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        }

        if let Some(existing_open) = data.plans.values().find(|p| p.installation_id == installation_id && p.is_open() && p.plan_type == "upgrade" && p.target_release_id == target.release_id) {
            let eval = EvaluationRecord {
                outcome: String::from("unchanged"),
                target_release_id: Some(target.release_id),
                plan_id: Some(existing_open.plan_id.clone()),
                checks,
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        }

        Self::supersede_open_plans(data, installation_id, &now_s);
        let next_seq = inst.plan_sequence + 1;
        let plan_id = format!("plan-{installation_id}-{next_seq}");
        let expires_at = format_unix_rfc3339(now_u.saturating_add(u64::from(inst.plan_duration_minutes.max(15)) * 60));
        let source_state_digest = sha256_hex(format!("{installation_id}|{}|{}", inst.reported_at, inst.schema_revision).as_bytes());
        let mut target_images = BTreeMap::new();
        for img in &target.images {
            if let (Some(comp), Some(dg)) = (
                img.get("component").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()),
                img.get("image_digest")
                    .or_else(|| img.get("digest"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| crate::hub_catalog::is_valid_sha256_digest(s)),
            ) {
                target_images.insert(comp.to_string(), dg.to_string());
            }
        }
        let target_release_digest = target.digest.clone();
        let target_schema_revision = target.schema_target;
        let target_source_registry = target.source_registry.clone();
        let mut plan_payload = json!({
            "plan_id": plan_id,
            "installation_id": installation_id,
            "sequence": next_seq,
            "plan_type": "upgrade",
            "target_release_id": target.release_id,
            "target_release_digest": target_release_digest,
            "target_images": target_images,
            "target_schema_revision": target_schema_revision,
            "source_state_digest": source_state_digest,
            "configuration_digest": inst.configuration_digest,
            "hub_key_id": self.hub_key_id,
            "entity_ids": managed_ids,
            "expires_at": expires_at,
        });
        if let (Some(ref src_reg), Some(obj)) = (&target_source_registry, plan_payload.as_object_mut()) {
            obj.insert(String::from("target_source_registry"), Value::String(src_reg.clone()));
        }
        let canonical = canonical_json_bytes(&plan_payload);
        let exact_plan_digest = sha256_hex(&canonical);
        let sig = self.sign_b64(&canonical);
        let eval = EvaluationRecord {
            outcome: String::from("issued"),
            target_release_id: Some(target.release_id.clone()),
            plan_id: Some(plan_id.clone()),
            checks,
            evaluated_at: now_s.clone(),
        };
        let plan = PlanRecord {
            plan_id: plan_id.clone(),
            installation_id: installation_id.to_string(),
            sequence: next_seq,
            plan_type: String::from("upgrade"),
            target_release_id: target.release_id,
            target_release_digest,
            target_images,
            target_source_registry,
            target_schema_revision,
            target_edition: None,
            target_stencil_env: BTreeMap::new(),
            entitlement_carrier_handoff: None,
            source_state_digest,
            configuration_digest: inst.configuration_digest,
            hub_key_id: self.hub_key_id.clone(),
            entity_ids: managed_ids,
            expires_at,
            exact_plan_digest,
            signature: sig,
            events: vec![PlanEventRecord { kind: String::from("ISSUED"), recorded_at: now_s }],
            evaluations: vec![eval.clone()],
            reports: Vec::new(),
        };
        data.plans.insert(plan_id.clone(), plan);
        if let Some(slot) = data.installations.get_mut(installation_id) {
            slot.plan_sequence = next_seq;
            slot.last_evaluation = Some(eval.clone());
        }
        Self::append_audit(data, "plan_issued", installation_id, &plan_id);
        Ok(eval)
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_edition_upgrade_locked(
        &self,
        data: &mut PersistedLifecycleHubData,
        installation_id: &str,
        inst: &InstallationRecord,
        managed_ids: &[String],
        active_suppression: bool,
        window_open: bool,
        now_u: u64,
        now_s: &str,
        checks: &mut Vec<CandidateCheckRecord>,
    ) -> Option<EvaluationRecord> {
        let raw_desired = inst.desired_edition.as_deref()?.trim();
        if raw_desired.is_empty() {
            return None;
        }
        let target_ed = fdai_contracts::console_menu_catalog::normalize_edition_id(raw_desired)
            .unwrap_or(raw_desired);
        let current_ed = inst
            .current_edition
            .as_deref()
            .and_then(fdai_contracts::console_menu_catalog::normalize_edition_id)
            .or(inst.current_edition.as_deref());
        if current_ed == Some(target_ed) {
            return None;
        }

        let mut blocks = Vec::new();
        if active_suppression {
            blocks.push(json!({"reason_code": "suppression_active", "details": ["active suppression window"]}));
        }
        if !inst.allowed_regions.is_empty() && !inst.allowed_regions.contains(&inst.region) {
            blocks.push(json!({"reason_code": "region_not_allowed", "details": [inst.region]}));
        }
        let approved = inst
            .approved_target_edition
            .as_deref()
            .map(|a| fdai_contracts::console_menu_catalog::normalize_edition_id(a).unwrap_or(a))
            == Some(target_ed);
        if !approved {
            blocks.push(json!({
                "reason_code": "edition_upgrade_approval_required",
                "details": [format!("edition transition to {target_ed} requires explicit operator approval")]
            }));
        }
        if !window_open && !inst.override_maintenance_window {
            blocks.push(json!({
                "reason_code": "outside_maintenance_window",
                "details": ["no configured maintenance window is currently open (set override_maintenance_window=true to bypass)"]
            }));
        }
        let carrier = data.entitlement_handoffs.get(installation_id).cloned();
        let has_entitlement = carrier.is_some()
            || inst.entitlement_status.as_deref() == Some("active-full")
            || inst.allow_trial_watermark_upgrade;
        if edition_requires_entitlement(target_ed) && !has_entitlement {
            blocks.push(json!({
                "reason_code": "entitlement_required_for_enterprise",
                "details": [format!("edition {target_ed} requires a staged signed entitlement carrier or explicit trial acknowledgement")]
            }));
        }
        let target_stencil_env = if !inst.desired_stencil_panels.is_empty() {
            let valid: std::collections::BTreeSet<&str> =
                fdai_contracts::console_menu_catalog::all_catalog_panel_ids()
                    .into_iter()
                    .collect();
            if inst.desired_stencil_panels.iter().all(|p| valid.contains(p.as_str())) {
                let mut m = BTreeMap::new();
                if let Some(canon) = fdai_contracts::console_menu_catalog::normalize_edition_id(target_ed) {
                    m.insert(String::from("FDAI_STENCIL_EDITION"), String::from(canon));
                }
                m.insert(String::from("FDAI_STENCIL_ID"), target_ed.to_string());
                m.insert(
                    String::from("FDAI_STENCIL_ENABLED_PANELS"),
                    inst.desired_stencil_panels.join(","),
                );
                m.insert(String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1"));
                m
            } else {
                blocks.push(json!({"reason_code": "invalid_custom_stencil_panels", "details": [target_ed]}));
                BTreeMap::new()
            }
        } else {
            match build_canonical_stencil_env(target_ed) {
                Ok(env) => env,
                Err(_) => {
                    blocks.push(json!({"reason_code": "invalid_edition", "details": [target_ed]}));
                    BTreeMap::new()
                }
            }
        };

        let check_label = format!("edition:{target_ed}");
        if !blocks.is_empty() {
            checks.push(CandidateCheckRecord { release_id: check_label, blocks });
            if active_suppression {
                Self::supersede_open_plans(data, installation_id, now_s);
            }
            let eval = EvaluationRecord {
                outcome: String::from("waiting"),
                target_release_id: inst.current_release.clone(),
                plan_id: None,
                checks: checks.clone(),
                evaluated_at: now_s.to_string(),
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Some(eval);
        }
        checks.push(CandidateCheckRecord { release_id: check_label, blocks: Vec::new() });

        if let Some(existing_open) = data.plans.values().find(|p| {
            p.installation_id == installation_id
                && p.is_open()
                && p.plan_type == "edition-upgrade"
                && p.target_edition.as_deref() == Some(target_ed)
                && p.target_stencil_env == target_stencil_env
                && p.entitlement_carrier_handoff == carrier
        }) {
            let eval = EvaluationRecord {
                outcome: String::from("unchanged"),
                target_release_id: Some(existing_open.target_release_id.clone()),
                plan_id: Some(existing_open.plan_id.clone()),
                checks: checks.clone(),
                evaluated_at: now_s.to_string(),
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Some(eval);
        }

        Self::supersede_open_plans(data, installation_id, now_s);
        let next_seq = inst.plan_sequence + 1;
        let plan_id = format!("plan-{installation_id}-{next_seq}");
        let expires_at = format_unix_rfc3339(now_u.saturating_add(u64::from(inst.plan_duration_minutes.max(15)) * 60));
        let source_state_digest = sha256_hex(
            format!(
                "{installation_id}|{}|{}|{}",
                inst.reported_at,
                inst.schema_revision,
                current_ed.unwrap_or("unknown")
            )
            .as_bytes(),
        );
        let target_release_id = inst
            .current_release
            .clone()
            .unwrap_or_else(|| String::from("current"));
        let mut plan_payload = json!({
            "plan_id": plan_id,
            "installation_id": installation_id,
            "sequence": next_seq,
            "plan_type": "edition-upgrade",
            "target_release_id": target_release_id,
            "target_release_digest": "",
            "target_images": {},
            "target_schema_revision": inst.schema_revision,
            "target_edition": target_ed,
            "target_stencil_env": target_stencil_env,
            "source_state_digest": source_state_digest,
            "configuration_digest": inst.configuration_digest,
            "hub_key_id": self.hub_key_id,
            "entity_ids": managed_ids,
            "expires_at": expires_at,
        });
        if let (Some(ref handoff), Some(obj)) = (&carrier, plan_payload.as_object_mut()) {
            obj.insert(String::from("entitlement_carrier_handoff"), handoff.clone());
        }
        let canonical = canonical_json_bytes(&plan_payload);
        let exact_plan_digest = sha256_hex(&canonical);
        let sig = self.sign_b64(&canonical);
        let eval = EvaluationRecord {
            outcome: String::from("issued"),
            target_release_id: Some(target_release_id.clone()),
            plan_id: Some(plan_id.clone()),
            checks: checks.clone(),
            evaluated_at: now_s.to_string(),
        };
        let plan = PlanRecord {
            plan_id: plan_id.clone(),
            installation_id: installation_id.to_string(),
            sequence: next_seq,
            plan_type: String::from("edition-upgrade"),
            target_release_id,
            target_release_digest: String::new(),
            target_images: BTreeMap::new(),
            target_source_registry: None,
            target_schema_revision: Some(inst.schema_revision),
            target_edition: Some(target_ed.to_string()),
            target_stencil_env,
            entitlement_carrier_handoff: carrier,
            source_state_digest,
            configuration_digest: inst.configuration_digest.clone(),
            hub_key_id: self.hub_key_id.clone(),
            entity_ids: managed_ids.to_vec(),
            expires_at,
            exact_plan_digest,
            signature: sig,
            events: vec![PlanEventRecord { kind: String::from("ISSUED"), recorded_at: now_s.to_string() }],
            evaluations: vec![eval.clone()],
            reports: Vec::new(),
        };
        data.plans.insert(plan_id.clone(), plan);
        if let Some(slot) = data.installations.get_mut(installation_id) {
            slot.plan_sequence = next_seq;
            slot.last_evaluation = Some(eval.clone());
        }
        Self::append_audit(data, "edition_upgrade_plan_issued", installation_id, &format!("{plan_id}:{target_ed}"));
        Some(eval)
    }

    fn compute_report_freshness(data: &PersistedLifecycleHubData, inst: &InstallationRecord) -> &'static str {
        let has_plan_report = data
            .plans
            .values()
            .any(|p| p.installation_id == inst.installation_id && !p.reports.is_empty());
        if inst.current_release.is_none() && !has_plan_report {
            return "never_reported";
        }
        let now = now_unix_secs();
        match parse_rfc3339_to_unix(&inst.reported_at) {
            Some(ts) if now.saturating_sub(ts) <= 86_400 => "recent",
            Some(_) => "stale",
            None => "never_reported",
        }
    }

    fn compute_lifecycle_stage(
        inst: &InstallationRecord,
        open_plan: Option<&PlanRecord>,
        target_release: Option<&str>,
    ) -> &'static str {
        if inst.current_release.is_none() {
            if open_plan.is_some() {
                return "plan_issued_awaiting_agent";
            }
            return "enrolled_awaiting_report";
        }
        if open_plan.is_some() {
            return "upgrade_plan_issued";
        }
        if let (Some(cur), Some(target)) = (inst.current_release.as_deref(), target_release) {
            if cur != target {
                return "upgrade_available";
            }
        }
        if inst.health.as_deref() != Some("healthy") {
            return "attention_needed";
        }
        "up_to_date"
    }

    fn resolve_console_url(inst: &InstallationRecord) -> Option<String> {
        if let Some(ref url) = inst.console_url {
            let trimmed = url.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        std::env::var("FDAI_LIFECYCLE_HUB_INSTALLATION_CONSOLE_URLS")
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|doc| {
                doc.get(&inst.installation_id)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
    }

    #[must_use]
    pub fn build_installation_summary(data: &PersistedLifecycleHubData, inst: &InstallationRecord) -> Value {
        let open_plan = data.plans.values().find(|p| p.installation_id == inst.installation_id && p.is_open());
        let first_win = inst.windows.first();
        let now_s = format_utc_rfc3339_now();
        let win_end = first_win.map(|w| add_minutes_rfc3339(&w.start, w.duration_minutes));
        let win_open = match (first_win, win_end.as_deref()) {
            (Some(w), Some(end)) => w.start.as_str() <= now_s.as_str() && now_s.as_str() < end,
            _ => false,
        };
        let target_release = open_plan
            .map(|p| p.target_release_id.as_str())
            .or_else(|| inst.last_evaluation.as_ref().and_then(|e| e.target_release_id.as_deref()));
        let report_freshness = Self::compute_report_freshness(data, inst);
        let lifecycle_stage = Self::compute_lifecycle_stage(inst, open_plan, target_release);
        let console_url = Self::resolve_console_url(inst);
        json!({
            "installation_id": inst.installation_id,
            "channel": inst.channel,
            "version_range": inst.version_range,
            "region": inst.region,
            "product": inst.product,
            "console_url": console_url,
            "reported_at": inst.reported_at,
            "entity_count": inst.entities.len(),
            "current_release": inst.current_release,
            "current_edition": inst.current_edition,
            "desired_edition": inst.desired_edition,
            "entitlement_status": inst.entitlement_status,
            "database_mode": inst.database_mode,
            "target_release_id": target_release,
            "open_plan_id": open_plan.map(|p| p.plan_id.as_str()),
            "open_plan_type": open_plan.map(|p| p.plan_type.as_str()),
            "open_plan_target_edition": open_plan.and_then(|p| p.target_edition.as_deref()),
            "open_plan_expires_at": open_plan.map(|p| p.expires_at.as_str()),
            "report_freshness": report_freshness,
            "lifecycle_stage": lifecycle_stage,
            "outcome": inst.last_evaluation.as_ref().map(|e| e.outcome.as_str()),
            "health": inst.health,
            "next_window_starts_at": first_win.map(|w| w.start.as_str()),
            "next_window_ends_at": win_end,
            "next_window_open": win_open,
            "upgrade_policy": if inst.upgrade_policy.is_empty() { "auto" } else { inst.upgrade_policy.as_str() },
            "approved_target_release": inst.approved_target_release,
            "last_evaluated_at": inst.last_evaluation.as_ref().map(|e| e.evaluated_at.as_str()),
        })
    }

    #[must_use]
    pub fn build_installation_detail(data: &PersistedLifecycleHubData, inst: &InstallationRecord) -> Value {
        let open_plan_rec = data.plans.values().find(|p| p.installation_id == inst.installation_id && p.is_open());
        let open_plan = open_plan_rec.map(|p| {
            json!({
                "plan_id": p.plan_id,
                "sequence": p.sequence,
                "plan_type": p.plan_type,
                "target_release_id": p.target_release_id,
                "target_edition": p.target_edition,
                "expires_at": p.expires_at,
            })
        });
        let staged_handoff = data.entitlement_handoffs.get(&inst.installation_id).map(|h| {
            json!({
                "staged": true,
                "tier": h.get("tier").and_then(Value::as_str),
                "issued_at": h.get("issued_at").and_then(Value::as_str),
                "expires_at": h.get("expires_at").and_then(Value::as_str),
                "hub_key_id": h.get("hub_key_id").and_then(Value::as_str),
            })
        });
        let target_release = open_plan_rec
            .map(|p| p.target_release_id.as_str())
            .or_else(|| inst.last_evaluation.as_ref().and_then(|e| e.target_release_id.as_deref()));
        let report_freshness = Self::compute_report_freshness(data, inst);
        let lifecycle_stage = Self::compute_lifecycle_stage(inst, open_plan_rec, target_release);
        let console_url = Self::resolve_console_url(inst);
        let mut reports: Vec<&PlanReportRecord> = data
            .plans
            .values()
            .filter(|p| p.installation_id == inst.installation_id)
            .flat_map(|p| p.reports.iter())
            .collect();
        reports.sort_by(|a, b| b.received_at.cmp(&a.received_at));
        let active_supps: Vec<&SuppressionRecord> = inst.suppressions.iter().filter(|s| !s.lifted).collect();
        json!({
            "installation_id": inst.installation_id,
            "enrollment": inst.enrollment,
            "console_url": console_url,
            "product": inst.product,
            "report_freshness": report_freshness,
            "lifecycle_stage": lifecycle_stage,
            "settings": {
                "channel": inst.channel,
                "version_range": inst.version_range,
                "region": inst.region,
                "allowed_regions": inst.allowed_regions,
                "windows": inst.windows,
                "upgrade_policy": if inst.upgrade_policy.is_empty() { "auto" } else { inst.upgrade_policy.as_str() },
                "approved_target_release": inst.approved_target_release,
            },
            "configuration_digest": inst.configuration_digest,
            "reported_at": inst.reported_at,
            "schema_revision": inst.schema_revision,
            "current_release": inst.current_release,
            "current_edition": inst.current_edition,
            "desired_edition": inst.desired_edition,
            "approved_target_edition": inst.approved_target_edition,
            "database_mode": inst.database_mode,
            "entitlement_status": inst.entitlement_status,
            "observed_workloads": inst.observed_workloads,
            "entitlement_handoff": staged_handoff,
            "health": inst.health,
            "entities": inst.entities,
            "suppressions": active_supps,
            "open_plan": open_plan,
            "last_evaluation": inst.last_evaluation,
            "reports": reports,
        })
    }
}

fn load_or_generate_ed25519(path: Option<&Path>) -> Result<Ed25519KeyPair, String> {
    if let Some(p) = path {
        if fs::symlink_metadata(p).is_ok() {
            let bytes = fs::read(p)
                .map_err(|e| format!("failed to read existing Ed25519 key '{}': {e}", p.display()))?;
            return Ed25519KeyPair::from_pkcs8(&bytes)
                .map_err(|_| format!("corrupt Ed25519 PKCS8 key file '{}'", p.display()));
        }
    }
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| String::from("ed25519 key generation failed"))?;
    let kp = Ed25519KeyPair::from_pkcs8(doc.as_ref())
        .map_err(|_| String::from("ed25519 pkcs8 decode failed"))?;
    if let Some(p) = path {
        crate::hub_security_helpers::write_file_atomic_0600(p, doc.as_ref(), true)?;
    }
    Ok(kp)
}

#[must_use]
pub fn compute_settings_digest(product: Option<&str>, windows: &[MaintenanceWindow], plan_dur: u32) -> String {
    let val = json!({"product": product, "windows": windows, "plan_duration_minutes": plan_dur});
    sha256_hex(&canonical_json_bytes(&val))
}

pub use crate::hub_security_helpers::detect_workstation_accounts;
