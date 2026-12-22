//! Lifecycle Hub local Bootstrap UI (`/setup`) and 2x2 same-region deployment matrix API
//! (`/setup/api/status`, `/setup/api/actions`, `/setup/api/decisions`).
//!
//! Enforces:
//! - 2x2 same-region runtime/database compatibility (`aks`/`container-apps` x `postgres-flex`/`postgres-aks`/`postgres-aca`),
//! - `Sec-Fetch-Site: cross-site` rejection + Same-Origin + loopback Host boundary + constant-time CSRF,
//! - 128-bit cryptographic review nonce + 15-minute expiry TTL + no silent review overwrite (`409 review_already_pending`),
//! - Strict boolean `approved` + `request_id` + `review_id` + constant-time `digest` & `confirmation` verification.

use crate::hub_bootstrap_exec::{
    build_bootstrap_telemetry_with_permissions, build_inspect_summary,
    build_rollback_plan_payload_with_target_and_app, classify_bootstrap_failure,
    extract_verified_console_url, prepare_exec_spec_with_target, prepare_lifecycle_hub_exec_spec,
    probe_active_azure_accounts, probe_active_azure_accounts_with_preference, probe_local_toolchain,
    is_live_bootstrap_execute_enabled, probe_workstation_azure_accounts, run_az_login_interactive,
    run_exec_spec_with_serial,
    sync_hub_entra_from_account, write_ephemeral_stencil_profile_file, BootstrapExecTarget,
    BootstrapExecutionRecord, LifecycleHubExecTarget, DEFAULT_EXEC_TIMEOUT_SECS,
};
use crate::hub_bootstrap_permissions::{
    probe_azure_bootstrap_permissions, verify_privileged_handoff, AzurePermissionsProbe,
    HandoffVerificationResult,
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

pub use crate::hub_bootstrap_naming::{
    append_naming_cli_args, fixed_azure_resources, fixed_azure_resources_with_network,
    format_equivalent_cli_naming_suffix, parse_and_validate_naming_convention,
    planned_resources_digest_input, planned_resources_to_json, resolve_planned_resources,
    resolve_planned_resources_with_network, validate_arm_name_for_key, NamingConvention,
    PlannedResourceName,
};
pub use crate::hub_bootstrap_validation::{
    build_bootstrap_plan_details, build_bootstrap_plan_details_with_network,
    build_bootstrap_plan_details_with_network_profile, build_bootstrap_plan_details_with_target,
    build_hub_entra_handoff_payload, build_lifecycle_hub_plan_details,
    default_lifecycle_hub_app_name, default_lifecycle_hub_resource_group,
    default_resource_group_name, validate_azure_resource_group, validate_azure_subscription_id,
    validate_bootstrap_edition, validate_bootstrap_lang, validate_install_target,
    validate_network_access_mode, validate_optional_cidr_list, validate_optional_hub_app_name,
    validate_optional_hub_image, validate_optional_operator_scope, validate_optional_uuid,
    validate_optional_uuid_list, validate_private_dns_mode, validate_release_channel,
    validate_release_version, validate_vnet_cidr, validate_vnet_cidr_for_network_mode,
    validate_vnet_name,
};

#[derive(Clone, Debug)]
pub struct BootstrapDefaults {
    pub runtime_platform: String,
    pub database_placement: String,
    pub deployment_mode: String,
    pub region: String,
    pub resource_group: Option<String>,
    pub vnet_name: Option<String>,
    pub vnet_cidr: Option<String>,
    pub network_access_mode: String,
    pub private_dns_mode: String,
    pub private_dns_resource_group: Option<String>,
    pub console_allowed_cidrs: Option<String>,
    pub release_hub_url: String,
    pub release_version: Option<String>,
    pub release_channel: Option<String>,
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
        let resource_group = std::env::var("FDAI_BOOTSTRAP_RESOURCE_GROUP")
            .ok()
            .and_then(|s| validate_azure_resource_group(&s).ok())
            .filter(|s| !s.is_empty());
        let vnet_name = std::env::var("FDAI_BOOTSTRAP_VNET_NAME")
            .ok()
            .and_then(|s| validate_vnet_name(&s).ok())
            .filter(|s| !s.is_empty());
        let vnet_cidr = std::env::var("FDAI_BOOTSTRAP_VNET_CIDR")
            .ok()
            .and_then(|s| validate_vnet_cidr(&s).ok())
            .filter(|s| !s.is_empty());
        let net_defaults = network::load_network_defaults_from_env();
        let release_version = std::env::var("FDAI_BOOTSTRAP_RELEASE_VERSION")
            .or_else(|_| std::env::var("FDAI_RELEASE_VERSION"))
            .ok()
            .and_then(|s| validate_release_version(&s).ok())
            .filter(|s| !s.is_empty());
        let release_channel = std::env::var("FDAI_BOOTSTRAP_RELEASE_CHANNEL")
            .or_else(|_| std::env::var("FDAI_RELEASE_CHANNEL"))
            .ok()
            .and_then(|s| validate_release_channel(&s).ok())
            .filter(|s| !s.is_empty());
        Self {
            runtime_platform,
            database_placement,
            deployment_mode,
            region,
            resource_group,
            vnet_name,
            vnet_cidr,
            network_access_mode: net_defaults.network_access_mode,
            private_dns_mode: net_defaults.private_dns_mode,
            private_dns_resource_group: net_defaults.private_dns_resource_group,
            console_allowed_cidrs: net_defaults.console_allowed_cidrs,
            release_hub_url,
            release_version,
            release_channel,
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
    install_target: String,
    hub_app_name: Option<String>,
    hub_image: Option<String>,
    hub_entra_tenant_id: Option<String>,
    hub_entra_client_id: Option<String>,
    hub_entra_operator_scope: Option<String>,
    hub_entra_operator_ids: Option<String>,
    hub_entra_bound: bool,
    runtime_platform: String,
    database_placement: String,
    deployment_mode: String,
    region: String,
    resource_group: Option<String>,
    vnet_name: Option<String>,
    vnet_cidr: Option<String>,
    network_access_mode: String,
    private_dns_mode: String,
    private_dns_resource_group: Option<String>,
    console_allowed_cidrs: Option<String>,
    console_entra_app_id: Option<String>,
    naming: NamingConvention,
    monthly_cost_ceiling: u64,
    release_hub_url: String,
    release_version: Option<String>,
    release_channel: Option<String>,
    live_catalog_releases: Vec<Value>,
    live_catalog_fetched_at_unix: u64,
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
    permissions_probe: Option<AzurePermissionsProbe>,
    handoff_verification: Option<HandoffVerificationResult>,
    execution: Option<BootstrapExecutionRecord>,
}

impl BootstrapSessionState {
    fn active_subscription(&self) -> (Option<String>, Option<String>) {
        let sub_id = self
            .accounts
            .first()
            .and_then(|a| a.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let sub_name = self
            .accounts
            .first()
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        (sub_id, sub_name)
    }

    fn effective_resource_group_for(
        &self,
        runtime_platform: &str,
        region: &str,
        subscription_id: Option<&str>,
    ) -> (String, &'static str, String) {
        let default_rg = if self.install_target == "lifecycle-hub" {
            default_lifecycle_hub_resource_group(region, subscription_id)
        } else {
            default_resource_group_name(runtime_platform, region, subscription_id)
        };
        if let Some(custom) = self
            .resource_group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if custom != default_rg {
                return (custom.to_string(), "custom", default_rg);
            }
        }
        (default_rg.clone(), "auto", default_rg)
    }

    fn effective_hub_app_name(&self, region: &str, subscription_id: Option<&str>) -> String {
        self.hub_app_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default_lifecycle_hub_app_name(region, subscription_id))
    }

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
        install_target: String::from("console"),
        hub_app_name: None,
        hub_image: None,
        hub_entra_tenant_id: None,
        hub_entra_client_id: None,
        hub_entra_operator_scope: None,
        hub_entra_operator_ids: None,
        hub_entra_bound: false,
        runtime_platform: defaults.runtime_platform,
        database_placement: defaults.database_placement,
        deployment_mode: defaults.deployment_mode,
        region: defaults.region,
        resource_group: defaults.resource_group,
        vnet_name: defaults.vnet_name,
        vnet_cidr: defaults.vnet_cidr,
        network_access_mode: defaults.network_access_mode,
        private_dns_mode: defaults.private_dns_mode,
        private_dns_resource_group: defaults.private_dns_resource_group,
        console_allowed_cidrs: defaults.console_allowed_cidrs,
        console_entra_app_id: None,
        naming: NamingConvention::default(),
        monthly_cost_ceiling: 1500,
        release_hub_url: defaults.release_hub_url,
        release_version: defaults.release_version,
        release_channel: defaults.release_channel,
        live_catalog_releases: Vec::new(),
        live_catalog_fetched_at_unix: 0,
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
        permissions_probe: None,
        handoff_verification: None,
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
    if s.accounts.is_empty() || (s.synced_from_entra && !matches_user) {
        s.accounts = probe_workstation_azure_accounts(Some(&sess.principal), Some(&sess.tenant_id));
        s.synced_from_entra = true;
    }
}

fn resolve_effective_release_hub_url(s: &BootstrapSessionState, st: &LifecycleHubState) -> String {
    st.data
        .read()
        .ok()
        .and_then(|guard| {
            if s.release_hub_url == DEFAULT_RELEASE_HUB_ENDPOINT
                && !guard.release_connection.endpoint.trim().is_empty()
            {
                Some(guard.release_connection.endpoint.clone())
            } else {
                None
            }
        })
        .unwrap_or_else(|| s.release_hub_url.clone())
}

fn render_status_payload(s: &BootstrapSessionState, st: &LifecycleHubState) -> Value {
    diagnostics::render_status_payload_impl(s, st)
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
        let (already_signed_in, exec_running) = ctx
            .session
            .read()
            .map(|g| {
                (
                    !g.accounts.is_empty(),
                    g.execution.as_ref().is_some_and(|e| e.status == "running"),
                )
            })
            .unwrap_or((false, false));
        if action == "login" && exec_running {
            return json_resp(
                StatusCode::CONFLICT,
                &json!({"error": "execution_already_running"}),
            );
        }
        let active_entra = ctx.hub.entra_session.read().ok().and_then(|g| g.clone());
        let pref_user = if action == "accounts" { None } else { active_entra.as_ref().map(|e| e.principal.as_str()) };
        let pref_tid = if action == "accounts" { req_tenant.as_deref() } else { req_tenant.as_deref().or_else(|| active_entra.as_ref().map(|e| e.tenant_id.as_str())) };
        let force_interactive = action == "login" && (use_dc || req_tenant.is_some() || already_signed_in);
        let probed = if force_interactive {
            Vec::new()
        } else {
            probe_active_azure_accounts_with_preference(pref_user, pref_tid).await
        };
        if action == "login" && (force_interactive || probed.is_empty()) {
            if let Ok(mut tg) = ctx.active_task.lock() {
                if let Some(prev) = tg.take() {
                    prev.abort();
                }
            }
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
                let perm_probe = if let Some(first) = refreshed.first() {
                    let sub_id = first.get("id").and_then(Value::as_str).unwrap_or("");
                    let user = first.get("user").and_then(Value::as_str);
                    probe_azure_bootstrap_permissions(sub_id, user).await
                } else {
                    None
                };
                if let Ok(mut s) = ctx_bg.session.write() {
                    s.accounts = refreshed; s.synced_from_entra = false; s.permissions_probe = perm_probe; s.phase = String::from("idle");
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
        let perm_probe = if let Some(first) = probed.first() {
            let sub_id = first.get("id").and_then(Value::as_str).unwrap_or("");
            let user = first.get("user").and_then(Value::as_str);
            probe_azure_bootstrap_permissions(sub_id, user).await
        } else {
            None
        };
        let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
        guard.action = Some(action.to_string()); guard.accounts = probed; guard.synced_from_entra = false; guard.permissions_probe = perm_probe; guard.error_code = None;
        guard.message = if guard.accounts.is_empty() { String::from("No active Azure CLI subscription detected locally. Run `az login` and refresh.") }
            else if action == "login" { guard.push_log("info", "login", "Synced active Azure subscription with Lifecycle Hub session."); String::from("Signed in. Review the active subscription and choose AKS or ACA.") }
            else { guard.push_log("info", "accounts", "Refreshed active read-only Azure CLI subscription."); String::from("Active Azure subscription refreshed.") };
        return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
    }

    if action == "verify_handoff" {
        return diagnostics::handle_verify_handoff_action(&ctx).await;
    }
    if action == "resume" {
        let had_execution = ctx.session.read().map(|g| g.execution.is_some()).unwrap_or(false);
        let live_accounts = if had_execution { probe_active_azure_accounts().await } else { Vec::new() };
        if let Some(first) = live_accounts.first() { sync_hub_entra_from_account(&ctx.hub, first); }
        let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
        if !live_accounts.is_empty() {
            let prev_user = guard.accounts.first().and_then(|a| a.get("user")).and_then(Value::as_str).map(str::to_string);
            let new_user = live_accounts.first().and_then(|a| a.get("user")).and_then(Value::as_str).map(str::to_string);
            if prev_user.as_deref().map(str::to_ascii_lowercase) != new_user.as_deref().map(str::to_ascii_lowercase) {
                guard.permissions_probe = None;
                if let Some(ref nu) = new_user { guard.push_log("info", "resume", &format!("Synced active Azure CLI identity on resume: {nu}.")); }
            }
            guard.accounts = live_accounts;
            guard.synced_from_entra = false;
        }
        guard.action = Some(String::from("resume")); guard.phase = String::from("idle"); guard.request_id = None; guard.error_code = None;
        guard.review = None; guard.review_id = None; guard.review_nonce = None; guard.review_expires_at_unix = None;
        guard.handoff_verification = None;
        guard.message = String::from("Retained setup session resumed. Review the active target and choose Deploy to generate a fresh plan.");
        guard.push_log("info", "resume", "Operator resumed bootstrap session for fresh plan review.");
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
            let install_target = match payload.get("install_target").and_then(Value::as_str) {
                Some(raw_target) => match validate_install_target(raw_target) {
                    Ok(valid) => valid,
                    Err(code) => {
                        return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                    }
                },
                None => guard.install_target.clone(),
            };
            let runtime = if install_target == "lifecycle-hub" {
                "container-apps"
            } else {
                payload
                    .get("runtime_platform")
                    .and_then(Value::as_str)
                    .unwrap_or(&guard.runtime_platform)
            };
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
            if let Some(rv_val) = payload.get("release_version") {
                if rv_val.is_null() {
                    guard.release_version = None;
                } else if let Some(raw_rv) = rv_val.as_str() {
                    match validate_release_version(raw_rv) {
                        Ok(valid_rv) => {
                            guard.release_version = if valid_rv.is_empty() { None } else { Some(valid_rv) };
                        }
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_release_version"}));
                }
            }
            if let Some(rc_val) = payload.get("release_channel") {
                if rc_val.is_null() {
                    guard.release_channel = None;
                } else if let Some(raw_rc) = rc_val.as_str() {
                    match validate_release_channel(raw_rc) {
                        Ok(valid_rc) => {
                            if valid_rc == "DEV" && !ctx.hub.dev_channel_enabled {
                                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "dev_channel_not_enabled"}));
                            }
                            guard.release_channel = if valid_rc.is_empty() { None } else { Some(valid_rc) };
                        }
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_release_channel"}));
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
            if let Some(raw_rg_val) = payload.get("resource_group") {
                if raw_rg_val.is_null() {
                    guard.resource_group = None;
                } else if let Some(raw_rg) = raw_rg_val.as_str() {
                    match validate_azure_resource_group(raw_rg) {
                        Ok(valid_rg) => {
                            guard.resource_group = if valid_rg.is_empty() { None } else { Some(valid_rg) };
                        }
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    }
                } else {
                    return json_resp(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &json!({"error": "invalid_resource_group"}),
                    );
                }
            }
            for (key, slot_is_name) in [("vnet_name", true), ("vnet_cidr", false)] {
                if let Some(v) = payload.get(key) {
                    let parsed = if v.is_null() {
                        Ok(String::new())
                    } else if let Some(raw) = v.as_str() {
                        if slot_is_name { validate_vnet_name(raw) } else { validate_vnet_cidr(raw) }
                    } else {
                        Err(if slot_is_name { "invalid_vnet_name" } else { "invalid_vnet_cidr" })
                    };
                    match parsed {
                        Ok(val) => {
                            let val = if val.is_empty() { None } else { Some(val) };
                            if slot_is_name { guard.vnet_name = val } else { guard.vnet_cidr = val }
                        }
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    }
                }
            }
            if let Err(code) =
                network::apply_network_target_fields(&mut guard, &payload, &sel.runtime_platform)
            {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
            if let Some(raw_naming) = payload.get("naming") {
                if raw_naming.is_null() {
                    guard.naming = NamingConvention::default();
                } else {
                    match parse_and_validate_naming_convention(raw_naming) {
                        Ok(valid_naming) => {
                            guard.naming = valid_naming;
                        }
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    }
                }
            }
            if let Err(code) = always_on::apply_hub_target_fields(&mut guard, &payload) {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
            if let Some(raw_app) = payload.get("console_entra_app_id") {
                if raw_app.is_null() {
                    guard.console_entra_app_id = None;
                } else if let Some(s) = raw_app.as_str() {
                    match crate::hub_bootstrap_validation::validate_optional_uuid(s, "invalid_console_entra_app_id") {
                        Ok(valid) => {
                            guard.console_entra_app_id = if valid.is_empty() { None } else { Some(valid) };
                        }
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_console_entra_app_id"}));
                }
            }
            guard.install_target = install_target.clone();
            guard.runtime_platform = sel.runtime_platform.clone();
            guard.database_placement = sel.database_placement.clone();
            guard.deployment_mode = sel.deployment_mode.clone();
            guard.region = sel.region.clone();
            guard.action = Some(action.to_string());
            let (active_sub_id, active_sub_name) = guard.active_subscription();
            let requested_sub_id = match payload.get("subscription_id") {
                Some(val) if val.is_null() => None,
                Some(val) => {
                    let Some(raw_sub) = val.as_str() else {
                        return json_resp(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            &json!({"error": "invalid_subscription_id"}),
                        );
                    };
                    match validate_azure_subscription_id(raw_sub) {
                        Ok(valid) if !valid.is_empty() => Some(valid),
                        Ok(_) => None,
                        Err(code) => {
                            return json_resp(
                                StatusCode::UNPROCESSABLE_ENTITY,
                                &json!({"error": code}),
                            );
                        }
                    }
                }
                None => None,
            };
            let effective_sub_id = requested_sub_id.or(active_sub_id);
            let effective_sub_name = effective_sub_id
                .as_deref()
                .and_then(|sid| {
                    guard.accounts.iter().find_map(|a| {
                        let id = a.get("id").and_then(Value::as_str).map(str::trim)?;
                        if id == sid {
                            a.get("name")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                        } else {
                            None
                        }
                    })
                })
                .or(active_sub_name);
            let (mut effective_rg, mut rg_mode, default_rg) = guard.effective_resource_group_for(
                &sel.runtime_platform,
                &sel.region,
                effective_sub_id.as_deref(),
            );
            let planned_resources = resolve_planned_resources_with_network(
                &sel,
                effective_sub_id.as_deref(),
                guard.resource_group.as_deref(),
                guard.vnet_name.as_deref(),
                guard.vnet_cidr.as_deref(),
                &guard.network_access_mode,
                &guard.naming,
            );
            if let Some(bad) = planned_resources.iter().find(|r| !r.valid) {
                return json_resp(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &json!({
                        "error": bad.error.as_deref().unwrap_or("invalid_azure_resource_name"),
                        "resource_key": bad.key,
                        "resource_name": bad.name,
                    }),
                );
            }
            if guard.naming.is_custom_active() {
                if let Some(rg_row) = planned_resources.iter().find(|r| r.key == "resource_group") {
                    effective_rg = rg_row.name.clone();
                    rg_mode = "custom";
                }
            }
            let effective_vnet_name = if guard.naming.is_custom_active() {
                planned_resources
                    .iter()
                    .find(|r| r.key == "vnet")
                    .map(|r| r.name.clone())
                    .or_else(|| guard.vnet_name.clone())
            } else {
                guard.vnet_name.clone()
            };
            let log_msg = format!(
                "Configured target runtime={} db={} region={} resource_group={} vnet={} cidr={} edition={}",
                sel.runtime_platform,
                sel.database_placement,
                sel.region,
                effective_rg,
                guard.vnet_name.as_deref().unwrap_or("auto"),
                guard.vnet_cidr.as_deref().unwrap_or("auto/24"),
                guard.edition
            );
            guard.push_log("info", action, &log_msg);

            if action == "install" {
                let created_unix = now_unix_secs();
                let nonce = generate_hex_random(16);
                let effective_release_hub_url = resolve_effective_release_hub_url(&guard, &ctx.hub);
                let effective_hub_app_name =
                    guard.effective_hub_app_name(&sel.region, effective_sub_id.as_deref());
                let is_hub_target = guard.install_target == "lifecycle-hub";
                let mut details = if is_hub_target {
                    build_lifecycle_hub_plan_details(
                        &sel.region,
                        &sel.database_placement,
                        &effective_rg,
                        rg_mode,
                        &effective_hub_app_name,
                        effective_sub_name.as_deref(),
                        &effective_release_hub_url,
                        guard.hub_image.as_deref(),
                        guard.hub_entra_tenant_id.as_deref(),
                        guard.hub_entra_client_id.as_deref(),
                    )
                } else {
                    let mut d = build_bootstrap_plan_details_with_network_profile(
                        &sel,
                        &effective_rg,
                        rg_mode,
                        effective_sub_name.as_deref(),
                        &effective_release_hub_url,
                        effective_vnet_name.as_deref(),
                        guard.vnet_cidr.as_deref(),
                        &guard.network_access_mode,
                        &guard.private_dns_mode,
                        guard.private_dns_resource_group.as_deref(),
                        guard.console_allowed_cidrs.as_deref(),
                    );
                    let cli_naming_suffix = format_equivalent_cli_naming_suffix(&guard.naming);
                    if let Some(last) = d.last_mut() {
                        if last.starts_with("Equivalent CLI:") {
                            if let Some(ref rv) = guard.release_version {
                                last.push_str(&format!(" --release-version {rv}"));
                            }
                            if let Some(ref rc) = guard.release_channel {
                                last.push_str(&format!(" --channel {rc}"));
                            }
                            if !cli_naming_suffix.is_empty() {
                                last.push_str(&cli_naming_suffix);
                            }
                        }
                    }
                    if let Some(ref rv) = guard.release_version {
                        let ch_label = guard
                            .release_channel
                            .as_deref()
                            .map(|c| format!(" [{c}]"))
                            .unwrap_or_default();
                        let insert_at = d.len().saturating_sub(1);
                        d.insert(insert_at, format!("Release version: v{rv}{ch_label}"));
                    }
                    d
                };
                let _ = &mut details;
                let stencil_hash = guard
                    .stencil_profile_json
                    .as_deref()
                    .map(|s| sha256_hex(s.as_bytes()))
                    .unwrap_or_else(|| String::from("none"));
                let effective_tenant_id = effective_sub_id.as_deref().and_then(|id| {
                    guard.accounts.iter()
                        .find(|account| account.get("subscription_id").and_then(Value::as_str) == Some(id))
                        .and_then(|account| account.get("tenant_id").and_then(Value::as_str))
                        .map(str::to_owned)
                });
                let planned_digest_part = planned_resources_digest_input(&planned_resources);
                let digest_input = format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    guard.install_target,
                    sel.runtime_platform,
                    sel.database_placement,
                    sel.deployment_mode,
                    sel.region,
                    effective_sub_id.as_deref().unwrap_or(""),
                    effective_tenant_id.as_deref().unwrap_or(""),
                    effective_rg,
                    effective_hub_app_name,
                    guard.hub_image.as_deref().unwrap_or(""),
                    guard.hub_entra_tenant_id.as_deref().unwrap_or(""),
                    guard.hub_entra_client_id.as_deref().unwrap_or(""),
                    effective_release_hub_url,
                    guard.release_version.as_deref().unwrap_or(""),
                    guard.release_channel.as_deref().unwrap_or(""),
                    guard.edition,
                    guard.default_lang,
                    stencil_hash,
                    created_unix,
                    nonce,
                    effective_vnet_name.as_deref().unwrap_or(""),
                    guard.vnet_cidr.as_deref().unwrap_or(""),
                    guard.network_access_mode,
                    guard.private_dns_mode,
                    guard.private_dns_resource_group.as_deref().unwrap_or(""),
                    guard.console_allowed_cidrs.as_deref().unwrap_or(""),
                    format!(
                        "{}|{}|{}",
                        guard.naming.digest_fragment(),
                        planned_digest_part,
                        guard.console_entra_app_id.as_deref().unwrap_or("")
                    )
                );
                let digest = format!("sha256:{}", sha256_hex(digest_input.as_bytes()));
                let req_id = format!("req-{}", &sha256_hex(digest.as_bytes())[..12]);
                let rev_id = format!("rev-{}", &digest[7..19]);
                let confirm_phrase = if is_hub_target {
                    format!("DEPLOY lifecycle-hub {}", sel.database_placement)
                } else {
                    format!("DEPLOY {} {}", sel.runtime_platform, sel.database_placement)
                };
                let review_title = if is_hub_target {
                    let storage_label = if sel.database_placement == "postgres-flex" {
                        "PostgreSQL Flexible Server"
                    } else {
                        "Azure Files durable state"
                    };
                    format!("Deploy Always-on Lifecycle Hub (ACA / {storage_label})")
                } else {
                    format!("Deploy FDAI Console ({} / {})", sel.runtime_platform, sel.database_placement)
                };
                let expires_unix = created_unix.saturating_add(REVIEW_TTL_SECS);
                let expires_rfc3339 = format_unix_rfc3339(expires_unix);
                guard.request_id = Some(req_id.clone());
                guard.review_id = Some(rev_id.clone());
                guard.review_nonce = Some(nonce);
                guard.phase = String::from("review");
                guard.message = if is_hub_target {
                    format!(
                        "Review the exact always-on Lifecycle Hub plan (ACA in {} / {}) before approval.",
                        sel.region, effective_rg
                    )
                } else {
                    format!(
                        "Review the exact same-region deployment plan ({} + {} in {} / {}) before approval.",
                        sel.runtime_platform, sel.database_placement, sel.region, effective_rg
                    )
                };
                guard.review_expires_at_unix = Some(expires_unix);
                guard.review = Some(json!({
                    "id": rev_id,
                    "digest": digest,
                    "title": review_title,
                    "confirmation_required": confirm_phrase,
                    "expires_at": expires_rfc3339,
                    "details": details,
                    "naming": guard.naming,
                    "planned_resources": planned_resources_to_json(&planned_resources),
                    "fixed_resources": fixed_azure_resources_with_network(&sel, &guard.network_access_mode),
                    "network_whitelist": diagnostics::build_session_network_whitelist(&guard, &ctx.hub, &sel, &effective_rg, effective_vnet_name.as_deref(), &effective_hub_app_name, &planned_resources, false),
                    "target": {
                        "install_target": guard.install_target,
                        "hub_app_name": effective_hub_app_name,
                        "hub_image": guard.hub_image,
                        "hub_entra_tenant_id": guard.hub_entra_tenant_id,
                        "hub_entra_client_id": guard.hub_entra_client_id,
                        "hub_entra_operator_scope": guard.hub_entra_operator_scope,
                        "hub_entra_operator_ids": guard.hub_entra_operator_ids,
                        "subscription_id": effective_sub_id,
                        "tenant_id": effective_tenant_id,
                        "subscription_name": effective_sub_name,
                        "resource_group": effective_rg,
                        "default_resource_group": default_rg,
                        "resource_group_mode": rg_mode,
                        "region": sel.region,
                        "runtime_platform": sel.runtime_platform,
                        "database_placement": sel.database_placement,
                        "deployment_mode": sel.deployment_mode,
                        "edition": guard.edition,
                        "release_hub_url": effective_release_hub_url,
                        "release_version": guard.release_version,
                        "release_channel": guard.release_channel,
                        "vnet_name": effective_vnet_name,
                        "vnet_cidr": guard.vnet_cidr,
                        "network_access_mode": guard.network_access_mode,
                        "private_dns_mode": guard.private_dns_mode,
                        "private_dns_resource_group": guard.private_dns_resource_group,
                        "console_allowed_cidrs": guard.console_allowed_cidrs,
                        "console_entra_app_id": guard.console_entra_app_id,
                    },
                }));
                let plan_log = format!(
                    "Prepared plan ({}: {} + {}, mode={}, region={}, net={}).",
                    guard.install_target,
                    sel.runtime_platform,
                    sel.database_placement,
                    sel.deployment_mode,
                    sel.region,
                    guard.network_access_mode
                );
                guard.push_log("info", "plan", &plan_log);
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
                guard.push_log("warn", "cancel", "Bootstrap execution cancelled by operator.");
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
                guard.last_failure_diagnosis = None;
                guard.handoff_verification = None;
                guard.execution = None;
                guard.message = String::from("Bootstrap setup reset. Select your runtime and database placement to begin.");
                guard.push_log("info", "reset", "Bootstrap setup session reset by operator.");
            }
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        "inspect" => {
            let summary = build_inspect_summary(&guard.phase, &guard.runtime_platform, &guard.database_placement, &guard.region, guard.accounts.len(), guard.execution.as_ref());
            guard.action = Some(String::from("inspect")); guard.message = summary.clone(); guard.push_log("info", "inspect", &summary);
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
        "bind_hub_entra" => always_on::handle_bind_hub_entra(&ctx, guard, &payload),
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
    let enrollment = match body.get("installation_serial") {
        None => None,
        Some(Value::String(serial)) if approved && live_apply_requested && is_live_bootstrap_execute_enabled() => {
            let Ok(serial) = crate::customer_enrollment::normalize_private_serial(serial) else {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_installation_serial"}));
            };
            let Some(tenant) = review.pointer("/target/tenant_id").and_then(Value::as_str)
                .filter(|tenant| !tenant.is_empty()) else {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "customer_enrollment_tenant_missing"}));
            };
            if review.pointer("/target/subscription_id").and_then(Value::as_str).is_none_or(str::is_empty) {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "customer_enrollment_subscription_missing"}));
            }
            Some((serial, tenant.to_owned()))
        }
        Some(_) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "customer_enrollment_requires_live_approval"})),
    };

    let decision_req_id = expected_req_id.to_string();
    let decision_rev_id = expected_rev_id.to_string();
    let decision_digest = expected_digest.to_string();
    let decision_runtime = guard.runtime_platform.clone();
    let decision_db = guard.database_placement.clone();
    let decision_region = guard.region.clone();
    let (active_sub_id, _) = guard.active_subscription();
    let decision_sub_id = review
        .get("target")
        .and_then(|t| t.get("subscription_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(active_sub_id);
    let decision_rg = review
        .get("target")
        .and_then(|t| t.get("resource_group"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            guard
                .effective_resource_group_for(&decision_runtime, &decision_region, decision_sub_id.as_deref())
                .0
        });
    let decision_vnet_name = review
        .get("target")
        .and_then(|t| t.get("vnet_name"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let decision_vnet_cidr = review
        .get("target")
        .and_then(|t| t.get("vnet_cidr"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let decision_net = network::extract_decision_network_fields(&review, &guard);
    let decision_naming: NamingConvention = review
        .get("naming")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_else(|| guard.naming.clone());
    let decision_planned: Vec<PlannedResourceName> = review
        .get("planned_resources")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let decision_release_hub_url = review
        .get("target")
        .and_then(|t| t.get("release_hub_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| resolve_effective_release_hub_url(&guard, &ctx.hub));

    let decision_release_version = review
        .get("target")
        .and_then(|t| t.get("release_version"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| guard.release_version.clone());
    let decision_release_channel = review
        .get("target")
        .and_then(|t| t.get("release_channel"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| guard.release_channel.clone());
    let decision_console_entra_app_id = review
        .get("target")
        .and_then(|t| t.get("console_entra_app_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| guard.console_entra_app_id.clone());

    guard.last_decision = Some(json!({
        "approved": approved,
        "request_id": decision_req_id,
        "review_id": decision_rev_id,
        "digest": decision_digest,
        "runtime_platform": decision_runtime,
        "database_placement": decision_db,
        "region": decision_region,
        "subscription_id": decision_sub_id,
        "resource_group": decision_rg,
        "vnet_name": decision_vnet_name,
        "vnet_cidr": decision_vnet_cidr,
        "network_access_mode": decision_net.network_access_mode,
        "private_dns_mode": decision_net.private_dns_mode,
        "private_dns_resource_group": decision_net.private_dns_resource_group,
        "console_allowed_cidrs": decision_net.console_allowed_cidrs,
        "release_hub_url": decision_release_hub_url,
        "release_version": decision_release_version,
        "release_channel": decision_release_channel,
    }));
    guard.review = None;
    guard.review_id = None;
    guard.review_nonce = None;
    guard.review_expires_at_unix = None;
    guard.error_code = None;

    if !approved {
        guard.phase = String::from("idle"); guard.request_id = None; guard.action = None;
        guard.message = String::from("Deployment plan declined. No Azure changes were applied.");
        guard.push_log("info", "decision", "Deployment plan declined by operator.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_plan_declined", &decision_rev_id);
        return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
    }

    let decision_edition = guard.edition.clone();
    let decision_lang = guard.default_lang.clone();
    let hub_fields = always_on::extract_decision_hub_fields(&review, &guard);
    let decision_install_target = hub_fields.install_target;
    let decision_hub_entra_inline = hub_fields.entra_inline;
    let job_id = format!("job-{}", generate_hex_random(6));
    let ephemeral_stencil_path = if decision_install_target == "lifecycle-hub" {
        None
    } else {
        match guard.stencil_profile_json.as_deref() {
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
        }
    };
    guard.last_failure_diagnosis = None;
    guard.handoff_verification = None;
    record_bootstrap_audit(&ctx.hub, "bootstrap_plan_approved", &decision_rev_id);
    let exec_spec_res = if decision_install_target == "lifecycle-hub" {
        prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
            region: &decision_region,
            database_placement: &decision_db,
            subscription_id: decision_sub_id.as_deref(),
            resource_group: Some(&decision_rg),
            hub_app_name: hub_fields.hub_app_name.as_deref(),
            hub_image: hub_fields.hub_image.as_deref(),
            release_hub_url: Some(&decision_release_hub_url),
            entra_tenant_id: hub_fields.entra_tid.as_deref(),
            entra_client_id: hub_fields.entra_cid.as_deref(),
            entra_operator_scope: hub_fields.entra_scope.as_deref(),
            entra_operator_ids: hub_fields.entra_oids.as_deref(),
            bind_entra_only: false,
            live_apply_requested,
        })
    } else {
        prepare_exec_spec_with_target(&BootstrapExecTarget {
            runtime_platform: &decision_runtime,
            database_placement: &decision_db,
            region: &decision_region,
            subscription_id: decision_sub_id.as_deref(),
            resource_group: Some(&decision_rg),
            vnet_name: decision_vnet_name.as_deref(),
            vnet_cidr: decision_vnet_cidr.as_deref(),
            network_access_mode: Some(&decision_net.network_access_mode),
            private_dns_mode: Some(&decision_net.private_dns_mode),
            private_dns_resource_group: decision_net.private_dns_resource_group.as_deref(),
            console_allowed_cidrs: decision_net.console_allowed_cidrs.as_deref(),
            console_entra_app_id: decision_console_entra_app_id.as_deref(),
            naming: Some(&decision_naming),
            planned_resources: Some(&decision_planned),
            release_hub_url: Some(&decision_release_hub_url),
            release_version: decision_release_version.as_deref(),
            release_channel: decision_release_channel.as_deref(),
            edition: Some(&decision_edition),
            default_lang: Some(&decision_lang),
            stencil_profile_path: ephemeral_stencil_path.as_deref(),
            live_apply_requested,
        })
    };
    match exec_spec_res {
        Ok(mut spec) => {
            let preview = format!("{} {}", spec.script_path.display(), spec.argv.join(" "));
            let serial = if let Some((serial, tenant)) = enrollment {
                spec.argv.extend(["--enroll-serial-stdin".into(), tenant]);
                Some(serial)
            } else {
                None
            };
            let started_at = format_unix_rfc3339(now_unix_secs());
            guard.phase = String::from("working");
            guard.deployment_ready = false;
            guard.console_url = None;
            guard.message = if spec.dry_run {
                format!(
                    "Approved exact plan ({decision_runtime} + {decision_db} in {decision_region} / {decision_rg}). Running bounded dry-run preflight ({job_id})."
                )
            } else {
                format!(
                    "Approved exact plan ({decision_runtime} + {decision_db} in {decision_region} / {decision_rg}). Executing Azure deployment ({job_id})."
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
                resource_group: Some(decision_rg.clone()),
                started_at,
                finished_at: None,
                exit_code: None,
                command_preview: preview,
                console_url: None,
                error_code: None,
                log_tail: String::new(),
            });
            guard.push_log(
                "info",
                "execute",
                &format!(
                    "Started {} execution ({}: {} + {}, region={}, job={}).",
                    if spec.dry_run { "dry-run" } else { "live" },
                    decision_install_target,
                    decision_runtime,
                    decision_db,
                    decision_region,
                    job_id
                ),
            );
            record_bootstrap_audit(&ctx.hub, "bootstrap_exec_started", &job_id);
            let payload_resp = render_status_payload(&guard, &ctx.hub);
            drop(guard);

            let ctx_bg = Arc::clone(&ctx);
            let job_id_bg = job_id.clone();
            let cleanup_stencil = ephemeral_stencil_path.clone();
            let handle = tokio::spawn(async move {
                if !spec.dry_run {
                    let live_accounts = probe_active_azure_accounts().await;
                    if let Some(first) = live_accounts.first() {
                        sync_hub_entra_from_account(&ctx_bg.hub, first);
                        let live_user = first.get("user").and_then(Value::as_str).unwrap_or("unknown");
                        let live_sub = first.get("id").and_then(Value::as_str).unwrap_or("unknown");
                        if let Ok(mut s) = ctx_bg.session.write() {
                            let prev_user = s.accounts.first().and_then(|a| a.get("user")).and_then(Value::as_str).map(str::to_string);
                            if let Some(ref pu) = prev_user {
                                if !pu.eq_ignore_ascii_case(live_user) {
                                    s.push_log("warn", "execute", &format!("Active Azure CLI identity is '{live_user}' (previously displayed '{pu}'); synced session to active CLI identity."));
                                    s.permissions_probe = None;
                                }
                            }
                            s.push_log("info", "execute", &format!("Executing deployment with active Azure CLI identity: {live_user} (subscription={live_sub})."));
                            s.accounts = live_accounts;
                            s.synced_from_entra = false;
                        }
                    }
                }
                let (code, log_tail, err_code) =
                    run_exec_spec_with_serial(&spec, DEFAULT_EXEC_TIMEOUT_SECS, serial).await;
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
                                if decision_install_target == "lifecycle-hub" {
                                    s.hub_entra_bound = decision_hub_entra_inline;
                                    s.message = if decision_hub_entra_inline {
                                        format!("Always-on Lifecycle Hub verified ready with Entra operator auth in {decision_region}.")
                                    } else {
                                        format!("Always-on Lifecycle Hub verified ready in {decision_region}. Complete Phase 2 Entra operator auth handoff below.")
                                    };
                                } else {
                                    s.message = format!(
                                        "Deployment verified ready ({decision_runtime} + {decision_db} in {decision_region})."
                                    );
                                }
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
                            let is_handoff_pause = failure_diag.as_ref().is_some_and(|d| d.is_handoff);
                            s.phase = String::from(if is_handoff_pause { "blocked" } else { "failed" });
                            s.deployment_ready = false;
                            s.error_code = if is_handoff_pause {
                                failure_diag.as_ref().map(|d| d.category.clone()).or(err_code)
                            } else {
                                err_code
                            };
                            if let Some(ref diag) = failure_diag {
                                s.last_failure_diagnosis = serde_json::to_value(diag).ok();
                                let mut diag_log = format!(
                                    "{} classified as {} (retryable={}): {}",
                                    if is_handoff_pause { "Admin handoff checkpoint" } else { "Failure" },
                                    diag.category,
                                    diag.retryable,
                                    diag.remediation
                                );
                                if let Some(ref detail) = diag.error_detail {
                                    diag_log.push_str(&format!("\nDetail: {detail}"));
                                }
                                s.push_log(if is_handoff_pause { "warn" } else { "error" }, "execute", &diag_log);
                                s.message = if is_handoff_pause {
                                    format!(
                                        "Admin handoff required ({}): {}",
                                        diag.category, diag.remediation
                                    )
                                } else {
                                    format!(
                                        "Bootstrap execution failed (exit_code={code}, category={}): {}",
                                        diag.category, diag.remediation
                                    )
                                };
                            } else {
                                s.message = format!(
                                    "Bootstrap execution failed (exit_code={code}). Inspect execution log tail before resuming."
                                );
                            }
                            record_bootstrap_audit(
                                &ctx_bg.hub,
                                if is_handoff_pause { "bootstrap_handoff_required" } else { "bootstrap_exec_failed" },
                                &job_id_bg,
                            );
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
            guard.push_log(
                "error",
                "execute",
                &format!("Local executor blocked before launch ({code})."),
            );
            record_bootstrap_audit(&ctx.hub, "bootstrap_exec_blocked", code);
            json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
        }
    }
}

#[path = "hub_bootstrap_always_on.rs"]
mod always_on;
#[path = "hub_bootstrap_diagnostics.rs"]
mod diagnostics;
#[path = "hub_bootstrap_network.rs"]
mod network;
#[path = "hub_bootstrap_support_log.rs"]
mod support_log;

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
        .route("/setup/api/releases", get(diagnostics::handle_setup_api_releases))
        .route("/setup/api/naming/preview", post(diagnostics::handle_setup_api_naming_preview))
        .route("/setup/api/preflight", get(diagnostics::handle_setup_api_preflight))
        .route("/setup/api/logs", get(diagnostics::handle_setup_api_logs))
        .route("/setup/api/support-log", get(support_log::handle_setup_api_support_log))
        .route("/setup/api/rollback-plan", get(diagnostics::handle_setup_api_rollback_plan))
        .route("/setup/api/abort", post(diagnostics::handle_setup_api_abort))
        .route("/setup/api/actions", post(handle_setup_api_actions))
        .route("/setup/api/decisions", post(handle_setup_api_decisions))
        .with_state(ctx)
}

pub fn build_bootstrap_routes(hub: Arc<LifecycleHubState>) -> Router<Arc<LifecycleHubState>> {
    build_bootstrap_routes_with_defaults(hub, BootstrapDefaults::from_env())
}

#[cfg(test)]
#[path = "hub_bootstrap_tests.rs"]
mod tests;
