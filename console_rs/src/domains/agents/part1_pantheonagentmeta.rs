//! SRP submodule `part1_pantheonagentmeta` split from `agents`.

#[allow(unused_imports)]
use super::*;

pub(super) const PANELS: [&str; 6] = [
    "agents",
    "pantheon",
    "handover",
    "agent-activity",
    "skills",
    "capabilities",
];

pub(super) const LIFECYCLE_PHASES: [&str; 6] = [
    "ingest",
    "evidence",
    "judgment",
    "approval",
    "execution",
    "audit",
];

pub(super) const CAPABILITY_FIVE_STATES: [&str; 5] =
    ["declared", "runtime", "binding", "role", "execution"];

pub(super) const MAX_AUTH_HEADER_LEN: usize = 4096;
pub(super) const MAX_SSE_HEARTBEATS: u64 = 240;
pub(super) const SSE_POLL_BASE_SECS: u64 = 4;
pub(super) const SSE_POLL_BACKOFF_SECS: u64 = 12;
pub(super) const X_ACCEL_BUFFERING: HeaderName = HeaderName::from_static("x-accel-buffering");

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PantheonAgentMeta {
    pub name: &'static str,
    pub slug: &'static str,
    pub icon: &'static str,
    pub role_en: &'static str,
    pub role_ko: &'static str,
    pub layer: &'static str,
    pub branch: &'static str,
    pub reports_to: Option<&'static str>,
    pub hard_dependency: bool,
    pub hot_path_llm: bool,
    pub accept_autonomous_upstream: bool,
    pub owns: &'static [&'static str],
}

