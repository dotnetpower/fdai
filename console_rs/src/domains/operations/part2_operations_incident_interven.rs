//! SRP submodule `part2_operations_incident_interven` split from `operations`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_operations_incident_intervention(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IncidentInterventionRequest>,
) -> Response {
    if let Err(code) = crate::mutation_auth::validate_authorization_header_syntax(&headers) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": code,
                "message": "Invalid Authorization header syntax."
            }),
        );
    }
    if crate::mutation_auth::has_non_loopback_browser_origin(&headers) {
        return json_no_store_response(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "cross_origin_mutation_denied",
                "message": "Cross-origin incident intervention is forbidden."
            }),
        );
    }
    let corr_id = req.correlation_id.trim();
    if !is_safe_path_segment(corr_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_correlation_id",
                "message": "Valid incident identifier (correlation_id) is required."
            }),
        );
    }

    let action = req.action.trim();
    if !matches!(action, "guidance" | "dev_exception" | "close") {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_intervention_action",
                "message": "Intervention type must be one of: guidance, dev_exception, close."
            }),
        );
    }

    let reason = req.reason.trim();
    let reason_len = reason.chars().count();
    if !(5..=2000).contains(&reason_len) || has_disallowed_control_chars(reason) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_reason",
                "message": "Intervention reason must be 5 to 2000 characters without control characters."
            }),
        );
    }

    if let Some(ref key) = req.idempotency_key {
        if !is_safe_path_segment(key.trim()) {
            return json_no_store_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "domain": "operations",
                    "panel": "incidents",
                    "recorded": false,
                    "fail_closed": true,
                    "execution_authority": false,
                    "observed_unix_ms": now_unix_ms(),
                    "error": "invalid_idempotency_key",
                    "message": "Valid idempotency_key format is required."
                }),
            );
        }
    }

    let auth = auth_header_str(&headers);
    let upstream_path = format!("/incidents/{corr_id}/interventions");
    let mut payload_body = json!({
        "action": action,
        "reason": reason
    });
    if let (Some(key), Value::Object(ref mut map)) =
        (req.idempotency_key.as_deref(), &mut payload_body)
    {
        map.insert("idempotency_key".to_string(), json!(key.trim()));
    }
    let up = state
        .upstream
        .post_json(&upstream_path, payload_body, auth)
        .await;

    if up.reachable && (200..300).contains(&up.status) {
        return json_no_store_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "operations",
                "panel": "incidents",
                "measurement_state": "measured",
                "measurement_status": "measured",
                "recorded": true,
                "persisted": true,
                "fail_closed": false,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "correlation_id": corr_id,
                "action": action,
                "upstream_status": up.status,
                "data": up.payload
            }),
        );
    }

    if !up.reachable && state.db.mutations_allowed() {
        let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
            Ok(a) => a,
            Err((status, code)) => {
                return json_no_store_response(
                    status,
                    json!({
                        "source": "console-v4-rust",
                        "domain": "operations",
                        "panel": "incidents",
                        "endpoint": upstream_path,
                        "measurement_state": "not-measured",
                        "measurement_status": "not-measured",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "observed_unix_ms": now_unix_ms(),
                        "correlation_id": corr_id,
                        "error": code,
                        "reason": "Verified operator credentials are required to record direct DB interventions."
                    }),
                );
            }
        };
        let ts = now_unix_ms();
        let idem = req
            .idempotency_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("inc-int-{corr_id}-{ts}"));
        let kv_key = format!("console_v4:operations:intervention:{corr_id}:{ts}");
        let stored = json!({
            "correlation_id": corr_id,
            "action": action,
            "reason": reason,
            "actor": actor,
            "idempotency_key": idem,
            "observed_unix_ms": ts
        });
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &stored.to_string(),
                &actor,
                "operations.incident.intervention",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return json_no_store_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "operations",
                        "panel": "incidents",
                        "endpoint": upstream_path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "recorded": true,
                        "persisted": true,
                        "fail_closed": false,
                        "execution_authority": false,
                        "observed_unix_ms": ts,
                        "correlation_id": corr_id,
                        "action": action,
                        "data": receipt
                    }),
                );
            }
            Err(code) => {
                return json_no_store_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({
                        "source": "postgres-direct",
                        "domain": "operations",
                        "panel": "incidents",
                        "endpoint": upstream_path,
                        "measurement_state": "not-measured",
                        "measurement_status": "not-measured",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "observed_unix_ms": ts,
                        "correlation_id": corr_id,
                        "reason": code
                    }),
                );
            }
        }
    }

    let status = if up.reachable && matches!(up.status, 401 | 403 | 409 | 429) {
        StatusCode::from_u16(up.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    json_no_store_response(
        status,
        json!({
            "source": "console-v4-rust",
            "domain": "operations",
            "panel": "incidents",
            "endpoint": upstream_path,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "recorded": false,
            "persisted": false,
            "db_writes_enabled": state.db.mutations_allowed(),
            "fail_closed": true,
            "execution_authority": false,
            "observed_unix_ms": now_unix_ms(),
            "correlation_id": corr_id,
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "reason": not_measured_reason(&up),
            "data": up.payload
        }),
    )
}

pub(super) async fn api_operations_hil_queue(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let auth = auth_header_str(&headers);
    let queue_path = with_optional_query("/hil-queue", &uri);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_hil_queue(&state.db).await)
        } else {
            None
        }
    };
    let (queue, contacts, db_fallback) = tokio::join!(
        state.upstream.get_json(&queue_path, auth),
        state
            .upstream
            .get_json("/hil/report-line-contact-requests", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "hil-queue",
        "/hil-queue",
        vec![
            ("queue", "/hil-queue", queue),
            (
                "report_line_contacts",
                "/hil/report-line-contact-requests",
                contacts,
            ),
        ],
        db_fallback,
        json!({
            "decision_endpoint": "/api/v4/operations/hil-queue/decision",
            "silence_denies": true,
            "safeguards_required": 7
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct HilDecisionRequest {
    pub(super) approval_id: String,
    pub(super) decision: String,
    pub(super) reason: String,
    #[serde(default)]
    pub(super) idempotency_key: Option<String>,
}

pub(super) async fn api_operations_hil_decision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<HilDecisionRequest>,
) -> Response {
    if let Err(code) = crate::mutation_auth::validate_authorization_header_syntax(&headers) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "hil-queue",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "approver_executor_separated": true,
                "silence_denies": true,
                "observed_unix_ms": now_unix_ms(),
                "error": code,
                "message": "Invalid Authorization header syntax."
            }),
        );
    }
    if crate::mutation_auth::has_non_loopback_browser_origin(&headers) {
        return json_no_store_response(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "operations",
                "panel": "hil-queue",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "approver_executor_separated": true,
                "silence_denies": true,
                "observed_unix_ms": now_unix_ms(),
                "error": "cross_origin_mutation_denied",
                "message": "Cross-origin HIL approval decisions are forbidden."
            }),
        );
    }
    let approval_id = req.approval_id.trim();
    if !is_safe_path_segment(approval_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "hil-queue",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "approver_executor_separated": true,
                "silence_denies": true,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_approval_id",
                "message": "Valid approval request ID (approval_id) is required."
            }),
        );
    }

    let decision = req.decision.trim().to_ascii_lowercase();
    if decision != "approve" && decision != "reject" {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "hil-queue",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "approver_executor_separated": true,
                "silence_denies": true,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_decision",
                "message": "Decision must be either approve or reject."
            }),
        );
    }

    let reason = req.reason.trim();
    let reason_len = reason.chars().count();
    if !(5..=2000).contains(&reason_len) || has_disallowed_control_chars(reason) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "hil-queue",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "approver_executor_separated": true,
                "silence_denies": true,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_reason",
                "message": "Approval or rejection reason must be 5 to 2000 characters without control characters."
            }),
        );
    }

    if let Some(ref key) = req.idempotency_key {
        if !is_safe_path_segment(key.trim()) {
            return json_no_store_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "domain": "operations",
                    "panel": "hil-queue",
                    "recorded": false,
                    "fail_closed": true,
                    "execution_authority": false,
                    "approver_executor_separated": true,
                    "silence_denies": true,
                    "observed_unix_ms": now_unix_ms(),
                    "error": "invalid_idempotency_key",
                    "message": "Valid idempotency_key format is required."
                }),
            );
        }
    }

    let auth = auth_header_str(&headers);
    let mut body = json!({
        "decision": decision,
        "reason": reason
    });
    if let (Some(key), Value::Object(ref mut map)) = (req.idempotency_key.as_deref(), &mut body) {
        map.insert("idempotency_key".to_string(), json!(key.trim()));
    }

    let primary_path = format!("/hil/{approval_id}/operator-decision");
    let mut up = state
        .upstream
        .post_json(&primary_path, body.clone(), auth)
        .await;
    let mut used_path = primary_path;

    if up.reachable && (up.status == 404 || up.status == 405) {
        let fallback_path = format!("/hil/{approval_id}/decision");
        up = state.upstream.post_json(&fallback_path, body, auth).await;
        used_path = fallback_path;
    }

    if up.reachable && (200..300).contains(&up.status) {
        return json_no_store_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "operations",
                "panel": "hil-queue",
                "endpoint": used_path,
                "measurement_state": "measured",
                "measurement_status": "measured",
                "recorded": true,
                "persisted": true,
                "fail_closed": false,
                "execution_authority": false,
                "approver_executor_separated": true,
                "silence_denies": true,
                "observed_unix_ms": now_unix_ms(),
                "approval_id": approval_id,
                "decision": decision,
                "upstream_status": up.status,
                "data": up.payload
            }),
        );
    }

    if !up.reachable && state.db.mutations_allowed() {
        let actor = match validated_bearer_actor(&headers, state.db.is_configured(), true).await {
            Ok(a) => a,
            Err((status, code)) => {
                return json_no_store_response(
                    status,
                    json!({
                        "source": "console-v4-rust",
                        "domain": "operations",
                        "panel": "hil-queue",
                        "endpoint": used_path,
                        "measurement_state": "not-measured",
                        "measurement_status": "not-measured",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "approver_executor_separated": true,
                        "silence_denies": true,
                        "observed_unix_ms": now_unix_ms(),
                        "approval_id": approval_id,
                        "decision": decision,
                        "error": code,
                        "reason": "Verified Approver or Owner credentials are required to record direct DB approval decisions."
                    }),
                );
            }
        };
        let ts = now_unix_ms();
        let idem = req
            .idempotency_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("hil-dec-{approval_id}-{ts}"));
        let kv_key = format!("console_v4:operations:hil_decision:{approval_id}");
        let stored = json!({
            "approval_id": approval_id,
            "decision": decision,
            "reason": reason,
            "actor": actor,
            "approver_executor_separated": true,
            "silence_denies": true,
            "idempotency_key": idem,
            "observed_unix_ms": ts
        });
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &stored.to_string(),
                &actor,
                "operations.hil.decision",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return json_no_store_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "operations",
                        "panel": "hil-queue",
                        "endpoint": used_path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "recorded": true,
                        "persisted": true,
                        "fail_closed": false,
                        "execution_authority": false,
                        "approver_executor_separated": true,
                        "silence_denies": true,
                        "observed_unix_ms": ts,
                        "approval_id": approval_id,
                        "decision": decision,
                        "data": receipt
                    }),
                );
            }
            Err(code) => {
                return json_no_store_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({
                        "source": "postgres-direct",
                        "domain": "operations",
                        "panel": "hil-queue",
                        "endpoint": used_path,
                        "measurement_state": "not-measured",
                        "measurement_status": "not-measured",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "approver_executor_separated": true,
                        "silence_denies": true,
                        "observed_unix_ms": ts,
                        "approval_id": approval_id,
                        "decision": decision,
                        "reason": code
                    }),
                );
            }
        }
    }

    let status = if up.reachable && matches!(up.status, 401 | 403 | 409 | 429) {
        StatusCode::from_u16(up.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    json_no_store_response(
        status,
        json!({
            "source": "console-v4-rust",
            "domain": "operations",
            "panel": "hil-queue",
            "endpoint": used_path,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "recorded": false,
            "persisted": false,
            "db_writes_enabled": state.db.mutations_allowed(),
            "fail_closed": true,
            "execution_authority": false,
            "approver_executor_separated": true,
            "silence_denies": true,
            "observed_unix_ms": now_unix_ms(),
            "approval_id": approval_id,
            "decision": decision,
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "reason": not_measured_reason(&up),
            "data": up.payload
        }),
    )
}

pub(super) async fn api_operations_alert_quality(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let auth = auth_header_str(&headers);
    let findings_path = with_optional_query("/findings", &uri);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_alert_quality(&state.db).await)
        } else {
            None
        }
    };
    let (findings, summary, db_fallback) = tokio::join!(
        state.upstream.get_json(&findings_path, auth),
        state.upstream.get_json("/rules/findings-summary", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "alert-quality",
        "/findings",
        vec![
            ("findings", "/findings", findings),
            ("rules_findings_summary", "/rules/findings-summary", summary),
        ],
        db_fallback,
        json!({
            "window_days": 7,
            "ack_rate_state": "not-measured",
            "proposal_mode": "shadow-draft-only"
        }),
    )
}

