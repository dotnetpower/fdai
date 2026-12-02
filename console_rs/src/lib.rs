//! Pure-Rust Axum library root for FDAI Console v4 (`fdai-console-v4`).

#![recursion_limit = "256"]

pub mod code_security_context;
pub mod code_security_source;
pub mod code_security_snapshot;
pub mod assets;
pub mod db;
pub mod domains;
pub mod governance_security_policy;
pub mod lineage_graph_layout;
pub mod pdf_engine;
pub mod perf_http;
pub mod repos;
pub mod shell;
pub mod stencil;
pub mod template_loader;
pub mod upstream;

use axum::{
    body::{to_bytes, Body},
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderName, HeaderValue, Method, Request, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        Html, IntoResponse, Redirect, Response,
    },
    routing::get,
    Json, Router,
};
use futures_util::stream;
use serde_json::json;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::db::{cell_i64, cell_str, DbHandle};
use crate::upstream::UpstreamClient;

const MAX_GLOBAL_PULSE_STREAMS: usize = 128;
const MAX_PULSE_TICKS: u64 = 150;
const PULSE_CACHE_TTL: Duration = Duration::from_secs(4);
const MAX_LIVE_PULSE_HISTORY: usize = 600;
const LIVE_PULSE_RETENTION_MS: i64 = 24 * 60 * 60 * 1000;
const GZIP_SPAWN_BLOCKING_THRESHOLD_BYTES: usize = 32 * 1024;
const MAX_CONCURRENT_GZIP_JOBS: usize = 8;
const GLOBAL_MAX_REQUEST_BODY_BYTES: usize = 2 * 1024 * 1024;
static GLOBAL_PULSE_SEM: OnceLock<Semaphore> = OnceLock::new();
static GZIP_CPU_SEM: OnceLock<Semaphore> = OnceLock::new();
static PULSE_CACHE: OnceLock<tokio::sync::RwLock<Option<(Instant, Arc<serde_json::Value>)>>> =
    OnceLock::new();
static PULSE_REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static LIVE_PULSE_HISTORY: OnceLock<tokio::sync::RwLock<std::collections::VecDeque<serde_json::Value>>> =
    OnceLock::new();

fn global_pulse_semaphore() -> &'static Semaphore {
    GLOBAL_PULSE_SEM.get_or_init(|| Semaphore::new(MAX_GLOBAL_PULSE_STREAMS))
}

fn pulse_cache() -> &'static tokio::sync::RwLock<Option<(Instant, Arc<serde_json::Value>)>> {
    PULSE_CACHE.get_or_init(|| tokio::sync::RwLock::new(None))
}

fn pulse_refresh_lock() -> &'static tokio::sync::Mutex<()> {
    PULSE_REFRESH_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn live_pulse_history() -> &'static tokio::sync::RwLock<std::collections::VecDeque<serde_json::Value>> {
    LIVE_PULSE_HISTORY.get_or_init(|| tokio::sync::RwLock::new(std::collections::VecDeque::with_capacity(128)))
}

async fn record_live_pulse_history(payload: &serde_json::Value) {
    if payload.get("measurement_status").and_then(serde_json::Value::as_str) != Some("measured") {
        return;
    }
    let Some(obs_ms) = payload
        .get("observed_epoch_ms")
        .and_then(serde_json::Value::as_i64)
        .filter(|&v| v > 0)
    else {
        return;
    };
    let compact = json!({
        "measurement_status": "measured",
        "source": payload.get("source").and_then(serde_json::Value::as_str).unwrap_or("postgres-direct"),
        "observed_epoch_ms": obs_ms,
        "audit_latest_seq": payload.get("audit_latest_seq").cloned().unwrap_or(serde_json::Value::Null),
        "audit_total": payload.get("audit_total").cloned().unwrap_or(serde_json::Value::Null),
        "delta_audit": payload.get("delta_audit").and_then(serde_json::Value::as_i64).unwrap_or(0),
        "delta_watermark": payload.get("delta_watermark").and_then(serde_json::Value::as_i64).unwrap_or(0),
        "journal_watermark": payload.get("journal_watermark").cloned().unwrap_or(serde_json::Value::Null),
        "ontology_resources_total": payload.get("ontology_resources_total").cloned().unwrap_or(serde_json::Value::Null),
        "azure_resources_total": payload.get("azure_resources_total").cloned().unwrap_or(serde_json::Value::Null),
        "open_incidents": payload.get("open_incidents").cloned().unwrap_or(serde_json::Value::Null),
        "hil_pending": payload.get("hil_pending").cloned().unwrap_or(serde_json::Value::Null),
        "db_latency_ms": payload.get("db_latency_ms").cloned().unwrap_or(serde_json::Value::Null)
    });

    let mut ring = live_pulse_history().write().await;
    if let Some(last) = ring.back() {
        let last_ms = last
            .get("observed_epoch_ms")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        if (obs_ms - last_ms).abs() < 3_000 {
            return;
        }
    }
    ring.push_back(compact);
    let cutoff = obs_ms.saturating_sub(LIVE_PULSE_RETENTION_MS);
    while ring.len() > MAX_LIVE_PULSE_HISTORY
        || ring.front().is_some_and(|v| {
            v.get("observed_epoch_ms")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                < cutoff
        })
    {
        ring.pop_front();
    }
}

/// Returns measured real-time pulse samples recorded in the server ring buffer since `since_epoch_ms`.
pub async fn recent_live_pulse_samples(since_epoch_ms: i64, max_items: usize) -> Vec<serde_json::Value> {
    let ring = live_pulse_history().read().await;
    let filtered: Vec<serde_json::Value> = ring
        .iter()
        .filter(|v| {
            v.get("observed_epoch_ms")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                >= since_epoch_ms
        })
        .cloned()
        .collect();
    if filtered.len() > max_items {
        filtered[filtered.len() - max_items..].to_vec()
    } else {
        filtered
    }
}

/// Spawns a lightweight background sampler (10s interval) when local PostgreSQL is configured
/// so measured real-time telemetry flow history survives page reloads and new tabs.
pub fn spawn_live_pulse_recorder(db: DbHandle) {
    if !db.is_configured() {
        return;
    }
    tokio::spawn(async move {
        let mut tick: u64 = 0;
        let mut prev_seq: i64 = 0;
        let mut prev_wm: i64 = 0;
        loop {
            tick = tick.saturating_add(1);
            let _ = sample_live_pulse_cached(&db, tick, &mut prev_seq, &mut prev_wm).await;
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    });
}

/// RAII drop guard that tracks active SSE stream leases across all domains.
pub struct SseLeaseDropGuard {
    active: Arc<AtomicUsize>,
}

impl SseLeaseDropGuard {
    #[must_use]
    pub fn acquire(active: Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::SeqCst);
        Self { active }
    }
}

impl Drop for SseLeaseDropGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct AppState {
    pub workspace_root: PathBuf,
    pub operator_url: String,
    pub upstream: UpstreamClient,
    pub db: DbHandle,
    pub active_sse: Arc<AtomicUsize>,
    pub private_aks_jobs: repos::private_aks_executor::PrivateAksJobRegistry,
    pub model_provision_jobs: repos::model_provision_executor::ModelProvisionJobRegistry,
    pub brand_dir: PathBuf,
    pub azure_icons_dir: PathBuf,
    pub agent_icons_dir: PathBuf,
    pub stencil: Arc<stencil::StencilPolicy>,
    pub stencil_script_tag: Arc<str>,
    pub self_knowledge: fdai_domain_core::self_knowledge_distiller::LiveSelfKnowledgeStore,
    pub trust_easy_auth: bool,
    pub easy_auth_assertion_key: Option<String>,
}

fn build_stencil_script_tag(policy: &stencil::StencilPolicy) -> Arc<str> {
    if !policy.active {
        return Arc::from("");
    }
    let safe_json = policy
        .to_bootstrap_json()
        .to_string()
        .replace("</", "<\\/")
        .replace("<!--", "<\\!--");
    Arc::from(format!(
        "<script>window.__FDAI_V4_STENCIL__={safe_json};</script>\n"
    ))
}

