// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Cancel / abort / orphan-kill handling and Hub shutdown signal propagation for Bootstrap.
//!
//! - One shared stage-reset path for cancel, abort, restart hydration, and failures.
//! - Stopped runs report the in-flight stage, the planned Azure resources that stage was most
//!   likely touching, and wait-before-resume / rollback-plan guidance.
//! - Script process groups are terminated with `SIGTERM`, a 15 s grace, then `SIGKILL`, off the
//!   async runtime; Hub `SIGTERM`/`SIGINT` terminates every running group before exiting.

use super::*;
use crate::hub_bootstrap_exec::{
    persisted_child_still_running, spawn_terminate_group_detached,
    terminate_all_registered_groups_blocking, ChildProcessInfo, TERMINATE_GRACE_SECS,
};

/// Recommended wait before resuming after a stop (ARM operations may still be settling).
pub(super) const WAIT_BEFORE_RESUME_SECS: u64 = 60;

/// Marks the failed/blocked stage, resets every other `active` timing back to `pending`,
/// and clears any unverified (`started_at: None`) `"completed"` rows that sit after the
/// stopped/failed stage (e.g. legacy checkpoints saved before sequential resume tracking).
pub(super) fn reset_stage_timings_after_stop(
    timings: &mut [crate::hub_bootstrap_exec::BootstrapStageTiming],
    failed_stage: Option<&str>,
    failed_status: &str,
    now: &str,
) {
    let mut past_stopped_stage = false;
    for t in timings.iter_mut() {
        if failed_stage == Some(t.id.as_str()) {
            t.status = failed_status.to_string();
            if t.started_at.is_none() {
                t.started_at = Some(now.to_string());
            }
            t.finished_at = Some(now.to_string());
            past_stopped_stage = true;
        } else if t.status == "active" {
            t.status = String::from("pending");
            t.started_at = None;
            t.finished_at = None;
        } else if t.status == "failed" || t.status == "blocked" {
            past_stopped_stage = true;
        } else if past_stopped_stage && t.status == "completed" && t.started_at.is_none() {
            t.status = String::from("pending");
            t.finished_at = None;
        }
    }
}

/// Transitions a running execution into a stopped state (`status`, `error_code`) and returns the
/// in-flight stage id (if any). Shared by cancel, abort, and orphan kill.
pub(super) fn mark_execution_stopped(
    s: &mut BootstrapSessionState,
    status: &str,
    error_code: &str,
) -> Option<String> {
    let exec = s.execution.as_mut()?;
    if !matches!(exec.status.as_str(), "running" | "still_running") {
        return exec.failed_stage.clone();
    }
    let now = format_unix_rfc3339(now_unix_secs());
    let in_flight = exec.current_stage.clone();
    exec.status = status.to_string();
    exec.finished_at = Some(now.clone());
    exec.error_code = Some(error_code.to_string());
    let failed_st = resolve_failed_stage(
        &exec.install_target,
        exec.current_stage.as_deref(),
        &exec.completed_stages,
        &exec.skipped_stages,
        exec.resume_from_stage.as_deref(),
        &exec.log_tail,
    );
    reset_stage_timings_after_stop(&mut exec.stage_timings, failed_st.as_deref(), "blocked", &now);
    exec.current_stage = None;
    exec.failed_stage = failed_st.clone();
    in_flight.or(failed_st)
}

/// Heuristic stage -> planned resource mapping (what a stopped stage was likely creating).
#[must_use]
pub(super) fn stage_for_planned_resource(key: &str, category: &str) -> &'static str {
    let k = key.to_ascii_lowercase();
    if k == "resource_group" {
        "providers_rg"
    } else if k == "acr" || k.contains("acr") {
        "acr_images"
    } else if k.contains("uami") || k.contains("identity") || category == "identity" {
        "identities_rbac"
    } else if k.contains("pg_migrate") {
        "db_migrations"
    } else if k.starts_with("ca_") && k != "ca_postgres" {
        "workloads_verify"
    } else if k.contains("postgres") || k.contains("pg") || category == "db" {
        "database"
    } else {
        "runtime_infra"
    }
}

