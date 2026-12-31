// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_governance_documents` split from `governance`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_governance_documents(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/documents",
                "error": governance_error_payload("invalid_authorization_header", msg)
            }),
        );
    }
    if let Err(msg) = validate_security_cves_query(raw_query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/documents",
                "error": governance_error_payload("invalid_query", msg)
            }),
        );
    }
    let params = parse_query_params(raw_query.as_deref());
    let contract = json!({
        "panel": "documents",
        "upload_check": "file_signature",
        "preserves_source_digest": true
    });
    if state.db.is_configured() {
        let col = params.get("collection").map(String::as_str);
        let search = params.get("search").map(String::as_str);
        let lim = query_usize(&params, "limit");
        let data = gov_repo::fetch_operational_documents_unified(&state.db, col, search, lim).await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope("/api/v1/governance/documents", data, contract);
        }
    }
    let path = build_upstream_path(
        "/documents",
        raw_query.as_deref(),
        &["collection", "search", "cursor", "limit"],
    );
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v1/governance/documents",
        contract,
        move || async move {
            let col_s = params.get("collection").map(String::as_str);
            let search_s = params.get("search").map(String::as_str);
            let lim_u = query_usize(&params, "limit");
            gov_repo::fetch_operational_documents_unified(&db, col_s, search_s, lim_u).await
        },
    )
    .await
}

pub(super) async fn check_doc_mutation_guards(
    headers: &HeaderMap,
    endpoint: &str,
    db_configured: bool,
) -> Result<String, Response> {
    if let Err(msg) = validate_same_origin_mutation(headers) {
        return Err(json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "governance",
                "endpoint": endpoint,
                "persisted": false,
                "error": governance_error_payload("cross_origin_forbidden", msg)
            }),
        ));
    }
    match require_governance_mutation_auth(headers, db_configured).await {
        Ok(actor) => Ok(actor),
        Err((status, err_val)) => Err(json_no_store_status(
            status,
            json!({
                "domain": "governance",
                "endpoint": endpoint,
                "persisted": false,
                "error": err_val
            }),
        )),
    }
}

/// Refuses a change of a document that a connected repository holds: the next reading would undo it.
async fn refuse_repository_document(db: &crate::DbHandle, endpoint: &str, doc_id: Option<&str>) -> Result<(), Response> {
    let Some(doc_id) = doc_id.map(str::trim) else { return Ok(()) };
    if !crate::repos::repository_documents::belongs_to_repository(db, doc_id).await {
        return Ok(());
    }
    let error = json!({ "code": "repository_document", "message": "This document comes from a connected repository. Change it there." });
    Err(json_no_store_status(
        StatusCode::CONFLICT,
        json!({ "domain": "governance", "endpoint": endpoint, "persisted": false, "error": error }),
    ))
}

