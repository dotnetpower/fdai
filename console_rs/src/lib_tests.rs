// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use axum::body::Body;
use axum::http::{HeaderMap, Request};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

fn test_state() -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    AppState::from_repo_root(root, "http://127.0.0.1:8010".to_string())
}

#[tokio::test]
async fn licensing_watermark_uses_only_current_authenticated_operator_notice(
) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let upstream_url = format!("http://{}", listener.local_addr()?);
    let fixture = Router::new().route(
        "/v1/licensing/notice",
        get(|headers: HeaderMap| async move {
            let now = fdai_http_runtime::format_utc_rfc3339_now();
            let caller = headers
                .get(header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok());
            let (status, notice, observed_at) = match caller {
                Some("Bearer active-fixture") => (StatusCode::OK, "none", Some(now.as_str())),
                Some("Bearer ended-trial-fixture") => (StatusCode::OK, "none", Some(now.as_str())),
                Some("Bearer expired-fixture") => {
                    (StatusCode::OK, "evaluation-ended", Some(now.as_str()))
                }
                Some("Bearer stale-fixture") => {
                    (StatusCode::OK, "none", Some("2000-01-01T00:00:00Z"))
                }
                Some("Bearer unknown-fixture") => (StatusCode::OK, "active", Some(now.as_str())),
                Some("Bearer missing-fixture") => (StatusCode::OK, "none", None),
                Some("Bearer invalid-fixture") => (StatusCode::OK, "none", Some("invalid")),
                Some("Bearer error-fixture") => {
                    (StatusCode::SERVICE_UNAVAILABLE, "none", Some(now.as_str()))
                }
                None => (StatusCode::OK, "none", Some(now.as_str())),
                _ => (StatusCode::UNAUTHORIZED, "none", Some(now.as_str())),
            };
            (
                status,
                [(HeaderName::from_static("x-fdai-entitlement"), "none")],
                Json(json!({
                    "notice": notice, "observed_at": observed_at,
                    "trial_expires_at": (caller == Some("Bearer ended-trial-fixture")).then_some("2000-01-01T00:00:00Z"),
                })),
            )
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, fixture).await });
    let app = build_router(AppState::from_repo_root(
        test_state().workspace_root,
        upstream_url,
    ));

    for (token, expected) in [
        (None, "not-activated"),
        (Some("active-fixture"), "none"),
        (Some("ended-trial-fixture"), "evaluation-ended"),
        (Some("expired-fixture"), "evaluation-ended"),
        (Some("stale-fixture"), "not-activated"),
        (Some("unknown-fixture"), "not-activated"),
        (Some("missing-fixture"), "not-activated"),
        (Some("invalid-fixture"), "not-activated"),
        (Some("error-fixture"), "not-activated"),
        (Some("unauthorized-fixture"), "not-activated"),
    ] {
        let mut req = Request::builder().uri("/api/v1/console/licensing/notice?notice=none");
        if let Some(token) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = app.clone().oneshot(req.body(Body::empty())?).await?;
        assert_eq!(response.status(), StatusCode::OK, "{token:?}");
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL),
            Some(&HeaderValue::from_static("no-store"))
        );
        let body: Value = serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        assert_eq!(body["notice"], expected, "{token:?}");
        if expected == "not-activated" {
            assert!(body["observed_at"].is_null());
            assert_eq!(body["valid_for_ms"], 0);
        } else {
            assert!(body["observed_at"].is_string());
            assert!(body["valid_for_ms"]
                .as_u64()
                .is_some_and(|ms| ms > 0 && ms <= 300_000));
        }
    }

    server.abort();
    Ok(())
}

#[tokio::test]
async fn licensing_watermark_defaults_visible_in_distinct_console_views(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    for path in ["/overview", "/operations", "/chat", "/components"] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty())?)
            .await?;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let body = response.into_body().collect().await?.to_bytes();
        let html = std::str::from_utf8(&body)?;
        assert_eq!(
            html.matches("id=\"fdai-licensing-watermark\"").count(),
            1,
            "{path}"
        );
        assert!(html.contains("data-notice=\"not-activated\""), "{path}");
        assert!(html.contains("role=\"status\" aria-live=\"polite\""), "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn healthz_and_all_domain_pages_return_200() {
    let app = build_router(test_state());
    for path in [
        "/healthz",
        "/api/v1/meta",
        "/",
        "/overview",
        "/operations",
        "/agents",
        "/governance",
        "/evidence",
        "/settings",
        "/labs",
        "/chat",
        "/components",
        "/assets/fdai-console-shared.css",
        "/assets/fdai-console-shell.js",
        "/assets/fdai-console-live.js",
    ] {
        let req_res = Request::builder().uri(path).body(Body::empty());
        assert!(req_res.is_ok(), "failed to build request for {path}");
        if let Ok(req) = req_res {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK, "non-200 on {path}");
            let bytes_res = resp.into_body().collect().await;
            assert!(bytes_res.is_ok(), "body collect failed on {path}");
            if let Ok(collected) = bytes_res {
                assert!(!collected.to_bytes().is_empty(), "empty body on {path}");
            }
        }
    }
}

#[test]
fn all_74_panels_are_registered_without_duplicates() {
    let ids = domains::all_panel_ids();
    assert_eq!(ids.len(), 73);
    let uniq: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(uniq.len(), 73);
}

#[test]
fn live_pulse_compacts_only_unchanged_followup_frames() {
    let measured = json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "observed_epoch_ms": 1234,
        "audit_latest_seq": 9,
        "journal_watermark": 7,
        "delta_audit": 0,
        "delta_watermark": 0,
        "latest_event": {"seq": 9},
        "db_latency_ms": 3
    });
    assert_eq!(compact_live_pulse_frame(&measured, 1), measured);
    let compact = compact_live_pulse_frame(&measured, 2);
    assert_eq!(compact["kind"], "delta");
    assert_eq!(compact["audit_latest_seq"], 9);
    assert!(compact.get("latest_event").is_none());

    let changed = json!({
        "measurement_status": "measured",
        "delta_audit": 1,
        "delta_watermark": 0
    });
    assert_eq!(compact_live_pulse_frame(&changed, 2), changed);
}

#[tokio::test]
async fn domain_inline_assets_are_cacheable_and_nonempty() {
    let app = build_router(test_state());
    for (domain, ext) in [
        ("agents", "css"),
        ("agents", "js"),
        ("governance", "css"),
        ("governance", "js"),
    ] {
        let ver = assets::domain_asset_version_token(domain, ext);
        let exact_path = format!("/assets/fdai-domain/{domain}.{ext}?v={ver}");
        let req = Request::builder()
            .uri(&exact_path)
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{exact_path}");
        assert!(resp
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("immutable")));
        assert!(!resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty());

        // Stale/forged ?v= token must NOT receive 1-year immutable caching.
        let stale_path = format!("/assets/fdai-domain/{domain}.{ext}?v=forged-stale");
        let stale_req = Request::builder()
            .uri(&stale_path)
            .body(Body::empty())
            .unwrap();
        let stale_resp = app.clone().oneshot(stale_req).await.unwrap();
        assert_eq!(stale_resp.status(), StatusCode::OK, "{stale_path}");
        let cc = stale_resp
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(!cc.contains("immutable"), "stale token got immutable: {cc}");
        assert!(cc.contains("must-revalidate"), "expected must-revalidate: {cc}");
    }
}

