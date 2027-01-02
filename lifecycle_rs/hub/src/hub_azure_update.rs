// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure direct-managed installation discovery and in-place update orchestration.
//!
//! Bridges existing Azure ACA/AKS FDAI installations (deployed via `/setup` or pre-existing
//! in the operator's Azure subscription) with the embedded `update-console-azure.sh` engine,
//! without forging Ed25519 Lifecycle Agent enrollments or weakening TUF trust boundaries.

use crate::hub_azure_running_images::with_running_images;
use crate::hub_azure_update_progress::{
    classify_component_from_app, extract_image_digest, extract_image_tag, looks_like_semver, plan_row,
    apply_rollout_line, apply_stage_line, finish_progress, is_changing_database, update_failure_code, AzureUpdateRollout, AzureUpdateStage,
};
pub use crate::hub_azure_update_lock::{acquire_update_lock, finish_update_lock, renew_update_lock, UPDATE_LOCK_TTL_SECS};
use crate::hub_azure_update_edition::{edition_id, edition_of_app, AzureUpdateEdition};
use crate::hub_azure_update_report::{collect_database, collect_manual_change, is_machine_line, last_run, AzureManualChange, UpdateRunLog};
use crate::hub_azure_update_return::{collect_return, return_points, AzureUpdateGoBack};
use crate::hub_bootstrap_exec::{is_live_bootstrap_execute_enabled, redact_log_secrets};
use crate::hub_bootstrap_validation::{
    validate_azure_resource_group, validate_azure_subscription_id, validate_release_channel,
    validate_release_version,
};
use crate::hub_catalog::fetch_http_get_bounded;
use crate::hub_routes::{err_resp, json_resp};
use crate::hub_state::{
    now_unix_secs, parse_strict_json_object, AuditContext, AzureUpdateLockRecord, HubError,
    LifecycleHubState, PersistedLifecycleHubData,
};
use crate::hub_restore_drill::{
    collect_drill, drill_action, drill_changes_azure, drill_leftovers, drill_of, finish_drill, let_drill_delete, prepare_drill,
    short_drill_argv, AzureRestoreDrill,
};
use crate::hub_update_exec::{hub_program, resolve_update_script, terminate_update_child_gracefully, update_output_lines};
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
use tokio::process::Command;
use tokio::sync::oneshot;

const CONSOLE_COMPONENTS: [&str; 3] = ["core-control-plane", "operator-service", "console-v1"];

const DEFAULT_PUBLIC_RELEASE_HUB_URL: &str = "https://hub.msfdai.com";

/// Public half of the key that signs the catalog of `DEFAULT_PUBLIC_RELEASE_HUB_URL`. It only
/// checks signatures, so it isn't a secret. `update-console-azure.sh` holds the same value.
pub const OFFICIAL_RELEASE_PUBLIC_KEY_B64: &str = "jT2wdTLfB1nXCKVoythUVr0vk1hga6iGmS/3sfMX5YU=";

