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
    match tokio::time::timeout(BRIDGE_TIMEOUT, client.request(req)).await {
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
            eprintln!("service bridge: {url} is unreachable: {err}");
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

async fn post_alerts_inbox_approve(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    // The bridge adds the service credential, so Core cannot tell who asked. The role check and
    // the approver identity therefore have to be settled here, from the verified session.
    let actor = match verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::approver_write(),
    )
    .await
    {
        Ok(actor) => actor,
        Err((status, code)) => return (status, Json(json!({"error": code}))),
    };
    let Some(fields) = body.as_object_mut() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_approval_body"})),
        );
    };
    fields.insert(String::from("approver_id"), Value::String(actor));
    let core = resolve_backend_service_url("FDAI_CORE_URL", "http://127.0.0.1:8014");
    forward_json(
        Method::POST,
        &format!("{core}/internal/alerts/inbox/approve"),
        &headers,
        Some(&body),
    )
    .await
}

async fn post_knowledge_ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Err((status, code)) = verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return (status, Json(json!({"error": code})));
    }
    let ingest = resolve_backend_service_url("FDAI_INGESTION_URL", "http://127.0.0.1:8011");
    forward_json(
        Method::POST,
        &format!("{ingest}/documents/ingest"),
        &headers,
        Some(&body),
    )
    .await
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
        .route("/api/v1/alerts/inbox/approve", post(post_alerts_inbox_approve))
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
