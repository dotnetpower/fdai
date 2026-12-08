//! Pure-Rust Azure deployment, GitHub Environment, runner toolchain, and
//! static artifact verification commands.
//! Replaces:
//! - `verify-github-environment.py`
//! - `verify_active_core_revision.py`
//! - `verify_active_model_attestation.py`
//! - `verify_scenario_state_closure.py`
//! - `cleanup-deployment-plans.py`
//! - `build_design_mocks_artifact.py`
//! - `verify-toolchain.py`
#![forbid(unsafe_code)]

use ring::digest::{Context, SHA256};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_EVIDENCE_BYTES: u64 = 2 * 1024 * 1024;
const ALLOWED_MOCK_SUFFIXES: &[&str] = &[".css", ".html", ".js", ".json", ".jsonl", ".svg"];
const TRUSTED_TOOL_ROOTS: &[&str] = &["/usr/bin", "/usr/local/bin"];

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = b >> 4;
        let lo = b & 0x0f;
        out.push(char::from(if hi < 10 { b'0' + hi } else { b'a' + (hi - 10) }));
        out.push(char::from(if lo < 10 { b'0' + lo } else { b'a' + (lo - 10) }));
    }
    out
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    hex_lower(ctx.finish().as_ref())
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_bounded_json(path: &Path, label: &str) -> Result<Value, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| format!("{label} is unavailable or too large"))?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_EVIDENCE_BYTES {
        return Err(format!("{label} is unavailable or too large"));
    }
    let raw = fs::read_to_string(path).map_err(|_| format!("{label} is invalid JSON"))?;
    serde_json::from_str(&raw).map_err(|_| format!("{label} is invalid JSON"))
}

// =========================================================================
// 1. verify-github-environment
// =========================================================================

pub fn verify_github_environment_payload(
    payload: &Value,
    required_approvals: i64,
) -> Result<(), String> {
    if !matches!(required_approvals, 0 | 1) {
        return Err(String::from(
            "GitHub Environment supports zero or one required approval",
        ));
    }
    let Some(obj) = payload.as_object() else {
        return Err(String::from("GitHub Environment response MUST be an object"));
    };
    if obj.get("can_admins_bypass").and_then(Value::as_bool) != Some(false) {
        return Err(String::from("GitHub Environment MUST disable admin bypass"));
    }
    let Some(rules) = obj.get("protection_rules").and_then(Value::as_array) else {
        return Err(String::from(
            "GitHub Environment protection rules are unavailable",
        ));
    };
    let reviewer_rules: Vec<&serde_json::Map<String, Value>> = rules
        .iter()
        .filter_map(Value::as_object)
        .filter(|r| r.get("type").and_then(Value::as_str) == Some("required_reviewers"))
        .collect();
    if required_approvals == 0 {
        if !reviewer_rules.is_empty() {
            return Err(String::from(
                "GitHub Environment MUST omit required reviewers",
            ));
        }
        return Ok(());
    }
    if reviewer_rules.len() != 1 {
        return Err(String::from(
            "GitHub Environment required reviewers are unavailable",
        ));
    }
    let rule = reviewer_rules[0];
    let Some(reviewers) = rule.get("reviewers").and_then(Value::as_array) else {
        return Err(String::from(
            "GitHub Environment required reviewers are invalid",
        ));
    };
    if reviewers.is_empty() || reviewers.iter().any(|item| !item.is_object()) {
        return Err(String::from(
            "GitHub Environment required reviewers are invalid",
        ));
    }
    if rule.get("prevent_self_review").and_then(Value::as_bool) != Some(true) {
        return Err(String::from("GitHub Environment MUST block self-review"));
    }
    Ok(())
}