pub(super) async fn api_governance_documents_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let doc_id = body.get("doc_id").and_then(Value::as_str);
    if let Err(resp) = refuse_repository_document(&state.db, ep, doc_id).await {
        return resp;
    }
    let title = body.get("title").and_then(Value::as_str).unwrap_or("");
    let collection = body
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let blocks: Option<Vec<Value>> = body.get("blocks").and_then(Value::as_array).cloned();
    let markdown = body.get("markdown").and_then(Value::as_str);
    let commit_message = body
        .get("commit_message")
        .and_then(Value::as_str)
        .unwrap_or("");
    let active = body.get("active").and_then(Value::as_bool);
    let forked_from = body.get("forked_from").and_then(Value::as_str);
    let idem = mutation_idempotency_key(&headers, "gov-doc-save");

    match gov_repo::save_operational_document(
        &state.db,
        doc_id,
        title,
        collection,
        blocks.as_deref(),
        markdown,
        commit_message,
        active,
        forked_from,
        &actor,
        &idem,
    )
    .await
    {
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
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_analyze_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents/analyze-upload";
    let _actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let filename = body.get("filename").and_then(Value::as_str).unwrap_or("");
    let collection = body
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let content_base64 = body
        .get("content_base64")
        .and_then(Value::as_str)
        .unwrap_or("");
    match gov_repo::analyze_document_upload(&state.db, filename, collection, content_base64).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "pure-rust-extractor",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            json!({ "domain": "governance", "endpoint": ep, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_commit_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents/commit-upload";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let filename = body
        .get("filename")
        .and_then(Value::as_str)
        .unwrap_or("uploaded-document");
    let format = body.get("format").and_then(Value::as_str).unwrap_or("md");
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(filename);
    let collection = body
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let target_doc_id = body.get("target_doc_id").and_then(Value::as_str);
    if let Err(resp) = refuse_repository_document(&state.db, ep, target_doc_id).await {
        return resp;
    }
    let blocks: Vec<Value> = body
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let markdown = body.get("markdown").and_then(Value::as_str).unwrap_or("");
    let artifact_sha = body
        .get("artifact_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let commit_message = body
        .get("commit_message")
        .and_then(Value::as_str)
        .unwrap_or("");
    let idem = mutation_idempotency_key(&headers, "gov-doc-upload");

    match gov_repo::commit_document_upload(
        &state.db,
        filename,
        format,
        title,
        collection,
        target_doc_id,
        &blocks,
        markdown,
        artifact_sha,
        commit_message,
        &actor,
        &idem,
    )
    .await
    {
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
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_toggle_active(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents/{doc_id}/toggle-active";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let Some(active) = body.get("active").and_then(Value::as_bool) else {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("missing_active", "Boolean field 'active' is required.")
            }),
        );
    };
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("");
    let idem = mutation_idempotency_key(&headers, &format!("gov-doc-toggle-{doc_id}"));
    match gov_repo::toggle_operational_document_active(
        &state.db, &doc_id, active, reason, &actor, &idem,
    )
    .await
    {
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
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_revert(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents/{doc_id}/revert";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    if let Err(resp) = refuse_repository_document(&state.db, ep, Some(&doc_id)).await {
        return resp;
    }
    let Some(target_version) = body.get("target_version").and_then(Value::as_u64) else {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("missing_target_version", "Integer field 'target_version' is required to revert.")
            }),
        );
    };
    let idem = mutation_idempotency_key(
        &headers,
        &format!("gov-doc-revert-{doc_id}-v{target_version}"),
    );
    match gov_repo::revert_operational_document(&state.db, &doc_id, target_version, &actor, &idem)
        .await
    {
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
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
) -> Response {
    let ep = "/api/v1/governance/documents/{doc_id}";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    if let Err(resp) = refuse_repository_document(&state.db, ep, Some(&doc_id)).await {
        return resp;
    }
    let idem = mutation_idempotency_key(&headers, &format!("gov-doc-delete-{doc_id}"));
    match gov_repo::delete_operational_document(&state.db, &doc_id, &actor, &idem).await {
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
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_reconcile(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let ep = "/api/v1/governance/documents/reconcile";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(actor) => actor,
        Err(resp) => return resp,
    };
    let val = gov_repo::reconcile_all_operational_documents_projections(&state.db).await;
    state.db.note_person_action(&actor, "governance.documents.reconcile", "").await;
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "postgres-direct",
            "domain": "governance",
            "endpoint": ep,
            "measurement_state": "measured",
            "execution_authority": false,
            "data": val
        }),
    )
}

pub(super) async fn api_governance_documents_distill(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
    Json(_body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents/{doc_id}/distill";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-doc-distill-{doc_id}"));
    match gov_repo::distill_operational_document_now(&state.db, &doc_id, &actor, &idem).await {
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
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_documents_causal_infer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v1/governance/documents/causal-infer";
    let _actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let scope = body
        .get("scope")
        .and_then(Value::as_str)
        .unwrap_or("all_active");
    if !matches!(scope, "doc" | "all_active") {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("invalid_scope", "Field 'scope' must be either 'doc' or 'all_active'.")
            }),
        );
    }
    let doc_id = body.get("doc_id").and_then(Value::as_str);
    let treatment = body.get("treatment").and_then(Value::as_str).unwrap_or("");
    let outcome = body.get("outcome").and_then(Value::as_str).unwrap_or("");
    let do_value = body.get("do_value").and_then(Value::as_f64).unwrap_or(1.0);
    if !do_value.is_finite() || !(-100.0..=100.0).contains(&do_value) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("invalid_do_value", "Field 'do_value' must be a finite number in range -100..=100.")
            }),
        );
    }
    let mut observed: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    if let Some(obj) = body.get("observed").and_then(Value::as_object) {
        for (k, v) in obj.iter().take(128) {
            if k.is_empty() || k.len() > 96 || k.chars().any(char::is_control) {
                continue;
            }
            if let Some(f) = v.as_f64() {
                if f.is_finite() {
                    observed.insert(k.clone(), f);
                }
            }
        }
    }
    let mut inhibitors: std::collections::BTreeMap<String, Option<bool>> =
        std::collections::BTreeMap::new();
    if let Some(obj) = body.get("active_inhibitors").and_then(Value::as_object) {
        for (k, v) in obj.iter().take(128) {
            if k.is_empty() || k.len() > 96 || k.chars().any(char::is_control) {
                continue;
            }
            let state_opt = match v {
                Value::Bool(b) => Some(*b),
                Value::Null => None,
                Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
                Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
                _ => None,
            };
            inhibitors.insert(k.clone(), state_opt);
        }
    }
    let inline_distill = body.get("inline_distillation");

    match gov_repo::infer_document_causal_ontology(
        &state.db,
        scope,
        doc_id,
        treatment,
        outcome,
        do_value,
        &observed,
        &inhibitors,
        inline_distill,
    )
    .await
    {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "fdai-domain-core::causal_ontology",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY),
            json!({ "domain": "governance", "endpoint": ep, "error": err }),
        ),
    }
}