fn trust_easy_auth_from_env() -> bool {
    matches!(
        std::env::var("FDAI_CONSOLE_V4_TRUST_EASY_AUTH")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

fn easy_auth_assertion_key_from_env() -> Option<String> {
    std::env::var("FDAI_EASY_AUTH_ASSERTION_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 32)
}

impl AppState {
    pub fn from_repo_root(repo_root: PathBuf, operator_url: String) -> Self {
        let upstream = UpstreamClient::new(operator_url.clone());
        let db = DbHandle::from_env();
        let brand_dir = {
            let rust_owned = repo_root.join("console_rs/assets/brand");
            if rust_owned.is_dir() { rust_owned } else { repo_root.join("console/public/brand") }
        };
        let agent_icons_dir = {
            let rust_owned = repo_root.join("console_rs/assets/agent-icons");
            if rust_owned.is_dir() { rust_owned } else { repo_root.join("console/public/agent-icons") }
        };
        let azure_icons_dir = repo_root.join("tools/architecture-diagrams/assets/azure");
        let self_knowledge =
            fdai_domain_core::self_knowledge_distiller::LiveSelfKnowledgeStore::new(
                repo_root.clone(),
            );
        let stencil_policy = stencil::StencilPolicy::from_current_env_fail_closed();
        let stencil_script_tag = build_stencil_script_tag(&stencil_policy);
        Self {
            workspace_root: repo_root,
            operator_url,
            upstream,
            db,
            active_sse: Arc::new(AtomicUsize::new(0)),
            private_aks_jobs: repos::private_aks_executor::PrivateAksJobRegistry::new(),
            model_provision_jobs: repos::model_provision_executor::ModelProvisionJobRegistry::new(),
            brand_dir,
            azure_icons_dir,
            agent_icons_dir,
            stencil: Arc::new(stencil_policy),
            stencil_script_tag,
            self_knowledge,
            trust_easy_auth: trust_easy_auth_from_env(),
            easy_auth_assertion_key: easy_auth_assertion_key_from_env(),
        }
    }

    pub fn from_repo_root_with_local_db(repo_root: PathBuf, operator_url: String) -> Self {
        let upstream = UpstreamClient::new(operator_url.clone());
        let db = DbHandle::from_env_or_local_runtime(&repo_root);
        let brand_dir = {
            let rust_owned = repo_root.join("console_rs/assets/brand");
            if rust_owned.is_dir() { rust_owned } else { repo_root.join("console/public/brand") }
        };
        let agent_icons_dir = {
            let rust_owned = repo_root.join("console_rs/assets/agent-icons");
            if rust_owned.is_dir() { rust_owned } else { repo_root.join("console/public/agent-icons") }
        };
        let azure_icons_dir = repo_root.join("tools/architecture-diagrams/assets/azure");
        let self_knowledge =
            fdai_domain_core::self_knowledge_distiller::LiveSelfKnowledgeStore::new(
                repo_root.clone(),
            );
        let stencil_policy = stencil::StencilPolicy::from_current_env_fail_closed();
        let stencil_script_tag = build_stencil_script_tag(&stencil_policy);
        Self {
            workspace_root: repo_root,
            operator_url,
            upstream,
            db,
            active_sse: Arc::new(AtomicUsize::new(0)),
            private_aks_jobs: repos::private_aks_executor::PrivateAksJobRegistry::new(),
            model_provision_jobs: repos::model_provision_executor::ModelProvisionJobRegistry::new(),
            brand_dir,
            azure_icons_dir,
            agent_icons_dir,
            stencil: Arc::new(stencil_policy),
            stencil_script_tag,
            self_knowledge,
            trust_easy_auth: trust_easy_auth_from_env(),
            easy_auth_assertion_key: easy_auth_assertion_key_from_env(),
        }
    }

    #[must_use]
    pub fn with_stencil(mut self, policy: stencil::StencilPolicy) -> Self {
        self.stencil_script_tag = build_stencil_script_tag(&policy);
        self.stencil = Arc::new(policy);
        self
    }

    #[must_use]
    pub fn stencil_script_tag(&self) -> Option<&str> {
        if self.stencil_script_tag.is_empty() {
            None
        } else {
            Some(self.stencil_script_tag.as_ref())
        }
    }

    #[must_use]
    pub fn with_trust_easy_auth(mut self, enabled: bool) -> Self {
        self.trust_easy_auth = enabled;
        self
    }

    #[must_use]
    pub fn with_easy_auth_assertion_key(mut self, key: Option<String>) -> Self {
        self.easy_auth_assertion_key = key.filter(|s| s.len() >= 32);
        self
    }
}

async fn apply_security_headers(
    req: axum::http::Request<axum::body::Body>,
    next: Next,
) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    resp
}

fn build_cors_layer() -> CorsLayer {
    let mut allowed: Vec<HeaderValue> = vec![
        HeaderValue::from_static("http://127.0.0.1:5290"),
        HeaderValue::from_static("http://localhost:5290"),
        HeaderValue::from_static("http://127.0.0.1:5273"),
        HeaderValue::from_static("http://localhost:5273"),
        HeaderValue::from_static("http://127.0.0.1:8010"),
    ];
    if let Ok(extra) = std::env::var("FDAI_CONSOLE_V4_CORS_ORIGINS") {
        for raw in extra.split(',') {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && trimmed != "*" {
                if let Ok(val) = HeaderValue::from_str(trimmed) {
                    allowed.push(val);
                }
            }
        }
    }
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::ACCEPT,
        ])
}

async fn enforce_stencil_menu_gate(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if !state.stencil.active {
        return next.run(req).await;
    }

    let path = req.uri().path().to_string();
    let accepts_json = path.starts_with("/api/")
        || req
            .headers()
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json"));

    if let Some(target) = stencil::resolve_route_target(&path) {
        match target {
            stencil::RouteStencilTarget::DomainRoot {
                domain,
                default_panel,
            } => {
                if !state.stencil.is_domain_enabled(domain) {
                    return stencil_blocked_response(
                        StatusCode::NOT_FOUND,
                        domain,
                        state.stencil.stencil_id.as_deref(),
                        accepts_json,
                    );
                }
                if !state.stencil.is_panel_enabled(default_panel) {
                    if let Some(first) = state.stencil.first_enabled_panel_for_domain(domain) {
                        let dest = shell::canonical_panel_path(first);
                        return Redirect::temporary(&dest).into_response();
                    }
                    return stencil_blocked_response(
                        StatusCode::NOT_FOUND,
                        domain,
                        state.stencil.stencil_id.as_deref(),
                        accepts_json,
                    );
                }
            }
            stencil::RouteStencilTarget::PanelPage { panel_id } => {
                if !state.stencil.is_panel_enabled(&panel_id) {
                    return stencil_blocked_response(
                        StatusCode::NOT_FOUND,
                        &panel_id,
                        state.stencil.stencil_id.as_deref(),
                        accepts_json,
                    );
                }
            }
            stencil::RouteStencilTarget::ApiEndpoint { domain, panel_id } => {
                let blocked_id = if !state.stencil.is_domain_enabled(domain) {
                    Some(domain)
                } else {
                    panel_id.filter(|pid| !state.stencil.is_panel_enabled(pid))
                };
                if let Some(blocked) = blocked_id {
                    return stencil_blocked_response(
                        StatusCode::FORBIDDEN,
                        blocked,
                        state.stencil.stencil_id.as_deref(),
                        true,
                    );
                }
            }
        }
    }

    let resp = next.run(req).await;
    if resp
        .extensions()
        .get::<shell::StencilScriptInjected>()
        .is_some()
    {
        return resp;
    }
    let is_html = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("text/html"));
    if !is_html {
        return resp;
    }

    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, 8 * 1024 * 1024).await else {
        return Response::from_parts(parts, Body::empty());
    };
    let html = String::from_utf8_lossy(&bytes);
    let script = state.stencil_script_tag.as_ref();
    let injected = if let Some(pos) = html.find("</head>") {
        let mut out = String::with_capacity(html.len() + script.len());
        out.push_str(&html[..pos]);
        out.push_str(script);
        out.push_str(&html[pos..]);
        out
    } else {
        format!("{script}{html}")
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(injected))
}

