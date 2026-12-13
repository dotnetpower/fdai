
use super::*;
use crate::build_router;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use std::path::PathBuf;
use tower::ServiceExt;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn offline_state() -> AppState {
    // Port 9 (discard) / closed local port + explicitly unconfigured DB guarantees deterministic offline fallback.
    let mut state = AppState::from_repo_root(repo_root(), "http://127.0.0.1:1".to_string());
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    state
}

async fn read_body_string(resp: Response) -> Result<String, String> {
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("failed to collect response body: {e}"))?
        .to_bytes();
    String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid utf-8 body: {e}"))
}

#[test]
fn governance_panel_manifest_has_exact_15_panels() {
    let ids = panel_ids();
    assert_eq!(ids.len(), 15);
    for required in [
        "rules",
        "trust-routing",
        "ontology",
        "scope",
        "architecture",
        "blast-radius",
        "promotion-gates",
        "change-policies",
        "workflow-builder",
        "automation-blueprints",
        "knowledge",
        "github",
        "gitlab",
        "azure-devops",
        "documents",
    ] {
        assert!(
            ids.contains(&required),
            "missing required governance panel id: {required}"
        );
    }
    assert_eq!(api_endpoints().len(), 16);
}

#[test]
fn governance_query_sanitizer_keeps_only_allowed_safe_pairs() {
    let out = build_upstream_path(
        "/rules",
        Some("origin=active&severity=critical&evil=1&search=aks&bad=foo%0a"),
        &["origin", "severity", "search"],
    );
    assert_eq!(out, "/rules?origin=active&severity=critical&search=aks");

    let blocked = build_upstream_path(
        "/rules",
        Some("search=hello world&origin=a#frag&limit=50"),
        &["search", "origin", "limit"],
    );
    assert_eq!(blocked, "/rules?limit=50");

    let ontology_root = build_upstream_path(
        "/ontology/instances/explore",
        Some("root=scope-ddcc51d93c16973d%2Fresource-group%2Frg-fdai-dev-wus3&depth=1&limit=150"),
        &["root", "depth", "limit"],
    );
    assert_eq!(
        ontology_root,
        "/ontology/instances/explore?root=scope-ddcc51d93c16973d%2Fresource-group%2Frg-fdai-dev-wus3&depth=1&limit=150"
    );

    let traversal_blocked = build_upstream_path(
        "/ontology/instances/explore",
        Some("root=..%2Fetc%2Fpasswd&origin=foo%2Fbar&depth=1"),
        &["root", "origin", "depth"],
    );
    assert_eq!(traversal_blocked, "/ontology/instances/explore?depth=1");

    // RT-GOV-03: mixed & double-encoded traversal MUST be blocked even on resource-ID keys.
    let mixed_blocked = build_upstream_path(
        "/ontology/instances/explore",
        Some("root=%2e.%2fetc&resource_id=.%2e%2fetc&target=%252e%252e%252fetc&depth=1"),
        &["root", "resource_id", "target", "depth"],
    );
    assert_eq!(mixed_blocked, "/ontology/instances/explore?depth=1");
}

