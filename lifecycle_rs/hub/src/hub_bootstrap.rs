// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lifecycle Hub local Bootstrap UI (`/setup`) and 2x2 same-region deployment matrix API
//! (`/setup/api/status`, `/setup/api/actions`, `/setup/api/decisions`).
//!
//! Enforces:
//! - 2x2 same-region runtime/database compatibility (`aks`/`container-apps` x `postgres-flex`/`postgres-aks`/`postgres-aca`),
//! - `Sec-Fetch-Site: cross-site` rejection + Same-Origin + loopback Host boundary + constant-time CSRF,
//! - 128-bit cryptographic review nonce + 15-minute expiry TTL + no silent review overwrite (`409 review_already_pending`),
//! - Strict boolean `approved` + `request_id` + `review_id` + constant-time `digest` & `confirmation` verification.

use crate::hub_bootstrap_exec::{
    account_identity_key, append_resume_stage_to_spec, build_bootstrap_telemetry_with_permissions,
    build_inspect_summary, build_rollback_plan_payload_with_target_and_app,
    classify_bootstrap_failure, deploy_stages_for_target, deploy_stages_json,
    extract_verified_console_url, find_deploy_stage, init_stage_timings,
    is_live_bootstrap_execute_enabled, is_managed_identity_account, prepare_exec_spec_with_target,
    prepare_lifecycle_hub_exec_spec, probe_active_azure_accounts,
    probe_active_azure_accounts_with_preference, probe_local_toolchain,
    probe_workstation_azure_accounts, resolve_failed_stage, run_az_login_interactive,
    run_az_login_managed_identity, run_exec_spec_with_serial,
    stages_before, sync_hub_entra_from_account, validate_managed_identity_id,
    validate_resume_stage, write_ephemeral_stencil_profile_guard, BootstrapExecTarget,
    BootstrapExecutionRecord, LifecycleHubExecTarget, StageProgressEvent,
    DEFAULT_EXEC_TIMEOUT_SECS,
};
use crate::hub_bootstrap_permissions::{
    probe_azure_bootstrap_permissions_for_target, verify_privileged_handoff_with_context,
    AzurePermissionsProbe, HandoffVerificationResult,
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
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::sync::{Arc, RwLock};

const SETUP_INDEX_HTML: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/index.html");
const SETUP_CSS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/setup.css");
const SETUP_JS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/setup.js");
const SETUP_DIAGRAM_JS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/network-diagram.js");
const SETUP_DOCUMENT_JS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/install-document.js");
const MAX_SETUP_BODY_BYTES: usize = 32 * 1024;
const MAX_STENCIL_UPLOAD_BYTES: usize = 256 * 1024;
const MAX_STENCIL_ACTION_BODY_BYTES: usize = 300 * 1024;
const MAX_LOG_RING_ENTRIES: usize = 500;
pub(super) const REVIEW_TTL_SECS: u64 = 900;

/// Redacts sensitive credentials, bearer tokens, SAS signatures, passwords, and PEM keys
/// from bootstrap diagnostic logs before persisting to the in-memory ring buffer.
#[must_use]
pub fn redact_bootstrap_log_line(raw: &str) -> String {
    let mut s = raw.replace('\r', "");
    if s.len() > 2048 {
        let mut end = 2048;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    crate::hub_bootstrap_exec::redact_multiline_secrets(
        &s,
        "[REDACTED]",
        "[REDACTED_PRIVATE_KEY_MATERIAL]",
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
pub use crate::hub_bootstrap_egress::EgressProfile;
pub use crate::hub_bootstrap_ai_model::AiModelMode;
pub use crate::hub_bootstrap_observe::ObserveProfile;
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
    pub resource_tags: std::collections::BTreeMap<String, String>,
    pub vnet_name: Option<String>,
    pub vnet_cidr: Option<String>,
    pub network_access_mode: String,
    pub private_dns_mode: String,
    pub private_dns_resource_group: Option<String>,
    pub console_allowed_cidrs: Option<String>,
    pub egress: EgressProfile,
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
            .unwrap_or_else(|| String::from("koreacentral"));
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
        let resource_tags = match std::env::var("FDAI_AZURE_TAGS") {
            Ok(raw) => crate::hub_bootstrap_tags::parse_resource_tags_str(&raw).unwrap_or_default(),
            Err(_) => crate::hub_bootstrap_tags::default_resource_tags(),
        };
        Self {
            runtime_platform,
            database_placement,
            deployment_mode,
            region,
            resource_group,
            resource_tags,
            vnet_name,
            vnet_cidr,
            network_access_mode: net_defaults.network_access_mode,
            private_dns_mode: net_defaults.private_dns_mode,
            private_dns_resource_group: net_defaults.private_dns_resource_group,
            console_allowed_cidrs: net_defaults.console_allowed_cidrs,
            egress: net_defaults.egress,
            release_hub_url,
            release_version,
            release_channel,
            edition,
            default_lang,
        }
    }
}

pub fn validate_release_hub_url(raw: &str) -> Result<String, &'static str> {
    network::validate_release_hub_url_strict(raw)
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
    /// Enabled subscriptions of the signed-in identity in the active tenant. The active one is first.
    subscriptions: Vec<Value>,
    /// VNets of the last hub search. The support log masks their names.
    found_hub_vnets: Vec<hub_discovery::HubVnet>,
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
    resource_tags: std::collections::BTreeMap<String, String>,
    vnet_name: Option<String>,
    vnet_cidr: Option<String>,
    network_access_mode: String,
    private_dns_mode: String,
    private_dns_resource_group: Option<String>,
    console_allowed_cidrs: Option<String>,
    egress: EgressProfile,
    observe: ObserveProfile,
    ai_model: AiModelMode,
    /// Network settings that the Hub was started with. A new installation starts from them again.
    start_network: StartNetwork,
    console_entra_app_id: Option<String>,
    console_owner_id: Option<String>,
    naming: NamingConvention,
    monthly_cost_ceiling: u64,
    release_hub_url: String,
    release_version: Option<String>,
    release_channel: Option<String>,
    live_catalog_releases: Vec<Value>,
    azure_facts: azure_facts::AzureFacts,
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
    retained_plan: Option<resume::RetainedExecutionPlan>,
    execution: Option<BootstrapExecutionRecord>,
    /// Phase-2 Entra bind job (own record; never replaces the deploy `execution`).
    bind_execution: Option<BootstrapExecutionRecord>,
    /// Network test job and the last read-only and live network results.
    network_test: network_test::NetworkTestState,
    /// Last successful Dry Run. A new plan with the same values keeps it.
    dry_run: Option<dry_run::DryRunRecord>,
    /// Subscription explicitly requested for the plan (overrides the CLI default account).
    requested_subscription_id: Option<String>,
    /// Dedicated random salt for support-log pseudonyms (never the CSRF token).
    support_log_salt: String,
    restored_checkpoint: Option<checkpoint::RestoredCheckpointMeta>,
    saved_names: saved_names::SavedNames,
    /// `resource_group`, `vnet_name` and `naming` belong to `install_target`. These belong to the other one.
    other_target_names: target_names::TargetNames,
    global_names: global_names::GlobalNames,
    session_generation: u64,
}

impl BootstrapSessionState {
    fn is_busy(&self) -> bool {
        self.phase == "working"
            || self
                .execution
                .as_ref()
                .is_some_and(|e| matches!(e.status.as_str(), "running" | "still_running"))
            || self.bind_execution.as_ref().is_some_and(|e| e.status == "running")
            || self.network_test.is_running()
    }

    /// Clears completed-deployment run artifacts (phase, request_id, console_url, execution,
    /// review, decision) while keeping the current target configuration intact.
    fn clear_completed_run_state(&mut self) {
        self.phase = String::from("idle");
        self.request_id = None;
        self.deployment_ready = false;
        self.console_url = None;
        self.hub_entra_bound = false;
        self.error_code = None;
        self.review = None;
        self.review_id = None;
        self.review_nonce = None;
        self.review_expires_at_unix = None;
        self.last_decision = None;
        self.last_failure_diagnosis = None;
        self.handoff_verification = None;
        self.retained_plan = None;
        self.execution = None;
        self.bind_execution = None;
        self.network_test = network_test::NetworkTestState::default();
        self.dry_run = None;
        self.restored_checkpoint = None;
    }

    /// Clears per-environment target overrides so a fresh installation or account switch never
    /// inherits the previous environment's RG, VNet, Entra IDs, naming, Hub settings, or stencil.
    fn clear_per_environment_target_overrides(&mut self) {
        self.last_decision = None;
        self.requested_subscription_id = None;
        self.install_target = String::from("console");
        self.resource_group = None;
        self.vnet_name = None;
        self.vnet_cidr = None;
        // A Hub that was started for private networks must not plan a public Console here.
        let start = self.start_network.clone();
        self.network_access_mode = start.network_access_mode;
        self.private_dns_mode = start.private_dns_mode;
        self.private_dns_resource_group = start.private_dns_resource_group;
        self.console_allowed_cidrs = start.console_allowed_cidrs;
        self.egress = start.egress;
        self.permissions_probe = None;
        self.observe = ObserveProfile::default();
        self.ai_model = AiModelMode::default();
        self.network_test = network_test::NetworkTestState::default();
        self.dry_run = None;
        self.console_entra_app_id = None;
        self.console_owner_id = None;
        self.naming = NamingConvention::default();
        self.other_target_names = target_names::TargetNames::default();
        self.saved_names.restored = false;
        self.hub_app_name = None;
        self.hub_image = None;
        self.hub_entra_tenant_id = None;
        self.hub_entra_client_id = None;
        self.hub_entra_operator_scope = None;
        self.hub_entra_operator_ids = None;
        self.stencil_profile_json = None;
        self.stencil_profile_summary = None;
    }

    /// Clears completed-deployment artifacts and per-environment overrides when transitioning
    /// out of `phase == "ready"` into a fresh sign-in so stale state never leaks across tenants
    /// or locks Step 2.
    fn clear_completed_session_if_ready(&mut self) {
        // An administrator may finish the Console sign-in days later, so its plan survives a new sign-in.
        if (self.phase != "ready" && !self.deployment_ready) || resume::sign_in_unfinished(self) {
            return;
        }
        self.clear_completed_run_state();
        self.clear_per_environment_target_overrides();
    }

    /// Subscription requested for the retained plan or the pending configuration, if any.
    fn requested_or_plan_subscription(&self) -> Option<String> {
        self.retained_plan
            .as_ref()
            .and_then(|p| p.subscription_id.clone())
            .or_else(|| self.requested_subscription_id.clone())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Subscription every probe / handoff / bind must target: plan or requested subscription,
    /// else the active Azure CLI account. Name is resolved from known accounts when possible.
    fn target_subscription(&self) -> (Option<String>, Option<String>) {
        let (active_id, active_name) = self.active_subscription();
        let Some(requested) = self.requested_or_plan_subscription() else {
            return (active_id, active_name);
        };
        let name = accounts::find_subscription(self, &requested).and_then(|(_, name)| name);
        (Some(requested), name)
    }

    fn bump_generation(&mut self) -> u64 {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.session_generation
    }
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
    active_task_seq: std::sync::atomic::AtomicU64,
    active_task: std::sync::Mutex<Option<(u64, tokio::task::JoinHandle<()>)>>,
    checkpoint_path: Option<std::path::PathBuf>,
    checkpoint_io_lock: Arc<std::sync::Mutex<()>>,
    #[cfg(test)]
    test_script_override: Option<(std::path::PathBuf, bool)>,
}

impl BootstrapContext {
    fn next_task_id(&self) -> u64 {
        self.active_task_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            .wrapping_add(1)
    }

    fn set_active_task(&self, task_id: u64, handle: tokio::task::JoinHandle<()>) {
        if let Ok(mut tg) = self.active_task.lock() {
            if let Some((_, prev)) = tg.replace((task_id, handle)) {
                prev.abort();
            }
        }
    }

    fn clear_active_task_if_matches(&self, task_id: u64) {
        if let Ok(mut tg) = self.active_task.lock() {
            if tg.as_ref().is_some_and(|(id, _)| *id == task_id) {
                *tg = None;
            }
        }
    }

    fn abort_active_task(&self) {
        if let Ok(mut tg) = self.active_task.lock() {
            if let Some((_, prev)) = tg.take() {
                prev.abort();
            }
        }
    }
}

// Without a secure random source there is no safe token, so setup must not continue.
#[allow(clippy::panic)]
fn generate_hex_random(num_bytes: usize) -> String {
    let mut bytes = vec![0u8; num_bytes];
    let rng = SystemRandom::new();
    if let Err(err) = rng.fill(&mut bytes) {
        panic!("system CSPRNG unavailable for bootstrap token generation: {err:?}");
    }
    let mut out = String::with_capacity(num_bytes * 2);
    for b in bytes {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
    }
    out
}

#[derive(Clone, Debug)]
struct StartNetwork {
    network_access_mode: String,
    private_dns_mode: String,
    private_dns_resource_group: Option<String>,
    console_allowed_cidrs: Option<String>,
    egress: EgressProfile,
}

impl StartNetwork {
    fn from_defaults(defaults: &BootstrapDefaults) -> Self {
        Self {
            network_access_mode: defaults.network_access_mode.clone(),
            private_dns_mode: defaults.private_dns_mode.clone(),
            private_dns_resource_group: defaults.private_dns_resource_group.clone(),
            console_allowed_cidrs: defaults.console_allowed_cidrs.clone(),
            egress: defaults.egress.clone(),
        }
    }
}

fn new_bootstrap_session(defaults: BootstrapDefaults) -> BootstrapSessionState {
    let start_network = StartNetwork::from_defaults(&defaults);
    BootstrapSessionState {
        csrf_token: generate_hex_random(32),
        phase: String::from("idle"),
        action: None,
        request_id: None,
        error_code: None,
        console_url: None,
        deployment_ready: false,
        accounts: Vec::new(),
        subscriptions: Vec::new(),
        found_hub_vnets: Vec::new(),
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
        resource_tags: defaults.resource_tags,
        vnet_name: defaults.vnet_name,
        vnet_cidr: defaults.vnet_cidr,
        network_access_mode: defaults.network_access_mode,
        private_dns_mode: defaults.private_dns_mode,
        private_dns_resource_group: defaults.private_dns_resource_group,
        console_allowed_cidrs: defaults.console_allowed_cidrs,
        egress: defaults.egress,
        observe: ObserveProfile::default(),
        ai_model: AiModelMode::default(),
        start_network,
        console_entra_app_id: None,
        console_owner_id: None,
        naming: NamingConvention::default(),
        monthly_cost_ceiling: 1500,
        release_hub_url: defaults.release_hub_url,
        release_version: defaults.release_version,
        release_channel: defaults.release_channel,
        live_catalog_releases: Vec::new(),
        azure_facts: azure_facts::AzureFacts::default(),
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
        retained_plan: None,
        execution: None,
        bind_execution: None,
        network_test: network_test::NetworkTestState::default(),
        dry_run: None,
        requested_subscription_id: None,
        support_log_salt: generate_hex_random(32),
        restored_checkpoint: None,
        saved_names: saved_names::SavedNames::default(),
        other_target_names: target_names::TargetNames::default(),
        global_names: global_names::GlobalNames::default(),
        session_generation: 1,
    }
}

fn record_bootstrap_audit(hub: &LifecycleHubState, action: &str, subject: &str) {
    if let Ok(mut data) = hub.data.write() {
        LifecycleHubState::append_audit(&mut data, action, "bootstrap-local", subject);
    }
}

#[must_use]
pub fn is_valid_azure_region(region: &str) -> bool {
    fdai_contracts::azure_naming::azure_region_short_name(region).is_ok()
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



// The error is the finished HTTP response, returned once per rejected request.
#[allow(clippy::result_large_err)]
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

// The error is the finished HTTP response, returned once per rejected request.
#[allow(clippy::result_large_err)]
async fn read_setup_json_with_limit(
    req: Request,
    max_bytes: usize,
) -> Result<(HeaderMap, Map<String, Value>, usize), Response> {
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
    let bytes = to_bytes(req.into_body(), max_bytes.saturating_add(1))
        .await
        .map_err(|_| json_resp(StatusCode::PAYLOAD_TOO_LARGE, &json!({"error": "body_too_large"})))?;
    if bytes.len() > max_bytes {
        return Err(json_resp(StatusCode::PAYLOAD_TOO_LARGE, &json!({"error": "body_too_large"})));
    }
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|_| json_resp(StatusCode::BAD_REQUEST, &json!({"error": "invalid_json"})))?;
    let Some(obj) = parsed.as_object() else {
        return Err(json_resp(StatusCode::BAD_REQUEST, &json!({"error": "json_object_required"})));
    };
    Ok((headers, obj.clone(), bytes.len()))
}

// The error is the finished HTTP response, returned once per rejected request.
#[allow(clippy::result_large_err)]
async fn read_setup_json(req: Request) -> Result<(HeaderMap, Map<String, Value>), Response> {
    let (headers, obj, _) = read_setup_json_with_limit(req, MAX_SETUP_BODY_BYTES).await?;
    Ok((headers, obj))
}

fn sync_accounts_with_hub_entra(s: &mut BootstrapSessionState, hub: &LifecycleHubState) {
    let active = hub.entra_session.read().ok().and_then(|g| g.clone());
    let Some(sess) = active else {
        if s.synced_from_entra { accounts::apply_accounts(s, Vec::new(), Vec::new()); }
        return;
    };
    let matches_user = s.accounts.first().and_then(|a| a.get("user")).and_then(Value::as_str).is_some_and(|u| u.eq_ignore_ascii_case(&sess.principal));
    if s.accounts.is_empty() || (s.synced_from_entra && !matches_user) {
        let found = probe_workstation_azure_accounts(Some(&sess.principal), Some(&sess.tenant_id));
        let subscriptions = accounts::selectable_subscriptions(&found, &found);
        accounts::apply_accounts(s, found, subscriptions);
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

fn setup_script(source: &str) -> Response {
    build_response(StatusCode::OK, "application/javascript; charset=utf-8", source.as_bytes().to_vec(), &[])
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
    let (headers, body, raw_len) =
        match read_setup_json_with_limit(req, MAX_STENCIL_ACTION_BODY_BYTES).await {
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
    if raw_len > MAX_SETUP_BODY_BYTES {
        let is_stencil_action = matches!(action, "configure" | "install")
            && payload
                .get("stencil_profile_json")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty());
        if !is_stencil_action {
            return json_resp(
                StatusCode::PAYLOAD_TOO_LARGE,
                &json!({"error": "body_too_large"}),
            );
        }
    }

    if action == "accounts" || action == "login" {
        return accounts::handle_accounts_or_login_action(&ctx, action, &payload).await;
    }

    if action == "verify_handoff" {
        return diagnostics::handle_verify_handoff_action(&ctx, &payload).await;
    }
    if action == "register_providers" {
        return diagnostics::handle_register_providers_action(&ctx).await;
    }
    if action == "resume" {
        let skip_live_az_probe = {
            #[cfg(test)]
            {
                ctx.test_script_override.is_some()
            }
            #[cfg(not(test))]
            {
                false
            }
        };
        let had_execution = ctx.session.read().map(|g| g.execution.is_some()).unwrap_or(false);
        let live_accounts = if had_execution && !skip_live_az_probe {
            probe_active_azure_accounts().await
        } else {
            Vec::new()
        };
        let live_subscriptions = accounts::list_subscriptions(&live_accounts).await;
        if let Some(first) = live_accounts.first() { sync_hub_entra_from_account(&ctx.hub, first); }
        let (resp, ckpt_op) = {
            let Ok(mut guard) = ctx.session.write() else { return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})); };
            if !live_accounts.is_empty() {
                let prev_id = guard.accounts.first().and_then(account_identity_key);
                let new_id = live_accounts.first().and_then(account_identity_key);
                if prev_id.as_deref().map(str::to_ascii_lowercase) != new_id.as_deref().map(str::to_ascii_lowercase) {
                    guard.permissions_probe = None;
                    if let Some(ref nu) = new_id { guard.push_log("info", "resume", &format!("Synced active Azure CLI identity on resume: {nu}.")); }
                }
                accounts::apply_accounts(&mut guard, live_accounts, live_subscriptions);
            }
            resume::handle_resume_action(&ctx, guard, &payload)
        };
        ckpt_op.execute(&ctx).await;
        return resp;
    }

    if action == "kill_orphan" {
        let (resp, ckpt_op) = {
            let Ok(guard) = ctx.session.write() else {
                return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
            };
            stop::handle_kill_orphan_action(&ctx, guard)
        };
        ckpt_op.execute(&ctx).await;
        return resp;
    }
    if action == "forget_names" {
        return saved_names::handle_forget(&ctx);
    }
    if matches!(action, "reset" | "cancel") {
        let clear_target = payload
            .get("clear_target")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let (resp, ckpt_op) = {
            let Ok(guard) = ctx.session.write() else {
                return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
            };
            resume::handle_reset_or_cancel_action_with_options(&ctx, guard, action, clear_target)
        };
        ckpt_op.execute(&ctx).await;
        return resp;
    }

    let prefetched_tenant = match payload.get("subscription_id").and_then(Value::as_str) {
        Some(raw) if matches!(action, "configure" | "install") => {
            match validate_azure_subscription_id(raw) {
                Ok(sub) if !sub.is_empty() => {
                    let known = ctx
                        .session
                        .read()
                        .ok()
                        .and_then(|g| accounts::subscription_tenant(&g, &sub));
                    match known {
                        Some(t) => Some((sub, t)),
                        None => accounts::lookup_subscription_tenant(&sub).await.map(|t| (sub, t)),
                    }
                }
                _ => None,
            }
        }
        _ => None,
    };

    let (resp, ckpt_op) = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };

        match action {
            "configure" | "install" => {
                if guard.is_busy() {
                    return json_resp(
                        StatusCode::CONFLICT,
                        &json!({"error": "execution_already_running"}),
                    );
                }
                let mut next = guard.clone();
                if action == "install" {
                    let has_active_review = next.review.is_some()
                        && next.review_expires_at_unix.is_some_and(|exp| now_unix_secs() <= exp);
                    // The page may see an expired plan a little earlier than this server, so it names that plan.
                    let replaces = payload.get("replaces_review_id").and_then(Value::as_str);
                    let replaced = replaces.is_some() && replaces == next.review_id.as_deref();
                    if has_active_review && !replaced {
                        return json_resp(StatusCode::CONFLICT, &json!({"error": "review_already_pending"}));
                    }
                    next.last_decision = None;
                    next.last_failure_diagnosis = None;
                    next.deployment_ready = false;
                    next.console_url = None;
                    next.error_code = None;
                    next.execution = None;
                    next.bind_execution = None;
                    next.retained_plan = None;
                    next.handoff_verification = None;
                    next.restored_checkpoint = None;
                    next.hub_entra_bound = false;
                } else {
                    if next.phase == "ready" || next.deployment_ready {
                        next.clear_completed_run_state();
                    } else {
                        next.review = None;
                        next.review_id = None;
                        next.review_nonce = None;
                        next.review_expires_at_unix = None;
                    }
                }
                let install_target = match payload.get("install_target").and_then(Value::as_str) {
                    Some(raw_target) => match validate_install_target(raw_target) {
                        Ok(valid) => valid,
                        Err(code) => {
                            return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                        }
                    },
                    None => next.install_target.clone(),
                };
                if install_target == "console" && next.install_target == "lifecycle-hub" {
                    next.hub_app_name = None;
                    next.hub_image = None;
                    next.hub_entra_tenant_id = None;
                    next.hub_entra_client_id = None;
                    next.hub_entra_operator_scope = None;
                    next.hub_entra_operator_ids = None;
                } else if install_target == "lifecycle-hub" && next.install_target == "console" {
                    next.stencil_profile_json = None;
                    next.stencil_profile_summary = None;
                }
                next.select_install_target(&install_target);
            let runtime = if install_target == "lifecycle-hub" {
                "container-apps"
            } else {
                payload
                    .get("runtime_platform")
                    .and_then(Value::as_str)
                    .unwrap_or(&next.runtime_platform)
            };
            let default_db = if runtime.eq_ignore_ascii_case(&next.runtime_platform)
                && !next.database_placement.trim().is_empty()
            {
                next.database_placement.as_str()
            } else if runtime.eq_ignore_ascii_case("aca")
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
                .unwrap_or(&next.deployment_mode);
            let region = payload
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(&next.region);
            let sel = match validate_bootstrap_matrix(runtime, db, mode, region) {
                Ok(v) => v,
                Err(code) => {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                }
            };
            if let Some(raw_ed) = payload.get("edition").and_then(Value::as_str) {
                match validate_bootstrap_edition(raw_ed) {
                    Ok(valid_ed) => { next.edition = valid_ed; }
                    Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                }
            }
            if let Some(raw_lang) = payload.get("default_lang").and_then(Value::as_str) {
                match validate_bootstrap_lang(raw_lang) {
                    Ok(valid_lang) => { next.default_lang = valid_lang; }
                    Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                }
            }
            if let Some(rv_val) = payload.get("release_version") {
                if rv_val.is_null() {
                    next.release_version = None;
                } else if let Some(raw_rv) = rv_val.as_str() {
                    match validate_release_version(raw_rv) {
                        Ok(valid_rv) => { next.release_version = if valid_rv.is_empty() { None } else { Some(valid_rv) }; }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_release_version"}));
                }
            }
            if let Some(rc_val) = payload.get("release_channel") {
                if rc_val.is_null() {
                    next.release_channel = None;
                } else if let Some(raw_rc) = rc_val.as_str() {
                    match validate_release_channel(raw_rc) {
                        Ok(valid_rc) => {
                            if valid_rc == "DEV" && !ctx.hub.dev_channel_enabled {
                                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "dev_channel_not_enabled"}));
                            }
                            next.release_channel = if valid_rc.is_empty() { None } else { Some(valid_rc) };
                        }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_release_channel"}));
                }
            }
            if let Some(sp_val) = payload.get("stencil_profile_json") {
                if sp_val.is_null() {
                    next.stencil_profile_json = None;
                    next.stencil_profile_summary = None;
                } else if let Some(sp_raw) = sp_val.as_str() {
                    if sp_raw.trim().is_empty() {
                        next.stencil_profile_json = None;
                        next.stencil_profile_summary = None;
                    } else if sp_raw.len() > MAX_STENCIL_UPLOAD_BYTES {
                        return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "stencil_profile_too_large"}));
                    } else {
                        match fdai_contracts::console_menu_catalog::parse_stencil_profile_json(sp_raw) {
                            Ok(parsed) => {
                                let summary = fdai_contracts::console_menu_catalog::compute_profile_validation_summary(&parsed);
                                next.edition = parsed.stencil_id.clone();
                                next.stencil_profile_json = Some(sp_raw.to_string());
                                next.stencil_profile_summary = serde_json::to_value(&summary).ok();
                            }
                            Err(_) => {
                                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_stencil_profile_json"}));
                            }
                        }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_stencil_profile_json"}));
                }
            }
            if let Some(raw_rg_val) = payload.get("resource_group") {
                if raw_rg_val.is_null() {
                    next.resource_group = None;
                } else if let Some(raw_rg) = raw_rg_val.as_str() {
                    match validate_azure_resource_group(raw_rg) {
                        Ok(valid_rg) => { next.resource_group = if valid_rg.is_empty() { None } else { Some(valid_rg) }; }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_resource_group"}));
                }
            }
            if let Some(raw_tags_val) = payload.get("resource_tags") {
                match crate::hub_bootstrap_tags::parse_resource_tags_value(raw_tags_val) {
                    Ok(valid_tags) => { next.resource_tags = valid_tags; }
                    Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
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
                            if slot_is_name { next.vnet_name = val } else { next.vnet_cidr = val }
                        }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                }
            }
            if let Err(code) = network::apply_network_target_fields(&mut next, &payload, &sel.runtime_platform) {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
            match ObserveProfile::from_payload(&payload) {
                Ok(Some(observe)) => next.observe = observe,
                Ok(None) => {}
                Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
            }
            match AiModelMode::from_payload(&payload) {
                Ok(Some(ai_model)) => next.ai_model = ai_model,
                Ok(None) => {}
                Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
            }
            if action == "install" && next.network_access_mode != "public" {
                // The launcher may leave egress values for Step 2. A plan needs all of them.
                let code = if next.egress.egress_mode.is_none() {
                    Some("egress_mode_required")
                } else {
                    next.egress.cli_args(&next.network_access_mode).err()
                };
                if let Some(code) = code {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                }
            }
            if let Some(raw_naming) = payload.get("naming") {
                if raw_naming.is_null() {
                    next.naming = NamingConvention::default();
                } else {
                    match parse_and_validate_naming_convention(raw_naming) {
                        Ok(valid_naming) => { next.naming = valid_naming; }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                }
            } else if install_target == "lifecycle-hub" {
                next.naming = NamingConvention::default();
            }
            if let Err(code) = always_on::apply_hub_target_fields(&mut next, &payload) {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
            if let Some(raw_app) = payload.get("console_entra_app_id") {
                if raw_app.is_null() {
                    next.console_entra_app_id = None;
                } else if let Some(s) = raw_app.as_str() {
                    match crate::hub_bootstrap_validation::validate_optional_uuid(s, "invalid_console_entra_app_id") {
                        Ok(valid) => { next.console_entra_app_id = if valid.is_empty() { None } else { Some(valid) }; }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_console_entra_app_id"}));
                }
            }
            if let Some(raw_owner) = payload.get("console_owner_id") {
                if raw_owner.is_null() {
                    next.console_owner_id = None;
                } else if let Some(s) = raw_owner.as_str() {
                    match crate::hub_bootstrap_validation::validate_optional_console_owner(s) {
                        Ok(valid) => { next.console_owner_id = if valid.is_empty() { None } else { Some(valid) }; }
                        Err(code) => { return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})); }
                    }
                } else {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_console_owner"}));
                }
            }
            next.runtime_platform = sel.runtime_platform.clone();
            next.database_placement = sel.database_placement.clone();
            next.deployment_mode = sel.deployment_mode.clone();
            next.region = sel.region.clone();
            next.action = Some(action.to_string());
            if let Some(value) = payload.get("subscription_id") {
                if let Err((status, code)) = accounts::select_subscription(&mut next, value) {
                    return json_resp(status, &json!({"error": code}));
                }
            }
            accounts::void_checks_if_target_changed(&mut next, guard.target_subscription().0.as_deref());
            let (effective_sub_id, effective_sub_name) = next.target_subscription();
            let (mut effective_rg, mut rg_mode, default_rg) = next.effective_resource_group_for(
                &sel.runtime_platform,
                &sel.region,
                effective_sub_id.as_deref(),
            );
            let mut planned_resources = next.planned_resources(&sel, effective_sub_id.as_deref());
            next.ai_model.filter_planned(&mut planned_resources);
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
            if next.naming.is_custom_active() {
                if let Some(rg_row) = planned_resources.iter().find(|r| r.key == "resource_group") {
                    effective_rg = rg_row.name.clone();
                    rg_mode = "custom";
                }
            }
            let effective_vnet_name = if next.naming.is_custom_active() {
                planned_resources
                    .iter()
                    .find(|r| r.key == "vnet")
                    .map(|r| r.name.clone())
                    .or_else(|| next.vnet_name.clone())
            } else {
                next.vnet_name.clone()
            };
            let is_hub_target = next.install_target == "lifecycle-hub";
            let tag_layer = if is_hub_target { "ops-bootstrap" } else { "control-plane" };
            let base_tags = crate::hub_bootstrap_tags::fdai_base_tags(&sel.deployment_mode, &sel.region, tag_layer);
            let effective_tags = match crate::hub_bootstrap_tags::merge_fdai_base_tags(
                &base_tags,
                (!next.resource_tags.is_empty()).then_some(&next.resource_tags),
            ) {
                Ok(t) => t,
                Err(code) => {
                    return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
                }
            };
            let log_msg = format!(
                "Configured target subscription={} runtime={} db={} region={} resource_group={} vnet={} cidr={} edition={}",
                effective_sub_id.as_deref().unwrap_or("none"),
                sel.runtime_platform,
                sel.database_placement,
                sel.region,
                effective_rg,
                next.vnet_name.as_deref().unwrap_or("auto"),
                next.vnet_cidr.as_deref().unwrap_or("auto/24"),
                next.edition
            );
            next.push_log("info", action, &log_msg);
            let cfg_matrix_key = format!("{}|{}|{}", sel.runtime_platform, sel.database_placement, next.network_access_mode);
            if next.permissions_probe.as_ref().is_some_and(|p| {
                effective_sub_id
                    .as_deref()
                    .is_some_and(|sid| !p.subscription_id.eq_ignore_ascii_case(sid))
                    || p.probed_matrix_key.as_deref() != Some(cfg_matrix_key.as_str())
                    || (p.permission_scope.as_deref() != Some("subscription")
                        && p.probed_resource_group.as_deref() != Some(effective_rg.as_str()))
            }) {
                next.permissions_probe = None;
            }
            next.bump_generation();

            if action == "install" {
                let created_unix = now_unix_secs();
                let nonce = generate_hex_random(16);
                let effective_release_hub_url = resolve_effective_release_hub_url(&next, &ctx.hub);
                let effective_hub_app_name = next.effective_hub_app_name(&sel.region, effective_sub_id.as_deref());
                let mut details = if is_hub_target {
                    build_lifecycle_hub_plan_details(
                        &sel.region,
                        &sel.database_placement,
                        &effective_rg,
                        rg_mode,
                        &effective_hub_app_name,
                        effective_sub_name.as_deref(),
                        &effective_release_hub_url,
                        next.hub_image.as_deref(),
                        next.hub_entra_tenant_id.as_deref(),
                        next.hub_entra_client_id.as_deref(),
                    )
                } else {
                    let mut d = build_bootstrap_plan_details_with_network_profile(
                        &sel,
                        &effective_rg,
                        rg_mode,
                        effective_sub_name.as_deref(),
                        &effective_release_hub_url,
                        effective_vnet_name.as_deref(),
                        next.vnet_cidr.as_deref(),
                        &next.network_access_mode,
                        &next.private_dns_mode,
                        next.private_dns_resource_group.as_deref(),
                        next.console_allowed_cidrs.as_deref(),
                        &next.egress,
                    );
                    let insert_at = d.len().saturating_sub(1);
                    d.insert(insert_at, next.observe.plan_summary());
                    d.insert(insert_at + 1, next.ai_model.plan_summary());
                    let cli_naming_suffix = format_equivalent_cli_naming_suffix(&next.naming, &planned_resources);
                    if let Some(last) = d.last_mut() {
                        if last.starts_with("Equivalent CLI:") {
                            last.push_str(&next.observe.cli_suffix());
                            last.push_str(&next.ai_model.cli_suffix());
                            if let Some(ref rv) = next.release_version { last.push_str(&format!(" --release-version {rv}")); }
                            if let Some(ref rc) = next.release_channel { last.push_str(&format!(" --channel {rc}")); }
                            if !cli_naming_suffix.is_empty() { last.push_str(&cli_naming_suffix); }
                        }
                    }
                    if let Some(ref rv) = next.release_version {
                        let ch_label = next.release_channel.as_deref().map(|c| format!(" [{c}]")).unwrap_or_default();
                        let insert_at = d.len().saturating_sub(1);
                        d.insert(insert_at, format!("Release version: v{rv}{ch_label}"));
                    }
                    d
                };
                {
                    let tags_text = crate::hub_bootstrap_tags::format_resource_tags_input(&effective_tags);
                    let tags_cli = crate::hub_bootstrap_tags::format_equivalent_cli_tags_suffix(&effective_tags);
                    if let Some(last) = details.last_mut() {
                        if last.starts_with("Equivalent CLI:") {
                            if let Some(ref id) = effective_sub_id { last.push_str(&format!(" --subscription {id}")); }
                            last.push_str(&format!(" --mode {}", sel.deployment_mode));
                            if is_hub_target { last.push_str(&always_on::cli_suffix(&next, effective_vnet_name.as_deref(), &planned_resources)); }
                            last.push_str(&tags_cli);
                        }
                    }
                    let insert_at = details.len().saturating_sub(1);
                    details.insert(insert_at, format!("Azure resource tags: {tags_text}"));
                    if is_hub_target {
                        next.egress.describe_hub_plan(&next.network_access_mode, &mut details);
                    }
                }
                let stencil_hash = next.stencil_profile_json.as_deref().map(|s| sha256_hex(s.as_bytes())).unwrap_or_else(|| String::from("none"));
                let effective_tenant_id = effective_sub_id.as_deref().and_then(|id| {
                    accounts::subscription_tenant(&next, id).or_else(|| {
                        prefetched_tenant
                            .as_ref()
                            .filter(|(sub, _)| sub.eq_ignore_ascii_case(id))
                            .map(|(_, t)| t.clone())
                    })
                });
                let planned_digest_part = planned_resources_digest_input(&planned_resources);
                let policy_argv_overrides = if is_hub_target {
                    Vec::new()
                } else {
                    crate::hub_bootstrap_policy_inspector::policy_inspection_argv_overrides(
                        &sel.runtime_platform,
                        &sel.database_placement,
                        next.permissions_probe.as_ref().and_then(|p| p.policy_inspection.as_ref()),
                    )
                };
                if !policy_argv_overrides.is_empty() {
                    let insert_at = details.len().saturating_sub(1);
                    details.insert(
                        insert_at,
                        format!("Azure Policy-derived deploy options: {}", policy_argv_overrides.join(" ")),
                    );
                    if let Some(last) = details.last_mut() {
                        if last.starts_with("Equivalent CLI:") {
                            last.push(' ');
                            last.push_str(&policy_argv_overrides.join(" "));
                        }
                    }
                }
                let digest_input = format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    next.install_target,
                    sel.runtime_platform,
                    sel.database_placement,
                    sel.deployment_mode,
                    sel.region,
                    effective_sub_id.as_deref().unwrap_or(""),
                    effective_tenant_id.as_deref().unwrap_or(""),
                    effective_rg,
                    effective_hub_app_name,
                    next.hub_image.as_deref().unwrap_or(""),
                    next.hub_entra_tenant_id.as_deref().unwrap_or(""),
                    next.hub_entra_client_id.as_deref().unwrap_or(""),
                    next.hub_entra_operator_scope.as_deref().unwrap_or(""),
                    next.hub_entra_operator_ids.as_deref().unwrap_or(""),
                    effective_release_hub_url,
                    next.release_version.as_deref().unwrap_or(""),
                    next.release_channel.as_deref().unwrap_or(""),
                    next.edition,
                    next.default_lang,
                    stencil_hash,
                    created_unix,
                    nonce,
                    effective_vnet_name.as_deref().unwrap_or(""),
                    next.vnet_cidr.as_deref().unwrap_or(""),
                    next.network_access_mode,
                    next.private_dns_mode,
                    next.private_dns_resource_group.as_deref().unwrap_or(""),
                    next.console_allowed_cidrs.as_deref().unwrap_or(""),
                    next.console_owner_id.as_deref().unwrap_or(""),
                    next.naming.digest_fragment(),
                    planned_digest_part,
                    next.console_entra_app_id.as_deref().unwrap_or(""),
                    crate::hub_bootstrap_tags::resource_tags_digest_fragment(&effective_tags),
                    policy_argv_overrides.join(" "),
                    next.egress.cli_suffix(&next.network_access_mode),
                    next.observe.cli_suffix() + &next.ai_model.cli_suffix()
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
                    let storage_label = if sel.database_placement == "postgres-flex" { "PostgreSQL Flexible Server" } else { "Azure Files durable state" };
                    format!("Deploy Always-on Lifecycle Hub (ACA / {storage_label})")
                } else {
                    format!("Deploy FDAI Console ({} / {})", sel.runtime_platform, sel.database_placement)
                };
                let expires_unix = created_unix.saturating_add(REVIEW_TTL_SECS);
                let expires_rfc3339 = format_unix_rfc3339(expires_unix);
                next.request_id = Some(req_id);
                next.review_id = Some(rev_id.clone());
                next.review_nonce = Some(nonce);
                next.phase = String::from("review");
                next.message = if is_hub_target {
                    format!("Review the exact always-on Lifecycle Hub plan (ACA in {} / {}) before approval.", sel.region, effective_rg)
                } else {
                    format!("Review the exact same-region deployment plan ({} + {} in {} / {}) before approval.", sel.runtime_platform, sel.database_placement, sel.region, effective_rg)
                };
                next.review_expires_at_unix = Some(expires_unix);
                let mut review_target = json!({
                    "install_target": next.install_target,
                    "hub_app_name": effective_hub_app_name,
                    "hub_image": next.hub_image,
                    "hub_entra_tenant_id": next.hub_entra_tenant_id,
                    "hub_entra_client_id": next.hub_entra_client_id,
                    "hub_entra_operator_scope": next.hub_entra_operator_scope,
                    "hub_entra_operator_ids": next.hub_entra_operator_ids,
                    "subscription_id": effective_sub_id,
                    "tenant_id": effective_tenant_id,
                    "subscription_name": effective_sub_name,
                    "resource_group": effective_rg,
                    "resource_tags": next.resource_tags,
                    "effective_resource_tags": effective_tags,
                    "default_resource_group": default_rg,
                    "resource_group_mode": rg_mode,
                    "region": sel.region,
                    "runtime_platform": sel.runtime_platform,
                    "database_placement": sel.database_placement,
                    "deployment_mode": sel.deployment_mode,
                    "edition": next.edition,
                    "default_lang": next.default_lang,
                    "release_hub_url": effective_release_hub_url,
                    "release_version": next.release_version,
                    "release_channel": next.release_channel,
                    "vnet_name": effective_vnet_name,
                    "vnet_cidr": next.vnet_cidr,
                    "network_access_mode": next.network_access_mode,
                    "private_dns_mode": next.private_dns_mode,
                    "private_dns_resource_group": next.private_dns_resource_group,
                    "console_allowed_cidrs": next.console_allowed_cidrs,
                    "console_entra_app_id": next.console_entra_app_id,
                    "console_owner_id": next.console_owner_id,
                });
                next.egress.insert_into(&mut review_target);
                next.observe.insert_into(&mut review_target);
                review_target["ai_model"] = json!(next.ai_model);
                next.review = Some(json!({
                    "id": rev_id,
                    "digest": digest,
                    "title": review_title,
                    "confirmation_required": confirm_phrase,
                    "expires_at": expires_rfc3339,
                    "details": details,
                    "naming": next.naming,
                    "planned_resources": planned_resources_to_json(&planned_resources),
                    "fixed_resources": fixed_azure_resources_with_network(&sel, &next.network_access_mode),
                    "network_whitelist": diagnostics::build_session_network_whitelist(&next, &ctx.hub, &sel, &effective_rg, effective_vnet_name.as_deref(), &effective_hub_app_name, &planned_resources, false),
                    "target": review_target,
                    "policy_argv_overrides": policy_argv_overrides,
                }));
                let plan_log = format!(
                    "Prepared plan ({}: {} + {}, mode={}, region={}, net={}).",
                    next.install_target, sel.runtime_platform, sel.database_placement, sel.deployment_mode, sel.region, next.network_access_mode
                );
                next.push_log("info", "plan", &plan_log);
            } else {
                next.message = format!(
                    "Updated guided profile: {} + {} ({}) in {}.",
                    sel.runtime_platform, sel.database_placement, sel.deployment_mode, sel.region
                );
            }
            saved_names::remember(&mut next, action, &payload);
            *guard = next;
            let ckpt_op = if action == "install" {
                resume::CheckpointIoOp::Clear
            } else {
                resume::CheckpointIoOp::None
            };
            (json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub)), ckpt_op)
        }
        "inspect" => {
            let summary = build_inspect_summary(&guard.phase, &guard.runtime_platform, &guard.database_placement, &guard.region, guard.accounts.len(), guard.execution.as_ref());
            guard.action = Some(String::from("inspect")); guard.message = summary.clone(); guard.push_log("info", "inspect", &summary);
            (json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub)), resume::CheckpointIoOp::None)
        }
        "prepare_network" => (network_test::handle_prepare_network(&ctx, guard, &payload), resume::CheckpointIoOp::None),
        "bind_hub_entra" => (always_on::handle_bind_hub_entra(&ctx, guard, &payload), resume::CheckpointIoOp::None),
        _ => (json_resp(StatusCode::BAD_REQUEST, &json!({"error": "unsupported_setup_action"})), resume::CheckpointIoOp::None),
        }
    };
    ckpt_op.execute(&ctx).await;
    resp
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

    let (resp, ckpt_op) = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        if guard.is_busy() {
            return json_resp(
                StatusCode::CONFLICT,
                &json!({"error": "execution_already_running"}),
            );
        }
        let Some(review) = guard.review.clone() else {
            return json_resp(StatusCode::CONFLICT, &json!({"error": "no_pending_review"}));
        };
        if let Some(exp) = guard.review_expires_at_unix {
            // An expired plan can still be declined, so the operator can go back and edit it.
            if approved && now_unix_secs() > exp {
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
        let unproven_network = if approved && live_apply_requested {
            network_test::check_decision_gate(&ctx, &guard, &review).err()
        } else {
            None
        };
        if let Some(code) = unproven_network {
            if body.get("acknowledge_unverified_network").and_then(Value::as_bool) != Some(true) {
                return json_resp(StatusCode::CONFLICT, &json!({"error": code}));
            }
        }
        let installation_report = match body.get("installation_report") {
            None => None,
            Some(Value::Bool(report)) if approved => Some(*report),
            Some(_) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_installation_report"})),
        };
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
        let mut plan = resume::plan_from_review(&guard, &ctx.hub, &review, live_apply_requested);
        plan.installation_report = installation_report;
        let mut decision_record = json!({
            "approved": approved,
            "request_id": decision_req_id,
            "review_id": decision_rev_id,
            "digest": decision_digest,
            "runtime_platform": plan.runtime_platform,
            "database_placement": plan.database_placement,
            "region": plan.region,
            "subscription_id": plan.subscription_id,
            "resource_group": plan.resource_group,
            "resource_tags": plan.resource_tags,
            "vnet_name": plan.vnet_name,
            "vnet_cidr": plan.vnet_cidr,
            "network_access_mode": plan.network_access_mode,
            "private_dns_mode": plan.private_dns_mode,
            "private_dns_resource_group": plan.private_dns_resource_group,
            "console_allowed_cidrs": plan.console_allowed_cidrs,
            "release_hub_url": plan.release_hub_url,
            "release_version": plan.release_version,
            "release_channel": plan.release_channel,
        });
        plan.egress.insert_into(&mut decision_record);
        plan.observe.insert_into(&mut decision_record);
        decision_record["ai_model"] = json!(plan.ai_model);
        decision_record["installation_report"] = json!(plan.installation_report);
        guard.last_decision = Some(decision_record);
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

        record_bootstrap_audit(&ctx.hub, "bootstrap_plan_approved", &decision_rev_id);
        if unproven_network.is_some() {
            guard.push_log("warn", "decision", "The operator started the installation without a passed network test.");
            record_bootstrap_audit(&ctx.hub, "bootstrap_unproven_network_accepted", &decision_rev_id);
        }
        resume::launch_retained_execution(&ctx, guard, plan, "install", None, Vec::new(), enrollment)
    };
    ckpt_op.execute(&ctx).await;
    resp
}

