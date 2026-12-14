use super::*;
use crate::build_router;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use std::path::PathBuf;
use tower::ServiceExt;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn test_state(operator_url: &str) -> AppState {
    let mut st = AppState::from_repo_root(repo_root(), operator_url.to_string());
    st.db = crate::db::DbHandle::from_dsn_opt(None, false);
    st
}

fn test_state_with_dsn(operator_url: &str, dsn: &str) -> AppState {
    let mut st = AppState::from_repo_root(repo_root(), operator_url.to_string());
    st.db = crate::db::DbHandle::from_dsn_opt(Some(dsn), false);
    st
}

async fn get_raw(app: &Router, uri: &str) -> Option<(StatusCode, HeaderMap, String)> {
    let req = Request::builder().uri(uri).body(Body::empty()).ok()?;
    let resp = app.clone().oneshot(req).await.ok()?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.ok()?.to_bytes();
    let text = String::from_utf8(bytes.to_vec()).ok()?;
    Some((status, headers, text))
}

async fn get_json_val(app: &Router, uri: &str) -> Option<(StatusCode, HeaderMap, Value)> {
    let (status, headers, text) = get_raw(app, uri).await?;
    let val = serde_json::from_str::<Value>(&text).ok()?;
    Some((status, headers, val))
}

#[test]
fn labs_panel_ids_match_exact_eight_panels() {
    assert_eq!(
        panel_ids(),
        &[
            "labs",
            "aks-commerce",
            "assurance-twin",
            "forecast-learning",
            "conversation-assurance",
            "context-selection-comparisons",
            "agent-gateway",
            "threat-map",
            "components-overview",
            "components-drawer",
            "components-actions",
            "components-data",
            "components-chat",
            "components-visuals",
        ]
    );
    assert!(TEMPLATE.contains("data-panel-id=\"threat-map\""));
    assert!(TEMPLATE.contains("id=\"opsThreatMapWebglCanvas\""));
    assert!(TEMPLATE.contains("data-panel-id=\"components-overview\""));
    assert!(TEMPLATE.contains("data-panel-id=\"components-drawer\""));
}

#[test]
fn labs_percent_encode_preserves_safe_chars_and_escapes_special_bytes() {
    assert_eq!(
        percent_encode_query_component("owner/infra#412?a=1&b=2"),
        "owner%2Finfra%23412%3Fa%3D1%26b%3D2"
    );
    assert_eq!(
        percent_encode_query_component("review-key_1.0~ok"),
        "review-key_1.0~ok"
    );
}

#[test]
fn labs_parse_aks_service_id_and_validate_review_key_enforce_guards() {
    assert_eq!(
        parse_aks_service_id(Some("catalog-browse")),
        Ok("catalog-browse")
    );
    assert_eq!(
        parse_aks_service_id(Some("order-fulfillment")),
        Ok("order-fulfillment")
    );
    assert_eq!(parse_aks_service_id(None), Ok("order-fulfillment"));
    assert!(parse_aks_service_id(Some("../evil?x=1")).is_err());

    assert_eq!(
        validate_review_key("owner/infra#412"),
        Ok("owner/infra#412")
    );
    assert!(validate_review_key("../etc/passwd").is_err());
    assert!(validate_review_key("owner\\infra#1").is_err());
    assert!(validate_review_key("owner\n#1").is_err());
    let too_long = "a".repeat(MAX_REVIEW_KEY_LEN + 1);
    assert!(validate_review_key(&too_long).is_err());
}

#[tokio::test]
async fn labs_page_renders_labs_as_default_panel_with_sandbox_bootstrap() {
    let app = build_router(test_state("http://127.0.0.1:1"));
    let res = get_raw(&app, "/labs").await;
    assert!(res.is_some(), "GET /labs failed");
    if let Some((status, _headers, html)) = res {
        let html = crate::shell::domain_contract_document("labs", &html);
        assert_eq!(status, StatusCode::OK);
        assert!(
            html.contains("\"defaultPanel\":\"labs\""),
            "bootstrap defaultPanel must be labs"
        );
        assert!(
            html.contains("\"isolatedSandbox\":true"),
            "bootstrap must mark isolatedSandbox=true"
        );
        assert!(
            html.contains("lab-sandbox"),
            "HTML must declare lab-sandbox isolation boundary"
        );
        assert!(html.contains("data-panel-id=\"labs\""));
        assert!(
            html.contains("id=\"slLiveBoundaryBar\""),
            "/labs template must include #slLiveBoundaryBar for live pulse telemetry"
        );
        assert!(
            html.contains("fdai:live-pulse"),
            "/labs template must subscribe to fdai:live-pulse SSE events"
        );
        assert!(
            html.contains("fdai:data-mode-change"),
            "/labs template must subscribe to fdai:data-mode-change for Live/Sample switching"
        );
        assert!(
            html.contains("fdaiV4Humanize"),
            "/labs template must integrate shared fdaiV4Humanize adapter"
        );
        assert!(
            html.contains("fdaiV4Selection"),
            "/labs template must integrate shared fdaiV4Selection deep-link API"
        );
        assert!(
            html.contains("fdaiV4Shimmer"),
            "/labs template must integrate shared fdaiV4Shimmer for live pulse emphasis"
        );
        assert!(
            html.contains("fdai-svg-live-ring"),
            "/labs template must render fdai-svg-live-ring on active live topology/chart indicators"
        );
        assert!(
            html.contains("id=\"slAksTransTable\""),
            "/labs template must render individual AKS state transition records table"
        );
        assert!(
            html.contains("drawer-tech-details"),
            "/labs template must isolate technical identifiers inside collapsible drawer-tech-details"
        );
        assert!(
            !html.contains(".innerHTML"),
            "/labs template must not assign innerHTML (XSS guard)"
        );
        assert!(
            !html.contains("data-panel-id=\"settings-general\""),
            "/labs template must not mount settings-general as first panel"
        );
        assert!(
            html.contains("<title>FDAI 운영 콘솔 · 실험실</title>"),
            "/labs page title must be standardized to FDAI 운영 콘솔: 실험실"
        );
        let ssr_markup = TEMPLATE.split("<script").next().unwrap_or("");
        for leaked in [
            "lab-run-1126-01",
            "owner/infra#412",
            "Rev #4812",
            "ECE 0.031",
            "turn_8841c",
            "eval-ctx-1125-04",
            "hybrid-vector-v2",
            "복구 19초",
            "8 / 8 (평균 19초)",
            "120문항",
            "94.2% (162 / 172)",
            "4,820 tok",
            "orders-api",
            "compute.vm-scale-set",
            "Pure-Rust",
        ] {
            assert!(
                !ssr_markup.contains(leaked),
                "/labs SSR markup must not leak sample literal `{leaked}` in default Live mode"
            );
        }
    }
}

