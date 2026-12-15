//! Lifecycle Hub local Bootstrap UI (`/setup`) and 2x2 same-region deployment matrix API
//! (`/setup/api/status`, `/setup/api/actions`, `/setup/api/decisions`).
//!
//! Enforces:
//! - 2x2 same-region runtime/database compatibility (`aks`/`container-apps` x `postgres-flex`/`postgres-aks`/`postgres-aca`),
//! - `Sec-Fetch-Site: cross-site` rejection + Same-Origin + loopback Host boundary + constant-time CSRF,
//! - 128-bit cryptographic review nonce + 15-minute expiry TTL + no silent review overwrite (`409 review_already_pending`),
//! - Strict boolean `approved` + `request_id` + `review_id` + constant-time `digest` & `confirmation` verification.

use crate::hub_bootstrap_exec::{
    build_bootstrap_telemetry, build_inspect_summary, build_rollback_plan_payload,
    classify_bootstrap_failure, extract_verified_console_url, prepare_exec_spec_with_options,
    probe_active_azure_accounts_with_preference, probe_local_toolchain,
    probe_workstation_azure_accounts, run_az_login_interactive, run_exec_spec,
    sync_hub_entra_from_account, write_ephemeral_stencil_profile_file, BootstrapExecutionRecord,
    DEFAULT_EXEC_TIMEOUT_SECS,
};
use crate::hub_state::{
    format_unix_rfc3339, now_unix_secs, sha256_hex, LifecycleHubState, DEFAULT_RELEASE_HUB_ENDPOINT,
};
use fdai_http_runtime::axum::body::{to_bytes, Body};
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::header::{self, HeaderName, HeaderValue};
use fdai_http_runtime::axum::http::{HeaderMap, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::{get, post};
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::constant_time_eq_str;
use fdai_http_runtime::ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Map, Value};
use std::sync::{Arc, RwLock};

const SETUP_INDEX_HTML: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/index.html");
const SETUP_CSS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/setup.css");
const SETUP_JS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/setup.js");
const MAX_SETUP_BODY_BYTES: usize = 32 * 1024;
const MAX_STENCIL_UPLOAD_BYTES: usize = 256 * 1024;
const MAX_LOG_RING_ENTRIES: usize = 500;
const REVIEW_TTL_SECS: u64 = 900;

/// Redacts sensitive credentials, bearer tokens, SAS signatures, passwords, and PEM keys
/// from bootstrap diagnostic logs before persisting to the in-memory ring buffer.
#[must_use]
pub fn redact_bootstrap_log_line(raw: &str) -> String {
    let mut s = raw.replace('\r', "");
    if s.len() > 2048 {
        s.truncate(2048);
    }
    let lower = s.to_ascii_lowercase();
    if lower.contains("begin private key") || lower.contains("begin rsa private key") || lower.contains("begin ec private key") {
        return String::from("[REDACTED_PRIVATE_KEY_MATERIAL]");
    }
    // Redact Bearer tokens
    if let Some(pos) = lower.find("bearer ") {
        let prefix = &s[..pos + 7];
        let rest = &s[pos + 7..];
        let tok_end = rest.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';')).unwrap_or(rest.len());
        s = format!("{prefix}[REDACTED]{}", &rest[tok_end..]);
    }
    for key in ["sig=", "password=", "client_secret=", "secret=", "token=", "apikey=", "api_key=", "sas="] {
        let low = s.to_ascii_lowercase();
        if let Some(idx) = low.find(key) {
            let val_start = idx + key.len();
            let rest = &s[val_start..];
            let val_end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '&' | '"' | '\'' | ',' | ';' | ')'))
                .unwrap_or(rest.len());
            s = format!("{}[REDACTED]{}", &s[..val_start], &rest[val_end..]);
        }
    }
    s
}

#[derive(Clone, Debug)]
struct BootstrapLogEntry {
    seq: u64,
    timestamp: String,
    level: String,
    stage: String,
    message: String,
}

pub fn validate_bootstrap_edition(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::from("lite-observe-alert"));
    }
    if let Some(canonical) = fdai_contracts::console_menu_catalog::normalize_edition_id(trimmed) {
        return Ok(canonical.to_string());
    }
    if fdai_contracts::console_menu_catalog::is_valid_stencil_slug(trimmed) {
        return Ok(trimmed.to_string());
    }
    Err("invalid_bootstrap_edition")
}

pub fn validate_bootstrap_lang(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "en" {
        return Ok(String::from("en"));
    }
    if trimmed == "ko" {
        return Ok(String::from("ko"));
    }
    Err("invalid_bootstrap_lang")
}

#[derive(Clone, Debug)]
pub struct BootstrapDefaults {
    pub runtime_platform: String,
    pub database_placement: String,
    pub deployment_mode: String,
    pub region: String,
    pub release_hub_url: String,
    pub edition: String,
    pub default_lang: String,
}

impl BootstrapDefaults {
    #[must_use]
    pub fn from_env() -> Self {
        let region = std::env::var("FDAI_BOOTSTRAP_REGION")
            .ok()
            .filter(|s| is_valid_azure_region(s))
            .unwrap_or_else(|| String::from("westus3"));
        let runtime_platform = match std::env::var("FDAI_BOOTSTRAP_RUNTIME")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "aks" => String::from("aks"),
            _ => String::from("container-apps"),
        };
        let default_db = if runtime_platform == "container-apps" {
            "postgres-aca"
        } else {
            "postgres-flex"
        };
        let raw_db = std::env::var("FDAI_BOOTSTRAP_DATABASE")
            .unwrap_or_else(|_| String::from(default_db));
        let database_placement =
            validate_bootstrap_matrix(&runtime_platform, &raw_db, "production", &region)
                .map(|v| v.database_placement)
                .unwrap_or_else(|_| String::from(default_db));
        let deployment_mode = match std::env::var("FDAI_BOOTSTRAP_MODE")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "test" => String::from("test"),
            _ => String::from("production"),
        };
        let release_hub_url = std::env::var("FDAI_RELEASE_HUB_URL")
            .ok()
            .and_then(|s| validate_release_hub_url(&s).ok())
            .unwrap_or_else(|| String::from(DEFAULT_RELEASE_HUB_ENDPOINT));
        let edition = std::env::var("FDAI_BOOTSTRAP_EDITION")
            .ok()
            .and_then(|s| validate_bootstrap_edition(&s).ok())
            .unwrap_or_else(|| String::from("lite-observe-alert"));
        let default_lang = std::env::var("FDAI_BOOTSTRAP_LANG")
            .or_else(|_| std::env::var("FDAI_CONSOLE_DEFAULT_LANG"))
            .or_else(|_| std::env::var("FDAI_DEFAULT_LANG"))
            .or_else(|_| std::env::var("FDAI_LANG"))
            .ok()
            .and_then(|s| validate_bootstrap_lang(&s).ok())
            .unwrap_or_else(|| {
                let locale = std::env::var("LC_ALL")
                    .or_else(|_| std::env::var("LANG"))
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                if locale == "ko" || locale.starts_with("ko_") || locale.starts_with("ko-") {
                    String::from("ko")
                } else {
                    String::from("en")
                }
            });
        Self {
            runtime_platform,
            database_placement,
            deployment_mode,
            region,
            release_hub_url,
            edition,
            default_lang,
        }
    }
}

pub fn validate_release_hub_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err("invalid_release_hub_url");
    }
    let valid_chars = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'[' | b']'));
    if !valid_chars || trimmed.contains("..") {
        return Err("invalid_release_hub_url");
    }
    if trimmed.starts_with("https://") {
        return Ok(trimmed.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host = rest.split('/').next().unwrap_or("");
        if is_loopback_host(host) {
            return Ok(trimmed.to_string());
        }
        return Err("non_loopback_release_hub_must_use_https");
    }
    Err("invalid_release_hub_url")
}

