//! Always-on Lifecycle Hub (ACA) bootstrap options and Phase 2 Entra Operator Auth handoff.

use super::*;

fn parse_optional_field(
    payload: &Map<String, Value>,
    key: &str,
    err_code: &'static str,
    validate: impl FnOnce(&str) -> Result<String, &'static str>,
) -> Result<Option<Option<String>>, &'static str> {
    let Some(val) = payload.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(Some(None));
    }
    let Some(raw) = val.as_str() else {
        return Err(err_code);
    };
    let clean = validate(raw)?;
    Ok(Some(if clean.is_empty() { None } else { Some(clean) }))
}

pub(super) fn apply_hub_target_fields(
    guard: &mut BootstrapSessionState,
    payload: &Map<String, Value>,
) -> Result<(), &'static str> {
    if let Some(v) = parse_optional_field(
        payload,
        "hub_app_name",
        "invalid_hub_app_name",
        validate_optional_hub_app_name,
    )? {
        guard.hub_app_name = v;
    }
    if let Some(v) = parse_optional_field(
        payload,
        "hub_image",
        "invalid_hub_image",
        validate_optional_hub_image,
    )? {
        guard.hub_image = v;
    }
    if let Some(v) = parse_optional_field(
        payload,
        "hub_entra_tenant_id",
        "invalid_entra_tenant_id",
        |s| validate_optional_uuid(s, "invalid_entra_tenant_id"),
    )? {
        guard.hub_entra_tenant_id = v;
    }
    if let Some(v) = parse_optional_field(
        payload,
        "hub_entra_client_id",
        "invalid_entra_client_id",
        |s| validate_optional_uuid(s, "invalid_entra_client_id"),
    )? {
        guard.hub_entra_client_id = v;
    }
    if let Some(v) = parse_optional_field(
        payload,
        "hub_entra_operator_scope",
        "invalid_entra_operator_scope",
        validate_optional_operator_scope,
    )? {
        guard.hub_entra_operator_scope = v;
    }
    if let Some(v) = parse_optional_field(
        payload,
        "hub_entra_operator_ids",
        "invalid_entra_operator_ids",
        |s| validate_optional_uuid_list(s, "invalid_entra_operator_ids"),
    )? {
        guard.hub_entra_operator_ids = v;
    }
    if guard.hub_entra_tenant_id.is_some() != guard.hub_entra_client_id.is_some() {
        return Err("entra_tenant_and_client_must_be_paired");
    }
    Ok(())
}

pub(super) struct DecisionHubFields {
    pub install_target: String,
    pub hub_app_name: Option<String>,
    pub hub_image: Option<String>,
    pub entra_tid: Option<String>,
    pub entra_cid: Option<String>,
    pub entra_scope: Option<String>,
    pub entra_oids: Option<String>,
    pub entra_inline: bool,
}

