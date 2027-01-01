// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::build_router;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tower::ServiceExt;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn test_state(operator_url: String) -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    AppState::from_repo_root(root, operator_url)
}

async fn fetch_body(
    app: &Router,
    uri: &str,
) -> Result<(StatusCode, Vec<u8>), Box<dyn std::error::Error>> {
    let req = Request::builder().uri(uri).body(Body::empty())?;
    let resp = app.clone().oneshot(req).await?;
    let status = resp.status();
    let bytes = resp.into_body().collect().await?.to_bytes().to_vec();
    Ok((status, bytes))
}

#[test]
fn evidence_panel_ids_and_correlation_validator() {
    assert_eq!(panel_ids().len(), 6);
    assert!(is_safe_correlation_id("corr-8a91f"));
    assert!(is_safe_correlation_id("RCA_2026:441.v1"));
    assert!(!is_safe_correlation_id(""));
    assert!(!is_safe_correlation_id("../secret"));
    assert!(!is_safe_correlation_id("corr/8a91f"));
    assert!(!is_safe_correlation_id("corr?x=1"));
    assert!(!is_safe_correlation_id(&"a".repeat(129)));
}

#[test]
fn audit_classification_uses_event_centric_korean_without_generic_fallback_or_double_parens() {
    use crate::repos::evidence::{
        classify_audit_entry, humanize_remediation_action_ko, humanize_rule_id_ko,
        humanize_severity_ko,
    };

    assert_eq!(
        humanize_rule_id_ko("compute.vm.environment-tag.required"),
        "가상 머신 필수 environment 태그 기준"
    );
    // A tag rule names the resource type it applies to, not always storage.
    for (rule, label) in [
        (
            "resource-group.owner-tag.required",
            "리소스 그룹 owner 태그 필수 기준",
        ),
        (
            "resource-group.cost-center-tag.required",
            "리소스 그룹 cost-center 태그 필수 기준",
        ),
        (
            "resource-group.environment-tag.required",
            "리소스 그룹 필수 environment 태그 기준",
        ),
        (
            "object-storage.owner-tag.required",
            "스토리지 owner 태그 필수 기준",
        ),
        ("unknown-type.owner-tag.required", "owner 태그 필수 기준"),
        (
            "object-storage.private-endpoint.required",
            "스토리지 프라이빗 엔드포인트 필수 기준",
        ),
    ] {
        assert_eq!(humanize_rule_id_ko(rule), label);
    }
    assert_eq!(
        humanize_remediation_action_ko("remediate.tag-add"),
        "태그 추가"
    );
    assert_eq!(humanize_severity_ko("low"), "낮음");
    assert_eq!(humanize_severity_ko("high"), "높음");

    let (cat, _tone, _status, title, summary, _phase) = classify_audit_entry(
        "hil.requested",
        "shadow",
        "fdai-ci-worker-docker-02eab480",
        "compute.vm.environment-tag.required",
        "",
        "",
        "remediate.tag-add",
    );
    assert_eq!(cat, "approval");
    assert_eq!(
        title,
        "가상 머신 필수 environment 태그 기준: 태그 추가 승인 요청"
    );
    assert!(summary.contains("fdai-ci-worker-docker-02eab480"));
    assert!(!summary.contains("구독 전체"));
    assert!(!summary.contains("(관찰 전용)"));

    let (_c2, _t2, _s2, blocked_title, blocked_summary, _p2) = classify_audit_entry(
        "hil.request.dispatch_unavailable",
        "shadow",
        "",
        "",
        "",
        "",
        "",
    );
    assert!(!blocked_title.contains("구독 전체"));
    assert!(!blocked_title.contains("플랫폼 시스템"));
    assert!(blocked_summary.contains("대상 리소스 미지정"));
    assert!(!blocked_summary.contains("(관찰 전용)"));

    let (_c3, _t3, _s3, gate_title, gate_summary, _p3) = classify_audit_entry(
        "risk_gate.unified",
        "shadow",
        "fdai-ci-worker-docker-02eab480",
        "compute.vm.environment-tag.required",
        "",
        "hil",
        "remediate.tag-add",
    );
    assert_eq!(
        gate_title,
        "가상 머신 필수 environment 태그 기준: 위험 평가 결과 담당자 승인 필요"
    );
    assert!(gate_summary.contains("fdai-ci-worker-docker-02eab480"));
    assert!(gate_summary.contains("태그 추가"));

    let (_c4, _t4, _s4, loop_title, _loop_summary, _p4) = classify_audit_entry(
        "measurement.control_loop.v1",
        "shadow",
        "*.rego",
        "compute.vm.environment-tag.required",
        "",
        "",
        "",
    );
    assert_eq!(
        loop_title,
        "전체 정책 규칙 (OPA Rego): 운영 제어 루프 관측 완료"
    );
}