fn build_response(
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    extra: &[(&'static str, String)],
) -> Response {
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-store")
        .header(HeaderName::from_static("x-content-type-options"), "nosniff")
        .header(HeaderName::from_static("x-frame-options"), "DENY")
        .header(HeaderName::from_static("referrer-policy"), "no-referrer")
        .header(
            HeaderName::from_static("content-security-policy"),
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'",
        );
    for (k, v) in extra {
        if let (Ok(hn), Ok(hv)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
            b = b.header(hn, hv);
        }
    }
    b.body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn json_resp(status: StatusCode, val: &Value) -> Response {
    let bytes = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    build_response(status, "application/json", bytes, &[])
}

#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    let bare = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    matches!(bare, "127.0.0.1" | "localhost" | "::1")
}

fn check_bootstrap_request_origin(headers: &HeaderMap, is_remote_mode: bool) -> Result<(), (StatusCode, &'static str)> {
    if let Some(sfs) = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())
    {
        if sfs == "cross-site" {
            return Err((StatusCode::FORBIDDEN, "cross_site_request_blocked"));
        }
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim();
    if !is_remote_mode && !host.is_empty() && !is_loopback_host(host) {
        return Err((StatusCode::FORBIDDEN, "non_loopback_bootstrap_host_blocked"));
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if host.is_empty() {
            return Err((StatusCode::FORBIDDEN, "cross_origin_mutation_blocked"));
        }
        if origin != format!("http://{host}") && origin != format!("https://{host}") {
            return Err((StatusCode::FORBIDDEN, "cross_origin_mutation_blocked"));
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct BootstrapMatrixSelection {
    pub runtime_platform: String,
    pub database_placement: String,
    pub deployment_mode: String,
    pub region: String,
}

#[derive(Clone, Debug)]
struct BootstrapSessionState {
    csrf_token: String,
    phase: String,
    action: Option<String>,
    request_id: Option<String>,
    error_code: Option<String>,
    console_url: Option<String>,
    deployment_ready: bool,
    accounts: Vec<Value>,
    synced_from_entra: bool,
    message: String,
    runtime_platform: String,
    database_placement: String,
    deployment_mode: String,
    region: String,
    monthly_cost_ceiling: u64,
    release_hub_url: String,
    edition: String,
    default_lang: String,
    stencil_profile_json: Option<String>,
    stencil_profile_summary: Option<Value>,
    log_seq: u64,
    logs: Vec<BootstrapLogEntry>,
    review: Option<Value>,
    review_id: Option<String>,
    review_nonce: Option<String>,
    review_expires_at_unix: Option<u64>,
    last_decision: Option<Value>,
    last_failure_diagnosis: Option<Value>,
    execution: Option<BootstrapExecutionRecord>,
}

impl BootstrapSessionState {
    fn push_log(&mut self, level: &str, stage: &str, message: &str) {
        self.log_seq = self.log_seq.saturating_add(1);
        let entry = BootstrapLogEntry {
            seq: self.log_seq,
            timestamp: format_unix_rfc3339(now_unix_secs()),
            level: level.to_string(),
            stage: stage.to_string(),
            message: redact_bootstrap_log_line(message),
        };
        if self.logs.len() >= MAX_LOG_RING_ENTRIES {
            let drop_n = self.logs.len() - MAX_LOG_RING_ENTRIES + 1;
            self.logs.drain(0..drop_n);
        }
        self.logs.push(entry);
    }
}

struct BootstrapContext {
    hub: Arc<LifecycleHubState>,
    session: RwLock<BootstrapSessionState>,
    active_task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn generate_hex_random(num_bytes: usize) -> String {
    let mut bytes = vec![0u8; num_bytes];
    let rng = SystemRandom::new();
    let _ = rng.fill(&mut bytes);
    let mut out = String::with_capacity(num_bytes * 2);
    for b in bytes {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
    }
    out
}

fn new_bootstrap_session(defaults: BootstrapDefaults) -> BootstrapSessionState {
    BootstrapSessionState {
        csrf_token: generate_hex_random(32),
        phase: String::from("idle"),
        action: None,
        request_id: None,
        error_code: None,
        console_url: None,
        deployment_ready: false,
        accounts: Vec::new(),
        synced_from_entra: false,
        message: String::from("Select runtime (AKS or ACA) and same-region PostgreSQL placement (Managed or Self-hosted) to review an exact deployment plan."),
        runtime_platform: defaults.runtime_platform,
        database_placement: defaults.database_placement,
        deployment_mode: defaults.deployment_mode,
        region: defaults.region,
        monthly_cost_ceiling: 1500,
        release_hub_url: defaults.release_hub_url,
        edition: defaults.edition,
        default_lang: defaults.default_lang,
        stencil_profile_json: None,
        stencil_profile_summary: None,
        log_seq: 1,
        logs: vec![BootstrapLogEntry {
            seq: 1,
            timestamp: format_unix_rfc3339(now_unix_secs()),
            level: String::from("info"),
            stage: String::from("bootstrap"),
            message: String::from("Lifecycle Hub local bootstrap session initialized."),
        }],
        review: None,
        review_id: None,
        review_nonce: None,
        review_expires_at_unix: None,
        last_decision: None,
        last_failure_diagnosis: None,
        execution: None,
    }
}

fn record_bootstrap_audit(hub: &LifecycleHubState, action: &str, subject: &str) {
    if let Ok(mut data) = hub.data.write() {
        LifecycleHubState::append_audit(&mut data, action, "bootstrap-local", subject);
    }
}

#[must_use]
pub fn is_valid_azure_region(region: &str) -> bool {
    let r = region.trim();
    (3..=40).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

pub fn validate_bootstrap_matrix(
    runtime_platform: &str,
    database_placement: &str,
    deployment_mode: &str,
    region: &str,
) -> Result<BootstrapMatrixSelection, &'static str> {
    let runtime = match runtime_platform.trim().to_ascii_lowercase().as_str() {
        "aks" => "aks",
        "aca" | "container-apps" => "container-apps",
        _ => return Err("unsupported_runtime_platform"),
    };
    let db = match database_placement.trim().to_ascii_lowercase().as_str() {
        "" => {
            if runtime == "container-apps" {
                "postgres-aca"
            } else {
                "postgres-flex"
            }
        }
        "managed" | "postgres-flex" => "postgres-flex",
        "self-hosted" => {
            if runtime == "aks" {
                "postgres-aks"
            } else {
                "postgres-aca"
            }
        }
        "postgres-aks" => {
            if runtime != "aks" {
                return Err("postgres_aks_requires_aks_runtime");
            }
            "postgres-aks"
        }
        "postgres-aca" => {
            if runtime != "container-apps" {
                return Err("postgres_aca_requires_container_apps_runtime");
            }
            "postgres-aca"
        }
        _ => return Err("unsupported_database_placement"),
    };
    let mode = match deployment_mode.trim().to_ascii_lowercase().as_str() {
        "" | "production" => "production",
        "test" => "test",
        _ => return Err("unsupported_deployment_mode"),
    };
    let clean_region = region.trim().to_ascii_lowercase();
    if !is_valid_azure_region(&clean_region) {
        return Err("invalid_azure_region");
    }
    Ok(BootstrapMatrixSelection {
        runtime_platform: runtime.to_string(),
        database_placement: db.to_string(),
        deployment_mode: mode.to_string(),
        region: clean_region,
    })
}

#[must_use]
pub fn build_bootstrap_plan_details(sel: &BootstrapMatrixSelection, release_hub_url: &str) -> Vec<String> {
    let runtime_flag = if sel.runtime_platform == "container-apps" { "aca" } else { "aks" };
    let db_flag = if sel.database_placement == "postgres-flex" { "managed" } else { "self-hosted" };
    let db_summary = match sel.database_placement.as_str() {
        "postgres-flex" => format!(
            "Database: Managed Azure PostgreSQL Flexible Server (PG 16, SSL, co-located in {})",
            sel.region
        ),
        "postgres-aks" => format!(
            "Database: Self-hosted AKS StatefulSet (deploy_rs/k8s-postgres-statefulset.yaml, 32 GiB managed-csi-premium PVC, same region {})",
            sel.region
        ),
        "postgres-aca" => format!(
            "Database: Self-hosted ACA internal TCP container ca-fdai-postgres:5432 (pgvector/pgvector:pg16, same region {})",
            sel.region
        ),
        _ => String::from("Database: PostgreSQL Flexible Server"),
    };
    vec![
        format!("Runtime: {} (same-region co-located in {})", sel.runtime_platform, sel.region),
        db_summary,
        format!("Deployment mode: {}", sel.deployment_mode),
        format!("Artifact origin: global Release Hub ({release_hub_url})"),
        format!(
            "Equivalent CLI: scripts/deployment/azure/deploy-console-azure.sh --runtime {runtime_flag} --database {db_flag} --region {}",
            sel.region
        ),
    ]
}

fn require_csrf(headers: &HeaderMap, expected: &str, is_remote_mode: bool) -> Result<(), Response> {
    if let Err((status, code)) = check_bootstrap_request_origin(headers, is_remote_mode) {
        return Err(json_resp(status, &json!({"error": code})));
    }
    let supplied = headers
        .get("x-fdai-csrf")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim();
    if supplied.is_empty() || !constant_time_eq_str(supplied, expected) {
        return Err(json_resp(
            StatusCode::FORBIDDEN,
            &json!({"error": "invalid_or_missing_csrf_token"}),
        ));
    }
    Ok(())
}

async fn read_setup_json(req: Request) -> Result<(HeaderMap, Map<String, Value>), Response> {
    let headers = req.headers().clone();
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if ct != "application/json" {
        return Err(json_resp(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &json!({"error": "content_type_must_be_application_json"}),
        ));
    }
    let bytes = to_bytes(req.into_body(), MAX_SETUP_BODY_BYTES.saturating_add(1))
        .await
        .map_err(|_| json_resp(StatusCode::PAYLOAD_TOO_LARGE, &json!({"error": "body_too_large"})))?;
    if bytes.len() > MAX_SETUP_BODY_BYTES {
        return Err(json_resp(StatusCode::PAYLOAD_TOO_LARGE, &json!({"error": "body_too_large"})));
    }
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|_| json_resp(StatusCode::BAD_REQUEST, &json!({"error": "invalid_json"})))?;
    let Some(obj) = parsed.as_object() else {
        return Err(json_resp(StatusCode::BAD_REQUEST, &json!({"error": "json_object_required"})));
    };
    Ok((headers, obj.clone()))
}

fn sync_accounts_with_hub_entra(s: &mut BootstrapSessionState, hub: &LifecycleHubState) {
    let active = hub.entra_session.read().ok().and_then(|g| g.clone());
    let Some(sess) = active else {
        if s.synced_from_entra { s.accounts.clear(); s.synced_from_entra = false; }
        return;
    };
    let matches_user = s.accounts.first().and_then(|a| a.get("user")).and_then(Value::as_str).is_some_and(|u| u.eq_ignore_ascii_case(&sess.principal));
    if s.accounts.is_empty() || !matches_user {
        s.accounts = probe_workstation_azure_accounts(Some(&sess.principal), Some(&sess.tenant_id));
        s.synced_from_entra = true;
    }
}

fn render_status_payload(s: &BootstrapSessionState, st: &LifecycleHubState) -> Value {
    let active_entra = st.entra_session.read().ok().and_then(|g| g.clone());
    let telemetry = build_bootstrap_telemetry(active_entra.as_ref().map(|e| e.principal.as_str()), active_entra.as_ref().map(|e| e.auth_method.as_str()), &s.accounts, &s.runtime_platform, &s.region);
    let (effective_release_hub_url, available_releases) = st
        .data
        .read()
        .map(|guard| {
            let url = if s.release_hub_url == DEFAULT_RELEASE_HUB_ENDPOINT
                && !guard.release_connection.endpoint.trim().is_empty()
            {
                guard.release_connection.endpoint.clone()
            } else {
                s.release_hub_url.clone()
            };
            let rels: Vec<Value> = guard
                .accepted_catalog
                .as_ref()
                .map(|c| {
                    c.releases
                        .iter()
                        .filter(|r| !r.recalled)
                        .filter_map(|r| {
                            let mut channels: Vec<String> = r
                                .channels
                                .iter()
                                .filter(|ch| st.dev_channel_enabled || !ch.eq_ignore_ascii_case("DEV"))
                                .cloned()
                                .collect();
                            crate::hub_catalog::sort_channels_in_place(&mut channels);
                            if !st.dev_channel_enabled && !r.channels.is_empty() && channels.is_empty() {
                                return None;
                            }
                            Some(json!({
                                "release_id": r.release_id,
                                "channels": channels,
                                "platform_tag": r.platform_tag,
                                "digest": r.digest,
                                "image_count": r.images.len(),
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();
            (url, rels)
        })
        .unwrap_or_else(|_| (s.release_hub_url.clone(), Vec::new()));
    json!({
        "phase": s.phase,
        "csrf_token": s.csrf_token,
        "request_id": s.request_id,
        "action": s.action,
        "error_code": s.error_code,
        "console_url": s.console_url,
        "message": s.message,
        "deployment_ready": s.deployment_ready,
        "accounts": s.accounts,
        "entra_session": active_entra,
        "telemetry": telemetry,
        "hub_key_id": st.hub_key_id,
        "dev_channel_enabled": st.dev_channel_enabled,
        "allowed_channels": st.allowed_channels(),
        "available_releases": available_releases,
        "guided_profile": {
            "region": s.region,
            "runtime_platform": s.runtime_platform,
            "database_placement": s.database_placement,
            "deployment_mode": s.deployment_mode,
            "monthly_cost_ceiling": s.monthly_cost_ceiling,
            "artifact_source": "hub",
            "release_hub_url": effective_release_hub_url,
            "edition": s.edition,
            "default_lang": s.default_lang,
            "edition_watermark_free": s.edition == "lite-observe-alert"
                || s.stencil_profile_summary
                    .as_ref()
                    .and_then(|v| v.get("watermark_free"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            "stencil_profile_loaded": s.stencil_profile_json.is_some(),
            "stencil_profile_summary": s.stencil_profile_summary,
            "approval_mode": "continuous",
            "trust_configured": true,
            "same_region_colocation": true
        },
        "log_count": s.logs.len(),
        "supported_matrix": {
            "runtimes": ["container-apps", "aks"],
            "databases": {
                "container-apps": ["postgres-aca", "postgres-flex"],
                "aks": ["postgres-flex", "postgres-aks"]
            },
            "deployment_modes": ["production", "test"],
            "editions": [
                "lite-observe-alert",
                "standard-sre",
                "full-enterprise",
                "role-sre-agent",
                "role-change-management",
                "role-security-watch",
                "role-finops-cost"
            ]
        },
        "review": s.review,
        "last_decision": s.last_decision,
        "last_failure_diagnosis": s.last_failure_diagnosis,
        "execution": s.execution
    })
}

async fn handle_setup_index() -> Response {
    build_response(StatusCode::OK, "text/html; charset=utf-8", SETUP_INDEX_HTML.as_bytes().to_vec(), &[])
}

async fn handle_setup_css() -> Response {
    build_response(StatusCode::OK, "text/css; charset=utf-8", SETUP_CSS.as_bytes().to_vec(), &[])
}

async fn handle_setup_js() -> Response {
    build_response(
        StatusCode::OK,
        "application/javascript; charset=utf-8",
        SETUP_JS.as_bytes().to_vec(),
        &[],
    )
}

async fn handle_setup_api_session(State(ctx): State<Arc<BootstrapContext>>, headers: HeaderMap) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) { return json_resp(status, &json!({"error": code})); }
    let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
    sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
    json_resp(StatusCode::OK, &json!({"authenticated": true, "status": render_status_payload(&guard, &ctx.hub)}))
}

async fn handle_setup_api_status(State(ctx): State<Arc<BootstrapContext>>, headers: HeaderMap) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) { return json_resp(status, &json!({"error": code})); }
    let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
    sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

async fn handle_setup_api_actions(State(ctx): State<Arc<BootstrapContext>>, req: Request) -> Response {
    let (headers, body) = match read_setup_json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let expected_csrf = {
        let Ok(g) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        g.csrf_token.clone()
    };
    if let Err(resp) = require_csrf(&headers, &expected_csrf, ctx.hub.remote_policy.is_remote_mode()) {
        return resp;
    }

    let action = body.get("action").and_then(Value::as_str).unwrap_or("").trim();
    let payload = body
        .get("payload")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    if action == "accounts" || action == "login" {
        let req_tenant = payload.get("tenant_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let use_dc = payload.get("use_device_code").and_then(Value::as_bool).unwrap_or(false);
        let active_entra = ctx.hub.entra_session.read().ok().and_then(|g| g.clone());
        let pref_user = active_entra.as_ref().map(|e| e.principal.as_str());
        let pref_tid = req_tenant.as_deref().or_else(|| active_entra.as_ref().map(|e| e.tenant_id.as_str()));
        let probed = if action == "login" && use_dc { Vec::new() } else { probe_active_azure_accounts_with_preference(pref_user, pref_tid).await };
        if action == "login" && probed.is_empty() {
            let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
            guard.phase = String::from("working");
            guard.action = Some(String::from("login"));
            guard.error_code = None;
            let start_msg = String::from(if use_dc { "Starting Azure CLI device-code sign-in. Complete authentication in your browser." } else { "Opening Azure CLI sign-in on this workstation..." });
            guard.message = start_msg.clone();
            guard.push_log("info", "login", &start_msg);
            let resp_val = render_status_payload(&guard, &ctx.hub);
            drop(guard);
            let ctx_bg = Arc::clone(&ctx);
            let tenant_bg = req_tenant.clone();
            let handle = tokio::spawn(async move {
                let ctx_dc = Arc::clone(&ctx_bg);
                let res = run_az_login_interactive(tenant_bg.as_deref(), use_dc, move |dc_msg| {
                    if let Ok(mut s) = ctx_dc.session.write() { s.message = dc_msg.clone(); s.push_log("info", "login", &dc_msg); }
                }).await;
                let refreshed = probe_active_azure_accounts_with_preference(None, tenant_bg.as_deref()).await;
                if let Some(first) = refreshed.first() { sync_hub_entra_from_account(&ctx_bg.hub, first); }
                if let Ok(mut s) = ctx_bg.session.write() {
                    s.accounts = refreshed; s.phase = String::from("idle");
                    match res {
                        Ok(_) if !s.accounts.is_empty() => { s.error_code = None; s.message = String::from("Signed in. Review the active subscription and choose AKS or ACA."); s.push_log("info", "login", "Azure CLI sign-in succeeded and subscription refreshed."); }
                        Ok(_) => { s.message = String::from("Signed in, but no enabled Azure subscription was returned. Refresh after selecting a subscription."); s.push_log("warn", "login", "Azure sign-in completed with 0 subscriptions."); }
                        Err(err) => { let err_msg = format!("Azure sign-in did not complete ({err}). Run `az login` in a local terminal and refresh."); s.error_code = Some(String::from("azure_login_failed")); s.message = err_msg.clone(); s.push_log("error", "login", &err_msg); }
                    }
                }
                if let Ok(mut tg) = ctx_bg.active_task.lock() { *tg = None; }
            });
            if let Ok(mut tg) = ctx.active_task.lock() { *tg = Some(handle); }
            return json_resp(StatusCode::OK, &resp_val);
        }
        if let Some(first) = probed.first() { sync_hub_entra_from_account(&ctx.hub, first); }
        let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
        guard.action = Some(action.to_string()); guard.accounts = probed; guard.error_code = None;
        guard.message = if guard.accounts.is_empty() { String::from("No active Azure CLI subscription detected locally. Run `az login` and refresh.") }
            else if action == "login" { guard.push_log("info", "login", "Synced active Azure subscription with Lifecycle Hub session."); String::from("Signed in. Review the active subscription and choose AKS or ACA.") }
            else { guard.push_log("info", "accounts", "Refreshed active read-only Azure CLI subscription."); String::from("Active Azure subscription refreshed.") };
        return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
    }

    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };

    match action {
        "configure" | "install" => {
            let exec_running = guard
                .execution
                .as_ref()
                .is_some_and(|e| e.status == "running");
            if exec_running {
                return json_resp(
                    StatusCode::CONFLICT,
                    &json!({"error": "execution_already_running"}),
                );
            }
            if action == "install" {
                let has_active_review = guard.review.is_some()
                    && guard
                        .review_expires_at_unix
                        .is_some_and(|exp| now_unix_secs() <= exp);
                if has_active_review {
                    return json_resp(StatusCode::CONFLICT, &json!({"error": "review_already_pending"}));
                }
            }
            let runtime = payload
                .get("runtime_platform")
                .and_then(Value::as_str)
                .unwrap_or(&guard.runtime_platform);
            let default_db = if runtime.eq_ignore_ascii_case("aca")
                || runtime.eq_ignore_ascii_case("container-apps")
            {
                "postgres-aca"
            } else {
                "postgres-flex"
            };
            let db = payload
                .get("database_placement")
                .and_then(Value::as_str)
                .unwrap_or(default_db);
            let mode = payload
                .get("deployment_mode")
                .and_then(Value::as_str)
                .unwrap_or(&guard.deployment_mode);
            let region = payload
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(&guard.region);
            let sel = match validate_bootstrap_matrix(runtime, db, mode, region) {
                Ok(v) => v,
                Err(code) => {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                }
            };
            if let Some(raw_ed) = payload.get("edition").and_then(Value::as_str) {
                match validate_bootstrap_edition(raw_ed) {
                    Ok(valid_ed) => {
                        guard.edition = valid_ed;
                    }
                    Err(code) => {
                        return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                    }
                }
            }
            if let Some(raw_lang) = payload.get("default_lang").and_then(Value::as_str) {
                match validate_bootstrap_lang(raw_lang) {
                    Ok(valid_lang) => {
                        guard.default_lang = valid_lang;
                    }
                    Err(code) => {
                        return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                    }
                }
            }
            if let Some(sp_val) = payload.get("stencil_profile_json") {
                if sp_val.is_null() {
                    guard.stencil_profile_json = None;
                    guard.stencil_profile_summary = None;
                } else if let Some(sp_raw) = sp_val.as_str() {
                    if sp_raw.trim().is_empty() {
                        guard.stencil_profile_json = None;
                        guard.stencil_profile_summary = None;
                    } else if sp_raw.len() > MAX_STENCIL_UPLOAD_BYTES {
                        return json_resp(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            &json!({"error": "stencil_profile_too_large"}),
                        );
                    } else {
                        match fdai_contracts::console_menu_catalog::parse_stencil_profile_json(sp_raw) {
                            Ok(parsed) => {
                                let summary = fdai_contracts::console_menu_catalog::compute_profile_validation_summary(&parsed);
                                guard.edition = parsed.stencil_id.clone();
                                guard.stencil_profile_json = Some(sp_raw.to_string());
                                guard.stencil_profile_summary = serde_json::to_value(&summary).ok();
                            }
                            Err(_) => {
                                return json_resp(
                                    StatusCode::UNPROCESSABLE_ENTITY,
                                    &json!({"error": "invalid_stencil_profile_json"}),
                                );
                            }
                        }
                    }
                } else {
                    return json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "invalid_stencil_profile_json"}),
                    );
                }
            }
            guard.runtime_platform = sel.runtime_platform.clone();
            guard.database_placement = sel.database_placement.clone();
            guard.deployment_mode = sel.deployment_mode.clone();
            guard.region = sel.region.clone();
            guard.action = Some(action.to_string());
            let log_msg = format!(
                "Configured target runtime={} db={} region={} edition={}",
                sel.runtime_platform, sel.database_placement, sel.region, guard.edition
            );
            guard.push_log("info", action, &log_msg);

            if action == "install" {
                let created_unix = now_unix_secs();
                let nonce = generate_hex_random(16);
                let details = build_bootstrap_plan_details(&sel, &guard.release_hub_url);
                let stencil_hash = guard
                    .stencil_profile_json
                    .as_deref()
                    .map(|s| sha256_hex(s.as_bytes()))
                    .unwrap_or_else(|| String::from("none"));
                let digest_input = format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    sel.runtime_platform,
                    sel.database_placement,
                    sel.deployment_mode,
                    sel.region,
                    guard.release_hub_url,
                    guard.edition,
                    guard.default_lang,
                    stencil_hash,
                    created_unix,
                    nonce
                );
                let digest = format!("sha256:{}", sha256_hex(digest_input.as_bytes()));
                let req_id = format!("req-{}", &sha256_hex(digest.as_bytes())[..12]);
                let rev_id = format!("rev-{}", &digest[7..19]);
                let confirm_phrase = format!("DEPLOY {} {}", sel.runtime_platform, sel.database_placement);
                let expires_unix = created_unix.saturating_add(REVIEW_TTL_SECS);
                let expires_rfc3339 = format_unix_rfc3339(expires_unix);
                guard.request_id = Some(req_id.clone());
                guard.review_id = Some(rev_id.clone());
                guard.review_nonce = Some(nonce);
                guard.phase = String::from("review");
                guard.message = format!(
                    "Review the exact same-region deployment plan ({} + {} in {}) before approval.",
                    sel.runtime_platform, sel.database_placement, sel.region
                );
                guard.review_expires_at_unix = Some(expires_unix);
                guard.review = Some(json!({
                    "id": rev_id,
                    "digest": digest,
                    "title": format!("Deploy FDAI Console ({} / {})", sel.runtime_platform, sel.database_placement),
                    "confirmation_required": confirm_phrase,
                    "expires_at": expires_rfc3339,
                    "details": details,
                }));
            } else {
                guard.message = format!(
                    "Updated guided profile: {} + {} ({}) in {}.",
                    sel.runtime_platform, sel.database_placement, sel.deployment_mode, sel.region
                );
            }
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        "reset" | "cancel" => {
            if let Ok(mut task_guard) = ctx.active_task.lock() {
                if let Some(handle) = task_guard.take() {
                    handle.abort();
                }
            }
            if action == "cancel" {
                if let Some(ref mut exec) = guard.execution {
                    if exec.status == "running" {
                        exec.status = String::from("cancelled");
                        exec.finished_at = Some(format_unix_rfc3339(now_unix_secs()));
                        exec.error_code = Some(String::from("operator_cancelled"));
                    }
                }
                guard.phase = String::from("interrupted");
                guard.action = Some(String::from("cancel"));
                guard.message = String::from("Bootstrap execution cancelled by operator.");
                record_bootstrap_audit(&ctx.hub, "bootstrap_exec_cancelled", "operator_cancelled");
            } else {
                guard.phase = String::from("idle");
                guard.action = None;
                guard.request_id = None;
                guard.error_code = None;
                guard.console_url = None;
                guard.deployment_ready = false;
                guard.review = None;
                guard.review_id = None;
                guard.review_nonce = None;
                guard.review_expires_at_unix = None;
                guard.execution = None;
                guard.message = String::from("Bootstrap setup reset. Select your runtime and database placement to begin.");
            }
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        "inspect" => {
            let summary = build_inspect_summary(&guard.phase, &guard.runtime_platform, &guard.database_placement, &guard.region, guard.accounts.len(), guard.execution.as_ref());
            guard.action = Some(String::from("inspect")); guard.message = summary.clone(); guard.push_log("info", "inspect", &summary);
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        "resume" => {
            guard.action = Some(String::from("resume")); guard.phase = String::from("idle"); guard.request_id = None; guard.error_code = None;
            guard.review = None; guard.review_id = None; guard.review_nonce = None; guard.review_expires_at_unix = None;
            guard.message = String::from("Retained setup session resumed. Review the active target and choose Deploy to generate a fresh plan.");
            guard.push_log("info", "resume", "Operator resumed bootstrap session for fresh plan review.");
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        _ => json_resp(StatusCode::BAD_REQUEST, &json!({"error": "unsupported_setup_action"})),
    }
}

async fn handle_setup_api_decisions(State(ctx): State<Arc<BootstrapContext>>, req: Request) -> Response {
    let (headers, body) = match read_setup_json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let expected_csrf = {
        let Ok(g) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        g.csrf_token.clone()
    };
    if let Err(resp) = require_csrf(&headers, &expected_csrf, ctx.hub.remote_policy.is_remote_mode()) {
        return resp;
    }

    let Some(approved) = body.get("approved").and_then(Value::as_bool) else {
        return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "approved_must_be_boolean"}));
    };
    let supplied_req_id = body.get("request_id").and_then(Value::as_str).unwrap_or("").trim();
    let supplied_rev_id = body.get("review_id").and_then(Value::as_str).unwrap_or("").trim();
    let supplied_digest = body.get("digest").and_then(Value::as_str).unwrap_or("");
    let supplied_conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("").trim();
    let live_apply_requested = body
        .get("execute_live")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if approved
        && guard
            .execution
            .as_ref()
            .is_some_and(|e| e.status == "running")
    {
        return json_resp(
            StatusCode::CONFLICT,
            &json!({"error": "execution_already_running"}),
        );
    }
    let Some(review) = guard.review.clone() else {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "no_pending_review"}));
    };
    if let Some(exp) = guard.review_expires_at_unix {
        if now_unix_secs() > exp {
            guard.review = None; guard.review_id = None; guard.review_nonce = None; guard.review_expires_at_unix = None;
            guard.request_id = None; guard.action = None; guard.phase = String::from("idle");
            return json_resp(StatusCode::CONFLICT, &json!({"error": "review_expired"}));
        }
    }
    let expected_req_id = guard.request_id.as_deref().unwrap_or("");
    if !supplied_req_id.is_empty() && !constant_time_eq_str(supplied_req_id, expected_req_id) {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "request_id_mismatch"}));
    }
    let expected_rev_id = guard.review_id.as_deref().unwrap_or("");
    if !supplied_rev_id.is_empty() && !constant_time_eq_str(supplied_rev_id, expected_rev_id) {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "review_id_mismatch"}));
    }
    let expected_digest = review.get("digest").and_then(Value::as_str).unwrap_or("");
    let expected_conf = review
        .get("confirmation_required")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !constant_time_eq_str(supplied_digest, expected_digest) {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "review_digest_mismatch"}));
    }
    if approved && !expected_conf.is_empty() && !constant_time_eq_str(supplied_conf, expected_conf) {
        return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "confirmation_phrase_mismatch"}));
    }

    let decision_req_id = expected_req_id.to_string();
    let decision_rev_id = expected_rev_id.to_string();
    let decision_digest = expected_digest.to_string();
    let decision_runtime = guard.runtime_platform.clone();
    let decision_db = guard.database_placement.clone();
    let decision_region = guard.region.clone();

    guard.last_decision = Some(json!({
        "approved": approved,
        "request_id": decision_req_id,
        "review_id": decision_rev_id,
        "digest": decision_digest,
        "runtime_platform": decision_runtime,
        "database_placement": decision_db,
        "region": decision_region,
    }));
    guard.review = None;
    guard.review_id = None;
    guard.review_nonce = None;
    guard.review_expires_at_unix = None;
    guard.error_code = None;

    if !approved {
        guard.phase = String::from("idle"); guard.request_id = None; guard.action = None;
        guard.message = String::from("Deployment plan declined. No Azure changes were applied.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_plan_declined", &decision_rev_id);
        return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
    }

    let decision_edition = guard.edition.clone();
    let decision_lang = guard.default_lang.clone();
    let job_id = format!("job-{}", generate_hex_random(6));
    let ephemeral_stencil_path = match guard.stencil_profile_json.as_deref() {
        Some(raw) => match write_ephemeral_stencil_profile_file(&job_id, raw) {
            Ok(p) => Some(p),
            Err(code) => {
                guard.phase = String::from("blocked");
                guard.error_code = Some(code.to_string());
                guard.message = String::from("Failed to stage uploaded Stencil profile JSON.");
                return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
            }
        },
        None => None,
    };
    guard.last_failure_diagnosis = None;
    record_bootstrap_audit(&ctx.hub, "bootstrap_plan_approved", &decision_rev_id);
    match prepare_exec_spec_with_options(
        &decision_runtime,
        &decision_db,
        &decision_region,
        Some(&decision_edition),
        Some(&decision_lang),
        ephemeral_stencil_path.as_deref(),
        live_apply_requested,
    ) {
        Ok(spec) => {
            let preview = format!("{} {}", spec.script_path.display(), spec.argv.join(" "));
            let started_at = format_unix_rfc3339(now_unix_secs());
            guard.phase = String::from("working");
            guard.deployment_ready = false;
            guard.console_url = None;
            guard.message = if spec.dry_run {
                format!(
                    "Approved exact plan ({decision_runtime} + {decision_db} in {decision_region}). Running bounded dry-run preflight ({job_id})."
                )
            } else {
                format!(
                    "Approved exact plan ({decision_runtime} + {decision_db} in {decision_region}). Executing Azure deployment ({job_id})."
                )
            };
            guard.execution = Some(BootstrapExecutionRecord {
                job_id: job_id.clone(),
                request_id: decision_req_id.clone(),
                review_id: decision_rev_id.clone(),
                status: String::from("running"),
                dry_run: spec.dry_run,
                runtime_platform: decision_runtime.clone(),
                database_placement: decision_db.clone(),
                region: decision_region.clone(),
                started_at,
                finished_at: None,
                exit_code: None,
                command_preview: preview,
                console_url: None,
                error_code: None,
                log_tail: String::new(),
            });
            record_bootstrap_audit(&ctx.hub, "bootstrap_exec_started", &job_id);
            let payload_resp = render_status_payload(&guard, &ctx.hub);
            drop(guard);

            let ctx_bg = Arc::clone(&ctx);
            let job_id_bg = job_id.clone();
            let cleanup_stencil = ephemeral_stencil_path.clone();
            let handle = tokio::spawn(async move {
                let (code, log_tail, err_code) =
                    run_exec_spec(&spec, DEFAULT_EXEC_TIMEOUT_SECS).await;
                if let Some(ref p) = cleanup_stencil {
                    let _ = std::fs::remove_file(p);
                }
                let parsed_url = extract_verified_console_url(&log_tail);
                let failure_diag = if code != 0 {
                    Some(classify_bootstrap_failure(&log_tail))
                } else {
                    None
                };
                let finished_at = format_unix_rfc3339(now_unix_secs());
                if let Ok(mut s) = ctx_bg.session.write() {
                    let is_same_job = s
                        .execution
                        .as_ref()
                        .is_some_and(|e| e.job_id == job_id_bg && e.status == "running");
                    if is_same_job {
                        if let Some(ref mut exec) = s.execution {
                            exec.finished_at = Some(finished_at);
                            exec.exit_code = Some(code);
                            exec.log_tail = log_tail;
                            exec.error_code = err_code.clone();
                            exec.console_url = parsed_url.clone();
                            exec.status = if code == 0 {
                                String::from("succeeded")
                            } else {
                                String::from("failed")
                            };
                        }
                        if code == 0 {
                            s.last_failure_diagnosis = None;
                            s.push_log("info", "execute", "Bootstrap execution completed cleanly.");
                            if !spec.dry_run && parsed_url.is_some() {
                                s.phase = String::from("ready");
                                s.deployment_ready = true;
                                s.console_url = parsed_url;
                                s.error_code = None;
                                s.message = format!(
                                    "Deployment verified ready ({decision_runtime} + {decision_db} in {decision_region})."
                                );
                            } else {
                                s.phase = String::from("unverified");
                                s.deployment_ready = false;
                                s.console_url = parsed_url;
                                s.error_code = None;
                                s.message = if spec.dry_run {
                                    format!(
                                        "Dry-run plan verified ({decision_runtime} + {decision_db} in {decision_region}). No Azure resources were modified. Set FDAI_BOOTSTRAP_EXECUTE=1 with execute_live=true to apply."
                                    )
                                } else {
                                    String::from("Deployment finished without an independently verified HTTPS Console URL. Inspect retained state before opening Console.")
                                };
                            }
                            record_bootstrap_audit(&ctx_bg.hub, "bootstrap_exec_succeeded", &job_id_bg);
                        } else {
                            s.phase = String::from("failed");
                            s.deployment_ready = false;
                            s.error_code = err_code;
                            if let Some(ref diag) = failure_diag {
                                s.last_failure_diagnosis = serde_json::to_value(diag).ok();
                                let diag_log = format!(
                                    "Failure classified as {} (retryable={}): {}",
                                    diag.category, diag.retryable, diag.remediation
                                );
                                s.push_log("error", "execute", &diag_log);
                                s.message = format!(
                                    "Bootstrap execution failed (exit_code={code}, category={}): {}",
                                    diag.category, diag.remediation
                                );
                            } else {
                                s.message = format!(
                                    "Bootstrap execution failed (exit_code={code}). Inspect execution log tail before resuming."
                                );
                            }
                            record_bootstrap_audit(&ctx_bg.hub, "bootstrap_exec_failed", &job_id_bg);
                        }
                    }
                }
                if let Ok(mut tg) = ctx_bg.active_task.lock() {
                    *tg = None;
                }
            });
            if let Ok(mut tg) = ctx.active_task.lock() {
                *tg = Some(handle);
            }
            json_resp(StatusCode::OK, &payload_resp)
        }
        Err(code) => {
            if let Some(ref p) = ephemeral_stencil_path {
                let _ = std::fs::remove_file(p);
            }
            guard.phase = String::from("blocked");
            guard.error_code = Some(code.to_string());
            guard.message = format!(
                "Approved exact plan ({decision_runtime} + {decision_db} in {decision_region}), but local executor could not start ({code})."
            );
            record_bootstrap_audit(&ctx.hub, "bootstrap_exec_blocked", code);
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
    }
}

