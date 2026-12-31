// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lets an Owner confirm that the organization installs another FDAI, and take that back.

use super::*;
use crate::domains::governance::normal_work_routes::RECORDED_OWNER;
use crate::mutation_auth::verify_mutation_actor;

fn answer((code, payload): (u16, Value)) -> Response {
    json_no_store_response(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), payload)
}

pub(super) fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/v1/operations/other-installations", get(list))
        .route("/api/v1/operations/other-installations/confirm", post(confirm))
        .route("/api/v1/operations/other-installations/end", post(end))
}

pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut found = ops_repo::fetch_other_installations(&state.db).await;
    found["may_change"] = json!(state.db.mutations_allowed() && verify_mutation_actor(&headers, true, RECORDED_OWNER).await.is_ok());
    answer((200, found))
}

/// A confirmation lowers alerts, so only an Owner may give it or take it back, and the record names the person.
async fn change(state: AppState, headers: HeaderMap, body: Value, is_confirmed: bool) -> Response {
    let id = body["id"].as_str().unwrap_or("");
    if !fdai_domain_core::other_installation::is_installation_id(id) {
        return answer((400, json!({ "saved": false, "fail_closed": true, "error": "invalid_installation_id" })));
    }
    let actor = match verify_mutation_actor(&headers, state.db.is_configured(), RECORDED_OWNER).await {
        Ok(actor) => actor,
        Err((status, error)) => return answer((status.as_u16(), json!({ "saved": false, "fail_closed": true, "error": error }))),
    };
    let person = (actor.id.as_str(), actor.name.as_deref().unwrap_or(""));
    answer(if is_confirmed {
        ops_repo::confirm_other_installation(&state.db, id, person).await
    } else {
        ops_repo::end_other_installation(&state.db, id, person).await
    })
}

pub(super) async fn confirm(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    change(state, headers, body, true).await
}

pub(super) async fn end(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    change(state, headers, body, false).await
}