#[tokio::test]
async fn evidence_page_has_all_six_panels_normalized_links_and_tooltips() -> TestResult {
    let app = build_router(test_state("http://127.0.0.1:1".to_string()));
    let (status, bytes) = fetch_body(&app, "/evidence").await?;
    assert_eq!(status, StatusCode::OK);
    let html = crate::shell::domain_contract_document("evidence", &String::from_utf8(bytes)?);

    for panel in PANELS {
        let needle = format!("data-panel-id=\"{panel}\"");
        assert!(html.contains(&needle), "missing panel {panel}");
    }
    assert!(!html.contains("mockup-governance.html"));
    assert!(!html.contains("mockup-operations.html"));
    assert!(html.contains("\"/governance/ontology\""));
    assert!(html.contains("\"/operations/hil-queue\""));
    assert!(html.contains("\"/operations/incidents\""));
    assert!(html.contains("data-ut-title"));
    assert!(html.contains("/api/v1/evidence/audit"));
    assert!(TEMPLATE.contains("<title>FDAI 운영 콘솔 · 감사 · 이력</title>"));
    assert!(!TEMPLATE.contains("공유 디자인 시스템(fdai-console-shared.css)"));
    assert!(
        !TEMPLATE.contains("innerHTML"),
        "evidence.html must not use innerHTML"
    );
    assert!(
        TEMPLATE.contains("fdaiV1Humanize"),
        "evidence.html must use fdaiV1Humanize"
    );
    assert!(
        TEMPLATE.contains("fdaiV1Selection"),
        "evidence.html must use fdaiV1Selection"
    );
    assert!(
        TEMPLATE.contains("fdaiV1Shimmer"),
        "evidence.html must use fdaiV1Shimmer"
    );
    assert!(
        TEMPLATE.contains("localClock"),
        "evidence.html must format local timezone clocks"
    );
    assert!(
        TEMPLATE.contains("remediationAction"),
        "evidence.html must humanize remediation actions"
    );
    assert!(
        TEMPLATE.contains("ruleId"),
        "evidence.html must humanize rule IDs"
    );
    assert!(
        TEMPLATE.contains("application/pdf"),
        "evidence.html must generate real PDF downloads"
    );
    assert!(
        TEMPLATE.contains("buildReportPdfBlob"),
        "evidence.html must implement buildReportPdfBlob"
    );
    assert!(
        TEMPLATE.contains("computeReportContentHash"),
        "evidence.html must hash real report content via WebCrypto"
    );
    assert!(
        TEMPLATE.contains("evRepPrintPdf"),
        "evidence.html must provide vector print/PDF button"
    );
    assert!(
        TEMPLATE.contains("evRepExecBriefCard"),
        "evidence.html must include executive brief section"
    );
    assert!(
        TEMPLATE.contains("evRepScorecards"),
        "evidence.html must include 4-pillar scorecards"
    );
    assert!(
        TEMPLATE.contains("evRepDecisions"),
        "evidence.html must include executive decisions table"
    );
    assert!(
        TEMPLATE.contains("evRepCharts"),
        "evidence.html must include visual analytics charts"
    );
    assert!(
        TEMPLATE.contains("evRepBlindSpots"),
        "evidence.html must include honest blind spots section"
    );
    assert!(TEMPLATE.contains("문서 위변조 확인 코드 (SHA-256)"));
    assert!(
        !TEMPLATE.contains("PDF 서명 다운로드"),
        "avoid overstating unsigned PDF as signed"
    );
    assert!(
        !TEMPLATE.contains("created.slice(11, 19)"),
        "must not slice raw UTC clock strings"
    );
    assert!(
        !TEMPLATE.contains("created.slice(11, 16)"),
        "must not slice raw UTC short clock strings"
    );
    assert!(TEMPLATE.contains("drawer-summary-card"));
    assert!(TEMPLATE.contains("drawer-tech-details"));
    let markup = TEMPLATE
        .split("<script>")
        .next()
        .ok_or("missing inline script boundary in evidence.html")?;
    for leaked_sample in [
        "14,210",
        "481건",
        "12건 롤백",
        "김운영",
        "prod-aks-02",
        "corr-8a91f",
        "12,840",
        "RCA-2026-441",
        "92.8%",
        "Withheld 2건",
        "1,084턴",
        "2026-W48",
        "prod-core-kr",
        "prod-data-platform",
        "sec-shared-hub",
    ] {
        assert!(
            !markup.contains(leaked_sample),
            "sample value leaked into static HTML markup: {leaked_sample}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn evidence_apis_preserve_not_measured_and_integrity_when_upstream_offline() -> TestResult {
    let app = build_router(test_state("http://127.0.0.1:1".to_string()));

    for uri in [
        "/api/v1/evidence/summary",
        "/api/v1/evidence/audit?limit=10&mode=enforce",
        "/api/v1/evidence/trace",
        "/api/v1/evidence/trace?correlation_id=corr-8a91f",
        "/api/v1/evidence/rca?correlation_id=corr-8a91f",
        "/api/v1/evidence/browser-evidence?retention=held",
        "/api/v1/evidence/conversations?q=pool&mode=terms",
        "/api/v1/evidence/reports?window=7d&scope=all",
    ] {
        let (status, bytes) = fetch_body(&app, uri).await?;
        assert_eq!(status, StatusCode::OK, "expected 200 for {uri}");
        let json: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(json.get("domain"), Some(&json!("evidence")));
        assert_eq!(json.get("measurement_state"), Some(&json!("not-measured")));
        assert_eq!(json.get("data"), Some(&Value::Null));
    }

    let (_, audit_bytes) = fetch_body(&app, "/api/v1/evidence/audit").await?;
    let audit_json: Value = serde_json::from_slice(&audit_bytes)?;
    let integrity = audit_json
        .get("audit_integrity")
        .ok_or("missing audit_integrity")?;
    assert_eq!(integrity.get("status"), Some(&json!("not-measured")));
    assert_eq!(integrity.get("current_link_gap_count"), Some(&Value::Null));

    let (bad_status, bad_bytes) = fetch_body(
        &app,
        "/api/v1/evidence/trace?correlation_id=..%2Fetc%2Fpasswd",
    )
    .await?;
    assert_eq!(bad_status, StatusCode::BAD_REQUEST);
    let bad_json: Value = serde_json::from_slice(&bad_bytes)?;
    assert_eq!(
        bad_json.pointer("/error/code"),
        Some(&json!("invalid_correlation_id"))
    );
    Ok(())
}

#[tokio::test]
async fn evidence_apis_proxy_measured_upstream_and_preserve_verified_integrity() -> TestResult {
    let mock_upstream = Router::new()
        .route(
            "/audit",
            get(|| async {
                Json(json!({
                    "items": [
                        { "seq": 86641, "action_kind": "risk_gate.unified", "correlation_id": "corr-8a91f" }
                    ],
                    "next_cursor": null,
                    "summary": {
                        "matching_record_count": 1,
                        "integrity": {
                            "status": "verified",
                            "reason": null,
                            "verified_at": "2026-11-26T00:00:00Z",
                            "current_record_count": 1,
                            "current_link_gap_count": 0
                        }
                    }
                }))
            }),
        )
        .route(
            "/browser-evidence",
            get(|| async {
                Json(json!({
                    "items": [{ "id": "art-2026-901", "injection_count": 1 }],
                    "next_cursor": null
                }))
            }),
        )
        .route(
            "/me/context",
            get(|| async {
                Json(json!({
                    "conversations": [{ "id": "conv-9102", "channel": "web" }],
                    "conversation_page": { "has_more": false, "next_cursor": null }
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let app = build_router(test_state(format!("http://{addr}")));

    let (sum_status, sum_bytes) = fetch_body(&app, "/api/v1/evidence/summary").await?;
    assert_eq!(sum_status, StatusCode::OK);
    let sum_json: Value = serde_json::from_slice(&sum_bytes)?;
    assert_eq!(sum_json.get("measurement_state"), Some(&json!("measured")));
    // The causes of incidents are only in the database, and this Console has none.
    assert_eq!(sum_json.get("availability"), Some(&json!("partial")));
    assert_eq!(
        sum_json.pointer("/audit_integrity/status"),
        Some(&json!("verified"))
    );
    assert_eq!(
        sum_json.pointer("/audit_integrity/current_link_gap_count"),
        Some(&json!(0))
    );

    let (tr_status, tr_bytes) =
        fetch_body(&app, "/api/v1/evidence/trace?correlation_id=corr-8a91f").await?;
    assert_eq!(tr_status, StatusCode::OK);
    let tr_json: Value = serde_json::from_slice(&tr_bytes)?;
    assert_eq!(tr_json["mode"], "correlation-trace");
    assert_eq!(tr_json["measurement_state"], "not-measured");
    assert_eq!(tr_json["reason"], "database_not_configured");

    let (conv_status, conv_bytes) = fetch_body(&app, "/api/v1/evidence/conversations?q=pg").await?;
    assert_eq!(conv_status, StatusCode::OK);
    let conv_json: Value = serde_json::from_slice(&conv_bytes)?;
    assert_eq!(conv_json.get("measurement_state"), Some(&json!("measured")));
    assert_eq!(conv_json.get("endpoint"), Some(&json!("/me/context")));

    let (rep_status, rep_bytes) = fetch_body(&app, "/api/v1/evidence/reports?window=7d").await?;
    assert_eq!(rep_status, StatusCode::OK);
    let rep_json: Value = serde_json::from_slice(&rep_bytes)?;
    assert_eq!(rep_json["measurement_state"], "not-measured");
    assert_eq!(rep_json["reason"], "database_not_configured");
    assert_eq!(rep_json.get("execution_authority"), Some(&json!(false)));
    assert_eq!(rep_json.get("signature_algorithm"), Some(&json!("SHA-256")));
    assert_eq!(
        rep_json.pointer("/audit_integrity/status"),
        Some(&json!("verified"))
    );
    assert_eq!(rep_json.get("integrity_verified"), Some(&json!(true)));
    assert_eq!(rep_json.get("integrity_alert"), Some(&json!(false)));

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn a_person_that_the_service_refuses_gets_no_stored_evidence() -> TestResult {
    let service = Router::new().fallback(|| async { StatusCode::UNAUTHORIZED });
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move { axum::serve(listener, service).await });
    let mut state = test_state(format!("http://{addr}"));
    // Nobody listens on this port. A read of the database would change the reason below.
    state.db = crate::db::DbHandle::from_dsn_opt(Some("postgresql://a:a@127.0.0.1:1/a"), true);
    let app = build_router(state);
    for page in ["rca", "reports?window=7d", "trace?correlation_id=corr-1", "conversations?q=pg"] {
        let (_, bytes) = fetch_body(&app, &format!("/api/v1/evidence/{page}")).await?;
        let body: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(body["measurement_state"], "not-measured", "{body}");
        assert!(body["reason"].as_str().is_some_and(|r| r.contains("authorization required")), "{body}");
    }
    server.abort();
    Ok(())
}

#[tokio::test]
async fn evidence_redteam_security_headers_and_input_validation() -> TestResult {
    assert_eq!(
        sanitize_upstream_url("http://user:secret@127.0.0.1:8010/api?token=abc"),
        "http://127.0.0.1:8010"
    );

    let app = build_router(test_state("http://127.0.0.1:1".to_string()));
    let req = Request::builder()
        .uri("/api/v1/evidence/audit")
        .body(Body::empty())?;
    let resp = app.clone().oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store, max-age=0")
    );
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );

    for bad_uri in [
        "/api/v1/evidence/audit?limit=999",
        "/api/v1/evidence/audit?limit=0",
        "/api/v1/evidence/audit?from_seq=200&through_seq=100",
        "/api/v1/evidence/audit?mode=evil",
        "/api/v1/evidence/audit?q=bad%0Aline",
        "/api/v1/evidence/browser-evidence?retention=invalid",
        "/api/v1/evidence/conversations?role=root",
        "/api/v1/evidence/reports?window=999d",
    ] {
        let (st, _bytes) = fetch_body(&app, bad_uri).await?;
        assert_eq!(st, StatusCode::BAD_REQUEST, "expected 400 for {bad_uri}");
    }
    Ok(())
}

#[tokio::test]
async fn evidence_redteam_tamper_alert_browser_scrub_and_auth_reason() -> TestResult {
    let mock_upstream = Router::new()
        .route(
            "/audit",
            get(|| async {
                Json(json!({
                    "items": [],
                    "summary": {
                        "integrity": {
                            "status": "tampered",
                            "current_link_gap_count": 2
                        }
                    }
                }))
            }),
        )
        .route(
            "/browser-evidence",
            get(|| async {
                Json(json!({
                    "items": [{
                        "id": "art-1",
                        "raw_html": "<script>alert(1)</script>",
                        "cookies": "sid=secret",
                        "nested": { "authorization": "Bearer secret", "safe": "ok" }
                    }]
                }))
            }),
        )
        .route(
            "/me/context",
            get(|| async {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "unauthorized" })),
                )
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let app = build_router(test_state(format!("http://{addr}")));

    let (audit_st, audit_bytes) = fetch_body(&app, "/api/v1/evidence/audit").await?;
    assert_eq!(audit_st, StatusCode::OK);
    let audit_json: Value = serde_json::from_slice(&audit_bytes)?;
    assert_eq!(audit_json.get("integrity_verified"), Some(&json!(false)));
    assert_eq!(audit_json.get("integrity_alert"), Some(&json!(true)));

    let (be_st, be_bytes) = fetch_body(&app, "/api/v1/evidence/browser-evidence").await?;
    assert_eq!(be_st, StatusCode::OK);
    let be_json: Value = serde_json::from_slice(&be_bytes)?;
    assert_eq!(be_json.get("scrubbed_sensitive_fields"), Some(&json!(3)));
    let serialized = be_json.to_string();
    assert!(!serialized.contains("raw_html"));
    assert!(!serialized.contains("sid=secret"));
    assert!(!serialized.contains("Bearer secret"));
    assert!(serialized.contains("\"safe\":\"ok\""));

    let (conv_st, conv_bytes) = fetch_body(&app, "/api/v1/evidence/conversations?q=test").await?;
    assert_eq!(conv_st, StatusCode::OK);
    let conv_json: Value = serde_json::from_slice(&conv_bytes)?;
    assert_eq!(conv_json.get("upstream_status"), Some(&json!(401)));
    let reason = conv_json
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        reason.contains("authentication"),
        "unexpected reason: {reason}"
    );

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn evidence_mode_labels_and_before_seq_validation() -> TestResult {
    assert_eq!(
        crate::repos::evidence::mode_label_ko("enforce"),
        "승인 후 조치"
    );
    assert_eq!(crate::repos::evidence::mode_label_ko("auto"), "자동 조치");
    assert_eq!(crate::repos::evidence::mode_label_ko("shadow"), "관찰 전용");

    let app = build_router(test_state("http://127.0.0.1:1".to_string()));
    let (bad_st, _) = fetch_body(&app, "/api/v1/evidence/audit?before_seq=not-a-num").await?;
    assert_eq!(bad_st, StatusCode::BAD_REQUEST);
    let (ok_st, _) =
        fetch_body(&app, "/api/v1/evidence/audit?before_seq=86600&search=Saga").await?;
    assert_eq!(ok_st, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn evidence_postgres_direct_fallback_covers_all_six_panels() -> TestResult {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let state = AppState::from_repo_root_with_local_db(root, "http://127.0.0.1:1".to_string());
    if !state.db.is_configured() {
        return Ok(());
    }
    let app = build_router(state);

    // 1. Summary
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/summary").await?;
    assert_eq!(st, StatusCode::OK);
    let sum: Value = serde_json::from_slice(&bytes)?;
    if sum.get("source") != Some(&json!("postgres-direct")) {
        return Ok(());
    }
    assert_eq!(sum.get("measurement_state"), Some(&json!("measured")));
    assert_eq!(sum.get("measurement_status"), Some(&json!("measured")));
    assert_eq!(
        sum.pointer("/audit_integrity/status"),
        Some(&json!("verified"))
    );

    // 2. Audit with progressive disclosure + cursor + search
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/audit?limit=20").await?;
    assert_eq!(st, StatusCode::OK);
    let aud: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(aud.get("source"), Some(&json!("postgres-direct")));
    assert_eq!(aud.get("measurement_status"), Some(&json!("measured")));
    assert_eq!(aud.get("integrity_verified"), Some(&json!(true)));
    let items = aud
        .pointer("/data/items")
        .and_then(Value::as_array)
        .ok_or("missing audit items")?;
    assert!(!items.is_empty());
    assert_eq!(
        items[0].pointer("/forensic_crypto/disclosure_default_collapsed"),
        Some(&json!(true))
    );
    let next_before = aud.pointer("/data/next_before_seq").and_then(Value::as_i64);
    if let Some(seq) = next_before {
        let (st2, b2) = fetch_body(
            &app,
            &format!("/api/v1/evidence/audit?limit=10&before_seq={seq}"),
        )
        .await?;
        assert_eq!(st2, StatusCode::OK);
        let aud2: Value = serde_json::from_slice(&b2)?;
        assert_eq!(aud2.get("measurement_status"), Some(&json!("measured")));
    }

    // 2b. Audit server-side category filter & Korean search
    let (st_cat, b_cat) =
        fetch_body(&app, "/api/v1/evidence/audit?limit=10&category=approval").await?;
    assert_eq!(st_cat, StatusCode::OK);
    let aud_cat: Value = serde_json::from_slice(&b_cat)?;
    assert_eq!(aud_cat.get("measurement_status"), Some(&json!("measured")));
    let cat_items = aud_cat
        .pointer("/data/items")
        .and_then(Value::as_array)
        .ok_or("missing category=approval items")?;
    assert!(
        !cat_items.is_empty(),
        "expected real approval/policy rows from PostgreSQL"
    );

    let (st_ko, b_ko) =
        fetch_body(&app, "/api/v1/evidence/audit?limit=10&q=%EC%8A%B9%EC%9D%B8").await?;
    assert_eq!(st_ko, StatusCode::OK);
    let aud_ko: Value = serde_json::from_slice(&b_ko)?;
    let ko_items = aud_ko
        .pointer("/data/items")
        .and_then(Value::as_array)
        .ok_or("missing Korean search items")?;
    assert!(
        !ko_items.is_empty(),
        "expected Korean search '승인' to match real PostgreSQL rows"
    );

    // 3. Trace
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/trace").await?;
    assert_eq!(st, StatusCode::OK);
    let tr: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(tr.get("source"), Some(&json!("postgres-direct")));
    assert_eq!(tr.get("measurement_status"), Some(&json!("measured")));
    assert!(tr
        .pointer("/data/spans")
        .and_then(Value::as_array)
        .is_some());

    // 4. RCA
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/rca").await?;
    assert_eq!(st, StatusCode::OK);
    let rca: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(rca.get("source"), Some(&json!("postgres-direct")));
    assert_eq!(rca.get("correlation_is_not_causation"), Some(&json!(true)));
    assert!(rca
        .pointer("/data/cases")
        .and_then(Value::as_array)
        .is_some());

    // 5. Browser evidence (honest empty measured when table has 0 rows)
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/browser-evidence").await?;
    assert_eq!(st, StatusCode::OK);
    let be: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(be.get("source"), Some(&json!("postgres-direct")));
    assert_eq!(be.get("measurement_status"), Some(&json!("measured")));
    assert!(be
        .pointer("/data/items")
        .and_then(Value::as_array)
        .is_some());

    // 6. Conversations
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/conversations").await?;
    assert_eq!(st, StatusCode::OK);
    let conv: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(conv.get("source"), Some(&json!("postgres-direct")));
    assert_eq!(conv.get("measurement_status"), Some(&json!("measured")));
    assert!(conv
        .pointer("/data/items")
        .and_then(Value::as_array)
        .is_some());

    // 7. Reports (real PostgreSQL scopes from ontology_resource, zero mock subscriptions)
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/reports?window=7d").await?;
    assert_eq!(st, StatusCode::OK);
    let rep: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(rep.get("source"), Some(&json!("postgres-direct")));
    assert_eq!(rep.get("measurement_status"), Some(&json!("measured")));
    assert_eq!(rep.get("execution_authority"), Some(&json!(false)));
    assert!(rep
        .pointer("/data/items")
        .and_then(Value::as_array)
        .is_some());
    let scopes = rep
        .pointer("/data/available_scopes")
        .and_then(Value::as_array)
        .ok_or("missing available_scopes")?;
    assert!(
        !scopes.is_empty(),
        "expected connected scopes from ontology_resource"
    );
    let rep_serialized = rep.to_string();
    assert!(!rep_serialized.contains("prod-core-kr"));
    assert!(!rep_serialized.contains("prod-data-platform"));
    assert!(!rep_serialized.contains("sec-shared-hub"));

    // 8. Audit server-side agent filter (Korean alias + raw actor)
    let (st_ag, b_ag) = fetch_body(&app, "/api/v1/evidence/audit?limit=10&agent=Odin").await?;
    assert_eq!(st_ag, StatusCode::OK);
    let aud_ag: Value = serde_json::from_slice(&b_ag)?;
    assert_eq!(aud_ag.get("measurement_status"), Some(&json!("measured")));

    Ok(())
}

#[tokio::test]
async fn evidence_round2_ui_ux_and_humanized_filters_contract() -> TestResult {
    // 1. RCA incident text humanization converts raw English/resource prefixes cleanly
    let ko_restart = crate::repos::evidence::humanize_incident_text_ko(
        "Elevated container restart rate on resource:compute/vm/prod-worker-01",
    );
    assert!(ko_restart.contains("컨테이너 재시작"), "got: {ko_restart}");
    assert!(
        !ko_restart.contains("resource:"),
        "raw prefix leaked: {ko_restart}"
    );

    let ko_drift = crate::repos::evidence::humanize_incident_text_ko(
        "Configuration baseline drift reconciled on resource:compute/vm/vm-02",
    );
    assert!(ko_drift.contains("기준과 달라진 설정"), "got: {ko_drift}");
    assert!(
        !ko_drift.contains("resource:"),
        "raw prefix leaked: {ko_drift}"
    );

    // 2. Template uses shared Calm Slate primitives & zero innerHTML / zero colored rails
    assert!(!TEMPLATE.contains(".innerHTML"), "innerHTML must remain 0");
    assert!(
        TEMPLATE.contains("aud-table-wrap cs-table-sticky"),
        "audit sticky table class missing"
    );
    assert!(
        TEMPLATE.contains("window.FdaiParts.drawer.open("),
        "evidence screens must open the shared drawer"
    );
    assert!(
        TEMPLATE.contains("function evRecordWords(rec)"),
        "plain words of a record missing"
    );
    assert!(
        TEMPLATE.contains("function traceStages(d, steps)"),
        "trace stages missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evTraceLookupReset\""),
        "trace lookup reset button missing"
    );
    assert!(
        TEMPLATE.contains("function rcaNodes(c)"),
        "RCA flow missing"
    );
    assert!(
        TEMPLATE.contains("details.drawer-tech-details:not([open]) > :not(summary)"),
        "closed details overlap guard missing"
    );
    assert!(
        TEMPLATE.contains("trc-step ev-wf-row"),
        "trace step rows missing"
    );
    assert!(
        TEMPLATE.contains("cs-status-inline"),
        "audit badge-diet shared .cs-status-inline missing"
    );
    assert!(
        TEMPLATE.contains("cs-subpanel"),
        "flattened shared .cs-subpanel missing"
    );
    assert!(
        TEMPLATE.contains("limit=25"),
        "audit 25-row initial DOM diet limit missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evAuditExportMenu\""),
        "audit grouped export action menu missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evTraceShareMenu\""),
        "trace grouped share action menu missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evAuditLeadSummary\""),
        "audit 3-second lead summary missing"
    );
    assert!(
        TEMPLATE.contains(".aud-table-wrap.cs-table-sticky"),
        "audit pager non-overlap override missing"
    );
    assert!(
        TEMPLATE.contains("function hzClean("),
        "cleanParens helper missing"
    );
    assert!(
        TEMPLATE.contains("function hzShortSub("),
        "shortSubscription helper missing"
    );
    assert!(
        TEMPLATE.contains("function hzShortResId("),
        "shortResourceId helper missing"
    );
    assert!(
        TEMPLATE.contains("new AbortController()"),
        "Wave 4 AbortController fetch cancellation missing"
    );
    assert!(
        TEMPLATE.contains("bindAuditTableDelegation"),
        "Wave 4 audit table event delegation missing"
    );
    assert!(
        TEMPLATE.contains("document.hidden"),
        "Wave 4 background tab power-save guard missing"
    );
    assert!(
        TEMPLATE.contains("visibilitychange"),
        "Wave 4 visibilitychange resume listener missing"
    );
    assert!(
        TEMPLATE.contains("function debounce("),
        "Wave 4 unified 250ms debounce helper missing"
    );
    assert!(
        TEMPLATE.contains("{ passive: true }"),
        "Wave 4 passive resize listener missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evAuditSeverity\""),
        "Wave 5 audit severity composite filter missing"
    );
    assert!(
        TEMPLATE.contains("data-sort-key=\"time\""),
        "Wave 5 audit sortable table header missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evRepTableEl\""),
        "Wave 5 reports sortable table missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evTraceLookupHint\""),
        "Wave 5 trace inline validation hint missing"
    );
    assert!(
        TEMPLATE.contains("function flashButtonFeedback("),
        "Wave 5 copy/export micro-feedback missing"
    );
    assert!(
        TEMPLATE.contains("function saveEvidenceUiPrefs("),
        "Wave 5 sessionStorage preference persistence missing"
    );
    assert!(
        TEMPLATE.contains("panelReqGen"),
        "Wave 5 per-panel monotonic race guard missing"
    );
    assert!(
        TEMPLATE.contains("cs-dr-section"),
        "Wave 6 5-block drawer structure missing"
    );
    assert!(
        TEMPLATE.contains("buildPanelItemUrl(\"hil-queue\", rec.approvalId"),
        "audit to approvals link missing"
    );
    assert!(
        TEMPLATE.contains("buildPanelItemUrl(\"incidents\", \"incident:\" + rec.incidentNumber)"),
        "audit to incident link missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evRepCrossLinks\""),
        "Wave 6 reports cross journey links missing"
    );
    assert!(
        TEMPLATE.contains("buildEvidenceChatContextPrompt"),
        "Wave 6 AI chat context injection missing"
    );
    assert!(
        TEMPLATE.contains("function evCloseDrawer()"),
        "one way to close the drawer missing"
    );
    assert!(
        TEMPLATE.contains("ev-wf-legend"),
        "Wave 7 waterfall legend missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evAuditRatioBar\""),
        "Wave 7 audit ratio visualization bar missing"
    );
    assert!(
        TEMPLATE.contains("cs-track-unmeasured"),
        "Wave 7 unmeasured track visualization missing"
    );
    assert!(
        TEMPLATE.contains("evUnmeasuredHatch"),
        "Wave 7 SVG unmeasured hatch pattern missing"
    );
    assert!(
        TEMPLATE.contains("handleReportChartBarActivate"),
        "Wave 7 report chart click linkage missing"
    );
    assert!(
        TEMPLATE.contains("shape-rendering: geometricPrecision"),
        "Wave 7 crisp SVG rendering missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evAuditRefreshBtn\""),
        "Wave 8 manual audit refresh button missing"
    );
    assert!(
        TEMPLATE.contains("function makeEmptyStateCard("),
        "Wave 8 unified .cs-empty-state builder missing"
    );
    assert!(
        TEMPLATE.contains("function setPanelBusy("),
        "Wave 8 aria-busy loading feedback helper missing"
    );
    assert!(
        !TEMPLATE.contains("switchToSamplePreview"),
        "an evidence screen must not offer sample data"
    );
    assert!(
        TEMPLATE.contains(":root[data-reduced-motion=\"true\"]"),
        "Wave 9 data-reduced-motion support missing"
    );
    assert!(
        TEMPLATE.contains("prefers-reduced-motion: reduce"),
        "Wave 9 OS reduced-motion media query missing"
    );
    assert!(
        TEMPLATE.contains("@media (max-width: 1320px)"),
        "Wave 9 1280px laptop responsive rules missing"
    );
    assert!(
        TEMPLATE.contains("display: table-header-group"),
        "Wave 9 reports print table header repeat missing"
    );
    assert!(
        TEMPLATE.contains("function prefersReducedMotion("),
        "Wave 9 JS reduced-motion helper missing"
    );

    // 2c. Subscription UUID scope shortening removes raw scope UUIDs from primary labels
    let short_sub =
        crate::repos::evidence::short_scope_label_ko("scope-11111111-2222-3333-4444-555555555555");
    assert!(short_sub.starts_with("구독 111111"), "got: {short_sub}");
    assert!(
        !short_sub.contains("scope-"),
        "raw scope- prefix leaked: {short_sub}"
    );
    assert!(
        TEMPLATE.contains("rcNothing("),
        "lists of records offer a reset when a filter leaves them empty"
    );
    assert!(
        TEMPLATE.contains("FDAI가 보낸 알림"),
        "conversation-search tells sent messages apart from chats"
    );
    assert!(
        TEMPLATE.contains("class=\"cs-action-menu\" id=\"evRepExportMenu\""),
        "reports shared .cs-action-menu missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evRepMetricsCard\""),
        "reports duplicate-suppression metrics card id missing"
    );
    assert!(
        TEMPLATE.contains("id=\"evRepSearchClear\""),
        "reports search clear button missing"
    );

    // 2b. Trace correlation/step humanization removes raw IDs/machine step names
    let corr_ko = crate::repos::evidence::humanize_trace_corr_ko("corr-arch-review-002");
    assert!(corr_ko.contains("아키텍처 검토"), "got: {corr_ko}");
    assert!(
        !corr_ko.contains("corr-"),
        "raw corr- prefix leaked: {corr_ko}"
    );
    let step_ko = crate::repos::evidence::humanize_step_id_ko("production_deploy_approval");
    assert_eq!(step_ko, "운영 배포 승인");

    // 3. Audit ?agent= API query validation passes through cleanly
    let app = build_router(test_state("http://127.0.0.1:1".to_string()));
    let (st, bytes) = fetch_body(&app, "/api/v1/evidence/audit?agent=Heimdall&limit=10").await?;
    assert_eq!(st, StatusCode::OK);
    let body: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(body.get("domain"), Some(&json!("evidence")));
    Ok(())
}

