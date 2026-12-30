// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Background deploy job runner and result finalization for Bootstrap executions.
//!
//! The final result is applied field-by-field to the *live* session under a single write lock
//! (never `*guard = stale_clone`), so concurrent session changes made while the deploy ran
//! (accounts refresh, permission probe, log sequence, Entra sync) are preserved.

use super::*;
use crate::hub_bootstrap_exec::{
    detect_deploy_completion, run_exec_spec_observed, DeployCompletion, ExecCommandSpec,
    ExecTimeouts, FailureClassification,
};

/// Everything the background job needs (moved into the spawned task).
pub(super) struct JobInputs {
    pub job_id: String,
    pub task_id: u64,
    pub plan: resume::RetainedExecutionPlan,
    pub spec: ExecCommandSpec,
    pub serial: Option<String>,
    pub cached_policy: Option<crate::hub_bootstrap_policy_inspector::ReadOnlyPolicyInspection>,
    pub skip_live_az_probe: bool,
    pub stencil_guard: Option<crate::hub_bootstrap_exec::EphemeralFileGuard>,
    pub lease: Option<lease::LeaseGuard>,
}

/// Outcome of the script run plus dry-run policy checks.
pub(super) struct JobOutcome {
    pub code: i32,
    pub log_tail: String,
    pub err_code: Option<String>,
    pub completion: Option<DeployCompletion>,
    pub dry_run_policy_conflict: Option<FailureClassification>,
    pub notes: Vec<String>,
}

pub(super) enum PostCheckpointOp {
    None,
    Clear,
    Persist(Option<Box<(checkpoint::PersistedBootstrapCheckpoint, std::path::PathBuf)>>),
}

pub(super) async fn sync_live_identity(ctx: &Arc<BootstrapContext>) {
    let live_accounts = probe_active_azure_accounts().await;
    let Some(first) = live_accounts.first() else {
        return;
    };
    let subscriptions = accounts::list_subscriptions(&live_accounts).await;
    sync_hub_entra_from_account(&ctx.hub, first);
    let live_user = first.get("user").and_then(Value::as_str).unwrap_or("unknown").to_string();
    if let Ok(mut s) = ctx.session.write() {
        let prev_id = s.accounts.first().and_then(account_identity_key);
        let new_id = account_identity_key(first);
        if let (Some(pu), Some(nu)) = (prev_id.as_deref(), new_id.as_deref()) {
            if !pu.eq_ignore_ascii_case(nu) {
                s.push_log(
                    "warn",
                    "execute",
                    &format!("Active Azure CLI identity is '{nu}' (previously displayed '{pu}'); synced session to active CLI identity."),
                );
                s.permissions_probe = None;
            }
        }
        accounts::apply_accounts(&mut s, live_accounts, subscriptions);
        let target = s.target_subscription().0.unwrap_or_else(|| String::from("unknown"));
        s.push_log(
            "info",
            "execute",
            &format!("Active Azure CLI identity: {live_user} (target subscription={target})."),
        );
    }
}