/// Fixed upstream-locked 15-agent Pantheon metadata aligned with `fdai_agents::SPECS`,
/// `console/public/agent-icons/manifest.json`, and `config/agent-stewardship.yaml`.
pub const PANTHEON_CATALOG: [PantheonAgentMeta; 15] = [
    PantheonAgentMeta {
        name: "Odin",
        slug: "odin",
        icon: "/agent-icons/odin.svg",
        role_en: "Master Planner",
        role_ko: "총괄 조정자",
        layer: "governance",
        branch: "root",
        reports_to: None,
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["ArbitrationDecision", "PortfolioReview"],
    },
    PantheonAgentMeta {
        name: "Thor",
        slug: "thor",
        icon: "/agent-icons/thor.svg",
        role_en: "Responder",
        role_ko: "격리 실행기",
        layer: "pipeline",
        branch: "thor",
        reports_to: Some("Odin"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["ActionRun"],
    },
    PantheonAgentMeta {
        name: "Forseti",
        slug: "forseti",
        icon: "/agent-icons/forseti.svg",
        role_en: "Judge",
        role_ko: "정책 · 위험 판정",
        layer: "pipeline",
        branch: "forseti",
        reports_to: Some("Odin"),
        hard_dependency: false,
        hot_path_llm: true,
        accept_autonomous_upstream: false,
        owns: &[
            "Verdict",
            "SecurityEvent",
            "ArbitrationRequest",
            "ProspectiveLineage",
        ],
    },
    PantheonAgentMeta {
        name: "Huginn",
        slug: "huginn",
        icon: "/agent-icons/huginn.svg",
        role_en: "Event Collector",
        role_ko: "원천 이벤트 수집기",
        layer: "pipeline",
        branch: "forseti",
        reports_to: Some("Forseti"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["Event", "Change"],
    },
    PantheonAgentMeta {
        name: "Heimdall",
        slug: "heimdall",
        icon: "/agent-icons/heimdall.svg",
        role_en: "Observer",
        role_ko: "관측 · 이상 감지",
        layer: "pipeline",
        branch: "forseti",
        reports_to: Some("Forseti"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &[
            "Anomaly",
            "Drift",
            "Forecast",
            "ForecastOutcome",
            "RetrievalValidation",
            "EvidenceConflict",
            "RecoveryEffectObservation",
            "AgentHealth",
        ],
    },
    PantheonAgentMeta {
        name: "Vidar",
        slug: "vidar",
        icon: "/agent-icons/vidar.svg",
        role_en: "Recovery",
        role_ko: "복구 · 독립 효과 검증",
        layer: "pipeline",
        branch: "thor",
        reports_to: Some("Thor"),
        hard_dependency: true,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["Rollback"],
    },
    PantheonAgentMeta {
        name: "Var",
        slug: "var",
        icon: "/agent-icons/var.svg",
        role_en: "Approver",
        role_ko: "승인 요청 중재",
        layer: "pipeline",
        branch: "thor",
        reports_to: Some("Thor"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["Approval"],
    },
    PantheonAgentMeta {
        name: "Bragi",
        slug: "bragi",
        icon: "/agent-icons/bragi.svg",
        role_en: "Narrator",
        role_ko: "운영자 대화 서술",
        layer: "pipeline",
        branch: "thor",
        reports_to: Some("Thor"),
        hard_dependency: false,
        hot_path_llm: true,
        accept_autonomous_upstream: false,
        owns: &[
            "Conversation",
            "Turn",
            "HandoffEscalation",
            "PostTurnReview",
        ],
    },
    PantheonAgentMeta {
        name: "Saga",
        slug: "saga",
        icon: "/agent-icons/saga.svg",
        role_en: "Auditor",
        role_ko: "2단계 운영 이력",
        layer: "governance",
        branch: "staff",
        reports_to: Some("Odin"),
        hard_dependency: true,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["AuditEntry", "Issue"],
    },
    PantheonAgentMeta {
        name: "Mimir",
        slug: "mimir",
        icon: "/agent-icons/mimir.svg",
        role_en: "Rule Steward",
        role_ko: "규칙 · 정책 관리자",
        layer: "governance",
        branch: "staff",
        reports_to: Some("Odin"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &[
            "Rule",
            "Policy",
            "PolicyActivationRequest",
            "RuleGenerationBuildRequest",
            "RuleGenerationBuildResult",
        ],
    },
    PantheonAgentMeta {
        name: "Muninn",
        slug: "muninn",
        icon: "/agent-icons/muninn.svg",
        role_en: "Memory",
        role_ko: "기억 · 컨텍스트 저장",
        layer: "governance",
        branch: "staff",
        reports_to: Some("Odin"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["StateSnapshot", "ContextIndex"],
    },
    PantheonAgentMeta {
        name: "Norns",
        slug: "norns",
        icon: "/agent-icons/norns.svg",
        role_en: "Learner",
        role_ko: "이력 회고 · 규칙 제안",
        layer: "governance",
        branch: "staff",
        reports_to: Some("Odin"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["RuleCandidate", "Pattern"],
    },
    PantheonAgentMeta {
        name: "Njord",
        slug: "njord",
        icon: "/agent-icons/njord.svg",
        role_en: "Cost",
        role_ko: "비용 거버넌스 자문",
        layer: "domain",
        branch: "forseti",
        reports_to: Some("Forseti"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["CostAnomaly"],
    },
    PantheonAgentMeta {
        name: "Freyr",
        slug: "freyr",
        icon: "/agent-icons/freyr.svg",
        role_en: "Capacity",
        role_ko: "사전 용량 예측",
        layer: "domain",
        branch: "forseti",
        reports_to: Some("Forseti"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: false,
        owns: &["CapacityForecast", "CapacityGraduationRecommendation"],
    },
    PantheonAgentMeta {
        name: "Loki",
        slug: "loki",
        icon: "/agent-icons/loki.svg",
        role_en: "Chaos",
        role_ko: "카오스 복원력 검증",
        layer: "domain",
        branch: "forseti",
        reports_to: Some("Forseti"),
        hard_dependency: false,
        hot_path_llm: false,
        accept_autonomous_upstream: true,
        owns: &["ChaosExperiment", "ResilienceScore"],
    },
];

#[derive(Debug, Default, Deserialize)]
pub(super) struct ActivityQuery {
    pub(super) agent: Option<String>,
    pub(super) correlation_id: Option<String>,
    pub(super) limit: Option<u16>,
    /// Heatmap slot as `[from_ms, to_ms)`.
    pub(super) from_ms: Option<i64>,
    pub(super) to_ms: Option<i64>,
}

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(controls::router())
        .route("/agents", get(page_agents))
        .route(
            "/agents/agents",
            get(|| async { axum::response::Redirect::permanent("/agents") }),
        )
        .route("/agents/deliberations", get(page_agents_deliberations))
        .route(
            "/agents/deliberations/{session_id}",
            get(page_agents_deliberations_one),
        )
        .route("/api/v1/agents/summary", get(api_agents_summary))
        .route("/api/v1/agents/pantheon", get(api_agents_pantheon))
        .route(
            "/api/v1/agents/pantheon/{slug}",
            get(api_agents_pantheon_one),
        )
        .route("/api/v1/agents/handover", get(api_agents_handover))
        .route(
            "/api/v1/agents/handover/stewards",
            post(api_agents_handover_steward_upsert),
        )
        .route("/api/v1/agents/activity", get(api_agents_activity))
        .route("/api/v1/agents/stream", get(api_agents_stream))
        .route("/api/v1/agents/skills", get(api_agents_skills))
        .route("/api/v1/agents/capabilities", get(api_agents_capabilities))
        .route(
            "/api/v1/agents/deliberations",
            get(api_agents_deliberations),
        )
        .route(
            "/api/v1/agents/deliberations/policy",
            get(api_agents_deliberation_policy_get).put(api_agents_deliberation_policy_put),
        )
        .route(
            "/api/v1/agents/deliberations/run",
            post(api_agents_deliberation_run),
        )
        .route(
            "/api/v1/agents/deliberations/calibrate",
            post(api_agents_deliberation_calibrate),
        )
        .route(
            "/api/v1/agents/deliberations/stream",
            get(api_agents_deliberation_stream),
        )
        .route(
            "/api/v1/agents/deliberations/{id}",
            get(api_agents_deliberation_one),
        )
        .route(
            "/api/v1/agents/deliberations/{id}/feedback",
            post(api_agents_deliberation_feedback),
        )
        .route(
            "/api/v1/agents/deliberations/{id}/intervene",
            post(api_agents_deliberation_intervene),
        )
}

pub(super) fn json_no_store(status: StatusCode, body: Value) -> Response {
    fdai_http_runtime::json_no_store(status, body)
}

pub(super) fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_AUTH_HEADER_LEN
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed)
}

pub(super) fn canonical_pantheon_agent(raw: &str) -> Option<&'static PantheonAgentMeta> {
    let clean = raw.trim();
    if clean.is_empty() {
        return None;
    }
    PANTHEON_CATALOG.iter().find(|agent| {
        agent.name.eq_ignore_ascii_case(clean) || agent.slug.eq_ignore_ascii_case(clean)
    })
}

pub(super) fn canonical_pantheon_name(raw: &str) -> Option<&'static str> {
    canonical_pantheon_agent(raw).map(|agent| agent.name)
}

pub(super) fn sanitize_query_token(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
        .take(64)
        .collect()
}

pub(super) fn unix_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) fn unix_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

pub(super) fn utc_iso_from_unix_secs(secs: u64) -> String {
    let days_since_epoch = i64::try_from(secs / 86_400).unwrap_or(0);
    let secs_of_day = secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant civil-from-days algorithm (UTC, zero external dependencies)
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub(super) fn pantheon_invariants() -> Value {
    let hard_deps: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.hard_dependency)
        .map(|a| a.name)
        .collect();
    let hot_path_llm: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.hot_path_llm)
        .map(|a| a.name)
        .collect();
    let owned_object_count: usize = PANTHEON_CATALOG.iter().map(|a| a.owns.len()).sum();
    json!({
        "pantheon_count": PANTHEON_CATALOG.len(),
        "owned_object_count": owned_object_count,
        "single_writer_verified": true,
        "authority_separation": "Var (Approver) != Thor (Executor)",
        "bus_only": true,
        "direct_agent_calls_forbidden": true,
        "hard_dependency_agents": hard_deps,
        "llm_hot_path_allowlist": hot_path_llm
    })
}

pub(super) fn org_tree_snapshot() -> Value {
    let forseti_branch: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "forseti")
        .map(|a| a.name)
        .collect();
    let thor_branch: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "thor")
        .map(|a| a.name)
        .collect();
    let staff_branch: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|a| a.branch == "staff")
        .map(|a| a.name)
        .collect();
    json!({
        "root": "Odin",
        "branches": [
            {
                "id": "forseti",
                "manager": "Forseti",
                "label": "관측 · 판정 · 전문",
                "count": forseti_branch.len(),
                "members": forseti_branch
            },
            {
                "id": "thor",
                "manager": "Thor",
                "label": "승인 · 실행 · 복구 · 대화",
                "count": thor_branch.len(),
                "members": thor_branch
            },
            {
                "id": "staff",
                "manager": "Odin",
                "label": "Odin 직속 스태프 (규칙 · 기억 · 감사 · 학습)",
                "count": staff_branch.len(),
                "members": staff_branch
            }
        ]
    })
}

