// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who may use the operator controls, asked through the whole console router with real sign-ins.
//! Its own test binary, because the role check reads its settings from the environment.

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    routing::get,
    Json, Router,
};
use fdai_console_v1::{build_router, AppState};
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
use http_body_util::BodyExt as _;
use serde_json::{json, Value};
use std::path::PathBuf;
use tower::ServiceExt as _;

const KEY: &str = "agent-controls-test-assertion-key-0123456789";
const PERSON: &str = "11111111-2222-3333-4444-555555555555";

fn signed_in_as(role: &str) -> String {
    let claims = json!([
        {"typ": "http://schemas.microsoft.com/identity/claims/objectidentifier", "val": PERSON},
        {"typ": "preferred_username", "val": "person@example.com"},
        {"typ": "roles", "val": role},
    ]);
    let principal = json!({
        "auth_typ": "aad",
        "claims": claims,
        "name_typ": "preferred_username",
        "role_typ": "roles",
    });
    STANDARD.encode(principal.to_string())
}

async fn send(app: &Router, method: &str, control: &str, role: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(format!("/api/v1/agents/controls/{control}"))
        .header(header::HOST, "127.0.0.1:5290")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-ms-client-principal", signed_in_as(role))
        .body(Body::from(r#"{"reason":"test","actor":"somebody-else"}"#))
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = response.into_body().collect().await.expect("body").to_bytes();
    (status, serde_json::from_slice(&bytes).expect("json"))
}

#[tokio::test]
async fn only_an_owner_changes_a_control_and_core_learns_who_it_was() {
    // Core answers with what it received.
    let core = Router::new().route(
        "/internal/agents/{control}",
        get(|| async { Json(json!({"tasks": [], "schedules": []})) })
            .post(|Json(body): Json<Value>| async move { Json(json!({"received": body})) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, core).await });
    std::env::set_var("FDAI_CORE_URL", format!("http://{address}"));
    std::env::set_var("FDAI_CONSOLE_V1_TRUST_EASY_AUTH", "true");
    std::env::set_var("FDAI_EASY_AUTH_ASSERTION_KEY", KEY);

    let state = AppState::from_repo_root(PathBuf::from("."), String::from("http://127.0.0.1:1"))
        .with_trust_easy_auth(true)
        .with_easy_auth_assertion_key(Some(String::from(KEY)));
    let app = build_router(state);

    for control in ["kill-switch", "action-mode", "rule-draft", "rule-withdraw", "budget", "python-tasks", "python-schedule"] {
        for role in ["Reader", "Contributor", "Approver"] {
            let (status, body) = send(&app, "POST", control, role).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role} {control}");
            assert_eq!(body, json!({"error": "owner_role_required"}));
        }
        let (status, body) = send(&app, "POST", control, "Owner").await;
        assert_eq!(status, StatusCode::OK, "{control}: {body}");
        assert_eq!(body["received"], json!({"reason": "test", "actor": PERSON}));
    }

    for (control, received) in [
        ("redrive", json!({})),
        ("what-if", json!({"reason": "test", "actor": PERSON})),
    ] {
        let (status, _) = send(&app, "POST", control, "Reader").await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{control}");
        let (status, body) = send(&app, "POST", control, "Contributor").await;
        assert_eq!((status, &body["received"]), (StatusCode::OK, &received));
    }

    let (status, body) = send(&app, "GET", "python-tasks", "Reader").await;
    assert_eq!((status, body), (StatusCode::OK, json!({"tasks": [], "schedules": []})));
}