async fn compress_gzip_response(req: Request<Body>, next: Next) -> Response {
    let wants_gzip = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(perf_http::accepts_gzip_encoding);

    let resp = next.run(req).await;
    if !wants_gzip || resp.status() != StatusCode::OK {
        return resp;
    }
    if resp.headers().contains_key(header::CONTENT_ENCODING) {
        return resp;
    }
    let compressible = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(perf_http::is_compressible_content_type);
    if !compressible {
        return resp;
    }

    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, 16 * 1024 * 1024).await else {
        return Response::from_parts(parts, Body::empty());
    };
    if bytes.len() < perf_http::MIN_GZIP_COMPRESS_BYTES {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let raw_len = bytes.len();
    let compressed = if raw_len >= GZIP_SPAWN_BLOCKING_THRESHOLD_BYTES {
        let sem = GZIP_CPU_SEM.get_or_init(|| Semaphore::new(MAX_CONCURRENT_GZIP_JOBS));
        let Ok(_permit) = sem.try_acquire() else {
            return Response::from_parts(parts, Body::from(bytes));
        };
        let input = bytes.clone();
        tokio::task::spawn_blocking(move || {
            perf_http::gzip_compress_bytes(&input, flate2::Compression::new(4))
        })
        .await
        .ok()
        .flatten()
    } else {
        perf_http::gzip_compress_bytes(&bytes, flate2::Compression::new(4))
    };
    if let Some(gz) = compressed {
        if gz.len() < raw_len {
            perf_http::record_gzip_saved(raw_len, gz.len());
            parts.headers.remove(header::CONTENT_LENGTH);
            parts.headers.insert(
                header::CONTENT_ENCODING,
                HeaderValue::from_static("gzip"),
            );
            parts.headers.insert(
                header::VARY,
                HeaderValue::from_static("Accept-Encoding"),
            );
            return Response::from_parts(parts, Body::from(gz));
        }
    }
    Response::from_parts(parts, Body::from(bytes))
}

fn stencil_blocked_response(
    status: StatusCode,
    blocked_id: &str,
    stencil_id: Option<&str>,
    as_json: bool,
) -> Response {
    let hdr_val = HeaderValue::from_str(blocked_id)
        .unwrap_or_else(|_| HeaderValue::from_static("disabled"));
    if as_json {
        let mut resp = (
            status,
            Json(json!({
                "error": "stencil_panel_disabled",
                "blocked_id": blocked_id,
                "stencil_id": stencil_id,
                "enforcement_mode": "fail-closed",
            })),
        )
            .into_response();
        resp.headers_mut()
            .insert(HeaderName::from_static("x-fdai-stencil-blocked"), hdr_val);
        resp
    } else {
        let safe_id = blocked_id
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let body = format!(
            "<!doctype html><html lang=\"ko\"><head><meta charset=\"utf-8\"><title>비활성화된 메뉴 — FDAI Console v4</title></head><body><main style=\"font-family:system-ui,sans-serif;max-width:560px;margin:48px auto;padding:24px\"><h1>이 메뉴는 현재 Stencil 구성에서 제외되었습니다</h1><p>요청한 메뉴(<code>{safe_id}</code>)는 현재 배포된 Stencil 정책에 포함되지 않아 접근할 수 없습니다.</p><p><a href=\"/overview/dashboard\">대시보드로 돌아가기</a></p></main></body></html>"
        );
        let mut resp = (status, Html(body)).into_response();
        resp.headers_mut()
            .insert(HeaderName::from_static("x-fdai-stencil-blocked"), hdr_val);
        resp
    }
}

/// Opt-in middleware for Azure Container Apps / App Service Built-in Authentication (Easy Auth).
/// Only active when `FDAI_CONSOLE_V4_TRUST_EASY_AUTH=1` (default false = fail-closed).
/// Promotes `x-ms-token-aad-access-token` (or `x-ms-token-aad-id-token` fallback) to
/// `Authorization: Bearer <token>`, or mints a short-lived (60s) HMAC-SHA256 signed assertion
/// from `x-ms-client-principal` when `FDAI_EASY_AUTH_ASSERTION_KEY` is configured (for
/// environments where Azure Policy disables public blob token stores).
async fn bridge_easy_auth_bearer(
    State(state): State<AppState>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    if state.trust_easy_auth && !req.headers().contains_key(header::AUTHORIZATION) {
        let candidate = ["x-ms-token-aad-access-token", "x-ms-token-aad-id-token"]
            .into_iter()
            .find_map(|hdr| {
                req.headers()
                    .get(hdr)
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
                    .filter(|t| {
                        !t.is_empty() && !t.chars().any(|c| c.is_whitespace() || c.is_control())
                    })
                    .map(str::to_string)
            })
            .or_else(|| {
                let secret = state.easy_auth_assertion_key.as_deref()?;
                let principal_b64 = req
                    .headers()
                    .get("x-ms-client-principal")
                    .and_then(|v| v.to_str().ok())?;
                let fallback_idp = req
                    .headers()
                    .get("x-ms-client-principal-idp")
                    .and_then(|v| v.to_str().ok());
                let fallback_oid = req
                    .headers()
                    .get("x-ms-client-principal-id")
                    .and_then(|v| v.to_str().ok());
                let fallback_name = req
                    .headers()
                    .get("x-ms-client-principal-name")
                    .and_then(|v| v.to_str().ok());
                let minted = fdai_http_runtime::auth::mint_easy_auth_assertion_jwt(
                    secret,
                    principal_b64,
                    fallback_idp,
                    fallback_oid,
                    fallback_name,
                );
                if minted.is_none() {
                    eprintln!(
                        "easy_auth_bridge: mint_easy_auth_assertion_jwt returned None (idp_hdr={:?}, has_oid_hdr={}, principal_len={})",
                        fallback_idp,
                        fallback_oid.is_some(),
                        principal_b64.len()
                    );
                }
                minted
            });
        if let Some(raw) = candidate {
            if let Ok(val) = HeaderValue::from_str(&format!("Bearer {raw}")) {
                req.headers_mut().insert(header::AUTHORIZATION, val);
            }
        }
    }
    next.run(req).await
}

pub fn build_router(state: AppState) -> Router {
    let cors = build_cors_layer();
    let gate_state = state.clone();
    let auth_state = state.clone();

    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/v4/meta", get(api_meta))
        .route("/api/v4/health/diagnostics", get(api_health_diagnostics))
        .route("/api/v4/health/metrics", get(api_health_metrics))
        .route("/api/v4/console/search", get(api_console_search))
        .route("/api/v4/console/capabilities", get(api_console_capabilities))
        .route("/api/v4/console/routes", get(api_console_routes))
        .route("/api/v4/console/changelog", get(api_console_changelog))
        .route("/api/v4/console/shortcuts", get(api_console_shortcuts))
        .route("/api/v4/console/design-tokens", get(api_console_design_tokens))
        .route("/api/v4/live/pulse", get(api_live_pulse_stream))
        // Legacy mockup path redirects so zero links ever 404
        .route("/mockup-overview.html", get(|| async { Redirect::temporary("/overview") }))
        .route("/mockup-operations.html", get(|| async { Redirect::temporary("/operations") }))
        .route("/mockup-agents.html", get(|| async { Redirect::temporary("/agents") }))
        .route("/mockup-governance.html", get(|| async { Redirect::temporary("/governance") }))
        .route("/mockup-evidence.html", get(|| async { Redirect::temporary("/evidence") }))
        .route("/mockup-settings-labs.html", get(|| async { Redirect::temporary("/settings") }))
        .route("/mockup-chat.html", get(|| async { Redirect::temporary("/chat") }))
        .route("/overview-components.html", get(|| async { Redirect::temporary("/components") }))
        .merge(assets::router())
        .merge(domains::router())
        .layer(middleware::from_fn_with_state(
            auth_state,
            bridge_easy_auth_bearer,
        ))
        .layer(middleware::from_fn_with_state(
            gate_state,
            enforce_stencil_menu_gate,
        ))
        .layer(middleware::from_fn(compress_gzip_response))
        .layer(DefaultBodyLimit::max(GLOBAL_MAX_REQUEST_BODY_BYTES))
        .layer(middleware::from_fn(apply_security_headers))
        .layer(cors)
        .with_state(state)
}

