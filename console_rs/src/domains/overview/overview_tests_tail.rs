// Included by tests.rs to keep the parent source below the 2,000-line SRP ceiling.
#[tokio::test]
async fn overview_all_8_apis_return_not_measured_when_postgres_unreachable() -> Result<(), String> {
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
        "/api/v1/overview/summary",
        "/api/v1/overview/dashboard?window=1h",
        "/api/v1/overview/resources?limit=20&offset=0&search=nsg",
        "/api/v1/overview/outcomes?period=30d",
        "/api/v1/overview/control-assurance",
        "/api/v1/overview/verticals?period=30d",
        "/api/v1/overview/cost-governance?surface=overview",
        "/api/v1/overview/llm-cost?range=30d",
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
    let (code, summary) = get_json_with_auth(&app, "/api/v1/overview/summary", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        summary.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        summary.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        summary.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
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
        get_json_with_auth(&app, "/api/v1/overview/dashboard?window=24h", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        dash.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        dash.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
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
        "/api/v1/overview/resources?limit=15&offset=0&lens=availability",
        None,
    )
    .await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        res_p1.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        res_p1.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
    let page1_len = res_p1
        .pointer("/data/resources")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    assert!(page1_len > 0 && page1_len <= 15);

    let (code, res_p2) = get_json_with_auth(
        &app,
        "/api/v1/overview/resources?limit=15&offset=15&search=nsg",
        None,
    )
    .await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        res_p2.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        res_p2
            .pointer("/data/filters/offset")
            .and_then(Value::as_u64),
        Some(15)
    );

    // 4. Outcomes
    let (code, out) =
        get_json_with_auth(&app, "/api/v1/overview/outcomes?period=30d", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        out.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        out.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        out.pointer("/data/unmeasured_boundaries/cost_per_event/measurement_state")
            .and_then(Value::as_str),
        Some("not-measured")
    );

    // 5. Control assurance
    let (code, ctrl) = get_json_with_auth(&app, "/api/v1/overview/control-assurance", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        ctrl.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        ctrl.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        ctrl.pointer("/data/policy_escape_tolerance")
            .and_then(Value::as_i64),
        Some(0)
    );

    // 6. Verticals
    let (code, verts) =
        get_json_with_auth(&app, "/api/v1/overview/verticals?period=30d", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        verts.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        verts.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
    assert_eq!(
        verts
            .pointer("/data/unattributed_policy/separated")
            .and_then(Value::as_bool),
        Some(true)
    );

    // 7. Cost governance
    let (code, cost) = get_json_with_auth(
        &app,
        "/api/v1/overview/cost-governance?surface=overview&budget=all",
        None,
    )
    .await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        cost.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        cost.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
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
    assert!(
        budget_opts >= 1,
        "expected real budget_options from postgres"
    );
    let cost_serialized = cost.to_string();
    assert!(
        !cost_serialized.contains("prod-core-kr")
            && !cost_serialized.contains("prod-data-platform"),
        "postgres-direct cost-governance must never emit fake sample subscription names"
    );

    // 8. LLM cost
    let (code, llm) = get_json_with_auth(&app, "/api/v1/overview/llm-cost?range=30d", None).await?;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        llm.get("source").and_then(Value::as_str),
        Some("postgres-direct")
    );
    assert_eq!(
        llm.get("measurement_status").and_then(Value::as_str),
        Some("measured")
    );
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
    assert_eq!(
        overview_repo::classify_audit_series("hil.requested"),
        "human"
    );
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
        overview_repo::infer_resource_type_from_ref(
            &extracted,
            "compute.vm.environment-tag.required"
        ),
        "compute.vm"
    );
}

