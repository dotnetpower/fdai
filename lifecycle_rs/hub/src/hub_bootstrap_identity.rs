// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure VM Managed Identity (System-Assigned & User-Assigned) sign-in,
//! identity-key discrimination, and zero-Graph ARM JWT `oid` extraction.

use crate::hub_bootstrap_exec::redact_log_secrets;
use crate::hub_state::{format_unix_rfc3339, now_unix_secs, ActiveEntraSession, LifecycleHubState};
use serde_json::Value;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const AZ_IDENTITY_PROBE_TIMEOUT_SECS: u64 = 12;

#[must_use]
pub fn is_managed_identity_principal(principal: &str) -> bool {
    let trimmed = principal.trim();
    trimmed.eq_ignore_ascii_case("userAssignedIdentity")
        || trimmed.eq_ignore_ascii_case("systemAssignedIdentity")
        || (trimmed.len() >= 4 && trimmed[..4].eq_ignore_ascii_case("msi@"))
}

#[must_use]
pub fn is_managed_identity_account(account: &Value) -> bool {
    if account
        .get("is_managed_identity")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return true;
    }
    let user = account
        .get("user")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if is_managed_identity_principal(user) {
        return true;
    }
    account
        .get("assigned_identity_info")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}

pub fn sync_hub_entra_from_account(hub: &LifecycleHubState, account: &Value) {
    let user = account.get("user").and_then(Value::as_str).unwrap_or("").trim();
    let tid = account.get("tenant_id").and_then(Value::as_str).unwrap_or("").trim();
    if user.is_empty() {
        return;
    }
    if is_managed_identity_account(account) || is_managed_identity_principal(user) {
        // VM Managed Identity is a machine deployment credential, never a human Entra ID
        // operator session. Preserve any explicit human Entra ID session and clear any stale
        // workstation session that was previously populated with a managed-identity literal.
        if let Ok(mut guard) = hub.entra_session.write() {
            if guard.as_ref().is_some_and(|existing| {
                existing.auth_method == "entra-workstation"
                    && is_managed_identity_principal(&existing.principal)
            }) {
                *guard = None;
            }
        }
        return;
    }
    if let Ok(mut guard) = hub.entra_session.write() {
        let should_sync = guard.as_ref().is_none_or(|existing| {
            existing.auth_method == "entra-workstation"
                && (!existing.principal.eq_ignore_ascii_case(user)
                    || (!tid.is_empty() && !existing.tenant_id.eq_ignore_ascii_case(tid)))
        });
        if should_sync {
            let sub_name = account.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let display = if sub_name.is_empty() { user.to_string() } else { format!("{user} ({sub_name})") };
            *guard = Some(ActiveEntraSession {
                principal: user.to_string(),
                display_name: display,
                tenant_id: if tid.is_empty() { String::from("00000000-0000-0000-0000-000000000000") } else { tid.to_string() },
                auth_method: String::from("entra-workstation"),
                signed_in_at: format_unix_rfc3339(now_unix_secs()),
            });
        }
    }
}

/// Returns a distinct identity key per Azure CLI account so switching between
/// different User-Assigned Managed Identities invalidates cached permission probes.
#[must_use]
pub fn account_identity_key(account: &Value) -> Option<String> {
    let user = account
        .get("user")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let info = account
        .get("assigned_identity_info")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let oid = account
        .get("principal_oid")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(id_info) = info {
        Some(format!("{user}:{id_info}"))
    } else if let Some(p_oid) = oid.filter(|_| is_managed_identity_account(account)) {
        Some(format!("{user}:{p_oid}"))
    } else {
        Some(user.to_string())
    }
}

/// Formats the Subscription Admin `az role assignment create` command to grant
/// RG-scoped Contributor to either a Managed Identity (ServicePrincipal OID) or human user.
#[must_use]
pub fn format_rg_contributor_grant_command(
    sub: &str,
    rg: &str,
    active_user: &str,
    is_managed_identity: bool,
    principal_oid: Option<&str>,
) -> String {
    if is_managed_identity {
        let oid = principal_oid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("<MANAGED_IDENTITY_PRINCIPAL_OID>");
        format!(
            "az role assignment create --assignee-object-id \"{oid}\" --assignee-principal-type ServicePrincipal --role \"Contributor\" --scope \"/subscriptions/{sub}/resourceGroups/{rg}\""
        )
    } else {
        format!(
            "az role assignment create --assignee \"{active_user}\" --role \"Contributor\" --scope \"/subscriptions/{sub}/resourceGroups/{rg}\""
        )
    }
}