async fn healthz() -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "service": "fdai-console-v4",
            "engine": "pure-rust-axum",
            "python_free": true
        })),
    )
        .into_response()
}

async fn readyz(State(state): State<AppState>) -> Response {
    let up = state.upstream.get_json("/healthz", None).await;
    let db_snap = state.db.health_snapshot().await;
    (
        StatusCode::OK,
        Json(json!({
            "status": "ready",
            "service": "fdai-console-v4",
            "operator_service_url": state.operator_url,
            "operator_service_reachable": up.reachable,
            "operator_service_status": up.status,
            "db_configured": db_snap.configured,
            "db_reachable": db_snap.reachable,
            "active_sse_leases": state.active_sse.load(Ordering::SeqCst),
            "domains_registered": 8,
            "total_panels": domains::all_panel_ids().len(),
            "enabled_panels": state.stencil.enabled_panels.len(),
            "stencil": state.stencil.to_bootstrap_json()
        })),
    )
        .into_response()
}

static CONSOLE_STARTED_EPOCH_SECS: OnceLock<u64> = OnceLock::new();

fn console_started_epoch_secs() -> u64 {
    *CONSOLE_STARTED_EPOCH_SECS.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    })
}

async fn api_health_diagnostics(State(state): State<AppState>) -> Response {
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let started_s = console_started_epoch_secs();
    let db_snap = state.db.health_snapshot().await;
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "status": "ok",
            "service": "fdai-console-v4",
            "engine": "pure-rust-axum",
            "uptime_seconds": now_s.saturating_sub(started_s),
            "domains_registered": 8,
            "total_panels": domains::all_panel_ids().len(),
            "enabled_panels": state.stencil.enabled_panels.len(),
            "active_sse_leases": state.active_sse.load(Ordering::SeqCst),
            "db_configured": db_snap.configured,
            "db_reachable": db_snap.reachable,
            "metrics_endpoint": "/api/v4/health/metrics",
            "search_endpoint": "/api/v4/console/search",
            "capabilities_endpoint": "/api/v4/console/capabilities",
            "wave_capabilities": [
                "saved-views",
                "column-picker",
                "secret-redacted-json-copy",
                "diagnostics-console",
                "prometheus-metrics",
                "notification-center",
                "universal-search",
                "jsonl-executive-export",
                "font-scale-accessibility",
                "workspace-profile-backup",
                "operator-scratchpad",
                "focus-mode"
            ],
            "settings_writes_allowed": std::env::var("FDAI_CONSOLE_V4_ALLOW_DB_WRITES")
                .ok()
                .as_deref()
                == Some("1")
        })),
    )
        .into_response()
}

async fn api_health_metrics(State(state): State<AppState>) -> Response {
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let uptime_s = now_s.saturating_sub(console_started_epoch_secs());
    let db_snap = state.db.health_snapshot().await;
    let telem = perf_http::perf_telemetry_snapshot();
    let body = format!(
        "# HELP fdai_console_uptime_seconds Console v4 process uptime in seconds.\n\
         # TYPE fdai_console_uptime_seconds gauge\n\
         fdai_console_uptime_seconds {uptime_s}\n\
         # HELP fdai_console_domains_total Registered top-level console domains.\n\
         # TYPE fdai_console_domains_total gauge\n\
         fdai_console_domains_total 8\n\
         # HELP fdai_console_panels_total Registered canonical console panels.\n\
         # TYPE fdai_console_panels_total gauge\n\
         fdai_console_panels_total {}\n\
         # HELP fdai_console_active_sse_leases Active SSE stream leases.\n\
         # TYPE fdai_console_active_sse_leases gauge\n\
         fdai_console_active_sse_leases {}\n\
         # HELP fdai_console_db_reachable Whether local PostgreSQL state store is reachable (1/0).\n\
         # TYPE fdai_console_db_reachable gauge\n\
         fdai_console_db_reachable {}\n\
         # HELP fdai_console_gzip_responses_total Total gzip-compressed HTTP responses.\n\
         # TYPE fdai_console_gzip_responses_total counter\n\
         fdai_console_gzip_responses_total {}\n\
         # HELP fdai_console_gzip_bytes_saved_total Cumulative payload bytes saved via gzip compression.\n\
         # TYPE fdai_console_gzip_bytes_saved_total counter\n\
         fdai_console_gzip_bytes_saved_total {}\n\
         # HELP fdai_console_static_304_total Total HTTP 304 Not Modified static asset hits.\n\
         # TYPE fdai_console_static_304_total counter\n\
         fdai_console_static_304_total {}\n\
         # HELP fdai_console_cache_hits_total Singleflight TTL cache hits.\n\
         # TYPE fdai_console_cache_hits_total counter\n\
         fdai_console_cache_hits_total {}\n\
         # HELP fdai_console_cache_misses_total Singleflight TTL cache misses.\n\
         # TYPE fdai_console_cache_misses_total counter\n\
         fdai_console_cache_misses_total {}\n",
        domains::all_panel_ids().len(),
        state.active_sse.load(Ordering::SeqCst),
        if db_snap.reachable == Some(true) { 1 } else { 0 },
        telem.gzip_responses,
        telem.gzip_bytes_saved,
        telem.static_304_hits,
        telem.cache_hits,
        telem.cache_misses,
    );
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

#[derive(serde::Deserialize, Default)]
struct ConsoleSearchQuery {
    q: Option<String>,
    limit: Option<usize>,
}

async fn api_console_search(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ConsoleSearchQuery>,
) -> Response {
    let raw_q = query.q.unwrap_or_default();
    let trimmed: String = raw_q.trim().chars().take(128).collect();
    let q_low = trimmed.to_ascii_lowercase();
    let limit = query.limit.unwrap_or(12).clamp(1, 30);

    let mut matches: Vec<serde_json::Value> = Vec::new();
    for dom in state.stencil.filtered_domain_manifest() {
        let dom_id = dom.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(panels) = dom.get("panels").and_then(|v| v.as_array()) {
            for pv in panels {
                let Some(pid) = pv.as_str() else { continue };
                let path = shell::canonical_panel_path(pid);
                if q_low.is_empty()
                    || pid.to_ascii_lowercase().contains(&q_low)
                    || dom_id.to_ascii_lowercase().contains(&q_low)
                    || path.to_ascii_lowercase().contains(&q_low)
                {
                    matches.push(json!({
                        "kind": "panel",
                        "id": pid,
                        "domain": dom_id,
                        "path": path
                    }));
                    if matches.len() >= limit {
                        break;
                    }
                }
            }
        }
        if matches.len() >= limit {
            break;
        }
    }

    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "query": trimmed,
            "count": matches.len(),
            "limit": limit,
            "items": matches
        })),
    )
        .into_response()
}

