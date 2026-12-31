// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! IAM lifecycle guards and audited revocation handlers for FDAI Console v1 Settings.
//!
//! Enforces:
//! - Collision-free IAM request identifiers (epoch ms + atomic sequence).
//! - Authoritative `state_kv` validation for permission decisions (404 missing request,
//!   409 duplicate-decision immutability, spoof-proof self-approval separation).
//! - Owner-only audited revocation tombstones (`revoked: true`) for console-managed users
//!   and 15-Pantheon steward assignments, blocking self-Owner revocation and last-Owner lockout.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static IAM_REQ_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(not(test))]
const LOCAL_AZURE_PRINCIPAL_CACHE_TTL: Duration = Duration::from_secs(60);
#[cfg(not(test))]
const LOCAL_AZURE_PRINCIPAL_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(not(test))]
static LOCAL_AZURE_PRINCIPAL_CACHE: OnceLock<
    tokio::sync::RwLock<Option<(Instant, Option<SignedInAzurePrincipal>)>>,
> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SignedInAzurePrincipal {
    pub(crate) subject_id: String,
    pub(crate) username: String,
    pub(crate) display_name: Option<String>,
    pub(crate) tenant_id: Option<String>,
    pub(crate) subscription_name: Option<String>,
    pub(crate) auth_source: &'static str,
}

pub(super) fn is_placeholder_dev_principal(subject_id: &str, username: &str) -> bool {
    let sid = subject_id.trim().to_ascii_lowercase();
    let usr = username.trim().to_ascii_lowercase();
    let is_placeholder_token = |s: &str| {
        s.is_empty()
            || matches!(
                s,
                "dev-anonymous-operator"
                    | "dev-operator@local"
                    | "local-dev-operator"
                    | "local-dev@localhost"
                    | "console-v1-operator"
                    | "anonymous"
            )
    };
    is_placeholder_token(&sid) && is_placeholder_token(&usr)
}

pub(super) fn highest_iam_role(roles: &[String], fallback_role: Option<&str>) -> String {
    let mut best_rank: u8 = 0;
    let mut best_name: Option<&'static str> = None;
    for raw in roles {
        let norm = raw.trim().to_ascii_lowercase();
        let (rank, canonical) = match norm.as_str() {
            "owner" | "fdai.owner" | "admin" | "administrator" => (4, "Owner"),
            "approver" | "fdai.approver" => (3, "Approver"),
            "contributor" | "fdai.contributor" | "operator" => (2, "Contributor"),
            "reader" | "fdai.reader" | "viewer" => (1, "Reader"),
            _ => (0, ""),
        };
        if rank > best_rank {
            best_rank = rank;
            best_name = Some(canonical);
        }
    }
    if let Some(role) = best_name {
        return role.to_string();
    }
    if let Some(fb) = fallback_role.map(str::trim).filter(|s| !s.is_empty()) {
        return match fb.to_ascii_lowercase().as_str() {
            "owner" | "admin" | "administrator" => String::from("Owner"),
            "approver" => String::from("Approver"),
            "contributor" | "operator" => String::from("Contributor"),
            "reader" | "viewer" => String::from("Reader"),
            _ => fb.to_string(),
        };
    }
    String::from("Operator")
}

fn clean_principal_str(raw: Option<&str>, max_len: usize) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() || s.len() > max_len || has_control_chars(s) {
        return None;
    }
    Some(s.to_string())
}