pub(super) async fn api_governance_trust_routing(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let path = build_upstream_path(
        "/trust-routing",
        query.as_deref(),
        &["window", "subscription"],
    );
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v1/governance/trust-routing",
        json!({
            "panel": "trust-routing",
            "tiers": ["T0", "T1", "T2"],
            "deterministic_first": true,
            "verifier_abstain_on_insufficient_evidence": true
        }),
        move || async move {
            let win = params.get("window").map(String::as_str);
            gov_repo::fetch_trust_routing(&db, win).await
        },
    )
    .await
}

pub(super) async fn api_governance_scope(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let path = build_upstream_path("/scope", query.as_deref(), &["axis", "subscription"]);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v1/governance/scope",
        json!({
            "panel": "scope",
            "axes": ["monitoring", "action"],
            "draft_mode": "proposal_only",
            "direct_mutation_forbidden": true
        }),
        move || async move {
            let axis = params.get("axis").map(String::as_str);
            gov_repo::fetch_scope(&db, axis).await
        },
    )
    .await
}

pub(super) async fn api_governance_frameworks(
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
    let allowed = ["framework", "search", "q", "limit", "offset"];
    let path = build_upstream_path("/frameworks", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    if let Some(csa_key) = params
        .get("framework")
        .and_then(|f| gov_repo::is_csa_assessment_key(f))
    {
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .cloned();
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let contract = json!({
            "panel": "rules",
            "assessment": csa_key,
            "is_csa_assessment": true,
            "not_measured_never_zero": true,
            "execution_authority": false
        });
        if state.db.is_configured() {
            let cache_key = format!("{}::csa::{}", state.db.cache_scope_key(), path);
            let loaded = governance_frameworks_cache()
                .get_or_try_load(cache_key, false, || async move {
                    let v = gov_repo::fetch_csa_assessment(
                        &db,
                        csa_key,
                        search.as_deref(),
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
            let payload = match loaded {
                Ok(v) | Err(v) => v,
            };
            return postgres_measured_envelope("/api/v1/governance/frameworks", payload, contract);
        }
        let payload =
            gov_repo::fetch_csa_assessment(&db, csa_key, search.as_deref(), lim, off).await;
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "official-catalog-offline",
                "domain": "governance",
                "endpoint": "/api/v1/governance/frameworks",
                "measurement_state": "not-measured",
                "measurement_status": "not-measured",
                "contract": contract,
                "data": payload
            }),
        );
    }
    let fw_contract = json!({
        "panel": "rules",
        "frameworks": ["mcsb", "caf", "wara", "waf", "msrc", "casa", "alz-review", "golive", "mission-critical", "waf-maturity", "finops", "devops"],
        "real_postgres_projections": true,
        "not_measured_never_zero": true
    });
    if state.db.is_configured() {
        let cache_key = format!("{}::fw::{}", state.db.cache_scope_key(), path);
        let fw = params.get("framework").cloned();
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .cloned();
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let db_for_cache = db.clone();
        let loaded = governance_frameworks_cache()
            .get_or_try_load(cache_key, false, || async move {
                let v = gov_repo::fetch_frameworks(
                    &db_for_cache,
                    fw.as_deref(),
                    search.as_deref(),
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
                "/api/v1/governance/frameworks",
                db_payload,
                fw_contract,
            );
        }
    }
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v1/governance/frameworks",
        fw_contract,
        move || async move {
            let fw = params.get("framework").map(String::as_str);
            let search = params
                .get("search")
                .or_else(|| params.get("q"))
                .map(String::as_str);
            let lim = query_usize(&params, "limit");
            let off = query_usize(&params, "offset");
            gov_repo::fetch_frameworks(&db, fw, search, lim, off).await
        },
    )
    .await
}

fn summarize_framework_controls(
    key: &str,
    rail_key: &str,
    group: &str,
    title_ko: &str,
    title_en: &str,
    payload: &Value,
    count_key: &str,
) -> Value {
    let controls = payload
        .get("controls")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let sampled = controls.len();
    let total = payload
        .pointer(&format!("/counts/{count_key}"))
        .and_then(Value::as_u64)
        .or_else(|| payload.pointer("/csa_summary/total").and_then(Value::as_u64))
        .unwrap_or(sampled as u64);

    let mut auto_violated = 0u64;
    let mut auto_compliant = 0u64;
    let mut operator_interviewed = 0u64;
    let mut interview_satisfied = 0u64;
    let mut interview_not_applicable = 0u64;
    let mut interview_required = 0u64;
    let mut awaiting_evidence = 0u64;
    let mut not_in_scope = 0u64;
    let mut disabled_count = 0u64;
    let mut auto_observed = 0u64;
    let mut partially_observed = 0u64;
    let mut unobservable_manual = 0u64;

    for ctrl in controls {
        match ctrl.get("assessment_state").and_then(Value::as_str).unwrap_or("") {
            "auto_violated" => auto_violated += 1,
            "auto_compliant" => auto_compliant += 1,
            "operator_interviewed" => {
                operator_interviewed += 1;
                match ctrl.get("satisfaction").and_then(Value::as_str) {
                    Some("satisfied") => interview_satisfied += 1,
                    Some("not_applicable") => interview_not_applicable += 1,
                    _ => {}
                }
            }
            "interview_required" => interview_required += 1,
            "awaiting_evidence" => awaiting_evidence += 1,
            "not_in_scope" => not_in_scope += 1,
            _ => {}
        }
        if ctrl.pointer("/enablement/enabled").and_then(Value::as_bool) == Some(false) {
            disabled_count += 1;
        }
        match ctrl
            .pointer("/observation_evidence/observability_tier")
            .and_then(Value::as_str)
            .unwrap_or("")
        {
            "auto_observed" => auto_observed += 1,
            "partially_observed" => partially_observed += 1,
            "unobservable_manual" => unobservable_manual += 1,
            _ => {}
        }
    }

    let version = payload
        .get("framework_version")
        .and_then(Value::as_str)
        .unwrap_or("");
    json!({
        "key": key,
        "rail_key": rail_key,
        "group": group,
        "title_ko": title_ko,
        "title_en": title_en,
        "version": version,
        "total": total,
        "sampled": sampled,
        "auto_violated": auto_violated,
        "auto_compliant": auto_compliant,
        "operator_interviewed": operator_interviewed,
        "interview_satisfied": interview_satisfied,
        "interview_not_applicable": interview_not_applicable,
        "interview_required": interview_required,
        "awaiting_evidence": awaiting_evidence,
        "not_in_scope": not_in_scope,
        "disabled_count": disabled_count,
        "auto_observed": auto_observed,
        "partially_observed": partially_observed,
        "unobservable_manual": unobservable_manual,
    })
}

pub(super) async fn api_governance_frameworks_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let contract = json!({
        "panel": "rules",
        "endpoint_role": "frameworks_overview_summary",
        "not_measured_never_zero": true,
        "execution_authority": false
    });
    if !state.db.is_configured() {
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "official-catalog-offline",
                "domain": "governance",
                "endpoint": "/api/v1/governance/frameworks/summary",
                "measurement_state": "not-measured",
                "measurement_status": "not-measured",
                "contract": contract,
                "data": { "frameworks": [], "totals": {} }
            }),
        );
    }

    let db = state.db.clone();
    let cache_key = format!("{}::fw-summary-all", state.db.cache_scope_key());
    let loaded = governance_frameworks_cache()
        .get_or_try_load(cache_key, false, || async move {
            let specs: &[(&str, &str, &str, &str, &str, &str, bool)] = &[
                ("msrc", "fw-msrc", "auto", "MSRC 긴급 공지", "MSRC Critical Advisories", "msrc", false),
                ("mcsb", "fw-mcsb", "auto", "MCSB 보안", "MCSB Security", "mcsb", false),
                ("wara", "fw-wara", "auto", "WARA 신뢰성", "WARA Reliability", "wara", false),
                ("caf", "fw-caf", "auto", "CAF 도입", "CAF Adoption", "caf", false),
                ("waf", "fw-waf", "guided", "WAF 모범 사례", "WAF Best Practices", "waf", false),
                ("alz-review", "fw-alz-review", "guided", "랜딩 존 (ALZ Review)", "ALZ Review", "alz_review", true),
                ("golive", "fw-golive", "guided", "프로덕션 전환 (Go-Live)", "Go-Live Readiness", "golive", true),
                ("casa", "fw-casa", "guided", "보안 성숙도 (CASA)", "CASA Security Maturity", "casa", true),
                ("mission-critical", "fw-mission-critical", "guided", "미션 크리티컬 (MC)", "Mission-Critical", "mission_critical", true),
                ("waf-maturity", "fw-waf-maturity", "planned", "아키텍처 성숙도 (WAF)", "WAF Maturity", "waf_maturity", true),
                ("finops", "fw-finops", "planned", "FinOps 비용 역량", "FinOps Review", "finops", true),
                ("devops", "fw-devops", "planned", "DevOps 역량 평가", "DevOps Capability", "devops", true),
            ];
            // Warm shared governance caches once before summarizing all 12 frameworks to prevent
            // a 12-way cold-cache thundering herd against PostgreSQL.
            gov_repo::warm_framework_summary_shared_caches(&db).await;
            let mut items = Vec::with_capacity(specs.len());
            for &(key, rail_key, group, title_ko, title_en, count_key, is_csa) in specs {
                let payload = if is_csa {
                    gov_repo::fetch_csa_assessment(&db, key, None, Some(500), Some(0)).await
                } else {
                    gov_repo::fetch_frameworks(&db, Some(key), None, Some(500), Some(0)).await
                };
                items.push(summarize_framework_controls(
                    key, rail_key, group, title_ko, title_en, &payload, count_key,
                ));
            }

            let sum_u64 = |field: &str| -> u64 {
                items
                    .iter()
                    .filter_map(|v| v.get(field).and_then(Value::as_u64))
                    .sum()
            };
            let totals = json!({
                "framework_count": items.len(),
                "total_controls": sum_u64("total"),
                "sampled_controls": sum_u64("sampled"),
                "auto_violated": sum_u64("auto_violated"),
                "auto_compliant": sum_u64("auto_compliant"),
                "operator_interviewed": sum_u64("operator_interviewed"),
                "interview_satisfied": sum_u64("interview_satisfied"),
                "interview_not_applicable": sum_u64("interview_not_applicable"),
                "interview_required": sum_u64("interview_required"),
                "awaiting_evidence": sum_u64("awaiting_evidence"),
                "not_in_scope": sum_u64("not_in_scope"),
                "disabled_count": sum_u64("disabled_count"),
                "auto_observed": sum_u64("auto_observed"),
                "partially_observed": sum_u64("partially_observed"),
                "unobservable_manual": sum_u64("unobservable_manual"),
            });
            let v = json!({
                "measurement_status": "measured",
                "frameworks": items,
                "totals": totals,
            });
            Ok::<Value, Value>(v)
        })
        .await;
    let payload = match loaded {
        Ok(v) | Err(v) => v,
    };
    postgres_measured_envelope("/api/v1/governance/frameworks/summary", payload, contract)
}

