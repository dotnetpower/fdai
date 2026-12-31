// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Progress of an Azure update: when each stage ran, and what happened to each application.
//!
//! `update-console-azure.sh` announces its stages with `FDAI_STAGE_START=` and `FDAI_STAGE_DONE=`.
//! The page draws its steps, times, and diagram from the result.

use crate::hub_azure_update::AzureDirectUpdateJob;
use serde::{Deserialize, Serialize};

const MAX_STAGES: usize = 32;
const MAX_ROLLOUTS: usize = 64;

/// One stage of the update script.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureUpdateStage {
    /// `inspect`, `release`, `plan`, `images`, `database`, `rollout`, `settings` or `verify`. A restore drill has
    /// `restore`, `read` and `delete`.
    pub id: String,
    /// `running`, `done`, `skipped` or `failed`.
    pub state: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

/// What happened to one application or job while the new version was rolled out.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureUpdateRollout {
    pub component: String,
    pub workload: String,
    /// `rolling`, `done`, `failed`, `restoring`, `restored` or `restore_failed`.
    pub state: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

/// Stage id and number that the page and the API used before the script announced its stages.
fn legacy_stage(id: &str) -> Option<(&'static str, usize)> {
    Some(match id {
        "inspect" => ("discover", 1),
        "release" => ("resolve", 2),
        "plan" | "network" => ("plan", 3),
        "images" => ("import", 4),
        "database" => ("migrate", 5),
        "rollout" => ("rollout", 6),
        "settings" => ("auth_repair", 6),
        "restore" => ("restore", 5),
        "read" => ("read", 6),
        "verify" => ("verify", 7),
        "delete" => ("delete", 7),
        _ => return None,
    })
}

/// Reads a `FDAI_STAGE_*` line. Other lines change nothing.
pub fn apply_stage_line(job: &mut AzureDirectUpdateJob, line: &str, now: &str) {
    let line = line.trim();
    if let Some(id) = line.strip_prefix("FDAI_STAGE_START=").map(str::trim) {
        close_running_stage(job, "done", now);
        let Some((stage, index)) = legacy_stage(id) else { return };
        if job.stage_log.len() < MAX_STAGES {
            job.stage_log.push(AzureUpdateStage {
                id: id.to_string(),
                state: String::from("running"),
                started_at: now.to_string(),
                finished_at: None,
            });
        }
        job.stage = stage.to_string();
        job.stage_index = index;
    } else if let Some(id) = line.strip_prefix("FDAI_STAGE_DONE=").map(str::trim) {
        if job.stage_log.last().is_some_and(|s| s.id == id) {
            close_running_stage(job, "done", now);
        }
    }
}

fn close_running_stage(job: &mut AzureDirectUpdateJob, state: &str, now: &str) {
    if let Some(stage) = job.stage_log.last_mut().filter(|s| s.state == "running") {
        stage.state = state.to_string();
        stage.finished_at = Some(now.to_string());
    }
}

/// `"<component> (<workload>)<rest>"` after `prefix`.
fn named_workload<'a>(text: &'a str, prefix: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let (component, rest) = text.strip_prefix(prefix)?.split_once(" (")?;
    let (workload, rest) = rest.split_once(')')?;
    (!component.contains(' ') && !workload.is_empty()).then_some((component, workload, rest))
}

fn set_rollout(job: &mut AzureDirectUpdateJob, component: &str, workload: &str, state: &str, now: &str) {
    let finished = (!matches!(state, "rolling" | "restoring")).then(|| now.to_string());
    if let Some(row) = job.rollouts.iter_mut().find(|r| r.component == component && r.workload == workload) {
        row.state = state.to_string();
        row.finished_at = finished;
    } else if job.rollouts.len() < MAX_ROLLOUTS {
        job.rollouts.push(AzureUpdateRollout {
            component: component.to_string(),
            workload: workload.to_string(),
            state: state.to_string(),
            started_at: now.to_string(),
            finished_at: finished,
        });
    }
}

fn end_restoring(job: &mut AzureDirectUpdateJob, state: &str, now: &str) {
    for row in job.rollouts.iter_mut().filter(|r| r.state == "restoring") {
        row.state = state.to_string();
        row.finished_at = Some(now.to_string());
    }
}

