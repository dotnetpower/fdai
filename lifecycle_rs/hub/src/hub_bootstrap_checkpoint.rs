// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Disk-backed persistence and restart hydration for Lifecycle Hub bootstrap checkpoints.
//!
//! Stores strictly non-secret execution checkpoint metadata (`RetainedExecutionPlan`,
//! `BootstrapExecutionRecord` with redacted log tail, failure diagnosis, and build metadata)
//! using atomic temp-file + rename (`0600` permissions on Unix) so upgrading or restarting
//! `fdai-hub` preserves in-place stage resume instead of restarting from stage 1.

use super::*;
use std::path::{Path, PathBuf};

pub(super) const CHECKPOINT_SCHEMA_VERSION: u32 = 1;
const MAX_PERSISTED_LOG_TAIL_BYTES: usize = 32 * 1024;
const MAX_PERSISTED_LOG_ENTRIES: usize = 100;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct RestoredCheckpointMeta {
    pub persisted_across_restart: bool,
    #[serde(default)]
    pub saved_at: Option<String>,
    #[serde(default)]
    pub saved_hub_build_sha: Option<String>,
    #[serde(default)]
    pub saved_hub_build_label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct PersistedBootstrapCheckpoint {
    #[serde(default = "default_checkpoint_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub saved_at: String,
    #[serde(default)]
    pub saved_at_unix: u64,
    #[serde(default)]
    pub saved_hub_build_sha: String,
    #[serde(default)]
    pub saved_hub_build_label: String,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub message: String,
    pub retained_plan: resume::RetainedExecutionPlan,
    pub execution: BootstrapExecutionRecord,
    #[serde(default)]
    pub last_failure_diagnosis: Option<Value>,
    #[serde(default)]
    pub console_entra_app_id: Option<String>,
    #[serde(default)]
    pub console_owner_id: Option<String>,
    #[serde(default)]
    pub resource_tags: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub stencil_profile_json: Option<String>,
    #[serde(default)]
    pub resource_group_is_custom: bool,
    #[serde(default)]
    pub logs: Vec<BootstrapLogEntry>,
}

fn default_checkpoint_schema_version() -> u32 {
    CHECKPOINT_SCHEMA_VERSION
}

/// Resolves the checkpoint JSON file path.
///
/// Precedence:
/// 1. `FDAI_BOOTSTRAP_CHECKPOINT_PATH` (use `none`/`off`/`disabled` to disable persistence).
/// 2. If `hub.state_path` is `None` (ephemeral mode used in tests), returns `None`.
/// 3. If `FDAI_LIFECYCLE_HUB_STATE_PATH` is explicitly configured or `hub.state_path` is
///    absolute (e.g. ACA `/state/lifecycle-hub-state.json`), places `bootstrap-checkpoint.json`
///    beside it.
/// 4. Otherwise anchors to `$XDG_STATE_HOME/fdai/bootstrap-checkpoint.json` or
///    `$HOME/.fdai/bootstrap-checkpoint.json` so restarting `fdai-hub` from any working
///    directory still finds the retained checkpoint.
pub(super) fn resolve_checkpoint_path(hub: &LifecycleHubState) -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FDAI_BOOTSTRAP_CHECKPOINT_PATH") {
        let trimmed = explicit.trim();
        if trimmed.is_empty() {
            // Fall through to default resolution.
        } else if matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "none" | "off" | "disabled" | "false"
        ) {
            return None;
        } else {
            return Some(PathBuf::from(trimmed));
        }
    }
    let state_path = hub.state_path.as_ref()?;
    let explicit_state_env = std::env::var("FDAI_LIFECYCLE_HUB_STATE_PATH")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());
    if explicit_state_env || state_path.is_absolute() {
        return Some(match state_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                parent.join("bootstrap-checkpoint.json")
            }
            _ => PathBuf::from("bootstrap-checkpoint.json"),
        });
    }
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(
                PathBuf::from(trimmed)
                    .join("fdai")
                    .join("bootstrap-checkpoint.json"),
            );
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return Some(
                PathBuf::from(trimmed)
                    .join(".fdai")
                    .join("bootstrap-checkpoint.json"),
            );
        }
    }
    Some(PathBuf::from(".fdai/bootstrap-checkpoint.json"))
}

fn redact_and_bound_log_tail(raw: &str) -> String {
    let redacted = raw
        .lines()
        .map(redact_bootstrap_log_line)
        .collect::<Vec<_>>()
        .join("\n");
    if redacted.len() <= MAX_PERSISTED_LOG_TAIL_BYTES {
        return redacted;
    }
    let mut start = redacted.len() - MAX_PERSISTED_LOG_TAIL_BYTES;
    while start < redacted.len() && !redacted.is_char_boundary(start) {
        start += 1;
    }
    redacted[start..].to_string()
}

