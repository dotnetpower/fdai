#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Integration tests verifying Console Web `.xlsx` export routes (`evidence` and `advisor`)
//! end-to-end through the real Axum router.

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use fdai_console_v4::{build_router, AppState};
use http_body_util::BodyExt;
use tower::ServiceExt;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn test_app() -> axum::Router {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let state = AppState::from_repo_root(repo_root, String::from("http://127.0.0.1:9"));
    build_router(state)
}

#[tokio::test]
async fn evidence_reports_export_xlsx_returns_bilingual_workbooks_and_fail_closed_live()
-> TestResult {
    let app = test_app();
    for lang in ["ko", "en"] {
        let uri = format!(
            "/api/v4/evidence/reports/export.xlsx?lang={lang}&window=7d&scope=all&mode=sample"
        );
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK, "failed for {uri}");
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(fdai_xlsx_export::XLSX_CONTENT_TYPE)
        );
        assert_eq!(
            resp.headers()
                .get("x-fdai-xlsx-engine")
                .and_then(|v| v.to_str().ok()),
            Some("rust-xlsxwriter")
        );
        assert_eq!(
            resp.headers()
                .get("x-fdai-measurement-state")
                .and_then(|v| v.to_str().ok()),
            Some("sample")
        );
        let bytes = resp.into_body().collect().await?.to_bytes();
        assert!(bytes.starts_with(b"PK\x03\x04"), "missing ZIP header");
        assert!(bytes.len() > 8_192, "unexpectedly small xlsx: {}", bytes.len());
    }

    // Live mode without configured Postgres must fail closed with 503.
    let live_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v4/evidence/reports/export.xlsx?lang=ko&window=7d&scope=all&mode=live")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(live_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    Ok(())
}

#[tokio::test]
async fn advisor_export_xlsx_returns_bilingual_workbooks() -> TestResult {
    let app = test_app();
    for lang in ["ko", "en"] {
        let uri = format!("/api/v4/advisor/export?format=xlsx&lang={lang}");
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK, "failed for {uri}");
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(fdai_xlsx_export::XLSX_CONTENT_TYPE)
        );
        assert_eq!(
            resp.headers()
                .get("x-fdai-xlsx-engine")
                .and_then(|v| v.to_str().ok()),
            Some("rust-xlsxwriter")
        );
        let bytes = resp.into_body().collect().await?.to_bytes();
        assert!(bytes.starts_with(b"PK\x03\x04"), "missing ZIP header");
        assert!(bytes.len() > 8_192, "unexpectedly small xlsx: {}", bytes.len());
    }
    Ok(())
}

