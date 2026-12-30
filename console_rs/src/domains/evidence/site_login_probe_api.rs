// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! HTTP API for Site Login Screen Capture & Health Probe.
//!
//! Routes:
//! - `GET  /api/v1/evidence/site-login-captures`
//! - `POST /api/v1/evidence/site-login-captures/scan`
//! - `GET  /api/v1/evidence/site-login-captures/{site_id}/screenshot.png`

use super::*;
use crate::repos::evidence::site_login_probe::{
    default_capture_dir, is_safe_site_id, load_captured_site_png_bytes,
    load_latest_site_login_captures, run_site_login_capture_scan,
};
use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use axum::extract::Path;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;

static SCAN_SINGLE_FLIGHT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) async fn api_evidence_site_login_captures(State(state): State<AppState>) -> Response {
    let capture_dir = default_capture_dir(&state.workspace_root);
    let snapshot = load_latest_site_login_captures(&state.db, &capture_dir).await;
    json_api_response(StatusCode::OK, snapshot)
}

pub(super) async fn api_evidence_site_login_captures_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) = verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return json_api_response(
            status,
            json!({ "schema_version": SCHEMA_VERSION, "error": code, "items": [] }),
        );
    }
    // Every scan starts headless browsers, so a second one waits until the first has finished.
    let Ok(_single_flight) = SCAN_SINGLE_FLIGHT.try_lock() else {
        return json_api_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "schema_version": SCHEMA_VERSION,
                "error": "site_login_scan_already_running",
                "items": []
            }),
        );
    };
    let capture_dir = default_capture_dir(&state.workspace_root);
    let snapshot = run_site_login_capture_scan(&state.db, &capture_dir).await;
    let payload = serde_json::to_value(snapshot).unwrap_or_else(|_| json!({ "items": [] }));
    json_api_response(StatusCode::OK, payload)
}

pub(super) async fn api_evidence_site_login_screenshot(
    State(state): State<AppState>,
    Path(site_id): Path<String>,
) -> Response {
    let trimmed = site_id.trim();
    if !is_safe_site_id(trimmed) {
        return bad_request_response(
            "/api/v1/evidence/site-login-captures/screenshot.png",
            "invalid_site_id",
        );
    }
    let capture_dir = default_capture_dir(&state.workspace_root);
    let snapshot = load_latest_site_login_captures(&state.db, &capture_dir).await;
    let expected_sha = snapshot
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items.iter().find(|it| {
                it.get("site_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id == trimmed)
            })
        })
        .and_then(|it| it.get("screenshot_sha256").and_then(Value::as_str))
        .map(str::to_string);

    match load_captured_site_png_bytes(&state.db, &capture_dir, trimmed, expected_sha.as_deref())
        .await
    {
        Some(bytes) => {
            let mut resp = (StatusCode::OK, bytes).into_response();
            let hdrs = resp.headers_mut();
            hdrs.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
            hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            hdrs.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            resp
        }
        None => json_api_response(
            StatusCode::NOT_FOUND,
            json!({
                "schema_version": SCHEMA_VERSION,
                "error": "screenshot_not_found",
                "site_id": trimmed
            }),
        ),
    }
}
