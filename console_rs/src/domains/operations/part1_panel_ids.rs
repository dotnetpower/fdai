// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_panel_ids` split from `operations`.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_OPERATIONS;

pub(super) const PANELS: [&str; 16] = [
    "live",
    "change-history",
    "gpu",
    "incidents",
    "code-security",
    "vulnerability-risk",
    "configuration-baselines",
    "hil-queue",
    "alert-quality",
    "detection-readiness",
    "workflow-apps",
    "processes",
    "scheduler-runs",
    "background-tasks",
    "change-requests",
    "change-calendar",
];

pub(super) const API_ENDPOINTS: &[&str] = &[
    "/api/v1/operations/summary",
    "/api/v1/operations/live",
    "/api/v1/operations/live/stream",
    "/api/v1/operations/live/item",
    "/api/v1/operations/incidents",
    "/api/v1/operations/incidents/intervention",
    "/api/v1/operations/incidents/hil-request",
    "/api/v1/operations/incidents/reprobe",
    "/api/v1/operations/hil-queue",
    "/api/v1/operations/hil-queue/decision",
    "/api/v1/operations/alert-quality",
    "/api/v1/operations/alerts/decision",
    "/api/v1/operations/alerts/deleted-resources",
    "/api/v1/operations/alerts/urgent",
    "/api/v1/operations/alerts/works",
    "/api/v1/operations/alert-mutes",
    "/api/v1/operations/alert-mutes/preview",
    "/api/v1/operations/alert-mutes/end",
    "/api/v1/operations/on-call", "/api/v1/operations/remaining-problems",
    "/api/v1/operations/other-installations",
    "/api/v1/operations/other-installations/confirm",
    "/api/v1/operations/other-installations/end",
    "/api/v1/operations/recommended-actions",
    "/api/v1/operations/detection-readiness",
    "/api/v1/operations/gpu",
    "/api/v1/operations/gpu/driver-policy",
    "/api/v1/operations/gpu/driver-probe/dry-run",
    "/api/v1/operations/gpu/driver-probe/execute",
    "/api/v1/operations/gpu/driver-observations/ingest",
    "/api/v1/operations/change-history",
    "/api/v1/operations/change-history/changes",
    "/api/v1/operations/change-history/start",
    "/api/v1/operations/change-history/stop",
    "/api/v1/operations/change-history/check",
    "/api/v1/operations/security",
    "/api/v1/operations/threat-map",
    "/api/v1/operations/baselines",
    "/api/v1/operations/conversation-delivery",
    "/api/v1/operations/automation",
    "/api/v1/operations/workflow-apps",
    "/api/v1/operations/automation-blueprints",
    "/api/v1/operations/processes",
    "/api/v1/operations/scheduler-runs",
    "/api/v1/operations/background-tasks",
    "/api/v1/operations/scheduled-continuations",
    "/api/v1/operations/provision",
    "/api/v1/operations/onboarding",
];

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/operations", get(page_operations))
        .route("/api/v1/operations/summary", get(api_operations_summary))
        .route("/api/v1/operations/live", get(api_operations_live))
        .route("/api/v1/operations/live/item", get(live_item_api::api_operations_live_item))
        .route(
            "/api/v1/operations/live/stream",
            get(api_operations_live_stream),
        )
        .route(
            "/api/v1/operations/incidents",
            get(api_operations_incidents).post(api_operations_create_incident),
        )
        .route(
            "/api/v1/operations/incidents/intervention",
            post(api_operations_incident_intervention),
        )
        .route(
            "/api/v1/operations/incidents/hil-request",
            post(api_operations_incident_hil_request),
        )
        .route(
            "/api/v1/operations/incidents/reprobe",
            post(api_operations_incident_reprobe),
        )
        .route("/api/v1/operations/hil-queue", get(api_operations_hil_queue))
        .route(
            "/api/v1/operations/hil-queue/decision",
            post(api_operations_hil_decision),
        )
        .route(
            "/api/v1/operations/alert-quality",
            get(api_operations_alert_quality),
        )
        .route(
            "/api/v1/operations/detection-readiness",
            get(api_operations_detection_readiness),
        )
        .route("/api/v1/operations/gpu", get(api_operations_gpu))
        .route(
            "/api/v1/operations/gpu/driver-policy",
            get(api_operations_gpu_driver_policy),
        )
        .route(
            "/api/v1/operations/gpu/driver-probe/dry-run",
            post(api_operations_gpu_driver_probe_dry_run),
        )
        .route(
            "/api/v1/operations/gpu/driver-probe/execute",
            post(api_operations_gpu_driver_probe_execute),
        )
        .route(
            "/api/v1/operations/gpu/driver-observations/ingest",
            post(api_operations_gpu_driver_observations_ingest),
        )
        .route("/api/v1/operations/security", get(api_operations_security))
        .route("/api/v1/operations/entra-logs", get(api_operations_entra_logs))
        .route(
            "/api/v1/operations/entra-logs/refresh",
            post(api_operations_entra_logs_refresh),
        )
        .route("/api/v1/operations/threat-map", get(api_operations_threat_map))
        .route(
            "/api/v1/operations/easm/status",
            get(|| async {
                json_no_store_response(
                    StatusCode::OK,
                    ops_repo::easm_live_poller::build_easm_integrations_summary(),
                )
            }),
        )
        .route(
            "/api/v1/operations/threat-coverage-specs",
            get(|| async {
                use fdai_domain_core::threat_coverage_control_plane::CANONICAL_THREAT_TRENDS;
                json_no_store_response(
                    StatusCode::OK,
                    serde_json::json!({
                        "schema_version": "fdai.console.operations.threat_coverage_specs.v1",
                        "execution_authority": false,
                        "false_healthy_blocked": true,
                        "total_trends": CANONICAL_THREAT_TRENDS.len(),
                        "trends": CANONICAL_THREAT_TRENDS,
                    }),
                )
            }),
        )
        .route(
            "/api/v1/operations/threat-coverage-matrix",
            get(|State(state): State<AppState>, headers: HeaderMap| async move {
                let auth = auth_header_str(&headers);
                let body = ops_repo::fetch_live_threat_coverage_matrix(
                    &state.db,
                    &state.upstream,
                    auth,
                )
                .await;
                json_no_store_response(StatusCode::OK, body)
            }),
        )
        .route(
            "/api/v1/operations/mandatory-monitoring-readiness",
            get(api_operations_mandatory_monitoring_readiness),
        )
        .route(
            "/api/v1/operations/mandatory-monitoring-alert-intake",
            get(api_operations_mandatory_monitoring_alert_intake),
        )
        .route(
            "/api/v1/operations/observability-closed-loop",
            get(|State(state): State<AppState>| async move {
                json_no_store_response(
                    StatusCode::OK,
                    ops_repo::fetch_observability_closed_loop(&state.db).await,
                )
            }),
        )
        .route(
            "/api/v1/operations/observability-closed-loop/ack",
            post(|State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>| async move {
                let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
                    Ok(a) => a,
                    Err((status, err)) => {
                        return json_no_store_response(
                            status,
                            json!({ "ok": false, "fail_closed": true, "error": err }),
                        );
                    }
                };
                let (code, payload) = if let Some(ids) = body.get("alert_ids") {
                    // One wrong ID refuses the whole request instead of being left out unseen.
                    let ids: Vec<&str> =
                        ids.as_array().into_iter().flatten().map(|id| id.as_str().unwrap_or("")).collect();
                    ops_repo::acknowledge_operational_alerts(&state.db, &ids, &actor).await
                } else {
                    let alert_id = body.get("alert_id").and_then(Value::as_str).unwrap_or("");
                    ops_repo::acknowledge_operational_alert(&state.db, alert_id, &actor).await
                };
                let st = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                json_no_store_response(st, payload)
            }),
        )
        .route(
            "/api/v1/operations/observability-closed-loop/reopen",
            post(super::alert_reopen::reopen_alerts),
        )
        .route(
            "/api/v1/operations/alerts/deleted-resources",
            get(|State(state): State<AppState>| async move {
                json_no_store_response(StatusCode::OK, ops_repo::fetch_deleted_resource_alerts(&state.db).await)
            })
            .post(|State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>| async move {
                let ids: Vec<&str> = body["alert_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| id.as_str().unwrap_or(""))
                    .collect();
                if ids.is_empty() {
                    return json_no_store_response(
                        StatusCode::BAD_REQUEST,
                        json!({ "closed": false, "fail_closed": true, "error": "invalid_alert_ids" }),
                    );
                }
                let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
                    Ok(actor) => actor,
                    Err((status, error)) => {
                        return json_no_store_response(
                            status,
                            json!({ "closed": false, "fail_closed": true, "error": error }),
                        );
                    }
                };
                let (code, payload) =
                    ops_repo::close_deleted_resource_alerts(&state.db, &ids, &actor).await;
                json_no_store_response(
                    StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                    payload,
                )
            }),
        )
        .route("/api/v1/operations/alerts/works", get(super::alert_mutes_api::works))
        .route("/api/v1/operations/alert-mutes", get(super::alert_mutes_api::list).post(super::alert_mutes_api::start))
        .route("/api/v1/operations/alert-mutes/preview", get(super::alert_mutes_api::preview))
        .route("/api/v1/operations/alert-mutes/end", post(super::alert_mutes_api::end))
        .merge(super::on_call_api::router()).merge(super::other_installations_api::router())
        .route("/api/v1/operations/alert-mutes/effect", get(super::alert_mutes_api::effect))
        .route("/api/v1/operations/alert-mutes/suggestion", post(super::alert_mutes_api::suggestion))
        .route(
            "/api/v1/operations/alerts/urgent",
            get(|State(state): State<AppState>| async move {
                json_no_store_response(StatusCode::OK, ops_repo::fetch_urgent_alerts(&state.db).await)
            }),
        )
        .route(
            "/api/v1/operations/recommended-actions",
            get(|State(state): State<AppState>| async move {
                json_no_store_response(StatusCode::OK, ops_repo::fetch_recommended_actions(&state.db).await)
            }),
        )
        .route(
            "/api/v1/operations/alerts/decision",
            post(super::alert_decision_api::api_operations_alert_decision),
        )
        .route(
            "/api/v1/operations/threat-map/rules",
            get(api_operations_threat_map_rules),
        )
        .route(
            "/api/v1/operations/threat-map/ingest",
            post(api_operations_threat_map_ingest).layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/issues/{issue_id}/source-context",
            get(api_code_security_source_context),
        )
        .route(
            "/api/v1/operations/code-security/repositories",
            get(api_cs_list_repositories).post(api_cs_register_repository),
        )
        .route(
            "/api/v1/operations/code-security/scans",
            post(api_cs_trigger_scan),
        )
        .route(
            "/api/v1/operations/code-security/import-sarif",
            post(api_cs_import_sarif).layer(DefaultBodyLimit::max(3 * 1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/osv-db/refresh",
            post(api_cs_refresh_osv_db),
        )
        .route(
            "/api/v1/operations/code-security/scan-image",
            post(api_cs_scan_container_image).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/cwe-coverage",
            get(api_cs_cwe_coverage),
        )
        .route(
            "/api/v1/operations/code-security/framework-scorecard",
            get(api_cs_framework_scorecard),
        )
        .route(
            "/api/v1/operations/code-security/attack-paths",
            get(api_cs_attack_paths),
        )
        .route(
            "/api/v1/operations/code-security/compliance-summary",
            get(api_cs_compliance_summary),
        )
        .route(
            "/api/v1/operations/code-security/compare-images",
            post(api_cs_compare_images).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/hot-attack-paths",
            get(api_cs_hot_attack_paths),
        )
        .route(
            "/api/v1/operations/code-security/counterfactual-remediation",
            post(api_cs_counterfactual_remediation).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/hot-calibration",
            get(api_cs_hot_calibration),
        )
        .route(
            "/api/v1/operations/code-security/hot-preregister",
            post(api_cs_hot_preregister).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/hot-settle",
            post(api_cs_hot_settle).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/hot-attack-path-drift",
            post(api_cs_hot_attack_path_drift).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/operations/code-security/policy-gate",
            get(api_cs_policy_gate),
        )
        .route(
            "/api/v1/operations/code-security/pipeline-readiness",
            get(api_cs_pipeline_readiness),
        )
        .route(
            "/api/v1/operations/code-security/issues/{issue_id}/adjudicate",
            post(api_cs_adjudicate_issue),
        )
        .route(
            "/api/v1/operations/code-security/fix-groups/{group_id}/remediation-pack",
            post(api_cs_remediation_pack),
        )
        .route(
            "/api/v1/operations/code-security/sbom",
            get(api_cs_query_sbom),
        )
        .route(
            "/api/v1/operations/code-security/sbom/export",
            get(api_cs_export_sbom_cyclonedx),
        )
        .route(
            "/api/v1/operations/code-security/policy",
            post(api_cs_update_policy),
        )
        .route("/api/v1/operations/baselines", get(api_operations_baselines))
        .route(
            "/api/v1/operations/conversation-delivery",
            get(api_operations_conversation_delivery),
        )
        .route(
            "/api/v1/operations/automation",
            get(api_operations_automation),
        )
        .route(
            "/api/v1/operations/workflow-apps",
            get(api_operations_workflow_apps),
        )
        .route(
            "/api/v1/operations/automation-blueprints",
            get(api_operations_automation_blueprints),
        )
        .route("/api/v1/operations/processes", get(api_operations_processes))
        .route(
            "/api/v1/operations/scheduler-runs",
            get(api_operations_scheduler_runs),
        )
        .route(
            "/api/v1/operations/background-tasks",
            get(api_operations_background_tasks),
        )
        .route(
            "/api/v1/operations/scheduled-continuations",
            get(api_operations_scheduled_continuations),
        )
        .route("/api/v1/operations/provision", get(api_operations_provision))
        .route(
            "/api/v1/operations/onboarding",
            get(api_operations_onboarding),
        )
}

pub(super) const MAX_LIVE_SSE_CONNECTIONS: usize = 32;
pub(super) const MAX_LIVE_SSE_TICKS: u64 = 180;
pub(super) const LIVE_SSE_INTERVAL_SECS: u64 = 3;
pub(super) const MAX_QUERY_LEN: usize = 512;
pub(super) const MAX_AUTH_HEADER_LEN: usize = 4096;

pub(super) static LIVE_SSE_LIMITER: OnceLock<Arc<Semaphore>> = OnceLock::new();

pub(super) fn live_sse_limiter() -> Arc<Semaphore> {
    Arc::clone(LIVE_SSE_LIMITER.get_or_init(|| Arc::new(Semaphore::new(MAX_LIVE_SSE_CONNECTIONS))))
}

pub(super) fn auth_header_str(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?
        .trim();
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_LEN {
        return None;
    }
    if !raw.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return None;
    }
    Some(raw)
}

