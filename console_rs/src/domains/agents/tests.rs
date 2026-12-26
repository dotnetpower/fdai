use super::*;
use crate::build_router;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use std::collections::HashSet;
use std::path::PathBuf;
use tower::ServiceExt;

fn offline_state() -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut st = AppState::from_repo_root(root, "http://127.0.0.1:1".to_string());
    st.db = crate::db::DbHandle::from_dsn_opt(None, false);
    st
}

/// The array after `field` in the JavaScript object that starts at `start`.
fn js_list(script: &str, start: &str, field: &str) -> Vec<String> {
    let rest = script.split_once(start).map_or("", |(_, rest)| rest);
    let list = rest.split_once(&format!("{field}: [")).map_or("", |(_, list)| list);
    let list = list.split_once(']').map_or("", |(list, _)| list);
    let mut names: Vec<String> =
        list.split('"').skip(1).step_by(2).map(String::from).collect();
    names.sort();
    names
}

/// The console draws the agents from its own lists, so they must match the registry that runs.
#[test]
fn the_console_shows_the_agents_and_topics_that_really_run() {
    use fdai_agents::spec::SPECS;
    let graph = include_str!("../../../templates/agents/scripts/02-active-panel-id.js");
    let roster = include_str!("../../../templates/agents/scripts/01-panel-fresh-ttl-ms.js");
    let sorted = |names: Vec<String>| {
        let mut names = names;
        names.sort();
        names
    };
    let topics = |list: &[&str]| sorted(list.iter().map(|topic| (*topic).to_string()).collect());
    assert_eq!(PANTHEON_CATALOG.len(), SPECS.len());
    for spec in SPECS {
        let name = spec.name.as_str();
        let entry = PANTHEON_CATALOG.iter().find(|entry| entry.name == name);
        let entry = entry.unwrap_or_else(|| panic!("{name} is not in the console"));
        assert_eq!(entry.layer, format!("{:?}", spec.layer).to_lowercase(), "{name}");
        let owned = spec.owns.iter().map(|topic| {
            let words = topic.trim_start_matches("object.").split('-');
            words.map(|word| word[..1].to_uppercase() + &word[1..]).collect()
        });
        let shown = entry.owns.iter().map(|owned| (*owned).to_string()).collect();
        assert_eq!(sorted(shown), sorted(owned.collect()), "{name}");

        let item = format!("name: \"{name}\", id:");
        assert_eq!(js_list(roster, &item, "publishes"), topics(spec.owns), "{name}");
        assert_eq!(js_list(roster, &item, "subscribes"), topics(spec.subscribes), "{name}");
        let linked = |from: &[&str], to: fn(&fdai_agents::AgentSpec) -> &'static [&'static str]| {
            let others = SPECS.iter().filter(|other| other.name != spec.name);
            let linked = others.filter(|other| to(other).iter().any(|topic| from.contains(topic)));
            sorted(linked.map(|other| other.name.to_string()).collect())
        };
        let edge = format!("\n      {name}: {{ ");
        assert_eq!(js_list(graph, &edge, "downstream"), linked(spec.owns, |s| s.subscribes), "{name}");
        assert_eq!(js_list(graph, &edge, "upstream"), linked(spec.subscribes, |s| s.owns), "{name}");
    }
}

#[test]
fn agents_pantheon_catalog_preserves_15_agent_invariants() {
    assert_eq!(panel_ids().len(), 6);
    assert_eq!(PANTHEON_CATALOG.len(), 15);

    let names: HashSet<&str> = PANTHEON_CATALOG.iter().map(|a| a.name).collect();
    assert_eq!(names.len(), 15);

    let roots: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "root")
        .map(|a| a.name)
        .collect();
    assert_eq!(roots, vec!["Odin"]);

    let forseti_count = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "forseti")
        .count();
    let thor_count = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "thor")
        .count();
    let staff_count = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "staff")
        .count();
    assert_eq!((forseti_count, thor_count, staff_count), (6, 4, 4));

    let hard_deps: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.hard_dependency)
        .map(|a| a.name)
        .collect();
    assert_eq!(hard_deps, vec!["Vidar", "Saga"]);

    let hot_llm: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.hot_path_llm)
        .map(|a| a.name)
        .collect();
    assert_eq!(hot_llm, vec!["Forseti", "Bragi"]);

    // Single-writer invariant: all 39 owned objects have exactly one owning agent
    let mut owned_set: HashSet<&str> = HashSet::new();
    let mut owned_total = 0_usize;
    for agent in PANTHEON_CATALOG {
        for obj in agent.owns {
            owned_total += 1;
            assert!(
                owned_set.insert(obj),
                "single-writer violation: duplicate owner for object {obj}"
            );
        }
    }
    assert_eq!(owned_total, 39);
    assert_eq!(owned_set.len(), 39);

    // Authority separation: Var (Approver) != Thor (Executor)
    let var = canonical_pantheon_agent("var");
    let thor = canonical_pantheon_agent("thor");
    assert!(var.is_some() && thor.is_some());
    if let (Some(v), Some(t)) = (var, thor) {
        assert_ne!(v.name, t.name);
        assert_eq!(v.owns, &["Approval"]);
        assert_eq!(t.owns, &["ActionRun"]);
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let icons_dir = root.join("console_rs/assets/agent-icons");
    for agent in PANTHEON_CATALOG {
        let icon_file = icons_dir.join(format!("{}.svg", agent.slug));
        assert!(
            icon_file.exists(),
            "missing official icon for {}: {}",
            agent.name,
            icon_file.display()
        );
    }
}

