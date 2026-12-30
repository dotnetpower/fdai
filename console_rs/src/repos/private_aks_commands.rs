// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the commands of the observer installation, and guards those that change Azure.
//!
//! The Console runs this installation itself, with its own Azure sign-in. It does not go through
//! Thor and the isolated executor, so the rules that they apply must hold here as well: an operator
//! can stop it, and no change starts before its record is stored.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::process::Command;
use tokio::time::timeout;

use super::direct_change::StartedChange;
use super::private_aks_executor::{PrivateAksJobSpec, EXECUTOR_IDENTITY};
use crate::db::DbHandle;

pub(super) struct CmdOutcome {
    pub(super) exit_code: i32,
    pub(super) stdout: String,
    pub(super) stderr: String,
    pub(super) timed_out: bool,
    pub(super) duration_ms: u64,
}

/// Runs a command that only reads, or that changes nothing outside the bundle.
pub(super) async fn run_cmd(
    program: &str,
    args: &[&str],
    cwd: Option<&PathBuf>,
    limit: Duration,
) -> Result<CmdOutcome, String> {
    let start = Instant::now();
    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.env("AZURE_CORE_NO_COLOR", "true");
    cmd.env("TF_IN_AUTOMATION", "1");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.kill_on_drop(true);

    match timeout(limit, cmd.output()).await {
        Ok(Ok(output)) => {
            let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            Ok(CmdOutcome {
                exit_code: output.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                timed_out: false,
                duration_ms,
            })
        }
        Ok(Err(err)) => Err(format!("Failed to execute '{program}': {err}")),
        Err(_) => {
            let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            Ok(CmdOutcome {
                exit_code: -1,
                stdout: String::new(),
                stderr: format!("'{program}' timed out after {}s.", limit.as_secs()),
                timed_out: true,
                duration_ms,
            })
        }
    }
}

/// Runs a command that changes Azure or the cluster, if that is allowed now and its record is stored.
///
/// The record says before the command starts what will happen and who approved it, and after it how
/// it ended. A start without an end means that nobody knows the result.
pub(super) async fn run_change(
    (db, spec, change): (&DbHandle, &PrivateAksJobSpec, &str),
    program: &str,
    args: &[&str],
    cwd: Option<&PathBuf>,
    limit: Duration,
) -> Result<CmdOutcome, String> {
    if !spec.apply_changes {
        return Err(format!("'{change}' was not started: this run may not change anything."));
    }
    let about = json!({
        "command": std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>(),
        "approval_id": spec.approval_id,
        "approved_by": spec.approved_by,
        "approval_reason": spec.approval_reason,
        "plan_digest": spec.plan.plan_digest,
        "cluster_ref": spec.cluster_ref,
        "subscription_id": spec.subscription_id,
        "target_arm_id": format!(
            "/subscriptions/{}/resourceGroups/{}/providers/Microsoft.ContainerService/managedClusters/{}",
            spec.subscription_id, spec.resource_group, spec.cluster_name
        ),
    });
    let kind = ("aks-observer-change", EXECUTOR_IDENTITY);
    let started = StartedChange::start(db, kind, (&spec.approval_id, change), about).await?;
    let outcome = run_cmd(program, args, cwd, limit).await;
    let state = match &outcome {
        Ok(done) if done.timed_out => "outcome_unknown",
        Ok(done) if done.exit_code == 0 => "command_succeeded",
        Ok(_) => "command_failed",
        Err(_) => "command_not_started",
    };
    let exit_code = outcome.as_ref().ok().map(|done| done.exit_code);
    started.end(db, state, json!({ "exit_code": exit_code })).await;
    outcome
}

#[cfg(test)]
#[path = "private_aks_commands_tests.rs"]
mod tests;