#[tokio::test]
async fn health_diagnostics_endpoint_exposes_runtime_snapshot_with_security_headers(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/health/diagnostics")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["status"], "ok");
    assert_eq!(val["domains_registered"], 8);
    assert_eq!(val["total_panels"], 73);
    assert_eq!(val["metrics_endpoint"], "/api/v1/health/metrics");
    Ok(())
}

#[tokio::test]
async fn health_metrics_endpoint_emits_prometheus_text_format(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/health/metrics")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/plain; version=0.0.4; charset=utf-8")
    );
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let text = String::from_utf8(resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(text.contains("fdai_console_domains_total 8"));
    assert!(text.contains("fdai_console_panels_total 73"));
    Ok(())
}

#[tokio::test]
async fn console_search_endpoint_matches_panels_and_enforces_bounds(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/console/search?q=provision&limit=5")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["query"], "provision");
    let items = val["items"].as_array().ok_or("missing items")?;
    assert!(items
        .iter()
        .any(|it| it["id"] == "settings-provision" && it["path"] == "/settings/provision"));
    Ok(())
}

#[tokio::test]
async fn console_autocomplete_endpoints_enforce_bounds_and_not_measured_when_db_unconfigured(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/console/autocomplete?q=aks&limit=10")
        .body(Body::empty())?;
    let resp = app.clone().oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["measurement_state"], "not-measured");
    assert_eq!(val["count"], 0);

    let idx_req = Request::builder()
        .uri("/api/v1/console/autocomplete-index?limit=500")
        .body(Body::empty())?;
    let idx_resp = app.oneshot(idx_req).await?;
    assert_eq!(idx_resp.status(), StatusCode::OK);
    let idx_bytes = idx_resp.into_body().collect().await?.to_bytes();
    let idx_val: serde_json::Value = serde_json::from_slice(&idx_bytes)?;
    assert_eq!(idx_val["measurement_state"], "not-measured");
    assert_eq!(idx_val["total_indexed"], 0);
    Ok(())
}

#[tokio::test]
async fn console_capabilities_endpoint_describes_runtime_and_security_contract(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/console/capabilities")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["service"], "fdai-console-v1");
    assert_eq!(val["python_free"], true);
    assert_eq!(val["domains_registered"], 8);
    assert_eq!(val["total_panels"], 73);
    assert_eq!(val["endpoints"]["metrics"], "/api/v1/health/metrics");
    assert_eq!(val["endpoints"]["routes"], "/api/v1/console/routes");
    Ok(())
}

#[tokio::test]
async fn legacy_api_v4_prefix_transparently_routes_to_api_v1(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v4/meta?compat=1")
        .body(Body::empty())?;
    let resp = app.clone().oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["service"], "fdai-console-v1");
    assert_eq!(val["python_free"], true);

    let cap_req = Request::builder()
        .uri("/api/v4/console/capabilities")
        .body(Body::empty())?;
    let cap_resp = app.oneshot(cap_req).await?;
    assert_eq!(cap_resp.status(), StatusCode::OK);
    let cap_bytes = cap_resp.into_body().collect().await?.to_bytes();
    let cap_val: serde_json::Value = serde_json::from_slice(&cap_bytes)?;
    assert_eq!(cap_val["endpoints"]["metrics"], "/api/v1/health/metrics");
    Ok(())
}

#[tokio::test]
async fn console_routes_endpoint_lists_all_73_canonical_paths(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/console/routes")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["total_routes"], 73);
    let arr = val["routes"].as_array().ok_or("missing routes array")?;
    assert_eq!(arr.len(), 73);
    assert!(arr
        .iter()
        .any(|r| r["panel_id"] == "threat-map" && r["canonical_path"] == "/labs/threat-map"));
    assert!(arr
        .iter()
        .any(|r| r["panel_id"] == "settings-provision"
            && r["canonical_path"] == "/settings/provision"));
    assert!(arr
        .iter()
        .any(|r| r["panel_id"] == "settings-scope" && r["canonical_path"] == "/settings/scope"));
    Ok(())
}

#[tokio::test]
async fn console_changelog_endpoint_reports_platform_waves_and_guards(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let req = Request::builder()
        .uri("/api/v1/console/changelog")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(val["latest_wave"], 8);
    assert_eq!(val["total_verified_upgrades"], 880);
    assert_eq!(val["waves"].as_array().map(|a| a.len()), Some(8));
    Ok(())
}

#[tokio::test]
async fn all_68_clean_canonical_panel_urls_return_200_without_hash() {
    let app = build_router(test_state());
    for pid in domains::all_panel_ids() {
        let path = shell::canonical_panel_path(pid);
        assert!(
            !path.contains('#'),
            "canonical path must not contain #: {path}"
        );
        let req_res = Request::builder().uri(&path).body(Body::empty());
        assert!(req_res.is_ok(), "failed request build for {path}");
        if let Ok(req) = req_res {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK, "non-200 on clean URL {path}");
        }
    }
}

#[tokio::test]
async fn legacy_flat_panel_urls_redirect_308_to_canonical_domain_path_preserving_query() {
    let app = build_router(test_state());
    for (legacy, expected) in [
        (
            "/architecture?scope=rg-fdai-dev-wus3&node=abc",
            "/governance/architecture?scope=rg-fdai-dev-wus3&node=abc",
        ),
        ("/dashboard", "/overview/dashboard"),
        ("/rules?framework=mcsb", "/governance/rules?framework=mcsb"),
        ("/audit", "/evidence/audit"),
        ("/settings-general", "/settings/general"),
        ("/operations/provision", "/settings/provision"),
        ("/operations/onboarding", "/settings/scope?tab=setup"),
        ("/onboarding", "/settings/scope?tab=setup"),
        ("/settings/provision?view=onboarding", "/settings/scope?tab=setup"),
        (
            "/settings/provision?view=onboarding&item=onb%3A1",
            "/settings/scope?item=onb%3A1",
        ),
        (
            "/operations/conversation-delivery",
            "/settings/integrations?tab=delivery",
        ),
        (
            "/operations/automation-blueprints",
            "/governance/automation-blueprints",
        ),
        (
            "/operations/scheduled-continuations",
            "/operations/workflow-apps",
        ),
    ] {
        let req_res = Request::builder().uri(legacy).body(Body::empty());
        assert!(req_res.is_ok(), "failed request build for {legacy}");
        if let Ok(req) = req_res {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(
                resp.status(),
                StatusCode::PERMANENT_REDIRECT,
                "expected 308 on {legacy}"
            );
            let loc = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert_eq!(loc, expected, "unexpected redirect target for {legacy}");
        }
    }
}

