//! SRP submodule `part3_settings_iam_azure_groups_ge` split from `settings`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_settings_iam_azure_groups_get(State(state): State<AppState>) -> Response {
    let saved_profile = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, "settings:iam:azure-groups:v1")
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let payload = build_azure_iam_groups_payload(saved_profile);
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "embedded-catalog",
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "azure_iam_groups": payload
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct AzureIamGroupsPatchRequest {
    pub(super) workload_group: String,
    pub(super) binding_mode: String,
    pub(super) custom_role_scope: String,
    pub(super) dev_gateway_executor_group: String,
    pub(super) environment: Option<String>,
}

pub(super) async fn api_settings_iam_azure_groups_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AzureIamGroupsPatchRequest>,
) -> Response {
    let verified_actor =
        match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
            Ok(actor) => actor,
            Err((status, code)) => {
                return settings_auth_error_response("settings-iam", status, code)
            }
        };
    let workload_group = req.workload_group.trim().to_ascii_lowercase();
    let binding_mode = req.binding_mode.trim().to_ascii_lowercase();
    let custom_role_scope = req.custom_role_scope.trim().to_ascii_lowercase();
    let devgw_group = req.dev_gateway_executor_group.trim().to_ascii_lowercase();
    let env_name = req
        .environment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("dev")
        .to_ascii_lowercase();

    if !matches!(env_name.as_str(), "dev" | "staging" | "production") {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_environment",
                "message": "environment must be dev, staging, or production"
            }),
        );
    }

    let Ok(catalog) = fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog() else {
        return settings_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "error": "catalog_unavailable",
                "message": "Canonical Azure IAM permission groups catalog could not be loaded"
            }),
        );
    };

    let selection = fdai_contracts::azure_iam_groups::AzureIamProfileSelection {
        workload_group: workload_group.clone(),
        binding_mode: binding_mode.clone(),
        custom_role_scope: custom_role_scope.clone(),
        dev_gateway_executor_group: devgw_group.clone(),
        pim_required: false,
    };

    if let Err(reason) = fdai_domain_core::azure_iam_catalog::validate_profile_selection(
        &catalog, &selection, &env_name,
    ) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_azure_iam_profile",
                "message": reason,
                "validated": false,
                "persisted": false,
                "direct_infra_mutation_blocked": true
            }),
        );
    }

    let draft = json!({
        "workload_group": workload_group,
        "binding_mode": binding_mode,
        "custom_role_scope": custom_role_scope,
        "dev_gateway_executor_group": devgw_group,
        "environment": env_name,
        "pim_required": false,
        "authority": "draft_only",
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    });
    let tfvars_preview = render_azure_iam_tfvars_preview(&draft);

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-iam-azure-groups");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:iam:azure-groups:v1",
                &draft.to_string(),
                &verified_actor,
                "settings.iam.azure_groups.draft",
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
                        "validated": true,
                        "persisted": true,
                        "direct_infra_mutation_blocked": true,
                        "execution_authority": false,
                        "active_selection": draft,
                        "tfvars_preview": tfvars_preview,
                        "receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "local-validator",
            "domain": "settings",
            "panel": "settings-iam",
            "validated": true,
            "persisted": false,
            "direct_infra_mutation_blocked": true,
            "execution_authority": false,
            "active_selection": draft,
            "tfvars_preview": tfvars_preview,
            "reason": "PostgreSQL mutations disabled or offline; validated draft only (zero direct Azure mutation)."
        }),
    )
}

/// Fields about other people that only an Owner reviews (see the RBAC doc, IAM projection).
const OWNER_ONLY_IAM_FIELDS: [&str; 7] = [
    "pending_requests",
    "access_requests",
    "recorded_decisions",
    "managed_users",
    "managed_users_count",
    "revoked_users",
    "revoked_assignments",
];

/// Removes [`OWNER_ONLY_IAM_FIELDS`] for a viewer who isn't an Owner and says so in the payload,
/// so that the screen doesn't show the missing records as zero.
pub(super) fn restrict_iam_data(data: &mut Value, is_owner: bool) {
    if is_owner {
        return;
    }
    if let Some(obj) = data.as_object_mut() {
        for key in OWNER_ONLY_IAM_FIELDS {
            obj.remove(key);
        }
        obj.insert("owner_only_hidden".to_string(), json!(true));
    }
}

fn set_signed_in_principal(data: &mut Value, principal: Option<Value>) {
    if let (Some(principal), Some(obj)) = (principal, data.as_object_mut()) {
        obj.insert("self".to_string(), json!({ "principal": principal }));
    }
}

