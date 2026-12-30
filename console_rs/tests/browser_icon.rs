// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use axum::{
    body::{Body, Bytes},
    http::{header, Request, StatusCode},
};
use fdai_console_v1::{build_router, AppState};
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

async fn get(path: &str) -> (StatusCode, String, Bytes) {
    let app = build_router(AppState::from_repo_root(
        concat!(env!("CARGO_MANIFEST_DIR"), "/..").into(),
        String::from("http://127.0.0.1:8001"),
    ));
    let request = Request::builder().uri(path).body(Body::empty());
    let response = app.oneshot(request.expect("request")).await.expect("response");
    let kind = response.headers()[header::CONTENT_TYPE].to_str().expect("type").to_owned();
    let status = response.status();
    (status, kind, response.into_body().collect().await.expect("body").to_bytes())
}

#[tokio::test]
async fn the_browser_gets_the_fdai_icon_at_every_address_it_tries() {
    for (path, kind, start) in [
        ("/favicon.ico", "image/x-icon", &b"\0\0\x01\0"[..]),
        ("/apple-touch-icon.png", "image/png", &b"\x89PNG"[..]),
        ("/brand/fdai-favicon.svg", "image/svg+xml", &b"<svg"[..]),
    ] {
        let (status, got, body) = get(path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(got.starts_with(kind), "{path}: {got}");
        assert!(body.starts_with(start), "{path} is not an icon");
    }
}

#[tokio::test]
async fn every_page_names_the_fdai_icon() {
    for path in [
        "/overview/dashboard", "/operations/incidents", "/agents", "/governance/rules",
        "/evidence/audit", "/settings/general", "/labs", "/chat",
    ] {
        let (status, _, body) = get(path).await;
        let page = String::from_utf8_lossy(&body);
        assert_eq!(status, StatusCode::OK, "{path}");
        for icon in ["/favicon.ico", "/brand/fdai-favicon.svg", "/apple-touch-icon.png"] {
            assert!(page.contains(&format!("href=\"{icon}\"")), "{path} does not name {icon}");
        }
    }
}