/// Keeps which Azure services the plan changes. The log of a long run no longer holds the lines of its plan.
fn note_planned_service(job: &mut AzureDirectUpdateJob, line: &str) {
    let Some((label, status)) = line.split_once(':') else { return };
    let service = match label.trim() {
        "Mail Logic App" => "mail",
        "AI model" => "ai",
        _ => return,
    };
    if status.trim_start().starts_with("WILL BE ") && !job.planned_services.iter().any(|known| known == service) {
        job.planned_services.push(service.to_string());
    }
}

/// Reads a line for a person that tells what happened to one application, or that the database stays as it is.
pub fn apply_rollout_line(job: &mut AzureDirectUpdateJob, line: &str, now: &str) {
    let line = line.trim();
    let text = line.strip_prefix("[update-console-azure] ").unwrap_or(line);
    note_planned_service(job, line);
    if text.starts_with("Skipping DB migrations") && job.stage_log.last().is_some_and(|s| s.id == "database") {
        close_running_stage(job, "skipped", now);
    } else if let Some((component, workload, _)) = named_workload(text, "Rolling out ") {
        set_rollout(job, component, workload, "rolling", now);
    } else if let Some((component, workload, _)) =
        named_workload(text, "Verified ").filter(|(_, _, rest)| rest.starts_with(" on "))
    {
        set_rollout(job, component, workload, "done", now);
    } else if let Some((component, workload, _)) = named_workload(text, "ROLLBACK: ") {
        set_rollout(job, component, workload, "restoring", now);
    } else if text.starts_with("ROLLBACK completed and verified") {
        end_restoring(job, "restored", now);
    } else if let Some(failed) = text.strip_prefix("ERROR: ROLLBACK verification failed for: ") {
        // The line names the applications that did not come back; the others run the earlier version again.
        for row in job.rollouts.iter_mut().filter(|r| r.state == "restoring") {
            let named = failed.split(' ').any(|name| name == format!("{}({})", row.component, row.workload));
            row.state = String::from(if named { "restore_failed" } else { "restored" });
            row.finished_at = Some(now.to_string());
        }
    }
}

/// Closes what still runs when the script has ended.
pub fn finish_progress(job: &mut AzureDirectUpdateJob, succeeded: bool, now: &str) {
    close_running_stage(job, if succeeded { "done" } else { "failed" }, now);
    if succeeded {
        return;
    }
    end_restoring(job, "restore_failed", now);
    for row in job.rollouts.iter_mut().filter(|r| r.state == "rolling") {
        row.state = String::from("failed");
        row.finished_at = Some(now.to_string());
    }
}

/// What a failed run means, from the exit codes of `update-console-azure.sh`.
#[must_use]
pub fn update_failure_code(exit_code: i32, rolled_back: bool) -> &'static str {
    match exit_code {
        3 => "update_guard_blocked",
        4 => "update_rollback_failed",
        _ if rolled_back => "update_rolled_back",
        _ => "update_failed",
    }
}

/// A database change that is stopped halfway can leave a schema that neither version understands.
#[must_use]
pub fn is_changing_database(job: &AzureDirectUpdateJob) -> bool {
    job.phase == "running"
        && !job.dry_run
        && match job.stage_log.last() {
            Some(stage) => stage.id == "database" && stage.state == "running",
            None => job.stage == "migrate",
        }
}

/// Workloads that a release can replace, as `update-console-azure.sh --only` names them.
const PLAN_COMPONENTS: [&str; 7] = [
    "core-control-plane",
    "operator-service",
    "console-v1",
    "isolated-executor",
    "document-ingestion-api",
    "document-processing-worker",
    "lifecycle-agent",
];

pub(crate) fn extract_image_tag(image: &str) -> Option<String> {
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

pub(crate) fn extract_image_digest(image: &str) -> Option<String> {
    let (_, rest) = image.split_once("@sha256:")?;
    let hex = rest.trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("sha256:{}", hex.to_ascii_lowercase()))
    } else {
        None
    }
}

pub(crate) fn looks_like_semver(raw: &str) -> Option<String> {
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

pub(crate) fn classify_component_from_app(name: &str, image: &str) -> Option<&'static str> {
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

/// Heading of one row of the plan: `<component> [<status>]`.
pub(crate) fn plan_row(line: &str) -> Option<(&str, &str)> {
    let (component, rest) = line.split_once(" [")?;
    let component = component.trim();
    PLAN_COMPONENTS
        .contains(&component)
        .then(|| rest.strip_suffix(']').map(|status| (component, status)))
        .flatten()
}

#[cfg(test)]
#[path = "hub_azure_update_progress_tests.rs"]
mod tests;