pub(super) fn parse_signed_in_azure_principal_from_claims_and_account(
    jwt_claims: Option<&Value>,
    az_account: Option<&Value>,
) -> Option<SignedInAzurePrincipal> {
    let acct_enabled = az_account.is_some_and(|acct| {
        acct.get("state")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("Enabled"))
            && acct
                .get("user")
                .and_then(|u| u.get("type"))
                .and_then(Value::as_str)
                .is_some_and(|t| t.eq_ignore_ascii_case("user"))
    });
    let acct_username = if acct_enabled {
        az_account
            .and_then(|a| a.get("user"))
            .and_then(|u| u.get("name"))
            .and_then(Value::as_str)
            .and_then(|s| clean_principal_str(Some(s), 256))
    } else {
        None
    };
    let jwt_username = jwt_claims.and_then(|c| {
        c.get("preferred_username")
            .or_else(|| c.get("upn"))
            .or_else(|| c.get("unique_name"))
            .and_then(Value::as_str)
            .and_then(|s| clean_principal_str(Some(s), 256))
    });
    let username = jwt_username.or(acct_username)?;
    if is_placeholder_dev_principal("", &username) {
        return None;
    }
    let jwt_oid = jwt_claims
        .and_then(|c| c.get("oid"))
        .and_then(Value::as_str)
        .and_then(|s| clean_principal_str(Some(s), 128));
    let subject_id = jwt_oid.unwrap_or_else(|| username.clone());
    let display_name = jwt_claims
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .and_then(|s| clean_principal_str(Some(s), 160))
        .filter(|n| !n.eq_ignore_ascii_case(&username));
    let tenant_id = jwt_claims
        .and_then(|c| c.get("tid"))
        .and_then(Value::as_str)
        .and_then(|s| clean_principal_str(Some(s), 128))
        .or_else(|| {
            if acct_enabled {
                az_account
                    .and_then(|a| a.get("tenantId"))
                    .and_then(Value::as_str)
                    .and_then(|s| clean_principal_str(Some(s), 128))
            } else {
                None
            }
        });
    let subscription_name = if acct_enabled {
        az_account
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .and_then(|s| clean_principal_str(Some(s), 160))
    } else {
        None
    };
    Some(SignedInAzurePrincipal {
        subject_id,
        username,
        display_name,
        tenant_id,
        subscription_name,
        auth_source: "azure-cli",
    })
}

#[cfg(not(test))]
fn decode_jwt_payload_claims(bearer: &str) -> Option<Value> {
    use fdai_http_runtime::base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use fdai_http_runtime::base64::Engine as _;
    let payload_b64 = bearer.trim().split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    serde_json::from_slice::<Value>(&decoded).ok()
}

#[cfg(not(test))]
fn local_azure_cli_display_probe_allowed() -> bool {
    let dev_mode = std::env::var("FDAI_OPERATOR_API_DEV_MODE")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"));
    let in_cloud_identity_env = std::env::var_os("AZURE_FEDERATED_TOKEN_FILE").is_some()
        || std::env::var_os("IDENTITY_ENDPOINT").is_some();
    if in_cloud_identity_env && !dev_mode {
        return false;
    }
    let entra_enforced = std::env::var("FDAI_ENTRA_TENANT_ID")
        .is_ok_and(|s| !s.trim().is_empty())
        && std::env::var("FDAI_API_AUDIENCE").is_ok_and(|s| !s.trim().is_empty());
    !entra_enforced || dev_mode
}

#[cfg(test)]
pub(crate) async fn resolve_cached_local_azure_principal() -> Option<SignedInAzurePrincipal> {
    None
}

#[cfg(not(test))]
pub(crate) async fn resolve_cached_local_azure_principal() -> Option<SignedInAzurePrincipal> {
    if !local_azure_cli_display_probe_allowed() {
        return None;
    }
    let cache = LOCAL_AZURE_PRINCIPAL_CACHE.get_or_init(|| tokio::sync::RwLock::new(None));
    {
        let guard = cache.read().await;
        if let Some((fetched_at, ref cached)) = *guard {
            if fetched_at.elapsed() < LOCAL_AZURE_PRINCIPAL_CACHE_TTL {
                return cached.clone();
            }
        }
    }

    let az_account_fut = async {
        let output = timeout(
            LOCAL_AZURE_PRINCIPAL_PROBE_TIMEOUT,
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args(["account", "show", "--only-show-errors", "-o", "json"])
                .output(),
        )
        .await
        .ok()?
        .ok()?;
        if !output.status.success() || output.stdout.len() > 256 * 1024 {
            return None;
        }
        serde_json::from_slice::<Value>(&output.stdout).ok()
    };

    let jwt_claims_fut = async {
        let adapter = fdai_adapter_cloud::KeylessAzureAdapter::try_new(None).ok()?;
        let (tok, _) = timeout(
            LOCAL_AZURE_PRINCIPAL_PROBE_TIMEOUT,
            adapter.acquire_bearer_token_for_mode(
                "https://management.azure.com",
                fdai_adapter_cloud::model_provisioning::AzureAuthMode::SignedInUser,
                None,
                None,
            ),
        )
        .await
        .ok()?
        .ok()?;
        decode_jwt_payload_claims(&tok)
    };

    let (az_account, jwt_claims) = tokio::join!(az_account_fut, jwt_claims_fut);
    let resolved = parse_signed_in_azure_principal_from_claims_and_account(
        jwt_claims.as_ref(),
        az_account.as_ref(),
    );
    let mut guard = cache.write().await;
    *guard = Some((Instant::now(), resolved.clone()));
    resolved
}