pub fn run_verify_github_environment_cli(args: &[String]) -> Result<String, String> {
    let mut env_json: Option<PathBuf> = None;
    let mut required_approvals: Option<i64> = None;
    let mut environment: Option<String> = None;
    let mut dev_required: i64 = 1;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--required-approvals" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| String::from("--required-approvals requires a value"))?;
                required_approvals = Some(
                    v.parse::<i64>()
                        .map_err(|_| String::from("invalid --required-approvals"))?,
                );
            }
            "--environment" => {
                i += 1;
                environment = args.get(i).cloned();
            }
            "--dev-required-approvals" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| String::from("--dev-required-approvals requires a value"))?;
                dev_required = v
                    .parse::<i64>()
                    .map_err(|_| String::from("invalid --dev-required-approvals"))?;
            }
            other if !other.starts_with('-') && env_json.is_none() => {
                env_json = Some(PathBuf::from(other));
            }
            other => return Err(format!("unexpected argument: {other}")),
        }
        i += 1;
    }
    let path = env_json.ok_or_else(|| String::from("environment_json path is required"))?;
    let eff_approvals = match (required_approvals, environment.as_deref()) {
        (Some(n), None) => n,
        (None, Some(env_name)) => {
            if !matches!(env_name, "dev" | "staging" | "prod") {
                return Err(String::from("deployment environment is unsupported"));
            }
            if !matches!(dev_required, 0 | 1) {
                return Err(String::from("dev required approvals must be zero or one"));
            }
            if env_name == "dev" {
                dev_required
            } else {
                1
            }
        }
        _ => {
            return Err(String::from(
                "exactly one of --required-approvals or --environment is required",
            ))
        }
    };
    let raw = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let payload: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
    verify_github_environment_payload(&payload, eff_approvals)?;
    Ok(String::new())
}

// =========================================================================
// 2. verify-active-core-revision
// =========================================================================

pub fn run_verify_active_core_revision_cli(args: &[String]) -> Result<String, String> {
    let revision_path = args
        .windows(2)
        .find(|w| w[0] == "--revision")
        .map(|w| PathBuf::from(&w[1]))
        .ok_or_else(|| String::from("--revision is required"))?;
    let require_model_binding = args.iter().any(|a| a == "--require-model-binding");
    let payload = read_bounded_json(&revision_path, "active Core revision evidence")?;
    let Some(obj) = payload.as_object() else {
        return Err(String::from("active Core revision evidence MUST be an object"));
    };
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| String::from("active Core revision name is invalid"))?;
    let Some(props) = obj.get("properties").and_then(Value::as_object) else {
        return Err(String::from("active Core revision properties are invalid"));
    };
    if props.get("active").and_then(Value::as_bool) != Some(true)
        || props.get("healthState").and_then(Value::as_str) != Some("Healthy")
        || props.get("provisioningState").and_then(Value::as_str) != Some("Provisioned")
    {
        return Err(String::from(
            "Core revision is not active, healthy, and provisioned",
        ));
    }
    let containers = props
        .get("template")
        .and_then(|t| t.get("containers"))
        .and_then(Value::as_array)
        .filter(|c| c.len() == 1)
        .ok_or_else(|| String::from("active Core revision must contain one primary container"))?;
    let container = containers[0]
        .as_object()
        .ok_or_else(|| String::from("active Core revision must contain one primary container"))?;
    let image = container
        .get("image")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| String::from("active Core container image is invalid"))?;
    let image_digest = image
        .strip_prefix("ghcr.io/")
        .filter(|s| !s.chars().any(char::is_whitespace))
        .and_then(|s| s.rsplit_once("@sha256:"))
        .map(|(_, d)| d)
        .filter(|d| is_hex64(d))
        .ok_or_else(|| String::from("active Core image is not a digest-pinned GHCR image"))?;
    let env_list = container
        .get("env")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("active Core environment is invalid"))?;
    let mut bindings: BTreeMap<&str, &str> = BTreeMap::new();
    for entry in env_list {
        let Some(eobj) = entry.as_object() else {
            return Err(String::from("active Core environment entry is invalid"));
        };
        if let (Some(k), Some(v)) = (
            eobj.get("name").and_then(Value::as_str),
            eobj.get("value").and_then(Value::as_str),
        ) {
            bindings.entry(k).or_insert(v);
        }
    }
    let runtime_digest = bindings
        .get("LLM_RESOLVED_MODELS_SHA256")
        .copied()
        .unwrap_or("");
    if require_model_binding
        && (bindings.get("LLM_MODE").copied() != Some("azure")
            || bindings.get("LLM_RESOLVED_MODELS_PATH").copied()
                != Some("/app/resolved-models.json")
            || !is_hex64(runtime_digest))
    {
        return Err(String::from(
            "active Core revision has no exact model binding",
        ));
    }
    let out = json!({
        "image": image,
        "image_digest": image_digest,
        "revision": name,
        "runtime_model_digest": runtime_digest,
    });
    serde_json::to_string(&out).map_err(|e| format!("serialize failed: {e}"))
}