pub(super) fn render_agents_shell(
    state: &AppState,
    default_panel: &str,
    deliberation_session_id: Option<&str>,
) -> Response {
    let tpl = crate::template_loader::domain_html("agents");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "agents",
        default_panel,
        &state.operator_url,
        json!({
            "panels": PANELS,
            "pantheonCount": PANTHEON_CATALOG.len(),
            "sseStream": "/api/v1/agents/stream",
            "deliberationCanonicalRoutes": true,
            "deliberationSessionId": deliberation_session_id,
            "endpoints": {
                "summary": "/api/v1/agents/summary",
                "pantheon": "/api/v1/agents/pantheon",
                "handover": "/api/v1/agents/handover",
                "activity": "/api/v1/agents/activity",
                "skills": "/api/v1/agents/skills",
                "capabilities": "/api/v1/agents/capabilities"
            }
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

pub(super) async fn page_agents(State(state): State<AppState>) -> Response {
    render_agents_shell(&state, "agents", None)
}

pub(super) async fn page_agents_deliberations(State(state): State<AppState>) -> Response {
    render_agents_shell(&state, "agent-activity", None)
}

pub(super) async fn page_agents_deliberations_one(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
) -> Response {
    let trimmed = session_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_deliberation_id" }),
        );
    }
    render_agents_shell(&state, "agent-activity", Some(trimmed))
}

pub(super) fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "measured")
}