#[tokio::test]
async fn agents_page_contains_all_6_panels_15_icons_and_zero_legacy_links(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let req = Request::builder().uri("/agents").body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let html = crate::shell::domain_contract_document("agents", &String::from_utf8_lossy(&bytes));

    for pid in PANELS {
        let needle = format!("data-panel-id=\"{pid}\"");
        assert!(html.contains(&needle), "missing panel section {needle}");
    }
    for agent in PANTHEON_CATALOG {
        assert!(
            html.contains(agent.icon),
            "missing icon reference {} in /agents HTML",
            agent.icon
        );
    }
    assert!(
        !html.contains("mockup-"),
        "legacy mockup-*.html link must not remain in rendered /agents HTML"
    );
    assert!(html.contains("/api/v1/agents/stream"));
    assert!(html.contains("fdai:live-pulse"));
    assert!(html.contains("agLivePulseBanner"));
    if let Some((static_markup, _)) = html.split_once("<script>") {
        for sample_leak in [
            "INC-2026-441",
            "corr-8a91f",
            "prod-aks-02",
            "리비전 #4",
            "19:30:00",
            "설치 6",
            "선언 6건",
        ] {
            assert!(
                !static_markup.contains(sample_leak),
                "static /agents HTML must not leak sample token `{sample_leak}` in Live default markup"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn agents_all_json_endpoints_return_200_and_not_measured_when_offline(
) -> Result<(), Box<dyn std::error::Error>> {
    let state = offline_state();
    let endpoints = [
        "/api/v1/agents/summary",
        "/api/v1/agents/pantheon",
        "/api/v1/agents/handover",
        "/api/v1/agents/activity?agent=Forseti&limit=25",
        "/api/v1/agents/skills",
        "/api/v1/agents/capabilities",
    ];

    for uri in endpoints {
        let app = build_router(state.clone());
        let req = Request::builder().uri(uri).body(Body::empty())?;
        let resp = app.oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK, "non-200 for {uri}");
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store"),
            "missing Cache-Control: no-store on {uri}"
        );
        assert_eq!(
            resp.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff"),
            "missing X-Content-Type-Options: nosniff on {uri}"
        );
        let bytes = resp.into_body().collect().await?.to_bytes();
        let parsed: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            parsed["domain"],
            json!("agents"),
            "domain mismatch on {uri}"
        );
        assert_eq!(
            parsed["measurement_state"],
            json!("not-measured"),
            "must report not-measured when upstream is offline on {uri}"
        );
        assert_eq!(parsed["read_only_surface"], json!(true));
        assert_eq!(parsed["grants_execution_authority"], json!(false));
    }
    Ok(())
}

#[tokio::test]
async fn agents_redteam_input_validation_and_single_pantheon_lookup(
) -> Result<(), Box<dyn std::error::Error>> {
    let state = offline_state();

    // Invalid agent filter must fail-closed with 400 Bad Request
    let app_bad = build_router(state.clone());
    let req_bad = Request::builder()
        .uri("/api/v1/agents/activity?agent=UnknownEvilAgent")
        .body(Body::empty())?;
    let resp_bad = app_bad.oneshot(req_bad).await?;
    assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);
    let bad_json: Value =
        serde_json::from_slice(&resp_bad.into_body().collect().await?.to_bytes())?;
    assert_eq!(bad_json["error"], json!("invalid_agent_name"));

    // Single agent lookup: known -> 200, unknown -> 404
    let app_ok = build_router(state.clone());
    let req_ok = Request::builder()
        .uri("/api/v1/agents/pantheon/forseti")
        .body(Body::empty())?;
    let resp_ok = app_ok.oneshot(req_ok).await?;
    assert_eq!(resp_ok.status(), StatusCode::OK);
    let ok_json: Value = serde_json::from_slice(&resp_ok.into_body().collect().await?.to_bytes())?;
    assert_eq!(ok_json["agent"]["name"], json!("Forseti"));
    assert_eq!(ok_json["read_only_surface"], json!(true));

    let app_404 = build_router(state);
    let req_404 = Request::builder()
        .uri("/api/v1/agents/pantheon/nonexistent")
        .body(Body::empty())?;
    let resp_404 = app_404.oneshot(req_404).await?;
    assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);
    let nf_json: Value = serde_json::from_slice(&resp_404.into_body().collect().await?.to_bytes())?;
    assert_eq!(nf_json["error"], json!("unknown_pantheon_agent"));

    // Auth header bounds check
    let mut hdrs = HeaderMap::new();
    let oversized = "Bearer ".to_string() + &"a".repeat(MAX_AUTH_HEADER_LEN + 8);
    if let Ok(val) = axum::http::HeaderValue::from_str(&oversized) {
        hdrs.insert(header::AUTHORIZATION, val);
    }
    assert!(extract_auth(&hdrs).is_none());

    Ok(())
}