async fn handle_setup_api_preflight(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
    let matrix_ok = validate_bootstrap_matrix(
        &guard.runtime_platform,
        &guard.database_placement,
        &guard.deployment_mode,
        &guard.region,
    )
    .is_ok();
    let hub_url_ok = validate_release_hub_url(&guard.release_hub_url).is_ok();
    let edition_ok = validate_bootstrap_edition(&guard.edition).is_ok();
    let has_account = !guard.accounts.is_empty();
    let is_lite_free = guard.edition == "lite-observe-alert"
        || guard
            .stencil_profile_summary
            .as_ref()
            .and_then(|v| v.get("watermark_free"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let checks = vec![
        json!({
            "id": "azure-subscription",
            "label": "Active Azure CLI subscription",
            "label_ko": "활성 Azure CLI 구독 확인",
            "status": if has_account { "pass" } else { "warn" },
            "detail": if has_account {
                format!("{} active subscription(s) detected", guard.accounts.len())
            } else {
                String::from("No subscription refreshed yet; click 'Refresh active subscription' or sign in.")
            },
        }),
        json!({
            "id": "matrix-colocation",
            "label": "2x2 same-region runtime & PostgreSQL matrix",
            "label_ko": "2×2 동일 리전 런타임·PostgreSQL 정합성",
            "status": if matrix_ok { "pass" } else { "fail" },
            "detail": format!("{} + {} in {}", guard.runtime_platform, guard.database_placement, guard.region),
        }),
        json!({
            "id": "release-hub-trust",
            "label": "Release Hub HTTPS endpoint & key trust",
            "label_ko": "Release Hub HTTPS 엔드포인트 및 신뢰 키",
            "status": if hub_url_ok { "pass" } else { "fail" },
            "detail": guard.release_hub_url,
        }),
        json!({
            "id": "edition-stencil",
            "label": "Edition / Stencil overlay validation",
            "label_ko": "에디션 · Stencil 프로필 검증",
            "status": if edition_ok { "pass" } else { "fail" },
            "detail": if is_lite_free {
                format!("{} (Free, watermark-free Lite scope)", guard.edition)
            } else {
                format!("{} (Requires upstream Ed25519 entitlement; otherwise Trial watermark)", guard.edition)
            },
        }),
        json!({
            "id": "approval-guard",
            "label": "Explicit plan digest & confirmation gate",
            "label_ko": "명시적 계획 다이제스트 및 확인 게이트",
            "status": "pass",
            "detail": "128-bit nonce, 15-minute review TTL, constant-time confirmation check",
        }),
    ];
    let toolchain = probe_local_toolchain();
    let ready_for_plan = matrix_ok && hub_url_ok && edition_ok;
    json_resp(
        StatusCode::OK,
        &json!({
            "schema_version": "fdai.bootstrap-preflight.v1",
            "checked_at": format_unix_rfc3339(now_unix_secs()),
            "ready_for_plan": ready_for_plan,
            "toolchain": toolchain,
            "checks": checks,
        }),
    )
}

async fn handle_setup_api_logs(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    fdai_http_runtime::axum::extract::Query(q): fdai_http_runtime::axum::extract::Query<
        std::collections::BTreeMap<String, String>,
    >,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let level_filter = q
        .get("level")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "all" | "info" | "warn" | "error"))
        .unwrap_or_else(|| String::from("all"));
    let since_seq = q
        .get("since_seq")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    let entries: Vec<Value> = guard
        .logs
        .iter()
        .filter(|e| e.seq > since_seq && (level_filter == "all" || e.level == level_filter))
        .map(|e| {
            json!({
                "seq": e.seq,
                "timestamp": e.timestamp,
                "level": e.level,
                "stage": e.stage,
                "message": e.message,
            })
        })
        .collect();
    json_resp(
        StatusCode::OK,
        &json!({
            "phase": guard.phase,
            "latest_seq": guard.log_seq,
            "redacted": true,
            "entries": entries,
        }),
    )
}