pub(super) async fn api_operations_detection_readiness(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let auth = auth_header_str(&headers);
    let path = with_optional_query("/detection-readiness", &uri);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_detection_readiness(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(state.upstream.get_json(&path, auth), db_fut);
    single_upstream_response(
        &state,
        "detection-readiness",
        &path,
        up,
        db_fallback,
        json!({
            "signal_columns": ["metrics", "activity_logs", "diagnostics", "rules", "recovery_verification"]
        }),
    )
}

pub(super) async fn api_operations_gpu(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_gpu_observations(&state.db).await)
        } else {
            None
        }
    };
    let (data_sources, instances, db_fallback, effective_cves) = tokio::join!(
        state.upstream.get_json("/system/data-sources", auth),
        state
            .upstream
            .get_json("/ontology/instances/states?resource_type=gpu", auth),
        db_fut,
        crate::repos::governance::load_effective_cve_catalog_async(&state.db),
    );
    let gpu_nodes_slice: &[Value] = db_fallback
        .as_ref()
        .and_then(|v| v.get("nodes"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let nvidia_driver_cve_summary =
        crate::repos::governance::build_nvidia_driver_cve_summary(&effective_cves, gpu_nodes_slice);
    let has_gpu_instances = instances
        .payload
        .as_ref()
        .and_then(|v| v.get("resources"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let db_collector_status = db_fallback
        .as_ref()
        .and_then(|v| v.get("collector_status"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let collector_status = if let Some(st) = db_collector_status {
        st
    } else if is_measured(&instances) && has_gpu_instances {
        String::from("connected")
    } else {
        String::from("not-measured")
    };
    aggregate_upstream_response(
        &state,
        "gpu",
        "/system/data-sources",
        vec![
            ("data_sources", "/system/data-sources", data_sources),
            ("gpu_instances", "/ontology/instances/states", instances),
        ],
        db_fallback,
        json!({
            "collector": "dcgm-exporter",
            "collector_status": collector_status,
            "vram_threshold_pct": 85,
            "util_threshold_pct": 90,
            "unconnected_policy": "not-measured-never-zero",
            "nvidia_driver_cve_summary": nvidia_driver_cve_summary
        }),
    )
}

#[derive(Deserialize)]
pub(super) struct SourceContextQuery {
    pub(super) step: Option<usize>,
    pub(super) line: Option<usize>,
    pub(super) radius: Option<usize>,
}

pub(super) async fn api_code_security_source_context(
    State(state): State<AppState>,
    AxumPath(issue_id): AxumPath<String>,
    Query(query): Query<SourceContextQuery>,
) -> Response {
    static SOURCE_REQUESTS: OnceLock<Semaphore> = OnceLock::new();
    let unavailable = |status, reason: &str| {
        json_no_store_response(
            status,
            json!({
                "measurement_status": "not-measured", "reason": reason, "execution_authority": false
            }),
        )
    };
    let Ok(_permit) = SOURCE_REQUESTS
        .get_or_init(|| Semaphore::new(4))
        .try_acquire()
    else {
        return unavailable(
            StatusCode::TOO_MANY_REQUESTS,
            "source_request_capacity_exceeded",
        );
    };
    if !state.db.is_configured() {
        return unavailable(
            StatusCode::SERVICE_UNAVAILABLE,
            "source_database_unavailable",
        );
    }
    let payload = ops_repo::fetch_security_with_root(&state.db, &state.workspace_root).await;
    if payload.get("measurement_status").and_then(Value::as_str) != Some("measured") {
        return unavailable(
            StatusCode::SERVICE_UNAVAILABLE,
            "source_findings_unavailable",
        );
    }
    let Some(issue) = payload
        .get("code_security_issues")
        .and_then(Value::as_array)
        .and_then(|issues| {
            issues
                .iter()
                .find(|it| it.get("issue_id").and_then(Value::as_str) == Some(&issue_id))
        })
    else {
        return unavailable(StatusCode::NOT_FOUND, "source_issue_not_found");
    };
    let repos = cs_ent::list_repositories(&state.db).await;
    let root = repos
        .iter()
        .find(|repo| repo.get("repo_id") == issue.get("repo"))
        .and_then(|repo| repo.get("local_path"))
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty());
    let result = if let Some(root) = root {
        crate::code_security_source::read_source_context(
            std::path::Path::new(root),
            issue,
            query.step,
            query.line,
            query.radius.unwrap_or(12),
        )
        .await
    } else {
        let workspace = state.workspace_root.clone();
        let issue = issue.clone();
        tokio::task::spawn_blocking(move || {
            crate::code_security_snapshot::read_retained_snapshot(
                &workspace,
                &issue,
                query.step,
                query.line,
                query.radius.unwrap_or(12),
            )
        })
        .await
        .unwrap_or_else(|_| Err("source_snapshot_read_task_failed".into()))
    };
    match result {
        Ok(context) => json_no_store_response(StatusCode::OK, json!({"data": context})),
        Err(reason) => {
            eprintln!("code_security_source_unavailable reason={reason}");
            unavailable(StatusCode::UNPROCESSABLE_ENTITY, &reason)
        }
    }
}

pub(super) async fn api_operations_security(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let auth = auth_header_str(&headers);
    let findings_path = with_optional_query("/findings", &uri);
    let db_fut = async {
        if state.db.is_configured() {
            static OPS_SECURITY_DB_CACHE: std::sync::OnceLock<
                crate::perf_http::SingleflightTtlCache<u64, Value>,
            > = std::sync::OnceLock::new();
            let cache = OPS_SECURITY_DB_CACHE.get_or_init(|| {
                crate::perf_http::SingleflightTtlCache::new(
                    std::time::Duration::from_secs(15),
                    8,
                )
            });
            let db_scope = state.db.cache_scope_key();
            let db = state.db.clone();
            let ws_root = state.workspace_root.clone();
            let val = match cache
                .get_or_try_load(db_scope, false, || async move {
                    let v = ops_repo::fetch_security_with_root(&db, &ws_root).await;
                    if v.get("measurement_status").and_then(Value::as_str) == Some("measured") {
                        Ok(v)
                    } else {
                        Err(v)
                    }
                })
                .await
            {
                Ok(v) | Err(v) => v,
            };
            Some(val)
        } else {
            None
        }
    };
    let (findings, summary, rules, db_fallback) = tokio::join!(
        state.upstream.get_json(&findings_path, auth),
        state.upstream.get_json("/rules/findings-summary", auth),
        state.upstream.get_json("/rules", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "security",
        "/findings",
        vec![
            ("findings", "/findings", findings),
            ("rules_findings_summary", "/rules/findings-summary", summary),
            ("rules", "/rules", rules),
        ],
        db_fallback,
        json!({
            "covered_panels": [
                "code-security",
                "vulnerability-risk",
                "configuration-baselines"
            ],
            "confidence_tiers": ["hypothesis", "reported", "corroborated", "verified", "proven"]
        }),
    )
}

#[derive(Deserialize)]
pub(super) struct SbomQueryParams {
    #[serde(default)]
    pub(super) q: Option<String>,
    #[serde(default)]
    pub(super) repo: Option<String>,
}

/// Enforces fail-closed cryptographic operator authentication and CSRF origin checks across
/// Code Security and Threat Map mutation routes via the shared `mutation_auth` module.
pub(super) async fn enforce_code_security_write_auth(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<String, Response> {
    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    let live_auth_required = state.db.is_configured()
        || expected_tok.is_some()
        || crate::mutation_auth::has_env_authenticator_configured();

    if !live_auth_required {
        if crate::mutation_auth::has_non_loopback_browser_origin(headers) {
            return Err(json_no_store_response(
                StatusCode::FORBIDDEN,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "fail_closed": true,
                    "error": "cross_origin_mutation_denied",
                    "message": "Cross-origin code security mutation denied."
                }),
            ));
        }
        if auth_header_str(headers).is_none() {
            let op_hdr = headers
                .get("x-fdai-operator")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| cs_ent::is_safe_identifier(s));
            let xrw = headers
                .get("x-requested-with")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("xmlhttprequest"));
            if let Some(op) = op_hdr {
                if xrw {
                    return Ok(op.to_string());
                }
            }
        }
    }

    crate::mutation_auth::verify_mutation_auth_with_token(
        headers,
        state.db.is_configured(),
        expected_tok.as_deref(),
        crate::mutation_auth::MutationAuthPolicy::strict_contributor(),
    )
    .await
    .map_err(|(status, code)| {
        json_no_store_response(
            status,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "fail_closed": true,
                "error": code,
                "message": "Code security mutations require cryptographically verified operator credentials."
            }),
        )
    })
}