#[tokio::test]
async fn agents_sse_stream_returns_event_stream_with_initial_snapshot(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let req = Request::builder()
        .uri("/api/v1/agents/stream")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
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
    let ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        ct.contains("text/event-stream"),
        "expected text/event-stream, got {ct}"
    );
    Ok(())
}

#[test]
fn agents_pantheon_loki_autonomous_upstream_and_attribution_invariants() {
    let autonomous: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.accept_autonomous_upstream)
        .map(|a| a.name)
        .collect();
    assert_eq!(autonomous, vec!["Loki"]);

    assert_eq!(
        repos::agents::attribute_pantheon_agent("Saga", "audit.record"),
        Some("Saga")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("fdai.core.control_loop", "risk_gate.unified"),
        Some("Forseti")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("fdai.system", "mimir.rule-source.observed"),
        Some("Mimir")
    );
    // A record without an owner stays without one. It is not Odin's work.
    assert_eq!(repos::agents::attribute_pantheon_agent("fdai.system", "job.finished"), None);
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.system",
            "decision-evidence.admission-retained"
        ),
        Some("Muninn")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("fdai.core.hil_resume", "hil.requested"),
        Some("Var")
    );

    let pred = repos::agents::build_agent_where_clause("Forseti");
    assert!(pred.contains("'Forseti'"));
    assert!(pred.contains("'fdai.core.control_loop'"));
}

#[tokio::test]
async fn agents_sse_lease_guard_tracks_active_stream_lifecycle(
) -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::atomic::Ordering;
    let state = offline_state();
    assert_eq!(state.active_sse.load(Ordering::SeqCst), 0);

    let app = build_router(state.clone());
    let req = Request::builder()
        .uri("/api/v1/agents/stream")
        .body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(state.active_sse.load(Ordering::SeqCst), 1);

    drop(resp);
    assert_eq!(state.active_sse.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn agents_postgres_direct_fallback_when_local_db_reachable(
) -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let state = AppState::from_repo_root_with_local_db(root, "http://127.0.0.1:1".to_string());
    if !state.db.is_configured() {
        return Ok(());
    }
    // Probe once; skip only when local PostgreSQL daemon is not running in this environment.
    let probe = repos::agents::fetch_actor_summary(&state.db).await;
    if !is_db_measured(&probe) {
        return Ok(());
    }

    let endpoints = [
        "/api/v1/agents/summary",
        "/api/v1/agents/pantheon",
        "/api/v1/agents/pantheon/forseti",
        "/api/v1/agents/pantheon/loki",
        "/api/v1/agents/handover",
        "/api/v1/agents/activity?agent=Forseti&limit=15",
        "/api/v1/agents/skills",
        "/api/v1/agents/capabilities",
    ];
    for uri in endpoints {
        let app = build_router(state.clone());
        let req = Request::builder().uri(uri).body(Body::empty())?;
        let resp = app.oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK, "non-200 for {uri}");
        let bytes = resp.into_body().collect().await?.to_bytes();
        let parsed: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            parsed["measurement_status"],
            json!("measured"),
            "expected measured on {uri}: {parsed}"
        );
        assert_eq!(
            parsed["measurement_state"],
            json!("measured"),
            "expected measurement_state=measured on {uri}"
        );
        assert_eq!(
            parsed["source"],
            json!("postgres-direct"),
            "expected postgres-direct on {uri}"
        );
        assert_eq!(parsed["grants_execution_authority"], json!(false));
        if uri == "/api/v1/agents/summary" {
            assert_eq!(parsed["data"]["window_days"], json!(7));
            let loki = &parsed["data"]["pantheon_activity"]["Loki"];
            assert_eq!(loki["observed"], json!(true));
            if loki["event_count"].as_i64().unwrap_or(0) == 0 {
                assert_eq!(loki["status"], json!("idle"));
                assert_eq!(loki["activity_label"], json!("최근 7일 활동 0건 · 대기"));
            }
        }
        if uri == "/api/v1/agents/pantheon/loki" {
            assert_eq!(parsed["agent"]["accept_autonomous_upstream"], json!(true));
            assert_eq!(parsed["live_activity"]["window_days"], json!(7));
        }
    }
    Ok(())
}