// =========================================================================
// 3. verify-active-model-attestation
// =========================================================================

pub fn run_verify_active_model_attestation_cli(args: &[String]) -> Result<String, String> {
    let path = args
        .windows(2)
        .find(|w| w[0] == "--attestations")
        .map(|w| PathBuf::from(&w[1]))
        .ok_or_else(|| String::from("--attestations is required"))?;
    let payload = read_bounded_json(&path, "active model attestations")?;
    let Some(records) = payload.as_array().filter(|a| !a.is_empty()) else {
        return Err(String::from(
            "active model attestations MUST be a non-empty array",
        ));
    };
    let mut digests = BTreeSet::new();
    for rec in records {
        if !rec.is_object() {
            return Err(String::from("active model attestation record is invalid"));
        }
        let digest = rec
            .pointer("/verificationResult/statement/predicate/resolved_models/canonical_json_sha256")
            .and_then(Value::as_str)
            .filter(|d| is_hex64(d))
            .ok_or_else(|| String::from("active model attestation digest is invalid"))?;
        digests.insert(digest.to_string());
    }
    if digests.len() != 1 {
        return Err(String::from(
            "active model attestations disagree on the digest",
        ));
    }
    digests
        .into_iter()
        .next()
        .ok_or_else(|| String::from("active model attestations disagree on the digest"))
}

// =========================================================================
// 4. verify-scenario-state-closure
// =========================================================================

pub fn run_verify_scenario_state_closure_cli(args: &[String]) -> Result<String, String> {
    let state_path = args
        .windows(2)
        .find(|w| w[0] == "--state")
        .map(|w| PathBuf::from(&w[1]));
    let output_path = args
        .windows(2)
        .find(|w| w[0] == "--output")
        .map(|w| PathBuf::from(&w[1]))
        .ok_or_else(|| String::from("--output is required"))?;

    let state: Option<Value> = match state_path {
        Some(p) => {
            let raw = fs::read_to_string(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
            Some(serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", p.display()))?)
        }
        None => None,
    };

    let mut managed: Vec<String> = Vec::new();
    if let Some(st) = &state {
        let Some(sobj) = st.as_object() else {
            return Err(String::from("scenario Terraform state must be an object"));
        };
        let resources = sobj
            .get("resources")
            .and_then(Value::as_array)
            .ok_or_else(|| String::from("scenario Terraform state resources must be an array"))?;
        for res in resources {
            let Some(robj) = res.as_object() else {
                return Err(String::from("scenario Terraform resources must be objects"));
            };
            if robj.get("mode").and_then(Value::as_str) != Some("managed") {
                continue;
            }
            let instances = robj
                .get("instances")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    String::from("scenario Terraform resource instances must be an array")
                })?;
            if !instances.is_empty() {
                managed.push(
                    robj.get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string(),
                );
            }
        }
    }
    if !managed.is_empty() {
        return Err(String::from(
            "scenario Terraform state still owns managed resources",
        ));
    }
    let receipt = json!({
        "managed_resource_count": 0,
        "resource_type_digest": sha256_bytes(b"[]"),
        "schema_version": "fdai.scenario-state-closure-receipt.v1",
        "state_closed": true,
        "state_present": state.is_some(),
    });
    let serialized =
        serde_json::to_string(&receipt).map_err(|e| format!("serialize failed: {e}"))?;
    fs::write(&output_path, format!("{serialized}\n"))
        .map_err(|e| format!("write {}: {e}", output_path.display()))?;
    Ok(String::from("Scenario Terraform state closure verified."))
}

