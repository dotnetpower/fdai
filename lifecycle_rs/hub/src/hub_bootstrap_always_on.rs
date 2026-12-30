// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

/// Network, name and operator options of the shown command. They come from the code that builds the executed command,
/// so both use the same VNet and DNS zones.
pub(super) fn cli_suffix(s: &BootstrapSessionState, vnet_name: Option<&str>, planned: &[PlannedResourceName]) -> String {
    let mut argv = Vec::new();
    let target = LifecycleHubExecTarget {
        database_placement: &s.database_placement,
        vnet_name,
        vnet_cidr: s.vnet_cidr.as_deref(),
        network_access_mode: Some(&s.network_access_mode),
        private_dns_mode: Some(&s.private_dns_mode),
        private_dns_resource_group: s.private_dns_resource_group.as_deref(),
        allowed_cidrs: s.console_allowed_cidrs.as_deref(),
        egress: Some(&s.egress),
        naming: Some(&s.naming),
        planned_resources: Some(planned),
        ..LifecycleHubExecTarget::default()
    };
    // A value that is not valid stops the executed command with its own message.
    let _ = crate::hub_bootstrap_naming::append_lifecycle_hub_network_and_naming_args(&mut argv, &target);
    if s.hub_entra_tenant_id.is_some() && s.hub_entra_client_id.is_some() {
        for (flag, value) in [
            ("--entra-operator-scope", &s.hub_entra_operator_scope),
            ("--entra-operator-ids", &s.hub_entra_operator_ids),
        ] {
            if let Some(value) = value.as_deref().filter(|v| !v.is_empty()) {
                argv.extend([flag.to_string(), value.to_string()]);
            }
        }
    }
    let plain = |a: &str| !a.starts_with('/') && a.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.,:/@=".contains(&b));
    argv.iter().map(|a| if plain(a) { format!(" {a}") } else { format!(" \"{a}\"") }).collect()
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
    if guard.is_busy() {
        return json_resp(
            StatusCode::CONFLICT,
            &json!({"error": "execution_already_running"}),
        );
    }
    let mut next = guard.clone();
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
    let (active_sub_id, _) = next.target_subscription();
    let rg = match payload.get("resource_group").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match validate_azure_resource_group(raw) {
            Ok(v) => v,
            Err(code) => {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
        },
        _ => {
            next.select_install_target("lifecycle-hub");
            next
                .effective_resource_group_for("container-apps", &next.region, active_sub_id.as_deref())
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
        _ => next.effective_hub_app_name(&next.region, active_sub_id.as_deref()),
    };
    let execute_live = payload
        .get("execute_live")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    next.select_install_target("lifecycle-hub");
    next.hub_app_name = Some(app_name.clone());
    next.hub_entra_tenant_id = Some(tid.clone());
    next.hub_entra_client_id = Some(cid.clone());
    next.hub_entra_operator_scope = scope.clone();
    next.hub_entra_operator_ids = oids.clone();

    let spec = match prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
        region: &next.region,
        database_placement: &next.database_placement,
        deployment_mode: Some(&next.deployment_mode),
        subscription_id: active_sub_id.as_deref(),
        resource_group: Some(&rg),
        resource_tags: None,
        vnet_name: next.vnet_name.as_deref(),
        vnet_cidr: next.vnet_cidr.as_deref(),
        network_access_mode: Some(&next.network_access_mode),
        private_dns_mode: Some(&next.private_dns_mode),
        private_dns_resource_group: next.private_dns_resource_group.as_deref(),
        allowed_cidrs: next.console_allowed_cidrs.as_deref(),
        egress: Some(&next.egress),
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
    #[cfg(test)]
    let spec = {
        let mut s = spec;
        if let Some((ref override_path, _)) = ctx.test_script_override {
            s.script_path = override_path.clone();
        }
        s
    };
    let job_id = format!("job-{}", generate_hex_random(6));
    let preview = format!("{} {}", spec.script_path.display(), spec.argv.join(" "));
    let started_at = format_unix_rfc3339(now_unix_secs());
    let prior_phase = prior_phase_before_bind(&next.phase);
    next.bump_generation();
    next.action = Some(String::from("bind_hub_entra"));
    next.error_code = None;
    next.phase = String::from("working");
    next.message = if spec.dry_run {
        format!("Verifying Phase 2 Entra binding plan for {app_name} in {rg} ({job_id}).")
    } else {
        format!("Binding Entra operator auth onto {app_name} in {rg} ({job_id})...")
    };
    let start_log = next.message.clone();
    next.push_log("info", "bind_hub_entra", &start_log);
    next.bind_execution = Some(BootstrapExecutionRecord {
        job_id: job_id.clone(),
        request_id: String::from("bind-hub-entra"),
        review_id: String::from("bind-hub-entra"),
        status: String::from("running"),
        dry_run: spec.dry_run,
        install_target: String::from("lifecycle-hub"),
        runtime_platform: String::from("container-apps"),
        database_placement: next.database_placement.clone(),
        region: next.region.clone(),
        resource_group: Some(rg.clone()),
        started_at,
        finished_at: None,
        exit_code: None,
        command_preview: preview,
        console_url: next.console_url.clone(),
        error_code: None,
        log_tail: String::new(),
        current_stage: None,
        completed_stages: Vec::new(),
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: None,
        stage_timings: Vec::new(),
        job_kind: String::from(BIND_JOB_KIND),
        child_process: None,
        notes: Vec::new(),
    });
    *guard = next;
    record_bootstrap_audit(&ctx.hub, "bootstrap_hub_entra_bind_started", &job_id);
    let payload_resp = render_status_payload(&guard, &ctx.hub);

    let task_id = ctx.next_task_id();
    let ctx_bg = Arc::clone(ctx);
    let job_id_bg = job_id.clone();
    let handle = tokio::spawn(async move {
        let (code, log_tail, err_code) =
            run_exec_spec_with_serial(&spec, DEFAULT_EXEC_TIMEOUT_SECS, None).await;
        let parsed_url = extract_verified_console_url(&log_tail);
        let finished_at = format_unix_rfc3339(now_unix_secs());
        let diag = (code != 0).then(|| classify_bind_failure(&log_tail));
        if let Ok(mut s) = ctx_bg.session.write() {
            let is_same_job = s
                .bind_execution
                .as_ref()
                .is_some_and(|e| e.job_id == job_id_bg && e.status == "running");
            if is_same_job {
                if let Some(ref mut exec) = s.bind_execution {
                    exec.finished_at = Some(finished_at);
                    exec.exit_code = Some(code);
                    exec.log_tail = log_tail;
                    exec.error_code = err_code.clone();
                    if parsed_url.is_some() {
                        exec.console_url = parsed_url.clone();
                    }
                    exec.status = String::from(if code == 0 { "succeeded" } else { "failed" });
                }
                if code == 0 {
                    if let Some(url) = parsed_url {
                        s.console_url = Some(url);
                    }
                    s.error_code = None;
                    if !spec.dry_run {
                        s.hub_entra_bound = true;
                        s.phase = String::from("ready");
                        s.deployment_ready = true;
                        s.last_failure_diagnosis = None;
                        s.message = format!(
                            "Phase 2 complete: Entra operator auth bound to {app_name}."
                        );
                    } else {
                        s.phase = if s.console_url.is_some() {
                            String::from("ready")
                        } else {
                            prior_phase.clone()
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
                    // The Hub deployment itself is unaffected: restore its phase and keep the bind
                    // failure on its own record so Resume never replays the deploy plan for it.
                    s.phase = prior_phase.clone();
                    s.error_code = Some(String::from(BIND_FAILED_ERROR));
                    let category = diag.as_ref().map(|d| d.category.clone()).unwrap_or_default();
                    if let Some(d) = diag.as_ref() {
                        let mut v = serde_json::to_value(d).unwrap_or(Value::Null);
                        if let Some(obj) = v.as_object_mut() {
                            obj.insert(String::from("job_kind"), json!(BIND_JOB_KIND));
                            obj.insert(String::from("job_id"), json!(job_id_bg));
                        }
                        s.last_failure_diagnosis = Some(v);
                    }
                    s.message = format!(
                        "Phase 2 Entra binding failed for {app_name} (exit_code={code}, category={category}). Fix the cause below and click Bind Entra again; the deployed Hub is unchanged."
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
        ctx_bg.clear_active_task_if_matches(task_id);
    });
    ctx.set_active_task(task_id, handle);
    drop(guard);
    json_resp(StatusCode::OK, &payload_resp)
}

pub(super) const BIND_JOB_KIND: &str = "bind_hub_entra";
pub(super) const BIND_FAILED_ERROR: &str = "hub_entra_bind_failed";

/// Captures the pre-bind session phase so dry-run/failed Phase-2 Entra binds restore `"ready"`
/// instead of clobbering it back to `"idle"`.
#[must_use]
fn prior_phase_before_bind(phase: &str) -> String {
    if matches!(phase, "working" | "review") {
        String::from("idle")
    } else {
        phase.to_string()
    }
}

/// Classifies Phase-2 Entra bind failures into `hub_entra_bind_*` diagnosis categories.
pub(super) fn classify_bind_failure(log_text: &str) -> crate::hub_bootstrap_exec::FailureClassification {
    let mut diag = classify_bootstrap_failure(log_text);
    let lower = log_text.to_ascii_lowercase();
    let (cat, retryable, en, ko): (String, bool, String, String) = if lower
        .contains("authorization_requestdenied")
        || lower.contains("insufficient privileges")
    {
        (
            String::from("hub_entra_bind_permission_denied"),
            false,
            String::from("Entra bind was denied: the signed-in identity cannot update the Entra app registration or Easy Auth settings. Have an Entra Application Administrator (app) and Container App Contributor (Hub app) run Bind Entra, then retry."),
            String::from("Entra 연결이 거부되었습니다. 로그인한 ID가 Entra 앱 등록 또는 Easy Auth 설정을 변경할 권한이 없습니다. Entra 애플리케이션 관리자(앱)와 Container App Contributor(Hub 앱) 권한으로 'Entra 연결'을 다시 실행하세요."),
        )
    } else if lower.contains("request_resourcenotfound")
        || (lower.contains("does not exist") && (lower.contains("application") || lower.contains("appid")))
    {
        (
            String::from("hub_entra_bind_app_not_found"),
            false,
            String::from("The Entra client (app) ID was not found in the given tenant. Verify the tenant ID / client ID pair, then retry Bind Entra."),
            String::from("지정한 테넌트에서 Entra 클라이언트(앱) ID를 찾을 수 없습니다. 테넌트 ID / 클라이언트 ID 조합을 확인한 뒤 'Entra 연결'을 다시 실행하세요."),
        )
    } else if lower.contains("resourcenotfound") || lower.contains("was not found") {
        (
            String::from("hub_entra_bind_hub_app_not_found"),
            false,
            String::from("The Lifecycle Hub Container App or resource group was not found. Confirm the Hub app name / resource group (and subscription), then retry Bind Entra."),
            String::from("Lifecycle Hub Container App 또는 리소스 그룹을 찾을 수 없습니다. Hub 앱 이름/리소스 그룹(및 구독)을 확인한 뒤 'Entra 연결'을 다시 실행하세요."),
        )
    } else {
        (
            format!("hub_entra_bind_{}", diag.category),
            diag.retryable,
            diag.remediation.clone(),
            diag.remediation_ko.clone(),
        )
    };
    diag.category = cat;
    diag.retryable = retryable;
    diag.remediation = en;
    diag.remediation_ko = ko;
    diag.is_handoff = false;
    diag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_failures_classify_into_hub_entra_bind_categories() {
        assert_eq!(
            classify_bind_failure("ERROR: Authorization_RequestDenied: Insufficient privileges").category,
            "hub_entra_bind_permission_denied"
        );
        assert_eq!(
            classify_bind_failure("ERROR: Request_ResourceNotFound application does not exist").category,
            "hub_entra_bind_app_not_found"
        );
        assert_eq!(
            classify_bind_failure("ERROR: (ResourceNotFound) The Resource 'Microsoft.App/containerApps/fdai-hub' was not found").category,
            "hub_entra_bind_hub_app_not_found"
        );
        let t = classify_bind_failure("ERROR: (AnotherOperationInProgress) busy");
        assert_eq!(t.category, "hub_entra_bind_transient_in_progress");
        assert!(t.retryable);
    }

    #[test]
    fn prior_phase_before_bind_preserves_ready_and_normalizes_transient_phases() {
        assert_eq!(prior_phase_before_bind("ready"), "ready");
        assert_eq!(prior_phase_before_bind("unverified"), "unverified");
        assert_eq!(prior_phase_before_bind("working"), "idle");
        assert_eq!(prior_phase_before_bind("review"), "idle");
    }

    #[tokio::test]
    async fn bind_hub_entra_failure_preserves_ready_phase() {
        let tmp = std::env::temp_dir().join(format!(
            "fdai_bind_phase_test_{}_{}",
            std::process::id(),
            generate_hex_random(4)
        ));
        std::fs::create_dir_all(&tmp).expect("create temp dir");
        let script = tmp.join("fail-bind.sh");
        std::fs::write(
            &script,
            "#!/usr/bin/env bash\necho 'ERROR: Authorization_RequestDenied: Insufficient privileges' >&2\nexit 1\n",
        )
        .expect("write script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        }
        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let mut initial = new_bootstrap_session(BootstrapDefaults::from_env());
        initial.install_target = String::from("lifecycle-hub");
        initial.phase = String::from("ready");
        initial.deployment_ready = true;
        initial.region = String::from("koreacentral");
        initial.resource_group = Some(String::from("rg-fdai-hub-test"));
        let ctx = Arc::new(BootstrapContext {
            hub,
            session: RwLock::new(initial),
            active_task_seq: std::sync::atomic::AtomicU64::new(0),
            active_task: std::sync::Mutex::new(None),
            checkpoint_path: None,
            checkpoint_io_lock: Arc::new(std::sync::Mutex::new(())),
            test_script_override: Some((script, false)),
        });
        let payload = serde_json::json!({
            "entra_tenant_id": "11111111-1111-1111-1111-111111111111",
            "entra_client_id": "22222222-2222-2222-2222-222222222222",
            "resource_group": "rg-fdai-hub-test",
            "hub_app_name": "ca-fdai-lifecycle-hub",
            "execute_live": false
        });
        let map = payload.as_object().cloned().expect("object");
        let guard = ctx.session.write().expect("session lock");
        let resp = handle_bind_hub_entra(&ctx, guard, &map);
        assert_eq!(resp.status(), StatusCode::OK);

        for _ in 0..600 { // up to 30 s for a busy CI machine
            let done = ctx
                .session
                .read()
                .expect("session lock")
                .bind_execution
                .as_ref()
                .is_some_and(|b| b.status != "running");
            if done {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let s = ctx.session.read().expect("session lock");
        assert_eq!(
            s.phase, "ready",
            "bind_hub_entra must restore prior 'ready' phase after failure"
        );
        assert_eq!(s.error_code.as_deref(), Some(BIND_FAILED_ERROR));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
