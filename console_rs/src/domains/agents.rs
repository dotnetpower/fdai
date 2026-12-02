//! Domain 3: 에이전트 (`agents`, 6 panels).
//! Owned by the `agents` domain stream.
//! Pure-Rust + Axum 0.8 endpoints with upstream-locked 15-agent Pantheon metadata,
//! safe `not-measured` fallback semantics, and native SSE streaming.

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, HeaderName, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::stream::{self, StreamExt};
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Bytes;
use hyper::Request as HyperRequest;
use hyper_util::client::legacy::{connect::HttpConnector, Client as HyperClient};
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::broadcast;

use crate::{
    repos,
    AppState, SseLeaseDropGuard,
};

const PANELS: [&str; 6] = [
    "agents",
    "pantheon",
    "handover",
    "agent-activity",
    "skills",
    "capabilities",
];

const LIFECYCLE_PHASES: [&str; 6] = [
    "ingest",
    "evidence",
    "judgment",
    "approval",
    "execution",
    "audit",
];

const CAPABILITY_FIVE_STATES: [&str; 5] = [
    "declared",
    "runtime",
    "binding",
    "role",
    "execution",
];

const MAX_AUTH_HEADER_LEN: usize = 4096;
const MAX_SSE_HEARTBEATS: u64 = 240;
const SSE_POLL_BASE_SECS: u64 = 4;
const SSE_POLL_BACKOFF_SECS: u64 = 12;
const X_ACCEL_BUFFERING: HeaderName = HeaderName::from_static("x-accel-buffering");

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

/// Fixed upstream-locked 15-agent Pantheon metadata aligned with `PANTHEON_SPECS`,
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
        owns: &["ArbitrationDecision"],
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
            "UserPreference",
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
struct ActivityQuery {
    agent: Option<String>,
    correlation_id: Option<String>,
    limit: Option<u16>,
}

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/agents", get(page_agents))
        .route("/agents/deliberations", get(page_agents_deliberations))
        .route(
            "/agents/deliberations/{session_id}",
            get(page_agents_deliberations_one),
        )
        .route("/api/v4/agents/summary", get(api_agents_summary))
        .route("/api/v4/agents/pantheon", get(api_agents_pantheon))
        .route("/api/v4/agents/pantheon/{slug}", get(api_agents_pantheon_one))
        .route("/api/v4/agents/handover", get(api_agents_handover))
        .route("/api/v4/agents/activity", get(api_agents_activity))
        .route("/api/v4/agents/stream", get(api_agents_stream))
        .route("/api/v4/agents/skills", get(api_agents_skills))
        .route("/api/v4/agents/capabilities", get(api_agents_capabilities))
        .route("/api/v4/agents/deliberations", get(api_agents_deliberations))
        .route(
            "/api/v4/agents/deliberations/policy",
            get(api_agents_deliberation_policy_get).put(api_agents_deliberation_policy_put),
        )
        .route(
            "/api/v4/agents/deliberations/run",
            post(api_agents_deliberation_run),
        )
        .route(
            "/api/v4/agents/deliberations/calibrate",
            post(api_agents_deliberation_calibrate),
        )
        .route(
            "/api/v4/agents/deliberations/stream",
            get(api_agents_deliberation_stream),
        )
        .route(
            "/api/v4/agents/deliberations/{id}",
            get(api_agents_deliberation_one),
        )
        .route(
            "/api/v4/agents/deliberations/{id}/feedback",
            post(api_agents_deliberation_feedback),
        )
        .route(
            "/api/v4/agents/deliberations/{id}/intervene",
            post(api_agents_deliberation_intervene),
        )
}

fn json_no_store(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(body),
    )
        .into_response()
}

fn extract_auth(headers: &HeaderMap) -> Option<&str> {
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

fn canonical_pantheon_agent(raw: &str) -> Option<&'static PantheonAgentMeta> {
    let clean = raw.trim();
    if clean.is_empty() {
        return None;
    }
    PANTHEON_CATALOG.iter().find(|agent| {
        agent.name.eq_ignore_ascii_case(clean) || agent.slug.eq_ignore_ascii_case(clean)
    })
}

fn canonical_pantheon_name(raw: &str) -> Option<&'static str> {
    canonical_pantheon_agent(raw).map(|agent| agent.name)
}

fn sanitize_query_token(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
        .take(64)
        .collect()
}