async fn handle_setup_api_abort(
    State(ctx): State<Arc<BootstrapContext>>,
    req: Request,
) -> Response {
    let (headers, body) = match read_setup_json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let expected_csrf = {
        let Ok(g) = ctx.session.read() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "bootstrap_state_unavailable"}),
            );
        };
        g.csrf_token.clone()
    };
    if let Err(resp) = require_csrf(&headers, &expected_csrf, ctx.hub.remote_policy.is_remote_mode()) {
        return resp;
    }
    let conf = body
        .get("confirmation")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if conf != "ABORT" {
        return json_resp(
            StatusCode::UNPROCESSABLE_ENTITY,
            &json!({"error": "abort_confirmation_required", "expected": "ABORT"}),
        );
    }
    if let Ok(mut tg) = ctx.active_task.lock() {
        if let Some(handle) = tg.take() {
            handle.abort();
        }
    }
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    guard.phase = String::from("interrupted");
    guard.deployment_ready = false;
    guard.error_code = Some(String::from("operator_aborted"));
    guard.message = String::from(
        "Bootstrap execution aborted by operator confirmation. Inspect retained state and review the rollback checklist before resuming.",
    );
    guard.push_log("warn", "abort", "Operator requested explicit bootstrap abort.");
    record_bootstrap_audit(&ctx.hub, "bootstrap_aborted", &guard.edition);
    let rollback = build_rollback_plan_json(&guard);
    json_resp(
        StatusCode::OK,
        &json!({
            "aborted": true,
            "status": render_status_payload(&guard, &ctx.hub),
            "rollback_plan": rollback,
        }),
    )
}