#[tokio::test]
async fn labs_rejects_invalid_service_id_and_unsafe_review_keys_with_400() {
    let app = build_router(test_state("http://127.0.0.1:1"));
    let long_review = "r".repeat(MAX_REVIEW_KEY_LEN + 8);
    let bad_uris = [
        "/api/v4/labs/aks-commerce?service_id=unknown-service".to_string(),
        "/api/v4/labs/assurance-twin?review=..%2Fsecret".to_string(),
        "/api/v4/labs/assurance-twin?review=owner%5Cbad".to_string(),
        format!("/api/v4/labs/assurance-twin?review={long_review}"),
    ];
    for uri in bad_uris {
        let res = get_json_val(&app, &uri).await;
        assert!(res.is_some(), "GET {uri} did not return JSON");
        if let Some((status, headers, body)) = res {
            assert_eq!(status, StatusCode::BAD_REQUEST, "expected 400 on {uri}");
            assert_eq!(body["reason_code"], "invalid_query_parameter");
            assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
            assert_eq!(
                headers
                    .get("x-fdai-sandbox-scope")
                    .and_then(|v| v.to_str().ok()),
                Some("lab-sandbox")
            );
            assert_eq!(
                headers
                    .get(header::CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok()),
                Some("no-store")
            );
        }
    }
}

#[tokio::test]
async fn labs_all_six_apis_return_not_measured_isolation_and_security_headers_when_offline() {
    let app = build_router(test_state("http://127.0.0.1:1"));
    for (uri, expected_panel) in [
        ("/api/v4/labs/summary", "labs"),
        ("/api/v4/labs/aks-commerce", "aks-commerce"),
        (
            "/api/v4/labs/aks-commerce?service_id=catalog-browse",
            "aks-commerce",
        ),
        ("/api/v4/labs/assurance-twin", "assurance-twin"),
        (
            "/api/v4/labs/assurance-twin?review=owner/infra%23412",
            "assurance-twin",
        ),
        ("/api/v4/labs/forecast-learning", "forecast-learning"),
        (
            "/api/v4/labs/conversation-assurance",
            "conversation-assurance",
        ),
        (
            "/api/v4/labs/context-comparisons",
            "context-selection-comparisons",
        ),
    ] {
        let res = get_json_val(&app, uri).await;
        assert!(res.is_some(), "GET {uri} did not return valid JSON");
        if let Some((status, headers, body)) = res {
            assert_eq!(status, StatusCode::OK, "expected 200 on {uri}");
            assert_eq!(body["domain"], "labs", "domain mismatch on {uri}");
            assert_eq!(body["panel"], expected_panel, "panel mismatch on {uri}");
            assert_eq!(body["schema_version"], SCHEMA_VERSION);
            assert_eq!(
                body["measurement_state"], "not-measured",
                "offline upstream must return not-measured on {uri}"
            );
            assert_eq!(body["reason_code"], "upstream_unreachable");
            assert!(
                body["data"].is_null(),
                "not-measured response must keep data=null on {uri}"
            );
            assert_eq!(body["isolation"]["dev_only"], true);
            assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
            assert_eq!(body["isolation"]["production_subscription_link"], "blocked");
            assert_eq!(body["isolation"]["mutation_authority"], "none");
            assert_eq!(body["isolation"]["side_effects"], 0);
            assert_eq!(
                headers
                    .get(header::CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok()),
                Some("no-store")
            );
            assert_eq!(
                headers
                    .get(header::X_CONTENT_TYPE_OPTIONS)
                    .and_then(|v| v.to_str().ok()),
                Some("nosniff")
            );
            assert_eq!(
                headers
                    .get("x-fdai-sandbox-scope")
                    .and_then(|v| v.to_str().ok()),
                Some("lab-sandbox")
            );
            assert_eq!(
                headers
                    .get("x-fdai-mutation-authority")
                    .and_then(|v| v.to_str().ok()),
                Some("none")
            );
        }
    }
}