fn unix_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn unix_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn utc_iso_from_unix_secs(secs: u64) -> String {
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

fn pantheon_invariants() -> Value {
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

fn org_tree_snapshot() -> Value {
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

fn render_agents_shell(
    state: &AppState,
    default_panel: &str,
    deliberation_session_id: Option<&str>,
) -> Response {
    let tpl = crate::template_loader::domain_html("agents");
    let html = crate::shell::finalize_v4_html_with_stencil(
        &tpl,
        "agents",
        default_panel,
        &state.operator_url,
        json!({
            "panels": PANELS,
            "pantheonCount": PANTHEON_CATALOG.len(),
            "sseStream": "/api/v4/agents/stream",
            "deliberationCanonicalRoutes": true,
            "deliberationSessionId": deliberation_session_id,
            "endpoints": {
                "summary": "/api/v4/agents/summary",
                "pantheon": "/api/v4/agents/pantheon",
                "handover": "/api/v4/agents/handover",
                "activity": "/api/v4/agents/activity",
                "skills": "/api/v4/agents/skills",
                "capabilities": "/api/v4/agents/capabilities"
            }
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

async fn page_agents(State(state): State<AppState>) -> Response {
    render_agents_shell(&state, "agents", None)
}

async fn page_agents_deliberations(State(state): State<AppState>) -> Response {
    render_agents_shell(&state, "agent-activity", None)
}

async fn page_agents_deliberations_one(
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

fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "measured")
}

const AGENT_DB_COUNT_KEYS: &[&str] = &[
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
    "working",
    "watching",
    "idle",
    "unobserved",
];

fn has_non_empty_array(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .any(|k| obj.get(*k).and_then(Value::as_array).is_some_and(|a| !a.is_empty()))
}

fn upstream_summary_needs_db_enrichment(payload: &Value) -> bool {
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

fn upstream_activity_needs_db_enrichment(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return true;
    };
    let has_core_array = has_non_empty_array(obj, &["items", "events", "agents", "trajectories"]);
    let has_total_matching = obj.get("total_matching").and_then(Value::as_i64).is_some();
    let has_returned = obj.get("returned").and_then(Value::as_u64).is_some();
    !has_core_array || !has_total_matching || !has_returned
}

fn payload_missing_inventory_telemetry(payload: &Value) -> bool {
    payload
        .get("inventory_telemetry")
        .and_then(Value::as_object)
        .is_none()
}

fn upstream_agent_detail_needs_db_enrichment(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return true;
    };
    let has_core_array = has_non_empty_array(obj, &["items", "events"]);
    let has_event_count = obj.get("event_count").and_then(Value::as_i64).is_some();
    !has_core_array || !has_event_count
}

fn merge_db_value_recursive(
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
fn merge_agents_db_enrichment(target: &mut Value, db_payload: &Value) -> bool {
    if !is_db_measured(db_payload) {
        return false;
    }
    if !target.is_object() && db_payload.is_object() {
        *target = db_payload.clone();
        return true;
    }
    let allow_zero_count_override = target.as_object().is_some_and(|obj| {
        !has_non_empty_array(obj, &["items", "events", "agents", "actors", "trajectories"])
    });
    merge_db_value_recursive(target, db_payload, allow_zero_count_override)
}

async fn api_agents_summary(State(state): State<AppState>, headers: HeaderMap) -> Response {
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

async fn api_agents_pantheon(State(state): State<AppState>, headers: HeaderMap) -> Response {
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
        let db_val = repos::agents::fetch_actor_summary(&state.db).await;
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
            "source": "console-v4-rust",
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

async fn api_agents_pantheon_one(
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
                let db_val = repos::agents::fetch_agent_detail(&state.db, agent.name, Some(20)).await;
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
            "source": "console-v4-rust",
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

async fn api_agents_handover(State(state): State<AppState>, headers: HeaderMap) -> Response {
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

async fn api_agents_activity(
    State(state): State<AppState>,
    Query(query): Query<ActivityQuery>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let limit = query.limit.unwrap_or(50).clamp(1, 500);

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

    let mut upstream_path = format!("/agents/activity?limit={limit}");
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
        "limit": limit
    });

    let up = state.upstream.get_json(&upstream_path, auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            if state.db.is_configured()
                && (upstream_activity_needs_db_enrichment(&payload)
                    || payload_missing_inventory_telemetry(&payload))
            {
                let db_val = repos::agents::fetch_activity(
                    &state.db,
                    agent_clean.as_deref(),
                    corr_clean.as_deref(),
                    Some(usize::from(limit)),
                )
                .await;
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
        let db_val = repos::agents::fetch_activity(
            &state.db,
            agent_clean.as_deref(),
            corr_clean.as_deref(),
            Some(usize::from(limit)),
        )
        .await;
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

type AgentsProbeResult = (&'static str, bool, u16, u64, Value);

async fn resolve_stream_probe(
    state: &AppState,
    auth: Option<&str>,
) -> AgentsProbeResult {
    static AGENTS_PROBE_CACHE: OnceLock<crate::perf_http::SingleflightTtlCache<u64, AgentsProbeResult>> =
        OnceLock::new();
    let cache = AGENTS_PROBE_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(Duration::from_secs(4), 16)
    });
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
                    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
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
            Err(("console-v4-rust", false, up.status, latency_ms, Value::Null))
        })
        .await;
    match loaded {
        Ok(res) | Err(res) => res,
    }
}

fn stream_audit_total(payload: &Value) -> i64 {
    payload
        .get("audit_total")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

const OBSERVER_RELAY_CAPACITY: usize = 64;
const OBSERVER_RELAY_MAX_BUFFER: usize = 256 * 1024;
static OBSERVER_RELAY_TX: OnceLock<broadcast::Sender<Value>> = OnceLock::new();
static OBSERVER_RELAY_STARTED: AtomicBool = AtomicBool::new(false);

fn observer_relay_sender() -> &'static broadcast::Sender<Value> {
    OBSERVER_RELAY_TX.get_or_init(|| {
        let (tx, _) = broadcast::channel(OBSERVER_RELAY_CAPACITY);
        tx
    })
}

fn resolve_core_observer_stream_url(operator_url: &str) -> Option<String> {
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

fn ensure_observer_relay_started(operator_url: &str) {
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
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(Duration::from_millis(800)));
        connector.set_nodelay(true);
        let client: HyperClient<HttpConnector, Empty<Bytes>> =
            HyperClient::builder(TokioExecutor::new())
                .pool_max_idle_per_host(8)
                .pool_idle_timeout(Duration::from_secs(60))
                .build(connector);
        let mut backoff_secs: u64 = 2;

        loop {
            if tx.receiver_count() == 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            let req = match HyperRequest::builder()
                .method("GET")
                .uri(&stream_url)
                .header(header::ACCEPT, "text/event-stream")
                .body(Empty::<Bytes>::new())
            {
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
                let next_frame =
                    tokio::time::timeout(Duration::from_secs(35), body.frame()).await;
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

const MAX_AGENTS_SSE_CONNECTIONS: usize = 32;
static AGENTS_SSE_LIMITER: OnceLock<std::sync::Arc<tokio::sync::Semaphore>> = OnceLock::new();

fn agents_sse_limiter() -> std::sync::Arc<tokio::sync::Semaphore> {
    std::sync::Arc::clone(AGENTS_SSE_LIMITER.get_or_init(|| {
        std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_AGENTS_SSE_CONNECTIONS))
    }))
}

async fn api_agents_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Ok(sse_permit) = agents_sse_limiter().try_acquire_owned() else {
        let mut resp = json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "domain": "agents",
                "error": "agents_sse_capacity_reached",
                "max_connections": MAX_AGENTS_SSE_CONNECTIONS,
                "reason": "agents SSE concurrent connection cap reached"
            }),
        );
        resp.headers_mut().insert(
            header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("5"),
        );
        return resp;
    };
    let lease = SseLeaseDropGuard::acquire(state.active_sse.clone());
    ensure_observer_relay_started(&state.operator_url);
    let observer_rx = observer_relay_sender().subscribe();
    let auth = extract_auth(&headers).map(str::to_string);
    let (source, measured, upstream_status, db_latency_ms, active_payload) =
        resolve_stream_probe(&state, auth.as_deref()).await;
    let initial_total = stream_audit_total(&active_payload);
    let now_secs = unix_epoch_secs();
    let initial_payload = json!({
        "event": "agents-snapshot",
        "tick": 0,
        "domain": "agents",
        "source": source,
        "measurement_state": if measured { "measured" } else { "not-measured" },
        "measurement_status": if measured { "measured" } else { "not-measured" },
        "read_only_surface": true,
        "grants_execution_authority": false,
        "observed_at": utc_iso_from_unix_secs(now_secs),
        "observed_at_unix": now_secs,
        "observed_epoch_ms": unix_epoch_ms(),
        "db_latency_ms": db_latency_ms,
        "delta_audit": 0,
        "poll_interval_secs": SSE_POLL_BASE_SECS,
        "pantheon_count": PANTHEON_CATALOG.len(),
        "max_heartbeats": MAX_SSE_HEARTBEATS,
        "upstream_reachable": source.starts_with("operator-service"),
        "upstream_status": upstream_status,
        "active_agents": active_payload
    });
    let initial_event = Event::default()
        .event("agents-snapshot")
        .data(initial_payload.to_string());

    let initial_misses: u32 = if measured { 0 } else { 1 };
    let first_wait = if initial_misses >= 2 {
        SSE_POLL_BACKOFF_SECS
    } else {
        SSE_POLL_BASE_SECS
    };
    let next_hb = tokio::time::Instant::now() + Duration::from_secs(first_wait);
    let heartbeat = stream::unfold(
        (
            state,
            auth,
            1_u64,
            initial_misses,
            initial_total,
            next_hb,
            observer_rx,
            lease,
            sse_permit,
        ),
        |(st, auth_hdr, seq, misses, prev_total, next_hb_at, mut obs_rx, guard, permit)| async move {
            if seq > MAX_SSE_HEARTBEATS {
                drop(permit);
                drop(guard);
                return None;
            }
            loop {
                tokio::select! {
                    recv = obs_rx.recv() => {
                        match recv {
                            Ok(obs_ev) => {
                                let ev_kind = obs_ev
                                    .get("event_kind")
                                    .and_then(Value::as_str)
                                    .unwrap_or("pulse");
                                if ev_kind == "snapshot" {
                                    continue;
                                }
                                let relay_body = json!({
                                    "event": "agents-observer-pulse",
                                    "domain": "agents",
                                    "source": "core-observer-broadcast",
                                    "measurement_state": "measured",
                                    "measurement_status": "measured",
                                    "observed_at": utc_iso_from_unix_secs(unix_epoch_secs()),
                                    "observed_epoch_ms": unix_epoch_ms(),
                                    "observer_event": obs_ev
                                });
                                let ev = Event::default()
                                    .event("agents-observer-pulse")
                                    .data(relay_body.to_string());
                                return Some((
                                    Ok::<Event, Infallible>(ev),
                                    (st, auth_hdr, seq, misses, prev_total, next_hb_at, obs_rx, guard, permit),
                                ));
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(broadcast::error::RecvError::Closed) => {
                                tokio::time::sleep_until(next_hb_at).await;
                                break;
                            }
                        }
                    }
                    () = tokio::time::sleep_until(next_hb_at) => {
                        break;
                    }
                }
            }
            let tick_secs = unix_epoch_secs();
            if seq == MAX_SSE_HEARTBEATS {
                let end_body = json!({
                    "event": "agents-stream-end",
                    "seq": seq,
                    "tick": seq,
                    "domain": "agents",
                    "reason": "max_heartbeats_reached",
                    "observed_at": utc_iso_from_unix_secs(tick_secs),
                    "observed_at_unix": tick_secs
                });
                let ev = Event::default()
                    .event("agents-stream-end")
                    .data(end_body.to_string());
                return Some((
                    Ok::<Event, Infallible>(ev),
                    (
                        st,
                        auth_hdr,
                        seq.saturating_add(1),
                        misses,
                        prev_total,
                        tokio::time::Instant::now() + Duration::from_secs(SSE_POLL_BASE_SECS),
                        obs_rx,
                        guard,
                        permit,
                    ),
                ));
            }
            let (probe_src, ok, probe_status, probe_latency_ms, probe_payload) =
                resolve_stream_probe(&st, auth_hdr.as_deref()).await;
            let next_misses = if ok { 0 } else { misses.saturating_add(1) };
            let next_total = if ok {
                stream_audit_total(&probe_payload)
            } else {
                prev_total
            };
            let delta_audit = if ok && next_total > prev_total {
                next_total.saturating_sub(prev_total)
            } else {
                0
            };
            let next_wait = if next_misses >= 2 {
                SSE_POLL_BACKOFF_SECS
            } else {
                SSE_POLL_BASE_SECS
            };
            let body = json!({
                "event": "agents-heartbeat",
                "seq": seq,
                "tick": seq,
                "domain": "agents",
                "source": probe_src,
                "measurement_state": if ok { "measured" } else { "not-measured" },
                "measurement_status": if ok { "measured" } else { "not-measured" },
                "read_only_surface": true,
                "grants_execution_authority": false,
                "observed_at": utc_iso_from_unix_secs(tick_secs),
                "observed_at_unix": tick_secs,
                "observed_epoch_ms": unix_epoch_ms(),
                "db_latency_ms": probe_latency_ms,
                "delta_audit": delta_audit,
                "poll_interval_secs": SSE_POLL_BASE_SECS,
                "pantheon_count": PANTHEON_CATALOG.len(),
                "upstream_reachable": probe_src.starts_with("operator-service"),
                "upstream_status": probe_status,
                "active_agents": probe_payload
            });
            let ev = Event::default()
                .event("agents-heartbeat")
                .data(body.to_string());
            Some((
                Ok::<Event, Infallible>(ev),
                (
                    st,
                    auth_hdr,
                    seq.saturating_add(1),
                    next_misses,
                    next_total,
                    tokio::time::Instant::now() + Duration::from_secs(next_wait),
                    obs_rx,
                    guard,
                    permit,
                ),
            ))
        },
    );

    let combined =
        stream::once(async move { Ok::<Event, Infallible>(initial_event) }).chain(heartbeat);

    let sse = Sse::new(combined).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(SSE_POLL_BASE_SECS))
            .text("keep-alive"),
    );
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (X_ACCEL_BUFFERING, "no"),
        ],
        sse,
    )
        .into_response()
}

async fn api_agents_skills(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/skills", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            let needs_skills_db = match payload.as_object() {
                None => true,
                Some(obj) => !has_non_empty_array(obj, &["workflows", "action_types", "skills", "items"]),
            };
            if state.db.is_configured() && needs_skills_db {
                let db_val = repos::agents::fetch_skills(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "skills",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_boundary": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "authority_escalation": "not_applicable",
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_skills(&state.db).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "skills",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_boundary": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "authority_escalation": "not_applicable",
                    "observed_at_unix": unix_epoch_secs(),
                    "data": db_val
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "agents",
        "/skills",
        "skills catalog projection unavailable (not-measured; never fabricated as 0)",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("skills"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("read_only_boundary".to_string(), json!(true));
        obj.insert("authority_escalation".to_string(), json!("not_applicable"));
        obj.insert("skills".to_string(), Value::Null);
    }
    json_no_store(StatusCode::OK, env)
}

async fn api_agents_capabilities(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/capabilities", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            let needs_caps_db = match payload.as_object() {
                None => true,
                Some(obj) => !has_non_empty_array(obj, &["capabilities", "items"]),
            };
            if state.db.is_configured() && needs_caps_db {
                let db_val = repos::agents::fetch_capabilities(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "capabilities",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "five_state_axes": CAPABILITY_FIVE_STATES,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_capabilities(&state.db).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "capabilities",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "five_state_axes": CAPABILITY_FIVE_STATES,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": db_val
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "agents",
        "/capabilities",
        "capabilities catalog projection unavailable (not-measured; never fabricated as 0)",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("capabilities"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("five_state_axes".to_string(), json!(CAPABILITY_FIVE_STATES));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("capabilities".to_string(), Value::Null);
    }
    json_no_store(StatusCode::OK, env)
}

#[derive(Debug, Default, Deserialize)]
struct DeliberationsListQuery {
    category: Option<String>,
    cadence: Option<String>,
    limit: Option<u16>,
}

fn resolve_core_base_url(operator_url: &str) -> Option<String> {
    if let Ok(raw) = std::env::var("FDAI_CORE_URL") {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Some(trimmed.to_string());
        }
    }
    #[cfg(not(test))]
    if crate::upstream::is_loopback_base_url(operator_url) {
        return Some(String::from("http://127.0.0.1:8014"));
    }
    #[cfg(test)]
    let _ = operator_url;
    None
}

const MAX_CORE_DELIB_RESP_BYTES: usize = 2 * 1024 * 1024;
const MAX_DELIB_REQ_JSON_BYTES: usize = 16 * 1024;

static CORE_DELIB_HTTP_CLIENT: OnceLock<HyperClient<HttpConnector, Full<Bytes>>> = OnceLock::new();

fn core_delib_http_client() -> &'static HyperClient<HttpConnector, Full<Bytes>> {
    CORE_DELIB_HTTP_CLIENT.get_or_init(|| {
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(Duration::from_millis(800)));
        connector.set_nodelay(true);
        HyperClient::builder(TokioExecutor::new())
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Duration::from_secs(60))
            .build(connector)
    })
}