pub(super) async fn validated_bearer_actor(
    headers: &HeaderMap,
    db_configured: bool,
    require_approver: bool,
) -> Result<String, (StatusCode, &'static str)> {
    let policy = if require_approver {
        crate::mutation_auth::MutationAuthPolicy::approver_write()
    } else {
        crate::mutation_auth::MutationAuthPolicy::strict_contributor()
    };
    crate::mutation_auth::verify_mutation_auth(headers, db_configured, policy).await
}

pub(super) fn query_param_value(uri: &Uri, name: &str) -> Option<String> {
    let q = uri.query().and_then(sanitize_query_string)?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name && !v.is_empty() && v.len() <= 128 {
                return Some(v.to_string());
            }
        }
    }
    None
}

pub(super) fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status").and_then(Value::as_str) == Some("measured")
}

pub(super) fn postgres_direct_response(
    panel: &str,
    endpoint: &str,
    db_payload: Value,
    extra: Value,
    upstream_reachable: bool,
    upstream_status: u16,
) -> Response {
    json_no_store_response(
        StatusCode::OK,
        json!({
            "source": "postgres-direct",
            "domain": "operations",
            "panel": panel,
            "endpoint": endpoint,
            "measurement_state": "measured",
            "measurement_status": "measured",
            "execution_authority": false,
            "zero_substitution_forbidden": true,
            "observed_unix_ms": now_unix_ms(),
            "upstream_reachable": upstream_reachable,
            "upstream_status": upstream_status,
            "meta": extra,
            "data": db_payload
        }),
    )
}

