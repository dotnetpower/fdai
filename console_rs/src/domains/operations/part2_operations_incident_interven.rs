// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_operations_incident_interven` split from `operations`.

#[allow(unused_imports)]
use super::*;
use fdai_domain_core::change_freeze::ADMINISTRATOR;
use fdai_http_runtime::incident_interventions::{
    Intervention, InterventionError, InterventionOutcome, RequestedAction,
};

/// The Core takes the key of a write only from this header.
pub(super) const IDEMPOTENCY_HEADER: &str = "idempotency-key";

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
    if !matches!(
        action,
        "guidance"
            | "dev_exception"
            | "close"
            | "triage_status"
            | "assign_owner"
            | "exempt_ttl"
            | "escalate"
            | "hil_request"
    ) {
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
                "message": "Unsupported incident action type."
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

    let text = |value: &Option<String>| {
        value.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string)
    };
    // Both ways to store the request use one key, so a repeat never stores it twice.
    let idem = text(&req.idempotency_key)
        .unwrap_or_else(|| format!("inc-int-{corr_id}-{}", now_unix_ms()));
    let auth = auth_header_str(&headers);
    let upstream_path = format!("/incidents/{corr_id}/interventions");
    // A console without write access to the database has only the Core to store the request.
    let through_core = matches!(action, "guidance" | "dev_exception" | "close")
        || !state.db.mutations_allowed();
    let up = if through_core {
        state
            .upstream
            .post_json_with_headers(
                &upstream_path,
                json!({
                    "action": action, "reason": reason, "idempotency_key": idem,
                    "target_status": req.target_status, "owner": req.owner,
                    "ttl_days": req.ttl_days, "channel": req.channel,
                    "linked_hil_id": req.linked_hil_id
                }),
                auth,
                &[(IDEMPOTENCY_HEADER, &idem)],
            )
            .await
    } else {
        UpstreamOutcome {
            reachable: false,
            status: 0,
            payload: None,
        }
    };

    let refused = up.payload.as_ref().is_some_and(|body| body["recorded"] == false);
    if up.reachable && (200..300).contains(&up.status) && !refused {
        return intervention_recorded(
            "operator-service",
            corr_id,
            action,
            up.payload.unwrap_or(Value::Null),
            // This console cannot store what keeps the alerts back, so they still come.
            json!({
                "upstream_status": up.status,
                "alerts": (action == "exempt_ttl").then(|| json!({ "muted": 0, "why": "db_writes_disabled" }))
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
                        "source": "console-v1-rust",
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
        let intervention = Intervention {
            correlation_id: corr_id.to_string(),
            action: action.to_string(),
            reason: reason.to_string(),
            actor,
            idempotency_key: idem,
            target_status: text(&req.target_status),
            owner: text(&req.owner),
            ttl_days: req.ttl_days.map(|d| d.clamp(1, 365)),
            channel: text(&req.channel)
                .filter(|s| matches!(s.as_str(), "slack" | "teams" | "email" | "ops-channel")),
            linked_hil_id: text(&req.linked_hil_id).filter(|s| is_safe_path_segment(s)),
            ..Default::default()
        };
        return match store_intervention(&state, &intervention).await {
            Ok(receipt) => intervention_recorded(
                "postgres-direct",
                corr_id,
                action,
                receipt,
                json!({
                    "alerts": except_alerts(&state, &headers, &intervention).await,
                    "endpoint": upstream_path,
                    "webhook_configured": ops_webhook_configured()
                }),
            ),
            Err((status, code)) => json_no_store_response(
                status,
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
                    "observed_unix_ms": now_unix_ms(),
                    "correlation_id": corr_id,
                    "reason": code
                }),
            ),
        };
    }

    let status = if up.reachable && matches!(up.status, 400 | 401 | 403 | 404 | 409 | 422 | 429) {
        StatusCode::from_u16(up.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let refusal = up.payload.as_ref().and_then(|body| body["reason"].as_str());
    let reason = refusal.map_or_else(|| not_measured_reason(&up).to_string(), ToString::to_string);

    json_no_store_response(
        status,
        json!({
            "source": "console-v1-rust",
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
            "reason": reason,
            "data": up.payload
        }),
    )
}

/// Keeps back the alerts of an incident after its exception is stored. `null` for every other action.
async fn except_alerts(state: &AppState, headers: &HeaderMap, stored: &Intervention) -> Value {
    if stored.action != "exempt_ttl" {
        return Value::Null;
    }
    let name = crate::people_names::person_name(state, headers, &stored.actor).await;
    let by = (stored.actor.as_str(), name.as_str());
    ops_repo::mute_excepted_incident(&state.db, &stored.correlation_id, stored.ttl_days.unwrap_or(30), &stored.idempotency_key, by).await
}

/// Stores an intervention in the database, and names the status and reason of a refusal.
async fn store_intervention(
    state: &AppState,
    intervention: &Intervention,
) -> Result<Value, (StatusCode, String)> {
    let refusal = |status, code: &str| Err((status, code.to_string()));
    match state.db.record_intervention(intervention).await {
        Ok(InterventionOutcome::Recorded(receipt) | InterventionOutcome::Replayed(receipt)) => {
            Ok(receipt)
        }
        Ok(InterventionOutcome::Conflict) => refusal(StatusCode::CONFLICT, "idempotency_conflict"),
        Ok(InterventionOutcome::UnknownIncident) => {
            refusal(StatusCode::NOT_FOUND, "incident_not_found")
        }
        Err(InterventionError::Invalid(code)) => refusal(StatusCode::BAD_REQUEST, code),
        Err(InterventionError::Unsupported) => {
            refusal(StatusCode::UNPROCESSABLE_ENTITY, "unsupported_intervention_action")
        }
        Err(InterventionError::Storage(code)) => refusal(StatusCode::SERVICE_UNAVAILABLE, &code),
    }
}

/// Asks the Core to store a requested change, for a console that may not write to the database.
async fn request_action_through_core(
    state: &AppState,
    auth: Option<&str>,
    corr_id: &str,
    reason: &str,
    idem: &str,
    requested: &RequestedAction,
) -> Result<Value, (StatusCode, String)> {
    let body = json!({
        "action": "hil_request",
        "reason": reason,
        "idempotency_key": idem,
        "action_type": requested.action_type,
        "target_resource_ref": requested.target_resource_ref,
        "parameters": requested.parameters,
        "mode": if requested.enforce { "enforce" } else { "shadow" },
        "severity": requested.severity,
        "rule_id": requested.rule_id,
        "category": requested.category,
        "title": requested.title,
        "rollback_ref": requested.rollback_ref,
        "stop_condition": requested.stop_condition,
        "blast_radius": requested.blast_radius,
        "dry_run_summary": requested.dry_run_summary,
        "dry_run_summary_en": requested.dry_run_summary_en,
    });
    let path = format!("/incidents/{corr_id}/interventions");
    let headers = [(IDEMPOTENCY_HEADER, idem)];
    let up = state.upstream.post_json_with_headers(&path, body, auth, &headers).await;
    match up.payload {
        Some(receipt) if (200..300).contains(&up.status) && receipt["approval_id"].is_string() => {
            Ok(receipt)
        }
        payload => {
            let refused = up.reachable && matches!(up.status, 400 | 401 | 403 | 409 | 422 | 429);
            let status = StatusCode::from_u16(up.status)
                .ok()
                .filter(|_| refused)
                .unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
            let reason = payload.as_ref().and_then(|body| body["reason"].as_str());
            let fallback = if up.reachable { "core_refused_request" } else { "db_mutations_disabled" };
            Err((status, reason.unwrap_or(fallback).to_string()))
        }
    }
}

/// The answer for a stored intervention. `dispatch_status` says what the record does: with
/// `no_consumer` it changes nothing, and the page has to say so.
fn intervention_recorded(
    source: &str,
    corr_id: &str,
    action: &str,
    receipt: Value,
    extra: Value,
) -> Response {
    let mut body = json!({
        "source": source,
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
        "dispatch_status": receipt["dispatch_status"],
        "effect": receipt["effect"],
        "data": receipt
    });
    if let (Some(body), Value::Object(extra)) = (body.as_object_mut(), extra) {
        body.extend(extra);
    }
    json_no_store_response(StatusCode::OK, body)
}

fn ops_webhook_configured() -> bool {
    [
        "FDAI_SLACK_OPS_WEBHOOK_URL",
        "FDAI_SLACK_WEBHOOK_URL",
        "FDAI_TEAMS_OPS_ENDPOINT",
        "FDAI_TEAMS_WEBHOOK_URL",
        "FDAI_ALERT_WEBHOOK_URL",
    ]
    .iter()
    .find_map(|name| fdai_contracts::runtime_settings::var(name).ok())
    .is_some_and(|value| !value.trim().is_empty())
        || fdai_contracts::telegram::alert_destination().is_some()
}

pub(super) async fn api_operations_incident_hil_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IncidentHilRequestPayload>,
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
                "error": code
            }),
        );
    }
    let corr_id = req.correlation_id.trim();
    let action_type = req.action_type.trim();
    let target_ref = req.target_resource_ref.trim().trim_start_matches("resource:");
    let reason = req.reason.trim();
    if !is_safe_path_segment(corr_id)
        || action_type.is_empty()
        || action_type.len() > 160
        || target_ref.is_empty()
        || target_ref.len() > 512
        || !(5..=2000).contains(&reason.chars().count())
        || has_disallowed_control_chars(action_type)
        || has_disallowed_control_chars(target_ref)
        || has_disallowed_control_chars(reason)
    {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "recorded": false,
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_hil_request_payload",
                "message": "Valid correlation_id, action_type, target_resource_ref, and reason (5-2000 chars) are required."
            }),
        );
    }
    let ts = now_unix_ms();
    let text = |value: &Option<String>| {
        value.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string)
    };
    let idem = text(&req.idempotency_key)
        .filter(|s| is_safe_path_segment(s))
        .unwrap_or_else(|| format!("idem-hil-{corr_id}-{ts}"));
    let parameters = if fdai_agents::change::chosen_by_person(action_type) {
        req.parameters.clone()
    } else {
        ops_repo::judged_parameters(&state.db, action_type, target_ref).await
    };
    // A value that no dry run could accept is refused while the person still has the form open.
    if fdai_agents::change::chosen_by_person(action_type) {
        let refused = match fdai_agents::change::plan(action_type, target_ref, &parameters) {
            Err(code) => Some(code.to_string()),
            Ok(_) => ops_repo::undeclared_argument(&state.db, action_type, &parameters).await,
        };
        if let Some(code) = refused {
            return json_no_store_response(
                StatusCode::BAD_REQUEST,
                json!({"domain": "operations", "panel": "incidents", "recorded": false, "fail_closed": true,
                    "execution_authority": false, "observed_unix_ms": now_unix_ms(), "error": code}),
            );
        }
    }
    let requested = RequestedAction {
        action_type: action_type.to_string(),
        target_resource_ref: target_ref.to_string(),
        parameters: ops_repo::with_replica_count(parameters, action_type, target_ref, req.replica_count),
        enforce: req.mode.as_deref().map(str::trim) == Some("enforce"),
        severity: text(&req.severity),
        rule_id: text(&req.rule_id),
        category: text(&req.category),
        title: text(&req.title),
        // The person who approves reads only what is known. Nothing is filled in here.
        rollback_ref: text(&req.rollback_ref),
        stop_condition: text(&req.stop_condition),
        blast_radius: text(&req.blast_radius),
        dry_run_summary: text(&req.dry_run_summary),
        dry_run_summary_en: text(&req.dry_run_summary_en),
    };
    // The approval request and its link on the incident timeline are stored together.
    let stored = if state.db.mutations_allowed() {
        match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
            Ok(actor) => {
                let intervention = Intervention {
                    correlation_id: corr_id.to_string(),
                    action: String::from("hil_request"),
                    reason: reason.to_string(),
                    actor,
                    idempotency_key: idem.clone(),
                    requested: Some(requested),
                    ..Default::default()
                };
                store_intervention(&state, &intervention).await
            }
            Err((status, code)) => Err((status, code.to_string())),
        }
    } else {
        let auth = auth_header_str(&headers);
        request_action_through_core(&state, auth, corr_id, reason, &idem, &requested).await
    };
    let receipt = match stored {
        Ok(receipt) => receipt,
        Err((status, code)) => {
            return json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "incidents",
                    "recorded": false,
                    "persisted": false,
                    "fail_closed": true,
                    "execution_authority": false,
                    "observed_unix_ms": ts,
                    "error": code
                }),
            );
        }
    };
    let approval_id = receipt["approval_id"].as_str().unwrap_or_default();

    json_no_store_response(
        StatusCode::OK,
        json!({
            "source": if state.db.mutations_allowed() { "postgres-direct" } else { "operator-service" },
            "domain": "operations",
            "panel": "incidents",
            "measurement_state": "measured",
            "measurement_status": "measured",
            "recorded": true,
            "persisted": true,
            "fail_closed": false,
            "execution_authority": false,
            "observed_unix_ms": ts,
            "correlation_id": corr_id,
            "approval_id": approval_id,
            "idempotency_key": idem,
            "idempotent_replay": receipt["idempotent_replay"],
            "hil_url": format!("/operations/hil-queue?item={approval_id}")
        }),
    )
}