async fn api_console_capabilities(State(state): State<AppState>) -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "service": "fdai-console-v4",
            "engine": "pure-rust-axum",
            "python_free": true,
            "domains_registered": 8,
            "total_panels": domains::all_panel_ids().len(),
            "enabled_panels": state.stencil.enabled_panels.len(),
            "endpoints": {
                "healthz": "/healthz",
                "readyz": "/readyz",
                "diagnostics": "/api/v4/health/diagnostics",
                "metrics": "/api/v4/health/metrics",
                "search": "/api/v4/console/search",
                "capabilities": "/api/v4/console/capabilities",
                "routes": "/api/v4/console/routes",
                "changelog": "/api/v4/console/changelog",
                "shortcuts": "/api/v4/console/shortcuts",
                "design_tokens": "/api/v4/console/design-tokens",
                "live_pulse": "/api/v4/live/pulse"
            },
            "security_headers": [
                "cache-control: no-store",
                "x-content-type-options: nosniff",
                "x-frame-options: SAMEORIGIN",
                "referrer-policy: strict-origin-when-cross-origin",
                "permissions-policy: camera=(), microphone=(), geolocation=()"
            ],
            "features": [
                "command-palette-actions-32",
                "saved-views",
                "column-picker",
                "secret-redacted-json-jsonl-export",
                "executive-brief-markdown",
                "notification-center-dedup",
                "diagnostics-console",
                "prometheus-metrics",
                "universal-search",
                "workspace-profile-backup-restore",
                "operator-scratchpad",
                "focus-presentation-mode",
                "font-scale-accessibility",
                "compact-density",
                "dark-light-theme",
                "multi-tab-broadcast-sync",
                "shift-handover-bundle",
                "timezone-kst-utc-toggle",
                "high-contrast-aaa",
                "on-call-war-room",
                "runbook-checklist",
                "storage-doctor",
                "clipboard-history-redacted",
                "keyboard-table-nav-jk",
                "two-stroke-domain-chords",
                "smart-relative-time",
                "offline-connection-guard",
                "sr-live-announcer",
                "recent-panels-mru",
                "scroll-progress-indicator",
                "shortcuts-catalog-api",
                "design-tokens-api"
            ]
        })),
    )
        .into_response()
}

async fn api_console_changelog() -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "service": "fdai-console-v4",
            "latest_wave": 8,
            "total_verified_upgrades": 880,
            "waves": [
                { "wave": 1, "items": 112, "focus": "Core UX, >=12px, solid hairlines, shortcuts, safe CSV, Permissions-Policy" },
                { "wave": 2, "items": 108, "focus": "Diagnostics console, API latency p50, secret-redacted JSON copy, density, pin bookmarks" },
                { "wave": 3, "items": 108, "focus": "Saved Views, column picker, safe DOM highlight, theme toggle, Prometheus /metrics" },
                { "wave": 4, "items": 108, "focus": "Universal search API, dedup Notification Center, font scale, JSONL & Executive Brief" },
                { "wave": 5, "items": 108, "focus": "Capabilities API, workspace backup/restore, Operator Scratchpad, Focus Mode, perf" },
                { "wave": 6, "items": 108, "focus": "Routes catalog API (66/66), BroadcastChannel multi-tab sync, Shift Handover, KST/UTC, AAA contrast" },
                { "wave": 7, "items": 108, "focus": "Changelog API, On-Call War Room bar, Runbook Checklist, Storage Doctor, Clipboard History, 66/66 Playwright E2E" },
                { "wave": 8, "items": 120, "focus": "Perfection & Elegance Suite: keyboard table nav (j/k), g+key domain chords, smart relative time, offline connection guard, SR live announcer, shortcuts & design-tokens APIs, 8-domain plain-Korean & accessibility polish" }
            ],
            "security_guarantees": [
                "zero_non_test_unwrap",
                "zero_inline_onclick",
                "zero_open_redirect_saved_views",
                "csv_formula_injection_defense",
                "secret_redacted_exports_and_clipboard",
                "zero_malformed_thead_tags"
            ]
        })),
    )
        .into_response()
}

async fn api_console_shortcuts() -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "service": "fdai-console-v4",
            "version": "v4-wave8",
            "global_shortcuts": [
                { "keys": "Ctrl+K", "action": "command_palette", "label": "명령 팔레트 열기 (32개 액션)" },
                { "keys": "Ctrl+Shift+N", "action": "notification_center", "label": "통합 알림 센터" },
                { "keys": "Ctrl+Shift+H", "action": "shift_handover", "label": "교대근무 핸드오버 패키지" },
                { "keys": "Ctrl+Shift+S", "action": "scratchpad", "label": "운영자 빠른 메모장" },
                { "keys": "Ctrl+Shift+F", "action": "focus_mode", "label": "집중 · 프레젠테이션 모드" },
                { "keys": "Ctrl+Shift+W", "action": "war_room", "label": "온콜 워룸 상단 바" },
                { "keys": "Ctrl+Shift+L", "action": "runbook_checklist", "label": "운영 체크리스트" },
                { "keys": "Ctrl+Shift+T", "action": "timezone_toggle", "label": "표시 시간대 전환 (KST/UTC)" }
            ],
            "table_navigation": [
                { "keys": "j", "action": "next_row", "label": "다음 테이블 행 포커스" },
                { "keys": "k", "action": "prev_row", "label": "이전 테이블 행 포커스" },
                { "keys": "Enter", "action": "open_row_detail", "label": "포커스된 행 상세 열기" },
                { "keys": "Escape", "action": "clear_row_focus", "label": "행 포커스 해제" }
            ],
            "domain_chords": [
                { "chord": "g o", "domain": "overview", "path": "/overview/dashboard" },
                { "chord": "g p", "domain": "operations", "path": "/operations/live" },
                { "chord": "g a", "domain": "agents", "path": "/agents" },
                { "chord": "g g", "domain": "governance", "path": "/governance/rules" },
                { "chord": "g e", "domain": "evidence", "path": "/evidence/audit" },
                { "chord": "g c", "domain": "chat", "path": "/chat" },
                { "chord": "g l", "domain": "labs", "path": "/labs" },
                { "chord": "g s", "domain": "settings", "path": "/settings/general" }
            ]
        })),
    )
        .into_response()
}

async fn api_console_design_tokens(State(state): State<AppState>) -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "service": "fdai-console-v4",
            "design_system": "calm-slate",
            "api_version": "v4-wave8",
            "min_font_size_px": 12,
            "themes": ["light", "dark", "system"],
            "contrast_modes": ["standard", "high"],
            "domains_registered": 8,
            "total_panels": domains::all_panel_ids().len(),
            "enabled_panels": state.stencil.enabled_panels.len(),
            "visual_invariants": {
                "zero_colored_left_or_top_accent_bars": true,
                "zero_dashed_borders": true,
                "transparent_agent_chat_replies": true,
                "neutral_user_chat_fill": true,
                "tabular_numeric_alignment": true,
                "reduced_motion_honored": true,
                "print_layout_optimized": true
            }
        })),
    )
        .into_response()
}

async fn api_console_routes(State(state): State<AppState>) -> Response {
    let mut routes: Vec<serde_json::Value> = Vec::new();
    for dom in state.stencil.filtered_domain_manifest() {
        let dom_id = dom.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(panels) = dom.get("panels").and_then(|v| v.as_array()) {
            for pv in panels {
                if let Some(pid) = pv.as_str() {
                    routes.push(json!({
                        "domain": dom_id,
                        "panel_id": pid,
                        "canonical_path": shell::canonical_panel_path(pid)
                    }));
                }
            }
        }
    }
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "service": "fdai-console-v4",
            "total_routes": routes.len(),
            "routes": routes,
            "migrated_redirects": [
                { "from": "/operations/provision", "to": "/settings/provision", "status": 308 },
                { "from": "/operations/onboarding", "to": "/settings/provision?view=onboarding", "status": 308 },
                { "from": "/operations/conversation-delivery", "to": "/settings/integrations?tab=delivery", "status": 308 },
                { "from": "/operations/automation-blueprints", "to": "/governance/automation-blueprints", "status": 308 },
                { "from": "/operations/scheduled-continuations", "to": "/operations/workflow-apps", "status": 308 }
            ]
        })),
    )
        .into_response()
}

