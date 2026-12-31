// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `code_security_api` split from `operations`.

#[allow(unused_imports)]
use super::*;

#[derive(Deserialize)]
pub(super) struct SbomQueryParams {
    #[serde(default)]
    pub(super) q: Option<String>,
    #[serde(default)]
    pub(super) repo: Option<String>,
}

/// The signed-in Approver or Owner who approves what another person asked for. A name in the request
/// never counts, and neither does the shared control token.
async fn enforce_second_approver_auth(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<String, Response> {
    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    crate::mutation_auth::verify_mutation_auth_with_token(
        headers,
        state.db.is_configured(),
        expected_tok.as_deref(),
        crate::mutation_auth::MutationAuthPolicy::deciding_approver(),
    )
    .await
    .map_err(|(status, code)| {
        json_no_store_response(
            status,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "fail_closed": true,
                "error": code,
                "message": "Another signed-in person with the Approver or Owner role must approve this."
            }),
        )
    })
}

/// Enforces fail-closed cryptographic operator authentication and CSRF origin checks across
/// Code Security and Threat Map mutation routes via the shared `mutation_auth` module.
pub(super) async fn enforce_code_security_write_auth(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<String, Response> {
    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    let live_auth_required = state.db.is_configured()
        || expected_tok.is_some()
        || crate::mutation_auth::has_env_authenticator_configured();

    if !live_auth_required {
        if crate::mutation_auth::has_non_loopback_browser_origin(headers) {
            return Err(json_no_store_response(
                StatusCode::FORBIDDEN,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "fail_closed": true,
                    "error": "cross_origin_mutation_denied",
                    "message": "Cross-origin code security mutation denied."
                }),
            ));
        }
        if auth_header_str(headers).is_none() {
            let op_hdr = headers
                .get("x-fdai-operator")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| cs_ent::is_safe_identifier(s));
            let xrw = headers
                .get("x-requested-with")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("xmlhttprequest"));
            if let Some(op) = op_hdr {
                if xrw {
                    return Ok(op.to_string());
                }
            }
        }
    }

    crate::mutation_auth::verify_mutation_auth_with_token(
        headers,
        state.db.is_configured(),
        expected_tok.as_deref(),
        crate::mutation_auth::MutationAuthPolicy::strict_contributor(),
    )
    .await
    .map_err(|(status, code)| {
        json_no_store_response(
            status,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "fail_closed": true,
                "error": code,
                "message": "Code security mutations require cryptographically verified operator credentials."
            }),
        )
    })
}

pub(super) async fn api_cs_list_repositories(State(state): State<AppState>) -> Response {
    if !state.db.is_configured() {
        return json_no_store_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "measurement_status": "not-measured",
                "error": "db_unconfigured",
                "repositories": []
            }),
        );
    }
    let repos = cs_ent::list_repositories(&state.db).await;
    let scanners = cs_ent::detect_installed_scanners_with_root(&state.workspace_root);
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "measurement_status": "measured",
            "count": repos.len(),
            "repositories": repos,
            "scanner_inventory": scanners,
            "observed_unix_ms": now_unix_ms()
        }),
    )
}

