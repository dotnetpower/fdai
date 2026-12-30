// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The operator identity behind a local `az login`, for loopback development only.

use super::{LocalAzureCliProfile, OperatorPrincipal, OperatorPrincipalKind, OperatorRole};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::Value;
use std::collections::BTreeSet;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const AZ_CLI_TIMEOUT: Duration = Duration::from_secs(20);
/// How long the local `az login` identity is reused before the Azure CLI runs again. A sign-out
/// or a change of account takes effect after this time.
const LOCAL_CLI_IDENTITY_TTL: Duration = Duration::from_secs(60);
const ARM_RESOURCE: &str = "https://management.azure.com";

pub(super) type LocalCliIdentity = (LocalAzureCliProfile, OperatorPrincipal);
type LocalCliIdentitySlot = std::sync::Mutex<Option<(Instant, LocalCliIdentity)>>;

static LOCAL_CLI_IDENTITY: LocalCliIdentitySlot = std::sync::Mutex::new(None);

/// The role of the local `az login` user. A Contributor cannot approve, so a person who tries
/// approvals on their own computer names a higher role in `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_ROLE`.
/// Like the whole mode, this works on a loopback development server only.
pub(super) fn granted_role(configured: Option<&str>) -> Result<OperatorRole, String> {
    match configured.map(str::to_ascii_lowercase).as_deref() {
        None | Some("contributor") => Ok(OperatorRole::Contributor),
        Some("approver") => Ok(OperatorRole::Approver),
        Some("owner") => Ok(OperatorRole::Owner),
        Some(_) => Err(String::from(
            "FDAI_OPERATOR_API_LOCAL_AZURE_CLI_ROLE must be contributor, approver or owner",
        )),
    }
}

/// The identity of the local `az login` user. `az_override` holds the two Azure CLI answers in tests.
pub(super) fn identity(az_override: Option<(&str, &str)>) -> Result<LocalCliIdentity, String> {
    if az_override.is_some() {
        return resolve_local_azure_cli_identity(az_override);
    }
    reuse_local_cli_identity(&LOCAL_CLI_IDENTITY, LOCAL_CLI_IDENTITY_TTL, || {
        resolve_local_azure_cli_identity(None)
    })
}

/// Returns the identity in `slot` while it is younger than `ttl`, and otherwise asks `resolve`.
/// Callers that arrive during a lookup wait for it instead of starting their own. A failed lookup
/// is never kept, and it also ends the reuse of the identity before it.
fn reuse_local_cli_identity(
    slot: &LocalCliIdentitySlot,
    ttl: Duration,
    resolve: impl FnOnce() -> Result<LocalCliIdentity, String>,
) -> Result<LocalCliIdentity, String> {
    let mut kept = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, identity)) = kept.as_ref().filter(|(read_at, _)| read_at.elapsed() < ttl) {
        return Ok(identity.clone());
    }
    *kept = None;
    let identity = resolve()?;
    *kept = Some((Instant::now(), identity.clone()));
    Ok(identity)
}