pub(super) fn extract_decision_hub_fields(
    review: &Value,
    guard: &BootstrapSessionState,
) -> DecisionHubFields {
    let field = |k: &str| {
        review
            .get("target")
            .and_then(|t| t.get(k))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let install_target = field("install_target").unwrap_or_else(|| guard.install_target.clone());
    let hub_app_name = field("hub_app_name").or_else(|| guard.hub_app_name.clone());
    let hub_image = field("hub_image").or_else(|| guard.hub_image.clone());
    let entra_tid = field("hub_entra_tenant_id").or_else(|| guard.hub_entra_tenant_id.clone());
    let entra_cid = field("hub_entra_client_id").or_else(|| guard.hub_entra_client_id.clone());
    let entra_scope =
        field("hub_entra_operator_scope").or_else(|| guard.hub_entra_operator_scope.clone());
    let entra_oids =
        field("hub_entra_operator_ids").or_else(|| guard.hub_entra_operator_ids.clone());
    let entra_inline = entra_tid.is_some() && entra_cid.is_some();
    DecisionHubFields {
        install_target,
        hub_app_name,
        hub_image,
        entra_tid,
        entra_cid,
        entra_scope,
        entra_oids,
        entra_inline,
    }
}

pub(super) fn handle_bind_hub_entra(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    payload: &Map<String, Value>,
) -> Response {
    if guard.execution.as_ref().is_some_and(|e| e.status == "running") {
        return json_resp(
            StatusCode::CONFLICT,
            &json!({"error": "execution_already_running"}),
        );
    }
    let tid_raw = payload
        .get("entra_tenant_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let cid_raw = payload
        .get("entra_client_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let tid = match validate_optional_uuid(tid_raw, "invalid_entra_tenant_id") {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => {
            return json_resp(
                StatusCode::UNPROCESSABLE_ENTITY,
                &json!({"error": "entra_tenant_and_client_required"}),
            );
        }
        Err(code) => {
            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
        }
    };
    let cid = match validate_optional_uuid(cid_raw, "invalid_entra_client_id") {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => {
            return json_resp(
                StatusCode::UNPROCESSABLE_ENTITY,
                &json!({"error": "entra_tenant_and_client_required"}),
            );
        }
        Err(code) => {
            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
        }
    };
    let scope = match payload.get("entra_operator_scope").and_then(Value::as_str) {
        Some(raw) => match validate_optional_operator_scope(raw) {
            Ok(v) if !v.is_empty() => Some(v),
            Ok(_) => None,
            Err(code) => {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
        },
        None => None,
    };
    let oids = match payload.get("entra_operator_ids").and_then(Value::as_str) {
        Some(raw) => match validate_optional_uuid_list(raw, "invalid_entra_operator_ids") {
            Ok(v) if !v.is_empty() => Some(v),
            Ok(_) => None,
            Err(code) => {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
        },
        None => None,
    };
    let (active_sub_id, _) = guard.active_subscription();
    let rg = match payload.get("resource_group").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match validate_azure_resource_group(raw) {
            Ok(v) => v,
            Err(code) => {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
        },
        _ => {
            guard.install_target = String::from("lifecycle-hub");
            guard
                .effective_resource_group_for("container-apps", &guard.region, active_sub_id.as_deref())
                .0
        }
    };
    let app_name = match payload.get("hub_app_name").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match validate_optional_hub_app_name(raw) {
            Ok(v) => v,
            Err(code) => {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
        },
        _ => guard.effective_hub_app_name(&guard.region, active_sub_id.as_deref()),
    };
    let execute_live = payload
        .get("execute_live")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    guard.install_target = String::from("lifecycle-hub");
    guard.hub_app_name = Some(app_name.clone());
    guard.hub_entra_tenant_id = Some(tid.clone());
    guard.hub_entra_client_id = Some(cid.clone());
    guard.hub_entra_operator_scope = scope.clone();
    guard.hub_entra_operator_ids = oids.clone();

    let spec = match prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
        region: &guard.region,
        database_placement: &guard.database_placement,
        deployment_mode: Some(&guard.deployment_mode),
        subscription_id: active_sub_id.as_deref(),
        resource_group: Some(&rg),
        resource_tags: None,
        vnet_name: guard.vnet_name.as_deref(),
        vnet_cidr: guard.vnet_cidr.as_deref(),
        network_access_mode: Some(&guard.network_access_mode),
        private_dns_mode: Some(&guard.private_dns_mode),
        private_dns_resource_group: guard.private_dns_resource_group.as_deref(),
        allowed_cidrs: guard.console_allowed_cidrs.as_deref(),
        naming: None,
        planned_resources: None,
        hub_app_name: Some(&app_name),
        hub_image: None,
        release_hub_url: None,
        entra_tenant_id: Some(&tid),
        entra_client_id: Some(&cid),
        entra_operator_scope: scope.as_deref(),
        entra_operator_ids: oids.as_deref(),
        bind_entra_only: true,
        live_apply_requested: execute_live,
    }) {
        Ok(s) => s,
        Err(code) => {
            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
        }
    };
    let job_id = format!("job-{}", generate_hex_random(6));
    let preview = format!("{} {}", spec.script_path.display(), spec.argv.join(" "));
    let started_at = format_unix_rfc3339(now_unix_secs());
    guard.action = Some(String::from("bind_hub_entra"));
    guard.error_code = None;
    guard.phase = String::from("working");
    guard.message = if spec.dry_run {
        format!("Verifying Phase 2 Entra binding plan for {app_name} in {rg} ({job_id}).")
    } else {
        format!("Binding Entra operator auth onto {app_name} in {rg} ({job_id})...")
    };
    let start_log = guard.message.clone();
    guard.push_log("info", "bind_hub_entra", &start_log);
    guard.execution = Some(BootstrapExecutionRecord {
        job_id: job_id.clone(),
        request_id: String::from("bind-hub-entra"),
        review_id: String::from("bind-hub-entra"),
        status: String::from("running"),
        dry_run: spec.dry_run,
        install_target: String::from("lifecycle-hub"),
        runtime_platform: String::from("container-apps"),
        database_placement: guard.database_placement.clone(),
        region: guard.region.clone(),
        resource_group: Some(rg.clone()),
        started_at,
        finished_at: None,
        exit_code: None,
        command_preview: preview,
        console_url: guard.console_url.clone(),
        error_code: None,
        log_tail: String::new(),
        current_stage: None,
        completed_stages: Vec::new(),
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: None,
        stage_timings: Vec::new(),
    });
    record_bootstrap_audit(&ctx.hub, "bootstrap_hub_entra_bind_started", &job_id);
    let payload_resp = render_status_payload(&guard, &ctx.hub);
    drop(guard);

    let ctx_bg = Arc::clone(ctx);
    let job_id_bg = job_id.clone();
    let handle = tokio::spawn(async move {
        let (code, log_tail, err_code) =
            run_exec_spec_with_serial(&spec, DEFAULT_EXEC_TIMEOUT_SECS, None).await;
        let parsed_url = extract_verified_console_url(&log_tail);
        let finished_at = format_unix_rfc3339(now_unix_secs());
        if let Ok(mut s) = ctx_bg.session.write() {
            let is_same_job = s
                .execution
                .as_ref()
                .is_some_and(|e| e.job_id == job_id_bg && e.status == "running");
            if is_same_job {
                if let Some(ref mut exec) = s.execution {
                    exec.finished_at = Some(finished_at);
                    exec.exit_code = Some(code);
                    exec.log_tail = log_tail;
                    exec.error_code = err_code.clone();
                    if parsed_url.is_some() {
                        exec.console_url = parsed_url.clone();
                    }
                    exec.status = if code == 0 {
                        String::from("succeeded")
                    } else {
                        String::from("failed")
                    };
                }
                if code == 0 {
                    if let Some(url) = parsed_url {
                        s.console_url = Some(url);
                    }
                    if !spec.dry_run {
                        s.hub_entra_bound = true;
                        s.phase = String::from("ready");
                        s.deployment_ready = true;
                        s.message = format!(
                            "Phase 2 complete: Entra operator auth bound to {app_name}."
                        );
                    } else {
                        s.phase = if s.console_url.is_some() {
                            String::from("ready")
                        } else {
                            String::from("unverified")
                        };
                        s.message = format!(
                            "Phase 2 Entra binding dry-run verified for {app_name}. Enable FDAI_BOOTSTRAP_EXECUTE=1 with live execution to apply."
                        );
                    }
                    let ok_log = s.message.clone();
                    s.push_log("info", "bind_hub_entra", &ok_log);
                    record_bootstrap_audit(
                        &ctx_bg.hub,
                        "bootstrap_hub_entra_bind_succeeded",
                        &job_id_bg,
                    );
                } else {
                    s.phase = String::from("failed");
                    s.error_code = err_code;
                    s.message = format!(
                        "Phase 2 Entra binding failed for {app_name} (exit_code={code})."
                    );
                    let err_log = s.message.clone();
                    s.push_log("error", "bind_hub_entra", &err_log);
                    record_bootstrap_audit(
                        &ctx_bg.hub,
                        "bootstrap_hub_entra_bind_failed",
                        &job_id_bg,
                    );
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