/// Answers from the Console database alone. No FDAI service has a projection for these pages.
pub(super) async fn database_response(
    state: &AppState,
    panel: &str,
    read: impl std::future::Future<Output = Value>,
    extra: Value,
) -> Response {
    let stored = if state.db.is_configured() { Some(read.await) } else { None };
    let mut envelope = json!({
        "source": "postgres-direct",
        "domain": "operations",
        "panel": panel,
        "endpoint": "postgres-direct",
        "execution_authority": false,
        "zero_substitution_forbidden": true,
        "observed_unix_ms": now_unix_ms(),
        "meta": extra,
    });
    match stored {
        Some(data) if is_db_measured(&data) => {
            envelope["measurement_state"] = json!("measured");
            envelope["measurement_status"] = json!("measured");
            envelope["data"] = data;
        }
        other => {
            envelope["measurement_state"] = json!("not-measured");
            envelope["measurement_status"] = json!("not-measured");
            envelope["reason"] = other
                .as_ref()
                .and_then(|value| value.get("reason"))
                .cloned()
                .unwrap_or_else(|| json!(if other.is_some() { "database_read_failed" } else { "database_not_configured" }));
            envelope["data"] = Value::Null;
        }
    }
    json_no_store_response(StatusCode::OK, envelope)
}

pub(super) fn sanitize_query_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_QUERY_LEN {
        return None;
    }
    let lowered = trimmed.to_ascii_lowercase();
    if lowered.contains("%0d")
        || lowered.contains("%0a")
        || lowered.contains("%00")
        || trimmed.contains("..")
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('\\')
    {
        return None;
    }
    let safe = trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'=' | b'&' | b'%' | b':' | b',' | b'+' | b'/'
            )
    });
    if !safe {
        return None;
    }
    Some(trimmed.to_string())
}

pub(super) fn with_optional_query(base_path: &str, uri: &Uri) -> String {
    match uri.query().and_then(sanitize_query_string) {
        Some(q) => format!("{base_path}?{q}"),
        None => base_path.to_string(),
    }
}

pub(super) fn now_unix_ms() -> u64 {
    fdai_contracts::digest::now_unix_ms()
}

pub(super) fn is_safe_path_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !value.contains("..")
}

pub(super) fn has_disallowed_control_chars(value: &str) -> bool {
    value.chars().any(|c| c.is_control() && c != ' ')
}

pub(super) fn json_no_store_response(status: StatusCode, body: Value) -> Response {
    fdai_http_runtime::json_no_store(status, body)
}

pub(super) fn is_measured(outcome: &UpstreamOutcome) -> bool {
    outcome.reachable && (200..300).contains(&outcome.status) && outcome.payload.is_some()
}

pub(super) fn not_measured_reason(outcome: &UpstreamOutcome) -> &'static str {
    if !outcome.reachable {
        "operator-service offline or unreachable"
    } else if outcome.status == 401 || outcome.status == 403 {
        "operator-service authentication or authorization required"
    } else if outcome.status == 404 || outcome.status == 501 {
        "operator-service projection endpoint not configured"
    } else if outcome.status == 429 {
        "operator-service rate limited"
    } else if outcome.status == 502 || outcome.status == 504 {
        "operator-service gateway timeout or bad gateway"
    } else if outcome.status == 503 {
        "operator-service collector or upstream unavailable"
    } else if (200..300).contains(&outcome.status) && outcome.payload.is_none() {
        "operator-service returned malformed non-json payload"
    } else {
        "operator-service returned non-measured response"
    }
}

pub(super) fn single_upstream_response(
    state: &AppState,
    panel: &str,
    endpoint: &str,
    outcome: UpstreamOutcome,
    db_fallback: Option<Value>,
    extra: Value,
) -> Response {
    let apparent_success = is_measured(&outcome);
    let invalid_incident_projection = panel == "incidents"
        && apparent_success
        && !outcome.payload.as_ref().is_some_and(|body| {
            body["measurement_status"] != "not-measured"
                && body["measurement_state"] != "not-measured"
                && (body.is_array() || body["items"].is_array() || body["incidents"].is_array())
        });
    if apparent_success && !invalid_incident_projection {
        if let Some(mut payload) = outcome.payload {
            if let (Some(ref db_val), Some(map)) = (&db_fallback, payload.as_object_mut()) {
                enrich_upstream_object_from_db(panel, map, db_val);
            }
            return json_no_store_response(
                StatusCode::OK,
                json!({
                    "source": "operator-service",
                    "domain": "operations",
                    "panel": panel,
                    "endpoint": endpoint,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "execution_authority": false,
                    "zero_substitution_forbidden": true,
                    "observed_unix_ms": now_unix_ms(),
                    "upstream_reachable": true,
                    "upstream_status": outcome.status,
                    "meta": extra,
                    "data": payload
                }),
            );
        }
    }

    if let Some(db_val) = db_fallback {
        if is_db_measured(&db_val) {
            return postgres_direct_response(
                panel,
                endpoint,
                db_val,
                extra,
                outcome.reachable,
                outcome.status,
            );
        }
    }

    let reason = if invalid_incident_projection {
        "operator-service returned no incident projection"
    } else {
        not_measured_reason(&outcome)
    };
    let mut env = state
        .upstream
        .not_measured_envelope("operations", endpoint, reason);
    if let Value::Object(ref mut map) = env {
        map.insert("panel".to_string(), json!(panel));
        map.insert("measurement_status".to_string(), json!("not-measured"));
        map.insert("execution_authority".to_string(), json!(false));
        map.insert("zero_substitution_forbidden".to_string(), json!(true));
        map.insert("observed_unix_ms".to_string(), json!(now_unix_ms()));
        map.insert("upstream_reachable".to_string(), json!(outcome.reachable));
        map.insert("upstream_status".to_string(), json!(outcome.status));
        map.insert("meta".to_string(), extra);
    }
    json_no_store_response(StatusCode::OK, env)
}