pub(super) async fn api_cs_list_repositories(State(state): State<AppState>) -> Response {
    if !state.db.is_configured() {
        return json_no_store_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "measurement_status": "not-measured",
                "error": "db_unconfigured",
                "repositories": []
            }),
        );
    }
    let repos = cs_ent::list_repositories(&state.db).await;
    let scanners = cs_ent::detect_installed_scanners_with_root(&state.workspace_root);
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "measurement_status": "measured",
            "count": repos.len(),
            "repositories": repos,
            "scanner_inventory": scanners,
            "observed_unix_ms": now_unix_ms()
        }),
    )
}

pub(super) async fn api_cs_register_repository(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<cs_ent::RegisterRepoRequest>,
) -> Response {
    let _verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    if !cs_ent::is_safe_identifier(&req.repo_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "registered": false,
                "error": "invalid_repo_id",
                "message": "Repository ID must be 2 to 128 ASCII letters, digits, hyphens, underscores, or slashes."
            }),
        );
    }
    match cs_ent::register_repository(&state.db, &req).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err.starts_with("invalid_") || err.starts_with("local_path_") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "registered": false,
                    "error": err,
                    "message": format!("Repository registration failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_trigger_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<cs_ent::TriggerScanRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    if !cs_ent::is_safe_identifier(&req.repo_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "executed": false,
                "error": "invalid_repo_id",
                "message": "Valid repository ID (repo_id) is required."
            }),
        );
    }
    match cs_ent::run_deterministic_scan(&state.db, &state.workspace_root, &req).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "executed": true,
                "read_only_source": true,
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err == "scan_capacity_busy" {
                StatusCode::TOO_MANY_REQUESTS
            } else if err.starts_with("invalid_")
                || err.starts_with("repository_local_path")
                || err.starts_with("repository_path_not_found")
                || err.starts_with("local_path_")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "executed": false,
                    "error": err,
                    "message": format!("Scan execution unavailable: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_import_sarif(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<cs_ent::ImportSarifRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    if !cs_ent::is_safe_identifier(&req.repo_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "imported": false,
                "error": "invalid_repo_id",
                "message": "Valid repository ID (repo_id) is required."
            }),
        );
    }
    match cs_ent::import_sarif_report(&state.db, &req).await {
        Ok(val) => {
            cs_ent::invalidate_hot_ontology_cache();
            json_no_store_response(
                StatusCode::OK,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "imported": true,
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err == "scan_capacity_busy" {
                StatusCode::TOO_MANY_REQUESTS
            } else if err == "sarif_payload_too_large" {
                StatusCode::PAYLOAD_TOO_LARGE
            } else if err.starts_with("invalid_")
                || err.starts_with("empty_")
                || err.starts_with("unsupported_")
                || err.starts_with("missing_")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "imported": false,
                    "error": err,
                    "message": format!("SARIF 2.1.0 import failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_refresh_osv_db(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let _verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    match cs_ent::refresh_offline_osv_db(&state.workspace_root).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err == "scan_capacity_busy" || err == "osv_refresh_already_running" {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "refreshed": false,
                    "error": err,
                    "message": format!("OSV offline DB update failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_cwe_coverage() -> Response {
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "observed_unix_ms": now_unix_ms(),
            "data": cs_ent::cwe_coverage_catalog_json()
        }),
    )
}

pub(super) async fn api_cs_framework_scorecard() -> Response {
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "observed_unix_ms": now_unix_ms(),
            "data": cs_ent::security_framework_scorecard_json()
        }),
    )
}