/// Lite has no code security screen, but its rules screen checks an image or a repository again.
#[tokio::test]
async fn lite_screens_reach_the_addresses_that_they_borrow_from_other_screens() -> Result<(), Box<dyn std::error::Error>> {
    let edition = stencil::StencilLayerInput { edition: Some("lite-observe-alert"), ..stencil::StencilLayerInput::default() };
    let app = build_router(test_state().with_stencil(stencil::StencilPolicy::from_layers(stencil::StencilLayerInput::default(), edition)?));
    for (uri, blocked) in [
        ("/api/v1/operations/code-security/scans", false),
        ("/api/v1/operations/code-security/scan-image", false),
        ("/api/v1/operations/code-security/issues", true),
        ("/api/v1/governance/ontology/relations/rights", false),
    ] {
        let answer = app.clone().oneshot(Request::builder().uri(uri).body(Body::empty())?).await?;
        assert_eq!(answer.status() == StatusCode::FORBIDDEN, blocked, "{uri}");
    }
    Ok(())
}

#[tokio::test]
async fn stencil_policy_enforces_fail_closed_routes_apis_redirects_and_html_injection(
) -> Result<(), Box<dyn std::error::Error>> {
    let policy = stencil::StencilPolicy::from_layers(
        stencil::StencilLayerInput {
            enabled: Some("audit,dashboard,incidents,settings-general"),
            stencil_id: Some("lite-custom"),
            enforce: Some("1"),
            ..stencil::StencilLayerInput::default()
        },
        stencil::StencilLayerInput::default(),
    )?;
    let app = build_router(test_state().with_stencil(policy));

    // Enabled panel returns 200 and injects window.__FDAI_V1_STENCIL__
    let req = Request::builder()
        .uri("/overview/dashboard")
        .body(Body::empty())?;
    let resp = app.clone().oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let html = String::from_utf8(resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(html.contains("window.__FDAI_V1_STENCIL__="));
    assert!(html.contains("\"stencilId\":\"lite-custom\""));
    // The header reads the installed version from here. A test run has none and says so.
    assert!(html.contains("\"productVersion\":\"\""));
    assert!(html.contains("\"developmentRun\":"));

    // Disabled panel page fails closed with 404 + x-fdai-stencil-blocked header
    for blocked in [
        "/operations/hil-queue",
        "/labs/aks-commerce",
        "/chat",
        "/gpu",
    ] {
        let req = Request::builder().uri(blocked).body(Body::empty())?;
        let resp = app.clone().oneshot(req).await?;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "expected 404 on {blocked}"
        );
        assert!(resp.headers().contains_key("x-fdai-stencil-blocked"));
    }

    // Disabled domain root (/labs) returns 404; partially enabled domain root (/operations) redirects to first enabled panel (/operations/incidents)
    let labs_req = Request::builder().uri("/labs").body(Body::empty())?;
    let labs_resp = app.clone().oneshot(labs_req).await?;
    assert_eq!(labs_resp.status(), StatusCode::NOT_FOUND);

    let ops_req = Request::builder().uri("/operations").body(Body::empty())?;
    let ops_resp = app.clone().oneshot(ops_req).await?;
    assert_eq!(ops_resp.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(
        ops_resp
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some("/operations/incidents")
    );

    // Disabled panel API fails closed with 403 JSON
    let api_req = Request::builder()
        .uri("/api/v1/operations/hil-queue")
        .body(Body::empty())?;
    let api_resp = app.clone().oneshot(api_req).await?;
    assert_eq!(api_resp.status(), StatusCode::FORBIDDEN);
    let api_body = String::from_utf8(api_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(api_body.contains("stencil_panel_disabled"));

    // Who holds which right belongs to every screen, also where the ontology screen is switched off.
    for (uri, blocked) in [("/api/v1/governance/ontology/relations/rights", false), ("/api/v1/governance/ontology/relations", true)] {
        let answer = app.clone().oneshot(Request::builder().uri(uri).body(Body::empty())?).await?;
        assert_eq!(answer.status() == StatusCode::FORBIDDEN, blocked, "{uri}");
    }

    // /api/v1/meta reflects filtered enabled_panels count
    let meta_req = Request::builder().uri("/api/v1/meta").body(Body::empty())?;
    let meta_resp = app.clone().oneshot(meta_req).await?;
    assert_eq!(meta_resp.status(), StatusCode::OK);
    let meta: serde_json::Value =
        serde_json::from_slice(&meta_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(meta["enabled_panels"], 4);
    assert_eq!(meta["stencil"]["active"], true);
    Ok(())
}

#[tokio::test]
async fn an_installation_without_an_edition_opens_alert_links() -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    for (page, opened) in [
        ("/operations/live?alert=alt-01", Some("/operations/alert-quality?item=alt-01")),
        ("/governance/rules?alert=alt-01", Some("/operations/alert-quality?item=alt-01")),
        ("/operations/change-calendar?alert=alt-01", None),
        ("/operations/live", None),
    ] {
        let resp = app.clone().oneshot(Request::builder().uri(page).body(Body::empty())?).await?;
        let location = resp.headers().get(header::LOCATION).map(|v| v.to_str()).transpose()?;
        assert_eq!(location, opened, "{page}");
    }
    Ok(())
}

#[tokio::test]
async fn every_builtin_edition_opens_alert_links_and_the_apis_its_panels_read(
) -> Result<(), Box<dyn std::error::Error>> {
    for edition in [
        "lite-observe-alert",
        "standard-sre",
        "full-enterprise",
        "role-sre-agent",
        "role-change-management",
        "role-security-watch",
        "role-finops-cost",
    ] {
        let policy = stencil::StencilPolicy::from_layers(
            stencil::StencilLayerInput::default(),
            stencil::StencilLayerInput {
                edition: Some(edition),
                enforce: Some("1"),
                ..stencil::StencilLayerInput::default()
            },
        )?;
        let has_risk = policy.is_panel_enabled("vulnerability-risk");
        let opens_alerts = policy.is_panel_enabled("alert-quality");
        let app = build_router(test_state().with_stencil(policy));
        // Every route `build_console_alert_deep_link` can produce.
        for route in [
            "/operations/vulnerability-risk",
            "/overview/cost-governance",
            "/governance/rules",
            "/operations/live",
        ] {
            let mut uri = format!("{route}?alert=alt-01");
            for _ in 0..2 {
                let resp = app
                    .clone()
                    .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
                    .await?;
                if resp.status() == StatusCode::OK {
                    uri.clear();
                    break;
                }
                assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT, "{edition}: {uri}");
                uri = resp.headers()[header::LOCATION].to_str()?.to_string();
                if opens_alerts {
                    assert_eq!(uri, "/operations/alert-quality?item=alt-01", "{edition}: {route}");
                } else {
                    assert!(uri.ends_with("?alert=alt-01"), "{edition}: {uri}");
                }
            }
            assert!(uri.is_empty(), "{edition}: {route} never opens a page");
        }
        for (path, readable) in [
            ("/api/v1/governance/scope", true),
            ("/api/v1/operations/security", has_risk),
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty())?)
                .await?;
            assert_eq!(
                !resp.headers().contains_key("x-fdai-stencil-blocked"),
                readable,
                "{edition}: {path}"
            );
        }
    }
    Ok(())
}

#[test]
fn alert_link_id_accepts_only_dispatcher_ids() {
    assert_eq!(stencil::alert_link_id(Some("x=1&alert=alt_01-A")), Some("alt_01-A"));
    for bad in [None, Some("x=1"), Some("alert="), Some("alert=a%0d%0ab"), Some("alert=//evil.example")] {
        assert_eq!(stencil::alert_link_id(bad), None);
    }
}