pub(super) fn aggregate_upstream_response(
    state: &AppState,
    panel: &str,
    primary_endpoint: &str,
    parts: Vec<(&'static str, &'static str, UpstreamOutcome)>,
    db_fallback: Option<Value>,
    extra: Value,
) -> Response {
    let mut measured_count: usize = 0;
    let total_count = parts.len();
    let mut data_map = Map::new();
    let mut sources_map = Map::new();
    let mut any_reachable = false;
    let mut first_status: u16 = 0;
    let mut first_reason = "operator-service offline or unauthenticated";

    for (key, endpoint, outcome) in parts {
        if outcome.reachable {
            any_reachable = true;
        }
        if first_status == 0 && outcome.status != 0 {
            first_status = outcome.status;
        }
        if is_measured(&outcome) {
            measured_count += 1;
            if let Some(payload) = outcome.payload {
                data_map.insert(key.to_string(), payload);
            }
            sources_map.insert(
                key.to_string(),
                json!({
                    "endpoint": endpoint,
                    "measurement_state": "measured",
                    "reachable": true,
                    "status": outcome.status
                }),
            );
        } else {
            let reason = not_measured_reason(&outcome);
            first_reason = reason;
            data_map.insert(key.to_string(), Value::Null);
            sources_map.insert(
                key.to_string(),
                json!({
                    "endpoint": endpoint,
                    "measurement_state": "not-measured",
                    "reachable": outcome.reachable,
                    "status": outcome.status,
                    "reason": reason
                }),
            );
        }
    }

    if measured_count == 0 {
        if let Some(db_val) = db_fallback {
            if is_db_measured(&db_val) {
                return postgres_direct_response(
                    panel,
                    primary_endpoint,
                    db_val,
                    extra,
                    any_reachable,
                    first_status,
                );
            }
        }
        let mut env =
            state
                .upstream
                .not_measured_envelope("operations", primary_endpoint, first_reason);
        if let Value::Object(ref mut map) = env {
            map.insert("panel".to_string(), json!(panel));
            map.insert("measurement_status".to_string(), json!("not-measured"));
            map.insert("execution_authority".to_string(), json!(false));
            map.insert("zero_substitution_forbidden".to_string(), json!(true));
            map.insert("observed_unix_ms".to_string(), json!(now_unix_ms()));
            map.insert("upstream_reachable".to_string(), json!(any_reachable));
            map.insert("upstream_status".to_string(), json!(first_status));
            map.insert("sources".to_string(), Value::Object(sources_map));
            map.insert("meta".to_string(), extra);
        }
        return json_no_store_response(StatusCode::OK, env);
    }

    if let Some(ref db_val) = db_fallback {
        if panel == "live" {
            merge_db_live_fields(&mut data_map, db_val);
        } else {
            enrich_upstream_object_from_db(panel, &mut data_map, db_val);
        }
    }

    let state_label = if measured_count == total_count {
        "measured"
    } else {
        "partial"
    };

    json_no_store_response(
        StatusCode::OK,
        json!({
            "source": "operator-service",
            "domain": "operations",
            "panel": panel,
            "endpoint": primary_endpoint,
            "measurement_state": state_label,
            "measurement_status": state_label,
            "execution_authority": false,
            "zero_substitution_forbidden": true,
            "observed_unix_ms": now_unix_ms(),
            "measured_sources": measured_count,
            "total_sources": total_count,
            "sources": Value::Object(sources_map),
            "meta": extra,
            "data": Value::Object(data_map)
        }),
    )
}