fn build_rollback_plan_json(guard: &BootstrapSessionState) -> Value {
    build_rollback_plan_payload(&guard.runtime_platform, &guard.database_placement, &guard.region, &guard.edition)
}

async fn handle_setup_api_rollback_plan(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    json_resp(StatusCode::OK, &build_rollback_plan_json(&guard))
}

pub fn build_bootstrap_routes_with_defaults(
    hub: Arc<LifecycleHubState>,
    defaults: BootstrapDefaults,
) -> Router<Arc<LifecycleHubState>> {
    let ctx = Arc::new(BootstrapContext {
        hub,
        session: RwLock::new(new_bootstrap_session(defaults)),
        active_task: std::sync::Mutex::new(None),
    });
    Router::new()
        .route("/setup", get(handle_setup_index))
        .route("/setup/", get(handle_setup_index))
        .route("/setup/setup.css", get(handle_setup_css))
        .route("/setup/setup.js", get(handle_setup_js))
        .route("/setup/api/session", post(handle_setup_api_session))
        .route("/setup/api/status", get(handle_setup_api_status))
        .route("/setup/api/preflight", get(handle_setup_api_preflight))
        .route("/setup/api/logs", get(handle_setup_api_logs))
        .route("/setup/api/rollback-plan", get(handle_setup_api_rollback_plan))
        .route("/setup/api/abort", post(handle_setup_api_abort))
        .route("/setup/api/actions", post(handle_setup_api_actions))
        .route("/setup/api/decisions", post(handle_setup_api_decisions))
        .with_state(ctx)
}