#[test]
fn evidence_wave1_to_wave10_zero_defect_invariants_locked() {
    // R093: Zero XSS sinks anywhere in evidence.html
    for forbidden_xss in [
        ".innerHTML",
        ".outerHTML",
        "insertAdjacentHTML",
        "document.write(",
        "eval(",
        "new Function(",
        "javascript:",
    ] {
        assert!(
            !TEMPLATE.contains(forbidden_xss),
            "forbidden XSS sink found in evidence.html: {forbidden_xss}"
        );
    }

    // R096 & R099: Zero broken href="#", zero 404 icons, zero dead code
    for forbidden_dead in [
        "href=\"#\"",
        "network-interfaces.svg",
        "ev-status-inline",
        "beSearchTimer",
    ] {
        assert!(
            !TEMPLATE.contains(forbidden_dead),
            "broken link/icon or dead code found in evidence.html: {forbidden_dead}"
        );
    }

    // R097: Zero sub-12px screen font sizes
    for forbidden_small_font in ["font-size: 10.5px", "font-size: 11px", "font-size: 11.5px"] {
        assert!(
            !TEMPLATE.contains(forbidden_small_font),
            "sub-12px typography found in evidence.html: {forbidden_small_font}"
        );
    }

    // R091-R094: Interactive manual sync badge, reduced-motion shimmer guard, read-only boundary
    assert!(TEMPLATE.contains("data-page-refresh"));
    assert!(TEMPLATE.contains("if (prefersReducedMotion()) return;"));
    assert!(TEMPLATE.contains("없음 (읽기 전용 조회만 표시)"));
    assert!(TEMPLATE.contains("추가 전용 무결성 원장 기반"));

    // Gartner Editorial PDF contract: zero "경영진" in markup, zero rounded boxes in PDF generator, FDAI brand cover
    let markup_only = TEMPLATE.split("<script>").next().unwrap_or("");
    assert!(
        !markup_only.contains("경영진"),
        "evidence.html markup must not contain '경영진'"
    );
    assert!(
        !TEMPLATE.contains("경영진 핵심 결론"),
        "PDF must not use '경영진 핵심 결론'"
    );
    assert!(
        !TEMPLATE.contains("경영진 의사결정"),
        "PDF must not use '경영진 의사결정'"
    );
    assert!(
        !TEMPLATE.contains("경영진 보고서"),
        "PDF footer must not use '경영진 보고서'"
    );
    assert!(
        !TEMPLATE.contains("drawRoundRect"),
        "editorial PDF must not draw rounded boxes"
    );
    assert!(
        TEMPLATE.contains("renderEditorialCoverPage"),
        "FDAI brand full-bleed cover page missing"
    );
    assert!(
        TEMPLATE.contains("/brand/fdai-logo.png"),
        "FDAI brand logo loader missing"
    );

    // Canonical deep-link & query-filter contract across all 6 evidence panels
    assert!(
        !TEMPLATE.contains("#tab="),
        "legacy #tab= hash links must be normalized to canonical paths"
    );
    assert!(
        TEMPLATE.contains("function applyUrlQueryFiltersForPanel("),
        "URL query filter applier missing"
    );
    assert!(
        TEMPLATE.contains("function setPanelDeepLinkNotice("),
        "deep-link honest notice banner helper missing"
    );
    assert!(
        TEMPLATE.contains("\"aria-selected\": String("),
        "canonical aria-selected state missing"
    );
    assert!(
        TEMPLATE.contains("\" is-selected"),
        "canonical is-selected state missing on evidence rows"
    );

    // Component-First code highlighting, shared chat handoff, and 2-tier full-width headers
    assert!(
        TEMPLATE.contains("window.fdaiCodeHighlight"),
        "shared window.fdaiCodeHighlight integration missing"
    );
    assert!(
        TEMPLATE.contains("window.fdaiOpenChatWithPrompt"),
        "shared window.fdaiOpenChatWithPrompt integration missing"
    );
    assert!(
        TEMPLATE.contains("function createHighlightedCodeBlock("),
        "evidence code block wrapper missing"
    );
    assert!(
        TEMPLATE.contains("aud-drawer-head-top"),
        "2-tier full-width audit drawer header missing"
    );

    // Gartner 28-item Editorial PDF contract: 300 DPI, monochrome double rules, honest ratio-only meters, PDF outlines
    assert!(
        TEMPLATE.contains("var SCALE = 2;"),
        "300 DPI 2x PDF canvas scale missing"
    );
    assert!(
        TEMPLATE.contains("function drawDoubleRule("),
        "monochrome double editorial rule helper missing"
    );
    assert!(
        TEMPLATE.contains("function drawTrackedText("),
        "editorial tracked kicker typography helper missing"
    );
    assert!(
        TEMPLATE.contains("function fmtPdfDateTime("),
        "full-year PDF timestamp formatter missing"
    );
    assert!(
        TEMPLATE.contains("function extractScorecardRatio("),
        "honest ratio-only scorecard extractor missing"
    );
    assert!(
        TEMPLATE.contains("function sortEditorialDecisions("),
        "priority-sorted decisions helper missing"
    );
    assert!(
        TEMPLATE.contains("function humanizePdfAgentOwner("),
        "agent role humanization helper missing"
    );
    assert!(
        TEMPLATE.contains("/Type /Outlines"),
        "clickable PDF bookmarks/outlines missing"
    );
    assert!(
        !TEMPLATE.contains("sc.tone === \"sec\" ? 0.76"),
        "hardcoded decorative scorecard ratio must be removed"
    );
    assert!(
        TEMPLATE.contains("function pickEventTimestamp("),
        "recorded_at/timestamp multi-alias extractor missing"
    );
    assert!(
        TEMPLATE.contains("#evAuditDrawer.aud-drawer:not(.is-open)"),
        "closed audit drawer overflow guard missing"
    );
}

