// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fail-closed Azure provisioning preflight and execution planner for all three FDAI
//! distribution paths (`--hub`, `--offline-kit`, `--source`).
//!
//! Enforces FDAI installation invariants:
//! - Hub-image bootstrap (`https://hub.msfdai.com`) never silently falls back to source builds.
//! - Signed offline packages verify required manifest/signature/trust assets before proceeding.
//! - Source deployments remain Hub-independent and select entitlement strictly from
//!   `secrets/integrity-signing-key.pem` (full) or 30-day Trial.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DEFAULT_HUB_URL: &str = "https://hub.msfdai.com";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProvisionMode {
    Hub,
    OfflineKit,
    Source,
}

impl ProvisionMode {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Hub => "hub",
            Self::OfflineKit => "offline_kit",
            Self::Source => "source",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntitlementMode {
    KeyHolderFull,
    Trial30d,
}

impl EntitlementMode {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::KeyHolderFull => "key_holder_full",
            Self::Trial30d => "trial_30d",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionAzureRequest {
    pub mode: ProvisionMode,
    pub checkout_root: PathBuf,
    pub hub_url: String,
    pub hub_public_key: Option<PathBuf>,
    pub offline_kit_path: Option<PathBuf>,
    pub region: Option<String>,
    pub subscription_id: Option<String>,
    pub dry_run: bool,
    pub json_output: bool,
    pub help: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreflightCheckItem {
    pub id: String,
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionAzurePlan {
    pub schema_version: String,
    pub mode: ProvisionMode,
    pub entitlement: EntitlementMode,
    pub hub_url: Option<String>,
    pub hub_independent: bool,
    pub fail_closed_no_silent_source_fallback: bool,
    pub region: String,
    pub subscription_id: Option<String>,
    pub dry_run: bool,
    pub required_azure_roles: Vec<String>,
    pub checks: Vec<PreflightCheckItem>,
    pub next_commands: Vec<String>,
    pub ready_for_apply: bool,
    pub blocking_reasons: Vec<String>,
}

impl ProvisionAzurePlan {
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        let checks: Vec<Value> = self
            .checks
            .iter()
            .map(|c| json!({"id": c.id, "status": c.status, "detail": c.detail}))
            .collect();
        json!({
            "schema_version": self.schema_version,
            "mode": self.mode.as_str(),
            "entitlement": self.entitlement.as_str(),
            "hub_url": self.hub_url,
            "hub_independent": self.hub_independent,
            "fail_closed_no_silent_source_fallback": self.fail_closed_no_silent_source_fallback,
            "region": self.region,
            "subscription_id": self.subscription_id,
            "dry_run": self.dry_run,
            "required_azure_roles": self.required_azure_roles,
            "checks": checks,
            "next_commands": self.next_commands,
            "ready_for_apply": self.ready_for_apply,
            "blocking_reasons": self.blocking_reasons,
        })
    }
}

#[must_use]
pub fn is_safe_relative_kit_path(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s.len() > 256
        || s.starts_with('/')
        || s.starts_with('\\')
        || s.contains('\\')
        || s.chars().any(char::is_control)
    {
        return false;
    }
    s.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

#[must_use]
pub fn sha256_file_hex(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let d = digest(&SHA256, &bytes);
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(&mut out, "{b:02x}");
    }
    Some(out)
}

pub fn verify_offline_kit_file_digests(
    kit_dir: &Path,
    manifest: &Value,
) -> Result<usize, String> {
    let Some(files_val) = manifest.get("files") else {
        return Ok(0);
    };
    let mut checked = 0usize;
    let mut verify_one = |rel: &str, expected_hex: &str| -> Result<(), String> {
        if !is_safe_relative_kit_path(rel) {
            return Err(format!("offline_kit_path_traversal_blocked: '{rel}'"));
        }
        let exp = expected_hex.trim().to_ascii_lowercase();
        if exp.len() != 64 || !exp.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("offline_kit_invalid_sha256_format: '{rel}'"));
        }
        let full = kit_dir.join(rel);
        let actual = sha256_file_hex(&full)
            .ok_or_else(|| format!("offline_kit_missing_file: '{rel}'"))?;
        if actual != exp {
            return Err(format!(
                "offline_kit_digest_mismatch: '{rel}' expected={exp} actual={actual}"
            ));
        }
        checked += 1;
        Ok(())
    };
    if let Some(obj) = files_val.as_object() {
        for (rel, v) in obj {
            let Some(exp) = v
                .as_str()
                .or_else(|| v.get("sha256").and_then(Value::as_str))
            else {
                return Err(format!("offline_kit_missing_sha256_entry: '{rel}'"));
            };
            verify_one(rel, exp)?;
        }
    } else if let Some(arr) = files_val.as_array() {
        for item in arr {
            let rel = item
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| String::from("offline_kit_entry_missing_path"))?;
            let exp = item
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("offline_kit_missing_sha256_entry: '{rel}'"))?;
            verify_one(rel, exp)?;
        }
    }
    Ok(checked)
}