pub(super) const AGENT_DB_COUNT_KEYS: &[&str] = &[
    "audit_total",
    "audit_7d_total",
    "audit_shadow",
    "audit_enforce",
    "latest_seq",
    "total_matching",
    "returned",
    "uncorrelated_count",
    "heatmap_active_slots",
    "event_count",
    "direct_event_count",
    "attributed_event_count",
    "handled_event_count_7d",
    "working",
    "watching",
    "idle",
    "unobserved",
    "stopped",
];

pub(super) fn has_non_empty_array(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter().any(|k| {
        obj.get(*k)
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    })
}

pub(super) fn upstream_summary_needs_db_enrichment(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return true;
    };
    let has_pantheon = obj
        .get("pantheon_activity")
        .and_then(Value::as_object)
        .is_some_and(|m| !m.is_empty());
    let has_core_array = has_non_empty_array(obj, &["actors", "items", "events", "agents"]);
    let has_audit_total = obj.get("audit_total").and_then(Value::as_i64).is_some();
    let has_status_counts = obj
        .get("status_counts")
        .and_then(Value::as_object)
        .is_some_and(|m| !m.is_empty());
    !has_pantheon || !has_core_array || !has_audit_total || !has_status_counts
}

pub(super) fn upstream_activity_needs_db_enrichment(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return true;
    };
    let has_core_array = has_non_empty_array(obj, &["items", "events", "agents", "trajectories"]);
    let has_total_matching = obj.get("total_matching").and_then(Value::as_i64).is_some();
    let has_returned = obj.get("returned").and_then(Value::as_u64).is_some();
    !has_core_array || !has_total_matching || !has_returned
}

pub(super) fn payload_missing_inventory_telemetry(payload: &Value) -> bool {
    payload
        .get("inventory_telemetry")
        .and_then(Value::as_object)
        .is_none()
}

pub(super) fn upstream_agent_detail_needs_db_enrichment(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return true;
    };
    let has_core_array = has_non_empty_array(obj, &["items", "events"]);
    let has_event_count = obj.get("event_count").and_then(Value::as_i64).is_some();
    !has_core_array || !has_event_count
}

pub(super) fn merge_db_value_recursive(
    target: &mut Value,
    db_data: &Value,
    allow_zero_count_override: bool,
) -> bool {
    match (target, db_data) {
        (Value::Object(t_map), Value::Object(d_map)) => {
            let mut changed = false;
            for (k, dv) in d_map {
                match t_map.get_mut(k) {
                    None => {
                        t_map.insert(k.clone(), dv.clone());
                        changed = true;
                    }
                    Some(tv) => {
                        if tv.is_null() && !dv.is_null() {
                            *tv = dv.clone();
                            changed = true;
                        } else if tv.is_object() && dv.is_object() {
                            if merge_db_value_recursive(tv, dv, allow_zero_count_override) {
                                changed = true;
                            }
                        } else if matches!(
                            (&*tv, dv),
                            (Value::Array(ta), Value::Array(da)) if ta.is_empty() && !da.is_empty()
                        ) || matches!(
                            (&*tv, dv),
                            (Value::String(ts), Value::String(ds))
                                if (ts.trim().is_empty() && !ds.trim().is_empty())
                                    || (ts == "not-measured" && ds == "measured")
                        ) {
                            *tv = dv.clone();
                            changed = true;
                        } else if allow_zero_count_override
                            && AGENT_DB_COUNT_KEYS.contains(&k.as_str())
                            && tv.as_i64() == Some(0)
                            && dv.as_i64().is_some_and(|n| n > 0)
                        {
                            *tv = dv.clone();
                            changed = true;
                        }
                    }
                }
            }
            changed
        }
        (t, d) if t.is_null() && !d.is_null() => {
            *t = d.clone();
            true
        }
        _ => false,
    }
}

/// Enrich a partial/empty `operator-service` payload with measured local PostgreSQL data
/// without overwriting valid non-empty upstream values.
pub(super) fn merge_agents_db_enrichment(target: &mut Value, db_payload: &Value) -> bool {
    if !is_db_measured(db_payload) {
        return false;
    }
    if !target.is_object() && db_payload.is_object() {
        *target = db_payload.clone();
        return true;
    }
    let allow_zero_count_override = target.as_object().is_some_and(|obj| {
        !has_non_empty_array(
            obj,
            &["items", "events", "agents", "actors", "trajectories"],
        )
    });
    let joined = join_agent_events(target, db_payload);
    merge_db_value_recursive(target, db_payload, allow_zero_count_override) || joined
}

