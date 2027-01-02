// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Connects web pages, Notion, Confluence and SharePoint as documents for the AI chat. Only an owner may.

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
    domains::settings::save_environment_setting,
    mutation_auth::{verify_mutation_actor, MutationActor, MutationAuthPolicy},
    repos::{outside_documents::{self as documents, NewSource, Refusal}, repository_documents::now_ms},
    AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/governance/document-sources", post(connect.layer(DefaultBodyLimit::max(8 * 1024))))
        .route("/api/v1/governance/document-sources/{id}/read", post(read_again))
        .route("/api/v1/governance/document-sources/{id}", delete(disconnect))
}

async fn owner(state: &AppState, headers: &HeaderMap) -> Result<MutationActor, Refusal> {
    crate::domains::governance::validate_same_origin_mutation(headers).map_err(|_| (403, "other_site"))?;
    let actor = verify_mutation_actor(headers, state.db.is_configured(), MutationAuthPolicy::owner_write()).await.map_err(|(status, code)| (status.as_u16(), code))?;
    if state.db.is_configured() { Ok(actor) } else { Err((503, "console_may_not_write")) }
}

async fn answer(result: Result<Value, Refusal>, kind: &str) -> Response {
    match result {
        Ok(saved) => fdai_http_runtime::json_no_store(StatusCode::OK, json!({ "saved": true, "data": saved })),
        Err((status, code)) => {
            // SharePoint is read with the identity of the Console, so the screen names it with the way to give the right.
            let identity = if kind == "sharepoint" && code == "source_no_access" { documents::reader_identity().await } else { None };
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
            fdai_http_runtime::json_no_store(status, json!({ "saved": false, "error": code, "identity": identity }))
        }
    }
}

async fn save_sign_in(state: &AppState, settings: Vec<(&'static str, Option<String>)>, actor: &str) -> Result<(), Refusal> {
    for (name, value) in settings {
        if value.is_none() && fdai_contracts::runtime_settings::saved_value(name).is_none() {
            continue;
        }
        if !state.db.settings_mutations_allowed() {
            return Err((403, "console_may_not_write"));
        }
        save_environment_setting(state, name, value.as_deref(), actor, &format!("document-source-{}", now_ms())).await.map_err(|refused| {
            if refused.status() == StatusCode::CONFLICT { (409, "source_sign_in_locked") } else { (503, "source_not_saved") }
        })?;
    }
    Ok(())
}

async fn connect(State(state): State<AppState>, headers: HeaderMap, Json(form): Json<NewSource>) -> Response {
    let saved = async {
        let actor = owner(&state, &headers).await?;
        let looked = documents::look(&state.db, &form).await?;
        // The sign-in worked, so it can stay.
        save_sign_in(&state, looked.settings.iter().map(|(name, value)| (*name, Some(value.clone()))).collect(), &actor.id).await?;
        documents::connect(&state.db, &looked, &actor, now_ms()).await
    };
    answer(saved.await, &form.kind).await
}

async fn read_again(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let saved = async {
        let actor = owner(&state, &headers).await?;
        let mut source = documents::read_again(&state.db, &id, &actor.id, now_ms()).await?;
        if source["kind"] == "sharepoint" && source["failure"] == "source_no_access" {
            source["identity"] = json!(documents::reader_identity().await);
        }
        Ok(source)
    };
    answer(saved.await, "").await
}

async fn disconnect(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let saved = async {
        let actor = owner(&state, &headers).await?;
        let (ended, last) = documents::disconnect(&state.db, &id, &actor.id, now_ms()).await?;
        let unused = last.map_or(&[] as &[&'static str], documents::settings_of);
        // The connection has ended in any case. A sign-in that was set by the installation stays there.
        let _ = save_sign_in(&state, unused.iter().map(|name| (*name, None)).collect(), &actor.id).await;
        Ok(ended)
    };
    answer(saved.await, "").await
}