fn is_loopback_origin(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.starts_with("http://127.0.0.1")
        || low.starts_with("http://localhost")
        || low.starts_with("http://[::1]")
        || low.starts_with("https://127.0.0.1")
        || low.starts_with("https://localhost")
}

fn require_deliberation_write_guard(
    headers: &HeaderMap,
    operator_url: &str,
) -> Result<(), Response> {
    if let Some(auth_val) = headers.get(header::AUTHORIZATION) {
        let Ok(auth_str) = auth_val.to_str() else {
            return Err(json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_authorization_header" }),
            ));
        };
        if auth_str.len() > MAX_AUTH_HEADER_LEN || auth_str.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_authorization_header" }),
            ));
        }
    }
    if let Some(origin_val) = headers.get(header::ORIGIN) {
        let Ok(origin_str) = origin_val.to_str() else {
            return Err(json_no_store(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "cross_origin_deliberation_write_denied" }),
            ));
        };
        if origin_str.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_origin_header" }),
            ));
        }
        let has_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.trim_start().len() > 7 && s.trim_start()[..7].eq_ignore_ascii_case("bearer "));
        if !is_loopback_origin(origin_str) && !has_bearer {
            return Err(json_no_store(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "cross_origin_deliberation_write_denied" }),
            ));
        }
    }
    if !crate::upstream::is_loopback_base_url(operator_url) {
        let has_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.trim_start().len() > 7 && s.trim_start()[..7].eq_ignore_ascii_case("bearer "));
        if !has_bearer {
            return Err(json_no_store(
                StatusCode::UNAUTHORIZED,
                json!({ "ok": false, "error": "deliberation_write_requires_authorization" }),
            ));
        }
    }
    Ok(())
}