pub(super) async fn api_settings_iam(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let is_owner = crate::access_gate::private_data_viewer(&state, &headers)
        .await
        .is_owner_role();
    let signed_in = crate::access_gate::signed_in_principal(&state, &headers).await;
    let auth = extract_auth(&headers);
    let (iam_up, self_up) = tokio::join!(
        state.upstream.get_json("/iam", auth),
        state.upstream.get_json("/iam/self", auth),
    );
    let saved_azure_profile = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, "settings:iam:azure-groups:v1")
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let azure_iam_groups = build_azure_iam_groups_payload(saved_azure_profile);
    let invariants = json!({
        "approver_ne_executor": true,
        "self_approval_blocked": true,
        "min_review_reason_chars": 20,
        "direct_infra_mutation_blocked": true,
        "pim_required": false
    });
    let db_configured = state.db.is_configured();
    if iam_up.reachable && iam_up.status == 200 {
        let mut data = json!({
            "iam": iam_up.payload.unwrap_or(Value::Null),
            "self": if self_up.reachable && self_up.status == 200 { self_up.payload.unwrap_or(Value::Null) } else { Value::Null }
        });
        let mut db_connected = false;
        if db_configured {
            if let Some(mut db_data) = repos::settings::fetch_settings_iam(&state.db).await {
                db_connected = true;
                restrict_iam_data(&mut db_data, is_owner);
                let _ = enrich_json_value(&mut data, &db_data);
                if let Some(obj) = data.as_object_mut() {
                    for key in [
                        "pending_requests",
                        "access_requests",
                        "recorded_decisions",
                        "managed_users",
                        "revoked_users",
                        "revoked_assignments",
                        "owner_only_hidden",
                    ] {
                        if !obj.contains_key(key) {
                            if let Some(val) = db_data.get(key) {
                                obj.insert(key.to_string(), val.clone());
                            }
                        }
                    }
                }
            }
        }
        let self_sid = data
            .pointer("/self/principal/subject_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let self_usr = data
            .pointer("/self/principal/username")
            .and_then(Value::as_str)
            .unwrap_or("");
        let needs_principal = is_placeholder_dev_principal(self_sid, self_usr);
        let local_az = if needs_principal && signed_in.is_none() {
            resolve_cached_local_azure_principal().await
        } else {
            None
        };
        if needs_principal {
            set_signed_in_principal(&mut data, signed_in);
        }
        enrich_iam_self_and_session_principals(&mut data, local_az.as_ref());
        let db_degraded = db_configured && !db_connected;
        let mut resp = json!({
            "source": if db_connected { "operator-service+postgres" } else { "operator-service" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "db_connected": db_connected,
            "db_degraded": db_degraded,
            "invariants": invariants,
            "azure_iam_groups": azure_iam_groups,
            "data": data
        });
        if db_configured {
            if let Some(obj) = resp.as_object_mut() {
                obj.insert(
                    "db_writes_allowed".to_string(),
                    json!(state.db.settings_mutations_allowed()),
                );
            }
        }
        return settings_json_response(StatusCode::OK, resp);
    }

    if db_configured {
        if let Some(mut db_data) = repos::settings::fetch_settings_iam(&state.db).await {
            restrict_iam_data(&mut db_data, is_owner);
            // With sign-in, the viewer is the verified person, never the server's Azure account.
            let local_az = if signed_in.is_none() {
                resolve_cached_local_azure_principal().await
            } else {
                None
            };
            set_signed_in_principal(&mut db_data, signed_in);
            enrich_iam_self_and_session_principals(&mut db_data, local_az.as_ref());
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-iam",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "db_connected": true,
                    "db_degraded": false,
                    "invariants": invariants,
                    "azure_iam_groups": azure_iam_groups,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/iam",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-iam"));
        obj.insert("invariants".to_string(), invariants);
        obj.insert("azure_iam_groups".to_string(), azure_iam_groups);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
pub(super) struct IamDecisionRequest {
    pub(super) request_id: String,
    pub(super) decision: String,
    pub(super) reason: String,
    pub(super) actor_subject_id: Option<String>,
    pub(super) requester_subject_id: Option<String>,
    pub(super) target_subject_id: Option<String>,
    pub(super) self_owned: Option<bool>,
}

pub(super) async fn api_settings_iam_decision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamDecisionRequest>,
) -> Response {
    let verified_caller =
        match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
            Ok(actor) => actor,
            Err((status, code)) => {
                return settings_auth_error_response("settings-iam", status, code)
            }
        };
    let req_id = req.request_id.trim();
    if req_id.is_empty() || req_id.len() > MAX_ID_LEN || has_control_chars(req_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_request_id",
                "message": "request_id is required and must not contain control characters"
            }),
        );
    }
    if req.decision != "approve" && req.decision != "reject" {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_decision",
                "message": "decision must be 'approve' or 'reject'"
            }),
        );
    }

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
    let requester = req
        .requester_subject_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let target = req
        .target_subject_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("");

    if has_control_chars(effective_actor)
        || has_control_chars(requester)
        || has_control_chars(target)
        || effective_actor.len() > MAX_ID_LEN
        || requester.len() > MAX_ID_LEN
        || target.len() > MAX_ID_LEN
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_subject_id",
                "message": "Subject identifiers must not contain control characters or exceed 128 chars"
            }),
        );
    }

    let key_seg = sanitize_kv_segment(req_id);
    let db_mutations_active = state.db.settings_mutations_allowed();
    let (stored_request, existing_decision) = if db_mutations_active {
        let req_kv_key = format!("settings:iam:request:{key_seg}");
        let dec_kv_key = format!("settings:iam:decision:{key_seg}");
        let (req_res, dec_res) = tokio::join!(
            repos::settings::fetch_kv_exact(&state.db, &req_kv_key),
            repos::settings::fetch_kv_exact(&state.db, &dec_kv_key),
        );
        let req_opt = match req_res {
            Ok(v) => v.map(|(val, _)| val),
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        };
        let dec_opt = match dec_res {
            Ok(v) => v.map(|(val, _)| val),
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        };
        (req_opt, dec_opt)
    } else {
        (None, None)
    };

    let resolved_subjects = match validate_authoritative_decision(
        effective_actor,
        requester,
        target,
        req.self_owned == Some(true),
        stored_request.as_ref(),
        existing_decision.as_ref(),
        db_mutations_active,
    ) {
        Ok(subjects) => subjects,
        Err((status, code, msg)) => {
            let mut body = json!({
                "error": code,
                "message": msg
            });
            if code == "self_approval_blocked" {
                if let Some(obj) = body.as_object_mut() {
                    obj.insert(
                        "invariants".to_string(),
                        json!({
                            "approver_ne_executor": true,
                            "self_approval_blocked": true
                        }),
                    );
                }
            }
            return settings_json_response(status, body);
        }
    };

    let trimmed_reason = req.reason.trim();
    if has_control_chars(trimmed_reason) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_reason_characters",
                "message": "Review reason must not contain control characters"
            }),
        );
    }
    let reason_len = trimmed_reason.chars().count();
    if !(20..=MAX_REASON_LEN).contains(&reason_len) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "reason_too_short",
                "message": "Review reason must be between 20 and 1000 characters",
                "min_chars": 20,
                "max_chars": MAX_REASON_LEN,
                "actual_chars": reason_len
            }),
        );
    }

    let decision_record = json!({
        "request_id": req_id,
        "decision": req.decision,
        "reason": trimmed_reason,
        "actor_subject_id": effective_actor,
        "requester_subject_id": resolved_subjects.requester_subject_id,
        "target_subject_id": resolved_subjects.target_subject_id,
        "requested_role": resolved_subjects.requested_role,
        "scope": resolved_subjects.scope,
        "authority": "proposal_only",
        "execution_authority": false,
        "self_approval_blocked": true
    });

    let upstream_ok = self_up.reachable && self_up.status == 200;

    if db_mutations_active {
        let kv_key = format!("settings:iam:decision:{key_seg}");
        let idem = extract_idempotency_key(&headers, "settings-iam-decision");
        let actor_label = if effective_actor.is_empty() {
            "console-v1-operator"
        } else {
            effective_actor
        };
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &decision_record.to_string(),
                actor_label,
                "settings.iam.decision",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": if upstream_ok { "operator-service+postgres" } else { "postgres-direct" },
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "request_id": req_id,
                        "decision": req.decision,
                        "authority": "proposal_only",
                        "execution_authority": false,
                        "self_approval_blocked": true,
                        "provider_mutation_required": true,
                        "persisted": true,
                        "db_receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    let status_label = if upstream_ok || state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if upstream_ok {
        "operator-service"
    } else if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v1-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "request_id": req_id,
            "decision": req.decision,
            "authority": "proposal_only",
            "execution_authority": false,
            "self_approval_blocked": true,
            "provider_mutation_required": true,
            "persisted": false
        }),
    )
}

