// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Operations GPU safe driver verification, Dry-Run preview, and Opt-In HITL probe HTTP handlers.

use super::*;

pub(super) async fn api_operations_gpu_driver_policy(State(state): State<AppState>) -> Response {
    let policy = ops_repo::gpu_driver_probe::load_tier4_probe_policy(&state.db).await;
    let audits = ops_repo::gpu_driver_probe::load_recent_tier4_audit_records(&state.db, 15).await;
    let body = ops_repo::gpu_driver_probe::build_gpu_driver_safety_policy_summary(&policy, &audits);
    json_no_store_response(StatusCode::OK, body)
}

pub(super) async fn api_operations_gpu_driver_probe_dry_run(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Response {
    let targets: Vec<String> = body
        .get("targets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(32)
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let timeout_secs = body.get("timeout_secs").and_then(Value::as_u64);
    let payload = ops_repo::gpu_driver_probe::run_tier4_dry_run_preview(
        &state.db,
        &targets,
        timeout_secs,
    )
    .await;
    json_no_store_response(StatusCode::OK, payload)
}

pub(super) async fn api_operations_gpu_driver_probe_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), true).await {
        Ok(a) => a,
        Err((status, err)) => {
            return json_no_store_response(
                status,
                json!({
                    "ok": false,
                    "fail_closed": true,
                    "error": err
                }),
            );
        }
    };
    let (code, payload) =
        ops_repo::gpu_driver_probe::execute_tier4_probe_with_guards(&state.db, &body, &actor).await;
    let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    json_no_store_response(status, payload)
}

pub(super) async fn api_operations_gpu_driver_observations_ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(actor) => actor,
        Err(resp) => return resp,
    };
    let (code, payload) =
        ops_repo::gpu_driver_probe::ingest_passive_gpu_driver_observation(&state.db, &body).await;
    let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status.is_success() {
        let about = body.get("vm_name").and_then(Value::as_str).unwrap_or_default();
        state.db.note_person_action(&actor, "operations.gpu_driver.observe", about).await;
    }
    json_no_store_response(status, payload)
}