/// Validates an optional User-Assigned Managed Identity identifier:
/// empty (use VM default MI), UUID (clientId or objectId), or ARM UAMI resource ID.
pub fn validate_managed_identity_id(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 256 {
        return Err("invalid_managed_identity_id");
    }
    let is_uuid = trimmed.len() == 36
        && trimmed.as_bytes()[8] == b'-'
        && trimmed.as_bytes()[13] == b'-'
        && trimmed.as_bytes()[18] == b'-'
        && trimmed.as_bytes()[23] == b'-'
        && trimmed
            .bytes()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit());
    if is_uuid {
        return Ok(trimmed.to_string());
    }
    let parts: Vec<&str> = trimmed.split('/').collect();
    let is_uuid_str = |s: &str| {
        s.len() == 36
            && s.as_bytes()[8] == b'-'
            && s.as_bytes()[13] == b'-'
            && s.as_bytes()[18] == b'-'
            && s.as_bytes()[23] == b'-'
            && s.bytes()
                .enumerate()
                .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
    };
    let is_uami_arm_id = parts.len() == 9
        && parts[0].is_empty()
        && parts[1].eq_ignore_ascii_case("subscriptions")
        && is_uuid_str(parts[2])
        && parts[3].eq_ignore_ascii_case("resourcegroups")
        && !parts[4].is_empty()
        && parts[4].len() <= 90
        && !parts[4].contains("..")
        && !parts[4].ends_with('.')
        && parts[4]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')'))
        && parts[5].eq_ignore_ascii_case("providers")
        && parts[6].eq_ignore_ascii_case("microsoft.managedidentity")
        && parts[7].eq_ignore_ascii_case("userassignedidentities")
        && (3..=128).contains(&parts[8].len())
        && parts[8].as_bytes()[0].is_ascii_alphanumeric()
        && parts[8]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    if is_uami_arm_id {
        return Ok(trimmed.to_string());
    }
    Err("invalid_managed_identity_id")
}