#[tokio::test]
async fn evidence_upstream_503_404_and_empty_items_fallback_to_local_db() -> TestResult {
    let mut norm_audit = json!({
        "items": [{
            "seq": 9001,
            "actor": "fdai.core.control_loop",
            "action_kind": "control_loop.abstain",
            "mode": "shadow",
            "recorded_at": "2026-11-25T10:34:55.115384Z",
            "entry": { "resource_id": "/subscriptions/s1/resourceGroups/rg1/providers/Microsoft.Compute/virtualMachines/vm-prod-01" }
        }]
    });
    normalize_upstream_audit_payload(&mut norm_audit);
    assert_eq!(
        norm_audit.pointer("/items/0/timestamp"),
        Some(&json!("2026-11-25T10:34:55.115384Z"))
    );
    assert_eq!(
        norm_audit.pointer("/items/0/created_at"),
        Some(&json!("2026-11-25T10:34:55.115384Z"))
    );
    assert_eq!(
        norm_audit.pointer("/items/0/resource_name"),
        Some(&json!("vm-prod-01"))
    );
    assert_eq!(
        norm_audit.pointer("/items/0/mode_label_ko"),
        Some(&json!("관찰 전용"))
    );
    assert!(norm_audit
        .pointer("/items/0/title_ko")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty()));

    assert!(payload_is_empty_items_or_stub(&json!({ "items": [] })));
    assert!(payload_is_empty_items_or_stub(
        &json!({ "handler": "get_browser_evidence", "byte_cap": "0" })
    ));
    assert!(!payload_is_empty_items_or_stub(
        &json!({ "items": [{ "id": "art-1" }] })
    ));
    assert!(is_auth_denied(&UpstreamOutcome {
        reachable: true,
        status: 401,
        payload: None,
    }));
    assert!(!is_auth_denied(&UpstreamOutcome {
        reachable: true,
        status: 503,
        payload: None,
    }));

    let mock_upstream = Router::new()
        .route("/iam/self", get(|| async { Json(json!({ "principal": {} })) }))
        .route(
            "/browser-evidence",
            get(|| async { Json(json!({ "items": [], "next_cursor": null })) }),
        )
        .route(
            "/audit",
            get(|| async {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "unavailable" })),
                )
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    // 1. Without DB configured, 503/404 preserve not-measured and empty items stay honest.
    let no_db_app = build_router(test_state(format!("http://{addr}")));

    let (rca_st, rca_bytes) = fetch_body(&no_db_app, "/api/v1/evidence/rca").await?;
    assert_eq!(rca_st, StatusCode::OK);
    let rca_no_db: Value = serde_json::from_slice(&rca_bytes)?;
    assert_eq!(
        rca_no_db.get("measurement_state"),
        Some(&json!("not-measured"))
    );
    assert_eq!(rca_no_db.get("reason"), Some(&json!("database_not_configured")));

    let (rep_st, rep_bytes) = fetch_body(&no_db_app, "/api/v1/evidence/reports?window=7d").await?;
    assert_eq!(rep_st, StatusCode::OK);
    let rep_no_db: Value = serde_json::from_slice(&rep_bytes)?;
    assert_eq!(
        rep_no_db.get("measurement_state"),
        Some(&json!("not-measured"))
    );
    assert_eq!(rep_no_db["reason"], "database_not_configured");

    let (be_st, be_bytes) = fetch_body(&no_db_app, "/api/v1/evidence/browser-evidence").await?;
    assert_eq!(be_st, StatusCode::OK);
    let be_no_db: Value = serde_json::from_slice(&be_bytes)?;
    assert_eq!(be_no_db.get("source"), Some(&json!("operator-service")));
    assert_eq!(be_no_db.pointer("/data/items"), Some(&json!([])));

    // 2. With local DB configured, 503/404 and empty browser-evidence automatically fall back to postgres-direct.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let db_state = AppState::from_repo_root_with_local_db(root, format!("http://{addr}"));
    if db_state.db.is_configured() {
        let db_app = build_router(db_state);

        let (rca_db_st, rca_db_bytes) = fetch_body(&db_app, "/api/v1/evidence/rca").await?;
        assert_eq!(rca_db_st, StatusCode::OK);
        let rca_db: Value = serde_json::from_slice(&rca_db_bytes)?;
        if rca_db.get("source") == Some(&json!("postgres-direct")) {
            assert_eq!(rca_db.get("measurement_state"), Some(&json!("measured")));
            assert_eq!(rca_db.get("upstream_reachable"), Some(&json!(true)));
            assert_eq!(rca_db.get("upstream_status"), Some(&json!(503)));
            assert!(rca_db
                .pointer("/data/cases")
                .and_then(Value::as_array)
                .is_some());

            let (rep_db_st, rep_db_bytes) =
                fetch_body(&db_app, "/api/v1/evidence/reports?window=7d").await?;
            assert_eq!(rep_db_st, StatusCode::OK);
            let rep_db: Value = serde_json::from_slice(&rep_db_bytes)?;
            assert_eq!(rep_db.get("source"), Some(&json!("postgres-direct")));
            assert_eq!(rep_db.get("measurement_state"), Some(&json!("measured")));
            assert_eq!(rep_db.get("upstream_reachable"), Some(&json!(true)));
            assert_eq!(rep_db.get("upstream_status"), Some(&json!(404)));
            let rep_items = rep_db
                .pointer("/data/items")
                .and_then(Value::as_array)
                .ok_or("missing fallback report items")?;
            assert!(!rep_items.is_empty());

            let (be_db_st, be_db_bytes) =
                fetch_body(&db_app, "/api/v1/evidence/browser-evidence").await?;
            assert_eq!(be_db_st, StatusCode::OK);
            let be_db: Value = serde_json::from_slice(&be_db_bytes)?;
            assert_eq!(be_db.get("source"), Some(&json!("postgres-direct")));
            assert_eq!(be_db.get("measurement_state"), Some(&json!("measured")));
            assert_eq!(be_db.get("upstream_reachable"), Some(&json!(true)));
            assert_eq!(be_db.get("upstream_status"), Some(&json!(200)));
            assert!(be_db
                .pointer("/data/items")
                .and_then(Value::as_array)
                .is_some());
            assert!(be_db
                .pointer("/data/summary")
                .and_then(Value::as_object)
                .is_some());
        }
    }

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn evidence_trace_discovery_synthesizes_spans_from_audit_items_and_uses_db_when_configured(
) -> TestResult {
    let mock_upstream = Router::new().route(
        "/audit",
        get(|| async {
            Json(json!({
                "items": [
                    {
                        "seq": 5001,
                        "correlation_id": "corr-trace-synth-1",
                        "actor": "fdai.pantheon.forseti",
                        "action_kind": "risk_gate.unified",
                        "mode": "shadow",
                        "recorded_at": "2026-11-29T01:00:00Z",
                        "entry": { "rule_id": "compute.vm.environment-tag.required", "decision": "hil" }
                    },
                    {
                        "seq": 5002,
                        "correlation_id": "corr-trace-synth-1",
                        "actor": "fdai.core.hil_resume",
                        "action_kind": "hil.requested",
                        "mode": "enforce",
                        "recorded_at": "2026-11-29T01:00:05Z",
                        "entry": { "rule_id": "compute.vm.environment-tag.required" }
                    }
                ],
                "next_cursor": null,
                "summary": {
                    "integrity": { "status": "verified", "current_link_gap_count": 0 }
                }
            }))
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    // Without DB configured, /api/v1/evidence/trace still synthesizes spans, available_correlations & honest 6-stage lifecycle
    let no_db_app = build_router(test_state(format!("http://{addr}")));
    let (st, bytes) = fetch_body(&no_db_app, "/api/v1/evidence/trace").await?;
    assert_eq!(st, StatusCode::OK);
    let body: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(body.get("measurement_state"), Some(&json!("measured")));
    assert_eq!(
        body.get("correlation_id"),
        Some(&json!("corr-trace-synth-1"))
    );
    let spans = body
        .pointer("/data/spans")
        .and_then(Value::as_array)
        .ok_or("missing synthesized spans")?;
    assert_eq!(spans.len(), 2);
    let avail = body
        .pointer("/data/available_correlations")
        .and_then(Value::as_array)
        .ok_or("missing synthesized available_correlations")?;
    assert_eq!(avail.len(), 1);
    let lifecycle = body
        .pointer("/data/lifecycle_summary")
        .and_then(Value::as_array)
        .ok_or("missing honest 6-stage lifecycle_summary")?;
    assert_eq!(lifecycle.len(), 6);
    assert_eq!(lifecycle[4].get("state"), Some(&json!("미수행")));

    // With local DB configured, /api/v1/evidence/trace enriches from repos::evidence::fetch_trace (postgres-direct)
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let db_state = AppState::from_repo_root_with_local_db(root, format!("http://{addr}"));
    if db_state.db.is_configured() {
        let db_app = build_router(db_state);
        let (db_st, db_bytes) = fetch_body(&db_app, "/api/v1/evidence/trace").await?;
        assert_eq!(db_st, StatusCode::OK);
        let db_body: Value = serde_json::from_slice(&db_bytes)?;
        if db_body.get("source") == Some(&json!("postgres-direct")) {
            assert!(db_body
                .pointer("/data/spans")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty()));
            assert!(db_body
                .pointer("/data/available_correlations")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty()));
            assert_eq!(
                db_body
                    .pointer("/data/lifecycle_summary")
                    .and_then(Value::as_array)
                    .map(Vec::len),
                Some(6)
            );
        }
    }

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn evidence_reports_detailed_endpoint_returns_valid_json_or_not_measured(
) -> Result<(), Box<dyn std::error::Error>> {
    let no_db_app = build_router(test_state("http://127.0.0.1:9".to_string()));
    let (st, bytes) = fetch_body(
        &no_db_app,
        "/api/v1/evidence/reports/detailed?window=7d&scope=all",
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    let body: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(body.get("measurement_state"), Some(&json!("not-measured")));
    assert_eq!(body.get("read_only"), Some(&json!(true)));
    assert_eq!(body.get("execution_authority"), Some(&json!(false)));

    let (bad_st, _) = fetch_body(
        &no_db_app,
        "/api/v1/evidence/reports/detailed?window=invalid",
    )
    .await?;
    assert_eq!(bad_st, StatusCode::BAD_REQUEST);

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let db_state = AppState::from_repo_root_with_local_db(root, "http://127.0.0.1:9".to_string());
    if db_state.db.is_configured() {
        let db_app = build_router(db_state);
        let (db_st, db_bytes) = fetch_body(
            &db_app,
            "/api/v1/evidence/reports/detailed?window=7d&scope=all",
        )
        .await?;
        assert_eq!(db_st, StatusCode::OK);
        let db_body: Value = serde_json::from_slice(&db_bytes)?;
        let state_str = db_body
            .get("measurement_state")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(state_str == "measured" || state_str == "not-measured");
        if state_str == "measured" {
            assert!(db_body
                .pointer("/data/problem_resources/incidents")
                .is_some());
            assert!(db_body.pointer("/data/monitored_assets/by_type").is_some());
            assert!(db_body
                .pointer("/data/observability/agent_activity")
                .is_some());
            assert!(db_body
                .pointer("/data/governance_assurance/fdai_principles")
                .is_some());
        }
    }
    Ok(())
}

#[test]
fn evidence_rca_honesty_and_hypothesis_contract() {
    assert!(crate::repos::evidence::csv_contains_exact_token(
        "corr-1, corr-2",
        "corr-1"
    ));
    assert!(!crate::repos::evidence::csv_contains_exact_token(
        "corr-10,corr-2",
        "corr-1"
    ));
    assert!(!crate::repos::evidence::csv_contains_exact_token(
        "", "corr-1"
    ));

    assert!(crate::repos::evidence::matches_rca_case_filter(
        "HYP-86625",
        "corr-abc",
        Some("HYP-86625"),
        None
    ));
    assert!(!crate::repos::evidence::matches_rca_case_filter(
        "HYP-86625",
        "corr-abc",
        Some("INC-1001"),
        None
    ));

    let hil_pool = vec![
        json!({ "rule_id": "compute.vm.environment-tag.required", "target": "vm-worker-01" }),
        json!({ "rule_id": "network.nsg.ssh", "target": "nsg-edge" }),
    ];
    let matched = crate::repos::evidence::filter_linked_hil_for_case(
        &hil_pool,
        "gpu-validation container restart",
        "",
    );
    assert!(
        matched.is_empty(),
        "unrelated HIL items must never attach to incident"
    );
    let rule_matched = crate::repos::evidence::filter_linked_hil_for_case(
        &hil_pool,
        "",
        "compute.vm.environment-tag.required",
    );
    assert_eq!(rule_matched.len(), 1);
}

#[test]
fn evidence_wef_vector_pdf_svgs_and_bilingual_contract() {
    let sample = wef_vector_pdf::sample_report_payload("7d", "all");
    let credits = vec![
        wef_vector_pdf::CreditItem {
            slot: "horizon".into(),
            file: "editorial/ch01-horizon.jpg".into(),
            photographer: "Valentin (@omikron)".into(),
            title: "Calm ocean water under a cloudy sky".into(),
            url: "https://unsplash.com/photos/calm-ocean-water-under-a-cloudy-sky-8za2wcEwq-8".into(),
            license: "Unsplash License".into(),
        },
        wef_vector_pdf::CreditItem {
            slot: "architecture".into(),
            file: "editorial/ch02-architecture.jpg".into(),
            photographer: "Cameron Jenkins (@camtheman804)".into(),
            title: "Modern architecture with geometric shapes and glass facade".into(),
            url: "https://unsplash.com/photos/modern-architecture-with-geometric-shapes-and-glass-facade-fdnFFOwl7Dw".into(),
            license: "Unsplash License".into(),
        },
        wef_vector_pdf::CreditItem {
            slot: "governance".into(),
            file: "editorial/ch04-governance.jpg".into(),
            photographer: "Nguyễn Hiệp (@hieptltb97)".into(),
            title: "Arches and shadows in a black and white architectural setting".into(),
            url: "https://unsplash.com/photos/arches-and-shadows-in-a-black-and-white-architectural-setting-YRIONYJYgfg".into(),
            license: "Unsplash License".into(),
        },
    ];

    for variant in [
        wef_vector_pdf::PdfVariant::Executive,
        wef_vector_pdf::PdfVariant::Detailed,
    ] {
        for lang in [wef_vector_pdf::PdfLang::Ko, wef_vector_pdf::PdfLang::En] {
            let doc = wef_vector_pdf::compose_wef_report_typst(
                &sample,
                variant,
                lang,
                true,
                &credits,
                "sha256:0123456789abcdef0123456789abcdef",
            );
            assert_eq!(doc.virtual_svgs.len(), 8);
            assert!(!doc.typst_source.contains("경영진"));
            assert!(
                doc.typst_source.contains("Operational Rules")
                    || doc.typst_source.contains("운영 규칙"),
                "Both Executive and Detailed PDFs must include operational rules governance"
            );
            assert!(
                (doc.typst_source.contains("Article 2") || doc.typst_source.contains("헌법 제2조"))
                    && (doc.typst_source.contains("Zero-Threshold")
                        || doc.typst_source.contains("허용치 0건")),
                "Both Executive and Detailed PDFs must include Article 2 zero-violation scorecard"
            );
            /* Cover page block must contain zero Unsplash photographs */
            let cover_end = doc
                .typst_source
                .find("#outline(")
                .unwrap_or(doc.typst_source.len());
            assert!(
                !doc.typst_source[..cover_end].contains("editorial/ch0"),
                "Cover page must remain pure typography with zero cover photography"
            );
            /* Body must contain Unsplash attribution & editorial spread (never mechanical strip) */
            assert!(doc
                .typst_source
                .contains("Photo by Valentin (@omikron) on Unsplash"));
            assert!(doc.typst_source.contains("#wef_editorial_spread("));
            assert!(doc.typst_source.contains("editorial/ch01-horizon.jpg"));
            /* Long unbroken identifiers must receive soft-wrap breaks to prevent table overlap */
            let wrapped = wef_vector_pdf::typst_cell("oi16_synthetic_full_observation");
            assert!(
                wrapped.contains('\u{200B}'),
                "typst_cell must insert soft break opportunities inside snake_case identifiers"
            );
            if lang == wef_vector_pdf::PdfLang::En {
                assert!(
                    !doc.typst_source
                        .chars()
                        .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)),
                    "EN vector PDF Typst source must contain zero Korean Hangul"
                );
            }
            assert!(
                !doc.typst_source.contains('…') && !doc.typst_source.contains("..."),
                "PDF report content must never truncate text with ellipses"
            );
            for (path, bytes) in &doc.virtual_svgs {
                let s = String::from_utf8_lossy(bytes);
                assert!(
                    s.starts_with("<svg ") && s.ends_with("</svg>"),
                    "invalid SVG: {path}"
                );
                assert!(
                    !s.contains('…') && !s.contains("..."),
                    "PDF SVG {path} must never truncate labels with ellipses"
                );
                if lang == wef_vector_pdf::PdfLang::En {
                    assert!(
                        !s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)),
                        "EN SVG {path} must contain zero Korean Hangul"
                    );
                }
            }
        }
    }
}

