//! Stage-checkpointed execution launcher and in-place resume handler for Lifecycle Hub Bootstrap.

use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct RetainedExecutionPlan {
    pub request_id: String,
    pub review_id: String,
    pub install_target: String,
    pub runtime_platform: String,
    pub database_placement: String,
    pub deployment_mode: String,
    pub region: String,
    pub subscription_id: Option<String>,
    pub resource_group: String,
    pub resource_tags: std::collections::BTreeMap<String, String>,
    pub vnet_name: Option<String>,
    pub vnet_cidr: Option<String>,
    pub network_access_mode: String,
    pub private_dns_mode: String,
    pub private_dns_resource_group: Option<String>,
    pub console_allowed_cidrs: Option<String>,
    pub console_entra_app_id: Option<String>,
    pub console_owner_id: Option<String>,
    pub naming: NamingConvention,
    pub planned_resources: Vec<PlannedResourceName>,
    pub release_hub_url: String,
    pub release_version: Option<String>,
    pub release_channel: Option<String>,
    pub edition: String,
    pub default_lang: String,
    pub hub_app_name: Option<String>,
    pub hub_image: Option<String>,
    pub hub_entra_tenant_id: Option<String>,
    pub hub_entra_client_id: Option<String>,
    pub hub_entra_operator_scope: Option<String>,
    pub hub_entra_operator_ids: Option<String>,
    pub hub_entra_inline: bool,
    pub live_apply_requested: bool,
}

impl Default for RetainedExecutionPlan {
    fn default() -> Self {
        Self {
            request_id: String::new(),
            review_id: String::new(),
            install_target: String::from("console"),
            runtime_platform: String::from("container-apps"),
            database_placement: String::from("postgres-aca"),
            deployment_mode: String::from("production"),
            region: String::from("koreacentral"),
            subscription_id: None,
            resource_group: String::new(),
            resource_tags: std::collections::BTreeMap::new(),
            vnet_name: None,
            vnet_cidr: None,
            network_access_mode: String::from("public"),
            private_dns_mode: String::from("auto"),
            private_dns_resource_group: None,
            console_allowed_cidrs: None,
            console_entra_app_id: None,
            console_owner_id: None,
            naming: NamingConvention::default(),
            planned_resources: Vec::new(),
            release_hub_url: String::new(),
            release_version: None,
            release_channel: None,
            edition: String::new(),
            default_lang: String::from("en"),
            hub_app_name: None,
            hub_image: None,
            hub_entra_tenant_id: None,
            hub_entra_client_id: None,
            hub_entra_operator_scope: None,
            hub_entra_operator_ids: None,
            hub_entra_inline: false,
            live_apply_requested: false,
        }
    }
}

pub(super) fn handle_reset_or_cancel_action(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    action: &str,
) -> Response {
    if let Ok(mut task_guard) = ctx.active_task.lock() {
        if let Some(handle) = task_guard.take() {
            handle.abort();
        }
    }
    if action == "cancel" {
        if let Some(ref mut exec) = guard.execution {
            if exec.status == "running" {
                exec.status = String::from("cancelled");
                exec.finished_at = Some(format_unix_rfc3339(now_unix_secs()));
                exec.error_code = Some(String::from("operator_cancelled"));
                let failed_st = resolve_failed_stage(
                    &exec.install_target,
                    exec.current_stage.as_deref(),
                    &exec.completed_stages,
                    &exec.skipped_stages,
                    exec.resume_from_stage.as_deref(),
                    &exec.log_tail,
                );
                if let Some(ref st_id) = failed_st {
                    if let Some(t) = exec.stage_timings.iter_mut().find(|t| t.id == *st_id) {
                        t.status = String::from("blocked");
                        t.finished_at = exec.finished_at.clone();
                    }
                }
                exec.failed_stage = failed_st;
            }
        }
        guard.phase = String::from("interrupted");
        guard.action = Some(String::from("cancel"));
        guard.message = String::from("Bootstrap execution cancelled by operator.");
        guard.push_log("warn", "cancel", "Bootstrap execution cancelled by operator.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_exec_cancelled", "operator_cancelled");
        checkpoint::persist_if_resumable(&guard, ctx.checkpoint_path.as_deref());
    } else {
        guard.phase = String::from("idle");
        guard.action = None;
        guard.request_id = None;
        guard.error_code = None;
        guard.console_url = None;
        guard.deployment_ready = false;
        guard.review = None;
        guard.review_id = None;
        guard.review_nonce = None;
        guard.review_expires_at_unix = None;
        guard.last_failure_diagnosis = None;
        guard.handoff_verification = None;
        guard.retained_plan = None;
        guard.execution = None;
        guard.restored_checkpoint = None;
        guard.message = String::from(
            "Bootstrap setup reset. Select your runtime and database placement to begin.",
        );
        guard.push_log("info", "reset", "Bootstrap setup session reset by operator.");
        checkpoint::clear_persisted(ctx.checkpoint_path.as_deref());
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

pub(super) fn handle_resume_action(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    payload: &serde_json::Map<String, Value>,
) -> Response {
    if guard.phase == "working" {
        return json_resp(
            StatusCode::CONFLICT,
            &json!({"error": "execution_already_running"}),
        );
    }
    let resumable_pair = match (guard.retained_plan.as_ref(), guard.execution.as_ref()) {
        (Some(plan), Some(exec))
            if matches!(guard.phase.as_str(), "failed" | "blocked" | "interrupted")
                || (guard.phase == "unverified" && !exec.dry_run) =>
        {
            Some((plan.clone(), exec.clone()))
        }
        _ => None,
    };
    if let Some((mut plan, prev_exec)) = resumable_pair {
        let requested_stage = payload
            .get("resume_from_stage")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let resume_stage = if let Some(raw_stage) = requested_stage {
            match validate_resume_stage(&plan.install_target, raw_stage) {
                Ok(valid) => Some(valid),
                Err(code) => {
                    return json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": code}),
                    );
                }
            }
        } else {
            prev_exec.failed_stage.clone().or_else(|| {
                resolve_failed_stage(
                    &plan.install_target,
                    prev_exec.current_stage.as_deref(),
                    &prev_exec.completed_stages,
                    &prev_exec.skipped_stages,
                    prev_exec.resume_from_stage.as_deref(),
                    &prev_exec.log_tail,
                )
            })
        };
        if let Some(raw_entra_id) = payload
            .get("console_entra_app_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match validate_optional_uuid(raw_entra_id, "invalid_console_entra_app_id") {
                Ok(valid) if !valid.is_empty() => {
                    guard.console_entra_app_id = Some(valid.clone());
                    plan.console_entra_app_id = Some(valid);
                }
                Ok(_) => {}
                Err(code) => {
                    return json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": code}),
                    );
                }
            }
        } else if plan.console_entra_app_id.is_none() && guard.console_entra_app_id.is_some() {
            plan.console_entra_app_id = guard.console_entra_app_id.clone();
        }
        if let Some(raw_owner) = payload
            .get("console_owner_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match crate::hub_bootstrap_validation::validate_optional_console_owner(raw_owner) {
                Ok(valid) if !valid.is_empty() => {
                    guard.console_owner_id = Some(valid.clone());
                    plan.console_owner_id = Some(valid);
                }
                Ok(_) => {}
                Err(code) => {
                    return json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": code}),
                    );
                }
            }
        } else if plan.console_owner_id.is_none() && guard.console_owner_id.is_some() {
            plan.console_owner_id = guard.console_owner_id.clone();
        }
        if let Some(raw_tags_val) = payload.get("resource_tags") {
            match crate::hub_bootstrap_tags::parse_resource_tags_value(raw_tags_val) {
                Ok(valid_tags) => {
                    guard.resource_tags = valid_tags.clone();
                    plan.resource_tags = valid_tags;
                }
                Err(code) => {
                    return json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": code}),
                    );
                }
            }
        } else if plan.resource_tags.is_empty() && !guard.resource_tags.is_empty() {
            plan.resource_tags = guard.resource_tags.clone();
        }

        let mut combined_done = prev_exec.completed_stages.clone();
        for sk in &prev_exec.skipped_stages {
            if !combined_done.iter().any(|c| c == sk) {
                combined_done.push(sk.clone());
            }
        }
        for rp in &prev_exec.repaired_stages {
            if !combined_done.iter().any(|c| c == rp) {
                combined_done.push(rp.clone());
            }
        }
        let prior_completed = match resume_stage.as_deref() {
            Some(st) => stages_before(&plan.install_target, st, &combined_done),
            None => Vec::new(),
        };
        let stage_desc = resume_stage.as_deref().unwrap_or("start");
        guard.push_log(
            "info",
            "resume",
            &format!(
                "Operator resumed retained bootstrap plan from stage '{stage_desc}' ({} prior stage(s) completed).",
                prior_completed.len()
            ),
        );
        record_bootstrap_audit(&ctx.hub, "bootstrap_plan_resumed", stage_desc);
        return launch_retained_execution(
            ctx,
            guard,
            plan,
            "resume",
            resume_stage,
            prior_completed,
            None,
        );
    }

    guard.action = Some(String::from("resume"));
    guard.phase = String::from("idle");
    guard.request_id = None;
    guard.error_code = None;
    guard.review = None;
    guard.review_id = None;
    guard.review_nonce = None;
    guard.review_expires_at_unix = None;
    guard.handoff_verification = None;
    guard.message = String::from(
        "Retained setup session resumed. Review the active target and choose Deploy to generate a fresh plan.",
    );
    guard.push_log(
        "info",
        "resume",
        "Operator resumed bootstrap session for fresh plan review.",
    );
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