async fn run_dry_run_policy_checks(
    ctx: &Arc<BootstrapContext>,
    plan: &resume::RetainedExecutionPlan,
    cached: Option<crate::hub_bootstrap_policy_inspector::ReadOnlyPolicyInspection>,
    skip_live: bool,
    notes: &mut Vec<String>,
) -> Option<FailureClassification> {
    use crate::hub_bootstrap_policy_inspector as pi;
    // A policy can change between two dry runs, so the earlier result is only the fallback.
    let mut effective_pol = cached;
    if !skip_live {
        if let Some(ref sub) = plan.subscription_id {
            let probed = pi::probe_readonly_policy_assignments(sub, Some(&plan.resource_group)).await;
            if probed.status == "measured" {
                if let Ok(mut s) = ctx.session.write() {
                    if let Some(ref mut pr) = s.permissions_probe {
                        pr.policy_inspection = Some(probed.clone());
                    }
                }
            }
            if probed.status == "measured" || effective_pol.as_ref().is_none_or(|p| p.status != "measured") {
                effective_pol = Some(probed);
            }
        }
    }
    match effective_pol.as_ref() {
        Some(p) if p.status != "measured" => notes.push(format!(
            "policy_inspection: not_measured ({})",
            p.error.as_deref().unwrap_or("unknown")
        )),
        Some(p) if p.truncated => notes.push(format!(
            "policy_inspection: truncated ({} of {} assignments evaluated)",
            p.total_assignments_scanned, p.total_assignments_listed
        )),
        _ => {}
    }
    let mut conflict = effective_pol.as_ref().filter(|p| p.status == "measured").and_then(|pol| {
        pi::evaluate_plan_against_policy(
            &plan.region,
            &plan.deployment_mode,
            &plan.install_target,
            &plan.network_access_mode,
            &plan.resource_tags,
            pol,
        )
    });
    if conflict.is_none() && !skip_live {
        if let Some(ref sub) = plan.subscription_id {
            let layer = if plan.install_target == "lifecycle-hub" { "ops-bootstrap" } else { "control-plane" };
            let base_tags = crate::hub_bootstrap_tags::fdai_base_tags(&plan.deployment_mode, &plan.region, layer);
            let effective_tags = crate::hub_bootstrap_tags::merge_fdai_base_tags(&base_tags, Some(&plan.resource_tags))
                .unwrap_or_else(|_| plan.resource_tags.clone());
            match pi::validate_rg_arm_policy_readonly_outcome(sub, &plan.resource_group, &plan.region, &effective_tags).await {
                pi::ArmPolicyValidation::Conflict(diag) => conflict = Some(*diag),
                pi::ArmPolicyValidation::NotMeasured(reason) => {
                    notes.push(format!("arm_policy_validation: not_measured ({reason})"));
                }
                pi::ArmPolicyValidation::Passed => {}
            }
        }
    }
    conflict
}

