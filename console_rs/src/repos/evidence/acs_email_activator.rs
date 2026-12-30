// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Connects an existing Azure Communication Services (ACS) Email resource
//! (`repos::evidence::acs_email_activator`).
//!
//! ACS Email retires on 2028-09-30 and new use has been limited since 2026-10-23, so this module
//! never creates a resource. New installations connect Microsoft Graph mail instead (`graph_mail`).
//!
//! 1. Acquires a Keyless Entra bearer token (`https://management.azure.com`) via ACA Managed
//!    Identity, AKS Workload Identity, IMDS, or local `az` CLI fallback and resolves the active
//!    Azure subscription.
//! 2. Finds a `Microsoft.Communication/CommunicationServices` already linked to a verified Email
//!    domain.
//! 3. Persists non-secret endpoint & sender into PostgreSQL `state_kv`, in-memory runtime cache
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
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::timeout;

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

const ARM_RESOURCE: &str = "https://management.azure.com";
const ARM_SUBS_API_VERSION: &str = "2022-12-01";
const ACS_ARM_API_VERSION: &str = "2025-09-01";
const MAX_ARM_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AcsActivateRequest {
    #[serde(default)]
    pub confirmed: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AcsActivationOutcome {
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
    url: &str,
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
    let req = HrRequest::builder()
        .method(HrMethod::GET)
        .uri(url)
        .header("Authorization", format!("Bearer {bearer}"))
        .header("Accept", "application/json")
        .body(HrFull::new(HrBytes::new()))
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
    arm_request_json(bearer, &url, 20).await
}

async fn resolve_active_subscription(bearer: &str) -> Result<(String, String), (String, String)> {
    let preferred_id = resolve_subscription_id_from_env();
    let list_url = format!("{ARM_RESOURCE}/subscriptions?api-version={ARM_SUBS_API_VERSION}");
    if let Ok(doc) = arm_request_json(bearer, &list_url, 15).await {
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
) -> Result<Option<PersistedAcsMailConfig>, String> {
    let list_arm_id = format!(
        "/subscriptions/{subscription_id}/providers/Microsoft.Communication/communicationServices"
    );
    let list = arm_rest_get(bearer, &list_arm_id, ACS_ARM_API_VERSION).await?;
    let arr = list
        .get("value")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("arm_invalid_json"))?;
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
            arm_rest_get(bearer, acs_id, ACS_ARM_API_VERSION).await?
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
                return Ok(Some(PersistedAcsMailConfig {
                    endpoint,
                    sender: format!("DoNotReply@{mail_from}"),
                    resource_group: extract_arm_segment(acs_id, "resourceGroups"),
                    acs_name: extract_arm_segment(acs_id, "communicationServices"),
                    email_service_name: extract_arm_segment(dom_id, "emailServices"),
                    domain_name: extract_arm_segment(dom_id, "domains"),
                    subscription_id: extract_arm_segment(acs_id, "subscriptions"),
                    activated_at_utc: String::new(),
                    activated_by: String::new(),
                }));
            }
        }
    }
    Ok(None)
}

/// Finds an ACS Email resource that already works and makes it the console's mail channel.
pub async fn connect_existing_acs_email(
    db: &DbHandle,
    workspace_root: &Path,
    actor: &str,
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
                    "Azure Managed Identity or CLI authentication is required before connecting ACS Email ({reason})."
                ),
            )
        })?;

    let (subscription_id, subscription_name) = resolve_active_subscription(&bearer).await?;

    let now_s = now_epoch_s();
    let now_iso = format_utc_rfc3339(now_s);

    let mut cfg = try_discover_existing_linked_acs(&bearer, &subscription_id)
        .await
        .map_err(|reason| {
            (
                String::from("acs_lookup_failed"),
                format!("Could not list Communication Services in the subscription: {reason}"),
            )
        })?
        .ok_or_else(|| {
            (
                String::from("no_existing_acs"),
                String::from(
                    "No Communication Service with a verified email domain exists in the subscription. FDAI no longer creates one because ACS Email is being retired; connect Microsoft Graph mail in Settings > integrations.",
                ),
            )
        })?;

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
                format!("ACS was found, but failed to persist console configuration: {e}"),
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
    fn arm_validation_is_safe() {
        let sub = "00000000-0000-0000-0000-00000000a060";
        assert!(is_valid_uuid(sub));
        assert!(!is_valid_uuid("not-a-uuid"));

        assert!(is_safe_arm_id(
            "/subscriptions/00000000-0000-0000-0000-00000000a060/resourceGroups/rg-fdai-comm-krc/providers/Microsoft.Communication/communicationServices/fdai-acs-12345678"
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
            "/subscriptions/00000000-0000-0000-0000-00000000a060/providers/Microsoft.Communication/communicationServices",
            ACS_ARM_API_VERSION,
        )
        .await
        .expect_err("unit tests must not make live ARM network calls");
        assert_eq!(skipped, "arm_http_skipped_in_unit_test");
    }
}
