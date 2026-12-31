// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Restore drill of the FDAI database: Azure restores its newest backup into a temporary private server, a job reads
//! all of it, and the server is deleted again.
//!
//! `lib/restore-drill.sh` of the update script does the work and deletes what it made. A person starts it here after
//! the page showed what it creates and costs. This file never lets the script end before its server is gone, and
//! deletes what an interrupted drill left behind.

use crate::hub_azure_update::{AzureDirectUpdateJob, AzureDirectUpdateRequest};
use crate::hub_azure_update_return::{state_directory, without_secrets};
use crate::hub_bootstrap_exec::is_live_bootstrap_execute_enabled;
use crate::hub_bootstrap_validation::{validate_azure_resource_group, validate_azure_subscription_id};
use crate::hub_state::{HubError, LifecycleHubState};
use crate::hub_update_exec::{resolve_update_script, signal_update_group, terminate_update_child_gracefully};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

const DRILL_PREFIX: &str = "FDAI_DRILL_JSON=";
const MAX_REPORT_BYTES: usize = 64 * 1024;
const MAX_NOTE_BYTES: u64 = 16 * 1024;
const MAX_NOTES: usize = 50;
/// Azure refuses to delete a server that it still builds, so the script asks for half an hour and longer.
const DELETE_SECS: u64 = 5_400;
/// Pause between two looks for servers that an interrupted drill left.
const CLEAN_EVERY_SECS: u64 = 600;

/// The drill of one job.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureRestoreDrill {
    /// `plan` only reads, `run` restores and deletes, `clean` deletes what an earlier drill left.
    pub mode: String,
    /// `FDAI_DRILL_JSON` of the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Value>,
}

/// The drill that a request asks for.
#[must_use]
pub fn drill_of(req: &AzureDirectUpdateRequest) -> Option<AzureRestoreDrill> {
    req.restore_drill.as_ref().map(|mode| AzureRestoreDrill { mode: mode.clone(), report: None })
}

/// Checks a request for a drill and removes every option of an update from it. `read_only` is the route that a person
/// without the right to update may use.
pub fn prepare_drill(req: &mut AzureDirectUpdateRequest, read_only: bool) -> Result<(), HubError> {
    let Some(mode) = req.restore_drill.clone() else { return Ok(()) };
    if !matches!(mode.as_str(), "plan" | "run" | "clean") || req.go_back.is_some() {
        return Err(HubError::unprocessable("invalid_restore_drill"));
    }
    if mode != "plan" {
        if read_only {
            return Err(HubError::new(403, "restore_drill_not_allowed_here"));
        }
        // What costs money or deletes a server names its subscription and never takes the signed-in one.
        if req.subscription_id.as_deref().is_none_or(|s| s.trim().is_empty()) {
            return Err(HubError::unprocessable("subscription_id_required"));
        }
    }
    *req = serde_json::from_value(json!({
        "resource_group": req.resource_group, "subscription_id": req.subscription_id, "runtime": req.runtime,
        "channel": req.channel, "dry_run": true, "restore_drill": mode,
    }))
    .map_err(|_| HubError::unprocessable("invalid_restore_drill"))?;
    Ok(())
}

/// Whether the request creates or deletes something in Azure.
#[must_use]
pub fn drill_changes_azure(req: &AzureDirectUpdateRequest) -> bool {
    req.restore_drill.as_deref().is_some_and(|mode| mode != "plan")
}

/// The end of the command. Only a run needs the signed images of the Release Hub, so the others skip the release list.
#[must_use]
pub fn short_drill_argv(req: &AzureDirectUpdateRequest) -> Option<Vec<String>> {
    let mode = req.restore_drill.as_ref().filter(|mode| *mode != "run")?;
    Some(vec![String::from("--restore-drill"), mode.clone()])
}

#[must_use]
pub fn is_drill_line(line: &str) -> bool {
    line.starts_with(DRILL_PREFIX)
}

/// Keeps the newest report of the script. `line` is what the script wrote.
pub fn collect_drill(job: &mut AzureDirectUpdateJob, line: &str) {
    let Some(raw) = line.strip_prefix(DRILL_PREFIX).filter(|raw| raw.len() <= MAX_REPORT_BYTES) else { return };
    if let (Some(drill), Ok(value @ Value::Object(_))) = (job.drill.as_mut(), serde_json::from_str::<Value>(raw)) {
        drill.report = Some(without_secrets(value));
    }
}

/// Asks the script of a drill to end, and gives it the time to delete its server. False for any other run.
pub async fn let_drill_delete(drill: bool, child: &tokio::process::Child, deadline: Pin<&mut tokio::time::Sleep>) -> bool {
    if drill {
        signal_update_group(child, "TERM").await;
        deadline.reset(tokio::time::Instant::now() + Duration::from_secs(DELETE_SECS));
    }
    drill
}