/// Runs the deploy script, then finalizes the session in place under one write lock.
pub(super) async fn run_execution_job(ctx: Arc<BootstrapContext>, inp: JobInputs) {
    let JobInputs { job_id, task_id, plan, spec, serial, cached_policy, skip_live_az_probe, stencil_guard, lease } = inp;
    if !spec.dry_run && !skip_live_az_probe {
        sync_live_identity(&ctx).await;
    }
    let ctx_stage = Arc::clone(&ctx);
    let ctx_spawn = Arc::clone(&ctx);
    let job_stage = job_id.clone();
    let job_spawn = job_id.clone();
    let command = ctx.session.read().ok().and_then(|s| s.execution.as_ref().map(|e| e.command_preview.clone())).unwrap_or_default();
    let kind = if spec.dry_run { "dry run" } else { "installation" };
    let run_log = run_log::RunLog::create(ctx.checkpoint_path.as_deref(), kind, &job_id, &plan, &command, serial.clone());
    let on_line = run_log::recording(run_log.clone(), live_log::script_line_observer(&ctx, &job_id, serial.clone()));
    let mut notes = Vec::new();
    // A dry run reads the policies while the script asks Azure about the plan.
    let early_policy = async {
        if spec.dry_run { Some(run_dry_run_policy_checks(&ctx, &plan, cached_policy.clone(), skip_live_az_probe, &mut notes).await) } else { None }
    };
    let run = run_exec_spec_observed(
        &spec,
        ExecTimeouts::from_env(),
        serial,
        move |event| {
            let snap = if let Ok(mut s) = ctx_stage.session.write() {
                resume::apply_stage_progress_event(&mut s, &job_stage, event);
                checkpoint::snapshot_for_persist(&s, ctx_stage.checkpoint_path.as_deref())
            } else {
                None
            };
            checkpoint::spawn_persist_checkpoint(snap, Arc::clone(&ctx_stage.checkpoint_io_lock));
        },
        move |info| {
            let snap = if let Ok(mut s) = ctx_spawn.session.write() {
                match s.execution.as_mut() {
                    Some(exec) if exec.job_id == job_spawn => {
                        exec.child_process = Some(info);
                        checkpoint::snapshot_for_persist(&s, ctx_spawn.checkpoint_path.as_deref())
                    }
                    _ => None,
                }
            } else {
                None
            };
            checkpoint::spawn_persist_checkpoint(snap, Arc::clone(&ctx_spawn.checkpoint_io_lock));
        },
        Some(on_line),
    );
    let ((code, log_tail, err_code), early_policy) = tokio::join!(run, early_policy);
    drop(stencil_guard);
    let mut log_tail = log_tail;
    // A refused policy gets the detailed read too: it names the missing tags and the allowed regions.
    let policy_refused = code != 0
        && crate::hub_bootstrap_egress::parse_plan_checks(&log_tail).iter().any(|c| c.id == "policy" && c.status == "fail");
    let dry_run_policy_conflict = if (spec.dry_run && code == 0) || policy_refused {
        let conflict = match early_policy {
            Some(conflict) => conflict,
            None => run_dry_run_policy_checks(&ctx, &plan, cached_policy, skip_live_az_probe, &mut notes).await,
        };
        if let Some(ref diag) = conflict {
            if !log_tail.is_empty() && !log_tail.ends_with('\n') {
                log_tail.push('\n');
            }
            log_tail.push_str("[dry-run-policy-check] ");
            log_tail.push_str(&diag.remediation);
            if let Some(ref det) = diag.error_detail {
                log_tail.push('\n');
                log_tail.push_str(det);
            }
        }
        conflict
    } else {
        notes.clear();
        None
    };
    let outcome = JobOutcome {
        code,
        completion: detect_deploy_completion(&log_tail),
        log_tail,
        err_code,
        dry_run_policy_conflict,
        notes,
    };
    // Compute the result on a snapshot, persist it, then merge only result-owned fields into the
    // live session under one write lock (concurrent accounts/probe/log changes are preserved and
    // the checkpoint on disk is never older than what the UI observes).
    let staged = ctx.session.read().ok().and_then(|live| {
        live.execution
            .as_ref()
            .is_some_and(|e| e.job_id == job_id && e.status == "running")
            .then(|| (live.clone(), live.log_seq))
    });
    if let Some((mut next, base_log_seq)) = staged {
        let post = apply_job_outcome(&mut next, &ctx, &plan, spec.dry_run, &job_id, outcome);
        match post {
            PostCheckpointOp::None => {}
            PostCheckpointOp::Clear => {
                checkpoint::clear_persisted_async(ctx.checkpoint_path.clone(), Arc::clone(&ctx.checkpoint_io_lock)).await;
            }
            PostCheckpointOp::Persist(snap) => {
                checkpoint::persist_checkpoint_async(snap.map(|s| *s), Arc::clone(&ctx.checkpoint_io_lock)).await;
            }
        }
        if let Some(log) = &run_log {
            let exec = next.execution.as_ref();
            let failed = next.phase == "failed" || exec.is_some_and(|e| e.status == "failed");
            let cause = next.last_failure_diagnosis.as_ref().filter(|_| failed).map(|d| {
                format!("{}: {}", d["category"].as_str().unwrap_or("unknown"), d["remediation"].as_str().unwrap_or(""))
            });
            log.finish(if failed { "failed" } else { "succeeded" }, exec.and_then(|e| e.exit_code).unwrap_or(-1), cause.as_deref());
            next.push_log("info", "finalize", &format!("The complete output and a report of this run are stored: {}", log.path()));
        }
        if let Ok(mut live) = ctx.session.write() {
            let still_same_job = live
                .execution
                .as_ref()
                .is_some_and(|e| e.job_id == job_id && e.status == "running");
            if still_same_job {
                merge_result_fields(&mut live, next, base_log_seq);
            }
        }
    }
    drop(lease);
    drop(spec);
    ctx.clear_active_task_if_matches(task_id);
}

/// Copies result-owned fields from the finalized snapshot into the live session and re-appends
/// log lines produced during finalization (re-sequenced after any concurrent live logs).
pub(super) fn merge_result_fields(live: &mut BootstrapSessionState, next: BootstrapSessionState, base_log_seq: u64) {
    live.execution = next.execution;
    live.phase = next.phase;
    live.message = next.message;
    live.error_code = next.error_code;
    live.console_url = next.console_url;
    live.deployment_ready = next.deployment_ready;
    live.last_failure_diagnosis = next.last_failure_diagnosis;
    live.restored_checkpoint = next.restored_checkpoint;
    live.hub_entra_bound = next.hub_entra_bound;
    live.dry_run = next.dry_run;
    for entry in next.logs.into_iter().filter(|e| e.seq > base_log_seq) {
        live.push_log(&entry.level, &entry.stage, &entry.message);
    }
}

