// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Axum library root for FDAI Console v1 (`fdai-console-v1`).

#![recursion_limit = "256"]

/// Keeps every line that the Console prints to stderr in its operation log.
macro_rules! eprintln {
    ($($arg:tt)*) => { fdai_http_runtime::log_line!($($arg)*) };
}

pub mod access_gate;
mod account_profile;
pub mod assets;
pub mod code_security_context;
pub mod code_security_snapshot;
pub mod code_security_source;
pub mod db;
mod directory_search;
mod db_size_history;
mod running_jobs;
mod shared_reads;
pub mod shared_work;
pub mod domain_inline_assets;
pub mod domains;
mod error_page;
pub mod governance_security_policy;
pub mod i18n;
pub mod icon_catalog;
mod licensing_notice;
pub mod lineage_graph_layout;
pub mod mutation_auth;
pub mod pdf_engine;
mod people_names;
mod operations_report;
pub mod perf_http;
pub mod repos;
pub mod request_guard;
pub mod resource_index;
pub mod serve;
pub mod shell;
pub mod stencil;
mod teams_tab;
pub mod template_loader;
pub mod upstream;

use axum::{
    body::{to_bytes, Body},
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderName, HeaderValue, Method, Request, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Redirect, Response,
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
const MAX_HTML_GZIP_CACHE_ENTRIES: usize = 128;
const MAX_PULSE_BROADCAST_SCOPES: usize = 8;
const GLOBAL_MAX_REQUEST_BODY_BYTES: usize = 2 * 1024 * 1024;
static GLOBAL_PULSE_SEM: OnceLock<Semaphore> = OnceLock::new();
static GZIP_CPU_SEM: OnceLock<Semaphore> = OnceLock::new();
static HTML_GZIP_CACHE: OnceLock<
    std::sync::RwLock<std::collections::HashMap<(u64, usize), hyper::body::Bytes>>,
> = OnceLock::new();
static PULSE_BROADCAST_HUB: OnceLock<
    std::sync::Mutex<
        std::collections::HashMap<u64, tokio::sync::broadcast::Sender<Arc<serde_json::Value>>>,
    >,
> = OnceLock::new();
static PULSE_CACHE: OnceLock<perf_http::SingleflightTtlCache<u64, Arc<serde_json::Value>>> =
    OnceLock::new();
static LIVE_PULSE_HISTORY: OnceLock<
    tokio::sync::RwLock<std::collections::VecDeque<serde_json::Value>>,
> = OnceLock::new();

fn global_pulse_semaphore() -> &'static Semaphore {
    GLOBAL_PULSE_SEM.get_or_init(|| Semaphore::new(MAX_GLOBAL_PULSE_STREAMS))
}

fn pulse_cache() -> &'static perf_http::SingleflightTtlCache<u64, Arc<serde_json::Value>> {
    PULSE_CACHE.get_or_init(|| {
        perf_http::SingleflightTtlCache::new(PULSE_CACHE_TTL, MAX_PULSE_BROADCAST_SCOPES)
    })
}

fn live_pulse_history(
) -> &'static tokio::sync::RwLock<std::collections::VecDeque<serde_json::Value>> {
    LIVE_PULSE_HISTORY
        .get_or_init(|| tokio::sync::RwLock::new(std::collections::VecDeque::with_capacity(128)))
}

async fn record_live_pulse_history(payload: &serde_json::Value) {
    if payload
        .get("measurement_status")
        .and_then(serde_json::Value::as_str)
        != Some("measured")
    {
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
        "inventory_version": payload.get("inventory_version").cloned().unwrap_or(serde_json::Value::Null),
        "states_checked_epoch_ms": payload.get("states_checked_epoch_ms").cloned().unwrap_or(serde_json::Value::Null),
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
pub async fn recent_live_pulse_samples(
    since_epoch_ms: i64,
    max_items: usize,
) -> Vec<serde_json::Value> {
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

pub use fdai_contracts::sse_guard::{MAX_CONCURRENT_SSE_LEASES, SseLeaseDropGuard};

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
        "<script>window.__FDAI_V1_STENCIL__={safe_json};</script>\n"
    ))
}

/// Reads a Console v1 environment variable.
#[must_use]
pub fn env_var_console(v1_key: &str) -> Option<String> {
    std::env::var(v1_key).ok()
}