async fn api_meta(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Response {
    Json(json!({
        "service": "fdai-console-v4",
        "engine": "pure-rust-axum",
        "python_free": true,
        "db_configured": state.db.is_configured(),
        "operator_url": state.operator_url,
        "easy_auth_bridge_enabled": state.trust_easy_auth,
        "easy_auth_assertion_key_configured": state.easy_auth_assertion_key.is_some(),
        "request_has_authorization": headers.contains_key(header::AUTHORIZATION),
        "request_has_client_principal": headers.contains_key("x-ms-client-principal"),
        "domains": state.stencil.filtered_domain_manifest(),
        "total_panels": domains::all_panel_ids().len(),
        "enabled_panels": state.stencil.enabled_panels.len(),
        "stencil": state.stencil.to_bootstrap_json()
    }))
    .into_response()
}

async fn sample_live_pulse(db: &DbHandle, tick: u64, prev_audit_seq: &mut i64, prev_watermark: &mut i64) -> serde_json::Value {
    let observed_epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "source": "postgres-direct",
            "tick": tick,
            "observed_epoch_ms": observed_epoch_ms,
            "reason": "db_unconfigured"
        });
    }
    let t0 = Instant::now();
    let (audit_agg, audit_last, res_agg, lin_last, inc_agg) = tokio::join!(
        db.query_single_readonly(
            "SELECT count(*), COALESCE(max(seq), 0), \
             count(*) FILTER (WHERE action_kind = 'hil.requested'), \
             count(*) FILTER (WHERE action_kind = 'hil.timeout') \
             FROM audit_log"
        ),
        db.query_single_readonly(
            "SELECT seq, actor, action_kind, \
             COALESCE(entry->>'resource_type', entry->>'target', ''), \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log ORDER BY seq DESC LIMIT 1"
        ),
        db.query_single_readonly(
            "SELECT count(*), count(*) FILTER (WHERE object_type = 'Resource') FROM ontology_resource"
        ),
        db.query_single_readonly(
            "SELECT watermark, subject_ref, mutation_kind, source_identity, \
             COALESCE(subject_type, ''), \
             EXTRACT(EPOCH FROM observed_at)::double precision, \
             to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM inventory_observation_journal ORDER BY watermark DESC LIMIT 20"
        ),
        db.query_single_readonly(
            "SELECT count(*) FILTER (WHERE projected_state NOT IN ('resolved', 'closed')), count(*) \
             FROM operator_incident_projection"
        ),
    );
    let db_latency_ms = t0.elapsed().as_millis() as u64;
    let Ok(aa) = audit_agg else {
        return json!({
            "measurement_status": "not-measured",
            "source": "postgres-direct",
            "tick": tick,
            "db_latency_ms": db_latency_ms,
            "observed_epoch_ms": observed_epoch_ms,
            "reason": "postgres_unreachable"
        });
    };
    let aar = aa.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let audit_total = cell_i64(aar, 0).unwrap_or(0);
    let audit_latest_seq = cell_i64(aar, 1).unwrap_or(0);
    let hil_pending = (cell_i64(aar, 2).unwrap_or(0) - cell_i64(aar, 3).unwrap_or(0)).max(0);

    let alr = audit_last
        .ok()
        .and_then(|r| r.rows.into_iter().next())
        .unwrap_or_default();
    let rr = res_agg
        .ok()
        .and_then(|r| r.rows.into_iter().next())
        .unwrap_or_default();
    let lin_rows = lin_last.ok().map(|r| r.rows).unwrap_or_default();
    let recent_journal_events: Vec<serde_json::Value> = lin_rows
        .iter()
        .rev()
        .filter_map(|row| {
            let wm = cell_i64(row, 0)?;
            let ep_ms = row
                .get(5)
                .and_then(|v| v.as_deref())
                .and_then(|s| s.trim().parse::<f64>().ok())
                .map(|s| (s * 1000.0).round() as i64)
                .unwrap_or_else(|| i64::try_from(observed_epoch_ms).unwrap_or(0));
            Some(json!({
                "watermark": wm,
                "subject_ref": cell_str(row, 1),
                "mutation_kind": cell_str(row, 2),
                "source_identity": cell_str(row, 3),
                "subject_type": cell_str(row, 4),
                "observed_epoch_ms": ep_ms,
                "observed_at": cell_str(row, 6)
            }))
        })
        .collect();
    let lr = lin_rows.into_iter().next().unwrap_or_default();
    let ir = inc_agg
        .ok()
        .and_then(|r| r.rows.into_iter().next())
        .unwrap_or_default();

    let journal_watermark = cell_i64(&lr, 0).unwrap_or(0);
    let delta_audit = if *prev_audit_seq > 0 {
        (audit_latest_seq - *prev_audit_seq).max(0)
    } else {
        0
    };
    let delta_watermark = if *prev_watermark > 0 {
        (journal_watermark - *prev_watermark).max(0)
    } else {
        0
    };
    *prev_audit_seq = audit_latest_seq;
    *prev_watermark = journal_watermark;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "tick": tick,
        "db_latency_ms": db_latency_ms,
        "observed_epoch_ms": observed_epoch_ms,
        "audit_total": audit_total,
        "audit_latest_seq": audit_latest_seq,
        "delta_audit": delta_audit,
        "latest_event": {
            "seq": cell_i64(&alr, 0).unwrap_or(audit_latest_seq),
            "actor": cell_str(&alr, 1),
            "action_kind": cell_str(&alr, 2),
            "target": cell_str(&alr, 3),
            "created_at": cell_str(&alr, 4)
        },
        "ontology_resources_total": cell_i64(&rr, 0).unwrap_or(0),
        "azure_resources_total": cell_i64(&rr, 1).unwrap_or(0),
        "journal_watermark": journal_watermark,
        "delta_watermark": delta_watermark,
        "latest_lineage": {
            "watermark": journal_watermark,
            "subject_ref": cell_str(&lr, 1),
            "mutation_kind": cell_str(&lr, 2),
            "source_identity": cell_str(&lr, 3),
            "subject_type": cell_str(&lr, 4),
            "observed_at": cell_str(&lr, 6)
        },
        "recent_journal_events": recent_journal_events,
        "open_incidents": cell_i64(&ir, 0).unwrap_or(0),
        "total_incidents": cell_i64(&ir, 1).unwrap_or(0),
        "hil_pending": hil_pending
    })
}

fn apply_pulse_deltas(
    cached: &serde_json::Value,
    tick: u64,
    prev_audit_seq: &mut i64,
    prev_watermark: &mut i64,
) -> serde_json::Value {
    let mut v = cached.clone();
    if let Some(obj) = v.as_object_mut() {
        obj.insert("tick".to_string(), json!(tick));
        let cur_seq = obj
            .get("audit_latest_seq")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let cur_wm = obj
            .get("journal_watermark")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let da = if *prev_audit_seq > 0 {
            (cur_seq - *prev_audit_seq).max(0)
        } else {
            0
        };
        let dw = if *prev_watermark > 0 {
            (cur_wm - *prev_watermark).max(0)
        } else {
            0
        };
        *prev_audit_seq = cur_seq;
        *prev_watermark = cur_wm;
        obj.insert("delta_audit".to_string(), json!(da));
        obj.insert("delta_watermark".to_string(), json!(dw));
    }
    v
}

async fn fetch_shared_live_pulse_snapshot(db: &DbHandle, tick: u64) -> Arc<serde_json::Value> {
    if let Some((ts, cached)) = pulse_cache().read().await.as_ref() {
        if ts.elapsed() < PULSE_CACHE_TTL {
            perf_http::record_cache_hit();
            return Arc::clone(cached);
        }
    }
    let _singleflight = pulse_refresh_lock().lock().await;
    if let Some((ts, cached)) = pulse_cache().read().await.as_ref() {
        if ts.elapsed() < PULSE_CACHE_TTL {
            perf_http::record_cache_hit();
            return Arc::clone(cached);
        }
    }
    perf_http::record_cache_miss();
    let mut seq = 0_i64;
    let mut wm = 0_i64;
    let fresh = sample_live_pulse(db, tick, &mut seq, &mut wm).await;
    let shared = Arc::new(fresh);
    *pulse_cache().write().await = Some((Instant::now(), Arc::clone(&shared)));
    record_live_pulse_history(shared.as_ref()).await;
    shared
}

async fn sample_live_pulse_cached(
    db: &DbHandle,
    tick: u64,
    prev_audit_seq: &mut i64,
    prev_watermark: &mut i64,
) -> serde_json::Value {
    let shared: Arc<serde_json::Value> = fetch_shared_live_pulse_snapshot(db, tick).await;
    apply_pulse_deltas(shared.as_ref(), tick, prev_audit_seq, prev_watermark)
}