fn build_persisted_checkpoint(s: &BootstrapSessionState) -> Option<PersistedBootstrapCheckpoint> {
    if !matches!(
        s.phase.as_str(),
        "working" | "failed" | "blocked" | "interrupted" | "unverified"
    ) && !(s.phase == "ready" && resume::sign_in_unfinished(s))
    {
        return None;
    }
    let plan = s.retained_plan.as_ref()?.clone();
    let mut exec = s.execution.as_ref()?.clone();
    // Never overwrite a live deployment checkpoint with a dry-run preview.
    if exec.dry_run {
        return None;
    }
    exec.log_tail = redact_and_bound_log_tail(&exec.log_tail);
    let now_unix = now_unix_secs();
    let build = crate::hub_build_info();
    let logs = if s.logs.len() > MAX_PERSISTED_LOG_ENTRIES {
        s.logs[s.logs.len() - MAX_PERSISTED_LOG_ENTRIES..].to_vec()
    } else {
        s.logs.clone()
    };
    let stencil_profile_json = s
        .stencil_profile_json
        .clone()
        .or_else(|| plan.stencil_profile_json.clone());
    let resource_group_is_custom = plan.resource_group_is_custom
        || s.resource_group
            .as_deref()
            .is_some_and(|rg| !rg.trim().is_empty());
    Some(PersistedBootstrapCheckpoint {
        schema_version: CHECKPOINT_SCHEMA_VERSION,
        saved_at: format_unix_rfc3339(now_unix),
        saved_at_unix: now_unix,
        saved_hub_build_sha: build.git_sha.unwrap_or_default().to_string(),
        saved_hub_build_label: build.build_label,
        phase: s.phase.clone(),
        action: s.action.clone(),
        request_id: s.request_id.clone(),
        error_code: s.error_code.clone(),
        message: s.message.clone(),
        retained_plan: plan,
        execution: exec,
        last_failure_diagnosis: s.last_failure_diagnosis.clone(),
        console_entra_app_id: s.console_entra_app_id.clone(),
        console_owner_id: s.console_owner_id.clone(),
        resource_tags: s.resource_tags.clone(),
        stencil_profile_json,
        resource_group_is_custom,
        logs,
    })
}

pub(super) fn snapshot_for_persist(
    s: &BootstrapSessionState,
    path: Option<&Path>,
) -> Option<(PersistedBootstrapCheckpoint, PathBuf)> {
    let path = path?;
    let ckpt = build_persisted_checkpoint(s)?;
    Some((ckpt, path.to_path_buf()))
}

fn warn_checkpoint_write(path: &Path, what: &str, err: &dyn std::fmt::Display) {
    eprintln!(
        "WARN: bootstrap checkpoint '{}' {what} failed ({err}); restart resume may use stale state.",
        path.display()
    );
}

fn write_checkpoint_atomic(ckpt: &PersistedBootstrapCheckpoint, path: &Path) {
    let bytes = match serde_json::to_vec_pretty(ckpt) {
        Ok(b) => b,
        Err(err) => return warn_checkpoint_write(path, "serialize", &err),
    };
    if let Err((what, err)) = write_private_atomic(path, &bytes) {
        warn_checkpoint_write(path, what, &err);
    }
}

/// Replaces `path` in one step with a file that only this user can read. The error names the failed step.
pub(super) fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), (&'static str, std::io::Error)> {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| ("create_dir", err))?;
        }
    }
    for _ in 0..8 {
        let tmp_name = format!(
            ".bootstrap-checkpoint.tmp.{}.{}",
            std::process::id(),
            generate_hex_random(6)
        );
        let tmp_path = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
            _ => PathBuf::from(tmp_name),
        };
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        match opts.open(&tmp_path) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(("write", err));
                }
                drop(file);
                if let Err(err) = std::fs::rename(&tmp_path, path) {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(("rename", err));
                }
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(("open", err)),
        }
    }
    Err(("open", std::io::Error::from(std::io::ErrorKind::AlreadyExists)))
}

pub(super) fn persist_if_resumable(s: &BootstrapSessionState, path: Option<&Path>) {
    if let Some((ckpt, p)) = snapshot_for_persist(s, path) {
        write_checkpoint_atomic(&ckpt, &p);
    }
}

static CHECKPOINT_WRITE_SEQ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

fn next_checkpoint_seq() -> u64 {
    CHECKPOINT_WRITE_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
}

fn should_apply_seq(path: &Path, seq: u64) -> bool {
    static LAST_SEQ: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<PathBuf, u64>>,
    > = std::sync::OnceLock::new();
    let map_lock = LAST_SEQ.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(mut map) = map_lock.lock() {
        let entry = map.entry(path.to_path_buf()).or_insert(0);
        if seq < *entry {
            return false;
        }
        *entry = seq;
    }
    true
}

pub(super) fn spawn_persist_checkpoint(
    snapshot: Option<(PersistedBootstrapCheckpoint, PathBuf)>,
    io_lock: Arc<std::sync::Mutex<()>>,
) {
    let Some((ckpt, path)) = snapshot else {
        return;
    };
    let seq = next_checkpoint_seq();
    tokio::task::spawn_blocking(move || {
        let _guard = io_lock.lock();
        if should_apply_seq(&path, seq) {
            write_checkpoint_atomic(&ckpt, &path);
        }
    });
}

pub(super) async fn persist_checkpoint_async(
    snapshot: Option<(PersistedBootstrapCheckpoint, PathBuf)>,
    io_lock: Arc<std::sync::Mutex<()>>,
) {
    let Some((ckpt, path)) = snapshot else {
        return;
    };
    let seq = next_checkpoint_seq();
    let _ = tokio::task::spawn_blocking(move || {
        let _guard = io_lock.lock();
        if should_apply_seq(&path, seq) {
            write_checkpoint_atomic(&ckpt, &path);
        }
    })
    .await;
}

pub(super) async fn clear_persisted_async(
    path: Option<PathBuf>,
    io_lock: Arc<std::sync::Mutex<()>>,
) {
    let Some(path) = path else {
        return;
    };
    let seq = next_checkpoint_seq();
    let _ = tokio::task::spawn_blocking(move || {
        let _guard = io_lock.lock();
        if should_apply_seq(&path, seq) {
            let _ = std::fs::remove_file(&path);
        }
    })
    .await;
}

