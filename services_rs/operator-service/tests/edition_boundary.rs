// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Edition boundaries must hold on the fully composed Operator router, including the shared
//! console dispatcher that serves every route the service does not register itself.

#![allow(clippy::expect_used)]

use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::http_body_util::BodyExt;
use fdai_http_runtime::hyper::{Method, Request, StatusCode};
use fdai_http_runtime::hyper_util::client::legacy::{connect::HttpConnector, Client};
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::{
    axum, build_axum_router_with_routes_and_guard, OperatorAuthenticator, ServerRuntimeConfig,
};
use fdai_operator_service::stencil_guard::OperatorStencilGuard;
use std::collections::BTreeMap;
use std::net::SocketAddr;

const BEARER: &str = "test-bearer-secret-token";

async fn serve(edition: Option<&str>) -> SocketAddr {
    let env = BTreeMap::from([
        (String::from("RUNTIME_ENV"), String::from("dev")),
        (String::from("FDAI_E2E_BEARER"), String::from(BEARER)),
    ]);
    let stencil = OperatorStencilGuard::from_env_values(edition, None, None);
    let app = build_axum_router_with_routes_and_guard(
        ServerRuntimeConfig::from_env_and_args("operator-service", 0, false, &[]),
        OperatorAuthenticator::from_env_map(&env, None).expect("auth"),
        fdai_operator_service::build_service_axum_routes_with_stencil(stencil.clone()),
        Some(fdai_operator_service::build_dispatcher_route_guard(stencil)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    addr
}

async fn call(
    addr: SocketAddr,
    method: Method,
    path: &str,
    signed_in: bool,
) -> (StatusCode, String) {
    let client: Client<HttpConnector, Body> = Client::builder(TokioExecutor::new()).build_http();
    let mut req = Request::builder()
        .method(method)
        .uri(format!("http://{addr}{path}"));
    if signed_in {
        req = req.header("authorization", format!("Bearer {BEARER}"));
    }
    let resp = client
        .request(req.body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    let status = resp.status();
    let body = resp.into_body().collect().await.expect("body").to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

const ELEVATED: &[&str] = &[
    "/hil-queue",
    "/api/hil-queue",
    "/background-tasks",
    "/views/workflow-apps",
    "/ontology/graph",
    "/ontology/instances/explore",
    "/handover/goals/invitation",
    "/browser-evidence",
    "/documents",
    "/ingestion/capabilities",
    "/code-security/scans",
    "/cost/summary",
];

/// Lite serves these, but the test has no source for them, so only the edition check is asserted.
const LITE_WITHOUT_SOURCE: &[&str] = &[
    "/rca",
    "/kpi/llm-cost",
    "/api/v1/operator/security/subscription-shield/overview",
];

const LITE_CORE: &[&str] = &[
    "/healthz",
    "/kpi",
    "/incidents",
    "/audit",
    "/rules",
    "/findings",
    "/detection-readiness",
    "/agents/activity",
    "/system/data-sources",
    "/ontology/instances/states",
    "/models/settings",
    "/runtime/settings",
    "/notifications/inbox",
    "/iam",
    "/iam/self",
    "/me/context",
    "/v1/licensing/notice",
];

#[tokio::test]
async fn lite_refuses_elevated_dispatcher_routes_and_keeps_core_routes() {
    let addr = serve(Some("lite-observe-alert")).await;
    for path in ELEVATED {
        let (status, body) = call(addr, Method::GET, path, true).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
        assert!(body.contains("stencil_panel_disabled"), "{path}: {body}");
    }
    for path in LITE_CORE {
        let (status, body) = call(addr, Method::GET, path, true).await;
        // Database-backed projections answer 503 here because the test has no database. A read that
        // this version does not implement answers 501.
        assert!(
            matches!(status, StatusCode::OK | StatusCode::SERVICE_UNAVAILABLE | StatusCode::NOT_IMPLEMENTED),
            "{path}: {status} {body}"
        );
    }
    for path in LITE_WITHOUT_SOURCE {
        let (_, body) = call(addr, Method::GET, path, true).await;
        assert!(!body.contains("stencil_panel_disabled"), "{path}: {body}");
    }
    let (status, body) = call(addr, Method::PUT, "/runtime/settings", true).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("settings-runtime"), "{body}");
}

#[tokio::test]
async fn anonymous_callers_get_401_without_learning_the_edition() {
    let addr = serve(Some("lite-observe-alert")).await;
    let (status, body) = call(addr, Method::GET, "/hil-queue", false).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("lite-observe-alert"), "{body}");
}

#[tokio::test]
async fn enterprise_and_unscoped_installations_serve_every_route() {
    for edition in [Some("full-enterprise"), None] {
        let addr = serve(edition).await;
        for path in ELEVATED.iter().chain(LITE_CORE) {
            let (_, body) = call(addr, Method::GET, path, true).await;
            assert!(
                !body.contains("stencil_panel_disabled"),
                "{edition:?} {path}: {body}"
            );
        }
    }
}
