// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The screen "변경 기록": what is known about the past, and filling what is missing from Azure.

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::Value;

use super::change_registration::{answer, now_ms, person};
use crate::repos::change_history::{self as history, ChangeFilter};
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/operations/change-history", get(state))
        .route("/api/v1/operations/change-history/changes", get(changes))
        .route("/api/v1/operations/change-history/start", post(start))
        .route("/api/v1/operations/change-history/stop", post(stop))
        .route("/api/v1/operations/change-history/check", post(check))
}

fn shown(value: Value) -> Response {
    let status = if value["measurement_status"] == "measured" { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    fdai_http_runtime::json_no_store(status, value)
}

async fn state(State(app): State<AppState>) -> Response {
    shown(history::state(&app.db, now_ms()).await)
}

async fn changes(State(app): State<AppState>, Query(filter): Query<ChangeFilter>) -> Response {
    shown(history::changes(&app.db, &filter).await)
}

#[derive(Debug, Deserialize)]
struct Period {
    days: i64,
}

/// Filling only reads Azure and adds records, so no approval is needed. The person is recorded.
async fn start(State(app): State<AppState>, headers: HeaderMap, Json(period): Json<Period>) -> Response {
    let asked = async {
        let actor = person(&app, &headers, false).await?;
        history::start(&app.db, period.days, &actor, now_ms()).await
    };
    answer(asked.await)
}

async fn stop(State(app): State<AppState>, headers: HeaderMap) -> Response {
    let asked = async {
        let actor = person(&app, &headers, false).await?;
        history::stop(&app.db, &actor, now_ms()).await
    };
    answer(asked.await)
}

async fn check(State(app): State<AppState>, headers: HeaderMap) -> Response {
    let asked = async {
        let actor = person(&app, &headers, false).await?;
        history::check(&app.db, &actor, now_ms()).await
    };
    answer(asked.await)
}