pub(super) const ASSIGNABLE_IAM_ROLES: [&str; 4] = ["Reader", "Contributor", "Approver", "Owner"];
pub(super) const PANTHEON_AGENT_NAMES: [&str; 15] = [
    "Odin", "Thor", "Forseti", "Huginn", "Heimdall", "Var", "Vidar", "Bragi", "Saga", "Mimir",
    "Norns", "Muninn", "Njord", "Freyr", "Loki",
];

pub(super) fn normalize_assignable_role(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    ASSIGNABLE_IAM_ROLES
        .iter()
        .copied()
        .find(|r| r.eq_ignore_ascii_case(trimmed))
}

pub(super) fn normalize_pantheon_agent(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    PANTHEON_AGENT_NAMES
        .iter()
        .copied()
        .find(|a| a.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Deserialize)]
pub(super) struct IamUserAssignRequest {
    pub(super) subject_id: String,
    pub(super) display_name: Option<String>,
    pub(super) principal_kind: Option<String>,
    pub(super) role: String,
    pub(super) scope: Option<String>,
    pub(super) justification: String,
    pub(super) actor_subject_id: Option<String>,
}

pub(super) async fn api_settings_iam_user_assign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamUserAssignRequest>,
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
    if req.role.trim().eq_ignore_ascii_case("breakglass")
        || req.role.trim().eq_ignore_ascii_case("break-glass")
    {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "break_glass_assignment_forbidden",
                "message": "Break-Glass roles cannot be assigned from the Console."
            }),
        );
    }
    let Some(role) = normalize_assignable_role(&req.role) else {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_iam_role",
                "message": "Role must be one of: Reader, Contributor, Approver, Owner."
            }),
        );
    };
    let kind = match req
        .principal_kind
        .as_deref()
        .unwrap_or("user")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "user" | "person" => "user",
        "group" => "group",
        _ => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_principal_kind",
                    "message": "Principal type must be 'user' or 'group'."
                }),
            );
        }
    };
    let display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(subject_id);
    if display_name.len() > MAX_ID_LEN || has_control_chars(display_name) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_display_name",
                "message": "Display name contains control characters or exceeds maximum length."
            }),
        );
    }
    let scope = req
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("subscription");
    if scope.len() > MAX_ID_LEN
        || has_control_chars(scope)
        || scope.contains("..")
        || scope.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_scope",
                "message": "Target scope value is invalid."
            }),
        );
    }
    let justification = req.justification.trim();
    if has_control_chars(justification) || justification.chars().count() < 10 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "justification_too_short",
                "message": "Role assignment reason must be at least 10 characters."
            }),
        );
    }
    if justification.chars().count() > 500 {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "justification_too_long",
                "message": "Role assignment reason must not exceed 500 characters."
            }),
        );
    }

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
    if !effective_actor.is_empty()
        && effective_actor.eq_ignore_ascii_case(subject_id)
        && role == "Owner"
    {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "self_escalation_blocked",
                "message": "Cannot self-assign the Owner role. Submit a permission request for another Owner to approve."
            }),
        );
    }

    let assigned_by = if effective_actor.is_empty() {
        "console-v1-operator"
    } else {
        effective_actor
    };
    let record = json!({
        "subject_id": subject_id,
        "display_name": display_name,
        "principal_kind": kind,
        "role": role,
        "scope": scope,
        "justification": justification,
        "assigned_by": assigned_by,
        "authority": "console_iam_assignment",
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    });

    if state.db.settings_mutations_allowed() {
        let key_seg = sanitize_kv_segment(subject_id);
        let kv_key = format!("settings:iam:user:{key_seg}");
        let idem = extract_idempotency_key(&headers, "settings-iam-user-assign");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                assigned_by,
                "settings.iam.user_assign",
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
                        "user": record,
                        "db_receipt": receipt
                    }),
                )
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
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "user": record
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct IamAccessRequestCreate {
    pub(super) requester_subject_id: String,
    pub(super) target_subject_id: Option<String>,
    pub(super) requested_role: String,
    pub(super) scope: Option<String>,
    pub(super) reason: String,
}

