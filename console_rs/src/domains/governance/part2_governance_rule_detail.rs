//! SRP submodule `part2_governance_rule_detail` split from `governance`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_governance_rule_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let trimmed = rule_id.trim();
    if !is_safe_rule_id(trimmed) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({"error": "Invalid rule ID format."}),
        );
    }
    let empty_params = HashMap::new();
    let live_outcomes = if should_fetch_live_shield_outcomes(&empty_params, Some(trimmed)) {
        fetch_live_shield_outcomes(&state, &headers).await
    } else {
        None
    };
    let mut data =
        gov_repo::fetch_rule_detail_with_outcomes(&state.db, trimmed, live_outcomes.as_ref()).await;
    if state.stencil.is_watermark_free_lite() {
        gov_repo::apply_observe_only_modes(&mut data);
    }
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": format!("/api/v1/governance/rules/{trimmed}"),
            "measurement_state": mstate,
            "data": data
        }),
    )
}

pub(super) async fn sync_exemption_to_core_gateway(
    state: &AppState,
    headers: &HeaderMap,
    sync_payload: Value,
) -> Result<&'static str, (StatusCode, Value)> {
    let auth = extract_auth(headers);
    let op_token = headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut extra_hdrs: Vec<(&str, &str)> = Vec::new();
    if let Some(tok) = op_token {
        extra_hdrs.push((HEADER_OPERATOR_TOKEN, tok));
    }

    // Direct Core Control Plane sync when FDAI_CORE_URL is configured; otherwise forward via upstream.
    let sync_outcome = if let Ok(core_base) = std::env::var("FDAI_CORE_URL") {
        let trimmed_base = core_base.trim().trim_end_matches('/');
        if trimmed_base.starts_with("http://") || trimmed_base.starts_with("https://") {
            let core_client = crate::upstream::UpstreamClient::new(trimmed_base.to_string());
            core_client
                .post_json_with_headers(
                    "/api/v1/security/subscription-shield/exemptions/sync",
                    sync_payload,
                    auth,
                    &extra_hdrs,
                )
                .await
        } else {
            state
                .upstream
                .post_json_with_headers(
                    "/api/v1/security/subscription-shield/exemptions/sync",
                    sync_payload,
                    auth,
                    &extra_hdrs,
                )
                .await
        }
    } else {
        state
            .upstream
            .post_json_with_headers(
                "/api/v1/security/subscription-shield/exemptions/sync",
                sync_payload,
                auth,
                &extra_hdrs,
            )
            .await
    };
    if sync_outcome.reachable {
        if (200..300).contains(&sync_outcome.status) {
            return Ok("synced");
        }
        if matches!(sync_outcome.status, 400 | 401 | 403 | 409) {
            let st = StatusCode::from_u16(sync_outcome.status).unwrap_or(StatusCode::CONFLICT);
            return Err((
                st,
                sync_outcome.payload.unwrap_or_else(|| {
                    governance_error_payload(
                        "locked_constitutional_floor",
                        "upstream core-control-plane rejected exemption sync",
                    )
                }),
            ));
        }
    }
    Ok("pending_async_sync")
}

pub(super) async fn api_governance_exemptions_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "error": governance_error_payload("invalid_authorization_header", msg) }),
        );
    }
    let data = gov_repo::list_governance_exemptions(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/exemptions",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

pub(super) async fn api_governance_exemptions_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<gov_repo::GovernanceExemptionCreateReq>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/exemptions",
                    "error": err_val
                }),
            );
        }
    };
    let (_, _, sync_payload) = match gov_repo::validate_governance_exemption_request(&req) {
        Ok(v) => v,
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/exemptions",
                    "error": err_val
                }),
            );
        }
    };
    let core_sync_status =
        match sync_exemption_to_core_gateway(&state, &headers, sync_payload).await {
            Ok(st) => st,
            Err((status, err_val)) => {
                return json_no_store_status(
                    status,
                    json!({
                        "domain": "governance",
                        "endpoint": "/api/v1/governance/exemptions",
                        "core_sync_status": "upstream_rejected",
                        "error": err_val
                    }),
                );
            }
        };
    let idem = mutation_idempotency_key(&headers, &format!("gov-ex-{}", req.exemption_id.trim()));
    match gov_repo::create_governance_exemption(&state.db, &req, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/exemptions",
                "core_synced": core_sync_status == "synced",
                "core_sync_status": core_sync_status,
                "data": val
            }),
        ),
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/exemptions",
                    "error": err_val
                }),
            )
        }
    }
}