fn trust_easy_auth_from_env() -> bool {
    matches!(
        env_var_console("FDAI_CONSOLE_V1_TRUST_EASY_AUTH")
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
        let brand_dir = repo_root.join("console_rs/assets/brand");
        let agent_icons_dir = repo_root.join("console_rs/assets/agent-icons");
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
        let brand_dir = repo_root.join("console_rs/assets/brand");
        let agent_icons_dir = repo_root.join("console_rs/assets/agent-icons");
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
    let in_teams = teams_tab::opens_in_teams(req.uri().path());
    let mut resp = next.run(req).await;
    // This header cannot name a site. The page policy of the same answer names the Teams addresses.
    let named = in_teams && resp.headers().contains_key(header::CONTENT_SECURITY_POLICY);
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if named {
        headers.remove(header::X_FRAME_OPTIONS);
    } else {
        headers.insert(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("SAMEORIGIN"),
        );
    }
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    resp
}

/// Origins besides the console itself whose pages may call the console API.
fn allowed_browser_origins() -> Vec<String> {
    let mut allowed: Vec<String> = [
        "http://127.0.0.1:5290",
        "http://localhost:5290",
        "http://127.0.0.1:5273",
        "http://localhost:5273",
        "http://127.0.0.1:8010",
    ]
    .map(String::from)
    .to_vec();
    if let Some(extra) = env_var_console("FDAI_CONSOLE_V1_CORS_ORIGINS") {
        allowed.extend(
            extra
                .split(',')
                .map(str::trim)
                .filter(|o| !o.is_empty() && *o != "*")
                .map(String::from),
        );
    }
    allowed
}

fn build_cors_layer(origins: &[String]) -> CorsLayer {
    let allowed: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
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
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, header::ACCEPT])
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
                    if let Some(alert) = alert_link_id(req.uri().query()) {
                        let landing = shell::canonical_panel_path(state.stencil.alert_fallback_panel());
                        return Redirect::temporary(&format!("{landing}?alert={alert}")).into_response();
                    }
                    return stencil_blocked_response(
                        StatusCode::NOT_FOUND,
                        &panel_id,
                        state.stencil.stencil_id.as_deref(),
                        accepts_json,
                    );
                }
            }
            stencil::RouteStencilTarget::SharedApi { panel_ids } => {
                if !panel_ids.iter().any(|id| state.stencil.is_panel_enabled(id)) {
                    return stencil_blocked_response(
                        StatusCode::FORBIDDEN,
                        panel_ids[0],
                        state.stencil.stencil_id.as_deref(),
                        true,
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
    let content_type_str = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !perf_http::is_compressible_content_type(content_type_str) {
        return resp;
    }
    let is_html = content_type_str
        .split(';')
        .next()
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("text/html"));

    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, 16 * 1024 * 1024).await else {
        return Response::from_parts(parts, Body::empty());
    };
    if bytes.len() < perf_http::MIN_GZIP_COMPRESS_BYTES {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let raw_len = bytes.len();
    let html_cache_key = is_html.then(|| (perf_http::fnv1a_64(&bytes), raw_len));
    if let Some(key) = html_cache_key {
        let cache = HTML_GZIP_CACHE.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
        if let Ok(guard) = cache.read() {
            if let Some(cached_gz) = guard.get(&key) {
                perf_http::record_cache_hit();
                perf_http::record_gzip_saved(raw_len, cached_gz.len());
                parts.headers.remove(header::CONTENT_LENGTH);
                parts
                    .headers
                    .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
                parts
                    .headers
                    .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
                return Response::from_parts(parts, Body::from(cached_gz.clone()));
            }
        }
    }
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
            let gz_bytes = hyper::body::Bytes::from(gz);
            if let Some(key) = html_cache_key {
                let cache = HTML_GZIP_CACHE
                    .get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
                if let Ok(mut guard) = cache.write() {
                    if guard.len() >= MAX_HTML_GZIP_CACHE_ENTRIES && !guard.contains_key(&key) {
                        guard.clear();
                    }
                    guard.insert(key, gz_bytes.clone());
                }
            }
            perf_http::record_gzip_saved(raw_len, gz_bytes.len());
            parts.headers.remove(header::CONTENT_LENGTH);
            parts
                .headers
                .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            parts
                .headers
                .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
            return Response::from_parts(parts, Body::from(gz_bytes));
        }
    }
    Response::from_parts(parts, Body::from(bytes))
}