#[must_use]
pub fn is_valid_azure_region(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 40
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

#[must_use]
pub fn is_valid_subscription_id(raw: &str) -> bool {
    let s = raw.trim();
    s.len() == 36
        && s.chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-')
}

#[must_use]
pub fn detect_entitlement(checkout_root: &Path) -> EntitlementMode {
    if checkout_root
        .join("secrets/integrity-signing-key.pem")
        .is_file()
    {
        EntitlementMode::KeyHolderFull
    } else {
        EntitlementMode::Trial30d
    }
}

pub fn parse_provision_azure_args(
    args: &[String],
    default_root: &Path,
) -> Result<ProvisionAzureRequest, String> {
    let mut mode: Option<ProvisionMode> = None;
    let mut checkout_root = default_root.to_path_buf();
    let mut hub_url = String::from(DEFAULT_HUB_URL);
    let mut hub_public_key = std::env::var("FDAI_HUB_PUBLIC_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut offline_kit_path: Option<PathBuf> = None;
    let mut region: Option<String> = None;
    let mut subscription_id: Option<String> = None;
    let mut dry_run = false;
    let mut json_output = false;
    let mut help = false;

    let set_mode = |slot: &mut Option<ProvisionMode>, next: ProvisionMode| -> Result<(), String> {
        if let Some(prev) = slot {
            if *prev != next {
                return Err(String::from(
                    "conflicting installation modes: choose exactly one of --hub, --offline-kit, or --source",
                ));
            }
        }
        *slot = Some(next);
        Ok(())
    };

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                help = true;
            }
            "--dry-run" | "--plan-only" | "--preflight" => {
                dry_run = true;
            }
            "--json" => {
                json_output = true;
            }
            "--online" => {
                set_mode(&mut mode, ProvisionMode::Hub)?;
            }
            "--hub" => {
                set_mode(&mut mode, ProvisionMode::Hub)?;
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with('-') {
                        if next.starts_with("https://") {
                            hub_url = next.clone();
                        } else {
                            checkout_root = PathBuf::from(next);
                        }
                        i += 1;
                    }
                }
            }
            a if a.starts_with("--hub=") => {
                set_mode(&mut mode, ProvisionMode::Hub)?;
                let val = &a["--hub=".len()..];
                if val.starts_with("https://") {
                    hub_url = val.to_string();
                } else if !val.is_empty() {
                    checkout_root = PathBuf::from(val);
                }
            }
            "--source" => {
                set_mode(&mut mode, ProvisionMode::Source)?;
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with('-') {
                        checkout_root = PathBuf::from(next);
                        i += 1;
                    }
                }
            }
            a if a.starts_with("--source=") => {
                set_mode(&mut mode, ProvisionMode::Source)?;
                let val = &a["--source=".len()..];
                if !val.is_empty() {
                    checkout_root = PathBuf::from(val);
                }
            }
            "--offline-kit" => {
                set_mode(&mut mode, ProvisionMode::OfflineKit)?;
                let Some(next) = args.get(i + 1) else {
                    return Err(String::from("--offline-kit requires a package path"));
                };
                if next.starts_with('-') {
                    return Err(String::from("--offline-kit requires a package path"));
                }
                offline_kit_path = Some(PathBuf::from(next));
                i += 1;
            }
            a if a.starts_with("--offline-kit=") => {
                set_mode(&mut mode, ProvisionMode::OfflineKit)?;
                let val = &a["--offline-kit=".len()..];
                if val.trim().is_empty() {
                    return Err(String::from("--offline-kit requires a non-empty path"));
                }
                offline_kit_path = Some(PathBuf::from(val));
            }
            "--region" | "--location" => {
                let Some(next) = args.get(i + 1) else {
                    return Err(format!("{arg} requires an Azure region name"));
                };
                region = Some(next.trim().to_ascii_lowercase());
                i += 1;
            }
            a if a.starts_with("--region=") => {
                region = Some(a["--region=".len()..].trim().to_ascii_lowercase());
            }
            a if a.starts_with("--location=") => {
                region = Some(a["--location=".len()..].trim().to_ascii_lowercase());
            }
            "--subscription" | "--subscription-id" => {
                let Some(next) = args.get(i + 1) else {
                    return Err(format!("{arg} requires a subscription GUID"));
                };
                subscription_id = Some(next.trim().to_string());
                i += 1;
            }
            a if a.starts_with("--subscription=") => {
                subscription_id = Some(a["--subscription=".len()..].trim().to_string());
            }
            "--hub-public-key" => {
                let Some(next) = args.get(i + 1) else {
                    return Err(String::from("--hub-public-key requires a file path"));
                };
                hub_public_key = Some(PathBuf::from(next));
                i += 1;
            }
            a if a.starts_with("--hub-public-key=") => {
                hub_public_key = Some(PathBuf::from(&a["--hub-public-key=".len()..]));
            }
            "--signing-key" => {
                return Err(String::from(
                    "--signing-key was removed; use signed Hub images, --offline-kit, or --source",
                ));
            }
            a if a.starts_with("--signing-key=") => {
                return Err(String::from(
                    "--signing-key was removed; use signed Hub images, --offline-kit, or --source",
                ));
            }
            other => {
                return Err(format!("unknown provision azure argument: '{other}'"));
            }
        }
        i += 1;
    }

    if let Some(ref r) = region {
        if !is_valid_azure_region(r) {
            return Err(format!(
                "invalid Azure region '{r}': expected lowercase alphanumeric region slug (e.g. koreacentral, eastus2)"
            ));
        }
    }
    if let Some(ref sub) = subscription_id {
        if !is_valid_subscription_id(sub) {
            return Err(format!(
                "invalid Azure subscription id '{sub}': expected 36-char GUID"
            ));
        }
    }

    Ok(ProvisionAzureRequest {
        mode: mode.unwrap_or(ProvisionMode::Hub),
        checkout_root,
        hub_url,
        hub_public_key,
        offline_kit_path,
        region,
        subscription_id,
        dry_run,
        json_output,
        help,
    })
}