#[tokio::test]
async fn every_builtin_edition_serves_the_full_users_and_permissions_surface(
) -> Result<(), Box<dyn std::error::Error>> {
    for edition in [
        "lite-observe-alert",
        "standard-sre",
        "full-enterprise",
        "role-sre-agent",
        "role-change-management",
        "role-security-watch",
        "role-finops-cost",
    ] {
        let policy = stencil::StencilPolicy::from_layers(
            stencil::StencilLayerInput::default(),
            stencil::StencilLayerInput {
                edition: Some(edition),
                enforce: Some("1"),
                ..stencil::StencilLayerInput::default()
            },
        )?;
        let app = build_router(test_state().with_stencil(policy));
        for (method, path) in [
            ("GET", "/settings/iam"),
            ("GET", "/api/v1/settings/iam"),
            ("GET", "/api/v1/settings/iam/azure-groups"),
            ("GET", "/api/v1/settings/iam/directory?q=kim"),
            ("GET", "/api/v1/settings/iam/identities?mode=blueprint"),
            ("GET", "/api/v1/settings/iam/vm-forensic-danger-zone"),
            ("POST", "/api/v1/settings/iam/users"),
            ("POST", "/api/v1/settings/iam/users/revoke"),
            ("POST", "/api/v1/settings/iam/requests"),
            ("POST", "/api/v1/settings/iam/decisions"),
            ("POST", "/api/v1/settings/iam/assignments"),
            ("POST", "/api/v1/settings/iam/assignments/revoke"),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(if method == "GET" { "" } else { "{}" }))?,
                )
                .await?;
            // An empty POST body is refused by the handler; the edition itself must never refuse it.
            assert!(
                !resp.headers().contains_key("x-fdai-stencil-blocked"),
                "{edition}: {method} {path} is blocked by the edition"
            );
            assert_ne!(resp.status(), StatusCode::NOT_FOUND, "{edition}: {method} {path}");
            if method == "GET" {
                assert_eq!(resp.status(), StatusCode::OK, "{edition}: {method} {path}");
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn topbar_live_pulse_uses_heartbeat_graph_and_seconds_ago_tooltip(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());

    let css_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-shared.css")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(css_resp.status(), StatusCode::OK);
    let css = String::from_utf8(css_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(css.contains(".fdai-heartbeat-indicator"));
    assert!(css.contains(".fdai-heartbeat-svg"));
    assert!(css.contains(".fdai-heartbeat-head"));
    assert!(css.contains(".fdai-heartbeat-trace-scroll"));
    assert!(css.contains("@keyframes fdaiHeartbeatSweep"));
    assert!(css.contains(".cs-sr-only"));

    let live_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-live.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(live_resp.status(), StatusCode::OK);
    let live_js = String::from_utf8(live_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(live_js.contains("createHeartbeatSvg"));
    assert!(live_js.contains("buildHeartbeatWavePath"));
    assert!(live_js.contains("recordSseSignal"));
    assert!(live_js.contains("fdaiHbViewportClip"));
    assert!(live_js.contains("stepHeartbeatScrollFrame"));
    assert!(live_js.contains("visibilitychange"));
    assert!(live_js.contains("fdai-heartbeat-indicator"));
    assert!(live_js.contains("fdai-heartbeat-head"));
    assert!(live_js.contains("cs-sr-only"));
    assert!(live_js.contains("에 갱신되었습니다"));
    assert!(live_js.contains("초 SSE "));
    assert!(live_js.contains("window.fdaiTip.refresh"));

    let chat_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-chat-engine.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(chat_resp.status(), StatusCode::OK);
    let chat_js = String::from_utf8(chat_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(chat_js.contains("recordSseSignal"));
    // The docked chat lays a table cell out as a flex row, so its value must be one element.
    assert!(chat_js.contains(r#"const value = el("span", { className: "chat-md-cell" });"#));
    assert!(chat_js.contains("appendInlineMarkdown(value, row[colIdx]"));

    let shell_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-shell.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(shell_resp.status(), StatusCode::OK);
    let shell_js = String::from_utf8(shell_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(shell_js.contains("refresh: refreshTipForElement"));

    let cmp_resp = app
        .clone()
        .oneshot(Request::builder().uri("/components").body(Body::empty())?)
        .await?;
    assert_eq!(cmp_resp.status(), StatusCode::OK);
    let cmp_html = String::from_utf8(cmp_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(cmp_html.contains("실시간 심박 연결 표시기 (.fdai-heartbeat-indicator)"));
    assert!(cmp_html.contains("실시간 · 대기 핑"));
    assert!(cmp_html.contains("실시간 · 이벤트 강도"));
    assert!(cmp_html.contains("fdai-heartbeat-head"));
    Ok(())
}

#[tokio::test]
async fn shared_deeplink_and_advisor_filter_contracts_preserve_queries(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());

    let shell_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-shell.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(shell_resp.status(), StatusCode::OK);
    let shell_js = String::from_utf8(shell_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(shell_js.contains("const resolvedCurrent = panelFromLocation();"));
    assert!(shell_js.contains(
        "const shouldResetSamePanelQuery = !replace && samePanel && Boolean(location.search);"
    ));
    assert!(
        shell_js.contains("const preserveSearch = Boolean(replace) && Boolean(location.search);")
    );
    assert!(shell_js.contains("if (urlStateReset) {"));

    let adv_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-advisor-inline.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(adv_resp.status(), StatusCode::OK);
    let adv_js = String::from_utf8(adv_resp.into_body().collect().await?.to_bytes().to_vec())?;
    // The operating rules screen opens a linked recommendation in its own list, every other screen in the drawer.
    assert!(adv_js.contains(r#"activePanelId() === "rules" ? "" :"#));
    // Every decision about a recommendation is made there.
    assert!(adv_js.contains("/governance/rules?tab=adv"));
    assert!(adv_js.contains("window.FdaiParts.drawer.open({"));
    // An address with an area opens the new alert form with that area chosen.
    assert!(adv_js.contains(r#"sp.get("adv_alert_cat") || "all""#));
    assert!(adv_js.contains(r#"<select name="category">${options(categories, preCat)}</select>"#));
    for area in ["operational_excellence: tx(", "performance: tx("] {
        assert!(adv_js.contains(area), "the form lost the area {area}");
    }

    let gov_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/governance/rules")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(gov_resp.status(), StatusCode::OK);
    let gov_html = crate::shell::domain_contract_document(
        "governance",
        &String::from_utf8(gov_resp.into_body().collect().await?.to_bytes().to_vec())?,
    );
    assert!(gov_html.contains(r#"get("adv_pillar") in PILLAR"#));
    assert!(gov_html.contains(r#"get("advisor_view") === "retirements""#));

    let live_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-live.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(live_resp.status(), StatusCode::OK);
    let live_js = String::from_utf8(live_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(!live_js.contains(r#"href: "/advisor/overview""#));
    assert!(live_js.contains(r#"href: "/governance/rules?framework=adv-waf""#));

    assert!(shell_js.contains("window.fdaiCodeHighlight"));
    assert!(shell_js.contains("window.fdaiOpenChatWithPrompt"));

    let cmp_resp = app
        .clone()
        .oneshot(Request::builder().uri("/components").body(Body::empty())?)
        .await?;
    assert_eq!(cmp_resp.status(), StatusCode::OK);
    let css_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-shared.css")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(css_resp.status(), StatusCode::OK);
    let shared_css = String::from_utf8(css_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(shared_css.contains(".cs-badge.tone-neutral {"));
    assert!(shared_css.contains(".cs-inline-code {"));
    assert!(shared_css.contains("--cs-code-inline-bg:"));
    assert!(shared_css.contains("--cs-code-inline-border:"));
    assert!(shared_css.contains("--cs-code-inline-fg:"));
    assert!(shared_css.contains(".chat-inline-code,"));
    assert!(shared_css.contains(".chat-sidebar:not(.is-fullscreen) .chat-md-cell {"));
    assert!(shared_css.contains(".inline-code,"));
    assert!(shared_css.contains(r#"[data-float-inspector="panel"] .cell-mono"#));
    assert!(shared_css.contains(".insp-card > details.cs-disclosure {"));

    assert!(shell_js.contains("window.fdaiRenderInlineCodeText = fdaiRenderInlineCodeText;"));
    assert!(shell_js.contains("window.FdaiCodeBlock = window.fdaiCodeHighlight;"));
    assert!(shell_js.contains("renderRichContent: fdaiRenderRichContent"));
    assert!(shell_js.contains("unwrapFence: fdaiUnwrapCodeFence"));
    assert!(shell_js.contains("highlightElement: fdaiHighlightElement"));
    assert!(shell_js.contains("createRichMarkdownBlock: fdaiCreateRichMarkdownBlock"));
    assert!(shell_js
        .contains("const head = String(unwrapped.body || \"\").trimStart().slice(0, 4000);"));
    assert!(shell_js.contains("#\\s*METADATA\\b"));
    assert!(shared_css.contains(".cs-code-line::before {"));
    assert!(shared_css.contains(".cs-md-doc {"));
    assert!(shared_css.contains(".cs-code-seg {"));

    let cmp_html = String::from_utf8(cmp_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(cmp_html.contains("공용 코드 블록 · 구문 하이라이트"));
    assert!(cmp_html.contains("드로어 2단 풀폭 헤더"));
    assert!(cmp_html.contains("플로팅 인스펙터 무오버플로우 · 인라인 코드 · 중립 배지 규격"));
    Ok(())
}

#[tokio::test]
async fn console_i18n_asset_is_served_and_injected_across_all_domain_pages(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());

    let cat_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-i18n-catalog.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(cat_resp.status(), StatusCode::OK);

    let i18n_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/fdai-console-i18n.js")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(i18n_resp.status(), StatusCode::OK);
    let i18n_js = String::from_utf8(i18n_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(i18n_js.contains("window.fdaiV1I18n"));
    assert!(i18n_js.contains("fdai:locale-change"));
    assert!(i18n_js.contains("translateKoToEn"));
    assert!(!i18n_js.contains(".innerHTML"));

    for path in [
        "/overview",
        "/operations",
        "/agents",
        "/governance",
        "/evidence",
        "/settings",
        "/labs",
        "/chat",
        "/components",
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {path}");
        let html = String::from_utf8(resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(
            html.contains("/assets/fdai-console-i18n.js"),
            "missing /assets/fdai-console-i18n.js injection on {path}"
        );
        assert!(
            html.contains("data-locale"),
            "missing early locale bootstrap on {path}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn easy_auth_bridge_promotes_aad_token_only_when_trusted_and_preserves_explicit_auth(
) -> Result<(), Box<dyn std::error::Error>> {
    let echo = Router::new().route(
        "/echo-auth",
        get(|headers: axum::http::HeaderMap| async move {
            headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("NONE")
                .to_string()
        }),
    );

    // 1. Default fail-closed (trust_easy_auth = false) ignores Easy Auth header
    let disabled_state = test_state().with_trust_easy_auth(false);
    let disabled_app = echo
        .clone()
        .layer(middleware::from_fn_with_state(
            disabled_state.clone(),
            bridge_easy_auth_bearer,
        ))
        .with_state(disabled_state);
    let resp = disabled_app
        .oneshot(
            Request::builder()
                .uri("/echo-auth")
                .header("x-ms-token-aad-access-token", "eyJ.fake.jwt")
                .body(Body::empty())?,
        )
        .await?;
    let body = String::from_utf8(resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert_eq!(body, "NONE");

    // 2. Trusted Easy Auth promotes x-ms-token-aad-access-token to Bearer
    let enabled_state = test_state().with_trust_easy_auth(true);
    let enabled_app = echo
        .clone()
        .layer(middleware::from_fn_with_state(
            enabled_state.clone(),
            bridge_easy_auth_bearer,
        ))
        .with_state(enabled_state);
    let resp2 = enabled_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/echo-auth")
                .header("x-ms-token-aad-access-token", "eyJ.entra.jwt")
                .body(Body::empty())?,
        )
        .await?;
    let body2 = String::from_utf8(resp2.into_body().collect().await?.to_bytes().to_vec())?;
    assert_eq!(body2, "Bearer eyJ.entra.jwt");

    // 3. Explicit Authorization header always wins over Easy Auth header
    let resp3 = enabled_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/echo-auth")
                .header(header::AUTHORIZATION, "Bearer explicit.tok")
                .header("x-ms-token-aad-access-token", "eyJ.entra.jwt")
                .body(Body::empty())?,
        )
        .await?;
    let body3 = String::from_utf8(resp3.into_body().collect().await?.to_bytes().to_vec())?;
    assert_eq!(body3, "Bearer explicit.tok");

    // 4. Falls back to x-ms-token-aad-id-token when access-token header is absent
    let resp4 = enabled_app
        .oneshot(
            Request::builder()
                .uri("/echo-auth")
                .header("x-ms-token-aad-id-token", "eyJ.entra.idtok")
                .body(Body::empty())?,
        )
        .await?;
    let body4 = String::from_utf8(resp4.into_body().collect().await?.to_bytes().to_vec())?;
    assert_eq!(body4, "Bearer eyJ.entra.idtok");

    // 5. Mints signed HS256 assertion from x-ms-client-principal when assertion key is set
    let key_state = test_state()
        .with_trust_easy_auth(true)
        .with_easy_auth_assertion_key(Some(String::from(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )));
    let key_app = echo
        .layer(middleware::from_fn_with_state(
            key_state.clone(),
            bridge_easy_auth_bearer,
        ))
        .with_state(key_state);
    let principal_b64 = "eyJhdXRoX3R5cCI6ImFhZCIsImNsYWltcyI6W3sidHlwIjoib2lkIiwidmFsIjoib2lkLTEifSx7InR5cCI6InJvbGVzIiwidmFsIjoiT3duZXIifV19";
    let resp5 = key_app
        .oneshot(
            Request::builder()
                .uri("/echo-auth")
                .header("x-ms-client-principal", principal_b64)
                .body(Body::empty())?,
        )
        .await?;
    let body5 = String::from_utf8(resp5.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(
        body5.starts_with("Bearer eyJ"),
        "expected signed HS256 JWT, got: {body5}"
    );
    assert_eq!(body5.split('.').count(), 3);
    Ok(())
}

#[tokio::test]
async fn api_console_shortcuts_and_design_tokens_contract() -> Result<(), Box<dyn std::error::Error>>
{
    let app = build_router(test_state());

    let sc_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/shortcuts")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(sc_resp.status(), StatusCode::OK);
    assert_eq!(
        sc_resp
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let sc_val: serde_json::Value =
        serde_json::from_slice(&sc_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(sc_val["version"], "v1-wave8");
    assert_eq!(sc_val["domain_chords"].as_array().map(|a| a.len()), Some(8));
    assert_eq!(
        sc_val["table_navigation"].as_array().map(|a| a.len()),
        Some(4)
    );

    let dt_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/design-tokens")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(dt_resp.status(), StatusCode::OK);
    let dt_val: serde_json::Value =
        serde_json::from_slice(&dt_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(dt_val["design_system"], "calm-slate");
    assert_eq!(dt_val["api_version"], "v1-wave8");
    assert_eq!(dt_val["min_font_size_px"], 12);
    assert_eq!(
        dt_val["visual_invariants"]["zero_colored_left_or_top_accent_bars"],
        true
    );
    assert_eq!(dt_val["visual_invariants"]["zero_dashed_borders"], true);

    let cap_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/capabilities")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(cap_resp.status(), StatusCode::OK);
    let cap_val: serde_json::Value =
        serde_json::from_slice(&cap_resp.into_body().collect().await?.to_bytes())?;
    let feats = cap_val["features"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>())
        .unwrap_or_default();
    assert!(feats.contains(&"command-palette-actions-32"));
    assert!(feats.contains(&"keyboard-table-nav-jk"));
    assert!(feats.contains(&"two-stroke-domain-chords"));
    assert!(feats.contains(&"shortcuts-catalog-api"));
    assert!(feats.contains(&"design-tokens-api"));
    assert!(!feats.contains(&"scroll-progress-indicator"));
    assert!(!assets::SHARED_CSS.contains(".fdai-scroll-progress"));
    assert!(!assets::SHARED_SHELL_JS.contains("fdai-scroll-progress"));
    Ok(())
}

#[tokio::test]
async fn static_assets_serve_precompressed_gzip_etag_304_and_immutable_cache(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let ver = assets::asset_version_token("fdai-console-shell.js");
    let uri = format!("/assets/fdai-console-shell.js?v={ver}");

    let gz_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(header::ACCEPT_ENCODING, "br, gzip, deflate")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(gz_resp.status(), StatusCode::OK);
    assert_eq!(
        gz_resp
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok()),
        Some("gzip")
    );
    assert_eq!(
        gz_resp
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable")
    );
    let etag = gz_resp
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"'));
    let gz_bytes = gz_resp.into_body().collect().await?.to_bytes();
    assert!(
        gz_bytes.len() < assets::SHARED_SHELL_JS.len() / 3,
        "expected >=67% gzip savings on shell.js (gz={} raw={})",
        gz_bytes.len(),
        assets::SHARED_SHELL_JS.len()
    );

    let mut dec = flate2::read::GzDecoder::new(gz_bytes.as_ref());
    let mut decoded = String::new();
    std::io::Read::read_to_string(&mut dec, &mut decoded)?;
    assert_eq!(decoded, assets::SHARED_SHELL_JS);

    let not_mod = app
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header(header::IF_NONE_MATCH, etag)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(not_mod.status(), StatusCode::NOT_MODIFIED);
    let empty = not_mod.into_body().collect().await?.to_bytes();
    assert!(empty.is_empty());
    Ok(())
}

#[tokio::test]
async fn html_gzip_cache_serves_identical_precompressed_bytes_on_repeat_requests()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/overview/dashboard")
                .header(header::ACCEPT_ENCODING, "gzip")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok()),
        Some("gzip")
    );
    let first_bytes = first.into_body().collect().await?.to_bytes();

    let hits_before = perf_http::perf_telemetry_snapshot().cache_hits;
    let second = app
        .oneshot(
            Request::builder()
                .uri("/overview/dashboard")
                .header(header::ACCEPT_ENCODING, "gzip")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(second.status(), StatusCode::OK);
    let second_bytes = second.into_body().collect().await?.to_bytes();
    assert_eq!(first_bytes, second_bytes);
    assert!(
        perf_http::perf_telemetry_snapshot().cache_hits > hits_before,
        "repeat HTML gzip request should hit HTML_GZIP_CACHE"
    );
    Ok(())
}

#[tokio::test]
async fn html_pages_compress_with_gzip_preserve_no_store_and_conditionally_load_scripts(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());

    let ov_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/overview/dashboard")
                .header(header::ACCEPT_ENCODING, "gzip")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(ov_resp.status(), StatusCode::OK);
    assert_eq!(
        ov_resp
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok()),
        Some("gzip")
    );
    assert_eq!(
        ov_resp
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let gz_bytes = ov_resp.into_body().collect().await?.to_bytes();
    let mut dec = flate2::read::GzDecoder::new(gz_bytes.as_ref());
    let mut ov_html = String::new();
    std::io::Read::read_to_string(&mut dec, &mut ov_html)?;
    assert!(
        gz_bytes.len() < ov_html.len() / 3,
        "expected >=67% gzip savings on overview HTML (gz={} raw={})",
        gz_bytes.len(),
        ov_html.len()
    );
    assert!(ov_html.contains("/assets/fdai-console-i18n.js?v="));
    assert!(ov_html.contains("/assets/fdai-advisor-inline.js?v="));
    assert!(!ov_html.contains("src=\"/assets/fdai-console-i18n-catalog.js"));
    assert!(!ov_html.contains("src=\"/assets/fdai-chat-engine.js"));
    assert!(!ov_html.contains("src=\"/assets/fdai-subscription-shield-inline.js"));

    let chat_resp = app
        .oneshot(Request::builder().uri("/chat").body(Body::empty())?)
        .await?;
    assert_eq!(chat_resp.status(), StatusCode::OK);
    let chat_html = String::from_utf8(chat_resp.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(chat_html.contains("/assets/fdai-chat-engine.js?v="));
    assert!(!chat_html.contains("src=\"/assets/fdai-advisor-inline.js"));
    assert!(!chat_html.contains("src=\"/assets/fdai-subscription-shield-inline.js"));
    Ok(())
}

#[tokio::test]
async fn sse_streams_are_never_gzip_compressed() -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/live/pulse")
                .header(header::ACCEPT_ENCODING, "gzip, deflate")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers().get(header::CONTENT_ENCODING).is_none(),
        "SSE text/event-stream must never be gzip-buffered"
    );
    Ok(())
}

#[tokio::test]
async fn health_metrics_exports_gzip_304_and_cache_telemetry_and_global_body_limit_enforces_413(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());

    let metrics_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health/metrics")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(metrics_resp.status(), StatusCode::OK);
    let body = String::from_utf8(
        metrics_resp
            .into_body()
            .collect()
            .await?
            .to_bytes()
            .to_vec(),
    )?;
    assert!(body.contains("fdai_console_gzip_responses_total"));
    assert!(body.contains("fdai_console_gzip_bytes_saved_total"));
    assert!(body.contains("fdai_console_static_304_total"));
    assert!(body.contains("fdai_console_cache_hits_total"));
    assert!(body.contains("fdai_console_cache_misses_total"));

    let oversized = vec![b'a'; GLOBAL_MAX_REQUEST_BODY_BYTES + 1024];
    let limit_resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/chat/ui-action")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(oversized))?,
        )
        .await?;
    assert_eq!(limit_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    Ok(())
}

#[tokio::test]
async fn console_capabilities_negotiates_accept_language_and_explicit_lang_query(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());

    // Default without header -> canonical English
    let en_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/capabilities")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(en_resp.status(), StatusCode::OK);
    let en_json: serde_json::Value =
        serde_json::from_slice(&en_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(en_json.get("locale").and_then(|v| v.as_str()), Some("en"));

    // Accept-Language: ko-KR -> Korean
    let ko_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/capabilities")
                .header("Accept-Language", "ko-KR,ko;q=0.9,en-US;q=0.8")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(ko_resp.status(), StatusCode::OK);
    let ko_json: serde_json::Value =
        serde_json::from_slice(&ko_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(ko_json.get("locale").and_then(|v| v.as_str()), Some("ko"));

    // Explicit ?lang=en overrides Accept-Language: ko-KR
    let override_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/capabilities?lang=en")
                .header("Accept-Language", "ko-KR,ko;q=0.9")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(override_resp.status(), StatusCode::OK);
    let ov_json: serde_json::Value =
        serde_json::from_slice(&override_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(ov_json.get("locale").and_then(|v| v.as_str()), Some("en"));
    Ok(())
}

#[tokio::test]
async fn lite_to_enterprise_stencil_transition_expands_panels_and_reflects_readyz_and_licensing(
) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let upstream_url = format!("http://{}", listener.local_addr()?);
    let fixture = Router::new()
        .route("/healthz", get(|| async { (StatusCode::OK, Json(json!({"status": "ok"}))) }))
        .route(
            "/v1/licensing/notice",
            get(|headers: HeaderMap| async move {
                let now = fdai_http_runtime::format_utc_rfc3339_now();
                let notice = match headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
                    Some("Bearer licensed-enterprise") => "none",
                    _ => "not-activated",
                };
                (
                    StatusCode::OK,
                    [(HeaderName::from_static("x-fdai-entitlement"), "none")],
                    Json(json!({
                        "notice": notice,
                        "observed_at": now,
                        "trial_expires_at": Value::Null,
                    })),
                )
            }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, fixture).await });

    // 1. Lite edition restricts panels and blocks Enterprise routes (e.g. cost governance)
    let mut lite_state = AppState::from_repo_root(test_state().workspace_root, upstream_url.clone());
    let lite_policy = stencil::StencilPolicy::from_layers(
        stencil::StencilLayerInput::default(),
        stencil::StencilLayerInput {
            edition: Some("lite-observe-alert"),
            stencil_id: Some("lite-observe-alert"),
            enforce: Some("1"),
            ..Default::default()
        },
    )
    .map_err(|e| format!("lite stencil failed: {e}"))?;
    let lite_count = lite_policy.enabled_panels.len();
    lite_state.stencil = Arc::new(lite_policy);
    let lite_app = build_router(lite_state);

    let lite_ready = lite_app
        .clone()
        .oneshot(Request::builder().uri("/readyz").body(Body::empty())?)
        .await?;
    assert_eq!(lite_ready.status(), StatusCode::OK);
    let lite_ready_json: Value =
        serde_json::from_slice(&lite_ready.into_body().collect().await?.to_bytes())?;
    assert_eq!(lite_ready_json["stencil"]["stencilId"], "lite-observe-alert");
    assert_eq!(lite_ready_json["enabled_panels"].as_u64(), Some(lite_count as u64));

    // 2. Full Enterprise expands panels to the complete catalog and reflects licensing notice
    let mut ent_state = AppState::from_repo_root(test_state().workspace_root, upstream_url);
    let ent_policy = stencil::StencilPolicy::from_layers(
        stencil::StencilLayerInput::default(),
        stencil::StencilLayerInput {
            edition: Some("full-enterprise"),
            stencil_id: Some("full-enterprise"),
            enforce: Some("1"),
            ..Default::default()
        },
    )
    .map_err(|e| format!("enterprise stencil failed: {e}"))?;
    let ent_count = ent_policy.enabled_panels.len();
    assert!(ent_count > lite_count, "enterprise ({ent_count}) must expand panels beyond lite ({lite_count})");
    ent_state.stencil = Arc::new(ent_policy);
    let ent_app = build_router(ent_state);

    let ent_ready = ent_app
        .clone()
        .oneshot(Request::builder().uri("/readyz").body(Body::empty())?)
        .await?;
    assert_eq!(ent_ready.status(), StatusCode::OK);
    let ent_ready_json: Value =
        serde_json::from_slice(&ent_ready.into_body().collect().await?.to_bytes())?;
    assert_eq!(ent_ready_json["stencil"]["stencilId"], "full-enterprise");
    assert_eq!(ent_ready_json["enabled_panels"].as_u64(), Some(ent_count as u64));

    // Accepted Enterprise carrier -> notice == "none"; unaccepted -> "not-activated"
    let lic_ok = ent_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .header(header::AUTHORIZATION, "Bearer licensed-enterprise")
                .body(Body::empty())?,
        )
        .await?;
    let lic_ok_json: Value =
        serde_json::from_slice(&lic_ok.into_body().collect().await?.to_bytes())?;
    assert_eq!(lic_ok_json["notice"], "none");

    let lic_unact = ent_app
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .body(Body::empty())?,
        )
        .await?;
    let lic_unact_json: Value =
        serde_json::from_slice(&lic_unact.into_body().collect().await?.to_bytes())?;
    assert_eq!(lic_unact_json["notice"], "not-activated");

    server.abort();
    Ok(())
}

#[tokio::test]
async fn strictly_lite_hides_watermark_only_when_both_console_and_operator_enforce_lite(
) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let upstream_url = format!("http://{}", listener.local_addr()?);
    let fixture = Router::new().route(
        "/v1/licensing/notice",
        get(|headers: HeaderMap| async move {
            let now = fdai_http_runtime::format_utc_rfc3339_now();
            match headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
            {
                Some("Bearer lite-operator") => (
                    StatusCode::OK,
                    Json(json!({
                        "notice": "none",
                        "observed_at": now,
                        "trial_expires_at": Value::Null,
                        "entitlement_mode": "lite-free",
                    })),
                ),
                Some("Bearer non-lite-operator") => (
                    StatusCode::OK,
                    Json(json!({
                        "notice": "not-activated",
                        "observed_at": Value::Null,
                    })),
                ),
                Some("Bearer unknown-mode") => (
                    StatusCode::OK,
                    Json(json!({
                        "notice": "none",
                        "observed_at": now,
                        "trial_expires_at": Value::Null,
                        "entitlement_mode": "spoofed-mode",
                    })),
                ),
                _ => (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({"notice": "not-activated", "observed_at": Value::Null})),
                ),
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, fixture).await });

    let mut lite_state = AppState::from_repo_root(test_state().workspace_root, upstream_url.clone());
    lite_state.stencil = Arc::new(
        stencil::StencilPolicy::from_layers(
            stencil::StencilLayerInput::default(),
            stencil::StencilLayerInput {
                edition: Some("lite-observe-alert"),
                stencil_id: Some("lite-observe-alert"),
                enforce: Some("1"),
                ..Default::default()
            },
        )
        .map_err(|e| format!("lite stencil failed: {e}"))?,
    );
    let lite_app = build_router(lite_state);

    // 1. Authenticated Lite Console + Lite Operator -> notice == "none" (watermark hidden)
    let ok_resp = lite_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .header(header::AUTHORIZATION, "Bearer lite-operator")
                .body(Body::empty())?,
        )
        .await?;
    let ok_json: Value = serde_json::from_slice(&ok_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(ok_json["notice"], "none");
    assert!(ok_json["valid_for_ms"].as_u64().unwrap_or(0) > 0);

    // 2. Unauthenticated request on Lite Console -> still fails closed to "not-activated"
    let anon_resp = lite_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .body(Body::empty())?,
        )
        .await?;
    let anon_json: Value =
        serde_json::from_slice(&anon_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(anon_json["notice"], "not-activated");

    // 3. Lite Console + non-Lite Operator ("not-activated") -> fails closed to "not-activated"
    let mismatch_op = lite_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .header(header::AUTHORIZATION, "Bearer non-lite-operator")
                .body(Body::empty())?,
        )
        .await?;
    let mismatch_op_json: Value =
        serde_json::from_slice(&mismatch_op.into_body().collect().await?.to_bytes())?;
    assert_eq!(mismatch_op_json["notice"], "not-activated");

    // 4. Unknown entitlement_mode -> fails closed to "not-activated"
    let bad_mode = lite_app
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .header(header::AUTHORIZATION, "Bearer unknown-mode")
                .body(Body::empty())?,
        )
        .await?;
    let bad_mode_json: Value =
        serde_json::from_slice(&bad_mode.into_body().collect().await?.to_bytes())?;
    assert_eq!(bad_mode_json["notice"], "not-activated");

    // 5. Enterprise Console MUST reject Operator's "lite-free" entitlement_mode (anti-spoofing)
    let mut ent_state = AppState::from_repo_root(test_state().workspace_root, upstream_url);
    ent_state.stencil = Arc::new(
        stencil::StencilPolicy::from_layers(
            stencil::StencilLayerInput::default(),
            stencil::StencilLayerInput {
                edition: Some("full-enterprise"),
                stencil_id: Some("full-enterprise"),
                enforce: Some("1"),
                ..Default::default()
            },
        )
        .map_err(|e| format!("enterprise stencil failed: {e}"))?,
    );
    let ent_app = build_router(ent_state);
    let spoof_resp = ent_app
        .oneshot(
            Request::builder()
                .uri("/api/v1/console/licensing/notice")
                .header(header::AUTHORIZATION, "Bearer lite-operator")
                .body(Body::empty())?,
        )
        .await?;
    let spoof_json: Value =
        serde_json::from_slice(&spoof_resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(spoof_json["notice"], "not-activated");

    server.abort();
    Ok(())
}

/// The FDAI service has no answer for these pages, so a call would only give 404. A page that needs such
/// data reads the database of the Console.
#[tokio::test]
async fn pages_call_only_paths_that_the_service_has() {
    const SERVED: [&str; 11] = [
        "/audit", "/browser-evidence", "/hil-queue", "/iam/self", "/incidents", "/kpi", "/local-auth/me",
        "/me/context", "/rules",
        "/rules/findings-summary", "/system/data-sources",
    ];
    let called = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
    let seen = called.clone();
    let service = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        seen.lock().expect("paths").insert(uri.path().to_string());
        async { axum::http::StatusCode::NOT_FOUND }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let server = tokio::spawn(async move { axum::serve(listener, service).await });
    let mut state = crate::AppState::from_repo_root(std::path::PathBuf::from("."), format!("http://{addr}"));
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let app = crate::build_router(state);
    for page in [
        "agents/capabilities", "agents/handover", "agents/skills", "chat/sessions",
        "evidence/conversations?q=a", "evidence/rca", "evidence/reports", "evidence/summary",
        "evidence/trace?correlation_id=corr-1", "labs/aks-commerce", "labs/assurance-twin?review=a/b%231",
        "labs/context-comparisons", "labs/conversation-assurance", "labs/forecast-learning",
        "operations/automation-blueprints", "operations/baselines", "operations/conversation-delivery",
        "operations/processes", "operations/provision", "operations/scheduled-continuations",
        "operations/scheduler-runs", "overview/control-assurance", "overview/cost-governance",
        "overview/dashboard", "overview/llm-cost",
    ] {
        let request = axum::http::Request::get(format!("/api/v1/{page}")).body(axum::body::Body::empty());
        let answer = tower::ServiceExt::oneshot(app.clone(), request.expect("request")).await.expect("answer");
        assert_eq!(answer.status(), axum::http::StatusCode::OK, "{page}");
    }
    server.abort();
    let unknown: Vec<String> =
        called.lock().expect("paths").iter().filter(|path| !SERVED.contains(&path.as_str())).cloned().collect();
    assert!(unknown.is_empty(), "the service has no answer for {unknown:?}");
}

/// A deployed Console has its own host name, so a check for a local address refused every decision there.
#[tokio::test]
async fn operations_writes_accept_the_consoles_own_address_and_refuse_other_sites(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(test_state());
    let own = "https://console.example.com";
    for (path, body) in [
        ("alerts/decision", r#"{"alert_id":"a1","decision":"expected","reason":"x"}"#),
        ("alerts/deleted-resources", r#"{"alert_ids":[]}"#),
        ("observability-closed-loop/reopen", r#"{"alert_ids":[]}"#),
        ("alert-mutes", r#"{"alert_id":"a1","kinds":[],"until":0}"#),
        ("alert-mutes/end", r#"{"id":""}"#),
        ("alert-mutes/suggestion", r#"{"id":"","hidden":true}"#),
        ("on-call", r#"{"revision":-1}"#),
        ("other-installations/confirm", r#"{"id":""}"#),
        ("other-installations/end", r#"{"id":""}"#),
        ("incidents", r#"{"title":"x","severity":"","subscription":"","resource":"","summary":""}"#),
        ("incidents/intervention", r#"{"correlation_id":"","action":"","reason":""}"#),
        (
            "incidents/hil-request",
            r#"{"correlation_id":"","action_type":"","target_resource_ref":"","reason":""}"#,
        ),
        ("hil-queue/decision", r#"{"approval_id":"","decision":"","reason":""}"#),
    ] {
        for (origin, expected) in [(own, StatusCode::BAD_REQUEST), ("https://evil.example", StatusCode::FORBIDDEN)] {
            let request = Request::builder()
                .method("POST")
                .uri(format!("/api/v1/operations/{path}"))
                .header(header::HOST, "console.example.com")
                .header(header::ORIGIN, origin)
                .header(header::REFERER, format!("{origin}/operations/alert-quality"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body))?;
            let response = app.clone().oneshot(request).await?;
            assert_eq!(response.status(), expected, "{path} from {origin}");
        }
    }
    Ok(())
}