pub(super) async fn api_operations_incident_reprobe(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IncidentReprobeRequest>,
) -> Response {
    let corr_id = req.correlation_id.trim();
    if !is_safe_path_segment(corr_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "incidents",
                "measurement_state": "not-measured",
                "fail_closed": true,
                "execution_authority": false,
                "observed_unix_ms": now_unix_ms(),
                "error": "invalid_correlation_id"
            }),
        );
    }
    let mode = match req.mode.as_deref().map(str::trim) {
        Some("reanalyze") => "reanalyze",
        _ => "reprobe",
    };
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_incidents_filtered(&state.db, Some(100), Some(corr_id)).await)
        } else {
            None
        }
    };
    let up_path = format!("/incidents?q={corr_id}");
    let (up, db_fallback) = tokio::join!(state.upstream.get_json(&up_path, auth), db_fut);
    let matched = up
        .payload
        .as_ref()
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter().find(|it| {
                it.get("correlation_id").and_then(Value::as_str) == Some(corr_id)
                    || it.get("canonical_incident_id").and_then(Value::as_str) == Some(corr_id)
                    || it.get("canonical_incident_number").and_then(Value::as_str) == Some(corr_id)
            })
        })
        .cloned()
        .or_else(|| {
            db_fallback
                .as_ref()
                .and_then(|v| v.get("items"))
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find(|it| {
                        it.get("correlation_id").and_then(Value::as_str) == Some(corr_id)
                            || it.get("canonical_incident_id").and_then(Value::as_str)
                                == Some(corr_id)
                            || it.get("canonical_incident_number").and_then(Value::as_str)
                                == Some(corr_id)
                    })
                })
                .cloned()
        });
    let ts = now_unix_ms();
    let observed_state = matched
        .as_ref()
        .and_then(|it| it.get("state").and_then(Value::as_str))
        .unwrap_or("unknown");
    let history_count = matched
        .as_ref()
        .and_then(|it| it.get("history_count").and_then(Value::as_i64))
        .unwrap_or(0);
    let source = if up.reachable && (200..300).contains(&up.status) {
        "operator-service"
    } else if db_fallback.is_some() {
        "postgres-direct"
    } else {
        "not-measured"
    };
    let measured = matched.is_some();
    json_no_store_response(
        StatusCode::OK,
        json!({
            "source": source,
            "domain": "operations",
            "panel": "incidents",
            "mode": mode,
            "correlation_id": corr_id,
            "measurement_state": if measured { "measured" } else { "not-measured" },
            "measurement_status": if measured { "measured" } else { "not-measured" },
            "execution_authority": false,
            "observed_unix_ms": ts,
            "observed_state": observed_state,
            "history_count": history_count,
            "item": matched
        }),
    )
}