#[test]
fn agents_event_context_extracts_real_resource_and_never_fabricates_scope() {
    assert_eq!(
        repos::agents::extract_resource_name(
            "scope-ddcc51d93c16973d/resource-group/rg-fdai-ci-workers-wus3/providers/microsoft.app/jobs/caj-fdai-ci-general"
        ),
        "caj-fdai-ci-general"
    );
    assert_eq!(
        repos::agents::extract_resource_name(
            "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-orders-01/"
        ),
        "vm-orders-01"
    );
    // Empty input must stay empty — never fabricated as a synthetic scope label
    assert_eq!(repos::agents::extract_resource_name(""), "");
    assert_eq!(repos::agents::extract_resource_name("   "), "");

    let entry = json!({
        "rule_id": "compute.vm.environment-tag.required",
        "action": {
            "target_resource_ref": "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Compute/virtualMachines/vm-api-01",
            "action_type": "remediate.tag-add"
        }
    });
    let mut ctx = repos::agents::extract_entry_event_context(&entry);
    assert_eq!(ctx.target_resource_name, "vm-api-01");
    assert_eq!(ctx.rule_id, "compute.vm.environment-tag.required");
    assert_eq!(ctx.remediation_action, "remediate.tag-add");
    assert_eq!(ctx.severity, "");

    let overlay = repos::agents::EventContext {
        target_resource_name: "should-not-overwrite".to_string(),
        severity: "high".to_string(),
        incident_number: "INC-1001".to_string(),
        incident_state: "open".to_string(),
        ..repos::agents::EventContext::default()
    };
    repos::agents::merge_event_context(&mut ctx, &overlay);
    assert_eq!(ctx.target_resource_name, "vm-api-01");
    assert_eq!(ctx.severity, "high");
    assert_eq!(ctx.incident_number, "INC-1001");
    assert_eq!(ctx.incident_state, "open");
}

#[tokio::test]
async fn agents_page_uses_humanize_local_clock_shimmer_and_zero_synthetic_scope(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let req = Request::builder().uri("/agents").body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let html = crate::shell::domain_contract_document("agents", &String::from_utf8_lossy(&bytes));

    let (static_markup, script_part) = html
        .split_once("<script>")
        .ok_or("missing inline script in /agents HTML")?;
    assert!(!static_markup.contains("구독 전체"));
    assert!(!script_part.contains("innerHTML"));
    assert!(!script_part.contains("formatUtcShort"));
    for needle in [
        "fdaiV1Humanize",
        "localClock",
        "ruleId",
        "remediationAction",
        "severity",
        "fdaiV1Shimmer",
        "fdai-svg-live-ring",
        "actLivePulseBanner",
    ] {
        assert!(
            html.contains(needle),
            "missing expected Phase-5 integration `{needle}` in /agents HTML"
        );
    }
    Ok(())
}

#[tokio::test]
async fn agents_round2_calm_slate_invariants_and_6panel_upgrades(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let req = Request::builder().uri("/agents").body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let html = crate::shell::domain_contract_document("agents", &String::from_utf8_lossy(&bytes));

    let (static_markup, script_part) = html
        .split_once("<script>")
        .ok_or("missing inline script in /agents HTML")?;

    // 1) Calm Slate SVG invariant: 0 colored borders on Constellation & Pantheon Org Tree nodes
    assert!(
        !static_markup.contains("stroke=\"var(--sig-"),
        "SVG nodes in /agents and /agents/pantheon must use neutral hairline stroke, not colored borders"
    );

    // 2) Required Round 2 structural primitives & interactive hooks across all 6 panels
    for needle in [
        "orgResourceSearch",
        "orgCanvasSummaryCard",
        "hoDirtyBar",
        "hoAgentFindingsBox",
        "checksByAgent",
        "data-no-float-open",
        "data-act-step-mode",
        "actOpenStepDetailBtn",
        "actHeatmapFilterChip",
        "skillFacetEligibleCnt",
        "skillKindWfCnt",
        "skillCategoryFilter",
        "visibleLimit",
        "data-cap-effect-tab",
        "cs-stepper",
        "cs-subtabs",
        "cs-dr-section",
        "ag-cap-mini-dots",
    ] {
        assert!(
            html.contains(needle),
            "missing Round 2 UI/UX upgrade hook `{needle}` in /agents HTML"
        );
    }
    assert!(!script_part.contains("innerHTML"));
    assert!(!script_part.contains("outerHTML"));

    // 3) Wave 1 invariants: closed popover display:none, >=12px font floor, 0 colored rails, bounded pagination/lazy views
    assert!(
        static_markup.contains(".ag-live-popover {\n") && static_markup.contains("display: none;"),
        "closed .ag-live-popover must use display:none to prevent bounding-box text overlap"
    );
    for bad_font in [
        "font-size: 9px",
        "font-size: 10px",
        "font-size: 11px",
        "font-size: 11.5px",
        "font-size:9px",
        "font-size:10px",
        "font-size:11px",
        "font-size:11.5px",
        "font-size=\"9.5\"",
        "font-size=\"10\"",
        "font-size=\"11\"",
        "font-size=\"11.5\"",
        "\"font-size\", \"9.5\"",
    ] {
        assert!(
            !html.contains(bad_font),
            "sub-12px font token `{bad_font}` violates Wave 1 R010 >=12px floor"
        );
    }
    for wave1_hook in [
        "capLoadMoreBtn",
        "actTrajLoadMoreBtn",
        "actLogLoadMoreBtn",
        "logVisibleLimit",
        "ag-roster-table",
        "ag-log-table",
        "word-break: keep-all;",
        "cs-status-inline",
        "cs-subpanel",
        "agLeadSummary",
        "ag-agent-tag",
        "createStatusInlineEl",
        "WORKFLOW_KO",
        "ACTION_TYPE_KO",
        "CAPABILITY_KO",
        "OBJECT_TYPE_KO",
        "cleanParens",
        "formatDurationKo",
        "shortRefId",
        "debounce(",
        "rafThrottle(",
        "AbortController",
        "visibilitychange",
        "pagehide",
        "lastAgentsSseSig",
        "lastConstellationSig",
        "PANEL_FRESH_TTL_MS",
        "content-visibility: auto",
        "data-sortable",
        "exportCsvSafe",
        "flashButtonFeedback",
        "hoExportCsvBtn",
        "actExportCsvBtn",
        "hoEditError",
        "hoMemoStatus",
        "data-armed",
        "syncAllFilterResetChips",
        "pantheonAbortCtrl",
        "agentDetailAbortCtrl",
        "fdaiSetInlineInspectorContent",
        "data-float-scrim=\"none\"",
        "closeSafeAgentDrawer",
        "buildAgentChatPrompt",
        "syncGlobalSubscriptionScope",
        "fdai:urlstatechange",
        "overscroll-behavior: contain",
        "agArrowActive",
        "is-unmeasured",
        "ag-swim-step-idx",
        "is-single-point",
        "actSwimExpandBtn",
        "shape-rendering: geometricPrecision",
        "setPanelBusy",
        "createEmptyStateEl",
        "humanizeErrorReason",
        "agManualRefreshBtn",
        "actManualRefreshBtn",
        "is-stale",
        "data-retry-panel",
        "aria-busy",
        "data-reduced-motion=\"true\"",
        "@media print",
        "@media (max-width: 1024px)",
        "ag-tile-title-btn",
        "prefersReducedMotion",
        "themeObserver",
    ] {
        assert!(
            html.contains(wave1_hook),
            "missing Wave 1-9 layout/diet/humanize/perf/ux/journey/viz/resilience/a11y hook `{wave1_hook}`"
        );
    }
    // 4) Wave 3 jargon-free static HTML checks
    for bad_jargon in ["Bus-Factor", "3-Branch", "ActionType", "상관 ID"] {
        assert!(
            !static_markup.contains(bad_jargon),
            "static visible HTML in /agents must avoid unexplained internal jargon `{bad_jargon}`"
        );
    }
    Ok(())
}

