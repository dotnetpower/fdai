
use super::*;
use crate::build_router;
use axum::{body::Body, http::Request, routing::get as axum_get};
use http_body_util::BodyExt;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tower::ServiceExt;

fn test_state_with_url(operator_url: String) -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut st = AppState::from_repo_root(root, operator_url);
    st.db = crate::db::DbHandle::from_dsn_opt(None, false);
    st
}

fn test_state_with_local_db(operator_url: String) -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    AppState::from_repo_root_with_local_db(root, operator_url)
}

async fn get_text(app: &Router, uri: &str) -> Result<(StatusCode, String), String> {
    let req = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .map_err(|e| format!("request build failed: {e}"))?;
    let resp = app
        .clone()
        .oneshot(req)
        .await
        .map_err(|e| format!("oneshot failed: {e}"))?;
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("body collect failed: {e}"))?
        .to_bytes();
    let text = String::from_utf8(bytes.to_vec()).map_err(|e| format!("utf8 failed: {e}"))?;
    Ok((status, text))
}

async fn get_json_with_auth(
    app: &Router,
    uri: &str,
    auth: Option<&str>,
) -> Result<(StatusCode, Value), String> {
    let mut builder = Request::builder().uri(uri);
    if let Some(a) = auth {
        builder = builder.header(header::AUTHORIZATION, a);
    }
    let req = builder
        .body(Body::empty())
        .map_err(|e| format!("request build failed: {e}"))?;
    let resp = app
        .clone()
        .oneshot(req)
        .await
        .map_err(|e| format!("oneshot failed: {e}"))?;
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("body collect failed: {e}"))?
        .to_bytes();
    let val: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("json parse failed: {e}"))?;
    Ok((status, val))
}

#[tokio::test]
async fn overview_pages_render_all_7_panels_without_legacy_mockup_links() -> Result<(), String> {
    let app = build_router(test_state_with_url("http://127.0.0.1:9".to_string()));
    for path in ["/", "/overview"] {
        let (status, html) = get_text(&app, path).await?;
        assert_eq!(status, StatusCode::OK, "non-200 on {path}");
        for panel in PANELS {
            let marker = format!("data-panel-id=\"{panel}\"");
            assert!(html.contains(&marker), "missing {marker} in {path}");
        }
        assert!(
            !html.contains("mockup-"),
            "legacy mockup-*.html link leaked into {path}"
        );
        assert!(
            !html.contains("overview-components.html"),
            "legacy overview-components.html link leaked into {path}"
        );
        assert!(
            html.contains("/assets/fdai-console-shared.css"),
            "missing canonical CSS path"
        );
        assert!(
            html.contains("/assets/fdai-console-shell.js"),
            "missing canonical shell JS path"
        );
        assert!(
            html.contains("/assets/fdai-console-live.js"),
            "missing canonical live JS path"
        );
        assert!(
            html.contains("\"/operations/code-security\""),
            "expected canonical /operations/code-security route"
        );
    }
    Ok(())
}