#[tokio::test]
async fn labs_all_six_apis_return_measured_when_mock_upstream_responds_200() {
    let mock_upstream = Router::new()
        .route(
            "/system/data-sources",
            get(|| async { Json(json!({ "sources": ["arg", "aks"], "healthy": 2 })) }),
        )
        .route(
            "/aks-commerce/overview",
            get(|Query(q): Query<AksCommerceQuery>| async move {
                Json(json!({
                    "service_id": q.service_id.unwrap_or_else(|| "order-fulfillment".to_string()),
                    "status": "healthy"
                }))
            }),
        )
        .route(
            "/assurance-twin/posture",
            get(|| async { Json(json!({ "revision": "graph-rev-4812", "reports": 3 })) }),
        )
        .route(
            "/assurance-twin/reviews",
            get(|| async { Json(json!({ "reviews": [{ "key": "owner/infra#412" }] })) }),
        )
        .route(
            "/assurance-twin/review",
            get(|Query(q): Query<AssuranceTwinQuery>| async move {
                Json(json!({ "review": q.review, "verdict": "needs_review" }))
            }),
        )
        .route(
            "/forecast-learning",
            get(|| async { Json(json!({ "ece": 0.031, "closure_completeness": 0.942 })) }),
        )
        .route(
            "/conversation-assurance",
            get(|| async { Json(json!({ "total_turns": 120, "hard_zero_fail": 0 })) }),
        )
        .route(
            "/context-selection-comparisons",
            get(|| async { Json(json!({ "evaluations": 16, "omissions": 0 })) }),
        );

    let listener_res = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    assert!(
        listener_res.is_ok(),
        "failed to bind ephemeral mock upstream"
    );
    if let Ok(listener) = listener_res {
        let addr_res = listener.local_addr();
        assert!(addr_res.is_ok(), "failed to read mock upstream addr");
        if let Ok(addr) = addr_res {
            let server_handle = tokio::spawn(async move {
                let _ = axum::serve(listener, mock_upstream).await;
            });

            let app = build_router(test_state(&format!("http://{addr}")));

            let checks = [
                ("/api/v4/labs/summary", "labs"),
                (
                    "/api/v4/labs/aks-commerce?service_id=catalog-browse",
                    "aks-commerce",
                ),
                (
                    "/api/v4/labs/assurance-twin?review=owner/infra%23412",
                    "assurance-twin",
                ),
                ("/api/v4/labs/forecast-learning", "forecast-learning"),
                (
                    "/api/v4/labs/conversation-assurance",
                    "conversation-assurance",
                ),
                (
                    "/api/v4/labs/context-comparisons",
                    "context-selection-comparisons",
                ),
            ];

            for (uri, expected_panel) in checks {
                let res = get_json_val(&app, uri).await;
                assert!(res.is_some(), "GET {uri} failed against mock upstream");
                if let Some((status, headers, body)) = res {
                    assert_eq!(status, StatusCode::OK, "non-200 on {uri}");
                    assert_eq!(body["source"], "operator-service");
                    assert_eq!(body["schema_version"], SCHEMA_VERSION);
                    assert_eq!(body["panel"], expected_panel);
                    assert_eq!(body["measurement_state"], "measured");
                    assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
                    assert!(!body["data"].is_null(), "measured data null on {uri}");
                    assert_eq!(
                        headers
                            .get("x-fdai-sandbox-scope")
                            .and_then(|v| v.to_str().ok()),
                        Some("lab-sandbox")
                    );
                }
            }

            if let Some((_, _, aks_body)) =
                get_json_val(&app, "/api/v4/labs/aks-commerce?service_id=catalog-browse").await
            {
                assert_eq!(aks_body["service_id"], "catalog-browse");
                assert_eq!(aks_body["data"]["service_id"], "catalog-browse");
            }
            if let Some((_, _, twin_body)) =
                get_json_val(&app, "/api/v4/labs/assurance-twin?review=owner/infra%23412").await
            {
                assert_eq!(twin_body["data"]["posture"]["revision"], "graph-rev-4812");
                assert_eq!(twin_body["data"]["detail"]["review"], "owner/infra#412");
                assert_eq!(twin_body["data"]["detail"]["verdict"], "needs_review");
            }

            server_handle.abort();
        }
    }
}

#[tokio::test]
async fn labs_all_six_apis_fall_back_honestly_when_db_dsn_unreachable() {
    let app = build_router(test_state_with_dsn(
        "http://127.0.0.1:1",
        "postgresql://fdai:fdai@127.0.0.1:1/fdai",
    ));
    for (uri, expected_panel) in [
        ("/api/v4/labs/summary", "labs"),
        ("/api/v4/labs/aks-commerce", "aks-commerce"),
        ("/api/v4/labs/assurance-twin", "assurance-twin"),
        ("/api/v4/labs/forecast-learning", "forecast-learning"),
        (
            "/api/v4/labs/conversation-assurance",
            "conversation-assurance",
        ),
        (
            "/api/v4/labs/context-comparisons",
            "context-selection-comparisons",
        ),
    ] {
        let res = get_json_val(&app, uri).await;
        assert!(res.is_some(), "GET {uri} did not return valid JSON");
        if let Some((status, headers, body)) = res {
            assert_eq!(status, StatusCode::OK, "expected 200 on {uri}");
            assert_eq!(body["panel"], expected_panel);
            assert_eq!(body["measurement_state"], "not-measured");
            assert_eq!(body["measurement_status"], "not-measured");
            assert!(body["data"].is_null());
            assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
            assert_eq!(
                headers
                    .get("x-fdai-sandbox-scope")
                    .and_then(|v| v.to_str().ok()),
                Some("lab-sandbox")
            );
        }
    }
}