#[tokio::test]
async fn agents_wave10_final_zero_defect_hardening_lock() -> Result<(), Box<dyn std::error::Error>>
{
    let app = build_router(offline_state());
    let req = Request::builder().uri("/agents").body(Body::empty())?;
    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await?.to_bytes();
    let html = crate::shell::domain_contract_document("agents", &String::from_utf8_lossy(&bytes));
    let (static_markup, script_part) = html
        .split_once("<script>")
        .ok_or("missing inline script in /agents HTML")?;

    // R093: Zero XSS sinks across entire inline script
    for xss_sink in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "javascript:",
    ] {
        assert!(
            !script_part.contains(xss_sink),
            "XSS sink `{xss_sink}` must never appear in /agents inline script"
        );
    }

    // R096: Zero broken href="#" links
    assert!(
        !html.contains("href=\"#\""),
        "broken placeholder link href=\"#\" must not exist in /agents HTML"
    );

    // R094: Core 15-Pantheon governance invariants clearly surfaced
    for invariant_cue in ["승인(Var) ≠ 실행(Thor)", "Loki", "5단계 준비 · 권한 분리"]
    {
        assert!(
            html.contains(invariant_cue),
            "missing 15-Pantheon governance invariant cue `{invariant_cue}`"
        );
    }

    // R091/R092/R099: Honest SSE reconnect/pause/stopped state & hoisted zero-TDZ state
    for lock_token in [
        "let agentsSseState = \"idle\";",
        "const PANEL_FRESH_TTL_MS = 6000;",
        "const panelAbortCtrls = new Map();",
        "const panelLastFetchedAt = new Map();",
        "let themeObserver = null;",
        "일시정지됨 · 클릭하여 재개",
        "재연결 중단 · 클릭하여 복구",
        "ag-tj-route",
        "ag-tj-metrics",
        "ag-tj-phases",
        "ag-tj-links",
        "ag-tj-steps",
        "groupTrajectoriesForDisplay",
        "computeTrajectoryMetrics",
        "actStepsExpandAllBtn",
    ] {
        assert!(
            script_part.contains(lock_token) || html.contains(lock_token),
            "missing Wave 10 / Trajectory hardening lock `{lock_token}`"
        );
    }

    // R097: Zero colored SVG node borders & zero colored left/top accent rails
    assert!(!static_markup.contains("stroke=\"var(--sig-"));
    assert!(!static_markup.contains("border-left: 3px solid var(--sig-"));
    assert!(!static_markup.contains("border-top: 3px solid var(--sig-"));
    Ok(())
}

