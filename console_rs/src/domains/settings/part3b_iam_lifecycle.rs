//! IAM lifecycle guards and audited revocation handlers for FDAI Console v4 Settings.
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

pub(super) fn validate_revoke_reason(
    raw_reason: &str,
) -> Result<&str, (StatusCode, &'static str, &'static str)> {
    let trimmed = raw_reason.trim();
    if has_control_chars(trimmed) {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid_revoke_reason",
            "Revocation reason must not contain control characters.",
        ));
    }
    let len = trimmed.chars().count();
    if len < 10 {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "revoke_reason_too_short",
            "Revocation reason must be at least 10 characters with specific justification.",
        ));
    }
    if len > 500 {
        return Err((
            StatusCode::BAD_REQUEST,
            "revoke_reason_too_long",
            "Revocation reason must not exceed 500 characters.",
        ));
    }
    Ok(trimmed)
}

pub(super) fn validate_user_revocation(
    effective_actor: &str,
    target_subject_id: &str,
    current_record: Option<&Value>,
    active_owner_count: usize,
    reason: &str,
) -> Result<String, (StatusCode, &'static str, &'static str)> {
    let _ = validate_revoke_reason(reason)?;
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
    let reason = match validate_revoke_reason(&req.reason) {
        Ok(r) => r,
        Err((status, code, msg)) => {
            return settings_json_response(status, json!({ "error": code, "message": msg }));
        }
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
        if state.db.is_configured() || verified_caller != "console-v4-offline-dryrun" {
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
        "console-v4-operator"
    } else {
        effective_actor
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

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
            reason,
        ) {
            Ok(role) => role,
            Err((status, code, msg)) => {
                return settings_json_response(status, json!({ "error": code, "message": msg }));
            }
        };

        let mut tombstone = existing_val.cloned().unwrap_or_else(|| json!({}));
        if let Some(obj) = tombstone.as_object_mut() {
            obj.insert("subject_id".to_string(), json!(subject_id));
            obj.insert("previous_role".to_string(), json!(previous_role));
            obj.insert("revoked".to_string(), json!(true));
            obj.insert("revoked_by".to_string(), json!(revoked_by));
            obj.insert("revoked_at_ms".to_string(), json!(now_ms));
            obj.insert("revoke_reason".to_string(), json!(reason));
            obj.insert("authority".to_string(), json!("console_iam_revocation"));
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
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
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
    let reason = match validate_revoke_reason(&req.reason) {
        Ok(r) => r,
        Err((status, code, msg)) => {
            return settings_json_response(status, json!({ "error": code, "message": msg }));
        }
    };

    let revoked_by = if state.db.is_configured() || verified_caller != "console-v4-offline-dryrun" {
        verified_caller.as_str()
    } else {
        req.actor_subject_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("console-v4-operator")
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

        let mut tombstone = existing_val;
        if let Some(obj) = tombstone.as_object_mut() {
            obj.insert("agent".to_string(), json!(agent));
            obj.insert("duty".to_string(), json!(duty));
            obj.insert("revoked".to_string(), json!(true));
            obj.insert("revoked_by".to_string(), json!(revoked_by));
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
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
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
            "Attempting self owner revocation test",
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
            "Attempting last owner revocation test",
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
            "Project offboarding completed cleanly",
        );
        assert_eq!(ok_rev.ok().as_deref(), Some("Contributor"));

        let revoked_rec =
            json!({"subject_id": "dev@contoso.com", "role": "Contributor", "revoked": true});
        let dup_rev = validate_user_revocation(
            "owner@contoso.com",
            "dev@contoso.com",
            Some(&revoked_rec),
            2,
            "Duplicate revocation should return conflict",
        );
        assert!(matches!(
            dup_rev,
            Err((StatusCode::CONFLICT, "assignment_already_revoked", _))
        ));
    }
}
