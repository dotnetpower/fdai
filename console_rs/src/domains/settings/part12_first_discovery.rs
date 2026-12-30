// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! First resource discovery of an installation, read from the Core control plane.
//!
//! Core keeps the progress in memory. The Console adds nothing to it: when Core cannot answer, the
//! state is `unavailable` and no screen opens.

use super::part7_azure_scope::normalize_subscription_id;
use super::part8_azure_scope_proxy::{get_core_proxy_json, resolve_core_scope_proxy_base_url};
use crate::AppState;
use axum::{
    extract::Query,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

const CORE_PATH: &str = "/internal/inventory/observer/discovery";

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/settings/first-discovery", get(first_discovery))
        .route(
            "/api/v1/settings/first-discovery/subscription",
            get(first_discovery_subscription),
        )
}

fn reply(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn first_discovery() -> Response {
    reply(StatusCode::OK, board(resolve_core_scope_proxy_base_url()).await)
}

async fn board(core: Option<String>) -> Value {
    let unavailable = || json!({ "state": "unavailable" });
    let Some(core) = core else { return unavailable() };
    match get_core_proxy_json(&format!("{core}{CORE_PATH}")).await {
        Ok(board) if board.get("state").is_some_and(Value::is_string) => board,
        _ => unavailable(),
    }
}

/// `after` is how many resources the page holds from the reading `reading`.
#[derive(Deserialize)]
struct Asked {
    id: String,
    reading: Option<u32>,
    #[serde(default)]
    after: u32,
}

async fn first_discovery_subscription(Query(asked): Query<Asked>) -> Response {
    subscription(resolve_core_scope_proxy_base_url(), &asked).await
}

async fn subscription(core: Option<String>, asked: &Asked) -> Response {
    let error = |status, code: &str| reply(status, json!({ "error": code }));
    let Some(id) = normalize_subscription_id(&asked.id) else {
        return error(StatusCode::BAD_REQUEST, "subscription_id_invalid");
    };
    let Some(core) = core else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable");
    };
    let mut url = format!("{core}{CORE_PATH}/subscription?id={id}&after={}", asked.after);
    if let Some(reading) = asked.reading {
        url.push_str(&format!("&reading={reading}"));
    }
    match get_core_proxy_json(&url).await {
        Ok(detail) => reply(StatusCode::OK, detail),
        Err(code) if code == "core_proxy_http_404" => {
            error(StatusCode::NOT_FOUND, "discovery_subscription_unknown")
        }
        Err(_) => error(StatusCode::BAD_GATEWAY, "core_unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::RawQuery;

    const ID: &str = "00000000-0000-0000-0000-000000000001";

    async fn core(board: Value) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let app = Router::new().route(CORE_PATH, get(move || std::future::ready(Json(board.clone())))).route(
            "/internal/inventory/observer/discovery/subscription",
            get(|RawQuery(query): RawQuery| async move {
                let query = query.unwrap_or_default();
                if query.ends_with("reading=9") {
                    return StatusCode::NOT_FOUND.into_response();
                }
                Json(json!({ "query": query })).into_response()
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{address}")
    }

    fn asked(id: &str, reading: Option<u32>) -> Asked {
        Asked { id: id.into(), reading, after: 20 }
    }

    #[tokio::test]
    async fn the_core_state_is_passed_on_and_a_missing_core_is_unavailable() {
        let running = json!({ "state": "running", "subscriptions": [] });
        assert_eq!(board(Some(core(running.clone()).await)).await, running);
        let unavailable = json!({ "state": "unavailable" });
        assert_eq!(board(Some(core(json!([])).await)).await, unavailable);
        assert_eq!(board(Some(String::from("http://127.0.0.1:1"))).await, unavailable);
        assert_eq!(board(None).await, unavailable);
    }

    #[tokio::test]
    async fn a_subscription_is_asked_by_id_reading_and_position_only() {
        let core = Some(core(json!({})).await);
        let response = subscription(core.clone(), &asked(ID, Some(2))).await;
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = axum::body::to_bytes(response.into_body(), 1_000).await.expect("body");
        let body: Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(body["query"], format!("id={ID}&after=20&reading=2"));

        let status = |id: &'static str, reading, core| async move {
            subscription(core, &asked(id, reading)).await.status()
        };
        assert_eq!(status("x&after=0", None, core.clone()).await, StatusCode::BAD_REQUEST);
        assert_eq!(status(ID, Some(9), core).await, StatusCode::NOT_FOUND);
        assert_eq!(status(ID, None, None).await, StatusCode::SERVICE_UNAVAILABLE);
    }
}
