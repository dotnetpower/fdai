// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use fdai_console_v1::{build_router, AppState};
use http_body_util::BodyExt as _;
use serde_json::Value;
use tower::ServiceExt as _;

use std::path::PathBuf;

#[tokio::test]
async fn console_operations_exposes_15_threat_coverage_specs_without_new_top_level_menu() {
    let app = build_router(AppState::from_repo_root(
        PathBuf::from("."),
        String::from("http://127.0.0.1:8001"),
    ));
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/operations/threat-coverage-specs")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json: Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(json["total_trends"], 15);
    assert_eq!(json["execution_authority"], false);
    assert_eq!(json["false_healthy_blocked"], true);

    let app2 = build_router(AppState::from_repo_root(
        PathBuf::from("."),
        String::from("http://127.0.0.1:8001"),
    ));
    let resp_mat = app2
        .oneshot(
            Request::builder()
                .uri("/api/v1/operations/threat-coverage-matrix")
                .body(Body::empty())
                .expect("matrix request"),
        )
        .await
        .expect("matrix response");
    assert_eq!(resp_mat.status(), StatusCode::OK);
    let mat_bytes = resp_mat
        .into_body()
        .collect()
        .await
        .expect("matrix body")
        .to_bytes();
    let mat_json: Value = serde_json::from_slice(&mat_bytes).expect("matrix json");
    assert_eq!(mat_json["total_trends"], 15);
    assert_eq!(mat_json["execution_authority"], false);
    assert_eq!(mat_json["false_healthy_blocked"], true);
    assert_eq!(mat_json["entries"].as_array().map(Vec::len), Some(15));
    assert_eq!(
        mat_json["registered_security_action_types"]
            .as_array()
            .map(Vec::len),
        Some(18)
    );
    assert_eq!(mat_json["summary"]["blindspot_count"], 15);
    assert_eq!(mat_json["summary"]["all_15_trends_verified"], false);
    assert_eq!(
        mat_json["fleet_summary"]["conservative_worst_case_enforced"],
        true
    );
    assert_eq!(
        mat_json["fleet_summary"]["telemetry_mode"],
        "unobserved_empty_fleet"
    );

    let app3 = build_router(AppState::from_repo_root(
        PathBuf::from("."),
        String::from("http://127.0.0.1:8001"),
    ));
    let resp_html = app3
        .oneshot(
            Request::builder()
                .uri("/operations")
                .body(Body::empty())
                .expect("ops page request"),
        )
        .await
        .expect("ops page response");
    assert_eq!(resp_html.status(), StatusCode::OK);
    let html_bytes = resp_html
        .into_body()
        .collect()
        .await
        .expect("html body")
        .to_bytes();
    let html = String::from_utf8_lossy(&html_bytes);
    assert!(html.contains("threatCoverageMatrixTable"));
    assert!(html.contains("/assets/fdai-domain/operations.js"));

    let app4 = build_router(AppState::from_repo_root(
        PathBuf::from("."),
        String::from("http://127.0.0.1:8001"),
    ));
    let resp_js = app4
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-domain/operations.js")
                .body(Body::empty())
                .expect("ops domain js request"),
        )
        .await
        .expect("ops domain js response");
    assert_eq!(resp_js.status(), StatusCode::OK);
    let js_bytes = resp_js
        .into_body()
        .collect()
        .await
        .expect("js body")
        .to_bytes();
    let js = String::from_utf8_lossy(&js_bytes);
    assert!(js.contains("/api/v1/operations/threat-coverage-matrix"));
    assert!(js.contains("fleet_summary"));
    assert!(js.contains("default_autonomy"));
    assert!(!js.contains("spec.max_autonomy"));
}