#[test]
fn evidence_wef_vector_pdf_compiles_all_variants_ko_and_en() -> TestResult {
    use wef_vector_pdf::{PdfLang, PdfVariant};
    let payload = wef_vector_pdf::sample_report_payload("7d", "all");
    let digest = format!("sha256:{}", "a".repeat(64));
    for variant in [PdfVariant::Executive, PdfVariant::Detailed] {
        for lang in [PdfLang::Ko, PdfLang::En] {
            let composed = wef_vector_pdf::compose_wef_report_typst(
                &payload,
                variant,
                lang,
                false,
                &[],
                &digest,
            );
            let assets: Vec<crate::pdf_engine::VirtualAsset> = composed
                .virtual_svgs
                .into_iter()
                .map(|(path, bytes)| crate::pdf_engine::VirtualAsset { path, bytes })
                .collect();
            let bytes = crate::pdf_engine::compile_typst_to_pdf(&composed.typst_source, &assets)?;
            assert!(bytes.starts_with(b"%PDF-"));
            assert!(bytes.len() > 8_192, "small PDF: {} bytes", bytes.len());
        }
    }
    Ok(())
}

#[test]
fn an_english_operations_workbook_has_no_korean_text() {
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    let mut payload = super::wef_vector_pdf::sample_report_payload("7d", "all");
    payload["problem_resources"] = serde_json::json!({
        "incidents": [{ "id": "INC-1", "title": "컨테이너 재시작 급증", "projected_severity": "high" }],
        "hil_pending": [{ "target_resource_ref": "st-1", "rule_id": "object-storage.https-only.required",
            "rule_label_ko": "보안 전송 기준", "action_type": "remediate.set-tls-policy" }],
        "code_security": [{ "repo": "app", "rule_id": "CVE-1", "title": "취약한 의존성 패키지 (P1 · 기한 14일)" }],
        "analyzer_findings": [{ "resource_ref": "vm-1", "rule_id": "r-1", "summary": "가용성 영역 이중화 기준" }],
    });
    payload["governance_assurance"]["fdai_principles"][0]["evidence"] = "연결 자산 3개(전체 3개)".into();
    payload["governance_assurance"]["fdai_principles"][0]["evidence_en"] = "3 connected assets (3 in total)".into();
    let text = |locale| {
        let spec = super::part3_evidence_reports_export_xlsx::build_evidence_report_workbook_spec(&payload, locale, false, "sha256:0");
        format!("{spec:?}")
    };
    let english = text(WorkbookLocale::En);
    let korean: Vec<&str> = english.split('"').filter(|t| t.chars().any(|c| ('가'..='힣').contains(&c))).collect();
    assert!(korean.is_empty(), "{korean:?}");
    for shown in ["object-storage.https-only.required", "Vulnerable dependency package (P1 · due in 14d)", "3 connected assets (3 in total)"] {
        assert!(english.contains(shown), "{shown}");
    }
    assert!(text(WorkbookLocale::Ko).contains("가용성 영역 이중화 기준"));
}

