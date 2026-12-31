// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The rules of the operating rules screen: the list, turning one on or off, and who did it.

use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use fdai_http_runtime::rule_switch::SwitchedBy;

/// Every rule that can be switched, what it found, and the resources, for one subscription or all.
pub(super) async fn api_governance_rules_index(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    let params = parse_query_params(query.as_deref());
    let outcomes = fetch_live_shield_outcomes(&state, &headers).await;
    let subscription = params.get("subscription").map(String::as_str);
    let mut data = gov_repo::fetch_rules_index(&state.db, subscription, outcomes.as_ref()).await;
    if state.stencil.is_watermark_free_lite() {
        for rule in data["rules"].as_array_mut().into_iter().flatten() {
            rule["detect_only"] = json!(true);
        }
    }
    answer("/api/v1/governance/rules/index", data)
}

pub(super) async fn api_governance_reference_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    answer("/api/v1/governance/rules/reference", gov_repo::fetch_reference_rules(&state.db).await)
}

const RECHECK: &str = "/api/v1/governance/rules/{rule_id}/request-verify";

/// Asks Core to read the resources of a rule from Azure again and to judge the rule afterwards.
pub(super) async fn api_governance_rule_request_verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
) -> Response {
    let actor = match check_doc_mutation_guards(&headers, RECHECK, state.db.is_configured()).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    let rule_id = rule_id.trim();
    if !is_safe_rule_id(rule_id) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_rule_id", "Invalid rule ID format.");
    }
    let key = mutation_idempotency_key(&headers, &format!("gov-rule-verify-{rule_id}"));
    recheck_answer(gov_repo::request_rule_recheck(&state.db, rule_id, &actor, &key).await)
}

/// The newest request to check a rule again, with its answer once Core has one.
pub(super) async fn api_governance_rule_recheck(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    let rule_id = rule_id.trim();
    if !is_safe_rule_id(rule_id) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_rule_id", "Invalid rule ID format.");
    }
    let found = gov_repo::fetch_rule_recheck(&state.db, rule_id).await;
    // The person who waits reads the rules again next and must see what Core just found.
    if found.as_ref().is_ok_and(|found| found["recheck"]["answered_at"].is_string()) {
        gov_repo::forget_rule_results().await;
        invalidate_subscription_shield_live_cache().await;
    }
    recheck_answer(found)
}

fn recheck_answer(result: Result<Value, (u16, Value)>) -> Response {
    match result {
        Ok(data) => json_no_store_response(json!({
            "domain": "governance", "endpoint": RECHECK, "persisted": data["persisted"] == true, "data": data
        })),
        Err((status, error)) => json_no_store_status(
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": RECHECK, "persisted": false, "error": error }),
        ),
    }
}

fn answer(endpoint: &str, data: Value) -> Response {
    json_no_store_response(json!({
        "domain": "governance", "endpoint": endpoint,
        "measurement_status": data["measurement_status"], "data": data
    }))
}

pub(super) async fn api_governance_rule_changes(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    let params = parse_query_params(query.as_deref());
    let param = |key: &str| params.get(key).map(String::as_str);
    if param("rule_id").is_some_and(|id| !is_safe_rule_id(id)) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_rule_id", "Invalid rule ID format.");
    }
    let data = gov_repo::fetch_rule_changes(
        &state.db,
        param("rule_id"),
        query_usize(&params, "limit"),
        param("before"),
    )
    .await;
    answer("/api/v1/governance/rules/changes", data)
}

