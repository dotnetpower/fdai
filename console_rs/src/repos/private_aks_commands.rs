//! Runs the commands of the observer installation, and guards those that change Azure.
//!
//! The Console runs this installation itself, with its own Azure sign-in. It does not go through
//! Thor and the isolated executor, so the rules that they apply must hold here as well: an operator
//! can stop it, and no change starts before its record is stored.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use fdai_agents::promotion::{stopped, KILL_SWITCH_KEY, RUNTIME_POLICY_KEY};
use serde_json::{json, Value};
use tokio::process::Command;
use tokio::time::timeout;

use super::private_aks_executor::{PrivateAksJobSpec, EXECUTOR_IDENTITY};
use crate::db::{cell_str, DbHandle};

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

/// Why nothing may change now, or `None`. Thor and the isolated executor read the same two values.
/// When they cannot be read, nothing changes.
pub(super) async fn withheld(db: &DbHandle) -> Result<Option<&'static str>, String> {
    let rows = db
        .query_readonly(&format!(
            "SELECT key, value::text FROM state_kv \
             WHERE key IN ('{KILL_SWITCH_KEY}', '{RUNTIME_POLICY_KEY}')"
        ))
        .await?
        .rows;
    let value = |key: &str| {
        let row = rows.iter().find(|row| cell_str(row, 0) == key);
        row.map(|row| serde_json::from_str::<Value>(&cell_str(row, 1)).map_err(|e| e.to_string()))
            .transpose()
    };
    Ok(stopped(value(KILL_SWITCH_KEY)?.as_ref(), value(RUNTIME_POLICY_KEY)?.as_ref()))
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
    if let Some(reason) = withheld(db)
        .await
        .map_err(|e| format!("'{change}' was not started: the emergency stop is not readable ({e})."))?
    {
        return Err(format!("'{change}' was not started: an operator stopped all changes ({reason})."));
    }
    let id = format!("{}:{change}:{}", spec.approval_id, fdai_contracts::digest::now_unix_ms());
    let mut record = json!({
        "schema": "fdai.console-direct-change.v1",
        "change": change,
        "state": "started",
        "command": std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>(),
        "approval_id": spec.approval_id,
        "approved_by": spec.approved_by,
        "approval_reason": spec.approval_reason,
        "plan_digest": spec.plan.plan_digest,
        "cluster_ref": spec.cluster_ref,
        "subscription_id": spec.subscription_id,
        "executor_id": EXECUTOR_IDENTITY,
        "through_isolated_executor": false,
        "started_unix_s": fdai_contracts::digest::now_unix_secs(),
    });
    store(db, &id, "aks_observer.change.start", &record)
        .await
        .map_err(|e| format!("'{change}' was not started: its record could not be stored ({e})."))?;

    let outcome = run_cmd(program, args, cwd, limit).await;
    record["state"] = json!(match &outcome {
        Ok(done) if done.timed_out => "outcome_unknown",
        Ok(done) if done.exit_code == 0 => "command_succeeded",
        Ok(_) => "command_failed",
        Err(_) => "command_not_started",
    });
    record["exit_code"] = json!(outcome.as_ref().ok().map(|done| done.exit_code));
    record["ended_unix_s"] = json!(fdai_contracts::digest::now_unix_secs());
    if let Err(e) = store(db, &id, "aks_observer.change.end", &record).await {
        eprintln!("could not store the end of the observer change {id}: {e}");
    }
    outcome
}

async fn store(db: &DbHandle, id: &str, action: &str, record: &Value) -> Result<(), String> {
    let key = format!("aks-observer-change:v1:{id}");
    db.execute_audited_kv_mutation(&key, &record.to_string(), EXECUTOR_IDENTITY, action, id)
        .await
        .map(|_| ())
}

#[cfg(test)]
#[path = "private_aks_commands_tests.rs"]
mod tests;