fn likely_resources_for_stage(s: &BootstrapSessionState, stage: &str) -> Vec<Value> {
    let Some(plan) = s.retained_plan.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<Value> = plan
        .planned_resources
        .iter()
        .filter(|r| stage_for_planned_resource(&r.key, &r.category) == stage)
        .map(|r| json!({"key": r.key, "name": r.name, "resource_type": r.resource_type}))
        .collect();
    if stage == "entra_app" {
        out.push(json!({"key": "entra_app", "name": "Entra ID app registration", "resource_type": "Microsoft.Graph/applications"}));
    }
    out
}

/// Operator-facing stop summary: in-flight stage, likely resources, termination + guidance.
pub(super) fn stop_summary_json(s: &BootstrapSessionState, in_flight: Option<&str>, reason: &str) -> Value {
    let install_target = s
        .execution
        .as_ref()
        .map(|e| e.install_target.clone())
        .unwrap_or_else(|| s.install_target.clone());
    let title = in_flight
        .and_then(|st| find_deploy_stage(&install_target, st))
        .map(|m| (m.title, m.title_ko));
    let likely = in_flight
        .map(|st| likely_resources_for_stage(s, st))
        .unwrap_or_default();
    let rg = s.retained_plan.as_ref().map(|p| p.resource_group.clone()).unwrap_or_default();
    json!({
        "reason": reason,
        "in_flight_stage": in_flight,
        "in_flight_stage_title": title.map(|t| t.0),
        "in_flight_stage_title_ko": title.map(|t| t.1),
        "likely_resources": likely,
        "resource_group": rg,
        "termination": {
            "signal": "SIGTERM",
            "grace_secs": TERMINATE_GRACE_SECS,
            "then": "SIGKILL",
            "non_blocking": true,
        },
        "wait_before_resume_secs": WAIT_BEFORE_RESUME_SECS,
        "rollback_plan_url": "/setup/api/rollback-plan",
        "guidance": format!(
            "The deploy script was sent SIGTERM ({TERMINATE_GRACE_SECS}s grace, then SIGKILL). Azure operations already submitted{} may still be completing in resource group '{rg}'. Wait about {WAIT_BEFORE_RESUME_SECS}s and check the resource group Deployments / Activity log before Resume; review the rollback plan before deleting partially created resources.",
            in_flight.map(|st| format!(" during stage '{st}'")).unwrap_or_default()
        ),
        "guidance_ko": format!(
            "배포 스크립트에 SIGTERM을 보냈습니다({TERMINATE_GRACE_SECS}초 유예 후 SIGKILL). 이미 제출된 Azure 작업{}이 리소스 그룹 '{rg}'에서 계속 진행 중일 수 있습니다. 약 {WAIT_BEFORE_RESUME_SECS}초 기다린 뒤 리소스 그룹의 배포/활동 로그를 확인하고 '작업 재개'하세요. 일부만 생성된 리소스를 삭제하기 전에 롤백 계획을 검토하세요.",
            in_flight.map(|st| format!("(단계 '{st}')")).unwrap_or_default()
        ),
    })
}

/// Persisted child of a previous Hub process that is still alive (restart orphan).
pub(super) fn live_orphan_child(s: &BootstrapSessionState) -> Option<ChildProcessInfo> {
    let exec = s.execution.as_ref()?;
    if exec.status != "still_running" {
        return None;
    }
    let info = exec.child_process.clone()?;
    persisted_child_still_running(&info).then_some(info)
}

/// Clears a `still_running` marker whose orphan has exited meanwhile.
pub(super) fn settle_finished_orphan(s: &mut BootstrapSessionState) {
    if s.execution.as_ref().is_some_and(|e| e.status == "still_running") && live_orphan_child(s).is_none() {
        if let Some(ref mut exec) = s.execution {
            exec.status = String::from("interrupted");
            exec.error_code = Some(String::from("hub_restarted_during_execution"));
        }
        s.error_code = Some(String::from("hub_restarted_during_execution"));
        s.message = String::from(
            "The deployment script left running by the previous Lifecycle Hub instance has exited. Resume from the retained stage checkpoint below.",
        );
    }
}

