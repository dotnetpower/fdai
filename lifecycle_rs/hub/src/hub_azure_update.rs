//! Azure direct-managed installation discovery and in-place update orchestration.
//!
//! Bridges existing Azure ACA/AKS FDAI installations (deployed via `/setup` or pre-existing
//! in the operator's Azure subscription) with the embedded `update-console-azure.sh` engine,
//! without forging Ed25519 Lifecycle Agent enrollments or weakening TUF trust boundaries.

use crate::hub_bootstrap_exec::{is_live_bootstrap_execute_enabled, redact_log_secrets};
use crate::hub_bootstrap_validation::{
    validate_azure_resource_group, validate_azure_subscription_id, validate_release_channel,
    validate_release_version,
};
use crate::hub_catalog::fetch_http_get_bounded;
use crate::hub_routes::{err_resp, json_resp};
use crate::hub_state::{now_unix_secs, parse_strict_json_object, HubError, LifecycleHubState};
use crate::hub_update_exec::resolve_update_script;
use fdai_http_runtime::axum::body::to_bytes;
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::format_utc_rfc3339_now;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

const DEFAULT_PUBLIC_RELEASE_HUB_URL: &str = "https://hub.msfdai.com";
const MAX_UPDATE_REQ_BYTES: usize = 16 * 1024;
const MAX_UPDATE_LOG_LINES: usize = 400;
const MAX_CATALOG_LOOKUP_BYTES: usize = 4 * 1024 * 1024;
const UPDATE_TIMEOUT_SECS: u64 = 1_800;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureWorkloadSnapshot {
    pub component: String,
    pub name: String,
    pub image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureDirectInstallationRecord {
    pub resource_group: String,
    #[serde(default)]
    pub subscription_id: String,
    #[serde(default)]
    pub region: String,
    #[serde(default = "default_runtime_aca")]
    pub runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_release: Option<String>,
    #[serde(default = "default_channel_release")]
    pub channel: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workloads: Vec<AzureWorkloadSnapshot>,
    #[serde(default)]
    pub lifecycle_agent_detected: bool,
    #[serde(default = "default_source_setup")]
    pub source: String,
    #[serde(default)]
    pub last_seen_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated_at: Option<String>,
}

fn default_runtime_aca() -> String {
    String::from("aca")
}

fn default_channel_release() -> String {
    String::from("RELEASE")
}

fn default_source_setup() -> String {
    String::from("setup")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureUpdatePlanItem {
    pub component: String,
    pub status: String,
    #[serde(default)]
    pub workload: String,
    #[serde(default)]
    pub current_image: String,
    #[serde(default)]
    pub target_image: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureUpdateLogLine {
    pub seq: u64,
    pub stream: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AzureDirectUpdateJob {
    pub job_id: String,
    pub phase: String,
    pub stage: String,
    pub stage_index: usize,
    pub stage_total: usize,
    pub dry_run: bool,
    pub resource_group: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription_id: Option<String>,
    pub runtime: String,
    pub channel: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_version: Option<String>,
    pub components: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_mode: Option<String>,
    pub signature_verified: bool,
    pub already_current: bool,
    pub rollback_triggered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console_url: Option<String>,
    pub plan_items: Vec<AzureUpdatePlanItem>,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub cli_command: String,
    pub logs: Vec<AzureUpdateLogLine>,
    #[serde(skip)]
    pub next_log_seq: u64,
}

#[derive(Default)]
pub struct AzureDirectUpdateRuntime {
    pub current_job: Option<AzureDirectUpdateJob>,
    pub abort_tx: Option<oneshot::Sender<()>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AzureDirectUpdateRequest {
    pub resource_group: String,
    #[serde(default)]
    pub subscription_id: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub target_version: Option<String>,
    #[serde(default)]
    pub components: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub dry_run: bool,
    #[serde(default)]
    pub skip_migrations: bool,
    #[serde(default)]
    pub allow_rollback: bool,
    #[serde(default)]
    pub override_lifecycle_agent: bool,
}

fn default_true() -> bool {
    true
}

#[must_use]
pub fn normalize_runtime(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "aks" | "kubernetes" | "k8s" => String::from("aks"),
        "aca" | "container-apps" | "containerapps" => String::from("aca"),
        "auto" | "" => String::from("auto"),
        other => other.to_string(),
    }
}

fn resolve_https_release_hub_url(hub: &LifecycleHubState) -> String {
    if let Ok(guard) = hub.data.read() {
        let ep = guard.release_connection.endpoint.trim().trim_end_matches('/');
        if ep.starts_with("https://") {
            return ep.to_string();
        }
    }
    if let Ok(env_ep) = std::env::var("FDAI_RELEASE_HUB_URL") {
        let ep = env_ep.trim().trim_end_matches('/');
        if ep.starts_with("https://") {
            return ep.to_string();
        }
    }
    String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL)
}

fn extract_image_digest(image: &str) -> Option<String> {
    let (_, rest) = image.split_once("@sha256:")?;
    let hex = rest.trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("sha256:{}", hex.to_ascii_lowercase()))
    } else {
        None
    }
}

fn extract_image_tag(image: &str) -> Option<String> {
    let no_digest = image.split('@').next().unwrap_or(image);
    let last = no_digest.rsplit('/').next().unwrap_or(no_digest);
    let (_, tag) = last.split_once(':')?;
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn looks_like_semver(raw: &str) -> Option<String> {
    let stripped = raw.trim().trim_start_matches(['v', 'V']);
    let core = stripped.split(['-', '+']).next().unwrap_or(stripped);
    let mut parts = core.split('.');
    let _maj = parts.next()?.parse::<u64>().ok()?;
    let _min = parts.next()?.parse::<u64>().ok()?;
    let _pat = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(stripped.to_string())
}

fn classify_component_from_app(name: &str, image: &str) -> Option<&'static str> {
    let img_l = image.to_ascii_lowercase();
    let name_l = name.to_ascii_lowercase();
    if img_l.contains("fdai-console-v1")
        || img_l.contains("console-v1")
        || img_l.contains("fdai-console-v4")
    {
        return Some("console-v1");
    }
    if img_l.contains("fdai-operator-service") || img_l.contains("operator-service") {
        return Some("operator-service");
    }
    if img_l.contains("fdai-core-control-plane") || img_l.contains("core-control-plane") {
        return Some("core-control-plane");
    }
    if name_l.contains("fdai") {
        if name_l.contains("console") || name_l.contains("-web") {
            return Some("console-v1");
        }
        if name_l.contains("operator") || name_l.contains("-ops") {
            return Some("operator-service");
        }
        if name_l.contains("core") {
            return Some("core-control-plane");
        }
    }
    None
}

/// Parses `az containerapp list -o json` output into discovered FDAI installations grouped by RG.
#[must_use]
pub fn parse_aca_discovery_json(
    raw_json: &str,
    subscription_id: &str,
    catalog_digest_versions: &BTreeMap<String, String>,
) -> Vec<AzureDirectInstallationRecord> {
    let Ok(Value::Array(apps)) = serde_json::from_str::<Value>(raw_json) else {
        return Vec::new();
    };
    let now = format_utc_rfc3339_now();
    let mut by_rg: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for app in &apps {
        let rg = app
            .get("resourceGroup")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(rg) = rg {
            by_rg.entry(rg.to_string()).or_default().push(app);
        }
    }

    let mut discovered = Vec::new();
    for (rg, rg_apps) in by_rg {
        let mut workloads: Vec<AzureWorkloadSnapshot> = Vec::new();
        let mut region = String::new();
        let mut console_url: Option<String> = None;
        let mut lifecycle_agent_detected = false;

        for app in rg_apps {
            let app_name = app.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if region.is_empty() {
                if let Some(loc) = app.get("location").and_then(Value::as_str) {
                    region = loc.trim().to_ascii_lowercase().replace(' ', "");
                }
            }
            let containers = app
                .pointer("/properties/template/containers")
                .and_then(Value::as_array);
            let first_image = containers
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("image"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();

            if app_name.to_ascii_lowercase().contains("lifecycle-agent")
                || containers.is_some_and(|arr| {
                    arr.iter().any(|c| {
                        c.get("image")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains("fdai-lifecycle-agent")
                    })
                })
            {
                lifecycle_agent_detected = true;
            }

            let Some(component) = classify_component_from_app(app_name, first_image) else {
                continue;
            };
            if workloads.iter().any(|w| w.component == component) {
                continue;
            }
            let digest = extract_image_digest(first_image);
            let tag_version = extract_image_tag(first_image).and_then(|t| looks_like_semver(&t));
            let resolved_version = tag_version.or_else(|| {
                digest
                    .as_ref()
                    .and_then(|dg| catalog_digest_versions.get(dg).cloned())
            });
            let revision = app
                .pointer("/properties/latestReadyRevisionName")
                .or_else(|| app.pointer("/properties/latestRevisionName"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            if component == "console-v1" {
                if let Some(fqdn) = app
                    .pointer("/properties/configuration/ingress/fqdn")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    console_url = Some(format!("https://{fqdn}"));
                }
            }

            workloads.push(AzureWorkloadSnapshot {
                component: component.to_string(),
                name: app_name.to_string(),
                image: first_image.to_string(),
                current_version: resolved_version,
                current_digest: digest,
                revision,
            });
        }

        if workloads.is_empty() {
            continue;
        }
        // Stable ordering: core -> operator -> console
        workloads.sort_by_key(|w| match w.component.as_str() {
            "core-control-plane" => 0,
            "operator-service" => 1,
            "console-v1" => 2,
            _ => 3,
        });

        let current_release = ["console-v1", "operator-service", "core-control-plane"]
            .iter()
            .find_map(|comp| {
                workloads
                    .iter()
                    .find(|w| w.component == *comp)
                    .and_then(|w| w.current_version.clone())
            });

        discovered.push(AzureDirectInstallationRecord {
            resource_group: rg,
            subscription_id: subscription_id.to_string(),
            region,
            runtime: String::from("aca"),
            edition: None,
            database_mode: None,
            console_url,
            current_release,
            channel: String::from("RELEASE"),
            workloads,
            lifecycle_agent_detected,
            source: String::from("discovered"),
            last_seen_at: now.clone(),
            last_updated_at: None,
        });
    }
    discovered
}

/// Builds digest -> highest SemVer release ID lookup table from a Release Hub `/v1/catalog/export` JSON payload.
#[must_use]
pub fn build_catalog_digest_version_map(export_json: &Value) -> BTreeMap<String, String> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let Some(releases) = export_json.get("releases").and_then(Value::as_array) else {
        return map;
    };
    let mut valid_rows: Vec<(String, &Value)> = releases
        .iter()
        .filter(|row| row.get("recalled_at").is_none_or(Value::is_null))
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?;
            let semver = looks_like_semver(id)?;
            Some((semver, row))
        })
        .collect();
    valid_rows.sort_by(|(a, _), (b, _)| crate::hub_state::compare_semver(a, b));

    for (ver, row) in valid_rows {
        let manifest_val = match row.get("manifest") {
            Some(Value::String(raw)) => serde_json::from_str::<Value>(raw).ok(),
            Some(v @ Value::Object(_)) => Some(v.clone()),
            _ => None,
        };
        let Some(manifest) = manifest_val else {
            continue;
        };
        if let Some(images) = manifest.get("images").and_then(Value::as_array) {
            for item in images {
                let dg = item
                    .get("image_digest")
                    .or_else(|| item.get("digest"))
                    .and_then(Value::as_str)
                    .map(str::trim);
                if let Some(dg) = dg.filter(|s| s.starts_with("sha256:")) {
                    map.insert(dg.to_ascii_lowercase(), ver.clone());
                }
            }
        }
        for key in ["workloads", "components"] {
            if let Some(obj) = manifest.get(key).and_then(Value::as_object) {
                for val in obj.values() {
                    let dg = val
                        .as_str()
                        .or_else(|| val.get("image_digest").and_then(Value::as_str))
                        .or_else(|| val.get("digest").and_then(Value::as_str))
                        .map(str::trim);
                    if let Some(dg) = dg.filter(|s| s.starts_with("sha256:")) {
                        map.insert(dg.to_ascii_lowercase(), ver.clone());
                    }
                }
            }
        }
    }
    map
}

