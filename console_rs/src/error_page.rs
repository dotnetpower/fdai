// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The page a person sees when an address cannot be opened: an unknown address, a menu that is not
//! part of this edition, or a fault of the Console itself.

use axum::{
    body::{Body, HttpBody},
    extract::Request,
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};

const TEMPLATE: &str = include_str!("../templates/error_page.html");

#[derive(Clone, Copy, Debug)]
pub enum ErrorPage {
    NotFound,
    MenuOff,
    Failed,
}

impl ErrorPage {
    fn kind(self) -> &'static str {
        match self {
            Self::NotFound => "not-found",
            Self::MenuOff => "menu-off",
            Self::Failed => "failed",
        }
    }
}

pub fn response(status: StatusCode, page: ErrorPage) -> Response {
    let html = TEMPLATE.replacen("/*FDAI_ERROR_KIND*/", page.kind(), 1);
    let mut resp = (status, Html(html)).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// Whether a person opens this address in a browser tab, not a script or an asset loader.
fn opens_a_page(req: &Request<Body>) -> bool {
    let path = req.uri().path();
    req.method() == Method::GET
        && !path.starts_with("/api/")
        && !path.starts_with("/assets/")
        && req
            .headers()
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("text/html"))
}

/// Gives an error answer without any content a readable page. An answer that says something stays.
pub async fn fill_empty_errors(req: Request<Body>, next: Next) -> Response {
    let opens_a_page = opens_a_page(&req);
    let resp = next.run(req).await;
    let status = resp.status();
    if !opens_a_page || !resp.body().is_end_stream() {
        return resp;
    }
    if status == StatusCode::NOT_FOUND {
        response(status, ErrorPage::NotFound)
    } else if status.is_server_error() {
        response(status, ErrorPage::Failed)
    } else {
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, middleware, routing::get, Router};
    use tower::ServiceExt;

    async fn ask(path: &str, accept: &str) -> (StatusCode, String) {
        let app = Router::new()
            .route("/broken", get(|| async { StatusCode::BAD_GATEWAY }))
            .route("/told", get(|| async { (StatusCode::NOT_FOUND, "no such item") }))
            .layer(middleware::from_fn(fill_empty_errors));
        let req = Request::builder()
            .uri(path)
            .header(header::ACCEPT, accept)
            .body(Body::empty())
            .expect("request");
        let resp = app.oneshot(req).await.expect("response");
        let status = resp.status();
        let body = to_bytes(resp.into_body(), 1 << 20).await.expect("body");
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn a_person_gets_a_page_and_the_status_stays() {
        let (status, body) = ask("/nope", "text/html,*/*").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("data-kind=\"not-found\""));
        let (status, body) = ask("/broken", "text/html").await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert!(body.contains("data-kind=\"failed\""));
    }

    #[tokio::test]
    async fn scripts_assets_and_answers_with_content_stay_as_they_are() {
        assert_eq!(ask("/nope", "application/json").await.1, "");
        assert_eq!(ask("/api/v1/nope", "text/html").await.1, "");
        assert_eq!(ask("/assets/nope.js", "text/html").await.1, "");
        assert_eq!(ask("/told", "text/html").await.1, "no such item");
    }
}