pub fn build_bootstrap_routes(hub: Arc<LifecycleHubState>) -> Router<Arc<LifecycleHubState>> {
    build_bootstrap_routes_with_defaults(hub, BootstrapDefaults::from_env())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub_routes::build_lifecycle_hub_router_with_state;
    use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
    use fdai_http_runtime::hyper::body::Bytes;
    use fdai_http_runtime::hyper::Request as HyperRequest;
    use fdai_http_runtime::hyper_util::client::legacy::Client;
    use fdai_http_runtime::hyper_util::rt::TokioExecutor;

    #[test]
    fn bootstrap_matrix_enforces_2x2_same_region_compatibility() {
        let a = validate_bootstrap_matrix("aca", "managed", "production", "westus3").unwrap();
        assert_eq!(a.runtime_platform, "container-apps");
        assert_eq!(a.database_placement, "postgres-flex");

        let b = validate_bootstrap_matrix("aca", "self-hosted", "test", "koreacentral").unwrap();
        assert_eq!(b.runtime_platform, "container-apps");
        assert_eq!(b.database_placement, "postgres-aca");
        assert_eq!(b.deployment_mode, "test");

        let aca_default = validate_bootstrap_matrix("aca", "", "production", "koreacentral").unwrap();
        assert_eq!(aca_default.runtime_platform, "container-apps");
        assert_eq!(aca_default.database_placement, "postgres-aca");

        let aks_default = validate_bootstrap_matrix("aks", "", "production", "koreacentral").unwrap();
        assert_eq!(aks_default.runtime_platform, "aks");
        assert_eq!(aks_default.database_placement, "postgres-flex");

        let c = validate_bootstrap_matrix("aks", "self-hosted", "production", "koreacentral").unwrap();
        assert_eq!(c.runtime_platform, "aks");
        assert_eq!(c.database_placement, "postgres-aks");

        let d = validate_bootstrap_matrix("aks", "postgres-flex", "production", "westus3").unwrap();
        assert_eq!(d.database_placement, "postgres-flex");

        assert_eq!(
            validate_bootstrap_matrix("aks", "postgres-aca", "production", "westus3").unwrap_err(),
            "postgres_aca_requires_container_apps_runtime"
        );
        assert_eq!(
            validate_bootstrap_matrix("container-apps", "postgres-aks", "production", "westus3").unwrap_err(),
            "postgres_aks_requires_aks_runtime"
        );
        assert_eq!(
            validate_bootstrap_matrix("vm", "managed", "production", "westus3").unwrap_err(),
            "unsupported_runtime_platform"
        );
        assert_eq!(
            validate_bootstrap_matrix("aks", "managed", "production", "westus3; rm -rf /").unwrap_err(),
            "invalid_azure_region"
        );
        assert!(validate_release_hub_url("https://hub.msfdai.com").is_ok());
        assert!(validate_release_hub_url("http://127.0.0.1:8022").is_ok());
    }

    #[test]
    fn bootstrap_status_inherits_hub_release_endpoint_and_canonical_releases() {
        let st_customer = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", false);
        let st_vendor = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", true);
        for st in [&st_customer, &st_vendor] {
            let mut g = st.data.write().unwrap();
            g.release_connection.endpoint = String::from("https://hub.msfdai.com");
            g.accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
                revision: 9,
                sha256: String::from("abc"),
                expires_at: String::from("2026-12-31T00:00:00Z"),
                channels: std::collections::BTreeMap::new(),
                releases: vec![crate::hub_state::AcceptedCatalogRelease {
                    release_id: String::from("0.5.1"),
                    channels: vec![String::from("RELEASE"), String::from("DEV"), String::from("RELEASE_CANDIDATE")],
                    digest: String::from("dig-051"),
                    source_commit: String::from("commit-051"),
                    platform_tag: String::from("v0.5.1"),
                    schema_target: Some(1),
                    schema_range: None,
                    images: Vec::new(),
                    recalled: false,
                    recall_notices: Vec::new(),
                }],
            });
        }
        let session = new_bootstrap_session(BootstrapDefaults::from_env());
        let customer_payload = render_status_payload(&session, &st_customer);
        assert_eq!(customer_payload["guided_profile"]["release_hub_url"], "https://hub.msfdai.com");
        assert_eq!(customer_payload["dev_channel_enabled"], false);
        assert_eq!(
            customer_payload["available_releases"][0]["channels"],
            json!(["RELEASE_CANDIDATE", "RELEASE"])
        );

        let vendor_payload = render_status_payload(&session, &st_vendor);
        assert_eq!(vendor_payload["dev_channel_enabled"], true);
        assert_eq!(vendor_payload["available_releases"][0]["release_id"], "0.5.1");
        assert_eq!(vendor_payload["available_releases"][0]["platform_tag"], "v0.5.1");
        assert_eq!(
            vendor_payload["available_releases"][0]["channels"],
            json!(["DEV", "RELEASE_CANDIDATE", "RELEASE"])
        );
        assert!(validate_release_hub_url("http://evil.example.com").is_err());
    }

    #[test]
    fn plan_details_include_same_region_and_cli_equivalence() {
        let sel = validate_bootstrap_matrix("aks", "self-hosted", "test", "koreacentral").unwrap();
        let details = build_bootstrap_plan_details(&sel, "https://hub.msfdai.com");
        assert!(details.iter().any(|l| l.contains("k8s-postgres-statefulset.yaml")));
        assert!(details.iter().any(|l| l.contains("--runtime aks --database self-hosted --region koreacentral")));
    }

    #[tokio::test]
    async fn bootstrap_router_enforces_sec_fetch_csrf_replay_nonce_and_strict_decision() {
        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let app = build_lifecycle_hub_router_with_state(hub);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();

        let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
            let c = client.clone();
            async move {
                let mut b = HyperRequest::builder()
                    .method(method)
                    .uri(format!("http://127.0.0.1:{port}{path}"));
                if body.is_some() {
                    b = b.header("content-type", "application/json");
                }
                for (k, v) in extra {
                    b = b.header(k, v);
                }
                let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
                let resp = c.request(req).await.unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
                (status, bytes)
            }
        };

        // Cross-site Sec-Fetch-Site is rejected on /setup/api/status with 403
        let (st_xsite, _) = send("GET", "/setup/api/status", vec![("sec-fetch-site", "cross-site".to_string())], None).await;
        assert_eq!(st_xsite, StatusCode::FORBIDDEN);

        // Fetch status and CSRF token
        let (st_status, status_bytes) = send("GET", "/setup/api/status", vec![], None).await;
        assert_eq!(st_status, StatusCode::OK);
        let st_json: Value = serde_json::from_slice(&status_bytes).unwrap();
        let csrf = st_json["csrf_token"].as_str().unwrap().to_string();

        // Missing CSRF is rejected fail-closed with 403
        let (st_nocsrf, _) = send(
            "POST",
            "/setup/api/actions",
            vec![],
            Some(r#"{"action":"install","payload":{"runtime_platform":"aks"}}"#.to_string()),
        )
        .await;
        assert_eq!(st_nocsrf, StatusCode::FORBIDDEN);

        // Incompatible 2x2 matrix (aks + postgres-aca) is rejected with 422
        let (st_bad, _) = send(
            "POST",
            "/setup/api/actions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(r#"{"action":"install","payload":{"runtime_platform":"aks","database_placement":"postgres-aca"}}"#.to_string()),
        )
        .await;
        assert_eq!(st_bad, StatusCode::UNPROCESSABLE_ENTITY);

        // Valid 2x2 matrix creates nonce-bound review
        let (st_ok, rev_bytes) = send(
            "POST",
            "/setup/api/actions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(r#"{"action":"install","payload":{"runtime_platform":"container-apps","database_placement":"postgres-aca","region":"koreacentral","deployment_mode":"test"}}"#.to_string()),
        )
        .await;
        assert_eq!(st_ok, StatusCode::OK);
        let rev_json: Value = serde_json::from_slice(&rev_bytes).unwrap();
        let req_id = rev_json["request_id"].as_str().unwrap().to_string();
        let rev_id = rev_json["review"]["id"].as_str().unwrap().to_string();
        let digest = rev_json["review"]["digest"].as_str().unwrap().to_string();
        let confirm = rev_json["review"]["confirmation_required"].as_str().unwrap().to_string();

        // Overwriting a pending review without reset returns 409 review_already_pending
        let (st_dup, _) = send(
            "POST",
            "/setup/api/actions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(r#"{"action":"install","payload":{"runtime_platform":"aks","database_placement":"postgres-aks"}}"#.to_string()),
        )
        .await;
        assert_eq!(st_dup, StatusCode::CONFLICT);

        // Non-boolean approved is rejected with 422
        let (st_nonbool, _) = send(
            "POST",
            "/setup/api/decisions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(format!(r#"{{"approved":"yes","request_id":"{req_id}","review_id":"{rev_id}","digest":"{digest}","confirmation":"{confirm}"}}"#)),
        )
        .await;
        assert_eq!(st_nonbool, StatusCode::UNPROCESSABLE_ENTITY);

        // Mismatched request_id is rejected with 409
        let (st_badreq, _) = send(
            "POST",
            "/setup/api/decisions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(format!(r#"{{"approved":true,"request_id":"req-wrong","review_id":"{rev_id}","digest":"{digest}","confirmation":"{confirm}"}}"#)),
        )
        .await;
        assert_eq!(st_badreq, StatusCode::CONFLICT);

        // Exact request_id + review_id + digest + confirmation succeeds
        let (st_done, done_bytes) = send(
            "POST",
            "/setup/api/decisions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(format!(r#"{{"approved":true,"request_id":"{req_id}","review_id":"{rev_id}","digest":"{digest}","confirmation":"{confirm}"}}"#)),
        )
        .await;
        assert_eq!(st_done, StatusCode::OK);
        let done_json: Value = serde_json::from_slice(&done_bytes).unwrap();
        assert_eq!(done_json["phase"], "working");
        assert_eq!(done_json["last_decision"]["approved"], true);

        // Reset + second install generates a DIFFERENT nonce-bound digest (no replay!)
        let (st_reset, _) = send(
            "POST",
            "/setup/api/actions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(r#"{"action":"reset","payload":{}}"#.to_string()),
        )
        .await;
        assert_eq!(st_reset, StatusCode::OK);
        let (st_ok2, rev_bytes2) = send(
            "POST",
            "/setup/api/actions",
            vec![("x-fdai-csrf", csrf.clone())],
            Some(r#"{"action":"install","payload":{"runtime_platform":"container-apps","database_placement":"postgres-aca","region":"koreacentral","deployment_mode":"test"}}"#.to_string()),
        )
        .await;
        assert_eq!(st_ok2, StatusCode::OK);
        let rev_json2: Value = serde_json::from_slice(&rev_bytes2).unwrap();
        let digest2 = rev_json2["review"]["digest"].as_str().unwrap();
        assert_ne!(digest2, digest);

        // Approve second plan and verify bounded dry-run execution finishes cleanly without mutating Azure
        let req2 = rev_json2["request_id"].as_str().unwrap();
        let rev2 = rev_json2["review"]["id"].as_str().unwrap();
        let conf2 = rev_json2["review"]["confirmation_required"].as_str().unwrap();
        let (st_exec, exec_bytes) = send(
            "POST",
            "/setup/api/decisions",
            vec![("x-fdai-csrf", csrf)],
            Some(format!(
                r#"{{"approved":true,"request_id":"{req2}","review_id":"{rev2}","digest":"{digest2}","confirmation":"{conf2}"}}"#
            )),
        )
        .await;
        assert_eq!(st_exec, StatusCode::OK);
        let mut final_status: Value = serde_json::from_slice(&exec_bytes).unwrap();
        assert_eq!(final_status["execution"]["dry_run"], true);
        for _ in 0..60 {
            if final_status["execution"]["status"] != "running" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let (_, polled) = send("GET", "/setup/api/status", vec![], None).await;
            final_status = serde_json::from_slice(&polled).unwrap();
        }
        assert_eq!(final_status["execution"]["status"], "succeeded");
        assert_eq!(final_status["execution"]["exit_code"], 0);
        assert_eq!(final_status["phase"], "unverified");
        assert_eq!(final_status["deployment_ready"], false);
        assert!(final_status["execution"]["log_tail"]
            .as_str()
            .unwrap_or("")
            .contains("DRY-RUN plan"));

        // Preflight, redacted logs, rollback-plan, and safe abort confirmation guard
        let (st_pf, pf_bytes) = send("GET", "/setup/api/preflight", vec![], None).await;
        assert_eq!(st_pf, StatusCode::OK);
        let pf_json: Value = serde_json::from_slice(&pf_bytes).unwrap();
        assert_eq!(pf_json["ready_for_plan"], true);
        assert!(pf_json["checks"].as_array().is_some_and(|a| a.len() >= 4));

        let (st_logs, logs_bytes) = send("GET", "/setup/api/logs?level=all", vec![], None).await;
        assert_eq!(st_logs, StatusCode::OK);
        let logs_json: Value = serde_json::from_slice(&logs_bytes).unwrap();
        assert_eq!(logs_json["redacted"], true);
        assert!(logs_json["entries"].as_array().is_some_and(|a| !a.is_empty()));

        let (st_rb, rb_bytes) = send("GET", "/setup/api/rollback-plan", vec![], None).await;
        assert_eq!(st_rb, StatusCode::OK);
        let rb_json: Value = serde_json::from_slice(&rb_bytes).unwrap();
        assert_eq!(rb_json["destructive_auto_delete"], false);

        let (_, st_latest) = send("GET", "/setup/api/status", vec![], None).await;
        let csrf_latest = serde_json::from_slice::<Value>(&st_latest).unwrap()["csrf_token"]
            .as_str()
            .unwrap()
            .to_string();

        // Wrong abort confirmation rejected with 422
        let (st_bad_abort, _) = send(
            "POST",
            "/setup/api/abort",
            vec![("x-fdai-csrf", csrf_latest.clone())],
            Some(r#"{"confirmation":"cancel"}"#.to_string()),
        )
        .await;
        assert_eq!(st_bad_abort, StatusCode::UNPROCESSABLE_ENTITY);

        // Exact ABORT confirmation transitions to interrupted and returns rollback checklist
        let (st_abort, abort_bytes) = send(
            "POST",
            "/setup/api/abort",
            vec![("x-fdai-csrf", csrf_latest)],
            Some(r#"{"confirmation":"ABORT"}"#.to_string()),
        )
        .await;
        assert_eq!(st_abort, StatusCode::OK);
        let abort_json: Value = serde_json::from_slice(&abort_bytes).unwrap();
        assert_eq!(abort_json["aborted"], true);
        assert_eq!(abort_json["status"]["phase"], "interrupted");

        srv.abort();
    }

    #[test]
    fn redact_bootstrap_log_line_scrubs_secrets_tokens_and_private_keys() {
        assert_eq!(
            redact_bootstrap_log_line("Authorization: Bearer eyJhbGciOiJSUzI1NiJ9.secret.sig done"),
            "Authorization: Bearer [REDACTED] done"
        );
        assert_eq!(
            redact_bootstrap_log_line("url=https://x.blob.core.windows.net/c?sig=abc123&sv=2023"),
            "url=https://x.blob.core.windows.net/c?sig=[REDACTED]&sv=2023"
        );
        assert_eq!(
            redact_bootstrap_log_line("-----BEGIN PRIVATE KEY-----"),
            "[REDACTED_PRIVATE_KEY_MATERIAL]"
        );
    }
}