/// The built-in key for the public Release Hub. Any other Release Hub needs its own trusted key.
#[must_use]
pub fn official_release_public_key(hub_url: &str) -> Option<&'static str> {
    hub_url
        .trim()
        .trim_end_matches('/')
        .eq_ignore_ascii_case(DEFAULT_PUBLIC_RELEASE_HUB_URL)
        .then_some(OFFICIAL_RELEASE_PUBLIC_KEY_B64)
}
const MAX_UPDATE_REQ_BYTES: usize = 16 * 1024;
const MAX_UPDATE_LOG_LINES: usize = 400;
const MAX_CATALOG_LOOKUP_BYTES: usize = 4 * 1024 * 1024;
/// The change of a large database may take the four hours of `FDAI_DB_JOB_SECS`; the rest of the update needs its
/// own time after that. Every step of the script has a shorter limit of its own.
const UPDATE_TIMEOUT_SECS: u64 = 19_800;
/// A running update renews its lock this often.
const UPDATE_LOCK_RENEW_SECS: u64 = 600;
/// Disk sizes that Azure offers for PostgreSQL, in GiB; the same list as `FDAI_DB_DISK_SIZES` of the script.
const DATABASE_DISK_SIZES_GB: [u32; 11] = [32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32767];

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
    #[serde(default)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auth_warnings: Vec<String>,
    pub plan_items: Vec<AzureUpdatePlanItem>,
    #[serde(default)]
    pub stage_log: Vec<AzureUpdateStage>,
    #[serde(default)]
    pub rollouts: Vec<AzureUpdateRollout>,
    /// Differences from the end of the last run, each with what this update does about it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual_changes: Vec<AzureManualChange>,
    /// Azure services that the plan prepares or connects: `mail` and `ai`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planned_services: Vec<String>,
    /// The check includes a trial of the database change.
    #[serde(default)]
    pub check_database: bool,
    /// What the script found in the database: `FDAI_DATABASE_JSON` of `lib/database-guard.sh`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<Value>,
    /// Whether the apps can get images through their network: `FDAI_PULL_JSON` of `lib/pull-check.sh`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<Value>,
    /// This run goes back instead of forward.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub go_back: Option<AzureUpdateGoBack>,
    /// The way back that this update left, and what going back found or did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_point: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned: Option<Value>,
    /// This run is a restore drill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<AzureRestoreDrill>,
    /// Finished and planned files of the database change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_progress: Option<[u32; 2]>,
    /// The installed edition and the one that this run leaves behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<AzureUpdateEdition>,
    /// Complete output on the Hub computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_file: Option<String>,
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
    /// First error of the current stage: the lines after it often only describe the rollback.
    #[serde(skip)]
    pub first_error: Option<String>,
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
    #[serde(default)]
    pub accept_network_changes: bool,
    /// A check that also tries the database change in the database and rolls it back.
    #[serde(default)]
    pub check_database: bool,
    /// A dry run that also gets an image through the network of the apps with a small temporary job.
    #[serde(default)]
    pub check_pull: bool,
    /// The person agreed that the new version removes stored data.
    #[serde(default)]
    pub accept_database_changes: bool,
    /// Agrees to change a self-hosted database although its volume has no room for a backup.
    #[serde(default)]
    pub without_database_backup: bool,
    /// New disk size of the managed database in GiB. It can never become smaller again.
    #[serde(default)]
    pub grow_database_disk: Option<u32>,
    /// Edition after the update. `None` keeps the installed one.
    #[serde(default)]
    pub edition: Option<String>,
    /// `Some(false)` sends neither the installation report nor the status code. `None` keeps the choice
    /// that the resource group remembers.
    #[serde(default)]
    pub installation_report: Option<bool>,
    /// Goes back from the update of this snapshot. The options of an update do not count then.
    #[serde(default)]
    pub go_back: Option<AzureUpdateGoBack>,
    /// `plan`, `run` or `clean`: tests the backups of the database instead of updating.
    #[serde(default)]
    pub restore_drill: Option<String>,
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
    let endpoint = hub
        .data
        .read()
        .map(|guard| guard.release_connection.endpoint.clone())
        .unwrap_or_default();
    release_hub_url_for_updates(&endpoint)
}

/// The Release Hub that a direct update reads: the connected one when it uses HTTPS, then the
/// environment, then the public one.
#[must_use]
pub fn release_hub_url_for_updates(connected_endpoint: &str) -> String {
    let ep = connected_endpoint.trim().trim_end_matches('/');
    if ep.starts_with("https://") {
        return ep.to_string();
    }
    if let Ok(env_ep) = std::env::var("FDAI_RELEASE_HUB_URL") {
        let ep = env_ep.trim().trim_end_matches('/');
        if ep.starts_with("https://") {
            return ep.to_string();
        }
    }
    String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL)
}