/// Applies a finished run to a session snapshot (result fields + finalization logs).
pub(super) fn apply_job_outcome(
    s: &mut BootstrapSessionState,
    ctx: &Arc<BootstrapContext>,
    plan: &resume::RetainedExecutionPlan,
    dry_run: bool,
    job_id: &str,
    outcome: JobOutcome,
) -> PostCheckpointOp {
    let JobOutcome { code, log_tail, err_code, completion, dry_run_policy_conflict, notes } = outcome;
    let had_dryrun_policy_conflict = dry_run_policy_conflict.is_some();
    let effective_code = if had_dryrun_policy_conflict { 1 } else { code };
    let effective_err_code = if had_dryrun_policy_conflict && dry_run {
        Some(String::from("dry_run_policy_conflict"))
    } else {
        err_code
    };
    let failure_diag = match dry_run_policy_conflict {
        Some(diag) => Some(diag),
        None if effective_code != 0 => Some(classify_bootstrap_failure(&log_tail)),
        None => None,
    };
    let is_dryrun_policy_pause = dry_run && had_dryrun_policy_conflict;
    let is_handoff_pause = failure_diag.as_ref().is_some_and(|d| d.is_handoff);
    let finished_at = format_unix_rfc3339(now_unix_secs());
    let parsed_url = completion.as_ref().and_then(|c| c.url.clone());
    let mut result_notes = notes;
    let completed_live = effective_code == 0 && !dry_run && completion.is_some();
    if completed_live && parsed_url.is_none() {
        let rt = completion.as_ref().and_then(|c| c.runtime.clone()).unwrap_or_else(|| String::from("aks"));
        result_notes.push(format!(
            "deploy_complete_without_url: runtime={rt}; the script reported no HTTPS Console URL (reach it via cluster ingress / kubectl port-forward)."
        ));
    }
    if let Some(ref mut exec) = s.execution {
        exec.finished_at = Some(finished_at.clone());
        exec.exit_code = Some(effective_code);
        exec.log_tail = log_tail.clone();
        exec.error_code = effective_err_code.clone();
        exec.console_url = parsed_url.clone();
        exec.notes.extend(result_notes.iter().cloned());
        exec.status = String::from(if effective_code == 0 { "succeeded" } else { "failed" });
        if effective_code == 0 {
            exec.failed_stage = None;
            exec.current_stage = None;
            if !dry_run {
                for t in &mut exec.stage_timings {
                    if t.status != "skipped" && t.status != "repaired" {
                        t.status = String::from("completed");
                        if t.started_at.is_none() {
                            t.started_at = Some(finished_at.clone());
                        }
                        if t.finished_at.is_none() {
                            t.finished_at = Some(finished_at.clone());
                        }
                    }
                }
            }
        } else {
            let failed_st = if is_dryrun_policy_pause {
                Some(String::from("providers_rg"))
            } else {
                resolve_failed_stage(
                    &plan.install_target,
                    exec.current_stage.as_deref(),
                    &exec.completed_stages,
                    &exec.skipped_stages,
                    exec.resume_from_stage.as_deref(),
                    &log_tail,
                )
            };
            let failed_status = if is_handoff_pause || is_dryrun_policy_pause { "blocked" } else { "failed" };
            stop::reset_stage_timings_after_stop(&mut exec.stage_timings, failed_st.as_deref(), failed_status, &finished_at);
            exec.current_stage = None;
            exec.failed_stage = failed_st;
        }
    }
    if dry_run {
        // A Dry Run that finds a problem takes the place of an earlier clean one.
        s.dry_run = None;
    }
    for note in &result_notes {
        s.push_log("warn", "execute", note);
    }
    let region = &plan.region;
    if effective_code == 0 {
        s.last_failure_diagnosis = None;
        s.push_log("info", "execute", "Bootstrap execution completed cleanly.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_exec_succeeded", job_id);
        if completed_live {
            s.phase = String::from("ready");
            s.deployment_ready = true;
            s.console_url = parsed_url;
            s.error_code = None;
            s.restored_checkpoint = None;
            if plan.install_target == "lifecycle-hub" {
                s.hub_entra_bound = plan.hub_entra_inline;
                s.message = if plan.hub_entra_inline {
                    format!("Always-on Lifecycle Hub verified ready with Entra operator auth in {region}.")
                } else {
                    format!("Always-on Lifecycle Hub verified ready in {region}. Complete Phase 2 Entra operator auth handoff below.")
                };
            } else {
                s.message = if s.console_url.is_some() {
                    format!("Deployment verified ready ({} + {} in {region}).", plan.runtime_platform, plan.database_placement)
                } else {
                    format!(
                        "Deployment completed ({} + {} in {region}) without a public HTTPS Console URL; reach Console through the cluster ingress or kubectl port-forward.",
                        plan.runtime_platform, plan.database_placement
                    )
                };
                crate::hub_azure_update::record_bootstrap_completion(
                    &ctx.hub,
                    &plan.resource_group,
                    plan.subscription_id.as_deref().unwrap_or(""),
                    region,
                    &plan.runtime_platform,
                    &plan.database_placement,
                    &plan.edition,
                    plan.release_version.as_deref(),
                    plan.release_channel.as_deref(),
                    s.console_url.as_deref(),
                );
            }
            if plan.egress.internal_ingress(&plan.network_access_mode) {
                s.message.push(' ');
                s.message.push_str(crate::hub_bootstrap_egress::INTERNAL_ACCESS_NOTE);
            }
            if super::resume::sign_in_unfinished(s) {
                return PostCheckpointOp::Persist(checkpoint::snapshot_for_persist(s, ctx.checkpoint_path.as_deref()).map(Box::new));
            }
            return PostCheckpointOp::Clear;
        }
        s.phase = String::from("unverified");
        s.deployment_ready = false;
        s.console_url = parsed_url;
        s.error_code = None;
        if dry_run {
            s.dry_run = super::dry_run::DryRunRecord::of(plan, result_notes, &log_tail);
            s.message = format!(
                "Dry-run plan verified ({} + {} in {region}). No Azure resources were modified. Set FDAI_BOOTSTRAP_EXECUTE=1 with execute_live=true to apply.",
                plan.runtime_platform, plan.database_placement
            );
            return PostCheckpointOp::None;
        }
        s.message = String::from("Deployment finished without an independently verified HTTPS Console URL. Inspect retained state before opening Console.");
        return PostCheckpointOp::Persist(checkpoint::snapshot_for_persist(s, ctx.checkpoint_path.as_deref()).map(Box::new));
    }

    s.phase = String::from(if is_handoff_pause || is_dryrun_policy_pause { "blocked" } else { "failed" });
    s.deployment_ready = false;
    s.error_code = if is_handoff_pause {
        failure_diag.as_ref().map(|d| d.category.clone()).or(effective_err_code)
    } else {
        effective_err_code
    };
    let stage_label = s
        .execution
        .as_ref()
        .and_then(|e| e.failed_stage.as_deref())
        .map(|st| {
            let title = find_deploy_stage(&plan.install_target, st).map(|m| m.title).unwrap_or(st);
            format!(" at stage '{title}'")
        })
        .unwrap_or_default();
    if let Some(ref diag) = failure_diag {
        s.last_failure_diagnosis = serde_json::to_value(diag).ok();
        let kind = if is_dryrun_policy_pause {
            "Dry-run policy preflight check"
        } else if is_handoff_pause {
            "Admin handoff checkpoint"
        } else {
            "Failure"
        };
        let mut diag_log = format!(
            "{kind} classified as {} (retryable={}{stage_label}): {}",
            diag.category, diag.retryable, diag.remediation
        );
        if let Some(ref detail) = diag.error_detail {
            diag_log.push_str(&format!("\nDetail: {detail}"));
        }
        s.push_log(if is_handoff_pause || is_dryrun_policy_pause { "warn" } else { "error" }, "execute", &diag_log);
        s.message = if is_dryrun_policy_pause {
            format!("Dry-run detected an Azure Policy conflict (0 Azure changes): {}", diag.remediation)
        } else if is_handoff_pause {
            format!("Admin handoff required ({}{stage_label}): {}", diag.category, diag.remediation)
        } else {
            format!(
                "Bootstrap execution failed (exit_code={effective_code}, category={}{stage_label}): {}",
                diag.category, diag.remediation
            )
        };
    } else {
        s.message = format!(
            "Bootstrap execution failed (exit_code={effective_code}{stage_label}). Inspect execution log tail before resuming."
        );
    }
    record_bootstrap_audit(
        &ctx.hub,
        if is_dryrun_policy_pause {
            "bootstrap_dryrun_policy_blocked"
        } else if is_handoff_pause {
            "bootstrap_handoff_required"
        } else {
            "bootstrap_exec_failed"
        },
        job_id,
    );
    if dry_run {
        PostCheckpointOp::None
    } else {
        PostCheckpointOp::Persist(checkpoint::snapshot_for_persist(s, ctx.checkpoint_path.as_deref()).map(Box::new))
    }
}