#[test]
fn agents_merge_db_enrichment_fills_empty_upstream_without_overwriting_valid_values() {
    let mut empty_activity = json!({
        "source": "operator-service",
        "items": [],
        "total_matching": 0,
        "returned": 0
    });
    assert!(upstream_activity_needs_db_enrichment(&empty_activity));
    let db_activity = json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "total_matching": 42,
        "returned": 1,
        "items": [{
            "seq": 101,
            "canonical_agent": "Forseti",
            "action_kind": "control_loop.t1_evaluate"
        }],
        "correlations": [{"correlation_id": "corr-1", "event_count": 3}]
    });
    assert!(merge_agents_db_enrichment(
        &mut empty_activity,
        &db_activity
    ));
    assert_eq!(empty_activity["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(empty_activity["total_matching"], json!(42));
    assert_eq!(empty_activity["returned"], json!(1));
    assert_eq!(
        empty_activity["correlations"][0]["correlation_id"],
        json!("corr-1")
    );
    assert_eq!(empty_activity["source"], json!("operator-service"));
    assert!(!upstream_activity_needs_db_enrichment(&empty_activity));

    let mut partial_summary = json!({
        "items": [{"seq": 999, "actor": "Odin"}],
        "audit_total": 7
    });
    assert!(upstream_summary_needs_db_enrichment(&partial_summary));
    let db_summary = json!({
        "measurement_status": "measured",
        "audit_total": 120,
        "status_counts": {"working": 2, "watching": 3, "idle": 10, "unobserved": 0},
        "pantheon_activity": {"Odin": {"event_count": 12, "status": "working"}},
        "actors": [{"actor": "Odin", "event_count": 12}],
        "items": [{"seq": 1, "actor": "db-should-not-overwrite"}]
    });
    assert!(merge_agents_db_enrichment(
        &mut partial_summary,
        &db_summary
    ));
    assert_eq!(partial_summary["items"][0]["seq"], json!(999));
    assert_eq!(partial_summary["audit_total"], json!(7));
    assert_eq!(partial_summary["status_counts"]["working"], json!(2));
    assert_eq!(
        partial_summary["pantheon_activity"]["Odin"]["event_count"],
        json!(12)
    );
    assert!(!upstream_summary_needs_db_enrichment(&partial_summary));

    let mut agent_events = json!({"items": [
        {"type": "agent.event", "seq": 5, "created_at_ms": 3_000},
        {"type": "agent.event", "seq": 4, "created_at_ms": 1_000}
    ]});
    let audited = json!({
        "measurement_status": "measured",
        "returned": 1,
        "items": [{"seq": 900, "created_at_ms": 2_000}]
    });
    assert!(merge_agents_db_enrichment(&mut agent_events, &audited));
    let shown: Vec<_> = agent_events["items"].as_array().expect("items").iter().map(|i| &i["seq"]).collect();
    assert_eq!(shown, [&json!(5), &json!(900)], "the newest of both records");
    assert_eq!(agent_events["returned"], json!(2));

    let mut untouched = json!({"items": []});
    let db_unmeasured = json!({
        "measurement_status": "not-measured",
        "items": [{"seq": 500}],
        "total_matching": 1
    });
    assert!(!merge_agents_db_enrichment(&mut untouched, &db_unmeasured));
    assert_eq!(untouched, json!({"items": []}));
}

#[test]
fn agents_supplementary_attribution_and_recency_status_are_honest() {
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.delivery.azure_inventory_observer",
            "azure.resource_graph.observe"
        ),
        Some("Huginn")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai-aks-observer-provision-executor",
            "aks_observer.job.progress"
        ),
        Some("Thor")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai-aks-observer-provision-executor",
            "aks_observer.image.verify"
        ),
        Some("Vidar")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "local-console-operator",
            "hil.aks_observer.owner_immediate_approve"
        ),
        Some("Var")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.delivery.ontology_projection",
            "ontology.resource.projected"
        ),
        Some("Muninn")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("console-v1-operator", "settings.general.patch"),
        Some("Saga")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.pantheon.forseti",
            "control_loop.t0_evaluate"
        ),
        Some("Forseti")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.pantheon.forseti.t0_opa",
            "analyzer.finding.detected"
        ),
        Some("Forseti")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.delivery.azure_log_observer",
            "azure.monitor.metrics.read"
        ),
        Some("Heimdall")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.delivery.azure_log_observer",
            "Microsoft.Compute/virtualMachines/write"
        ),
        Some("Huginn")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai.delivery.rule_evaluator",
            "fdai.rule_evaluator.tick"
        ),
        Some("Mimir")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("console-chat", "conversation.turn"),
        Some("Bragi")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent(
            "fdai-model-provision-executor",
            "model.provision.execute"
        ),
        Some("Thor")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("fdai-live-cve-sync", "cve.sync.tick"),
        Some("Huginn")
    );
    assert_eq!(
        repos::agents::attribute_pantheon_agent("fdai-cve-sync-worker", "cve.sync.worker"),
        Some("Huginn")
    );
    let forseti_where = repos::agents::build_agent_where_clause("Forseti");
    assert!(forseti_where.contains("'fdai.pantheon.forseti'"));
    assert!(forseti_where.contains("'fdai.pantheon.forseti.%'"));
    assert!(repos::agents::build_agent_where_clause("Bragi").contains("'console-chat'"));
    assert!(
        repos::agents::build_agent_where_clause("Thor").contains("'fdai-model-provision-executor'")
    );
    assert!(repos::agents::build_agent_where_clause("Huginn").contains("'fdai-live-cve-sync'"));

    let now_ms: i64 = 1_795_900_000_000;
    assert_eq!(
        repos::agents::classify_agent_status_with_recency(0, now_ms, now_ms),
        "unobserved"
    );
    assert_eq!(
        repos::agents::classify_agent_status_with_recency(5, now_ms - 30 * 60_000, now_ms),
        "working"
    );
    assert_eq!(
        repos::agents::classify_agent_status_with_recency(5, now_ms - 2 * 3_600_000, now_ms),
        "watching"
    );
    assert_eq!(
        repos::agents::classify_agent_status_with_recency(156, now_ms - 72 * 3_600_000, now_ms),
        "watching"
    );
    for (status, handled, expected) in [
        ("unobserved", 0, "unobserved"),
        ("unobserved", 830, "watching"),
        ("idle", 1, "watching"),
        ("working", 830, "working"),
    ] {
        assert_eq!(repos::agents::status_with_handled_events(status, handled), expected);
    }
    for (status, running, expected) in [
        ("working", Some(false), "stopped"),
        ("unobserved", Some(false), "stopped"),
        ("unobserved", Some(true), "idle"),
        ("watching", Some(true), "watching"),
        ("watching", None, "watching"),
    ] {
        assert_eq!(repos::agents::status_with_live_state(status, running), expected);
    }
}

