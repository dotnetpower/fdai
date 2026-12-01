//! Pure-Rust Enterprise Code Security (ASPM) Repository & Deterministic Local Scanner Runner.
//!
//! Connects `fdai_domain_core::code_security_enterprise` to:
//! - Live PostgreSQL normalized tables (`migrations/0006_enterprise_code_security.sql`)
//! - Live Azure/Kubernetes `ontology_resource` workloads (Code-to-Cloud Runtime Reachability)
//! - Real read-only local scanners (`trivy`, `semgrep` when installed + Pure-Rust manifest/secret/IaC lane)
//! - Fail-closed `config/code-security-agent-providers.yaml` Remediation Pack Export Gate
//! - Audited Triage/TTL Exceptions, Fix Groups, SBOM/VEX Blast-Radius, and PR Gate Governance.
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::code_security_enterprise::{
    build_fix_groups_and_evaluate_export, compute_enterprise_priority, compute_scan_diff_and_coverage,
    deterministic_hex_digest, evaluate_code_to_cloud_reachability, evaluate_pr_gate_and_patch_safeguards,
    evaluate_sbom_license_policy, mask_and_classify_secret, validate_adjudication_transition,
    AdjudicationRequest, EnterpriseIssueSummary, OntologyWorkloadRef, PrGatePolicy,
    ReachabilityAssessment, ScannerLaneStatus,
};
use fdai_domain_core::code_security_rules::{
    canonical_weakness_class, detect_language, is_skippable_scan_path,
    merge_and_corroborate_findings, parse_sarif_2_1_0, scan_file_deterministic, RuleFinding,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::db::{cell_i64, cell_str, DbHandle};

const MAX_SCAN_FILES: usize = 1500;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_SBOM_COMPONENTS: usize = 300;
const MAX_SCAN_ISSUES: usize = 350;
const MAX_SARIF_IMPORT_BYTES: usize = 2 * 1024 * 1024;
const MAX_ANALYZER_OUTPUT_BYTES: usize = 5 * 1024 * 1024;
const MAX_CONCURRENT_CODE_SCANS: usize = 2;

static CODE_SCAN_SEM: OnceLock<Semaphore> = OnceLock::new();

fn code_scan_semaphore() -> &'static Semaphore {
    CODE_SCAN_SEM.get_or_init(|| Semaphore::new(MAX_CONCURRENT_CODE_SCANS))
}

fn short_digest_id(digest: &str) -> String {
    digest
        .strip_prefix("sha256:")
        .unwrap_or(digest)
        .chars()
        .take(10)
        .collect()
}

#[derive(Clone, Debug, Deserialize)]
pub struct RegisterRepoRequest {
    pub repo_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub scm_provider: Option<String>,
    #[serde(default)]
    pub remote_url: Option<String>,
    #[serde(default)]
    pub local_path: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub exposure_tier: Option<String>,
    #[serde(default)]
    pub codeowners: Option<String>,
    #[serde(default)]
    pub schedule_cron: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TriggerScanRequest {
    pub repo_id: String,
    #[serde(default)]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub trigger_kind: Option<String>,
    #[serde(default)]
    pub actor_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdjudicateIssueRequest {
    pub decision: String,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub actor_oid: Option<String>,
    #[serde(default)]
    pub approver_oid: Option<String>,
    #[serde(default)]
    pub assignee: Option<String>,
    #[serde(default)]
    pub repo_id: Option<String>,
    #[serde(default)]
    pub expires_in_days: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RemediationPackRequest {
    #[serde(default)]
    pub repo_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub issue_ids: Vec<String>,
    #[serde(default)]
    pub changed_paths: Vec<String>,
    #[serde(default)]
    pub actor_oid: Option<String>,
    #[serde(default)]
    pub approver_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ImportSarifRequest {
    pub repo_id: String,
    #[serde(default)]
    pub commit_sha: Option<String>,
    pub sarif_json: String,
    #[serde(default)]
    pub actor_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UpdatePolicyRequest {
    pub pr_gate_mode: String,
    #[serde(default = "default_true")]
    pub block_on_p0: bool,
    #[serde(default = "default_true")]
    pub block_on_kev: bool,
    #[serde(default = "default_true")]
    pub block_on_active_secret: bool,
    #[serde(default = "default_true")]
    pub block_on_forbidden_license: bool,
    #[serde(default)]
    pub sla_p0_days: Option<i32>,
    #[serde(default)]
    pub sla_p1_days: Option<i32>,
    #[serde(default)]
    pub sla_p2_days: Option<i32>,
    #[serde(default)]
    pub sla_p3_days: Option<i32>,
    #[serde(default)]
    pub forbidden_licenses: Option<Vec<String>>,
    #[serde(default)]
    pub updated_by: Option<String>,
}

const fn default_true() -> bool {
    true
}

fn now_epoch_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[must_use]
pub fn is_safe_identifier(raw: &str) -> bool {
    let t = raw.trim();
    (2..=128).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
        && !t.contains("..")
}

/// Strictly validates a git ref/SHA to prevent leading-hyphen argument injection (`--exec=...`).
#[must_use]
pub fn is_safe_git_ref(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.len() > 128 || t.starts_with('-') || t.contains("..") || t.contains("@{") {
        return false;
    }
    t.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'^' | b'~'))
}

/// Validates optional repository remote URLs (`https://` or `ssh://` only; forbids `javascript:` / control chars).
pub fn validate_remote_url(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.len() > 512 || t.chars().any(char::is_control) {
        return Err(String::from("invalid_remote_url"));
    }
    let low = t.to_ascii_lowercase();
    if !(low.starts_with("https://") || low.starts_with("ssh://") || low.starts_with("git@")) {
        return Err(String::from("invalid_remote_url_scheme"));
    }
    Ok(t.to_string())
}

fn sanitize_local_repo_path(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.len() > 512 || t.chars().any(|c| c.is_control()) || t.contains("..") {
        return Err(String::from("invalid_local_path_traversal_or_control"));
    }
    let p = Path::new(t);
    if !p.is_absolute() {
        return Err(String::from("local_path_must_be_absolute"));
    }
    if let Ok(meta) = std::fs::symlink_metadata(p) {
        if meta.file_type().is_symlink() {
            return Err(String::from("invalid_local_path_symlink_forbidden"));
        }
    }
    let canon = std::fs::canonicalize(p)
        .map_err(|_| String::from("invalid_local_path_not_accessible"))?;
    let canon_str = canon.to_string_lossy().to_string();
    let forbidden_prefixes = [
        "/etc", "/proc", "/sys", "/dev", "/boot", "/root", "/var", "/usr", "/bin", "/sbin", "/lib",
    ];
    if canon_str == "/"
        || forbidden_prefixes
            .iter()
            .any(|pre| canon_str == *pre || canon_str.starts_with(&format!("{pre}/")))
    {
        return Err(String::from("invalid_local_path_system_dir_forbidden"));
    }
    let git_meta = std::fs::symlink_metadata(canon.join(".git"))
        .map_err(|_| String::from("invalid_local_path_not_a_git_repository"))?;
    if git_meta.file_type().is_symlink() {
        return Err(String::from("invalid_local_path_symlink_forbidden"));
    }
    Ok(canon_str)
}

fn parse_json_cell(row: &[Option<String>], idx: usize) -> Value {
    let s = cell_str(row, idx);
    if s.is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(&s).unwrap_or(Value::Null)
    }
}

/// Reads `config/code-security-agent-providers.yaml` directly from disk and parses approved
/// provider IDs in fail-closed fashion (`providers: []` => empty list => export denied).
#[must_use]
pub fn load_approved_export_providers(repo_root: &Path) -> (Vec<String>, String) {
    let cfg_path = repo_root.join("config/code-security-agent-providers.yaml");
    let Ok(raw) = std::fs::read_to_string(&cfg_path) else {
        return (Vec::new(), String::from("policy_file_missing_fail_closed"));
    };
    let mut providers: Vec<String> = Vec::new();
    let mut in_providers = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("providers:") {
            in_providers = true;
            let rest = trimmed.trim_start_matches("providers:").trim();
            if rest.starts_with('[') && rest.ends_with(']') {
                let inner = rest.trim_start_matches('[').trim_end_matches(']').trim();
                for item in inner.split(',') {
                    let clean = item.trim().trim_matches('"').trim_matches('\'');
                    if !clean.is_empty() {
                        providers.push(clean.to_string());
                    }
                }
                in_providers = false;
            }
            continue;
        }
        if in_providers {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let clean = item.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() && !clean.contains(':') {
                    providers.push(clean.to_string());
                } else if let Some(val) = clean.strip_prefix("id:") {
                    let id = val.trim().trim_matches('"').trim_matches('\'');
                    if !id.is_empty() {
                        providers.push(id.to_string());
                    }
                }
            } else if !line.starts_with(' ') && !line.starts_with('\t') {
                in_providers = false;
            }
        }
    }
    let state = if providers.is_empty() {
        String::from("fail_closed_empty_allowlist")
    } else {
        String::from("allowlist_active")
    };
    (providers, state)
}

/// Resolves the standalone Pure-Rust `fdai-code-analyzer` deep semantic engine binary.
/// Checks read-only system paths first, then the verified non-symlink workspace release binary
/// inside `repo_root/tools/fdai-code-analyzer/target/release/fdai-code-analyzer`, then `$HOME/.local/bin` / `PATH`.
fn resolve_fdai_code_analyzer_binary(repo_root: &Path) -> Option<(String, bool)> {
    for sys_path in [
        "/usr/local/bin/fdai-code-analyzer",
        "/usr/bin/fdai-code-analyzer",
    ] {
        if Path::new(sys_path).is_file() {
            return Some((sys_path.to_string(), true));
        }
    }
    let analyzer_local = repo_root
        .join("tools")
        .join("fdai-code-analyzer")
        .join("target")
        .join("release")
        .join("fdai-code-analyzer");
    if std::fs::symlink_metadata(&analyzer_local)
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
        && analyzer_local
            .canonicalize()
            .ok()
            .zip(repo_root.canonicalize().ok())
            .is_some_and(|(bin_c, root_c)| bin_c.starts_with(&root_c))
    {
        return Some((analyzer_local.to_string_lossy().into_owned(), true));
    }
    find_binary("fdai-code-analyzer", &[]).map(|p| (p, false))
}

/// Inspects which deterministic scanner binaries and built-in engines are available on the local host.
#[must_use]
pub fn detect_installed_scanners() -> Vec<Value> {
    detect_installed_scanners_with_root(Path::new("."))
}

/// Inspects available built-in engines, workspace-built `fdai-code-analyzer`, and external binaries.
#[must_use]
pub fn detect_installed_scanners_with_root(repo_root: &Path) -> Vec<Value> {
    let candidates = [
        ("fdai-code-analyzer", "FDAI Code Analyzer · CodeQL 대체 심층 의미 엔진 (IFDS · WCOJ · SMT Veto · 8-Lang AST · MaD)", &["/usr/local/bin/fdai-code-analyzer", "/usr/bin/fdai-code-analyzer"][..]),
        ("fdai-rust-sast", "FDAI Pure-Rust SAST Engine (CWE-78 · 79 · 89 · 95 · 295 · 328 · 502 · 918 · 22)", &[][..]),
        ("fdai-rust-secrets", "FDAI Pure-Rust Secrets Engine (Gitleaks-Style + Shannon Entropy)", &[][..]),
        ("fdai-rust-iac", "FDAI Pure-Rust IaC & CI/CD Engine (K8s · Terraform · Docker · GHA)", &[][..]),
        ("sarif-import", "SARIF 2.1.0 Importer (fdai-code-analyzer · CodeQL · GitHub Actions · CI)", &[][..]),
        ("trivy", "Trivy (SCA · Secret · Misconfig · License · SBOM)", &["/usr/local/bin/trivy", "/usr/bin/trivy"][..]),
        ("gitleaks", "Gitleaks (External Secrets Binary)", &["/usr/local/bin/gitleaks", "/usr/bin/gitleaks"][..]),
        ("osv-scanner", "OSV-Scanner (External SCA Binary)", &["/usr/local/bin/osv-scanner", "/usr/bin/osv-scanner"][..]),
        ("syft", "Syft (SBOM CycloneDX)", &["/usr/local/bin/syft", "/usr/bin/syft"][..]),
    ];

    candidates
        .iter()
        .map(|(id, label, paths)| {
            if *id == "fdai-code-analyzer" {
                let resolved = resolve_fdai_code_analyzer_binary(repo_root);
                let found = resolved.as_ref().map(|(p, _)| p.clone());
                let is_builtin = resolved.as_ref().is_some_and(|(_, b)| *b);
                return json!({
                    "scanner_id": id,
                    "label": label,
                    "installed": found.is_some(),
                    "built_in": is_builtin,
                    "binary_path": found,
                    "engine_version": "fdai-code-analyzer/0.1.0",
                    "rule_pack_version": "default-mad-v1",
                    "status": if found.is_some() { "ready" } else { "not_installed" }
                });
            }
            let is_builtin = matches!(
                *id,
                "fdai-rust-sast" | "fdai-rust-secrets" | "fdai-rust-iac" | "sarif-import"
            );
            let found = if is_builtin {
                Some(String::from("built-in"))
            } else {
                find_binary(id, paths)
            };
            json!({
                "scanner_id": id,
                "label": label,
                "installed": found.is_some(),
                "built_in": is_builtin,
                "binary_path": found,
                "engine_version": if is_builtin { "fdai-aspm-2.0" } else { "external" },
                "rule_pack_version": if is_builtin { "2026.12" } else { "catalog-synced" },
                "status": if found.is_some() { "ready" } else { "not_installed" }
            })
        })
        .collect()
}