/// Parses `az aks list -o json` output into discovered FDAI installations, one per resource group.
/// With `only_fdai` the clusters must carry the tag that the FDAI AKS installation sets, because a
/// subscription usually holds clusters that have nothing to do with FDAI.
#[must_use]
pub fn parse_aks_discovery_json(
    raw_json: &str,
    subscription_id: &str,
    only_fdai: bool,
) -> Vec<AzureDirectInstallationRecord> {
    let Ok(Value::Array(clusters)) = serde_json::from_str::<Value>(raw_json) else {
        return Vec::new();
    };
    let mut discovered: Vec<AzureDirectInstallationRecord> = Vec::new();
    for cluster in &clusters {
        let text = |key: &str| cluster.get(key).and_then(Value::as_str).unwrap_or("").trim();
        let tagged = cluster
            .get("tags")
            .and_then(|tags| tags.get("fdai:component"))
            .and_then(Value::as_str)
            == Some("aks-runtime");
        let rg = text("resourceGroup");
        if rg.is_empty()
            || (only_fdai && !tagged)
            || discovered.iter().any(|d| d.resource_group.eq_ignore_ascii_case(rg))
        {
            continue;
        }
        discovered.push(AzureDirectInstallationRecord {
            resource_group: rg.to_string(),
            subscription_id: subscription_id.to_string(),
            region: text("location").to_ascii_lowercase().replace(' ', ""),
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
    discovered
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
        let mut edition: Option<String> = None;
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
                edition = edition_of_app(app);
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
            edition,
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
        for key in ["images", "optional_images"] {
            for item in manifest.get(key).and_then(Value::as_array).into_iter().flatten() {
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

    let own = match &req.go_back {
        Some(back) => Some(back.argv(req.dry_run)?),
        None => short_drill_argv(req),
    };
    if let Some(own) = own {
        // Everything comes from this computer and the installation, so no release list is read.
        let mut argv = vec![String::from("--resource-group"), rg];
        if let Some(sub) = sub_id {
            argv.extend([String::from("--subscription"), sub]);
        }
        argv.extend(own);
        return Ok((argv, Vec::new(), runtime, channel));
    }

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
    let resolved_public_key = resolved_public_key.or_else(|| {
        (!allow_unsigned)
            .then(|| official_release_public_key(hub_url).map(String::from))
            .flatten()
    });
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

    if req.check_pull && !req.dry_run {
        return Err(HubError::unprocessable("pull_check_needs_a_dry_run"));
    }
    if req.check_database && (!req.dry_run || req.skip_migrations) {
        return Err(HubError::unprocessable("database_check_needs_a_check"));
    }
    if req.grow_database_disk.is_some_and(|gb| !DATABASE_DISK_SIZES_GB.contains(&gb)) {
        return Err(HubError::unprocessable("invalid_database_disk_size"));
    }
    let edition = match req.edition.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(edition_id(raw).ok_or_else(|| HubError::unprocessable("invalid_edition"))?),
        None => None,
    };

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
        // A component subset is an explicit operator choice in the review UI; the script
        // otherwise fails closed (exit 3) on the resulting version skew.
        argv.push(String::from("--allow-skew"));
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
    if req.accept_network_changes {
        argv.push(String::from("--accept-network-changes"));
    }
    if req.accept_database_changes {
        argv.push(String::from("--accept-database-changes"));
    }
    if req.without_database_backup {
        argv.push(String::from("--without-database-backup"));
    }
    if let Some(gb) = req.grow_database_disk {
        argv.extend([String::from("--grow-database-disk"), gb.to_string()]);
    }
    if let Some(edition) = edition {
        argv.extend([String::from("--edition"), String::from(edition)]);
    }
    if let Some(report) = req.installation_report {
        argv.extend([String::from("--installation-report"), String::from(if report { "on" } else { "off" })]);
    }
    for (wanted, flag) in [(req.dry_run, "--dry-run"), (req.check_pull, "--check-pull"), (req.check_database, "--check-database")] {
        if wanted {
            argv.push(String::from(flag));
        }
    }
    if let Some(mode) = &req.restore_drill {
        argv.extend([String::from("--restore-drill"), mode.clone()]);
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
    let now = format_utc_rfc3339_now();
    if is_machine_line(trimmed) {
        apply_stage_line(job, trimmed, &now);
        collect_manual_change(&mut job.manual_changes, trimmed);
        collect_database(job, trimmed);
        collect_return(job, raw_line.trim());
        collect_drill(job, raw_line.trim());
        if let Some(edition) = AzureUpdateEdition::from_line(trimmed) {
            job.edition = Some(edition);
        }
        if trimmed.starts_with("FDAI_STAGE_START=") {
            job.first_error = None;
        }
        return;
    }
    if job.first_error.is_none() && trimmed.starts_with("ERROR:") {
        job.first_error = Some(trimmed.to_string());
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

    apply_rollout_line(job, trimmed, &now);
    // The script names its stages itself. Its text decides only when it is too old for that.
    let announced = (!job.stage_log.is_empty()).then(|| (job.stage.clone(), job.stage_index));

    if trimmed.contains("Inspecting existing installation") {
        job.stage = String::from("discover");
        job.stage_index = job.stage_index.max(1);
        job.message = String::from("Inspecting existing Azure installation...");
    } else if trimmed.contains("Resolving release") || trimmed.contains("verify-installation-release") {
        job.stage = String::from("resolve");
        job.stage_index = job.stage_index.max(2);
        job.message = String::from("Resolving and verifying target release...");
    } else if trimmed.contains("Running auth & configuration preflight") {
        job.stage = String::from("preflight");
        job.stage_index = job.stage_index.max(2);
        job.message = String::from("Checking Easy Auth, Entra ID, and service configuration...");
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
    } else if trimmed.contains("Repairing Easy Auth / Entra ID")
        || trimmed.contains("Patched Entra app ")
        || trimmed.contains("Repaired Easy Auth secret ")
        || trimmed.contains("Easy Auth / Entra ID repair completed")
    {
        job.stage = String::from("auth_repair");
        job.stage_index = job.stage_index.max(6);
        job.message = trimmed
            .strip_prefix("[update-console-azure] ")
            .unwrap_or(trimmed)
            .to_string();
    } else if trimmed.contains("Rolling out ") || trimmed.contains("Updating observer access") {
        job.stage = String::from("rollout");
        job.stage_index = job.stage_index.max(6);
        job.message = trimmed
            .strip_prefix("[update-console-azure] ")
            .unwrap_or(trimmed)
            .to_string();
    } else if trimmed.contains("Verifying live console")
        || trimmed.contains("Console live health")
        || trimmed.contains("Verified ")
    {
        job.stage = String::from("verify");
        job.stage_index = job.stage_index.max(7);
        job.message = trimmed
            .strip_prefix("[update-console-azure] ")
            .unwrap_or(trimmed)
            .to_string();
    }

    if let Some((stage, index)) = announced {
        job.stage = stage;
        job.stage_index = index;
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
    } else if let Some(rest) = trimmed.strip_prefix("Auth / Easy Auth") {
        if let Some((_, val)) = rest.split_once(':') {
            let v = val.trim();
            if !v.is_empty() {
                job.auth_status = Some(v.to_string());
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("Ingress IP Rules") {
        if let Some((_, val)) = rest.split_once(':') {
            let v = val.trim();
            if !v.is_empty() && job.auth_warnings.len() < 16 {
                job.auth_warnings.push(format!("Ingress IP Rules: {v}"));
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("Observer Access") {
        // Shown before a live run is confirmed: it creates identities and widens read-only access.
        if let Some((_, val)) = rest.split_once(':') {
            let v = val.trim();
            if v.starts_with("UPDATE REQUIRED") && job.auth_warnings.len() < 16 {
                job.auth_warnings.push(format!("Observer Access: {v}"));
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
    if let Some((comp, status)) = plan_row(trimmed) {
        job.plan_items.push(AzureUpdatePlanItem {
            component: comp.to_string(),
            status: status.to_string(),
            workload: String::new(),
            current_image: String::new(),
            target_image: String::new(),
            current_version: None,
            target_version: None,
        });
        return;
    }
    if let Some(last) = job.plan_items.last_mut() {
        if let Some(val) = trimmed.strip_prefix("workload").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
            last.workload = val.to_string();
        } else if let Some((old, new)) = trimmed
            .strip_prefix("version")
            .and_then(|r| r.split_once(':'))
            .and_then(|(_, v)| v.split_once(" -> "))
        {
            let known = |v: &str| Some(v.trim().trim_start_matches(['v', 'V'])).filter(|v| !v.is_empty() && *v != "unknown").map(String::from);
            last.current_version = known(old);
            last.target_version = known(new);
        } else if let Some(val) = trimmed.strip_prefix("current").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
            last.current_image = val.to_string();
        } else if let Some(val) = trimmed.strip_prefix("target").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()) {
            last.target_image = val.to_string();
        }
    }
}

/// Canonical persisted key for a direct-managed installation: `subscription_id/resource_group`
/// (lowercased). Records without a known subscription fall back to the resource group alone.
#[must_use]
pub fn direct_installation_key(subscription_id: &str, resource_group: &str) -> String {
    let rg = resource_group.trim().to_ascii_lowercase();
    let sub = subscription_id.trim().to_ascii_lowercase();
    if sub.is_empty() {
        rg
    } else {
        format!("{sub}/{rg}")
    }
}

/// Merges a record into the draft under its `sub/rg` key (adopting a legacy RG-only entry).
pub fn upsert_direct_record_in(
    draft: &mut PersistedLifecycleHubData,
    mut record: AzureDirectInstallationRecord,
    audit_action: Option<&str>,
) -> String {
    if record.last_seen_at.is_empty() {
        record.last_seen_at = format_utc_rfc3339_now();
    }
    let key = direct_installation_key(&record.subscription_id, &record.resource_group);
    let legacy_key = direct_installation_key("", &record.resource_group);
    let prev = draft.azure_direct_installations.get(&key).cloned().or_else(|| {
        if key == legacy_key {
            None
        } else {
            draft.azure_direct_installations.remove(&legacy_key)
        }
    });
    if let Some(prev) = prev {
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
    let detail = json!({
        "resource_group": record.resource_group,
        "subscription_id": record.subscription_id,
        "source": record.source,
        "current_release": record.current_release,
    });
    draft.azure_direct_installations.insert(key.clone(), record);
    if let Some(action) = audit_action {
        LifecycleHubState::append_audit_detail(draft, action, &key, &key, detail);
    }
    key
}

/// Upserts direct-managed Azure installation records through `mutate_and_persist` (one write).
pub fn upsert_azure_direct_installations(
    hub: &LifecycleHubState,
    records: Vec<AzureDirectInstallationRecord>,
    audit_action: Option<&str>,
) -> Result<(), HubError> {
    let records: Vec<AzureDirectInstallationRecord> =
        records.into_iter().filter(|r| !r.resource_group.trim().is_empty()).collect();
    if records.is_empty() {
        return Ok(());
    }
    hub.mutate_and_persist(|draft| {
        for rec in records {
            upsert_direct_record_in(draft, rec, audit_action);
        }
        Ok(())
    })
}

/// Drops records that an earlier search found but a complete search of the same subscription no
/// longer returns, so a deleted FDAI is not offered as an update target. `searched_runtimes` names
/// the runtimes whose Azure list was read successfully; records of any other origin stay.
pub fn drop_missing_discovered_in(
    draft: &mut PersistedLifecycleHubData,
    subscription_id: &str,
    searched_runtimes: &[&str],
    found: &[AzureDirectInstallationRecord],
) -> usize {
    let before = draft.azure_direct_installations.len();
    draft.azure_direct_installations.retain(|_, record| {
        record.source != "discovered"
            || !record.subscription_id.eq_ignore_ascii_case(subscription_id)
            || !searched_runtimes.contains(&record.runtime.as_str())
            || found.iter().any(|f| f.resource_group.eq_ignore_ascii_case(&record.resource_group))
    });
    before - draft.azure_direct_installations.len()
}

/// Upserts a single direct-managed Azure installation record into persisted Hub state.
pub fn upsert_azure_direct_installation(
    hub: &LifecycleHubState,
    record: AzureDirectInstallationRecord,
    audit_action: Option<&str>,
) -> Result<(), HubError> {
    if record.resource_group.trim().is_empty() {
        return Err(HubError::unprocessable("resource_group_required"));
    }
    upsert_azure_direct_installations(hub, vec![record], audit_action)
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
    if let Err(e) = upsert_azure_direct_installation(hub, record, Some("azure_direct_installation_recorded")) {
        fdai_http_runtime::log_structured_hub_event(
            "hub",
            "error",
            "azure_direct_installation_persist_failed",
            "bootstrap-completion",
            &e.code,
        );
    }
}

/// Reads from Azure which FDAI version runs in a resource group. `None` when no FDAI runs there, or when
/// the version cannot be told: an AKS installation, or a digest that Release Hub does not list.
pub(crate) async fn read_installed_release(hub: &LifecycleHubState, subscription_id: &str, resource_group: &str) -> Option<String> {
    let args = ["containerapp", "list", "--subscription", subscription_id, "-g", resource_group, "-o", "json", "--only-show-errors"];
    let raw = with_running_images(run_az_stdout(&args, 25).await.ok()?, subscription_id).await;
    let release = |versions: &BTreeMap<String, String>| {
        parse_aca_discovery_json(&raw, subscription_id, versions).into_iter().find_map(|i| i.current_release)
    };
    if let Some(version) = release(&BTreeMap::new()) {
        return Some(version);
    }
    // An update pins the images by digest, and only Release Hub knows the version of a digest.
    if !raw.contains("@sha256:") {
        return None;
    }
    release(&fetch_catalog_digest_map_best_effort(&resolve_https_release_hub_url(hub)).await)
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

pub(crate) async fn run_az_stdout(args: &[&str], timeout_secs: u64) -> Result<String, String> {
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
    let mut aca_args: Vec<&str> = vec!["containerapp", "list", "--subscription", &subscription_id];
    let mut aks_args: Vec<&str> = vec!["aks", "list", "--subscription", &subscription_id];
    if let Some(ref rg) = rg_filter {
        aca_args.extend(["-g", rg]);
        aks_args.extend(["-g", rg]);
    }
    aca_args.extend(["-o", "json"]);
    aks_args.extend(["-o", "json"]);
    let (digest_map, aca_list, aks_list) = tokio::join!(
        fetch_catalog_digest_map_best_effort(&hub_url),
        run_az_stdout(&aca_args, 45),
        run_az_stdout(&aks_args, 45),
    );

    let mut warnings: Vec<String> = Vec::new();
    let mut searched_runtimes: Vec<&str> = Vec::new();
    let mut discovered = match aca_list {
        Ok(raw_json) => {
            searched_runtimes.push("aca");
            let raw_json = with_running_images(raw_json, &subscription_id).await;
            parse_aca_discovery_json(&raw_json, &subscription_id, &digest_map)
        }
        Err(err) => {
            warnings.push(format!("ACA discovery warning: {err}"));
            Vec::new()
        }
    };
    match aks_list {
        Ok(raw_json) => {
            searched_runtimes.push("aks");
            // A named resource group is the operator's own choice, so any cluster in it counts.
            for record in parse_aks_discovery_json(&raw_json, &subscription_id, rg_filter.is_none()) {
                if !discovered.iter().any(|d| d.resource_group.eq_ignore_ascii_case(&record.resource_group)) {
                    discovered.push(record);
                }
            }
        }
        Err(err) => warnings.push(format!("AKS discovery warning: {err}")),
    }

    let discovered_count = discovered.len();
    let whole_subscription = rg_filter.is_none();
    if discovered_count > 0 || (whole_subscription && !searched_runtimes.is_empty()) {
        let stored = st.mutate_and_persist(|draft| {
            if whole_subscription {
                drop_missing_discovered_in(draft, &subscription_id, &searched_runtimes, &discovered);
            }
            for record in discovered {
                upsert_direct_record_in(draft, record, None);
            }
            Ok(())
        });
        if let Err(e) = stored {
            return err_resp(&e);
        }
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
    start_azure_update_inner(st, req, false).await
}

pub async fn handle_start_azure_update_dry_run(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    start_azure_update_inner(st, req, true).await
}

/// A preview without a subscription runs in the signed-in one. The job must name it, because the
/// live update repeats the parameters of the job and is refused without a subscription. A live
/// request never gets one here: it must say itself where it applies.
fn needs_dry_run_subscription(req: &AzureDirectUpdateRequest) -> bool {
    req.dry_run && req.subscription_id.as_deref().is_none_or(|s| s.trim().is_empty())
}

/// `None` when Azure CLI gives no usable answer: the update script then reports the sign-in problem.
fn signed_in_subscription(az_answer: Result<String, String>) -> Option<String> {
    let id = az_answer.ok()?;
    validate_azure_subscription_id(id.trim()).ok().filter(|id| !id.is_empty())
}

async fn start_azure_update_inner(
    st: Arc<LifecycleHubState>,
    req: Request,
    force_dry_run: bool,
) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_direct_update_disabled"));
    }
    let (_, body_map) = match crate::hub_routes::read_json_limited(req, MAX_UPDATE_REQ_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let mut parsed_req: AzureDirectUpdateRequest = match serde_json::from_value(Value::Object(body_map)) {
        Ok(v) => v,
        Err(_) => return err_resp(&HubError::unprocessable("invalid_update_request")),
    };
    // C-5 defense in depth: the Contributor-accessible `/dry-run` route can never execute live,
    // regardless of the client-supplied `dry_run` boolean.
    if force_dry_run {
        parsed_req.dry_run = true;
        // These trials start a job, which this route never does.
        if parsed_req.check_database || parsed_req.check_pull || parsed_req.go_back.is_some() {
            return err_resp(&HubError::new(403, "database_check_not_allowed_here"));
        }
    }
    if let Err(e) = prepare_drill(&mut parsed_req, force_dry_run) {
        return err_resp(&e);
    }
    if needs_dry_run_subscription(&parsed_req) {
        let signed_in = run_az_stdout(&["account", "show", "--query", "id", "-o", "tsv"], 15).await;
        parsed_req.subscription_id = signed_in_subscription(signed_in);
    }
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

    if (!parsed_req.dry_run || parsed_req.check_database || parsed_req.check_pull || parsed_req.go_back.is_some() || drill_changes_azure(&parsed_req)) && !is_live_bootstrap_execute_enabled() {
        return json_resp(
            StatusCode::FORBIDDEN,
            &json!({
                "error": "live_execute_not_enabled",
                "message": "Live Azure updates from the web UI require FDAI_BOOTSTRAP_EXECUTE=1. Run a dry run here or execute the CLI command below.",
                "cli_command": cli_command,
            }),
        );
    }

    let job_id = format!("azupd-{}-{}", now_unix_secs(), &crate::hub_state::sha256_hex(format_utc_rfc3339_now().as_bytes())[..6]);
    let started_at = format_utc_rfc3339_now();
    let rg = parsed_req.resource_group.trim().to_string();
    let sub_id = parsed_req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    if !parsed_req.dry_run && sub_id.is_none() {
        return err_resp(&HubError::unprocessable("subscription_id_required"));
    }
    let audit_ctx = AuditContext::current();
    let req_ver = parsed_req
        .target_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_start_matches(['v', 'V']).to_string());

    let mut initial_job = AzureDirectUpdateJob {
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
        auth_status: None,
        auth_warnings: Vec::new(),
        plan_items: Vec::new(),
        stage_log: Vec::new(),
        rollouts: Vec::new(),
        manual_changes: Vec::new(),
        planned_services: Vec::new(),
        check_database: parsed_req.check_database,
        database: None,
        pull: None,
        go_back: parsed_req.go_back.clone(),
        return_point: None,
        returned: None,
        drill: drill_of(&parsed_req),
        database_progress: None,
        edition: None,
        log_file: None,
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
        first_error: None,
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
    let clear_runtime_slot = |st: &LifecycleHubState| {
        if let Ok(mut rt) = st.azure_update_runtime.write() {
            if rt.current_job.as_ref().is_some_and(|j| j.job_id == job_id) {
                rt.current_job = None;
                rt.abort_tx = None;
            }
        }
    };
    // Persisted cross-restart lock for this subscription/resource group.
    let lock = AzureUpdateLockRecord {
        job_id: job_id.clone(),
        resource_group: rg.clone(),
        subscription_id: sub_id.clone().unwrap_or_default(),
        actor: audit_ctx.actor.clone(),
        dry_run: parsed_req.dry_run,
        started_at: initial_job.started_at.clone(),
        expires_at_unix: now_unix_secs().saturating_add(UPDATE_LOCK_TTL_SECS),
    };
    let lock_detail = json!({
        "dry_run": parsed_req.dry_run,
        "resource_group": rg,
        "subscription_id": sub_id,
        "runtime": runtime,
        "channel": channel,
        "target_version": initial_job.requested_version,
        "components": initial_job.components,
        "override_lifecycle_agent": parsed_req.override_lifecycle_agent,
        "allow_rollback": parsed_req.allow_rollback,
        "skip_migrations": parsed_req.skip_migrations,
        "accept_network_changes": parsed_req.accept_network_changes,
        "check_database": parsed_req.check_database,
        "accept_database_changes": parsed_req.accept_database_changes,
        "without_database_backup": parsed_req.without_database_backup,
        "grow_database_disk": parsed_req.grow_database_disk,
        "edition": parsed_req.edition,
        "installation_report": parsed_req.installation_report,
        "go_back": parsed_req.go_back,
        "restore_drill": parsed_req.restore_drill,
    });
    let lock_key = match acquire_update_lock(&st, lock, lock_detail) {
        Ok(k) => k,
        Err(e) => {
            clear_runtime_slot(&st);
            return err_resp(&e);
        }
    };

    let resolved_script = match resolve_update_script() {
        Ok(s) => s,
        Err(code) => {
            clear_runtime_slot(&st);
            if let Err(e) = finish_update_lock(&st, &lock_key, &job_id, "azure_direct_update_failed", None, json!({"error_code": code})) {
                return err_resp(&e);
            }
            return err_resp(&HubError::unavailable(code));
        }
    };

    let mut run_log = UpdateRunLog::create(st.state_path.as_deref(), &initial_job);
    initial_job.log_file = run_log.as_ref().map(UpdateRunLog::path);
    if let Ok(mut rt) = st.azure_update_runtime.write() {
        if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id) {
            job.log_file.clone_from(&initial_job.log_file);
        }
    }

    let st_bg = Arc::clone(&st);
    let job_id_bg = job_id.clone();
    let dry_run_bg = parsed_req.dry_run;
    let drill_bg = drill_changes_azure(&parsed_req);
    let is_drill = parsed_req.restore_drill.is_some();
    let rg_bg = rg.clone();
    let sub_bg = sub_id.clone();
    let channel_bg = channel.clone();
    let lock_key_bg = lock_key.clone();

    tokio::spawn(crate::hub_audit::AUDIT_CONTEXT.scope(audit_ctx, async move {
        // Keep `resolved_script` owned inside this task so temp script persists until process exits.
        let script_holder = resolved_script;
        let mut cmd = Command::new("bash");
        cmd.arg(script_holder.path())
            .args(&argv)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // A drill that loses its Hub still deletes its server.
            .kill_on_drop(!drill_bg);
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }
        if std::env::var_os("FDAI_ENROLLMENT_HELPER").is_none() {
            if let Ok(exe) = hub_program() {
                cmd.env("FDAI_ENROLLMENT_HELPER", exe);
            }
        }

        let spawn_res = cmd.spawn();
        let mut child = match spawn_res {
            Ok(c) => c,
            Err(err) => {
                if let Some(log) = run_log.as_mut() {
                    log.finish("failed: the update script did not start", 1, Some(&err.to_string()));
                }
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
                if let Err(e) = finish_update_lock(&st_bg, &lock_key_bg, &job_id_bg, "azure_direct_update_failed", None, json!({"error_code": "update_spawn_failed"})) {
                    fdai_http_runtime::log_structured_hub_event("hub", "error", "azure_update_state_persist_failed", &job_id_bg, &e.code);
                }
                return;
            }
        };

        let mut rx_line = update_output_lines(&mut child);

        let mut aborted = false;
        let mut timed_out = false;
        let deadline = tokio::time::sleep(std::time::Duration::from_secs(UPDATE_TIMEOUT_SECS));
        tokio::pin!(deadline);
        let mut renew = tokio::time::interval(std::time::Duration::from_secs(UPDATE_LOCK_RENEW_SECS));
        renew.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        renew.tick().await;

        loop {
            tokio::select! {
                _ = renew.tick() => {
                    if let Err(e) = renew_update_lock(&st_bg, &lock_key_bg, &job_id_bg) {
                        fdai_http_runtime::log_structured_hub_event("hub", "error", "azure_update_state_persist_failed", &job_id_bg, &e.code);
                    }
                }
                maybe_line = rx_line.recv() => {
                    match maybe_line {
                        Some((stream, line)) => {
                            if let Some(log) = run_log.as_mut() {
                                log.line(&line);
                            }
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
                    if !let_drill_delete(drill_bg, &child, deadline.as_mut()).await {
                        break;
                    }
                }
                _ = &mut deadline => {
                    let stopping = aborted || timed_out;
                    timed_out = true;
                    if stopping || !let_drill_delete(drill_bg, &child, deadline.as_mut()).await {
                        break;
                    }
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
        // A stopped script still says what runs now.
        while let Ok(Some((stream, line))) = tokio::time::timeout(std::time::Duration::from_secs(2), rx_line.recv()).await {
            if let Some(log) = run_log.as_mut() {
                log.line(&line);
            }
            if let Ok(mut rt) = st_bg.azure_update_runtime.write() {
                if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id_bg) {
                    apply_update_output_line(job, stream, &line);
                }
            }
        }
        drop(script_holder);

        let finished_at = format_utc_rfc3339_now();
        let mut updated_record: Option<AzureDirectInstallationRecord> = None;

        if let Ok(mut rt) = st_bg.azure_update_runtime.write() {
            rt.abort_tx = None;
            if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id_bg) {
                job.finished_at = Some(finished_at.clone());
                job.exit_code = Some(exit_code);
                finish_progress(job, exit_code == 0 && !aborted && !timed_out, &finished_at);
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
                    job.message = if job.go_back.is_some() {
                        format!("Finished going back in '{rg_bg}' ({ver_label}).")
                    } else if job.already_current {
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
                            // The record holds the three applications of the Console, not the jobs beside them.
                            .filter(|p| CONSOLE_COMPONENTS.contains(&p.component.as_str()) && !p.workload.contains(" ("))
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
                            edition: job.edition.as_ref().and_then(AzureUpdateEdition::installed),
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
                        .first_error
                        .clone()
                        .or_else(|| job.logs.iter().rev().find(|l| l.message.contains("ERROR:")).map(|l| l.message.clone()))
                        .unwrap_or_else(|| format!("Update script exited with code {exit_code}."));
                    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=this names the error of a finished run; the handler refused other origins before it started the run
                    job.error_code = Some(String::from(update_failure_code(exit_code, job.rollback_triggered)));
                    job.message = err_line;
                }
                finish_drill(job);
            }
        }

        let (action, error_code) = match st_bg.azure_update_runtime.read() {
            Ok(rt) => {
                let job = rt.current_job.as_ref().filter(|j| j.job_id == job_id_bg);
                let code = job.and_then(|j| j.error_code.clone());
                let action = if aborted {
                    "azure_direct_update_aborted"
                } else if exit_code == 0 && dry_run_bg {
                    "azure_direct_update_dry_run"
                } else if exit_code == 0 {
                    "azure_direct_update_succeeded"
                } else {
                    "azure_direct_update_failed"
                };
                (drill_action(is_drill, !drill_bg, action), code)
            }
            Err(_) => ("azure_direct_update_failed", Some(String::from("runtime_unavailable"))),
        };
        if let Some(log) = run_log.as_mut() {
            let message = st_bg
                .azure_update_runtime
                .read()
                .ok()
                .and_then(|rt| rt.current_job.as_ref().filter(|j| j.job_id == job_id_bg).map(|j| j.message.clone()));
            let result = match error_code.as_deref() {
                _ if exit_code == 0 && !aborted && !timed_out => "succeeded",
                Some("update_guard_blocked") => "stopped before the first change",
                Some("update_rolled_back") => "failed, the earlier version was restored",
                Some("update_rollback_failed") => "failed, the earlier version was not restored everywhere",
                Some("update_aborted") => "stopped by a person",
                Some("update_timeout") => "failed: the time limit was reached",
                _ => "failed",
            };
            log.finish(result, exit_code, message.as_deref().filter(|_| result != "succeeded"));
        }
        let detail = json!({
            "exit_code": exit_code,
            "dry_run": dry_run_bg,
            "timed_out": timed_out,
            "error_code": error_code,
            "resolved_version": updated_record.as_ref().and_then(|r| r.current_release.clone()),
        });
        if let Err(e) = finish_update_lock(&st_bg, &lock_key_bg, &job_id_bg, action, updated_record, detail) {
            fdai_http_runtime::log_structured_hub_event("hub", "error", "azure_update_state_persist_failed", &job_id_bg, &e.code);
            if let Ok(mut rt) = st_bg.azure_update_runtime.write() {
                if let Some(job) = rt.current_job.as_mut().filter(|j| j.job_id == job_id_bg) {
                    job.error_code = Some(format!("state_persist_failed:{}", e.code));
                    job.message = format!("{} (WARNING: the Hub could not persist this result: {})", job.message, e.code);
                }
            }
        }
    }));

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
            "last_run": last_run(st.state_path.as_deref()),
            "return_points": if remote_mode { Vec::new() } else { return_points() },
            "drill_leftovers": if remote_mode { Vec::new() } else { drill_leftovers() },
            // The page measures times against this clock, so another clock in the browser changes nothing.
            "server_time": format_utc_rfc3339_now(),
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
    let tx = match st.azure_update_runtime.write() {
        Ok(rt) if rt.current_job.as_ref().is_some_and(is_changing_database) => {
            return err_resp(&HubError::conflict("update_abort_during_migration"));
        }
        Ok(mut rt) => rt.abort_tx.take(),
        Err(_) => None,
    };
    if let Some(sender) = tx {
        let _ = sender.send(());
        json_resp(StatusCode::OK, &json!({"aborted": true}))
    } else {
        json_resp(StatusCode::OK, &json!({"aborted": false}))
    }
}

#[cfg(test)]
#[path = "hub_azure_update_tests.rs"]
mod tests;