fn advance_to_next_pending_stage(
    s: &mut BootstrapSessionState,
    job_id: &str,
    after_stage_id: &str,
    now: &str,
) {
    let Some(ref mut exec) = s.execution else {
        return;
    };
    let install_target = exec.install_target.clone();
    let stages = deploy_stages_for_target(&install_target);
    let total = stages.len();
    let start_search = stages
        .iter()
        .position(|st| st.id == after_stage_id)
        .map(|i| i + 1)
        .unwrap_or(0);
    let next_meta = stages[start_search..].iter().find(|st| {
        exec.stage_timings
            .iter()
            .find(|t| t.id == st.id)
            .map(|t| t.status == "pending")
            .unwrap_or(false)
    });
    if let Some(next_st) = next_meta {
        let next_id = next_st.id.to_string();
        exec.current_stage = Some(next_id.clone());
        if let Some(t) = exec.stage_timings.iter_mut().find(|t| t.id == next_id) {
            t.status = String::from("active");
            if t.started_at.is_none() {
                t.started_at = Some(now.to_string());
            }
            t.finished_at = None;
        }
        let idx = stages
            .iter()
            .position(|st| st.id == next_st.id)
            .map(|i| i + 1)
            .unwrap_or(1);
        s.message = format!("[{idx}/{total}] {} ({job_id})", next_st.title);
    }
}