async fn api_live_pulse_stream(State(state): State<AppState>) -> Response {
    let Ok(permit) = global_pulse_semaphore().try_acquire() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "global_live_pulse_capacity_reached" })),
        )
            .into_response();
    };
    let lease = SseLeaseDropGuard::acquire(Arc::clone(&state.active_sse));
    let db = state.db.clone();
    let sse_stream = stream::unfold(
        (db, lease, permit, 0_u64, 0_i64, 0_i64),
        |(db, lease, permit, mut tick, mut prev_seq, mut prev_wm)| async move {
            if tick >= MAX_PULSE_TICKS {
                return None;
            }
            if tick > 0 {
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
            tick = tick.saturating_add(1);
            let payload = sample_live_pulse_cached(&db, tick, &mut prev_seq, &mut prev_wm).await;
            let ev = Event::default().event("pulse").data(payload.to_string());
            Some((Ok::<Event, Infallible>(ev), (db, lease, permit, tick, prev_seq, prev_wm)))
        },
    );
    (
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Sse::new(sse_stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        AppState::from_repo_root(root, "http://127.0.0.1:8010".to_string())
    }

    #[tokio::test]
    async fn healthz_and_all_domain_pages_return_200() {
        let app = build_router(test_state());
        for path in [
            "/healthz",
            "/api/v4/meta",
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
    fn all_66_panels_are_registered_without_duplicates() {
        let ids = domains::all_panel_ids();
        assert_eq!(ids.len(), 66);
        let uniq: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(uniq.len(), 66);
    }

    #[tokio::test]
    async fn health_diagnostics_endpoint_exposes_runtime_snapshot_with_security_headers()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());
        let req = Request::builder()
            .uri("/api/v4/health/diagnostics")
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
        assert_eq!(val["total_panels"], 66);
        assert_eq!(val["metrics_endpoint"], "/api/v4/health/metrics");
        Ok(())
    }

    #[tokio::test]
    async fn health_metrics_endpoint_emits_prometheus_text_format()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());
        let req = Request::builder()
            .uri("/api/v4/health/metrics")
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
        assert!(text.contains("fdai_console_panels_total 66"));
        Ok(())
    }

    #[tokio::test]
    async fn console_search_endpoint_matches_panels_and_enforces_bounds()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());
        let req = Request::builder()
            .uri("/api/v4/console/search?q=provision&limit=5")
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
        assert!(items.iter().any(|it| it["id"] == "settings-provision" && it["path"] == "/settings/provision"));
        Ok(())
    }

    #[tokio::test]
    async fn console_capabilities_endpoint_describes_runtime_and_security_contract()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());
        let req = Request::builder()
            .uri("/api/v4/console/capabilities")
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
        assert_eq!(val["service"], "fdai-console-v4");
        assert_eq!(val["python_free"], true);
        assert_eq!(val["domains_registered"], 8);
        assert_eq!(val["total_panels"], 66);
        assert_eq!(val["endpoints"]["metrics"], "/api/v4/health/metrics");
        assert_eq!(val["endpoints"]["routes"], "/api/v4/console/routes");
        Ok(())
    }

    #[tokio::test]
    async fn console_routes_endpoint_lists_all_66_canonical_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());
        let req = Request::builder()
            .uri("/api/v4/console/routes")
            .body(Body::empty())?;
        let resp = app.oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await?.to_bytes();
        let val: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(val["total_routes"], 66);
        let arr = val["routes"].as_array().ok_or("missing routes array")?;
        assert_eq!(arr.len(), 66);
        assert!(arr.iter().any(|r| r["panel_id"] == "settings-provision" && r["canonical_path"] == "/settings/provision"));
        Ok(())
    }

    #[tokio::test]
    async fn console_changelog_endpoint_reports_platform_waves_and_guards()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());
        let req = Request::builder()
            .uri("/api/v4/console/changelog")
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
            assert!(!path.contains('#'), "canonical path must not contain #: {path}");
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
            ("/architecture?scope=rg-fdai-dev-wus3&node=abc", "/governance/architecture?scope=rg-fdai-dev-wus3&node=abc"),
            ("/dashboard", "/overview/dashboard"),
            ("/rules?framework=mcsb", "/governance/rules?framework=mcsb"),
            ("/audit", "/evidence/audit"),
            ("/settings-general", "/settings/general"),
            ("/operations/provision", "/settings/provision"),
            ("/operations/onboarding", "/settings/provision?view=onboarding"),
            ("/operations/conversation-delivery", "/settings/integrations?tab=delivery"),
            ("/operations/automation-blueprints", "/governance/automation-blueprints"),
            ("/operations/scheduled-continuations", "/operations/workflow-apps"),
        ] {
            let req_res = Request::builder().uri(legacy).body(Body::empty());
            assert!(req_res.is_ok(), "failed request build for {legacy}");
            if let Ok(req) = req_res {
                let Ok(resp) = app.clone().oneshot(req).await;
                assert_eq!(resp.status(), StatusCode::PERMANENT_REDIRECT, "expected 308 on {legacy}");
                let loc = resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()).unwrap_or("");
                assert_eq!(loc, expected, "unexpected redirect target for {legacy}");
            }
        }
    }

    #[tokio::test]
    async fn stencil_policy_enforces_fail_closed_routes_apis_redirects_and_html_injection()
    -> Result<(), Box<dyn std::error::Error>> {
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

        // Enabled panel returns 200 and injects window.__FDAI_V4_STENCIL__
        let req = Request::builder().uri("/overview/dashboard").body(Body::empty())?;
        let resp = app.clone().oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let html = String::from_utf8(resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(html.contains("window.__FDAI_V4_STENCIL__="));
        assert!(html.contains("\"stencilId\":\"lite-custom\""));

        // Disabled panel page fails closed with 404 + x-fdai-stencil-blocked header
        for blocked in ["/operations/hil-queue", "/labs/aks-commerce", "/chat", "/gpu"] {
            let req = Request::builder().uri(blocked).body(Body::empty())?;
            let resp = app.clone().oneshot(req).await?;
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "expected 404 on {blocked}");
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
            ops_resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()),
            Some("/operations/incidents")
        );

        // Disabled panel API fails closed with 403 JSON
        let api_req = Request::builder().uri("/api/v4/operations/hil-queue").body(Body::empty())?;
        let api_resp = app.clone().oneshot(api_req).await?;
        assert_eq!(api_resp.status(), StatusCode::FORBIDDEN);
        let api_body = String::from_utf8(api_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(api_body.contains("stencil_panel_disabled"));

        // /api/v4/meta reflects filtered enabled_panels count
        let meta_req = Request::builder().uri("/api/v4/meta").body(Body::empty())?;
        let meta_resp = app.clone().oneshot(meta_req).await?;
        assert_eq!(meta_resp.status(), StatusCode::OK);
        let meta: serde_json::Value =
            serde_json::from_slice(&meta_resp.into_body().collect().await?.to_bytes())?;
        assert_eq!(meta["enabled_panels"], 4);
        assert_eq!(meta["stencil"]["active"], true);
        Ok(())
    }

    #[tokio::test]
    async fn topbar_live_pulse_uses_heartbeat_graph_and_seconds_ago_tooltip()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());

        let css_resp = app
            .clone()
            .oneshot(Request::builder().uri("/assets/fdai-console-shared.css").body(Body::empty())?)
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
            .oneshot(Request::builder().uri("/assets/fdai-console-live.js").body(Body::empty())?)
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
            .oneshot(Request::builder().uri("/assets/fdai-chat-engine.js").body(Body::empty())?)
            .await?;
        assert_eq!(chat_resp.status(), StatusCode::OK);
        let chat_js = String::from_utf8(chat_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(chat_js.contains("recordSseSignal"));

        let shell_resp = app
            .clone()
            .oneshot(Request::builder().uri("/assets/fdai-console-shell.js").body(Body::empty())?)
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
    async fn shared_deeplink_and_advisor_filter_contracts_preserve_queries()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());

        let shell_resp = app
            .clone()
            .oneshot(Request::builder().uri("/assets/fdai-console-shell.js").body(Body::empty())?)
            .await?;
        assert_eq!(shell_resp.status(), StatusCode::OK);
        let shell_js = String::from_utf8(shell_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(shell_js.contains("const resolvedCurrent = panelFromLocation();"));
        assert!(shell_js.contains("const shouldResetSamePanelQuery = !replace && samePanel && Boolean(location.search);"));
        assert!(shell_js.contains("const preserveSearch = Boolean(replace) && Boolean(location.search);"));
        assert!(shell_js.contains("if (urlStateReset) {"));

        let adv_resp = app
            .clone()
            .oneshot(Request::builder().uri("/assets/fdai-advisor-inline.js").body(Body::empty())?)
            .await?;
        assert_eq!(adv_resp.status(), StatusCode::OK);
        let adv_js = String::from_utf8(adv_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(adv_js.contains("hasAdvisorDeepLinkParams"));
        assert!(adv_js.contains("fdaiActivateGovernanceRulesRail"));
        assert!(adv_js.contains("advisor_view"));
        assert!(adv_js.contains("advSharedOpenInRulesBtn"));
        assert!(adv_js.contains("if (!recs || host.hidden) return;"));
        assert!(adv_js.contains(r#"st.pillar = pillar || "all";"#));
        assert!(adv_js.contains(r#"window.addEventListener("fdai:urlstatechange""#));
        assert!(adv_js.contains("closeDrawer: closeAdvisorDrawer"));
        assert!(adv_js.contains(r#"value="operational_excellence" ${preCat === "operational_excellence" ? "selected" : ""}"#));
        assert!(adv_js.contains(r#"value="performance" ${preCat === "performance" ? "selected" : ""}"#));

        let gov_resp = app
            .clone()
            .oneshot(Request::builder().uri("/governance/rules").body(Body::empty())?)
            .await?;
        assert_eq!(gov_resp.status(), StatusCode::OK);
        let gov_html = String::from_utf8(gov_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(gov_html.contains("adv_pillar: null"));
        assert!(gov_html.contains("advisor_view: null"));

        let live_resp = app
            .clone()
            .oneshot(Request::builder().uri("/assets/fdai-console-live.js").body(Body::empty())?)
            .await?;
        assert_eq!(live_resp.status(), StatusCode::OK);
        let live_js = String::from_utf8(live_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(!live_js.contains(r#"href: "/advisor/overview""#));
        assert!(live_js.contains(r#"href: "/governance/rules?framework=adv-waf""#));

        assert!(shell_js.contains("window.fdaiCodeHighlight"));
        assert!(shell_js.contains("window.fdaiOpenChatWithPrompt"));
        assert!(adv_js.contains("adv-drawer-title-block"));
        assert!(adv_js.contains("adv-inline-confirm"));
        assert!(adv_js.contains("사전 검증 · Fix PR 초안"));
        assert!(adv_js.contains("window.fdaiCodeHighlight"));

        let cmp_resp = app
            .clone()
            .oneshot(Request::builder().uri("/components").body(Body::empty())?)
            .await?;
        assert_eq!(cmp_resp.status(), StatusCode::OK);
        let css_resp = app
            .clone()
            .oneshot(Request::builder().uri("/assets/fdai-console-shared.css").body(Body::empty())?)
            .await?;
        assert_eq!(css_resp.status(), StatusCode::OK);
        let shared_css = String::from_utf8(css_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(shared_css.contains(".cs-badge.tone-neutral {"));
        assert!(shared_css.contains(".cs-inline-code {"));
        assert!(shared_css.contains("--cs-code-inline-bg:"));
        assert!(shared_css.contains("--cs-code-inline-border:"));
        assert!(shared_css.contains("--cs-code-inline-fg:"));
        assert!(shared_css.contains(".chat-inline-code,"));
        assert!(shared_css.contains(".inline-code,"));
        assert!(shared_css.contains(r#"[data-float-inspector="panel"] .cell-mono"#));
        assert!(shared_css.contains(".insp-card > details.cs-disclosure {"));

        assert!(shell_js.contains("window.fdaiRenderInlineCodeText = fdaiRenderInlineCodeText;"));
        assert!(shell_js.contains("const head = String(text || \"\").trimStart().slice(0, 4000);"));
        assert!(shell_js.contains("#\\s*METADATA\\b"));

        let cmp_html = String::from_utf8(cmp_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(cmp_html.contains("공용 코드 블록 · 구문 하이라이트"));
        assert!(cmp_html.contains("드로어 2단 풀폭 헤더"));
        assert!(cmp_html.contains("플로팅 인스펙터 무오버플로우 · 인라인 코드 · 중립 배지 규격"));
        Ok(())
    }

    #[tokio::test]
    async fn console_i18n_asset_is_served_and_injected_across_all_domain_pages()
    -> Result<(), Box<dyn std::error::Error>> {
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
            .oneshot(Request::builder().uri("/assets/fdai-console-i18n.js").body(Body::empty())?)
            .await?;
        assert_eq!(i18n_resp.status(), StatusCode::OK);
        let i18n_js =
            String::from_utf8(i18n_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(i18n_js.contains("window.fdaiV4I18n"));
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
    async fn easy_auth_bridge_promotes_aad_token_only_when_trusted_and_preserves_explicit_auth()
    -> Result<(), Box<dyn std::error::Error>> {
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
        assert!(body5.starts_with("Bearer eyJ"), "expected signed HS256 JWT, got: {body5}");
        assert_eq!(body5.split('.').count(), 3);
        Ok(())
    }

    #[tokio::test]
    async fn api_console_shortcuts_and_design_tokens_contract() -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());

        let sc_resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/v4/console/shortcuts").body(Body::empty())?)
            .await?;
        assert_eq!(sc_resp.status(), StatusCode::OK);
        assert_eq!(
            sc_resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        let sc_val: serde_json::Value =
            serde_json::from_slice(&sc_resp.into_body().collect().await?.to_bytes())?;
        assert_eq!(sc_val["version"], "v4-wave8");
        assert_eq!(sc_val["domain_chords"].as_array().map(|a| a.len()), Some(8));
        assert_eq!(sc_val["table_navigation"].as_array().map(|a| a.len()), Some(4));

        let dt_resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/v4/console/design-tokens").body(Body::empty())?)
            .await?;
        assert_eq!(dt_resp.status(), StatusCode::OK);
        let dt_val: serde_json::Value =
            serde_json::from_slice(&dt_resp.into_body().collect().await?.to_bytes())?;
        assert_eq!(dt_val["design_system"], "calm-slate");
        assert_eq!(dt_val["api_version"], "v4-wave8");
        assert_eq!(dt_val["min_font_size_px"], 12);
        assert_eq!(dt_val["visual_invariants"]["zero_colored_left_or_top_accent_bars"], true);
        assert_eq!(dt_val["visual_invariants"]["zero_dashed_borders"], true);

        let cap_resp = app
            .oneshot(Request::builder().uri("/api/v4/console/capabilities").body(Body::empty())?)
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
        Ok(())
    }

    #[tokio::test]
    async fn static_assets_serve_precompressed_gzip_etag_304_and_immutable_cache()
    -> Result<(), Box<dyn std::error::Error>> {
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
    async fn html_pages_compress_with_gzip_preserve_no_store_and_conditionally_load_scripts()
    -> Result<(), Box<dyn std::error::Error>> {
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
                    .uri("/api/v4/live/pulse")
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
    async fn health_metrics_exports_gzip_304_and_cache_telemetry_and_global_body_limit_enforces_413()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(test_state());

        let metrics_resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/v4/health/metrics").body(Body::empty())?)
            .await?;
        assert_eq!(metrics_resp.status(), StatusCode::OK);
        let body = String::from_utf8(metrics_resp.into_body().collect().await?.to_bytes().to_vec())?;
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
                    .uri("/api/v4/chat/ui-action")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(oversized))?,
            )
            .await?;
        assert_eq!(limit_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }
}