pub(super) async fn revoke_exemption_on_core_gateway(
    state: &AppState,
    headers: &HeaderMap,
    exemption_id: &str,
) -> Result<&'static str, (StatusCode, Value)> {
    let eid = exemption_id.trim();
    if eid.is_empty()
        || eid.len() > 128
        || eid.contains("..")
        || !eid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            governance_error_payload("invalid_exemption_id", "Invalid exemption ID."),
        ));
    }
    let auth = extract_auth(headers);
    let op_token = headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut extra_hdrs: Vec<(&str, &str)> = Vec::new();
    if let Some(tok) = op_token {
        extra_hdrs.push((HEADER_OPERATOR_TOKEN, tok));
    }
    let path = format!("/api/v1/security/subscription-shield/exemptions/{eid}");
    let outcome = if let Ok(core_base) = std::env::var("FDAI_CORE_URL") {
        let trimmed_base = core_base.trim().trim_end_matches('/');
        if trimmed_base.starts_with("http://") || trimmed_base.starts_with("https://") {
            let core_client = crate::upstream::UpstreamClient::new(trimmed_base.to_string());
            core_client
                .delete_with_headers(&path, auth, &extra_hdrs)
                .await
        } else {
            state
                .upstream
                .delete_with_headers(&path, auth, &extra_hdrs)
                .await
        }
    } else {
        state
            .upstream
            .delete_with_headers(&path, auth, &extra_hdrs)
            .await
    };
    if outcome.reachable {
        if (200..300).contains(&outcome.status) || outcome.status == 404 {
            return Ok("synced");
        }
        if matches!(outcome.status, 400 | 401 | 403 | 409) {
            let st = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::CONFLICT);
            return Err((
                st,
                outcome.payload.unwrap_or_else(|| {
                    governance_error_payload(
                        "core_exemption_revoke_rejected",
                        "upstream core-control-plane rejected exemption revocation",
                    )
                }),
            ));
        }
    }
    Ok("pending_async_sync")
}

pub(super) async fn api_governance_exemptions_revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(exemption_id): AxumPath<String>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v1/governance/exemptions/{}", exemption_id.trim()),
                    "error": err_val
                }),
            );
        }
    };
    let core_sync_status =
        match revoke_exemption_on_core_gateway(&state, &headers, &exemption_id).await {
            Ok(s) => s,
            Err((status, err_val)) => {
                return json_no_store_status(
                    status,
                    json!({
                        "domain": "governance",
                        "endpoint": format!("/api/v1/governance/exemptions/{}", exemption_id.trim()),
                        "error": err_val
                    }),
                );
            }
        };
    let idem = mutation_idempotency_key(&headers, &format!("gov-ex-rev-{}", exemption_id.trim()));
    match gov_repo::revoke_governance_exemption(&state.db, &exemption_id, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "domain": "governance",
                "endpoint": format!("/api/v1/governance/exemptions/{}", exemption_id.trim()),
                "core_synced": core_sync_status == "synced",
                "core_sync_status": core_sync_status,
                "data": val
            }),
        ),
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v1/governance/exemptions/{}", exemption_id.trim()),
                    "error": err_val
                }),
            )
        }
    }
}

pub(super) async fn api_governance_rule_candidates_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "error": governance_error_payload("invalid_authorization_header", msg) }),
        );
    }
    let data = gov_repo::list_candidate_rules(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/rules/candidates",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

pub(super) async fn api_governance_rule_candidates_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<gov_repo::CandidateRuleCreateReq>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/rules/candidates",
                    "error": err_val
                }),
            );
        }
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-cand-{}", req.candidate_id.trim()));
    match gov_repo::register_candidate_rule(&state.db, &req, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::CREATED,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/rules/candidates",
                "data": val
            }),
        ),
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/rules/candidates",
                    "error": err_val
                }),
            )
        }
    }
}

pub(super) async fn api_governance_rule_candidates_promote(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(candidate_id): AxumPath<String>,
    Json(req): Json<gov_repo::CandidateRulePromoteReq>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v1/governance/rules/candidates/{}/promote", candidate_id.trim()),
                    "error": err_val
                }),
            );
        }
    };
    let trimmed = candidate_id.trim();
    if !is_safe_rule_id(trimmed) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": format!("/api/v1/governance/rules/candidates/{trimmed}/promote"),
                "error": governance_error_payload("invalid_candidate_id", "Invalid candidate rule ID.")
            }),
        );
    }
    let idem = mutation_idempotency_key(&headers, &format!("gov-cand-prom-{trimmed}"));
    match gov_repo::promote_candidate_rule(&state.db, trimmed, &req, &actor, &idem).await {
        Ok(val) => {
            invalidate_rules_list_cache();
            json_no_store_status(
                StatusCode::OK,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v1/governance/rules/candidates/{trimmed}/promote"),
                    "data": val
                }),
            )
        }
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v1/governance/rules/candidates/{trimmed}/promote"),
                    "error": err_val
                }),
            )
        }
    }
}