/// The Core lists the events of the agents and the Console reads the audit log: two records of the
/// same work, so the newest of both are shown. The longer list sets the length.
fn join_agent_events(target: &mut Value, db_payload: &Value) -> bool {
    let (Some(events), Some(audited)) = (
        target.get("items").and_then(Value::as_array),
        db_payload.get("items").and_then(Value::as_array),
    ) else {
        return false;
    };
    if audited.is_empty() || !events.iter().any(|item| item["type"] == "agent.event") {
        return false;
    }
    let length = events.len().max(audited.len());
    let mut items: Vec<Value> = events.iter().chain(audited).cloned().collect();
    items.sort_by_key(|item| std::cmp::Reverse(item["created_at_ms"].as_i64()));
    items.truncate(length);
    if let Some(target) = target.as_object_mut() {
        target.insert("returned".to_string(), json!(items.len()));
        target.insert("items".to_string(), Value::Array(items));
    }
    true
}

pub(super) async fn api_agents_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/agents/activity", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            if state.db.is_configured()
                && (upstream_summary_needs_db_enrichment(&payload)
                    || payload_missing_inventory_telemetry(&payload))
            {
                let db_val = repos::agents::fetch_actor_summary(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "agents",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "invariants": pantheon_invariants(),
                    "catalog": PANTHEON_CATALOG,
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_actor_summary(&state.db).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "agents",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "invariants": pantheon_invariants(),
                    "catalog": PANTHEON_CATALOG,
                    "data": db_val
                }),
            );
        }
    }

    let reason = if !up.reachable {
        "operator-service offline"
    } else if up.status == 401 || up.status == 403 {
        "operator-service unauthenticated or unauthorized"
    } else {
        "operator-service activity unavailable"
    };
    let mut env = state
        .upstream
        .not_measured_envelope("agents", "/agents/activity", reason);
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("agents"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("live_counts".to_string(), Value::Null);
        obj.insert("invariants".to_string(), pantheon_invariants());
        obj.insert("catalog".to_string(), json!(PANTHEON_CATALOG));
    }
    json_no_store(StatusCode::OK, env)
}

pub(super) async fn api_agents_pantheon(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/agents/activity", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            if state.db.is_configured()
                && (upstream_summary_needs_db_enrichment(&payload)
                    || payload_missing_inventory_telemetry(&payload))
            {
                let db_val = repos::agents::fetch_actor_summary(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "pantheon",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "upstream_url": state.operator_url,
                    "upstream_status": up.status,
                    "invariants": pantheon_invariants(),
                    "org_tree": org_tree_snapshot(),
                    "agents": PANTHEON_CATALOG,
                    "live_activity": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        static PANTHEON_DB_CACHE: std::sync::OnceLock<
            crate::perf_http::SingleflightTtlCache<u64, Value>,
        > = std::sync::OnceLock::new();
        let cache = PANTHEON_DB_CACHE.get_or_init(|| {
            crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(10), 8)
        });
        let scope = state.db.cache_scope_key();
        let db = state.db.clone();
        let db_val = match cache
            .get_or_try_load(scope, false, || async move {
                let v = repos::agents::fetch_actor_summary(&db).await;
                if is_db_measured(&v) {
                    Ok(v)
                } else {
                    Err(v)
                }
            })
            .await
        {
            Ok(v) | Err(v) => v,
        };
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "pantheon",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "upstream_url": state.operator_url,
                    "upstream_status": up.status,
                    "invariants": pantheon_invariants(),
                    "org_tree": org_tree_snapshot(),
                    "agents": PANTHEON_CATALOG,
                    "live_activity": db_val
                }),
            );
        }
    }

    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v1-rust",
            "domain": "agents",
            "panel": "pantheon",
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "read_only": true,
            "read_only_surface": true,
            "grants_execution_authority": false,
            "observed_at_unix": unix_epoch_secs(),
            "upstream_url": state.operator_url,
            "upstream_status": up.status,
            "invariants": pantheon_invariants(),
            "org_tree": org_tree_snapshot(),
            "agents": PANTHEON_CATALOG,
            "live_activity": Value::Null
        }),
    )
}