#[tokio::test]
async fn governance_redteam_hardening_guards_block_csrf_traversal_and_bloat() -> Result<(), String> {
    // RT-GOV-08: None vs Some("") MUST produce distinct cache keys.
    assert_ne!(
        rules_cache_key("/rules", None),
        rules_cache_key("/rules", Some(""))
    );
    // RT-GOV-11: responder sanitizer strips control chars.
    let empty_headers = HeaderMap::new();
    assert_eq!(
        sanitize_interview_responder(&empty_headers, Some("ops\r\nadmin")),
        "opsadmin"
    );

    let app = build_router(offline_state());

    // RT-GOV-01: cross-site Origin MUST be blocked with 403 FORBIDDEN on interviews & activation.
    let csrf_iv_req = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/assessments/interviews")
        .header("content-type", "application/json")
        .header("origin", "https://evil.example")
        .body(Body::from(r#"{"assessment_key":"casa","control_id":"CASA-01","note":"x"}"#))
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(csrf_iv_resp) = app.clone().oneshot(csrf_iv_req).await;
    assert_eq!(csrf_iv_resp.status(), StatusCode::FORBIDDEN);

    let csrf_act_req = Request::builder()
        .method("PATCH")
        .uri("/api/v4/governance/rules/RULE-COST-011/activation")
        .header("content-type", "application/json")
        .header("sec-fetch-site", "cross-site")
        .body(Body::from(r#"{"enabled":false,"severity":"medium"}"#))
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(csrf_act_resp) = app.clone().oneshot(csrf_act_req).await;
    assert_eq!(csrf_act_resp.status(), StatusCode::FORBIDDEN);

    // GOV-RT-01: unauthenticated POST to assessments/interviews MUST return 401 UNAUTHORIZED.
    let unauth_iv_req = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/assessments/interviews")
        .header("content-type", "application/json")
        .header("origin", "http://127.0.0.1:5290")
        .body(Body::from(r#"{"assessment_key":"casa","control_id":"CASA-01","note":"x"}"#))
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(unauth_iv_resp) = app.clone().oneshot(unauth_iv_req).await;
    assert_eq!(unauth_iv_resp.status(), StatusCode::UNAUTHORIZED);

    // RT-GOV-06: spoofed/unknown control_id MUST be rejected with 400 BAD_REQUEST.
    let bad_cid_req = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/assessments/interviews")
        .header("content-type", "application/json")
        .header("origin", "http://127.0.0.1:5290")
        .header("authorization", "Bearer test-op-jwt")
        .body(Body::from(r#"{"assessment_key":"casa","control_id":"SPOOFED-BLOAT-9999","note":"x"}"#))
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(bad_cid_resp) = app.clone().oneshot(bad_cid_req).await;
    assert_eq!(bad_cid_resp.status(), StatusCode::BAD_REQUEST);

    // RT-GOV-10: offline official assessment MUST NOT claim postgres-direct / measured.
    let offline_fw_req = Request::builder()
        .uri("/api/v4/governance/frameworks?framework=casa")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(offline_fw_resp) = app.oneshot(offline_fw_req).await;
    assert_eq!(offline_fw_resp.status(), StatusCode::OK);
    let offline_fw_body = read_body_string(offline_fw_resp).await?;
    let offline_fw_json: Value = serde_json::from_str(&offline_fw_body)
        .map_err(|e| format!("json parse error: {e}"))?;
    assert_eq!(offline_fw_json["source"], "official-catalog-offline");
    assert_eq!(offline_fw_json["measurement_state"], "not-measured");
    Ok(())
}

#[tokio::test]
async fn governance_page_renders_all_13_panels_and_svg_canvas_assets() -> Result<(), String> {
    let app = build_router(offline_state());
    let req = Request::builder()
        .uri("/governance")
        .body(Body::empty())
        .map_err(|e| format!("request build error: {e}"))?;
    let Ok(resp) = app.oneshot(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let html = read_body_string(resp).await?;

    for panel in panel_ids() {
        let marker = format!("data-panel-id=\"{panel}\"");
        assert!(html.contains(&marker), "missing panel marker: {marker}");
    }
    assert!(html.contains("id=\"fdaiOntologyKgCanvas\""));
    assert!(html.contains("/azure-icons/kubernetes-services.svg"));
    assert!(html.contains("window.__FDAI_V4_BOOTSTRAP__"));
    assert!(!html.contains("mockup-governance.html"));
    Ok(())
}

#[tokio::test]
async fn governance_all_13_api_endpoints_return_200_not_measured_when_offline(
) -> Result<(), String> {
    let app = build_router(offline_state());
    for endpoint in api_endpoints() {
        let req = Request::builder()
            .uri(*endpoint)
            .body(Body::empty())
            .map_err(|e| format!("request build error for {endpoint}: {e}"))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "expected 200 OK for {endpoint}"
        );
        let body = read_body_string(resp).await?;
        let parsed: Value = serde_json::from_str(&body)
            .map_err(|e| format!("invalid JSON for {endpoint}: {e}"))?;
        assert_eq!(
            parsed.get("domain").and_then(Value::as_str),
            Some("governance"),
            "wrong domain for {endpoint}"
        );
        if endpoint.starts_with("/api/v4/governance/security/") {
            assert_eq!(
                parsed.pointer("/data/db_measurement_status").and_then(Value::as_str),
                Some("not-measured"),
                "security endpoint must mark DB as not-measured when offline: {endpoint}"
            );
            continue;
        }
        assert_eq!(
            parsed.get("measurement_state").and_then(Value::as_str),
            Some("not-measured"),
            "expected not-measured when upstream offline for {endpoint}"
        );
        assert_eq!(
            parsed.get("execution_authority").and_then(Value::as_bool),
            Some(false),
            "execution_authority must be false for {endpoint}"
        );
        assert!(
            parsed.get("data").map(Value::is_null).unwrap_or(false),
            "data must be null when not-measured for {endpoint}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn governance_endpoints_proxy_measured_upstream_payloads() -> Result<(), String> {
    let mock_upstream = Router::new()
        .route(
            "/rules",
            get(|| async {
                Json(json!({
                    "total": 2418,
                    "filtered_total": 52,
                    "rules": [{"id": "RULE-SRE-014"}]
                }))
            }),
        )
        .route(
            "/rules/findings-summary",
            get(|| async { Json(json!({ "evaluated": true, "counts": { "RULE-SRE-014": 18 } })) }),
        )
        .route(
            "/ontology/instances/states",
            get(|| async { Json(json!({ "total_count": 2213, "resources": [] })) }),
        )
        .route(
            "/ontology/graph",
            get(|| async { Json(json!({ "node_count": 40, "edge_count": 68 })) }),
        )
        .route(
            "/ontology/instances",
            get(|| async { Json(json!({ "resources": [{"id": "prod-aks-02"}] })) }),
        )
        .route(
            "/inventory/graph",
            get(|| async { Json(json!({ "subscriptions": 2, "vnets": 2 })) }),
        )
        .route(
            "/blast-radius",
            get(|| async { Json(json!({ "target": "pg-orders-kr", "hop_1": 4 })) }),
        )
        .route(
            "/promotion-gates",
            get(|| async { Json(json!({ "ready": 1, "blocked": 1, "recall": 1 })) }),
        )
        .route(
            "/views/workflow-apps",
            get(|| async { Json(json!({ "items": [{"name": "draft-pg-pool-advisory"}] })) }),
        )
        .route(
            "/ingestion/cloud-knowledge",
            get(|| async { Json(json!({ "available": true, "sources": [] })) }),
        )
        .route(
            "/knowledge/github/sources",
            get(|| async { Json(json!({ "count": 14, "items": [] })) }),
        )
        .route(
            "/documents",
            get(|| async { Json(json!({ "total": 52, "items": [] })) }),
        )
        .route(
            "/trust-routing",
            get(|| async { Json(json!({ "t0_pct": 78.4, "t1_pct": 16.8, "t2_pct": 4.8 })) }),
        )
        .route(
            "/scope",
            get(|| async { Json(json!({ "monitoring_count": 5, "action_count": 2 })) }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind mock upstream failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let state = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
    let app = build_router(state);

    for endpoint in api_endpoints() {
        let req = Request::builder()
            .uri(*endpoint)
            .body(Body::empty())
            .map_err(|e| format!("request build error for {endpoint}: {e}"))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_body_string(resp).await?;
        let parsed: Value = serde_json::from_str(&body)
            .map_err(|e| format!("invalid JSON for {endpoint}: {e}"))?;
        assert_eq!(
            parsed.get("measurement_state").and_then(Value::as_str),
            Some("measured"),
            "expected measured state for {endpoint}, got {parsed}"
        );
        if !endpoint.starts_with("/api/v4/governance/security/") {
            assert_eq!(
                parsed.get("source").and_then(Value::as_str),
                Some("operator-service"),
                "expected operator-service source for {endpoint}"
            );
        }
        assert!(
            !parsed.get("data").map(Value::is_null).unwrap_or(true),
            "expected non-null data for {endpoint}"
        );
    }

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn governance_partial_summary_and_fallback_and_auth_errors() -> Result<(), String> {
    // 1. Query sanitizer blocks percent-encoded CRLF, NUL, path traversal, and oversize queries.
    let crlf_blocked = build_upstream_path(
        "/rules",
        Some("search=ok%0d%0aX-Inject:1&origin=..%2fetc&severity=high&mode=foo%00bar&source=WARA"),
        &["search", "origin", "severity", "mode", "source"],
    );
    assert_eq!(crlf_blocked, "/rules?severity=high&source=WARA");

    let huge_query = "origin=active&".repeat(300);
    assert_eq!(
        build_upstream_path("/rules", Some(&huge_query), &["origin"]),
        "/rules"
    );

    let too_many = (0..25)
        .map(|i| format!("search=v{i}"))
        .collect::<Vec<_>>()
        .join("&");
    let capped = sanitize_query_string(Some(&too_many), &["search"]);
    assert_eq!(capped.split('&').count(), MAX_QUERY_PAIRS);

    // 2. Authorization header validation rejects oversize values.
    let mut bad_headers = HeaderMap::new();
    let oversized = "Bearer ".to_string() + &"a".repeat(MAX_AUTH_HEADER_BYTES + 10);
    if let Ok(val) = axum::http::HeaderValue::from_str(&oversized) {
        bad_headers.insert(header::AUTHORIZATION, val);
    }
    assert!(extract_auth(&bad_headers).is_none());

    // 3. Mock upstream simulating partial availability, 2nd-stage fallbacks, 401 and 503.
    let mock_upstream = Router::new()
        .route("/rules", get(|| async { Json(json!({ "total": 52 })) }))
        .route(
            "/rules/findings-summary",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        )
        .route(
            "/ontology/instances",
            get(|| async { StatusCode::NOT_FOUND }),
        )
        .route(
            "/ontology/instances/states",
            get(|| async { Json(json!({ "total_count": 12, "resources": [] })) }),
        )
        .route(
            "/inventory/graph",
            get(|| async { StatusCode::NOT_FOUND }),
        )
        .route("/scope", get(|| async { StatusCode::UNAUTHORIZED }))
        .route(
            "/ingestion/cloud-knowledge",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        )
        .route(
            "/knowledge/github/sources",
            get(|| async { Json(json!({ "count": 14, "items": [] })) }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind mock upstream failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let state = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
    let app = build_router(state);

    // 3a. Summary returns partial (rules + instances_states ok, findings 503) with security headers.
    let req = Request::builder()
        .uri("/api/v4/governance/summary")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp) = app.clone().oneshot(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        resp.headers()
            .get(header::VARY)
            .and_then(|v| v.to_str().ok()),
        Some("Authorization")
    );
    let summary: Value = serde_json::from_str(&read_body_string(resp).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        summary.get("measurement_state").and_then(Value::as_str),
        Some("partial")
    );

    // 3b. Ontology instances falls back from /ontology/instances (404) -> /ontology/instances/states (200).
    let req_inst = Request::builder()
        .uri("/api/v4/governance/ontology/instances")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_inst) = app.clone().oneshot(req_inst).await;
    let inst: Value = serde_json::from_str(&read_body_string(resp_inst).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        inst.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        inst.get("endpoint").and_then(Value::as_str),
        Some("/ontology/instances/states")
    );

    // 3c. Scope returns not-measured with 401 auth reason.
    let req_scope = Request::builder()
        .uri("/api/v4/governance/scope")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_scope) = app.clone().oneshot(req_scope).await;
    let scope: Value = serde_json::from_str(&read_body_string(resp_scope).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        scope.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    assert_eq!(
        scope.get("upstream_status").and_then(Value::as_u64),
        Some(401)
    );

    // 3d. Knowledge returns partial (github ok, cloud-knowledge 503).
    let req_know = Request::builder()
        .uri("/api/v4/governance/knowledge")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_know) = app.clone().oneshot(req_know).await;
    let know: Value = serde_json::from_str(&read_body_string(resp_know).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        know.get("measurement_state").and_then(Value::as_str),
        Some("partial")
    );

    // 3e. Unregistered path returns 404.
    let req_404 = Request::builder()
        .uri("/api/v4/governance/does-not-exist")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_404) = app.clone().oneshot(req_404).await;
    assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn governance_rule_activation_enforces_mandatory_critical_high_and_toggles_medium(
) -> Result<(), String> {
    // 1. Offline: Critical / High deactivation MUST be blocked immediately with 400.
    let offline_app = build_router(offline_state());
    for (rule_id, sev) in [
        ("RULE-SRE-014", "critical"),
        ("RULE-SEC-041", "High"),
        ("RULE-SRE-022", "긴급"),
        ("RULE-SRE-031", "높음"),
    ] {
        let req = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v4/governance/rules/{rule_id}/activation"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "enabled": false, "severity": sev }).to_string(),
            ))
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp) = offline_app.clone().oneshot(req).await;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "expected 400 for mandatory severity {sev}"
        );
        let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_str),
            Some("mandatory_severity_locked")
        );
    }

    // 2. Offline Medium toggle returns honest not-measured with persisted=false.
    let req_off = Request::builder()
        .method("PATCH")
        .uri("/api/v4/governance/rules/RULE-COST-011/activation")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "enabled": false, "severity": "medium" }).to_string(),
        ))
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_off) = offline_app.clone().oneshot(req_off).await;
    assert_eq!(resp_off.status(), StatusCode::OK);
    let off_json: Value = serde_json::from_str(&read_body_string(resp_off).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        off_json.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    assert_eq!(
        off_json.get("persisted").and_then(Value::as_bool),
        Some(false)
    );

    // 3. Connected mock upstream proxies Medium toggle & enforce-mandatory cleanly.
    let mock_upstream = Router::new()
        .route(
            "/rules/{rule_id}/activation",
            patch(
                |AxumPath(rid): AxumPath<String>, Json(b): Json<Value>| async move {
                    Json(json!({
                        "status": "applied",
                        "persisted": true,
                        "pg_persisted": true,
                        "activation": {
                            "rule_id": rid,
                            "enabled": b.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                            "mandatory_active": false
                        }
                    }))
                },
            ),
        )
        .route(
            "/rules/activation/enforce-mandatory",
            post(|| async {
                Json(json!({
                    "status": "applied",
                    "mandatory_rule_count": 12,
                    "enforced_count": 3,
                    "pg_persisted": true
                }))
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let live_app = build_router(AppState::from_repo_root(
        repo_root(),
        format!("http://{addr}"),
    ));

    let req_toggle = Request::builder()
        .method("PATCH")
        .uri("/api/v4/governance/rules/RULE-COST-011/activation")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "enabled": true, "severity": "medium", "mode": "Enforce" }).to_string(),
        ))
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_toggle) = live_app.clone().oneshot(req_toggle).await;
    assert_eq!(resp_toggle.status(), StatusCode::OK);
    let toggle_json: Value = serde_json::from_str(&read_body_string(resp_toggle).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        toggle_json.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        toggle_json.get("pg_persisted").and_then(Value::as_bool),
        Some(true)
    );

    let req_enforce = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/enforce-mandatory")
        .header(header::AUTHORIZATION, "Bearer test-operator-token")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_enforce) = live_app.clone().oneshot(req_enforce).await;
    assert_eq!(resp_enforce.status(), StatusCode::OK);
    let enforce_json: Value = serde_json::from_str(&read_body_string(resp_enforce).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        enforce_json.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );

    server_handle.abort();
    Ok(())
}

