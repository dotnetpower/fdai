// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    /// Absent in checkpoints saved before egress profiles existed; such plans keep their network.
    #[serde(default)]
    pub egress: EgressProfile,
    /// Absent in checkpoints saved before the read scope was selectable; the default is unchanged.
    #[serde(default)]
    pub observe: ObserveProfile,
    /// Absent in checkpoints saved before the installer could create an AI account.
    #[serde(default)]
    pub ai_model: AiModelMode,
    /// Whether the installer tells the Release Hub about this installation. Chosen with the approval, so a
    /// resumed run keeps it. `None` leaves it to the installer.
    #[serde(default)]
    pub installation_report: Option<bool>,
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
    /// Policy-derived deploy argv frozen at review/approval (`None` = legacy checkpoint).
    #[serde(default)]
    pub policy_argv_overrides: Option<Vec<String>>,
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
            egress: EgressProfile::default(),
            observe: ObserveProfile::default(),
            ai_model: AiModelMode::default(),
            installation_report: None,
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
            policy_argv_overrides: None,
        }
    }
}

pub(super) enum CheckpointIoOp {
    None,
    Clear,
    Persist(Option<Box<(checkpoint::PersistedBootstrapCheckpoint, std::path::PathBuf)>>),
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
                checkpoint::persist_checkpoint_async(snap.map(|s| *s), Arc::clone(&ctx.checkpoint_io_lock))
                    .await;
            }
        }
    }
}

#[cfg(test)]
pub(super) fn handle_reset_or_cancel_action(
    ctx: &Arc<BootstrapContext>,
    guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    action: &str,
) -> (Response, CheckpointIoOp) {
    handle_reset_or_cancel_action_with_options(ctx, guard, action, false)
}

pub(super) fn handle_reset_or_cancel_action_with_options(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    action: &str,
    clear_target: bool,
) -> (Response, CheckpointIoOp) {
    if action == "cancel" {
        // A stop can arrive just after a network test ended. It must not turn a failed run into a stopped one.
        let ended_test = guard.phase == "failed" && guard.network_test.after_run.is_some();
        if !guard.is_busy() && (ended_test || matches!(guard.phase.as_str(), "ready" | "idle" | "review")) {
            return (
                json_resp(
                    StatusCode::CONFLICT,
                    &json!({"error": "no_active_execution"}),
                ),
                CheckpointIoOp::None,
            );
        }
        if stop::live_orphan_child(&guard).is_some() {
            return stop::handle_kill_orphan_action(ctx, guard);
        }
        if network_test::cancel_running(ctx, &mut guard) {
            let resp_val = render_status_payload(&guard, &ctx.hub);
            return (json_resp(StatusCode::OK, &resp_val), CheckpointIoOp::None);
        }
        ctx.abort_active_task();
        guard.bump_generation();
        let in_flight = stop::mark_execution_stopped(&mut guard, "cancelled", "operator_cancelled");
        guard.phase = String::from("interrupted");
        guard.action = Some(String::from("cancel"));
        guard.message = String::from("Bootstrap execution cancelled by operator.");
        guard.push_log("warn", "cancel", "Bootstrap execution cancelled by operator.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_exec_cancelled", "operator_cancelled");
        let ckpt_snap = checkpoint::snapshot_for_persist(&guard, ctx.checkpoint_path.as_deref());
        let mut resp_val = render_status_payload(&guard, &ctx.hub);
        resp_val["stop_summary"] =
            stop::stop_summary_json(&guard, in_flight.as_deref(), "operator_cancelled");
        return (
            json_resp(StatusCode::OK, &resp_val),
            CheckpointIoOp::Persist(ckpt_snap.map(Box::new)),
        );
    }

    if let Some(info) = stop::live_orphan_child(&guard) {
        return (
            json_resp(StatusCode::CONFLICT, &stop::orphan_running_error(&info)),
            CheckpointIoOp::None,
        );
    }
    let was_ready = guard.phase == "ready" || guard.deployment_ready;
    ctx.abort_active_task();
    guard.bump_generation();
    guard.phase = String::from("idle");
    guard.action = None;
    guard.bind_execution = None;
    guard.network_test = network_test::NetworkTestState::default();
    guard.dry_run = None;
    guard.request_id = None;
    guard.error_code = None;
    guard.console_url = None;
    guard.deployment_ready = false;
    guard.hub_entra_bound = false;
    guard.review = None;
    guard.review_id = None;
    guard.review_nonce = None;
    guard.review_expires_at_unix = None;
    guard.last_failure_diagnosis = None;
    guard.handoff_verification = None;
    guard.retained_plan = None;
    guard.execution = None;
    guard.restored_checkpoint = None;
    if was_ready || clear_target {
        guard.clear_per_environment_target_overrides();
        // The rules stay for the next installation. Exact names belong to the finished one.
        saved_names::restore(&mut guard, !was_ready);
    }
    guard.message = String::from(
        "Bootstrap setup reset. Select your runtime and database placement to begin.",
    );
    guard.push_log("info", "reset", "Bootstrap setup session reset by operator.");
    let resp_val = render_status_payload(&guard, &ctx.hub);
    (json_resp(StatusCode::OK, &resp_val), CheckpointIoOp::Clear)
}