async fn core_json_request(
    operator_url: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    timeout_secs: u64,
) -> Option<(u16, Value)> {
    let base = resolve_core_base_url(operator_url)?;
    let url = format!("{base}{path}");
    let client = core_delib_http_client();
    let bytes = match body {
        Some(v) => Bytes::from(serde_json::to_vec(&v).unwrap_or_default()),
        None => Bytes::new(),
    };
    let mut builder = HyperRequest::builder()
        .method(method)
        .uri(&url)
        .header(header::ACCEPT, "application/json");
    if !bytes.is_empty() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let req = builder.body(Full::new(bytes)).ok()?;
    let resp = tokio::time::timeout(Duration::from_secs(timeout_secs), client.request(req))
        .await
        .ok()?
        .ok()?;
    let status = resp.status().as_u16();
    let collected = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        resp.into_body().collect(),
    )
    .await
    .ok()?
    .ok()?;
    let raw_bytes = collected.to_bytes();
    if raw_bytes.len() > MAX_CORE_DELIB_RESP_BYTES {
        return Some((
            StatusCode::BAD_GATEWAY.as_u16(),
            json!({ "ok": false, "error": "upstream_deliberation_response_too_large" }),
        ));
    }
    let parsed = serde_json::from_slice::<Value>(&raw_bytes).unwrap_or(Value::Null);
    Some((status, parsed))
}

