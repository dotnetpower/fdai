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
    #[serde(default)]
    pub resource_group_is_custom: bool,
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
    #[serde(default)]
    pub stencil_profile_json: Option<String>,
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
            resource_group_is_custom: false,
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
            stencil_profile_json: None,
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

pub(super) enum CheckpointIoOp {
    None,
    Clear,
    Persist(Option<(checkpoint::PersistedBootstrapCheckpoint, std::path::PathBuf)>),
}

impl CheckpointIoOp {
    pub(super) async fn execute(self, ctx: &Arc<BootstrapContext>) {
        match self {
            Self::None => {}
            Self::Clear => {
                checkpoint::clear_persisted_async(
                    ctx.checkpoint_path.clone(),
                    Arc::clone(&ctx.checkpoint_io_lock),
                )
                .await;
            }
            Self::Persist(snap) => {
                checkpoint::persist_checkpoint_async(snap, Arc::clone(&ctx.checkpoint_io_lock))
                    .await;
            }
        }
    }
}

pub(super) fn handle_reset_or_cancel_action(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    action: &str,
) -> (Response, CheckpointIoOp) {
    if action == "cancel" {
        if !guard.is_busy() && matches!(guard.phase.as_str(), "ready" | "idle" | "review") {
            return (
                json_resp(
                    StatusCode::CONFLICT,
                    &json!({"error": "no_active_execution"}),
                ),
                CheckpointIoOp::None,
            );
        }
        ctx.abort_active_task();
        guard.bump_generation();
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
                    for t in &mut exec.stage_timings {
                        if t.id == *st_id {
                            t.status = String::from("blocked");
                            t.finished_at = exec.finished_at.clone();
                        } else if t.status == "active" {
                            t.status = String::from("pending");
                            t.started_at = None;
                            t.finished_at = None;
                        }
                    }
                } else {
                    for t in &mut exec.stage_timings {
                        if t.status == "active" {
                            t.status = String::from("pending");
                            t.started_at = None;
                            t.finished_at = None;
                        }
                    }
                }
                exec.current_stage = None;
                exec.failed_stage = failed_st;
            }
        }
        guard.phase = String::from("interrupted");
        guard.action = Some(String::from("cancel"));
        guard.message = String::from("Bootstrap execution cancelled by operator.");
        guard.push_log("warn", "cancel", "Bootstrap execution cancelled by operator.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_exec_cancelled", "operator_cancelled");
        let ckpt_snap = checkpoint::snapshot_for_persist(&guard, ctx.checkpoint_path.as_deref());
        let resp_val = render_status_payload(&guard, &ctx.hub);
        return (
            json_resp(StatusCode::OK, &resp_val),
            CheckpointIoOp::Persist(ckpt_snap),
        );
    }

    ctx.abort_active_task();
    guard.bump_generation();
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
    let resp_val = render_status_payload(&guard, &ctx.hub);
    (json_resp(StatusCode::OK, &resp_val), CheckpointIoOp::Clear)
}