pub(super) async fn api_governance_rule_activation_toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({ "domain": "governance", "error": governance_error_payload("cross_origin_forbidden", msg) }),
        );
    }
    let trimmed_id = rule_id.trim();
    if !is_safe_rule_id(trimmed_id) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "source": "console-v1-rust",
                "domain": "governance",
                "error": {
                    "code": "invalid_rule_id",
                    "message": "Invalid rule ID format."
                }
            }),
        );
    }
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "source": "console-v1-rust",
                "domain": "governance",
                "error": {
                    "code": "missing_enabled",
                    "message": "Boolean field 'enabled' is required."
                }
            }),
        );
    };
    let severity = body
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or("medium");
    if (is_mandatory_rule_severity(severity) || gov_repo::is_mandatory_rule_severity(severity))
        && !enabled
    {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "source": "console-v1-rust",
                "domain": "governance",
                "rule_id": trimmed_id,
                "severity": severity,
                "mandatory_active": true,
                "can_deactivate": false,
                "error": {
                    "code": "mandatory_severity_locked",
                    "message": "Critical and High severity operating rules are mandatory and cannot be disabled."
                }
            }),
        );
    }

    // Defense-in-depth: Subscription Security Guard rules (sub-shield.*) are constitutional floors
    // and MUST NEVER be deactivated even if caller spoofs severity="low" or DB is unconfigured.
    if !enabled {
        if let Some(shield_rule) = gov_repo::find_subscription_shield_rule(trimmed_id) {
            return json_no_store_status(
                StatusCode::CONFLICT,
                json!({
                    "source": "subscription-security-catalog",
                    "domain": "governance",
                    "rule_id": shield_rule.id,
                    "severity": shield_rule.severity,
                    "mandatory_active": true,
                    "locked_mandatory": shield_rule.locked_mandatory,
                    "can_deactivate": false,
                    "error": {
                        "code": "locked_constitutional_floor",
                        "message": "Mandatory subscription security guard rules cannot be disabled."
                    }
                }),
            );
        }
    }

    // Defense-in-depth: verify actual DB severity when deactivating so callers cannot spoof medium/low.
    if !enabled && state.db.is_configured() {
        if let Some(db_sev) = gov_repo::fetch_rule_severity(&state.db, trimmed_id).await {
            if gov_repo::is_mandatory_rule_severity(&db_sev) {
                return json_no_store_status(
                    StatusCode::CONFLICT,
                    json!({
                        "source": "postgres-direct",
                        "domain": "governance",
                        "rule_id": trimmed_id,
                        "severity": db_sev,
                        "mandatory_active": true,
                        "can_deactivate": false,
                        "error": {
                            "code": "mandatory_severity_locked",
                            "message": "Rules with Critical or High severity in the database are mandatory and cannot be disabled."
                        }
                    }),
                );
            }
        }
    }

    let mode = body
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "Enforce" | "Shadow" | "Advise" | "Disabled"));
    let reason: String = body
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(500)
        .collect();

    let upstream_path = format!("/rules/{trimmed_id}/activation");
    let forward_payload = json!({
        "enabled": enabled,
        "mode": mode,
        "severity": severity,
        "reason": reason
    });
    let auth = extract_auth(&headers);
    let outcome = state
        .upstream
        .patch_json(&upstream_path, forward_payload, auth)
        .await;

    if outcome.reachable && outcome.status == 200 {
        if let Some(payload) = outcome.payload {
            invalidate_rules_list_cache();
            return json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "operator-service",
                    "domain": "governance",
                    "endpoint": upstream_path,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "persisted": payload.get("persisted").and_then(Value::as_bool).unwrap_or(false),
                    "pg_persisted": payload.get("pg_persisted").and_then(Value::as_bool).unwrap_or(false),
                    "rule_id": trimmed_id,
                    "data": payload
                }),
            );
        }
    }

    if outcome.reachable && matches!(outcome.status, 400 | 401 | 403 | 409) {
        let mapped_status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::CONFLICT);
        let fallback_reason = reason_for_outcome(&outcome);
        let upstream_status = outcome.status;
        return json_no_store_status(
            mapped_status,
            json!({
                "source": "operator-service",
                "domain": "governance",
                "endpoint": upstream_path,
                "rule_id": trimmed_id,
                "upstream_status": upstream_status,
                "error": outcome.payload.unwrap_or_else(|| json!({
                    "code": "upstream_rejected",
                    "message": fallback_reason
                }))
            }),
        );
    }

    if state.db.is_configured() {
        let verified_actor = match require_governance_mutation_auth(&headers, true).await {
            Ok(a) => a,
            Err((status, err_val)) => {
                return json_no_store_status(
                    status,
                    json!({
                        "source": "console-v1-rust",
                        "domain": "governance",
                        "endpoint": upstream_path,
                        "rule_id": trimmed_id,
                        "error": err_val
                    }),
                );
            }
        };
        let idem = mutation_idempotency_key(&headers, &format!("rule-act-{trimmed_id}"));
        if state.db.mutations_allowed() {
            match gov_repo::update_rule_activation(
                &state.db,
                trimmed_id,
                enabled,
                severity,
                &verified_actor,
                &reason,
                &idem,
            )
            .await
            {
                Ok(val) => {
                    invalidate_rules_list_cache();
                    return json_no_store_status(
                        StatusCode::OK,
                        json!({
                            "source": "postgres-direct",
                            "domain": "governance",
                            "endpoint": upstream_path,
                            "measurement_state": "measured",
                            "measurement_status": "measured",
                            "persisted": true,
                            "pg_persisted": true,
                            "rule_id": trimmed_id,
                            "data": val
                        }),
                    );
                }
                Err((409, val)) => {
                    return json_no_store_status(
                        StatusCode::CONFLICT,
                        json!({
                            "source": "postgres-direct",
                            "domain": "governance",
                            "endpoint": upstream_path,
                            "rule_id": trimmed_id,
                            "mandatory_active": true,
                            "can_deactivate": false,
                            "error": val
                        }),
                    );
                }
                Err((_, val)) => {
                    let guard_reason = val
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("db_write_guard");
                    return json_no_store_status(
                        StatusCode::OK,
                        json!({
                            "source": "postgres-direct",
                            "domain": "governance",
                            "endpoint": upstream_path,
                            "measurement_state": "measured",
                            "measurement_status": "measured",
                            "persisted": false,
                            "pg_persisted": false,
                            "read_only_guard": true,
                            "reason": guard_reason,
                            "rule_id": trimmed_id,
                            "data": {
                                "rule_id": trimmed_id,
                                "enabled": enabled,
                                "severity": severity,
                                "mode": mode,
                                "mandatory_active": false,
                                "can_deactivate": true,
                                "persisted": false
                            }
                        }),
                    );
                }
            }
        }
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": upstream_path,
                "measurement_state": "measured",
                "measurement_status": "measured",
                "persisted": false,
                "pg_persisted": false,
                "read_only_guard": true,
                "reason": "db_writes_disabled",
                "rule_id": trimmed_id,
                "data": {
                    "rule_id": trimmed_id,
                    "enabled": enabled,
                    "severity": severity,
                    "mode": mode,
                    "mandatory_active": false,
                    "can_deactivate": true,
                    "persisted": false
                }
            }),
        );
    }

    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "console-v1-rust",
            "domain": "governance",
            "endpoint": upstream_path,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "persisted": false,
            "pg_persisted": false,
            "rule_id": trimmed_id,
            "upstream_reachable": outcome.reachable,
            "upstream_status": outcome.status,
            "reason": reason_for_outcome(&outcome),
            "data": Value::Null
        }),
    )
}