pub(super) async fn api_governance_rule_request_verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
) -> Response {
    let ep = "/api/v1/governance/rules/{rule_id}/request-verify";
    let actor = match check_doc_mutation_guards(&headers, ep, state.db.is_configured()).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let trimmed = rule_id.trim();
    if !is_safe_rule_id(trimmed) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "persisted": false,
                "error": governance_error_payload("invalid_rule_id", "Invalid rule ID format.")
            }),
        );
    }
    let idem = mutation_idempotency_key(&headers, &format!("gov-rule-verify-{trimmed}"));
    match gov_repo::request_rule_agent_verification(&state.db, trimmed, &actor, &idem).await {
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
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({
                "domain": "governance",
                "endpoint": ep,
                "persisted": false,
                "error": err_val
            }),
        ),
    }
}

pub(super) const GOVERNANCE_FRAMEWORKS_CACHE_TTL_SECS: u64 = 30;
static GOVERNANCE_FRAMEWORKS_CACHE: OnceLock<
    std::sync::Arc<crate::perf_http::SingleflightTtlCache<String, Value>>,
> = OnceLock::new();
static GOVERNANCE_SECURITY_LIST_CACHE: OnceLock<
    std::sync::Arc<crate::perf_http::SingleflightTtlCache<String, Value>>,