/// JSON 409 body when a restart orphan blocks Resume / Reset.
pub(super) fn orphan_running_error(info: &ChildProcessInfo) -> Value {
    json!({
        "error": "deployment_process_still_running",
        "pgid": info.pgid,
        "started_at": info.started_at,
        "actions": ["kill_orphan"],
        "message": format!(
            "A deploy script (process group {}) started by a previous Lifecycle Hub instance is still running. Wait for it to finish, or stop it with action 'kill_orphan' (SIGTERM, {TERMINATE_GRACE_SECS}s grace, SIGKILL) before resuming.",
            info.pgid
        ),
        "message_ko": format!(
            "이전 Lifecycle Hub 인스턴스가 시작한 배포 스크립트(프로세스 그룹 {})가 아직 실행 중입니다. 완료될 때까지 기다리거나 'kill_orphan' 작업(SIGTERM, {TERMINATE_GRACE_SECS}초 유예, SIGKILL)으로 중지한 뒤 재개하세요.",
            info.pgid
        ),
    })
}

/// `kill_orphan`: terminates a restart orphan (non-blocking) and marks the run interrupted.
pub(super) fn handle_kill_orphan_action(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
) -> (Response, resume::CheckpointIoOp) {
    if let Some(holder) = ctx.checkpoint_path.as_deref().and_then(lease::foreign_live_lease) {
        return (
            json_resp(StatusCode::CONFLICT, &lease::busy_error_json(&holder)),
            resume::CheckpointIoOp::None,
        );
    }
    let Some(info) = live_orphan_child(&guard) else {
        settle_finished_orphan(&mut guard);
        return (
            json_resp(StatusCode::CONFLICT, &json!({"error": "no_orphan_process_running"})),
            resume::CheckpointIoOp::None,
        );
    };
    spawn_terminate_group_detached(info.pgid, std::time::Duration::from_secs(TERMINATE_GRACE_SECS));
    guard.bump_generation();
    let in_flight = mark_execution_stopped(&mut guard, "interrupted", "orphan_process_terminated");
    guard.phase = String::from("interrupted");
    guard.error_code = Some(String::from("orphan_process_terminated"));
    guard.message = format!(
        "Stopping the orphaned deploy script (process group {}). Wait about {WAIT_BEFORE_RESUME_SECS}s, then Resume.",
        info.pgid
    );
    let msg = guard.message.clone();
    guard.push_log("warn", "kill_orphan", &msg);
    record_bootstrap_audit(&ctx.hub, "bootstrap_orphan_terminated", &info.pgid.to_string());
    let summary = stop_summary_json(&guard, in_flight.as_deref(), "orphan_process_terminated");
    let snap = checkpoint::snapshot_for_persist(&guard, ctx.checkpoint_path.as_deref());
    let mut payload = render_status_payload(&guard, &ctx.hub);
    payload["stop_summary"] = summary;
    (json_resp(StatusCode::OK, &payload), resume::CheckpointIoOp::Persist(snap.map(Box::new)))
}

