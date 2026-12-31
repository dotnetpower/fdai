// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mutes alert messages for a while, and lists what is muted.

use super::part1_panel_ids::validated_bearer_actor;
use super::*;
use crate::directory_search::{names_of, Asked};
use crate::people_names::person_name;
use crate::repos::operations::MuteRequest;

fn answer((code, payload): (u16, Value)) -> Response {
    json_no_store_response(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), payload)
}

fn refused(status: StatusCode, error: &str) -> Response {
    json_no_store_response(status, json!({ "saved": false, "fail_closed": true, "error": error }))
}

/// Asks Microsoft Entra ID who is behind the IDs of accounts.
async fn names(state: &AppState, ids: Vec<(String, String)>) -> Asked {
    names_of(state.trust_easy_auth, &ids).await
}

pub(super) async fn works(State(state): State<AppState>) -> Response {
    answer((200, ops_repo::fetch_alert_works(&state.db, |ids| names(&state, ids)).await))
}

pub(super) async fn list(State(state): State<AppState>) -> Response {
    answer((200, ops_repo::fetch_alert_mutes(&state.db).await))
}

#[derive(Debug, Deserialize)]
pub(super) struct PreviewQuery {
    #[serde(default)]
    alert: String,
}

pub(super) async fn preview(State(state): State<AppState>, Query(query): Query<PreviewQuery>) -> Response {
    answer(ops_repo::preview_alert_mute(&state.db, &query.alert, |ids| names(&state, ids)).await)
}

pub(super) async fn start(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let Ok(request) = serde_json::from_value::<MuteRequest>(body) else {
        return refused(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if let Err(error) = request.check() {
        return refused(StatusCode::BAD_REQUEST, error);
    }
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, error)) => return refused(status, error),
    };
    let name = person_name(&state, &headers, &actor).await;
    answer(ops_repo::start_alert_mute(&state.db, &request, (&actor, &name), |ids| names(&state, ids)).await)
}

pub(super) async fn end(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let id = body["id"].as_str().unwrap_or("");
    if !ops_repo::is_mute_id(id) {
        return refused(StatusCode::BAD_REQUEST, "invalid_mute_id");
    }
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, error)) => return refused(status, error),
    };
    let name = person_name(&state, &headers, &actor).await;
    answer(ops_repo::end_alert_mute(&state.db, id, (&actor, &name)).await)
}

pub(super) async fn effect(State(state): State<AppState>) -> Response {
    answer((200, ops_repo::fetch_alert_mute_effect(&state.db).await))
}

/// Hides one suggestion for 30 days, or shows it again.
pub(super) async fn suggestion(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let (Some(id), Some(is_hidden)) = (body["id"].as_str().filter(|id| ops_repo::is_mute_id(id)), body["hidden"].as_bool()) else {
        return refused(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, error)) => return refused(status, error),
    };
    answer(ops_repo::hide_alert_suggestion(&state.db, id, is_hidden, &actor).await)
}
