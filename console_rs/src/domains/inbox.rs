// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The inbox behind the bell: `/api/v1/notifications/inbox`.
//!
//! Everyone with access to the Console may mark rows as read, also a Reader, because this changes only
//! what this person sees as new.

use crate::{
    access_gate::{is_console_access_gate_enforced, private_data_viewer, signed_in_person},
    directory_search::names_of,
    repos::chat::{after_changes, regular_checks},
    repos::operations::{after_change_rows, check_rows, inbox_of, mark_read, read_inbox, read_reading, Inbox, Mark},
    AppState,
};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

/// Every open page asks once a minute, so all of them share one read.
const FRESH: Duration = Duration::from_secs(20);
const MOST_MARKS: usize = 100;

type Shared = Option<(Instant, Arc<Inbox>)>;
static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(|| Mutex::new(None));

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/notifications/inbox", get(inbox))
        .route("/api/v1/notifications/inbox/read", post(read).layer(DefaultBodyLimit::max(32 * 1024)))
}

fn answer(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

/// Who reads. A Console without a sign-in on this computer has one reader.
pub(crate) async fn reader(state: &AppState, headers: &HeaderMap) -> Option<String> {
    let person = signed_in_person(state, headers).await.subject_id;
    if person.is_empty() {
        return (!is_console_access_gate_enforced(state)).then(|| String::from("this-computer"));
    }
    Some(person)
}

async fn shared_inbox(state: &AppState) -> Result<Arc<Inbox>, &'static str> {
    // The lock is held while reading, so that many pages at once cause one read.
    let mut shared = SHARED.lock().await;
    if let Some((at, inbox)) = shared.as_ref() {
        if at.elapsed() < FRESH {
            return Ok(Arc::clone(inbox));
        }
    }
    let inbox = Arc::new(read_inbox(&state.db, |ids| async move { names_of(state.trust_easy_auth, &ids).await }).await?);
    *shared = Some((Instant::now(), Arc::clone(&inbox)));
    Ok(inbox)
}

async fn inbox(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let not_measured = |reason: &str| answer(StatusCode::OK, json!({ "measurement_status": "not-measured", "reason": reason, "rows": [] }));
    if !state.db.is_configured() {
        return not_measured("postgres_unconfigured");
    }
    let Some(person) = reader(&state, &headers).await else {
        return answer(StatusCode::UNAUTHORIZED, json!({ "error": "sign_in_required" }));
    };
    let viewer = private_data_viewer(&state, &headers).await;
    let (inbox, reading, checks, compared, access, tools) = tokio::join!(
        shared_inbox(&state),
        read_reading(&state.db, &person),
        regular_checks::listed(&state.db, &viewer),
        after_changes::told_to(&state.db, &viewer),
        crate::domains::settings::access_rows(&state, &headers, &person),
        crate::domains::settings::outside_tool_rows(&state, &headers)
    );
    // An unreadable list of checks must not hide the alerts. The screen of the checks reports the failure.
    let checks = checks.unwrap_or_default();
    regular_checks::note_seen(&state.db, &checks, i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0)).await;
    let own = [check_rows(&checks), after_change_rows(&compared.unwrap_or_default()), access, tools].concat();
    match (inbox, reading) {
        (Ok(inbox), Ok(reading)) => answer(StatusCode::OK, inbox_of(&inbox, &own, &reading)),
        (Err(reason), _) | (_, Err(reason)) => not_measured(reason),
    }
}

/// `all` marks everything of a kind that was told until a time. The page sends the times of the list that
/// it showed, so something that came in since then stays unread.
#[derive(Deserialize)]
struct ReadRequest {
    #[serde(default)]
    all: BTreeMap<String, i64>,
    #[serde(default)]
    marks: Vec<Mark>,
}

async fn read(State(state): State<AppState>, headers: HeaderMap, Json(request): Json<ReadRequest>) -> Response {
    let refused = |status, error: &str| answer(status, json!({ "saved": false, "error": error }));
    let is_empty = request.all.is_empty() && request.marks.is_empty();
    if is_empty || request.all.len() > 4 || request.marks.len() > MOST_MARKS || !request.marks.iter().all(Mark::is_valid) {
        return refused(StatusCode::BAD_REQUEST, "invalid_request");
    }
    if !state.db.is_configured() {
        return refused(StatusCode::SERVICE_UNAVAILABLE, "postgres_unconfigured");
    }
    let Some(person) = reader(&state, &headers).await else {
        return refused(StatusCode::UNAUTHORIZED, "sign_in_required");
    };
    match mark_read(&state.db, &person, &request.all, &request.marks).await {
        Ok(_) => answer(StatusCode::OK, json!({ "saved": true })),
        Err("db_writes_disabled") => refused(StatusCode::FORBIDDEN, "db_writes_disabled"),
        Err(error) => refused(StatusCode::SERVICE_UNAVAILABLE, error),
    }
}