pub(super) async fn api_governance_rules_enforce_mandatory(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({ "domain": "governance", "error": governance_error_payload("cross_origin_forbidden", msg) }),
        );
    }
    let actor = match require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/rules/activation/enforce-mandatory",
                    "persisted": false,
                    "error": err_val
                }),
            );
        }
    };
    let auth = extract_auth(&headers);
    let upstream_path = "/rules/activation/enforce-mandatory";
    let outcome = state
        .upstream
        .post_json(upstream_path, json!({}), auth)
        .await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(payload) = outcome.payload {
            invalidate_rules_list_cache();
            return json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "operator-service",
                    "domain": "governance",
                    "endpoint": upstream_path,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "persisted": payload["persisted"] == true || payload["pg_persisted"] == true,
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let idem = mutation_idempotency_key(&headers, "rule-enforce-mandatory");
        if state.db.mutations_allowed() {
            if let Ok(val) = gov_repo::enforce_mandatory_rules(&state.db, &actor, &idem).await {
                invalidate_rules_list_cache();
                return json_no_store_status(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "governance",
                        "endpoint": upstream_path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "persisted": true,
                        "pg_persisted": true,
                        "data": val
                    }),
                );
            }
        }
        if let Some((mandatory_rule_count, enforced_count)) =
            gov_repo::fetch_mandatory_rule_counts(&state.db).await
        {
            return json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "governance",
                    "endpoint": upstream_path,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "persisted": false,
                    "pg_persisted": false,
                    "read_only_guard": true,
                    "data": {
                        "mandatory_severities": ["critical", "high"],
                        "mandatory_rule_count": mandatory_rule_count,
                        "enforced_count": enforced_count,
                        "policy_enforced_in_projection": true
                    }
                }),
            );
        }
    }

    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "console-v1-rust",
            "domain": "governance",
            "endpoint": upstream_path,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "persisted": false,
            "upstream_reachable": outcome.reachable,
            "upstream_status": outcome.status,
            "reason": reason_for_outcome(&outcome),
            "data": Value::Null
        }),
    )
}

pub(super) async fn api_governance_rules_findings_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        "/rules/findings-summary",
        "/api/v1/governance/rules/findings-summary",
        json!({
            "panel": "rules",
            "distinguishes_unevaluated_from_zero": true
        }),
        move || async move { gov_repo::fetch_rules_findings_summary(&db).await },
    )
    .await
}

pub(super) fn ontology_graph_payload_has_nodes(payload: &Value) -> bool {
    payload
        .get("nodes")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty())
}