pub(super) async fn api_cs_attack_paths(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_live_code_to_cloud_attack_paths_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "observed_unix_ms": now_unix_ms(),
            "data": data
        }),
    )
}

pub(super) async fn api_cs_compliance_summary(State(state): State<AppState>) -> Response {
    let summary = cs_ent::compliance_summary_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": summary
        }),
    )
}

pub(super) async fn api_cs_compare_images(Json(body): Json<Value>) -> Response {
    let Some(base) = body.get("base") else {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing 'base' image scan report object" }),
        );
    };
    let Some(head) = body.get("head") else {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing 'head' image scan report object" }),
        );
    };
    let diff = cs_ent::compare_container_image_reports_json(base, head);
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": diff
        }),
    )
}

pub(super) async fn api_cs_hot_attack_paths(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_live_hot_attack_paths_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_pipeline_readiness(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_live_pipeline_readiness_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_counterfactual_remediation(
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    let val = body.map(|Json(v)| v);
    let data = cs_ent::evaluate_counterfactual_remediation_json(&state.db, val.as_ref()).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_hot_calibration(State(state): State<AppState>) -> Response {
    let (report, cache_hit) = cs_ent::evaluate_live_hot_ontology_security_cached(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": report.calibration,
            "cache_hit": cache_hit
        }),
    )
}

pub(super) async fn api_cs_hot_preregister(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = enforce_code_security_write_auth(&headers, &state).await {
        return resp;
    }
    let data = cs_ent::preregister_hot_security_ticket_json(&state.db, &body).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_hot_settle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = enforce_code_security_write_auth(&headers, &state).await {
        return resp;
    }
    let data = cs_ent::evaluate_hot_external_settlement_json(&state.db, &body).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_policy_gate(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_code_security_policy_gate_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_hot_attack_path_drift(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Response {
    let data = cs_ent::evaluate_hot_attack_path_drift_json(&state.db, &body).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_export_sbom_cyclonedx(
    State(state): State<AppState>,
    Query(q): Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    let repo_filter = q.get("repo").map(String::as_str);
    let fmt = q
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| String::from("cyclonedx"));
    let doc = if fmt == "spdx" || fmt == "spdx-2.3" {
        cs_ent::export_sbom_spdx_2_3_json(&state.db, repo_filter).await
    } else {
        cs_ent::export_sbom_cyclonedx_json(&state.db, repo_filter).await
    };
    json_no_store_response(StatusCode::OK, doc)
}

pub(super) async fn api_cs_scan_container_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut body): Json<cs_ent::ScanContainerImageRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    body.actor_oid = Some(verified_actor);
    match cs_ent::run_container_image_scan(&state.db, &state.workspace_root, &body).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err == "scan_capacity_busy" {
                StatusCode::TOO_MANY_REQUESTS
            } else if err.starts_with("invalid_") || err.starts_with("unsupported_") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "error": err,
                    "message": "Container image deep scan did not complete."
                }),
            )
        }
    }
}

