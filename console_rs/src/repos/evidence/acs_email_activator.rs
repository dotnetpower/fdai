//! One-click Azure Communication Services (ACS) Email activator (`repos::evidence::acs_email_activator`).
//!
//! Eliminates manual environment-variable setup for operators:
//! 1. Checks the signed-in Azure subscription (`az account show`) and reuses any existing
//!    `Microsoft.Communication/CommunicationServices` already linked to a verified Email domain.
//! 2. Otherwise idempotently provisions an ACS Email Service + `AzureManagedDomain`
//!    (`DoNotReply@<domain>.azurecomm.net`) + Communication Service with `linkedDomains` via
//!    Azure ARM REST (`az rest`, no extra CLI extension required).
//! 3. Persists non-secret endpoint & sender into PostgreSQL `state_kv`, in-memory runtime cache
//!    (zero restart required), and `.fdai/local-runtime.env` (`0600` atomic write when available).
//!
//! Security invariants:
//! - Uses Keyless Azure Entra / Managed Identity authentication (`https://communication.azure.com/.default`).
//! - Never creates, reads, logs, or stores ACS access keys or static secrets.

use crate::db::DbHandle;
use crate::repos::evidence::email_attachment_sender::{
    inspect_mail_transport_status, is_valid_acs_endpoint, mask_sender_address,
    persist_acs_config_to_db, PersistedAcsMailConfig,
};
use crate::repos::evidence::report_schedules::{format_utc_rfc3339, now_epoch_s};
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

const ACS_ARM_API_VERSION: &str = "2025-09-01";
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

async fn run_az_json(args: &[&str], timeout_secs: u64) -> Result<Value, String> {
    if cfg!(test) {
        return Err(String::from("az_cli_skipped_in_unit_test"));
    }
    let out = timeout(
        Duration::from_secs(timeout_secs),
        tokio::process::Command::new("az").args(args).output(),
    )
    .await
    .map_err(|_| String::from("az_cli_timeout"))?
    .map_err(|_| String::from("az_cli_unavailable"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let first_line = stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("az_command_failed")
            .trim()
            .chars()
            .take(220)
            .collect::<String>();
        return Err(first_line);
    }
    if out.stdout.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    serde_json::from_slice::<Value>(&out.stdout).map_err(|_| String::from("az_invalid_json"))
}

async fn az_rest_get(arm_id: &str) -> Result<Value, String> {
    if !is_safe_arm_id(arm_id) {
        return Err(String::from("unsafe_arm_resource_id"));
    }
    let url = format!("https://management.azure.com{arm_id}?api-version={ACS_ARM_API_VERSION}");
    run_az_json(&["rest", "--method", "get", "--url", &url, "-o", "json"], 20).await
}

async fn az_rest_put(arm_id: &str, body: &Value) -> Result<Value, String> {
    if !is_safe_arm_id(arm_id) {
        return Err(String::from("unsafe_arm_resource_id"));
    }
    let url = format!("https://management.azure.com{arm_id}?api-version={ACS_ARM_API_VERSION}");
    let body_str = body.to_string();
    run_az_json(
        &[
            "rest",
            "--method",
            "put",
            "--url",
            &url,
            "--headers",
            "Content-Type=application/json",
            "--body",
            &body_str,
            "-o",
            "json",
        ],
        45,
    )
    .await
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

async fn try_discover_existing_linked_acs() -> Option<PersistedAcsMailConfig> {
    let list = run_az_json(
        &[
            "resource",
            "list",
            "--resource-type",
            "Microsoft.Communication/CommunicationServices",
            "-o",
            "json",
        ],
        20,
    )
    .await
    .ok()?;
    let arr = list.as_array()?;
    for item in arr {
        let Some(acs_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Ok(acs_detail) = az_rest_get(acs_id).await else {
            continue;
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
            let Ok(dom_detail) = az_rest_get(dom_id).await else {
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
    arm_id: &str,
    pointer: &str,
    max_attempts: usize,
    interval_secs: u64,
) -> Result<String, String> {
    for _ in 0..max_attempts {
        if let Ok(doc) = az_rest_get(arm_id).await {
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
    arm_id: &str,
    max_attempts: usize,
    interval_secs: u64,
) -> Result<(), String> {
    for _ in 0..max_attempts {
        if let Ok(doc) = az_rest_get(arm_id).await {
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
    let account = run_az_json(&["account", "show", "--output", "json"], 12)
        .await
        .map_err(|reason| {
            (
                String::from("az_not_logged_in"),
                format!("Azure CLI login is required before activating ACS Email ({reason})."),
            )
        })?;

    let subscription_id = account
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_uuid(s))
        .ok_or_else(|| {
            (
                String::from("invalid_azure_subscription"),
                String::from("Active Azure subscription ID could not be verified."),
            )
        })?
        .to_string();
    let subscription_name = account
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Azure Subscription")
        .to_string();

    let now_s = now_epoch_s();
    let now_iso = format_utc_rfc3339(now_s);

    // Fast path: reuse an already-linked verified ACS Email service in the active subscription.
    let (mut cfg, reused_existing) = if let Some(existing) = try_discover_existing_linked_acs().await {
        (existing, true)
    } else {
        // Ensure Microsoft.Communication provider is registered.
        let prov_state = run_az_json(
            &[
                "provider",
                "show",
                "-n",
                "Microsoft.Communication",
                "--query",
                "registrationState",
                "-o",
                "json",
            ],
            15,
        )
        .await
        .ok()
        .and_then(|v| v.as_str().map(ToString::to_string))
        .unwrap_or_default();
        if !prov_state.eq_ignore_ascii_case("Registered") {
            let _ = run_az_json(
                &[
                    "provider",
                    "register",
                    "-n",
                    "Microsoft.Communication",
                    "--wait",
                    "-o",
                    "json",
                ],
                90,
            )
            .await;
        }

        let rg = req
            .resource_group
            .as_deref()
            .map(str::trim)
            .filter(|s| is_safe_az_rg_name(s))
            .unwrap_or(DEFAULT_ACS_RG)
            .to_string();

        run_az_json(
            &[
                "group",
                "create",
                "--name",
                &rg,
                "--location",
                DEFAULT_ACS_RG_LOCATION,
                "--tags",
                "purpose=fdai-email-delivery",
                "managed-by=fdai",
                "-o",
                "json",
            ],
            25,
        )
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
            match az_rest_put(&email_arm_id, &body).await {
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

        wait_for_arm_succeeded(&email_arm_id, 20, 3)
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
        az_rest_put(&domain_arm_id, &domain_body)
            .await
            .map_err(|e| {
                (
                    String::from("acs_domain_create_failed"),
                    format!("Failed to create AzureManagedDomain: {e}"),
                )
            })?;

        let mail_from_domain =
            wait_for_arm_field(&domain_arm_id, "/properties/mailFromSenderDomain", 30, 3)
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
        az_rest_put(&acs_arm_id, &acs_body).await.map_err(|e| {
            (
                String::from("acs_service_create_failed"),
                format!("Failed to create Communication Service: {e}"),
            )
        })?;

        let host_name = wait_for_arm_field(&acs_arm_id, "/properties/hostName", 20, 3)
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
}