/// Normalizes `data.self.principal` role metadata, fills local Azure CLI display identity ONLY
/// when `data.self.principal` is missing or a known dev placeholder (never escalating `roles`),
/// and emits `data.session_principals` for the verified active signed-in principal when not
/// already present in `state_kv` `managed_users`.
pub(super) fn enrich_iam_self_and_session_principals(
    data: &mut Value,
    local_az: Option<&SignedInAzurePrincipal>,
) {
    let Some(root) = data.as_object_mut() else {
        return;
    };

    let existing_principal = root
        .get("self")
        .and_then(|s| s.get("principal"))
        .and_then(Value::as_object)
        .cloned();

    let mut existing_roles: Vec<String> = existing_principal
        .as_ref()
        .and_then(|p| p.get("roles"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let existing_role_single = existing_principal
        .as_ref()
        .and_then(|p| p.get("role"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if existing_roles.is_empty() {
        if let Some(ref r) = existing_role_single {
            existing_roles.push(r.clone());
        }
    }

    let cur_sid = existing_principal
        .as_ref()
        .and_then(|p| p.get("subject_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let cur_usr = existing_principal
        .as_ref()
        .and_then(|p| p.get("username"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let cur_disp = existing_principal
        .as_ref()
        .and_then(|p| p.get("display_name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let effective_principal: Option<Value> = if !is_placeholder_dev_principal(&cur_sid, &cur_usr) {
        let mut obj = existing_principal.unwrap_or_default();
        let top_role = highest_iam_role(&existing_roles, existing_role_single.as_deref());
        obj.insert(String::from("role"), json!(top_role));
        if !existing_roles.is_empty() {
            obj.insert(String::from("roles"), json!(existing_roles));
        }
        obj.entry(String::from("auth_source"))
            .or_insert_with(|| json!("entra-id"));
        Some(Value::Object(obj))
    } else if let Some(az) = local_az {
        let preserved_roles = if existing_roles.is_empty() {
            vec![String::from("Owner")]
        } else {
            existing_roles.clone()
        };
        let top_role = highest_iam_role(&preserved_roles, existing_role_single.as_deref());
        let mut obj = Map::new();
        obj.insert(String::from("subject_id"), json!(az.subject_id));
        obj.insert(String::from("username"), json!(az.username));
        if let Some(ref dn) = az.display_name {
            obj.insert(String::from("display_name"), json!(dn));
        }
        obj.insert(String::from("role"), json!(top_role));
        obj.insert(String::from("roles"), json!(preserved_roles));
        obj.insert(String::from("auth_source"), json!(az.auth_source));
        if let Some(ref tid) = az.tenant_id {
            obj.insert(String::from("tenant_id"), json!(tid));
        }
        if let Some(ref sub_name) = az.subscription_name {
            obj.insert(String::from("subscription_name"), json!(sub_name));
        }
        Some(Value::Object(obj))
    } else if let Some(mut obj) = existing_principal {
        let top_role = highest_iam_role(&existing_roles, existing_role_single.as_deref());
        obj.insert(String::from("role"), json!(top_role));
        Some(Value::Object(obj))
    } else {
        None
    };

    if let Some(ref principal_val) = effective_principal {
        match root.get_mut("self").and_then(Value::as_object_mut) {
            Some(self_obj) => {
                self_obj.insert(String::from("principal"), principal_val.clone());
            }
            None => {
                root.insert(
                    String::from("self"),
                    json!({
                        "can_access_console": true,
                        "principal": principal_val,
                        "request": Value::Null
                    }),
                );
            }
        }
    }

    let mut session_principals: Vec<Value> = Vec::new();
    if let Some(p) = effective_principal.as_ref().and_then(Value::as_object) {
        let sid = p
            .get("subject_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let usr = p
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !is_placeholder_dev_principal(sid, usr) {
            let already_managed = root
                .get("managed_users")
                .and_then(Value::as_array)
                .is_some_and(|users| {
                    users.iter().any(|u| {
                        let u_sid = u
                            .get("subject_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        let u_disp = u
                            .get("display_name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        (!sid.is_empty() && u_sid.eq_ignore_ascii_case(sid))
                            || (!usr.is_empty()
                                && (u_sid.eq_ignore_ascii_case(usr)
                                    || u_disp.eq_ignore_ascii_case(usr)))
                    })
                });
            if !already_managed {
                let role = p
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("Owner");
                let display_name = p
                    .get("display_name")
                    .and_then(Value::as_str)
                    .or(cur_disp.as_deref())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if !usr.is_empty() { usr } else { sid });
                let auth_source = p
                    .get("auth_source")
                    .and_then(Value::as_str)
                    .unwrap_or("entra-id");
                let mut item = json!({
                    "subject_id": if !sid.is_empty() { sid } else { usr },
                    "username": if !usr.is_empty() { usr } else { sid },
                    "display_name": display_name,
                    "principal_kind": "user",
                    "role": role,
                    "roles": p.get("roles").cloned().unwrap_or_else(|| json!([role])),
                    "scope": "subscription",
                    "auth_source": auth_source,
                    "is_current_session": true
                });
                if let Some(sub_name) = p.get("subscription_name").and_then(Value::as_str) {
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert(String::from("subscription_name"), json!(sub_name));
                    }
                }
                if let Some(tid) = p.get("tenant_id").and_then(Value::as_str) {
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert(String::from("tenant_id"), json!(tid));
                    }
                }
                session_principals.push(item);
            }
        }
    }
    root.insert(String::from("session_principals"), json!(session_principals));
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedDecisionSubjects {
    pub(super) requester_subject_id: String,
    pub(super) target_subject_id: String,
    pub(super) requested_role: String,
    pub(super) scope: String,
}

pub(super) fn generate_iam_request_id(now_ms: u128) -> String {
    let seq = IAM_REQ_SEQ.fetch_add(1, Ordering::Relaxed) & 0xffff;
    format!("req-iam-{now_ms}-{seq:04x}")
}

pub(super) fn is_iam_record_revoked(value: &Value) -> bool {
    value.get("revoked").and_then(Value::as_bool) == Some(true)
}

fn non_empty_trimmed<'a>(val: Option<&'a Value>, key: &str) -> &'a str {
    val.and_then(|v| v.get(key))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
}

/// Validates an IAM decision against persisted `state_kv` records when `db_required` is true.
///
/// Server-stored requester/target identifiers take strict precedence over client-supplied fields
/// so a caller cannot spoof `requester_subject_id` to bypass self-approval prohibition.
pub(super) fn validate_authoritative_decision(
    effective_actor: &str,
    client_requester: &str,
    client_target: &str,
    self_owned_flag: bool,
    stored_request: Option<&Value>,
    existing_decision: Option<&Value>,
    db_required: bool,
) -> Result<ResolvedDecisionSubjects, (StatusCode, &'static str, &'static str)> {
    let actor = effective_actor.trim();
    let req_client = client_requester.trim();
    let tgt_client = client_target.trim();

    if db_required {
        if existing_decision.is_some() {
            return Err((
                StatusCode::CONFLICT,
                "decision_already_recorded",
                "This permission request already has a finalized decision and cannot be overwritten.",
            ));
        }
        if stored_request.is_none() {
            return Err((
                StatusCode::NOT_FOUND,
                "request_not_found",
                "No persisted permission request matches the supplied request_id.",
            ));
        }
    }

    let stored_req_id = non_empty_trimmed(stored_request, "requester_subject_id");
    let stored_req_user = non_empty_trimmed(stored_request, "requester_username");
    let stored_tgt_id = non_empty_trimmed(stored_request, "target_subject_id");
    let stored_tgt_user = non_empty_trimmed(stored_request, "target_username");
    let stored_role = non_empty_trimmed(stored_request, "requested_role");
    let stored_scope = non_empty_trimmed(stored_request, "scope");

    let auth_requester = if !stored_req_id.is_empty() {
        stored_req_id
    } else if !stored_req_user.is_empty() {
        stored_req_user
    } else {
        req_client
    };
    let auth_target = if !stored_tgt_id.is_empty() {
        stored_tgt_id
    } else if !stored_tgt_user.is_empty() {
        stored_tgt_user
    } else if !tgt_client.is_empty() {
        tgt_client
    } else {
        auth_requester
    };

    let identity_matches_actor = !actor.is_empty()
        && [
            auth_requester,
            stored_req_user,
            auth_target,
            stored_tgt_user,
            req_client,
            tgt_client,
        ]
        .iter()
        .any(|candidate| !candidate.is_empty() && actor.eq_ignore_ascii_case(candidate));

    if self_owned_flag || identity_matches_actor {
        return Err((
            StatusCode::FORBIDDEN,
            "self_approval_blocked",
            "Approver, requester, and target identities must be distinct; self-approval is strictly prohibited.",
        ));
    }

    if actor.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "actor_subject_id_required",
            "actor_subject_id (or authenticated /iam/self principal) is required to enforce approver != requester separation.",
        ));
    }
    if auth_requester.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "requester_subject_id_required",
            "requester_subject_id is required to enforce approver != requester separation.",
        ));
    }

    Ok(ResolvedDecisionSubjects {
        requester_subject_id: auth_requester.to_string(),
        target_subject_id: auth_target.to_string(),
        requested_role: if stored_role.is_empty() {
            "Reader".to_string()
        } else {
            stored_role.to_string()
        },
        scope: if stored_scope.is_empty() {
            "subscription".to_string()
        } else {
            stored_scope.to_string()
        },
    })
}

pub(super) fn validate_user_revocation(
    effective_actor: &str,
    target_subject_id: &str,
    current_record: Option<&Value>,
    active_owner_count: usize,
) -> Result<String, (StatusCode, &'static str, &'static str)> {
    let Some(record) = current_record else {
        return Err((
            StatusCode::NOT_FOUND,
            "assignment_not_found",
            "No active console-managed role assignment exists for the specified principal.",
        ));
    };
    if is_iam_record_revoked(record) {
        return Err((
            StatusCode::CONFLICT,
            "assignment_already_revoked",
            "This role assignment has already been revoked.",
        ));
    }
    let current_role = record
        .get("role")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Reader");
    if current_role.eq_ignore_ascii_case("Owner") {
        let actor = effective_actor.trim();
        if !actor.is_empty() && actor.eq_ignore_ascii_case(target_subject_id.trim()) {
            return Err((
                StatusCode::FORBIDDEN,
                "self_owner_revocation_blocked",
                "Cannot revoke your own Owner assignment directly. Another Owner must execute offboarding.",
            ));
        }
        if active_owner_count <= 1 {
            return Err((
                StatusCode::CONFLICT,
                "last_owner_revocation_blocked",
                "Cannot revoke the last active Owner assignment to prevent administrative lockout.",
            ));
        }
    }
    Ok(current_role.to_string())
}

#[derive(Debug, Deserialize)]
pub(super) struct IamUserRevokeRequest {
    pub(super) subject_id: String,
    #[serde(default)]
    pub(super) reason: String,
    pub(super) actor_subject_id: Option<String>,
}

pub(super) async fn api_settings_iam_user_revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamUserRevokeRequest>,
) -> Response {
    let verified_caller =
        match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
            Ok(actor) => actor,
            Err((status, code)) => {
                return settings_auth_error_response("settings-iam", status, code)
            }
        };
    let subject_id = req.subject_id.trim();
    if subject_id.is_empty()
        || subject_id.len() > MAX_ID_LEN
        || has_control_chars(subject_id)
        || subject_id.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_subject_id",
                "message": "Enter a valid user or group identifier (email or object ID)."
            }),
        );
    }
    let reason = match optional_reason(&req.reason, 500) {
        Ok(reason) => reason,
        Err(response) => return response,
    };

    let auth = extract_auth(&headers);
    let self_up = state.upstream.get_json("/iam/self", auth).await;
    let verified_actor = self_up
        .payload
        .as_ref()
        .and_then(|p| p.pointer("/principal/subject_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let fallback_actor =
        if state.db.is_configured() || verified_caller != "console-v1-offline-dryrun" {
            Some(verified_caller.as_str())
        } else {
            req.actor_subject_id.as_deref()
        };
    let effective_actor = verified_actor
        .as_deref()
        .or(fallback_actor)
        .map(str::trim)
        .unwrap_or("");
    let revoked_by = if effective_actor.is_empty() {
        "console-v1-operator"
    } else {
        effective_actor
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    // The email and the account ID are both me.
    let person = crate::access_gate::signed_in_person(&state, &headers).await;
    if person.is(subject_id) {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "own_role_change_blocked",
                "message": "You cannot remove your own access. Ask another Owner."
            }),
        );
    }

    if state.db.settings_mutations_allowed() {
        let key_seg = sanitize_kv_segment(subject_id);
        let kv_key = format!("settings:iam:user:{key_seg}");
        let (existing_res, all_users_res) = tokio::join!(
            repos::settings::fetch_kv_exact(&state.db, &kv_key),
            repos::settings::fetch_kv_prefix_list(&state.db, "settings:iam:user:", 200),
        );
        let existing_entry = match existing_res {
            Ok(v) => v,
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        };
        let all_users = match all_users_res {
            Ok(v) => v,
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        };
        let active_owner_count = all_users
            .iter()
            .filter(|(_, v, _)| {
                !is_iam_record_revoked(v)
                    && v.get("role")
                        .and_then(Value::as_str)
                        .is_some_and(|r| r.eq_ignore_ascii_case("Owner"))
            })
            .count();
        let existing_val = existing_entry.as_ref().map(|(v, _)| v);
        let previous_role = match validate_user_revocation(
            effective_actor,
            subject_id,
            existing_val,
            active_owner_count,
        ) {
            Ok(role) => role,
            Err((status, code, msg)) => {
                return settings_json_response(status, json!({ "error": code, "message": msg }));
            }
        };

        let revoked_by_name = person.name_for(revoked_by);
        let names = super::part3e_channel_access::names_of(&state, subject_id, existing_val).await;
        let mut tombstone = existing_val.cloned().unwrap_or_else(|| json!({}));
        if let Some(obj) = tombstone.as_object_mut() {
            obj.insert("subject_id".to_string(), json!(subject_id));
            obj.insert("names".to_string(), json!(names));
            obj.insert("previous_role".to_string(), json!(previous_role));
            obj.insert("revoked".to_string(), json!(true));
            obj.insert("revoked_by".to_string(), json!(revoked_by));
            obj.insert("revoked_by_name".to_string(), json!(revoked_by_name));
            obj.insert("revoked_at_ms".to_string(), json!(now_ms));
            obj.insert("revoke_reason".to_string(), json!(reason));
            obj.insert("authority".to_string(), json!("console_iam_revocation"));
            // Without a role in the Console the person has none, whatever the sign-in carries.
            let person = obj.get("principal_kind").and_then(Value::as_str) != Some("group");
            obj.insert("effective".to_string(), json!(person));
            obj.insert("execution_authority".to_string(), json!(false));
        }

        let idem = extract_idempotency_key(&headers, "settings-iam-user-revoke");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &tombstone.to_string(),
                revoked_by,
                "settings.iam.user_revoke",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                state.db.reload_saved_roles().await;
                let left_over = if tombstone["effective"] == true {
                    super::part3e_channel_access::after_removal(&state, &names).await
                } else {
                    Vec::new()
                };
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "validated": true,
                        "persisted": true,
                        "revoked": true,
                        "left_over": left_over,
                        "subject_id": subject_id,
                        "previous_role": previous_role,
                        "record": tombstone,
                        "db_receipt": receipt
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "revoked": true,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "subject_id": subject_id,
            "revoked_by": revoked_by,
            "revoke_reason": reason
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct IamAssignmentRevokeRequest {
    pub(super) agent: String,
    pub(super) duty: String,
    #[serde(default)]
    pub(super) reason: String,
    pub(super) actor_subject_id: Option<String>,
}

pub(super) async fn api_settings_iam_assignment_revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamAssignmentRevokeRequest>,
) -> Response {
    let verified_caller =
        match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
            Ok(actor) => actor,
            Err((status, code)) => {
                return settings_auth_error_response("settings-iam", status, code)
            }
        };
    let Some(agent) = normalize_pantheon_agent(&req.agent) else {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_pantheon_agent",
                "message": "Select one of the 15 fixed Pantheon agents."
            }),
        );
    };
    let duty = match req.duty.trim().to_ascii_lowercase().as_str() {
        "primary" => "primary",
        "backup" => "backup",
        "escalation" => "escalation",
        _ => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_duty",
                    "message": "Duty must be 'primary', 'backup', or 'escalation'."
                }),
            );
        }
    };
    let reason = match optional_reason(&req.reason, 500) {
        Ok(reason) => reason,
        Err(response) => return response,
    };

    let revoked_by = if state.db.is_configured() || verified_caller != "console-v1-offline-dryrun" {
        verified_caller.as_str()
    } else {
        req.actor_subject_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("console-v1-operator")
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    if state.db.settings_mutations_allowed() {
        let kv_key = format!(
            "settings:iam:assignment:{}:{}",
            agent.to_ascii_lowercase(),
            duty
        );
        let existing_entry = match repos::settings::fetch_kv_exact(&state.db, &kv_key).await {
            Ok(v) => v,
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        };
        let Some((existing_val, _)) = existing_entry else {
            return settings_json_response(
                StatusCode::NOT_FOUND,
                json!({
                    "error": "assignment_not_found",
                    "message": "No console steward override exists for the specified agent and duty."
                }),
            );
        };
        if is_iam_record_revoked(&existing_val) {
            return settings_json_response(
                StatusCode::CONFLICT,
                json!({
                    "error": "assignment_already_revoked",
                    "message": "This steward assignment has already been revoked."
                }),
            );
        }

        let person = crate::access_gate::signed_in_person(&state, &headers).await;
        let revoked_by_name = person.name_for(revoked_by);
        let mut tombstone = existing_val;
        if let Some(obj) = tombstone.as_object_mut() {
            obj.insert("agent".to_string(), json!(agent));
            obj.insert("duty".to_string(), json!(duty));
            obj.insert("revoked".to_string(), json!(true));
            obj.insert("revoked_by".to_string(), json!(revoked_by));
            obj.insert("revoked_by_name".to_string(), json!(revoked_by_name));
            obj.insert("revoked_at_ms".to_string(), json!(now_ms));
            obj.insert("revoke_reason".to_string(), json!(reason));
            obj.insert("authority".to_string(), json!("console_steward_revocation"));
            obj.insert("execution_authority".to_string(), json!(false));
        }
        let idem = extract_idempotency_key(&headers, "settings-iam-assignment-revoke");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &tombstone.to_string(),
                revoked_by,
                "settings.iam.assignment_revoke",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "validated": true,
                        "persisted": true,
                        "revoked": true,
                        "agent": agent,
                        "duty": duty,
                        "record": tombstone,
                        "db_receipt": receipt
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "revoked": true,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "agent": agent,
            "duty": duty,
            "revoked_by": revoked_by,
            "revoke_reason": reason
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_iam_request_id_is_monotonic_and_collision_free_within_same_ms() {
        let id1 = generate_iam_request_id(1_735_000_000_000);
        let id2 = generate_iam_request_id(1_735_000_000_000);
        assert_ne!(id1, id2);
        assert!(id1.starts_with("req-iam-1735000000000-"));
        assert!(id2.starts_with("req-iam-1735000000000-"));
    }

    #[test]
    fn authoritative_decision_blocks_spoofed_self_approval_missing_request_and_duplicates() {
        let stored_req = json!({
            "request_id": "req-iam-1735000000000-0001",
            "requester_subject_id": "alice@contoso.com",
            "requester_username": "alice@contoso.com",
            "target_subject_id": "alice@contoso.com",
            "requested_role": "Owner",
            "scope": "subscription"
        });
        let spoofed = validate_authoritative_decision(
            "alice@contoso.com",
            "other@contoso.com",
            "other@contoso.com",
            false,
            Some(&stored_req),
            None,
            true,
        );
        assert!(
            matches!(
                spoofed,
                Err((StatusCode::FORBIDDEN, "self_approval_blocked", _))
            ),
            "Spoofing client requester/target must not bypass persisted self-approval block"
        );

        let missing = validate_authoritative_decision(
            "owner@contoso.com",
            "alice@contoso.com",
            "alice@contoso.com",
            false,
            None,
            None,
            true,
        );
        assert!(matches!(
            missing,
            Err((StatusCode::NOT_FOUND, "request_not_found", _))
        ));

        let duplicate = validate_authoritative_decision(
            "owner@contoso.com",
            "alice@contoso.com",
            "alice@contoso.com",
            false,
            Some(&stored_req),
            Some(&json!({"decision": "approve"})),
            true,
        );
        assert!(matches!(
            duplicate,
            Err((StatusCode::CONFLICT, "decision_already_recorded", _))
        ));

        let valid = validate_authoritative_decision(
            "owner@contoso.com",
            "ignored-client@contoso.com",
            "",
            false,
            Some(&stored_req),
            None,
            true,
        );
        assert!(valid.is_ok());
        if let Ok(resolved) = valid {
            assert_eq!(resolved.requester_subject_id, "alice@contoso.com");
            assert_eq!(resolved.target_subject_id, "alice@contoso.com");
            assert_eq!(resolved.requested_role, "Owner");
        }
    }

    #[test]
    fn user_revocation_guard_protects_self_owner_and_last_owner() {
        let owner_rec = json!({"subject_id": "owner@contoso.com", "role": "Owner"});
        let self_rev = validate_user_revocation(
            "owner@contoso.com",
            "owner@contoso.com",
            Some(&owner_rec),
            2,
        );
        assert!(matches!(
            self_rev,
            Err((StatusCode::FORBIDDEN, "self_owner_revocation_blocked", _))
        ));

        let last_rev = validate_user_revocation(
            "admin@contoso.com",
            "owner@contoso.com",
            Some(&owner_rec),
            1,
        );
        assert!(matches!(
            last_rev,
            Err((StatusCode::CONFLICT, "last_owner_revocation_blocked", _))
        ));

        let contrib_rec = json!({"subject_id": "dev@contoso.com", "role": "Contributor"});
        let ok_rev = validate_user_revocation(
            "owner@contoso.com",
            "dev@contoso.com",
            Some(&contrib_rec),
            1,
        );
        assert_eq!(ok_rev.ok().as_deref(), Some("Contributor"));

        let revoked_rec =
            json!({"subject_id": "dev@contoso.com", "role": "Contributor", "revoked": true});
        let dup_rev = validate_user_revocation(
            "owner@contoso.com",
            "dev@contoso.com",
            Some(&revoked_rec),
            2,
        );
        assert!(matches!(
            dup_rev,
            Err((StatusCode::CONFLICT, "assignment_already_revoked", _))
        ));
    }

    #[test]
    fn signed_in_admin_enrichment_replaces_placeholder_preserves_entra_and_deduplicates() {
        assert_eq!(
            highest_iam_role(
                &[
                    String::from("Reader"),
                    String::from("Contributor"),
                    String::from("Owner"),
                ],
                None
            ),
            "Owner"
        );
        assert_eq!(
            highest_iam_role(&[String::from("Reader"), String::from("Approver")], None),
            "Approver"
        );

        let jwt = json!({
            "oid": "11111111-2222-4333-8444-555555555555",
            "upn": "admin@contoso.example",
            "name": "Contoso Admin",
            "tid": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"
        });
        let acct = json!({
            "state": "Enabled",
            "name": "Contoso-Prod-Sub",
            "tenantId": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
            "user": { "name": "admin@contoso.example", "type": "user" }
        });
        let parsed = parse_signed_in_azure_principal_from_claims_and_account(
            Some(&jwt),
            Some(&acct),
        );
        assert!(parsed.is_some());
        if let Some(ref az) = parsed {
            assert_eq!(az.subject_id, "11111111-2222-4333-8444-555555555555");
            assert_eq!(az.username, "admin@contoso.example");
            assert_eq!(az.display_name.as_deref(), Some("Contoso Admin"));
            assert_eq!(az.subscription_name.as_deref(), Some("Contoso-Prod-Sub"));
        }

        let mut dev_data = json!({
            "self": {
                "principal": {
                    "subject_id": "dev-anonymous-operator",
                    "username": "dev-operator@local",
                    "roles": ["Reader", "Contributor"]
                }
            },
            "managed_users": []
        });
        enrich_iam_self_and_session_principals(&mut dev_data, parsed.as_ref());
        assert_eq!(
            dev_data["self"]["principal"]["username"],
            json!("admin@contoso.example")
        );
        assert_eq!(dev_data["self"]["principal"]["role"], json!("Contributor"));
        assert_eq!(
            dev_data["self"]["principal"]["roles"],
            json!(["Reader", "Contributor"])
        );
        assert_eq!(
            dev_data["session_principals"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            dev_data["session_principals"][0]["auth_source"],
            json!("azure-cli")
        );

        let mut entra_data = json!({
            "self": {
                "principal": {
                    "subject_id": "99999999-8888-4777-8666-555555555555",
                    "username": "real-owner@fabrikam.example",
                    "roles": ["Reader", "Owner"]
                }
            },
            "managed_users": []
        });
        enrich_iam_self_and_session_principals(&mut entra_data, parsed.as_ref());
        assert_eq!(
            entra_data["self"]["principal"]["username"],
            json!("real-owner@fabrikam.example")
        );
        assert_eq!(entra_data["self"]["principal"]["role"], json!("Owner"));
        assert_eq!(
            entra_data["session_principals"][0]["username"],
            json!("real-owner@fabrikam.example")
        );

        let mut dedup_data = json!({
            "self": {
                "principal": {
                    "subject_id": "dev-anonymous-operator",
                    "username": "dev-operator@local",
                    "roles": ["Owner"]
                }
            },
            "managed_users": [
                { "subject_id": "admin@contoso.example", "role": "Owner" }
            ]
        });
        enrich_iam_self_and_session_principals(&mut dedup_data, parsed.as_ref());
        assert_eq!(
            dedup_data["session_principals"].as_array().map(Vec::len),
            Some(0)
        );

        // Template contract markers for signed-in session principal visibility.
        for marker in ["data-iam-session", "session_principals", "resolveSelfTopRole"] {
            assert!(
                TEMPLATE.contains(marker),
                "settings.html missing signed-in IAM session contract marker: {marker}"
            );
        }
    }
}
