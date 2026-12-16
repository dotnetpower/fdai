//! One-click Azure Communication Services (ACS) Email activator (`repos::evidence::acs_email_activator`).
//!
//! Eliminates manual environment-variable setup for operators in both local workstations and
//! `FROM scratch` Azure Container Apps deployments using Pure-Rust ARM REST + `KeylessAzureAdapter`:
//! 1. Acquires a Keyless Entra bearer token (`https://management.azure.com`) via ACA Managed
//!    Identity, AKS Workload Identity, IMDS, or local `az` CLI fallback and resolves the active
//!    Azure subscription.
//! 2. Reuses any existing `Microsoft.Communication/CommunicationServices` already linked to a
//!    verified Email domain.
//! 3. Otherwise idempotently provisions an ACS Email Service + `AzureManagedDomain`
//!    (`DoNotReply@<domain>.azurecomm.net`) + Communication Service with `linkedDomains` via
//!    direct Pure-Rust HTTPS Azure ARM REST (`api-version=2025-09-01`, zero external CLI required).
//! 4. Persists non-secret endpoint & sender into PostgreSQL `state_kv`, in-memory runtime cache
//!    (zero restart required), and `.fdai/local-runtime.env` (`0600` atomic write when writable).
//!
//! Security invariants:
//! - Uses Keyless Azure Entra / Managed Identity authentication only.
//! - Never creates, reads, logs, or stores ACS access keys or static secrets.

use crate::db::DbHandle;
use crate::repos::evidence::email_attachment_sender::{
    inspect_mail_transport_status, is_valid_acs_endpoint, mask_sender_address,
    persist_acs_config_to_db, PersistedAcsMailConfig,
};
use crate::repos::evidence::report_schedules::{format_utc_rfc3339, now_epoch_s};
use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full as HrFull, Limited as HrLimited};
use fdai_http_runtime::hyper::{body::Bytes as HrBytes, Method as HrMethod, Request as HrRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{
    client::legacy::Client as HrClient, rt::TokioExecutor as HrTokioExecutor,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{sleep, timeout};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

const ARM_RESOURCE: &str = "https://management.azure.com";
const ARM_SUBS_API_VERSION: &str = "2022-12-01";
const ARM_CORE_API_VERSION: &str = "2022-09-01";
const ACS_ARM_API_VERSION: &str = "2025-09-01";
const MAX_ARM_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_ACS_RG: &str = "rg-fdai-comm-krc";
const DEFAULT_ACS_RG_LOCATION: &str = "koreacentral";
const ACS_DATA_LOCATION_CANDIDATES: [&str; 3] = ["Korea", "AsiaPacific", "UnitedStates"];

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AcsActivateRequest {
    #[serde(default)]
    pub confirmed: Option<bool>,
    #[serde(default)]
    pub resource_group: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AcsActivationOutcome {
    pub reused_existing: bool,
    pub storage: String,
    pub local_env_updated: bool,
    pub resource_group: String,
    pub acs_name: String,
    pub email_service_name: String,
    pub domain_name: String,
    pub endpoint: String,
    pub sender_masked: String,
    pub subscription_name: String,
    pub mail_transport: Value,
}

#[must_use]
pub fn is_valid_uuid(raw: &str) -> bool {
    let t = raw.trim();
    if t.len() != 36 {
        return false;
    }
    for (i, ch) in t.chars().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if ch != '-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[must_use]
pub fn is_safe_az_rg_name(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && t.len() <= 90
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')'))
}

#[must_use]
pub fn deterministic_acs_names(subscription_id: &str) -> (String, String) {
    let hash = digest(&SHA256, subscription_id.trim().as_bytes());
    let mut hex = String::with_capacity(8);
    for b in hash.as_ref().iter().take(4) {
        let _ = write!(hex, "{b:02x}");
    }
    (format!("fdai-acs-{hex}"), format!("fdai-email-{hex}"))
}

fn is_safe_arm_id(raw: &str) -> bool {
    let t = raw.trim();
    t.starts_with("/subscriptions/")
        && t.len() <= 512
        && !t.contains("..")
        && t.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '(' | ')')
        })
}

fn extract_arm_segment(arm_id: &str, marker: &str) -> String {
    let lower = arm_id.to_ascii_lowercase();
    let needle = format!("/{}/", marker.to_ascii_lowercase());
    let Some(pos) = lower.find(&needle) else {
        return String::new();
    };
    let rest = &arm_id[(pos + needle.len())..];
    rest.split('/').next().unwrap_or("").to_string()
}