#[tokio::test]
async fn agents_deliberations_endpoints_and_ui_invariants_when_offline(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/agents/deliberations")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&resp.into_body().collect().await?.to_bytes())?;
    assert_eq!(body["measurement_status"], json!("not-measured"));
    assert_eq!(body["grants_execution_authority"], json!(false));
    assert_eq!(body["read_only_surface"], json!(true));

    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/agents/deliberations/..%2Fbad")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

    // Cross-origin unauthenticated deliberation write must be rejected (403)
    let evil_post = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/agents/deliberations/run")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))?,
        )
        .await?;
    assert_eq!(evil_post.status(), StatusCode::FORBIDDEN);

    let html_resp = app
        .oneshot(Request::builder().uri("/agents").body(Body::empty())?)
        .await?;
    assert_eq!(html_resp.status(), StatusCode::OK);
    let html = crate::shell::domain_contract_document(
        "agents",
        &String::from_utf8_lossy(&html_resp.into_body().collect().await?.to_bytes()),
    );
    for needle in [
        "data-act-view=\"deliberations\"",
        "id=\"actPaneDeliberations\"",
        "id=\"delibPolicyPanel\"",
        "id=\"delibCalibrateBtn\"",
        "id=\"delibRunConfirmBtn\"",
        "cs-delib-turn",
        "cs-mention-chip",
        "const delibState =",
    ] {
        assert!(
            html.contains(needle),
            "missing deliberation UI primitive `{needle}` in /agents HTML"
        );
    }
    Ok(())
}

#[tokio::test]
async fn agents_wave8_invariants_zero_onclick_emdash_and_full_maxlength(
) -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let panels_dir = manifest_dir.join("templates/agents/panels");
    let scripts_dir = manifest_dir.join("templates/agents/scripts");

    // W8-059: Every non-checkbox/radio <input> in panels/*.html must declare maxlength
    for entry in std::fs::read_dir(&panels_dir)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("html") {
            continue;
        }
        let content = std::fs::read_to_string(&path)?;
        for (idx, line) in content.lines().enumerate() {
            if !line.contains("<input") {
                continue;
            }
            if line.contains("type=\"checkbox\"") || line.contains("type=\"radio\"") {
                continue;
            }
            assert!(
                line.contains("maxlength="),
                "W8-059 violation: {} line {} missing maxlength: {}",
                path.display(),
                idx + 1,
                line.trim()
            );
        }
        assert!(
            !content.contains(" — "),
            "W8-060 violation: em-dash phrase found in {}",
            path.display()
        );
    }

    // W8-060 & W8-061: Zero `.onclick =` and zero prose em-dash ` — ` in scripts/*.js
    for entry in std::fs::read_dir(&scripts_dir)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("js") {
            continue;
        }
        let content = std::fs::read_to_string(&path)?;
        assert!(
            !content.contains(".onclick ="),
            "W8-061 violation: `.onclick =` found in {}",
            path.display()
        );
        assert!(
            !content.contains(" — "),
            "W8-060 violation: em-dash phrase ` — ` found in {}",
            path.display()
        );
    }

    let style_css = std::fs::read_to_string(manifest_dir.join("templates/agents/style.css"))?;
    assert!(
        !style_css.contains(" — "),
        "W8-060 violation: em-dash phrase found in style.css"
    );
    assert!(
        !style_css.contains("dashed"),
        "W8-068 violation: dashed border token found in style.css"
    );

    let app = build_router(offline_state());
    let resp = app
        .oneshot(Request::builder().uri("/agents").body(Body::empty())?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let html = crate::shell::domain_contract_document(
        "agents",
        &String::from_utf8_lossy(&resp.into_body().collect().await?.to_bytes()),
    );
    for hook in [
        "fdai-empty-elegant",
        "fdai-copy-chip",
        "data-fdai-reltime",
        "fdaiAnnounce",
        "FdaiUrlState.set",
        "skillMatchBadge",
        "capMatchBadge",
        "aria-current",
    ] {
        assert!(
            html.contains(hook),
            "missing Wave 8 primitive/hook `{hook}` in rendered /agents HTML"
        );
    }
    Ok(())
}