> = OnceLock::new();

fn governance_frameworks_cache(
) -> &'static std::sync::Arc<crate::perf_http::SingleflightTtlCache<String, Value>> {
    GOVERNANCE_FRAMEWORKS_CACHE.get_or_init(|| {
        std::sync::Arc::new(crate::perf_http::SingleflightTtlCache::new(
            std::time::Duration::from_secs(GOVERNANCE_FRAMEWORKS_CACHE_TTL_SECS),
            64,
        ))
    })
}

fn governance_security_list_cache(
) -> &'static std::sync::Arc<crate::perf_http::SingleflightTtlCache<String, Value>> {
    GOVERNANCE_SECURITY_LIST_CACHE.get_or_init(|| {
        std::sync::Arc::new(crate::perf_http::SingleflightTtlCache::new(
            std::time::Duration::from_secs(GOVERNANCE_FRAMEWORKS_CACHE_TTL_SECS),
            64,
        ))
    })
}

pub(crate) fn invalidate_governance_frameworks_and_security_cache() {
    gov_repo::invalidate_security_runtime_cache();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        if let Some(cache) = GOVERNANCE_FRAMEWORKS_CACHE.get() {
            let c = std::sync::Arc::clone(cache);
            handle.spawn(async move {
                c.invalidate_all().await;
            });
        }
        if let Some(cache) = GOVERNANCE_SECURITY_LIST_CACHE.get() {
            let c = std::sync::Arc::clone(cache);
            handle.spawn(async move {
                c.invalidate_all().await;
            });
        }
    }
}