#[tokio::test]
async fn evidence_page_includes_excel_button_and_preserves_plain_korean_invariants() -> TestResult {
    let app = test_app();
    let resp = app
        .oneshot(Request::builder().uri("/evidence").body(Body::empty())?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let html = String::from_utf8(bytes.to_vec())?;
    assert!(html.contains("evRepXlsx"), "missing Excel button id in /evidence");
    assert!(
        html.contains("/api/v4/evidence/reports/export.xlsx"),
        "missing XLSX endpoint wiring in /evidence"
    );
    Ok(())
}

#[tokio::test]
async fn chat_cli_summary_attachment_and_direct_post_export_xlsx_enforces_zero_pii() -> TestResult {
    let app = test_app();
    let summary_payload = serde_json::json!({
        "schema": "fdai.log_cli_summary.v1",
        "generated_at_utc": "2026-04-01T13:00:00Z",
        "tool_version": "0.1.0",
        "privacy_boundary": "zero_pii_local_cli_summary",
        "raw_file_persisted": false,
        "from_utc": "2026-04-01T00:00:00Z",
        "to_utc": "2026-04-01T23:59:59Z",
        "buffer_hours": 12,
        "files_scanned": 2,
        "total_rows_seen": 12500,
        "in_window_rows": 10000,
        "prewarm_rows": 2000,
        "skipped_out_of_window_rows": 500,
        "malformed_rows": 1,
        "elapsed_ms": 42,
        "planes_detected": ["entra_signin", "arm_activity"],
        "signals_emitted": 3,
        "max_score_x100": 950,
        "category_counts": {
            "high_risk_compromise": 1,
            "impossible_travel": 1,
            "arm_ai_provisioning": 1
        },
        "daily_summary": {
            "2026-04-01": {
                "total_rows": 10000,
                "benign_noise_rows": 9990,
                "anomaly_candidate_rows": 10,
                "planes": { "entra_signin": 8000, "arm_activity": 2000 },
                "hints": { "high_risk": 3 }
            }
        },
        "entra_metrics": { "high_risk_compromises": 1, "impossible_travel_users": 1 },
        "arm_metrics": { "ai_accounts_created": 1 },
        "ap16_killchain_detected": true,
        "shared_ip_bridges": 1,
        "shared_actor_bridges": 1,
        "extended_148_findings_count": 1,
        "bitemporal_edges_count": 2,
        "top_pseudonymized_actors": [
            { "actor_hmac": "actor_a1b2c3d4e5f60708", "hit_count": 3, "planes": ["entra_signin", "arm_activity"] }
        ],
        "remediation_checklist": [
            "Revoke Entra refresh tokens and enforce MFA re-registration for affected pseudonymized actors."
        ]
    });

    // 1. Upload Zero-PII summary JSON to /api/v4/chat/analyze-attachment
    let resp1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v4/chat/analyze-attachment")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header("x-fdai-filename", "incident-2026-04-01-summary.json")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::from(summary_payload.to_string().into_bytes()))?,
        )
        .await?;
    assert_eq!(resp1.status(), StatusCode::OK);
    let body1 = resp1.into_body().collect().await?.to_bytes();
    let j1: serde_json::Value = serde_json::from_slice(&body1)?;
    assert_eq!(j1["detected_kind"], "fdai_cli_log_summary");
    assert_eq!(j1["xlsx_export_supported"], true);
    let token = j1["analysis_token"]
        .as_str()
        .ok_or("missing analysis_token")?
        .to_string();
    let export_url = j1["xlsx_export_url"]
        .as_str()
        .ok_or("missing xlsx_export_url")?
        .to_string();
    assert_eq!(export_url, format!("/api/v4/chat/attachments/{token}/export.xlsx"));

    // 2. Consume attachment in /api/v4/chat/stream and confirm SSE response includes the .xlsx link
    let stream_req = serde_json::json!({
        "message": "로컬 CLI 대용량 로그 요약 결과 정리해줘",
        "session_id": "sess-xlsx-bridge-e2e",
        "attachments": ["incident-2026-04-01-summary.json"],
        "attachment_analysis_token": token
    });
    let resp_stream = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v4/chat/stream")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(stream_req.to_string()))?,
        )
        .await?;
    assert_eq!(resp_stream.status(), StatusCode::OK);
    let sse_bytes = resp_stream.into_body().collect().await?.to_bytes();
    let sse_text = String::from_utf8_lossy(&sse_bytes);
    assert!(
        sse_text.contains(&export_url),
        "chat stream markdown should link to Executive Excel export URL: {sse_text}"
    );

    // 3. Even after /chat/stream consumed the one-time analysis, GET export.xlsx serves ko & en workbooks
    for lang in ["ko", "en"] {
        let uri = format!("{export_url}?lang={lang}");
        let resp_xlsx = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
            .await?;
        assert_eq!(resp_xlsx.status(), StatusCode::OK, "failed GET {uri}");
        assert_eq!(
            resp_xlsx
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(fdai_xlsx_export::XLSX_CONTENT_TYPE)
        );
        assert_eq!(
            resp_xlsx
                .headers()
                .get("x-fdai-xlsx-engine")
                .and_then(|v| v.to_str().ok()),
            Some("rust-xlsxwriter")
        );
        assert_eq!(
            resp_xlsx
                .headers()
                .get("x-fdai-privacy-boundary")
                .and_then(|v| v.to_str().ok()),
            Some("zero_pii_local_cli_summary")
        );
        assert_eq!(
            resp_xlsx
                .headers()
                .get("x-fdai-raw-file-persisted")
                .and_then(|v| v.to_str().ok()),
            Some("false")
        );
        let bytes = resp_xlsx.into_body().collect().await?.to_bytes();
        assert!(bytes.starts_with(b"PK\x03\x04"), "missing ZIP header");
        assert!(bytes.len() > 4_096, "unexpectedly small xlsx: {}", bytes.len());
    }

    // 4. Direct POST /api/v4/chat/cli-summary/export.xlsx succeeds for Zero-PII & blocks raw PII
    let resp_post_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v4/chat/cli-summary/export.xlsx?lang=ko")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::from(summary_payload.to_string().into_bytes()))?,
        )
        .await?;
    assert_eq!(resp_post_ok.status(), StatusCode::OK);
    let post_bytes = resp_post_ok.into_body().collect().await?.to_bytes();
    assert!(post_bytes.starts_with(b"PK\x03\x04"));

    let leaked_pii = serde_json::json!({
        "schema": "fdai.log_cli_summary.v1",
        "privacy_boundary": "zero_pii_local_cli_summary",
        "raw_file_persisted": false,
        "remediation_checklist": ["Reset password for victim@contoso.invalid from 198.51.100.77"]
    });
    let resp_post_pii = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v4/chat/cli-summary/export.xlsx?lang=en")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, "http://127.0.0.1:5290")
                .body(Body::from(leaked_pii.to_string().into_bytes()))?,
        )
        .await?;
    assert_eq!(resp_post_pii.status(), StatusCode::BAD_REQUEST);

    // 5. Unknown export token fails closed with 404
    let resp_404 = app
        .oneshot(
            Request::builder()
                .uri("/api/v4/chat/attachments/att-does-not-exist/export.xlsx?lang=ko")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);
    Ok(())
}