#[tokio::test]
async fn labs_postgres_direct_envelope_preserves_sandbox_isolation_and_status_fields() {
    let resp = build_measured_response_with_source(
        "postgres-direct",
        "labs",
        "/system/data-sources",
        json!({ "measurement_status": "measured", "transition_batch_count": 885 }),
        vec![("panel_count", json!(6))],
    );
    assert_eq!(resp.status(), StatusCode::OK);
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map(|c| c.to_bytes())
        .unwrap_or_default();
    let parsed = serde_json::from_slice::<Value>(&bytes).ok();
    assert!(parsed.is_some());
    if let Some(body) = parsed {
        assert_eq!(body["source"], "postgres-direct");
        assert_eq!(body["measurement_state"], "measured");
        assert_eq!(body["measurement_status"], "measured");
        assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
        assert_eq!(body["isolation"]["mutation_authority"], "none");
        assert_eq!(body["data"]["transition_batch_count"], 885);
        assert_eq!(
            headers
                .get("x-fdai-sandbox-scope")
                .and_then(|v| v.to_str().ok()),
            Some("lab-sandbox")
        );
        assert_eq!(
            headers
                .get("x-fdai-mutation-authority")
                .and_then(|v| v.to_str().ok()),
            Some("none")
        );
    }
}

#[test]
fn labs_summary_db_enrichment_preserves_upstream_sources_and_fills_module_metrics() {
    let mut upstream = json!({
        "surface": "read-data-sources",
        "sources": [{ "key": "incidents", "availability": "available" }]
    });
    let db_val = json!({
        "source": "postgres-direct",
        "measurement_status": "measured",
        "ontology_resource_count": 2221,
        "transition_batch_count": 885,
        "rule_count": 52,
        "module_metrics": {
            "aks-commerce": { "badge": "전환 35건", "badge_tone": "tone-live" }
        },
        "recent_runs": [{ "run_id": "twin-rev-60" }]
    });
    merge_db_enrichment(&mut upstream, &db_val);
    assert_eq!(upstream["surface"], "read-data-sources");
    assert!(upstream["sources"].is_array());
    assert_eq!(upstream["ontology_resource_count"], 2221);
    assert_eq!(upstream["transition_batch_count"], 885);
    assert_eq!(
        upstream["module_metrics"]["aks-commerce"]["badge"],
        "전환 35건"
    );
    assert!(upstream.get("source").is_none());
}

#[test]
fn labs_template_enforces_local_clock_humanizers_and_honest_visuals() {
    let ssr_markup = TEMPLATE.split("<script").next().unwrap_or("");
    let body_markup = ssr_markup.split("<body").nth(1).unwrap_or("");
    assert!(
        body_markup.contains("(KST)"),
        "labs heatmap and time labels must use local KST timezone"
    );
    assert!(
        !body_markup.contains("(UTC+9)"),
        "labs template must standardize on (KST) instead of (UTC+9)"
    );
    assert!(
        !body_markup.contains("((") && !body_markup.contains("))"),
        "labs SSR body markup must not contain double parentheses"
    );
    assert!(
        !TEMPLATE.contains("투명 프로즈"),
        "labs template must not contain awkward translationese"
    );
    for required_id in [
        "slHmLegend1",
        "slHmLegend2",
        "slHmLegend3",
        "slTwinImpactMeta",
    ] {
        assert!(
            body_markup.contains(&format!("id=\"{required_id}\"")),
            "labs template must include #{required_id}"
        );
    }
    for fn_name in [
        "localClock",
        "ruleId",
        "remediationAction",
        "severity",
        "localizeIsoTimestamps",
    ] {
        assert!(
            TEMPLATE.contains(fn_name),
            "labs template must wire fdaiV4Humanize.{fn_name}"
        );
    }
}

#[test]
fn labs_template_round2_ux_polish_and_shared_primitives_contract() {
    let ssr_markup = TEMPLATE.split("<script").next().unwrap_or("");
    let style_block = ssr_markup
        .split("<style>")
        .nth(1)
        .and_then(|s| s.split("</style>").next())
        .unwrap_or("");
    let body_markup = ssr_markup.split("<body").nth(1).unwrap_or("");

    assert!(
        !ssr_markup.contains("sl-iso-bar"),
        "redundant per-panel .sl-iso-bar must be removed from labs template"
    );
    for required_id in [
        "slIsoSummaryCard",
        "slRunsFilterGroup",
        "slChaosLiveCard",
        "slChaosSwitchSampleBtn",
        "slChaosSampleControls",
        "slSlo1Primary",
        "slSlo2Primary",
        "slTwinSearch",
        "slTwinFilterGroup",
        "slCalCrosshair",
        "slRubricLabel1",
        "slRubricLabel2",
        "slRubricLabel3",
        "slRubricLabel4",
        "slDisputeDetails",
        "slAbDeltaStrip",
        "slAbKpiAcc",
        "slAbKpiTok",
        "slAbKpiMiss",
        "slAbBaseTrack",
        "slAbCandTrack",
    ] {
        assert!(
            body_markup.contains(&format!("id=\"{required_id}\"")),
            "labs template must include #{required_id}"
        );
    }
    for shared_cls in [
        "cs-sticky-aside",
        "cs-diff-line-neutral",
        "cs-track-unmeasured",
        "cs-flow-arrow",
        "cs-subpanel",
    ] {
        assert!(
            TEMPLATE.contains(shared_cls),
            "labs template must use shared CSS primitive .{shared_cls}"
        );
    }
    assert!(
        !body_markup.contains("<details class=\"cs-disclosure\" id=\"slConvAgentDisclosure\" open"),
        "conversation-assurance model summary disclosure must be collapsed by default"
    );
    assert!(
        !style_block.contains("border-left:"),
        "labs scoped CSS must never add left accent borders"
    );
    for line in style_block.lines() {
        let trimmed = line.trim();
        if trimmed.contains("border-top:") {
            assert!(
                trimmed.contains("var(--cs-hairline"),
                "labs scoped CSS border-top must be a neutral hairline only, found: {trimmed}"
            );
        }
    }
}