/// Returns the alert id of an alert deep link (`?alert=<id>`), accepting only the characters the
/// alert dispatcher emits.
fn alert_link_id(query: Option<&str>) -> Option<&str> {
    query?
        .split('&')
        .find_map(|pair| pair.strip_prefix("alert="))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

fn stencil_blocked_response(
    status: StatusCode,
    blocked_id: &str,
    stencil_id: Option<&str>,
    as_json: bool,
) -> Response {
    let hdr_val =
        HeaderValue::from_str(blocked_id).unwrap_or_else(|_| HeaderValue::from_static("disabled"));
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
        let mut resp = error_page::response(status, error_page::ErrorPage::MenuOff);
        resp.headers_mut()
            .insert(HeaderName::from_static("x-fdai-stencil-blocked"), hdr_val);
        resp
    }
}

/// Opt-in middleware for Azure Container Apps / App Service Built-in Authentication (Easy Auth).
/// Only active when `FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1` (default false = fail-closed).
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
    let write_origins = Arc::new(allowed_browser_origins());
    let cors = build_cors_layer(&write_origins);
    let gate_state = state.clone();
    let access_state = state.clone();
    let changed_db = state.db.clone();
    let auth_state = state.clone();

    let canonical_routes = Router::new()
        .merge(teams_tab::router())
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/v1/meta", get(api_meta))
        .route("/api/v1/health/diagnostics", get(api_health_diagnostics))
        .route("/api/v1/health/metrics", get(api_health_metrics))
        .route("/api/v1/console/search", get(api_console_search))
        .route(
            "/api/v1/console/autocomplete",
            get(api_console_autocomplete),
        )
        .route(
            "/api/v1/console/autocomplete-index",
            get(api_console_autocomplete_index),
        )
        .route(
            "/api/v1/console/capabilities",
            get(api_console_capabilities),
        )
        .route("/api/v1/console/routes", get(api_console_routes))
        .route(
            "/api/v1/console/licensing/notice",
            get(licensing_notice::api_notice),
        )
        .route("/api/v1/console/changelog", get(api_console_changelog))
        .route("/api/v1/console/shortcuts", get(api_console_shortcuts))
        .route(
            "/api/v1/console/design-tokens",
            get(api_console_design_tokens),
        )
        .route("/api/v1/live/pulse", get(api_live_pulse_stream))
        // Legacy mockup path redirects so zero links ever 404
        .route(
            "/mockup-overview.html",
            get(|| async { Redirect::temporary("/overview") }),
        )
        .route(
            "/mockup-operations.html",
            get(|| async { Redirect::temporary("/operations") }),
        )
        .route(
            "/mockup-agents.html",
            get(|| async { Redirect::temporary("/agents") }),
        )
        .route(
            "/mockup-governance.html",
            get(|| async { Redirect::temporary("/governance") }),
        )
        .route(
            "/mockup-evidence.html",
            get(|| async { Redirect::temporary("/evidence") }),
        )
        .route(
            "/mockup-settings-labs.html",
            get(|| async { Redirect::temporary("/settings") }),
        )
        .route(
            "/mockup-chat.html",
            get(|| async { Redirect::temporary("/chat") }),
        )
        .route(
            "/overview-components.html",
            get(|| async { Redirect::temporary("/components") }),
        )
        .merge(access_gate::router())
        .merge(assets::router())
        .merge(domains::router())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            people_names::add_people_names,
        ))
        .with_state(state);

    let legacy_api_dispatch = canonical_routes.clone();
    canonical_routes
        .fallback(move |mut req: Request<Body>| {
            let svc = legacy_api_dispatch.clone();
            async move {
                let path = req.uri().path();
                if path == "/api/v4" || path.starts_with("/api/v4/") {
                    let rest = &path["/api/v4".len()..];
                    let rewritten = match req.uri().query() {
                        Some(q) => format!("/api/v1{rest}?{q}"),
                        None => format!("/api/v1{rest}"),
                    };
                    if let Ok(pq) = rewritten.parse::<axum::http::uri::PathAndQuery>() {
                        let mut parts = req.uri().clone().into_parts();
                        parts.path_and_query = Some(pq);
                        if let Ok(new_uri) = axum::http::Uri::from_parts(parts) {
                            *req.uri_mut() = new_uri;
                            return tower::ServiceExt::oneshot(svc, req)
                                .await
                                .unwrap_or_else(|e| match e {});
                        }
                    }
                }
                StatusCode::NOT_FOUND.into_response()
            }
        })
        .layer(middleware::from_fn_with_state(
            changed_db,
            |State(db): State<DbHandle>, request: axum::extract::Request, next: middleware::Next| async move {
                let may_change = !request.method().is_safe();
                let response = next.run(request).await;
                if may_change {
                    db.forget_shared_reads();
                }
                response
            },
        ))
        .layer(middleware::from_fn_with_state(
            access_state,
            access_gate::enforce_console_access_gate,
        ))
        .layer(middleware::from_fn_with_state(
            auth_state,
            bridge_easy_auth_bearer,
        ))
        .layer(middleware::from_fn_with_state(
            gate_state,
            enforce_stencil_menu_gate,
        ))
        .layer(middleware::from_fn(error_page::fill_empty_errors))
        .layer(middleware::from_fn(request_guard::apply_page_script_policy))
        .layer(middleware::from_fn(compress_gzip_response))
        .layer(DefaultBodyLimit::max(GLOBAL_MAX_REQUEST_BODY_BYTES))
        .layer(middleware::from_fn_with_state(
            write_origins,
            request_guard::refuse_cross_site_writes,
        ))
        .layer(middleware::from_fn(apply_security_headers))
        .layer(cors)
        .layer(middleware::from_fn(fdai_http_runtime::service_log::log_requests))
}