fn normalize_deliberation_artifact_routes(val: &mut Value) {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(route)) = map.get_mut("target_route") {
                if route == "/governance/approvals" {
                    *route = String::from("/operations/hil-queue");
                } else if route.starts_with("/governance/approvals?") {
                    *route = route.replacen("/governance/approvals", "/operations/hil-queue", 1);
                } else if route == "/agents/deliberations" || route.starts_with("/agents/deliberations?") {
                    *route = String::from("/agents/agent-activity?view=deliberations");
                }
            }
            for v in map.values_mut() {
                normalize_deliberation_artifact_routes(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize_deliberation_artifact_routes(item);
            }
        }
        _ => {}
    }
}

async fn api_agents_deliberations(
    State(state): State<AppState>,
    Query(q): Query<DeliberationsListQuery>,
) -> Response {
    let mut path = format!("/internal/deliberations?limit={}", q.limit.unwrap_or(24).clamp(1, 100));
    if let Some(cat) = q.category.as_deref().map(sanitize_query_token).filter(|s| !s.is_empty()) {
        path.push_str("&category=");
        path.push_str(&cat);
    }
    if let Some(cad) = q.cadence.as_deref().map(sanitize_query_token).filter(|s| !s.is_empty()) {
        path.push_str("&cadence=");
        path.push_str(&cad);
    }
    if let Some((status, mut payload)) = core_json_request(&state.operator_url, "GET", &path, None, 10).await {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "core-control-plane",
                    "domain": "agents",
                    "panel": "agent-activity",
                    "measurement_status": payload.get("measurement_status").and_then(Value::as_str).unwrap_or("measured"),
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "domain": "agents",
            "panel": "agent-activity",
            "measurement_status": "not-measured",
            "reason": "core_deliberation_unavailable",
            "read_only_surface": true,
            "grants_execution_authority": false,
            "observed_at_unix": unix_epoch_secs(),
            "data": Value::Null
        }),
    )
}