#[path = "hub_bootstrap_always_on.rs"]
mod always_on;
#[path = "hub_bootstrap_console_access.rs"]
mod console_access;
#[path = "hub_bootstrap_console_owner.rs"]
mod console_owner;
#[path = "hub_bootstrap_diagnostics.rs"]
mod diagnostics;
#[path = "hub_bootstrap_dry_run.rs"]
mod dry_run;
#[path = "hub_bootstrap_observe_options.rs"]
mod observe_options;
#[path = "hub_bootstrap_hub_discovery.rs"]
mod hub_discovery;
#[path = "hub_bootstrap_network.rs"]
mod network;
#[path = "hub_bootstrap_network_test.rs"]
mod network_test;
#[path = "hub_bootstrap_live_log.rs"]
mod live_log;
#[path = "hub_bootstrap_checkpoint.rs"]
mod checkpoint;
#[path = "hub_bootstrap_saved_names.rs"]
mod saved_names;
#[path = "hub_bootstrap_target_names.rs"]
mod target_names;
#[path = "hub_bootstrap_global_names.rs"]
mod global_names;
#[path = "hub_bootstrap_resume.rs"]
mod resume;
#[path = "hub_bootstrap_support_log.rs"]
mod support_log;
#[path = "hub_bootstrap_run_log.rs"]
mod run_log;
#[path = "hub_bootstrap_accounts.rs"]
mod accounts;
#[path = "hub_bootstrap_azure_facts.rs"]
mod azure_facts;
#[path = "hub_bootstrap_lease.rs"]
mod lease;
#[path = "hub_bootstrap_stop.rs"]
mod stop;
#[path = "hub_bootstrap_finalize.rs"]
mod finalize;