/// Replaces the words about an update in a finished job.
pub fn finish_drill(job: &mut AzureDirectUpdateJob) {
    let Some(drill) = &job.drill else { return };
    let left = drill.report.as_ref().is_some_and(|r| r["deleted"] == false);
    let (code, message) = match (job.phase.as_str(), drill.mode.as_str()) {
        ("ready", "plan") => (None, "The restore drill can start. Nothing was changed."),
        ("ready", "run") if left => (Some("restore_drill_left"), "The backup was read in full, but the temporary server could not be deleted."),
        ("ready", "run") => (None, "The backup was restored and read in full, and the temporary server is gone."),
        ("ready", _) => (None, "No temporary server of an earlier drill is left."),
        (_, _) if left => (Some("restore_drill_left"), "The temporary server could not be deleted, and it costs money."),
        ("aborted", _) => (Some("restore_drill_stopped"), "The restore drill was stopped, and what it created is deleted."),
        _ => (Some("restore_drill_failed"), ""),
    };
    job.error_code = code.map(String::from);
    if !message.is_empty() {
        job.message = String::from(message);
    }
}

/// The name of the finished job in the audit log. `action` is the one of an update.
#[must_use]
pub fn drill_action(drill: bool, plan: bool, action: &'static str) -> &'static str {
    match action {
        _ if !drill => action,
        "azure_direct_update_aborted" => "azure_restore_drill_aborted",
        "azure_direct_update_failed" => "azure_restore_drill_failed",
        _ if plan => "azure_restore_drill_planned",
        _ => "azure_restore_drill_succeeded",
    }
}

/// Temporary servers that drills of this computer have not deleted yet, also after the Hub started again.
#[must_use]
pub fn drill_leftovers() -> Vec<Value> {
    state_directory("restore-drills").map(|dir| leftovers_in(&dir)).unwrap_or_default()
}

fn leftovers_in(dir: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Value> = entries
        .flatten()
        .take(MAX_NOTES)
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_NOTE_BYTES))
        .filter_map(|e| serde_json::from_str::<Value>(&std::fs::read_to_string(e.path()).ok()?).ok())
        .filter(|note| note["schema"] == "fdai.restore-drill.v1")
        .filter_map(|note| {
            let group = validate_azure_resource_group(note["resource_group"].as_str()?).ok().filter(|g| !g.is_empty())?;
            let subscription = validate_azure_subscription_id(note["subscription_id"].as_str()?).ok().filter(|s| !s.is_empty())?;
            Some(json!({"server": note["server"], "resource_group": group, "subscription_id": subscription, "created_at": note["created_at"]}))
        })
        .collect();
    out.sort_by_key(|note| note["created_at"].as_str().unwrap_or("").to_string());
    out
}

/// Deletes servers that a drill left when the Hub or the computer stopped. It looks at the start and then again and
/// again, so a server never stays only because Azure or the sign-in did not answer once.
pub fn spawn_leftover_cleanup(state: Arc<LifecycleHubState>) {
    if state.remote_policy.is_remote_mode() || !is_live_bootstrap_execute_enabled() {
        return;
    }
    tokio::spawn(async move {
        loop {
            // A job of the page may be the drill that the note belongs to.
            let busy = || state.azure_update_runtime.read().is_ok_and(|rt| rt.current_job.as_ref().is_some_and(|j| j.phase == "running"));
            let targets: BTreeSet<(String, String)> = drill_leftovers()
                .iter()
                .map(|note| (note["subscription_id"].as_str().unwrap_or("").to_string(), note["resource_group"].as_str().unwrap_or("").to_string()))
                .collect();
            for (subscription, group) in targets {
                if !busy() {
                    let result = if clean(&subscription, &group).await { "restore_drill_leftovers_checked" } else { "restore_drill_leftovers_remain" };
                    fdai_http_runtime::log_structured_hub_event("hub", "info", result, &group, "");
                }
            }
            tokio::time::sleep(Duration::from_secs(CLEAN_EVERY_SECS)).await;
        }
    });
}