pub(super) async fn api_governance_rule_activation_toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    if let Err(message) = validate_same_origin_mutation(&headers) {
        return refusal(StatusCode::FORBIDDEN, "cross_origin_forbidden", message);
    }
    let rule_id = rule_id.trim();
    if !is_safe_rule_id(rule_id) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_rule_id", "Invalid rule ID format.");
    }
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return refusal(
            StatusCode::BAD_REQUEST,
            "missing_enabled",
            "Boolean field 'enabled' is required.",
        );
    };
    let severity = body.get("severity").and_then(Value::as_str).unwrap_or("medium");
    let reason: String =
        body.get("reason").and_then(Value::as_str).unwrap_or("").trim().chars().take(500).collect();

    if state.db.is_configured() && state.db.mutations_allowed() {
        return save_here(&state, &headers, rule_id, enabled, severity, &reason).await;
    }
    save_through_operator(&state, &headers, rule_id, enabled, severity, &reason).await
}

async fn save_here(
    state: &AppState,
    headers: &HeaderMap,
    rule_id: &str,
    enabled: bool,
    severity: &str,
    reason: &str,
) -> Response {
    let person = match verify_mutation_actor(headers, true, MutationAuthPolicy::recorded_person()).await {
        Ok(person) => person,
        Err((status, code)) => {
            let message = match status {
                StatusCode::UNAUTHORIZED => "Sign in to turn a rule on or off.",
                _ => "This account cannot turn a rule on or off.",
            };
            return refusal(status, code, message);
        }
    };
    let by = SwitchedBy { id: &person.id, name: person.name.as_deref() };
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=the only caller refuses requests of another origin first, and the person must send a verified token
    match gov_repo::update_rule_activation(&state.db, rule_id, enabled, severity, by, reason).await {
        Ok(saved) => {
            invalidate_rules_list_cache();
            invalidate_subscription_shield_live_cache().await;
            json_no_store_response(json!({
                "source": "postgres-direct", "domain": "governance",
                "measurement_state": "measured", "measurement_status": "measured",
                "persisted": true, "pg_persisted": true, "rule_id": rule_id, "data": saved
            }))
        }
        Err((409, error)) => {
            let body = json!({ "domain": "governance", "rule_id": rule_id, "error": error });
            json_no_store_status(StatusCode::CONFLICT, body)
        }
        Err(_) => refusal(
            StatusCode::SERVICE_UNAVAILABLE,
            "rule_switch_not_saved",
            "The database did not save the change, so the rule stays as it was.",
        ),
    }
}

/// A Console that may not write to the database asks the operator service, which checks the person
/// and records the change in the same way.
async fn save_through_operator(
    state: &AppState,
    headers: &HeaderMap,
    rule_id: &str,
    enabled: bool,
    severity: &str,
    reason: &str,
) -> Response {
    let path = format!("/rules/{rule_id}/activation");
    let body = json!({ "enabled": enabled, "severity": severity, "reason": reason });
    let outcome = state.upstream.patch_json(&path, body, extract_auth(headers)).await;
    if !outcome.reachable {
        return refusal(
            StatusCode::SERVICE_UNAVAILABLE,
            "rule_switch_not_saved",
            "The operator service does not answer, so the rule stays as it was.",
        );
    }
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let reason = reason_for_outcome(&outcome);
    match outcome.payload {
        Some(payload) if status == StatusCode::OK => {
            invalidate_rules_list_cache();
            invalidate_subscription_shield_live_cache().await;
            let saved = |key: &str| payload.get(key).and_then(Value::as_bool).unwrap_or(false);
            json_no_store_response(json!({
                "source": "operator-service", "domain": "governance", "endpoint": path,
                "measurement_state": "measured", "measurement_status": "measured",
                "persisted": saved("persisted"), "pg_persisted": saved("pg_persisted"),
                "rule_id": rule_id, "data": payload
            }))
        }
        Some(mut payload) if payload["error"].is_object() => {
            let body = json!({ "domain": "governance", "rule_id": rule_id, "error": payload["error"].take() });
            json_no_store_status(status, body)
        }
        _ => refusal(status, "operator_service_refused", &reason),
    }
}

fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    let body = json!({ "domain": "governance", "error": governance_error_payload(code, message) });
    json_no_store_status(status, body)
}