pub(super) fn handle_resume_action(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    payload: &serde_json::Map<String, Value>,
) -> (Response, CheckpointIoOp) {
    if guard.is_busy() {
        return (
            json_resp(
                StatusCode::CONFLICT,
                &json!({"error": "execution_already_running"}),
            ),
            CheckpointIoOp::None,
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
        let mut next = guard.clone();
        let requested_stage = payload
            .get("resume_from_stage")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let resume_stage = if let Some(raw_stage) = requested_stage {
            match validate_resume_stage(&plan.install_target, raw_stage) {
                Ok(valid) => Some(valid),
                Err(code) => {
                    return (
                        json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                        CheckpointIoOp::None,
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
        if let Some(raw_entra_val) = payload.get("console_entra_app_id") {
            if raw_entra_val.is_null() {
                next.console_entra_app_id = None;
                plan.console_entra_app_id = None;
            } else if let Some(raw_entra_id) = raw_entra_val.as_str().map(str::trim) {
                if raw_entra_id.is_empty() {
                    next.console_entra_app_id = None;
                    plan.console_entra_app_id = None;
                } else {
                    match validate_optional_uuid(raw_entra_id, "invalid_console_entra_app_id") {
                        Ok(valid) if !valid.is_empty() => {
                            next.console_entra_app_id = Some(valid.clone());
                            plan.console_entra_app_id = Some(valid);
                        }
                        Ok(_) => {}
                        Err(code) => {
                            return (
                                json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                                CheckpointIoOp::None,
                            );
                        }
                    }
                }
            } else {
                return (
                    json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "invalid_console_entra_app_id"}),
                    ),
                    CheckpointIoOp::None,
                );
            }
        } else if plan.console_entra_app_id.is_none() && next.console_entra_app_id.is_some() {
            plan.console_entra_app_id = next.console_entra_app_id.clone();
        }
        if let Some(raw_owner_val) = payload.get("console_owner_id") {
            if raw_owner_val.is_null() {
                next.console_owner_id = None;
                plan.console_owner_id = None;
            } else if let Some(raw_owner) = raw_owner_val.as_str().map(str::trim) {
                if raw_owner.is_empty() {
                    next.console_owner_id = None;
                    plan.console_owner_id = None;
                } else {
                    match crate::hub_bootstrap_validation::validate_optional_console_owner(raw_owner) {
                        Ok(valid) if !valid.is_empty() => {
                            next.console_owner_id = Some(valid.clone());
                            plan.console_owner_id = Some(valid);
                        }
                        Ok(_) => {}
                        Err(code) => {
                            return (
                                json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                                CheckpointIoOp::None,
                            );
                        }
                    }
                }
            } else {
                return (
                    json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "invalid_console_owner"}),
                    ),
                    CheckpointIoOp::None,
                );
            }
        } else if plan.console_owner_id.is_none() && next.console_owner_id.is_some() {
            plan.console_owner_id = next.console_owner_id.clone();
        }
        if let Some(raw_cidrs_val) = payload.get("console_allowed_cidrs") {
            if raw_cidrs_val.is_null() {
                next.console_allowed_cidrs = None;
                plan.console_allowed_cidrs = None;
            } else if let Some(raw_cidrs) = raw_cidrs_val.as_str().map(str::trim) {
                match crate::hub_bootstrap_validation::validate_optional_cidr_list(raw_cidrs) {
                    Ok(valid) => {
                        let opt = if valid.is_empty() { None } else { Some(valid) };
                        next.console_allowed_cidrs = opt.clone();
                        plan.console_allowed_cidrs = opt;
                    }
                    Err(code) => {
                        return (
                            json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                            CheckpointIoOp::None,
                        );
                    }
                }
            } else {
                return (
                    json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "invalid_console_allowed_cidrs"}),
                    ),
                    CheckpointIoOp::None,
                );
            }
        }
        if let Some(raw_tags_val) = payload.get("resource_tags") {
            match crate::hub_bootstrap_tags::parse_resource_tags_value(raw_tags_val) {
                Ok(valid_tags) => {
                    next.resource_tags = valid_tags.clone();
                    plan.resource_tags = valid_tags;
                }
                Err(code) => {
                    return (
                        json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                        CheckpointIoOp::None,
                    );
                }
            }
        } else if plan.resource_tags.is_empty() && !next.resource_tags.is_empty() {
            plan.resource_tags = next.resource_tags.clone();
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
        let effective_resume_stage = if prev_exec.dry_run {
            None
        } else {
            resume_stage
        };
        let prior_completed = match effective_resume_stage.as_deref() {
            Some(st) => stages_before(&plan.install_target, st, &combined_done),
            None => Vec::new(),
        };

        let mut plan_recompute_needed = false;
        let mut adjusted_fields: Vec<&'static str> = Vec::new();
        if payload.get("resource_tags").is_some() {
            adjusted_fields.push("resource_tags");
        }
        if payload.get("console_allowed_cidrs").is_some() {
            adjusted_fields.push("console_allowed_cidrs");
        }
        if let Some(raw_region) = payload
            .get("region")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !prev_exec.dry_run
                && !prior_completed.is_empty()
                && !raw_region.eq_ignore_ascii_case(&plan.region)
            {
                return (
                    json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "region_immutable_after_rg_creation"}),
                    ),
                    CheckpointIoOp::None,
                );
            }
            match validate_bootstrap_matrix(
                &plan.runtime_platform,
                &plan.database_placement,
                &plan.deployment_mode,
                raw_region,
            ) {
                Ok(sel) => {
                    if sel.region != plan.region {
                        next.region = sel.region.clone();
                        plan.region = sel.region.clone();
                        if next.resource_group.is_none() && !plan.resource_group_is_custom {
                            let (effective_rg, _, _) = next.effective_resource_group_for(
                                &plan.runtime_platform,
                                &plan.region,
                                plan.subscription_id.as_deref(),
                            );
                            plan.resource_group = effective_rg;
                        }
                        plan_recompute_needed = true;
                        adjusted_fields.push("region");
                    }
                }
                Err(code) => {
                    return (
                        json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                        CheckpointIoOp::None,
                    );
                }
            }
        }
        if let Some(raw_net) = payload
            .get("network_access_mode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match validate_network_access_mode(raw_net) {
                Ok(valid_net) => {
                    if valid_net != plan.network_access_mode {
                        if !prev_exec.dry_run
                            && prior_completed.iter().any(|s| {
                                matches!(s.as_str(), "acr_images" | "database" | "runtime_infra")
                            })
                        {
                            return (
                                json_resp(
                                    StatusCode::UNPROCESSABLE_ENTITY,
                                    &json!({"error": "network_mode_immutable_after_infra"}),
                                ),
                                CheckpointIoOp::None,
                            );
                        }
                        if let Err(code) = validate_vnet_cidr_for_network_mode(
                            plan.vnet_cidr.as_deref(),
                            &plan.runtime_platform,
                            &valid_net,
                        ) {
                            return (
                                json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                                CheckpointIoOp::None,
                            );
                        }
                        if valid_net != "public"
                            && plan.private_dns_mode == "existing"
                            && plan
                                .private_dns_resource_group
                                .as_deref()
                                .is_none_or(|s| s.trim().is_empty())
                        {
                            return (
                                json_resp(
                                    StatusCode::UNPROCESSABLE_ENTITY,
                                    &json!({"error": "private_dns_resource_group_required"}),
                                ),
                                CheckpointIoOp::None,
                            );
                        }
                        next.network_access_mode = valid_net.clone();
                        plan.network_access_mode = valid_net.clone();
                        if valid_net != "private-backends" {
                            next.console_allowed_cidrs = None;
                            plan.console_allowed_cidrs = None;
                        }
                        plan_recompute_needed = true;
                        adjusted_fields.push("network_access_mode");
                    }
                }
                Err(code) => {
                    return (
                        json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                        CheckpointIoOp::None,
                    );
                }
            }
        }
        if plan_recompute_needed {
            if let Ok(sel) = validate_bootstrap_matrix(
                &plan.runtime_platform,
                &plan.database_placement,
                &plan.deployment_mode,
                &plan.region,
            ) {
                plan.planned_resources = resolve_planned_resources_with_network(
                    &sel,
                    plan.subscription_id.as_deref(),
                    next.resource_group.as_deref(),
                    plan.vnet_name.as_deref(),
                    plan.vnet_cidr.as_deref(),
                    &plan.network_access_mode,
                    &plan.naming,
                );
                if plan.naming.is_custom_active() {
                    if let Some(rg_row) = plan
                        .planned_resources
                        .iter()
                        .find(|r| r.key == "resource_group")
                    {
                        plan.resource_group = rg_row.name.clone();
                    }
                }
            }
            next.permissions_probe = None;
        }

        let stage_desc = if prev_exec.dry_run {
            "dry-run"
        } else {
            effective_resume_stage.as_deref().unwrap_or("start")
        };
        let adjusted_note = if adjusted_fields.is_empty() {
            String::new()
        } else {
            format!(" [updated: {}]", adjusted_fields.join(", "))
        };
        next.push_log(
            "info",
            "resume",
            &format!(
                "Operator resumed retained bootstrap plan from stage '{stage_desc}' ({} prior stage(s) completed){adjusted_note}.",
                prior_completed.len()
            ),
        );
        *guard = next;
        record_bootstrap_audit(&ctx.hub, "bootstrap_plan_resumed", stage_desc);
        return launch_retained_execution(
            ctx,
            guard,
            plan,
            "resume",
            effective_resume_stage,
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
    (
        json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub)),
        CheckpointIoOp::None,
    )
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
    // If an already-active stage sits ahead of `after_stage_id` (e.g., `resume_from_stage`
    // while earlier stages emit `FDAI_STAGE_SKIPPED`), keep that active stage focused rather
    // than jumping past it to a later `pending` stage.
    if let Some(active_ahead) = stages[start_search..].iter().find(|st| {
        exec.stage_timings
            .iter()
            .find(|t| t.id == st.id)
            .is_some_and(|t| t.status == "active")
    }) {
        exec.current_stage = Some(active_ahead.id.to_string());
        let idx = stages
            .iter()
            .position(|st| st.id == active_ahead.id)
            .map(|i| i + 1)
            .unwrap_or(1);
        s.message = format!("[{idx}/{total}] {} ({job_id})", active_ahead.title);
        return;
    }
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
        for t in &mut exec.stage_timings {
            if t.id == next_id {
                t.status = String::from("active");
                if t.started_at.is_none() {
                    t.started_at = Some(now.to_string());
                }
                t.finished_at = None;
            } else if t.status == "active" {
                t.status = String::from("pending");
                t.started_at = None;
                t.finished_at = None;
            }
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
) -> (Response, CheckpointIoOp) {
    let job_id = format!("job-{}", generate_hex_random(6));
    let effective_stencil_json = guard
        .stencil_profile_json
        .as_deref()
        .or(plan.stencil_profile_json.as_deref());
    let ephemeral_stencil_guard = if plan.install_target == "lifecycle-hub" {
        None
    } else {
        match effective_stencil_json {
            Some(raw) => match write_ephemeral_stencil_profile_guard(&job_id, raw) {
                Ok(g) => Some(g),
                Err(code) => {
                    guard.phase = String::from("blocked");
                    guard.error_code = Some(code.to_string());
                    guard.message = String::from("Failed to stage uploaded Stencil profile JSON.");
                    return (
                        json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub)),
                        CheckpointIoOp::None,
                    );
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
            stencil_profile_path: ephemeral_stencil_guard.as_ref().map(|g| g.path()),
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
            guard.bump_generation();
            let start_ckpt_snap = if !spec.dry_run {
                checkpoint::snapshot_for_persist(&guard, ctx.checkpoint_path.as_deref())
            } else {
                None
            };
            let payload_resp = render_status_payload(&guard, &ctx.hub);
            let task_id = ctx.next_task_id();
            let ctx_bg = Arc::clone(ctx);
            let ctx_stage = Arc::clone(ctx);
            let job_id_bg = job_id.clone();
            let job_id_stage = job_id.clone();
            let decision_install_target = plan.install_target.clone();
            let decision_runtime = plan.runtime_platform.clone();
            let decision_db = plan.database_placement.clone();
            let decision_region = plan.region.clone();
            let decision_deployment_mode = plan.deployment_mode.clone();
            let decision_network_access_mode = plan.network_access_mode.clone();
            let decision_rg = plan.resource_group.clone();
            let decision_sub_id = plan.subscription_id.clone();
            let decision_edition = plan.edition.clone();
            let decision_release_version = plan.release_version.clone();
            let decision_release_channel = plan.release_channel.clone();
            let decision_resource_tags = plan.resource_tags.clone();
            let decision_hub_entra_inline = plan.hub_entra_inline;
            let cached_policy_opt = policy_inspection_opt.clone();
            let handle = tokio::spawn(async move {
                let _stencil_guard = ephemeral_stencil_guard;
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
                            let prev_id = s.accounts.first().and_then(account_identity_key);
                            let new_id = account_identity_key(first);
                            if let (Some(pu), Some(nu)) = (prev_id.as_deref(), new_id.as_deref()) {
                                if !pu.eq_ignore_ascii_case(nu) {
                                    s.push_log(
                                        "warn",
                                        "execute",
                                        &format!(
                                            "Active Azure CLI identity is '{nu}' (previously displayed '{pu}'); synced session to active CLI identity."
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
                        let ckpt_snap = if let Ok(mut s) = ctx_stage.session.write() {
                            apply_stage_progress_event(&mut s, &job_id_stage, event);
                            checkpoint::snapshot_for_persist(&s, ctx_stage.checkpoint_path.as_deref())
                        } else {
                            None
                        };
                        checkpoint::spawn_persist_checkpoint(
                            ckpt_snap,
                            Arc::clone(&ctx_stage.checkpoint_io_lock),
                        );
                    },
                )
                .await;
                drop(_stencil_guard);
                let parsed_url = extract_verified_console_url(&log_tail);
                let mut dry_run_policy_conflict: Option<crate::hub_bootstrap_exec::FailureClassification> = None;
                let mut log_tail = log_tail;
                if spec.dry_run && code == 0 {
                    let mut effective_pol = cached_policy_opt;
                    if effective_pol
                        .as_ref()
                        .is_none_or(|p| p.status != "measured")
                        && !skip_live_az_probe
                    {
                        if let Some(ref sub) = decision_sub_id {
                            let probed =
                                crate::hub_bootstrap_policy_inspector::probe_readonly_policy_assignments(
                                    sub,
                                    Some(&decision_rg),
                                )
                                .await;
                            if probed.status == "measured" {
                                if let Ok(mut s) = ctx_bg.session.write() {
                                    if let Some(ref mut pr) = s.permissions_probe {
                                        pr.policy_inspection = Some(probed.clone());
                                    }
                                }
                                effective_pol = Some(probed);
                            }
                        }
                    }
                    if let Some(ref pol) = effective_pol {
                        dry_run_policy_conflict =
                            crate::hub_bootstrap_policy_inspector::evaluate_plan_against_policy(
                                &decision_region,
                                &decision_deployment_mode,
                                &decision_install_target,
                                &decision_network_access_mode,
                                &decision_resource_tags,
                                pol,
                            );
                    }
                    if dry_run_policy_conflict.is_none() && !skip_live_az_probe {
                        if let Some(ref sub) = decision_sub_id {
                            let layer = if decision_install_target == "lifecycle-hub" {
                                "ops-bootstrap"
                            } else {
                                "control-plane"
                            };
                            let base_tags = crate::hub_bootstrap_tags::fdai_base_tags(
                                &decision_deployment_mode,
                                &decision_region,
                                layer,
                            );
                            let effective_tags = crate::hub_bootstrap_tags::merge_fdai_base_tags(
                                &base_tags,
                                Some(&decision_resource_tags),
                            )
                            .unwrap_or_else(|_| decision_resource_tags.clone());
                            dry_run_policy_conflict =
                                crate::hub_bootstrap_policy_inspector::validate_rg_arm_policy_readonly(
                                    sub,
                                    &decision_rg,
                                    &decision_region,
                                    &effective_tags,
                                )
                                .await;
                        }
                    }
                    if let Some(ref diag) = dry_run_policy_conflict {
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
                }
                let had_dryrun_policy_conflict = dry_run_policy_conflict.is_some();
                let effective_code = if had_dryrun_policy_conflict { 1 } else { code };
                let effective_err_code = if had_dryrun_policy_conflict {
                    Some(String::from("dry_run_policy_conflict"))
                } else {
                    err_code
                };
                let failure_diag = if let Some(diag) = dry_run_policy_conflict {
                    Some(diag)
                } else if effective_code != 0 {
                    Some(classify_bootstrap_failure(&log_tail))
                } else {
                    None
                };
                let finished_at = format_unix_rfc3339(now_unix_secs());
                enum PostCheckpointOp {
                    None,
                    Clear,
                    Persist(Option<(checkpoint::PersistedBootstrapCheckpoint, std::path::PathBuf)>),
                }
                let mut post_ckpt = PostCheckpointOp::None;
                let mut pending_commit: Option<BootstrapSessionState> = None;
                if let Ok(read_guard) = ctx_bg.session.read() {
                    let is_same_job = read_guard
                        .execution
                        .as_ref()
                        .is_some_and(|e| e.job_id == job_id_bg && e.status == "running");
                    if is_same_job {
                        let mut s = read_guard.clone();
                        drop(read_guard);
                        let is_dryrun_policy_pause = spec.dry_run && had_dryrun_policy_conflict;
                        let is_handoff_pause = failure_diag.as_ref().is_some_and(|d| d.is_handoff);
                        if let Some(ref mut exec) = s.execution {
                            exec.finished_at = Some(finished_at.clone());
                            exec.exit_code = Some(effective_code);
                            exec.log_tail = log_tail.clone();
                            exec.error_code = effective_err_code.clone();
                            exec.console_url = parsed_url.clone();
                            exec.status = if effective_code == 0 {
                                String::from("succeeded")
                            } else {
                                String::from("failed")
                            };
                            if effective_code == 0 {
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
                                let failed_st = if is_dryrun_policy_pause {
                                    Some(String::from("providers_rg"))
                                } else {
                                    resolve_failed_stage(
                                        &decision_install_target,
                                        exec.current_stage.as_deref(),
                                        &exec.completed_stages,
                                        &exec.skipped_stages,
                                        exec.resume_from_stage.as_deref(),
                                        &log_tail,
                                    )
                                };
                                if let Some(ref st_id) = failed_st {
                                    for t in &mut exec.stage_timings {
                                        if t.id == *st_id {
                                            t.status = String::from(
                                                if is_handoff_pause || is_dryrun_policy_pause {
                                                    "blocked"
                                                } else {
                                                    "failed"
                                                },
                                            );
                                            t.finished_at = Some(finished_at.clone());
                                        } else if t.status == "active" {
                                            t.status = String::from("pending");
                                            t.started_at = None;
                                            t.finished_at = None;
                                        }
                                    }
                                }
                                exec.current_stage = None;
                                exec.failed_stage = failed_st;
                            }
                        }
                        if effective_code == 0 {
                            s.last_failure_diagnosis = None;
                            s.push_log("info", "execute", "Bootstrap execution completed cleanly.");
                            if !spec.dry_run && parsed_url.is_some() {
                                s.phase = String::from("ready");
                                s.deployment_ready = true;
                                s.console_url = parsed_url;
                                s.error_code = None;
                                s.restored_checkpoint = None;
                                post_ckpt = PostCheckpointOp::Clear;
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
                                    crate::hub_azure_update::record_bootstrap_completion(
                                        &ctx_bg.hub,
                                        &decision_rg,
                                        decision_sub_id.as_deref().unwrap_or(""),
                                        &decision_region,
                                        &decision_runtime,
                                        &decision_db,
                                        &decision_edition,
                                        decision_release_version.as_deref(),
                                        decision_release_channel.as_deref(),
                                        s.console_url.as_deref(),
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
                                    post_ckpt = PostCheckpointOp::Persist(
                                        checkpoint::snapshot_for_persist(&s, ctx_bg.checkpoint_path.as_deref()),
                                    );
                                }
                            }
                            record_bootstrap_audit(&ctx_bg.hub, "bootstrap_exec_succeeded", &job_id_bg);
                        } else {
                            s.phase = String::from(
                                if is_handoff_pause || is_dryrun_policy_pause {
                                    "blocked"
                                } else {
                                    "failed"
                                },
                            );
                            s.deployment_ready = false;
                            s.error_code = if is_handoff_pause {
                                failure_diag
                                    .as_ref()
                                    .map(|d| d.category.clone())
                                    .or(effective_err_code)
                            } else {
                                effective_err_code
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
                                    if is_dryrun_policy_pause {
                                        "Dry-run policy preflight check"
                                    } else if is_handoff_pause {
                                        "Admin handoff checkpoint"
                                    } else {
                                        "Failure"
                                    },
                                    diag.category,
                                    diag.retryable,
                                    stage_label,
                                    diag.remediation
                                );
                                if let Some(ref detail) = diag.error_detail {
                                    diag_log.push_str(&format!("\nDetail: {detail}"));
                                }
                                s.push_log(
                                    if is_handoff_pause || is_dryrun_policy_pause {
                                        "warn"
                                    } else {
                                        "error"
                                    },
                                    "execute",
                                    &diag_log,
                                );
                                s.message = if is_dryrun_policy_pause {
                                    format!(
                                        "Dry-run detected an Azure Policy conflict (0 Azure changes): {}",
                                        diag.remediation
                                    )
                                } else if is_handoff_pause {
                                    format!(
                                        "Admin handoff required ({}{}): {}",
                                        diag.category, stage_label, diag.remediation
                                    )
                                } else {
                                    format!(
                                        "Bootstrap execution failed (exit_code={effective_code}, category={}{}): {}",
                                        diag.category, stage_label, diag.remediation
                                    )
                                };
                            } else {
                                s.message = format!(
                                    "Bootstrap execution failed (exit_code={effective_code}{}). Inspect execution log tail before resuming.",
                                    stage_label
                                );
                            }
                            record_bootstrap_audit(
                                &ctx_bg.hub,
                                if is_dryrun_policy_pause {
                                    "bootstrap_dryrun_policy_blocked"
                                } else if is_handoff_pause {
                                    "bootstrap_handoff_required"
                                } else {
                                    "bootstrap_exec_failed"
                                },
                                &job_id_bg,
                            );
                            if !spec.dry_run {
                                post_ckpt = PostCheckpointOp::Persist(
                                    checkpoint::snapshot_for_persist(&s, ctx_bg.checkpoint_path.as_deref()),
                                );
                            }
                        }
                        pending_commit = Some(s);
                    }
                }
                match post_ckpt {
                    PostCheckpointOp::None => {}
                    PostCheckpointOp::Clear => {
                        checkpoint::clear_persisted_async(
                            ctx_bg.checkpoint_path.clone(),
                            Arc::clone(&ctx_bg.checkpoint_io_lock),
                        )
                        .await;
                    }
                    PostCheckpointOp::Persist(snap) => {
                        checkpoint::persist_checkpoint_async(
                            snap,
                            Arc::clone(&ctx_bg.checkpoint_io_lock),
                        )
                        .await;
                    }
                }
                if let Some(next_s) = pending_commit {
                    if let Ok(mut guard) = ctx_bg.session.write() {
                        let still_same_job = guard
                            .execution
                            .as_ref()
                            .is_some_and(|e| e.job_id == job_id_bg && e.status == "running");
                        if still_same_job {
                            *guard = next_s;
                        }
                    }
                }
                ctx_bg.clear_active_task_if_matches(task_id);
            });
            ctx.set_active_task(task_id, handle);
            drop(guard);
            (
                json_resp(StatusCode::OK, &payload_resp),
                CheckpointIoOp::Persist(start_ckpt_snap),
            )
        }
        Err(code) => {
            drop(ephemeral_stencil_guard);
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
            (
                json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub)),
                CheckpointIoOp::None,
            )
        }
    }
}

#[cfg(test)]
#[path = "hub_bootstrap_resume_tests.rs"]
mod tests;
