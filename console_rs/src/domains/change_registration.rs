// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Registers change requests and calendar entries, and takes the steps that follow.
//!
//! The rules are the ones that hold for every approval: a signed-in person whose name is recorded, an
//! Approver or Owner for a decision, never one's own request, and nothing during a freeze.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::post,
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    mutation_auth::{verify_mutation_actor, MutationActor, MutationAuthPolicy},
    repos::change_registration::{self as registration, NewChangeRequest, NewChangeWindow, Refusal, Step},
    AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/changes/requests/register", post(register_request))
        .route("/api/v1/changes/requests/{id}/{step}", post(take_step))
        .route("/api/v1/changes/windows/register", post(register_window))
        .route("/api/v1/changes/alerts", post(choose_alerts))
        .route("/api/v1/changes/windows/{id}/switch-off", post(switch_window_off))
}

#[derive(Debug, Default, Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

#[derive(Debug, Deserialize)]
struct AlertChoice {
    mode: String,
}

pub(super) fn answer(result: Result<serde_json::Value, Refusal>) -> Response {
    match result {
        Ok(saved) => fdai_http_runtime::json_no_store(StatusCode::OK, json!({ "saved": true, "data": saved })),
        Err((status, code)) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
            fdai_http_runtime::json_no_store(status, json!({ "saved": false, "error": code }))
        }
    }
}

pub(super) async fn person(state: &AppState, headers: &HeaderMap, decides: bool) -> Result<MutationActor, Refusal> {
    crate::domains::governance::validate_same_origin_mutation(headers).map_err(|_| (403, "other_site"))?;
    let policy = if decides { MutationAuthPolicy::deciding_approver() } else { MutationAuthPolicy::recorded_person() };
    let actor = verify_mutation_actor(headers, state.db.is_configured(), policy)
        .await
        .map_err(|(status, code)| (status.as_u16(), code))?;
    if state.db.is_configured() { Ok(actor) } else { Err((503, "console_may_not_write")) }
}

pub(super) fn now_ms() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

fn is_record_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

async fn register_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(form): Json<NewChangeRequest>,
) -> Response {
    let saved = async {
        let actor = person(&state, &headers, false).await?;
        registration::register_request(&state.db, &form, &actor, now_ms()).await
    };
    answer(saved.await)
}

async fn register_window(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(form): Json<NewChangeWindow>,
) -> Response {
    let saved = async {
        let actor = person(&state, &headers, false).await?;
        registration::register_window(&state.db, &form, &actor, now_ms()).await
    };
    answer(saved.await)
}

async fn take_step(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, step)): Path<(String, String)>,
    Json(body): Json<Reason>,
) -> Response {
    let saved = async {
        let step = Step::parse(&step).ok_or((404, "step_unknown"))?;
        let actor = person(&state, &headers, step.is_decision()).await?;
        if !is_record_id(&id) {
            return Err((400, "request_unknown"));
        }
        registration::take_step(&state.db, &id, step, &body.reason, &actor, now_ms()).await
    };
    answer(saved.await)
}

/// Ending a freeze takes a protection away, so an owner decides it. A maintenance entry protects nothing.
async fn switch_window_off(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Reason>,
) -> Response {
    let saved = async {
        let mut actor = person(&state, &headers, false).await?;
        if !is_record_id(&id) {
            return Err((400, "window_unknown"));
        }
        let kind = registration::window_kind(&state.db, &id).await?.ok_or((404, "window_unknown"))?;
        if kind != "maintenance" {
            actor = person(&state, &headers, true).await?;
        }
        registration::may_switch_off(&kind, &actor)?;
        registration::switch_window_off(&state.db, &id, &body.reason, &actor, now_ms()).await
    };
    answer(saved.await)
}

/// Fewer messages reach everybody, so it is a decision like the others.
async fn choose_alerts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(choice): Json<AlertChoice>,
) -> Response {
    let saved = async {
        let actor = person(&state, &headers, true).await?;
        registration::choose_change_alerts(&state.db, &choice.mode, &actor, now_ms()).await
    };
    answer(saved.await)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    /// Without a known person there is nobody to record.
    #[tokio::test]
    async fn nothing_is_saved_without_a_person_or_from_another_site() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut state = AppState::from_repo_root(root, String::from("http://127.0.0.1:1"));
        state.db = crate::db::DbHandle::from_dsn_opt(None, false);
        let mut elsewhere = HeaderMap::new();
        elsewhere.insert("sec-fetch-site", "cross-site".parse().expect("header"));
        for (headers, status) in [(HeaderMap::new(), StatusCode::UNAUTHORIZED), (elsewhere, StatusCode::FORBIDDEN)] {
            let step = Path((String::from("CHG-1"), String::from("approve")));
            let answer = take_step(State(state.clone()), headers, step, Json(Reason::default())).await;
            assert_eq!(answer.status(), status);
        }
        let step = Path((String::from("CHG-1"), String::from("run")));
        let answer = take_step(State(state), HeaderMap::new(), step, Json(Reason::default())).await;
        assert_eq!(answer.status(), StatusCode::NOT_FOUND);
    }
}