pub(super) async fn api_cs_register_repository(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<cs_ent::RegisterRepoRequest>,
) -> Response {
    let actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    if !cs_ent::is_safe_identifier(&req.repo_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "registered": false,
                "error": "invalid_repo_id",
                "message": "Repository ID must be 2 to 128 ASCII letters, digits, hyphens, underscores, or slashes."
            }),
        );
    }
    match cs_ent::register_repository(&state.db, &req).await {
        Ok(val) => {
            state.db.note_person_action(&actor, "code_security.repository.save", req.repo_id.trim()).await;
            json_no_store_response(
                StatusCode::OK,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err.starts_with("invalid_") || err.starts_with("local_path_") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "registered": false,
                    "error": err,
                    "message": format!("Repository registration failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_trigger_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<cs_ent::TriggerScanRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    if !cs_ent::is_safe_identifier(&req.repo_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "executed": false,
                "error": "invalid_repo_id",
                "message": "Valid repository ID (repo_id) is required."
            }),
        );
    }
    match cs_ent::run_deterministic_scan(&state.db, &state.workspace_root, &req).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "executed": true,
                "read_only_source": true,
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err == "scan_capacity_busy" {
                StatusCode::TOO_MANY_REQUESTS
            } else if err.starts_with("invalid_")
                || err.starts_with("repository_local_path")
                || err.starts_with("repository_path_not_found")
                || err.starts_with("local_path_")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "executed": false,
                    "error": err,
                    "message": format!("Scan execution unavailable: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_import_sarif(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<cs_ent::ImportSarifRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    if !cs_ent::is_safe_identifier(&req.repo_id) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "imported": false,
                "error": "invalid_repo_id",
                "message": "Valid repository ID (repo_id) is required."
            }),
        );
    }
    match cs_ent::import_sarif_report(&state.db, &req).await {
        Ok(val) => {
            cs_ent::invalidate_hot_ontology_cache();
            json_no_store_response(
                StatusCode::OK,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "imported": true,
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err == "scan_capacity_busy" {
                StatusCode::TOO_MANY_REQUESTS
            } else if err == "sarif_payload_too_large" {
                StatusCode::PAYLOAD_TOO_LARGE
            } else if err.starts_with("invalid_")
                || err.starts_with("empty_")
                || err.starts_with("unsupported_")
                || err.starts_with("missing_")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "imported": false,
                    "error": err,
                    "message": format!("SARIF 2.1.0 import failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_refresh_osv_db(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    match cs_ent::renew_or_ask(&state.db, &state.workspace_root, &actor).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err == "scan_capacity_busy" || err == "osv_refresh_already_running" {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "refreshed": false,
                    "error": err,
                    "message": format!("OSV offline DB update failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_cwe_coverage() -> Response {
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "observed_unix_ms": now_unix_ms(),
            "data": cs_ent::cwe_coverage_catalog_json()
        }),
    )
}

pub(super) async fn api_cs_framework_scorecard() -> Response {
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "observed_unix_ms": now_unix_ms(),
            "data": cs_ent::security_framework_scorecard_json()
        }),
    )
}

pub(super) async fn api_cs_attack_paths(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_live_code_to_cloud_attack_paths_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "observed_unix_ms": now_unix_ms(),
            "data": data
        }),
    )
}

pub(super) async fn api_cs_compliance_summary(State(state): State<AppState>) -> Response {
    let summary = cs_ent::compliance_summary_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": summary
        }),
    )
}

pub(super) async fn api_cs_compare_images(Json(body): Json<Value>) -> Response {
    let Some(base) = body.get("base") else {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing 'base' image scan report object" }),
        );
    };
    let Some(head) = body.get("head") else {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing 'head' image scan report object" }),
        );
    };
    let diff = cs_ent::compare_container_image_reports_json(base, head);
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": diff
        }),
    )
}

pub(super) async fn api_cs_hot_attack_paths(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_live_hot_attack_paths_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_pipeline_readiness(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_live_pipeline_readiness_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_counterfactual_remediation(
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    let val = body.map(|Json(v)| v);
    let data = cs_ent::evaluate_counterfactual_remediation_json(&state.db, val.as_ref()).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_hot_calibration(State(state): State<AppState>) -> Response {
    let (report, cache_hit) = cs_ent::evaluate_live_hot_ontology_security_cached(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": report.calibration,
            "cache_hit": cache_hit
        }),
    )
}

pub(super) async fn api_cs_hot_preregister(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = enforce_code_security_write_auth(&headers, &state).await {
        return resp;
    }
    let data = cs_ent::preregister_hot_security_ticket_json(&state.db, &body).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_hot_settle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = enforce_code_security_write_auth(&headers, &state).await {
        return resp;
    }
    let data = cs_ent::evaluate_hot_external_settlement_json(&state.db, &body).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_policy_gate(State(state): State<AppState>) -> Response {
    let data = cs_ent::evaluate_code_security_policy_gate_json(&state.db).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_hot_attack_path_drift(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Response {
    let data = cs_ent::evaluate_hot_attack_path_drift_json(&state.db, &body).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "data": data
        }),
    )
}

pub(super) async fn api_cs_export_sbom_cyclonedx(
    State(state): State<AppState>,
    Query(q): Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    let repo_filter = q.get("repo").map(String::as_str);
    let fmt = q
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| String::from("cyclonedx"));
    let doc = if fmt == "spdx" || fmt == "spdx-2.3" {
        cs_ent::export_sbom_spdx_2_3_json(&state.db, repo_filter).await
    } else {
        cs_ent::export_sbom_cyclonedx_json(&state.db, repo_filter).await
    };
    json_no_store_response(StatusCode::OK, doc)
}