fn apply_stage_progress_event(
    s: &mut BootstrapSessionState,
    job_id: &str,
    event: StageProgressEvent,
) {
    let now = format_unix_rfc3339(now_unix_secs());
    let Some(ref mut exec) = s.execution else {
        return;
    };
    if exec.job_id != job_id || exec.status != "running" {
        return;
    }
    let install_target = exec.install_target.clone();
    let stages = deploy_stages_for_target(&install_target);
    let total = stages.len();
    match event {
        StageProgressEvent::Started(st_id) => {
            exec.completed_stages.retain(|c| c != &st_id);
            exec.skipped_stages.retain(|c| c != &st_id);
            exec.repaired_stages.retain(|c| c != &st_id);
            exec.current_stage = Some(st_id.clone());
            for t in &mut exec.stage_timings {
                if t.id == st_id {
                    t.status = String::from("active");
                    if t.started_at.is_none() {
                        t.started_at = Some(now.clone());
                    }
                    t.finished_at = None;
                } else if t.status == "active" {
                    t.status = String::from("pending");
                    t.started_at = None;
                    t.finished_at = None;
                }
            }
            let idx = stages.iter().position(|st| st.id == st_id).map(|i| i + 1).unwrap_or(1);
            let title = find_deploy_stage(&install_target, &st_id)
                .map(|m| m.title)
                .unwrap_or(st_id.as_str());
            s.message = format!("[{idx}/{total}] {title} ({job_id})");
            s.push_log("info", "stage", &format!("Stage started: {st_id} ({title})"));
        }
        StageProgressEvent::Completed(st_id) => {
            if !exec.completed_stages.iter().any(|c| c == &st_id) {
                exec.completed_stages.push(st_id.clone());
            }
            if exec.current_stage.as_deref() == Some(st_id.as_str()) {
                exec.current_stage = None;
            }
            if let Some(t) = exec.stage_timings.iter_mut().find(|t| t.id == st_id) {
                t.status = String::from("completed");
                if t.started_at.is_none() {
                    t.started_at = Some(now.clone());
                }
                t.finished_at = Some(now.clone());
            }
            let title = find_deploy_stage(&install_target, &st_id)
                .map(|m| m.title)
                .unwrap_or(st_id.as_str());
            s.push_log("info", "stage", &format!("Stage completed: {st_id} ({title})"));
            advance_to_next_pending_stage(s, job_id, &st_id, &now);
        }
        StageProgressEvent::Skipped(st_id) => {
            if !exec.skipped_stages.iter().any(|c| c == &st_id) {
                exec.skipped_stages.push(st_id.clone());
            }
            if !exec.completed_stages.iter().any(|c| c == &st_id) {
                exec.completed_stages.push(st_id.clone());
            }
            if exec.current_stage.as_deref() == Some(st_id.as_str()) {
                exec.current_stage = None;
            }
            if let Some(t) = exec.stage_timings.iter_mut().find(|t| t.id == st_id) {
                t.status = String::from("skipped");
                if t.started_at.is_none() {
                    t.started_at = Some(now.clone());
                }
                t.finished_at = Some(now.clone());
            }
            let title = find_deploy_stage(&install_target, &st_id)
                .map(|m| m.title)
                .unwrap_or(st_id.as_str());
            s.push_log(
                "info",
                "stage",
                &format!("Stage skipped (verified healthy): {st_id} ({title})"),
            );
            advance_to_next_pending_stage(s, job_id, &st_id, &now);
        }
        StageProgressEvent::Repaired(st_id) => {
            if !exec.repaired_stages.iter().any(|c| c == &st_id) {
                exec.repaired_stages.push(st_id.clone());
            }
            if !exec.completed_stages.iter().any(|c| c == &st_id) {
                exec.completed_stages.push(st_id.clone());
            }
            if exec.current_stage.as_deref() == Some(st_id.as_str()) {
                exec.current_stage = None;
            }
            if let Some(t) = exec.stage_timings.iter_mut().find(|t| t.id == st_id) {
                t.status = String::from("repaired");
                if t.started_at.is_none() {
                    t.started_at = Some(now.clone());
                }
                t.finished_at = Some(now.clone());
            }
            let title = find_deploy_stage(&install_target, &st_id)
                .map(|m| m.title)
                .unwrap_or(st_id.as_str());
            s.push_log(
                "info",
                "stage",
                &format!("Stage repaired & verified: {st_id} ({title})"),
            );
            advance_to_next_pending_stage(s, job_id, &st_id, &now);
        }
    }
}