pub(super) async fn api_settings_iam_request_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamAccessRequestCreate>,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("iam", status, code);
    }
    let requester = req.requester_subject_id.trim();
    if requester.is_empty() || requester.len() > MAX_ID_LEN || has_control_chars(requester) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_requester_subject_id",
                "message": "Enter requester identifier (email or account ID)."
            }),
        );
    }
    let target = req
        .target_subject_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(requester);
    if target.len() > MAX_ID_LEN || has_control_chars(target) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_target_subject_id",
                "message": "Target principal identifier is invalid."
            }),
        );
    }
    if req.requested_role.trim().eq_ignore_ascii_case("breakglass")
        || req
            .requested_role
            .trim()
            .eq_ignore_ascii_case("break-glass")
    {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "break_glass_request_forbidden",
                "message": "Break-Glass roles cannot be requested through the Console."
            }),
        );
    }
    let Some(requested_role) = normalize_assignable_role(&req.requested_role) else {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_iam_role",
                "message": "Requested role must be one of: Reader, Contributor, Approver, Owner."
            }),
        );
    };
    let scope = req
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("subscription");
    if scope.len() > MAX_ID_LEN
        || has_control_chars(scope)
        || scope.contains("..")
        || scope.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_scope",
                "message": "Target scope value is invalid."
            }),
        );
    }
    let reason = req.reason.trim();
    if has_control_chars(reason) || reason.chars().count() < 20 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "review_reason_too_short",
                "message": "Permission request reason must be at least 20 characters with specific justification."
            }),
        );
    }
    if reason.chars().count() > 500 {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "review_reason_too_long",
                "message": "Permission request reason must not exceed 500 characters."
            }),
        );
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let request_id = generate_iam_request_id(now_ms);
    let record = json!({
        "request_id": request_id,
        "requester_subject_id": requester,
        "target_subject_id": target,
        "requested_role": requested_role,
        "scope": scope,
        "reason": reason,
        "status": "pending",
        "self_approval_blocked": true,
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let key_seg = sanitize_kv_segment(&request_id);
        let kv_key = format!("settings:iam:request:{key_seg}");
        let idem = extract_idempotency_key(&headers, "settings-iam-request-create");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                requester,
                "settings.iam.request_create",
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
                        "request": record,
                        "db_receipt": receipt
                    }),
                )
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
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "request": record
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct IamAssignmentUpsertRequest {
    pub(super) agent: String,
    pub(super) duty: String,
    pub(super) assignee_id: String,
    pub(super) assignee_name: Option<String>,
    pub(super) role: Option<String>,
    pub(super) justification: String,
    pub(super) actor_subject_id: Option<String>,
}

pub(super) async fn api_settings_iam_assignment_upsert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamAssignmentUpsertRequest>,
) -> Response {
    let verified_actor =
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
                "message": "Select one of the 15 canonical Pantheon agents."
            }),
        );
    };
    let duty = match req.duty.trim().to_ascii_lowercase().as_str() {
        "primary" => "primary",
        "backup" => "backup",
        "escalation" => "escalation",
        _ => {
            return settings_json_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "error": "invalid_assignment_duty",
                    "message": "Stewardship role must be one of: primary, backup, escalation."
                }),
            );
        }
    };
    let assignee_id = req.assignee_id.trim();
    if assignee_id.is_empty() || assignee_id.len() > MAX_ID_LEN || has_control_chars(assignee_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_assignee_id",
                "message": "Enter steward identifier (email or account ID)."
            }),
        );
    }
    let assignee_name = req
        .assignee_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(assignee_id);
    if assignee_name.len() > MAX_ID_LEN || has_control_chars(assignee_name) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_assignee_name",
                "message": "Steward display name is invalid."
            }),
        );
    }
    let role = match req.role.as_deref() {
        Some(raw) if !raw.trim().is_empty() => match normalize_assignable_role(raw) {
            Some(r) => r,
            None => {
                return settings_json_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "error": "invalid_iam_role",
                        "message": "Role must be one of: Reader, Contributor, Approver, Owner."
                    }),
                );
            }
        },
        _ => "Approver",
    };
    let justification = req.justification.trim();
    if has_control_chars(justification) || justification.chars().count() < 10 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "justification_too_short",
                "message": "Steward assignment reason must be at least 10 characters."
            }),
        );
    }

    let actor_label = if state.db.is_configured() || verified_actor != "console-v1-offline-dryrun" {
        verified_actor.as_str()
    } else {
        req.actor_subject_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !has_control_chars(s))
            .unwrap_or("console-v1-operator")
    };

    let record = json!({
        "agent": agent,
        "duty": duty,
        "assignee_id": assignee_id,
        "assignee_name": assignee_name,
        "role": role,
        "justification": justification,
        "assigned_by": actor_label,
        "authority": "stewardship_assignment_only",
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let kv_key = format!(
            "settings:iam:assignment:{}:{}",
            agent.to_ascii_lowercase(),
            duty
        );
        let idem = extract_idempotency_key(&headers, "settings-iam-assignment");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                actor_label,
                "settings.iam.assignment_upsert",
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
                        "assignment": record,
                        "db_receipt": receipt
                    }),
                )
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
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "assignment": record
        }),
    )
}