/// Whether an installed Console still waits for its Entra app or client secret. The run then keeps its
/// plan, and continuing it adds the sign-in.
pub(super) fn sign_in_unfinished(s: &BootstrapSessionState) -> bool {
    s.deployment_ready
        && s.install_target == "console"
        && s.retained_plan.is_some()
        && s.execution.as_ref().is_some_and(|e| {
            !e.dry_run
                && crate::hub_bootstrap_whitelist::extract_network_actuals(&e.log_tail)
                    .and_then(|a| a.owner_role_handoff)
                    .is_some_and(|h| h.continue_required)
        })
}

pub(super) fn handle_resume_action(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    payload: &serde_json::Map<String, Value>,
) -> (Response, CheckpointIoOp) {
    if let Some(holder) = ctx.checkpoint_path.as_deref().and_then(lease::foreign_live_lease) {
        return (
            json_resp(StatusCode::CONFLICT, &lease::busy_error_json(&holder)),
            CheckpointIoOp::None,
        );
    }
    stop::settle_finished_orphan(&mut guard);
    if let Some(info) = stop::live_orphan_child(&guard) {
        return (
            json_resp(StatusCode::CONFLICT, &stop::orphan_running_error(&info)),
            CheckpointIoOp::None,
        );
    }
    if guard.error_code.as_deref() == Some(always_on::BIND_FAILED_ERROR)
        && guard
            .bind_execution
            .as_ref()
            .is_some_and(|b| b.status == "failed")
    {
        return (
            json_resp(
                StatusCode::CONFLICT,
                &json!({
                    "error": "bind_failure_not_resumable",
                    "actions": ["bind_hub_entra"],
                    "message": "The Phase-2 Entra bind failed on its own job; the Hub deployment is unchanged. Fix the bind cause and run Bind Entra again instead of resuming the deploy plan.",
                    "message_ko": "Phase-2 Entra 연결이 별도 작업에서 실패했으며 Hub 배포는 변경되지 않았습니다. 배포 계획을 재개하지 말고 원인을 해결한 뒤 'Entra 연결'을 다시 실행하세요.",
                }),
            ),
            CheckpointIoOp::None,
        );
    }
    if guard.is_busy() {
        return (
            json_resp(
                StatusCode::CONFLICT,
                &json!({"error": "execution_already_running"}),
            ),
            CheckpointIoOp::None,
        );
    }
    let finish_sign_in = guard.phase == "ready" && sign_in_unfinished(&guard);
    let resumable_pair = match (guard.retained_plan.as_ref(), guard.execution.as_ref()) {
        (Some(plan), Some(exec))
            if finish_sign_in
                || matches!(guard.phase.as_str(), "failed" | "blocked" | "interrupted")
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
        } else if finish_sign_in {
            Some(String::from("entra_app"))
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
        match EgressProfile::from_payload(payload) {
            // The spoke, its route and its peering already follow the approved plan.
            Ok(Some(requested)) if requested != plan.egress => {
                return (
                    json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "egress_immutable_on_resume"}),
                    ),
                    CheckpointIoOp::None,
                );
            }
            Ok(_) => {}
            Err(code) => {
                return (
                    json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                    CheckpointIoOp::None,
                );
            }
        }
        match ObserveProfile::from_payload(payload) {
            // The operator approved the read scope. Another scope needs another review.
            Ok(Some(requested)) if requested != plan.observe => {
                return (
                    json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "observe_scope_immutable_on_resume"}),
                    ),
                    CheckpointIoOp::None,
                );
            }
            Ok(_) => {}
            Err(code) => {
                return (
                    json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
                    CheckpointIoOp::None,
                );
            }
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
                && !combined_done.is_empty()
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
                            && combined_done.iter().any(|s| {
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
                        // A private network needs an outbound path that this plan never reviewed
                        // or tested, so the switch goes through a new plan.
                        if plan.network_access_mode == "public" {
                            return (
                                json_resp(
                                    StatusCode::UNPROCESSABLE_ENTITY,
                                    &json!({"error": "network_change_needs_new_plan"}),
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
                        if valid_net == "public" {
                            next.egress = EgressProfile::default();
                            plan.egress = EgressProfile::default();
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
        if !plan.egress.accepts_allowed_cidrs(&plan.network_access_mode) {
            next.console_allowed_cidrs = None;
            plan.console_allowed_cidrs = None;
        }
        if plan_recompute_needed {
            if let Ok(sel) = validate_bootstrap_matrix(
                &plan.runtime_platform,
                &plan.database_placement,
                &plan.deployment_mode,
                &plan.region,
            ) {
                plan.planned_resources = target_names::planned_resources_for(
                    &plan.install_target,
                    &sel,
                    plan.subscription_id.as_deref(),
                    next.resource_group.as_deref(),
                    plan.vnet_name.as_deref(),
                    plan.vnet_cidr.as_deref(),
                    &plan.network_access_mode,
                    &plan.naming,
                    plan.hub_app_name.as_deref(),
                );
                plan.ai_model.filter_planned(&mut plan.planned_resources);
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
    let after_idx = stages.iter().position(|st| st.id == after_stage_id);
    let start_search = after_idx.map(|i| i + 1).unwrap_or(0);
    // Normalize stage timings monotonically around `after_stage_id`: any earlier stage still
    // marked `active` finished implicitly, and any later unverified (`started_at: None`)
    // `completed` stage resets to `pending` so sequential advancement never skips over it.
    if let Some(ai) = after_idx {
        for t in &mut exec.stage_timings {
            if let Some(ti) = stages.iter().position(|st| st.id == t.id) {
                if ti < ai && t.status == "active" {
                    t.status = String::from("completed");
                    if t.started_at.is_none() {
                        t.started_at = Some(now.to_string());
                    }
                    if t.finished_at.is_none() {
                        t.finished_at = Some(now.to_string());
                    }
                } else if ti > ai && t.status == "completed" && t.started_at.is_none() {
                    t.status = String::from("pending");
                    t.finished_at = None;
                }
            }
        }
    }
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

pub(super) fn apply_stage_progress_event(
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
            // A stage that waits for the network repeats its marker, which is no news for the operator.
            let repeated = exec.current_stage.as_deref() == Some(st_id.as_str())
                && exec.stage_timings.iter().any(|t| t.id == st_id && t.status == "active" && t.started_at.is_some());
            exec.current_stage = Some(st_id.clone());
            let target_idx = stages.iter().position(|st| st.id == st_id);
            for t in &mut exec.stage_timings {
                let t_idx = stages.iter().position(|st| st.id == t.id);
                if t.id == st_id {
                    t.status = String::from("active");
                    if t.started_at.is_none() {
                        t.started_at = Some(now.clone());
                    }
                    t.finished_at = None;
                } else if let (Some(ti), Some(cur_i)) = (target_idx, t_idx) {
                    if cur_i < ti && t.status == "active" {
                        // Earlier stage finished implicitly when a later stage started.
                        t.status = String::from("completed");
                        if t.started_at.is_none() {
                            t.started_at = Some(now.clone());
                        }
                        if t.finished_at.is_none() {
                            t.finished_at = Some(now.clone());
                        }
                    } else if t.status == "active"
                        || (cur_i > ti && t.status == "completed" && t.started_at.is_none())
                    {
                        // Never leave a later stage active or unverified-completed below an active stage.
                        t.status = String::from("pending");
                        t.started_at = None;
                        t.finished_at = None;
                    }
                } else if t.status == "active" {
                    t.status = String::from("pending");
                    t.started_at = None;
                    t.finished_at = None;
                }
            }
            let idx = target_idx.map(|i| i + 1).unwrap_or(1);
            let title = find_deploy_stage(&install_target, &st_id)
                .map(|m| m.title)
                .unwrap_or(st_id.as_str());
            s.message = format!("[{idx}/{total}] {title} ({job_id})");
            if !repeated {
                s.push_log("info", "stage", &format!("Stage started: {st_id} ({title})"));
            }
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

/// Freezes the reviewed target as an execution plan. Values come from the review; the session only
/// fills fields that an older review does not carry.
pub(super) fn plan_from_review(
    guard: &BootstrapSessionState,
    hub: &LifecycleHubState,
    review: &Value,
    live_apply_requested: bool,
) -> RetainedExecutionPlan {
    let rev_str = |k: &str| {
        review
            .get("target")
            .and_then(|t| t.get(k))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let runtime_platform = rev_str("runtime_platform").unwrap_or_else(|| guard.runtime_platform.clone());
    let region = rev_str("region").unwrap_or_else(|| guard.region.clone());
    let (active_sub_id, _) = guard.target_subscription();
    let subscription_id = rev_str("subscription_id").or(active_sub_id);
    let policy_overrides: Vec<String> = review
        .get("policy_argv_overrides")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let resource_group = rev_str("resource_group").unwrap_or_else(|| {
        guard.effective_resource_group_for(&runtime_platform, &region, subscription_id.as_deref()).0
    });
    let net = network::extract_decision_network_fields(review, guard);
    let hub_fields = always_on::extract_decision_hub_fields(review, guard);
    RetainedExecutionPlan {
        request_id: guard.request_id.clone().unwrap_or_default(),
        review_id: guard.review_id.clone().unwrap_or_default(),
        install_target: hub_fields.install_target,
        database_placement: rev_str("database_placement").unwrap_or_else(|| guard.database_placement.clone()),
        deployment_mode: rev_str("deployment_mode").unwrap_or_else(|| guard.deployment_mode.clone()),
        resource_group_is_custom: review
            .pointer("/target/resource_group_mode")
            .and_then(Value::as_str)
            .is_some_and(|m| m == "custom")
            || guard.resource_group.as_deref().is_some_and(|s| !s.trim().is_empty()),
        resource_tags: review
            .pointer("/target/resource_tags")
            .and_then(|v| crate::hub_bootstrap_tags::parse_resource_tags_value(v).ok())
            .unwrap_or_else(|| guard.resource_tags.clone()),
        vnet_name: review.pointer("/target/vnet_name").and_then(Value::as_str).map(str::to_string),
        vnet_cidr: review.pointer("/target/vnet_cidr").and_then(Value::as_str).map(str::to_string),
        network_access_mode: net.network_access_mode,
        private_dns_mode: net.private_dns_mode,
        private_dns_resource_group: net.private_dns_resource_group,
        console_allowed_cidrs: net.console_allowed_cidrs,
        egress: net.egress,
        observe: ObserveProfile::from_review_target(review.get("target"), &guard.observe),
        ai_model: AiModelMode::from_review_target(review.get("target"), guard.ai_model),
        installation_report: None,
        console_entra_app_id: rev_str("console_entra_app_id").or_else(|| guard.console_entra_app_id.clone()),
        console_owner_id: rev_str("console_owner_id").or_else(|| guard.console_owner_id.clone()),
        naming: review
            .get("naming")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_else(|| guard.naming.clone()),
        planned_resources: review
            .get("planned_resources")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default(),
        release_hub_url: rev_str("release_hub_url").unwrap_or_else(|| resolve_effective_release_hub_url(guard, hub)),
        release_version: rev_str("release_version").or_else(|| guard.release_version.clone()),
        release_channel: rev_str("release_channel").or_else(|| guard.release_channel.clone()),
        edition: rev_str("edition").unwrap_or_else(|| guard.edition.clone()),
        default_lang: rev_str("default_lang").unwrap_or_else(|| guard.default_lang.clone()),
        stencil_profile_json: guard.stencil_profile_json.clone(),
        hub_app_name: hub_fields.hub_app_name,
        hub_image: hub_fields.hub_image,
        hub_entra_tenant_id: hub_fields.entra_tid,
        hub_entra_client_id: hub_fields.entra_cid,
        hub_entra_operator_scope: hub_fields.entra_scope,
        hub_entra_operator_ids: hub_fields.entra_oids,
        hub_entra_inline: hub_fields.entra_inline,
        live_apply_requested,
        policy_argv_overrides: Some(crate::hub_bootstrap_policy_inspector::sanitize_policy_argv_overrides(
            &policy_overrides,
        )),
        runtime_platform,
        region,
        subscription_id,
        resource_group,
    }
}

/// Builds the deploy command of a plan. The network test and the deployment share it, so both act
/// on the same names, region and subscription.
pub(super) fn exec_spec_for_plan(
    plan: &RetainedExecutionPlan,
    stencil_profile_path: Option<&std::path::Path>,
) -> Result<crate::hub_bootstrap_exec::ExecCommandSpec, &'static str> {
    if plan.install_target == "lifecycle-hub" {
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
            egress: Some(&plan.egress),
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
            egress: Some(&plan.egress),
            observe: Some(&plan.observe),
            ai_model: Some(plan.ai_model),
            installation_report: plan.installation_report,
            console_entra_app_id: plan.console_entra_app_id.as_deref(),
            console_owner_id: plan.console_owner_id.as_deref(),
            naming: Some(&plan.naming),
            planned_resources: Some(&plan.planned_resources),
            release_hub_url: Some(&plan.release_hub_url),
            release_version: plan.release_version.as_deref(),
            release_channel: plan.release_channel.as_deref(),
            edition: Some(&plan.edition),
            default_lang: Some(&plan.default_lang),
            stencil_profile_path,
            live_apply_requested: plan.live_apply_requested,
        })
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

    let exec_spec_res = exec_spec_for_plan(&plan, ephemeral_stencil_guard.as_ref().map(|g| g.path()));

    let policy_inspection_opt = guard
        .permissions_probe
        .as_ref()
        .and_then(|p| p.policy_inspection.as_ref())
        .cloned();
    let exec_spec_res = exec_spec_res.and_then(|mut spec| {
        if plan.install_target != "lifecycle-hub" {
            match plan.policy_argv_overrides.as_deref() {
                Some(frozen) => crate::hub_bootstrap_policy_inspector::append_policy_argv_overrides(
                    &mut spec.argv,
                    frozen,
                ),
                None => crate::hub_bootstrap_policy_inspector::apply_policy_inspection_argv_overrides(
                    &mut spec.argv,
                    &plan.runtime_platform,
                    &plan.database_placement,
                    policy_inspection_opt.as_ref(),
                ),
            }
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

    let lease_res = match (exec_spec_res.as_ref(), ctx.checkpoint_path.as_deref()) {
        (Ok(spec), Some(path)) if !spec.dry_run => lease::acquire(path, &job_id).map(Some),
        _ => Ok(None),
    };
    let lease_guard = match lease_res {
        Ok(g) => g,
        Err(holder) => {
            drop(ephemeral_stencil_guard);
            guard.phase = String::from("blocked");
            guard.error_code = Some(String::from("bootstrap_checkpoint_locked"));
            let body = lease::busy_error_json(&holder);
            guard.message = body["message"].as_str().unwrap_or_default().to_string();
            let msg = guard.message.clone();
            guard.push_log("error", "execute", &msg);
            let mut payload = render_status_payload(&guard, &ctx.hub);
            payload["lease"] = body["lease"].clone();
            return (json_resp(StatusCode::CONFLICT, &payload), CheckpointIoOp::None);
        }
    };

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
            // Deploy scripts always walk stages sequentially from stage 1 even on `--resume-from`,
            // emitting `FDAI_STAGE_SKIPPED` for healthy prior stages or `FDAI_STAGE_START` if drift
            // requires repair. Initialize live stage timings sequentially from stage 1 so the UI
            // never falsely shows a later stage active during earlier prechecks or jumps backward.
            let initial_stage_id = deploy_stages_for_target(&plan.install_target)
                .first()
                .map(|st| st.id.to_string());
            let mut initial_stage_timings = init_stage_timings(&plan.install_target, &[]);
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
                job_kind: String::from("deploy"),
                child_process: None,
                notes: Vec::new(),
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
            let skip_live_az_probe = {
                #[cfg(test)]
                {
                    ctx.test_script_override.is_some()
                }
                #[cfg(not(test))]
                {
                    false
                }
            };
            let inputs = finalize::JobInputs {
                job_id: job_id.clone(),
                task_id,
                plan: plan.clone(),
                spec,
                serial,
                cached_policy: policy_inspection_opt.clone(),
                skip_live_az_probe,
                stencil_guard: ephemeral_stencil_guard,
                lease: lease_guard,
            };
            let handle = tokio::spawn(finalize::run_execution_job(Arc::clone(ctx), inputs));
            ctx.set_active_task(task_id, handle);
            drop(guard);
            (
                json_resp(StatusCode::OK, &payload_resp),
                CheckpointIoOp::Persist(start_ckpt_snap.map(Box::new)),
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
            if code == "deploy_assets_missing" {
                if let Ok(resolved) = crate::hub_bootstrap_exec::resolve_deploy_script() {
                    let rt = if plan.runtime_platform == "aks" { "aks" } else { "aca" };
                    let (en, _ko) = crate::hub_bootstrap_assets::describe_missing_console_assets(&resolved.path, rt);
                    guard.message.push(' ');
                    guard.message.push_str(&en);
                }
            }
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