/// Validates and builds `update-console-azure.sh` CLI arguments (no shell interpolation).
pub fn build_update_console_argv(
    req: &AzureDirectUpdateRequest,
    hub_url: &str,
    dev_channel_enabled: bool,
    trusted_public_key_b64: Option<&str>,
) -> Result<(Vec<String>, Vec<String>, String, String), HubError> {
    let rg = validate_azure_resource_group(req.resource_group.trim())
        .map_err(HubError::unprocessable)?;
    let sub_id = match req.subscription_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(validate_azure_subscription_id(raw).map_err(HubError::unprocessable)?),
        None => None,
    };
    let runtime = normalize_runtime(req.runtime.as_deref().unwrap_or("auto"));
    if !matches!(runtime.as_str(), "auto" | "aca" | "aks") {
        return Err(HubError::unprocessable("invalid_runtime"));
    }
    let channel_raw = req.channel.as_deref().unwrap_or("RELEASE").trim();
    let channel = if channel_raw.eq_ignore_ascii_case("all") {
        String::from("all")
    } else {
        let valid = validate_release_channel(channel_raw).map_err(HubError::unprocessable)?;
        if valid == "DEV" && !dev_channel_enabled {
            return Err(HubError::unprocessable("dev_channel_not_enabled"));
        }
        if valid.is_empty() {
            String::from("RELEASE")
        } else {
            valid
        }
    };
    let target_version = match req.target_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let cleaned = raw.trim_start_matches(['v', 'V']);
            let valid = validate_release_version(cleaned).map_err(HubError::unprocessable)?;
            if valid.is_empty() {
                None
            } else {
                Some(valid)
            }
        }
        None => None,
    };

    let resolved_public_key = trusted_public_key_b64
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            std::env::var("FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    let allow_unsigned = std::env::var("FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    if resolved_public_key.is_none() && !allow_unsigned {
        return Err(HubError::conflict("catalog_trust_not_configured"));
    }

    let all_components = [
        "core-control-plane",
        "operator-service",
        "console-v1",
    ];
    let mut selected_components: Vec<String> = Vec::new();
    if let Some(ref comps) = req.components {
        if !comps.is_empty() {
            for raw_c in comps {
                let norm = match raw_c.trim().to_ascii_lowercase().as_str() {
                    "core" | "core-control-plane" | "fdai-core-control-plane" => {
                        "core-control-plane"
                    }
                    "operator" | "operator-api" | "operator-service" | "fdai-operator-service" => {
                        "operator-service"
                    }
                    "console" | "console-web" | "console-v1" | "fdai-console-v1" | "web" => {
                        "console-v1"
                    }
                    _ => return Err(HubError::unprocessable("invalid_component")),
                };
                if !selected_components.iter().any(|c| c == norm) {
                    selected_components.push(norm.to_string());
                }
            }
        }
    }
    if selected_components.is_empty() {
        selected_components = all_components.iter().map(|s| (*s).to_string()).collect();
    } else {
        // Maintain safe ordered rollout: core -> operator -> console
        selected_components.sort_by_key(|c| match c.as_str() {
            "core-control-plane" => 0,
            "operator-service" => 1,
            "console-v1" => 2,
            _ => 3,
        });
    }

    let mut argv = vec![
        String::from("--resource-group"),
        rg,
        String::from("--runtime"),
        runtime.clone(),
        String::from("--hub-url"),
        hub_url.to_string(),
        String::from("--channel"),
        channel.clone(),
        String::from("--yes"),
    ];
    if let Some(pk) = resolved_public_key {
        argv.push(String::from("--hub-public-key"));
        argv.push(pk);
    }
    if dev_channel_enabled {
        argv.push(String::from("--allow-dev"));
    }
    if let Some(sub) = sub_id {
        argv.push(String::from("--subscription"));
        argv.push(sub);
    }
    if let Some(ver) = target_version {
        argv.push(String::from("--version"));
        argv.push(ver);
    }
    if selected_components.len() < all_components.len() {
        argv.push(String::from("--only"));
        argv.push(selected_components.join(","));
    }
    if req.skip_migrations {
        argv.push(String::from("--skip-migrations"));
    }
    if req.allow_rollback {
        argv.push(String::from("--allow-rollback"));
    }
    if req.override_lifecycle_agent {
        argv.push(String::from("--override-lifecycle-agent"));
    }
    if req.dry_run {
        argv.push(String::from("--dry-run"));
    }

    Ok((argv, selected_components, runtime, channel))
}