fn resolve_local_azure_cli_identity(
    az_override: Option<(&str, &str)>,
) -> Result<LocalCliIdentity, String> {
    let (acct_raw, tok_raw) = if let Some((a, t)) = az_override {
        (a.to_string(), t.to_string())
    } else {
        let a = run_az_cli(&["account", "show", "--output", "json"])?;
        let t = run_az_cli(&[
            "account",
            "get-access-token",
            "--resource",
            ARM_RESOURCE,
            "--output",
            "json",
        ])?;
        (a, t)
    };
    let acct: Value = serde_json::from_str(&acct_raw)
        .map_err(|_| String::from("Azure CLI returned invalid account JSON"))?;
    if acct.get("state").and_then(Value::as_str) != Some("Enabled") {
        return Err(String::from("the active Azure subscription is not enabled"));
    }
    let user = acct
        .get("user")
        .and_then(Value::as_object)
        .ok_or_else(|| String::from("local Azure CLI auth requires an interactive user login"))?;
    if user.get("type").and_then(Value::as_str) != Some("user") {
        return Err(String::from("local Azure CLI auth requires an interactive user login"));
    }

    let tok_doc: Value = serde_json::from_str(&tok_raw)
        .map_err(|_| String::from("Azure CLI returned invalid access token JSON"))?;
    let access_token = tok_doc
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| String::from("Azure CLI returned no access token; run 'az login'"))?;
    let payload_b64 = access_token
        .split('.')
        .nth(1)
        .ok_or_else(|| String::from("Azure CLI returned a malformed access token"))?;
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| String::from("Azure CLI returned a malformed access token"))?;
    let claims: Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| String::from("Azure CLI returned a malformed access token"))?;

    let acct_tid = acct.get("tenantId").and_then(Value::as_str).unwrap_or("");
    let tok_tid = claims.get("tid").and_then(Value::as_str).unwrap_or("");
    if acct_tid.is_empty() || acct_tid != tok_tid {
        return Err(String::from(
            "Azure CLI account and access-token tenants do not match",
        ));
    }
    let oid = claims
        .get("oid")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| String::from("Azure CLI user token has no stable Entra object id"))?;
    let username = claims
        .get("preferred_username")
        .or_else(|| claims.get("upn"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| user.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .ok_or_else(|| String::from("Azure CLI user has no displayable username"))?;
    let name = claims
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let mut roles = BTreeSet::new();
    roles.insert(OperatorRole::Contributor);
    let profile = LocalAzureCliProfile {
        oid: oid.to_string(),
        username: username.to_string(),
        name,
        roles: vec![String::from("contributor")],
        source: String::from("azure-cli"),
    };
    let principal = OperatorPrincipal {
        subject_id: oid.to_string(),
        roles,
        principal_kind: OperatorPrincipalKind::Human,
        groups: BTreeSet::new(),
    };
    Ok((profile, principal))
}

fn run_az_cli(args: &[&str]) -> Result<String, String> {
    let mut child = Command::new("az")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| String::from("could not read the local Azure CLI session; install Azure CLI and run 'az login'"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() >= AZ_CLI_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(String::from("Azure CLI session lookup timed out after 20s"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(String::from("could not wait on Azure CLI process"));
            }
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|_| String::from("could not read Azure CLI output"))?;
    if !out.status.success() {
        return Err(String::from(
            "could not read the local Azure CLI session; run 'az login'",
        ));
    }
    String::from_utf8(out.stdout).map_err(|_| String::from("Azure CLI returned non-UTF-8 output"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_identity(oid: &str) -> LocalCliIdentity {
        let payload = URL_SAFE_NO_PAD.encode(format!(
            r#"{{"tid":"t-1","oid":"{oid}","preferred_username":"op@contoso.com"}}"#
        ));
        resolve_local_azure_cli_identity(Some((
            r#"{"state":"Enabled","tenantId":"t-1","user":{"type":"user","name":"op@contoso.com"}}"#,
            &format!(r#"{{"accessToken":"hdr.{payload}.sig"}}"#),
        )))
        .expect("local identity")
    }

    #[test]
    fn local_cli_identity_is_reused_until_it_expires_and_a_failure_is_not_kept() {
        let slot = LocalCliIdentitySlot::new(None);
        let ttl = Duration::from_secs(60);
        let unexpected = || Err(String::from("the Azure CLI ran again"));
        let subject = |found: Result<LocalCliIdentity, String>| found.map(|(_, who)| who.subject_id);

        // A failed lookup leaves nothing behind, so the next request asks again.
        assert!(reuse_local_cli_identity(&slot, ttl, || Err(String::from("signed out"))).is_err());
        let first = reuse_local_cli_identity(&slot, ttl, || Ok(local_identity("oid-1")));
        assert_eq!(subject(first), Ok(String::from("oid-1")));
        let reused = reuse_local_cli_identity(&slot, ttl, unexpected);
        assert_eq!(subject(reused), Ok(String::from("oid-1")));

        // After the time is over, a change of account and a sign-out both take effect.
        let changed = reuse_local_cli_identity(&slot, Duration::ZERO, || Ok(local_identity("oid-2")));
        assert_eq!(subject(changed), Ok(String::from("oid-2")));
        let signed_out = || Err(String::from("signed out"));
        assert!(reuse_local_cli_identity(&slot, Duration::ZERO, signed_out).is_err());
        assert!(reuse_local_cli_identity(&slot, ttl, signed_out).is_err());
    }

    #[test]
    fn requests_that_arrive_together_share_one_local_cli_lookup() {
        let slot = LocalCliIdentitySlot::new(None);
        let lookups = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    let found = reuse_local_cli_identity(&slot, Duration::from_secs(60), || {
                        lookups.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(50));
                        Ok(local_identity("oid-1"))
                    });
                    assert!(found.is_ok());
                });
            }
        });
        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