pub(super) const INTERVIEW_QUEUE_CACHE_TTL_SECS: u64 = 30;
pub(super) static INTERVIEW_QUEUE_CACHE: OnceLock<
    std::sync::Arc<crate::perf_http::SingleflightTtlCache<u64, Value>>,
> = OnceLock::new();

pub(super) fn interview_queue_cache(
) -> &'static std::sync::Arc<crate::perf_http::SingleflightTtlCache<u64, Value>> {
    INTERVIEW_QUEUE_CACHE.get_or_init(|| {
        std::sync::Arc::new(crate::perf_http::SingleflightTtlCache::new(
            std::time::Duration::from_secs(INTERVIEW_QUEUE_CACHE_TTL_SECS),
            8,
        ))
    })
}

pub(super) fn invalidate_interview_queue_cache() {
    if let Some(cache) = INTERVIEW_QUEUE_CACHE.get() {
        let c = std::sync::Arc::clone(cache);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                c.invalidate_all().await;
            });
        }
    }
}

pub(super) async fn api_governance_interviews_queue(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let db_scope = state.db.cache_scope_key();
    let db = state.db.clone();
    let loaded = interview_queue_cache()
        .get_or_try_load(db_scope, false, || async move {
            let fresh = gov_repo::fetch_governance_interview_queue(&db).await;
            if is_repo_measured(&fresh) {
                Ok(fresh)
            } else {
                Err(fresh)
            }
        })
        .await;
    let data = match loaded {
        Ok(v) | Err(v) => v,
    };
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "offline" },
            "domain": "governance",
            "endpoint": "/api/v1/governance/interviews/queue",
            "measurement_state": mstate,
            "execution_authority": false,
            "data": data
        }),
    )
}

pub(super) async fn api_governance_assessment_interviews_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let responses = gov_repo::load_assessment_interviews(&state.db).await;
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "offline" },
            "domain": "governance",
            "endpoint": "/api/v1/governance/assessments/interviews",
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "execution_authority": false,
            "data": {
                "response_count": responses.len(),
                "responses": responses
            }
        }),
    )
}

pub(super) async fn api_governance_assessment_interviews_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/assessments/interviews",
                "persisted": false,
                "error": governance_error_payload("cross_origin_forbidden", msg)
            }),
        );
    }
    // The answer is recorded under the verified sign-in. A name in the request never counts.
    let responder = match require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        Ok(actor) => actor,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/assessments/interviews",
                    "persisted": false,
                    "error": err_val
                }),
            );
        }
    };
    let assessment_key = body
        .get("assessment_key")
        .or_else(|| body.get("framework"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let control_id = body.get("control_id").and_then(Value::as_str).unwrap_or("");
    let selected_choices: Vec<String> = body
        .get("selected_choices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let note = body.get("note").and_then(Value::as_str).unwrap_or("");
    let evidence_ref = body
        .get("evidence_ref")
        .and_then(Value::as_str)
        .unwrap_or("");
    let idem = mutation_idempotency_key(&headers, &format!("csa-iv-{assessment_key}-{control_id}"));
    match gov_repo::save_assessment_interview(
        &state.db,
        assessment_key,
        control_id,
        &selected_choices,
        note,
        evidence_ref,
        &responder,
        &idem,
    )
    .await
    {
        Ok(val) => {
            invalidate_interview_queue_cache();
            invalidate_governance_frameworks_and_security_cache();
            json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "governance",
                    "endpoint": "/api/v1/governance/assessments/interviews",
                    "measurement_state": "measured",
                    "execution_authority": false,
                    "persisted": true,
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
                    "endpoint": "/api/v1/governance/assessments/interviews",
                    "persisted": false,
                    "error": err_val
                }),
            )
        }
    }
}