fn filter_auxiliary_webhooks(webhooks: Vec<Value>, a1_bidirectional: &Value) -> Vec<Value> {
    let primary_slack_bot_active = a1_bidirectional
        .pointer("/slack/bot_token_configured")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !primary_slack_bot_active {
        return webhooks;
    }
    webhooks
        .into_iter()
        .filter(|wh| wh.get("id").and_then(Value::as_str) != Some("slack-bot-ops-prd"))
        .collect()
}

/// Account that is signed in to this request. Falls back to nothing, never to another actor.
pub(super) fn signed_in_account(iam_self: &crate::upstream::UpstreamOutcome) -> Option<String> {
    if !iam_self.reachable || iam_self.status != 200 {
        return None;
    }
    let principal = iam_self.payload.as_ref()?.get("principal")?;
    let text = |key: &str| {
        principal.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    };
    let account = text("username").or_else(|| text("subject_id"))?;
    if is_placeholder_dev_principal(text("subject_id").unwrap_or(""), account) {
        return None;
    }
    Some(String::from(account))
}

pub(super) async fn api_settings_integrations_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let (rt_up, inbox_up, iam_up) = tokio::join!(
        state.upstream.get_json("/runtime/settings", auth),
        state.upstream.get_json("/notifications/inbox", auth),
        state.upstream.get_json("/iam/self", auth),
    );
    let signed_in = signed_in_account(&iam_up);
    let email_preview = json!({
        "scripts_blocked": true,
        "boundary": "notification_only",
        "execution_authority": false,
        "measurement_status": "not-measured",
        "subject": Value::Null,
        "text": Value::Null
    });
    let env_webhooks = merge_configured_webhooks(None, None);
    let base_channels_boundary = json!({
        "a1_approval": {
            "channel": "microsoft-teams-bidirectional",
            "boundary": "a1_approval_callback",
            "configured": false,
            "status": "not-measured",
            "secrets_exposed": false
        },
        "a2_a4_notifications": env_webhooks
    });

    if rt_up.reachable && rt_up.status == 200 {
        let mut data = json!({
            "runtime_settings": rt_up.payload.unwrap_or(Value::Null),
            "notifications_inbox": if inbox_up.reachable && inbox_up.status == 200 { inbox_up.payload.unwrap_or(Value::Null) } else { Value::Null }
        });
        let mut resolved_email_preview = email_preview.clone();
        let mut slack_oauth = build_slack_oauth_summary(&headers, None);
        let mut a1_bidirectional =
            build_a1_bidirectional_summary(&headers, None, Some(&state.workspace_root));
        let mut db_enriched = false;
        let mut raw_webhooks = merge_configured_webhooks(None, Some(&state.workspace_root));
        let mut primary_configured = false;
        if state.db.is_configured() {
            if let Some(db_data) = repos::settings::fetch_settings_integrations(&state.db).await {
                primary_configured = db_data
                    .pointer("/channel_links/primary_transport_configured")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                raw_webhooks = merge_configured_webhooks(
                    db_data.get("configured_webhooks"),
                    Some(&state.workspace_root),
                );
                slack_oauth = build_slack_oauth_summary(&headers, db_data.get("slack_oauth_saved"));
                a1_bidirectional = build_a1_bidirectional_summary(
                    &headers,
                    db_data.get("a1_bidirectional_saved"),
                    Some(&state.workspace_root),
                );
                if let Some(lp) = db_data.get("live_preview") {
                    if lp.get("subject").and_then(Value::as_str).is_some() {
                        resolved_email_preview = json!({
                            "scripts_blocked": true,
                            "boundary": "notification_only",
                            "execution_authority": false,
                            "measurement_status": "measured",
                            "subject": lp.get("subject").cloned().unwrap_or(Value::Null),
                            "scope": lp.get("scope").cloned().unwrap_or(Value::Null),
                            "evidence": lp.get("evidence").cloned().unwrap_or(Value::Null),
                            "text": lp.get("text").cloned().unwrap_or(Value::Null)
                        });
                    }
                }
                db_enriched = enrich_json_value(&mut data, &db_data);
            }
        }
        enrich_a1_bidirectional_live(
            &mut a1_bidirectional,
            &state,
            &headers,
            Some(&state.workspace_root),
        )
        .await;
        let configured_webhooks = filter_auxiliary_webhooks(raw_webhooks, &a1_bidirectional);
        let channels_boundary = json!({
            "a1_approval": {
                "channel": a1_bidirectional.get("active_provider").and_then(Value::as_str).unwrap_or("teams"),
                "boundary": "a1_approval_callback",
                "configured": primary_configured
                    || a1_bidirectional.pointer("/slack/bot_token_configured").and_then(Value::as_bool).unwrap_or(false),
                "status": a1_bidirectional.pointer("/slack/gateway_status/live_connection_state").and_then(Value::as_str).unwrap_or("not-measured"),
                "secrets_exposed": false
            },
            "a2_a4_notifications": configured_webhooks
        });
        let mut resp = json!({
            "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "secrets_exposed": false,
            "signed_in_account": signed_in,
            "channels_boundary": channels_boundary,
            "slack_oauth": slack_oauth,
            "a1_bidirectional": a1_bidirectional,
            "email_preview": resolved_email_preview,
            "easm_connectors": repos::operations::easm_live_poller::build_easm_integrations_summary(),
            "data": data
        });
        if state.db.is_configured() {
            if let Some(obj) = resp.as_object_mut() {
                obj.insert(
                    "db_writes_allowed".to_string(),
                    json!(state.db.settings_mutations_allowed()),
                );
            }
        }
        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        static SETTINGS_INT_DB_CACHE: std::sync::OnceLock<
            crate::perf_http::SingleflightTtlCache<u64, Value>,
        > = std::sync::OnceLock::new();
        let cache = SETTINGS_INT_DB_CACHE.get_or_init(|| {
            crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(5), 8)
        });
        let scope = state.db.cache_scope_key();
        let db = state.db.clone();
        let cached_opt = cache
            .get_or_try_load(scope, false, || async move {
                repos::settings::fetch_settings_integrations(&db)
                    .await
                    .ok_or(Value::Null)
            })
            .await
            .ok();
        if let Some(db_data) = cached_opt {
            let primary_configured = db_data
                .pointer("/channel_links/primary_transport_configured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let raw_webhooks = merge_configured_webhooks(
                db_data.get("configured_webhooks"),
                Some(&state.workspace_root),
            );
            let slack_oauth = build_slack_oauth_summary(&headers, db_data.get("slack_oauth_saved"));
            let mut a1_bidirectional = build_a1_bidirectional_summary(
                &headers,
                db_data.get("a1_bidirectional_saved"),
                Some(&state.workspace_root),
            );
            enrich_a1_bidirectional_live(
                &mut a1_bidirectional,
                &state,
                &headers,
                Some(&state.workspace_root),
            )
            .await;
            let configured_webhooks = filter_auxiliary_webhooks(raw_webhooks, &a1_bidirectional);
            let db_channels_boundary = json!({
                "a1_approval": {
                    "channel": a1_bidirectional.get("active_provider").and_then(Value::as_str).unwrap_or("teams"),
                    "boundary": "a1_approval_callback",
                    "configured": primary_configured
                        || a1_bidirectional.pointer("/slack/bot_token_configured").and_then(Value::as_bool).unwrap_or(false),
                    "status": a1_bidirectional.pointer("/slack/gateway_status/live_connection_state").and_then(Value::as_str).unwrap_or("not-measured"),
                    "secrets_exposed": false
                },
                "a2_a4_notifications": configured_webhooks
            });
            let db_email_preview = match db_data.get("live_preview") {
                Some(lp) if lp.get("subject").and_then(Value::as_str).is_some() => json!({
                    "scripts_blocked": true,
                    "boundary": "notification_only",
                    "execution_authority": false,
                    "measurement_status": "measured",
                    "subject": lp.get("subject").cloned().unwrap_or(Value::Null),
                    "scope": lp.get("scope").cloned().unwrap_or(Value::Null),
                    "evidence": lp.get("evidence").cloned().unwrap_or(Value::Null),
                    "text": lp.get("text").cloned().unwrap_or(Value::Null)
                }),
                _ => email_preview.clone(),
            };
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-integrations",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "secrets_exposed": false,
                    "signed_in_account": signed_in,
                    "channels_boundary": db_channels_boundary,
                    "slack_oauth": slack_oauth,
                    "a1_bidirectional": a1_bidirectional,
                    "email_preview": db_email_preview,
                    "easm_connectors": repos::operations::easm_live_poller::build_easm_integrations_summary(),
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/runtime/settings",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-integrations"));
        obj.insert("secrets_exposed".to_string(), json!(false));
        obj.insert("channels_boundary".to_string(), base_channels_boundary);
        obj.insert(
            "slack_oauth".to_string(),
            build_slack_oauth_summary(&headers, None),
        );
        obj.insert(
            "a1_bidirectional".to_string(),
            build_a1_bidirectional_summary(&headers, None, None),
        );
        obj.insert("email_preview".to_string(), email_preview);
        obj.insert(
            "easm_connectors".to_string(),
            repos::operations::easm_live_poller::build_easm_integrations_summary(),
        );
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
pub(super) struct IntegrationsPatchRequest {
    pub(super) email_mode: Option<String>,
    pub(super) custom_email: Option<String>,
    pub(super) ocr_provider: Option<String>,
}