#[must_use]
pub fn resolve_subscription_id_from_env() -> Option<String> {
    for key in [
        "AZURE_SUBSCRIPTION_ID",
        "FDAI_AZURE_SUBSCRIPTION_ID",
        "FDAI_AZURE_SUBSCRIPTION_IDS",
    ] {
        if let Ok(raw) = std::env::var(key) {
            for part in raw.split(',') {
                let candidate = part.trim();
                if is_valid_uuid(candidate) {
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

async fn arm_request_json(
    bearer: &str,
    method: HrMethod,
    url: &str,
    body: Option<&Value>,
    timeout_secs: u64,
) -> Result<Value, String> {
    if cfg!(test) {
        return Err(String::from("arm_http_skipped_in_unit_test"));
    }
    if !url.starts_with("https://management.azure.com/") {
        return Err(String::from("unsafe_arm_url"));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = HrClient::builder(HrTokioExecutor::new()).build::<_, HrFull<HrBytes>>(https);
    let payload_bytes = match body {
        Some(v) => HrBytes::from(v.to_string().into_bytes()),
        None => HrBytes::new(),
    };
    let mut req_builder = HrRequest::builder()
        .method(method)
        .uri(url)
        .header("Authorization", format!("Bearer {bearer}"))
        .header("Accept", "application/json");
    if body.is_some() {
        req_builder = req_builder.header("Content-Type", "application/json");
    }
    let req = req_builder
        .body(HrFull::new(payload_bytes))
        .map_err(|_| String::from("arm_request_build_failed"))?;

    let resp = timeout(Duration::from_secs(timeout_secs), client.request(req))
        .await
        .map_err(|_| String::from("arm_request_timeout"))?
        .map_err(|_| String::from("arm_network_error"))?;

    let status = resp.status();
    let body_bytes = timeout(
        Duration::from_secs(timeout_secs),
        HrLimited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES).collect(),
    )
    .await
    .map_err(|_| String::from("arm_body_timeout"))?
    .map_err(|_| String::from("arm_body_read_failed"))?
    .to_bytes();

    if !status.is_success() {
        let detail = serde_json::from_slice::<Value>(&body_bytes)
            .ok()
            .and_then(|v| {
                v.pointer("/error/code")
                    .or_else(|| v.pointer("/error/message"))
                    .and_then(Value::as_str)
                    .map(|s| s.chars().take(160).collect::<String>())
            })
            .unwrap_or_else(|| format!("http_{}", status.as_u16()));
        return Err(format!("arm_http_{}: {detail}", status.as_u16()));
    }
    if body_bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    serde_json::from_slice::<Value>(&body_bytes).map_err(|_| String::from("arm_invalid_json"))
}

async fn arm_rest_get(bearer: &str, arm_id: &str, api_version: &str) -> Result<Value, String> {
    if !is_safe_arm_id(arm_id) {
        return Err(String::from("unsafe_arm_resource_id"));
    }
    let url = format!("{ARM_RESOURCE}{arm_id}?api-version={api_version}");
    arm_request_json(bearer, HrMethod::GET, &url, None, 20).await
}

async fn arm_rest_put(
    bearer: &str,
    arm_id: &str,
    api_version: &str,
    body: &Value,
) -> Result<Value, String> {
    if !is_safe_arm_id(arm_id) {
        return Err(String::from("unsafe_arm_resource_id"));
    }
    let url = format!("{ARM_RESOURCE}{arm_id}?api-version={api_version}");
    arm_request_json(bearer, HrMethod::PUT, &url, Some(body), 45).await
}

async fn arm_rest_post(bearer: &str, arm_id: &str, api_version: &str) -> Result<Value, String> {
    if !is_safe_arm_id(arm_id) {
        return Err(String::from("unsafe_arm_resource_id"));
    }
    let url = format!("{ARM_RESOURCE}{arm_id}?api-version={api_version}");
    arm_request_json(bearer, HrMethod::POST, &url, None, 25).await
}

async fn resolve_active_subscription(bearer: &str) -> Result<(String, String), (String, String)> {
    let preferred_id = resolve_subscription_id_from_env();
    let list_url = format!("{ARM_RESOURCE}/subscriptions?api-version={ARM_SUBS_API_VERSION}");
    if let Ok(doc) = arm_request_json(bearer, HrMethod::GET, &list_url, None, 15).await {
        if let Some(arr) = doc.get("value").and_then(Value::as_array) {
            if let Some(pref) = preferred_id.as_deref() {
                if let Some(matched) = arr.iter().find(|s| {
                    s.get("subscriptionId")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(pref))
                }) {
                    let name = matched
                        .get("displayName")
                        .and_then(Value::as_str)
                        .unwrap_or("Azure Subscription")
                        .to_string();
                    return Ok((pref.to_string(), name));
                }
            }
            if let Some(first_enabled) = arr.iter().find(|s| {
                s.get("state")
                    .and_then(Value::as_str)
                    .is_none_or(|st| st.eq_ignore_ascii_case("Enabled"))
                    && s.get("subscriptionId")
                        .and_then(Value::as_str)
                        .is_some_and(is_valid_uuid)
            }) {
                let id = first_enabled
                    .get("subscriptionId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let name = first_enabled
                    .get("displayName")
                    .and_then(Value::as_str)
                    .unwrap_or("Azure Subscription")
                    .to_string();
                return Ok((id, name));
            }
        }
    }
    if let Some(pref) = preferred_id {
        return Ok((pref, String::from("Azure Subscription")));
    }
    Err((
        String::from("invalid_azure_subscription"),
        String::from("Active Azure subscription ID could not be resolved via Managed Identity or environment."),
    ))
}

fn upsert_local_runtime_env_var(
    workspace_root: &Path,
    key: &str,
    value: &str,
) -> Result<(), String> {
    if value.bytes().any(|b| {
        !(0x21..=0x7E).contains(&b) || matches!(b, b'"' | b'\'' | b'$' | b'`' | b'\\')
    }) {
        return Err(String::from("unsafe_env_value_chars"));
    }
    let fdai_dir = workspace_root.join(".fdai");
    fs::create_dir_all(&fdai_dir).map_err(|e| format!("create_fdai_dir_failed: {e}"))?;
    let target_path = fdai_dir.join("local-runtime.env");
    let existing = fs::read_to_string(&target_path).unwrap_or_default();
    let mut replaced = false;
    let mut out_lines: Vec<String> = Vec::new();
    for raw_line in existing.lines() {
        let trimmed = raw_line.trim();
        let candidate = trimmed.strip_prefix("export ").map_or(trimmed, str::trim);
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((k, _)) = candidate.split_once('=') {
                if k.trim() == key {
                    out_lines.push(format!("{key}=\"{value}\""));
                    replaced = true;
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }
    if !replaced {
        out_lines.push(format!("{key}=\"{value}\""));
    }
    let mut content = out_lines.join("\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let tmp_path = fdai_dir.join(format!(
        ".local-runtime.env.acs.tmp.{}.{nanos}",
        std::process::id()
    ));
    let mut open_opts = OpenOptions::new();
    open_opts.write(true).create_new(true);
    #[cfg(unix)]
    open_opts.mode(0o600);
    let mut file = open_opts
        .open(&tmp_path)
        .map_err(|e| format!("open_tmp_env_failed: {e}"))?;
    if let Err(e) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("write_tmp_env_failed: {e}"));
    }
    drop(file);
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp_path, &target_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("rename_env_failed: {e}")
    })
}

async fn try_discover_existing_linked_acs(
    bearer: &str,
    subscription_id: &str,
) -> Option<PersistedAcsMailConfig> {
    let list_arm_id = format!(
        "/subscriptions/{subscription_id}/providers/Microsoft.Communication/communicationServices"
    );
    let list = arm_rest_get(bearer, &list_arm_id, ACS_ARM_API_VERSION)
        .await
        .ok()?;
    let arr = list.get("value").and_then(Value::as_array)?;
    for item in arr {
        let Some(acs_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let host = item
            .pointer("/properties/hostName")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let acs_detail = if host.is_empty() {
            arm_rest_get(bearer, acs_id, ACS_ARM_API_VERSION).await.ok()?
        } else {
            item.clone()
        };
        let host = acs_detail
            .pointer("/properties/hostName")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if host.is_empty() {
            continue;
        }
        let endpoint = format!("https://{host}");
        if !is_valid_acs_endpoint(&endpoint) {
            continue;
        }
        let Some(linked) = acs_detail
            .pointer("/properties/linkedDomains")
            .and_then(Value::as_array)
        else {
            continue;
        };
        for dom_val in linked {
            let Some(dom_id) = dom_val.as_str() else {
                continue;
            };
            let Ok(dom_detail) = arm_rest_get(bearer, dom_id, ACS_ARM_API_VERSION).await else {
                continue;
            };
            let state = dom_detail
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
                .unwrap_or("");
            let mail_from = dom_detail
                .pointer("/properties/mailFromSenderDomain")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if state.eq_ignore_ascii_case("Succeeded") && !mail_from.is_empty() {
                return Some(PersistedAcsMailConfig {
                    endpoint,
                    sender: format!("DoNotReply@{mail_from}"),
                    resource_group: extract_arm_segment(acs_id, "resourceGroups"),
                    acs_name: extract_arm_segment(acs_id, "communicationServices"),
                    email_service_name: extract_arm_segment(dom_id, "emailServices"),
                    domain_name: extract_arm_segment(dom_id, "domains"),
                    subscription_id: extract_arm_segment(acs_id, "subscriptions"),
                    activated_at_utc: String::new(),
                    activated_by: String::new(),
                });
            }
        }
    }
    None
}

async fn wait_for_arm_field(
    bearer: &str,
    arm_id: &str,
    pointer: &str,
    max_attempts: usize,
    interval_secs: u64,
) -> Result<String, String> {
    for _ in 0..max_attempts {
        if let Ok(doc) = arm_rest_get(bearer, arm_id, ACS_ARM_API_VERSION).await {
            let prov = doc
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
                .unwrap_or("");
            if prov.eq_ignore_ascii_case("Failed") || prov.eq_ignore_ascii_case("Canceled") {
                return Err(format!("arm_provisioning_{}", prov.to_ascii_lowercase()));
            }
            if let Some(val) = doc
                .pointer(pointer)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if prov.is_empty() || prov.eq_ignore_ascii_case("Succeeded") {
                    return Ok(val.to_string());
                }
            }
        }
        sleep(Duration::from_secs(interval_secs)).await;
    }
    Err(String::from("arm_provisioning_timeout"))
}

async fn wait_for_arm_succeeded(
    bearer: &str,
    arm_id: &str,
    max_attempts: usize,
    interval_secs: u64,
) -> Result<(), String> {
    for _ in 0..max_attempts {
        if let Ok(doc) = arm_rest_get(bearer, arm_id, ACS_ARM_API_VERSION).await {
            let prov = doc
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
                .unwrap_or("");
            if prov.eq_ignore_ascii_case("Succeeded") {
                return Ok(());
            }
            if prov.eq_ignore_ascii_case("Failed") || prov.eq_ignore_ascii_case("Canceled") {
                return Err(format!("arm_provisioning_{}", prov.to_ascii_lowercase()));
            }
        }
        sleep(Duration::from_secs(interval_secs)).await;
    }
    Err(String::from("arm_provisioning_timeout"))
}

/// One-click idempotent activation of Azure Communication Services (ACS) Email.
pub async fn activate_acs_email_one_click(
    db: &DbHandle,
    workspace_root: &Path,
    actor: &str,
    req: &AcsActivateRequest,
) -> Result<AcsActivationOutcome, (String, String)> {
    let adapter = KeylessAzureAdapter::try_new(None).map_err(|reason| {
        (
            String::from("azure_adapter_init_failed"),
            format!("Azure keyless adapter initialization failed ({reason})."),
        )
    })?;
    let bearer = adapter
        .acquire_bearer_token(ARM_RESOURCE, None)
        .await
        .map_err(|reason| {
            (
                String::from("azure_auth_unavailable"),
                format!(
                    "Azure Managed Identity or CLI authentication is required before activating ACS Email ({reason})."
                ),
            )
        })?;

    let (subscription_id, subscription_name) = resolve_active_subscription(&bearer).await?;

    let now_s = now_epoch_s();
    let now_iso = format_utc_rfc3339(now_s);

    // Fast path: reuse an already-linked verified ACS Email service in the active subscription.
    let (mut cfg, reused_existing) =
        if let Some(existing) = try_discover_existing_linked_acs(&bearer, &subscription_id).await {
            (existing, true)
        } else {
            // Ensure Microsoft.Communication provider is registered.
            let prov_arm_id =
                format!("/subscriptions/{subscription_id}/providers/Microsoft.Communication");
            let prov_state = arm_rest_get(&bearer, &prov_arm_id, ARM_CORE_API_VERSION)
                .await
                .ok()
                .and_then(|v| {
                    v.get("registrationState")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .unwrap_or_default();
            if !prov_state.eq_ignore_ascii_case("Registered") {
                let reg_arm_id = format!("{prov_arm_id}/register");
                let _ = arm_rest_post(&bearer, &reg_arm_id, ARM_CORE_API_VERSION).await;
                for _ in 0..15 {
                    sleep(Duration::from_secs(3)).await;
                    if let Ok(doc) = arm_rest_get(&bearer, &prov_arm_id, ARM_CORE_API_VERSION).await
                    {
                        if doc
                            .get("registrationState")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.eq_ignore_ascii_case("Registered"))
                        {
                            break;
                        }
                    }
                }
            }

            let rg = req
                .resource_group
                .as_deref()
                .map(str::trim)
                .filter(|s| is_safe_az_rg_name(s))
                .unwrap_or(DEFAULT_ACS_RG)
                .to_string();

            let rg_arm_id = format!("/subscriptions/{subscription_id}/resourceGroups/{rg}");
            let rg_body = json!({
                "location": DEFAULT_ACS_RG_LOCATION,
                "tags": {
                    "purpose": "fdai-email-delivery",
                    "managed-by": "fdai"
                }
            });
            arm_rest_put(&bearer, &rg_arm_id, ARM_CORE_API_VERSION, &rg_body)
                .await
                .map_err(|e| {
                    (
                        String::from("acs_rg_create_failed"),
                        format!("Failed to prepare resource group {rg}: {e}"),
                    )
                })?;

            let (acs_name, email_name) = deterministic_acs_names(&subscription_id);
            let email_arm_id = format!(
                "/subscriptions/{subscription_id}/resourceGroups/{rg}/providers/Microsoft.Communication/emailServices/{email_name}"
            );

            let mut chosen_data_location: Option<&'static str> = None;
            let mut last_email_err = String::new();
            for loc in ACS_DATA_LOCATION_CANDIDATES {
                let body = json!({
                    "location": "global",
                    "tags": {
                        "purpose": "fdai-email-delivery",
                        "managed-by": "fdai"
                    },
                    "properties": {
                        "dataLocation": loc
                    }
                });
                match arm_rest_put(&bearer, &email_arm_id, ACS_ARM_API_VERSION, &body).await {
                    Ok(_) => {
                        chosen_data_location = Some(loc);
                        break;
                    }
                    Err(e) => {
                        last_email_err = e;
                    }
                }
            }
            let data_location = chosen_data_location.ok_or_else(|| {
                (
                    String::from("acs_email_service_create_failed"),
                    format!("Failed to create ACS Email Service: {last_email_err}"),
                )
            })?;

            wait_for_arm_succeeded(&bearer, &email_arm_id, 20, 3)
                .await
                .map_err(|e| {
                    (
                        String::from("acs_email_service_provisioning_failed"),
                        format!("ACS Email Service did not reach Succeeded state: {e}"),
                    )
                })?;

            let domain_name = "AzureManagedDomain";
            let domain_arm_id = format!("{email_arm_id}/domains/{domain_name}");
            let domain_body = json!({
                "location": "global",
                "properties": {
                    "domainManagement": "AzureManaged",
                    "userEngagementTracking": "Disabled"
                }
            });
            arm_rest_put(&bearer, &domain_arm_id, ACS_ARM_API_VERSION, &domain_body)
                .await
                .map_err(|e| {
                    (
                        String::from("acs_domain_create_failed"),
                        format!("Failed to create AzureManagedDomain: {e}"),
                    )
                })?;

            let mail_from_domain = wait_for_arm_field(
                &bearer,
                &domain_arm_id,
                "/properties/mailFromSenderDomain",
                30,
                3,
            )
            .await
            .map_err(|e| {
                (
                    String::from("acs_domain_provisioning_failed"),
                    format!("AzureManagedDomain did not finish provisioning: {e}"),
                )
            })?;

            let acs_arm_id = format!(
                "/subscriptions/{subscription_id}/resourceGroups/{rg}/providers/Microsoft.Communication/communicationServices/{acs_name}"
            );
            let acs_body = json!({
                "location": "global",
                "tags": {
                    "purpose": "fdai-email-delivery",
                    "managed-by": "fdai"
                },
                "properties": {
                    "dataLocation": data_location,
                    "linkedDomains": [&domain_arm_id]
                }
            });
            arm_rest_put(&bearer, &acs_arm_id, ACS_ARM_API_VERSION, &acs_body)
                .await
                .map_err(|e| {
                    (
                        String::from("acs_service_create_failed"),
                        format!("Failed to create Communication Service: {e}"),
                    )
                })?;

            let host_name =
                wait_for_arm_field(&bearer, &acs_arm_id, "/properties/hostName", 20, 3)
                    .await
                    .map_err(|e| {
                        (
                            String::from("acs_service_provisioning_failed"),
                            format!("Communication Service did not finish provisioning: {e}"),
                        )
                    })?;

            let endpoint = format!("https://{host_name}");
            let sender = format!("DoNotReply@{mail_from_domain}");
            (
                PersistedAcsMailConfig {
                    endpoint,
                    sender,
                    resource_group: rg,
                    acs_name,
                    email_service_name: email_name,
                    domain_name: domain_name.to_string(),
                    subscription_id: subscription_id.clone(),
                    activated_at_utc: String::new(),
                    activated_by: String::new(),
                },
                false,
            )
        };

    cfg.activated_at_utc = now_iso;
    cfg.activated_by = actor.to_string();
    if cfg.subscription_id.is_empty() {
        cfg.subscription_id = subscription_id;
    }

    let idem = format!("acs-activate-{now_s}");
    let storage = persist_acs_config_to_db(db, &cfg, actor, &idem)
        .await
        .map_err(|e| {
            (
                String::from("acs_persist_failed"),
                format!("ACS provisioned, but failed to persist console configuration: {e}"),
            )
        })?;

    let local_env_updated = upsert_local_runtime_env_var(
        workspace_root,
        "FDAI_ACS_EMAIL_ENDPOINT",
        &cfg.endpoint,
    )
    .is_ok()
        && upsert_local_runtime_env_var(
            workspace_root,
            "FDAI_ACS_EMAIL_SENDER",
            &cfg.sender,
        )
        .is_ok();

    let mail_transport = inspect_mail_transport_status();
    Ok(AcsActivationOutcome {
        reused_existing,
        storage: storage.to_string(),
        local_env_updated,
        resource_group: cfg.resource_group,
        acs_name: cfg.acs_name,
        email_service_name: cfg.email_service_name,
        domain_name: cfg.domain_name,
        endpoint: cfg.endpoint,
        sender_masked: mask_sender_address(&cfg.sender),
        subscription_name,
        mail_transport,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_names_and_arm_validation_are_safe() {
        let sub = "635f8861-9d50-4b05-b1f9-1ae35cf98389";
        assert!(is_valid_uuid(sub));
        assert!(!is_valid_uuid("not-a-uuid"));

        let (acs1, email1) = deterministic_acs_names(sub);
        let (acs2, email2) = deterministic_acs_names(sub);
        assert_eq!(acs1, acs2);
        assert_eq!(email1, email2);
        assert!(acs1.starts_with("fdai-acs-"));
        assert!(email1.starts_with("fdai-email-"));
        assert_eq!(acs1.len(), "fdai-acs-".len() + 8);

        assert!(is_safe_arm_id(
            "/subscriptions/635f8861-9d50-4b05-b1f9-1ae35cf98389/resourceGroups/rg-fdai-comm-krc/providers/Microsoft.Communication/communicationServices/fdai-acs-12345678"
        ));
        assert!(!is_safe_arm_id("/subscriptions/abc/../etc/passwd"));
        assert_eq!(
            extract_arm_segment(
                "/subscriptions/sub1/resourceGroups/rg-comm/providers/Microsoft.Communication/emailServices/fdai-email-1/domains/AzureManagedDomain",
                "emailServices"
            ),
            "fdai-email-1"
        );
    }

    #[tokio::test]
    async fn arm_rest_rejects_unsafe_paths_without_cli() {
        let err = arm_rest_get("fake-token", "/subscriptions/abc/../etc/passwd", ACS_ARM_API_VERSION)
            .await
            .expect_err("unsafe ARM path must fail closed");
        assert_eq!(err, "unsafe_arm_resource_id");

        let skipped = arm_rest_get(
            "fake-token",
            "/subscriptions/635f8861-9d50-4b05-b1f9-1ae35cf98389/providers/Microsoft.Communication/communicationServices",
            ACS_ARM_API_VERSION,
        )
        .await
        .expect_err("unit tests must not make live ARM network calls");
        assert_eq!(skipped, "arm_http_skipped_in_unit_test");
    }
}