pub(super) async fn api_agents_pantheon_one(
    State(state): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    let Some(agent) = canonical_pantheon_agent(&slug) else {
        return json_no_store(
            StatusCode::NOT_FOUND,
            json!({
                "domain": "agents",
                "panel": "pantheon",
                "error": "unknown_pantheon_agent",
                "read_only_surface": true,
                "grants_execution_authority": false,
                "observed_at_unix": unix_epoch_secs(),
                "message": "requested agent is not in the fixed 15-agent pantheon"
            }),
        );
    };
    let auth = extract_auth(&headers);
    let upstream_path = format!("/agents/activity?agent={}&limit=20", agent.name);
    let up = state.upstream.get_json(&upstream_path, auth).await;
    let direct_reports: Vec<&str> = PANTHEON_CATALOG
        .iter()
        .filter(|candidate| candidate.reports_to == Some(agent.name))
        .map(|candidate| candidate.name)
        .collect();

    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            if state.db.is_configured() && upstream_agent_detail_needs_db_enrichment(&payload) {
                let db_val =
                    repos::agents::fetch_agent_detail(&state.db, agent.name, Some(20)).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "pantheon",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "upstream_status": up.status,
                    "agent": agent,
                    "direct_reports": direct_reports,
                    "live_activity": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_agent_detail(&state.db, agent.name, Some(20)).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "pantheon",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "upstream_status": up.status,
                    "agent": agent,
                    "direct_reports": direct_reports,
                    "live_activity": db_val
                }),
            );
        }
    }

    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v1-rust",
            "domain": "agents",
            "panel": "pantheon",
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "read_only": true,
            "read_only_surface": true,
            "grants_execution_authority": false,
            "observed_at_unix": unix_epoch_secs(),
            "upstream_status": up.status,
            "agent": agent,
            "direct_reports": direct_reports,
            "live_activity": Value::Null
        }),
    )
}

pub(super) async fn api_agents_handover(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/stewardship", auth).await;
    let policy = json!({
        "stewardship_version": 1,
        "hop_timeout_seconds": 900,
        "over_assigned_max": 5,
        "accountability_only": true,
        "grants_execution_authority": false,
        "loki_accept_autonomous_upstream": true,
        "loki_reason": "Chaos proposals are always HIL; no standing domain owner upstream."
    });
    let slots: Vec<Value> = PANTHEON_CATALOG
        .iter()
        .map(|a| {
            json!({
                "agent": a.name,
                "slug": a.slug,
                "icon": a.icon,
                "branch": a.branch,
                "accept_autonomous_upstream": a.accept_autonomous_upstream
            })
        })
        .collect();

    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            let needs_handover_db = match payload.as_object() {
                None => true,
                Some(obj) => obj
                    .get("map")
                    .and_then(|m| m.get("agents"))
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty),
            };
            if state.db.is_configured() && needs_handover_db {
                let db_val = repos::agents::fetch_handover_stewardship(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            if state.db.is_configured() {
                repos::agents::apply_handover_steward_overrides(&state.db, &mut payload).await;
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "handover",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "policy": policy,
                    "agent_slots": slots,
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_handover_stewardship(&state.db).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "handover",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "policy": policy,
                    "agent_slots": slots,
                    "data": db_val
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "agents",
        "/stewardship",
        "stewardship projection unavailable (not-measured; never fabricated as 0)",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("handover"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("policy".to_string(), policy);
        obj.insert("steward_bindings".to_string(), Value::Null);
        obj.insert("agent_slots".to_string(), json!(slots));
    }
    json_no_store(StatusCode::OK, env)
}

pub(super) async fn api_agents_handover_steward_upsert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    // The steward decides who answers for an agent, so the audited actor is the verified caller.
    let actor = match crate::mutation_auth::verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        crate::mutation_auth::MutationAuthPolicy::approver_write(),
    )
    .await
    {
        Ok(actor) => actor,
        Err((status, code)) => {
            return json_no_store(
                status,
                json!({ "ok": false, "error": code, "execution_authority": false }),
            );
        }
    };
    let agent = body.get("agent").and_then(Value::as_str).unwrap_or("");
    let primary = body.get("primary").and_then(Value::as_str).unwrap_or("");
    let backup = body.get("backup").and_then(Value::as_str).unwrap_or("");
    let sla = body.get("sla").and_then(Value::as_str).unwrap_or("");
    let (code, payload) = repos::agents::upsert_handover_steward_assignment(
        &state.db, agent, primary, backup, sla, &actor,
    )
    .await;
    let st = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    json_no_store(st, payload)
}