/// The workbook says that a control has no violation, or that the audit chain has no gap, only for what was checked.
#[test]
fn an_operations_workbook_claims_only_what_was_checked() {
    use fdai_contracts::xlsx_workbook::{CellValue, KpiValueSource, Tone, WorkbookLocale};
    let build = |counts: [serde_json::Value; 2], integrity: serde_json::Value, locale| {
        let payload = serde_json::json!({
            "constitutional_assurance": { "zero_violation_checks": [
                { "id": "ZVC-1", "name_ko": "대상", "name_en": "Target", "count": counts[0] },
                { "id": "ZVC-6", "name_ko": "감사", "name_en": "Audit", "count": counts[1] },
            ] },
            "governance_assurance": { "integrity": integrity },
        });
        super::part3_evidence_reports_export_xlsx::build_evidence_report_workbook_spec(&payload, locale, false, "sha256:0")
    };
    let null = serde_json::Value::Null;
    let verified = serde_json::json!({ "status": "verified", "checked_window": 25, "audit_total": 900 });

    let nothing = build([null.clone(), null.clone()], serde_json::json!({ "status": "not-measured" }), WorkbookLocale::Ko);
    let first = &nothing.summary.highlights[0];
    assert_eq!(first.severity, Tone::Info);
    assert_eq!(first.detail, "이 보고서에서는 감사 체인을 검사하지 않았습니다.");
    let kpi = nothing.summary.kpi_cards.last().expect("the zero-violation card");
    assert_eq!(kpi.value, KpiValueSource::Static { value: CellValue::NotMeasured });
    let sheet = nothing.sheets.iter().find(|s| s.id == "governance_assurance").expect("governance sheet");
    assert!(sheet.rows.iter().all(|row| row[3] == CellValue::NotMeasured));

    let partly = build([null, 0.into()], verified.clone(), WorkbookLocale::Ko);
    let first = &partly.summary.highlights[0];
    assert_eq!(first.severity, Tone::Info);
    assert_eq!(first.headline, "무위반 통제 2개 중 측정한 1개에서 위반이 없습니다");
    assert_eq!(first.detail, "감사 기록 최근 25건의 연결을 검사했고 끊긴 곳이 없습니다.");

    let all = build([0.into(), 0.into()], verified, WorkbookLocale::En);
    assert_eq!(all.summary.highlights[0].severity, Tone::Positive);

    let broken = build([0.into(), 2.into()], serde_json::json!({ "status": "tampered", "checked_window": 25 }), WorkbookLocale::En);
    assert_eq!(broken.summary.highlights[0].severity, Tone::Critical);
    assert_eq!(broken.summary.highlights[0].detail, "The check of the audit chain found broken links.");
}