pub(super) async fn page_operations(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("operations");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "operations",
        "live",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "endpoints": API_ENDPOINTS
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

pub(super) async fn api_operations_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    static OPS_SUMMARY_DB_CACHE: OnceLock<crate::perf_http::SingleflightTtlCache<u64, Value>> =
        OnceLock::new();
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            let cache = OPS_SUMMARY_DB_CACHE.get_or_init(|| {
                crate::perf_http::SingleflightTtlCache::new(Duration::from_secs(5), 8)
            });
            let db_scope = state.db.cache_scope_key();
            let db = state.db.clone();
            let val = match cache
                .get_or_try_load(db_scope, false, || async move {
                    let v = ops_repo::fetch_summary(&db).await;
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
    let (incidents, hil_queue, findings, detection, db_fallback) = tokio::join!(
        state.upstream.get_json("/incidents", auth),
        state.upstream.get_json("/hil-queue", auth),
        state.upstream.get_json("/findings", auth),
        state.upstream.get_json("/detection-readiness", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "summary",
        "/incidents",
        vec![
            ("incidents", "/incidents", incidents),
            ("hil_queue", "/hil-queue", hil_queue),
            ("findings", "/findings", findings),
            ("detection_readiness", "/detection-readiness", detection),
        ],
        db_fallback,
        json!({
            "panels": PANELS,
            "panel_count": PANELS.len()
        }),
    )
}

pub(super) fn is_db_envelope_meta_key(key: &str) -> bool {
    matches!(
        key,
        "measurement_status"
            | "measurement_state"
            | "source"
            | "domain"
            | "panel"
            | "endpoint"
            | "reason"
    )
}

pub(super) fn is_enrichable_count_key(key: &str) -> bool {
    matches!(
        key,
        "count"
            | "total"
            | "total_count"
            | "pending_total"
            | "open"
            | "active_count"
            | "critical_high"
            | "coverage_records"
            | "complete_records"
            | "sample_count"
    )
}

pub(super) fn merge_db_object_fields(
    target: &mut Map<String, Value>,
    db_obj: &Map<String, Value>,
    skip_meta: bool,
) {
    for (k, db_v) in db_obj {
        if skip_meta && is_db_envelope_meta_key(k) {
            continue;
        }
        if let Some(existing) = target.get_mut(k) {
            match (existing, db_v) {
                (slot @ Value::Null, _) => {
                    *slot = db_v.clone();
                }
                (Value::Array(up_arr), Value::Array(db_arr)) => {
                    if up_arr.is_empty() && !db_arr.is_empty() {
                        *up_arr = db_arr.clone();
                    }
                }
                (Value::Object(up_map), Value::Object(db_map)) => {
                    merge_db_object_fields(up_map, db_map, false);
                }
                (Value::Number(up_num), Value::Number(db_num)) => {
                    if is_enrichable_count_key(k)
                        && up_num.as_i64() == Some(0)
                        && db_num.as_i64().is_some_and(|n| n > 0)
                    {
                        *up_num = db_num.clone();
                    }
                }
                _ => {}
            }
        } else {
            target.insert(k.clone(), db_v.clone());
        }
    }
}

pub(super) fn enrich_incident_items_from_db(
    target: &mut Map<String, Value>,
    db_obj: &Map<String, Value>,
) {
    let Some(db_items) = db_obj.get("items").and_then(Value::as_array) else {
        return;
    };
    let Some(up_items) = target.get_mut("items").and_then(Value::as_array_mut) else {
        return;
    };
    let mut db_by_corr: std::collections::BTreeMap<String, &Map<String, Value>> =
        std::collections::BTreeMap::new();
    for item in db_items {
        if let Some(obj) = item.as_object() {
            for key_field in ["correlation_id", "canonical_incident_id"] {
                if let Some(id) = obj
                    .get(key_field)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    db_by_corr.entry(id.to_string()).or_insert(obj);
                }
            }
        }
    }
    let scope_sub_map = db_obj.get("scope_subscriptions").and_then(Value::as_object);
    let mut seen_corrs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for up_item in up_items.iter_mut() {
        let Some(up_obj) = up_item.as_object_mut() else {
            continue;
        };
        if let Some(smap) = scope_sub_map {
            let cur_sub = up_obj
                .get("subscription")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let scope_key = if cur_sub.starts_with("scope-") {
                Some(cur_sub.to_ascii_lowercase())
            } else if cur_sub.is_empty() {
                up_obj
                    .get("resource")
                    .or_else(|| up_obj.get("target_ref"))
                    .and_then(Value::as_str)
                    .and_then(|r| r.split('/').next())
                    .filter(|p| p.starts_with("scope-"))
                    .map(str::to_ascii_lowercase)
            } else {
                None
            };
            if let Some(sk) = scope_key {
                if let Some(real_sub) = smap.get(&sk).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    up_obj.insert("subscription".to_string(), Value::String(real_sub.to_string()));
                }
            }
        }
        let corr_key = up_obj
            .get("correlation_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                up_obj
                    .get("incident_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
            .map(ToOwned::to_owned);
        if let Some(ref k) = corr_key {
            seen_corrs.insert(k.clone());
            if let Some(db_map) = db_by_corr.get(k) {
                merge_db_object_fields(up_obj, db_map, false);
                if let Some(db_sub) = db_map
                    .get("subscription")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.starts_with("scope-"))
                {
                    let up_sub = up_obj
                        .get("subscription")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .unwrap_or("");
                    if up_sub.is_empty() || up_sub.starts_with("scope-") {
                        up_obj.insert("subscription".to_string(), Value::String(db_sub.to_string()));
                    }
                }
                for override_k in ["owner", "linked_hil", "exemption", "interventions"] {
                    if let Some(v) = db_map.get(override_k) {
                        let non_empty = match v {
                            Value::Null => false,
                            Value::String(s) => !s.is_empty(),
                            Value::Array(a) => !a.is_empty(),
                            _ => true,
                        };
                        if non_empty {
                            up_obj.insert(override_k.to_string(), v.clone());
                        }
                    }
                }
                // The operator service does not know the states recorded on this screen. The database
                // row carries the one that applies.
                let has_recorded_state = db_map
                    .get("interventions")
                    .and_then(Value::as_array)
                    .is_some_and(|ivs| {
                        ivs.iter().any(|iv| {
                            iv.get("target_status")
                                .and_then(Value::as_str)
                                .is_some_and(|s| !s.is_empty())
                        })
                    });
                let db_state = db_map.get("state").and_then(Value::as_str).unwrap_or("");
                if has_recorded_state && !db_state.is_empty() {
                    for state_k in ["state", "lifecycle_state", "status"] {
                        up_obj.insert(state_k.to_string(), json!(db_state));
                    }
                }
            }
        }
        if !up_obj.contains_key("state") || up_obj.get("state").is_some_and(Value::is_null) {
            let derived = up_obj
                .get("lifecycle_state")
                .or_else(|| up_obj.get("status"))
                .or_else(|| up_obj.get("disposition"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            if let Some(st) = derived {
                up_obj.insert("state".to_string(), Value::String(st));
            }
        }
        if !up_obj.contains_key("canonical_incident_number") {
            if let Some(num) = up_obj
                .get("incident_number")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
            {
                up_obj.insert("canonical_incident_number".to_string(), Value::String(num));
            }
        }
    }
    for db_item in db_items {
        let corr = db_item
            .get("correlation_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !corr.is_empty() && !seen_corrs.contains(corr) {
            seen_corrs.insert(corr.to_string());
            up_items.push(db_item.clone());
        }
    }
    let new_len = up_items.len();
    if let Some(Value::Number(cnt)) = target.get_mut("count") {
        if cnt.as_u64().is_some_and(|n| (n as usize) < new_len) {
            *cnt = serde_json::Number::from(new_len as u64);
        }
    }
}

pub(super) fn enrich_upstream_object_from_db(
    panel: &str,
    target: &mut Map<String, Value>,
    db_val: &Value,
) {
    if !is_db_measured(db_val) {
        return;
    }
    let Some(db_obj) = db_val.as_object() else {
        return;
    };
    merge_db_object_fields(target, db_obj, true);
    match panel {
        "incidents" => {
            enrich_incident_items_from_db(target, db_obj);
        }
        "hil-queue" => {
            let db_items = db_obj.get("items").and_then(Value::as_array);
            let db_total = db_obj.get("total_count").and_then(Value::as_i64);
            if let Some(queue_obj) = target.get_mut("queue").and_then(Value::as_object_mut) {
                let queue_empty = queue_obj
                    .get("items")
                    .and_then(Value::as_array)
                    .map_or(true, Vec::is_empty);
                if queue_empty {
                    if let Some(items) = db_items.filter(|arr| !arr.is_empty()) {
                        queue_obj.insert("items".to_string(), Value::Array(items.clone()));
                    }
                    if queue_obj.get("total").and_then(Value::as_i64).unwrap_or(0) == 0 {
                        if let Some(tot) = db_total.filter(|&n| n > 0) {
                            queue_obj.insert("total".to_string(), json!(tot));
                        }
                    }
                }
            }
        }
        "summary" => {
            if let Some(hil_obj) = target.get_mut("hil_queue").and_then(Value::as_object_mut) {
                let pending = hil_obj
                    .get("pending_total")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if pending > 0 && hil_obj.get("total").and_then(Value::as_i64) == Some(0) {
                    hil_obj.insert("total".to_string(), json!(pending));
                }
            }
        }
        _ => {}
    }
}

pub(super) const LIVE_DB_ENRICH_KEYS: &[&str] = &[
    "server_now_utc",
    "latest_event_at",
    "events_last_1h",
    "events_last_24h",
    "events_last_7d",
    "active_snapshot",
    "effective_scope",
    "ontology_resource_count",
    "hil_pending_count",
    "hil_preview",
    "hil_queue",
    "latest_audit_events",
    "realtime_resources",
    "source_health",
    "scope_counts",
    "scope_subscriptions",
    "heatmap_buckets",
    "heatmap_day_buckets",
    "heatmap_anchor_at",
    "heatmap_total_events",
    "heatmap_day_total_events",
    "recent_5m_buckets",
    "observed_at",
    "db_latency_ms",
    "latest_audit_seq",
    "counts",
];

pub(super) fn merge_db_live_fields(target: &mut Map<String, Value>, db_val: &Value) {
    if !is_db_measured(db_val) {
        return;
    }
    let Some(obj) = db_val.as_object() else {
        return;
    };
    for &key in LIVE_DB_ENRICH_KEYS {
        if !target.contains_key(key) {
            if let Some(val) = obj.get(key) {
                target.insert(key.to_string(), val.clone());
            }
        }
    }
    merge_live_incidents(target, obj);
}

/// Adds the recorded incidents that the operator service did not send, and the resource and title
/// of the ones that it did. Without an answer from the service the recorded incidents stand alone.
fn merge_live_incidents(target: &mut Map<String, Value>, db_obj: &Map<String, Value>) {
    let Some(db_incidents) = db_obj.get("incidents").filter(|v| v.is_array()) else {
        return;
    };
    let mut merged = match target.get("incidents") {
        None | Some(Value::Null) => {
            target.insert("incidents".to_string(), db_incidents.clone());
            return;
        }
        Some(Value::Array(items)) => Map::from_iter([("items".to_string(), json!(items))]),
        Some(Value::Object(list)) => list.clone(),
        Some(_) => return,
    };
    let recorded = Map::from_iter([("items".to_string(), db_incidents.clone())]);
    enrich_incident_items_from_db(&mut merged, &recorded);
    target.insert("incidents".to_string(), Value::Object(merged));
}

pub(super) async fn api_operations_live(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_live_inventory(&state.db).await)
        } else {
            None
        }
    };
    let (data_sources, incidents, activity, db_live) = tokio::join!(
        state.upstream.get_json("/system/data-sources", auth),
        state.upstream.get_json("/incidents", auth),
        state.upstream.get_json("/agents/activity", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "live",
        "/system/data-sources",
        vec![
            ("data_sources", "/system/data-sources", data_sources),
            ("incidents", "/incidents", incidents),
            ("agents_activity", "/agents/activity", activity),
        ],
        db_live,
        json!({
            "stream_endpoint": "/api/v1/operations/live/stream",
            "dropped_frames": 0
        }),
    )
}

pub(super) async fn build_live_stream_payload(
    state: &AppState,
    auth: Option<&str>,
    seq: u64,
    event_kind: &'static str,
) -> Value {
    static OPS_LIVE_DB_CACHE: OnceLock<crate::perf_http::SingleflightTtlCache<u64, Value>> =
        OnceLock::new();
    let db_fut = async {
        if state.db.is_configured() {
            let cache = OPS_LIVE_DB_CACHE.get_or_init(|| {
                crate::perf_http::SingleflightTtlCache::new(Duration::from_secs(4), 8)
            });
            let db_scope = state.db.cache_scope_key();
            let db = state.db.clone();
            let val = match cache
                .get_or_try_load(db_scope, false, || async move {
                    let v = ops_repo::fetch_live_stream_snapshot(&db).await;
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
    let (data_sources, incidents, db_snap_opt) = tokio::join!(
        state.upstream.get_json("/system/data-sources", auth),
        state.upstream.get_json("/incidents", auth),
        db_fut,
    );
    let ds_measured = is_measured(&data_sources);
    let inc_measured = is_measured(&incidents);
    if ds_measured || inc_measured {
        let measurement_state = if ds_measured && inc_measured {
            "measured"
        } else {
            "partial"
        };
        let mut frame = json!({
            "kind": event_kind,
            "seq": seq,
            "domain": "operations",
            "panel": "live",
            "source": "operator-service",
            "measurement_state": measurement_state,
            "measurement_status": measurement_state,
            "execution_authority": false,
            "zero_substitution_forbidden": true,
            "observed_unix_ms": now_unix_ms(),
            "dropped_frames": 0,
            "upstream_url": state.upstream.base_url(),
            "upstream_reachable": true,
            "data_sources": if ds_measured { data_sources.payload } else { None },
            "incidents": if inc_measured { incidents.payload } else { None },
            "reason": Value::Null
        });
        if let (Some(ref db_snap), Some(map)) = (&db_snap_opt, frame.as_object_mut()) {
            merge_db_live_fields(map, db_snap);
        }
        return frame;
    }

    if let Some(db_snap) = db_snap_opt {
        if is_db_measured(&db_snap) {
            return json!({
                "kind": event_kind,
                "seq": seq,
                "domain": "operations",
                "panel": "live",
                "source": "postgres-direct",
                "measurement_state": "measured",
                "measurement_status": "measured",
                "execution_authority": false,
                "zero_substitution_forbidden": true,
                "observed_unix_ms": now_unix_ms(),
                "server_now_utc": db_snap.get("server_now_utc").cloned().unwrap_or_else(|| json!("")),
                "latest_event_at": db_snap.get("latest_event_at").cloned().unwrap_or_else(|| json!("")),
                "events_last_1h": db_snap.get("events_last_1h").cloned().unwrap_or_else(|| json!(0)),
                "events_last_24h": db_snap.get("events_last_24h").cloned().unwrap_or_else(|| json!(0)),
                "recent_5m_buckets": db_snap.get("recent_5m_buckets").cloned().unwrap_or_else(|| json!([])),
                "scope_counts": db_snap.get("scope_counts").cloned().unwrap_or(Value::Null),
                "source_health": db_snap.get("source_health").cloned().unwrap_or_else(|| json!([])),
                "observed_at": db_snap.get("observed_at").cloned().unwrap_or_else(|| json!("")),
                "db_latency_ms": db_snap.get("db_latency_ms").cloned().unwrap_or(Value::Null),
                "latest_audit_seq": db_snap.get("latest_audit_seq").cloned().unwrap_or(Value::Null),
                "latest_audit_events": db_snap.get("latest_audit_events").cloned().unwrap_or_else(|| json!([])),
                "dropped_frames": 0,
                "upstream_url": state.upstream.base_url(),
                "upstream_reachable": false,
                "counts": db_snap.get("counts").cloned().unwrap_or(Value::Null),
                "realtime_resources": db_snap.get("realtime_resources").cloned().unwrap_or(Value::Null),
                "incidents": db_snap.get("incidents").cloned().unwrap_or(Value::Null),
                "hil_queue": db_snap.get("hil_queue").cloned().unwrap_or(Value::Null),
                "reason": Value::Null
            });
        }
    }

    let reason = Some(not_measured_reason(&data_sources));
    json!({
        "kind": event_kind,
        "seq": seq,
        "domain": "operations",
        "panel": "live",
        "source": "console-v1-rust",
        "measurement_state": "not-measured",
        "measurement_status": "not-measured",
        "execution_authority": false,
        "zero_substitution_forbidden": true,
        "observed_unix_ms": now_unix_ms(),
        "dropped_frames": 0,
        "upstream_url": state.upstream.base_url(),
        "upstream_reachable": data_sources.reachable || incidents.reachable,
        "data_sources": Value::Null,
        "incidents": Value::Null,
        "reason": reason
    })
}

/// Last event of a stream that ends as planned. The page opens the next stream and does not report a
/// lost connection.
pub(super) const LIVE_SSE_ROTATE: &str = "rotate";

/// Event sent at a position of the stream, or `None` after its planned end.
pub(super) fn live_stream_event_kind(seq: u64) -> Option<&'static str> {
    match seq {
        0 => Some("snapshot"),
        n if n < MAX_LIVE_SSE_TICKS => Some("tick"),
        MAX_LIVE_SSE_TICKS => Some(LIVE_SSE_ROTATE),
        _ => None,
    }
}

pub(super) async fn api_operations_live_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Ok(permit) = live_sse_limiter().try_acquire_owned() else {
        let mut resp = json_no_store_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "source": "console-v1-rust",
                "domain": "operations",
                "panel": "live",
                "measurement_state": "not-measured",
                "measurement_status": "not-measured",
                "execution_authority": false,
                "fail_closed": true,
                "error": "sse_capacity_exceeded",
                "max_connections": MAX_LIVE_SSE_CONNECTIONS,
                "observed_unix_ms": now_unix_ms(),
                "reason": "live SSE concurrent connection cap reached"
            }),
        );
        resp.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
        return resp;
    };

    let lease_guard = SseLeaseDropGuard::acquire(Arc::clone(&state.active_sse));
    let auth_owned = auth_header_str(&headers).map(ToString::to_string);
    let mut ticker = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(LIVE_SSE_INTERVAL_SECS),
        Duration::from_secs(LIVE_SSE_INTERVAL_SECS),
    );
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let event_stream = stream::unfold(
        (state, auth_owned, ticker, 0_u64, permit, lease_guard),
        |(state, auth_owned, mut ticker, seq, permit, lease_guard)| async move {
            let event_kind = live_stream_event_kind(seq)?;
            if seq > 0 {
                ticker.tick().await;
            }
            let payload = if event_kind == LIVE_SSE_ROTATE {
                json!({ "kind": LIVE_SSE_ROTATE, "seq": seq })
            } else {
                build_live_stream_payload(&state, auth_owned.as_deref(), seq, event_kind).await
            };
            let event = Event::default()
                .id(format!("ops-live-{seq}"))
                .event(event_kind)
                .retry(Duration::from_secs(LIVE_SSE_INTERVAL_SECS))
                .data(payload.to_string());
            Some((
                Ok::<Event, Infallible>(event),
                (
                    state,
                    auth_owned,
                    ticker,
                    seq.saturating_add(1),
                    permit,
                    lease_guard,
                ),
            ))
        },
    );

    let mut resp = Sse::new(event_stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    hdrs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    hdrs.insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    resp
}

pub(super) async fn api_operations_incidents(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let auth = auth_header_str(&headers);
    let path = with_optional_query("/incidents", &uri);
    let limit = query_param_value(&uri, "limit").and_then(|s| s.parse::<usize>().ok());
    let search = query_param_value(&uri, "q").or_else(|| query_param_value(&uri, "search"));
    let subscription = query_param_value(&uri, "subscription")
        .or_else(|| query_param_value(&uri, "sub"))
        .filter(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("all"));
    let db_fut = async {
        if state.db.is_configured() {
            Some(
                ops_repo::fetch_incidents_filtered_scoped(
                    &state.db,
                    limit,
                    search.as_deref(),
                    subscription.as_deref(),
                )
                .await,
            )
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(state.upstream.get_json(&path, auth), db_fut);
    single_upstream_response(
        &state,
        "incidents",
        &path,
        up,
        db_fallback,
        json!({
            "intervention_endpoint": "/api/v1/operations/incidents/intervention",
            "lifecycle_phases": ["investigate", "approve", "respond", "verify"]
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct CreateIncidentRequest {
    pub(super) title: String,
    pub(super) severity: String,
    pub(super) subscription: String,
    pub(super) resource: String,
    #[serde(default = "default_incident_vertical")]
    pub(super) vertical: String,
    pub(super) summary: String,
    #[serde(default)]
    pub(super) idempotency_key: Option<String>,
}

pub(super) fn default_incident_vertical() -> String {
    "sre".to_string()
}

pub(super) fn manual_incident_id(actor: &str, request_key: &str) -> String {
    let input = json!([actor, request_key]).to_string();
    format!(
        "INC-V4-{}",
        fdai_contracts::digest::sha256_hex_raw(input.as_bytes())
    )
}

pub(super) fn manual_incident_write_identity(
    actor: &str,
    request_key: Option<&str>,
) -> Result<(String, String), &'static str> {
    use fdai_http_runtime::ring::rand::{SecureRandom as _, SystemRandom};

    if let Some(key) = request_key {
        return Ok((manual_incident_id(actor, key), key.to_string()));
    }

    let mut random = [0; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| "incident_identity_generation_failed")?;
    let nonce = fdai_contracts::digest::hex_lower(&random);
    Ok((format!("INC-V4-{nonce}"), format!("inc-create-{nonce}")))
}

pub(super) async fn api_operations_create_incident(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateIncidentRequest>,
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
    let title = req.title.trim();
    let title_len = title.chars().count();
    if !(5..=160).contains(&title_len) || has_disallowed_control_chars(title) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_title",
                "message": "Incident title must be 5 to 160 characters without control characters."
            }),
        );
    }

    let severity = req.severity.trim().to_ascii_lowercase();
    if !matches!(severity.as_str(), "critical" | "high" | "medium" | "low") {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_severity",
                "message": "Severity must be one of: critical, high, medium, low."
            }),
        );
    }

    let subscription = req.subscription.trim();
    if !is_safe_path_segment(subscription) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_subscription",
                "message": "A valid target subscription identifier is required."
            }),
        );
    }

    let resource = req.resource.trim();
    let resource_len = resource.chars().count();
    if !(2..=120).contains(&resource_len) || has_disallowed_control_chars(resource) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_resource",
                "message": "Target resource must be 2 to 120 characters without control characters."
            }),
        );
    }

    let vertical = req.vertical.trim().to_ascii_lowercase();
    if !matches!(vertical.as_str(), "sre" | "security" | "finops") {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_vertical",
                "message": "Vertical must be one of: sre, security, finops."
            }),
        );
    }

    let summary = req.summary.trim();
    let summary_len = summary.chars().count();
    if !(10..=2000).contains(&summary_len) || has_disallowed_control_chars(summary) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_summary",
                "message": "Summary must be 10 to 2000 characters without control characters."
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
                    "message": "A valid idempotency_key format is required."
                }),
            );
        }
    }

    let auth = auth_header_str(&headers);
    let key = req
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .map_or_else(|| format!("inc-create-{}", now_unix_ms()), ToString::to_string);
    let payload_body = json!({
        "idempotency_key": key,
        "title": title,
        "severity": severity,
        "subscription": subscription,
        "resource": resource,
        "vertical": vertical,
        "summary": summary,
        "origin": "human-manual"
    });
    let up = state
        .upstream
        .post_json_with_headers("/incidents", payload_body, auth, &[(IDEMPOTENCY_HEADER, &key)])
        .await;

    let successful_reply = up.reachable && (200..300).contains(&up.status);
    let confirmed = successful_reply
        && up.payload.as_ref().is_some_and(|body| {
            let valid_identity = body
                .get("incident_id")
                .or_else(|| body.get("id"))
                .and_then(Value::as_str)
                .is_some_and(is_safe_path_segment);
            let no_negative_indicator = ["recorded", "persisted"]
                .iter()
                .all(|flag| body.get(*flag).is_none_or(|value| value.as_bool() == Some(true)));
            let confirmed_status = up.status == 201
                || (up.status == 200
                    && (body["recorded"] == true || body["persisted"] == true));
            valid_identity && no_negative_indicator && confirmed_status
        });
    if confirmed {
        return json_no_store_response(
            StatusCode::CREATED,
            json!({
                "source": "operator-service",
                "domain": "operations",
                "panel": "incidents",
                "endpoint": "/incidents",
                "measurement_state": "measured",
                "measurement_status": "measured",
                "recorded": true,
                "persisted": true,
                "fail_closed": false,
                "execution_authority": false,
                "origin": "human-manual",
                "observed_unix_ms": now_unix_ms(),
                "upstream_status": up.status,
                "data": up.payload
            }),
        );
    }

    // A transport failure can occur after Operator has committed the incident.
    if up.reachable && matches!(up.status, 404 | 405 | 501) && state.db.mutations_allowed() {
        let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
            Ok(a) => a,
            Err((status, code)) => {
                return json_no_store_response(
                    status,
                    json!({
                        "source": "console-v1-rust",
                        "domain": "operations",
                        "panel": "incidents",
                        "endpoint": "/incidents",
                        "measurement_state": "not-measured",
                        "measurement_status": "not-measured",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "origin": "human-manual",
                        "observed_unix_ms": now_unix_ms(),
                        "error": code,
                        "reason": "Verified operator credentials are required to persist direct DB incidents."
                    }),
                );
            }
        };
        let ts = now_unix_ms();
        let supplied_key = req.idempotency_key.as_deref().map(str::trim);
        let (inc_id, idem) = match manual_incident_write_identity(&actor, supplied_key) {
            Ok(identity) => identity,
            Err(code) => {
                eprintln!("{code}");
                return json_no_store_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({
                        "domain": "operations",
                        "panel": "incidents",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "error": code,
                    }),
                );
            }
        };
        let kv_key = format!("console_v1:operations:incident:{inc_id}");
        let stored = json!({
            "id": inc_id,
            "title": title,
            "severity": severity,
            "subscription": subscription,
            "resource": resource,
            "vertical": vertical,
            "summary": summary,
            "actor": actor,
            "origin": "human-manual",
            "idempotency_key": idem,
            "observed_unix_ms": ts
        });
        match state
            .db
            .create_audited_manual_incident(&kv_key, &stored.to_string(), &actor, &idem)
            .await
        {
            Ok(receipt) => {
                return json_no_store_response(
                    StatusCode::CREATED,
                    json!({
                        "source": "postgres-direct",
                        "domain": "operations",
                        "panel": "incidents",
                        "endpoint": "/incidents",
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "recorded": true,
                        "persisted": true,
                        "fail_closed": false,
                        "execution_authority": false,
                        "origin": "human-manual",
                        "observed_unix_ms": ts,
                        "data": {
                            "id": inc_id,
                            "incident_id": inc_id,
                            "receipt": receipt
                        }
                    }),
                );
            }
            Err(code) => {
                return json_no_store_response(
                    if code == "incident_idempotency_conflict" {
                        StatusCode::CONFLICT
                    } else {
                        StatusCode::SERVICE_UNAVAILABLE
                    },
                    json!({
                        "source": "postgres-direct",
                        "domain": "operations",
                        "panel": "incidents",
                        "endpoint": "/incidents",
                        "measurement_state": "not-measured",
                        "measurement_status": "not-measured",
                        "recorded": false,
                        "persisted": false,
                        "fail_closed": true,
                        "execution_authority": false,
                        "origin": "human-manual",
                        "observed_unix_ms": ts,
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
            "source": "console-v1-rust",
            "domain": "operations",
            "panel": "incidents",
            "endpoint": "/incidents",
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "recorded": false,
            "persisted": false,
            "db_writes_enabled": state.db.mutations_allowed(),
            "fail_closed": true,
            "execution_authority": false,
            "origin": "human-manual",
            "observed_unix_ms": now_unix_ms(),
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "reason": if !up.reachable || successful_reply {
                "incident_creation_outcome_unknown"
            } else {
                not_measured_reason(&up)
            },
            "data": up.payload
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct IncidentInterventionRequest {
    pub(super) correlation_id: String,
    pub(super) action: String,
    pub(super) reason: String,
    #[serde(default)]
    pub(super) idempotency_key: Option<String>,
    #[serde(default)]
    pub(super) target_status: Option<String>,
    #[serde(default)]
    pub(super) owner: Option<String>,
    #[serde(default)]
    pub(super) ttl_days: Option<u32>,
    #[serde(default)]
    pub(super) channel: Option<String>,
    #[serde(default)]
    pub(super) linked_hil_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct IncidentHilRequestPayload {
    pub(super) correlation_id: String,
    pub(super) action_type: String,
    pub(super) target_resource_ref: String,
    pub(super) reason: String,
    /// Read only for an action whose values a person chooses, see `change::chosen_by_person`.
    #[serde(default)]
    pub(super) parameters: Value,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) severity: Option<String>,
    #[serde(default)]
    pub(super) rule_id: Option<String>,
    #[serde(default)]
    pub(super) category: Option<String>,
    #[serde(default)]
    pub(super) mode: Option<String>,
    #[serde(default)]
    pub(super) rollback_ref: Option<String>,
    #[serde(default)]
    pub(super) stop_condition: Option<String>,
    #[serde(default)]
    pub(super) blast_radius: Option<String>,
    #[serde(default)]
    pub(super) dry_run_summary: Option<String>,
    #[serde(default)]
    pub(super) dry_run_summary_en: Option<String>,
    /// How many copies of an app in a cluster are wanted. Empty means one more or one fewer.
    #[serde(default)]
    pub(super) replica_count: Option<i64>,
    #[serde(default)]
    pub(super) idempotency_key: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct IncidentReprobeRequest {
    pub(super) correlation_id: String,
    #[serde(default)]
    pub(super) mode: Option<String>,
}