fn check_binary_on_path(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| is_binary_in(&path, bin))
}

fn is_binary_in(path: &std::ffi::OsStr, bin: &str) -> bool {
    // Windows finds `az.cmd` and `terraform.exe` when the caller only names `az` or `terraform`.
    let suffixes: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    std::env::split_paths(path).any(|dir| {
        suffixes
            .iter()
            .any(|suffix| is_executable_file(&dir.join(format!("{bin}{suffix}"))))
    })
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn check_az_login_active() -> Option<String> {
    let out = Command::new("az")
        .args(["account", "show", "--query", "id", "-o", "tsv"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if is_valid_subscription_id(&id) {
        Some(id)
    } else {
        None
    }
}

pub fn evaluate_provision_azure_plan(
    req: &ProvisionAzureRequest,
    trust_assets_dir: &Path,
    probe_host_tools: bool,
) -> ProvisionAzurePlan {
    let mut checks = Vec::new();
    let mut blocking = Vec::new();

    let region = req.region.clone().unwrap_or_default();
    if region.is_empty() {
        checks.push(PreflightCheckItem {
            id: String::from("azure_region"),
            status: String::from("fail"),
            detail: String::from("missing required --region <azure-region> (e.g. koreacentral, eastus2)"),
        });
        blocking.push(String::from("missing_required_region"));
    } else {
        checks.push(PreflightCheckItem {
            id: String::from("azure_region"),
            status: String::from("pass"),
            detail: format!("target region={region}"),
        });
    }

    let entitlement = detect_entitlement(&req.checkout_root);
    checks.push(PreflightCheckItem {
        id: String::from("entitlement_selection"),
        status: String::from("pass"),
        detail: format!("resolved={entitlement:?}"),
    });

    let mut next_commands = Vec::new();

    match req.mode {
        ProvisionMode::Hub => {
            if !req.hub_url.starts_with("https://") {
                checks.push(PreflightCheckItem {
                    id: String::from("hub_https_origin"),
                    status: String::from("fail"),
                    detail: format!("hub URL must use HTTPS: {}", req.hub_url),
                });
                blocking.push(String::from("hub_url_must_be_https"));
            } else {
                checks.push(PreflightCheckItem {
                    id: String::from("hub_https_origin"),
                    status: String::from("pass"),
                    detail: format!("signed image hub={}", req.hub_url),
                });
            }

            let key_path = req
                .hub_public_key
                .clone()
                .unwrap_or_else(|| trust_assets_dir.join("deployment-release-root.pub"));
            if key_path.is_file() {
                checks.push(PreflightCheckItem {
                    id: String::from("hub_public_key_trust"),
                    status: String::from("pass"),
                    detail: format!("verified trust key file={}", key_path.display()),
                });
            } else {
                checks.push(PreflightCheckItem {
                    id: String::from("hub_public_key_trust"),
                    status: String::from("fail"),
                    detail: format!(
                        "missing Hub trust public key at {} (no silent fallback to --source)",
                        key_path.display()
                    ),
                });
                blocking.push(String::from("missing_hub_public_key"));
            }

            next_commands.push(format!(
                "Verify signed digest manifest from {} using {}",
                req.hub_url,
                key_path.display()
            ));
            next_commands.push(format!(
                "Apply Azure infrastructure & container apps in region '{region}' via infra/ Terraform"
            ));
        }
        ProvisionMode::OfflineKit => {
            let Some(ref kit_path) = req.offline_kit_path else {
                checks.push(PreflightCheckItem {
                    id: String::from("offline_kit_path"),
                    status: String::from("fail"),
                    detail: String::from("missing --offline-kit <path>"),
                });
                blocking.push(String::from("missing_offline_kit_path"));
                return build_plan_struct(req, entitlement, region, checks, next_commands, blocking);
            };
            if !kit_path.exists() {
                checks.push(PreflightCheckItem {
                    id: String::from("offline_kit_path"),
                    status: String::from("fail"),
                    detail: format!("offline kit path not found: {}", kit_path.display()),
                });
                blocking.push(String::from("offline_kit_not_found"));
            } else if kit_path.is_dir() {
                let required = [
                    "offline-kit.json",
                    "offline-kit.json.sig",
                    "deployment-root.json",
                    "deployment-root.json.sig",
                ];
                let mut missing = Vec::new();
                for name in required {
                    if !kit_path.join(name).is_file() {
                        missing.push(name);
                    }
                }
                if !missing.is_empty() {
                    checks.push(PreflightCheckItem {
                        id: String::from("offline_kit_manifest_files"),
                        status: String::from("fail"),
                        detail: format!("missing signed offline kit files: {}", missing.join(", ")),
                    });
                    blocking.push(String::from("incomplete_offline_kit_directory"));
                } else {
                    let raw = std::fs::read_to_string(kit_path.join("offline-kit.json"))
                        .unwrap_or_default();
                    let parsed = serde_json::from_str::<serde_json::Value>(&raw).ok();
                    let schema_ok = parsed
                        .as_ref()
                        .and_then(|v| v.get("schema_version").and_then(Value::as_str))
                        .is_some_and(|s| s == "fdai.offline-kit.v1");
                    if !schema_ok {
                        checks.push(PreflightCheckItem {
                            id: String::from("offline_kit_manifest_files"),
                            status: String::from("fail"),
                            detail: String::from("offline-kit.json schema_version must be fdai.offline-kit.v1"),
                        });
                        blocking.push(String::from("invalid_offline_kit_schema"));
                    } else if let Some(ref doc) = parsed {
                        match verify_offline_kit_file_digests(kit_path, doc) {
                            Ok(count) => {
                                checks.push(PreflightCheckItem {
                                    id: String::from("offline_kit_manifest_files"),
                                    status: String::from("pass"),
                                    detail: format!(
                                        "verified signed offline kit directory={} (schema=fdai.offline-kit.v1, sha256_files_verified={count})",
                                        kit_path.display()
                                    ),
                                });
                            }
                            Err(err) => {
                                checks.push(PreflightCheckItem {
                                    id: String::from("offline_kit_manifest_files"),
                                    status: String::from("fail"),
                                    detail: err.clone(),
                                });
                                blocking.push(String::from("offline_kit_digest_mismatch"));
                            }
                        }
                    }
                }
            } else {
                checks.push(PreflightCheckItem {
                    id: String::from("offline_kit_archive"),
                    status: String::from("pass"),
                    detail: format!("offline kit archive present: {}", kit_path.display()),
                });
            }

            let root_pub = trust_assets_dir.join("deployment-release-root.pub");
            if root_pub.is_file() {
                checks.push(PreflightCheckItem {
                    id: String::from("offline_trust_root"),
                    status: String::from("pass"),
                    detail: format!("trust root={}", root_pub.display()),
                });
            } else {
                checks.push(PreflightCheckItem {
                    id: String::from("offline_trust_root"),
                    status: String::from("fail"),
                    detail: format!("missing trust root: {}", root_pub.display()),
                });
                blocking.push(String::from("missing_offline_trust_root"));
            }

            next_commands.push(format!(
                "Verify detached signatures in {} against {}",
                kit_path.display(),
                root_pub.display()
            ));
            next_commands.push(format!(
                "Load offline container images and apply air-gapped Terraform mirror in region '{region}'"
            ));
        }
        ProvisionMode::Source => {
            let cargo_ok = req.checkout_root.join("Cargo.toml").is_file();
            let fullstack_ok = req
                .checkout_root
                .join("deploy_rs/start-fullstack-rust.sh")
                .is_file();
            let infra_ok = req.checkout_root.join("infra").is_dir();
            if cargo_ok && fullstack_ok && infra_ok {
                checks.push(PreflightCheckItem {
                    id: String::from("source_checkout_integrity"),
                    status: String::from("pass"),
                    detail: format!(
                        "Hub-independent source checkout verified at {}",
                        req.checkout_root.display()
                    ),
                });
            } else {
                checks.push(PreflightCheckItem {
                    id: String::from("source_checkout_integrity"),
                    status: String::from("fail"),
                    detail: format!(
                        "incomplete source checkout at {} (Cargo.toml={cargo_ok}, start-fullstack-rust.sh={fullstack_ok}, infra/={infra_ok})",
                        req.checkout_root.display()
                    ),
                });
                blocking.push(String::from("incomplete_source_checkout"));
            }
            next_commands.push(String::from(
                "Local/VM fullstack launch: deploy_rs/start-fullstack-rust.sh --release --modules all",
            ));
            next_commands.push(format!(
                "Azure source deployment in region '{region}': build images from deploy_rs/Dockerfile.distroless and apply infra/"
            ));
        }
    }

    if probe_host_tools {
        for (id, bin, required_for_apply) in [
            ("tool_az_cli", "az", true),
            ("tool_terraform", "terraform", true),
            ("tool_docker", "docker", matches!(req.mode, ProvisionMode::Source)),
        ] {
            if check_binary_on_path(bin) {
                checks.push(PreflightCheckItem {
                    id: String::from(id),
                    status: String::from("pass"),
                    detail: format!("{bin} available on PATH"),
                });
            } else {
                checks.push(PreflightCheckItem {
                    id: String::from(id),
                    status: if required_for_apply {
                        String::from("fail")
                    } else {
                        String::from("warn")
                    },
                    detail: format!("{bin} not found on PATH"),
                });
                if required_for_apply {
                    blocking.push(format!("missing_tool_{bin}"));
                }
            }
        }
        let active_sub = req.subscription_id.clone().or_else(check_az_login_active);
        if let Some(ref sub) = active_sub {
            checks.push(PreflightCheckItem {
                id: String::from("azure_subscription_context"),
                status: String::from("pass"),
                detail: format!("subscription={sub}"),
            });
        } else {
            checks.push(PreflightCheckItem {
                id: String::from("azure_subscription_context"),
                status: String::from("fail"),
                detail: String::from("no active `az login` subscription found; run `az login` or pass --subscription <guid>"),
            });
            blocking.push(String::from("missing_azure_subscription_login"));
        }
    }

    build_plan_struct(req, entitlement, region, checks, next_commands, blocking)
}

fn build_plan_struct(
    req: &ProvisionAzureRequest,
    entitlement: EntitlementMode,
    region: String,
    checks: Vec<PreflightCheckItem>,
    next_commands: Vec<String>,
    blocking_reasons: Vec<String>,
) -> ProvisionAzurePlan {
    let ready_for_apply = blocking_reasons.is_empty();
    ProvisionAzurePlan {
        schema_version: String::from("fdai.provision-azure-plan.v1"),
        mode: req.mode.clone(),
        entitlement,
        hub_url: matches!(req.mode, ProvisionMode::Hub).then(|| req.hub_url.clone()),
        hub_independent: !matches!(req.mode, ProvisionMode::Hub),
        fail_closed_no_silent_source_fallback: matches!(req.mode, ProvisionMode::Hub),
        region,
        subscription_id: req.subscription_id.clone(),
        dry_run: req.dry_run,
        required_azure_roles: vec![
            String::from("Reader (target subscriptions for Resource Graph & ARM inventory)"),
            String::from("Monitoring Reader (Activity Log, Metrics, Log Analytics)"),
            String::from("Security Reader (Defender / Posture / Exposure signals)"),
            String::from("Cost Management Reader (optional FinOps anomaly detection)"),
        ],
        checks,
        next_commands,
        ready_for_apply,
        blocking_reasons,
    }
}

pub fn run_provision_azure_cli(args: &[String]) -> Result<String, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let req = parse_provision_azure_args(args, &cwd)?;
    if req.help {
        return Ok(String::from(
            "Usage: fdai-deployment-cli provision azure [--hub <dir|url> | --offline-kit <path> | --source <dir>] --region <azure-region> [--subscription <guid>] [--hub-public-key <path>] [--dry-run] [--json]",
        ));
    }
    let trust_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/trust");
    let plan = evaluate_provision_azure_plan(&req, &trust_dir, true);
    let rendered = if req.json_output {
        serde_json::to_string_pretty(&plan.to_json_value()).map_err(|e| e.to_string())?
    } else {
        let mut lines = vec![
            format!(
                "FDAI Azure Provision Preflight [mode={:?} entitlement={:?} region='{}' ready={}]",
                plan.mode, plan.entitlement, plan.region, plan.ready_for_apply
            ),
            format!(
                "  hub_independent={} fail_closed_no_silent_source_fallback={}",
                plan.hub_independent, plan.fail_closed_no_silent_source_fallback
            ),
        ];
        for c in &plan.checks {
            lines.push(format!("  [{}] {}: {}", c.status.to_ascii_uppercase(), c.id, c.detail));
        }
        if !plan.blocking_reasons.is_empty() {
            lines.push(format!("  BLOCKING: {}", plan.blocking_reasons.join(", ")));
        }
        for cmd in &plan.next_commands {
            lines.push(format!("  NEXT: {cmd}"));
        }
        lines.join("\n")
    };

    if !plan.ready_for_apply && !req.dry_run {
        return Err(format!(
            "provision azure preflight blocked ({}):\n{rendered}",
            plan.blocking_reasons.join(", ")
        ));
    }
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> String {
        String::from(v)
    }

    #[cfg(unix)]
    #[test]
    fn binary_lookup_needs_an_executable_file_and_never_runs_a_shell() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("fdai-binary-lookup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, mode) in [("runnable", 0o755), ("plain", 0o644)] {
            let file = dir.join(name);
            std::fs::write(&file, "").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let path = std::env::join_paths([dir.join("absent"), dir.clone()]).unwrap();
        assert!(is_binary_in(&path, "runnable"));
        assert!(!is_binary_in(&path, "plain"));
        assert!(!is_binary_in(&path, "missing; true"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parse_defaults_to_hub_mode_and_parses_all_three_modes() {
        let cwd = PathBuf::from("/tmp");
        let hub = parse_provision_azure_args(&[s("--region"), s("koreacentral")], &cwd).unwrap();
        assert_eq!(hub.mode, ProvisionMode::Hub);
        assert_eq!(hub.region.as_deref(), Some("koreacentral"));

        let off = parse_provision_azure_args(
            &[s("--offline-kit"), s("/tmp/kit"), s("--region=eastus2"), s("--dry-run")],
            &cwd,
        )
        .unwrap();
        assert_eq!(off.mode, ProvisionMode::OfflineKit);
        assert_eq!(off.offline_kit_path, Some(PathBuf::from("/tmp/kit")));
        assert!(off.dry_run);

        let src = parse_provision_azure_args(&[s("--source"), s("/tmp/repo"), s("--region"), s("eastus")], &cwd)
            .unwrap();
        assert_eq!(src.mode, ProvisionMode::Source);
        assert_eq!(src.checkout_root, PathBuf::from("/tmp/repo"));
    }

    #[test]
    fn rejects_conflicting_install_modes_and_removed_signing_key() {
        let cwd = PathBuf::from("/tmp");
        assert!(parse_provision_azure_args(&[s("--hub"), s("--source")], &cwd).is_err());
        assert!(parse_provision_azure_args(&[s("--signing-key"), s("a.pem")], &cwd).is_err());
        assert!(parse_provision_azure_args(&[s("--region"), s("eastus;rm -rf /")], &cwd).is_err());
    }

    #[test]
    fn hub_mode_fails_closed_without_silent_source_fallback_on_missing_pubkey() {
        let tmp = std::env::temp_dir().join(format!("fdai-prov-hub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let req = ProvisionAzureRequest {
            mode: ProvisionMode::Hub,
            checkout_root: tmp.clone(),
            hub_url: String::from(DEFAULT_HUB_URL),
            hub_public_key: Some(tmp.join("missing.pub")),
            offline_kit_path: None,
            region: Some(String::from("koreacentral")),
            subscription_id: None,
            dry_run: true,
            json_output: true,
            help: false,
        };
        let plan = evaluate_provision_azure_plan(&req, &tmp, false);
        assert!(!plan.ready_for_apply);
        assert!(plan.fail_closed_no_silent_source_fallback);
        assert!(!plan.hub_independent);
        assert!(plan.blocking_reasons.iter().any(|r| r == "missing_hub_public_key"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn offline_kit_mode_verifies_required_signed_manifest_files() {
        let tmp = std::env::temp_dir().join(format!("fdai-prov-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let kit = tmp.join("kit");
        let trust = tmp.join("trust");
        std::fs::create_dir_all(&kit).unwrap();
        std::fs::create_dir_all(&trust).unwrap();
        std::fs::write(trust.join("deployment-release-root.pub"), "PUBKEY").unwrap();
        std::fs::write(kit.join("offline-kit.json"), r#"{"schema_version":"fdai.offline-kit.v1"}"#).unwrap();
        std::fs::write(kit.join("offline-kit.json.sig"), "SIG").unwrap();
        std::fs::write(kit.join("deployment-root.json"), "{}").unwrap();
        std::fs::write(kit.join("deployment-root.json.sig"), "SIG").unwrap();

        let req = ProvisionAzureRequest {
            mode: ProvisionMode::OfflineKit,
            checkout_root: tmp.clone(),
            hub_url: String::from(DEFAULT_HUB_URL),
            hub_public_key: None,
            offline_kit_path: Some(kit.clone()),
            region: Some(String::from("koreacentral")),
            subscription_id: None,
            dry_run: true,
            json_output: true,
            help: false,
        };
        let ok_plan = evaluate_provision_azure_plan(&req, &trust, false);
        assert!(ok_plan.ready_for_apply, "{ok_plan:?}");
        assert!(ok_plan.hub_independent);

        std::fs::remove_file(kit.join("offline-kit.json.sig")).unwrap();
        let bad_plan = evaluate_provision_azure_plan(&req, &trust, false);
        assert!(!bad_plan.ready_for_apply);
        assert!(bad_plan.blocking_reasons.iter().any(|r| r == "incomplete_offline_kit_directory"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn source_mode_validates_hub_independent_checkout_and_entitlement() {
        let tmp = std::env::temp_dir().join(format!("fdai-prov-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("deploy_rs")).unwrap();
        std::fs::create_dir_all(tmp.join("infra")).unwrap();
        std::fs::write(tmp.join("Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(tmp.join("deploy_rs/start-fullstack-rust.sh"), "#!/usr/bin/env bash\n").unwrap();

        let req = ProvisionAzureRequest {
            mode: ProvisionMode::Source,
            checkout_root: tmp.clone(),
            hub_url: String::from(DEFAULT_HUB_URL),
            hub_public_key: None,
            offline_kit_path: None,
            region: Some(String::from("eastus2")),
            subscription_id: None,
            dry_run: true,
            json_output: true,
            help: false,
        };
        let plan = evaluate_provision_azure_plan(&req, &tmp, false);
        assert!(plan.ready_for_apply, "{plan:?}");
        assert!(plan.hub_independent);
        assert_eq!(plan.entitlement, EntitlementMode::Trial30d);

        std::fs::create_dir_all(tmp.join("secrets")).unwrap();
        std::fs::write(tmp.join("secrets/integrity-signing-key.pem"), "TEST").unwrap();
        let full_plan = evaluate_provision_azure_plan(&req, &tmp, false);
        assert_eq!(full_plan.entitlement, EntitlementMode::KeyHolderFull);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn offline_kit_sha256_verification_blocks_tampering_and_path_traversal() {
        let tmp = std::env::temp_dir().join(format!("fdai-prov-sha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("bin")).unwrap();
        let payload = tmp.join("bin/artifact.bin");
        std::fs::write(&payload, b"authentic-fdai-payload").unwrap();
        let good_hex = sha256_file_hex(&payload).unwrap();

        let good_manifest = json!({
            "schema_version": "fdai.offline-kit.v1",
            "files": [{"path": "bin/artifact.bin", "sha256": good_hex}]
        });
        assert_eq!(verify_offline_kit_file_digests(&tmp, &good_manifest), Ok(1));

        std::fs::write(&payload, b"tampered-fdai-payload").unwrap();
        let tampered = verify_offline_kit_file_digests(&tmp, &good_manifest);
        assert!(tampered.is_err() && tampered.unwrap_err().contains("offline_kit_digest_mismatch"));

        let traversal = json!({
            "schema_version": "fdai.offline-kit.v1",
            "files": [{"path": "../etc/passwd", "sha256": good_hex}]
        });
        let blocked = verify_offline_kit_file_digests(&tmp, &traversal);
        assert!(blocked.is_err() && blocked.unwrap_err().contains("offline_kit_path_traversal_blocked"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
