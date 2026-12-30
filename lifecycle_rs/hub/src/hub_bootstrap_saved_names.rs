// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Names and region of the last plan, kept for the next installation of the Hub.
//!
//! The file is a user setting, not run state. It lives outside `~/.fdai`, so a cleanup or a new
//! Hub binary does not remove it. It never holds a secret, an account or a subscription.

use super::{
    checkpoint, is_valid_azure_region, json_resp, parse_and_validate_naming_convention,
    render_status_payload, validate_azure_resource_group, BootstrapContext, BootstrapSessionState,
    NamingConvention,
};
use crate::hub_state::LifecycleHubState;
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FILE_NAME: &str = "setup-names.json";
const MAX_FILE_BYTES: u64 = 64 * 1024;
const BUILT_IN_REGION: &str = "koreacentral";

/// Where the names are kept, and whether this session shows them.
#[derive(Clone, Debug, Default)]
pub(super) struct SavedNames {
    path: Option<PathBuf>,
    start_region: String,
    /// The page shows names of an earlier plan that the operator has not used in this session yet.
    pub(super) restored: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedNamesFile {
    #[serde(default)]
    region: String,
    #[serde(default)]
    resource_group: Option<String>,
    #[serde(default)]
    vnet_name: Option<String>,
    #[serde(default)]
    naming: Value,
}

/// Beside the Hub state when its place was set explicitly (for example a mounted volume),
/// else `$XDG_CONFIG_HOME/fdai` or `~/.config/fdai`. None when nothing may be stored.
fn resolve_path(hub: &LifecycleHubState, checkpoint_path: Option<&Path>) -> Option<PathBuf> {
    let checkpoint_path = checkpoint_path?;
    let is_set = |name: &str| std::env::var(name).is_ok_and(|v| !v.trim().is_empty());
    if hub.state_path.as_ref().is_some_and(|p| p.is_absolute())
        || is_set("FDAI_LIFECYCLE_HUB_STATE_PATH")
        || is_set("FDAI_BOOTSTRAP_CHECKPOINT_PATH")
    {
        return Some(checkpoint_path.with_file_name(FILE_NAME));
    }
    let dir = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let config = dir("XDG_CONFIG_HOME").or_else(|| dir("HOME").map(|home| home.join(".config")))?;
    Some(config.join("fdai").join(FILE_NAME))
}

/// Fills a new session. A retained checkpoint already holds the names of its own plan.
pub(super) fn attach(s: &mut BootstrapSessionState, hub: &LifecycleHubState, checkpoint_path: Option<&Path>) {
    s.saved_names = SavedNames {
        path: resolve_path(hub, checkpoint_path),
        start_region: s.region.clone(),
        restored: false,
    };
    if s.restored_checkpoint.is_none() {
        restore(s, true);
    } else if s.install_target == "lifecycle-hub" {
        // The names in the file belong to FDAI, so a retained Hub plan keeps its own names and region.
        let region = s.region.clone();
        s.select_install_target("console");
        restore(s, true);
        s.select_install_target("lifecycle-hub");
        s.region = region;
    }
}

fn load(path: &Path) -> Option<SavedNamesFile> {
    let size = std::fs::metadata(path).ok()?.len();
    let parsed = if size > MAX_FILE_BYTES {
        None
    } else {
        std::fs::read(path).ok().and_then(|raw| serde_json::from_slice(&raw).ok())
    };
    if parsed.is_none() {
        eprintln!("WARN: saved setup names '{}' cannot be read; setup starts with the default names.", path.display());
    }
    parsed
}

/// `exact` also restores names that belong to one environment: the resource group, the VNet and
/// single names that were edited. A value given at the start of the Hub always wins.
pub(super) fn restore(s: &mut BootstrapSessionState, exact: bool) {
    let Some(saved) = s.saved_names.path.as_deref().and_then(load) else {
        return;
    };
    // The start command of the guide names the built-in region, so only another region is a choice.
    if s.saved_names.start_region == BUILT_IN_REGION && is_valid_azure_region(&saved.region) {
        s.region = saved.region;
    }
    let mut naming = parse_and_validate_naming_convention(&saved.naming).unwrap_or_default();
    if !exact {
        naming.overrides.clear();
    }
    if s.resource_group.is_some() {
        naming.overrides.remove("resource_group");
    } else if exact {
        s.resource_group = saved
            .resource_group
            .and_then(|v| validate_azure_resource_group(&v).ok())
            .filter(|v| !v.is_empty());
    }
    if s.vnet_name.is_some() {
        naming.overrides.remove("vnet");
    } else if exact {
        s.vnet_name = saved
            .vnet_name
            .and_then(|v| crate::hub_bootstrap_validation::validate_vnet_name(&v).ok())
            .filter(|v| !v.is_empty());
    }
    s.naming = naming;
    s.saved_names.restored = !is_default(s);
}

fn is_default(s: &BootstrapSessionState) -> bool {
    let mut naming = s.naming.clone();
    if naming.system_code == "fdai" {
        naming.system_code.clear();
    }
    naming == NamingConvention::default()
        && s.resource_group.is_none()
        && s.vnet_name.is_none()
        && s.region == s.saved_names.start_region
}

/// Keeps the names of an accepted Step 2. Default names remove the file, so the last choice counts.
pub(super) fn remember(s: &mut BootstrapSessionState, action: &str, payload: &Map<String, Value>) {
    let names_sent = ["naming", "region", "resource_group", "vnet_name"].iter().any(|k| payload.contains_key(*k));
    if s.install_target != "console" || !(action == "install" || names_sent) {
        return;
    }
    if action == "install" {
        s.saved_names.restored = false;
    }
    let Some(path) = s.saved_names.path.as_deref() else {
        return;
    };
    if is_default(s) {
        return remove(path);
    }
    let file = json!({
        "region": s.region,
        "resource_group": s.resource_group,
        "vnet_name": s.vnet_name,
        "naming": s.naming,
    });
    let written = serde_json::to_vec_pretty(&file)
        .map_err(|err| err.to_string())
        .and_then(|bytes| checkpoint::write_private_atomic(path, &bytes).map_err(|(what, err)| format!("{what}: {err}")));
    if let Err(err) = written {
        eprintln!("WARN: setup names were not saved to '{}' ({err}).", path.display());
    }
}

fn remove(path: &Path) {
    if let Err(err) = std::fs::remove_file(path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            eprintln!("WARN: saved setup names '{}' were not removed ({err}).", path.display());
        }
    }
}

/// Step 2 "Use the default names": forgets the saved names and shows the defaults.
pub(super) fn handle_forget(ctx: &Arc<BootstrapContext>) -> Response {
    let Ok(mut s) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if s.is_busy() {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "execution_already_running"}));
    }
    if s.review.is_some() || s.retained_plan.is_some() {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "review_already_pending"}));
    }
    if let Some(path) = s.saved_names.path.as_deref() {
        remove(path);
    }
    // The saved names belong to FDAI, also while the always-on Hub is selected.
    let target = s.install_target.clone();
    s.select_install_target("console");
    s.naming = NamingConvention::default();
    s.resource_group = None;
    s.vnet_name = None;
    s.select_install_target(&target);
    s.region = s.saved_names.start_region.clone();
    s.saved_names.restored = false;
    s.push_log("info", "configure", "Saved names and region removed. Default names are used.");
    json_resp(StatusCode::OK, &render_status_payload(&s, &ctx.hub))
}

#[cfg(test)]
#[path = "hub_bootstrap_saved_names_tests.rs"]
mod tests;