async fn clean(subscription: &str, group: &str) -> bool {
    let Ok(script) = resolve_update_script() else { return false };
    let mut cmd = tokio::process::Command::new("bash");
    cmd.arg(script.path())
        .args(["--resource-group", group, "--subscription", subscription, "--restore-drill", "clean"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let Ok(mut child) = cmd.spawn() else { return false };
    match tokio::time::timeout(Duration::from_secs(DELETE_SECS), child.wait()).await {
        Ok(status) => status.is_ok_and(|s| s.success()),
        Err(_) => {
            terminate_update_child_gracefully(&mut child).await;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "11111111-2222-3333-4444-555555555555";

    fn request(mode: &str, more: Value) -> AzureDirectUpdateRequest {
        let mut body = json!({"resource_group": "rg-a", "subscription_id": SUB, "restore_drill": mode, "dry_run": false});
        for (key, value) in more.as_object().into_iter().flatten() {
            body[key] = value.clone();
        }
        serde_json::from_value(body).expect("request")
    }

    #[test]
    fn a_drill_never_carries_an_option_of_an_update() {
        let mut req = request("run", json!({"allow_rollback": true, "grow_database_disk": 256, "accept_database_changes": true, "target_version": "9.9.9"}));
        assert!(prepare_drill(&mut req, false).is_ok());
        assert!(req.dry_run && !req.allow_rollback && !req.accept_database_changes);
        assert_eq!((req.grow_database_disk, req.target_version.as_deref()), (None, None));
        assert!(drill_changes_azure(&req) && short_drill_argv(&req).is_none());
    }

    #[test]
    fn only_the_plan_is_open_to_a_person_who_may_not_update() {
        let code = |mode: &str, read_only: bool, more: Value| prepare_drill(&mut request(mode, more), read_only).err().map(|e| e.code);
        assert_eq!(code("plan", true, json!({"subscription_id": null})), None);
        assert_eq!(code("run", true, json!({})).as_deref(), Some("restore_drill_not_allowed_here"));
        assert_eq!(code("clean", true, json!({})).as_deref(), Some("restore_drill_not_allowed_here"));
        assert_eq!(code("run", false, json!({"subscription_id": " "})).as_deref(), Some("subscription_id_required"));
        assert_eq!(code("--yes", false, json!({})).as_deref(), Some("invalid_restore_drill"));
        assert_eq!(code("run", false, json!({"go_back": {"snapshot": "20260102T030405Z.json", "mode": "apps"}})).as_deref(), Some("invalid_restore_drill"));
    }

    #[test]
    fn only_complete_notes_of_a_drill_are_offered_for_deletion() {
        let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-drill-notes").expect("folder");
        let note = |name: &str, body: Value| std::fs::write(dir.join(name), body.to_string()).expect("write");
        note("b.json", json!({"schema": "fdai.restore-drill.v1", "server": "pg-drill01020304", "resource_group": "rg-b", "subscription_id": SUB, "created_at": "2026-01-02T00:00:00Z"}));
        note("a.json", json!({"schema": "fdai.restore-drill.v1", "server": "pg-drill01010304", "resource_group": "rg-a", "subscription_id": SUB, "created_at": "2026-01-01T00:00:00Z"}));
        note("c.json", json!({"schema": "fdai.restore-drill.v1", "server": "x", "resource_group": "--yes; rm", "subscription_id": SUB}));
        note("d.json", json!({"schema": "other", "resource_group": "rg-d", "subscription_id": SUB}));
        std::fs::write(dir.join("e.json"), "{").expect("write");
        let found: Vec<_> = leftovers_in(&dir).iter().map(|n| n["resource_group"].as_str().unwrap_or("").to_string()).collect();
        std::fs::remove_dir_all(&dir).expect("remove");
        assert_eq!(found, ["rg-a", "rg-b"]);
        assert!(leftovers_in(&dir).is_empty());
    }

    #[test]
    fn the_audit_log_does_not_call_a_drill_an_update() {
        assert_eq!(drill_action(false, false, "azure_direct_update_failed"), "azure_direct_update_failed");
        assert_eq!(drill_action(true, true, "azure_direct_update_dry_run"), "azure_restore_drill_planned");
        assert_eq!(drill_action(true, false, "azure_direct_update_dry_run"), "azure_restore_drill_succeeded");
        assert_eq!(drill_action(true, false, "azure_direct_update_aborted"), "azure_restore_drill_aborted");
        assert_eq!(drill_action(true, true, "azure_direct_update_failed"), "azure_restore_drill_failed");
    }

    /// Runs a script that needs a moment to delete its server after it was asked to stop.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_drill_may_finish_its_deletion() {
        let spawn = || {
            tokio::process::Command::new("bash")
                .args(["-c", "trap 'sleep 1; echo gone; exit 143' TERM; echo ready; while :; do sleep 0.1; done"])
                .stdout(Stdio::piped())
                .process_group(0)
                .kill_on_drop(true)
                .spawn()
                .expect("bash")
        };
        let mut child = spawn();
        let mut lines = tokio::io::AsyncBufReadExt::lines(tokio::io::BufReader::new(child.stdout.take().expect("stdout")));
        assert_eq!(lines.next_line().await.ok().flatten().as_deref(), Some("ready"));
        let deadline = tokio::time::sleep(Duration::from_secs(0));
        tokio::pin!(deadline);
        assert!(let_drill_delete(true, &child, deadline.as_mut()).await);
        assert!(!deadline.is_elapsed(), "the script gets new time");
        assert_eq!(lines.next_line().await.ok().flatten().as_deref(), Some("gone"));
        assert_eq!(child.wait().await.ok().and_then(|s| s.code()), Some(143));
        let other = spawn();
        assert!(!let_drill_delete(false, &other, deadline.as_mut()).await, "an update ends as before");
    }
}
