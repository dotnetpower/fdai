// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Connects a code repository for reading, reads it again, and ends the connection. Only an owner may.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    handler::Handler as _,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{delete, post},
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    mutation_auth::{verify_mutation_actor, MutationActor, MutationAuthPolicy},
    repos::repository_documents::{self as repositories, NewConnection, Refusal, Right},
    AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/governance/repositories", post(connect.layer(DefaultBodyLimit::max(4 * 1024))))
        .route("/api/v1/governance/repositories/{id}/read", post(read_again))
        .route("/api/v1/governance/repositories/{id}/code", post(allow_code))
        .route("/api/v1/governance/repositories/{id}/issues", post(allow_issues))
        .route("/api/v1/governance/repositories/{id}/guide", post(guide))
        .route("/api/v1/governance/repositories/{id}", delete(disconnect))
}

fn answer(result: Result<Value, Refusal>) -> Response {
    match result {
        Ok(saved) => fdai_http_runtime::json_no_store(StatusCode::OK, json!({ "saved": true, "data": saved })),
        Err((status, code)) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
            fdai_http_runtime::json_no_store(status, json!({ "saved": false, "error": code }))
        }
    }
}

async fn owner(state: &AppState, headers: &HeaderMap) -> Result<MutationActor, Refusal> {
    crate::domains::governance::validate_same_origin_mutation(headers).map_err(|_| (403, "other_site"))?;
    let actor = verify_mutation_actor(headers, state.db.is_configured(), MutationAuthPolicy::owner_write())
        .await
        .map_err(|(status, code)| (status.as_u16(), code))?;
    if state.db.is_configured() { Ok(actor) } else { Err((503, "console_may_not_write")) }
}

async fn connect(State(state): State<AppState>, headers: HeaderMap, Json(form): Json<NewConnection>) -> Response {
    let saved = async {
        let actor = owner(&state, &headers).await?;
        repositories::connect(&state.db, &form, &actor, repositories::now_ms()).await
    };
    answer(saved.await)
}

async fn read_again(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let saved = async {
        let actor = owner(&state, &headers).await?;
        repositories::read_again(&state.db, &id, &actor.id, repositories::now_ms()).await
    };
    answer(saved.await)
}

async fn allow(state: &AppState, headers: &HeaderMap, id: &str, form: &Value, right: Right) -> Response {
    let saved = async {
        let actor = owner(state, headers).await?;
        let allowed = form["allowed"].as_bool().ok_or((400, "repository_not_saved"))?;
        repositories::allow(&state.db, id, right, allowed, &actor.id, repositories::now_ms()).await
    };
    answer(saved.await)
}

async fn allow_code(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Json(form): Json<Value>) -> Response {
    allow(&state, &headers, &id, &form, Right::Code).await
}

async fn allow_issues(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Json(form): Json<Value>) -> Response {
    allow(&state, &headers, &id, &form, Right::Issues).await
}

/// A first draft of an operating document about the repository. It is only answered and not stored: a person
/// checks it in the editor and saves it there.
async fn guide(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Json(form): Json<Value>) -> Response {
    let made = async {
        crate::domains::governance::validate_same_origin_mutation(&headers).map_err(|_| (403, "other_site"))?;
        verify_mutation_actor(&headers, state.db.is_configured(), MutationAuthPolicy::operator_write())
            .await
            .map_err(|(status, code)| (status.as_u16(), if status == StatusCode::FORBIDDEN { "repository_guide_role" } else { code }))?;
        repositories::code::guide::draft(&state.db, &id, form["lang"] == "en").await
    };
    answer(made.await)
}

async fn disconnect(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let saved = async {
        let actor = owner(&state, &headers).await?;
        repositories::disconnect(&state.db, &id, &actor.id, repositories::now_ms()).await
    };
    answer(saved.await)
}