async fn healthz() -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "service": "fdai-console-v1",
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
            "service": "fdai-console-v1",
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

/// How long this process runs.
pub(crate) fn console_uptime_secs() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    now.saturating_sub(console_started_epoch_secs())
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
            "service": "fdai-console-v1",
            "engine": "pure-rust-axum",
            "uptime_seconds": now_s.saturating_sub(started_s),
            "domains_registered": 8,
            "total_panels": domains::all_panel_ids().len(),
            "enabled_panels": state.stencil.enabled_panels.len(),
            "active_sse_leases": state.active_sse.load(Ordering::SeqCst),
            "db_configured": db_snap.configured,
            "db_reachable": db_snap.reachable,
            "metrics_endpoint": "/api/v1/health/metrics",
            "search_endpoint": "/api/v1/console/search",
            "capabilities_endpoint": "/api/v1/console/capabilities",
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
            "settings_writes_allowed": env_var_console("FDAI_CONSOLE_V1_ALLOW_DB_WRITES")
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
        "# HELP fdai_console_uptime_seconds Console v1 process uptime in seconds.\n\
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
            (
                header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            ),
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

#[derive(serde::Deserialize, Default)]
struct ConsoleAutocompleteQuery {
    q: Option<String>,
    search: Option<String>,
    subscription: Option<String>,
    limit: Option<usize>,
}

async fn api_console_autocomplete(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ConsoleAutocompleteQuery>,
) -> Response {
    let raw_q = query.q.or(query.search).unwrap_or_default();
    let trimmed: String = raw_q.trim().chars().take(128).collect();
    let sub = query.subscription.as_deref().unwrap_or("all");
    let limit = query.limit.unwrap_or(12).clamp(1, 30);
    let mut outcome = resource_index::search_fast(&state.db, &trimmed, sub, limit).await;
    if outcome.items.is_empty() {
        outcome.items = resource_index::rights_of_id(&state.db, &trimmed, limit).await;
    }
    if !outcome.measured {
        return (
            StatusCode::OK,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
            ],
            Json(json!({
                "measurement_state": "not-measured",
                "query": trimmed,
                "count": 0,
                "items": [],
                "total_indexed": 0,
                "truncated": false
            })),
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
            (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
        ],
        Json(json!({
            "measurement_state": "measured",
            "query": trimmed,
            "count": outcome.items.len(),
            "limit": limit,
            "total_indexed": outcome.total_indexed,
            "truncated": outcome.truncated,
            "cache_hit": outcome.cache_hit,
            "items": outcome.items
        })),
    )
        .into_response()
}