pub(super) async fn api_governance_security_posture(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let db = state.db.clone();
    let cache_key = format!("{}::security::posture", state.db.cache_scope_key());
    let loaded = governance_security_list_cache()
        .get_or_try_load(cache_key, false, || async move {
            let v = gov_repo::fetch_security_governance_posture(&db).await;
            if is_repo_measured(&v) {
                Ok(v)
            } else {
                Err(v)
            }
        })
        .await;
    let data = match loaded {
        Ok(v) | Err(v) => v,
    };
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/posture",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

pub(super) async fn api_governance_security_cves(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    if let Err(msg) = validate_security_cves_query(raw_query.as_deref()) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let params = parse_query_params(raw_query.as_deref());
    if let Err(msg) = validate_security_filter_enums(&params) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let search = params
        .get("search")
        .or_else(|| params.get("q"))
        .cloned();
    let severity = params.get("severity").cloned();
    let exploit = params.get("exploit").cloned();
    let priority = params.get("priority").cloned();
    let runtime_only = params
        .get("runtime_only")
        .map(|s| matches!(s.as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let lim = query_usize(&params, "limit");
    let off = query_usize(&params, "offset");

    let db = state.db.clone();
    let cache_key = format!(
        "{}::security::cves::{}::{}::{}::{}::{}::{:?}::{:?}",
        state.db.cache_scope_key(),
        search.as_deref().unwrap_or(""),
        severity.as_deref().unwrap_or(""),
        exploit.as_deref().unwrap_or(""),
        priority.as_deref().unwrap_or(""),
        runtime_only,
        lim,
        off,
    );
    let loaded = governance_security_list_cache()
        .get_or_try_load(cache_key, false, || async move {
            let v = gov_repo::fetch_security_cves(
                &db,
                search.as_deref(),
                severity.as_deref(),
                exploit.as_deref(),
                priority.as_deref(),
                runtime_only,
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
    let data = match loaded {
        Ok(v) | Err(v) => v,
    };
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/cves",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

pub(super) async fn api_governance_security_cves_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/security/cves/sync",
                "error": governance_error_payload("cross_origin_forbidden", msg)
            }),
        );
    }
    if let Err((status, err_val)) = require_governance_mutation_auth(&headers, state.db.is_configured()).await {
        return json_no_store_status(
            status,
            json!({
                "domain": "governance",
                "endpoint": "/api/v1/governance/security/cves/sync",
                "error": err_val
            }),
        );
    }
    let data = gov_repo::trigger_live_cve_feed_sync(&state.workspace_root, &state.db).await;
    invalidate_governance_frameworks_and_security_cache();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("failed");
    let http_status = if status == "synced" || status == "partial" {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    json_no_store_status(
        http_status,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/cves/sync",
            "measurement_state": if status == "synced" || status == "partial" { "measured" } else { "not-measured" },
            "execution_authority": false,
            "data": data
        }),
    )
}

pub(super) async fn api_governance_security_unknown_vulns(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let data = gov_repo::fetch_security_unknown_vulns(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/unknown-vulns",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

/// Where the vulnerabilities are and the change that removes them. Read only. `fresh=1` reads the
/// findings again instead of the copy of the last 30 seconds, after a new check.
pub(super) async fn api_governance_security_places(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    if parse_query_params(raw_query.as_deref()).get("fresh").map(String::as_str) == Some("1") {
        gov_repo::invalidate_security_runtime_cache();
    }
    let data = gov_repo::fetch_vulnerability_places(&state.db).await;
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/places",
            "measurement_state": data["measurement_status"].clone(),
            "data": data
        }),
    )
}

/// Every running service and what is known about its software. `find=` answers which of them use a package or
/// have a vulnerability. Read only.
pub(super) async fn api_governance_security_services(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    use crate::repos::code_security_enterprise as software;
    let data = match parse_query_params(raw_query.as_deref()).get("find").filter(|text| !text.trim().is_empty()) {
        Some(text) => software::find_running_services(&state.db, text).await,
        None => software::fetch_running_services(&state.db).await,
    };
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/services",
            "measurement_state": data["measurement_status"].clone(),
            "data": data
        }),
    )
}

pub(super) const SHIELD_LIVE_CACHE_TTL_SECS: u64 = 30;
pub(super) static SUBSCRIPTION_SHIELD_LIVE_CACHE: OnceLock<
    crate::perf_http::SingleflightTtlCache<u64, Value>,
> = OnceLock::new();

/// A switched rule changes the attack paths at once.
pub(super) async fn invalidate_subscription_shield_live_cache() {
    if let Some(cache) = SUBSCRIPTION_SHIELD_LIVE_CACHE.get() {
        cache.invalidate_all().await;
    }
}