#[test]
fn labs_template_wave1_zero_overlap_typography_and_alignment_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let style_block = ssr
        .split("<style>")
        .nth(1)
        .and_then(|s| s.split("</style>").next())
        .unwrap_or("");

    // R001: collapsed <details> bodies must be display:none and hidden by default to avoid
    // Chromium content-visibility bounding-box overlap with following sections.
    assert!(
        style_block.contains("details:not([open]) > :not(summary)"),
        "collapsed details selector must explicitly hide non-summary children"
    );
    assert!(
        style_block.contains("display: none !important;"),
        "collapsed details rule must use display: none !important"
    );
    assert!(
        ssr.contains("<div class=\"disc-body\" hidden>"),
        "conversation-assurance model disclosure body must start hidden"
    );
    assert!(
        TEMPLATE.contains("function syncDisclosureBodies("),
        "labs script must sync hidden state on details toggle"
    );
    assert!(
        !TEMPLATE.contains("\"티어\""),
        "conversation-assurance Live header must consistently use 단계 instead of 티어"
    );

    // R002/R003/R006/R007: width caps, expanded SVG viewBox, tabular-nums, keep-all.
    for required in [
        "viewBox=\"0 0 580 248\"",
        "#slTwinPrSelect {",
        "max-width: min(360px, 100%);",
        "font-variant-numeric: tabular-nums;",
        "word-break: keep-all;",
        "class=\"sl-table-num\"",
        "function syncTableColumnAlignment(",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 1 hardening contract: {required}"
        );
    }

    // R010: no font-size strictly below 12px anywhere in SSR markup or scoped CSS.
    for line in ssr.lines() {
        let mut rest = line;
        while let Some(idx) = rest.find("font-size:") {
            let after = rest[idx + "font-size:".len()..].trim_start();
            let num_str: String = after
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let (Ok(px), true) = (
                num_str.parse::<f64>(),
                after[num_str.len()..].starts_with("px"),
            ) {
                assert!(
                    px >= 12.0,
                    "labs template font-size must be >= 12px, found {px}px in: {line}"
                );
            }
            rest = &rest[idx + "font-size:".len()..];
        }
    }
}

#[test]
fn labs_template_wave2_cognitive_diet_and_heatmap_delegation_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

    // R011: Badge diet — use low-noise .cs-status-inline for tables, legends, and cards.
    let ssr_badge_count = body_markup.matches("cs-badge").count();
    assert!(
        ssr_badge_count <= 12,
        "SSR cs-badge count should be drastically trimmed (<=12), found {ssr_badge_count}"
    );
    assert!(
        body_markup.matches("cs-status-inline").count() >= 20,
        "labs SSR must adopt low-noise .cs-status-inline across cards, legends, and summaries"
    );
    assert!(
        TEMPLATE.contains("function makeInlineStatusSpan("),
        "table status cells must use makeInlineStatusSpan"
    );

    // R012: 84-cell forecast heatmap uses delegated role="gridcell" (.sl-hm-cell), never 84 <button>s.
    assert!(
        !TEMPLATE.contains("sl-hm-btn"),
        "forecast heatmap must not use per-cell .sl-hm-btn buttons"
    );
    assert!(
        TEMPLATE.contains("cell.setAttribute(\"role\", \"gridcell\")")
            && TEMPLATE.contains("hmGrid.dataset.slDelegated"),
        "forecast heatmap must use role=gridcell with delegated container listeners"
    );

    // R014: Cap repeated lab-sandbox mentions in SSR chrome.
    let sandbox_mentions = body_markup.matches("lab-sandbox").count();
    assert!(
        (1..=5).contains(&sandbox_mentions),
        "SSR lab-sandbox mentions should be concise (1..=5), found {sandbox_mentions}"
    );

    // R016/R017/R019/R020: progressive table row cap, no dashed SLO border, collapsible AKS tech details, beginner-friendly labels.
    for required in [
        "function applyTableRowCap(",
        "id=\"slRunsMoreBar\"",
        "id=\"slTwinMoreBar\"",
        "id=\"slConvMoreBar\"",
        "id=\"slAbMoreBar\"",
        "id=\"slTwinImpactMeta\"",
        "예측 +1~2h",
        "변경 사전 검증 · 적용 전/후 정책 비교",
        "기준 정책 (A)",
        "후보 정책 (B)",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 2 contract item: {required}"
        );
    }
    assert!(
        !ssr.contains(".sl-slo-box.is-unmeasured { border-style: dashed; }"),
        "unmeasured SLO card should avoid noisy dashed border"
    );
}