pub(super) async fn api_settings_integrations_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IntegrationsPatchRequest>,
) -> Response {
    let verified_actor =
        match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
            Ok(actor) => actor,
            Err((status, code)) => {
                return settings_auth_error_response("settings-integrations", status, code);
            }
        };
    let email_mode = req.email_mode.as_deref().map(str::trim);
    let ocr_provider = req.ocr_provider.as_deref().map(str::trim);
    if email_mode.is_none() && ocr_provider.is_none() && req.custom_email.is_none() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_integrations_patch",
                "message": "At least one non-secret integration preference must be provided"
            }),
        );
    }
    if let Some(mode) = email_mode {
        if mode != "login" && mode != "custom" {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_email_mode",
                    "message": "email_mode must be 'login' or 'custom'"
                }),
            );
        }
        if mode == "custom" {
            let email = req.custom_email.as_deref().map(str::trim).unwrap_or("");
            if !is_valid_email_addr(email) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_custom_email",
                        "message": "custom_email must be a valid email address when email_mode is 'custom'"
                    }),
                );
            }
        }
    }
    let normalized_ocr = if let Some(ocr) = ocr_provider {
        match ocr {
            "local_rust" | "local_python" => Some("local_rust"),
            "azure_doc_intel" | "azure_document_intelligence" => Some("azure_doc_intel"),
            _ => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_ocr_provider",
                        "message": "ocr_provider must be 'local_rust' or 'azure_doc_intel'"
                    }),
                );
            }
        }
    } else {
        None
    };

    let normalized = json!({
        "email_mode": email_mode.unwrap_or("login"),
        "custom_email": if email_mode == Some("custom") {
            req.custom_email.as_deref().map(str::trim)
        } else {
            None
        },
        "ocr_provider": normalized_ocr.unwrap_or("local_rust"),
        "secrets_exposed": false,
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-integrations-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:integrations:v1",
                &normalized.to_string(),
                &verified_actor,
                "settings.integrations.patch",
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
                        "panel": "settings-integrations",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "secrets_exposed": false,
                        "db_receipt": receipt,
                        "data": normalized
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-integrations", &err_code);
            }
        }
    }

    let status_label = if state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "validated": true,
            "persisted": false,
            "secrets_exposed": false,
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline or unauthenticated"
            },
            "normalized": normalized
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct IntegrationTestRequest {
    pub(super) channel: String,
    pub(super) webhook_url: Option<String>,
    pub(super) boundary: Option<String>,
}

