// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enrolls the observers of other clusters, and passes their signed requests on to Core.
//!
//! Core has no address outside its own environment. An observer therefore sends to the Console, which
//! hands over only the four signed paths and only while `FDAI_OBSERVER_RELAY=1`. The Console adds no
//! credential of its own to them, so Core still decides on the observer's signature alone.
#![deny(clippy::all)]

use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, Method, Request, StatusCode, Uri},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_contracts::aks_outbound_connector::{is_valid_https_origin, OBSERVER_SIGNED_PATHS};
use fdai_http_runtime::{build_service_http_client, json_no_store, ServiceHttpConnector};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_util::client::legacy::Client;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::Semaphore;

use super::service_bridge::{forward_json, resolve_backend_service_url};
use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use crate::AppState;

const MAX_RELAY_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_RELAY_ANSWER_BYTES: usize = 256 * 1024;
const RELAY_TIMEOUT: Duration = Duration::from_secs(25);
/// Every waiting request can hold one full body in memory.
static RELAY_SLOTS: Semaphore = Semaphore::const_new(16);

/// What Core needs to check the signature. No other header is passed on.
const RELAYED_HEADERS: [&str; 7] = [
    "content-type",
    "content-encoding",
    "x-fdai-workload-principal",
    "x-fdai-client-cert-sha256",
    "x-fdai-edge-timestamp",
    "x-fdai-edge-key-version",
    "x-fdai-edge-attestation",
];

fn core_url() -> String {
    resolve_backend_service_url("FDAI_CORE_URL", "http://127.0.0.1:8014")
}

/// Whether this Console accepts requests from observers. Off unless the installer turned it on.
#[must_use]
pub fn relay_enabled() -> bool {
    std::env::var("FDAI_OBSERVER_RELAY").is_ok_and(|value| value.trim() == "1")
}

/// The four paths that an observer calls without a Console sign-in, while the relay is on.
#[must_use]
pub fn is_relayed_path(path: &str) -> bool {
    OBSERVER_SIGNED_PATHS.contains(&path) && relay_enabled()
}

/// The `https://` address that observers send to, when one is configured.
#[must_use]
pub fn gateway_origin() -> Option<String> {
    std::env::var("FDAI_OBSERVER_GATEWAY_ORIGIN")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| is_valid_https_origin(value))
}

async fn list(headers: HeaderMap) -> Response {
    let url = format!("{}/v1/connector/enrollments", core_url());
    let (status, Json(mut answer)) = forward_json(Method::GET, &url, &headers, None).await;
    if let Some(fields) = answer.as_object_mut() {
        fields.insert(
            String::from("gateway"),
            json!({ "origin": gateway_origin(), "relay": relay_enabled() }),
        );
    }
    json_no_store(status, answer)
}

/// Core sees only the service credential, so the role check and the name of the operator are settled
/// here, from the verified session.
async fn change(state: AppState, headers: HeaderMap, path: &str, mut body: Value) -> Response {
    let policy = MutationAuthPolicy::owner_write();
    let actor = match verify_mutation_auth(&headers, state.db.is_configured(), policy).await {
        Ok(actor) => actor,
        Err((status, code)) => return json_no_store(status, json!({ "error": code })),
    };
    let Some(fields) = body.as_object_mut() else {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid_body" }));
    };
    fields.insert(String::from("actor"), Value::String(actor.clone()));
    let url = format!("{}{path}", core_url());
    let (status, Json(answer)) = forward_json(Method::POST, &url, &headers, Some(&body)).await;
    if status.is_success() {
        let kind = if path.ends_with("/revoke") { "aks_observer.revoke" } else { "aks_observer.enroll" };
        let about = ["cluster_name", "cluster_ref", "connector_id", "enrollment_id"].iter().find_map(|key| body[*key].as_str());
        state.db.note_person_action(&actor, kind, about.unwrap_or_default()).await;
    }
    json_no_store(status, answer)
}

async fn enroll(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    change(state, headers, "/v1/connector/enrollments", body).await
}

async fn revoke(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    change(state, headers, "/v1/connector/enrollments/revoke", body).await
}

fn relay_client() -> &'static Client<ServiceHttpConnector, Full<Bytes>> {
    static CLIENT: OnceLock<Client<ServiceHttpConnector, Full<Bytes>>> = OnceLock::new();
    CLIENT.get_or_init(|| {
        build_service_http_client(Duration::from_millis(1_500), 8, Duration::from_secs(60))
    })
}

async fn relay(uri: Uri, headers: HeaderMap, body: Body) -> Response {
    pass_on(&core_url(), relay_enabled(), &uri, &headers, body).await
}