const MAX_CORRUPT_QUARANTINE_FILES: usize = 5;

/// Keeps only the newest `keep` `<checkpoint>.json.corrupt.<unix>` quarantine files.
pub(super) fn prune_corrupt_quarantine(path: &Path, keep: usize) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let base = stem.strip_suffix(".json").unwrap_or(stem);
    let prefix = format!("{base}.json.corrupt.");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ts = name.strip_prefix(&prefix)?.parse::<u64>().ok()?;
            Some((ts, e.path()))
        })
        .collect();
    found.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    for (_, old) in found.into_iter().skip(keep) {
        let _ = std::fs::remove_file(old);
    }
}

/// The plan stores final names. A name that the naming rules generate must not come back as an
/// operator override, or it stays the same when the operator changes the rules for a new install.
fn drop_generated_name_overrides(s: &mut BootstrapSessionState, subscription_id: Option<&str>) {
    if !s.naming.is_custom_active() {
        return;
    }
    let sel = BootstrapMatrixSelection {
        runtime_platform: s.runtime_platform.clone(),
        database_placement: s.database_placement.clone(),
        deployment_mode: s.deployment_mode.clone(),
        region: s.region.clone(),
    };
    let generated = resolve_planned_resources_with_network(
        &sel,
        subscription_id,
        None,
        None,
        s.vnet_cidr.as_deref(),
        &s.network_access_mode,
        &s.naming,
    );
    let is_generated = |key: &str, name: Option<&str>| {
        name.is_some_and(|n| generated.iter().any(|r| r.key == key && r.name == n))
    };
    if is_generated("resource_group", s.resource_group.as_deref()) {
        s.resource_group = None;
    }
    if is_generated("vnet", s.vnet_name.as_deref()) {
        s.vnet_name = None;
    }
}