#[test]
fn governance_query_param_decoder_and_mandatory_severity_guards() {
    let params = parse_query_params(Some(
        "search=prod%2Faks%20cluster&limit=50&offset=10&bad=a%0Ab",
    ));
    assert_eq!(
        params.get("search").map(String::as_str),
        Some("prod/aks cluster")
    );
    assert_eq!(query_usize(&params, "limit"), Some(50));
    assert_eq!(query_usize(&params, "offset"), Some(10));

    // UTF-8 percent-encoded Korean search decoding ("영역 중복")
    let ko_params = parse_query_params(Some(
        "search=%EC%98%81%EC%97%AD%20%EC%A4%91%EB%B3%B5&framework=wara",
    ));
    assert_eq!(ko_params.get("search").map(String::as_str), Some("영역 중복"));
    assert_eq!(ko_params.get("framework").map(String::as_str), Some("wara"));

    for sev in ["critical", "HIGH", "sev1", "Sev2", "P0", "p1", "긴급", "높음"] {
        assert!(
            gov_repo::is_mandatory_rule_severity(sev),
            "expected mandatory severity for {sev}"
        );
    }
    for sev in ["medium", "low", "info", "보통", "낮음", ""] {
        assert!(
            !gov_repo::is_mandatory_rule_severity(sev),
            "expected non-mandatory severity for {sev}"
        );
    }
}

#[tokio::test]
async fn governance_repo_update_rule_activation_blocks_mandatory_severity() {
    let db = crate::db::DbHandle::from_dsn_opt(None, false);
    let res = gov_repo::update_rule_activation(
        &db,
        "RULE-CRIT-001",
        false,
        "critical",
        "tester",
        "attempt disable",
        "idem-test-1",
    )
    .await;
    assert!(res.is_err());
    if let Err((status, body)) = res {
        assert_eq!(status, 409);
        assert_eq!(
            body.get("mandatory_active").and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.get("can_deactivate").and_then(Value::as_bool),
            Some(false)
        );
    }
}