#[test]
fn an_english_security_pdf_has_no_korean_risk_text() {
    use super::wef_vector_pdf::{compose_security_report_typst_with_captures, PdfLang, PdfVariant};
    let data = serde_json::json!({ "problem_resources": {
        "vulnerabilities": [{ "cve_id": "CVE-2026-1", "severity": "unrated", "resource": "Azure Defender for Cloud",
            "summary": "Defender for Cloud ARG securityresources에서 관측된 공식 취약점 (CVE-2026-1)" }],
        "exposure_risks": [{ "rule_id": "r-1", "severity": "high", "resource": "vm-1", "summary": "공용 IP에서 도달 가능" }],
    } });
    let doc = compose_security_report_typst_with_captures(
        &data, &serde_json::json!({}), PdfVariant::Detailed, PdfLang::En, false, "sha256:0", Vec::new());
    let korean: Vec<&str> = doc
        .typst_source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//") && l.chars().any(|c| ('가'..='힣').contains(&c)))
        .collect();
    assert!(korean.is_empty(), "{korean:?}");
}

#[test]
fn evidence_xlsx_workbook_compiles_ko_and_en() -> TestResult {
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    let payload = wef_vector_pdf::sample_report_payload("7d", "all");
    let digest = format!("sha256:{}", "a".repeat(64));
    for locale in [WorkbookLocale::Ko, WorkbookLocale::En] {
        let spec = super::part3_evidence_reports_export_xlsx::build_evidence_report_workbook_spec(&payload, locale, false, &digest);
        let bytes = fdai_xlsx_export::render_xlsx_bytes(&spec)
            .map_err(|err| err.to_string())?
            .bytes;
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(bytes.len() > 8_192, "small workbook: {} bytes", bytes.len());
    }
    Ok(())
}