pub(super) fn launch_retained_execution(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    plan: RetainedExecutionPlan,
    action_name: &str,
    resume_from_stage: Option<String>,
    prior_completed: Vec<String>,
    enrollment: Option<(String, String)>,
) -> Response {
    let job_id = format!("job-{}", generate_hex_random(6));
    let ephemeral_stencil_path = if plan.install_target == "lifecycle-hub" {
        None
    } else {
        match guard.stencil_profile_json.as_deref() {
            Some(raw) => match write_ephemeral_stencil_profile_file(&job_id, raw) {
                Ok(p) => Some(p),
                Err(code) => {
                    guard.phase = String::from("blocked");
                    guard.error_code = Some(code.to_string());
                    guard.message = String::from("Failed to stage uploaded Stencil profile JSON.");
                    return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
                }
            },
            None => None,
        }
    };
    guard.last_failure_diagnosis = None;
    guard.handoff_verification = None;
    guard.error_code = None;
    guard.review = None;
    guard.review_id = None;
    guard.review_nonce = None;
    guard.review_expires_at_unix = None;
    guard.retained_plan = Some(plan.clone());

    let exec_spec_res = if plan.install_target == "lifecycle-hub" {
        prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
            region: &plan.region,
            database_placement: &plan.database_placement,
            deployment_mode: Some(&plan.deployment_mode),
            subscription_id: plan.subscription_id.as_deref(),
            resource_group: Some(&plan.resource_group),
            resource_tags: (!plan.resource_tags.is_empty()).then_some(&plan.resource_tags),
            vnet_name: plan.vnet_name.as_deref(),
            vnet_cidr: plan.vnet_cidr.as_deref(),
            network_access_mode: Some(&plan.network_access_mode),
            private_dns_mode: Some(&plan.private_dns_mode),
            private_dns_resource_group: plan.private_dns_resource_group.as_deref(),
            allowed_cidrs: plan.console_allowed_cidrs.as_deref(),
            naming: Some(&plan.naming),
            planned_resources: Some(&plan.planned_resources),
            hub_app_name: plan.hub_app_name.as_deref(),
            hub_image: plan.hub_image.as_deref(),
            release_hub_url: Some(&plan.release_hub_url),
            entra_tenant_id: plan.hub_entra_tenant_id.as_deref(),
            entra_client_id: plan.hub_entra_client_id.as_deref(),
            entra_operator_scope: plan.hub_entra_operator_scope.as_deref(),
            entra_operator_ids: plan.hub_entra_operator_ids.as_deref(),
            bind_entra_only: false,
            live_apply_requested: plan.live_apply_requested,
        })
    } else {
        prepare_exec_spec_with_target(&BootstrapExecTarget {
            runtime_platform: &plan.runtime_platform,
            database_placement: &plan.database_placement,
            deployment_mode: Some(&plan.deployment_mode),
            region: &plan.region,
            subscription_id: plan.subscription_id.as_deref(),
            resource_group: Some(&plan.resource_group),
            resource_tags: (!plan.resource_tags.is_empty()).then_some(&plan.resource_tags),
            vnet_name: plan.vnet_name.as_deref(),
            vnet_cidr: plan.vnet_cidr.as_deref(),
            network_access_mode: Some(&plan.network_access_mode),
            private_dns_mode: Some(&plan.private_dns_mode),
            private_dns_resource_group: plan.private_dns_resource_group.as_deref(),
            console_allowed_cidrs: plan.console_allowed_cidrs.as_deref(),
            console_entra_app_id: plan.console_entra_app_id.as_deref(),
            console_owner_id: plan.console_owner_id.as_deref(),
            naming: Some(&plan.naming),
            planned_resources: Some(&plan.planned_resources),
            release_hub_url: Some(&plan.release_hub_url),
            release_version: plan.release_version.as_deref(),
            release_channel: plan.release_channel.as_deref(),
            edition: Some(&plan.edition),
            default_lang: Some(&plan.default_lang),
            stencil_profile_path: ephemeral_stencil_path.as_deref(),
            live_apply_requested: plan.live_apply_requested,
        })
    };

    let policy_inspection_opt = guard
        .permissions_probe
        .as_ref()
        .and_then(|p| p.policy_inspection.as_ref())
        .cloned();
    let exec_spec_res = exec_spec_res.and_then(|mut spec| {
        if plan.install_target != "lifecycle-hub" {
            crate::hub_bootstrap_policy_inspector::apply_policy_inspection_argv_overrides(
                &mut spec.argv,
                &plan.runtime_platform,
                &plan.database_placement,
                policy_inspection_opt.as_ref(),
            );
        }
        #[cfg(test)]
        if let Some((ref override_path, force_live)) = ctx.test_script_override {
            spec.script_path = override_path.clone();
            if force_live && plan.live_apply_requested {
                spec.dry_run = false;
                spec.argv.retain(|a| a != "--dry-run");
                if !spec.argv.iter().any(|a| a == "--yes") {
                    spec.argv.push(String::from("--yes"));
                }
            }
        }
        if let Some(ref stage) = resume_from_stage {
            append_resume_stage_to_spec(&mut spec, &plan.install_target, stage)?;
        }
        Ok(spec)
    });

    match exec_spec_res {
        Ok(mut spec) => {
            let preview = format!("{} {}", spec.script_path.display(), spec.argv.join(" "));
            let serial = if let Some((serial, tenant)) = enrollment {
                spec.argv.extend(["--enroll-serial-stdin".into(), tenant]);
                Some(serial)
            } else {
                None
            };
            let started_at = format_unix_rfc3339(now_unix_secs());
            guard.phase = String::from("working");
            guard.action = Some(action_name.to_string());
            guard.request_id = Some(plan.request_id.clone());
            guard.deployment_ready = false;
            guard.console_url = None;
            let resume_note = resume_from_stage
                .as_deref()
                .map(|st| {
                    let title = find_deploy_stage(&plan.install_target, st)
                        .map(|m| m.title)
                        .unwrap_or(st);
                    format!(" Resuming from stage '{title}' ({st}).")
                })
                .unwrap_or_default();
            guard.message = if spec.dry_run {
                format!(
                    "Approved exact plan ({} + {} in {} / {}). Running bounded dry-run preflight ({job_id}).{resume_note}",
                    plan.runtime_platform, plan.database_placement, plan.region, plan.resource_group
                )
            } else if resume_from_stage.is_some() {
                format!(
                    "Resuming retained Azure deployment ({} + {} in {} / {}, {job_id}).{resume_note}",
                    plan.runtime_platform, plan.database_placement, plan.region, plan.resource_group
                )
            } else {
                format!(
                    "Approved exact plan ({} + {} in {} / {}). Executing Azure deployment ({job_id}).",
                    plan.runtime_platform, plan.database_placement, plan.region, plan.resource_group
                )
            };
            let initial_stage_id = resume_from_stage.clone().or_else(|| {
                deploy_stages_for_target(&plan.install_target)
                    .iter()
                    .find(|st| !prior_completed.iter().any(|c| c == st.id))
                    .map(|st| st.id.to_string())
            });
            let mut initial_stage_timings = init_stage_timings(&plan.install_target, &prior_completed);
            if let Some(ref st_id) = initial_stage_id {
                if let Some(t) = initial_stage_timings.iter_mut().find(|t| t.id == *st_id) {
                    t.status = String::from("active");
                    t.started_at = Some(started_at.clone());
                    t.finished_at = None;
                }
            }
            guard.execution = Some(BootstrapExecutionRecord {
                job_id: job_id.clone(),
                request_id: plan.request_id.clone(),
                review_id: plan.review_id.clone(),
                status: String::from("running"),
                dry_run: spec.dry_run,
                install_target: plan.install_target.clone(),
                runtime_platform: plan.runtime_platform.clone(),
                database_placement: plan.database_placement.clone(),
                region: plan.region.clone(),
                resource_group: Some(plan.resource_group.clone()),
                started_at,
                finished_at: None,
                exit_code: None,
                command_preview: preview,
                console_url: None,
                error_code: None,
                log_tail: String::new(),
                current_stage: initial_stage_id,
                completed_stages: prior_completed.clone(),
                skipped_stages: Vec::new(),
                repaired_stages: Vec::new(),
                failed_stage: None,
                resume_from_stage: resume_from_stage.clone(),
                stage_timings: initial_stage_timings,
            });
            guard.push_log(
                "info",
                "execute",
                &format!(
                    "Started {} execution ({}: {} + {}, region={}, job={}{}).",
                    if spec.dry_run { "dry-run" } else { "live" },
                    plan.install_target,
                    plan.runtime_platform,
                    plan.database_placement,
                    plan.region,
                    job_id,
                    resume_from_stage
                        .as_deref()
                        .map(|s| format!(", resume_from={s}"))
                        .unwrap_or_default()
                ),
            );
            record_bootstrap_audit(&ctx.hub, "bootstrap_exec_started", &job_id);
            if !spec.dry_run {
                checkpoint::persist_if_resumable(&guard, ctx.checkpoint_path.as_deref());
            }
            let payload_resp = render_status_payload(&guard, &ctx.hub);
            drop(guard);

            let ctx_bg = Arc::clone(ctx);
            let ctx_stage = Arc::clone(ctx);
            let job_id_bg = job_id.clone();
            let job_id_stage = job_id.clone();
            let cleanup_stencil = ephemeral_stencil_path.clone();
            let decision_install_target = plan.install_target.clone();
            let decision_runtime = plan.runtime_platform.clone();
            let decision_db = plan.database_placement.clone();
            let decision_region = plan.region.clone();
            let decision_hub_entra_inline = plan.hub_entra_inline;
            let handle = tokio::spawn(async move {
                let skip_live_az_probe = {
                    #[cfg(test)]
                    {
                        ctx_bg.test_script_override.is_some()
                    }
                    #[cfg(not(test))]
                    {
                        false
                    }
                };
                if !spec.dry_run && !skip_live_az_probe {
                    let live_accounts = probe_active_azure_accounts().await;
                    if let Some(first) = live_accounts.first() {
                        sync_hub_entra_from_account(&ctx_bg.hub, first);
                        let live_user = first
                            .get("user")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        let live_sub = first
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        if let Ok(mut s) = ctx_bg.session.write() {
                            let prev_user = s
                                .accounts
                                .first()
                                .and_then(|a| a.get("user"))
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            if let Some(ref pu) = prev_user {
                                if !pu.eq_ignore_ascii_case(live_user) {
                                    s.push_log(
                                        "warn",
                                        "execute",
                                        &format!(
                                            "Active Azure CLI identity is '{live_user}' (previously displayed '{pu}'); synced session to active CLI identity."
                                        ),
                                    );
                                    s.permissions_probe = None;
                                }
                            }
                            s.push_log(
                                "info",
                                "execute",
                                &format!(
                                    "Executing deployment with active Azure CLI identity: {live_user} (subscription={live_sub})."
                                ),
                            );
                            s.accounts = live_accounts;
                            s.synced_from_entra = false;
                        }
                    }
                }
                let (code, log_tail, err_code) = run_exec_spec_streaming(
                    &spec,
                    DEFAULT_EXEC_TIMEOUT_SECS,
                    serial,
                    move |event| {
                        if let Ok(mut s) = ctx_stage.session.write() {
                            apply_stage_progress_event(&mut s, &job_id_stage, event);
                            checkpoint::persist_if_resumable(
                                &s,
                                ctx_stage.checkpoint_path.as_deref(),
                            );
                        }
                    },
                )
                .await;
                if let Some(ref p) = cleanup_stencil {
                    let _ = std::fs::remove_file(p);
                }
                let parsed_url = extract_verified_console_url(&log_tail);
                let failure_diag = if code != 0 {
                    Some(classify_bootstrap_failure(&log_tail))
                } else {
                    None
                };
                let finished_at = format_unix_rfc3339(now_unix_secs());
                if let Ok(mut s) = ctx_bg.session.write() {
                    let is_same_job = s
                        .execution
                        .as_ref()
                        .is_some_and(|e| e.job_id == job_id_bg && e.status == "running");
                    if is_same_job {
                        let is_handoff_pause = failure_diag.as_ref().is_some_and(|d| d.is_handoff);
                        if let Some(ref mut exec) = s.execution {
                            exec.finished_at = Some(finished_at.clone());
                            exec.exit_code = Some(code);
                            exec.log_tail = log_tail.clone();
                            exec.error_code = err_code.clone();
                            exec.console_url = parsed_url.clone();
                            exec.status = if code == 0 {
                                String::from("succeeded")
                            } else {
                                String::from("failed")
                            };
                            if code == 0 {
                                exec.failed_stage = None;
                                exec.current_stage = None;
                                if !spec.dry_run {
                                    for t in &mut exec.stage_timings {
                                        if t.status != "skipped" && t.status != "repaired" {
                                            t.status = String::from("completed");
                                            if t.finished_at.is_none() {
                                                t.finished_at = Some(finished_at.clone());
                                            }
                                        }
                                    }
                                }
                            } else {
                                let failed_st = resolve_failed_stage(
                                    &decision_install_target,
                                    exec.current_stage.as_deref(),
                                    &exec.completed_stages,
                                    &exec.skipped_stages,
                                    exec.resume_from_stage.as_deref(),
                                    &log_tail,
                                );
                                if let Some(ref st_id) = failed_st {
                                    for t in &mut exec.stage_timings {
                                        if t.id == *st_id {
                                            t.status = String::from(if is_handoff_pause {
                                                "blocked"
                                            } else {
                                                "failed"
                                            });
                                            t.finished_at = Some(finished_at.clone());
                                        } else if t.status == "active" {
                                            t.status = String::from("pending");
                                            t.started_at = None;
                                            t.finished_at = None;
                                        }
                                    }
                                }
                                exec.failed_stage = failed_st;
                            }
                        }
                        if code == 0 {
                            s.last_failure_diagnosis = None;
                            s.push_log("info", "execute", "Bootstrap execution completed cleanly.");
                            if !spec.dry_run && parsed_url.is_some() {
                                s.phase = String::from("ready");
                                s.deployment_ready = true;
                                s.console_url = parsed_url;
                                s.error_code = None;
                                s.restored_checkpoint = None;
                                checkpoint::clear_persisted(ctx_bg.checkpoint_path.as_deref());
                                if decision_install_target == "lifecycle-hub" {
                                    s.hub_entra_bound = decision_hub_entra_inline;
                                    s.message = if decision_hub_entra_inline {
                                        format!("Always-on Lifecycle Hub verified ready with Entra operator auth in {decision_region}.")
                                    } else {
                                        format!("Always-on Lifecycle Hub verified ready in {decision_region}. Complete Phase 2 Entra operator auth handoff below.")
                                    };
                                } else {
                                    s.message = format!(
                                        "Deployment verified ready ({decision_runtime} + {decision_db} in {decision_region})."
                                    );
                                }
                            } else {
                                s.phase = String::from("unverified");
                                s.deployment_ready = false;
                                s.console_url = parsed_url;
                                s.error_code = None;
                                s.message = if spec.dry_run {
                                    format!(
                                        "Dry-run plan verified ({decision_runtime} + {decision_db} in {decision_region}). No Azure resources were modified. Set FDAI_BOOTSTRAP_EXECUTE=1 with execute_live=true to apply."
                                    )
                                } else {
                                    String::from("Deployment finished without an independently verified HTTPS Console URL. Inspect retained state before opening Console.")
                                };
                                if !spec.dry_run {
                                    checkpoint::persist_if_resumable(
                                        &s,
                                        ctx_bg.checkpoint_path.as_deref(),
                                    );
                                }
                            }
                            record_bootstrap_audit(&ctx_bg.hub, "bootstrap_exec_succeeded", &job_id_bg);
                        } else {
                            s.phase = String::from(if is_handoff_pause { "blocked" } else { "failed" });
                            s.deployment_ready = false;
                            s.error_code = if is_handoff_pause {
                                failure_diag.as_ref().map(|d| d.category.clone()).or(err_code)
                            } else {
                                err_code
                            };
                            let stage_label = s
                                .execution
                                .as_ref()
                                .and_then(|e| e.failed_stage.as_deref())
                                .map(|st| {
                                    let title = find_deploy_stage(&decision_install_target, st)
                                        .map(|m| m.title)
                                        .unwrap_or(st);
                                    format!(" at stage '{title}'")
                                })
                                .unwrap_or_default();
                            if let Some(ref diag) = failure_diag {
                                s.last_failure_diagnosis = serde_json::to_value(diag).ok();
                                let mut diag_log = format!(
                                    "{} classified as {} (retryable={}{}): {}",
                                    if is_handoff_pause { "Admin handoff checkpoint" } else { "Failure" },
                                    diag.category,
                                    diag.retryable,
                                    stage_label,
                                    diag.remediation
                                );
                                if let Some(ref detail) = diag.error_detail {
                                    diag_log.push_str(&format!("\nDetail: {detail}"));
                                }
                                s.push_log(if is_handoff_pause { "warn" } else { "error" }, "execute", &diag_log);
                                s.message = if is_handoff_pause {
                                    format!(
                                        "Admin handoff required ({}{}): {}",
                                        diag.category, stage_label, diag.remediation
                                    )
                                } else {
                                    format!(
                                        "Bootstrap execution failed (exit_code={code}, category={}{}): {}",
                                        diag.category, stage_label, diag.remediation
                                    )
                                };
                            } else {
                                s.message = format!(
                                    "Bootstrap execution failed (exit_code={code}{}). Inspect execution log tail before resuming.",
                                    stage_label
                                );
                            }
                            record_bootstrap_audit(
                                &ctx_bg.hub,
                                if is_handoff_pause { "bootstrap_handoff_required" } else { "bootstrap_exec_failed" },
                                &job_id_bg,
                            );
                            if !spec.dry_run {
                                checkpoint::persist_if_resumable(
                                    &s,
                                    ctx_bg.checkpoint_path.as_deref(),
                                );
                            }
                        }
                    }
                }
                if let Ok(mut tg) = ctx_bg.active_task.lock() {
                    *tg = None;
                }
            });
            if let Ok(mut tg) = ctx.active_task.lock() {
                *tg = Some(handle);
            }
            json_resp(StatusCode::OK, &payload_resp)
        }
        Err(code) => {
            if let Some(ref p) = ephemeral_stencil_path {
                let _ = std::fs::remove_file(p);
            }
            guard.phase = String::from("blocked");
            guard.error_code = Some(code.to_string());
            guard.message = format!(
                "Approved exact plan ({} + {} in {}), but local executor could not start ({code}).",
                plan.runtime_platform, plan.database_placement, plan.region
            );
            guard.push_log(
                "error",
                "execute",
                &format!("Local executor blocked before launch ({code})."),
            );
            record_bootstrap_audit(&ctx.hub, "bootstrap_exec_blocked", code);
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hub_bootstrap::{build_bootstrap_routes_with_test_executor, BootstrapDefaults};
    use crate::hub_bootstrap_exec::{
        parse_stage_marker, resolve_failed_stage, stages_before, validate_resume_stage,
        StageProgressEvent,
    };
    use crate::hub_state::LifecycleHubState;
    use fdai_http_runtime::axum::http::StatusCode;
    use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
    use fdai_http_runtime::hyper::body::Bytes;
    use fdai_http_runtime::hyper::Request as HyperRequest;
    use fdai_http_runtime::hyper_util::client::legacy::Client;
    use fdai_http_runtime::hyper_util::rt::TokioExecutor;
    use serde_json::{json, Value};
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Arc;

    #[tokio::test]
    async fn failed_install_records_stage_checkpoint_and_resumes_from_failed_stage() {
        assert_eq!(
            parse_stage_marker("FDAI_STAGE_START=identities_rbac\n"),
            Some(StageProgressEvent::Started(String::from("identities_rbac")))
        );
        assert_eq!(
            parse_stage_marker("FDAI_STAGE_DONE=acr_images"),
            Some(StageProgressEvent::Completed(String::from("acr_images")))
        );
        assert_eq!(
            parse_stage_marker("FDAI_STAGE_SKIPPED=providers_rg"),
            Some(StageProgressEvent::Skipped(String::from("providers_rg")))
        );
        assert_eq!(parse_stage_marker("FDAI_STAGE_START=bad;rm -rf"), None);
        assert!(validate_resume_stage("console", "identities_rbac").is_ok());
        assert!(validate_resume_stage("console", "nonexistent").is_err());
        assert!(validate_resume_stage("lifecycle-hub", "verify").is_ok());
        assert_eq!(
            stages_before(
                "console",
                "identities_rbac",
                &[
                    String::from("providers_rg"),
                    String::from("acr_images"),
                    String::from("database"),
                ]
            ),
            vec![String::from("providers_rg"), String::from("acr_images")]
        );
        assert_eq!(
            resolve_failed_stage(
                "console",
                Some("identities_rbac"),
                &[String::from("providers_rg"), String::from("acr_images")],
                &[],
                None,
                "",
            ),
            Some(String::from("identities_rbac"))
        );

        let tmp_dir = std::env::temp_dir().join(format!(
            "fdai-resume-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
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
  echo "FDAI_STAGE_START=providers_rg"
  echo "FDAI_STAGE_DONE=providers_rg"
  echo "FDAI_STAGE_START=acr_images"
  echo "FDAI_STAGE_DONE=acr_images"
  echo "FDAI_STAGE_START=identities_rbac"
  echo "ERROR: Current Azure identity lacks Microsoft.Authorization/roleAssignments/write" >&2
  echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---" >&2
  echo "az role assignment create --assignee-object-id \"3885feb9-291d-4679-ba03-7f3d396f5eff\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"/subscriptions/s/acr\"" >&2
  echo "--- FDAI_PRIVILEGED_HANDOFF_END ---" >&2
  exit 1
fi
if [[ "$RESUME" != "identities_rbac" ]]; then
  echo "ERROR: expected --resume-from identities_rbac, got '$RESUME'" >&2
  exit 9
fi
echo "FDAI_STAGE_SKIPPED=providers_rg"
echo "FDAI_STAGE_SKIPPED=acr_images"
for st in identities_rbac database entra_app runtime_infra db_migrations workloads_verify; do
  echo "FDAI_STAGE_START=$st"
  echo "FDAI_STAGE_DONE=$st"
done
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=public): https://console-resumed.example.invalid"
exit 0
"#,
            argv_log = argv_log.display()
        );
        std::fs::write(&mock_script, script_body).unwrap();
        std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700)).unwrap();

        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let app = build_bootstrap_routes_with_test_executor(
            Arc::clone(&hub),
            BootstrapDefaults::from_env(),
            mock_script.clone(),
            true,
        )
        .with_state(hub);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let origin = format!("http://127.0.0.1:{port}");
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
            let c = client.clone();
            async move {
                let mut b = HyperRequest::builder()
                    .method(method)
                    .uri(format!("http://127.0.0.1:{port}{path}"));
                if body.is_some() {
                    b = b.header("content-type", "application/json");
                }
                for (k, v) in extra {
                    b = b.header(k, v);
                }
                let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
                let resp = c.request(req).await.unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
            }
        };

        let (_, st0) = send("GET", "/setup/api/status", vec![], None).await;
        let csrf = st0["csrf_token"].as_str().unwrap().to_string();
        assert_eq!(st0["telemetry"]["deploy_stages"].as_array().unwrap().len(), 8);

        let (inst_code, inst_json) = send(
            "POST",
            "/setup/api/actions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(
                json!({
                    "action": "install",
                    "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "region": "koreacentral"
                    }
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(inst_code, StatusCode::OK);
        let req_id = inst_json["request_id"].as_str().unwrap().to_string();
        let rev_id = inst_json["review"]["id"].as_str().unwrap().to_string();
        let digest = inst_json["review"]["digest"].as_str().unwrap().to_string();
        let confirm = inst_json["review"]["confirmation_required"]
            .as_str()
            .unwrap()
            .to_string();

        let (dec_code, dec_json) = send(
            "POST",
            "/setup/api/decisions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(
                json!({
                    "approved": true,
                    "request_id": req_id,
                    "review_id": rev_id,
                    "digest": digest,
                    "confirmation": confirm,
                    "execute_live": true
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(dec_code, StatusCode::OK);
        assert_eq!(dec_json["phase"], "working");

        let mut paused = Value::Null;
        for _ in 0..40 {
            let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
            if st["phase"] != "working" {
                paused = st;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(paused["phase"], "blocked");
        assert_eq!(paused["execution"]["failed_stage"], "identities_rbac");
        assert_eq!(
            paused["execution"]["completed_stages"],
            json!(["providers_rg", "acr_images"])
        );
        assert_eq!(
            paused["telemetry"]["resume_checkpoint"]["can_resume_in_place"],
            true
        );
        assert_eq!(
            paused["telemetry"]["resume_checkpoint"]["resume_from_stage"],
            "identities_rbac"
        );
        assert_eq!(
            paused["telemetry"]["resume_checkpoint"]["completed_count"],
            2
        );

        let (bad_res_code, bad_res_json) = send(
            "POST",
            "/setup/api/actions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(
                json!({
                    "action": "resume",
                    "payload": { "resume_from_stage": "not_a_real_stage" }
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(bad_res_code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bad_res_json["error"], "invalid_resume_stage");

        let (res_code, res_json) = send(
            "POST",
            "/setup/api/actions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(json!({ "action": "resume", "payload": {} }).to_string()),
        )
        .await;
        assert_eq!(res_code, StatusCode::OK);
        assert_eq!(res_json["phase"], "working");
        assert_eq!(res_json["action"], "resume");
        assert_eq!(res_json["execution"]["resume_from_stage"], "identities_rbac");
        assert_eq!(
            res_json["execution"]["completed_stages"],
            json!(["providers_rg", "acr_images"])
        );

        let mut done = Value::Null;
        for _ in 0..40 {
            let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
            if st["phase"] != "working" {
                done = st;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(done["phase"], "ready");
        assert_eq!(done["deployment_ready"], true);
        assert_eq!(done["console_url"], "https://console-resumed.example.invalid");
        assert!(done["execution"]["failed_stage"].is_null());
        assert_eq!(
            done["execution"]["skipped_stages"],
            json!(["providers_rg", "acr_images"])
        );

        let logged = std::fs::read_to_string(&argv_log).unwrap();
        let lines: Vec<&str> = logged.lines().collect();
        assert_eq!(lines.len(), 2, "expected 2 invocations, got: {logged}");
        assert!(!lines[0].contains("--resume-from"));
        assert!(
            lines[1].contains("--resume-from identities_rbac"),
            "resumed run missing --resume-from identities_rbac: {}",
            lines[1]
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
        srv.abort();
    }

    #[tokio::test]
    async fn state_reconcile_tracks_repaired_and_skipped_stages_without_resume_flag() {
        assert_eq!(
            parse_stage_marker("FDAI_STAGE_REPAIRED=runtime_infra\n"),
            Some(StageProgressEvent::Repaired(String::from("runtime_infra")))
        );
        assert_eq!(
            resolve_failed_stage(
                "console",
                None,
                &[],
                &[],
                None,
                "FDAI_STAGE_SKIPPED=providers_rg\nFDAI_STAGE_START=acr_images\nFDAI_STAGE_REPAIRED=acr_images\nFDAI_STAGE_START=identities_rbac\nERROR: boom"
            ),
            Some(String::from("identities_rbac"))
        );

        let tmp_dir = std::env::temp_dir().join(format!(
            "fdai-reconcile-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let mock_script = tmp_dir.join("mock-reconcile.sh");
        let script_body = r#"#!/usr/bin/env bash
set -euo pipefail
echo "FDAI_STAGE_SKIPPED=providers_rg"
echo "FDAI_STAGE_START=acr_images"
echo "FDAI_STAGE_REPAIRED=acr_images"
echo "FDAI_STAGE_SKIPPED=identities_rbac"
echo "FDAI_STAGE_SKIPPED=database"
echo "FDAI_STAGE_SKIPPED=entra_app"
echo "FDAI_STAGE_START=runtime_infra"
echo "FDAI_STAGE_REPAIRED=runtime_infra"
echo "FDAI_STAGE_SKIPPED=db_migrations"
echo "FDAI_STAGE_START=workloads_verify"
echo "FDAI_STAGE_DONE=workloads_verify"
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=public): https://console-reconciled.example.invalid"
exit 0
"#;
        std::fs::write(&mock_script, script_body).unwrap();
        std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700)).unwrap();

        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let app = build_bootstrap_routes_with_test_executor(
            Arc::clone(&hub),
            BootstrapDefaults::from_env(),
            mock_script.clone(),
            true,
        )
        .with_state(hub);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let origin = format!("http://127.0.0.1:{port}");
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
            let c = client.clone();
            async move {
                let mut b = HyperRequest::builder()
                    .method(method)
                    .uri(format!("http://127.0.0.1:{port}{path}"));
                if body.is_some() {
                    b = b.header("content-type", "application/json");
                }
                for (k, v) in extra {
                    b = b.header(k, v);
                }
                let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
                let resp = c.request(req).await.unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
            }
        };

        let (_, st0) = send("GET", "/setup/api/status", vec![], None).await;
        let csrf = st0["csrf_token"].as_str().unwrap().to_string();

        let (inst_code, inst_json) = send(
            "POST",
            "/setup/api/actions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(
                json!({
                    "action": "install",
                    "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "region": "westus3"
                    }
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(inst_code, StatusCode::OK);
        let req_id = inst_json["request_id"].as_str().unwrap().to_string();
        let rev_id = inst_json["review"]["id"].as_str().unwrap().to_string();
        let digest = inst_json["review"]["digest"].as_str().unwrap().to_string();
        let confirm = inst_json["review"]["confirmation_required"]
            .as_str()
            .unwrap()
            .to_string();

        let (dec_code, _) = send(
            "POST",
            "/setup/api/decisions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(
                json!({
                    "approved": true,
                    "request_id": req_id,
                    "review_id": rev_id,
                    "digest": digest,
                    "confirmation": confirm,
                    "execute_live": true
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(dec_code, StatusCode::OK);

        let mut done = Value::Null;
        for _ in 0..40 {
            let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
            if st["phase"] != "working" {
                done = st;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(done["phase"], "ready");
        assert_eq!(done["deployment_ready"], true);
        assert_eq!(
            done["execution"]["skipped_stages"],
            json!([
                "providers_rg",
                "identities_rbac",
                "database",
                "entra_app",
                "db_migrations"
            ])
        );
        assert_eq!(
            done["execution"]["repaired_stages"],
            json!(["acr_images", "runtime_infra"])
        );
        let timings = done["execution"]["stage_timings"].as_array().unwrap();
        assert_eq!(
            timings.iter().find(|t| t["id"] == "acr_images").unwrap()["status"],
            "repaired"
        );
        assert_eq!(
            timings.iter().find(|t| t["id"] == "runtime_infra").unwrap()["status"],
            "repaired"
        );
        assert_eq!(
            timings.iter().find(|t| t["id"] == "providers_rg").unwrap()["status"],
            "skipped"
        );
        assert_eq!(
            timings.iter().find(|t| t["id"] == "workloads_verify").unwrap()["status"],
            "completed"
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
        srv.abort();
    }

    #[test]
    fn skipped_stage_records_start_time_and_activates_next_pending_stage() {
        let mut s = super::new_bootstrap_session(BootstrapDefaults::from_env());
        let started_at = String::from("2026-12-23T12:58:00Z");
        let mut timings = super::init_stage_timings("console", &[]);
        timings[0].status = String::from("active");
        timings[0].started_at = Some(started_at.clone());
        s.execution = Some(super::BootstrapExecutionRecord {
            job_id: String::from("job-stage-advance"),
            request_id: String::from("req-1"),
            review_id: String::from("rev-1"),
            status: String::from("running"),
            dry_run: false,
            install_target: String::from("console"),
            runtime_platform: String::from("container-apps"),
            database_placement: String::from("postgres-aca"),
            region: String::from("koreacentral"),
            resource_group: Some(String::from("rg-test")),
            started_at,
            finished_at: None,
            exit_code: None,
            command_preview: String::from("deploy-console-azure.sh"),
            console_url: None,
            error_code: None,
            log_tail: String::new(),
            current_stage: Some(String::from("providers_rg")),
            completed_stages: Vec::new(),
            skipped_stages: Vec::new(),
            repaired_stages: Vec::new(),
            failed_stage: None,
            resume_from_stage: None,
            stage_timings: timings,
        });

        super::apply_stage_progress_event(
            &mut s,
            "job-stage-advance",
            StageProgressEvent::Skipped(String::from("providers_rg")),
        );

        let exec = s.execution.as_ref().unwrap();
        assert_eq!(exec.current_stage.as_deref(), Some("acr_images"));
        let st0 = exec.stage_timings.iter().find(|t| t.id == "providers_rg").unwrap();
        assert_eq!(st0.status, "skipped");
        assert!(st0.started_at.is_some());
        assert!(st0.finished_at.is_some());

        let st1 = exec.stage_timings.iter().find(|t| t.id == "acr_images").unwrap();
        assert_eq!(st1.status, "active");
        let precheck_started_at = st1.started_at.clone();
        assert!(precheck_started_at.is_some());

        // Subsequent explicit Started event keeps the original precheck start timestamp and single active stage.
        super::apply_stage_progress_event(
            &mut s,
            "job-stage-advance",
            StageProgressEvent::Started(String::from("acr_images")),
        );
        let exec = s.execution.as_ref().unwrap();
        let st1_after = exec.stage_timings.iter().find(|t| t.id == "acr_images").unwrap();
        assert_eq!(st1_after.status, "active");
        assert_eq!(st1_after.started_at, precheck_started_at);
        assert_eq!(
            exec.stage_timings.iter().filter(|t| t.status == "active").count(),
            1
        );
    }
}
