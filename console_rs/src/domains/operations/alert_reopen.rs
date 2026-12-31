// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Takes back an acknowledgement that the same person gave.

use super::part1_panel_ids::validated_bearer_actor;
use super::*;

pub(super) async fn reopen_alerts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let refused = |status, error| {
        json_no_store_response(status, json!({ "reopened": false, "fail_closed": true, "error": error }))
    };
    let ids: Vec<&str> =
        body["alert_ids"].as_array().into_iter().flatten().map(|id| id.as_str().unwrap_or("")).collect();
    if ids.is_empty() {
        return refused(StatusCode::BAD_REQUEST, "invalid_alert_ids");
    }
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, error)) => return refused(status, error),
    };
    let (code, payload) = ops_repo::reopen_acknowledged_alerts(&state.db, &ids, &actor).await;
    json_no_store_response(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), payload)
}