mod operator_controls {
    use super::*;
    use crate::domains::agents::controls::{ask_core, send_change};
    use axum::http::Method;
    use std::sync::{Arc, Mutex};

    const CHANGES: [&str; 8] = [
        "kill-switch",
        "action-mode",
        "rule-draft",
        "rule-withdraw",
        "budget",
        "python-tasks",
        "python-schedule",
        "what-if",
    ];

    /// A Core that answers every request with `status` and `body`, and keeps what it received.
    async fn stub_core(status: StatusCode, body: Value) -> (String, Arc<Mutex<Vec<Value>>>) {
        let received = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&received);
        let app = Router::new().fallback(move |request: axum::extract::Request| {
            let (body, seen) = (body.clone(), Arc::clone(&seen));
            async move {
                let path = request.uri().path().to_string();
                let sent = request.into_body().collect().await.unwrap().to_bytes();
                let sent = serde_json::from_slice::<Value>(&sent).unwrap_or(Value::Null);
                seen.lock().unwrap().push(json!({"path": path, "body": sent}));
                (status, Json(body))
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (base, received)
    }

    async fn read(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn post_control(control: &str, headers: &[(&str, &str)]) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/agents/controls/{control}"))
            .header(header::CONTENT_TYPE, "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Body::from(r#"{"actor":"someone"}"#)).unwrap();
        read(build_router(offline_state()).oneshot(request).await.unwrap()).await
    }

    #[tokio::test]
    async fn a_change_needs_a_signed_in_person() {
        for control in CHANGES.into_iter().chain(["redrive"]) {
            // Without a sign-in the shared check would accept an offline dry run.
            let (status, body) = post_control(control, &[]).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{control}: {body}");
            let foreign = [("origin", "https://example.org")];
            let (status, _) = post_control(control, &foreign).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{control}");
        }
    }

    #[tokio::test]
    async fn core_gets_the_verified_actor_and_not_the_one_in_the_body() {
        for control in CHANGES {
            let (base, received) = stub_core(StatusCode::OK, json!({"ok": true})).await;
            let body = json!({"actor": "someone-else", "reason": "test"});
            let actor = String::from("verified-owner");
            let sent = send_change(Some(base), &HeaderMap::new(), control, body, actor).await;
            assert_eq!(sent.status(), StatusCode::OK);
            let received = received.lock().unwrap().clone();
            assert_eq!(received.len(), 1);
            assert_eq!(received[0]["path"], format!("/internal/agents/{control}"));
            let expected = json!({"actor": "verified-owner", "reason": "test"});
            assert_eq!(received[0]["body"], expected);
        }
    }

    #[tokio::test]
    async fn a_decision_of_core_keeps_its_status_and_code() {
        let refused = json!({
            "error": "not_enough_shadow_evidence",
            "message": "12 of 50 proposals were reviewed.",
        });
        let (base, _) = stub_core(StatusCode::CONFLICT, refused.clone()).await;
        let actor = String::from("owner");
        let headers = HeaderMap::new();
        let sent = send_change(Some(base), &headers, "action-mode", json!({}), actor);
        assert_eq!(read(sent.await).await, (StatusCode::CONFLICT, refused));
    }

    #[tokio::test]
    async fn an_unusable_core_is_reported_without_a_state_or_an_address() {
        let ask = |core: Option<String>, control: &'static str| async move {
            read(ask_core(core, Method::GET, control, &HeaderMap::new(), None).await).await
        };
        let down = Some(String::from("http://127.0.0.1:1"));
        let (refused, _) = stub_core(StatusCode::FORBIDDEN, json!({"error": "denied"})).await;
        let (older, _) = stub_core(StatusCode::NOT_FOUND, json!({})).await;
        let (other, _) = stub_core(StatusCode::OK, json!({"hello": "world"})).await;
        for (core, code) in [
            (None, "core_not_configured"),
            (down, "core_unreachable"),
            (Some(refused), "core_refused"),
            (Some(older), "core_unsupported"),
            (Some(other), "core_invalid_response"),
        ] {
            let expected = (StatusCode::SERVICE_UNAVAILABLE, json!({"error": code}));
            assert_eq!(ask(core.clone(), "controls").await, expected);
            assert_eq!(ask(core, "python-tasks").await, expected);
        }
        let list = json!({"tasks": [], "schedules": [], "time_zone": "UTC"});
        let (base, _) = stub_core(StatusCode::OK, list.clone()).await;
        assert_eq!(ask(Some(base), "python-tasks").await, (StatusCode::OK, list));
    }
}