fn find_binary(name: &str, explicit_paths: &[&str]) -> Option<String> {
    // Check read-only system locations FIRST to prevent user-writable `$HOME/.local/bin` hijacking.
    for p in explicit_paths {
        if Path::new(p).is_file() {
            return Some((*p).to_string());
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let user_local = Path::new(&home).join(".local").join("bin").join(name);
        if user_local.is_file() {
            return Some(user_local.to_string_lossy().to_string());
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(':') {
            let cand = Path::new(dir).join(name);
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn recompute_corroborated_priority(
    ex_map: &mut Map<String, Value>,
    reach: &ReachabilityAssessment,
) {
    let sev = ex_map
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or("medium");
    let conf = ex_map
        .get("confidence")
        .and_then(Value::as_str)
        .unwrap_or("corroborated");
    let kev = ex_map
        .get("known_exploited")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let epss = ex_map.get("epss_score").and_then(Value::as_f64);
    let prio = compute_enterprise_priority(sev, conf, kev, epss, reach);
    ex_map.insert("priority".to_string(), json!(prio.priority));
    ex_map.insert("enterprise_priority".to_string(), json!(prio.priority));
    ex_map.insert("sla_due_days".to_string(), json!(prio.sla_due_days));
    ex_map.insert("risk_score_100".to_string(), json!(prio.risk_score_100));
    ex_map.insert("priority_rationale".to_string(), json!(prio.rationale));
}

/// Fetches live Azure/Kubernetes workloads from `ontology_resource` for Code-to-Cloud reachability.
pub async fn fetch_live_ontology_workloads(db: &DbHandle) -> Vec<OntologyWorkloadRef> {
    let sql = "SELECT id, COALESCE(properties->>'name', id), \
                      COALESCE(properties->>'resource_type', properties->>'type', ''), \
                      properties::text \
               FROM ontology_resource \
               WHERE object_type = 'Resource' \
               AND (COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%aks%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%kubernetes%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%container%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%web%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%vm%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%registry%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%frontdoor%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%waf%' \
                    OR COALESCE(properties->>'resource_type', properties->>'type', '') ILIKE '%gateway%') \
               ORDER BY updated_at DESC LIMIT 300";
    let Ok(res) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };

    // Detect if subscription/RG has an active Front Door / Application Gateway WAF resource.
    let mut waf_rgs: BTreeSet<String> = BTreeSet::new();
    let mut raw_rows: Vec<(String, String, String, Value)> = Vec::with_capacity(res.rows.len());
    for row in &res.rows {
        let rid = cell_str(row, 0);
        let name = cell_str(row, 1);
        let rtype = cell_str(row, 2);
        let props = parse_json_cell(row, 3);
        let rtype_low = rtype.to_ascii_lowercase();
        let name_low = name.to_ascii_lowercase();
        if rtype_low.contains("waf")
            || rtype_low.contains("frontdoor")
            || rtype_low.contains("applicationgateway")
            || name_low.contains("waf")
            || name_low.contains("afd")
        {
            if let Some(rg) = extract_resource_group(&rid) {
                waf_rgs.insert(rg);
            }
        }
        raw_rows.push((rid, name, rtype, props));
    }

    let mut workloads: Vec<OntologyWorkloadRef> = Vec::with_capacity(raw_rows.len());
    for (rid, name, rtype, props) in raw_rows {
        let inner = props.get("properties").unwrap_or(&props);
        let private_cluster = inner
            .pointer("/apiServerAccessProfile/enablePrivateCluster")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let pub_net = inner
            .get("publicNetworkAccess")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let private_only = private_cluster || pub_net == "disabled";

        let has_ingress = inner
            .pointer("/configuration/ingress/external")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || inner.get("fqdn").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
            || inner.get("defaultHostName").and_then(Value::as_str).is_some_and(|s| !s.is_empty());

        let internet_exposed = !private_only && (has_ingress || pub_net == "enabled");
        let rg = extract_resource_group(&rid).unwrap_or_default();
        let waf_protected = !rg.is_empty() && waf_rgs.contains(&rg);
        let repo_hint = props
            .pointer("/tags/repository")
            .or_else(|| props.pointer("/tags/repo"))
            .or_else(|| props.pointer("/tags/service"))
            .or_else(|| props.pointer("/tags/app"))
            .and_then(Value::as_str)
            .unwrap_or(&name)
            .to_string();

        workloads.push(OntologyWorkloadRef {
            resource_id: rid,
            name,
            resource_type: rtype,
            repo_hint,
            image_digest: String::new(),
            internet_exposed,
            waf_protected,
            private_network_only: private_only,
        });
    }
    workloads
}

fn extract_resource_group(arm_id: &str) -> Option<String> {
    let parts: Vec<&str> = arm_id.split('/').collect();
    for pair in parts.windows(2) {
        if let [k, v] = pair {
            if k.eq_ignore_ascii_case("resourcegroups") && !v.is_empty() {
                return Some(v.to_ascii_lowercase());
            }
        }
    }
    None
}

/// Reads the active PR Gate & SLA policy row from PostgreSQL (or sensible defaults).
pub async fn fetch_policy(db: &DbHandle) -> (PrGatePolicy, Value) {
    let sql = "SELECT pr_gate_mode, block_on_p0, block_on_kev, block_on_active_secret, \
                      block_on_forbidden_license, sla_p0_days, sla_p1_days, sla_p2_days, \
                      sla_p3_days, forbidden_licenses::text, updated_by, \
                      to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
               FROM code_security_policy WHERE policy_id = 'default' LIMIT 1";
    if let Ok(res) = db.query_single_readonly(sql).await {
        if let Some(r) = res.rows.first() {
            let mode = cell_str(r, 0);
            let b_p0 = cell_str(r, 1) != "f";
            let b_kev = cell_str(r, 2) != "f";
            let b_sec = cell_str(r, 3) != "f";
            let b_lic = cell_str(r, 4) != "f";
            let p0 = cell_i64(r, 5).unwrap_or(3);
            let p1 = cell_i64(r, 6).unwrap_or(14);
            let p2 = cell_i64(r, 7).unwrap_or(30);
            let p3 = cell_i64(r, 8).unwrap_or(90);
            let forb = parse_json_cell(r, 9);
            let updated_by = cell_str(r, 10);
            let updated_at = cell_str(r, 11);
            let policy = PrGatePolicy {
                mode: if mode.is_empty() { String::from("shadow") } else { mode.clone() },
                block_on_p0: b_p0,
                block_on_kev: b_kev,
                block_on_active_secret: b_sec,
                block_on_forbidden_license: b_lic,
            };
            let json_val = json!({
                "policy_id": "default",
                "pr_gate_mode": policy.mode,
                "block_on_p0": b_p0,
                "block_on_kev": b_kev,
                "block_on_active_secret": b_sec,
                "block_on_forbidden_license": b_lic,
                "sla_p0_days": p0,
                "sla_p1_days": p1,
                "sla_p2_days": p2,
                "sla_p3_days": p3,
                "forbidden_licenses": forb,
                "updated_by": updated_by,
                "updated_at": updated_at
            });
            return (policy, json_val);
        }
    }
    let fallback = PrGatePolicy {
        mode: String::from("shadow"),
        block_on_p0: true,
        block_on_kev: true,
        block_on_active_secret: true,
        block_on_forbidden_license: true,
    };
    let json_val = json!({
        "policy_id": "default",
        "pr_gate_mode": "shadow",
        "block_on_p0": true,
        "block_on_kev": true,
        "block_on_active_secret": true,
        "block_on_forbidden_license": true,
        "sla_p0_days": 3,
        "sla_p1_days": 14,
        "sla_p2_days": 30,
        "sla_p3_days": 90,
        "forbidden_licenses": ["AGPL-3.0", "GPL-3.0", "SSPL-1.0"],
        "updated_by": "default",
        "updated_at": ""
    });
    (fallback, json_val)
}

/// Registers or updates a repository in `code_security_repository`.
pub async fn register_repository(db: &DbHandle, req: &RegisterRepoRequest) -> Result<Value, String> {
    let repo_id = req.repo_id.trim();
    if !is_safe_identifier(repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    let display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(repo_id);
    if display_name.chars().count() > 200 || display_name.chars().any(char::is_control) {
        return Err(String::from("invalid_display_name"));
    }
    let scm = req
        .scm_provider
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "github" | "gitlab" | "azure_devops" | "local"))
        .unwrap_or_else(|| String::from("local"));
    let remote_url = validate_remote_url(req.remote_url.as_deref().unwrap_or(""))?;
    let local_path = sanitize_local_repo_path(req.local_path.as_deref().unwrap_or(""))?;
    let branch = req
        .default_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("main");
    if !is_safe_git_ref(branch) {
        return Err(String::from("invalid_git_ref"));
    }
    let exposure = req
        .exposure_tier
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "internet_exposed" | "waf_protected" | "internal" | "not_deployed"
            )
        })
        .unwrap_or_else(|| String::from("internal"));
    let codeowners = req.codeowners.as_deref().unwrap_or("").trim();
    if codeowners.chars().count() > 200 || codeowners.chars().any(char::is_control) {
        return Err(String::from("invalid_codeowners"));
    }
    let cron = req
        .schedule_cron
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("0 20 * * *");
    if cron.chars().count() > 64 || cron.chars().any(char::is_control) {
        return Err(String::from("invalid_schedule_cron"));
    }

    let sql = format!(
        "INSERT INTO code_security_repository \
         (repo_id, display_name, scm_provider, remote_url, local_path, default_branch, \
          exposure_tier, codeowners, schedule_cron, enabled, updated_at) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, TRUE, NOW()) \
         ON CONFLICT (repo_id) DO UPDATE SET \
           display_name = EXCLUDED.display_name, \
           scm_provider = EXCLUDED.scm_provider, \
           remote_url = EXCLUDED.remote_url, \
           local_path = EXCLUDED.local_path, \
           default_branch = EXCLUDED.default_branch, \
           exposure_tier = EXCLUDED.exposure_tier, \
           codeowners = EXCLUDED.codeowners, \
           schedule_cron = EXCLUDED.schedule_cron, \
           updated_at = NOW();",
        pg_quote_literal(repo_id),
        pg_quote_literal(display_name),
        pg_quote_literal(&scm),
        pg_quote_literal(&remote_url),
        pg_quote_literal(&local_path),
        pg_quote_literal(branch),
        pg_quote_literal(&exposure),
        pg_quote_literal(codeowners),
        pg_quote_literal(cron),
    );
    db.execute_code_security_dml(&sql).await?;
    Ok(json!({
        "registered": true,
        "repo_id": repo_id,
        "display_name": display_name,
        "scm_provider": scm,
        "local_path": local_path,
        "default_branch": branch,
        "exposure_tier": exposure
    }))
}

/// Lists registered repositories (plus auto-discovered historical `state_kv` repos so nothing is lost).
pub async fn list_repositories(db: &DbHandle) -> Vec<Value> {
    let sql = "SELECT repo_id, display_name, scm_provider, remote_url, local_path, \
                      default_branch, exposure_tier, codeowners, schedule_cron, enabled, \
                      COALESCE(last_scan_run_id, ''), last_commit_sha, \
                      COALESCE(to_char(last_scanned_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
               FROM code_security_repository ORDER BY updated_at DESC LIMIT 100";
    let mut repos: Vec<Value> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    if let Ok(res) = db.query_single_readonly(sql).await {
        for r in &res.rows {
            let rid = cell_str(r, 0);
            seen.insert(rid.clone());
            repos.push(json!({
                "repo_id": rid,
                "display_name": cell_str(r, 1),
                "scm_provider": cell_str(r, 2),
                "remote_url": cell_str(r, 3),
                "local_path": cell_str(r, 4),
                "default_branch": cell_str(r, 5),
                "exposure_tier": cell_str(r, 6),
                "codeowners": cell_str(r, 7),
                "schedule_cron": cell_str(r, 8),
                "enabled": cell_str(r, 9) != "f",
                "last_scan_run_id": cell_str(r, 10),
                "last_commit_sha": cell_str(r, 11),
                "last_scanned_at": cell_str(r, 12),
                "source": "registered"
            }));
        }
    }

    // Include observed historical state_kv repos so operators see them transparently.
    let kv_sql = "SELECT key, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
                  AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 20";
    if let Ok(kv) = db.query_single_readonly(kv_sql).await {
        for r in &kv.rows {
            let key = cell_str(r, 0);
            let mut parts = key.split(':');
            let repo_name = parts.nth(2).unwrap_or("").to_string();
            let sha = parts.next().unwrap_or("").to_string();
            if !repo_name.is_empty() && seen.insert(repo_name.clone()) {
                repos.push(json!({
                    "repo_id": repo_name,
                    "display_name": repo_name,
                    "scm_provider": "github",
                    "remote_url": "",
                    "local_path": "",
                    "default_branch": "main",
                    "exposure_tier": "internet_exposed",
                    "codeowners": "",
                    "schedule_cron": "0 20 * * *",
                    "enabled": true,
                    "last_scan_run_id": format!("kv-{}", &sha.chars().take(8).collect::<String>()),
                    "last_commit_sha": sha,
                    "last_scanned_at": cell_str(r, 1),
                    "source": "observed_snapshot"
                }));
            }
        }
    }
    repos
}