fn decode_base64url_no_pad(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val: u8 = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => continue,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Extracts the `oid` UUID claim from an Azure ARM JWT access token without calling Microsoft Graph.
#[must_use]
pub fn extract_jwt_oid_claim(token: &str) -> Option<String> {
    let payload_b64 = token.trim().split('.').nth(1)?;
    let bytes = decode_base64url_no_pad(payload_b64)?;
    let parsed: Value = serde_json::from_slice(&bytes).ok()?;
    let oid = parsed.get("oid").and_then(Value::as_str)?.trim();
    if oid.len() == 36
        && oid.as_bytes()[8] == b'-'
        && oid.as_bytes()[13] == b'-'
        && oid.as_bytes()[18] == b'-'
        && oid.as_bytes()[23] == b'-'
        && oid
            .bytes()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
    {
        Some(oid.to_string())
    } else {
        None
    }
}

pub async fn probe_active_principal_oid() -> Option<String> {
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return None;
    }
    let endpoints = crate::hub_bootstrap_cloud::active_cloud_endpoints().await;
    let mut cmd = Command::new("az");
    cmd.args([
        "account",
        "get-access-token",
        "--resource",
        endpoints.arm_audience(),
        "--query",
        "accessToken",
        "-o",
        "tsv",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    let child = cmd.spawn().ok()?;
    let output = tokio::time::timeout(
        Duration::from_secs(AZ_IDENTITY_PROBE_TIMEOUT_SECS),
        child.wait_with_output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let tok = String::from_utf8_lossy(&output.stdout);
    extract_jwt_oid_claim(tok.trim())
}

/// Whether Azure CLI can still get a token for `subscription_id`. A profile keeps listing an account
/// after its sign-in expired, so only this tells a usable sign-in from a remembered one.
pub async fn sign_in_is_usable(subscription_id: &str) -> bool {
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return true;
    }
    let mut cmd = Command::new("az");
    // The token itself is never read: only the exit code counts.
    cmd.args(["account", "get-access-token", "--subscription", subscription_id, "--query", "expiresOn", "-o", "none"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    matches!(
        tokio::time::timeout(Duration::from_secs(AZ_IDENTITY_PROBE_TIMEOUT_SECS), child.wait()).await,
        Ok(Ok(status)) if status.success()
    )
}

async fn run_az_identity_once(flag: Option<&'static str>, val: &str) -> Result<String, String> {
    let mut cmd = Command::new("az");
    cmd.args(["login", "--identity"]);
    if let Some(f) = flag {
        cmd.args([f, val]);
    }
    cmd.args(["-o", "none"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| format!("failed_to_start_az_login_identity: {e}"))?;
    let output = tokio::time::timeout(Duration::from_secs(45), child.wait_with_output())
        .await
        .map_err(|_| String::from("az_login_identity_timed_out"))?
        .map_err(|e| format!("az_login_identity_wait_failed: {e}"))?;
    if output.status.success() {
        Ok(String::from("az_login_identity_succeeded"))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("WARNING:"))
            .or_else(|| stderr.lines().map(str::trim).find(|l| !l.is_empty()))
            .map(redact_log_secrets)
            .unwrap_or_else(|| String::from("az_login_identity_failed"));
        Err(first)
    }
}

/// Authenticates Azure CLI using the VM's System-Assigned or User-Assigned Managed Identity.
/// Works on enterprise VMs where interactive `az login` / device-code login is blocked by policy.
pub async fn run_az_login_managed_identity(identity_id: Option<&str>) -> Result<String, String> {
    let valid_id = match identity_id {
        Some(raw) => validate_managed_identity_id(raw).map_err(str::to_string)?,
        None => String::new(),
    };
    if valid_id.is_empty() {
        run_az_identity_once(None, "").await
    } else if valid_id.to_ascii_lowercase().starts_with("/subscriptions/") {
        run_az_identity_once(Some("--resource-id"), &valid_id).await
    } else {
        // UUID may be either clientId or objectId of a User-Assigned Managed Identity.
        match run_az_identity_once(Some("--client-id"), &valid_id).await {
            Ok(ok) => Ok(ok),
            Err(first_err) => {
                if let Ok(ok) = run_az_identity_once(Some("--object-id"), &valid_id).await {
                    Ok(ok)
                } else {
                    Err(first_err)
                }
            }
        }
    }
}

#[must_use]
pub fn parse_device_code_prompt(line: &str) -> Option<String> {
    let url_start = line.find("https://microsoft.com/devicelogin")?;
    let url = line[url_start..]
        .split_whitespace()
        .next()
        .unwrap_or("https://microsoft.com/devicelogin")
        .trim_end_matches(['.', ',', ';', ')']);
    let after_code = line.split("enter the code ").nth(1)?;
    let code = after_code
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if (6..=16).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(format!("Device code sign-in: open {url} and enter code {code} to authenticate."))
    } else {
        None
    }
}

pub async fn run_az_login_interactive<F>(
    tenant_id: Option<&str>,
    use_device_code: bool,
    mut on_device_code: F,
) -> Result<String, String>
where
    F: FnMut(String) + Send,
{
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    let mut cmd = Command::new("az");
    cmd.arg("login");
    if use_device_code {
        cmd.arg("--use-device-code");
    }
    if let Some(t) = tenant_id.map(str::trim).filter(|s| !s.is_empty()) {
        if t.len() <= 128
            && !t.starts_with('-')
            && t != "."
            && t != ".."
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            cmd.args(["--tenant", t]);
        }
    }
    cmd.args(["-o", "none"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed_to_start_az_login: {e}"))?;
    let mut err_lines = Vec::new();
    let stderr_opt = child.stderr.take();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    if let Some(stderr) = stderr_opt {
        let mut reader = BufReader::new(stderr).lines();
        loop {
            match tokio::time::timeout_at(deadline, reader.next_line()).await {
                Ok(Ok(Some(line))) => {
                    if let Some(prompt) = parse_device_code_prompt(&line) {
                        on_device_code(prompt);
                    }
                    if err_lines.len() < 16 {
                        err_lines.push(redact_log_secrets(&line));
                    }
                }
                Ok(Ok(None)) => break,
                Ok(Err(_)) | Err(_) => break,
            }
        }
    }
    match tokio::time::timeout_at(deadline, child.wait()).await {
        Ok(Ok(st)) if st.success() => Ok(String::from("az_login_succeeded")),
        Ok(Ok(_)) => {
            Err(login_failure_line(&err_lines))
        }
        Ok(Err(e)) => Err(format!("az_login_wait_failed: {e}")),
        Err(_) => Err(String::from("az_login_timed_out")),
    }
}

/// The line that says why `az login` failed. The reason of Entra often follows a general warning.
fn login_failure_line(lines: &[String]) -> String {
    lines
        .iter()
        .find(|l| l.contains("AADSTS"))
        .or_else(|| lines.iter().find(|l| !l.trim().is_empty()))
        .cloned()
        .unwrap_or_else(|| String::from("az_login_failed"))
}

/// The status code of a failed sign-in. A refusal by a rule of the organization (Conditional Access, or
/// Azure CLI not assigned to this user) stays refused, so the page offers other permitted ways.
#[must_use]
pub fn login_error_code(error: &str) -> &'static str {
    let lower = error.to_ascii_lowercase();
    if ["aadsts530", "aadsts50105", "conditional access"].iter().any(|mark| lower.contains(mark)) {
        "azure_login_blocked"
    } else {
        "azure_login_failed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sign_in_that_a_policy_refused_is_told_apart() {
        let lines = [
            String::from("WARNING: A web browser has been opened"),
            String::from("ERROR: AADSTS53003: Access has been blocked by Conditional Access policies."),
        ];
        assert_eq!(login_error_code(&login_failure_line(&lines)), "azure_login_blocked");
        assert_eq!(login_error_code("az_login_timed_out"), "azure_login_failed");
        assert_eq!(login_error_code("ERROR: AADSTS50126: Invalid username or password"), "azure_login_failed");
        assert_eq!(login_failure_line(&[]), "az_login_failed");
    }

    #[test]
    fn managed_identity_validation_and_jwt_oid_decode() {
        assert_eq!(validate_managed_identity_id(""), Ok(String::new()));
        assert_eq!(
            validate_managed_identity_id("11111111-2222-3333-4444-555555555555"),
            Ok(String::from("11111111-2222-3333-4444-555555555555"))
        );
        let arm_id = "/subscriptions/11111111-2222-3333-4444-555555555555/resourceGroups/rg-acme-dev/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-acme-deployer";
        assert_eq!(validate_managed_identity_id(arm_id), Ok(arm_id.to_string()));
        assert!(validate_managed_identity_id("bad;id").is_err());
        assert!(validate_managed_identity_id("/subscriptions/1111/resourceGroups/../etc").is_err());

        // {"oid":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"} base64url encoded
        let fake_jwt = "eyJhbGciOiJSUzI1NiJ9.eyJvaWQiOiJhYWFhYWFhYS1iYmJiLWNjY2MtZGRkZC1lZWVlZWVlZWVlZWUifQ.sig";
        assert_eq!(
            extract_jwt_oid_claim(fake_jwt).as_deref(),
            Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
        );
        assert_eq!(extract_jwt_oid_claim("not-a-jwt"), None);

        let uami_a = json!({
            "user": "userAssignedIdentity",
            "assigned_identity_info": "MSIClient-11111111-2222-3333-4444-555555555555",
            "is_managed_identity": true
        });
        let uami_b = json!({
            "user": "userAssignedIdentity",
            "assigned_identity_info": "MSIClient-99999999-8888-7777-6666-555555555555",
            "is_managed_identity": true
        });
        assert_ne!(account_identity_key(&uami_a), account_identity_key(&uami_b));
        assert!(is_managed_identity_account(&uami_a));

        let mi_grant = format_rg_contributor_grant_command(
            "11111111-2222-3333-4444-555555555555",
            "rg-acme-dev",
            "userAssignedIdentity",
            true,
            Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
        );
        assert!(mi_grant.contains("--assignee-object-id \"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee\""));
        assert!(mi_grant.contains("--assignee-principal-type ServicePrincipal"));
        assert!(!mi_grant.contains("userAssignedIdentity"));

        let mi_grant_no_oid = format_rg_contributor_grant_command(
            "11111111-2222-3333-4444-555555555555",
            "rg-acme-dev",
            "userAssignedIdentity",
            true,
            None,
        );
        assert!(mi_grant_no_oid.contains("<MANAGED_IDENTITY_PRINCIPAL_OID>"));
        assert!(mi_grant_no_oid.contains("--assignee-principal-type ServicePrincipal"));

        let user_grant = format_rg_contributor_grant_command(
            "11111111-2222-3333-4444-555555555555",
            "rg-acme-dev",
            "deployer@acme.example",
            false,
            None,
        );
        assert!(user_grant.contains("--assignee \"deployer@acme.example\""));
        assert!(!user_grant.contains("ServicePrincipal"));
    }
}
