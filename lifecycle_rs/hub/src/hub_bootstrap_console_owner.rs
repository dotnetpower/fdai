// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only lookup of the initial Console Owner in Microsoft Entra ID.
//!
//! The wizard calls it before a plan, so a wrong address is found before Dry Run. The deploy script
//! repeats the same lookup (`fdai_entra_user_id` in `lib/az-common.sh`) and is the final check.

use super::*;
use crate::hub_bootstrap_validation::validate_optional_console_owner;
use std::process::Stdio;
use tokio::process::Command;

const LOOKUP_TIMEOUT_SECS: u64 = 30;

/// `userPrincipalName` finds members. `mail` and `otherMails` find guests, whose sign-in address
/// is not their user principal name. The validated address cannot contain a quote.
pub(super) fn user_filter(email: &str) -> String {
    format!("userPrincipalName eq '{email}' or mail eq '{email}' or otherMails/any(m:m eq '{email}')")
}

fn found(user: &Value) -> Value {
    let field = |key: &str| user.get(key).and_then(Value::as_str).unwrap_or("");
    json!({"state": "found", "object_id": field("id"), "display_name": field("displayName")})
}

/// Turns the Azure CLI result into the state that the wizard shows. Only a definite answer from the
/// directory is `not_found`. An account that may not read the directory gets `unknown`.
pub(super) fn classify(result: Result<Value, String>) -> Value {
    match result {
        Ok(Value::Array(users)) => match users.as_slice() {
            [] => json!({"state": "not_found"}),
            [user] => found(user),
            _ => json!({"state": "ambiguous"}),
        },
        Ok(user) if user.get("id").and_then(Value::as_str).is_some_and(|id| !id.is_empty()) => found(&user),
        Err(stderr) if stderr.contains("does not exist") || stderr.contains("Request_ResourceNotFound") => {
            json!({"state": "not_found"})
        }
        _ => json!({"state": "unknown"}),
    }
}

async fn az_json(args: &[&str]) -> Result<Value, String> {
    let child = Command::new("az")
        .args(args)
        .args(["-o", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let output = tokio::time::timeout(std::time::Duration::from_secs(LOOKUP_TIMEOUT_SECS), child.wait_with_output())
        .await
        .map_err(|_| String::from("timed out"))?
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
}

async fn lookup(owner: &str) -> Value {
    if owner.contains('@') {
        let filter = user_filter(owner);
        classify(az_json(&["ad", "user", "list", "--filter", &filter, "--query", "[].{id:id,displayName:displayName}"]).await)
    } else {
        classify(az_json(&["ad", "user", "show", "--id", owner, "--query", "{id:id,displayName:displayName}"]).await)
    }
}

/// `POST /setup/api/console-owner` with `{"console_owner_id": "<email or object ID>"}`.
/// It is a POST so that the address does not reach request logs.
pub(super) async fn handle_setup_api_console_owner(
    State(ctx): State<Arc<BootstrapContext>>,
    req: Request,
) -> Response {
    let (headers, payload) = match read_setup_json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (expected_csrf, signed_in) = {
        let Ok(g) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        (g.csrf_token.clone(), !g.accounts.is_empty())
    };
    if let Err(resp) = require_csrf(&headers, &expected_csrf, ctx.hub.remote_policy.is_remote_mode()) {
        return resp;
    }
    let raw = payload.get("console_owner_id").and_then(Value::as_str).unwrap_or("");
    let owner = match validate_optional_console_owner(raw) {
        Ok(owner) if !owner.is_empty() => owner,
        _ => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_console_owner"})),
    };
    let body = if signed_in { lookup(&owner).await } else { json!({"state": "unknown"}) };
    json_resp(StatusCode::OK, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_definite_directory_answer_is_not_found() {
        let user = json!({"id": "22222222-2222-2222-2222-222222222222", "displayName": "Ops"});
        assert_eq!(classify(Ok(json!([user.clone()])))["object_id"], user["id"]);
        assert_eq!(classify(Ok(user))["display_name"], "Ops");
        assert_eq!(classify(Ok(json!([])))["state"], "not_found");
        assert_eq!(classify(Ok(json!([{"id": "a"}, {"id": "b"}])))["state"], "ambiguous");
        assert_eq!(classify(Err("ERROR: Resource 'x' does not exist or one of its".into()))["state"], "not_found");
        assert_eq!(classify(Err("ERROR: Insufficient privileges to complete the operation.".into()))["state"], "unknown");
        assert_eq!(classify(Err("timed out".into()))["state"], "unknown");
        assert_eq!(classify(Ok(Value::Null))["state"], "unknown");
    }

    #[test]
    fn the_wizard_and_the_deploy_script_search_the_same_fields() {
        let lib = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/deployment/azure/lib/az-common.sh"),
        )
        .unwrap();
        assert!(lib.contains(&user_filter("$1")), "keep fdai_entra_user_id and user_filter the same");
    }
}