#[tokio::test]
async fn overview_all_8_apis_return_not_measured_when_upstream_offline() -> Result<(), String> {
    let app = build_router(test_state_with_url("http://127.0.0.1:9".to_string()));
    let urls = [
        "/api/v4/overview/summary",
        "/api/v4/overview/dashboard?subscription=prod-core-kr&window=1h",
        "/api/v4/overview/resources?lens=availability&limit=50&search=prod-aks",
        "/api/v4/overview/outcomes?period=90d&metric=mttr",
        "/api/v4/overview/control-assurance",
        "/api/v4/overview/verticals?period=7d",
        "/api/v4/overview/cost-governance?surface=efficiency&budget=prod-core-kr",
        "/api/v4/overview/llm-cost?range=24h",
    ];
    for url in urls {
        let (status, body) = get_json_with_auth(&app, url, None).await?;
        assert_eq!(status, StatusCode::OK, "expected 200 on {url}");
        assert_eq!(
            body.get("domain").and_then(Value::as_str),
            Some("overview"),
            "wrong domain on {url}"
        );
        assert_eq!(
            body.get("measurement_state").and_then(Value::as_str),
            Some("not-measured"),
            "offline upstream must return not-measured on {url}: {body}"
        );
        assert_eq!(
            body.get("zero_substitution_forbidden")
                .and_then(Value::as_bool),
            Some(true),
            "zero_substitution_forbidden must be true on {url}"
        );
        assert_eq!(
            body.get("data"),
            Some(&Value::Null),
            "offline upstream must not fabricate numeric 0 data on {url}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn overview_all_8_apis_hydrate_from_live_upstream_and_forward_auth() -> Result<(), String> {
    let mock_upstream = Router::new()
        .route(
            "/kpi",
            axum_get(|headers: HeaderMap| async move {
                let authed = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    == Some("Bearer test-token");
                if !authed {
                    return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" })));
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "event_count": 1280,
                        "shadow_share": 0.62,
                        "enforce_share": 0.38,
                        "hil_pending": 12,
                        "by_tier": { "T0": 896, "T1": 320, "T2": 64 },
                        "by_outcome": { "auto": 922, "approval": 146, "deferred": 128, "denied": 84 },
                        "by_action_kind": { "scale": 410 },
                        "last_recorded_at": "2026-11-26T00:00:00Z",
                        "audit_sample": { "from_seq": 1001, "through_seq": 2280, "row_count": 1280, "limit": 1280 }
                    })),
                )
            }),
        )
        .route(
            "/ontology/instances/states",
            axum_get(|| async {
                Json(json!({
                    "total_count": 2213,
                    "complete": true,
                    "source_cutoff": "2026-11-26T00:00:00Z",
                    "resources": [
                        { "id": "prod-aks-02", "name": "prod-aks-02", "status": "sre" }
                    ]
                }))
            }),
        )
        .route(
            "/detection-coverage",
            axum_get(|| async {
                Json(json!({ "target_count": 2213, "counts": { "ready": 2187, "unknown": 14 } }))
            }),
        )
        .route(
            "/hil-queue",
            axum_get(|| async { Json(json!({ "total": 12, "items": [] })) }),
        )
        .route(
            "/incidents",
            axum_get(|| async {
                Json(json!({ "items": [{ "id": "inc-1" }, { "id": "inc-2" }] }))
            }),
        )
        .route(
            "/system/data-sources",
            axum_get(|| async { Json(json!({ "sources": [{ "key": "state", "source": "postgres" }] })) }),
        )
        .route(
            "/rules/findings-summary",
            axum_get(|| async { Json(json!({ "active_rules": 52, "policy_escapes": 0 })) }),
        )
        .route(
            "/kpi/autonomy",
            axum_get(|| async {
                Json(json!({
                    "auto_resolution_rate": 0.72,
                    "human_touchpoints_per_100": 4.2,
                    "cost_per_resolved_event": Value::Null
                }))
            }),
        )
        .route(
            "/kpi/outcome-assurance",
            axum_get(|| async { Json(json!({ "objectives": [{ "ref": "obj.resilience.auto-recovery" }] })) }),
        )
        .route(
            "/kpi/promotion-gates",
            axum_get(|| async { Json(json!({ "ready": 3, "blocked": 1, "policy_escapes": 0 })) }),
        )
        .route(
            "/reports",
            axum_get(|| async { Json(json!({ "verticals": ["resilience", "change-safety", "cost-governance"] })) }),
        )
        .route(
            "/cost-governance/availability",
            axum_get(|| async { Json(json!({ "available": true, "freshness": "fresh" })) }),
        )
        .route(
            "/cost-governance/overview",
            axum_get(|| async { Json(json!({ "observed_usd": 42800, "forecast_usd": 48600 })) }),
        )
        .route(
            "/finops",
            axum_get(|| async { Json(json!({ "savings_candidates_usd": 4820, "verified_savings_usd": 2140 })) }),
        )
        .route(
            "/kpi/llm-cost",
            axum_get(|| async {
                Json(json!({
                    "source": "metering",
                    "t0_share": 0.952,
                    "daily_cost_usd": 14.60,
                    "cache_hit_rate": 0.814
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let app = build_router(test_state_with_url(format!("http://{addr}")));

    // 1. Summary with valid auth returns fully measured data
    let (st, summary) =
        get_json_with_auth(&app, "/api/v4/overview/summary", Some("Bearer test-token")).await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        summary.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        summary
            .pointer("/data/observed_resources")
            .and_then(Value::as_u64),
        Some(2213)
    );
    assert_eq!(
        summary
            .pointer("/data/human_review_pending")
            .and_then(Value::as_u64),
        Some(12)
    );

    // 2. Dashboard returns measured posture and forwards query filters
    let (st, dash) = get_json_with_auth(
        &app,
        "/api/v4/overview/dashboard?subscription=prod-core-kr&window=24h",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        dash.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        dash.pointer("/data/filters/window").and_then(Value::as_str),
        Some("24h")
    );
    assert_eq!(
        dash.pointer("/data/posture/event_count")
            .and_then(Value::as_u64),
        Some(1280)
    );

    // 3. Resources returns measured snapshot
    let (st, res) = get_json_with_auth(
        &app,
        "/api/v4/overview/resources?lens=serving&limit=25&search=aks",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        res.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        res.pointer("/data/total_count").and_then(Value::as_u64),
        Some(2213)
    );

    // 4. Outcomes preserves honest partial/not-measured boundary for cost-per-event
    let (st, out) = get_json_with_auth(
        &app,
        "/api/v4/overview/outcomes?period=30d&metric=cost-per-event",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        out.get("measurement_state").and_then(Value::as_str),
        Some("partial")
    );
    assert_eq!(
        out.pointer("/data/unmeasured_boundaries/cost_per_event/measurement_state")
            .and_then(Value::as_str),
        Some("not-measured")
    );

    // 5. Control assurance returns measured maturity and signals
    let (st, ctrl) = get_json_with_auth(
        &app,
        "/api/v4/overview/control-assurance",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        ctrl.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        ctrl.pointer("/data/intervention_signals/hil_pending")
            .and_then(Value::as_u64),
        Some(12)
    );

    // 6. Verticals returns measured 3-axis payload
    let (st, verts) = get_json_with_auth(
        &app,
        "/api/v4/overview/verticals?period=30d",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        verts.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );

    // 7. Cost governance returns measured overview
    let (st, cost) = get_json_with_auth(
        &app,
        "/api/v4/overview/cost-governance?surface=overview&budget=all",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        cost.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );

    // 8. LLM cost returns measured metering with unit price protection
    let (st, llm) = get_json_with_auth(
        &app,
        "/api/v4/overview/llm-cost?range=7d",
        Some("Bearer test-token"),
    )
    .await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        llm.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        llm.pointer("/data/internal_unit_prices_disclosed")
            .and_then(Value::as_bool),
        Some(false)
    );

    server_handle.abort();
    Ok(())
}

#[test]
fn overview_query_sanitizers_enforce_allowlists() {
    assert_eq!(sanitize_window(Some("1m")), "1m");
    assert_eq!(sanitize_window(Some("1h")), "1h");
    assert_eq!(sanitize_window(Some("../etc")), "15m");
    assert_eq!(sanitize_period(Some("90d")), "90d");
    assert_eq!(sanitize_period(Some("bad")), "30d");
    assert_eq!(sanitize_llm_range(Some("24h")), "24h");
    assert_eq!(sanitize_llm_range(Some("invalid")), "30d");
    assert_eq!(sanitize_lens(Some("availability")), "availability");
    assert_eq!(sanitize_lens(Some("drop table")), "resource");
    assert_eq!(
        sanitize_cost_surface(Some("efficiency")),
        ("efficiency", "resource-efficiency")
    );
    assert_eq!(sanitize_cost_surface(Some("unknown")), ("overview", "overview"));
    assert_eq!(
        sanitize_filter_token(Some("prod-core-kr;rm -rf"), "all"),
        "prod-core-krrm-rf"
    );
    assert_eq!(sanitize_filter_token(Some("///"), "all"), "all");
    assert_eq!(percent_encode_query("prod aks/1"), "prod%20aks%2F1");
}

#[tokio::test]
async fn overview_security_headers_and_auth_failures_preserve_upstream_status(
) -> Result<(), String> {
    let mock_401 = Router::new()
        .route(
            "/kpi",
            axum_get(|| async {
                (StatusCode::UNAUTHORIZED, Json(json!({ "error": "auth_required" })))
            }),
        )
        .route(
            "/ontology/instances/states",
            axum_get(|| async {
                (StatusCode::UNAUTHORIZED, Json(json!({ "error": "auth_required" })))
            }),
        )
        .route(
            "/hil-queue",
            axum_get(|| async {
                (StatusCode::UNAUTHORIZED, Json(json!({ "error": "auth_required" })))
            }),
        )
        .route(
            "/incidents",
            axum_get(|| async {
                (StatusCode::UNAUTHORIZED, Json(json!({ "error": "auth_required" })))
            }),
        )
        .route(
            "/system/data-sources",
            axum_get(|| async {
                (StatusCode::UNAUTHORIZED, Json(json!({ "error": "auth_required" })))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_401).await;
    });

    let app = build_router(test_state_with_url(format!("http://{addr}")));

    // Verify security headers on HTML page
    let html_req = Request::builder()
        .uri("/overview")
        .body(Body::empty())
        .map_err(|e| format!("req build failed: {e}"))?;
    let html_resp = app
        .clone()
        .oneshot(html_req)
        .await
        .map_err(|e| format!("oneshot failed: {e}"))?;
    assert_eq!(
        html_resp.headers().get(header::X_CONTENT_TYPE_OPTIONS),
        Some(&HeaderValue::from_static("nosniff"))
    );
    assert_eq!(
        html_resp.headers().get(header::X_FRAME_OPTIONS),
        Some(&HeaderValue::from_static("SAMEORIGIN"))
    );
    assert_eq!(
        html_resp.headers().get(header::REFERRER_POLICY),
        Some(&HeaderValue::from_static("strict-origin-when-cross-origin"))
    );

    // Verify 401 upstream preserves upstream_status=401 and auth_required=true
    let api_req = Request::builder()
        .uri("/api/v4/overview/summary")
        .body(Body::empty())
        .map_err(|e| format!("req build failed: {e}"))?;
    let api_resp = app
        .clone()
        .oneshot(api_req)
        .await
        .map_err(|e| format!("oneshot failed: {e}"))?;
    assert_eq!(
        api_resp.headers().get(header::X_CONTENT_TYPE_OPTIONS),
        Some(&HeaderValue::from_static("nosniff"))
    );
    assert_eq!(
        api_resp.headers().get(header::X_FRAME_OPTIONS),
        Some(&HeaderValue::from_static("SAMEORIGIN"))
    );
    let bytes = api_resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("collect failed: {e}"))?
        .to_bytes();
    let body: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("json parse failed: {e}"))?;
    assert_eq!(
        body.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    assert_eq!(
        body.get("upstream_status").and_then(Value::as_u64),
        Some(401)
    );
    assert_eq!(
        body.get("auth_required").and_then(Value::as_bool),
        Some(true)
    );

    // Verify auth_header rejects non-Bearer, multi-part, and oversized headers
    let mut bad_headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str("Basic dXNlcjpwYXNz") {
        bad_headers.insert(header::AUTHORIZATION, v);
    }
    assert!(auth_header(&bad_headers).is_none());

    let mut ok_headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str("Bearer valid-token-123") {
        ok_headers.insert(header::AUTHORIZATION, v);
    }
    assert_eq!(auth_header(&ok_headers), Some("Bearer valid-token-123"));

    handle.abort();
    Ok(())
}

#[tokio::test]
async fn overview_cost_unavailable_and_incomplete_resources_preserve_not_measured(
) -> Result<(), String> {
    let mock = Router::new()
        .route(
            "/cost-governance/availability",
            axum_get(|| async { Json(json!({ "available": false, "reason": "focus_not_linked" })) }),
        )
        .route(
            "/cost-governance/overview",
            axum_get(|| async { (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "unavailable" }))) }),
        )
        .route(
            "/finops",
            axum_get(|| async { (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "unavailable" }))) }),
        )
        .route(
            "/ontology/instances/states",
            axum_get(|| async {
                Json(json!({
                    "total_count": 100,
                    "complete": false,
                    "resources": []
                }))
            }),
        )
        .route(
            "/detection-coverage",
            axum_get(|| async {
                Json(json!({
                    "counts": { "ready": 86, "unknown": 10, "stale": 4 }
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock).await;
    });

    let app = build_router(test_state_with_url(format!("http://{addr}")));

    let (st, cost) =
        get_json_with_auth(&app, "/api/v4/overview/cost-governance", None).await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        cost.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    assert_eq!(cost.get("data"), Some(&Value::Null));

    let (st, res) = get_json_with_auth(&app, "/api/v4/overview/resources", None).await?;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        res.get("measurement_state").and_then(Value::as_str),
        Some("partial")
    );
    assert_eq!(
        res.pointer("/data/unobserved_count").and_then(Value::as_u64),
        Some(14)
    );

    handle.abort();
    Ok(())
}

#[test]
fn overview_repo_resource_filter_sql_guards_injection_and_escapes_wildcards() {
    let empty = overview_repo::ResourceFilter {
        subscription: "all",
        resource_group: None,
        resource_type: "all",
        status: "all",
        env: None,
        tag: None,
        search: None,
        lens: "resource",
        limit: Some(50),
        offset: Some(0),
    };
    assert_eq!(overview_repo::build_resource_where_sql(&empty), "");

    let malicious = overview_repo::ResourceFilter {
        subscription: "sub'; DROP TABLE audit_log; --",
        resource_group: None,
        resource_type: "aks",
        status: "sre",
        env: None,
        tag: None,
        search: Some("100%_test' OR '1'='1"),
        lens: "availability",
        limit: Some(999),
        offset: Some(10),
    };
    let sql = overview_repo::build_resource_where_sql(&malicious);
    assert!(sql.starts_with("WHERE "));
    assert!(sql.contains("''"));
    assert!(sql.contains("\\%"));
    assert!(sql.contains("\\_"));
    assert!(sql.contains("IN ('failed', 'degraded', 'unhealthy')"));
    assert!(!sql.contains("%compute%"), "aks filter must not swallow Azure VMs");
}

#[test]
fn overview_repo_effective_resource_state_stateless_and_failed_stopped_filters() {
    let failed_filter = overview_repo::ResourceFilter {
        subscription: "all",
        resource_group: None,
        resource_type: "all",
        status: "failed",
        env: None,
        tag: None,
        search: None,
        lens: "resource",
        limit: Some(50),
        offset: Some(0),
    };
    let failed_sql = overview_repo::build_resource_where_sql(&failed_filter);
    assert!(failed_sql.contains("IN ('failed', 'degraded', 'unhealthy')"));
    assert!(failed_sql.contains("properties->'properties'->'properties'->>'state'"));

    let stopped_filter = overview_repo::ResourceFilter {
        status: "stopped",
        ..failed_filter.clone()
    };
    let stopped_sql = overview_repo::build_resource_where_sql(&stopped_filter);
    assert!(stopped_sql.contains("IN ('stopped', 'deallocated', 'disabled')"));

    let uncollected_filter = overview_repo::ResourceFilter {
        status: "uncollected",
        ..failed_filter
    };
    let uncollected_sql = overview_repo::build_resource_where_sql(&uncollected_filter);
    assert!(uncollected_sql.contains("authorization.role-assignment"));
    assert!(uncollected_sql.contains("AND NOT"));

    assert_eq!(
        overview_repo::classify_resource_status("Resource", "postgresql-server", "Stopped"),
        ("stopped", "중지됨", "tone-neutral")
    );
    assert_eq!(
        overview_repo::classify_resource_status("Resource", "anomaly-alert-rule", "Enabled"),
        ("live", "정상 관측", "tone-live")
    );
    assert_eq!(
        overview_repo::classify_resource_status("Resource", "compute.function", "Running"),
        ("live", "정상 관측", "tone-live")
    );
    assert_eq!(
        overview_repo::classify_resource_status("Resource", "authorization.role-assignment", ""),
        ("sec", "보안 관측", "tone-sec")
    );
    assert_eq!(
        overview_repo::classify_resource_status("Resource", "static-web-app", ""),
        ("live", "정상 관측", "tone-live")
    );
    assert_eq!(
        overview_repo::classify_resource_status("Resource", "private-endpoint", "Failed"),
        ("sre", "SRE 주의", "tone-sre")
    );
    assert_eq!(
        overview_repo::classify_resource_status("Resource", "custom.unknown-resource", ""),
        ("neutral", "상태 미수집", "tone-neutral")
    );
}

#[test]
fn overview_repo_resource_filter_supports_vm_tags_rg_env_and_structured_tokens() {
    let vm_filter = overview_repo::ResourceFilter {
        subscription: "all",
        resource_group: Some("rg-bench-sregym"),
        resource_type: "vm",
        status: "all",
        env: Some("benchmark"),
        tag: Some("workload=sregym"),
        search: Some("type:vm rg:rg-bench tag:benchmark=cybergym sregym-vm-01"),
        lens: "resource",
        limit: Some(50),
        offset: Some(0),
    };
    let sql = overview_repo::build_resource_where_sql(&vm_filter);
    assert!(sql.contains("virtualmachines"));
    assert!(sql.contains("rg-bench-sregym"));
    assert!(sql.contains("->'tags'"));
    assert!(sql.contains("sregym-vm-01"));
    assert!(sql.contains("cybergym"));
    assert!(sql.contains("privateIPAddress"));

    let prod_filter = overview_repo::ResourceFilter {
        subscription: "all",
        resource_group: None,
        resource_type: "all",
        status: "all",
        env: Some("prod"),
        tag: None,
        search: Some("fe80::1"),
        lens: "resource",
        limit: Some(50),
        offset: Some(0),
    };
    let prod_sql = overview_repo::build_resource_where_sql(&prod_filter);
    assert!(prod_sql.contains("NOT ILIKE '%sregym%'"));
    assert!(prod_sql.contains("NOT ILIKE '%cybergym%'"));
    assert!(prod_sql.contains("fe80::1"), "IPv6 colon literal must stay free-text");

    let multi = overview_repo::ResourceFilter {
        subscription: "all",
        resource_group: None,
        resource_type: "vm",
        status: "all",
        env: None,
        tag: Some("="),
        search: Some("sregym 가상머신 t1 t2 t3 t4 t5 t6 t7 t8 t9"),
        lens: "resource",
        limit: Some(50),
        offset: Some(0),
    };
    let multi_sql = overview_repo::build_resource_where_sql(&multi);
    assert!(multi_sql.contains("NOT ILIKE '%/extensions%'"));
    assert!(multi_sql.contains("(1 = 0)"), "empty/malformed tag must fail-closed");
    assert!(multi_sql.contains("virtualmachine"), "Korean alias must expand");
    assert!(multi_sql.contains("hardwareProfile"), "VM metadata must be searchable");
    assert!(!multi_sql.contains("t9"), "token cap must drop excess tokens beyond MAX_SEARCH_TOKENS");

    let sanitized = crate::repos::overview::sanitize_resource_tags(&json!({
        "workload": "sregym",
        "api_key": "super-secret-value",
        "note": "https://acct.blob.core.windows.net/?sv=2024&sig=abc123"
    }));
    assert_eq!(sanitized["workload"], "sregym");
    assert_eq!(sanitized["api_key"], "[REDACTED]");
    assert_eq!(sanitized["note"], "[REDACTED]");
    assert_eq!(
        crate::repos::overview::extract_rg_from_arm_id(
            "/subscriptions/sub-1/resourceGroups/rg-bench-sregym(kr)/providers/Microsoft.Compute/virtualMachines/vm1"
        ).as_deref(),
        Some("rg-bench-sregym(kr)")
    );
    assert_eq!(
        overview_repo::resource_type_label_ko("Microsoft.Compute/virtualMachines"),
        "가상 머신"
    );
}

#[test]
fn overview_repo_resource_icons_match_all_azure_types_and_exist_on_disk() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let icons_dir = root.join("tools/architecture-diagrams/assets/azure");

    let cases: &[(&str, &str, &str, &str)] = &[
        ("subscription", "microsoft.resources/subscriptions", "Resource", "/azure-icons/subscriptions.svg"),
        ("resource-group", "Microsoft.Resources/resourceGroups", "Resource", "/azure-icons/resource-groups.svg"),
        ("authorization.role-assignment", "microsoft.authorization/roleassignments", "Resource", "/azure-icons/users.svg"),
        ("managed-identity", "microsoft.managedidentity/userassignedidentities", "Resource", "/azure-icons/managed-identity.svg"),
        ("kubernetes-cluster", "microsoft.containerservice/managedclusters", "Resource", "/azure-icons/kubernetes-services.svg"),
        ("kubernetes-node-pool", "Microsoft.ContainerService/managedClusters/agentPools", "Resource", "/azure-icons/kubernetes-services.svg"),
        ("container-registry", "microsoft.containerregistry/registries", "Resource", "/azure-icons/container-registry.svg"),
        ("compute.container-app", "microsoft.app/containerapps", "Resource", "/azure-icons/container-apps.svg"),
        ("compute.container-app-job", "microsoft.app/jobs", "Resource", "/azure-icons/container-apps.svg"),
        ("compute.vm-scale-set", "microsoft.compute/virtualmachinescalesets", "Resource", "/azure-icons/vm-scale-sets.svg"),
        ("compute.vm", "microsoft.compute/virtualmachines", "Resource", "/azure-icons/virtual-machine.svg"),
        ("disk", "microsoft.compute/disks", "Resource", "/azure-icons/disks.svg"),
        ("object-storage", "microsoft.storage/storageaccounts", "Resource", "/azure-icons/storage-account.svg"),
        ("postgresql-server", "microsoft.dbforpostgresql/flexibleservers", "Resource", "/azure-icons/postgresql.svg"),
        ("secret-store", "microsoft.keyvault/vaults", "Resource", "/azure-icons/key-vault.svg"),
        ("network.nsg", "microsoft.network/networksecuritygroups", "Resource", "/azure-icons/network-security-group.svg"),
        ("network.vnet", "microsoft.network/virtualnetworks", "Resource", "/azure-icons/virtual-network.svg"),
        ("network.subnet", "Microsoft.Network/virtualNetworks/subnets", "Resource", "/azure-icons/subnet.svg"),
        ("network.interface", "microsoft.network/networkinterfaces", "Resource", "/azure-icons/network-interface.svg"),
        ("network.public-ip", "microsoft.network/publicipaddresses", "Resource", "/azure-icons/public-ip.svg"),
        ("network.private-endpoint", "microsoft.network/privateendpoints", "Resource", "/azure-icons/private-endpoint.svg"),
        ("network.private-dns-zone-group", "Microsoft.Network/privateEndpoints/privateDnsZoneGroups", "Resource", "/azure-icons/dns-zones.svg"),
        ("network.nat-gateway", "microsoft.network/natgateways", "Resource", "/azure-icons/nat.svg"),
        ("network.load-balancer", "microsoft.network/loadbalancers", "Resource", "/azure-icons/load-balancer.svg"),
        ("network.bastion-host", "microsoft.network/bastionhosts", "Resource", "/azure-icons/bastion.svg"),
        ("network.route-table", "microsoft.network/routetables", "Resource", "/azure-icons/route-table.svg"),
        ("network.firewall", "microsoft.network/azurefirewalls", "Resource", "/azure-icons/firewall.svg"),
        ("network.firewall-policy", "microsoft.network/firewallpolicies", "Resource", "/azure-icons/waf-policy.svg"),
        ("api-gateway", "microsoft.apimanagement/service", "Resource", "/azure-icons/api-management-services.svg"),
        ("event-hub", "microsoft.eventhub/namespaces", "Resource", "/azure-icons/event-hubs.svg"),
        ("static-web-app", "microsoft.web/staticsites", "Resource", "/azure-icons/static-web-app.svg"),
        ("app-service-plan", "microsoft.web/serverfarms", "Resource", "/azure-icons/app-service-plans.svg"),
        ("compute.function", "microsoft.web/sites", "Resource", "/azure-icons/function-apps.svg"),
        ("workflow.logic-app", "microsoft.logic/workflows", "Resource", "/azure-icons/logic-apps.svg"),
        ("llm-model-deployment", "Microsoft.CognitiveServices/accounts/deployments", "Resource", "/azure-icons/azure-openai.svg"),
        ("ai-project", "microsoft.cognitiveservices/accounts/projects", "Resource", "/azure-icons/ai-foundry.svg"),
        ("managed-sre-agent", "microsoft.app/agents", "Resource", "/azure-icons/ai-foundry.svg"),
        ("data-collection-rule", "microsoft.insights/datacollectionrules", "Resource", "/azure-icons/data-collection-rules.svg"),
        ("anomaly-alert-rule", "microsoft.alertsmanagement/smartdetectoralertrules", "Resource", "/azure-icons/alerts.svg"),
        ("communication-service", "microsoft.communication/communicationservices", "Resource", "/azure-icons/communication-services.svg"),
        ("", "Microsoft.Sql/servers", "ResourceType", "/azure-icons/sql-server.svg"),
        ("", "Microsoft.Sql/servers/databases", "ResourceType", "/azure-icons/sql-database.svg"),
        ("", "Microsoft.DBforMySQL/flexibleServers", "ResourceType", "/azure-icons/mysql-server.svg"),
        ("", "Microsoft.DocumentDB/databaseAccounts", "ResourceType", "/azure-icons/cosmos-db.svg"),
        ("", "Microsoft.Cache/redis", "ResourceType", "/azure-icons/cache-redis.svg"),
        ("", "Microsoft.EventGrid/topics", "ResourceType", "/azure-icons/event-grid-topics.svg"),
        ("", "Microsoft.ServiceBus/namespaces", "ResourceType", "/azure-icons/service-bus.svg"),
        ("", "Microsoft.Compute/snapshots", "ResourceType", "/azure-icons/disk-snapshots.svg"),
        ("", "Microsoft.Dashboard/grafana", "ResourceType", "/azure-icons/managed-grafana.svg"),
        ("", "Microsoft.Network/dnsResolvers", "ResourceType", "/azure-icons/dns-private-resolver.svg"),
        ("", "Microsoft.Network/expressRouteCircuits", "ResourceType", "/azure-icons/expressroute-circuit.svg"),
        ("", "Microsoft.Network/virtualNetworkGateways", "ResourceType", "/azure-icons/virtual-network-gateway.svg"),
        ("", "Microsoft.Network/applicationGateways", "ResourceType", "/azure-icons/application-gateway.svg"),
        ("", "", "Rule", "/azure-icons/waf-policy.svg"),
        ("", "", "ResourceClass", "/azure-icons/resource-graph.svg"),
    ];

    for &(rt, pt, ot, expected) in cases {
        let actual = overview_repo::resource_icon_for(rt, pt, ot);
        assert_eq!(actual, expected, "wrong icon for ({rt}, {pt}, {ot})");
        let filename = actual.strip_prefix("/azure-icons/").unwrap_or("");
        assert!(
            icons_dir.join(filename).is_file(),
            "icon file missing on disk: {actual}"
        );
    }
}