pub(super) fn hydrate_from_disk_if_present(s: &mut BootstrapSessionState, path: Option<&Path>) {
    let Some(path) = path else {
        return;
    };
    let raw = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return,
    };
    let mut ckpt: PersistedBootstrapCheckpoint = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(err) => {
            let backup = path.with_extension(format!("json.corrupt.{}", now_unix_secs()));
            if std::fs::rename(path, &backup).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let _ = std::fs::set_permissions(&backup, std::fs::Permissions::from_mode(0o600));
                }
            }
            eprintln!(
                "WARN: Bootstrap checkpoint '{}' was corrupt ({err}); quarantined.",
                path.display()
            );
            prune_corrupt_quarantine(path, MAX_CORRUPT_QUARANTINE_FILES);
            return;
        }
    };
    if ckpt.execution.dry_run
        || !matches!(
            ckpt.phase.as_str(),
            "working" | "failed" | "blocked" | "interrupted" | "unverified" | "ready"
        )
    {
        return;
    }

    let now_str = format_unix_rfc3339(now_unix_secs());
    let interrupted_mid_run = ckpt.phase == "working"
        || matches!(ckpt.execution.status.as_str(), "running" | "still_running");
    let foreign_lease = lease::foreign_live_lease(path);
    let orphan_alive = interrupted_mid_run
        && ckpt
            .execution
            .child_process
            .as_ref()
            .is_some_and(|c| c.hub_pid != std::process::id() && crate::hub_bootstrap_exec::persisted_child_still_running(c));
    if interrupted_mid_run && (foreign_lease.is_some() || orphan_alive) {
        ckpt.phase = String::from("interrupted");
        ckpt.execution.status = String::from("still_running");
        let code = if foreign_lease.is_some() {
            "bootstrap_checkpoint_locked"
        } else {
            "deployment_process_still_running"
        };
        ckpt.execution.error_code = Some(code.to_string());
        ckpt.error_code = Some(code.to_string());
        ckpt.message = match foreign_lease.as_ref() {
            Some(h) => format!(
                "Another Lifecycle Hub process (pid {} on {}) still owns this deployment checkpoint. Use that Hub, or stop it before resuming here.",
                h.hub_pid, h.host
            ),
            None => format!(
                "The deploy script started before this Lifecycle Hub restart is still running (process group {}). Wait for it to finish or stop it (kill_orphan) before resuming.",
                ckpt.execution.child_process.as_ref().map(|c| c.pgid).unwrap_or(0)
            ),
        };
    } else if interrupted_mid_run {
        ckpt.phase = String::from("interrupted");
        ckpt.execution.status = String::from("interrupted");
        ckpt.execution.finished_at = Some(now_str.clone());
        ckpt.execution.error_code = Some(String::from("hub_restarted_during_execution"));
        let failed_st = resolve_failed_stage(
            &ckpt.retained_plan.install_target,
            ckpt.execution.current_stage.as_deref(),
            &ckpt.execution.completed_stages,
            &ckpt.execution.skipped_stages,
            ckpt.execution.resume_from_stage.as_deref(),
            &ckpt.execution.log_tail,
        );
        stop::reset_stage_timings_after_stop(
            &mut ckpt.execution.stage_timings,
            failed_st.as_deref(),
            "blocked",
            &now_str,
        );
        ckpt.execution.current_stage = None;
        ckpt.execution.failed_stage = failed_st;
        ckpt.error_code = Some(String::from("hub_restarted_during_execution"));
        ckpt.message = String::from(
            "Lifecycle Hub restarted while deployment was in progress. Resume from the retained stage checkpoint below.",
        );
    }

    if ckpt.execution.status != "still_running" {
        stop::reset_stage_timings_after_stop(&mut ckpt.execution.stage_timings, None, "blocked", &now_str);
    }
    let persist_after_hydrate = interrupted_mid_run && foreign_lease.is_none();

    let mut plan = ckpt.retained_plan.clone();
    let restored_stencil = ckpt
        .stencil_profile_json
        .clone()
        .or_else(|| plan.stencil_profile_json.clone());
    if plan.stencil_profile_json.is_none() {
        plan.stencil_profile_json = restored_stencil.clone();
    }
    let rg_is_custom = ckpt.resource_group_is_custom || plan.resource_group_is_custom;
    plan.resource_group_is_custom = rg_is_custom;
    s.install_target = plan.install_target.clone();
    s.runtime_platform = plan.runtime_platform.clone();
    s.database_placement = plan.database_placement.clone();
    s.deployment_mode = plan.deployment_mode.clone();
    s.region = plan.region.clone();
    s.requested_subscription_id = plan.subscription_id.clone();
    s.resource_group = if rg_is_custom {
        Some(plan.resource_group.clone())
    } else {
        None
    };
    s.stencil_profile_json = restored_stencil.clone();
    s.stencil_profile_summary = restored_stencil.as_deref().and_then(|raw| {
        fdai_contracts::console_menu_catalog::parse_stencil_profile_json(raw)
            .ok()
            .and_then(|parsed| {
                let summary =
                    fdai_contracts::console_menu_catalog::compute_profile_validation_summary(
                        &parsed,
                    );
                serde_json::to_value(&summary).ok()
            })
    });
    s.resource_tags = if !ckpt.resource_tags.is_empty() {
        ckpt.resource_tags.clone()
    } else {
        plan.resource_tags.clone()
    };
    s.vnet_name = plan.vnet_name.clone();
    s.vnet_cidr = plan.vnet_cidr.clone();
    s.network_access_mode = plan.network_access_mode.clone();
    s.private_dns_mode = plan.private_dns_mode.clone();
    s.private_dns_resource_group = plan.private_dns_resource_group.clone();
    s.console_allowed_cidrs = plan.console_allowed_cidrs.clone();
    s.egress = plan.egress.clone();
    s.observe = plan.observe.clone();
    s.ai_model = plan.ai_model;
    s.console_entra_app_id = ckpt
        .console_entra_app_id
        .clone()
        .or_else(|| plan.console_entra_app_id.clone());
    s.console_owner_id = ckpt
        .console_owner_id
        .clone()
        .or_else(|| plan.console_owner_id.clone());
    s.naming = plan.naming.clone();
    drop_generated_name_overrides(s, plan.subscription_id.as_deref());
    if !plan.release_hub_url.is_empty() {
        s.release_hub_url = plan.release_hub_url.clone();
    }
    s.release_version = plan.release_version.clone();
    s.release_channel = plan.release_channel.clone();
    if !plan.edition.is_empty() {
        s.edition = plan.edition.clone();
    }
    if !plan.default_lang.is_empty() {
        s.default_lang = plan.default_lang.clone();
    }
    s.hub_app_name = plan.hub_app_name.clone();
    s.hub_image = plan.hub_image.clone();
    s.hub_entra_tenant_id = plan.hub_entra_tenant_id.clone();
    s.hub_entra_client_id = plan.hub_entra_client_id.clone();
    s.hub_entra_operator_scope = plan.hub_entra_operator_scope.clone();
    s.hub_entra_operator_ids = plan.hub_entra_operator_ids.clone();

    s.phase = ckpt.phase.clone();
    s.action = ckpt.action.clone();
    s.request_id = ckpt.request_id.clone();
    s.error_code = ckpt.error_code.clone();
    // Only an installation that still waits for its Console sign-in is saved as ready.
    s.deployment_ready = ckpt.phase == "ready";
    s.console_url = ckpt.execution.console_url.clone();
    s.message = ckpt.message.clone();
    s.last_failure_diagnosis = ckpt.last_failure_diagnosis.clone();
    s.retained_plan = Some(plan);
    s.execution = Some(ckpt.execution);

    if !ckpt.logs.is_empty() {
        s.logs = ckpt.logs;
        s.log_seq = s.logs.iter().map(|e| e.seq).max().unwrap_or(0);
    }

    let current_build = crate::hub_build_info();
    let saved_sha = (!ckpt.saved_hub_build_sha.is_empty()).then_some(ckpt.saved_hub_build_sha);
    let saved_label =
        (!ckpt.saved_hub_build_label.is_empty()).then_some(ckpt.saved_hub_build_label);
    let saved_at = (!ckpt.saved_at.is_empty()).then_some(ckpt.saved_at);
    let resume_stage_desc = s
        .execution
        .as_ref()
        .and_then(|e| e.failed_stage.as_deref())
        .unwrap_or("checkpoint");
    let done_count = s
        .execution
        .as_ref()
        .map(|e| e.completed_stages.len())
        .unwrap_or(0);

    let current_sha = current_build.git_sha.unwrap_or("");
    let upgrade_note = match saved_sha.as_deref() {
        Some(prev) if !current_sha.is_empty() && prev != current_sha => {
            format!(" (saved by fdai-hub {prev}, running {current_sha})")
        }
        Some(prev) if current_sha.is_empty() => {
            format!(" (saved by fdai-hub {prev})")
        }
        _ => String::new(),
    };
    s.push_log(
        "info",
        "checkpoint",
        &format!(
            "Restored persisted deployment checkpoint from disk{upgrade_note}: {done_count} stage(s) completed, ready to resume from '{resume_stage_desc}'."
        ),
    );
    s.restored_checkpoint = Some(RestoredCheckpointMeta {
        persisted_across_restart: true,
        saved_at,
        saved_hub_build_sha: saved_sha,
        saved_hub_build_label: saved_label,
    });

    if persist_after_hydrate {
        persist_if_resumable(s, Some(path));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::hub_state::LifecycleHubState;
    use fdai_http_runtime::axum::body::Bytes;
    use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
    use fdai_http_runtime::hyper::Request as HyperRequest;
    use fdai_http_runtime::hyper_util::client::legacy::Client;
    use fdai_http_runtime::hyper_util::rt::TokioExecutor;
    use fdai_http_runtime::HubRemotePolicy;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn generated_names_do_not_return_as_operator_overrides() {
        let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
        s.runtime_platform = String::from("container-apps");
        s.database_placement = String::from("postgres-aca");
        s.region = String::from("koreacentral");
        s.network_access_mode = String::from("private-backends");
        s.naming.mode = String::from("custom");
        s.naming.org_code = String::from("acme1");
        s.naming.env_code = String::from("prd");
        s.resource_group = Some(String::from("acme1-fdai-rg-prd"));
        s.vnet_name = Some(String::from("acme1-fdai-vnet-prd"));
        drop_generated_name_overrides(&mut s, None);
        assert_eq!((s.resource_group.as_deref(), s.vnet_name.as_deref()), (None, None));

        s.resource_group = Some(String::from("rg-shared"));
        s.vnet_name = Some(String::from("vnet-shared"));
        drop_generated_name_overrides(&mut s, None);
        assert_eq!(s.resource_group.as_deref(), Some("rg-shared"));
        assert_eq!(s.vnet_name.as_deref(), Some("vnet-shared"));
    }

    fn open_state_backed_hub(dir: &Path) -> Arc<LifecycleHubState> {
        LifecycleHubState::open_with_config(
            Some(dir.join("lifecycle-hub-state.json")),
            Some(dir.join("lifecycle-hub-ed25519.pkcs8")),
            String::from("http://127.0.0.1:8022"),
            String::from("test"),
            None,
            HubRemotePolicy::from_env("hub"),
        )
    }

    async fn spawn_setup_server(
        app: Router<Arc<LifecycleHubState>>,
        hub: Arc<LifecycleHubState>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();
        let router = app.with_state(hub);
        let handle = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, router).await;
        });
        (port, handle)
    }

    async fn send_setup(
        port: u16,
        method: &str,
        uri: &str,
        csrf: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let origin = format!("http://127.0.0.1:{port}");
        let mut req = HyperRequest::builder()
            .method(method)
            .uri(format!("{origin}{uri}"))
            .header("origin", origin)
            .header("sec-fetch-site", "same-origin");
        if let Some(tok) = csrf {
            req = req.header("x-fdai-csrf", tok);
        }
        let built = if let Some(b) = body {
            req.header("content-type", "application/json")
                .body(Full::new(Bytes::from(b.to_string())))
                .expect("json request")
        } else {
            req.body(Full::new(Bytes::new())).expect("empty request")
        };
        let resp = client.request(built).await.expect("http response");
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .expect("response bytes")
            .to_bytes();
        let parsed: Value = serde_json::from_slice(&bytes).expect("response json");
        (status, parsed)
    }

    #[tokio::test]
    async fn checkpoint_persists_across_hub_restart_and_resumes_from_failed_stage() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "fdai-ckpt-restart-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).expect("mkdir");
        let argv_log = tmp_dir.join("argv.log");
        let mock_script = tmp_dir.join("mock-deploy.sh");
        let script_body = format!(
            r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "{argv_log}"
RESUME=""
while [[ $# -gt 0 ]]; do
  if [[ "$1" == "--resume-from" ]]; then
    RESUME="$2"
    shift 2
  else
    shift
  fi
done
if [[ -z "$RESUME" ]]; then
  for st in providers_rg acr_images identities_rbac database entra_app runtime_infra; do
    echo "FDAI_STAGE_START=$st"
    echo "FDAI_STAGE_DONE=$st"
  done
  echo "FDAI_STAGE_START=db_migrations"
  echo "Authorization: Bearer super-secret-jwt-should-not-persist" >&2
  echo "ERROR: unrecognized arguments: --public-network-access Disabled" >&2
  exit 2
fi
if [[ "$RESUME" != "db_migrations" ]]; then
  echo "ERROR: expected --resume-from db_migrations, got '$RESUME'" >&2
  exit 9
fi
for st in providers_rg acr_images identities_rbac database entra_app runtime_infra; do
  echo "FDAI_STAGE_SKIPPED=$st"
done
for st in db_migrations workloads_verify; do
  echo "FDAI_STAGE_START=$st"
  echo "FDAI_STAGE_DONE=$st"
done
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=private-backends): https://console-after-restart.example.invalid"
exit 0
"#,
            argv_log = argv_log.display()
        );
        std::fs::write(&mock_script, script_body).expect("write mock script");
        std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700))
            .expect("chmod script");

        // --- Instance 1: live deploy fails at db_migrations ---
        let ckpt_path = tmp_dir.join("bootstrap-checkpoint.json");
        {
            let hub1 = open_state_backed_hub(&tmp_dir);
            let app1 = build_bootstrap_routes_with_test_executor(
                Arc::clone(&hub1),
                BootstrapDefaults::from_env(),
                mock_script.clone(),
                true,
            );
            let (port1, srv1) = spawn_setup_server(app1, hub1).await;
            let (st0, init) = send_setup(port1, "GET", "/setup/api/status", None, None).await;
            assert_eq!(st0, StatusCode::OK);
            let csrf1 = init["csrf_token"].as_str().expect("csrf1").to_string();

            let (st1, plan_resp) = send_setup(
                port1,
                "POST",
                "/setup/api/actions",
                Some(&csrf1),
                Some(json!({
                    "action": "install",
                    "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "deployment_mode": "production",
                        "region": "koreacentral",
                        "resource_group": "rg-restart-test",
                        "network_access_mode": "private-backends",
                        "egress_mode": "nat",
                        "observe_scope": "selected",
                        "observe_targets": ["00000000-0000-0000-0000-00000000000a/rg-app", "00000000-0000-0000-0000-00000000000a/rg-data"]
                    }
                })),
            )
            .await;
            assert_eq!(st1, StatusCode::OK);
            let req_id = plan_resp["request_id"].as_str().expect("req_id").to_string();
            let rev_id = plan_resp["review"]["id"].as_str().expect("rev_id").to_string();
            let digest = plan_resp["review"]["digest"].as_str().expect("digest").to_string();
            let confirm = plan_resp["review"]["confirmation_required"]
                .as_str()
                .expect("confirm")
                .to_string();

            let (st2, _) = send_setup(
                port1,
                "POST",
                "/setup/api/decisions",
                Some(&csrf1),
                Some(json!({
                    "approved": true,
                    "request_id": req_id,
                    "review_id": rev_id,
                    "digest": digest,
                    "confirmation": confirm,
                    "execute_live": true
                })),
            )
            .await;
            assert_eq!(st2, StatusCode::OK);

            let mut failed = Value::Null;
            for _ in 0..600 { // up to 30 s for a busy CI machine
                let (_, cur) = send_setup(port1, "GET", "/setup/api/status", None, None).await;
                if cur["phase"] == "failed" {
                    failed = cur;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(failed["phase"], "failed");
            assert_eq!(
                failed["telemetry"]["resume_checkpoint"]["resume_from_stage"],
                "db_migrations"
            );
            assert!(ckpt_path.exists(), "checkpoint file must be persisted on disk");
            let meta = std::fs::metadata(&ckpt_path).expect("ckpt metadata");
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
            let raw = std::fs::read_to_string(&ckpt_path).expect("read ckpt");
            assert!(
                !raw.contains("super-secret-jwt-should-not-persist"),
                "persisted checkpoint must redact secrets"
            );
            assert!(
                !raw.contains(&csrf1),
                "persisted checkpoint must not store transient CSRF tokens"
            );
            srv1.abort();
        }

        // --- Instance 2: brand new hub process hydrates checkpoint and resumes in place ---
        {
            let hub2 = open_state_backed_hub(&tmp_dir);
            let app2 = build_bootstrap_routes_with_test_executor(
                Arc::clone(&hub2),
                BootstrapDefaults::from_env(),
                mock_script.clone(),
                true,
            );
            let (port2, srv2) = spawn_setup_server(app2, hub2).await;
            let (st_r, restored) =
                send_setup(port2, "GET", "/setup/api/status", None, None).await;
            assert_eq!(st_r, StatusCode::OK);
            assert_eq!(restored["phase"], "failed");
            let ckpt = &restored["telemetry"]["resume_checkpoint"];
            assert_eq!(ckpt["can_resume_in_place"], true);
            assert_eq!(ckpt["persisted_across_restart"], true);
            assert_eq!(ckpt["resume_from_stage"], "db_migrations");
            assert_eq!(ckpt["completed_count"], 6);
            assert_eq!(ckpt["resource_group"], "rg-restart-test");
            assert_eq!(restored["guided_profile"]["egress_mode"], "nat");
            assert_eq!(restored["guided_profile"]["observe_scope"], "selected");
            assert_eq!(restored["guided_profile"]["observe_targets"], json!(["00000000-0000-0000-0000-00000000000a/rg-app", "00000000-0000-0000-0000-00000000000a/rg-data"]));

            let csrf2 = restored["csrf_token"].as_str().expect("csrf2").to_string();
            let entra_app_id = "11111111-2222-3333-4444-555555555555";
            let (st_res, _) = send_setup(
                port2,
                "POST",
                "/setup/api/actions",
                Some(&csrf2),
                Some(json!({
                    "action": "resume",
                    "payload": { "console_entra_app_id": entra_app_id }
                })),
            )
            .await;
            assert_eq!(st_res, StatusCode::OK);

            let mut ready = Value::Null;
            for _ in 0..600 { // up to 30 s for a busy CI machine
                let (_, cur) = send_setup(port2, "GET", "/setup/api/status", None, None).await;
                if cur["phase"] == "ready" {
                    ready = cur;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(ready["phase"], "ready");
            assert_eq!(ready["deployment_ready"], true);
            assert_eq!(
                ready["console_url"],
                "https://console-after-restart.example.invalid"
            );
            assert!(
                !ckpt_path.exists(),
                "checkpoint file must be cleaned up after deployment succeeds"
            );
            srv2.abort();
        }

        let argv_recorded = std::fs::read_to_string(&argv_log).expect("argv log");
        let lines: Vec<&str> = argv_recorded.lines().collect();
        assert_eq!(lines.len(), 2, "expected initial run + resumed run after restart");
        assert!(lines[1].contains("--resume-from db_migrations"));
        assert!(lines[1].contains("--network-mode private-backends --egress-mode nat"));
        assert!(lines[1].contains("--observe-scope selected --observe-targets 00000000-0000-0000-0000-00000000000a/rg-app,00000000-0000-0000-0000-00000000000a/rg-data"));
        assert!(
            lines[1].contains("--entra-app-id 11111111-2222-3333-4444-555555555555"),
            "resumed execution must forward console_entra_app_id supplied on resume"
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    async fn wait_for_ready(port: u16) -> Value {
        for _ in 0..600 { // up to 30 s for a busy CI machine
            let (_, cur) = send_setup(port, "GET", "/setup/api/status", None, None).await;
            if cur["phase"] == "ready" {
                return cur;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        Value::Null
    }

    #[tokio::test]
    async fn an_installation_without_a_sign_in_app_is_ready_and_can_add_it_after_a_restart() {
        let tmp_dir = std::env::temp_dir().join(format!("fdai-sign-in-later-{}", generate_hex_random(6)));
        std::fs::create_dir_all(&tmp_dir).expect("mkdir");
        let argv_log = tmp_dir.join("argv.log");
        let mock_script = tmp_dir.join("mock-deploy.sh");
        let command = "az ad app credential reset --id \\\"$APP_ID\\\" --append --years 1 --query password -o tsv";
        let script_body = format!(
            r#"#!/usr/bin/env bash
printf '%s\n' "$*" >> "{argv_log}"
again=true
[[ "$*" != *"--entra-app-id"* ]] || again=false
for st in providers_rg acr_images identities_rbac database entra_app runtime_infra db_migrations workloads_verify; do
  echo "FDAI_STAGE_START=$st"
  echo "FDAI_STAGE_DONE=$st"
done
cat <<JSON
FDAI_NETWORK_ACTUALS_JSON={{"owner_role_handoff":{{"assigned":false,"app_setup_required":true,"continue_required":$again,"entra_app_id":null,"grant_cli":"{command}"}}}}
JSON
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=private-backends): https://console-sign-in-later.example.invalid"
"#,
            argv_log = argv_log.display(),
            command = command.replace('$', "\\$"),
        );
        std::fs::write(&mock_script, script_body).expect("write mock script");
        std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700)).expect("chmod script");
        let ckpt_path = tmp_dir.join("bootstrap-checkpoint.json");
        let start = |hub: &Arc<LifecycleHubState>| {
            build_bootstrap_routes_with_test_executor(Arc::clone(hub), BootstrapDefaults::from_env(), mock_script.clone(), true)
        };

        let hub1 = open_state_backed_hub(&tmp_dir);
        let (port1, srv1) = spawn_setup_server(start(&hub1), hub1).await;
        let (_, init) = send_setup(port1, "GET", "/setup/api/status", None, None).await;
        let csrf1 = init["csrf_token"].as_str().expect("csrf1").to_string();
        let install = json!({"action": "install", "payload": {
            "runtime_platform": "container-apps", "database_placement": "postgres-aca", "deployment_mode": "production",
            "region": "koreacentral", "resource_group": "rg-sign-in-later", "network_access_mode": "private-backends", "egress_mode": "nat"
        }});
        let (_, plan) = send_setup(port1, "POST", "/setup/api/actions", Some(&csrf1), Some(install)).await;
        let (st, _) = send_setup(port1, "POST", "/setup/api/decisions", Some(&csrf1), Some(json!({
            "approved": true, "request_id": plan["request_id"], "review_id": plan["review"]["id"],
            "digest": plan["review"]["digest"], "confirmation": plan["review"]["confirmation_required"], "execute_live": true
        }))).await;
        assert_eq!(st, StatusCode::OK);
        let ready = wait_for_ready(port1).await;
        assert_eq!(ready["deployment_ready"], true, "{ready}");
        assert_eq!(ready["console_owner_handoff"]["continue_required"], true);
        assert!(ckpt_path.exists(), "the plan must survive until the sign-in is there");
        srv1.abort();

        let hub2 = open_state_backed_hub(&tmp_dir);
        let (port2, srv2) = spawn_setup_server(start(&hub2), hub2).await;
        let (_, restored) = send_setup(port2, "GET", "/setup/api/status", None, None).await;
        assert_eq!((&restored["phase"], &restored["deployment_ready"]), (&json!("ready"), &json!(true)), "{restored}");
        assert_eq!(restored["console_url"], "https://console-sign-in-later.example.invalid");
        assert_eq!(
            restored["console_owner_handoff"]["grant_cli"],
            command.replace('\\', ""),
            "the command must stay complete"
        );
        let csrf2 = restored["csrf_token"].as_str().expect("csrf2").to_string();
        let (st, body) = send_setup(port2, "POST", "/setup/api/actions", Some(&csrf2), Some(json!({
            "action": "resume", "payload": {"console_entra_app_id": "11111111-2222-3333-4444-555555555555"}
        }))).await;
        assert_eq!((st, &body["phase"]), (StatusCode::OK, &json!("working")), "{body}");
        let done = wait_for_ready(port2).await;
        assert_eq!(done["console_owner_handoff"]["continue_required"], false, "{done}");
        assert!(!ckpt_path.exists(), "a finished installation keeps no checkpoint");
        srv2.abort();

        let argv = std::fs::read_to_string(&argv_log).expect("argv log");
        let second = argv.lines().nth(1).expect("second run");
        assert!(second.contains("--resume-from entra_app") && second.contains("--entra-app-id 11111111-2222-3333-4444-555555555555"), "{second}");
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn working_checkpoint_promotes_to_interrupted_on_upgrade_restart_and_reset_clears() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "fdai-ckpt-upgrade-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).expect("mkdir");
        let ckpt_path = tmp_dir.join("bootstrap-checkpoint.json");

        let plan = resume::RetainedExecutionPlan {
            request_id: String::from("req-1"),
            review_id: String::from("rev-1"),
            install_target: String::from("console"),
            region: String::from("koreacentral"),
            resource_group: String::from("rg-upgrade-test"),
            live_apply_requested: true,
            ..Default::default()
        };

        let exec = BootstrapExecutionRecord {
            job_id: String::from("job-prev"),
            request_id: String::from("req-1"),
            review_id: String::from("rev-1"),
            status: String::from("running"),
            dry_run: false,
            install_target: String::from("console"),
            runtime_platform: String::from("container-apps"),
            database_placement: String::from("postgres-aca"),
            region: String::from("koreacentral"),
            resource_group: Some(String::from("rg-upgrade-test")),
            started_at: String::from("2026-12-23T05:00:00Z"),
            finished_at: None,
            exit_code: None,
            command_preview: String::from("deploy-console-azure.sh"),
            console_url: None,
            error_code: None,
            log_tail: String::new(),
            current_stage: Some(String::from("runtime_infra")),
            completed_stages: vec![String::from("providers_rg"), String::from("acr_images")],
            skipped_stages: Vec::new(),
            repaired_stages: Vec::new(),
            failed_stage: None,
            resume_from_stage: None,
            stage_timings: init_stage_timings(
                "console",
                &[String::from("providers_rg"), String::from("acr_images")],
            ),
            job_kind: String::new(),
            child_process: None,
            notes: Vec::new(),
        };
        let ckpt = PersistedBootstrapCheckpoint {
            schema_version: CHECKPOINT_SCHEMA_VERSION,
            saved_at: String::from("2026-12-23T05:05:00Z"),
            saved_at_unix: 1_798_002_300,
            saved_hub_build_sha: String::from("0000old0"),
            saved_hub_build_label: String::from("v0.1.0 (0000old0)"),
            phase: String::from("working"),
            action: Some(String::from("install")),
            request_id: Some(String::from("req-1")),
            error_code: None,
            message: String::from("Running deployment"),
            retained_plan: plan,
            execution: exec,
            last_failure_diagnosis: None,
            console_entra_app_id: None,
            console_owner_id: None,
            resource_tags: std::collections::BTreeMap::new(),
            stencil_profile_json: None,
            resource_group_is_custom: true,
            logs: Vec::new(),
        };
        std::fs::write(
            &ckpt_path,
            serde_json::to_vec_pretty(&ckpt).expect("serialize ckpt"),
        )
        .expect("write ckpt");

        let hub = open_state_backed_hub(&tmp_dir);
        let app = build_bootstrap_routes_with_defaults(Arc::clone(&hub), BootstrapDefaults::from_env());
        let (port, srv) = spawn_setup_server(app, hub).await;
        let (st, status) = send_setup(port, "GET", "/setup/api/status", None, None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(status["phase"], "interrupted");
        assert_eq!(status["error_code"], "hub_restarted_during_execution");
        let rckpt = &status["telemetry"]["resume_checkpoint"];
        assert_eq!(rckpt["can_resume_in_place"], true);
        assert_eq!(rckpt["persisted_across_restart"], true);
        assert_eq!(rckpt["resume_from_stage"], "runtime_infra");
        assert_eq!(rckpt["saved_hub_build_sha"], "0000old0");
        assert_eq!(rckpt["hub_upgraded_since_checkpoint"], true);

        let csrf = status["csrf_token"].as_str().expect("csrf").to_string();
        let (st_reset, after_reset) = send_setup(
            port,
            "POST",
            "/setup/api/actions",
            Some(&csrf),
            Some(json!({ "action": "reset" })),
        )
        .await;
        assert_eq!(st_reset, StatusCode::OK);
        assert_eq!(after_reset["phase"], "idle");
        assert!(!ckpt_path.exists(), "reset must remove persisted checkpoint");
        srv.abort();

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn corrupt_checkpoint_is_quarantined_and_setup_ui_handles_restart_recovery() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "fdai-ckpt-corrupt-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).expect("mkdir");
        let ckpt_path = tmp_dir.join("bootstrap-checkpoint.json");
        std::fs::write(&ckpt_path, b"{not valid json").expect("write corrupt");

        let mut session = new_bootstrap_session(BootstrapDefaults::from_env());
        hydrate_from_disk_if_present(&mut session, Some(&ckpt_path));
        assert_eq!(session.phase, "idle");
        assert!(!ckpt_path.exists(), "corrupt checkpoint should be quarantined");
        let quarantined = std::fs::read_dir(&tmp_dir)
            .expect("readdir")
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .contains(".json.corrupt.")
            });
        assert!(quarantined, "expected quarantined .json.corrupt.* backup");

        assert!(SETUP_JS.contains("invalid_or_missing_csrf_token"));
        assert!(SETUP_JS.contains("persisted_across_restart"));
        assert!(SETUP_JS.contains("hub_upgraded_since_checkpoint"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