pub(crate) async fn load_live_subscription_shield_cached(db: &crate::db::DbHandle) -> Value {
    let cache = SUBSCRIPTION_SHIELD_LIVE_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(
            std::time::Duration::from_secs(SHIELD_LIVE_CACHE_TTL_SECS),
            8,
        )
    });
    let db_scope = db.cache_scope_key();
    let db = db.clone();
    let loaded = cache
        .get_or_try_load(db_scope, false, || async move {
            let fresh = gov_repo::fetch_live_subscription_shield_projection(&db).await;
            if is_repo_measured(&fresh) {
                Ok(fresh)
            } else {
                Err(fresh)
            }
        })
        .await;
    match loaded {
        Ok(v) | Err(v) => v,
    }
}

pub(super) async fn api_governance_security_subscription_shield(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let auth = extract_auth(&headers);
    let (ov_res, cp_res, al_res) = tokio::join!(
        state.upstream.get_json(
            "/api/v1/operator/security/subscription-shield/overview",
            auth
        ),
        state.upstream.get_json(
            "/api/v1/operator/security/subscription-shield/choke-points",
            auth
        ),
        state.upstream.get_json(
            "/api/v1/operator/security/subscription-shield/inbox-alerts",
            auth
        ),
    );
    if ov_res.reachable && ov_res.status == 200 {
        if let Some(ov_body) = ov_res.payload {
            let is_up_measured = ov_body.get("measurement_status").and_then(Value::as_str)
                == Some("measured")
                && ov_body
                    .get("subscriptions")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty());
            if is_up_measured {
                let choke_points = cp_res
                    .payload
                    .as_ref()
                    .and_then(|v| v.get("choke_points").and_then(Value::as_array))
                    .cloned()
                    .unwrap_or_default();
                let alerts = al_res
                    .payload
                    .as_ref()
                    .and_then(|v| v.get("alerts").and_then(Value::as_array))
                    .cloned()
                    .unwrap_or_default();
                let mut merged = ov_body;
                if let Some(obj) = merged.as_object_mut() {
                    for (count, answer) in [("choke_point_count", &cp_res), ("alert_count", &al_res)] {
                        if let Some(total) = answer.payload.as_ref().and_then(|v| v.get(count)) {
                            obj.insert(count.to_string(), total.clone());
                        }
                    }
                    obj.insert("choke_points".to_string(), Value::Array(choke_points));
                    obj.insert("alerts".to_string(), Value::Array(alerts));
                }
                return measured_envelope(
                    "/api/v1/governance/security/subscription-shield",
                    merged,
                    json!({ "panel": "rules", "autonomy_mode": "shadow", "requires_hil_approval": true }),
                );
            }
        }
    }

    if state.db.is_configured() {
        let data = load_live_subscription_shield_cached(&state.db).await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope(
                "/api/v1/governance/security/subscription-shield",
                data,
                json!({ "panel": "rules", "autonomy_mode": "shadow", "requires_hil_approval": true }),
            );
        }
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": "/api/v1/governance/security/subscription-shield",
                "measurement_state": "not-measured",
                "execution_authority": false,
                "data": data
            }),
        );
    }

    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "console-fallback",
            "domain": "governance",
            "endpoint": "/api/v1/governance/security/subscription-shield",
            "measurement_state": "not-measured",
            "execution_authority": false,
            "data": {
                "measurement_status": "not-measured",
                "reason": "operator_and_postgres_unconfigured",
                "subscriptions": [],
                "choke_points": [],
                "alerts": []
            }
        }),
    )
}

pub(super) async fn api_governance_ontology_lineage_graph(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    if let Err(msg) = validate_security_cves_query(raw_query.as_deref()) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let params = parse_query_params(raw_query.as_deref());
    let mode = params
        .get("mode")
        .map(String::as_str)
        .unwrap_or("clustered");
    if !matches!(mode, "clustered" | "full") {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({"error": "mode must be 'clustered' or 'full'"}),
        );
    }
    static LINEAGE_GRAPH_CACHE: OnceLock<crate::perf_http::SingleflightTtlCache<String, Value>> =
        OnceLock::new();
    let cache = LINEAGE_GRAPH_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(15), 8)
    });
    let cache_key = format!("{}:{mode}", state.db.cache_scope_key());
    let db = state.db.clone();
    let mode_owned = mode.to_string();
    let loaded = cache
        .get_or_try_load(cache_key, false, || async move {
            let fresh = gov_repo::fetch_lineage_graph(&db, &mode_owned).await;
            if fresh.get("measurement_status").and_then(Value::as_str) == Some("measured") {
                Ok(fresh)
            } else {
                Err(fresh)
            }
        })
        .await;
    let data = match loaded {
        Ok(v) | Err(v) => v,
    };
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v1/governance/ontology/lineage/graph",
            "measurement_state": mstate,
            "data": data
        }),
    )
}