/// Parses a single stdout/stderr line from `update-console-azure.sh` and updates live job state.
pub fn apply_update_output_line(job: &mut AzureDirectUpdateJob, stream: &str, raw_line: &str) {
    let cleaned = redact_log_secrets(raw_line);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return;
    }
    job.next_log_seq += 1;
    job.logs.push(AzureUpdateLogLine {
        seq: job.next_log_seq,
        stream: stream.to_string(),
        message: cleaned.clone(),
    });
    if job.logs.len() > MAX_UPDATE_LOG_LINES {
        let excess = job.logs.len() - MAX_UPDATE_LOG_LINES;
        job.logs.drain(0..excess);
    }

    if trimmed.contains("Inspecting existing installation") {
        job.stage = String::from("discover");
        job.stage_index = job.stage_index.max(1);
        job.message = String::from("Inspecting existing Azure installation...");
    } else if trimmed.contains("Resolving release") || trimmed.contains("verify-installation-release") {
        job.stage = String::from("resolve");
        job.stage_index = job.stage_index.max(2);
        job.message = String::from("Resolving and verifying target release...");
    } else if trimmed.contains("FDAI Console Update Plan") {
        job.stage = String::from("plan");
        job.stage_index = job.stage_index.max(3);
        job.message = String::from("Computed component update plan.");
    } else if trimmed.contains("Importing ") || trimmed.contains("Private ACR") {
        job.stage = String::from("import");
        job.stage_index = job.stage_index.max(4);
        job.message = String::from("Preparing digest-pinned container images...");
    } else if trimmed.contains("Running ACA DB migration") || trimmed.contains("Running AKS DB migration") {
        job.stage = String::from("migrate");
        job.stage_index = job.stage_index.max(5);
        job.message = String::from("Running database schema migrations...");
    } else if trimmed.contains("Rolling out ") {
        job.stage = String::from("rollout");
        job.stage_index = job.stage_index.max(6);
        job.message = trimmed
            .strip_prefix("[update-console-azure] ")
            .unwrap_or(trimmed)
            .to_string();
    } else if trimmed.contains("Verifying live console")
        || trimmed.contains("Console live health verified")
        || trimmed.contains("Verified ")
    {
        job.stage = String::from("verify");
        job.stage_index = job.stage_index.max(7);
        job.message = trimmed
            .strip_prefix("[update-console-azure] ")
            .unwrap_or(trimmed)
            .to_string();
    }

    if trimmed.contains("ROLLBACK:") || trimmed.contains("ROLLBACK completed") {
        job.rollback_triggered = true;
    }

    if let Some(rest) = trimmed.strip_prefix("Resource Group") {
        if let Some((_, val)) = rest.split_once(':') {
            let v = val.trim();
            if v.ends_with("(ACA)") {
                job.runtime = String::from("aca");
            } else if v.ends_with("(AKS)") {
                job.runtime = String::from("aks");
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("Target Release") {
        if let Some((_, val)) = rest.split_once(':') {
            let v = val.trim();
            if let Some(ver) = v.split_whitespace().next() {
                if !ver.is_empty() {
                    job.resolved_version = Some(ver.trim_start_matches(['v', 'V']).to_string());
                }
            }
            if v.contains("signature_verified=true") || v.contains("signature_verified=1") {
                job.signature_verified = true;
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("Delivery Mode") {
        if let Some((_, val)) = rest.split_once(':') {
            job.delivery_mode = Some(val.trim().to_string());
        }
    } else if let Some(url) = trimmed
        .strip_prefix("[update-console-azure] Console URL:")
        .map(str::trim)
        .filter(|u| u.starts_with("https://"))
    {
        job.console_url = Some(url.to_string());
    } else if trimmed.contains("All selected components are already running release") {
        job.already_current = true;
    }

    // Parse plan table items:
    //   core-control-plane   [UPDATE]
    //     workload : ...
    //     current  : ...
    //     target   : ...
    for comp in ["core-control-plane", "operator-service", "console-v1"] {
        if let Some(rest) = trimmed.strip_prefix(comp) {
            let rest_t = rest.trim();
            if rest_t.starts_with('[') && rest_t.ends_with(']') {
                let status = rest_t.trim_start_matches('[').trim_end_matches(']').to_string();
                if let Some(existing) = job.plan_items.iter_mut().find(|p| p.component == comp) {
                    existing.status = status;
                } else {
                    job.plan_items.push(AzureUpdatePlanItem {
                        component: comp.to_string(),
                        status,
                        workload: String::new(),
                        current_image: String::new(),
                        target_image: String::new(),
                    });
                }
                return;
            }
        }
    }
    if let Some(last) = job.plan_items.last_mut() {
        if let Some(val) = trimmed.strip_prefix("workload").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
            last.workload = val.to_string();
        } else if let Some(val) = trimmed.strip_prefix("current").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
            last.current_image = val.to_string();
        } else if let Some(val) = trimmed.strip_prefix("target").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
            last.target_image = val.to_string();
        }
    }
}

/// Upserts a direct-managed Azure installation record into persisted Hub state.
pub fn upsert_azure_direct_installation(
    hub: &LifecycleHubState,
    mut record: AzureDirectInstallationRecord,
    audit_action: Option<&str>,
) {
    if record.resource_group.trim().is_empty() {
        return;
    }
    if record.last_seen_at.is_empty() {
        record.last_seen_at = format_utc_rfc3339_now();
    }
    let rg_key = record.resource_group.clone();
    let actor = hub.current_actor();
    if let Ok(mut guard) = hub.data.write() {
        if let Some(prev) = guard.azure_direct_installations.get(&rg_key).cloned() {
            if record.subscription_id.is_empty() {
                record.subscription_id = prev.subscription_id;
            }
            if record.region.is_empty() {
                record.region = prev.region;
            }
            if record.edition.is_none() {
                record.edition = prev.edition;
            }
            if record.database_mode.is_none() {
                record.database_mode = prev.database_mode;
            }
            if record.console_url.is_none() {
                record.console_url = prev.console_url;
            }
            if record.current_release.is_none() {
                record.current_release = prev.current_release;
            }
            if record.workloads.is_empty() {
                record.workloads = prev.workloads;
            }
            if record.last_updated_at.is_none() {
                record.last_updated_at = prev.last_updated_at;
            }
        }
        guard
            .azure_direct_installations
            .insert(rg_key.clone(), record);
        if let Some(action) = audit_action {
            LifecycleHubState::append_audit(&mut guard, action, &rg_key, &actor);
        }
        let _ = hub.persist(&guard);
    }
}

/// Called automatically when `/setup` completes a live FDAI Console deployment.
#[allow(clippy::too_many_arguments)]
pub fn record_bootstrap_completion(
    hub: &LifecycleHubState,
    resource_group: &str,
    subscription_id: &str,
    region: &str,
    runtime_platform: &str,
    database_placement: &str,
    edition: &str,
    release_version: Option<&str>,
    release_channel: Option<&str>,
    console_url: Option<&str>,
) {
    let rg = resource_group.trim();
    if rg.is_empty() {
        return;
    }
    let now = format_utc_rfc3339_now();
    let runtime = match runtime_platform.trim().to_ascii_lowercase().as_str() {
        "aks" => String::from("aks"),
        _ => String::from("aca"),
    };
    let record = AzureDirectInstallationRecord {
        resource_group: rg.to_string(),
        subscription_id: subscription_id.trim().to_string(),
        region: region.trim().to_string(),
        runtime,
        edition: (!edition.trim().is_empty()).then(|| edition.trim().to_string()),
        database_mode: (!database_placement.trim().is_empty())
            .then(|| database_placement.trim().to_string()),
        console_url: console_url
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty()),
        current_release: release_version
            .and_then(looks_like_semver),
        channel: release_channel
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("RELEASE")
            .to_string(),
        workloads: Vec::new(),
        lifecycle_agent_detected: false,
        source: String::from("setup"),
        last_seen_at: now,
        last_updated_at: None,
    };
    upsert_azure_direct_installation(hub, record, Some("azure_direct_installation_recorded"));
}

async fn fetch_catalog_digest_map_best_effort(hub_url: &str) -> BTreeMap<String, String> {
    let url = format!("{}/v1/catalog/export", hub_url.trim_end_matches('/'));
    let fut = fetch_http_get_bounded(&url, MAX_CATALOG_LOOKUP_BYTES);
    match tokio::time::timeout(std::time::Duration::from_secs(8), fut).await {
        Ok(Ok((200, _, body))) => serde_json::from_slice::<Value>(&body)
            .map(|v| build_catalog_digest_version_map(&v))
            .unwrap_or_default(),
        _ => BTreeMap::new(),
    }
}

async fn run_az_stdout(args: &[&str], timeout_secs: u64) -> Result<String, String> {
    let mut cmd = Command::new("az");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs),
        cmd.output(),
    )
    .await
    .map_err(|_| String::from("az_command_timeout"))?
    .map_err(|e| format!("az_command_spawn_failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first_line = stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("az_command_failed");
        return Err(redact_log_secrets(first_line));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub async fn handle_list_azure_installations(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let remote_mode = st.remote_policy.is_remote_mode();
    let local_execute_enabled = !remote_mode && is_live_bootstrap_execute_enabled();
    let release_hub_url = resolve_https_release_hub_url(&st);
    let mut items: Vec<AzureDirectInstallationRecord> = match st.data.read() {
        Ok(g) => g.azure_direct_installations.values().cloned().collect(),
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    items.sort_by(|a, b| b.last_seen_at.cmp(&a.last_seen_at).then_with(|| a.resource_group.cmp(&b.resource_group)));
    let active_job = st
        .azure_update_runtime
        .read()
        .ok()
        .and_then(|rt| rt.current_job.clone());
    json_resp(
        StatusCode::OK,
        &json!({
            "remote_mode": remote_mode,
            "local_execute_enabled": local_execute_enabled,
            "release_hub_url": release_hub_url,
            "dev_channel_enabled": st.dev_channel_enabled,
            "allowed_channels": st.allowed_channels(),
            "installations": items,
            "active_job": active_job,
        }),
    )
}

async fn read_azure_mutation_json_allow_empty(
    req: Request,
    max_bytes: usize,
    policy: &fdai_http_runtime::HubRemotePolicy,
) -> Result<Value, HubError> {
    let headers = req.headers().clone();
    crate::hub_routes::check_mutation_origin(&headers, policy)?;
    let ct = headers
        .get(fdai_http_runtime::axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if ct != "application/json" {
        return Err(HubError::new(415, "unsupported_media_type"));
    }
    let ce = headers
        .get(fdai_http_runtime::axum::http::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("identity")
        .trim()
        .to_ascii_lowercase();
    if ce != "identity" {
        return Err(HubError::new(415, "unsupported_content_encoding"));
    }
    let body_bytes = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        to_bytes(req.into_body(), max_bytes.saturating_add(1)),
    )
    .await
    .map_err(|_| HubError::new(408, "request_timeout"))?
    .map_err(|_| HubError::new(413, "payload_too_large"))?;
    if body_bytes.len() > max_bytes {
        return Err(HubError::new(413, "payload_too_large"));
    }
    if body_bytes.is_empty() {
        Ok(json!({}))
    } else {
        parse_strict_json_object(&body_bytes).map(Value::Object)
    }
}

#[cfg(unix)]
async fn send_signal_to_process_group(pid: u32, sig_name: &str) {
    if let Ok(pgid) = i32::try_from(pid) {
        if pgid > 0 {
            let neg_pgid = format!("-{pgid}");
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                Command::new("kill")
                    .args(["-s", sig_name, "--", &neg_pgid])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status(),
            )
            .await;
        }
    }
}

async fn terminate_update_child_gracefully(child: &mut tokio::process::Child) -> i32 {
    #[cfg(unix)]
    {
        if let Some(pid) = child.id() {
            send_signal_to_process_group(pid, "TERM").await;
            if let Ok(Ok(status)) = tokio::time::timeout(
                std::time::Duration::from_secs(15),
                child.wait(),
            )
            .await
            {
                return status.code().unwrap_or(1);
            }
            send_signal_to_process_group(pid, "KILL").await;
        }
    }
    let _ = child.kill().await;
    match tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await {
        Ok(Ok(status)) => status.code().unwrap_or(1),
        _ => 1,
    }
}

pub async fn handle_discover_azure_installations(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_azure_discovery_disabled"));
    }
    let body = match read_azure_mutation_json_allow_empty(req, MAX_UPDATE_REQ_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let rg_filter = match body
        .get("resource_group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match validate_azure_resource_group(raw) {
            Ok(valid) => Some(valid),
            Err(code) => return err_resp(&HubError::unprocessable(code)),
        },
        None => None,
    };
    let sub_override = match body
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match validate_azure_subscription_id(raw) {
            Ok(valid) => Some(valid),
            Err(code) => return err_resp(&HubError::unprocessable(code)),
        },
        None => None,
    };

    let subscription_id = if let Some(sub) = sub_override {
        sub
    } else {
        match run_az_stdout(&["account", "show", "--query", "id", "-o", "tsv"], 15).await {
            Ok(out) => out.trim().to_string(),
            Err(err) => {
                return json_resp(
                    StatusCode::BAD_GATEWAY,
                    &json!({
                        "error": "azure_cli_unavailable",
                        "detail": err,
                    }),
                );
            }
        }
    };
    if subscription_id.is_empty() {
        return json_resp(
            StatusCode::BAD_GATEWAY,
            &json!({"error": "azure_subscription_not_selected"}),
        );
    }

    let hub_url = resolve_https_release_hub_url(&st);
    let digest_map = fetch_catalog_digest_map_best_effort(&hub_url).await;

    let mut aca_args: Vec<&str> = vec!["containerapp", "list", "--subscription", &subscription_id];
    if let Some(ref rg) = rg_filter {
        aca_args.push("-g");
        aca_args.push(rg);
    }
    aca_args.extend(["-o", "json"]);

    let mut warnings: Vec<String> = Vec::new();
    let mut discovered = match run_az_stdout(&aca_args, 45).await {
        Ok(raw_json) => parse_aca_discovery_json(&raw_json, &subscription_id, &digest_map),
        Err(err) => {
            warnings.push(format!("ACA discovery warning: {err}"));
            Vec::new()
        }
    };

    // If a specific RG was requested and no ACA apps matched, check AKS clusters in that RG too.
    if let Some(ref rg) = rg_filter {
        if !discovered.iter().any(|d| d.resource_group.eq_ignore_ascii_case(rg)) {
            if let Ok(aks_raw) = run_az_stdout(
                &["aks", "list", "--subscription", &subscription_id, "-g", rg, "-o", "json"],
                25,
            )
            .await
            {
                if let Ok(Value::Array(clusters)) = serde_json::from_str::<Value>(&aks_raw) {
                    if let Some(first) = clusters.first() {
                        let loc = first
                            .get("location")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase()
                            .replace(' ', "");
                        discovered.push(AzureDirectInstallationRecord {
                            resource_group: rg.clone(),
                            subscription_id: subscription_id.clone(),
                            region: loc,
                            runtime: String::from("aks"),
                            edition: None,
                            database_mode: None,
                            console_url: None,
                            current_release: None,
                            channel: String::from("RELEASE"),
                            workloads: Vec::new(),
                            lifecycle_agent_detected: false,
                            source: String::from("discovered"),
                            last_seen_at: format_utc_rfc3339_now(),
                            last_updated_at: None,
                        });
                    }
                }
            }
        }
    }

    let discovered_count = discovered.len();
    for rec in discovered {
        upsert_azure_direct_installation(&st, rec, None);
    }

    let mut all_items: Vec<AzureDirectInstallationRecord> = match st.data.read() {
        Ok(g) => g.azure_direct_installations.values().cloned().collect(),
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    all_items.sort_by(|a, b| b.last_seen_at.cmp(&a.last_seen_at).then_with(|| a.resource_group.cmp(&b.resource_group)));

    json_resp(
        StatusCode::OK,
        &json!({
            "subscription_id": subscription_id,
            "discovered_count": discovered_count,
            "warnings": warnings,
            "installations": all_items,
        }),
    )
}

pub async fn handle_start_azure_update(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_direct_update_disabled"));
    }
    let (_, body_map) = match crate::hub_routes::read_json_limited(req, MAX_UPDATE_REQ_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let parsed_req: AzureDirectUpdateRequest = match serde_json::from_value(Value::Object(body_map)) {
        Ok(v) => v,
        Err(_) => return err_resp(&HubError::unprocessable("invalid_update_request")),
    };
    let hub_url = resolve_https_release_hub_url(&st);
    let trusted_pk = st
        .data
        .read()
        .ok()
        .and_then(|g| g.catalog_trust.trusted_public_key_b64.clone());
    let (argv, selected_components, runtime, channel) =
        match build_update_console_argv(&parsed_req, &hub_url, st.dev_channel_enabled, trusted_pk.as_deref()) {
            Ok(v) => v,
            Err(e) => return err_resp(&e),
        };
    let cli_command = format!("fdai-hub update-console {}", argv.join(" "));

    if !parsed_req.dry_run && !is_live_bootstrap_execute_enabled() {
        return json_resp(
            StatusCode::FORBIDDEN,
            &json!({
                "error": "live_execute_not_enabled",
                "message": "Live Azure updates from the web UI require FDAI_BOOTSTRAP_EXECUTE=1. Run a dry-run preview here or execute the CLI command below.",
                "cli_command": cli_command,
            }),
        );
    }

    let job_id = format!("azupd-{}", now_unix_secs());
    let started_at = format_utc_rfc3339_now();
    let rg = parsed_req.resource_group.trim().to_string();
    let sub_id = parsed_req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let req_ver = parsed_req
        .target_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_start_matches(['v', 'V']).to_string());

    let initial_job = AzureDirectUpdateJob {
        job_id: job_id.clone(),
        phase: String::from("running"),
        stage: String::from("discover"),
        stage_index: 1,
        stage_total: 7,
        dry_run: parsed_req.dry_run,
        resource_group: rg.clone(),
        subscription_id: sub_id.clone(),
        runtime: runtime.clone(),
        channel: channel.clone(),
        requested_version: req_ver,
        resolved_version: None,
        components: selected_components,
        delivery_mode: None,
        signature_verified: false,
        already_current: false,
        rollback_triggered: false,
        console_url: None,
        plan_items: Vec::new(),
        started_at,
        finished_at: None,
        exit_code: None,
        message: if parsed_req.dry_run {
            format!("Running update preflight dry-run for '{rg}'...")
        } else {
            format!("Starting live Azure update for '{rg}'...")
        },
        error_code: None,
        cli_command: cli_command.clone(),
        logs: Vec::new(),
        next_log_seq: 0,
    };

    let (abort_tx, mut abort_rx) = oneshot::channel::<()>();
    // Reserve the running job slot BEFORE materializing the update script so concurrent
    // requests fail closed with 409 without ever touching an active job's temp directory.
    {
        let Ok(mut rt) = st.azure_update_runtime.write() else {
            return err_resp(&HubError::unavailable("storage_unavailable"));
        };
        if rt
            .current_job
            .as_ref()
            .is_some_and(|j| j.phase == "running")
        {
            return err_resp(&HubError::conflict("update_already_running"));
        }
        rt.current_job = Some(initial_job.clone());
        rt.abort_tx = Some(abort_tx);
    }

    let resolved_script = match resolve_update_script() {
        Ok(s) => s,
        Err(code) => {
            if let Ok(mut rt) = st.azure_update_runtime.write() {
                if rt.current_job.as_ref().is_some_and(|j| j.job_id == job_id) {
                    rt.current_job = None;
                    rt.abort_tx = None;
                }
            }
            return err_resp(&HubError::unavailable(code));
        }
    };

    let st_bg = Arc::clone(&st);
    let job_id_bg = job_id.clone();
    let dry_run_bg = parsed_req.dry_run;
    let rg_bg = rg.clone();
    let sub_bg = sub_id.clone();
    let channel_bg = channel.clone();

    tokio::spawn(async move {
        // Keep `resolved_script` owned inside this task so temp script persists until process exits.
        let script_holder = resolved_script;
        let mut cmd = Command::new("bash");
        cmd.arg(script_holder.path())
            .args(&argv)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }
        if std::env::var_os("FDAI_ENROLLMENT_HELPER").is_none() {
            if let Ok(exe) = std::env::current_exe() {
                cmd.env("FDAI_ENROLLMENT_HELPER", exe);
            }
        }

        let spawn_res = cmd.spawn();
        let mut child = match spawn_res {
            Ok(c) => c,
            Err(err) => {
                if let Ok(mut rt) = st_bg.azure_update_runtime.write() {
                    if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id_bg) {
                        job.phase = String::from("failed");
                        job.finished_at = Some(format_utc_rfc3339_now());
                        job.exit_code = Some(1);
                        job.error_code = Some(String::from("update_spawn_failed"));
                        job.message = format!("Failed to launch update script: {err}");
                    }
                    rt.abort_tx = None;
                }
                return;
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (tx_line, mut rx_line) = tokio::sync::mpsc::channel::<(&'static str, String)>(256);

        if let Some(out) = stdout {
            let tx = tx_line.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(out).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tx.send(("stdout", line)).await.is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(err) = stderr {
            let tx = tx_line.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tx.send(("stderr", line)).await.is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx_line);

        let mut aborted = false;
        let mut timed_out = false;
        let deadline = tokio::time::sleep(std::time::Duration::from_secs(UPDATE_TIMEOUT_SECS));
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                maybe_line = rx_line.recv() => {
                    match maybe_line {
                        Some((stream, line)) => {
                            if let Ok(mut rt) = st_bg.azure_update_runtime.write() {
                                if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id_bg) {
                                    apply_update_output_line(job, stream, &line);
                                }
                            }
                        }
                        None => break,
                    }
                }
                _ = &mut abort_rx, if !aborted => {
                    aborted = true;
                    break;
                }
                _ = &mut deadline => {
                    timed_out = true;
                    break;
                }
            }
        }

        let exit_code = if aborted || timed_out {
            terminate_update_child_gracefully(&mut child).await
        } else {
            match tokio::time::timeout(std::time::Duration::from_secs(30), child.wait()).await {
                Ok(Ok(status)) => status.code().unwrap_or(1),
                Ok(Err(_)) => 1,
                Err(_) => terminate_update_child_gracefully(&mut child).await,
            }
        };
        drop(script_holder);

        let finished_at = format_utc_rfc3339_now();
        let mut updated_record: Option<AzureDirectInstallationRecord> = None;

        if let Ok(mut rt) = st_bg.azure_update_runtime.write() {
            rt.abort_tx = None;
            if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id_bg) {
                job.finished_at = Some(finished_at.clone());
                job.exit_code = Some(exit_code);
                if aborted {
                    job.phase = String::from("aborted");
                    job.error_code = Some(String::from("update_aborted"));
                    job.message = String::from("Update cancelled by operator.");
                } else if timed_out {
                    job.phase = String::from("failed");
                    job.error_code = Some(String::from("update_timeout"));
                    job.message = String::from("Update timed out before completion.");
                } else if exit_code == 0 {
                    job.phase = String::from("ready");
                    job.stage = String::from("done");
                    job.stage_index = job.stage_total;
                    job.error_code = None;
                    let ver_label = job
                        .resolved_version
                        .as_deref()
                        .map(|v| format!("v{v}"))
                        .unwrap_or_else(|| String::from("target release"));
                    job.message = if job.already_current {
                        format!("All selected components in '{rg_bg}' are already running {ver_label}.")
                    } else if dry_run_bg {
                        format!("Dry-run preflight ready for '{rg_bg}' ({ver_label}). No Azure resources were modified.")
                    } else {
                        format!("Successfully updated '{rg_bg}' to {ver_label}.")
                    };
                    if !dry_run_bg || job.already_current {
                        let workloads: Vec<AzureWorkloadSnapshot> = job
                            .plan_items
                            .iter()
                            .map(|p| AzureWorkloadSnapshot {
                                component: p.component.clone(),
                                name: p.workload.clone(),
                                image: if dry_run_bg {
                                    p.current_image.clone()
                                } else {
                                    p.target_image.clone()
                                },
                                current_version: job.resolved_version.clone(),
                                current_digest: extract_image_digest(if dry_run_bg {
                                    &p.current_image
                                } else {
                                    &p.target_image
                                }),
                                revision: None,
                            })
                            .collect();
                        updated_record = Some(AzureDirectInstallationRecord {
                            resource_group: rg_bg.clone(),
                            subscription_id: sub_bg.clone().unwrap_or_default(),
                            region: String::new(),
                            runtime: if job.runtime == "auto" {
                                String::from("aca")
                            } else {
                                job.runtime.clone()
                            },
                            edition: None,
                            database_mode: None,
                            console_url: job.console_url.clone(),
                            current_release: job.resolved_version.clone(),
                            channel: channel_bg.clone(),
                            workloads,
                            lifecycle_agent_detected: false,
                            source: if dry_run_bg {
                                String::from("discovered")
                            } else {
                                String::from("updated")
                            },
                            last_seen_at: finished_at.clone(),
                            last_updated_at: (!dry_run_bg).then(|| finished_at.clone()),
                        });
                    }
                } else {
                    job.phase = String::from("failed");
                    let err_line = job
                        .logs
                        .iter()
                        .rev()
                        .find(|l| l.message.contains("ERROR:"))
                        .map(|l| l.message.clone())
                        .unwrap_or_else(|| format!("Update script exited with code {exit_code}."));
                    job.error_code = Some(if exit_code == 3 {
                        String::from("update_guard_blocked")
                    } else if job.rollback_triggered {
                        String::from("update_rolled_back")
                    } else {
                        String::from("update_failed")
                    });
                    job.message = err_line;
                }
            }
        }

        if let Some(rec) = updated_record {
            upsert_azure_direct_installation(
                &st_bg,
                rec,
                Some(if dry_run_bg {
                    "azure_direct_update_dry_run"
                } else {
                    "azure_direct_update_succeeded"
                }),
            );
        } else if let Ok(mut guard) = st_bg.data.write() {
            let actor = st_bg.current_actor();
            let action = if aborted {
                "azure_direct_update_aborted"
            } else if exit_code == 0 && dry_run_bg {
                "azure_direct_update_dry_run"
            } else {
                "azure_direct_update_failed"
            };
            LifecycleHubState::append_audit(&mut guard, action, &rg_bg, &actor);
            let _ = st_bg.persist(&guard);
        }
    });

    json_resp(StatusCode::ACCEPTED, &json!(initial_job))
}

