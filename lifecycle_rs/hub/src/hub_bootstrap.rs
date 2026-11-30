//! Lifecycle Hub local Bootstrap UI (`/setup`) and 2x2 same-region deployment matrix API
//! (`/setup/api/status`, `/setup/api/actions`, `/setup/api/decisions`).
//!
//! Enforces:
//! - 2x2 same-region runtime/database compatibility (`aks`/`container-apps` x `postgres-flex`/`postgres-aks`/`postgres-aca`),
//! - `Sec-Fetch-Site: cross-site` rejection + Same-Origin + loopback Host boundary + constant-time CSRF,
//! - 128-bit cryptographic review nonce + 15-minute expiry TTL + no silent review overwrite (`409 review_already_pending`),
//! - Strict boolean `approved` + `request_id` + `review_id` + constant-time `digest` & `confirmation` verification.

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
const REVIEW_TTL_SECS: u64 = 900;

#[derive(Clone, Debug)]
pub struct BootstrapDefaults {
    pub runtime_platform: String,
    pub database_placement: String,
    pub deployment_mode: String,
    pub region: String,
    pub release_hub_url: String,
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
            "aca" | "container-apps" => String::from("container-apps"),
            _ => String::from("aks"),
        };
        let raw_db = std::env::var("FDAI_BOOTSTRAP_DATABASE")
            .unwrap_or_else(|_| String::from("postgres-flex"));
        let database_placement =
            validate_bootstrap_matrix(&runtime_platform, &raw_db, "production", &region)
                .map(|v| v.database_placement)
                .unwrap_or_else(|_| String::from("postgres-flex"));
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
        Self {
            runtime_platform,
            database_placement,
            deployment_mode,
            region,
            release_hub_url,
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
    message: String,
    runtime_platform: String,
    database_placement: String,
    deployment_mode: String,
    region: String,
    monthly_cost_ceiling: u64,
    release_hub_url: String,
    review: Option<Value>,
    review_id: Option<String>,
    review_nonce: Option<String>,
    review_expires_at_unix: Option<u64>,
    last_decision: Option<Value>,
}