#[test]
fn labs_template_wave3_human_centered_korean_and_zero_jargon_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

    // R021-R024: Humanization & redaction helpers wired into display output.
    for fn_name in [
        "function cleanParens(",
        "function redactMachineIds(",
        "function humanizeSlugLabel(",
        "function humanizeDisplayText(",
    ] {
        assert!(
            TEMPLATE.contains(fn_name),
            "labs template must wire Wave 3 helper: {fn_name}"
        );
    }

    // R022/R025/R030: Zero raw ML/DB jargon or English token abbreviations in SSR visible markup.
    for forbidden in [
        "Calibration",
        "(Outbox)",
        "시맨틱 턴",
        "포스처",
        "불변식",
        "평균 입력 tok",
        "평균 출력 tok",
        "Live: 미측정 (not-measured)",
    ] {
        assert!(
            !body_markup.contains(forbidden),
            "labs SSR body must not expose jargon or raw abbreviation: {forbidden}"
        );
    }

    // R027/R030: Operator-friendly, action-oriented labels consistently used across all 6 panels.
    for required in [
        "3단계 안전 장애 모의훈련",
        "Sample 모드에서 장애 모의훈련 체험하기",
        "예측 정확도 검증 곡선",
        "참조 정보 선택 정책 비교 (A/B)",
        "평가 결과 검토 의견 남기기",
        "세션 의견 추가",
        "평균 입력 토큰",
        "평균 출력 토큰",
        "로컬 영구 저장소",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 3 human-centered Korean term: {required}"
        );
    }
}

#[test]
fn labs_template_wave4_perf_debounce_abort_lazy_and_delegation_contract() {
    for required in [
        "function debounce(",
        "debouncedFilterTwin = debounce(",
        "filterConv();",
        "filterAbRows();",
        "function delegateTableRows(",
        "delegateTableRows(\"slRecentRunsTable\"",
        "delegateTableRows(\"slAksSignalTable\"",
        "delegateTableRows(\"slAksTransTable\"",
        "delegateTableRows(\"slTwinPrTable\"",
        "delegateTableRows(\"slConvTable\"",
        "delegateTableRows(\"slAbTable\"",
        "new AbortController()",
        "lastLabPulseSig",
        "pendingPulseWhileHidden",
        "visibilitychange",
        "pendingPanelRender",
        "cachedCalRect",
        "window.requestAnimationFrame(",
        "{ passive: true }",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 4 performance contract: {required}"
        );
    }
    assert!(
        !TEMPLATE.contains("bindRowKeyActivation(tr,"),
        "dynamic table rows must use delegated tbody listeners instead of per-row listeners"
    );
}

#[test]
fn labs_template_wave5_interaction_sort_csv_keyboard_and_race_guard_contract() {
    for required in [
        "data-sortable=\"text\"",
        "data-sortable=\"num\"",
        "aria-sort=\"none\"",
        "function initSortableTables(",
        "function exportTableToCsv(",
        "function csvCellSafe(",
        "id=\"slRunsCsvBtn\"",
        "id=\"slTwinCsvBtn\"",
        "id=\"slConvCsvBtn\"",
        "id=\"slAbCsvBtn\"",
        "id=\"slRunsActiveFilterBtn\"",
        "id=\"slTwinActiveFilterBtn\"",
        "id=\"slConvActiveFilterBtn\"",
        "id=\"slAbActiveFilterBtn\"",
        "id=\"slDisputeSubmitBtn\"",
        "id=\"slDisputeValidationHint\"",
        "function flashButtonMicroFeedback(",
        "복사됨 ✓",
        "disputeSubmitLocked",
        "chaosStepBusy",
        "LAB_FILTER_STORAGE_KEY",
        "activePanelEpoch",
        "ev.key !== \"Escape\"",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 5 interaction contract: {required}"
        );
    }
}

#[test]
fn labs_template_wave6_drawer_deeplink_journey_and_scope_sync_contract() {
    for required in [
        "data-no-float-open=\"true\"",
        "overscroll-behavior: contain;",
        "id=\"slAksInspector\"",
        "id=\"slAksCopyLinkBtn\"",
        "id=\"slAksOntLink\"",
        "id=\"slTwinRulesLink\"",
        "id=\"slForecastOntLink\"",
        "id=\"slConvModelsLink\"",
        "id=\"slAbModelsLink\"",
        "href=\"/governance/ontology\"",
        "href=\"/governance/rules\"",
        "href=\"/evidence/audit\"",
        "href=\"/settings/models\"",
        "function updateLabChatContext(",
        "function getGlobalSubscriptionFilter(",
        "function syncGlobalSubscriptionScope(",
        "fdai:urlstatechange",
        "Sel.clear(",
        "window.addEventListener(\"popstate\", syncLabFromUrl);",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 6 drawer/deeplink/journey contract: {required}"
        );
    }
}

#[test]
fn labs_template_wave7_charts_heatmap_tokens_and_colorblind_contract() {
    for required in [
        "preserveAspectRatio=\"xMidYMid meet\"",
        "shape-rendering: geometricPrecision;",
        "id=\"slCalCrosshairDot\"",
        "이상적 기준선",
        "id=\"slForecastActiveSource\"",
        "function syncForecastInspectorFocus(",
        "class=\"sl-topo-step-num\"",
        ".sl-hm-cell.hm-0",
        ".sl-hm-cell.hm-fc",
        "corner.textContent = \"KST\";",
        "function formatColorblindDelta(",
        ".sl-token-track.is-deterministic",
        "규칙 처리 (0 토큰)",
        "✓ 규칙 처리 · 0 토큰 (모델 미호출)",
        "• 미수집 (0으로 추정하지 않음)",
        "adv-drawer-head",
        "adv-inline-confirm",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 7 visualization contract: {required}"
        );
    }
    assert!(
        !TEMPLATE.contains("window.confirm("),
        "labs template must use .adv-inline-confirm instead of blocking window.confirm()"
    );
}