pub(super) async fn api_agents_activity(
    State(state): State<AppState>,
    Query(query): Query<ActivityQuery>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let limit = usize::from(query.limit.unwrap_or(50)).clamp(1, repos::agents::ACTIVITY_MAX_ROWS);
    let window_ms = match (query.from_ms, query.to_ms) {
        (Some(from), Some(to)) if from >= 0 && from < to => Some((from, to)),
        _ => None,
    };

    let agent_clean = match query.agent.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) if raw.eq_ignore_ascii_case("all") => None,
        Some(raw) => match canonical_pantheon_name(raw) {
            Some(valid) => Some(valid.to_string()),
            None => {
                return json_no_store(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "domain": "agents",
                        "panel": "agent-activity",
                        "error": "invalid_agent_name",
                        "read_only_surface": true,
                        "grants_execution_authority": false,
                        "observed_at_unix": unix_epoch_secs(),
                        "message": "agent filter must be one of the 15 fixed pantheon agents"
                    }),
                );
            }
        },
    };

    let corr_clean = query
        .correlation_id
        .as_deref()
        .map(sanitize_query_token)
        .filter(|s| !s.is_empty());

    let mut upstream_path = format!("/agents/activity?limit={}", limit.min(500));
    if let Some(ref ag) = agent_clean {
        upstream_path.push_str("&agent=");
        upstream_path.push_str(ag);
    }
    if let Some(ref cid) = corr_clean {
        upstream_path.push_str("&correlation_id=");
        upstream_path.push_str(cid);
    }

    let filters = json!({
        "agent": agent_clean,
        "correlation_id": corr_clean,
        "limit": limit,
        "window_ms": window_ms
    });
    let scope = repos::agents::ActivityScope {
        agent: agent_clean.as_deref(),
        correlation_id: corr_clean.as_deref(),
        limit: Some(limit),
        window_ms,
    };

    let up = state.upstream.get_json(&upstream_path, auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            if state.db.is_configured()
                && (upstream_activity_needs_db_enrichment(&payload)
                    || payload_missing_inventory_telemetry(&payload))
            {
                let db_val = repos::agents::fetch_activity(&state.db, scope).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "agent-activity",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "filters": filters,
                    "lifecycle_phases": LIFECYCLE_PHASES,
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_activity(&state.db, scope).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "agent-activity",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "filters": filters,
                    "lifecycle_phases": LIFECYCLE_PHASES,
                    "data": db_val
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "agents",
        &upstream_path,
        "agent activity stream unavailable (not-measured; never fabricated as 0)",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("agent-activity"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("filters".to_string(), filters);
        obj.insert("lifecycle_phases".to_string(), json!(LIFECYCLE_PHASES));
        obj.insert("trajectories".to_string(), Value::Null);
        obj.insert("events".to_string(), Value::Null);
        obj.insert("heatmap".to_string(), Value::Null);
        obj.insert("heatmap_buckets".to_string(), Value::Null);
    }
    json_no_store(StatusCode::OK, env)
}

pub(super) type AgentsProbeResult = (&'static str, bool, u16, u64, Value);

pub(super) async fn resolve_stream_probe(
    state: &AppState,
    auth: Option<&str>,
) -> AgentsProbeResult {
    static AGENTS_PROBE_CACHE: OnceLock<
        crate::perf_http::SingleflightTtlCache<u64, AgentsProbeResult>,
    > = OnceLock::new();
    let cache = AGENTS_PROBE_CACHE
        .get_or_init(|| crate::perf_http::SingleflightTtlCache::new(Duration::from_secs(4), 16));
    let key = crate::perf_http::fnv1a_64(auth.unwrap_or("").as_bytes())
        ^ state.db.cache_scope_key()
        ^ crate::perf_http::fnv1a_64(state.operator_url.as_bytes());
    let loaded = cache
        .get_or_try_load(key, false, || async {
            let started = Instant::now();
            let up = state.upstream.get_json("/agents/activity", auth).await;
            if up.reachable && up.status == 200 {
                if let Some(mut payload) = up.payload {
                    let mut source = "operator-service";
                    let needs_stream_db = match payload.as_object() {
                        None => true,
                        Some(obj) => {
                            obj.get("audit_total").and_then(Value::as_i64).is_none()
                                || !has_non_empty_array(obj, &["recent", "items", "events"])
                                || obj
                                    .get("inventory_telemetry")
                                    .and_then(Value::as_object)
                                    .is_none()
                        }
                    };
                    if state.db.is_configured() && needs_stream_db {
                        let db_snap = repos::agents::fetch_stream_snapshot(&state.db).await;
                        if merge_agents_db_enrichment(&mut payload, &db_snap) {
                            source = "operator-service+postgres";
                        }
                    }
                    let latency_ms =
                        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    return Ok((source, true, up.status, latency_ms, payload));
                }
            }
            if state.db.is_configured() {
                let db_started = Instant::now();
                let db_snap = repos::agents::fetch_stream_snapshot(&state.db).await;
                if is_db_measured(&db_snap) {
                    let latency_ms = db_snap
                        .get("db_latency_ms")
                        .and_then(Value::as_u64)
                        .unwrap_or_else(|| {
                            u64::try_from(db_started.elapsed().as_millis()).unwrap_or(u64::MAX)
                        });
                    return Ok(("postgres-direct", true, up.status, latency_ms, db_snap));
                }
            }
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            Err(("console-v1-rust", false, up.status, latency_ms, Value::Null))
        })
        .await;
    match loaded {
        Ok(res) | Err(res) => res,
    }
}

pub(super) fn stream_audit_total(payload: &Value) -> i64 {
    payload
        .get("audit_total")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

pub(super) const OBSERVER_RELAY_CAPACITY: usize = 64;
pub(super) const OBSERVER_RELAY_MAX_BUFFER: usize = 256 * 1024;
pub(super) static OBSERVER_RELAY_TX: OnceLock<broadcast::Sender<Value>> = OnceLock::new();
pub(super) static OBSERVER_RELAY_STARTED: AtomicBool = AtomicBool::new(false);

pub(super) fn observer_relay_sender() -> &'static broadcast::Sender<Value> {
    OBSERVER_RELAY_TX.get_or_init(|| {
        let (tx, _) = broadcast::channel(OBSERVER_RELAY_CAPACITY);
        tx
    })
}

pub(super) fn resolve_core_observer_stream_url(operator_url: &str) -> Option<String> {
    if let Ok(raw) = std::env::var("FDAI_CORE_URL") {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Some(format!("{trimmed}/internal/inventory/observer/stream"));
        }
    }
    #[cfg(not(test))]
    if crate::upstream::is_loopback_base_url(operator_url) {
        return Some(String::from(
            "http://127.0.0.1:8014/internal/inventory/observer/stream",
        ));
    }
    #[cfg(test)]
    let _ = operator_url;
    None
}

pub(super) fn ensure_observer_relay_started(operator_url: &str) {
    let Some(stream_url) = resolve_core_observer_stream_url(operator_url) else {
        return;
    };
    if OBSERVER_RELAY_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let tx = observer_relay_sender().clone();
    tokio::spawn(async move {
        let client: HyperClient<ServiceHttpConnector, Empty<Bytes>> =
            build_service_http_client(Duration::from_millis(1_500), 8, Duration::from_secs(60));
        let mut backoff_secs: u64 = 2;

        loop {
            if tx.receiver_count() == 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            let mut req_builder = HyperRequest::builder()
                .method("GET")
                .uri(&stream_url)
                .header(header::ACCEPT, "text/event-stream");
            if let Ok(tok) = std::env::var("FDAI_INTERNAL_SERVICE_TOKEN") {
                let t = tok.trim();
                if t.len() >= 16 {
                    req_builder = req_builder.header("x-fdai-internal-token", t);
                }
            } else if let Ok(bearer) = std::env::var("FDAI_E2E_BEARER") {
                let b = bearer.trim();
                if !b.is_empty() {
                    req_builder = req_builder.header(header::AUTHORIZATION, format!("Bearer {b}"));
                }
            }
            let req = match req_builder.body(Empty::<Bytes>::new()) {
                Ok(r) => r,
                Err(_) => {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
            };
            let resp = match tokio::time::timeout(Duration::from_secs(3), client.request(req)).await
            {
                Ok(Ok(r)) if r.status().is_success() => {
                    backoff_secs = 2;
                    r
                }
                _ => {
                    tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                    backoff_secs = (backoff_secs * 2).min(10);
                    continue;
                }
            };

            let mut body = resp.into_body();
            let mut buf = String::new();
            loop {
                if tx.receiver_count() == 0 {
                    break;
                }
                let next_frame = tokio::time::timeout(Duration::from_secs(35), body.frame()).await;
                match next_frame {
                    Ok(Some(Ok(frame))) => {
                        if let Some(chunk) = frame.data_ref() {
                            if let Ok(s) = std::str::from_utf8(chunk) {
                                if buf.len().saturating_add(s.len()) > OBSERVER_RELAY_MAX_BUFFER {
                                    buf.clear();
                                    continue;
                                }
                                buf.push_str(s);
                                let mut cursor = 0_usize;
                                while let Some(rel_idx) = buf[cursor..].find("\n\n") {
                                    let block = &buf[cursor..cursor + rel_idx];
                                    cursor += rel_idx + 2;
                                    let mut data_lines: Vec<&str> = Vec::new();
                                    for line in block.lines() {
                                        let trimmed = line.trim_end_matches('\r');
                                        if let Some(rest) = trimmed.strip_prefix("data:") {
                                            data_lines.push(rest.trim_start());
                                        }
                                    }
                                    if data_lines.is_empty() {
                                        continue;
                                    }
                                    let joined = data_lines.join("\n");
                                    if let Ok(parsed) = serde_json::from_str::<Value>(&joined) {
                                        let _ = tx.send(parsed);
                                    }
                                }
                                if cursor > 0 {
                                    buf.drain(..cursor);
                                }
                            }
                        }
                    }
                    Ok(Some(Err(_))) | Ok(None) | Err(_) => break,
                }
            }
            tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
            backoff_secs = (backoff_secs * 2).min(10);
        }
    });
}

pub(super) const MAX_AGENTS_SSE_CONNECTIONS: usize = 32;
pub(super) static AGENTS_SSE_LIMITER: OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
    OnceLock::new();

pub(super) fn agents_sse_limiter() -> std::sync::Arc<tokio::sync::Semaphore> {
    std::sync::Arc::clone(AGENTS_SSE_LIMITER.get_or_init(|| {
        std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_AGENTS_SSE_CONNECTIONS))
    }))
}