pub(super) async fn api_settings_integrations_test(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IntegrationTestRequest>,
) -> Response {
    let verified_actor =
        match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
            Ok(actor) => actor,
            Err((status, code)) => {
                return settings_auth_error_response("settings-integrations", status, code);
            }
        };
    let channel = req.channel.trim();
    if channel.is_empty() || channel.len() > MAX_ID_LEN || has_control_chars(channel) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_channel",
                "message": "channel name is required and must not contain control characters"
            }),
        );
    }

    if channel == "document_ocr" {
        let probe = tokio::task::spawn_blocking(|| {
            fdai_http_runtime::local_ocr::probe_local_rust_ocr(
                &fdai_http_runtime::local_ocr::LocalOcrConfig::default(),
            )
        })
        .await
        .unwrap_or_default();
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "local-rust-ocr",
                "domain": "settings",
                "panel": "settings-integrations",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "channel": "document_ocr",
                "provider": probe.provider,
                "engine": probe.engine,
                "engine_version": probe.engine_version,
                "available": probe.available,
                "korean_enabled": probe.korean_enabled,
                "english_enabled": probe.english_enabled,
                "languages": probe.languages,
                "pdf_rasterizer": probe.pdf_rasterizer,
                "probe_latency_ms": probe.probe_latency_ms,
                "reason": probe.reason,
                "secrets_exposed": false,
                "execution_authority": false,
                "persisted": false
            }),
        );
    }

    let masked_url = if let Some(ref url) = req.webhook_url {
        let normalized_url = normalize_test_webhook_url(url);
        if !normalized_url.is_empty() && !is_safe_webhook_url(normalized_url) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "unsafe_webhook_url",
                    "message": "webhook_url must use HTTPS without userinfo and cannot target private, loopback, link-local, or internal addresses"
                }),
            );
        }
        Some(mask_webhook_url(normalized_url))
    } else {
        None
    };

    let boundary = match req.boundary.as_deref() {
        Some("a1_approval_callback") => "a1_approval_callback",
        _ => "notification_only",
    };

    let auth = extract_auth(&headers);
    let rt_up = state.upstream.get_json("/runtime/settings", auth).await;
    let upstream_ok = rt_up.reachable && rt_up.status == 200;

    let is_slack_channel = channel.to_ascii_lowercase().contains("slack");
    let slack_probe = if is_slack_channel {
        let root_opt = Some(state.workspace_root.as_path());
        let saved_kv = if state.db.is_configured() {
            repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
                .await
                .ok()
                .flatten()
                .map(|(v, _)| v)
        } else {
            None
        };
        let mut summary = build_a1_bidirectional_summary(&headers, saved_kv.as_ref(), root_opt);
        enrich_a1_bidirectional_live(&mut summary, &state, &headers, root_opt).await;
        Some(summary)
    } else {
        None
    };

    let gateway_status = slack_probe
        .as_ref()
        .and_then(|s| s.pointer("/slack/gateway_status"))
        .cloned();
    let slack_live_state = gateway_status
        .as_ref()
        .and_then(|g| g.get("live_connection_state"))
        .and_then(Value::as_str);
    let slack_has_config_gap = slack_probe.as_ref().is_some_and(|s| {
        s.pointer("/slack/app_id_mismatch")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || s.pointer("/slack/missing_required_scopes")
                .and_then(Value::as_array)
                .is_some_and(|arr| !arr.is_empty())
    });
    let delivery_status = if slack_has_config_gap {
        "config_mismatch"
    } else {
        match slack_live_state {
            Some("connected") => "verified_boundary",
            Some("operator_offline") => "operator_offline",
            Some("socket_disconnected") => "socket_disconnected",
            _ if upstream_ok => "verified_boundary",
            _ => "not-measured",
        }
    };

    let masked_receipt = json!({
        "channel": channel,
        "boundary": boundary,
        "url_masked": masked_url,
        "secrets_exposed": false,
        "ssrf_guard": "enforced",
        "delivery_status": delivery_status,
        "gateway_status": gateway_status
    });
    if state.db.settings_mutations_allowed() {
        let seg = sanitize_kv_segment(channel);
        let kv_key = format!("settings:integrations:test:{seg}");
        let idem = extract_idempotency_key(&headers, "settings-integrations-test");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &masked_receipt.to_string(),
                &verified_actor,
                "settings.integrations.test",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": if upstream_ok { "operator-service+postgres" } else { "postgres-direct" },
                        "domain": "settings",
                        "panel": "settings-integrations",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "channel": channel,
                        "boundary": boundary,
                        "url_masked": masked_url,
                        "secrets_exposed": false,
                        "ssrf_guard": "enforced",
                        "delivery_status": delivery_status,
                        "gateway_status": gateway_status,
                        "a1_bidirectional": slack_probe,
                        "persisted": true,
                        "db_receipt": receipt,
                        "note": if upstream_ok {
                            "Channel boundary validated against operator-service and masked receipt recorded in PostgreSQL without exposing secrets."
                        } else {
                            "Masked boundary receipt recorded in PostgreSQL; operator-service is offline so live delivery remains unverified."
                        }
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-integrations", &error),
        }
    }

    let status_label = if upstream_ok || state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if upstream_ok {
        "operator-service"
    } else if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v1-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "channel": channel,
            "boundary": boundary,
            "url_masked": masked_url,
            "secrets_exposed": false,
            "ssrf_guard": "enforced",
            "delivery_status": delivery_status,
            "gateway_status": gateway_status,
            "a1_bidirectional": slack_probe,
            "persisted": false,
            "note": if upstream_ok {
                "Channel boundary validated against operator-service runtime configuration without exposing secrets."
            } else {
                "operator-service offline or unauthenticated; webhook delivery is not-measured (never fabricated as sent)."
            }
        }),
    )
}

