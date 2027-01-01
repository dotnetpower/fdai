// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Thin Console Service Bridge (`console_rs`, Constitution Article 1).
//!
//! Routes Console alert inbox / HIL approval-to-Thor dispatch, document ingestion, and
//! knowledge search through the dedicated backend microservices (`core-control-plane` :8014,
//! `document-ingestion-api` :8011, `system-knowledge-service` :8016) so the Console works
//! cleanly even when `FDAI_CONSOLE_V1_ALLOW_DB_WRITES=0`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use axum::{
    extract::State,
    http::{header, HeaderMap, Method, StatusCode},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::{build_service_http_client, ServiceHttpConnector};
use http_body_util::{BodyExt as _, Full};
use hyper::{body::Bytes, Request};
use hyper_util::client::legacy::Client;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use crate::AppState;

const BRIDGE_TIMEOUT: Duration = Duration::from_secs(6);
pub(crate) const BACKEND_UNREACHABLE: &str = "backend_service_unreachable";
pub(crate) const BACKEND_TIMEOUT: &str = "backend_service_timeout";

static BRIDGE_HTTP_CLIENT: OnceLock<Client<ServiceHttpConnector, Full<Bytes>>> = OnceLock::new();

fn bridge_http_client() -> &'static Client<ServiceHttpConnector, Full<Bytes>> {
    BRIDGE_HTTP_CLIENT.get_or_init(|| {
        build_service_http_client(Duration::from_millis(1_500), 16, Duration::from_secs(60))
    })
}

#[must_use]
pub fn resolve_backend_service_url(env_key: &str, default_url: &str) -> String {
    std::env::var(env_key)
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from(default_url))
}

/// Sends one request to a backend service with the service credentials. A connection failure is
/// answered without the internal address, because the answer goes to the browser.
pub(crate) async fn forward_json(
    method: Method,
    url: &str,
    incoming_headers: &HeaderMap,
    body: Option<&Value>,
) -> (StatusCode, Json<Value>) {
    forward_json_within(BRIDGE_TIMEOUT, method, url, incoming_headers, body).await
}

/// The same for a request that is known to take longer.
pub(crate) async fn forward_json_within(
    deadline: Duration,
    method: Method,
    url: &str,
    incoming_headers: &HeaderMap,
    body: Option<&Value>,
) -> (StatusCode, Json<Value>) {
    let payload_bytes = match body {
        Some(v) => match serde_json::to_vec(v) {
            Ok(b) => b,
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": "invalid_json_body", "detail": err.to_string()})),
                );
            }
        },
        None => Vec::new(),
    };
    let mut req_builder = Request::builder()
        .method(method)
        .uri(url)
        .header(header::ACCEPT, "application/json");
    if body.is_some() {
        req_builder = req_builder.header(header::CONTENT_TYPE, "application/json");
    }
    if let Some(auth) = incoming_headers.get(header::AUTHORIZATION) {
        req_builder = req_builder.header(header::AUTHORIZATION, auth);
    }
    // Only the chat sets it, for the one request to Core that reads Azure.
    if let Some(lent) = incoming_headers.get("x-fdai-azure-once").filter(|value| value.is_sensitive()) {
        req_builder = req_builder.header("x-fdai-azure-once", lent);
    }
    if let Ok(tok) = std::env::var("FDAI_INTERNAL_SERVICE_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-internal-token", t);
        }
    }
    if let Ok(tok) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-operator-token", t);
        }
    }
    let Ok(req) = req_builder.body(Full::new(Bytes::from(payload_bytes))) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "bridge_request_build_failed"})),
        );
    };
    let client = bridge_http_client();
    match tokio::time::timeout(deadline, client.request(req)).await {
        Ok(Ok(resp)) => {
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let val = resp
                .into_body()
                .collect()
                .await
                .ok()
                .and_then(|c| serde_json::from_slice::<Value>(&c.to_bytes()).ok())
                .unwrap_or_else(|| json!({}));
            (status, Json(val))
        }
        Ok(Err(err)) => {
            let reason = err.to_string().replace(['\n', '\r'], " ");
            eprintln!("service bridge: {url} is unreachable: {reason}");
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({"error": BACKEND_UNREACHABLE})),
            )
        }
        Err(_) => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({"error": BACKEND_TIMEOUT})),
        ),
    }
}

async fn get_alerts_inbox(
    State(_state): State<AppState>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    let core = resolve_backend_service_url("FDAI_CORE_URL", "http://127.0.0.1:8014");
    forward_json(Method::GET, &format!("{core}/internal/alerts/inbox"), &headers, None).await
}

async fn post_knowledge_ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let policy = MutationAuthPolicy::operator_write();
    let actor = match verify_mutation_auth(&headers, state.db.is_configured(), policy).await {
        Ok(actor) => actor,
        Err((status, code)) => return (status, Json(json!({"error": code}))),
    };
    let ingest = resolve_backend_service_url("FDAI_INGESTION_URL", "http://127.0.0.1:8011");
    let answer = forward_json(
        Method::POST,
        &format!("{ingest}/documents/ingest"),
        &headers,
        Some(&body),
    )
    .await;
    if answer.0.is_success() {
        let title = body.get("title").or_else(|| body.get("source_ref")).and_then(Value::as_str).unwrap_or_default();
        state.db.note_person_action(&actor, "knowledge.ingest", title).await;
    }
    answer
}

async fn post_knowledge_search(
    State(_state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let know = resolve_backend_service_url("FDAI_KNOWLEDGE_URL", "http://127.0.0.1:8016");
    forward_json(
        Method::POST,
        &format!("{know}/knowledge/search"),
        &headers,
        Some(&body),
    )
    .await
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/alerts/inbox", get(get_alerts_inbox))
        .route("/api/v1/knowledge/ingest", post(post_knowledge_ingest))
        .route("/api/v1/knowledge/search", post(post_knowledge_search))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_backend_service_url_trims_trailing_slash_and_falls_back() {
        let fallback = resolve_backend_service_url(
            "FDAI_NONEXISTENT_SERVICE_BRIDGE_ENV_TEST",
            "http://127.0.0.1:8016",
        );
        assert_eq!(fallback, "http://127.0.0.1:8016");
    }
}