#[test]
fn overview_repo_humanized_collector_and_source_labels_cover_known_codes() {
    assert_eq!(
        overview_repo::collector_status_label_ko("disabled"),
        "비활성"
    );
    assert_eq!(
        overview_repo::collector_status_label_ko("enabled"),
        "정상 활성"
    );
    assert_eq!(
        overview_repo::collector_status_label_ko("completed"),
        "정상 활성"
    );
    assert_eq!(
        overview_repo::collector_status_label_ko("degraded"),
        "부분 수집"
    );
    assert_eq!(
        overview_repo::collector_status_label_ko("unconfigured"),
        "미설정"
    );
    assert_eq!(overview_repo::collector_status_label_ko("failed"), "오류");
    assert_eq!(
        overview_repo::collector_status_label_ko("unknown_xyz"),
        "확인 필요"
    );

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
    assert_eq!(
        overview_repo::source_label_ko("cost-observation"),
        "비용 관측 기록"
    );
    assert_eq!(overview_repo::source_label_ko("audit_log"), "감사 기록");
    assert_eq!(
        overview_repo::resource_type_label_ko("subscription"),
        "Azure 구독"
    );
    assert_eq!(
        overview_repo::resource_type_label_ko("log workspace"),
        "로그 분석 작업 영역"
    );
    assert_eq!(
        overview_repo::resource_type_label_ko("action group"),
        "알림 작업 그룹"
    );
    assert_eq!(
        overview_repo::resource_type_label_ko("object storage"),
        "스토리지 계정"
    );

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

    let (p2, i2, h2) =
        overview_repo::resolve_audit_deep_link(43, None, "corr-inc-09", "sre", "incident.detected");
    assert_eq!(p2, "incidents");
    assert_eq!(i2, "corr-inc-09");
    assert_eq!(h2, "/operations/incidents?item=corr-inc-09");

    let (p3, i3, h3) =
        overview_repo::resolve_audit_deep_link(44, None, "corr-wf-12", "auto", "workflow.executed");
    assert_eq!(p3, "trace");
    assert_eq!(i3, "corr-wf-12");
    assert_eq!(h3, "/evidence/trace?item=corr-wf-12");

    let (p4, i4, h4) =
        overview_repo::resolve_audit_deep_link(45, None, "", "auto", "measurement.control_loop.v1");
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
    assert!(
        !TEMPLATE.contains("id=\"ovScatterSvg\" class=\"main-chart-svg cs-ut-interactive-svg\"")
    );
    assert!(
        !TEMPLATE.contains("class=\"main-chart-svg cs-ut-interactive-svg\" id=\"ovScatterSvg\"")
    );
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
    assert_eq!(
        upstream["recent_observations"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(upstream["scatter_points"].as_array().map(Vec::len), Some(1));
    assert_eq!(upstream["posture"]["event_count"], json!(371));
    assert_eq!(upstream["posture"]["enforce_share"], json!(0.0));
    assert_eq!(upstream["posture"]["audit_sample"]["row_count"], json!(371));
    assert_eq!(upstream["signals"]["hil_pending"], json!(18));
    assert_eq!(
        upstream["timeline_meta"]["anchor_epoch_ms"],
        json!(1795874374000_i64)
    );
    assert_eq!(upstream["timeline_meta"]["point_count"], json!(16));
    assert_eq!(upstream["kpi"]["event_count"], json!(371));

    // Valid upstream values preserved without overwrite
    assert_eq!(upstream["kpi"]["hil_pending"], json!(7));
    assert_eq!(upstream["posture"]["shadow_share"], json!(0.91));
    assert_eq!(upstream["signals"]["active_incidents"], json!(3));

    // "not-measured" upgraded to "measured" while upstream "measured" is preserved
    assert_eq!(
        upstream["metric_states"]["auto-resolution"],
        json!("measured")
    );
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
        TEMPLATE.contains("<div class=\"insp-title\">지금 할 일</div>"),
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
        TEMPLATE
            .contains("clip-path: polygon(50% 0%, 100% 25%, 100% 75%, 50% 100%, 0% 75%, 0% 25%)"),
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
        shell_js.contains(
            "id=\"fdaiQuickJumpBtn\" aria-label=\"통합 검색 (Ctrl+K)\"><span>검색</span>"
        ),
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
        "acInstanceByInput",
        "csAcMountKind",
        "reconfigure",
        "fdai:ac-select",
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

    // 6. Custom resource autocomplete mounts must upgrade default auto-mounts instead of bailing on csAcMounted
    let gov_onto_js = include_str!("../../../templates/governance/scripts/06-load-live-ontology-explore.js");
    let gov_onto_kg_js = include_str!("../../../templates/governance/scripts/07-hydrate-live-ontology.js");
    let gov_lin_arch_js = include_str!("../../../templates/governance/scripts/08-select-lineage-graph-node.js");
    let gov_blast_js = include_str!("../../../templates/governance/scripts/09-hydrate-live-architecture.js");
    let gov_wf_js = include_str!("../../../templates/governance/scripts/10c-workflow-studio.js");
    for (name, src) in [
        ("06-load-live-ontology-explore.js", gov_onto_js),
        ("07-hydrate-live-ontology.js", gov_onto_kg_js),
        ("08-select-lineage-graph-node.js", gov_lin_arch_js),
        ("09-hydrate-live-architecture.js", gov_blast_js),
        ("10c-workflow-studio.js", gov_wf_js),
    ] {
        assert!(
            !src.contains("csAcMounted === \"1\"") && !src.contains("csAcMounted !== \"1\""),
            "{name} must guard on csAcMountKind instead of csAcMounted so shell default auto-mount never shadows custom onSelect handlers"
        );
    }
    assert!(
        gov_onto_js.contains("inp.dataset.csAcMountKind === \"custom\"")
            && gov_onto_kg_js.contains("kgInp.dataset.csAcMountKind === \"custom\"")
            && gov_lin_arch_js.contains("linSearchInp?.addEventListener(\"fdai:ac-select\""),
        "ontology instance, knowledge-graph, and lineage search controls must wire custom autocomplete selection"
    );
}

#[test]
fn observed_azure_resources_kpi_binds_azure_count_not_total_ontology_rows() {
    assert!(
        TEMPLATE.contains("if (valEl) valEl.textContent = azRes !== null ? `${azRes.toLocaleString()}개` : \"미측정\";"),
        "Observed Azure Resources KPI card must render azure_resources as its primary value"
    );
    assert!(
        !TEMPLATE.contains("if (valEl) valEl.textContent = obsRes !== null ? `${obsRes.toLocaleString()}개` : \"미측정\";"),
        "Observed Azure Resources KPI card must not render total ontology rows (observed_resources) as the Azure resource count"
    );
    assert!(
        TEMPLATE.contains("if (typeof payload.azure_resources_total === \"number\" && cards[0])"),
        "Live pulse updates for the Observed Azure Resources KPI card must use azure_resources_total"
    );
    assert!(
        !TEMPLATE.contains("const nextTxt = `${payload.ontology_resources_total.toLocaleString()}개`;"),
        "Live pulse must not overwrite the Azure resource KPI with ontology_resources_total"
    );
    assert!(
        TEMPLATE.contains("Azure 리소스 ${fmtNum(azRes)}개 · 온톨로지 객체 ${fmtNum(obsRes)}개")
            && TEMPLATE.contains("Azure 리소스 ${fmtNum(azTot)}개 · 온톨로지 객체 ${fmtNum(obsTot)}개"),
        "Drawer metadata must clearly distinguish Azure resources from total ontology objects"
    );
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
    let clean_uri =
        format!("/overview/resources/resource/{resource_path}?q=aks-store-demo&view=list");
    let (status, html) = get_text(&app, &clean_uri)
        .await
        .expect("clean resource route");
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

#[test]
fn operating_outcomes_resolve_scope_refs_and_distinct_rule_titles() {
    let vm_scope_ref = "resource:scope-ddcc51d93c16973d/resource-group/rg-fdai-cg17-sec/providers/microsoft.compute/virtualmachines/cg-sec-18";
    let rg_scope_ref = "scope-ddcc51d93c16973d/resource-group/rg-vm-wus2";
    let sub_scope_ref = "scope-ddcc51d93c16973d/subscription/00000000-0000-0000-0000-000000000001";

    assert_eq!(
        overview_repo::infer_resource_type_from_ref(vm_scope_ref, ""),
        "compute.vm"
    );
    assert_eq!(
        overview_repo::infer_resource_type_from_ref(rg_scope_ref, ""),
        "resource-group"
    );
    assert_eq!(
        overview_repo::infer_resource_type_from_ref(sub_scope_ref, ""),
        "subscription"
    );
    assert_eq!(overview_repo::resource_type_label_ko(vm_scope_ref), "가상 머신");
    assert_eq!(overview_repo::resource_type_label_ko(rg_scope_ref), "리소스 그룹");
    assert_eq!(overview_repo::resource_type_label_ko(sub_scope_ref), "Azure 구독");

    // 1. Catalog metadata hit preserves canonical Korean/English titles and category domain
    let from_catalog = overview_repo::resolve_baseline_outcome_display(
        "rule:compute.vm.require-diagnostic-settings",
        vm_scope_ref,
        Some((
            "가상 머신 진단 로그 활성화 필수",
            "Require diagnostic settings on VMs",
            "compute.vm",
            "reliability",
        )),
        None,
    );
    assert_eq!(from_catalog.name, "가상 머신 진단 로그 활성화 필수");
    assert_eq!(from_catalog.name_en, "Require diagnostic settings on VMs");
    assert_eq!(from_catalog.resource_type, "compute.vm");
    assert_eq!(from_catalog.domain, "sre");

    // 2. Fallback when catalog is absent still resolves human-readable Korean title & canonical type,
    //    never leaking raw `scope-.../resource-group/...` paths.
    let vm_fallback = overview_repo::resolve_baseline_outcome_display(
        "rule:compute.vm.require-backup-policy",
        vm_scope_ref,
        None,
        None,
    );
    assert_eq!(vm_fallback.resource_type, "compute.vm");
    assert!(!vm_fallback.name.contains("scope-"));
    assert!(!vm_fallback.name.contains("resource-group/"));
    assert!(vm_fallback.name.contains("가상 머신"));

    let rg_fallback_a = overview_repo::resolve_baseline_outcome_display(
        "rule:resource-group.require-environment-tag",
        rg_scope_ref,
        None,
        None,
    );
    let rg_fallback_b = overview_repo::resolve_baseline_outcome_display(
        "rule:resource-group.require-owner-tag",
        rg_scope_ref,
        None,
        None,
    );
    assert_eq!(rg_fallback_a.resource_type, "resource-group");
    assert_eq!(rg_fallback_b.resource_type, "resource-group");
    assert!(!rg_fallback_a.name.contains("scope-"));
    assert!(!rg_fallback_b.name.contains("scope-"));

    // 3. Disambiguator ensures two distinct rules with identical heuristic names stay distinguishable
    let mut rows = vec![
        serde_json::json!({
            "id": "rule:resource-group.require-environment-tag",
            "name": rg_fallback_a.name,
            "name_en": rg_fallback_a.name_en,
        }),
        serde_json::json!({
            "id": "rule:resource-group.require-owner-tag",
            "name": rg_fallback_b.name,
            "name_en": rg_fallback_b.name_en,
        }),
    ];
    overview_repo::disambiguate_duplicate_outcome_names(&mut rows);
    let name_a = rows[0]["name"].as_str().unwrap_or("");
    let name_b = rows[1]["name"].as_str().unwrap_or("");
    assert_ne!(
        name_a, name_b,
        "distinct rules must not render identical duplicate labels: {name_a} vs {name_b}"
    );
    assert!(!name_a.contains("scope-") && !name_b.contains("scope-"));

    // 4. Overview JS template includes scope-ref & distinct rule-name defense-in-depth
    assert!(TEMPLATE.contains("isEnLocale"));
    assert!(TEMPLATE.contains("readableSlug"));
}