// =========================================================================
// 5. cleanup-deployment-plans
// =========================================================================

fn is_allowlisted_plan_blob(name: &str) -> bool {
    let mut parts = name.split('/');
    let Some(env) = parts.next() else { return false };
    let Some(plan_dir) = parts.next() else { return false };
    let Some(file) = parts.next() else { return false };
    if parts.next().is_some() || !matches!(env, "dev" | "staging" | "prod") {
        return false;
    }
    let Some(rest) = plan_dir.strip_prefix("plan-") else {
        return false;
    };
    let Some((a, b)) = rest.split_once('-') else {
        return false;
    };
    let valid_pos = |s: &str| {
        !s.is_empty() && !s.starts_with('0') && s.bytes().all(|c| c.is_ascii_digit())
    };
    if !valid_pos(a) || !valid_pos(b) {
        return false;
    }
    matches!(
        file,
        "terraform.plan"
            | "metadata.json"
            | "source-artifact.zip"
            | "preflight-evidence.json"
            | "azure-preflight-evidence.json"
            | "apply-claim.json"
    )
}

/// Minimal strict RFC3339 / ISO-8601 UTC timestamp parser returning Unix epoch seconds.
fn parse_iso8601_utc_secs(raw: &str) -> Result<i64, String> {
    let s = raw.trim();
    if s.len() < 20 {
        return Err(String::from("lastModified MUST include a timezone"));
    }
    let year: i64 = s[0..4].parse().map_err(|_| String::from("invalid year"))?;
    let month: u32 = s[5..7].parse().map_err(|_| String::from("invalid month"))?;
    let day: u32 = s[8..10].parse().map_err(|_| String::from("invalid day"))?;
    let hour: i64 = s[11..13].parse().map_err(|_| String::from("invalid hour"))?;
    let min: i64 = s[14..16].parse().map_err(|_| String::from("invalid minute"))?;
    let sec: i64 = s[17..19].parse().map_err(|_| String::from("invalid second"))?;
    let tz_part = &s[19..];
    let tz_clean = if let Some(rest) = tz_part.strip_prefix('.') {
        rest.trim_start_matches(|c: char| c.is_ascii_digit())
    } else {
        tz_part
    };
    let tz_offset_secs: i64 = if tz_clean == "Z" || tz_clean == "z" {
        0
    } else if tz_clean.len() == 6
        && (tz_clean.starts_with('+') || tz_clean.starts_with('-'))
        && tz_clean.as_bytes()[3] == b':'
    {
        let sign = if tz_clean.starts_with('+') { 1 } else { -1 };
        let th: i64 = tz_clean[1..3]
            .parse()
            .map_err(|_| String::from("invalid tz hour"))?;
        let tm: i64 = tz_clean[4..6]
            .parse()
            .map_err(|_| String::from("invalid tz minute"))?;
        sign * (th * 3600 + tm * 60)
    } else {
        return Err(String::from("lastModified MUST include a timezone"));
    };

    // Howard Hinnant days-from-civil algorithm
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m_adj = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    Ok(days * 86_400 + hour * 3600 + min * 60 + sec - tz_offset_secs)
}

