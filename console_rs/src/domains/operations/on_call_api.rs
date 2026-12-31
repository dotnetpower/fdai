// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shows and saves who takes care of alerts: `/api/v1/operations/on-call`. Beside it stands what waits for that
//! person, the problems of the daily summary: `/api/v1/operations/remaining-problems`.

use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use fdai_domain_core::on_call::OnCall;

/// Mail about alerts goes to these addresses, so an Approver or an Owner decides, and the record names them.
const APPROVER: MutationAuthPolicy = MutationAuthPolicy {
    require_credential_when_offline: true,
    require_signed_in_person: true,
    ..MutationAuthPolicy::approver_write()
};

fn answer((code, payload): (u16, Value)) -> Response {
    json_no_store_response(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), payload)
}

pub(super) fn router() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/api/v1/operations/on-call", axum::routing::get(show).post(save))
        .route("/api/v1/operations/remaining-problems", axum::routing::get(remaining))
}

async fn remaining(State(state): State<AppState>) -> Response {
    answer((200, ops_repo::fetch_remaining_problems(&state.db).await))
}

async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut found = ops_repo::fetch_on_call(&state.db).await;
    found["may_change"] = json!(state.db.mutations_allowed() && verify_mutation_actor(&headers, true, APPROVER).await.is_ok());
    answer((200, found))
}

#[derive(Debug, Deserialize)]
struct Change {
    schedule: Option<OnCall>,
    revision: i64,
}

async fn save(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let refused = |code: u16, error: &str| answer((code, json!({ "saved": false, "fail_closed": true, "error": error })));
    let Some(change) = serde_json::from_value::<Change>(body).ok().filter(|change| change.revision >= 0) else {
        return refused(400, "invalid_request");
    };
    let actor = match verify_mutation_actor(&headers, state.db.is_configured(), APPROVER).await {
        Ok(actor) => actor,
        Err((status, error)) => return refused(status.as_u16(), error),
    };
    let person = (actor.id.as_str(), actor.name.as_deref().unwrap_or(""));
    let (code, mut payload) = ops_repo::save_on_call(&state.db, change.schedule, change.revision, person).await;
    if payload["on_call"].is_object() {
        payload["on_call"]["may_change"] = json!(true);
    }
    answer((code, payload))
}