pub(super) fn ontology_instances_payload_has_data(payload: &Value, has_filter: bool) -> bool {
    let has_items = payload
        .get("items")
        .or_else(|| payload.get("resources"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let total = payload
        .get("total_count")
        .or_else(|| payload.get("total"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    has_items || (has_filter && total == 0 && payload.get("items").is_some())
}

pub(super) fn ontology_states_payload_has_data(payload: &Value) -> bool {
    payload
        .get("total_resources")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        > 0
        && payload
            .get("object_type_count")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0
}

pub(super) fn ontology_explore_payload_has_data(payload: &Value) -> bool {
    let has_nodes = payload
        .get("nodes")
        .or_else(|| payload.get("neighbors"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let has_center_object = payload
        .get("center")
        .or_else(|| payload.get("root"))
        .and_then(Value::as_object)
        .is_some_and(|obj| !obj.is_empty());
    has_nodes || has_center_object
}

pub(super) fn ontology_lineage_payload_has_data(payload: &Value) -> bool {
    let has_snaps = payload
        .get("snapshots")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let has_obs = payload
        .get("observations")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let has_audits = payload
        .get("audit_events")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    has_snaps || has_obs || has_audits
}

pub(super) async fn api_governance_ontology_graph(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let contract = json!({
        "panel": "ontology",
        "views": ["instance", "knowledge", "lineage", "schema", "semantic"],
        "mutation_authority": false,
        "meaning_validation_only": true
    });
    let auth = extract_auth(&headers);
    let outcome = state.upstream.get_json("/ontology/graph", auth).await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(mut payload) = outcome.payload.clone() {
            if !state.db.is_configured() || ontology_graph_payload_has_nodes(&payload) {
                normalize_ontology_graph_payload(&mut payload);
                return measured_envelope("/ontology/graph", payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let db_payload = gov_repo::fetch_ontology_graph(&state.db).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v1/governance/ontology/graph",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, "/ontology/graph", &outcome, contract)
}

pub(super) async fn api_governance_ontology_instances(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = [
        "search",
        "resource_type",
        "cursor",
        "limit",
        "subscription",
        "offset",
        "rg",
        "env",
        "tag",
    ];
    let primary = build_upstream_path("/ontology/instances", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances/states", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let sub_param = params
        .get("subscription")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
    let has_structured_or_tag_query = ["rg", "env", "tag"].iter().any(|k| params.contains_key(*k))
        || sub_param.is_some()
        || params.get("search").is_some_and(|s| {
            s.split_whitespace()
                .any(|t| crate::repos::overview::structured_search_clause(t).is_some())
        });
    let has_filter = params.contains_key("search")
        || params.contains_key("resource_type")
        || has_structured_or_tag_query;
    let contract = json!({ "panel": "ontology", "layout": "3-zone", "state_axes": ["operational", "availability", "configuration"], "mutation_authority": false });
    if state.db.is_configured() {
        static ONTO_LIST_CACHE: OnceLock<
            crate::perf_http::SingleflightTtlCache<String, Value>,
        > = OnceLock::new();
        let cache = ONTO_LIST_CACHE.get_or_init(|| {
            crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(15), 64)
        });
        let merged = if has_structured_or_tag_query {
            [
                sub_param.map(|v| format!("sub:{v}")),
                params.get("rg").map(|v| format!("rg:{v}")),
                params.get("env").map(|v| format!("env:{v}")),
                params.get("tag").map(|v| format!("tag:{v}")),
                params.get("search").cloned(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
        } else {
            params.get("search").cloned().unwrap_or_default()
        };
        let rtype = params.get("resource_type").cloned();
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let cache_key = format!(
            "{}::onto::{}::{:?}::{:?}::{:?}",
            state.db.cache_scope_key(),
            merged,
            rtype,
            lim,
            off,
        );
        let db = state.db.clone();
        let loaded = cache
            .get_or_try_load(cache_key, false, || async move {
                let v = gov_repo::fetch_ontology_instances(
                    &db,
                    (!merged.is_empty()).then_some(merged.as_str()),
                    rtype.as_deref(),
                    lim,
                    off,
                )
                .await;
                if is_repo_measured(&v) {
                    Ok(v)
                } else {
                    Err(v)
                }
            })
            .await;
        let db_payload = match loaded {
            Ok(v) | Err(v) => v,
        };
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v1/governance/ontology/instances",
                db_payload,
                contract,
            );
        }
    }
    let auth = extract_auth(&headers);
    let primary_out = state.upstream.get_json(&primary, auth).await;
    if primary_out.reachable && primary_out.status == 200 {
        if let Some(mut payload) = primary_out.payload.clone() {
            if !state.db.is_configured()
                || ontology_instances_payload_has_data(&payload, has_filter)
            {
                if state.db.is_configured()
                    && (payload.get("link_count").is_none()
                        || payload.get("object_type_count").is_none())
                {
                    let db_states = gov_repo::fetch_ontology_instances_states(&state.db).await;
                    if is_repo_measured(&db_states) {
                        if let Some(map) = payload.as_object_mut() {
                            if !map.contains_key("link_count") {
                                if let Some(v) = db_states
                                    .get("total_links")
                                    .or_else(|| db_states.get("link_count"))
                                {
                                    map.insert("link_count".to_string(), v.clone());
                                }
                            }
                            if !map.contains_key("object_type_count") {
                                if let Some(v) = db_states.get("object_type_count") {
                                    map.insert("object_type_count".to_string(), v.clone());
                                }
                            }
                        }
                    }
                }
                return measured_envelope(&primary, payload, contract);
            }
        }
    }
    let fallback_out = state.upstream.get_json(&fallback, auth).await;
    if fallback_out.reachable && fallback_out.status == 200 {
        if let Some(payload) = fallback_out.payload {
            if !state.db.is_configured()
                || ontology_instances_payload_has_data(&payload, has_filter)
            {
                return measured_envelope(&fallback, payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let search = params.get("search").map(String::as_str);
        let rtype = params.get("resource_type").map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let db_payload =
            gov_repo::fetch_ontology_instances(&state.db, search, rtype, lim, off).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v1/governance/ontology/instances",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, &primary, &primary_out, contract)
}

pub(super) async fn api_governance_ontology_instances_states(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let contract = json!({
        "panel": "ontology",
        "integrity_checked": true,
        "mutation_authority": false,
        "meaning_validation_only": true
    });
    let auth = extract_auth(&headers);
    let outcome = state
        .upstream
        .get_json("/ontology/instances/states", auth)
        .await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(ref payload) = outcome.payload {
            if !state.db.is_configured() || ontology_states_payload_has_data(payload) {
                return measured_envelope("/ontology/instances/states", payload.clone(), contract);
            }
        }
    }
    if state.db.is_configured() {
        let db_payload = gov_repo::fetch_ontology_instances_states(&state.db).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v1/governance/ontology/instances/states",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, "/ontology/instances/states", &outcome, contract)
}

pub(super) async fn api_governance_ontology_instances_explore(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["root", "depth", "limit", "activity_limit"];
    let primary = build_upstream_path("/ontology/instances/explore", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances", query.as_deref(), &["limit"]);
    let params = parse_query_params(query.as_deref());
    let contract = json!({
        "panel": "ontology",
        "layout": "3-zone",
        "mode": "explore-root",
        "mutation_authority": false
    });
    let auth = extract_auth(&headers);
    let primary_out = state.upstream.get_json(&primary, auth).await;
    if primary_out.reachable && primary_out.status == 200 {
        if let Some(mut payload) = primary_out.payload.clone() {
            if !state.db.is_configured() || ontology_explore_payload_has_data(&payload) {
                normalize_ontology_explore_payload(&mut payload);
                let needs_onto_5p_enrich = payload
                    .get("edges")
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty)
                    || payload.get("recorded_state").is_none()
                    || payload.get("key_properties").is_none()
                    || payload.get("suggested_hubs").is_none();
                if state.db.is_configured() && needs_onto_5p_enrich {
                    let root_from_payload = payload
                        .pointer("/root/id")
                        .and_then(Value::as_str)
                        .map(String::from);
                    let root = params
                        .get("root")
                        .map(String::as_str)
                        .or(root_from_payload.as_deref());
                    let depth = query_usize(&params, "depth");
                    let lim = query_usize(&params, "limit");
                    let db_payload =
                        gov_repo::fetch_ontology_instances_explore(&state.db, root, depth, lim)
                            .await;
                    enrich_gov_payload_with_db(&mut payload, &db_payload);
                    enrich_ontology_explore_nodes_from_db(&mut payload, &db_payload);
                }
                return measured_envelope(&primary, payload, contract);
            }
        }
    }
    let fallback_out = state.upstream.get_json(&fallback, auth).await;
    if fallback_out.reachable && fallback_out.status == 200 {
        if let Some(payload) = fallback_out.payload {
            if !state.db.is_configured() || ontology_explore_payload_has_data(&payload) {
                return measured_envelope(&fallback, payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let root = params.get("root").map(String::as_str);
        let depth = query_usize(&params, "depth");
        let lim = query_usize(&params, "limit");
        let db_payload =
            gov_repo::fetch_ontology_instances_explore(&state.db, root, depth, lim).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v1/governance/ontology/instances/explore",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, &primary, &primary_out, contract)
}

pub(super) async fn api_governance_ontology_lineage(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = [
        "resource_id",
        "resource_type",
        "search",
        "limit",
        "include_audit",
    ];
    let primary = build_upstream_path("/ontology/instances/lineage", query.as_deref(), &allowed);
    let fallback = build_upstream_path(
        "/ontology/instances",
        query.as_deref(),
        &["search", "limit"],
    );
    let params = parse_query_params(query.as_deref());
    let contract = json!({
        "panel": "ontology",
        "view": "lineage",
        "stages": ["source", "snapshot", "pipeline", "ontology_instance", "audit_events"],
        "mutation_authority": false
    });
    let auth = extract_auth(&headers);
    let primary_out = state.upstream.get_json(&primary, auth).await;
    if primary_out.reachable && primary_out.status == 200 {
        if let Some(ref payload) = primary_out.payload {
            if !state.db.is_configured() || ontology_lineage_payload_has_data(payload) {
                return measured_envelope(&primary, payload.clone(), contract);
            }
        }
    }
    let fallback_out = state.upstream.get_json(&fallback, auth).await;
    if fallback_out.reachable && fallback_out.status == 200 {
        if let Some(payload) = fallback_out.payload {
            if !state.db.is_configured() || ontology_lineage_payload_has_data(&payload) {
                return measured_envelope(&fallback, payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let rid = params
            .get("resource_id")
            .or_else(|| params.get("search"))
            .map(String::as_str);
        let db_payload = gov_repo::fetch_lineage(&state.db, rid).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v1/governance/ontology/lineage",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, &primary, &primary_out, contract)
}

pub(super) async fn api_governance_architecture(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let allowed = [
        "scope",
        "subscription",
        "vnet",
        "subnet",
        "layer",
        "item",
        "focus",
    ];
    let primary = build_upstream_path("/inventory/graph", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_with_fallback_or_db(
        &state,
        &headers,
        &primary,
        &fallback,
        "/api/v1/governance/architecture",
        json!({
            "panel": "architecture",
            "views": ["topo", "netpath"],
            "nested_boundaries": ["subscription", "vnet", "subnet", "resource_group"],
            "dynamic_svg_schema": ["views", "containers", "nodes", "edges", "summary"],
            "read_only": true
        }),
        move || async move {
            let scope = params
                .get("scope")
                .or_else(|| params.get("subscription"))
                .map(String::as_str);
            let layer = params.get("layer").map(String::as_str);
            let item = params
                .get("item")
                .or_else(|| params.get("focus"))
                .or_else(|| params.get("node"))
                .map(String::as_str);
            gov_repo::fetch_architecture(&db, scope, layer, item).await
        },
    )
    .await
}

pub(super) async fn api_governance_blast_radius(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["target", "hop", "risk_class", "subscription"];
    let primary = build_upstream_path("/blast-radius", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &primary,
        "/api/v1/governance/blast-radius",
        json!({
            "panel": "blast-radius",
            "simulation_only": true,
            "max_hops": 3,
            "safeguards": [
                "stop_condition",
                "tested_rollback",
                "blast_radius_limit",
                "dry_run",
                "logical_target_lock",
                "idempotency_key",
                "two_phase_audit"
            ]
        }),
        move || async move {
            let target = params.get("target").map(String::as_str);
            let hop = query_usize(&params, "hop");
            gov_repo::fetch_blast_radius(&db, target, hop).await
        },
    )
    .await
}

pub(super) async fn api_governance_promotion_gates(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let path = build_upstream_path(
        "/promotion-gates",
        query.as_deref(),
        &["state", "action_type"],
    );
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v1/governance/promotion-gates",
        json!({
            "panel": "promotion-gates",
            "required_evidences": [
                "zero_policy_escapes",
                "dry_run_passed",
                "tested_rollback",
                "minimum_observation_window"
            ],
            "recall_overrides_exception": true
        }),
        move || async move {
            let st = params.get("state").map(String::as_str);
            let at = params.get("action_type").map(String::as_str);
            gov_repo::fetch_promotion_gates(&db, st, at).await
        },
    )
    .await
}

pub(super) fn validate_workflows_query(raw: Option<&str>) -> Result<(), &'static str> {
    validate_security_cves_query(raw)?;
    let Some(q) = raw else {
        return Ok(());
    };
    for pair in q.split('&').filter(|s| !s.is_empty()) {
        let key = pair.split('=').next().unwrap_or("").trim();
        if !matches!(key, "mode" | "template") {
            return Err("unsupported query parameter for /api/v1/governance/workflows (allowed: mode, template)");
        }
    }
    Ok(())
}

pub(super) fn merge_local_workflow_drafts_into_response(
    payload: &mut Value,
    drafts: &serde_json::Map<String, Value>,
    mode_filter: Option<&str>,
    template_filter: Option<&str>,
) {
    if drafts.is_empty() {
        return;
    }
    let mode_low = mode_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let tmpl_low = template_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let mut existing_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let list_key = if payload.get("workflows").and_then(Value::as_array).is_some() {
        "workflows"
    } else if payload.get("items").and_then(Value::as_array).is_some() {
        "items"
    } else {
        "workflows"
    };
    let mut merged: Vec<Value> = payload
        .get(list_key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for item in &merged {
        if let Some(id) = item
            .get("definition_id")
            .or_else(|| item.get("draft_id"))
            .and_then(Value::as_str)
        {
            existing_ids.insert(id.to_string());
        }
    }
    let mut added = 0usize;
    for draft in drafts.values() {
        let did = draft
            .get("definition_id")
            .or_else(|| draft.get("draft_id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if did.is_empty() || existing_ids.contains(did) {
            continue;
        }
        let lc = draft
            .get("lifecycle")
            .and_then(Value::as_str)
            .unwrap_or("shadow")
            .to_ascii_lowercase();
        let nm = draft
            .get("workflow_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(ref mf) = mode_low {
            if lc != *mf {
                continue;
            }
        }
        if let Some(ref tf) = tmpl_low {
            if !nm.contains(tf.as_str()) && !did.to_ascii_lowercase().contains(tf.as_str()) {
                continue;
            }
        }
        merged.insert(added, draft.clone());
        added += 1;
    }
    if added > 0 {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("total".to_string(), json!(merged.len()));
            obj.insert("user_drafts_count".to_string(), json!(added));
            obj.insert("workflows".to_string(), Value::Array(merged.clone()));
            obj.insert("items".to_string(), Value::Array(merged));
        }
    }
}

pub(super) async fn api_governance_workflows(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_workflows_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let contract = json!({
        "panel": "workflow-builder",
        "default_mode": "shadow",
        "shadow_locked": true,
        "execution_authority": false,
        "stages": [
            "Heimdall.trigger",
            "Forseti.guard",
            "Var.human_approval",
            "Thor.isolated_execute",
            "Vidar.verify_and_Saga.audit"
        ]
    });
    let params = parse_query_params(query.as_deref());
    let mode_owned = params.get("mode").cloned();
    let tmpl_owned = params.get("template").cloned();
    if state.db.is_configured() {
        let data =
            gov_repo::fetch_workflows(&state.db, mode_owned.as_deref(), tmpl_owned.as_deref())
                .await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope("/api/v1/governance/workflows", data, contract);
        }
    }
    let path = build_upstream_path(
        "/views/workflow-apps",
        query.as_deref(),
        &["mode", "template"],
    );
    let auth = extract_auth(&headers);
    let up_out = state.upstream.get_json(&path, auth).await;
    if up_out.reachable && up_out.status == 200 {
        if let Some(mut payload) = up_out.payload {
            if state.db.is_configured() {
                let drafts = gov_repo::load_workflow_drafts_map(&state.db).await;
                merge_local_workflow_drafts_into_response(
                    &mut payload,
                    &drafts,
                    mode_owned.as_deref(),
                    tmpl_owned.as_deref(),
                );
            }
            return measured_envelope(&path, payload, contract);
        }
    }
    if state.db.is_configured() {
        let data =
            gov_repo::fetch_workflows(&state.db, mode_owned.as_deref(), tmpl_owned.as_deref())
                .await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope("/api/v1/governance/workflows", data, contract);
        }
    }
    not_measured_response(&state, &path, &up_out, contract)
}

pub(super) async fn api_governance_workflows_validate(
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/workflows/validate";
    let _actor = match check_doc_mutation_guards(&headers, ep, false).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let result = gov_repo::validate_workflow_draft_static(&body);
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "pure-rust-validator",
            "domain": "governance",
            "endpoint": ep,
            "measurement_state": "measured",
            "execution_authority": false,
            "live_dry_run_executed": false,
            "data": result
        }),
    )
}

pub(super) async fn api_governance_workflows_draft_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/workflows/drafts";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let idem = mutation_idempotency_key(&headers, "gov-wf-draft-save");
    match gov_repo::save_workflow_draft(&state.db, &body, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err_val)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            json!({
                "domain": "governance",
                "endpoint": ep,
                "persisted": false,
                "error": err_val
            }),
        ),
    }
}

pub(super) async fn api_governance_workflows_draft_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(draft_id): AxumPath<String>,
) -> Response {
    let ep = "/api/v1/governance/workflows/drafts/{draft_id}";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-wf-draft-del-{}", draft_id.trim()));
    match gov_repo::delete_workflow_draft(&state.db, &draft_id, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "deleted": true,
                "data": val
            }),
        ),
        Err((code, err_val)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            json!({
                "domain": "governance",
                "endpoint": ep,
                "deleted": false,
                "error": err_val
            }),
        ),
    }
}

pub(super) async fn api_governance_knowledge(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let provider_filter = sanitize_query_string(query.as_deref(), &["provider"]);
    let params = parse_query_params(query.as_deref());
    let p_filter = params.get("provider").map(String::as_str);
    handle_governance_knowledge(
        &state,
        &headers,
        "/api/v1/governance/knowledge",
        &provider_filter,
        p_filter,
    )
    .await
}

pub(super) async fn api_governance_knowledge_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(provider): AxumPath<String>,
) -> Response {
    let norm = provider.trim().to_ascii_lowercase();
    if !matches!(norm.as_str(), "github" | "gitlab" | "azure-devops") {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "error": {
                    "code": "invalid_knowledge_provider",
                    "message": "supported providers are github, gitlab, azure-devops"
                },
                "execution_authority": false,
                "no_store": true
            }),
        );
    }
    let endpoint = format!("/api/v1/governance/knowledge/{norm}");
    let filter_str = format!("provider={norm}");
    handle_governance_knowledge(
        &state,
        &headers,
        &endpoint,
        &filter_str,
        Some(norm.as_str()),
    )
    .await
}

pub(super) async fn handle_governance_knowledge(
    state: &AppState,
    headers: &HeaderMap,
    endpoint: &str,
    provider_filter: &str,
    p_filter: Option<&str>,
) -> Response {
    let auth = extract_auth(headers);
    let (cloud_up, github_up) = tokio::join!(
        state.upstream.get_json("/ingestion/cloud-knowledge", auth),
        state.upstream.get_json("/knowledge/github/sources", auth),
    );

    let cloud_data = if cloud_up.reachable && cloud_up.status == 200 {
        cloud_up.payload.clone()
    } else {
        None
    };
    let github_data = if github_up.reachable && github_up.status == 200 {
        github_up.payload.clone()
    } else {
        None
    };

    let contract = json!({
        "panel": p_filter.unwrap_or("knowledge"),
        "providers": ["documents", "github", "gitlab", "azure-devops"],
        "provider_filter": provider_filter,
        "read_only_retrieval": true,
        "unconnected_never_zero": true
    });

    if cloud_data.is_none() && github_data.is_none() {
        if state.db.is_configured() {
            let db_payload = gov_repo::fetch_knowledge(&state.db, p_filter).await;
            if is_repo_measured(&db_payload) {
                return postgres_measured_envelope(endpoint, db_payload, contract);
            }
        }
        return not_measured_response(state, "/ingestion/cloud-knowledge", &cloud_up, contract);
    }

    let measurement_state = if cloud_data.is_some() && github_data.is_some() {
        "measured"
    } else {
        "partial"
    };

    let github_connected = github_data.as_ref().is_some_and(|g| {
        let explicit_conn = g.get("connected").and_then(Value::as_bool);
        let src_cnt = g
            .get("source_count")
            .or_else(|| g.get("count"))
            .or_else(|| g.get("total"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let arr_len = g
            .get("sources")
            .or_else(|| g.get("items"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        match explicit_conn {
            Some(true) => true,
            Some(false) => src_cnt > 0 || arr_len > 0,
            None => src_cnt > 0 || arr_len > 0,
        }
    });
    let mut data_val = json!({
        "cloud_knowledge": cloud_data,
        "github_sources": github_data,
        "provider_states": {
            "github": if github_connected { "measured" } else { "not-connected" },
            "gitlab": "not-connected",
            "azure_devops": "not-connected"
        }
    });
    if state.db.is_configured() {
        let db_payload = gov_repo::fetch_knowledge(&state.db, p_filter).await;
        enrich_gov_payload_with_db(&mut data_val, &db_payload);
    }

    json_no_store_response(json!({
        "source": "operator-service",
        "domain": "governance",
        "endpoint": endpoint,
        "measurement_state": measurement_state,
        "measurement_status": measurement_state,
        "execution_authority": false,
        "auth_mode_supported": ["bearer", "local-session"],
        "no_store": true,
        "contract": contract,
        "data": data_val
    }))
}