pub fn build_bootstrap_routes_with_defaults(
    hub: Arc<LifecycleHubState>,
    defaults: BootstrapDefaults,
) -> Router<Arc<LifecycleHubState>> {
    build_bootstrap_routes_inner(
        hub,
        defaults,
        #[cfg(test)]
        None,
    )
}

#[cfg(test)]
pub(crate) fn build_bootstrap_routes_with_test_executor(
    hub: Arc<LifecycleHubState>,
    defaults: BootstrapDefaults,
    script_override: std::path::PathBuf,
    force_live: bool,
) -> Router<Arc<LifecycleHubState>> {
    build_bootstrap_routes_inner(hub, defaults, Some((script_override, force_live)))
}

fn build_bootstrap_routes_inner(
    hub: Arc<LifecycleHubState>,
    defaults: BootstrapDefaults,
    #[cfg(test)] test_script_override: Option<(std::path::PathBuf, bool)>,
) -> Router<Arc<LifecycleHubState>> {
    stop::install_shutdown_signal_handler();
    let checkpoint_path = checkpoint::resolve_checkpoint_path(&hub);
    let mut initial_session = new_bootstrap_session(defaults);
    checkpoint::hydrate_from_disk_if_present(&mut initial_session, checkpoint_path.as_deref());
    saved_names::attach(&mut initial_session, &hub, checkpoint_path.as_deref());
    let ctx = Arc::new(BootstrapContext {
        hub,
        session: RwLock::new(initial_session),
        active_task_seq: std::sync::atomic::AtomicU64::new(0),
        active_task: std::sync::Mutex::new(None),
        checkpoint_path,
        checkpoint_io_lock: Arc::new(std::sync::Mutex::new(())),
        #[cfg(test)]
        test_script_override,
    });
    // A checkpoint keeps the stages but not the Azure sign-in. Read it again after a restart, or the
    // page says that Azure is not connected while the managed identity still works.
    #[cfg(not(test))]
    if ctx.session.read().is_ok_and(|s| s.restored_checkpoint.is_some()) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let ctx = Arc::clone(&ctx);
            runtime.spawn(async move { finalize::sync_live_identity(&ctx).await });
        }
    }
    Router::new()
        .route("/setup", get(handle_setup_index))
        .route("/setup/", get(handle_setup_index))
        .route("/setup/setup.css", get(handle_setup_css))
        .route("/setup/setup.js", get(handle_setup_js))
        .route("/setup/network-diagram.js", get(|| async { setup_script(SETUP_DIAGRAM_JS) }))
        .route("/setup/install-document.js", get(|| async { setup_script(SETUP_DOCUMENT_JS) }))
        .route("/setup/console-probe", get(console_access::handle_console_probe))
        .route("/setup/console-probe.js", get(console_access::handle_console_probe_js))
        .route("/setup/api/console-access", get(console_access::handle_setup_api_console_access))
        .route("/setup/api/session", post(handle_setup_api_session))
        .route("/setup/api/status", get(handle_setup_api_status))
        .route("/setup/api/releases", get(diagnostics::handle_setup_api_releases))
        .route("/setup/api/naming/preview", post(diagnostics::handle_setup_api_naming_preview))
        .route("/setup/api/naming/availability", post(global_names::handle_setup_api_naming_availability))
        .route("/setup/api/preflight", get(diagnostics::handle_setup_api_preflight))
        .route("/setup/api/console-owner", post(console_owner::handle_setup_api_console_owner))
        .route("/setup/api/hub-networks", get(hub_discovery::handle_setup_api_hub_networks))
        .route("/setup/api/vnet-subnets", get(hub_discovery::handle_setup_api_vnet_subnets))
        .route("/setup/api/observe-options", get(observe_options::handle_setup_api_observe_options))
        .route("/setup/api/logs", get(diagnostics::handle_setup_api_logs))
        .route("/setup/api/support-log", get(support_log::handle_setup_api_support_log))
        .route("/setup/api/install-log", get(run_log::handle_install_log))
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
#[cfg(test)]
#[path = "hub_bootstrap_remediation_tests.rs"]
mod remediation_tests;