async fn api_agents_deliberation_one(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let trimmed = id.trim();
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
    let path = format!("/internal/deliberations/{trimmed}");
    if let Some((status, mut payload)) = core_json_request(&state.operator_url, "GET", &path, None, 10).await {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
        }
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(
            code,
            json!({
                "source": "core-control-plane",
                "domain": "agents",
                "panel": "agent-activity",
                "measurement_status": if status == 200 { "measured" } else { "not-measured" },
                "read_only_surface": true,
                "grants_execution_authority": false,
                "data": payload
            }),
        );
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "measurement_status": "not-measured",
            "reason": "core_deliberation_unavailable",
            "data": Value::Null
        }),
    )
}

async fn api_agents_deliberation_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    let trimmed = id.trim();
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
    if body.len() > 16_384 {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "payload_too_large" }),
        );
    }
    let payload_val: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "error": "invalid_json" }),
            );
        }
    };
    let path = format!("/internal/deliberations/{trimmed}/feedback");
    if let Some((status, payload)) =
        core_json_request(&state.operator_url, "POST", &path, Some(payload_val), 15).await
    {
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(
            code,
            json!({
                "source": "core-control-plane",
                "measurement_status": if status == 200 { "measured" } else { "not-measured" },
                "data": payload
            }),
        );
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "error": "core_deliberation_unavailable" }),
    )
}

const MAX_DELIB_SSE_PROXY_LEASES: usize = 16;
static DELIB_SSE_ACTIVE_LEASES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

struct DelibSseProxyLease;

impl DelibSseProxyLease {
    fn try_acquire() -> Option<Self> {
        let mut cur = DELIB_SSE_ACTIVE_LEASES.load(std::sync::atomic::Ordering::Acquire);
        loop {
            if cur >= MAX_DELIB_SSE_PROXY_LEASES {
                return None;
            }
            match DELIB_SSE_ACTIVE_LEASES.compare_exchange_weak(
                cur,
                cur + 1,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for DelibSseProxyLease {
    fn drop(&mut self) {
        let _ = DELIB_SSE_ACTIVE_LEASES.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

struct LeaseGuardedBody<B> {
    inner: B,
    _lease: DelibSseProxyLease,
}

impl<B> hyper::body::Body for LeaseGuardedBody<B>
where
    B: hyper::body::Body + Unpin,
{
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>> {
        std::pin::Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }
}

async fn api_agents_deliberation_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if !crate::upstream::is_loopback_base_url(&state.operator_url) {
        let has_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.trim_start().len() > 7 && s.trim_start()[..7].eq_ignore_ascii_case("bearer "));
        if !has_bearer {
            return json_no_store(
                StatusCode::UNAUTHORIZED,
                json!({ "error": "deliberation_stream_requires_authorization" }),
            );
        }
    }
    let Some(lease) = DelibSseProxyLease::try_acquire() else {
        return json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "deliberation_sse_capacity_reached" }),
        );
    };
    let Some(base) = resolve_core_base_url(&state.operator_url) else {
        return json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "core_deliberation_unavailable" }),
        );
    };
    let url = format!("{base}/internal/deliberations/stream");
    let client = core_delib_http_client();
    let Ok(req) = HyperRequest::builder()
        .method("GET")
        .uri(&url)
        .header(header::ACCEPT, "text/event-stream")
        .body(Full::new(Bytes::new()))
    else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "stream_request_build_failed" }),
        );
    };
    match tokio::time::timeout(Duration::from_secs(6), client.request(req)).await {
        Ok(Ok(upstream)) if upstream.status().is_success() => {
            let body = axum::body::Body::new(LeaseGuardedBody {
                inner: upstream.into_body(),
                _lease: lease,
            });
            axum::http::Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-store")
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "core_deliberation_stream_unavailable" }),
        ),
    }
}