/// Executes a real, read-only deterministic scan against a registered repository's local path
/// (or repo_root if `repo_id == "fdai"`), running Trivy (if installed) + Pure-Rust deterministic
/// manifest/SBOM/secret/IaC scanner, computing commit-to-commit diff and honest coverage receipt,
/// joining live `ontology_resource` workloads, and persisting everything to PostgreSQL.
pub async fn run_deterministic_scan(
    db: &DbHandle,
    repo_root: &Path,
    req: &TriggerScanRequest,
) -> Result<Value, String> {
    let repo_id = req.repo_id.trim();
    if !is_safe_identifier(repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    let git_ref = req
        .git_ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HEAD");
    if !is_safe_git_ref(git_ref) {
        return Err(String::from("invalid_git_ref"));
    }
    let _scan_permit = code_scan_semaphore()
        .try_acquire()
        .map_err(|_| String::from("scan_capacity_busy"))?;
    let started = Instant::now();
    let trigger_kind = req
        .trigger_kind
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "manual" | "schedule" | "pr" | "push" | "rescan_verify"))
        .unwrap_or_else(|| String::from("manual"));
    let actor = req
        .actor_oid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");

    // Look up registered repository local_path.
    let lookup_sql = format!(
        "SELECT local_path, default_branch FROM code_security_repository WHERE repo_id = {} LIMIT 1",
        pg_quote_literal(repo_id)
    );
    let mut local_path = String::new();
    let mut is_registered = false;
    if let Ok(res) = db.query_single_readonly(&lookup_sql).await {
        if let Some(r) = res.rows.first() {
            is_registered = true;
            local_path = cell_str(r, 0);
        }
    }

    if local_path.is_empty() && repo_id.eq_ignore_ascii_case("fdai") {
        local_path = repo_root.to_string_lossy().to_string();
    }
    if !is_registered {
        let reg_req = RegisterRepoRequest {
            repo_id: repo_id.to_string(),
            display_name: Some(repo_id.to_string()),
            scm_provider: Some(if local_path.is_empty() {
                String::from("github")
            } else {
                String::from("local")
            }),
            remote_url: None,
            local_path: Some(local_path.clone()),
            default_branch: Some(String::from("main")),
            exposure_tier: Some(String::from("internal")),
            codeowners: None,
            schedule_cron: None,
        };
        let _ = register_repository(db, &reg_req).await;
    }

    let scan_dir = if local_path.is_empty() {
        return Err(String::from(
            "repository_local_path_not_configured: 로컬 경로가 등록된 저장소만 결정론적 스캔을 실행할 수 있습니다.",
        ));
    } else {
        let safe_path = sanitize_local_repo_path(&local_path)?;
        let p = PathBuf::from(&safe_path);
        if !p.is_dir() {
            return Err(format!("repository_path_not_found:{safe_path}"));
        }
        p
    };

    // 1. Read-only exact git revision resolution.
    let commit_sha = resolve_git_commit_sha(&scan_dir, git_ref).await;
    let run_id = format!(
        "scan-{}-{}",
        repo_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(24)
            .collect::<String>(),
        now_epoch_ms()
    );
    let prepared_digest = deterministic_hex_digest(&[repo_id, &commit_sha, git_ref, &local_path]);

    // 2. Fetch previous run fingerprints for commit-to-commit diff.
    let prev_fps = fetch_latest_run_fingerprints(db, repo_id).await;
    let (_, policy_val) = fetch_policy(db).await;
    let forbidden_licenses: Vec<String> = policy_val
        .get("forbidden_licenses")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_else(|| vec!["AGPL-3.0".into(), "GPL-3.0".into(), "SSPL-1.0".into()]);
    let workloads = fetch_live_ontology_workloads(db).await;

    // 3. Execute real installed deterministic lanes (bounded & read-only).
    let mut lane_statuses: Vec<ScannerLaneStatus> = Vec::new();
    let mut rule_findings: Vec<RuleFinding> = Vec::new();
    let mut raw_issues: Vec<Value> = Vec::new();
    let mut sbom_rows: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    // 3a. Pure-Rust Deterministic Engine (SAST + Secrets + IaC/CI + Manifest SBOM).
    let (rust_findings, rust_sbom, rust_secrets, files_scanned, files_limit_reached) =
        run_pure_rust_deterministic_lane(&scan_dir, repo_id, &commit_sha, &forbidden_licenses);
    secrets_count += rust_secrets;
    let rust_sast_cnt = rust_findings.iter().filter(|f| f.category == "sast").count();
    let rust_sec_cnt = rust_findings.iter().filter(|f| f.category == "secret").count();
    let rust_iac_cnt = rust_findings.iter().filter(|f| f.category == "iac").count();
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-sast"),
        installed: true,
        succeeded: true,
        findings_count: rust_sast_cnt,
        reason_code: None,
    });
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-secrets"),
        installed: true,
        succeeded: true,
        findings_count: rust_sec_cnt,
        reason_code: None,
    });
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-iac"),
        installed: true,
        succeeded: true,
        findings_count: rust_iac_cnt,
        reason_code: None,
    });
    rule_findings.extend(rust_findings);
    sbom_rows.extend(rust_sbom);

    // 3b. FDAI Deep Semantic IFDS/WCOJ/SMT CodeQL-Replacement Analyzer (`tools/fdai-code-analyzer`).
    // Replaces external Python Semgrep with zero-CVE Pure-Rust 8-language AST/IFDS/SMT analysis.
    let analyzer_bin = resolve_fdai_code_analyzer_binary(repo_root).map(|(p, _)| p);
    if let Some(bin_path) = analyzer_bin {
        match run_fdai_code_analyzer_lane(&bin_path, repo_root, &scan_dir, repo_id, &commit_sha)
            .await
        {
            Ok(deep_findings) => {
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-code-analyzer"),
                    installed: true,
                    succeeded: true,
                    findings_count: deep_findings.len(),
                    reason_code: None,
                });
                rule_findings.extend(deep_findings);
            }
            Err(reason) => {
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-code-analyzer"),
                    installed: true,
                    succeeded: false,
                    findings_count: 0,
                    reason_code: Some(reason),
                });
            }
        }
    } else {
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: String::from("fdai-code-analyzer"),
            installed: false,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(String::from("not_installed")),
        });
    }

    // Corroborate multi-producer findings (Pure-Rust SAST/Secrets/IaC + Semgrep/Opengrep + Deep Semantic IFDS)
    // BEFORE appending bulk Trivy SCA advisories so SAST/IaC/Secret findings are never crowded out.
    let mut truncated_findings_count: usize = 0;
    let corroborated_rules = merge_and_corroborate_findings(rule_findings);
    if corroborated_rules.len() > 150 {
        truncated_findings_count += corroborated_rules.len() - 150;
    }
    for rf in corroborated_rules.into_iter().take(150) {
        raw_issues.push(rf.to_json("live-scan"));
    }

    // 3c. Trivy (`trivy fs --format json --scanners vuln,secret,misconfig,license --quiet`) if installed.
    if let Some(trivy_bin) = find_binary("trivy", &["/usr/local/bin/trivy", "/usr/bin/trivy"]) {
        match run_trivy_fs_lane(&trivy_bin, &scan_dir, repo_id, &commit_sha, &forbidden_licenses).await {
            Ok((t_issues, t_sbom, t_secrets)) => {
                secrets_count += t_secrets;
                let t_len = t_issues.len();
                if t_len > 200 {
                    truncated_findings_count += t_len - 200;
                }
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("trivy"),
                    installed: true,
                    succeeded: true,
                    findings_count: t_len,
                    reason_code: None,
                });
                raw_issues.extend(t_issues.into_iter().take(200));
                sbom_rows.extend(t_sbom);
            }
            Err(reason) => {
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("trivy"),
                    installed: true,
                    succeeded: false,
                    findings_count: 0,
                    reason_code: Some(reason),
                });
            }
        }
    } else {
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: String::from("trivy"),
            installed: false,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(String::from("not_installed")),
        });
    }

    // 3d. Honest availability accounting for optional external binaries (never fabricate!).
    for (id, paths) in [
        ("gitleaks", &["/usr/local/bin/gitleaks", "/usr/bin/gitleaks"][..]),
        ("osv-scanner", &["/usr/local/bin/osv-scanner", "/usr/bin/osv-scanner"][..]),
    ] {
        let installed = find_binary(id, paths).is_some();
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: id.to_string(),
            installed,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(if installed {
                String::from("deferred_to_deep_lane")
            } else {
                String::from("not_installed")
            }),
        });
    }

    // 4. Deduplicate & corroborate across JSON producers (e.g., fdai-rust-secrets + Trivy),
    //    join Code-to-Cloud reachability & compute 5-axis priority.
    let mut seen_fp: BTreeSet<String> = BTreeSet::new();
    let mut loc_class_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut curr_fps: Vec<String> = Vec::new();
    let mut deduped_issues: Vec<Value> = Vec::new();
    let reach_repo = evaluate_code_to_cloud_reachability(repo_id, None, &workloads);

    for mut item in raw_issues {
        if deduped_issues.len() >= MAX_SCAN_ISSUES {
            truncated_findings_count += 1;
            continue;
        }
        let fp = item
            .get("fingerprint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if fp.is_empty() || !seen_fp.insert(fp.clone()) {
            continue;
        }
        let fpath = item
            .get("file_path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .replace('\\', "/");
        let sline = item.get("start_line").and_then(Value::as_i64).unwrap_or(0);
        let wclass = canonical_weakness_class(
            item.get("weakness_class").and_then(Value::as_str).unwrap_or(""),
        );
        let rule_id = item
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let loc_key = if !fpath.is_empty() && sline > 0 && !wclass.is_empty() {
            if wclass == "vulnerable_dependency" {
                let adv = item
                    .get("advisory_ids")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .unwrap_or(&rule_id)
                    .to_ascii_lowercase();
                let pkg_k = item
                    .get("package_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                Some(format!("{fpath}|{sline}|{wclass}|{adv}|{pkg_k}"))
            } else {
                Some(format!("{fpath}|{sline}|{wclass}"))
            }
        } else {
            None
        };
        if let Some(ref lk) = loc_key {
            if let Some(&existing_i) = loc_class_idx.get(lk) {
                if let Some(Value::Object(ref mut ex_map)) = deduped_issues.get_mut(existing_i) {
                    let new_prods: Vec<String> = item
                        .get("producers")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut merged_prods: Vec<String> = ex_map
                        .get("producers")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    for p in new_prods {
                        if !merged_prods.iter().any(|ep| ep.eq_ignore_ascii_case(&p)) {
                            merged_prods.push(p);
                        }
                    }
                    let promoted_corroborated = merged_prods.len() >= 2
                        && ex_map.get("confidence").and_then(Value::as_str) == Some("reported");
                    if promoted_corroborated {
                        ex_map.insert("confidence".to_string(), json!("corroborated"));
                    }
                    ex_map.insert("producers".to_string(), json!(merged_prods));
                    if promoted_corroborated {
                        recompute_corroborated_priority(ex_map, &reach_repo);
                    }
                }
                continue;
            }
        }
        curr_fps.push(fp);
        let pkg = item.get("package_name").and_then(Value::as_str);
        let reach = if pkg.is_some() {
            evaluate_code_to_cloud_reachability(repo_id, pkg, &workloads)
        } else {
            reach_repo.clone()
        };
        let sev = item
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium");
        let conf = item
            .get("confidence")
            .and_then(Value::as_str)
            .unwrap_or("reported");
        let kev = item
            .get("known_exploited")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let epss = item.get("epss_score").and_then(Value::as_f64);
        let prio = compute_enterprise_priority(sev, conf, kev, epss, &reach);
        if let Value::Object(ref mut map) = item {
            map.insert("priority".to_string(), json!(prio.priority));
            map.insert("sla_due_days".to_string(), json!(prio.sla_due_days));
            map.insert("risk_score_100".to_string(), json!(prio.risk_score_100));
            map.insert("priority_rationale".to_string(), json!(prio.rationale));
            map.insert(
                "reachability".to_string(),
                json!({
                    "deployed": reach.deployed,
                    "internet_exposed": reach.internet_exposed,
                    "waf_mitigated": reach.waf_mitigated,
                    "matched_workloads": reach.matched_workloads,
                    "exposure_label": reach.exposure_label,
                    "unless_guards": reach.unless_guards
                }),
            );
        }
        if let Some(lk) = loc_key {
            loc_class_idx.insert(lk, deduped_issues.len());
        }
        deduped_issues.push(item);
    }

    // Deduplicate SBOM components by purl.
    let mut seen_purl: BTreeSet<String> = BTreeSet::new();
    let mut deduped_sbom: Vec<Value> = Vec::new();
    for mut comp in sbom_rows {
        if deduped_sbom.len() >= MAX_SBOM_COMPONENTS {
            break;
        }
        let purl = comp
            .get("purl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if purl.is_empty() || !seen_purl.insert(purl) {
            continue;
        }
        if let Value::Object(ref mut map) = comp {
            map.insert(
                "deployed_workloads".to_string(),
                json!(reach_repo.matched_workloads),
            );
        }
        deduped_sbom.push(comp);
    }

    let diff_cov = compute_scan_diff_and_coverage(&prev_fps, &curr_fps, &lane_statuses);
    let duration_ms = started.elapsed().as_millis() as i64;
    let effective_coverage_complete =
        diff_cov.coverage_complete && !files_limit_reached && truncated_findings_count == 0;
    let status = if effective_coverage_complete {
        "completed"
    } else {
        "partial"
    };

    let coverage_receipt = json!({
        "coverage_complete": effective_coverage_complete,
        "missing_scanners": diff_cov.missing_scanners,
        "failed_scanners": diff_cov.failed_scanners,
        "files_scanned": files_scanned,
        "files_limit_reached": files_limit_reached,
        "truncated_findings_count": truncated_findings_count,
        "lanes": lane_statuses.iter().map(|l| json!({
            "scanner_id": l.scanner_id,
            "installed": l.installed,
            "succeeded": l.succeeded,
            "findings_count": l.findings_count,
            "reason_code": l.reason_code
        })).collect::<Vec<Value>>()
    });
    let diff_summary = json!({
        "new_count": diff_cov.new_count,
        "fixed_count": diff_cov.fixed_count,
        "persisting_count": diff_cov.persisting_count,
        "previous_count": prev_fps.len(),
        "current_count": curr_fps.len()
    });

    // 5. Persist scan run, SBOM rows, and repository metadata to PostgreSQL.
    let insert_run_sql = format!(
        "INSERT INTO code_security_scan_run \
         (run_id, repo_id, commit_sha, git_ref, trigger_kind, status, prepared_digest, \
          coverage_complete, coverage_receipt, diff_summary, issues_count, sbom_count, \
          secrets_count, issues_json, duration_ms, actor_oid, started_at, completed_at) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb, {}, {}, {}, {}::jsonb, {}, {}, NOW(), NOW());",
        pg_quote_literal(&run_id),
        pg_quote_literal(repo_id),
        pg_quote_literal(&commit_sha),
        pg_quote_literal(git_ref),
        pg_quote_literal(&trigger_kind),
        pg_quote_literal(status),
        pg_quote_literal(&prepared_digest),
        if effective_coverage_complete { "TRUE" } else { "FALSE" },
        pg_quote_literal(&coverage_receipt.to_string()),
        pg_quote_literal(&diff_summary.to_string()),
        deduped_issues.len(),
        deduped_sbom.len(),
        secrets_count,
        pg_quote_literal(&Value::Array(deduped_issues.clone()).to_string()),
        duration_ms,
        pg_quote_literal(actor),
    );
    db.execute_code_security_dml(&insert_run_sql).await?;

    let upd_repo_sql = format!(
        "UPDATE code_security_repository \
         SET last_scan_run_id = {}, last_commit_sha = {}, last_scanned_at = NOW(), updated_at = NOW() \
         WHERE repo_id = {};",
        pg_quote_literal(&run_id),
        pg_quote_literal(&commit_sha),
        pg_quote_literal(repo_id),
    );
    let _ = db.execute_code_security_dml(&upd_repo_sql).await;

    // Replace latest SBOM components atomically inside a transaction.
    let mut sbom_persisted = true;
    if !deduped_sbom.is_empty() {
        let mut batch_sql = format!(
            "BEGIN; DELETE FROM code_security_sbom_component WHERE repo_id = {}; ",
            pg_quote_literal(repo_id)
        );
        batch_sql.push_str(
            "INSERT INTO code_security_sbom_component \
             (run_id, repo_id, purl, name, version, ecosystem, license_spdx, license_forbidden, \
              direct, vex_status, vulnerability_ids, deployed_workloads) VALUES ",
        );
        for (idx, comp) in deduped_sbom.iter().enumerate() {
            if idx > 0 {
                batch_sql.push(',');
            }
            let purl = comp.get("purl").and_then(Value::as_str).unwrap_or("");
            let name = comp.get("name").and_then(Value::as_str).unwrap_or("");
            let ver = comp.get("version").and_then(Value::as_str).unwrap_or("");
            let eco = comp.get("ecosystem").and_then(Value::as_str).unwrap_or("");
            let lic = comp.get("license_spdx").and_then(Value::as_str).unwrap_or("UNKNOWN");
            let lic_forb = comp.get("license_forbidden").and_then(Value::as_bool).unwrap_or(false);
            let direct = comp.get("direct").and_then(Value::as_bool).unwrap_or(true);
            let vex = comp.get("vex_status").and_then(Value::as_str).unwrap_or("under_investigation");
            let vulns = comp
                .get("vulnerability_ids")
                .cloned()
                .unwrap_or_else(|| json!([]));
            let dw = comp
                .get("deployed_workloads")
                .cloned()
                .unwrap_or_else(|| json!([]));
            batch_sql.push_str(&format!(
                "({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb)",
                pg_quote_literal(&run_id),
                pg_quote_literal(repo_id),
                pg_quote_literal(purl),
                pg_quote_literal(name),
                pg_quote_literal(ver),
                pg_quote_literal(eco),
                pg_quote_literal(lic),
                if lic_forb { "TRUE" } else { "FALSE" },
                if direct { "TRUE" } else { "FALSE" },
                pg_quote_literal(vex),
                pg_quote_literal(&vulns.to_string()),
                pg_quote_literal(&dw.to_string()),
            ));
        }
        batch_sql.push_str("; COMMIT;");
        if db.execute_code_security_dml(&batch_sql).await.is_err() {
            sbom_persisted = false;
        }
    }

    // 6. Auto-promote any `fix_claimed` adjudications that disappeared in this independent rescan.
    let curr_issue_ids: BTreeSet<String> = deduped_issues
        .iter()
        .filter_map(|it| it.get("issue_id").and_then(Value::as_str).map(ToOwned::to_owned))
        .collect();
    let promoted_verified_count =
        promote_rescan_verified_claims(db, repo_id, &run_id, &curr_issue_ids).await;

    Ok(json!({
        "run_id": run_id,
        "repo_id": repo_id,
        "commit_sha": commit_sha,
        "git_ref": git_ref,
        "trigger_kind": trigger_kind,
        "status": status,
        "prepared_digest": prepared_digest,
        "coverage_complete": diff_cov.coverage_complete,
        "coverage_receipt": coverage_receipt,
        "diff_summary": diff_summary,
        "issues_count": deduped_issues.len(),
        "sbom_count": deduped_sbom.len(),
        "sbom_persisted": sbom_persisted,
        "promoted_verified_fixed_count": promoted_verified_count,
        "secrets_count": secrets_count,
        "duration_ms": duration_ms,
        "reachability": {
            "deployed": reach_repo.deployed,
            "internet_exposed": reach_repo.internet_exposed,
            "waf_mitigated": reach_repo.waf_mitigated,
            "matched_workloads": reach_repo.matched_workloads,
            "exposure_label": reach_repo.exposure_label,
            "unless_guards": reach_repo.unless_guards
        }
    }))
}

async fn promote_rescan_verified_claims(
    db: &DbHandle,
    repo_id: &str,
    run_id: &str,
    curr_issue_ids: &BTreeSet<String>,
) -> usize {
    let sql = format!(
        "SELECT DISTINCT ON (issue_id) issue_id, decision \
         FROM code_security_adjudication \
         WHERE repo_id = {} ORDER BY issue_id, created_at DESC LIMIT 200",
        pg_quote_literal(repo_id)
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return 0;
    };
    let mut promoted = 0_usize;
    for r in &res.rows {
        let iid = cell_str(r, 0);
        let dec = cell_str(r, 1);
        if dec == "fix_claimed" && !iid.is_empty() && !curr_issue_ids.contains(&iid) {
            let adj_id = format!("adj-verify-{}-{}", short_digest_id(&deterministic_hex_digest(&[run_id, &iid])), now_epoch_ms());
            let digest = deterministic_hex_digest(&[&adj_id, &iid, "verified_fixed", run_id]);
            let rationale = format!("Independent rescan {run_id} confirmed issue absent");
            let ins_sql = format!(
                "INSERT INTO code_security_adjudication \
                 (adjudication_id, issue_id, repo_id, decision, rationale, actor_oid, approver_oid, \
                  assignee, expires_at, requires_rescan_verification, audit_digest) \
                 VALUES ({}, {}, {}, 'verified_fixed', {}, 'rescan-verifier', '', '', NULL, FALSE, {});",
                pg_quote_literal(&adj_id),
                pg_quote_literal(&iid),
                pg_quote_literal(repo_id),
                pg_quote_literal(&rationale),
                pg_quote_literal(&digest),
            );
            if db.execute_code_security_dml(&ins_sql).await.is_ok() {
                promoted += 1;
            }
        }
    }
    promoted
}

async fn resolve_git_commit_sha(scan_dir: &Path, git_ref: &str) -> String {
    if !is_safe_git_ref(git_ref) {
        return String::from("invalid-git-ref-rejected");
    }
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new("git")
            .arg("-C")
            .arg(scan_dir)
            .arg("rev-parse")
            .arg("--verify")
            .arg("--end-of-options")
            .arg(git_ref)
            .output(),
    )
    .await;
    if let Ok(Ok(o)) = out {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::from("working-tree-uncommitted")
}

async fn fetch_latest_run_fingerprints(db: &DbHandle, repo_id: &str) -> Vec<String> {
    let sql = format!(
        "SELECT issues_json::text FROM code_security_scan_run \
         WHERE repo_id = {} ORDER BY started_at DESC LIMIT 1",
        pg_quote_literal(repo_id)
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return Vec::new();
    };
    let Some(r) = res.rows.first() else {
        return Vec::new();
    };
    let arr = parse_json_cell(r, 0);
    arr.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|it| it.get("fingerprint").and_then(Value::as_str).map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

async fn run_trivy_fs_lane(
    trivy_bin: &str,
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> Result<(Vec<Value>, Vec<Value>, usize), String> {
    let run_once = |scanners: &'static str| async move {
        tokio::time::timeout(
            Duration::from_secs(28),
            Command::new(trivy_bin)
                .arg("fs")
                .arg("--format")
                .arg("json")
                .arg("--scanners")
                .arg(scanners)
                .arg("--skip-db-update")
                .arg("--skip-java-db-update")
                .arg("--skip-dirs")
                .arg("target,.git,node_modules,_archive,.venv,.venv-312,rule-catalog,docs,site,mocks,eval,benchmarks_rs,tests")
                .arg("--quiet")
                .arg("--offline-scan")
                .arg(scan_dir)
                .output(),
        )
        .await
    };

    let primary = run_once("vuln,secret,misconfig,license").await;
    let out = match primary {
        Ok(Ok(o)) if o.status.success() && !o.stdout.is_empty() => o,
        _ => {
            // Graceful fallback when local offline vulnerability DB is uncached:
            // still execute secret, misconfig, and license scanners cleanly.
            run_once("secret,misconfig,license")
                .await
                .map_err(|_| String::from("trivy_timeout"))?
                .map_err(|_| String::from("trivy_exec_failed"))?
        }
    };

    if !out.status.success() && out.stdout.is_empty() {
        return Err(String::from("trivy_offline_db_unavailable"));
    }
    let parsed: Value =
        serde_json::from_slice(&out.stdout).map_err(|_| String::from("trivy_json_parse_failed"))?;
    let mut issues: Vec<Value> = Vec::new();
    let mut sbom: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    if let Some(results) = parsed.get("Results").and_then(Value::as_array) {
        for target in results {
            let target_path = target.get("Target").and_then(Value::as_str).unwrap_or("");
            let target_type = target.get("Type").and_then(Value::as_str).unwrap_or("deps");

            if let Some(vulns) = target.get("Vulnerabilities").and_then(Value::as_array) {
                for v in vulns.iter().take(120) {
                    let cve = v.get("VulnerabilityID").and_then(Value::as_str).unwrap_or("CVE-UNKNOWN");
                    let pkg = v.get("PkgName").and_then(Value::as_str).unwrap_or("");
                    let ver = v.get("InstalledVersion").and_then(Value::as_str).unwrap_or("");
                    let fixed = v.get("FixedVersion").and_then(Value::as_str).unwrap_or("");
                    let sev = v
                        .get("Severity")
                        .and_then(Value::as_str)
                        .unwrap_or("medium")
                        .to_ascii_lowercase();
                    let title = v
                        .get("Title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(cve);
                    let fp = deterministic_hex_digest(&[repo_id, target_path, cve, pkg]);
                    issues.push(json!({
                        "issue_id": format!("CS-TRIVY-{}", short_digest_id(&fp)),
                        "fingerprint": fp,
                        "repo": repo_id,
                        "commit_sha": commit_sha,
                        "rule_id": cve,
                        "weakness_class": "vulnerable-dependency",
                        "title": format!("{cve}: {pkg} ({ver}) — {title}"),
                        "file_path": target_path,
                        "start_line": 1,
                        "package_name": pkg,
                        "installed_version": ver,
                        "fixed_version": fixed,
                        "severity": sev,
                        "confidence": "reported",
                        "known_exploited": false,
                        "producers": ["trivy"],
                        "language": target_type,
                        "observed_at": "live-scan"
                    }));
                    let purl = format!("pkg:{target_type}/{pkg}@{ver}");
                    sbom.push(json!({
                        "purl": purl,
                        "name": pkg,
                        "version": ver,
                        "ecosystem": target_type,
                        "license_spdx": "UNKNOWN",
                        "license_forbidden": false,
                        "direct": true,
                        "vex_status": "affected",
                        "vulnerability_ids": [cve]
                    }));
                }
            }

            if let Some(secs) = target.get("Secrets").and_then(Value::as_array) {
                for s in secs.iter().take(40) {
                    let rid = s.get("RuleID").and_then(Value::as_str).unwrap_or("secret-detected");
                    let raw = s.get("Match").and_then(Value::as_str).unwrap_or("");
                    let line = s.get("StartLine").and_then(Value::as_i64).unwrap_or(1);
                    let masked = mask_and_classify_secret(rid, raw);
                    secrets_count += 1;
                    let fp = deterministic_hex_digest(&[repo_id, target_path, rid, &line.to_string()]);
                    issues.push(json!({
                        "issue_id": format!("CS-SEC-{}", short_digest_id(&fp)),
                        "fingerprint": fp,
                        "repo": repo_id,
                        "commit_sha": commit_sha,
                        "rule_id": rid,
                        "weakness_class": "hardcoded-secret",
                        "title": format!("시크릿 노출 의심 ({}) · {}", masked.secret_kind, masked.masked_preview),
                        "file_path": target_path,
                        "start_line": line,
                        "severity": "critical",
                        "confidence": "reported",
                        "known_exploited": false,
                        "active_secret": masked.requires_live_validity_check,
                        "requires_keyvault_rotation_hil": masked.requires_keyvault_rotation_hil,
                        "producers": ["trivy"],
                        "language": "Secrets",
                        "observed_at": "live-scan"
                    }));
                }
            }

            if let Some(misconfigs) = target.get("Misconfigurations").and_then(Value::as_array) {
                for m in misconfigs.iter().take(60) {
                    let status = m.get("Status").and_then(Value::as_str).unwrap_or("FAIL");
                    if status.eq_ignore_ascii_case("PASS") {
                        continue;
                    }
                    let mid = m
                        .get("ID")
                        .and_then(Value::as_str)
                        .unwrap_or("TRIVY-MISCONFIG");
                    let title = m
                        .get("Title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(mid);
                    let sev = m
                        .get("Severity")
                        .and_then(Value::as_str)
                        .unwrap_or("medium")
                        .to_ascii_lowercase();
                    let line = m
                        .pointer("/CauseMetadata/StartLine")
                        .and_then(Value::as_i64)
                        .unwrap_or(1)
                        .max(1);
                    let fp = deterministic_hex_digest(&[
                        repo_id,
                        target_path,
                        mid,
                        &line.to_string(),
                    ]);
                    issues.push(json!({
                        "issue_id": format!("CS-TRIVY-CFG-{}", short_digest_id(&fp)),
                        "fingerprint": fp,
                        "repo": repo_id,
                        "commit_sha": commit_sha,
                        "rule_id": mid,
                        "weakness_class": "insecure_configuration",
                        "title": format!("[Trivy config] {mid}: {title} ({target_path}:{line})"),
                        "file_path": target_path,
                        "start_line": line,
                        "severity": sev,
                        "confidence": "reported",
                        "known_exploited": false,
                        "producers": ["Trivy config"],
                        "language": detect_language(target_path),
                        "observed_at": "live-scan"
                    }));
                }
            }

            if let Some(lics) = target.get("Licenses").and_then(Value::as_array) {
                for l in lics.iter().take(60) {
                    let pkg = l.get("PkgName").and_then(Value::as_str).unwrap_or("package");
                    let lic_name = l.get("Name").and_then(Value::as_str).unwrap_or("UNKNOWN");
                    let purl = format!("pkg:{target_type}/{pkg}");
                    let verdict = evaluate_sbom_license_policy(&purl, lic_name, forbidden_licenses);
                    sbom.push(json!({
                        "purl": purl,
                        "name": pkg,
                        "version": "",
                        "ecosystem": target_type,
                        "license_spdx": verdict.license_spdx,
                        "license_forbidden": verdict.forbidden,
                        "direct": true,
                        "vex_status": "not_affected",
                        "vulnerability_ids": []
                    }));
                }
            }
        }
    }

    Ok((issues, sbom, secrets_count))
}

/// Pure-Rust bounded read-only lane: extracts real SBOM packages from `Cargo.lock` and runs
/// `fdai_domain_core::code_security_rules` (Secrets + IaC/CI + Core SAST CWE rules) with zero
/// plaintext secret leakage, deterministic sorted BFS traversal, and strict symlink protection.
fn run_pure_rust_deterministic_lane(
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> (Vec<RuleFinding>, Vec<Value>, usize, usize, bool) {
    let mut findings: Vec<RuleFinding> = Vec::new();
    let mut sbom: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    // 1. Parse Cargo.lock for real Rust SBOM components (never fabricate license strings).
    let cargo_lock = scan_dir.join("Cargo.lock");
    if let Ok(raw) = std::fs::read_to_string(&cargo_lock) {
        let mut cur_name = String::new();
        let mut cur_ver = String::new();
        for line in raw.lines() {
            let t = line.trim();
            if t == "[[package]]" {
                if !cur_name.is_empty() && sbom.len() < MAX_SBOM_COMPONENTS {
                    let purl = format!("pkg:cargo/{cur_name}@{cur_ver}");
                    let v = evaluate_sbom_license_policy(&purl, "UNKNOWN", forbidden_licenses);
                    sbom.push(json!({
                        "purl": purl,
                        "name": cur_name,
                        "version": cur_ver,
                        "ecosystem": "cargo",
                        "license_spdx": v.license_spdx,
                        "license_forbidden": v.forbidden,
                        "direct": true,
                        "vex_status": "under_investigation",
                        "vulnerability_ids": []
                    }));
                }
                cur_name.clear();
                cur_ver.clear();
            } else if let Some(rest) = t.strip_prefix("name = ") {
                cur_name = rest.trim_matches('"').to_string();
            } else if let Some(rest) = t.strip_prefix("version = ") {
                cur_ver = rest.trim_matches('"').to_string();
            }
        }
        if !cur_name.is_empty() && sbom.len() < MAX_SBOM_COMPONENTS {
            let purl = format!("pkg:cargo/{cur_name}@{cur_ver}");
            let v = evaluate_sbom_license_policy(&purl, "UNKNOWN", forbidden_licenses);
            sbom.push(json!({
                "purl": purl,
                "name": cur_name,
                "version": cur_ver,
                "ecosystem": "cargo",
                "license_spdx": v.license_spdx,
                "license_forbidden": v.forbidden,
                "direct": true,
                "vex_status": "under_investigation",
                "vulnerability_ids": []
            }));
        }
    }

    // 2. Bounded deterministic BFS (VecDeque) read-only walk for SAST, Secrets, and IaC/CI rules.
    // Ensures balanced subsystem coverage and strictly skips every symlink.
    let mut queue: VecDeque<PathBuf> = VecDeque::from([scan_dir.to_path_buf()]);
    let mut visited: usize = 0;
    let mut files_limit_reached = false;
    while let Some(dir) = queue.pop_front() {
        if visited >= MAX_SCAN_FILES {
            files_limit_reached = true;
            break;
        }
        if findings.len() >= 150 {
            break;
        }
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = read_dir.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if visited >= MAX_SCAN_FILES {
                files_limit_reached = true;
                break;
            }
            if findings.len() >= 150 {
                break;
            }
            let Ok(sym_meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if sym_meta.file_type().is_symlink() {
                continue;
            }
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let allow_hidden = fname == ".github" || fname.starts_with(".env");
            if (fname.starts_with('.') && !allow_hidden)
                || matches!(
                    fname.as_str(),
                    "target"
                        | "node_modules"
                        | "_archive"
                        | "dist"
                        | "build"
                        | "__pycache__"
                        | "site"
                        | "docs"
                        | "mocks"
                        | "eval"
                        | "benchmarks_rs"
                        | "rule-catalog"
                )
            {
                continue;
            }
            if sym_meta.is_dir() {
                if queue.len() < 400 {
                    queue.push_back(path);
                }
                continue;
            }
            let lower = fname.to_ascii_lowercase();
            let is_supported = lower.ends_with(".rs")
                || lower.ends_with(".py")
                || lower.ends_with(".ts")
                || lower.ends_with(".tsx")
                || lower.ends_with(".js")
                || lower.ends_with(".jsx")
                || lower.ends_with(".mjs")
                || lower.ends_with(".go")
                || lower.ends_with(".java")
                || lower.ends_with(".tf")
                || lower.ends_with(".tfvars")
                || lower.ends_with(".yaml")
                || lower.ends_with(".yml")
                || lower.ends_with(".json")
                || lower.ends_with(".toml")
                || lower.ends_with(".sh")
                || lower == "dockerfile"
                || lower.ends_with(".dockerfile")
                || lower.starts_with("dockerfile.")
                || lower.starts_with(".env");
            if !is_supported || sym_meta.len() > MAX_FILE_BYTES {
                continue;
            }
            let rel = path
                .strip_prefix(scan_dir)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| fname.clone());
            if is_skippable_scan_path(&rel) {
                continue;
            }
            visited += 1;
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            let file_hits = scan_file_deterministic(repo_id, commit_sha, &rel, &content);
            for hit in file_hits {
                if hit.category == "secret" {
                    secrets_count += 1;
                }
                findings.push(hit);
                if findings.len() >= 150 {
                    break;
                }
            }
        }
    }

    (findings, sbom, secrets_count, visited, files_limit_reached)
}

/// Runs the standalone Pure-Rust `fdai-code-analyzer` deep semantic IFDS/WCOJ/SMT engine
/// (read-only, bounded timeout/RSS/output, SARIF 2.1.0 with `codeFlows` ingested via `parse_sarif_2_1_0`).
async fn run_fdai_code_analyzer_lane(
    bin_path: &str,
    repo_root: &Path,
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
) -> Result<Vec<RuleFinding>, String> {
    let mut cmd = Command::new(bin_path);
    cmd.arg("scan")
        .arg("--format")
        .arg("sarif")
        .arg("--max-rss-mb")
        .arg("1024")
        .arg("--timeout-ms")
        .arg("30000");

    let mad_path = repo_root.join("tools/fdai-code-analyzer/rules/default-mad.yml");
    if std::fs::symlink_metadata(&mad_path)
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
    {
        cmd.arg("--mad").arg(&mad_path);
    }
    cmd.arg("--").arg(scan_dir);

    let out = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| String::from("fdai_code_analyzer_timeout"))?
        .map_err(|_| String::from("fdai_code_analyzer_exec_failed"))?;

    if !out.status.success() && out.stdout.is_empty() {
        return Err(String::from("fdai_code_analyzer_nonzero_exit"));
    }
    if out.stdout.len() > MAX_ANALYZER_OUTPUT_BYTES {
        return Err(String::from("fdai_code_analyzer_output_too_large"));
    }
    let sarif_text =
        String::from_utf8(out.stdout).map_err(|_| String::from("fdai_code_analyzer_utf8_error"))?;
    let summary = parse_sarif_2_1_0(&sarif_text, repo_id, commit_sha, 200)?;
    let filtered: Vec<RuleFinding> = summary
        .findings
        .into_iter()
        .filter(|f| !is_skippable_scan_path(&f.file_path))
        .map(|mut f| {
            f.category = String::from("sast");
            f
        })
        .collect();
    Ok(filtered)
}

/// Imports an external SARIF 2.1.0 report (e.g., CodeQL, GitHub Actions, CI) into
/// `code_security_scan_run` with reachability enrichment and 5-axis enterprise priority,
/// without executing or bundling any third-party scanner engine.
pub async fn import_sarif_report(
    db: &DbHandle,
    req: &ImportSarifRequest,
) -> Result<Value, String> {
    let repo_id = req.repo_id.trim();
    if !is_safe_identifier(repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    if req.sarif_json.trim().is_empty() {
        return Err(String::from("empty_sarif_payload"));
    }
    if req.sarif_json.len() > MAX_SARIF_IMPORT_BYTES {
        return Err(String::from("sarif_payload_too_large"));
    }
    let _scan_permit = code_scan_semaphore()
        .try_acquire()
        .map_err(|_| String::from("scan_capacity_busy"))?;
    let commit_sha = req
        .commit_sha
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && is_safe_git_ref(s))
        .unwrap_or("sarif-import");
    let actor = req
        .actor_oid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");

    let started = Instant::now();
    let parsed = parse_sarif_2_1_0(&req.sarif_json, repo_id, commit_sha, 250)?;
    let workloads = fetch_live_ontology_workloads(db).await;
    let reach_repo = evaluate_code_to_cloud_reachability(repo_id, None, &workloads);
    let prev_fps = fetch_latest_run_fingerprints(db, repo_id).await;

    let merged = merge_and_corroborate_findings(parsed.findings);
    let mut curr_fps: Vec<String> = Vec::new();
    let mut issues_json: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    for rf in merged {
        if rf.active_secret {
            secrets_count += 1;
        }
        curr_fps.push(rf.fingerprint.clone());
        let prio = compute_enterprise_priority(&rf.severity, &rf.confidence, false, None, &reach_repo);
        let mut item = rf.to_json("live-scan");
        if let Value::Object(ref mut map) = item {
            map.insert("priority".to_string(), json!(prio.priority));
            map.insert("sla_due_days".to_string(), json!(prio.sla_due_days));
            map.insert("risk_score_100".to_string(), json!(prio.risk_score_100));
            map.insert("priority_rationale".to_string(), json!(prio.rationale));
            map.insert(
                "reachability".to_string(),
                json!({
                    "deployed": reach_repo.deployed,
                    "internet_exposed": reach_repo.internet_exposed,
                    "waf_mitigated": reach_repo.waf_mitigated,
                    "matched_workloads": reach_repo.matched_workloads,
                    "exposure_label": reach_repo.exposure_label,
                    "unless_guards": reach_repo.unless_guards
                }),
            );
        }
        issues_json.push(item);
    }

    let lane_statuses = vec![ScannerLaneStatus {
        scanner_id: format!("sarif:{}", parsed.tool_name.to_ascii_lowercase()),
        installed: true,
        succeeded: true,
        findings_count: issues_json.len(),
        reason_code: None,
    }];
    let diff_cov = compute_scan_diff_and_coverage(&prev_fps, &curr_fps, &lane_statuses);
    let prepared_digest = deterministic_hex_digest(&[
        repo_id,
        commit_sha,
        &parsed.tool_name,
        &parsed.sarif_version,
        &issues_json.len().to_string(),
        &parsed.rejected_count.to_string(),
    ]);
    let run_id = format!(
        "sarif-{}-{}-{}",
        repo_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(16)
            .collect::<String>(),
        now_epoch_ms(),
        short_digest_id(&prepared_digest),
    );
    let duration_ms = started.elapsed().as_millis() as i64;
    let coverage_complete = parsed.rejected_count == 0;
    let run_status = if coverage_complete { "completed" } else { "partial" };
    let coverage_receipt = json!({
        "source_kind": "sarif_import",
        "coverage_complete": coverage_complete,
        "missing_scanners": [],
        "failed_scanners": [],
        "truncated_findings_count": parsed.rejected_count,
        "sarif_import": {
            "tool_name": parsed.tool_name,
            "sarif_version": parsed.sarif_version,
            "total_raw_results": parsed.total_raw_results,
            "accepted_count": parsed.accepted_count,
            "rejected_count": parsed.rejected_count
        },
        "lanes": [{
            "scanner_id": format!("sarif:{}", parsed.tool_name),
            "installed": true,
            "succeeded": true,
            "findings_count": issues_json.len(),
            "reason_code": if coverage_complete { Value::Null } else { json!("partial_rejected_or_capped") }
        }]
    });
    let diff_summary = json!({
        "new_count": diff_cov.new_count,
        "fixed_count": diff_cov.fixed_count,
        "persisting_count": diff_cov.persisting_count,
        "previous_count": prev_fps.len(),
        "current_count": curr_fps.len()
    });

    // Ensure FK parent row exists in code_security_repository before inserting scan_run.
    let ensure_repo_sql = format!(
        "INSERT INTO code_security_repository \
         (repo_id, display_name, scm_provider, remote_url, local_path, default_branch, exposure_tier) \
         VALUES ({}, {}, 'github', '', '', 'main', 'internal') \
         ON CONFLICT (repo_id) DO NOTHING;",
        pg_quote_literal(repo_id),
        pg_quote_literal(repo_id),
    );
    db.execute_code_security_dml(&ensure_repo_sql).await?;

    let insert_run_sql = format!(
        "INSERT INTO code_security_scan_run \
         (run_id, repo_id, commit_sha, git_ref, trigger_kind, status, prepared_digest, \
          coverage_complete, coverage_receipt, diff_summary, issues_count, sbom_count, \
          secrets_count, issues_json, duration_ms, actor_oid, started_at, completed_at) \
         VALUES ({}, {}, {}, {}, 'manual', {}, {}, {}, {}::jsonb, {}::jsonb, {}, 0, {}, {}::jsonb, {}, {}, NOW(), NOW());",
        pg_quote_literal(&run_id),
        pg_quote_literal(repo_id),
        pg_quote_literal(commit_sha),
        pg_quote_literal(commit_sha),
        pg_quote_literal(run_status),
        pg_quote_literal(&prepared_digest),
        if coverage_complete { "TRUE" } else { "FALSE" },
        pg_quote_literal(&coverage_receipt.to_string()),
        pg_quote_literal(&diff_summary.to_string()),
        issues_json.len(),
        secrets_count,
        pg_quote_literal(&Value::Array(issues_json.clone()).to_string()),
        duration_ms,
        pg_quote_literal(actor),
    );
    db.execute_code_security_dml(&insert_run_sql).await?;

    let upd_repo_sql = format!(
        "UPDATE code_security_repository \
         SET last_scan_run_id = {}, last_commit_sha = {}, last_scanned_at = NOW(), updated_at = NOW() \
         WHERE repo_id = {};",
        pg_quote_literal(&run_id),
        pg_quote_literal(commit_sha),
        pg_quote_literal(repo_id),
    );
    let _ = db.execute_code_security_dml(&upd_repo_sql).await;

    Ok(json!({
        "run_id": run_id,
        "repo_id": repo_id,
        "commit_sha": commit_sha,
        "tool_name": parsed.tool_name,
        "sarif_version": parsed.sarif_version,
        "total_raw_results": parsed.total_raw_results,
        "accepted_count": parsed.accepted_count,
        "rejected_count": parsed.rejected_count,
        "issues_count": issues_json.len(),
        "duration_ms": duration_ms
    }))
}

/// Records an audited Triage adjudication (`triaged`, `in_progress`, `fix_claimed`, `false_positive`,
/// `accepted_risk` with mandatory future TTL, or `reopen`).
pub async fn record_adjudication(
    db: &DbHandle,
    issue_id: &str,
    req: &AdjudicateIssueRequest,
) -> Result<Value, String> {
    let iid = issue_id.trim();
    if iid.len() < 2 || iid.len() > 200 || iid.chars().any(char::is_control) {
        return Err(String::from("invalid_issue_id"));
    }
    if req.rationale.chars().count() > 2000 || req.rationale.chars().any(char::is_control) {
        return Err(String::from("rationale_too_long_or_invalid"));
    }
    if let Some(days) = req.expires_in_days {
        if !(1..=180).contains(&days) {
            return Err(String::from("invalid_expires_in_days"));
        }
    }
    let actor = req
        .actor_oid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");
    let now_s = now_epoch_s();
    let expires_at_epoch_s = req.expires_in_days.map(|d| now_s.saturating_add(d.saturating_mul(86_400)));
    let domain_req = AdjudicationRequest {
        issue_id: iid.to_string(),
        decision: req.decision.clone(),
        rationale: req.rationale.clone(),
        actor_oid: actor.to_string(),
        approver_oid: req.approver_oid.clone(),
        expires_at_epoch_s,
    };
    let outcome = validate_adjudication_transition(&domain_req, now_s);
    if !outcome.accepted {
        return Err(outcome
            .error_reason
            .unwrap_or_else(|| String::from("adjudication_rejected")));
    }

    let adj_id = format!("adj-{}", now_epoch_ms());
    let audit_digest = deterministic_hex_digest(&[
        &adj_id,
        iid,
        &outcome.next_state,
        actor,
        req.rationale.trim(),
    ]);
    let expires_sql = match req.expires_in_days {
        Some(days) if outcome.next_state == "accepted_risk" => {
            format!("NOW() + INTERVAL '{} days'", days.clamp(1, 180))
        }
        _ => String::from("NULL"),
    };
    let sql = format!(
        "INSERT INTO code_security_adjudication \
         (adjudication_id, issue_id, repo_id, decision, rationale, actor_oid, approver_oid, \
          assignee, expires_at, requires_rescan_verification, audit_digest) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {});",
        pg_quote_literal(&adj_id),
        pg_quote_literal(iid),
        pg_quote_literal(req.repo_id.as_deref().unwrap_or("")),
        pg_quote_literal(&outcome.next_state),
        pg_quote_literal(req.rationale.trim()),
        pg_quote_literal(actor),
        pg_quote_literal(req.approver_oid.as_deref().unwrap_or("")),
        pg_quote_literal(req.assignee.as_deref().unwrap_or("")),
        expires_sql,
        if outcome.requires_rescan_verification {
            "TRUE"
        } else {
            "FALSE"
        },
        pg_quote_literal(&audit_digest),
    );
    db.execute_code_security_dml(&sql).await?;

    Ok(json!({
        "recorded": true,
        "adjudication_id": adj_id,
        "issue_id": iid,
        "decision": outcome.next_state,
        "requires_rescan_verification": outcome.requires_rescan_verification,
        "audit_digest": audit_digest,
        "audit_note": outcome.audit_note,
        "expires_in_days": req.expires_in_days
    }))
}

async fn resolve_real_issues_for_pack(
    db: &DbHandle,
    group_id: &str,
    repo_hint: &str,
    requested_ids: &[String],
) -> Vec<EnterpriseIssueSummary> {
    let mut by_id: BTreeMap<String, Value> = BTreeMap::new();
    let runs_sql = "SELECT issues_json::text FROM code_security_scan_run ORDER BY started_at DESC LIMIT 10";
    if let Ok(res) = db.query_single_readonly(runs_sql).await {
        for r in &res.rows {
            if let Some(arr) = parse_json_cell(r, 0).as_array() {
                for it in arr {
                    if let Some(iid) = it.get("issue_id").and_then(Value::as_str) {
                        by_id.entry(iid.to_string()).or_insert_with(|| it.clone());
                    }
                }
            }
        }
    }
    let kv_sql = "SELECT value::text FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
                  AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 5";
    if let Ok(res) = db.query_single_readonly(kv_sql).await {
        for r in &res.rows {
            if let Some(arr) = parse_json_cell(r, 0).get("issues").and_then(Value::as_array) {
                for it in arr {
                    if let Some(iid) = it.get("issue_id").and_then(Value::as_str) {
                        by_id.entry(iid.to_string()).or_insert_with(|| it.clone());
                    }
                }
            }
        }
    }

    requested_ids
        .iter()
        .map(|id| {
            if let Some(found) = by_id.get(id) {
                let sev = found
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("undetermined")
                    .to_ascii_lowercase();
                let prio = found
                    .get("enterprise_priority")
                    .or_else(|| found.get("priority"))
                    .and_then(Value::as_str)
                    .unwrap_or(if sev == "critical" { "P0" } else { "P1" })
                    .to_string();
                EnterpriseIssueSummary {
                    issue_id: id.clone(),
                    fingerprint: found
                        .get("fingerprint")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                    weakness_class: found
                        .get("weakness_class")
                        .and_then(Value::as_str)
                        .unwrap_or(group_id)
                        .to_string(),
                    fix_site: found
                        .get("file_path")
                        .and_then(Value::as_str)
                        .unwrap_or(repo_hint)
                        .to_string(),
                    severity: sev,
                    priority: prio,
                    known_exploited: found
                        .get("known_exploited")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    license_forbidden: found
                        .get("license_forbidden")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    active_secret: found
                        .get("active_secret")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    runtime_exposed: found
                        .pointer("/reachability/internet_exposed")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                }
            } else {
                // Unknown issue IDs fail conservatively as P0 so they cannot bypass PR Gate.
                EnterpriseIssueSummary {
                    issue_id: id.clone(),
                    fingerprint: id.clone(),
                    weakness_class: group_id.to_string(),
                    fix_site: repo_hint.to_string(),
                    severity: String::from("undetermined"),
                    priority: String::from("P0"),
                    known_exploited: false,
                    license_forbidden: false,
                    active_secret: false,
                    runtime_exposed: false,
                }
            }
        })
        .collect()
}

/// Generates an audited Fix Group Remediation Pack & Patch PR 7-Safeguard proposal, strictly
/// enforcing the fail-closed `config/code-security-agent-providers.yaml` export gate, PR Gate,
/// `diff_guard`, `Approver != Executor`, and two-phase audit persistence.
pub async fn generate_remediation_pack(
    db: &DbHandle,
    repo_root: &Path,
    group_id: &str,
    req: &RemediationPackRequest,
) -> Result<(u16, Value), String> {
    let gid = group_id.trim();
    if !is_safe_identifier(gid) {
        return Err(String::from("invalid_group_id"));
    }
    if req.issue_ids.is_empty() {
        return Err(String::from("missing_issue_ids"));
    }
    if req.issue_ids.len() > 100 {
        return Err(String::from("too_many_issue_ids"));
    }
    if req.changed_paths.len() > 100 {
        return Err(String::from("too_many_changed_paths"));
    }
    let actor = req
        .actor_oid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");
    let mode_req = req
        .mode
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| String::from("shadow_draft"));
    let (approved_providers, policy_state) = load_approved_export_providers(repo_root);
    let (policy, _) = fetch_policy(db).await;

    let repo_hint = req.repo_id.as_deref().unwrap_or("repository");
    let real_issues = resolve_real_issues_for_pack(db, gid, repo_hint, &req.issue_ids).await;

    let bundle = build_fix_groups_and_evaluate_export(
        &real_issues,
        &approved_providers,
        req.provider_id.as_deref(),
    );
    let pr_verdict = evaluate_pr_gate_and_patch_safeguards(
        &policy,
        &real_issues,
        &req.changed_paths,
        actor,
        req.approver_oid.as_deref(),
    );

    let wants_external_export = mode_req == "export" || req.provider_id.as_deref().is_some_and(|s| !s.trim().is_empty());
    let (status_code, final_mode, denied_reason) = if wants_external_export && !bundle.export_allowed {
        (403_u16, String::from("export_blocked"), bundle.export_deny_reason.clone())
    } else if !pr_verdict.diff_guard_violations.is_empty() {
        (403_u16, String::from("export_blocked"), Some(pr_verdict.diff_guard_violations.join(", ")))
    } else if mode_req == "patch_pr_proposed" && !pr_verdict.approver_distinct_ok {
        (
            403_u16,
            String::from("export_blocked"),
            Some(String::from("approver_must_differ_from_actor_for_patch_pr")),
        )
    } else if mode_req == "patch_pr_proposed" && pr_verdict.blocked {
        (
            403_u16,
            String::from("export_blocked"),
            Some(format!("pr_gate_enforce_blocked:{}", pr_verdict.violations.join(","))),
        )
    } else if mode_req == "patch_pr_proposed" {
        (200_u16, String::from("patch_pr_proposed"), None)
    } else if wants_external_export {
        (200_u16, String::from("exported"), None)
    } else {
        (200_u16, String::from("shadow_draft"), None)
    };

    let pack_id = format!("pack-{}", now_epoch_ms());
    let pack_digest = deterministic_hex_digest(&[
        &pack_id,
        gid,
        &final_mode,
        actor,
        &req.issue_ids.join(","),
    ]);
    let safeguards = json!({
        "stop_condition": true,
        "tested_rollback": true,
        "blast_radius_limit": req.issue_ids.len().max(1),
        "dry_run_only": true,
        "logical_target_lock": format!("code-security:{gid}"),
        "idempotency_key": pack_digest,
        "two_phase_audit": true,
        "approver_distinct_ok": pr_verdict.approver_distinct_ok,
        "diff_guard_violations": pr_verdict.diff_guard_violations,
        "pr_gate_action": pr_verdict.action,
        "pr_gate_violations": pr_verdict.violations,
        "execution_authority": false
    });
    let payload = json!({
        "pack_id": pack_id,
        "group_id": gid,
        "repo_id": req.repo_id.as_deref().unwrap_or(""),
        "provider_id": req.provider_id.as_deref().unwrap_or(""),
        "provider_policy_state": policy_state,
        "approved_provider_count": bundle.approved_provider_count,
        "export_allowed": status_code == 200,
        "deny_reason": denied_reason,
        "mode": final_mode,
        "issue_ids": req.issue_ids,
        "pack_digest": pack_digest,
        "safeguards": safeguards,
        "rescan_verification_required": true
    });

    let sql = format!(
        "INSERT INTO code_security_remediation_pack \
         (pack_id, group_id, repo_id, provider_id, mode, issue_ids, pack_digest, \
          payload_json, safeguards_json, actor_oid, approver_oid) \
         VALUES ({}, {}, {}, {}, {}, {}::jsonb, {}, {}::jsonb, {}::jsonb, {}, {});",
        pg_quote_literal(&pack_id),
        pg_quote_literal(gid),
        pg_quote_literal(req.repo_id.as_deref().unwrap_or("")),
        pg_quote_literal(req.provider_id.as_deref().unwrap_or("")),
        pg_quote_literal(&final_mode),
        pg_quote_literal(&json!(req.issue_ids).to_string()),
        pg_quote_literal(&pack_digest),
        pg_quote_literal(&payload.to_string()),
        pg_quote_literal(&safeguards.to_string()),
        pg_quote_literal(actor),
        pg_quote_literal(req.approver_oid.as_deref().unwrap_or("")),
    );
    // Two-phase audit: if DB is configured and pack was approved (200), fail closed when audit insert fails.
    if status_code == 200 {
        db.execute_code_security_dml(&sql).await?;
    } else if db.is_configured() {
        let _audit_res = db.execute_code_security_dml(&sql).await;
    }

    Ok((status_code, payload))
}

/// Updates PR Gate (`shadow` / `enforce`) & SLA/License governance policy.
pub async fn update_policy(db: &DbHandle, req: &UpdatePolicyRequest) -> Result<Value, String> {
    let mode = req.pr_gate_mode.trim().to_ascii_lowercase();
    if mode != "shadow" && mode != "enforce" {
        return Err(String::from("pr_gate_mode_must_be_shadow_or_enforce"));
    }
    if let Some(ref lics) = req.forbidden_licenses {
        if lics.len() > 32 || lics.iter().any(|l| l.len() > 64 || l.chars().any(char::is_control)) {
            return Err(String::from("invalid_forbidden_licenses"));
        }
    }
    let p0 = req.sla_p0_days.unwrap_or(3).clamp(1, 30);
    let p1 = req.sla_p1_days.unwrap_or(14).clamp(1, 90);
    let p2 = req.sla_p2_days.unwrap_or(30).clamp(1, 180);
    let p3 = req.sla_p3_days.unwrap_or(90).clamp(1, 365);
    let forbidden = req
        .forbidden_licenses
        .clone()
        .unwrap_or_else(|| vec!["AGPL-3.0".into(), "GPL-3.0".into(), "SSPL-1.0".into()]);
    let actor = req
        .updated_by
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");

    let sql = format!(
        "INSERT INTO code_security_policy \
         (policy_id, pr_gate_mode, block_on_p0, block_on_kev, block_on_active_secret, \
          block_on_forbidden_license, sla_p0_days, sla_p1_days, sla_p2_days, sla_p3_days, \
          forbidden_licenses, updated_by, updated_at) \
         VALUES ('default', {}, {}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}, NOW()) \
         ON CONFLICT (policy_id) DO UPDATE SET \
           pr_gate_mode = EXCLUDED.pr_gate_mode, \
           block_on_p0 = EXCLUDED.block_on_p0, \
           block_on_kev = EXCLUDED.block_on_kev, \
           block_on_active_secret = EXCLUDED.block_on_active_secret, \
           block_on_forbidden_license = EXCLUDED.block_on_forbidden_license, \
           sla_p0_days = EXCLUDED.sla_p0_days, \
           sla_p1_days = EXCLUDED.sla_p1_days, \
           sla_p2_days = EXCLUDED.sla_p2_days, \
           sla_p3_days = EXCLUDED.sla_p3_days, \
           forbidden_licenses = EXCLUDED.forbidden_licenses, \
           updated_by = EXCLUDED.updated_by, \
           updated_at = NOW();",
        pg_quote_literal(&mode),
        if req.block_on_p0 { "TRUE" } else { "FALSE" },
        if req.block_on_kev { "TRUE" } else { "FALSE" },
        if req.block_on_active_secret { "TRUE" } else { "FALSE" },
        if req.block_on_forbidden_license { "TRUE" } else { "FALSE" },
        p0,
        p1,
        p2,
        p3,
        pg_quote_literal(&json!(forbidden).to_string()),
        pg_quote_literal(actor),
    );
    db.execute_code_security_dml(&sql).await?;
    let (_, latest) = fetch_policy(db).await;
    Ok(json!({ "updated": true, "policy": latest }))
}

/// Queries SBOM components with optional package/CVE/repo/license filter for instant blast-radius lookup.
pub async fn query_sbom(db: &DbHandle, query: Option<&str>, repo_filter: Option<&str>) -> Value {
    let mut clauses: Vec<String> = Vec::new();
    if let Some(repo) = repo_filter.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
        clauses.push(format!("repo_id = {}", pg_quote_literal(repo)));
    }
    if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        let like = crate::db::quote_like_contains(q);
        clauses.push(format!(
            "(name ILIKE {like} OR purl ILIKE {like} OR license_spdx ILIKE {like} OR vulnerability_ids::text ILIKE {like})"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT run_id, repo_id, purl, name, version, ecosystem, license_spdx, \
                license_forbidden, direct, vex_status, vulnerability_ids::text, \
                deployed_workloads::text, \
                to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM code_security_sbom_component {where_sql} \
         ORDER BY license_forbidden DESC, name ASC LIMIT 200"
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return json!({ "count": 0, "components": [], "forbidden_license_count": 0, "affected_count": 0 });
    };
    let mut forbidden_count: usize = 0;
    let mut affected_count: usize = 0;
    let components: Vec<Value> = res
        .rows
        .iter()
        .map(|r| {
            let forb = cell_str(r, 7) == "t";
            let vex = cell_str(r, 9);
            if forb {
                forbidden_count += 1;
            }
            if vex == "affected" {
                affected_count += 1;
            }
            json!({
                "run_id": cell_str(r, 0),
                "repo_id": cell_str(r, 1),
                "purl": cell_str(r, 2),
                "name": cell_str(r, 3),
                "version": cell_str(r, 4),
                "ecosystem": cell_str(r, 5),
                "license_spdx": cell_str(r, 6),
                "license_forbidden": forb,
                "direct": cell_str(r, 8) != "f",
                "vex_status": vex,
                "vulnerability_ids": parse_json_cell(r, 10),
                "deployed_workloads": parse_json_cell(r, 11),
                "observed_at": cell_str(r, 12)
            })
        })
        .collect();

    json!({
        "count": components.len(),
        "forbidden_license_count": forbidden_count,
        "affected_count": affected_count,
        "components": components
    })
}

/// Fetches the complete Enterprise ASPM posture envelope, enriching existing `code_issues`
/// with live Code-to-Cloud reachability, 5-axis priority, latest adjudications (with TTL expiry),
/// Fix Groups, scan run history, SBOM summary, remediation packs, and policy state.
pub async fn enrich_and_build_enterprise_posture(
    db: &DbHandle,
    repo_root: &Path,
    code_issues: &mut Vec<Value>,
) -> Value {
    let runs_sql = "SELECT run_id, repo_id, commit_sha, git_ref, trigger_kind, status, \
                           prepared_digest, coverage_complete, coverage_receipt::text, \
                           diff_summary::text, issues_count, sbom_count, secrets_count, \
                           issues_json::text, duration_ms, actor_oid, \
                           to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM code_security_scan_run ORDER BY started_at DESC LIMIT 25";
    let adj_sql = "SELECT DISTINCT ON (issue_id) adjudication_id, issue_id, repo_id, decision, \
                          rationale, actor_oid, approver_oid, assignee, \
                          COALESCE(EXTRACT(EPOCH FROM expires_at)::bigint, 0), \
                          COALESCE(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                          requires_rescan_verification, audit_digest, \
                          to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM code_security_adjudication \
                   ORDER BY issue_id, created_at DESC LIMIT 500";
    let pack_sql = "SELECT pack_id, group_id, repo_id, provider_id, mode, issue_ids::text, \
                           pack_digest, safeguards_json::text, actor_oid, approver_oid, \
                           COALESCE(rescan_verified_run_id, ''), \
                           to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM code_security_remediation_pack ORDER BY created_at DESC LIMIT 30";

    let (workloads, repos, (policy_struct, policy_json), sbom_bundle, runs_res, adj_res, pack_res) = tokio::join!(
        fetch_live_ontology_workloads(db),
        list_repositories(db),
        fetch_policy(db),
        query_sbom(db, None, None),
        db.query_single_readonly(runs_sql),
        db.query_single_readonly(adj_sql),
        db.query_single_readonly(pack_sql),
    );

    let policy_sla_due_days = |prio: &str| -> i64 {
        match prio {
            "P0" => policy_json.get("sla_p0_days").and_then(Value::as_i64).unwrap_or(3),
            "P1" => policy_json.get("sla_p1_days").and_then(Value::as_i64).unwrap_or(14),
            "P2" => policy_json.get("sla_p2_days").and_then(Value::as_i64).unwrap_or(30),
            _ => policy_json.get("sla_p3_days").and_then(Value::as_i64).unwrap_or(90),
        }
    };

    let forbidden_license_repos: BTreeSet<String> = sbom_bundle
        .get("components")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|c| c.get("license_forbidden").and_then(Value::as_bool).unwrap_or(false))
                .filter_map(|c| c.get("repo_id").and_then(Value::as_str).map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();

    // Merge issues from the LATEST scan run per (repo_id, source_channel) so fixed issues from
    // superseded local scans are never resurrected while external SARIF imports (e.g. CodeQL)
    // remain visible alongside local multi-scanner scans and corroborate overlapping locations.
    let mut existing_ids: BTreeSet<String> = code_issues
        .iter()
        .filter_map(|v| v.get("issue_id").and_then(Value::as_str).map(ToOwned::to_owned))
        .collect();
    let mut loc_idx: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, item) in code_issues.iter().enumerate() {
        let rp = item.get("repo").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let fp = item.get("file_path").and_then(Value::as_str).unwrap_or("").replace('\\', "/");
        let ln = item.get("start_line").and_then(Value::as_i64).unwrap_or(0);
        let wc = canonical_weakness_class(
            item.get("weakness_class").and_then(Value::as_str).unwrap_or(""),
        );
        if !rp.is_empty() && !fp.is_empty() && ln > 0 && !wc.is_empty() {
            let key = if wc == "vulnerable_dependency" {
                let adv = item
                    .get("advisory_ids")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .or_else(|| item.get("rule_id").and_then(Value::as_str))
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let pkg_k = item
                    .get("package_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                format!("{rp}|{fp}|{ln}|{wc}|{adv}|{pkg_k}")
            } else {
                format!("{rp}|{fp}|{ln}|{wc}")
            };
            loc_idx.insert(key, idx);
        }
    }
    let mut seen_channels: BTreeSet<(String, String)> = BTreeSet::new();
    let mut scan_runs: Vec<Value> = Vec::new();
    if let Ok(runs) = runs_res {
        for r in &runs.rows {
            let run_id = cell_str(r, 0);
            let repo_id = cell_str(r, 1);
            let commit_sha = cell_str(r, 2);
            let started_at = cell_str(r, 16);
            let cov_receipt = parse_json_cell(r, 8);
            let channel = if let Some(tool) = cov_receipt
                .pointer("/sarif_import/tool_name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                format!("sarif:{}", tool.to_ascii_lowercase())
            } else {
                String::from("local_scan")
            };
            let is_latest_for_channel =
                seen_channels.insert((repo_id.to_ascii_lowercase(), channel));
            if is_latest_for_channel {
                if let Some(arr) = parse_json_cell(r, 13).as_array() {
                    for item in arr {
                        let iid = item.get("issue_id").and_then(Value::as_str).unwrap_or("");
                        if iid.is_empty() {
                            continue;
                        }
                        let rp = item.get("repo").and_then(Value::as_str).unwrap_or(&repo_id).to_ascii_lowercase();
                        let fp = item.get("file_path").and_then(Value::as_str).unwrap_or("").replace('\\', "/");
                        let ln = item.get("start_line").and_then(Value::as_i64).unwrap_or(0);
                        let wc = canonical_weakness_class(
                            item.get("weakness_class").and_then(Value::as_str).unwrap_or(""),
                        );
                        let loc_key = if !rp.is_empty() && !fp.is_empty() && ln > 0 && !wc.is_empty() {
                            if wc == "vulnerable_dependency" {
                                let adv = item
                                    .get("advisory_ids")
                                    .and_then(Value::as_array)
                                    .and_then(|a| a.first())
                                    .and_then(Value::as_str)
                                    .or_else(|| item.get("rule_id").and_then(Value::as_str))
                                    .unwrap_or("")
                                    .to_ascii_lowercase();
                                let pkg_k = item
                                    .get("package_name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_ascii_lowercase();
                                Some(format!("{rp}|{fp}|{ln}|{wc}|{adv}|{pkg_k}"))
                            } else {
                                Some(format!("{rp}|{fp}|{ln}|{wc}"))
                            }
                        } else {
                            None
                        };
                        if let Some(ref lk) = loc_key {
                            if let Some(&ex_idx) = loc_idx.get(lk) {
                                if let Some(Value::Object(ref mut ex_map)) = code_issues.get_mut(ex_idx) {
                                    let new_prods: Vec<String> = item
                                        .get("producers")
                                        .and_then(Value::as_array)
                                        .map(|a| a.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
                                        .unwrap_or_default();
                                    let mut merged_prods: Vec<String> = ex_map
                                        .get("producers")
                                        .and_then(Value::as_array)
                                        .map(|a| a.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
                                        .unwrap_or_default();
                                    for p in new_prods {
                                        if !merged_prods.iter().any(|ep| ep.eq_ignore_ascii_case(&p)) {
                                            merged_prods.push(p);
                                        }
                                    }
                                    let promoted_corroborated = merged_prods.len() >= 2
                                        && ex_map.get("confidence").and_then(Value::as_str) == Some("reported");
                                    if promoted_corroborated {
                                        ex_map.insert("confidence".to_string(), json!("corroborated"));
                                    }
                                    ex_map.insert("producers".to_string(), json!(merged_prods));
                                    if promoted_corroborated {
                                        let reach = evaluate_code_to_cloud_reachability(&repo_id, None, &workloads);
                                        recompute_corroborated_priority(ex_map, &reach);
                                    }
                                }
                                continue;
                            }
                        }
                        if existing_ids.insert(iid.to_string()) {
                            let mut cloned = item.clone();
                            if let Value::Object(ref mut m) = cloned {
                                if m.get("observed_at").and_then(Value::as_str) == Some("live-scan") {
                                    m.insert("observed_at".to_string(), json!(started_at));
                                }
                                m.insert("scan_run_id".to_string(), json!(run_id));
                            }
                            if let Some(lk) = loc_key {
                                loc_idx.insert(lk, code_issues.len());
                            }
                            code_issues.push(cloned);
                        }
                    }
                }
            }
            scan_runs.push(json!({
                "run_id": run_id,
                "repo_id": repo_id,
                "commit_sha": commit_sha,
                "git_ref": cell_str(r, 3),
                "trigger_kind": cell_str(r, 4),
                "status": cell_str(r, 5),
                "prepared_digest": cell_str(r, 6),
                "coverage_complete": cell_str(r, 7) == "t",
                "coverage_receipt": cov_receipt,
                "diff_summary": parse_json_cell(r, 9),
                "issues_count": cell_i64(r, 10).unwrap_or(0),
                "sbom_count": cell_i64(r, 11).unwrap_or(0),
                "secrets_count": cell_i64(r, 12).unwrap_or(0),
                "duration_ms": cell_i64(r, 14).unwrap_or(0),
                "actor_oid": cell_str(r, 15),
                "started_at": started_at
            }));
        }
    }

    // Index latest adjudications & evaluate automatic TTL expiration.
    let now_s = now_epoch_s();
    let mut adj_by_issue: BTreeMap<String, Value> = BTreeMap::new();
    let mut expiring_soon_count: usize = 0;
    let mut expired_reopened_count: usize = 0;
    let mut suppressed_count: usize = 0;
    let mut adjudications_list: Vec<Value> = Vec::new();
    if let Ok(adjs) = adj_res {
        for r in &adjs.rows {
            let iid = cell_str(r, 1);
            let mut decision = cell_str(r, 3);
            let exp_epoch = cell_i64(r, 8).unwrap_or(0);
            let exp_iso = cell_str(r, 9);
            let mut expired = false;
            if decision == "accepted_risk" && exp_epoch > 0 {
                if exp_epoch <= now_s {
                    expired = true;
                    expired_reopened_count += 1;
                    decision = String::from("open");
                } else if exp_epoch - now_s <= 7 * 86_400 {
                    expiring_soon_count += 1;
                }
            }
            if matches!(decision.as_str(), "false_positive" | "accepted_risk") {
                suppressed_count += 1;
            }
            let obj = json!({
                "adjudication_id": cell_str(r, 0),
                "issue_id": iid,
                "repo_id": cell_str(r, 2),
                "decision": decision,
                "rationale": cell_str(r, 4),
                "actor_oid": cell_str(r, 5),
                "approver_oid": cell_str(r, 6),
                "assignee": cell_str(r, 7),
                "expires_at": exp_iso,
                "expired": expired,
                "requires_rescan_verification": cell_str(r, 10) == "t",
                "audit_digest": cell_str(r, 11),
                "created_at": cell_str(r, 12)
            });
            adj_by_issue.insert(iid, obj.clone());
            adjudications_list.push(obj);
        }
    }

    // Enrich EVERY issue with Code-to-Cloud reachability, 5-axis priority, and adjudication state.
    let mut reach_exposed: usize = 0;
    let mut reach_waf: usize = 0;
    let mut reach_internal: usize = 0;
    let mut reach_not_deployed: usize = 0;
    let mut summaries: Vec<EnterpriseIssueSummary> = Vec::with_capacity(code_issues.len());

    for item in code_issues.iter_mut() {
        let Some(map) = item.as_object_mut() else {
            continue;
        };
        let iid = map
            .get("issue_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let repo = map
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or("repository")
            .to_string();
        let pkg = map
            .get("package_name")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let sev = map
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("undetermined")
            .to_string();
        let conf = map
            .get("confidence")
            .and_then(Value::as_str)
            .unwrap_or("reported")
            .to_string();
        let kev = map
            .get("known_exploited")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let epss = map.get("epss_score").and_then(Value::as_f64);

        let reach = evaluate_code_to_cloud_reachability(&repo, pkg.as_deref(), &workloads);
        match reach.exposure_label.as_str() {
            "deployed_internet_exposed" => reach_exposed += 1,
            "deployed_internet_waf_mitigated" => reach_waf += 1,
            "deployed_internal_only" => reach_internal += 1,
            _ => reach_not_deployed += 1,
        }
        let prio = compute_enterprise_priority(&sev, &conf, kev, epss, &reach);
        let due_days = policy_sla_due_days(&prio.priority);
        let lic_forb = forbidden_license_repos.contains(&repo);
        map.insert(
            "reachability".to_string(),
            json!({
                "deployed": reach.deployed,
                "internet_exposed": reach.internet_exposed,
                "waf_mitigated": reach.waf_mitigated,
                "matched_workloads": reach.matched_workloads,
                "exposure_label": reach.exposure_label,
                "unless_guards": reach.unless_guards
            }),
        );
        map.insert("enterprise_priority".to_string(), json!(prio.priority));
        map.insert("sla_due_days".to_string(), json!(due_days));
        map.insert("risk_score_100".to_string(), json!(prio.risk_score_100));
        map.insert("priority_rationale".to_string(), json!(prio.rationale));
        map.insert("license_forbidden".to_string(), json!(lic_forb));

        if let Some(adj) = adj_by_issue.get(&iid) {
            map.insert("triage_state".to_string(), adj.get("decision").cloned().unwrap_or(json!("open")));
            map.insert("adjudication".to_string(), adj.clone());
        } else {
            map.insert("triage_state".to_string(), json!("open"));
        }

        let wc = map
            .get("weakness_class")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| map.get("rule_id").and_then(Value::as_str))
            .unwrap_or("general-weakness")
            .to_string();
        let site = map
            .get("file_path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&repo)
            .to_string();
        summaries.push(EnterpriseIssueSummary {
            issue_id: iid,
            fingerprint: map
                .get("fingerprint")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            weakness_class: wc,
            fix_site: site,
            severity: sev,
            priority: prio.priority,
            known_exploited: kev,
            license_forbidden: lic_forb,
            active_secret: map.get("active_secret").and_then(Value::as_bool).unwrap_or(false),
            runtime_exposed: reach.internet_exposed,
        });
    }

    let (approved_providers, provider_policy_state) = load_approved_export_providers(repo_root);
    let fg_bundle = build_fix_groups_and_evaluate_export(&summaries, &approved_providers, None);
    let pr_gate_verdict = evaluate_pr_gate_and_patch_safeguards(
        &policy_struct,
        &summaries,
        &[],
        "posture-evaluator",
        None,
    );

    // Back-annotate fix_group_id onto each issue.
    let mut fg_by_issue: BTreeMap<String, String> = BTreeMap::new();
    for g in &fg_bundle.fix_groups {
        for iid in &g.issue_ids {
            fg_by_issue.insert(iid.clone(), g.group_id.clone());
        }
    }
    for item in code_issues.iter_mut() {
        if let Value::Object(ref mut map) = item {
            let iid = map.get("issue_id").and_then(Value::as_str).unwrap_or("");
            if let Some(gid) = fg_by_issue.get(iid) {
                map.insert("fix_group_id".to_string(), json!(gid));
            }
        }
    }

    let remediation_packs: Vec<Value> = pack_res
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    json!({
                        "pack_id": cell_str(r, 0),
                        "group_id": cell_str(r, 1),
                        "repo_id": cell_str(r, 2),
                        "provider_id": cell_str(r, 3),
                        "mode": cell_str(r, 4),
                        "issue_ids": parse_json_cell(r, 5),
                        "pack_digest": cell_str(r, 6),
                        "safeguards": parse_json_cell(r, 7),
                        "actor_oid": cell_str(r, 8),
                        "approver_oid": cell_str(r, 9),
                        "rescan_verified_run_id": cell_str(r, 10),
                        "created_at": cell_str(r, 11)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let fix_groups_json: Vec<Value> = fg_bundle
        .fix_groups
        .iter()
        .take(40)
        .map(|g| {
            json!({
                "group_id": g.group_id,
                "weakness_class": g.weakness_class,
                "fix_site": g.fix_site,
                "issue_count": g.issue_ids.len(),
                "issue_ids": g.issue_ids,
                "highest_priority": g.highest_priority
            })
        })
        .collect();

    let mut env = Map::new();
    env.insert("ontology_workloads_evaluated".to_string(), json!(workloads.len()));
    env.insert(
        "reachability_summary".to_string(),
        json!({
            "deployed_internet_exposed": reach_exposed,
            "deployed_internet_waf_mitigated": reach_waf,
            "deployed_internal_only": reach_internal,
            "not_deployed": reach_not_deployed
        }),
    );
    env.insert("repositories".to_string(), json!(repos));
    env.insert("scan_runs".to_string(), json!(scan_runs));
    env.insert("fix_groups_count".to_string(), json!(fg_bundle.fix_groups.len()));
    env.insert("fix_groups".to_string(), json!(fix_groups_json));
    env.insert("adjudications".to_string(), json!(adjudications_list));
    env.insert("remediation_packs".to_string(), json!(remediation_packs));
    env.insert("sbom_summary".to_string(), sbom_bundle);
    env.insert("policy".to_string(), policy_json);
    env.insert(
        "pr_gate_evaluation".to_string(),
        json!({
            "action": pr_gate_verdict.action,
            "blocked": pr_gate_verdict.blocked,
            "violation_count": pr_gate_verdict.violations.len(),
            "sample_violations": pr_gate_verdict.violations.iter().take(10).collect::<Vec<&String>>()
        }),
    );
    env.insert(
        "sla_summary".to_string(),
        json!({
            "suppressed_count": suppressed_count,
            "expiring_soon_7d": expiring_soon_count,
            "expired_reopened_count": expired_reopened_count
        }),
    );
    env.insert(
        "provider_export_policy".to_string(),
        json!({
            "policy_file": "config/code-security-agent-providers.yaml",
            "state": provider_policy_state,
            "approved_providers": approved_providers,
            "fail_closed": approved_providers.is_empty()
        }),
    );
    env.insert(
        "scanner_inventory".to_string(),
        json!(detect_installed_scanners_with_root(repo_root)),
    );
    Value::Object(env)
}