struct BootstrapContext {
    hub: Arc<LifecycleHubState>,
    session: RwLock<BootstrapSessionState>,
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
        message: String::from("Select runtime (AKS or ACA) and same-region PostgreSQL placement (Managed or Self-hosted) to review an exact deployment plan."),
        runtime_platform: defaults.runtime_platform,
        database_placement: defaults.database_placement,
        deployment_mode: defaults.deployment_mode,
        region: defaults.region,
        monthly_cost_ceiling: 1500,
        release_hub_url: defaults.release_hub_url,
        review: None,
        review_id: None,
        review_nonce: None,
        review_expires_at_unix: None,
        last_decision: None,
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
        "" | "managed" | "postgres-flex" => "postgres-flex",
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

fn render_status_payload(s: &BootstrapSessionState, st: &LifecycleHubState) -> Value {
    json!({
        "phase": s.phase,
        "csrf_token": s.csrf_token,
        "request_id": s.request_id,
        "action": s.action,
        "error_code": Value::Null,
        "console_url": Value::Null,
        "message": s.message,
        "deployment_ready": false,
        "accounts": [],
        "hub_key_id": st.hub_key_id,
        "guided_profile": {
            "region": s.region,
            "runtime_platform": s.runtime_platform,
            "database_placement": s.database_placement,
            "deployment_mode": s.deployment_mode,
            "monthly_cost_ceiling": s.monthly_cost_ceiling,
            "artifact_source": "hub",
            "release_hub_url": s.release_hub_url,
            "approval_mode": "continuous",
            "trust_configured": true,
            "same_region_colocation": true
        },
        "supported_matrix": {
            "runtimes": ["aks", "container-apps"],
            "databases": {
                "aks": ["postgres-flex", "postgres-aks"],
                "container-apps": ["postgres-flex", "postgres-aca"]
            },
            "deployment_modes": ["production", "test"]
        },
        "review": s.review,
        "last_decision": s.last_decision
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

async fn handle_setup_api_status(State(ctx): State<Arc<BootstrapContext>>, headers: HeaderMap) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) {
        return json_resp(status, &json!({"error": code}));
    }
    let Ok(guard) = ctx.session.read() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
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

    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };

    match action {
        "configure" | "install" => {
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
            let db = payload
                .get("database_placement")
                .and_then(Value::as_str)
                .unwrap_or("postgres-flex");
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
            guard.runtime_platform = sel.runtime_platform.clone();
            guard.database_placement = sel.database_placement.clone();
            guard.deployment_mode = sel.deployment_mode.clone();
            guard.region = sel.region.clone();
            guard.action = Some(action.to_string());

            if action == "install" {
                let created_unix = now_unix_secs();
                let nonce = generate_hex_random(16);
                let details = build_bootstrap_plan_details(&sel, &guard.release_hub_url);
                let digest_input = format!(
                    "{}|{}|{}|{}|{}|{}|{}",
                    sel.runtime_platform,
                    sel.database_placement,
                    sel.deployment_mode,
                    sel.region,
                    guard.release_hub_url,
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
        "reset" => {
            guard.phase = String::from("idle");
            guard.action = None;
            guard.request_id = None;
            guard.review = None;
            guard.review_id = None;
            guard.review_nonce = None;
            guard.review_expires_at_unix = None;
            guard.message = String::from("Bootstrap setup reset. Select your runtime and database placement to begin.");
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        "accounts" | "inspect" | "resume" | "login" => {
            guard.action = Some(action.to_string());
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

    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    let Some(review) = guard.review.clone() else {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "no_pending_review"}));
    };
    if let Some(exp) = guard.review_expires_at_unix {
        if now_unix_secs() > exp {
            guard.review = None;
            guard.review_id = None;
            guard.review_nonce = None;
            guard.review_expires_at_unix = None;
            guard.phase = String::from("idle");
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

    guard.last_decision = Some(json!({
        "approved": approved,
        "request_id": expected_req_id,
        "review_id": expected_rev_id,
        "digest": expected_digest,
        "runtime_platform": guard.runtime_platform,
        "database_placement": guard.database_placement,
        "region": guard.region,
    }));
    guard.review = None;
    guard.review_id = None;
    guard.review_nonce = None;
    guard.review_expires_at_unix = None;
    if approved {
        guard.phase = String::from("working");
        guard.message = format!(
            "Approved exact plan ({} + {} in {}). Execute with local Azure CLI credentials via fdaictl or deploy-console-azure.sh.",
            guard.runtime_platform, guard.database_placement, guard.region
        );
    } else {
        guard.phase = String::from("idle");
        guard.message = String::from("Deployment plan declined. No Azure changes were applied.");
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

pub fn build_bootstrap_routes_with_defaults(
    hub: Arc<LifecycleHubState>,
    defaults: BootstrapDefaults,
) -> Router<Arc<LifecycleHubState>> {
    let ctx = Arc::new(BootstrapContext {
        hub,
        session: RwLock::new(new_bootstrap_session(defaults)),
    });
    Router::new()
        .route("/setup", get(handle_setup_index))
        .route("/setup/", get(handle_setup_index))
        .route("/setup/setup.css", get(handle_setup_css))
        .route("/setup/setup.js", get(handle_setup_js))
        .route("/setup/api/status", get(handle_setup_api_status))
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
            vec![("x-fdai-csrf", csrf)],
            Some(r#"{"action":"install","payload":{"runtime_platform":"container-apps","database_placement":"postgres-aca","region":"koreacentral","deployment_mode":"test"}}"#.to_string()),
        )
        .await;
        assert_eq!(st_ok2, StatusCode::OK);
        let rev_json2: Value = serde_json::from_slice(&rev_bytes2).unwrap();
        assert_ne!(rev_json2["review"]["digest"].as_str().unwrap(), digest);

        srv.abort();
    }
}