async fn api_agents_deliberation_intervene(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    let trimmed = id.trim();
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
    if body.len() > 16_384 {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "payload_too_large" }),
        );
    }
    let payload_val: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "error": "invalid_json" }),
            );
        }
    };
    let path = format!("/internal/deliberations/{trimmed}/intervene");
    if let Some((status, mut payload)) =
        core_json_request(&state.operator_url, "POST", &path, Some(payload_val), 50).await
    {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
        }
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(
            code,
            json!({
                "source": "core-control-plane",
                "measurement_status": if status == 200 { "measured" } else { "not-measured" },
                "data": payload
            }),
        );
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "error": "core_deliberation_unavailable" }),
    )
}

async fn api_agents_deliberation_policy_get(State(state): State<AppState>) -> Response {
    if let Some((200, payload)) =
        core_json_request(&state.operator_url, "GET", "/internal/deliberations/policy", None, 8).await
    {
        return json_no_store(
            StatusCode::OK,
            json!({
                "source": "core-control-plane",
                "measurement_status": "measured",
                "data": payload
            }),
        );
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "measurement_status": "not-measured",
            "reason": "core_deliberation_unavailable",
            "data": Value::Null
        }),
    )
}

async fn api_agents_deliberation_policy_put(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    if serde_json::to_vec(&body).map_or(true, |v| v.len() > MAX_DELIB_REQ_JSON_BYTES) {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "ok": false, "error": "deliberation_payload_too_large" }),
        );
    }
    if let Some((status, payload)) = core_json_request(
        &state.operator_url,
        "PUT",
        "/internal/deliberations/policy",
        Some(body),
        10,
    )
    .await
    {
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(code, payload);
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "ok": false, "error": "core_deliberation_unavailable" }),
    )
}

async fn api_agents_deliberation_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    if serde_json::to_vec(&body).map_or(true, |v| v.len() > MAX_DELIB_REQ_JSON_BYTES) {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "ok": false, "error": "deliberation_payload_too_large" }),
        );
    }
    if let Some((status, mut payload)) = core_json_request(
        &state.operator_url,
        "POST",
        "/internal/deliberations/run",
        Some(body),
        150,
    )
    .await
    {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
        }
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(code, payload);
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "ok": false, "error": "core_deliberation_unavailable" }),
    )
}

async fn api_agents_deliberation_calibrate(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    if let Some((status, payload)) = core_json_request(
        &state.operator_url,
        "POST",
        "/internal/deliberations/calibrate",
        Some(json!({})),
        120,
    )
    .await
    {
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(code, payload);
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "ok": false, "error": "core_deliberation_unavailable" }),
    )
}

#[cfg(test)]
mod tests {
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

        let forseti_count = PANTHEON_CATALOG.iter().filter(|a| a.branch == "forseti").count();
        let thor_count = PANTHEON_CATALOG.iter().filter(|a| a.branch == "thor").count();
        let staff_count = PANTHEON_CATALOG.iter().filter(|a| a.branch == "staff").count();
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