/// A report export never answers with sample data: the sample mode is refused, and without a
/// database the export says that nothing was measured.
#[tokio::test]
async fn report_exports_refuse_the_sample_mode() -> TestResult {
    let app = build_router(test_state("http://127.0.0.1:1".to_string()));
    for (query, expected) in [
        ("mode=sample", StatusCode::BAD_REQUEST),
        ("mode=live", StatusCode::SERVICE_UNAVAILABLE),
        ("", StatusCode::SERVICE_UNAVAILABLE),
    ] {
        for file in ["export.pdf", "export.xlsx"] {
            let uri =
                format!("/api/v1/evidence/reports/{file}?lang=ko&window=7d&scope=all&{query}");
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
                .await?;
            assert_eq!(resp.status(), expected, "{uri}");
        }
    }
    Ok(())
}

#[test]
fn wave8_evidence_plain_korean_no_em_dash_and_nav_row_invariants() {
    // W8-081: No em-dash (U+2014) in evidence template UI text
    assert!(
        !TEMPLATE.contains('\u{2014}'),
        "Wave 8 W8-081 violation: raw em-dash (U+2014) found in evidence template"
    );

    // W8-082: Legacy jargon purged in favor of plain Korean
    for legacy in [
        "추가 전용 감사 원장",
        "감사 원장",
        "관측 사각지대",
        "조회 전용 투영",
        "실측 투영",
        "담당자 승인 대기(HIL)",
        "담당자 승인 대기 (HIL)",
        "승인 대기(HIL)",
    ] {
        assert!(
            !TEMPLATE.contains(legacy),
            "Wave 8 W8-082 violation: legacy term `{legacy}` found in evidence template"
        );
    }

    // W8-083..W8-089: Shared Wave 8 primitives wired across evidence panels
    for required in [
        "data-fdai-nav-row",
        "fdai-row-focused",
        "fdai-copy-chip",
        "data-fdai-reltime",
        "fdaiAnnounce",
        "fdai-empty-elegant",
        "evAuditActiveFilters",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "Wave 8 W8-083..089 missing required primitive `{required}` in evidence template"
        );
    }

    // Calm Slate & security invariants preserved
    assert!(
        !TEMPLATE.contains("dashed"),
        "dashed border forbidden in evidence template"
    );
    assert!(
        !TEMPLATE.contains(".innerHTML"),
        "innerHTML forbidden in evidence template"
    );
}

#[test]
fn evidence_trace_accuracy_and_plain_ko_invariants_locked() {
    // UUID correlation IDs are shortened without leaking long raw prefixes
    let uuid_ko = crate::repos::evidence::humanize_trace_corr_ko("00000000-0000-0000-0000-00000000a080");
    assert!(uuid_ko.contains("#00a080"), "got: {uuid_ko}");
    assert!(!uuid_ko.contains("00000000"), "raw UUID prefix leaked: {uuid_ko}");

    // Policy evaluation & approval gate events classify into honest lifecycle stages
    let items = vec![
        serde_json::json!({
            "seq": 10,
            "correlation_id": "00000000-0000-0000-0000-00000000a080",
            "action_kind": "control_loop.t0_evaluate",
            "actor": "fdai.pantheon.forseti",
            "mode": "shadow",
            "rule_id": "object-storage.cost-center-tag.required",
            "reason": "missing_required_tag:cost_center",
            "recorded_at": "2026-12-10T08:45:22.255Z"
        }),
        serde_json::json!({
            "seq": 11,
            "correlation_id": "00000000-0000-0000-0000-00000000a080",
            "action_kind": "measurement.control_loop.v1",
            "actor": "fdai.pantheon.forseti",
            "mode": "shadow",
            "reason": "t0_opa_eval:resources=1,open=2,compliant=5,abstained=4",
            "recorded_at": "2026-12-10T08:45:22.287Z"
        }),
    ];
    let integrity = serde_json::json!({ "status": "verified", "current_link_gap_count": 0 });
    let trace = crate::repos::evidence::build_trace_from_audit_items(&items, None, &integrity);
    let spans = trace["spans"].as_array().expect("spans array");
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0]["lifecycle_stage"], serde_json::json!("policy"));
    assert_eq!(spans[0]["decision_tier"], serde_json::json!("규칙 기반 점검"));
    assert!(
        spans[1]["epoch_ms"].as_i64().unwrap_or(0) > spans[0]["epoch_ms"].as_i64().unwrap_or(0),
        "millisecond timestamps must be preserved"
    );
    let lifecycle = trace["lifecycle_summary"].as_array().expect("lifecycle_summary");
    let policy_lc = lifecycle.iter().find(|s| s["key"] == "policy").expect("policy stage");
    assert_eq!(policy_lc["span_count"], serde_json::json!(1));
    assert_eq!(policy_lc["state"], serde_json::json!("평가 완료"));
    let audit_lc = lifecycle.iter().find(|s| s["key"] == "audit").expect("audit stage");
    assert_eq!(audit_lc["current"], serde_json::json!(false));
    assert_eq!(audit_lc["state"], serde_json::json!("검증 완료"));

    // A request that was answered no longer waits, and a later request waits again
    let approval_after = |kinds: &[&str]| {
        let items: Vec<serde_json::Value> = kinds
            .iter()
            .enumerate()
            .map(|(i, kind)| {
                serde_json::json!({
                    "seq": i, "correlation_id": "finding:1", "action_kind": kind, "actor": "fdai.pantheon.var",
                    "mode": "shadow", "recorded_at": format!("2026-12-10T08:45:{i:02}.000Z")
                })
            })
            .collect();
        let trace = crate::repos::evidence::build_trace_from_audit_items(&items, None, &integrity);
        let stages = trace["lifecycle_summary"].as_array().expect("lifecycle_summary").clone();
        let found = stages.iter().find(|s| s["key"] == "approval").expect("approval stage");
        (found["state"].as_str().unwrap_or("").to_string(), found["current"] == true)
    };
    let asked = ["agent.action_run.awaiting_approval", "hil.requested"];
    assert_eq!(approval_after(&asked), ("승인 대기".to_string(), true));
    assert_eq!(approval_after(&[&asked[..], &["hil.approved", "agent.context-index"]].concat()), ("승인 완료".to_string(), false));
    assert_eq!(approval_after(&[&asked[..], &["hil.rejected"]].concat()), ("승인 거절".to_string(), false));
    assert_eq!(approval_after(&[&asked[..], &["hil.timeout"]].concat()), ("승인 기한 지남".to_string(), false));
    assert_eq!(approval_after(&["hil.approved", "hil.requested"]), ("승인 대기".to_string(), true));

    // Trace UI must not expose raw Span JSON dumps or developer DB table labels
    assert!(
        !TEMPLATE.contains("Span JSON"),
        "raw Span JSON label forbidden in evidence trace template"
    );
    assert!(
        !TEMPLATE.contains("선택 Span Payload"),
        "raw Span Payload JSON block forbidden in evidence trace template"
    );
}