#[tokio::test]
async fn overview_all_8_apis_return_not_measured_when_postgres_unreachable(
) -> Result<(), String> {
    let unused_port = {
        let l = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind failed: {e}"))?;
        l.local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?
            .port()
    };
    let mut st = test_state_with_url("http://127.0.0.1:9".to_string());
    let dsn = format!("postgresql://fdai:fdai@127.0.0.1:{unused_port}/fdai");
    st.db = crate::db::DbHandle::from_dsn_opt(Some(&dsn), false);
    let app = build_router(st);

    let urls = [
        "/api/v4/overview/summary",
        "/api/v4/overview/dashboard?window=1h",
        "/api/v4/overview/resources?limit=20&offset=0&search=nsg",
        "/api/v4/overview/outcomes?period=30d",
        "/api/v4/overview/control-assurance",
        "/api/v4/overview/verticals?period=30d",
        "/api/v4/overview/cost-governance?surface=overview",
        "/api/v4/overview/llm-cost?range=30d",
    ];
    for url in urls {
        let (status, body) = get_json_with_auth(&app, url, None).await?;
        assert_eq!(status, StatusCode::OK, "expected 200 on {url}");
        assert_eq!(
            body.get("measurement_state").and_then(Value::as_str),
            Some("not-measured"),
            "unreachable postgres must return not-measured on {url}: {body}"
        );
        assert_eq!(
            body.get("data"),
            Some(&Value::Null),
            "unreachable postgres must not fabricate numeric 0 on {url}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn overview_all_8_apis_hydrate_from_local_postgres_when_upstream_offline(
) -> Result<(), String> {
    let st = test_state_with_local_db("http://127.0.0.1:9".to_string());
    if !st.db.is_configured() {
        return Ok(());
    }
    if st.db.query_single_readonly("SELECT 1").await.is_err() {
        return Ok(());
    }

    let app = build_router(st);

    // 1. Summary
    let (code, summary) = get_json_with_auth(&app, "/api/v4/overview/summary", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(summary.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(summary.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert_eq!(summary.get("measurement_state").and_then(Value::as_str), Some("measured"));
    assert!(
        summary
            .pointer("/data/observed_resources")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            > 0
    );
    assert!(
        summary
            .pointer("/data/audit_events")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            > 0
    );

    // 2. Dashboard
    let (code, dash) =
        get_json_with_auth(&app, "/api/v4/overview/dashboard?window=24h", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(dash.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(dash.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert!(
        dash.pointer("/data/posture/event_count")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            > 0
    );
    assert_eq!(
        dash.pointer("/data/domain_breakdown")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(4)
    );
    assert!(
        dash.pointer("/data/time_buckets")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
            > 0
    );
    let scatter = dash
        .pointer("/data/scatter_points")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing /data/scatter_points array".to_string())?;
    assert!(
        !scatter.is_empty(),
        "expected measured scatter_points from local postgres audit_log"
    );
    for pt in scatter {
        let ratio = pt
            .get("offset_ratio")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("missing offset_ratio in scatter point: {pt}"))?;
        assert!(
            (0.0..=1.0).contains(&ratio),
            "measured scatter_point offset_ratio must stay within past..=NOW (<= 1.0), got {ratio}"
        );
        let href = pt
            .get("href")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("missing href in scatter point: {pt}"))?;
        assert!(
            href.contains("?item="),
            "scatter_point href must include ?item= deep link, got {href}"
        );
        let sev_band = pt
            .get("severity_band")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("missing severity_band in scatter point: {pt}"))?;
        assert!(
            (0..=4).contains(&sev_band),
            "severity_band must be within 0..=4, got {sev_band}"
        );
        if pt.get("action_kind").and_then(Value::as_str) == Some("hil.requested") {
            if pt.get("severity").and_then(Value::as_str) == Some("low") {
                assert_eq!(
                    sev_band, 1,
                    "low-severity hil.requested must map to severity_band 1 (low), got {pt}"
                );
                if let Some(score) = pt.get("risk_score").and_then(Value::as_i64) {
                    assert!(
                        score < 80,
                        "low-severity hil.requested must never receive a fabricated high risk_score >= 80, got {score}"
                    );
                }
            }
            let rule_id = pt.get("rule_id").and_then(Value::as_str).unwrap_or("");
            let action_type = pt.get("action_type").and_then(Value::as_str).unwrap_or("");
            assert!(
                !rule_id.is_empty() && !action_type.is_empty(),
                "hil.requested scatter point must carry joined rule_id and action_type metadata: {pt}"
            );
            let target_val = pt.get("target").and_then(Value::as_str).unwrap_or("");
            assert_ne!(
                target_val, "fdai.core.hil_resume",
                "hil.requested must never collapse target to actor name fdai.core.hil_resume"
            );
        }
    }
    assert_eq!(
        dash.pointer("/data/forecast/measurement_status")
            .and_then(Value::as_str),
        Some("not-measured")
    );

    // 3. Resources with filter, search, limit, and offset pagination
    let (code, res_p1) = get_json_with_auth(
        &app,
        "/api/v4/overview/resources?limit=15&offset=0&lens=availability",
        None,
    )
    .await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(res_p1.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(res_p1.get("measurement_status").and_then(Value::as_str), Some("measured"));
    let page1_len = res_p1
        .pointer("/data/resources")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    assert!(page1_len > 0 && page1_len <= 15);

    let (code, res_p2) = get_json_with_auth(
        &app,
        "/api/v4/overview/resources?limit=15&offset=15&search=nsg",
        None,
    )
    .await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(res_p2.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert_eq!(
        res_p2.pointer("/data/filters/offset").and_then(Value::as_u64),
        Some(15)
    );

    // 4. Outcomes
    let (code, out) =
        get_json_with_auth(&app, "/api/v4/overview/outcomes?period=30d", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(out.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(out.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert_eq!(
        out.pointer("/data/unmeasured_boundaries/cost_per_event/measurement_state")
            .and_then(Value::as_str),
        Some("not-measured")
    );

    // 5. Control assurance
    let (code, ctrl) =
        get_json_with_auth(&app, "/api/v4/overview/control-assurance", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(ctrl.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(ctrl.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert_eq!(
        ctrl.pointer("/data/policy_escape_tolerance")
            .and_then(Value::as_i64),
        Some(0)
    );

    // 6. Verticals
    let (code, verts) =
        get_json_with_auth(&app, "/api/v4/overview/verticals?period=30d", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(verts.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(verts.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert_eq!(
        verts
            .pointer("/data/unattributed_policy/separated")
            .and_then(Value::as_bool),
        Some(true)
    );

    // 7. Cost governance
    let (code, cost) = get_json_with_auth(
        &app,
        "/api/v4/overview/cost-governance?surface=overview&budget=all",
        None,
    )
    .await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(cost.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(cost.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert!(
        cost.pointer("/data/receipts")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
            > 0
    );
    let budget_opts = cost
        .pointer("/data/budget_options")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    assert!(budget_opts >= 1, "expected real budget_options from postgres");
    let cost_serialized = cost.to_string();
    assert!(
        !cost_serialized.contains("prod-core-kr")
            && !cost_serialized.contains("prod-data-platform"),
        "postgres-direct cost-governance must never emit fake sample subscription names"
    );

    // 8. LLM cost
    let (code, llm) =
        get_json_with_auth(&app, "/api/v4/overview/llm-cost?range=30d", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(llm.get("source").and_then(Value::as_str), Some("postgres-direct"));
    assert_eq!(llm.get("measurement_status").and_then(Value::as_str), Some("measured"));
    assert_eq!(
        llm.pointer("/data/internal_unit_prices_disclosed")
            .and_then(Value::as_bool),
        Some(false)
    );
    assert!(
        llm.pointer("/data/models")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
            > 0
    );

    Ok(())
}

#[test]
fn overview_repo_hil_low_severity_never_fabricates_high_risk_and_extracts_resource() {
    // Low-severity HIL tag remediation must stay in band 1 (low), never synthetic high/critical
    assert_eq!(overview_repo::classify_audit_series("hil.requested"), "human");
    assert_eq!(
        overview_repo::normalize_event_severity("low", "hil.requested"),
        ("low", 1)
    );
    assert_eq!(
        overview_repo::normalize_event_severity("", "hil.requested"),
        ("low", 1)
    );
    assert_eq!(
        overview_repo::normalize_event_severity("critical", "hil.requested"),
        ("critical", 4)
    );
    assert_eq!(
        overview_repo::normalize_event_severity("", "measurement.control_loop.v1"),
        ("info", 0)
    );

    let idem = "inventory-delta:b2b49845::compute.vm.environment-tag.required::scope-ddcc51/resource-group/rg-ci/providers/microsoft.compute/virtualmachines/fdai-ci-worker-01:hil_request";
    let extracted = overview_repo::extract_resource_from_idempotency_key(idem);
    assert_eq!(
        extracted,
        "scope-ddcc51/resource-group/rg-ci/providers/microsoft.compute/virtualmachines/fdai-ci-worker-01"
    );
    assert_eq!(
        overview_repo::infer_resource_type_from_ref(&extracted, "compute.vm.environment-tag.required"),
        "compute.vm"
    );
}

#[test]
fn overview_repo_humanized_collector_and_source_labels_cover_known_codes() {
    assert_eq!(overview_repo::collector_status_label_ko("disabled"), "비활성");
    assert_eq!(overview_repo::collector_status_label_ko("enabled"), "정상 활성");
    assert_eq!(overview_repo::collector_status_label_ko("completed"), "정상 활성");
    assert_eq!(overview_repo::collector_status_label_ko("degraded"), "부분 수집");
    assert_eq!(overview_repo::collector_status_label_ko("unconfigured"), "미설정");
    assert_eq!(overview_repo::collector_status_label_ko("failed"), "오류");
    assert_eq!(overview_repo::collector_status_label_ko("unknown_xyz"), "확인 필요");

    assert_eq!(
        overview_repo::source_label_ko("focus-cost-export"),
        "Azure 비용 수집기"
    );
    assert_eq!(
        overview_repo::source_label_ko("postgres-llm-invocation"),
        "AI 호출 기록"
    );
    assert_eq!(
        overview_repo::source_label_ko("postgres-direct"),
        "실시간 운영 기록"
    );
    assert_eq!(overview_repo::source_label_ko("cost-observation"), "비용 관측 기록");
    assert_eq!(overview_repo::source_label_ko("audit_log"), "감사 기록");
    assert_eq!(overview_repo::resource_type_label_ko("subscription"), "Azure 구독");
    assert_eq!(overview_repo::resource_type_label_ko("log workspace"), "로그 분석 작업 영역");
    assert_eq!(overview_repo::resource_type_label_ko("action group"), "알림 작업 그룹");
    assert_eq!(overview_repo::resource_type_label_ko("object storage"), "스토리지 계정");

    let (p1, i1, h1) = overview_repo::resolve_audit_deep_link(
        42,
        Some("hil-req-77"),
        "corr-1",
        "human",
        "hil.requested",
    );
    assert_eq!(p1, "hil-queue");
    assert_eq!(i1, "hil-req-77");
    assert_eq!(h1, "/operations/hil-queue?item=hil-req-77");

    let (p2, i2, h2) = overview_repo::resolve_audit_deep_link(
        43,
        None,
        "corr-inc-09",
        "sre",
        "incident.detected",
    );
    assert_eq!(p2, "incidents");
    assert_eq!(i2, "corr-inc-09");
    assert_eq!(h2, "/operations/incidents?item=corr-inc-09");

    let (p3, i3, h3) = overview_repo::resolve_audit_deep_link(
        44,
        None,
        "corr-wf-12",
        "auto",
        "workflow.executed",
    );
    assert_eq!(p3, "trace");
    assert_eq!(i3, "corr-wf-12");
    assert_eq!(h3, "/evidence/trace?item=corr-wf-12");

    let (p4, i4, h4) = overview_repo::resolve_audit_deep_link(
        45,
        None,
        "",
        "auto",
        "measurement.control_loop.v1",
    );
    assert_eq!(p4, "audit");
    assert_eq!(i4, "audit:45");
    assert_eq!(h4, "/evidence/audit?item=audit%3A45");
}

#[test]
fn overview_template_locks_wave1_to_wave10_ux_perf_a11y_security_invariants() {
    // Wave 1: Closed <details> overlap guard & atomic SVG viewBox reflow helper
    assert!(TEMPLATE.contains(".ov-res-band:not([open]) > .ov-res-band-body"));
    assert!(TEMPLATE.contains("function setSvgViewBox("));

    // Wave 2: Cognitive-load diet primitives (inline status, action menu, flat subpanel)
    assert!(TEMPLATE.contains("cs-status-inline"));
    assert!(TEMPLATE.contains("cs-action-menu"));
    assert!(TEMPLATE.contains("cs-subpanel"));

    // Wave 3: Human-centered localization & zero broken unprefixed domain links
    assert!(TEMPLATE.contains("OV_RES_TYPE_KO"));
    assert!(!TEMPLATE.contains("href=\"/rules\""));
    assert!(!TEMPLATE.contains("href=\"/hil-queue\""));
    assert!(!TEMPLATE.contains("href=\"/promotion-gates\""));

    // Wave 4: Performance guards (debounce, SVG memoization, lazy panel reset, hidden-tab pause)
    assert!(TEMPLATE.contains("function ovDebounce("));
    assert!(TEMPLATE.contains("function shouldRedrawSvg("));
    assert!(TEMPLATE.contains("function ensurePanelLiveReset("));
    assert!(TEMPLATE.contains("visibilitychange"));

    // Wave 5: Interaction completeness (micro-feedback, filter count/undo, session prefs, paging lock)
    assert!(TEMPLATE.contains("function flashBtnFeedback("));
    assert!(TEMPLATE.contains("function loadOvViewPrefs("));
    assert!(TEMPLATE.contains("id=\"ovResActiveFilterChip\""));
    assert!(TEMPLATE.contains("id=\"ovResUndoResetBtn\""));
    assert!(TEMPLATE.contains("resPagingBusy"));

    // Wave 6: Floating inspector scrim safety, 5-block drawer, chat context & popstate/selectionchange
    assert!(TEMPLATE.contains("id=\"ovResInspector\" data-float-scrim=\"none\""));
    assert!(TEMPLATE.contains("data-no-float-open"));
    assert!(TEMPLATE.contains("fdaiSetInlineInspectorContent"));
    assert!(TEMPLATE.contains("function buildOverviewChatContextPrompt("));
    assert!(TEMPLATE.contains("fdai:selectionchange"));
    assert!(TEMPLATE.contains("ov-sticky-aside"));

    // Wave 7: Visualization polish (KST dedupe, crosshair, colorblind shapes, unmeasured hatch, aspect ratio)
    assert!(TEMPLATE.contains("function dedupeAxisTicks("));
    assert!(TEMPLATE.contains("function attachSvgCrosshair("));
    assert!(TEMPLATE.contains("function createScatterShapeEl("));
    assert!(TEMPLATE.contains("function highlightDashboardItem("));
    assert!(TEMPLATE.contains("cs-track-unmeasured"));
    assert!(TEMPLATE.contains("preserveAspectRatio=\"xMidYMid meet\""));

    // Wave 8: Empty state, 12s timeout recovery, Live<->Sample isolation, Stale warning & graceful catch
    assert!(TEMPLATE.contains("function buildOvEmptyStateCard("));
    assert!(TEMPLATE.contains("id=\"ovLiveErrorCallout\""));
    assert!(TEMPLATE.contains("id=\"ovLiveRetryBtn\""));
    assert!(TEMPLATE.contains("fdai:data-mode-change"));
    assert!(TEMPLATE.contains("aria-busy"));
    assert!(TEMPLATE.contains("동기화 지연 (Stale)"));

    // Wave 9: Responsive 1040px stack, dark theme tokens, focus-visible, reduced-motion & print
    assert!(TEMPLATE.contains("@media (max-width: 1040px)"));
    assert!(TEMPLATE.contains(":root[data-theme=\"dark\"] .ov-res-chip"));
    assert!(TEMPLATE.contains("@media (prefers-reduced-motion: reduce)"));
    assert!(TEMPLATE.contains(":root[data-reduced-motion=\"true\"]"));
    assert!(TEMPLATE.contains("@media print"));
    assert!(TEMPLATE.contains("break-inside: avoid;"));

    // Wave 10: SSE reconnect/drop resilience, throttled shimmer, zero Live XSS & zero href="#"
    assert!(TEMPLATE.contains("ovDroppedPulseCount"));
    assert!(TEMPLATE.contains("SSE 재연결 중"));
    assert!(TEMPLATE.contains("lastShimmerAt"));
    assert!(TEMPLATE.contains("ov-svg-crosshair-host"));
    assert!(TEMPLATE.contains("function formatAxisTick("));
    assert!(TEMPLATE.contains("id=\"ovScatterWebglCanvas\""));
    assert!(TEMPLATE.contains("id=\"ovGlLoadingOverlay\""));
    assert!(TEMPLATE.contains("data-chart-win=\"1m\""));
    assert!(TEMPLATE.contains("const ovScatterGl ="));
    assert!(!TEMPLATE.contains("id=\"ovScatterSvg\" class=\"main-chart-svg cs-ut-interactive-svg\""));
    assert!(!TEMPLATE.contains("class=\"main-chart-svg cs-ut-interactive-svg\" id=\"ovScatterSvg\""));
    assert!(!TEMPLATE.contains("href=\"#\""));

    let live_idx = TEMPLATE
        .find("/* 7. Pure-Rust Live Hydration")
        .expect("live hydration section marker must exist");
    let live_slice = &TEMPLATE[live_idx..];
    assert!(
        !live_slice.contains("innerHTML")
            && !live_slice.contains("outerHTML")
            && !live_slice.contains("insertAdjacentHTML")
            && !live_slice.contains("eval("),
        "Live overview hydration/drawer/ticker code must never use innerHTML or eval"
    );
}

#[test]
fn overview_deeplink_filter_sync_and_canonical_route_invariants() {
    // Zero legacy 308 flat paths or #tab= links inside overview.html
    for forbidden in [
        "href: \"/incidents\"",
        "href: \"/hil-queue\"",
        "href: \"/audit\"",
        "href: \"/configuration-baselines\"",
        "href: \"/cost-governance\"",
        "href: \"/code-security\"",
        "#tab=",
    ] {
        assert!(
            !TEMPLATE.contains(forbidden),
            "overview.html still contains legacy flat/hash link: {forbidden}"
        );
    }

    // Canonical routes & resources URL query filter bidirectional sync + hydration-safe ?item= deep link
    // + Component-First code highlight, chat handoff, 2-row full-width drawer header & 2-step safety bar
    for required in [
        "href: \"/operations/incidents\"",
        "href: \"/operations/hil-queue\"",
        "href: \"/evidence/audit\"",
        "href: \"/operations/configuration-baselines\"",
        "href: \"/overview/cost-governance\"",
        "href: \"/operations/code-security\"",
        "function normalizeResStatusParam(",
        "function syncResFiltersFromUrl(",
        "function syncResFiltersToUrl(",
        "FdaiUrlState",
        "unobserved",
        "liveHydratedPanels",
        "fromHydration",
        "window.fdaiCodeHighlight",
        "function buildOvCodeBlock(",
        "window.fdaiOpenChatWithPrompt",
        "drawer-head adv-drawer-head",
        "adv-drawer-title-block",
        "adv-inline-confirm",
        "id=\"ovInspCodeHost\"",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "overview.html missing deep-link/filter/UX invariant: {required}"
        );
    }
}

#[test]
fn merge_db_enrichment_fills_missing_fields_while_preserving_valid_upstream_values() {
    let mut upstream = json!({
        "filters": { "subscription": "all", "window": "15m" },
        "kpi": { "hil_pending": 7 },
        "posture": {
            "event_count": null,
            "shadow_share": 0.91,
            "enforce_share": null,
            "audit_sample": null
        },
        "signals": {
            "active_incidents": 3,
            "hil_pending": 0
        },
        "scatter_points": [],
        "timeline_meta": {
            "window": "15m",
            "forecast_status": "not-measured"
        },
        "metric_states": {
            "auto-resolution": "not-measured",
            "mttr": "measured"
        }
    });

    let db = json!({
        "azure_resources": 816,
        "observed_resources": 2221,
        "coverage_pct": 86.6,
        "time_buckets": [{ "label": "13:50", "total": 12 }],
        "recent_observations": [{ "id": "obs-1", "target": "aks-store-demo" }],
        "scatter_points": [{ "id": "journal:9379", "series": "auto" }],
        "kpi": { "hil_pending": 18, "event_count": 371 },
        "posture": {
            "event_count": 371,
            "shadow_share": 1.0,
            "enforce_share": 0.0,
            "audit_sample": { "row_count": 371 }
        },
        "signals": {
            "active_incidents": 1,
            "hil_pending": 18
        },
        "timeline_meta": {
            "window": "15m",
            "anchor_epoch_ms": 1795874374000_i64,
            "point_count": 16
        },
        "metric_states": {
            "auto-resolution": "measured",
            "mttr": "not-measured"
        }
    });

    merge_db_enrichment(&mut upstream, &db);

    // Missing / null / empty-array fields filled from PostgreSQL measured data
    assert_eq!(upstream["azure_resources"], json!(816));
    assert_eq!(upstream["observed_resources"], json!(2221));
    assert_eq!(upstream["coverage_pct"], json!(86.6));
    assert_eq!(upstream["time_buckets"].as_array().map(Vec::len), Some(1));
    assert_eq!(upstream["recent_observations"].as_array().map(Vec::len), Some(1));
    assert_eq!(upstream["scatter_points"].as_array().map(Vec::len), Some(1));
    assert_eq!(upstream["posture"]["event_count"], json!(371));
    assert_eq!(upstream["posture"]["enforce_share"], json!(0.0));
    assert_eq!(upstream["posture"]["audit_sample"]["row_count"], json!(371));
    assert_eq!(upstream["signals"]["hil_pending"], json!(18));
    assert_eq!(upstream["timeline_meta"]["anchor_epoch_ms"], json!(1795874374000_i64));
    assert_eq!(upstream["timeline_meta"]["point_count"], json!(16));
    assert_eq!(upstream["kpi"]["event_count"], json!(371));

    // Valid upstream values preserved without overwrite
    assert_eq!(upstream["kpi"]["hil_pending"], json!(7));
    assert_eq!(upstream["posture"]["shadow_share"], json!(0.91));
    assert_eq!(upstream["signals"]["active_incidents"], json!(3));

    // "not-measured" upgraded to "measured" while upstream "measured" is preserved
    assert_eq!(upstream["metric_states"]["auto-resolution"], json!("measured"));
    assert_eq!(upstream["metric_states"]["mttr"], json!("measured"));
}

#[test]
fn overview_template_enforces_wave8_invariants() {
    assert!(
        !TEMPLATE.contains('\u{2014}'),
        "overview template must not expose em-dash (U+2014)"
    );
    for legacy_term in [
        "감사 원장",
        "관측 사각지대",
        "조회 전용 투영",
        "실측 투영",
        "HIL-",
    ] {
        assert!(
            !TEMPLATE.contains(legacy_term),
            "overview template must not contain legacy term: {legacy_term}"
        );
    }
    for forbidden in ["innerHTML", "onclick="] {
        assert!(
            !TEMPLATE.contains(forbidden),
            "overview template must not contain forbidden pattern: {forbidden}"
        );
    }
    for required in [
        "font-variant-numeric: tabular-nums",
        "fdai-empty-elegant",
        "data-fdai-reltime",
        "data-fdai-nav-row=\"1\"",
        "fdai-copy-chip",
        "fdaiAnnounce",
        "fdaiSetInlineInspectorContent",
        "FdaiUrlState.set",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "overview template missing Wave 8 invariant: {required}"
        );
    }
}

#[test]
fn dashboard_v2_search_list_hex_and_inspector_regressions_are_sealed() {
    // 1. Non-destructive TreeWalker highlighter + idempotent column picker in shared shell JS
    let shell_js = crate::assets::SHARED_SHELL_JS;
    assert!(
        shell_js.contains("document.createTreeWalker(el, NodeFilter.SHOW_TEXT"),
        "fdaiHighlightText must highlight text nodes non-destructively via TreeWalker"
    );
    assert!(
        shell_js.contains("data-col-picker-key"),
        "fdaiAttachColumnPicker must deduplicate column picker wraps by key"
    );
    assert!(
        shell_js.contains("return window.innerWidth >= 1100;"),
        "desktop split-dock inspector must activate at >= 1100px"
    );

    // 2. Inspector header shows resource group (not subscription ID) + plain Korean title
    assert!(
        TEMPLATE.contains("리소스 그룹: ${shortRg}"),
        "ovInspSub must display resource group rather than subscription ID"
    );
    assert!(
        TEMPLATE.contains("확인 결과 및 다음 행동"),
        "resources inspector must use plain Korean heading"
    );
    assert!(
        !TEMPLATE.contains("관측 근거 및 다음 행동"),
        "resources inspector must not retain generic '관측 근거' heading"
    );
    for forbidden_preset in ["data-res-preset", "SREGym VM", "CyberGym VM"] {
        assert!(
            !TEMPLATE.contains(forbidden_preset),
            "resources panel must not expose hardcoded benchmark preset UI: {forbidden_preset}"
        );
    }

    // 3. True axial-spiral honeycomb cluster tiles in resources (regular hexagon clip-path + spiral packing)
    assert!(
        TEMPLATE.contains("clip-path: polygon(50% 0%, 100% 25%, 100% 75%, 50% 100%, 0% 75%, 0% 25%)"),
        "hex honeycomb tiles must render regular hexagons via CSS clip-path polygon"
    );
    assert!(
        TEMPLATE.contains("ov-hex-stage") && TEMPLATE.contains("data-hex-q"),
        "hex honeycomb wall must pack tiles outward in an axial spiral cluster, never a flat line"
    );
    assert!(
        !TEMPLATE.contains("id=\"ovResStatusFilter\""),
        "duplicate status dropdown must be removed in favor of KPI quick-filter chips"
    );

    // 4. Unified Header Search ("검색") + All-Domain Resource Autocomplete (.cs-ac-menu)
    assert!(
        shell_js.contains("id=\"fdaiQuickJumpBtn\" aria-label=\"통합 검색 (Ctrl+K)\"><span>검색</span>"),
        "header search pill must be labeled '검색' instead of '메뉴 검색'"
    );
    assert!(
        shell_js.contains("cmd-row cs-ac-item") && shell_js.contains("fdaiMountAllResourceAutocompletes"),
        "global search palette and all resource search inputs must share icon-rich .cs-ac-item autocomplete"
    );
    for sel in [
        "#ovResSearch",
        "#incSearchInput",
        "#incNewResource",
        "#hilSearchInput",
        "#bgSearchInput",
        "#bgResourceInput",
        "#evAuditSearch",
        "#evRcaCaseSearch",
        "#agSearchInput",
        "#linResSearch",
        "#fdaiOntologyKgSearch",
        "#govScopeSearch",
        "#scopeDraftRg",
        "#govRuleSearch",
        "#slIamUserScopeCustom",
        "#slIamReqScopeCustom",
        "#slMemorySearch",
    ] {
        assert!(
            shell_js.contains(sel),
            "RESOURCE_SEARCH_SELECTORS missing resource search input: {sel}"
        );
    }

    // 5. Red-Team 56-axis hardening invariants (IME guard, AbortError, zero-silent-drop, ARIA 1.2, 1-layer Escape)
    for required_guard in [
        "csAcMenuSeq",
        "not-measured",
        "AbortError",
        "safeAcIconSrc",
        "isComposing",
        "aria-activedescendant",
        "activeAcRegistry",
        "autoSelectFirstOnEnter",
        "[data-resource-autocomplete=\"1\"]",
        "document.querySelector(\".cs-ac-menu:not([hidden])\")",
        "RG_SCOPE_INPUT_IDS",
    ] {
        assert!(
            shell_js.contains(required_guard),
            "unified resource autocomplete missing red-team guard: {required_guard}"
        );
    }
}

#[test]
fn clean_resource_subpath_encoding_preserves_slashes_and_rejects_traversal() {
    let raw = "scope-ddcc51d93c16973d/resource-group/rg-fdai-sre-lab-wus3/providers/microsoft.containerservice/managedclusters/aks-store-demo";
    assert_eq!(
        encode_resource_subpath_segments(raw).as_deref(),
        Some(raw),
        "canonical scope/provider resource paths must remain readable without %2F"
    );
    assert_eq!(
        encode_resource_subpath_segments("scope-1/resource-group/rg demo/aks 01").as_deref(),
        Some("scope-1/resource-group/rg%20demo/aks%2001"),
        "spaces inside segments must be percent-encoded while keeping / literal"
    );
    for bad in [
        "",
        "/",
        "/leading/slash",
        "scope-1/../etc/passwd",
        "scope-1/./hidden",
        "scope-1//double-slash",
        "scope-1/bad\\slash",
        "scope-1/bad?query",
        "scope-1/bad#hash",
        "scope-1/bad\nctrl",
    ] {
        assert_eq!(
            encode_resource_subpath_segments(bad),
            None,
            "malformed resource subpath must be rejected: {bad:?}"
        );
    }
    let oversized = format!("scope-1/{}", "a".repeat(520));
    assert_eq!(encode_resource_subpath_segments(&oversized), None);
}

#[tokio::test]
async fn overview_clean_resource_routes_serve_resources_and_redirect_aliases() {
    let app = build_router(test_state_with_url("http://127.0.0.1:1".into()));
    let resource_path = "scope-ddcc51d93c16973d/resource-group/rg-fdai-sre-lab-wus3/providers/microsoft.containerservice/managedclusters/aks-store-demo";

    // 1. Canonical Azure Portal-style clean path serves resources SSR shell directly (200 OK)
    let clean_uri = format!("/overview/resources/resource/{resource_path}?q=aks-store-demo&view=list");
    let (status, html) = get_text(&app, &clean_uri).await.expect("clean resource route");
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("\"defaultPanel\":\"resources\"")
            || html.contains("\"defaultPanel\": \"resources\""),
        "clean resource path must bootstrap resources as default panel"
    );

    // 2. Short Azure-style /resource/... and legacy /overview/dashboard-v2/resource/... aliases
    //    redirect permanently (308) preserving query params without %2F
    for alias_uri in [
        format!("/resource/{resource_path}?q=aks-store-demo&view=list"),
        format!("/overview/dashboard-v2/resource/{resource_path}?q=aks-store-demo&view=list"),
    ] {
        let req = Request::builder()
            .uri(&alias_uri)
            .body(Body::empty())
            .expect("alias req");
        let resp = app.clone().oneshot(req).await.expect("alias resp");
        assert_eq!(
            resp.status(),
            StatusCode::PERMANENT_REDIRECT,
            "alias {alias_uri} must return 308 Permanent Redirect"
        );
        let loc = resp
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert_eq!(loc, clean_uri);
        assert!(!loc.contains("%2F") && !loc.contains("%2f"));
    }

    // 3. Path traversal attempts are rejected with 400 Bad Request
    for bad_uri in [
        "/overview/resources/resource/..%2F..%2Fetc%2Fpasswd",
        "/overview/dashboard-v2/resource/..%2F..%2Fetc%2Fpasswd",
        "/resource/..%2Fevil",
    ] {
        let (bad_status, _) = get_text(&app, bad_uri).await.expect("bad path resp");
        assert_eq!(bad_status, StatusCode::BAD_REQUEST, "must reject {bad_uri}");
    }
}