pub(super) async fn api_cs_scan_container_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut body): Json<cs_ent::ScanContainerImageRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    body.actor_oid = Some(verified_actor);
    match cs_ent::run_container_image_scan(&state.db, &state.workspace_root, &body).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err == "scan_capacity_busy" {
                StatusCode::TOO_MANY_REQUESTS
            } else if err.starts_with("invalid_") || err.starts_with("unsupported_") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "error": err,
                    "message": "Container image deep scan did not complete."
                }),
            )
        }
    }
}

pub(super) async fn api_cs_adjudicate_issue(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(issue_id): AxumPath<String>,
    Json(mut req): Json<cs_ent::AdjudicateIssueRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let approving = req.decision.trim().eq_ignore_ascii_case("approve_accepted_risk");
    let recorded = if approving {
        let approver = match enforce_second_approver_auth(&headers, &state).await {
            Ok(a) => a,
            Err(resp) => return resp,
        };
        let request_id = req.request_id.as_deref().unwrap_or("");
        cs_ent::approve_accepted_risk(&state.db, &issue_id, request_id, &approver).await
    } else {
        req.actor_oid = Some(verified_actor);
        cs_ent::record_adjudication(&state.db, &issue_id, &req).await
    };
    match recorded {
        Ok(val) => {
            cs_ent::invalidate_hot_ontology_cache();
            json_no_store_response(
                StatusCode::OK,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "recorded": true,
                    "approver_executor_separated": approving,
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err.starts_with("db_")
                || err.starts_with("non_loopback")
                || err.starts_with("pg_")
            {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::BAD_REQUEST
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "recorded": false,
                    "error": err,
                    "message": format!("Verdict persistence rejected: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_remediation_pack(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(group_id): AxumPath<String>,
    Json(mut req): Json<cs_ent::RemediationPackRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.actor_oid = Some(verified_actor);
    match cs_ent::generate_remediation_pack(&state.db, &state.workspace_root, &group_id, &req).await
    {
        Ok((code, val)) => {
            let status = if code == 403 {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::OK
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "fail_closed_gate": true,
                    "execution_authority": false,
                    "observed_unix_ms": now_unix_ms(),
                    "data": val
                }),
            )
        }
        Err(err) => {
            let status = if err.starts_with("db_")
                || err.starts_with("non_loopback")
                || err.starts_with("pg_")
            {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::BAD_REQUEST
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "fail_closed_gate": true,
                    "error": err,
                    "message": format!("Remediation pack generation failed: {err}")
                }),
            )
        }
    }
}

pub(super) async fn api_cs_query_sbom(
    State(state): State<AppState>,
    Query(params): Query<SbomQueryParams>,
) -> Response {
    if !state.db.is_configured() {
        return json_no_store_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "measurement_status": "not-measured",
                "components": []
            }),
        );
    }
    let data = cs_ent::query_sbom(&state.db, params.q.as_deref(), params.repo.as_deref()).await;
    json_no_store_response(
        StatusCode::OK,
        json!({
            "domain": "operations",
            "panel": "code-security",
            "measurement_status": "measured",
            "observed_unix_ms": now_unix_ms(),
            "data": data
        }),
    )
}

pub(super) async fn api_cs_update_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<cs_ent::UpdatePolicyRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    req.updated_by = Some(verified_actor);
    match cs_ent::update_policy(&state.db, &req).await {
        Ok(val) => json_no_store_response(
            StatusCode::OK,
            json!({
                "domain": "operations",
                "panel": "code-security",
                "updated": true,
                "observed_unix_ms": now_unix_ms(),
                "data": val
            }),
        ),
        Err(err) => {
            let status = if err.contains("pr_gate_mode") || err.starts_with("invalid_") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            json_no_store_response(
                status,
                json!({
                    "domain": "operations",
                    "panel": "code-security",
                    "updated": false,
                    "error": err,
                    "message": format!("Policy update failed: {err}")
                }),
            )
        }
    }
}