async fn pass_on(core: &str, enabled: bool, uri: &Uri, headers: &HeaderMap, body: Body) -> Response {
    let refuse = |status, code: &str| json_no_store(status, json!({ "error": code }));
    if !enabled || !OBSERVER_SIGNED_PATHS.contains(&uri.path()) {
        return refuse(StatusCode::NOT_FOUND, "not_found");
    }
    let Ok(_slot) = RELAY_SLOTS.try_acquire() else {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "observer_relay_busy");
    };
    let exchange = async {
        let Ok(body) = Limited::new(body, MAX_RELAY_BODY_BYTES).collect().await else {
            return refuse(StatusCode::PAYLOAD_TOO_LARGE, "observer_request_too_large");
        };
        let mut request =
            Request::builder().method(Method::POST).uri(format!("{core}{}", uri.path()));
        for name in RELAYED_HEADERS {
            for value in headers.get_all(name) {
                request = request.header(name, value);
            }
        }
        let Ok(request) = request.body(Full::new(body.to_bytes())) else {
            return refuse(StatusCode::BAD_REQUEST, "observer_request_invalid");
        };
        let Ok(answer) = relay_client().request(request).await else {
            return refuse(StatusCode::BAD_GATEWAY, "core_unreachable");
        };
        let status = answer.status();
        match Limited::new(answer.into_body(), MAX_RELAY_ANSWER_BYTES).collect().await {
            Ok(bytes) => Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::from(bytes.to_bytes()))
                .unwrap_or_else(|_| refuse(StatusCode::BAD_GATEWAY, "core_answer_invalid")),
            Err(_) => refuse(StatusCode::BAD_GATEWAY, "core_answer_invalid"),
        }
    };
    tokio::time::timeout(RELAY_TIMEOUT, exchange)
        .await
        .unwrap_or_else(|_| refuse(StatusCode::GATEWAY_TIMEOUT, "core_timeout"))
}

pub fn router() -> Router<AppState> {
    let relayed = OBSERVER_SIGNED_PATHS
        .iter()
        .fold(Router::new(), |router, path| router.route(path, post(relay)))
        .layer(DefaultBodyLimit::max(MAX_RELAY_BODY_BYTES));
    Router::new()
        .route("/api/v1/operations/private-aks/observers", get(list).post(enroll))
        .route("/api/v1/operations/private-aks/observers/revoke", post(revoke))
        .merge(relayed)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<(String, HeaderMap, Bytes)>>>;

    async fn record(State(seen): State<Seen>, uri: Uri, headers: HeaderMap, body: Bytes) -> StatusCode {
        seen.lock().expect("seen").push((uri.path().to_string(), headers, body));
        StatusCode::CREATED
    }

    /// The relay hands Core the exact body and the signature headers, and nothing else.
    #[tokio::test]
    async fn the_relay_passes_on_only_signed_paths_and_headers_and_only_while_it_is_on() {
        let seen = Seen::default();
        let app = Router::new().fallback(record).with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let core = format!("http://{}", listener.local_addr().expect("address"));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-fdai-edge-attestation", "tag"),
            ("x-fdai-operator-token", "from-outside"),
            ("x-fdai-internal-token", "from-outside"),
            ("authorization", "Bearer from-outside"),
            ("cookie", "session=1"),
        ] {
            headers.insert(name, value.parse().expect("value"));
        }
        let send = |enabled: bool, path: &'static str, size: usize| {
            let (core, headers) = (core.clone(), headers.clone());
            async move {
                let body = Body::from(vec![b'x'; size]);
                pass_on(&core, enabled, &Uri::from_static(path), &headers, body).await.status()
            }
        };

        assert_eq!(send(false, "/v1/connector/snapshots", 3).await, StatusCode::NOT_FOUND);
        assert_eq!(send(true, "/v1/connector/enrollments", 3).await, StatusCode::NOT_FOUND);
        for path in OBSERVER_SIGNED_PATHS {
            assert_eq!(send(true, path, 3).await, StatusCode::CREATED);
        }
        let too_large = send(true, "/v1/connector/snapshots", MAX_RELAY_BODY_BYTES + 1).await;
        assert_eq!(too_large, StatusCode::PAYLOAD_TOO_LARGE);
        server.abort();

        let seen = seen.lock().expect("seen");
        let paths: Vec<&str> = seen.iter().map(|(path, _, _)| path.as_str()).collect();
        assert_eq!(paths, OBSERVER_SIGNED_PATHS);
        for (_, headers, body) in seen.iter() {
            assert_eq!(&body[..], b"xxx");
            assert_eq!(headers["x-fdai-edge-attestation"], "tag");
            for secret in ["x-fdai-operator-token", "x-fdai-internal-token", "authorization", "cookie"] {
                assert!(!headers.contains_key(secret), "{secret}");
            }
        }
    }

    /// Nobody turned it on in this process, so an observer path needs a sign-in like any other.
    #[test]
    fn the_relay_is_off_by_default() {
        assert!(OBSERVER_SIGNED_PATHS.iter().all(|path| !is_relayed_path(path)));
    }
}