async fn api_console_autocomplete_index(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<ConsoleAutocompleteQuery>,
) -> Response {
    let sub = query.subscription.as_deref().unwrap_or("all");
    let limit = query
        .limit
        .unwrap_or(resource_index::MAX_CLIENT_INDEX_ENTRIES)
        .clamp(1, resource_index::MAX_CLIENT_INDEX_ENTRIES);
    let outcome = resource_index::export_client_index(&state.db, sub, limit).await;
    if !outcome.measured {
        return (
            StatusCode::OK,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
            ],
            Json(json!({
                "measurement_state": "not-measured",
                "count": 0,
                "total_indexed": 0,
                "truncated": false,
                "items": []
            })),
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "private, max-age=15"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
            (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
        ],
        Json(json!({
            "measurement_state": "measured",
            "count": outcome.items.len(),
            "total_indexed": outcome.total_indexed,
            "truncated": outcome.truncated,
            "cache_hit": outcome.cache_hit,
            "items": outcome.items
        })),
    )
        .into_response()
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

    if matches.len() < limit && trimmed.chars().count() >= 2 && state.db.is_configured() {
        let rem = limit.saturating_sub(matches.len()).clamp(1, 10);
        let mut fast = resource_index::search_fast(&state.db, &trimmed, "all", rem).await;
        if fast.items.is_empty() {
            fast.items = resource_index::rights_of_id(&state.db, &trimmed, rem).await;
        }
        for r in fast.items.iter().take(rem) {
            let rid = r
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let name = r
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(rid);
            let rg = r
                .get("rg")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let cat = r
                .get("category")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("other");
            let loc = r
                .get("location")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            matches.push(json!({
                "kind": "resource",
                "id": rid,
                "name": name,
                "rg": rg,
                "category": cat,
                "location": loc,
                "domain": "overview",
                "path": "/overview/resources",
            }));
        }
    }

    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
            (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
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

async fn api_console_capabilities(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
) -> Response {
    let explicit_lang = raw_query.as_deref().and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == "lang" || k == "locale").then_some(v)
        })
    });
    let locale = crate::i18n::resolve_request_locale(explicit_lang, &headers);
    let readonly_notice = crate::i18n::translate_key(locale, "notice.readonly_execution_authority")
        .unwrap_or("FDAI Console maintains a read-only boundary.");
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "service": "fdai-console-v1",
            "engine": "pure-rust-axum",
            "python_free": true,
            "locale": locale.as_str(),
            "readonly_notice": readonly_notice,
            "domains_registered": 8,
            "total_panels": domains::all_panel_ids().len(),
            "enabled_panels": state.stencil.enabled_panels.len(),
            "endpoints": {
                "healthz": "/healthz",
                "readyz": "/readyz",
                "diagnostics": "/api/v1/health/diagnostics",
                "metrics": "/api/v1/health/metrics",
                "search": "/api/v1/console/search",
                "capabilities": "/api/v1/console/capabilities",
                "routes": "/api/v1/console/routes",
                "changelog": "/api/v1/console/changelog",
                "shortcuts": "/api/v1/console/shortcuts",
                "design_tokens": "/api/v1/console/design-tokens",
                "live_pulse": "/api/v1/live/pulse"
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
            "service": "fdai-console-v1",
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
            "service": "fdai-console-v1",
            "version": "v1-wave8",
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
            "service": "fdai-console-v1",
            "design_system": "calm-slate",
            "api_version": "v1-wave8",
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
            "service": "fdai-console-v1",
            "total_routes": routes.len(),
            "routes": routes,
            "migrated_redirects": [
                { "from": "/operations/provision", "to": "/settings/provision", "status": 308 },
                { "from": "/operations/onboarding", "to": "/settings/scope", "status": 308 },
                { "from": "/settings/provision?view=onboarding", "to": "/settings/scope", "status": 308 },
                { "from": "/operations/conversation-delivery", "to": "/settings/integrations?tab=delivery", "status": 308 },
                { "from": "/operations/automation-blueprints", "to": "/governance/automation-blueprints", "status": 308 },
                { "from": "/operations/scheduled-continuations", "to": "/operations/workflow-apps", "status": 308 }
            ]
        })),
    )
        .into_response()
}