pub async fn handle_get_azure_update_status(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let remote_mode = st.remote_policy.is_remote_mode();
    let local_execute_enabled = !remote_mode && is_live_bootstrap_execute_enabled();
    let job = st
        .azure_update_runtime
        .read()
        .ok()
        .and_then(|rt| rt.current_job.clone());
    json_resp(
        StatusCode::OK,
        &json!({
            "remote_mode": remote_mode,
            "local_execute_enabled": local_execute_enabled,
            "job": job,
        }),
    )
}

pub async fn handle_abort_azure_update(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_direct_update_disabled"));
    }
    if let Err(e) = read_azure_mutation_json_allow_empty(req, MAX_UPDATE_REQ_BYTES, &st.remote_policy).await {
        return err_resp(&e);
    }
    let tx = st
        .azure_update_runtime
        .write()
        .ok()
        .and_then(|mut rt| rt.abort_tx.take());
    if let Some(sender) = tx {
        let _ = sender.send(());
        json_resp(StatusCode::OK, &json!({"aborted": true}))
    } else {
        json_resp(StatusCode::OK, &json!({"aborted": false}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_aca_discovery_json_extracts_workloads_console_url_and_digest_version() {
        let digest_console = format!("sha256:{}", "a".repeat(64));
        let digest_op = format!("sha256:{}", "b".repeat(64));
        let mut digest_map = BTreeMap::new();
        digest_map.insert(digest_console.clone(), String::from("0.5.6"));
        digest_map.insert(digest_op.clone(), String::from("0.5.6"));

        let raw = json!([
            {
                "name": "hictest2-fdai-ca-web-poc",
                "resourceGroup": "hictest2-fdai-rg-poc",
                "location": "Korea Central",
                "properties": {
                    "latestReadyRevisionName": "hictest2-fdai-ca-web-poc--0000002",
                    "configuration": {
                        "ingress": { "fqdn": "hictest2-fdai-ca-web-poc.jollywave.koreacentral.azurecontainerapps.io" }
                    },
                    "template": {
                        "containers": [{ "image": format!("crtest.azurecr.io/fdai-console-v1@{digest_console}") }]
                    }
                }
            },
            {
                "name": "hictest2-fdai-ca-ops-poc",
                "resourceGroup": "hictest2-fdai-rg-poc",
                "location": "Korea Central",
                "properties": {
                    "latestReadyRevisionName": "hictest2-fdai-ca-ops-poc--0000002",
                    "template": {
                        "containers": [{ "image": format!("crtest.azurecr.io/fdai-operator-service@{digest_op}") }]
                    }
                }
            },
            {
                "name": "unrelated-app",
                "resourceGroup": "other-rg",
                "location": "eastus",
                "properties": {
                    "template": {
                        "containers": [{ "image": "mcr.microsoft.com/hello-world:latest" }]
                    }
                }
            }
        ])
        .to_string();

        let items = parse_aca_discovery_json(&raw, "11111111-2222-3333-4444-555555555555", &digest_map);
        assert_eq!(items.len(), 1);
        let rec = &items[0];
        assert_eq!(rec.resource_group, "hictest2-fdai-rg-poc");
        assert_eq!(rec.region, "koreacentral");
        assert_eq!(rec.runtime, "aca");
        assert_eq!(rec.current_release.as_deref(), Some("0.5.6"));
        assert_eq!(
            rec.console_url.as_deref(),
            Some("https://hictest2-fdai-ca-web-poc.jollywave.koreacentral.azurecontainerapps.io")
        );
        assert_eq!(rec.workloads.len(), 2);
        assert_eq!(rec.workloads[0].component, "operator-service");
        assert_eq!(rec.workloads[1].component, "console-v1");
    }

    #[test]
    fn build_update_console_argv_validates_inputs_and_supports_dry_run_and_only() -> Result<(), String> {
        let req = AzureDirectUpdateRequest {
            resource_group: String::from("hictest2-fdai-rg-poc"),
            subscription_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
            runtime: Some(String::from("aca")),
            channel: Some(String::from("RELEASE")),
            target_version: Some(String::from("v0.5.6")),
            components: Some(vec![String::from("console-v1"), String::from("core")]),
            dry_run: true,
            skip_migrations: true,
            allow_rollback: false,
            override_lifecycle_agent: false,
        };
        let test_pk = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        let (argv, comps, runtime, channel) =
            build_update_console_argv(&req, "https://hub.msfdai.com", false, Some(test_pk))
                .map_err(|e| e.code)?;
        assert_eq!(runtime, "aca");
        assert_eq!(channel, "RELEASE");
        assert_eq!(comps, vec!["core-control-plane", "console-v1"]);
        assert!(argv.contains(&String::from("--dry-run")));
        assert!(argv.contains(&String::from("--skip-migrations")));
        assert!(argv.contains(&String::from("core-control-plane,console-v1")));
        assert!(argv.contains(&String::from("0.5.6")));
        assert!(argv.contains(&String::from("--hub-public-key")));
        assert!(argv.contains(&String::from(test_pk)));
        assert!(!argv.contains(&String::from("--allow-dev")));

        // Dev mode passes --allow-dev; missing trust fails closed when unsigned override is absent.
        let (dev_argv, _, _, _) =
            build_update_console_argv(&req, "https://hub.msfdai.com", true, Some(test_pk))
                .map_err(|e| e.code)?;
        assert!(dev_argv.contains(&String::from("--allow-dev")));
        if std::env::var("FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64").is_err()
            && std::env::var("FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG").is_err()
        {
            assert!(build_update_console_argv(&req, "https://hub.msfdai.com", false, None).is_err());
        }

        let bad_rg = AzureDirectUpdateRequest {
            resource_group: String::from("--bad-flag"),
            ..req.clone()
        };
        assert!(build_update_console_argv(&bad_rg, "https://hub.msfdai.com", false, Some(test_pk)).is_err());

        let dev_blocked = AzureDirectUpdateRequest {
            channel: Some(String::from("DEV")),
            ..req
        };
        assert!(build_update_console_argv(&dev_blocked, "https://hub.msfdai.com", false, Some(test_pk)).is_err());
        Ok(())
    }

    #[test]
    fn apply_update_output_line_tracks_stages_plan_items_and_rollback() {
        let mut job = AzureDirectUpdateJob {
            job_id: String::from("azupd-1"),
            phase: String::from("running"),
            stage: String::from("discover"),
            stage_index: 1,
            stage_total: 7,
            dry_run: true,
            resource_group: String::from("rg-test"),
            subscription_id: None,
            runtime: String::from("auto"),
            channel: String::from("RELEASE"),
            requested_version: None,
            resolved_version: None,
            components: vec![String::from("console-v1")],
            delivery_mode: None,
            signature_verified: false,
            already_current: false,
            rollback_triggered: false,
            console_url: None,
            plan_items: Vec::new(),
            started_at: String::from("2026-12-23T00:00:00Z"),
            finished_at: None,
            exit_code: None,
            message: String::new(),
            error_code: None,
            cli_command: String::new(),
            logs: Vec::new(),
            next_log_seq: 0,
        };

        for line in [
            " FDAI Console Update Plan",
            "  Resource Group   : rg-test (ACA)",
            "  Target Release   : 0.5.7 (signature_verified=true)",
            "  Delivery Mode    : digest import -> crtest (crtest.azurecr.io)",
            "  console-v1           [UPDATE]",
            "    workload : ca-fdai-web",
            "    current  : crtest.azurecr.io/fdai-console-v1@sha256:old",
            "    target   : crtest.azurecr.io/fdai-console-v1@sha256:new",
            "[update-console-azure] Rolling out console-v1 (ca-fdai-web) -> crtest.azurecr.io/fdai-console-v1@sha256:new...",
            "[update-console-azure] Console URL: https://ca-fdai-web.example.azurecontainerapps.io",
        ] {
            apply_update_output_line(&mut job, "stdout", line);
        }

        assert_eq!(job.runtime, "aca");
        assert_eq!(job.resolved_version.as_deref(), Some("0.5.7"));
        assert!(job.signature_verified);
        assert_eq!(job.stage, "rollout");
        assert_eq!(job.stage_index, 6);
        assert_eq!(job.plan_items.len(), 1);
        assert_eq!(job.plan_items[0].status, "UPDATE");
        assert_eq!(job.plan_items[0].workload, "ca-fdai-web");
        assert_eq!(
            job.console_url.as_deref(),
            Some("https://ca-fdai-web.example.azurecontainerapps.io")
        );
    }

    #[test]
    fn record_bootstrap_completion_persists_direct_installation_without_faking_agent_enrollment() -> Result<(), &'static str> {
        let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
        record_bootstrap_completion(
            &hub,
            "hictest2-fdai-rg-poc",
            "11111111-2222-3333-4444-555555555555",
            "koreacentral",
            "container-apps",
            "self-hosted-pg",
            "lite-observe-alert",
            Some("v0.5.6"),
            Some("RELEASE"),
            Some("https://hictest2-fdai-ca-web-poc.example.azurecontainerapps.io/"),
        );

        let guard = hub.data.read().map_err(|_| "state_lock_poisoned")?;
        assert!(
            guard.installations.is_empty(),
            "bootstrap must never forge an Ed25519 agent enrollment"
        );
        let rec = guard
            .azure_direct_installations
            .get("hictest2-fdai-rg-poc")
            .ok_or("direct_installation_not_recorded")?;
        assert_eq!(rec.runtime, "aca");
        assert_eq!(rec.current_release.as_deref(), Some("0.5.6"));
        assert_eq!(rec.edition.as_deref(), Some("lite-observe-alert"));
        assert_eq!(
            rec.console_url.as_deref(),
            Some("https://hictest2-fdai-ca-web-poc.example.azurecontainerapps.io")
        );
        Ok(())
    }
}