#[test]
fn labs_template_wave8_empty_loading_error_stale_and_isolation_contract() {
    for required in [
        "class=\"cs-empty-state\"",
        "id=\"slConvZeroStateCard\"",
        "id=\"slConvSwitchSampleBtn\"",
        "id=\"slApiErrorBanner\"",
        "id=\"slApiRetryBtn\"",
        "id=\"slApiSampleBtn\"",
        "다시 시도",
        "aria-busy",
        "function switchToSampleMode(",
        "function setApiErrorBanner(",
        "function syncLiveFreshnessStale(",
        "동기화 지연 (Stale)",
        "postgres_unreachable",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 8 resilience/empty/stale contract: {required}"
        );
    }
}

#[test]
fn labs_template_wave9_responsive_dark_a11y_motion_and_print_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let style_block = ssr
        .split("<style>")
        .nth(1)
        .and_then(|s| s.split("</style>").next())
        .unwrap_or("");
    for required in [
        "@media (max-width: 1280px)",
        "@media (max-width: 1024px)",
        ":root[data-theme=\"dark\"]",
        "@media (prefers-reduced-motion: reduce)",
        "data-reduced-motion=\"true\"",
        "@media print",
        "break-inside: avoid;",
        "th[data-sortable]:focus-visible",
        "aria-label=\"1단계 에지 로드밸런서 계층 상세 보기\"",
        "aria-label=\"요일 및 시간대별 관측 히트맵 스크롤 영역\"",
        "attributeFilter: [\"data-theme\", \"data-reduced-motion\"]",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 9 responsive/dark/a11y/print contract: {required}"
        );
    }
    assert!(
        !style_block.contains("#fff")
            && !style_block.contains("#000")
            && !style_block.contains("rgba("),
        "labs scoped CSS must rely on theme CSS variables without hardcoded hex/rgba colors"
    );
}

#[test]
fn labs_template_wave10_zero_defect_security_shimmer_and_final_lock_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let style_block = ssr
        .split("<style>")
        .nth(1)
        .and_then(|s| s.split("</style>").next())
        .unwrap_or("");
    let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

    // R093/R095/R096: Zero XSS sinks, zero broken links, zero secrets.
    for forbidden in [
        ".innerHTML",
        ".outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "javascript:",
        "href=\"#\"",
        "new Function(",
    ] {
        assert!(
            !TEMPLATE.contains(forbidden),
            "labs template must never contain unsafe or broken construct: {forbidden}"
        );
    }

    // R091/R092/R094/R097: Localized Shimmer, offline/online & stale sync recovery, transparent agent reply, isolation clarity.
    for required in [
        "id=\"slLiveSyncNowBtn\"",
        "function isReducedMotionActive(",
        "window.addEventListener(\"offline\"",
        "window.addEventListener(\"online\"",
        "#fdaiMain .agent-prose",
        "background: transparent;",
        "lab-sandbox",
        "운영 변경 없음",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 10 zero-defect contract: {required}"
        );
    }
    assert!(
        body_markup.contains("class=\"chat-bubble-user\"") && body_markup.contains("class=\"agent-prose\""),
        "conversation-assurance must preserve user neutral bubble + transparent agent reply contract"
    );
    assert!(
        !style_block.contains("border-left:"),
        "labs template must never introduce left colored accent rails"
    );
}