/// Installs a one-time `SIGTERM`/`SIGINT` handler that terminates every running deploy script
/// group (`SIGTERM`, grace, `SIGKILL`) and removes private temp dirs before exiting.
pub(super) fn install_shutdown_signal_handler() {
    static INSTALLED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if cfg!(test) || std::env::var("FDAI_BOOTSTRAP_DISABLE_SIGNAL_HANDLER").ok().as_deref() == Some("1") {
        return;
    }
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    INSTALLED.get_or_init(|| {
        #[cfg(unix)]
        handle.spawn(async {
            use tokio::signal::unix::{signal, SignalKind};
            let (Ok(mut term), Ok(mut int)) =
                (signal(SignalKind::terminate()), signal(SignalKind::interrupt()))
            else {
                return;
            };
            let code = tokio::select! {
                _ = term.recv() => 143,
                _ = int.recv() => 130,
            };
            let groups = crate::hub_bootstrap_exec::registered_process_groups();
            if !groups.is_empty() {
                eprintln!(
                    "fdai-hub: shutting down; terminating {} running deploy script group(s) (SIGTERM, {TERMINATE_GRACE_SECS}s grace, SIGKILL).",
                    groups.len()
                );
            }
            let _ = tokio::task::spawn_blocking(|| {
                terminate_all_registered_groups_blocking(std::time::Duration::from_secs(
                    TERMINATE_GRACE_SECS,
                ));
                crate::hub_bootstrap_assets::cleanup_private_bootstrap_base_dir();
            })
            .await;
            std::process::exit(code);
        });
        #[cfg(not(unix))]
        let _ = handle;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_marks_stage_blocked_resets_active_and_summarizes_likely_resources() {
        let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
        let mut timings = init_stage_timings("console", &[String::from("providers_rg")]);
        for t in &mut timings {
            if t.id == "acr_images" || t.id == "database" {
                t.status = String::from("active");
            }
        }
        s.retained_plan = Some(resume::RetainedExecutionPlan {
            resource_group: String::from("rg-fdai"),
            planned_resources: vec![PlannedResourceName {
                key: String::from("acr"),
                category: String::from("alphanumeric"),
                resource_type: String::from("Microsoft.ContainerRegistry/registries"),
                label: String::new(),
                label_ko: String::new(),
                name: String::from("acrfdai"),
                source: String::from("caf"),
                max_len: 50,
                global_unique: true,
                valid: true,
                error: None,
            }],
            ..Default::default()
        });
        s.execution = Some(BootstrapExecutionRecord {
            job_id: String::from("job-1"),
            request_id: String::new(),
            review_id: String::new(),
            status: String::from("running"),
            dry_run: false,
            install_target: String::from("console"),
            runtime_platform: String::from("container-apps"),
            database_placement: String::from("postgres-aca"),
            region: String::from("koreacentral"),
            resource_group: None,
            started_at: String::new(),
            finished_at: None,
            exit_code: None,
            command_preview: String::new(),
            console_url: None,
            error_code: None,
            log_tail: String::new(),
            current_stage: Some(String::from("acr_images")),
            completed_stages: vec![String::from("providers_rg")],
            skipped_stages: Vec::new(),
            repaired_stages: Vec::new(),
            failed_stage: None,
            resume_from_stage: None,
            stage_timings: timings,
            job_kind: String::new(),
            child_process: None,
            notes: Vec::new(),
        });
        let in_flight = mark_execution_stopped(&mut s, "cancelled", "operator_cancelled");
        assert_eq!(in_flight.as_deref(), Some("acr_images"));
        let exec = s.execution.as_ref().unwrap();
        assert_eq!(exec.status, "cancelled");
        assert_eq!(exec.failed_stage.as_deref(), Some("acr_images"));
        assert!(exec.stage_timings.iter().all(|t| t.status != "active"));
        assert_eq!(
            exec.stage_timings.iter().find(|t| t.id == "acr_images").map(|t| t.status.as_str()),
            Some("blocked")
        );
        let summary = stop_summary_json(&s, in_flight.as_deref(), "operator_cancelled");
        assert_eq!(summary["in_flight_stage"], "acr_images");
        assert_eq!(summary["likely_resources"][0]["name"], "acrfdai");
        assert_eq!(summary["termination"]["grace_secs"], TERMINATE_GRACE_SECS);
        assert_eq!(summary["rollback_plan_url"], "/setup/api/rollback-plan");
        assert!(summary["guidance"].as_str().unwrap().contains("rg-fdai"));
        assert_eq!(stage_for_planned_resource("ca_console", "aca"), "workloads_verify");
        assert_eq!(stage_for_planned_resource("caj_pg_migrate", "aca"), "db_migrations");
        assert_eq!(stage_for_planned_resource("vnet", "network"), "runtime_infra");
    }

    #[test]
    fn stop_backfills_failed_started_at_and_clears_unverified_completed_stages_below_it() {
        let mut timings = init_stage_timings(
            "console",
            &[
                String::from("providers_rg"),
                String::from("identities_rbac"),
                String::from("database"),
            ],
        );
        // providers_rg has verified timestamps; identities_rbac & database are legacy unverified completed rows.
        timings[0].started_at = Some(String::from("2026-12-24T06:00:00Z"));
        timings[0].finished_at = Some(String::from("2026-12-24T06:00:05Z"));

        reset_stage_timings_after_stop(&mut timings, Some("acr_images"), "failed", "2026-12-24T06:01:00Z");

        assert_eq!(timings[0].status, "completed");
        assert_eq!(timings[1].id, "acr_images");
        assert_eq!(timings[1].status, "failed");
        assert_eq!(timings[1].started_at.as_deref(), Some("2026-12-24T06:01:00Z"));
        assert_eq!(timings[1].finished_at.as_deref(), Some("2026-12-24T06:01:00Z"));
        assert_eq!(timings[2].status, "pending", "unverified completed row below failed stage must reset");
        assert_eq!(timings[3].status, "pending", "unverified completed row below failed stage must reset");
    }
}