pub fn run_cleanup_deployment_plans_cli(args: &[String]) -> Result<String, String> {
    let mut manifest: Option<PathBuf> = None;
    let mut retention_hours: i64 = 24;
    let mut max_scan: usize = 1001;
    let mut max_delete: usize = 1000;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--retention-hours" => {
                i += 1;
                retention_hours = args
                    .get(i)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| String::from("invalid --retention-hours"))?;
            }
            "--max-scan" => {
                i += 1;
                max_scan = args
                    .get(i)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| String::from("invalid --max-scan"))?;
            }
            "--max-delete" => {
                i += 1;
                max_delete = args
                    .get(i)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| String::from("invalid --max-delete"))?;
            }
            other if !other.starts_with('-') && manifest.is_none() => {
                manifest = Some(PathBuf::from(other));
            }
            other => return Err(format!("unexpected argument: {other}")),
        }
        i += 1;
    }
    if retention_hours < 1 || max_scan < 1 || max_delete < 1 {
        return Err(String::from("retention and bounds MUST be positive"));
    }
    let path = manifest.ok_or_else(|| String::from("manifest path is required"))?;
    let raw = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
    let Some(rows) = val.as_array() else {
        return Err(String::from("blob listing MUST be a JSON array of objects"));
    };
    if rows.iter().any(|r| !r.is_object()) {
        return Err(String::from("blob listing MUST be a JSON array of objects"));
    }
    if rows.len() >= max_scan {
        return Err(String::from(
            "blob listing reached max_scan and may be incomplete",
        ));
    }
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let cutoff = now_secs - retention_hours * 3600;
    let mut selected = BTreeSet::new();
    for row in rows {
        let Some(name) = row.get("name").and_then(Value::as_str) else {
            continue;
        };
        if !is_allowlisted_plan_blob(name) {
            continue;
        }
        let modified = row
            .pointer("/properties/lastModified")
            .and_then(Value::as_str)
            .ok_or_else(|| String::from("allowlisted plan blob is missing lastModified"))?;
        let ts = parse_iso8601_utc_secs(modified)?;
        if ts < cutoff {
            selected.insert(name.to_string());
        }
    }
    if selected.len() > max_delete {
        return Err(String::from("expired blob count exceeds max_delete"));
    }
    Ok(selected.into_iter().collect::<Vec<_>>().join("\n"))
}

// =========================================================================
// 6. build-design-mocks-artifact
// =========================================================================

fn collect_allowed_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("read_dir {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        let meta =
            fs::symlink_metadata(&p).map_err(|e| format!("stat {}: {e}", p.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "symlinks are not allowed in the static artifact: {}",
                p.display()
            ));
        }
        if meta.is_dir() {
            collect_allowed_files(&p, out)?;
        } else if meta.is_file() {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ALLOWED_MOCK_SUFFIXES.iter().any(|s| name.ends_with(s)) {
                out.push(p);
            }
        }
    }
    Ok(())
}

pub fn run_build_design_mocks_artifact_cli(args: &[String]) -> Result<String, String> {
    let mut output: Option<PathBuf> = None;
    let mut repo_root: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--repo-root" => {
                i += 1;
                repo_root = args.get(i).map(PathBuf::from);
            }
            other if !other.starts_with('-') && output.is_none() => {
                output = Some(PathBuf::from(other));
            }
            other => return Err(format!("unexpected argument: {other}")),
        }
        i += 1;
    }
    let out_dir = output.ok_or_else(|| String::from("output directory path is required"))?;
    let root = repo_root
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .canonicalize()
        .map_err(|e| format!("resolve repo root: {e}"))?;
    if out_dir.exists() {
        return Err(format!("output already exists: {}", out_dir.display()));
    }
    let mut sources = vec![root.join("index.html")];
    for rel in ["mocks", "examples", "console/public/agent-icons"] {
        collect_allowed_files(&root.join(rel), &mut sources)?;
    }
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    let mut copied = 0_usize;
    for src in &sources {
        let rel = src
            .strip_prefix(&root)
            .map_err(|_| format!("outside repo root: {}", src.display()))?;
        let dest = out_dir.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        fs::copy(src, &dest)
            .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dest.display()))?;
        copied += 1;
    }
    let hosting_root = root.join("scripts/deployment/azure/design-mocks");
    for file in ["403.html", "staticwebapp.config.json"] {
        let src = hosting_root.join(file);
        if src.is_file() {
            fs::copy(&src, out_dir.join(file))
                .map_err(|e| format!("copy {}: {e}", src.display()))?;
            copied += 1;
        }
    }
    Ok(format!("built design-mocks artifact: {copied} files"))
}

// =========================================================================
// 7. verify-toolchain (replaces infra/ci-runner/verify-toolchain.py)
// =========================================================================