#[tokio::test]
async fn labs_assurance_twin_simulate_executes_cow_branches_with_zero_authority() {
    let app = build_router(test_state("http://127.0.0.1:1"));
    let payload = json!({
        "target_resource": "orders-api",
        "scenario_kind": "scale_capacity",
        "steps": 24,
        "damping": 0.6,
        "inhibitors": { "circuit_breaker": false, "autoscaler_cap": false },
        "branches": [
            { "branch_id": "noop", "label": "현상 유지", "do_value": 0.0 },
            { "branch_id": "branch-a", "label": "보수안 (+1x)", "do_value": 1.0 },
            { "branch_id": "branch-b", "label": "적극안 (+2x)", "do_value": 2.0 }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri("/api/v4/labs/assurance-twin/simulate")
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .ok();
    assert!(req.is_some());
    if let Some(request) = req {
        let resp = tower::ServiceExt::oneshot(app, request).await.ok();
        assert!(resp.is_some());
        if let Some(resp) = resp {
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(
                resp.headers()
                    .get("x-fdai-sandbox-scope")
                    .and_then(|v| v.to_str().ok()),
                Some("lab-sandbox")
            );
            let bytes = resp
                .into_body()
                .collect()
                .await
                .map(|c| c.to_bytes())
                .unwrap_or_default();
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            assert_eq!(body["execution_authority"], false);
            assert_eq!(body["data"]["execution_authority"], false);
            assert_eq!(body["data"]["branches"].as_array().map(Vec::len), Some(3));
            assert!(body["data"]["comparison_digest"].as_str().is_some());
            assert_eq!(body["data"]["recommended_branch_id"], "branch-b");
            if let Some(branches) = body["data"]["branches"].as_array() {
                for b in branches {
                    let pred = b["predicted_outcome"].as_f64().unwrap_or(0.0);
                    assert!(
                        pred >= 25.0,
                        "predicted_outcome must respect physical baseline floor: {pred}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn labs_assurance_twin_simulate_rejects_invalid_payloads_with_400() {
    let app = build_router(test_state("http://127.0.0.1:1"));
    let bad = json!({
        "target_resource": "../etc/passwd",
        "scenario_kind": "scale_capacity",
        "branches": [{ "branch_id": "noop", "do_value": 0.0 }]
    });
    let req = Request::builder()
        .method("POST")
        .uri("/api/v4/labs/assurance-twin/simulate")
        .header("content-type", "application/json")
        .body(Body::from(bad.to_string()))
        .ok();
    assert!(req.is_some());
    if let Some(request) = req {
        let resp = tower::ServiceExt::oneshot(app, request).await.ok();
        assert!(resp.is_some());
        if let Some(resp) = resp {
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
            assert_eq!(
                resp.headers()
                    .get("x-fdai-sandbox-scope")
                    .and_then(|v| v.to_str().ok()),
                Some("lab-sandbox")
            );
        }
    }
}

#[test]
fn labs_template_wave8_domain_refinement_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let style_block = ssr
        .split("<style>")
        .nth(1)
        .and_then(|s| s.split("</style>").next())
        .unwrap_or("");
    let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

    // W8-103: SSR cs-badge count must remain <= 12.
    let ssr_badge_count = body_markup.matches("cs-badge").count();
    assert!(
        ssr_badge_count <= 12,
        "Wave 8 SSR cs-badge count must stay <= 12, found {ssr_badge_count}"
    );

    // W8-101: Every non-checkbox <input> in SSR body must declare maxlength.
    let mut rest = body_markup;
    while let Some(idx) = rest.find("<input") {
        let after = &rest[idx..];
        let end = after.find('>').unwrap_or(after.len());
        let tag = &after[..end];
        if !tag.contains("type=\"checkbox\"") {
            assert!(
                tag.contains("maxlength="),
                "labs non-checkbox <input> must declare maxlength: {tag}"
            );
        }
        rest = &after[end..];
    }

    // W8-102: Zero em-dash (U+2014) in labs templates, styles, and scripts.
    assert!(
        !TEMPLATE.contains('\u{2014}'),
        "labs template must replace em-dash (U+2014) with plain punctuation"
    );

    // W8-104..W8-109: Motion/a11y, tabular-nums, keyboard row nav, copy chip, reltime, empty-elegant, announce, hit targets.
    for required in [
        "data-fdai-nav-row",
        "fdai-copy-chip",
        "data-fdai-reltime",
        "fdai-empty-elegant",
        "fdaiAnnounce",
        "aria-pressed=\"true\"",
        "aria-pressed=\"false\"",
        "font-variant-numeric: tabular-nums;",
        "min-height: 28px;",
        "pagehide",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "labs template missing Wave 8 refinement contract item: {required}"
        );
    }

    assert!(
        !style_block.contains("dashed"),
        "labs scoped CSS must not use dashed borders"
    );
    assert!(
        !style_block.contains("border-left:"),
        "labs scoped CSS must not add colored left accent rails"
    );
}

#[test]
fn labs_overview_plain_korean_and_seven_module_parity_contract() {
    let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
    let overview_panel = ssr
        .split("data-panel-id=\"labs\"")
        .nth(1)
        .and_then(|s| s.split("data-panel-id=\"aks-commerce\"").next())
        .unwrap_or("");
    assert!(
        !overview_panel.is_empty(),
        "labs overview panel section must exist in TEMPLATE"
    );
    assert!(
        overview_panel.contains("sl-iso-summary-strip"),
        "labs overview must promote #slIsoSummaryCard to top summary strip"
    );
    assert!(
        !overview_panel.contains("slQuickJumpBar"),
        "labs overview must remove redundant quick-jump link bar duplicating launcher cards"
    );
    assert!(
        !overview_panel.contains("slLabsCopySummaryJsonBtn")
            && !overview_panel.contains("slLabsExportJsonlBtn"),
        "labs overview header toolbar must not expose raw JSON/JSONL developer dump buttons"
    );
    for forbidden in [
        "운영 변이",
        "운영 DB 요약",
        "실시간 해킹 탐지 (WebGL2)",
        "최종 프로브 대기",
        "5개 특화 실험 모듈",
    ] {
        assert!(
            !ssr.contains(forbidden),
            "labs overview SSR must replace raw/outdated wording: {forbidden}"
        );
    }
    for required_filter in [
        "data-run-filter=\"all\"",
        "data-run-filter=\"aks-commerce\"",
        "data-run-filter=\"assurance-twin\"",
        "data-run-filter=\"forecast-learning\"",
        "data-run-filter=\"conversation-assurance\"",
        "data-run-filter=\"context-selection-comparisons\"",
        "data-run-filter=\"agent-gateway\"",
        "data-run-filter=\"threat-map\"",
    ] {
        assert!(
            overview_panel.contains(required_filter),
            "labs overview recent runs filter must cover all 7 modules: missing {required_filter}"
        );
    }
    assert!(
        TEMPLATE.contains("agent-gateway\": {") && TEMPLATE.contains("threat-map\": {"),
        "SAMPLE_SUMMARY.modules must isolate all 7 lab modules in Sample mode"
    );
}