/// Whether the signed-in person may decide, so that the screen says it before a button is pressed.
/// `can_decide` is null when the service did not name the roles.
pub(super) fn decider(person: &UpstreamOutcome, signs_in: bool) -> Value {
    let roles: Vec<&str> = person
        .payload
        .as_ref()
        .filter(|_| person.reachable && person.status == 200)
        .and_then(|body| body.pointer("/principal/roles"))
        .and_then(Value::as_array)
        .map(|roles| roles.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let held = |name: &&str| roles.iter().any(|role| role.eq_ignore_ascii_case(name));
    let role = ["Owner", "Approver", "Contributor", "Reader"].into_iter().find(held);
    json!({
        "can_decide": role.map(|name| matches!(name, "Owner" | "Approver")),
        "role": role,
        "sign_in": if signs_in { "entra" } else { "local" }
    })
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
    let (person, queue, db_fallback) = tokio::join!(
        state.upstream.get_json("/iam/self", auth),
        state.upstream.get_json(&queue_path, auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "hil-queue",
        "/hil-queue",
        vec![
            ("queue", "/hil-queue", queue),
        ],
        db_fallback,
        json!({
            "decision_endpoint": "/api/v1/operations/hil-queue/decision",
            "decider": decider(&person, crate::access_gate::is_console_access_gate_enforced(&state)),
            "silence_denies": true,
            "safeguards_required": 7
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct HilDecisionRequest {
    pub(super) approval_id: String,
    pub(super) decision: String,
    /// Optional. An empty reason is stored as it is.
    #[serde(default)]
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
    if reason.chars().count() > 2000 || has_disallowed_control_chars(reason) {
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
                "message": "A reason is optional. It must have at most 2000 characters and no control characters."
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
    let idem = req
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("hil-dec-{approval_id}-{}", now_unix_ms()));
    let key_header = [(IDEMPOTENCY_HEADER, idem.as_str())];
    let body = json!({
        "decision": decision,
        "reason": reason,
        "idempotency_key": idem
    });

    let primary_path = format!("/hil/{approval_id}/operator-decision");
    let mut up = state
        .upstream
        .post_json_with_headers(&primary_path, body.clone(), auth, &key_header)
        .await;
    let mut used_path = primary_path;

    if up.reachable && (up.status == 404 || up.status == 405) {
        let fallback_path = format!("/hil/{approval_id}/decision");
        up = state
            .upstream
            .post_json_with_headers(&fallback_path, body, auth, &key_header)
            .await;
        used_path = fallback_path;
    }

    let upstream_recorded = up
        .payload
        .as_ref()
        .and_then(|payload| payload.get("recorded"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if up.reachable && (200..300).contains(&up.status) && upstream_recorded {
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

    // Without a stored receipt from the operator service, record the decision here. An explicit
    // refusal (401, 403, 409, 429, or a server error) is never bypassed.
    let upstream_did_not_record = !up.reachable
        || matches!(up.status, 404 | 405 | 501)
        || (200..300).contains(&up.status);
    if upstream_did_not_record && state.db.mutations_allowed() {
        let policy = crate::mutation_auth::MutationAuthPolicy::deciding_approver();
        let verified =
            crate::mutation_auth::verify_mutation_actor(&headers, state.db.is_configured(), policy).await;
        let person = match verified {
            Ok(a) => a,
            Err((status, code)) => {
                return json_no_store_response(
                    status,
                    json!({
                        "source": "console-v1-rust",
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
        let actor = person.id.clone();
        let own = if decision == "approve" {
            ops_repo::own_request(&state.db, approval_id, &actor).await
        } else {
            ops_repo::OwnRequest::No
        };
        let own_code = match own {
            ops_repo::OwnRequest::Refused => Some("own_request"),
            ops_repo::OwnRequest::RestartRefused => Some("own_restart"),
            ops_repo::OwnRequest::No | ops_repo::OwnRequest::RestartAllowed => None,
        };
        let held = if decision == "approve" && !person.owner {
            ops_repo::needs_an_administrator(&state.db, approval_id).await
        } else {
            None
        };
        if let Some(code) = own_code.or(held) {
            return json_no_store_response(
                StatusCode::FORBIDDEN,
                json!({
                    "source": "console-v1-rust",
                    "domain": "operations",
                    "panel": "hil-queue",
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
                    "message": if own_code.is_some() {
                        "Another person than the one who asked must approve."
                    } else if code == "work_needs_administrator" {
                        "Somebody works on this resource, so an administrator must approve."
                    } else {
                        "A freeze period is active for this resource, so an administrator must approve."
                    }
                }),
            );
        }
        let ts = now_unix_ms();
        let kv_key = format!("console_v1:operations:hil_decision:{approval_id}");
        let stored = json!({
            "approval_id": approval_id,
            "decision": decision,
            "reason": reason,
            "actor": actor,
            "actor_name": person.name,
            // The agents let a change through a freeze only with the answer of an owner.
            "actor_role": if person.owner { ADMINISTRATOR } else { "approver" },
            "own_request": own == ops_repo::OwnRequest::RestartAllowed,
            "approver_executor_separated": true,
            "silence_denies": true,
            "idempotency_key": idem,
            "observed_unix_ms": ts
        });
        match state
            .db
            .record_first_audited_decision(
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
                let failure = if code == "decision_already_recorded" {
                    StatusCode::CONFLICT
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                };
                return json_no_store_response(
                    failure,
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
            "source": "console-v1-rust",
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
    let linked_alert = query_param_value(&uri, "alert");
    let findings_path = if linked_alert.is_some() {
        String::from("/findings")
    } else {
        with_optional_query("/findings", &uri)
    };
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_alert_quality(&state.db, linked_alert.as_deref()).await)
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
            // fdai-ignore: fdai-ql/rust-log-injection reason=reason is one of the fixed codes of this module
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

pub(super) async fn api_operations_baselines(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_baselines(&state.db);
    database_response(&state, "configuration-baselines", read, json!({ "read_only": true, "auto_overwrite_forbidden": true })).await
}

pub(super) async fn api_operations_conversation_delivery(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_conversation_delivery(&state.db);
    database_response(&state, "conversation-delivery", read, json!({ "channels": ["web", "teams", "slack", "telegram", "webhook", "email"] })).await
}

pub(super) async fn api_operations_automation(State(state): State<AppState>) -> Response {
    let extra = json!({
        "covered_panels": [
            "workflow-apps",
            "automation-blueprints",
            "processes",
            "scheduler-runs",
            "background-tasks",
            "scheduled-continuations"
        ],
        "background_tasks_read_only": true
    });
    database_response(&state, "automation", ops_repo::fetch_workflows_and_processes(&state.db), extra).await
}

pub(super) async fn api_operations_workflow_apps(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_workflows_and_processes(&state.db);
    database_response(&state, "workflow-apps", read, json!({ "default_mode": "shadow" })).await
}

pub(super) async fn api_operations_automation_blueprints(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_workflows_and_processes(&state.db);
    database_response(&state, "automation-blueprints", read, json!({ "shadow_default": true })).await
}

pub(super) async fn api_operations_processes(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_processes(&state.db);
    database_response(&state, "processes", read, json!({ "read_only": true })).await
}

pub(super) async fn api_operations_scheduler_runs(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_scheduler_runs_with_root(&state.db, &state.workspace_root);
    database_response(&state, "scheduler-runs", read, json!({ "durable_journal": true })).await
}
