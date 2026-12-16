//! Focused E2E Axum route tests for Security Posture XLSX/PDF exports,
//! Entra Sign-in/Audit Log automatic analysis API, and Scheduled Email Delivery CRUD.

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::Value;
use std::path::PathBuf;
use tower::ServiceExt;

use crate::{build_router, AppState};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn test_state(operator_url: String) -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    AppState::from_repo_root(root, operator_url)
}

#[tokio::test]
async fn security_posture_report_exports_xlsx_and_vector_pdf_and_entra_api_works() -> TestResult {
    let app = build_router(test_state("http://127.0.0.1:1".to_string()));

    for lang in ["ko", "en"] {
        let uri = format!(
            "/api/v4/evidence/reports/export.xlsx?report_id=security-posture-live&lang={lang}&window=7d&scope=all&mode=sample"
        );
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK, "failed for {uri}");
        let bytes = resp.into_body().collect().await?.to_bytes();
        assert!(bytes.starts_with(b"PK\x03\x04"), "missing XLSX header for {uri}");
        assert!(bytes.len() > 10_000, "security xlsx unexpectedly small for {uri}");
    }

    for lang in ["ko", "en"] {
        let uri = format!(
            "/api/v4/evidence/reports/export.pdf?report_id=security-posture-live&variant=detailed&lang={lang}&window=7d&scope=all&mode=sample"
        );
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK, "failed for {uri}");
        let bytes = resp.into_body().collect().await?.to_bytes();
        assert!(bytes.starts_with(b"%PDF-"), "missing PDF header for {uri}");
        assert!(bytes.len() > 8_192, "security pdf unexpectedly small for {uri}");
    }

    let entra_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v4/operations/entra-logs?window=7d&mode=sample&plane=all&severity=all")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(entra_resp.status(), StatusCode::OK);
    let entra_bytes = entra_resp.into_body().collect().await?.to_bytes();
    let entra_json: Value = serde_json::from_slice(&entra_bytes)?;
    assert_eq!(entra_json["measurement_state"], "sample");
    assert_eq!(entra_json["zero_pii_enforced"], true);
    assert!(entra_json["recent_signals"].as_array().is_some_and(|a| !a.is_empty()));

    let create_body = serde_json::json!({
        "enabled": true,
        "report_id": "security-posture-live",
        "window": "7d",
        "scope": "all",
        "lang": "ko",
        "pdf_variant": "detailed",
        "attachments": ["xlsx", "pdf"],
        "recipients": ["secops@example.com"],
        "cadence": "weekly",
        "weekday": 1,
        "day_of_month": 1,
        "hour": 9,
        "minute": 0,
        "timezone": "Asia/Seoul"
    });
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v4/evidence/reports/schedules")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:5290")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::from(create_body.to_string()))?,
        )
        .await?;
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let created_json: Value =
        serde_json::from_slice(&create_resp.into_body().collect().await?.to_bytes())?;
    let sched_name = created_json["schedule"]["name"]
        .as_str()
        .ok_or("missing auto-generated schedule name")?;
    assert!(
        sched_name.starts_with("[매주 월 09:00]"),
        "unexpected auto-generated schedule name: {sched_name}"
    );
    let sched_id = created_json["schedule"]["id"]
        .as_str()
        .ok_or("missing created schedule id")?
        .to_string();

    // Verify ACS activation endpoint rejects unconfirmed requests and enforces auth cleanly.
    let acs_reject = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v4/evidence/reports/schedules/acs-activate")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:5290")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::from(serde_json::json!({ "confirmed": false }).to_string()))?,
        )
        .await?;
    assert_eq!(acs_reject.status(), StatusCode::BAD_REQUEST);

    let run_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v4/evidence/reports/schedules/{sched_id}/run-now"))
                .header(header::HOST, "127.0.0.1:5290")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(run_resp.status(), StatusCode::OK);
    let run_json: Value =
        serde_json::from_slice(&run_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(run_json["ok"], true);
    let atts = run_json["receipt"]["attachments"]
        .as_array()
        .ok_or("missing attachments summary")?;
    assert_eq!(atts.len(), 2, "expected both xlsx and pdf attachments");
    assert!(atts.iter().any(|a| a["filename"].as_str().unwrap_or("").ends_with(".xlsx")));
    assert!(atts.iter().any(|a| a["filename"].as_str().unwrap_or("").ends_with(".pdf")));

    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v4/evidence/reports/schedules/{sched_id}"))
                .header(header::HOST, "127.0.0.1:5290")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(del_resp.status(), StatusCode::OK);

    // Demo login sites & captures API contract
    let healthy_demo = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/demo-sites/login/portal-healthy")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(healthy_demo.status(), StatusCode::OK);
    assert!(healthy_demo.headers().contains_key("x-frame-options"));
    assert!(healthy_demo.headers().contains_key("content-security-policy"));

    let weak_demo = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/demo-sites/login/admin-exposed-login")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(weak_demo.status(), StatusCode::OK);
    assert!(!weak_demo.headers().contains_key("content-security-policy"));
    assert!(!weak_demo.headers().contains_key("strict-transport-security"));

    let broken_demo = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/demo-sites/login/partner-sso-broken")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(broken_demo.status(), StatusCode::SERVICE_UNAVAILABLE);

    let cap_list = app
        .oneshot(
            Request::builder()
                .uri("/api/v4/evidence/site-login-captures")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(cap_list.status(), StatusCode::OK);
    Ok(())
}