#[cfg(unix)]
fn is_trusted_executable(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(resolved) = path.canonicalize() else {
        return false;
    };
    let Ok(meta) = fs::metadata(&resolved) else {
        return false;
    };
    let mode = meta.mode();
    let is_reg = (mode & 0o170000) == 0o100000;
    let not_group_world_writable = (mode & 0o022) == 0;
    let is_exec = (mode & 0o111) != 0;
    is_reg && not_group_world_writable && is_exec
}

#[cfg(not(unix))]
fn is_trusted_executable(path: &Path) -> bool {
    path.is_file()
}

fn find_trusted_tool(name: &str) -> Option<PathBuf> {
    for root in TRUSTED_TOOL_ROOTS {
        let cand = Path::new(root).join(name);
        if is_trusted_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

pub fn run_verify_toolchain_cli(args: &[String]) -> Result<String, String> {
    let manifest_path = args
        .windows(2)
        .find(|w| w[0] == "--manifest")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| PathBuf::from("infra/ci-runner/toolchain.json"));
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("read {}: {e}", manifest_path.display()))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", manifest_path.display()))?;
    if val.get("schema_version").and_then(Value::as_str) != Some("fdai.ci-runner-toolchain.v1") {
        return Err(String::from("unsupported toolchain manifest schema"));
    }
    let mut findings = Vec::new();
    if let Some(sys_tools) = val.get("system_tools").and_then(Value::as_array) {
        for t in sys_tools.iter().filter_map(Value::as_str) {
            if find_trusted_tool(t).is_none() {
                findings.push(format!("missing-tool:{t}"));
            }
        }
    }
    if let Some(pinned) = val.get("pinned_tools").and_then(Value::as_object) {
        for (name, spec) in pinned {
            let Some(exe) = find_trusted_tool(name) else {
                findings.push(format!("missing-tool:{name}"));
                continue;
            };
            let vargs: Vec<&str> = spec
                .get("version_args")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let expected = spec.get("version").and_then(Value::as_str).unwrap_or("");
            match Command::new(&exe).args(&vargs).output() {
                Ok(out) => {
                    let combined = format!(
                        "{}{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    if !combined.contains(expected) {
                        findings.push(format!("version-drift:{name}:expected-{expected}"));
                    }
                }
                Err(_) => findings.push(format!("unrunnable-tool:{name}")),
            }
        }
    }
    if let Some(tzs) = val.get("timezones").and_then(Value::as_array) {
        for tz in tzs.iter().filter_map(Value::as_str) {
            if !Path::new("/usr/share/zoneinfo").join(tz).is_file() {
                findings.push(format!("missing-timezone:{tz}"));
            }
        }
    }
    if !findings.is_empty() {
        return Err(format!("runner toolchain drift: {}", findings.join(", ")));
    }
    Ok(String::from("runner toolchain conforms to the manifest"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_github_environment_approval_rules() {
        let valid = json!({
            "can_admins_bypass": false,
            "protection_rules": [{
                "type": "required_reviewers",
                "prevent_self_review": true,
                "reviewers": [{"id": 1}]
            }]
        });
        assert!(verify_github_environment_payload(&valid, 1).is_ok());
        assert!(verify_github_environment_payload(&valid, 0).is_err());

        let bypass = json!({"can_admins_bypass": true, "protection_rules": []});
        assert!(verify_github_environment_payload(&bypass, 0).is_err());
    }

    #[test]
    fn allowlisted_plan_blob_and_iso8601_parser_work() {
        assert!(is_allowlisted_plan_blob("dev/plan-42-1/terraform.plan"));
        assert!(!is_allowlisted_plan_blob("dev/plan-0-1/terraform.plan"));
        assert!(!is_allowlisted_plan_blob("qa/plan-42-1/terraform.plan"));
        assert_eq!(parse_iso8601_utc_secs("1970-01-01T00:00:00Z"), Ok(0));
        assert_eq!(parse_iso8601_utc_secs("2026-01-01T01:00:00+01:00"), Ok(1_767_225_600));
    }
}