pub(super) async fn probe_service_healthz(name: &'static str, port: u16, base_url: &str) -> Value {
    let trimmed = base_url.trim_end_matches('/');
    let url = format!("{trimmed}/healthz");
    let Ok(uri) = url.parse::<Uri>() else {
        return json!({
            "service": name,
            "port": port,
            "healthz_path": "/healthz",
            "status": "not-measured",
            "http_status": Value::Null,
            "latency_ms": Value::Null,
            "measurement_state": "not-measured"
        });
    };

    let http = diagnostic_http_client();

    let Ok(req) = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("accept", "application/json")
        .body(Full::new(Bytes::new()))
    else {
        return json!({
            "service": name,
            "port": port,
            "healthz_path": "/healthz",
            "status": "not-measured",
            "http_status": Value::Null,
            "latency_ms": Value::Null,
            "measurement_state": "not-measured"
        });
    };

    let is_loopback = crate::upstream::is_loopback_base_url(base_url);
    let probe_timeout = if is_loopback {
        Duration::from_millis(350)
    } else {
        Duration::from_millis(2_500)
    };
    let body_timeout = if is_loopback {
        Duration::from_millis(150)
    } else {
        Duration::from_millis(1_000)
    };
    let started = Instant::now();
    let res = timeout(probe_timeout, http.request(req)).await;
    match res {
        Ok(Ok(resp)) => {
            let code = resp.status().as_u16();
            let parsed_body: Option<Value> =
                match timeout(body_timeout, resp.into_body().collect()).await {
                    Ok(Ok(collected)) => {
                        let bytes = collected.to_bytes();
                        if bytes.len() <= 8192 {
                            serde_json::from_slice::<Value>(&bytes).ok()
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let rss_mb = parsed_body
                .as_ref()
                .and_then(|v| v.get("rss_mb"))
                .and_then(Value::as_f64);
            let uptime_seconds = parsed_body
                .as_ref()
                .and_then(|v| v.get("uptime_seconds"))
                .and_then(Value::as_u64);
            let mut out = json!({
                "service": name,
                "port": port,
                "healthz_path": "/healthz",
                "status": if code == 200 { "healthy" } else { "degraded" },
                "http_status": code,
                "latency_ms": elapsed_ms,
                "measurement_state": "measured"
            });
            if let Some(mb) = rss_mb {
                out["rss_mb"] = json!(mb);
            }
            if let Some(up) = uptime_seconds {
                out["uptime_seconds"] = json!(up);
                let up_label = if up >= 86_400 {
                    format!("{}d {}h", up / 86_400, (up % 86_400) / 3_600)
                } else if up >= 3_600 {
                    format!("{}h {}m", up / 3_600, (up % 3_600) / 60)
                } else if up >= 60 {
                    format!("{}m {}s", up / 60, up % 60)
                } else {
                    format!("{up}s")
                };
                out["uptime"] = json!(up_label);
            }
            out
        }
        _ => json!({
            "service": name,
            "port": port,
            "healthz_path": "/healthz",
            "status": "not-measured",
            "http_status": Value::Null,
            "latency_ms": Value::Null,
            "measurement_state": "not-measured"
        }),
    }
}

#[cfg(test)]
mod signed_in_account_tests {
    use super::*;

    #[test]
    fn only_the_requests_own_account_is_returned() {
        let outcome = |status: u16, payload: Value| crate::upstream::UpstreamOutcome {
            reachable: true,
            status,
            payload: Some(payload),
        };
        let user = json!({ "principal": { "subject_id": "abc", "username": "op@example.com" } });
        assert_eq!(signed_in_account(&outcome(200, user.clone())).as_deref(), Some("op@example.com"));
        assert_eq!(signed_in_account(&outcome(401, user)), None);
        assert_eq!(signed_in_account(&outcome(200, json!({ "principal": Value::Null }))), None);
    }
}