async fn api_meta(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Response {
    Json(json!({
        "service": "fdai-console-v1",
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

async fn sample_live_pulse(
    db: &DbHandle,
    tick: u64,
    prev_audit_seq: &mut i64,
    prev_watermark: &mut i64,
) -> serde_json::Value {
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
    let (audit_agg, audit_last, res_agg, lin_last, inc_agg, hil_agg, state_reads) = tokio::join!(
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
            concat!("SELECT count(*), count(*) FILTER (WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), "), COALESCE(sum(revision), 0) FROM ontology_resource")
        ),
        db.query_single_readonly(
            "SELECT watermark, subject_ref, mutation_kind, source_identity, \
             COALESCE(subject_type, ''), \
             EXTRACT(EPOCH FROM observed_at)::double precision, \
             to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM inventory_observation_journal WHERE source_revision IS DISTINCT FROM 'filled' \
             ORDER BY watermark DESC LIMIT 20"
        ),
        db.query_single_readonly(crate::repos::overview::INCIDENT_COUNTS_SQL),
        db.query_single_readonly(crate::repos::overview::HIL_PARK_PENDING_COUNT_SQL),
        crate::repos::overview::state_reads::StateReads::load(db),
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
    let hil_pending = hil_agg
        .ok()
        .and_then(|r| r.rows.into_iter().next())
        .and_then(|row| cell_i64(&row, 0))
        .unwrap_or_else(|| (cell_i64(aar, 2).unwrap_or(0) - cell_i64(aar, 3).unwrap_or(0)).max(0));

    let alr = audit_last
        .ok()
        .and_then(|r| r.rows.into_iter().next())
        .unwrap_or_default();
    let rr = res_agg
        .ok()
        .and_then(|r| r.rows.into_iter().next())
        .unwrap_or_default();
    let inventory_version = format!(
        "{}.{}.{}",
        cell_i64(&rr, 0).unwrap_or(0),
        cell_i64(&rr, 2).unwrap_or(0),
        state_reads.late_scopes()
    );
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
        // Changes with every stored change of a resource and when a subscription becomes late. The
        // watermark can stay behind it: it is taken when a transaction begins.
        "inventory_version": inventory_version,
        "states_checked_epoch_ms": state_reads.oldest_read_epoch_ms(),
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
        "open_incidents": cell_i64(&ir, 1),
        "total_incidents": cell_i64(&ir, 0),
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
    let scope_key = db.cache_scope_key();
    let db_owned = db.clone();
    pulse_cache()
        .get_or_load(scope_key, false, || async move {
            let mut seq = 0_i64;
            let mut wm = 0_i64;
            let fresh = sample_live_pulse(&db_owned, tick, &mut seq, &mut wm).await;
            let shared = Arc::new(fresh);
            record_live_pulse_history(shared.as_ref()).await;
            shared
        })
        .await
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct PulseCountersDigest {
    open_incidents: i64,
    total_incidents: i64,
    hil_pending: i64,
    ontology_resources_total: i64,
    azure_resources_total: i64,
}

impl PulseCountersDigest {
    fn from_payload(p: &serde_json::Value) -> Self {
        let g = |k: &str| p.get(k).and_then(serde_json::Value::as_i64).unwrap_or(0);
        Self {
            open_incidents: g("open_incidents"),
            total_incidents: g("total_incidents"),
            hil_pending: g("hil_pending"),
            ontology_resources_total: g("ontology_resources_total"),
            azure_resources_total: g("azure_resources_total"),
        }
    }
}

fn compact_live_pulse_frame(payload: &serde_json::Value, tick: u64) -> serde_json::Value {
    if tick <= 1
        || payload
            .get("measurement_status")
            .and_then(serde_json::Value::as_str)
            != Some("measured")
        || payload
            .get("delta_audit")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            > 0
        || payload
            .get("delta_watermark")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            > 0
    {
        return payload.clone();
    }
    json!({
        "kind": "delta",
        "measurement_status": "measured",
        "source": "postgres-direct",
        "tick": tick,
        "observed_epoch_ms": payload.get("observed_epoch_ms").cloned().unwrap_or(serde_json::Value::Null),
        "audit_latest_seq": payload.get("audit_latest_seq").cloned().unwrap_or(serde_json::Value::Null),
        "inventory_version": payload.get("inventory_version").cloned().unwrap_or(serde_json::Value::Null),
        "states_checked_epoch_ms": payload.get("states_checked_epoch_ms").cloned().unwrap_or(serde_json::Value::Null),
        "journal_watermark": payload.get("journal_watermark").cloned().unwrap_or(serde_json::Value::Null),
        "delta_audit": 0,
        "delta_watermark": 0,
        "db_latency_ms": payload.get("db_latency_ms").cloned().unwrap_or(serde_json::Value::Null)
    })
}

/// Returns a shared `broadcast::Receiver` for the given `DbHandle` scope, lazily starting
/// a single background producer that fans out one 4-second raw snapshot to all N SSE clients
/// and shuts itself down cleanly when evicted, superseded, or when all subscribers disconnect.
fn subscribe_live_pulse_broadcast(
    db: &db::DbHandle,
) -> tokio::sync::broadcast::Receiver<Arc<serde_json::Value>> {
    let scope_key = db.cache_scope_key();
    let hub = PULSE_BROADCAST_HUB
        .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut map = hub
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = map.get(&scope_key) {
        return existing.subscribe();
    }
    if map.len() >= MAX_PULSE_BROADCAST_SCOPES {
        map.retain(|_, tx| tx.receiver_count() > 0);
        if map.len() >= MAX_PULSE_BROADCAST_SCOPES {
            if let Some(evict_k) = map.keys().next().copied() {
                map.remove(&evict_k);
            }
        }
    }
    let (tx, rx) = tokio::sync::broadcast::channel::<Arc<serde_json::Value>>(16);
    map.insert(scope_key, tx.clone());
    drop(map);

    let db_clone = db.clone();
    tokio::spawn(async move {
        let mut producer_tick: u64 = 1;
        let mut empty_ticks: u8 = 0;
        loop {
            tokio::time::sleep(PULSE_CACHE_TTL).await;
            if tx.receiver_count() == 0 {
                empty_ticks = empty_ticks.saturating_add(1);
                if empty_ticks >= 2 {
                    if let Ok(mut guard) = PULSE_BROADCAST_HUB
                        .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                        .lock()
                    {
                        match guard.get(&scope_key) {
                            Some(stored) if stored.same_channel(&tx) => {
                                if stored.receiver_count() == 0 {
                                    guard.remove(&scope_key);
                                    break;
                                }
                            }
                            _ => {
                                // Already evicted or replaced by a newer producer for this scope.
                                break;
                            }
                        }
                    }
                }
                continue;
            }
            empty_ticks = 0;
            producer_tick = producer_tick.saturating_add(1);
            let shared = fetch_shared_live_pulse_snapshot(&db_clone, producer_tick).await;
            let _ = tx.send(shared);
        }
    });
    rx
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
    let rx = subscribe_live_pulse_broadcast(&db);
    let sse_stream = stream::unfold(
        (
            db,
            lease,
            permit,
            rx,
            0_u64,
            0_i64,
            0_i64,
            PulseCountersDigest::default(),
            false,
        ),
        |(
            db,
            lease,
            permit,
            mut rx,
            mut tick,
            mut prev_seq,
            mut prev_wm,
            mut prev_counters,
            mut force_full,
        )| async move {
            if tick >= MAX_PULSE_TICKS {
                return None;
            }
            if tick == 0 {
                tick = 1;
                let payload =
                    sample_live_pulse_cached(&db, tick, &mut prev_seq, &mut prev_wm).await;
                prev_counters = PulseCountersDigest::from_payload(&payload);
                let wire_payload = compact_live_pulse_frame(&payload, tick);
                let ev = Event::default()
                    .event("pulse")
                    .data(wire_payload.to_string());
                return Some((
                    Ok::<Event, Infallible>(ev),
                    (
                        db,
                        lease,
                        permit,
                        rx,
                        tick,
                        prev_seq,
                        prev_wm,
                        prev_counters,
                        false,
                    ),
                ));
            }
            loop {
                match rx.recv().await {
                    Ok(shared_raw) => {
                        tick = tick.saturating_add(1);
                        let per_sub_payload = apply_pulse_deltas(
                            shared_raw.as_ref(),
                            tick,
                            &mut prev_seq,
                            &mut prev_wm,
                        );
                        let cur_counters = PulseCountersDigest::from_payload(&per_sub_payload);
                        let counters_changed = cur_counters != prev_counters;
                        prev_counters = cur_counters;
                        let wire_payload = if force_full || counters_changed {
                            per_sub_payload
                        } else {
                            compact_live_pulse_frame(&per_sub_payload, tick)
                        };
                        force_full = false;
                        let ev = Event::default()
                            .event("pulse")
                            .data(wire_payload.to_string());
                        return Some((
                            Ok::<Event, Infallible>(ev),
                            (
                                db,
                                lease,
                                permit,
                                rx,
                                tick,
                                prev_seq,
                                prev_wm,
                                prev_counters,
                                force_full,
                            ),
                        ));
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        force_full = true;
                        continue;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                }
            }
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
mod lib_tests;