pub(super) async fn api_cs_adjudicate_issue(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(issue_id): AxumPath<String>,
    Json(mut req): Json<cs_ent::AdjudicateIssueRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    match cs_ent::record_adjudication(&state.db, &issue_id, &req).await {
        Ok(val) => {
            cs_ent::invalidate_hot_ontology_cache();
            json_no_store_response(
                StatusCode::OK,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "recorded": true,
                    "approver_executor_separated": true,
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err.starts_with("db_")
                || err.starts_with("non_loopback")
                || err.starts_with("pg_")
            {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::BAD_REQUEST
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "recorded": false,
                    "error": err,
                    "message": format!("Verdict persistence rejected: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_remediation_pack(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(group_id): AxumPath<String>,
    Json(mut req): Json<cs_ent::RemediationPackRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    match cs_ent::generate_remediation_pack(&state.db, &state.workspace_root, &group_id, &req).await
    {
        Ok((code, val)) => {
            let status = if code == 403 {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::OK
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "fail_closed_gate": true,
                    "execution_authority": false,
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err.starts_with("db_")
                || err.starts_with("non_loopback")
                || err.starts_with("pg_")
            {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::BAD_REQUEST
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "fail_closed_gate": true,
                    "error": err,
                    "message": format!("Remediation pack generation failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_query_sbom(
    State(state): State<AppState>,
    Query(params): Query<SbomQueryParams>,
) -> Response {
    if !state.db.is_configured() {
        return json_no_store_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "measurement_status": "not-measured",
                "components": []
            }),
        );
    }
    let data = cs_ent::query_sbom(&state.db, params.q.as_deref(), params.repo.as_deref()).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "measurement_status": "measured",
            "observed_unix_ms": now_unix_ms(),
            "data": data
        }),
    )
}

pub(super) async fn api_cs_update_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<cs_ent::UpdatePolicyRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.updated_by = Some(verified_actor);
    match cs_ent::update_policy(&state.db, &req).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "updated": true,
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err.contains("pr_gate_mode") || err.starts_with("invalid_") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "updated": false,
                    "error": err,
                    "message": format!("Policy update failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_operations_baselines(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_baselines(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(state.upstream.get_json("/baselines", auth), db_fut);
    single_upstream_response(
        &state,
        "configuration-baselines",
        "/baselines",
        up,
        db_fallback,
        json!({
            "read_only": true,
            "auto_overwrite_forbidden": true
        }),
    )
}

pub(super) async fn api_operations_conversation_delivery(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_conversation_delivery(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(
        state.upstream.get_json("/notifications/deliveries", auth),
        db_fut,
    );
    single_upstream_response(
        &state,
        "conversation-delivery",
        "/notifications/deliveries",
        up,
        db_fallback,
        json!({
            "channels": ["web", "teams", "slack", "webhook", "email"]
        }),
    )
}

pub(super) async fn api_operations_automation(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_workflows_and_processes(&state.db).await)
        } else {
            None
        }
    };
    let (workflows, bg_tasks, me_context, db_fallback) = tokio::join!(
        state.upstream.get_json("/views/workflow-apps", auth),
        state.upstream.get_json("/background-tasks", auth),
        state.upstream.get_json("/me/context", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "automation",
        "/views/workflow-apps",
        vec![
            ("workflow_apps", "/views/workflow-apps", workflows),
            ("background_tasks", "/background-tasks", bg_tasks),
            ("continuations_context", "/me/context", me_context),
        ],
        db_fallback,
        json!({
            "covered_panels": [
                "workflow-apps",
                "automation-blueprints",
                "processes",
                "scheduler-runs",
                "background-tasks",
                "scheduled-continuations"
            ],
            "background_tasks_read_only": true
        }),
    )
}

pub(super) async fn api_operations_workflow_apps(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_workflows_and_processes(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(
        state.upstream.get_json("/views/workflow-apps", auth),
        db_fut,
    );
    single_upstream_response(
        &state,
        "workflow-apps",
        "/views/workflow-apps",
        up,
        db_fallback,
        json!({ "default_mode": "shadow" }),
    )
}

pub(super) async fn api_operations_automation_blueprints(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_workflows_and_processes(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(
        state.upstream.get_json("/automation/blueprints", auth),
        db_fut,
    );
    single_upstream_response(
        &state,
        "automation-blueprints",
        "/automation/blueprints",
        up,
        db_fallback,
        json!({ "shadow_default": true }),
    )
}

pub(super) async fn api_operations_processes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_workflows_and_processes(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(state.upstream.get_json("/processes", auth), db_fut);
    single_upstream_response(
        &state,
        "processes",
        "/processes",
        up,
        db_fallback,
        json!({ "dag_stages": 5 }),
    )
}

pub(super) async fn api_operations_scheduler_runs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_scheduler_runs_with_root(&state.db, &state.workspace_root).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(state.upstream.get_json("/scheduler/runs", auth), db_fut);
    single_upstream_response(
        &state,
        "scheduler-runs",
        "/scheduler/runs",
        up,
        db_fallback,
        json!({ "durable_journal": true }),
    )
}