        // Single-writer invariant: all 38 owned objects have exactly one owning agent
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
        assert_eq!(owned_total, 38);
        assert_eq!(owned_set.len(), 38);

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
        let icons_dir = {
            let rust_owned = root.join("console_rs/assets/agent-icons");
            if rust_owned.is_dir() { rust_owned } else { root.join("console/public/agent-icons") }
        };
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
        let html = String::from_utf8_lossy(&bytes);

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
        assert!(html.contains("/api/v4/agents/stream"));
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
            "/api/v4/agents/summary",
            "/api/v4/agents/pantheon",
            "/api/v4/agents/handover",
            "/api/v4/agents/activity?agent=Forseti&limit=25",
            "/api/v4/agents/skills",
            "/api/v4/agents/capabilities",
        ];

        for uri in endpoints {
            let app = build_router(state.clone());
            let req = Request::builder().uri(uri).body(Body::empty())?;
            let resp = app.oneshot(req).await?;
            assert_eq!(resp.status(), StatusCode::OK, "non-200 for {uri}");
            assert_eq!(
                resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
                Some("no-store"),
                "missing Cache-Control: no-store on {uri}"
            );
            assert_eq!(
                resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).and_then(|v| v.to_str().ok()),
                Some("nosniff"),
                "missing X-Content-Type-Options: nosniff on {uri}"
            );
            let bytes = resp.into_body().collect().await?.to_bytes();
            let parsed: Value = serde_json::from_slice(&bytes)?;
            assert_eq!(parsed["domain"], json!("agents"), "domain mismatch on {uri}");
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
            .uri("/api/v4/agents/activity?agent=UnknownEvilAgent")
            .body(Body::empty())?;
        let resp_bad = app_bad.oneshot(req_bad).await?;
        assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);
        let bad_json: Value = serde_json::from_slice(&resp_bad.into_body().collect().await?.to_bytes())?;
        assert_eq!(bad_json["error"], json!("invalid_agent_name"));

        // Single agent lookup: known -> 200, unknown -> 404
        let app_ok = build_router(state.clone());
        let req_ok = Request::builder()
            .uri("/api/v4/agents/pantheon/forseti")
            .body(Body::empty())?;
        let resp_ok = app_ok.oneshot(req_ok).await?;
        assert_eq!(resp_ok.status(), StatusCode::OK);
        let ok_json: Value = serde_json::from_slice(&resp_ok.into_body().collect().await?.to_bytes())?;
        assert_eq!(ok_json["agent"]["name"], json!("Forseti"));
        assert_eq!(ok_json["read_only_surface"], json!(true));

        let app_404 = build_router(state);
        let req_404 = Request::builder()
            .uri("/api/v4/agents/pantheon/nonexistent")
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
            .uri("/api/v4/agents/stream")
            .body(Body::empty())?;
        let resp = app.oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).and_then(|v| v.to_str().ok()),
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
        assert_eq!(
            repos::agents::attribute_pantheon_agent("fdai.system", "decision-evidence.admission-retained"),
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
            .uri("/api/v4/agents/stream")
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
            "/api/v4/agents/summary",
            "/api/v4/agents/pantheon",
            "/api/v4/agents/pantheon/forseti",
            "/api/v4/agents/pantheon/loki",
            "/api/v4/agents/handover",
            "/api/v4/agents/activity?agent=Forseti&limit=15",
            "/api/v4/agents/skills",
            "/api/v4/agents/capabilities",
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
            if uri == "/api/v4/agents/summary" {
                assert_eq!(parsed["data"]["window_days"], json!(7));
                let loki = &parsed["data"]["pantheon_activity"]["Loki"];
                assert_eq!(loki["observed"], json!(true));
                if loki["event_count"].as_i64().unwrap_or(0) == 0 {
                    assert_eq!(loki["status"], json!("idle"));
                    assert_eq!(loki["activity_label"], json!("최근 7일 활동 0건 · 대기"));
                }
            }
            if uri == "/api/v4/agents/pantheon/loki" {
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
        let html = String::from_utf8_lossy(&bytes);

        let (static_markup, script_part) = html
            .split_once("<script>")
            .ok_or("missing inline script in /agents HTML")?;
        assert!(!static_markup.contains("구독 전체"));
        assert!(!script_part.contains("innerHTML"));
        assert!(!script_part.contains("formatUtcShort"));
        for needle in [
            "fdaiV4Humanize",
            "localClock",
            "ruleId",
            "remediationAction",
            "severity",
            "fdaiV4Shimmer",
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
        let html = String::from_utf8_lossy(&bytes);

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
    async fn agents_wave10_final_zero_defect_hardening_lock(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(offline_state());
        let req = Request::builder().uri("/agents").body(Body::empty())?;
        let resp = app.oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await?.to_bytes();
        let html = String::from_utf8_lossy(&bytes);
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
        for invariant_cue in [
            "승인(Var) ≠ 실행(Thor)",
            "Loki",
            "5단계 준비 · 권한 분리",
        ] {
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
        assert!(merge_agents_db_enrichment(&mut empty_activity, &db_activity));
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
        assert!(merge_agents_db_enrichment(&mut partial_summary, &db_summary));
        assert_eq!(partial_summary["items"][0]["seq"], json!(999));
        assert_eq!(partial_summary["audit_total"], json!(7));
        assert_eq!(partial_summary["status_counts"]["working"], json!(2));
        assert_eq!(
            partial_summary["pantheon_activity"]["Odin"]["event_count"],
            json!(12)
        );
        assert!(!upstream_summary_needs_db_enrichment(&partial_summary));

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
            repos::agents::attribute_pantheon_agent(
                "console-v4-operator",
                "settings.general.patch"
            ),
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
        let forseti_where = repos::agents::build_agent_where_clause("Forseti");
        assert!(forseti_where.contains("'fdai.pantheon.forseti'"));
        assert!(forseti_where.contains("'fdai.pantheon.forseti.%'"));

        let now_ms: i64 = 1_795_900_000_000;
        assert_eq!(
            repos::agents::classify_agent_status_with_recency(0, now_ms, now_ms),
            "idle"
        );
        assert_eq!(
            repos::agents::classify_agent_status_with_recency(
                5,
                now_ms - 2 * 3_600_000,
                now_ms
            ),
            "working"
        );
        assert_eq!(
            repos::agents::classify_agent_status_with_recency(
                156,
                now_ms - 72 * 3_600_000,
                now_ms
            ),
            "watching"
        );
    }

    #[tokio::test]
    async fn agents_deliberations_endpoints_and_ui_invariants_when_offline(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(offline_state());

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v4/agents/deliberations")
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
                    .uri("/api/v4/agents/deliberations/..%2Fbad")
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
                    .uri("/api/v4/agents/deliberations/run")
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
        let html = String::from_utf8_lossy(&html_resp.into_body().collect().await?.to_bytes())
            .into_owned();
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
        let html = String::from_utf8_lossy(&resp.into_body().collect().await?.to_bytes())
            .into_owned();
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
}