#[tokio::test]
async fn governance_frameworks_endpoint_returns_not_measured_offline_and_proxies_upstream(
) -> Result<(), String> {
    let offline_app = build_router(offline_state());
    let req = Request::builder()
        .uri("/api/v4/governance/frameworks?framework=mcsb&limit=50")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp) = offline_app.oneshot(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    assert!(parsed.get("data").map(Value::is_null).unwrap_or(false));

    let mock_upstream = Router::new().route(
        "/frameworks",
        get(|| async {
            Json(json!({
                "counts": { "mcsb": 86, "caf": 15, "wara": 456, "waf": 59, "msrc": 0 },
                "controls": [{ "control_id": "AM-1", "title": "Track asset inventory" }]
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let mut st = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
    st.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let live_app = build_router(st);
    let req_live = Request::builder()
        .uri("/api/v4/governance/frameworks?framework=mcsb")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp_live) = live_app.oneshot(req_live).await;
    assert_eq!(resp_live.status(), StatusCode::OK);
    let live_json: Value = serde_json::from_str(&read_body_string(resp_live).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        live_json.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        live_json
            .get("data")
            .and_then(|d| d.get("counts"))
            .and_then(|c| c.get("mcsb"))
            .and_then(Value::as_u64),
        Some(86)
    );

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn governance_ontology_instances_states_and_display_name_normalization() -> Result<(), String>
{
    // 1. Offline states endpoint returns 200 not-measured (never 404).
    let offline_app = build_router(offline_state());
    let req = Request::builder()
        .uri("/api/v4/governance/ontology/instances/states")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp) = offline_app.oneshot(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );

    // 2. Nameless ontology_resource display_name normalization eliminates raw hash IDs.
    let bv = gov_repo::resolve_ontology_display_name(
        "benchmark-validation:0122ce51c2f286fd234c4224713c0a56",
        "BenchmarkValidation",
        &json!({ "benchmark_id": "sregym", "mechanism_id": "kubernetes_quota_revert_authority" }),
    );
    assert_eq!(bv, "sregym · kubernetes quota revert authority");

    let prop = gov_repo::resolve_ontology_display_name(
        "property.cache.zones",
        "Property",
        &json!({ "semantic_id": "resilience.availability.zones" }),
    );
    assert_eq!(prop, "cache.zones (resilience.availability.zones)");

    let rt = gov_repo::resolve_ontology_display_name(
        "action-group",
        "ResourceType",
        &json!({ "provider_type": "Microsoft.Insights/actionGroups" }),
    );
    assert_eq!(rt, "action group");

    let rc = gov_repo::resolve_ontology_display_name(
        "review-cf98713f993541d8a5e4db1b948761a9",
        "ReviewCase",
        &json!({ "status": "open" }),
    );
    assert_eq!(rc, "검토 케이스 · cf98713f (open)");
    assert_eq!(gov_repo::ontology_type_label_ko("BenchmarkValidation"), "벤치마크 검증");
    assert_eq!(gov_repo::ontology_type_label_ko("Resource"), "클라우드 리소스");
    Ok(())
}

#[tokio::test]
async fn governance_architecture_forwards_scope_and_returns_dynamic_graph_schema(
) -> Result<(), String> {
    let mock_upstream = Router::new().route(
        "/inventory/graph",
        get(|RawQuery(q): RawQuery| async move {
            Json(json!({
                "active_scope": q.unwrap_or_default(),
                "views": [{ "id": "all", "label": "전체 실측 스코프", "count": 808 }],
                "containers": [{ "id": "rg:demo", "kind": "resource_group", "name": "demo", "subtitle": "westus3", "parent_id": null, "resource_count": 2 }],
                "nodes": [
                    { "id": "n1", "name": "vnet-1", "display_name": "vnet-1", "resource_type": "network.vnet", "container_id": "rg:demo", "status": "observed" },
                    { "id": "n2", "name": "pe-1", "display_name": "pe-1", "resource_type": "network.private-endpoint", "container_id": "rg:demo", "status": "observed" }
                ],
                "edges": [
                    { "id": "e1", "source": "n2", "target": "n1", "link_type": "attached_to", "category": "pe" }
                ],
                "summary": {
                    "vnet_count": 1,
                    "subnet_count": 0,
                    "private_endpoint_count": 1,
                    "nsg_count": 0,
                    "firewall_count": 0,
                    "peering_count": 0,
                    "route_count": 0,
                    "total_resources": 2,
                    "total_links": 1
                }
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let mut st = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
    st.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let app = build_router(st);

    let req = Request::builder()
        .uri("/api/v4/governance/architecture?scope=rg:demo")
        .body(Body::empty())
        .map_err(|e| format!("req error: {e}"))?;
    let Ok(resp) = app.oneshot(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    let data = parsed.get("data").ok_or("missing data")?;
    assert!(data.get("views").and_then(Value::as_array).is_some());
    assert!(data.get("containers").and_then(Value::as_array).is_some());
    assert_eq!(
        data.get("nodes").and_then(Value::as_array).map(Vec::len),
        Some(2)
    );
    assert_eq!(
        data.get("edges").and_then(Value::as_array).map(Vec::len),
        Some(1)
    );
    assert_eq!(
        data.get("summary")
            .and_then(|s| s.get("private_endpoint_count"))
            .and_then(Value::as_u64),
        Some(1)
    );
    server_handle.abort();
    Ok(())
}

#[test]
fn governance_producer_humanizes_uuids_and_resource_types() {
    assert!(gov_repo::is_uuid_like(
        "4c5696bc-c315-164d-f627-ce5ed0aad5a0"
    ));
    assert!(!gov_repo::is_uuid_like("rg-fdai-dev-wus3"));

    let rbac_props = json!({
        "name": "4c5696bc-c315-164d-f627-ce5ed0aad5a0",
        "resource_type": "authorization.role-assignment"
    });
    let rbac_name = gov_repo::resolve_ontology_display_name(
        "scope-demo/resource-group/rg-demo/providers/microsoft.authorization/roleassignments/4c5696bc-c315-164d-f627-ce5ed0aad5a0",
        "Resource",
        &rbac_props,
    );
    assert!(
        rbac_name.contains("RBAC 역할 할당") && !rbac_name.contains("ce5ed0aad5a0"),
        "bare UUID must be humanized: got {rbac_name}"
    );

    let rg_type_props = json!({ "provider_type": "Microsoft.Resources/resourceGroups" });
    let rg_type_name =
        gov_repo::resolve_ontology_display_name("resource-group", "ResourceType", &rg_type_props);
    assert_eq!(rg_type_name, "리소스 그룹");

    assert_eq!(
        gov_repo::resource_type_label_ko("authorization.role-assignment"),
        "RBAC 역할 할당"
    );
    assert_eq!(
        gov_repo::resource_type_label_ko("anomaly-alert-rule"),
        "이상 탐지 알림 규칙"
    );
    assert_eq!(
        gov_repo::resource_type_label_ko("api-gateway"),
        "API 게이트웨이"
    );
    assert_eq!(
        gov_repo::resource_type_label_ko("compute.vm-scale-set"),
        "가상 머신 확장 집합 (VMSS)"
    );
    assert_eq!(
        gov_repo::humanize_trust_domain_ko("interface"),
        "네트워크 인터페이스 (NIC)"
    );
    assert_eq!(
        gov_repo::collection_label_ko("sre-runbooks"),
        "SRE 운영 런북"
    );
    assert_eq!(
        gov_repo::collection_label_ko("arch-guides"),
        "아키텍처 기준서"
    );
    assert_eq!(
        gov_repo::humanize_governance_doc_title_ko(
            "Require zone-redundant cache",
            "cache.zone-redundant",
            "cache"
        ),
        "캐시 서비스 (Redis) 가용 영역 중복 구성 필수"
    );
}

#[tokio::test]
async fn governance_knowledge_provider_routes_validate_and_fail_closed_offline(
) -> Result<(), String> {
    let app = build_router(offline_state());
    for provider in ["github", "gitlab", "azure-devops"] {
        let req = Request::builder()
            .uri(format!("/api/v4/governance/knowledge/{provider}"))
            .body(Body::empty())
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed.get("measurement_state").and_then(Value::as_str),
            Some("not-measured")
        );
    }

    let bad_req = Request::builder()
        .uri("/api/v4/governance/knowledge/unsupported-provider")
        .body(Body::empty())
        .map_err(|e| format!("bad req build error: {e}"))?;
    let Ok(bad_resp) = app.oneshot(bad_req).await;
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn governance_template_enforces_humanized_title_zero_dead_links_and_deeplink_hooks(
) -> Result<(), String> {
    let app = build_router(offline_state());
    let req = Request::builder()
        .uri("/governance")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp) = app.oneshot(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let html = read_body_string(resp).await?;

    assert!(html.contains("<title>FDAI 운영 콘솔 · 거버넌스</title>"));
    assert!(!html.contains("href=\"#\""));
    assert!(!html.contains("Shared Design System"));
    assert!(!html.contains("소속 리소스 그룹"));
    assert!(html.contains("window.fdaiV4Humanize"));
    assert!(html.contains("window.fdaiV4Selection"));
    assert!(html.contains("window.fdaiV4Shimmer"));
    assert!(html.contains("data-resource-id"));
    assert!(html.contains("node-hit-area"));
    // Round 2 UI/UX & XSS-hardening invariants
    assert!(!html.contains("renderLineageStageSvg"), "dead renderLineageStageSvg must be removed");
    assert!(!html.contains("\"font-size\": \"11.5\""), "sub-12px SVG font-size must be 0");
    assert!(!html.contains("font-size: 11.5px"), "sub-12px CSS font-size must be 0");
    assert!(!html.contains(".innerHTML ="), "dynamic innerHTML assignments must be 0");
    assert!(html.contains("cs-connector-empty"), "external connectors must use shared .cs-connector-empty");
    assert!(html.contains("data-float-scrim=\"none\""), "graph panels must enable non-blocking floating inspector");
    assert!(html.contains("cs-status-inline"), "tables must use low-noise .cs-status-inline");
    assert!(html.contains("cs-active-filters"), "filtered tables must provide .cs-active-filters bar");
    assert!(html.contains("data-sortable"), "key tables must enable click-to-sort");
    // Wave 1 (R001-R010) anti-overlap, tooltip, typography & alignment invariants
    assert!(html.contains("data-onto-hide-tree"), "ontology schema/semantic tabs must collapse left tree track cleanly");
    assert!(html.contains("details.lin-acc-group:not([open]) > .lin-acc-body"), "closed lineage accordions must hide body cleanly");
    assert!(html.contains("placedEdgeBoxes"), "architecture SVG must guard edge labels against overlaps");
    assert!(html.contains("resolveLabelY"), "ontology 3-zone SVG must separate edge labels vertically");
    assert!(html.contains("VNet 피어링"), "peered_with links must be humanized to Korean");
    assert!(html.contains("font-variant-numeric: tabular-nums"), "numeric cells must enforce tabular-nums");
    assert!(html.contains("word-break: keep-all"), "Korean headings/descriptions must use word-break: keep-all");
    // Wave 2 (R011-R020) cognitive load diet, grouped filters, flattening & 3-second verdict invariants
    assert!(html.contains("gov-filter-popover"), "secondary graph/workflow filters must be grouped in popovers");
    assert!(html.contains("govPromoVerdictBar"), "promotion-gates must provide a 3-second verdict strip");
    assert!(html.contains("govFwPager"), "framework controls matrix must paginate large lists");
    assert!(html.contains("scopeTablePager"), "scope table must paginate large resource group lists");
    assert!(html.contains("RULES_PAGE_SIZE = 20"), "rules default page size must stay concise at 20");
    assert!(html.contains("cs-disclosure cs-subpanel"), "rules rail glossary must be flattened into collapsible subpanel");
    // Wave 3 (R021-R030) P0 popover overlap fix & human-centered Korean terminology invariants
    assert!(html.contains("details.gov-filter-popover:not([open]) > .gov-filter-popover-menu"), "closed filter popovers must hide menu cleanly to prevent overlap");
    assert!(html.contains("권한 실행 역량"), "AuthorizationCapability must be humanized to Korean");
    assert!(html.contains("아키텍처 제약 조건"), "ArchitectureConstraint must be humanized to Korean");
    assert!(html.contains("관측 허용 (읽기)"), "scope monitoring column must use plain Korean");
    assert!(html.contains("조치 허용 (변경)"), "scope action column must use plain Korean");
    assert!(html.contains("function hShortSub"), "long subscription/UUID IDs must use hShortSub formatter");
    assert!(html.contains("지식 검색 원칙"), "Retrieval Contract must be humanized to Korean");
    // Wave 4 (R031-R040) performance: debounce, AbortController, delegation, lazy ontology tabs, passive/rAF, hidden pause
    assert!(html.contains("function govDebounce"), "search inputs must share unified 220ms govDebounce");
    assert!(html.contains("function govFetchAbortable"), "panel & explore fetches must cancel superseded requests via AbortController");
    assert!(html.contains("function bindDelegatedTableRowClicks"), "table rows must use delegated event listeners");
    assert!(html.contains("async function ensureOntologyTabHydrated"), "inactive ontology tabs must hydrate lazily");
    assert!(html.contains("lastOnto3ZoneSig"), "ontology 3-zone SVG must cache render signature");
    assert!(html.contains("lastOntoKgSig"), "ontology KG SVG must cache render signature");
    assert!(html.contains("document.hidden"), "SSE pulse & WebGL render must pause in background tabs");
    assert!(html.contains("passive: true"), "non-zoom canvas pointer listeners must be passive");
    // Wave 5 (R041-R050) interaction completeness: CSV export, copy feedback, undo, 2-step recall, keyboard nav, seq guards
    assert!(html.contains("data-gov-export-table"), "key governance tables must provide CSV export buttons");
    assert!(html.contains("inFlightRuleToggles"), "rule toggle must guard against concurrent double clicks");
    assert!(html.contains("promoRecallArmKey"), "promotion recall must require 2-step safety confirmation");
    assert!(html.contains("ontoExploreSeq"), "ontology explore must guard against async race conditions");
    assert!(html.contains("govPanelProbeSeq"), "panel probe must guard against async race conditions");
    assert!(html.contains("wireWave5GovernanceInteractions"), "Wave 5 keyboard/CSV/copy/popover controller must be present");
    // Wave 6 (R051-R060) inspector safety, 5-block links, deep-link copy, chat context, sub sync, sticky & popstate
    assert!(html.contains("function setGovInspectorContentSafe"), "safe inline inspector wrapper must delegate to fdaiSetInlineInspectorContent");
    assert!(html.contains("function syncGovernanceChatContext"), "AI chat buttons must receive selected governance item context");
    assert!(html.contains("data-gov-copy-deeplink"), "inspectors must provide 1-click deep-link copy buttons");
    assert!(html.contains("wireWave6GovernanceJourneys"), "Wave 6 cross-journey & focus return controller must be wired");
    assert!(html.contains("position: sticky"), "2-column split inspectors must track scroll cleanly");
    // Wave 7 (R061-R070) visualization polish: unmeasured tracks, KG arrows/dimming, empty-zone cards, 3-way sync, preserveAspectRatio
    assert!(html.contains("cs-track-unmeasured"), "0-event ratio/progress bars must use .cs-track-unmeasured");
    assert!(html.contains("kg-arr-live"), "knowledge graph highlighted edges must render directional arrowheads");
    assert!(html.contains("onto-empty-zone"), "0-link ontology zones must render calm rounded placeholder cards");
    assert!(html.contains("preserveAspectRatio"), "key SVG canvases must preserve crisp aspect ratio");
    assert!(html.contains("data-wf-stage"), "workflow DAG nodes must synchronize 3-way with left tree & inspector");
    // Wave 8 (R071-R080) empty states, unmeasured honesty, aria-busy loading, error/stale recovery & Live/Sample volatile reset
    assert!(html.contains("gov-inline-notice"), "API errors/degraded/stale states must render calm inline recovery banner");
    assert!(html.contains("function mkFilterEmptyTd"), "0-match filtered tables must provide 1-click filter reset CTA");
    assert!(html.contains("function resetGovernanceVolatileState"), "Live/Sample transitions must wipe 5-tab caches & center stacks");
    assert!(html.contains("function checkGovSnapshotFreshness"), "stale snapshots must warn with manual refresh CTA");
    assert!(html.contains("data-gov-retry-panel"), "disconnected connectors must offer 1-click re-check CTA");
    // Wave 9 (R081-R090) responsive 1440/1280/993, dark theme token sync, WCAG focus/aria, reduced motion & print
    assert!(html.contains(":root[data-theme=\"dark\"]"), "governance template must style dark theme tokens explicitly");
    assert!(html.contains("function getGovCanvasThemePalette"), "canvas cards must read live CSS tokens for light/dark sync");
    assert!(html.contains("function govPrefersReducedMotion"), "WebGL/canvas animations must respect reduced motion");
    assert!(html.contains("@media (prefers-reduced-motion: reduce)"), "CSS must honor prefers-reduced-motion");
    assert!(html.contains("@media print"), "governance report views must provide clean print styles");
    // Wave 10 (R091-R100) zero-defect lock: XSS sinks, broken links, authority boundary, SSE watchdog & reduced-motion shimmer
    assert!(!html.contains(".outerHTML ="), "governance template must never assign outerHTML");
    assert!(!html.contains("insertAdjacentHTML("), "governance template must never invoke insertAdjacentHTML");
    assert!(!html.contains("document.write("), "governance template must never invoke document.write");
    assert!(!html.contains("href=\"javascript:"), "governance template must never emit javascript: hrefs");
    assert!(!html.contains("href=\"#\""), "governance template must never leave broken href=\"#\" placeholders");
    assert!(!html.contains("console.log("), "governance template must not ship debug console.log calls");
    assert!(html.contains("실행 권한을 부여하지 않습니다"), "ontology meaning-only authority boundary notice must stay intact");
    assert!(html.contains("mandatory_active"), "Critical/High mandatory rule lock must stay intact");
    assert!(html.contains("function startGovSseWatchdog"), "SSE delay watchdog must be wired for honest sync staleness");
    assert!(html.contains("govPulseReceivedAt"), "SSE pulse receipt timestamp must track staleness cleanly");
    assert!(html.contains("getLineageStableCardSet"), "lineage cards must use pan-invariant world-space stable layout across L1/L2/L3");
    assert!(html.contains("linCardDims"), "lineage L1/L2/L3 nodes must share unified ontology card geometry");
    assert!(html.contains("function isGovEnglishLocale"), "governance frameworks must respect ko/en user locale preference");
    assert!(html.contains("rationale_ko"), "governance frameworks must consume Korean rationale_ko in Korean locale");
    assert!(html.contains("purpose_ko"), "security analysis components must consume Korean purpose_ko in Korean locale");
    Ok(())
}

#[tokio::test]
async fn governance_security_cves_and_unknown_vulns_expose_msrc_catalog_and_10_lenses(
) -> Result<(), String> {
    let msrc = gov_repo::load_msrc_csaf_catalog_cached();
    assert!(
        msrc.cves.len() >= 9000,
        "expected >=9000 MSRC CSAF CVEs, got {}",
        msrc.cves.len()
    );
    assert!(msrc.exploited_count >= 100);
    assert!(msrc.publicly_disclosed_count >= 150);
    assert!(msrc.product_mapping_count >= 1800);

    let cs = gov_repo::load_code_security_governance_cached();
    assert_eq!(cs.lenses.len(), 10, "expected 10 off-path LLM lenses");
    assert!(cs.lenses.iter().any(|l| l.id == "memory-safety"));
    assert!(cs.lenses.iter().any(|l| l.id == "missing-authorization"));
    assert!(cs.lens_quorum >= 2);
    assert!(cs.analysis_components.len() >= 6);
    assert!(cs.policy_docs.len() >= 4);

    let app = build_router(offline_state());

    let req_cves = Request::builder()
        .uri("/api/v4/governance/security/cves?exploit=exploited&limit=15")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp_cves) = app.clone().oneshot(req_cves).await;
    assert_eq!(resp_cves.status(), StatusCode::OK);
    let parsed_cves: Value = serde_json::from_str(&read_body_string(resp_cves).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed_cves.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    let cve_arr = parsed_cves
        .pointer("/data/cves")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing cves array".to_string())?;
    assert!(!cve_arr.is_empty() && cve_arr.len() <= 15);
    assert!(cve_arr
        .iter()
        .all(|c| c.get("exploit_status").and_then(Value::as_str) == Some("exploited")));
    assert!(cve_arr.iter().all(|c| {
        let t = c.get("title_ko").and_then(Value::as_str).unwrap_or("").trim();
        !t.is_empty() && !t.to_ascii_uppercase().starts_with("CVE-")
    }));

    let req_unk = Request::builder()
        .uri("/api/v4/governance/security/unknown-vulns")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp_unk) = app.clone().oneshot(req_unk).await;
    assert_eq!(resp_unk.status(), StatusCode::OK);
    let parsed_unk: Value = serde_json::from_str(&read_body_string(resp_unk).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed_unk
            .pointer("/data/constitutional_invariant/non_mixing_enforced")
            .and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(
        parsed_unk
            .pointer("/data/summary/lens_count")
            .and_then(Value::as_u64),
        Some(10)
    );

    let req_pos = Request::builder()
        .uri("/api/v4/governance/security/posture")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp_pos) = app.oneshot(req_pos).await;
    assert_eq!(resp_pos.status(), StatusCode::OK);
    let parsed_pos: Value = serde_json::from_str(&read_body_string(resp_pos).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert!(
        parsed_pos
            .pointer("/data/security_assurance/total_cves")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            >= 9000
    );
    assert!(
        parsed_cves
            .pointer("/data/live_feed_sync/status")
            .and_then(Value::as_str)
            .is_some(),
        "governance/security/cves must expose live_feed_sync freshness metadata"
    );

    // Cross-origin CSRF guard on manual CVE feed sync route must fail closed (403 FORBIDDEN).
    let req_sync_csrf = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/security/cves/sync")
        .header(header::ORIGIN, "https://evil.example.com")
        .header(header::HOST, "127.0.0.1:5290")
        .body(Body::empty())
        .map_err(|e| format!("sync csrf req error: {e}"))?;
    let Ok(resp_sync_csrf) = build_router(offline_state()).oneshot(req_sync_csrf).await;
    assert_eq!(resp_sync_csrf.status(), StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn governance_security_redteam_blocks_malicious_queries_and_reports_offline_db_honestly(
) -> Result<(), String> {
    let app = build_router(offline_state());

    // 1. Block CRLF / path traversal / oversized query strings
    for bad_uri in [
        "/api/v4/governance/security/cves?search=abc%0d%0aX-Injected:1",
        "/api/v4/governance/security/cves?search=../../etc/passwd",
        "/api/v4/governance/security/cves?severity=../../etc",
        "/api/v4/governance/security/cves?exploit=drop_table",
        "/api/v4/governance/security/cves?priority=P99",
        "/api/v4/governance/security/cves?limit=999999",
        "/api/v4/governance/security/cves?runtime_only=maybe",
    ] {
        let req = Request::builder()
            .uri(bad_uri)
            .body(Body::empty())
            .map_err(|e| format!("bad uri req error: {e}"))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "expected 400 BAD_REQUEST for malicious URI: {bad_uri}"
        );
        assert!(
            matches!(
                resp.headers()
                    .get(header::REFERRER_POLICY)
                    .and_then(|v| v.to_str().ok()),
                Some("no-referrer" | "strict-origin-when-cross-origin")
            ),
            "expected strict Referrer-Policy header for {bad_uri}"
        );
    }

    // 2. Block oversized Authorization header
    let huge_auth = format!("Bearer {}", "A".repeat(MAX_AUTH_HEADER_BYTES + 16));
    let req_auth = Request::builder()
        .uri("/api/v4/governance/security/posture")
        .header(header::AUTHORIZATION, huge_auth)
        .body(Body::empty())
        .map_err(|e| format!("auth req error: {e}"))?;
    let Ok(resp_auth) = app.clone().oneshot(req_auth).await;
    assert_eq!(resp_auth.status(), StatusCode::BAD_REQUEST);

    // 3. Offline DB must NEVER fabricate 0 for runtime metrics (not-measured != 0)
    let req_unk = Request::builder()
        .uri("/api/v4/governance/security/unknown-vulns")
        .body(Body::empty())
        .map_err(|e| format!("unk req error: {e}"))?;
    let Ok(resp_unk) = app.clone().oneshot(req_unk).await;
    assert_eq!(resp_unk.status(), StatusCode::OK);
    let unk_json: Value = serde_json::from_str(&read_body_string(resp_unk).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        unk_json
            .pointer("/data/db_measurement_status")
            .and_then(Value::as_str),
        Some("not-measured")
    );
    assert!(
        unk_json
            .pointer("/data/confidence_ladder/confirmed_or_scanner_total")
            .map(Value::is_null)
            .unwrap_or(false),
        "offline DB must report null instead of fabricating 0"
    );

    let req_pos = Request::builder()
        .uri("/api/v4/governance/security/posture")
        .body(Body::empty())
        .map_err(|e| format!("pos req error: {e}"))?;
    let Ok(resp_pos) = app.clone().oneshot(req_pos).await;
    let pos_json: Value = serde_json::from_str(&read_body_string(resp_pos).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        pos_json
            .pointer("/data/db_measurement_status")
            .and_then(Value::as_str),
        Some("not-measured")
    );
    assert!(pos_json
        .pointer("/data/security_rules/security_rules_total")
        .map(Value::is_null)
        .unwrap_or(false));

    // 4. Lineage Graph API validates mode enum (400) and fails closed offline (not-measured)
    let bad_lin = Request::builder()
        .uri("/api/v4/governance/ontology/lineage/graph?mode=invalid")
        .body(Body::empty())
        .map_err(|e| format!("bad lin req: {e}"))?;
    let Ok(resp_bad_lin) = app.clone().oneshot(bad_lin).await;
    assert_eq!(resp_bad_lin.status(), StatusCode::BAD_REQUEST);

    let off_lin = Request::builder()
        .uri("/api/v4/governance/ontology/lineage/graph?mode=full")
        .body(Body::empty())
        .map_err(|e| format!("off lin req: {e}"))?;
    let Ok(resp_off_lin) = app.oneshot(off_lin).await;
    assert_eq!(resp_off_lin.status(), StatusCode::OK);
    let lin_json: Value = serde_json::from_str(&read_body_string(resp_off_lin).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        lin_json.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    Ok(())
}

#[tokio::test]
async fn subscription_security_36_operational_rules_integrate_with_governance_workbench_and_locked_floor(
) -> Result<(), String> {
    let rules = gov_repo::load_subscription_security_operational_rules();
    assert_eq!(rules.len(), 45, "expected 45 subscription security operational rules");

    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| String::from("missing repo root"))?
        .to_path_buf();
    let rule_set_yaml = std::fs::read_to_string(
        repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
    )
    .map_err(|e| e.to_string())?;
    for r in rules {
        assert!(
            rule_set_yaml.contains(&format!("rule_id: {}", r.id)),
            "rule {} missing from subscription-security-ironclad.yaml",
            r.id
        );
        let act_path = repo_root.join(format!("rule-catalog/action-types/{}.yaml", r.remediates));
        assert!(
            act_path.is_file(),
            "action type `{}` for rule `{}` not found",
            r.remediates,
            r.id
        );
    }

    // Verify detail lookup, filtered query, and non-overridable locked floor even with spoofed severity="low"
    let db = crate::db::DbHandle::from_dsn_opt(None, false);
    let detail = gov_repo::fetch_rule_detail(&db, "sub-shield.ap-13").await;
    assert_eq!(
        detail.pointer("/rule/locked_mandatory"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        detail.pointer("/rule/exemption_allowed"),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        detail.pointer("/rule/can_deactivate"),
        Some(&Value::Bool(false))
    );

    let filtered = gov_repo::fetch_rules_filtered(
        &db,
        Some("mandatory"),
        None,
        None,
        Some("security"),
        None,
        Some("subscription-shield"),
        Some(50),
        Some(0),
    )
    .await;
    assert_eq!(
        filtered.get("filtered_total").and_then(Value::as_u64),
        Some(45)
    );
    assert_eq!(
        filtered
            .get("rules")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(45)
    );

    let deny = gov_repo::update_rule_activation(
        &db,
        "sub-shield.ap-13",
        false,
        "low",
        "spoofed-actor",
        "attempt bypass",
        "idem-lock-test-1",
    )
    .await;
    let Err((status, body)) = deny else {
        return Err(String::from("expected 409 rejection for locked_mandatory rule"));
    };
    assert_eq!(status, 409);
    assert_eq!(
        body.get("code").and_then(Value::as_str),
        Some("locked_constitutional_floor")
    );

    let posture = gov_repo::fetch_security_governance_posture(&db).await;
    assert_eq!(
        posture
            .pointer("/security_rules/subscription_shield_rules/total")
            .and_then(Value::as_u64),
        Some(45)
    );
    Ok(())
}

#[tokio::test]
async fn governance_closed_loop_all_5_stages_and_5way_parity_gate() -> Result<(), String> {
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| String::from("missing repo root"))?
        .to_path_buf();

    // Stage 1 [P0 UI]: Verify governance.html exposes subscription-shield rail + locked_constitutional_floor filter
    assert!(
        TEMPLATE.contains("data-rule-rail=\"rules-subscription-shield\""),
        "governance.html missing subscription-shield rail button"
    );
    assert!(
        TEMPLATE.contains("value=\"locked_constitutional_floor\""),
        "governance.html missing locked_constitutional_floor filter option"
    );

    // Stage 2 [P0 Live Outcomes]: Mock operator-service rule-outcomes projection flows into rule detail
    let mock_upstream = Router::new()
        .route(
            "/api/v1/operator/security/subscription-shield/rule-outcomes",
            get(|| async {
                Json(json!({
                    "measurement_status": "measured",
                    "evaluated": true,
                    "total_evaluated_resources": 42,
                    "stale_evidence_abstained": false,
                    "observed_at_ms": 1_760_000_000_000_i64,
                    "outcomes_by_signature": {
                        "AP-01": {
                            "evaluated": true,
                            "violated": 3,
                            "compliant": 39,
                            "abstained": 0,
                            "total_evaluated": 42,
                            "sample_violated_resources": ["aks-prod-01"],
                            "observed_at_ms": 1_760_000_000_000_i64
                        }
                    }
                }))
            }),
        )
        .route(
            "/api/v1/security/subscription-shield/exemptions/sync",
            post(|| async {
                Json(json!({
                    "status": "synced",
                    "active_exemptions_for_scope": 1
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let app = router().with_state(AppState::from_repo_root(
        repo_root.clone(),
        format!("http://{addr}"),
    ));

    // Live rule detail reflects real violated=3, evaluated=true
    let req_live_detail = Request::builder()
        .uri("/api/v4/governance/rules/sub-shield.ap-01")
        .body(Body::empty())
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_live) = app.clone().oneshot(req_live_detail).await;
    assert_eq!(resp_live.status(), StatusCode::OK);
    let live_json: Value = serde_json::from_str(&read_body_string(resp_live).await?)
        .map_err(|e| format!("json err: {e}"))?;
    assert_eq!(
        live_json.pointer("/data/rule/baseline_outcomes/evaluated"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        live_json.pointer("/data/rule/baseline_outcomes/violated").and_then(Value::as_u64),
        Some(3)
    );
    assert_eq!(
        live_json.pointer("/data/rule/findings_24h").and_then(Value::as_u64),
        Some(3)
    );

    // Offline rule detail honestly returns evaluated=false & findings_24h=null (never fabricates 0)
    let db_off = crate::db::DbHandle::from_dsn_opt(None, false);
    let off_detail = gov_repo::fetch_rule_detail(&db_off, "sub-shield.ap-01").await;
    assert_eq!(
        off_detail.pointer("/rule/baseline_outcomes/evaluated"),
        Some(&Value::Bool(false))
    );
    assert_eq!(off_detail.pointer("/rule/findings_24h"), Some(&Value::Null));

    // Stage 3 [P1 Exemptions + 409 Lock + Red-Team Auth/Wildcard/Revoke Hardening]:
    let now_real_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let valid_future_expiry = now_real_ms.saturating_add(7 * 24 * 60 * 60 * 1000);

    // 3.0 GOV-RT-01: Unauthenticated POST MUST return 401 unauthorized_mutation_caller
    let req_ex_unauth = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "exemption_id": "ex-unauth",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "sub-prod-01",
                "target_node_id": "aks-prod-01",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Unauthenticated attempt"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_unauth) = app.clone().oneshot(req_ex_unauth).await;
    assert_eq!(resp_unauth.status(), StatusCode::UNAUTHORIZED);

    // 3a. Locked mandatory rule (`sub-shield.ap-13`) MUST return HTTP 409 locked_constitutional_floor
    let req_ex_locked = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "exemption_id": "ex-locked-attempt",
                "rule_id": "sub-shield.ap-13",
                "subscription_id": "sub-prod-01",
                "target_node_id": "kv-canary",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Attempting to exempt constitutional floor canary"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_ex_locked) = app.clone().oneshot(req_ex_locked).await;
    assert_eq!(resp_ex_locked.status(), StatusCode::CONFLICT);
    let ex_locked_json: Value = serde_json::from_str(&read_body_string(resp_ex_locked).await?)
        .map_err(|e| format!("json err: {e}"))?;
    assert_eq!(
        ex_locked_json.pointer("/error/code").and_then(Value::as_str),
        Some("locked_constitutional_floor")
    );

    // 3b. Hardening check: spoofed client `now_ms: 0` cannot smuggle an already-expired exemption
    let req_ex_spoof_clock = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "exemption_id": "ex-spoof-clock",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "sub-prod-01",
                "target_node_id": "aks-prod-01",
                "expires_at_ms": 1_000_i64,
                "approved_by": "var-owner@corp",
                "rationale": "Spoofed past clock attempt",
                "now_ms": 0_i64
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_spoof) = app.clone().oneshot(req_ex_spoof_clock).await;
    assert_eq!(resp_spoof.status(), StatusCode::BAD_REQUEST);

    // 3b2. GOV-RT-04: Wildcard subscription or target node MUST be rejected with 400 wildcard_exemption_forbidden
    let req_ex_wc = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "exemption_id": "ex-wc-attempt",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "*",
                "target_node_id": "*",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Wildcard suppression attempt"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_wc) = app.clone().oneshot(req_ex_wc).await;
    assert_eq!(resp_wc.status(), StatusCode::BAD_REQUEST);

    // 3c. Exemption-allowed rule (`sub-shield.ap-04`) succeeds & forwards sync to core-control-plane
    let req_ex_ok = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "exemption_id": "ex-var-ok-04",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "sub-prod-01",
                "target_node_id": "aks-prod-01",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Var-approved temporary maintenance exemption"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_ex_ok) = app.clone().oneshot(req_ex_ok).await;
    assert_eq!(resp_ex_ok.status(), StatusCode::OK);
    let ex_ok_json: Value = serde_json::from_str(&read_body_string(resp_ex_ok).await?)
        .map_err(|e| format!("json err: {e}"))?;
    assert_eq!(ex_ok_json.get("core_synced"), Some(&Value::Bool(true)));

    // 3d. GOV-RT-17: Emergency kill-switch DELETE /api/v4/governance/exemptions/{id}
    let req_ex_rev = Request::builder()
        .method("DELETE")
        .uri("/api/v4/governance/exemptions/ex-var-ok-04")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::empty())
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_ex_rev) = app.clone().oneshot(req_ex_rev).await;
    assert_eq!(resp_ex_rev.status(), StatusCode::OK);

    // Stage 4 [P1 Self-Evolving Candidate Promotion Closed-Loop]:
    // 4a. Failed backtest rejected with 409
    let req_cand_bad = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "candidate_id": "rc-unknown-bad",
                "episode_id": "ep-bad",
                "invariant_id": "INV-01",
                "structural_pattern": "invariant=INV-01::layers=[network]",
                "backtest_samples": 10,
                "backtest_precision_bps": 6500,
                "backtest_false_positive_bps": 500,
                "eligible_for_shadow_promotion": false,
                "reason_ko": "오탐률 초과"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_cand_bad) = app.clone().oneshot(req_cand_bad).await;
    assert_eq!(resp_cand_bad.status(), StatusCode::CONFLICT);

    // 4b. Passed backtest registered with origin="candidate"
    let req_cand_ok = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "candidate_id": "rc-unknown-ep-2026-01",
                "episode_id": "ep-2026-01",
                "invariant_id": "INV-01",
                "structural_pattern": "invariant=INV-01::layers=[control_plane+identity]",
                "backtest_samples": 52,
                "backtest_precision_bps": 9800,
                "backtest_false_positive_bps": 20,
                "eligible_for_shadow_promotion": true,
                "reason_ko": "30일 백테스트 통과"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_cand_ok) = app.clone().oneshot(req_cand_ok).await;
    assert_eq!(resp_cand_ok.status(), StatusCode::CREATED);

    // 4c. GOV-RT-02: Self-approval (actor == approved_by) MUST be rejected with 403
    let req_prom_self = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "var-lead@corp")
        .body(Body::from(
            json!({
                "approved_by": "var-lead@corp",
                "var_approval_id": "VAR-2026-001",
                "target_mode": "enforce",
                "shadow_verified": true
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_prom_self) = app.clone().oneshot(req_prom_self).await;
    assert_eq!(resp_prom_self.status(), StatusCode::FORBIDDEN);

    // 4d. Direct enforce without shadow_verified rejected with 409; with shadow_verified=true + distinct Var approver succeeds
    let req_prom_deny = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "approved_by": "var-lead@corp",
                "var_approval_id": "VAR-2026-001",
                "target_mode": "enforce",
                "shadow_verified": false
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_prom_deny) = app.clone().oneshot(req_prom_deny).await;
    assert_eq!(resp_prom_deny.status(), StatusCode::CONFLICT);

    let req_prom_ok = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "approved_by": "var-lead@corp",
                "var_approval_id": "VAR-2026-001",
                "target_mode": "enforce",
                "shadow_verified": true
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_prom_ok) = app.oneshot(req_prom_ok).await;
    assert_eq!(resp_prom_ok.status(), StatusCode::OK);

    // Stage 5 [P2 5-Way Parity & Revision Lock Gate]:
    // 1) config/subscription-security-attack-paths.json (15 signatures: AP-01..AP-15)
    // 2) rule-catalog/subscription-security/rules.json (45 rules: 26 locked, 19 exemptable)
    // 3) rule-catalog/rule-sets/subscription-security-ironclad.yaml (45 members)
    // 4) rule-catalog/action-types/*.yaml (45 valid action types)
    // 5) rule-catalog/rule-revision-identities.json (45 sub-shield.* SHA-256 digests)
    let attack_paths_json: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root.join("config/subscription-security-attack-paths.json"))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let sigs = attack_paths_json
        .get("signatures")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing signatures array"))?;
    assert_eq!(sigs.len(), 15, "expected 15 attack-path signatures");

    let rules = gov_repo::load_subscription_security_operational_rules();
    assert_eq!(rules.len(), 45);
    assert_eq!(rules.iter().filter(|r| r.locked_mandatory).count(), 26);
    assert_eq!(rules.iter().filter(|r| r.exemption_allowed).count(), 19);
    for sig in sigs {
        let sig_id = sig
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| String::from("missing signature id"))?;
        let sig_sev = sig.get("severity").and_then(Value::as_str).unwrap_or("");
        let matched_rule = rules
            .iter()
            .find(|r| r.signature_id == sig_id)
            .ok_or_else(|| {
                format!(
                    "attack-path signature `{sig_id}` missing from rule-catalog/subscription-security/rules.json"
                )
            })?;
        assert!(
            matched_rule.severity.eq_ignore_ascii_case(sig_sev),
            "severity mismatch for `{sig_id}`: catalog=`{sig_sev}` vs rule=`{}`",
            matched_rule.severity
        );
    }

    let rev_reg: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root.join("rule-catalog/rule-revision-identities.json"))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let revisions = rev_reg
        .get("revisions")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing revisions array"))?;
    let rules_live_sha = fdai_domain_core::ontology_catalog::sha256_prefixed(
        &std::fs::read(repo_root.join("rule-catalog/subscription-security/rules.json"))
            .map_err(|e| e.to_string())?,
    );
    let ruleset_live_sha = fdai_domain_core::ontology_catalog::sha256_prefixed(
        &std::fs::read(
            repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
        )
        .map_err(|e| e.to_string())?,
    );
    for r in rules {
        let rev = revisions
            .iter()
            .find(|entry| entry.get("rule_id").and_then(Value::as_str) == Some(r.id.as_str()))
            .ok_or_else(|| format!("rule `{}` missing from rule-revision-identities.json", r.id))?;
        let rev_digest = rev
            .get("revision_digest")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(
            rev_digest.starts_with("sha256:") && rev_digest.len() == 71,
            "invalid revision_digest for `{}`: `{rev_digest}`",
            r.id
        );
        assert_eq!(
            rev.pointer("/artifacts/0/content_digest").and_then(Value::as_str),
            Some(rules_live_sha.as_str()),
            "rules.json SHA-256 drift detected for `{}`",
            r.id
        );
        assert_eq!(
            rev.pointer("/artifacts/1/content_digest").and_then(Value::as_str),
            Some(ruleset_live_sha.as_str()),
            "subscription-security-ironclad.yaml SHA-256 drift detected for `{}`",
            r.id
        );
    }

    Ok(())
}

#[test]
fn governance_wave8_ui_invariants_hold() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let gov_dir = manifest_dir.join("templates/governance");
    let panels_dir = gov_dir.join("panels");
    let scripts_dir = gov_dir.join("scripts");
    let gov_html = std::fs::read_to_string(manifest_dir.join("templates/governance.html"))
        .map_err(|e| format!("failed to read governance.html: {e}"))?;
    let gov_css = std::fs::read_to_string(gov_dir.join("style.css"))
        .map_err(|e| format!("failed to read governance/style.css: {e}"))?;

    let legacy_terms = [
        "HIL",
        "감사 원장",
        "관측 사각지대",
        "조회 전용 투영",
        "실측 투영",
    ];

    // 1. Panels: every non-boolean/file/range/hidden <input> has maxlength, 0 em-dash, 0 legacy terms.
    let mut all_panels = gov_html.clone();
    for entry in std::fs::read_dir(&panels_dir)
        .map_err(|e| format!("failed to read panels dir: {e}"))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("html") {
            continue;
        }
        let name = path.display().to_string();
        let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        all_panels.push_str(&content);

        assert!(
            !content.contains('\u{2014}'),
            "W8-071 violation: em-dash U+2014 remains in {name}"
        );
        for term in legacy_terms {
            assert!(
                !content.contains(term),
                "W8-071 violation: legacy term `{term}` remains in {name}"
            );
        }

        let mut rest = content.as_str();
        while let Some(idx) = rest.find("<input") {
            let after = &rest[idx..];
            let end = after.find('>').unwrap_or(after.len());
            let tag = &after[..end];
            let exempt = tag.contains("type=\"checkbox\"")
                || tag.contains("type=\"file\"")
                || tag.contains("type=\"range\"")
                || tag.contains("type=\"hidden\"");
            if !exempt {
                assert!(
                    tag.contains("maxlength="),
                    "W8-070 violation: missing maxlength in {name}: {tag}"
                );
            }
            rest = &after[end.min(after.len())..];
        }
    }

    // 2. Scripts: zero `.onclick =` assignments and zero legacy terminology.
    let mut all_scripts = String::new();
    for entry in std::fs::read_dir(&scripts_dir)
        .map_err(|e| format!("failed to read scripts dir: {e}"))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("js") {
            continue;
        }
        let name = path.display().to_string();
        let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        all_scripts.push_str(&content);

        assert!(
            !content.contains(".onclick =") && !content.contains(".onclick="),
            "W8-072 violation: `.onclick =` remains in {name}"
        );
        for term in legacy_terms {
            assert!(
                !content.contains(term),
                "W8-071 violation: legacy term `{term}` remains in {name}"
            );
        }
    }

    // 3. Wave 8 primitives wired across governance CSS, templates, and scripts.
    assert!(
        gov_css.contains("min-height: 28px;"),
        "W8-073 violation: min-height: 28px missing in governance/style.css"
    );
    assert!(
        all_panels.contains("data-fdai-nav-row=\"1\"")
            && all_scripts.contains("\"data-fdai-nav-row\": \"1\""),
        "W8-074 violation: data-fdai-nav-row missing in governance tables"
    );
    assert!(
        all_panels.contains("fdai-copy-chip") && all_scripts.contains("fdai-copy-chip"),
        "W8-077 violation: .fdai-copy-chip missing in governance views"
    );
    assert!(
        all_panels.contains("data-fdai-reltime") && all_scripts.contains("data-fdai-reltime"),
        "W8-077 violation: data-fdai-reltime missing in governance views"
    );
    assert!(
        all_panels.contains("fdai-empty-elegant")
            && all_scripts.contains("fdai-empty-elegant")
            && all_scripts.contains("fdaiAnnounce"),
        "W8-078 violation: .fdai-empty-elegant or fdaiAnnounce missing"
    );
    assert!(
        all_scripts.contains("pagehide") && all_scripts.contains("govTrackedTimeouts"),
        "W8-079 violation: pagehide timer cleanup missing"
    );

    Ok(())
}
