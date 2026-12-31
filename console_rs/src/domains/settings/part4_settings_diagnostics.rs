// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part4_settings_diagnostics` split from `settings`.

#[allow(unused_imports)]
use super::*;

/// Marks which services this installation is expected to reach: those with a configured address and
/// those that answered. The others were tried at the local default address only, so their silence
/// is no sign of a fault. Returns the number of expected services.
fn mark_expected_services(services: &mut [Value], address_configured: &[bool]) -> usize {
    let mut expected_count = 0;
    for (service, configured) in services.iter_mut().zip(address_configured) {
        let measured = service.get("measurement_state").and_then(Value::as_str) == Some("measured");
        let expected = *configured || measured;
        expected_count += usize::from(expected);
        if let Some(obj) = service.as_object_mut() {
            obj.insert(String::from("address_configured"), json!(*configured));
            obj.insert(String::from("expected"), json!(expected));
        }
    }
    expected_count
}

pub(super) async fn api_settings_diagnostics(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    match diagnostics_payload(&state, &headers).await {
        Some(payload) => settings_json_response(StatusCode::OK, payload),
        None => settings_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "error": "diagnostics_probe_busy",
                "message": "Too many concurrent diagnostic probes; retry shortly"
            }),
        ),
    }
}

/// The state of the services and stores. `None` while too many probes run.
pub(super) async fn diagnostics_payload(state: &AppState, headers: &HeaderMap) -> Option<Value> {
    static DIAG_CACHE: std::sync::OnceLock<
        crate::perf_http::SingleflightTtlCache<String, Value>,
    > = std::sync::OnceLock::new();
    let cache = DIAG_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(10), 8)
    });
    let auth_owned = extract_auth(headers).map(str::to_string);
    let cache_key = format!(
        "{}::{}::{}",
        state.db.cache_scope_key(),
        state.operator_url,
        auth_owned.is_some()
    );
    let state_clone = state.clone();
    match cache
        .get_or_try_load(cache_key, false, || async move {
            let Ok(_permit) = diagnostic_semaphore().try_acquire() else {
                return Err(json!({
                    "__busy": true,
                    "error": "diagnostics_probe_busy",
                    "message": "Too many concurrent diagnostic probes; retry shortly"
                }));
            };
            let resolve_probe_url = |primary: &str, alias: &str, fallback: &str| -> String {
                std::env::var(primary)
                    .or_else(|_| std::env::var(alias))
                    .ok()
                    .map(|v| v.trim().trim_end_matches('/').to_string())
                    .filter(|v| v.starts_with("http://") || v.starts_with("https://"))
                    .unwrap_or_else(|| String::from(fallback))
            };
            let op_url = state_clone.operator_url.clone();
            let configured = |primary: &str, alias: &str| {
                [primary, alias].iter().any(|key| std::env::var(key).is_ok_and(|v| !v.trim().is_empty()))
            };
            let address_configured = [
                true,
                configured("FDAI_INGESTION_URL", "FDAI_DOCUMENT_INGESTION_API_URL"),
                configured("FDAI_WORKER_URL", "FDAI_DOCUMENT_PROCESSING_WORKER_URL"),
                configured("FDAI_EXECUTOR_URL", "FDAI_ISOLATED_EXECUTOR_URL"),
                configured("FDAI_CORE_URL", "FDAI_CORE_CONTROL_PLANE_URL"),
                configured("FDAI_KNOWLEDGE_URL", "FDAI_SYSTEM_KNOWLEDGE_SERVICE_URL"),
            ];
            let ingestion_url = resolve_probe_url(
                "FDAI_INGESTION_URL",
                "FDAI_DOCUMENT_INGESTION_API_URL",
                "http://127.0.0.1:8011",
            );
            let worker_url = resolve_probe_url(
                "FDAI_WORKER_URL",
                "FDAI_DOCUMENT_PROCESSING_WORKER_URL",
                "http://127.0.0.1:8012",
            );
            let executor_url = resolve_probe_url(
                "FDAI_EXECUTOR_URL",
                "FDAI_ISOLATED_EXECUTOR_URL",
                "http://127.0.0.1:8013",
            );
            let core_url = resolve_probe_url(
                "FDAI_CORE_URL",
                "FDAI_CORE_CONTROL_PLANE_URL",
                "http://127.0.0.1:8014",
            );
            let knowledge_url = resolve_probe_url(
                "FDAI_KNOWLEDGE_URL",
                "FDAI_SYSTEM_KNOWLEDGE_SERVICE_URL",
                "http://127.0.0.1:8016",
            );
            let auth_ref = auth_owned.as_deref();
            let (s8010, s8011, s8012, s8013, s8014, s8016, ds_up) = tokio::join!(
                probe_service_healthz("fdai-operator-service", 8010, &op_url),
                probe_service_healthz("fdai-document-ingestion-api", 8011, &ingestion_url),
                probe_service_healthz("fdai-document-processing-worker", 8012, &worker_url),
                probe_service_healthz("fdai-isolated-executor", 8013, &executor_url),
                probe_service_healthz("fdai-core-control-plane", 8014, &core_url),
                probe_service_healthz("fdai-system-knowledge-service", 8016, &knowledge_url),
                state_clone.upstream.get_json("/system/data-sources", auth_ref),
            );

            let mut services = vec![s8010, s8011, s8012, s8013, s8014, s8016];
            let expected_count = mark_expected_services(&mut services, &address_configured);
            let healthy_count = services
                .iter()
                .filter(|s| s.get("status").and_then(Value::as_str) == Some("healthy"))
                .count();
            let measured_count = services
                .iter()
                .filter(|s| s.get("measurement_state").and_then(Value::as_str) == Some("measured"))
                .count();

            let db_infra = if state_clone.db.is_configured() {
                repos::settings::fetch_settings_diagnostics_db(&state_clone.db).await
            } else {
                None
            };

            let db_measured = db_infra.is_some();
            let infra = if ds_up.reachable && ds_up.status == 200 {
                let ds_payload = ds_up.payload.unwrap_or(Value::Null);
                if let Some(mut pg_infra) = db_infra {
                    if let Some(obj) = pg_infra.as_object_mut() {
                        obj.insert(String::from("data_sources"), ds_payload);
                    }
                    pg_infra
                } else {
                    json!({
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "data_sources": ds_payload,
                        "optional_runtime_profile": {
                            "measurement_status": "not-measured",
                            "measurement_state": "not-measured",
                            "reason": "on_demand_only_never_fabricated_as_zero"
                        }
                    })
                }
            } else if let Some(pg_infra) = db_infra {
                pg_infra
            } else {
                json!({
                    "measurement_status": "not-measured",
                    "measurement_state": "not-measured",
                    "components": [
                        { "id": "postgres", "name": "PostgreSQL (:5432)", "measurement_status": "not-measured", "measurement_state": "not-measured" },
                        { "id": "event-bus", "name": "Event Bus", "measurement_status": "not-measured", "measurement_state": "not-measured" },
                        { "id": "ontology-cache", "name": "Ontology Cache", "measurement_status": "not-measured", "measurement_state": "not-measured" },
                        { "id": "identity-keyvault", "name": "Key Vault", "measurement_status": "not-measured", "measurement_state": "not-measured" }
                    ],
                    "optional_runtime_profile": {
                        "measurement_status": "not-measured",
                        "measurement_state": "not-measured",
                        "reason": "on_demand_only_never_fabricated_as_zero"
                    }
                })
            };

            let overall_state = if measured_count > 0 || db_measured {
                "measured"
            } else {
                "not-measured"
            };
            let source = if db_measured && measured_count == 0 {
                "postgres-direct"
            } else {
                "console-v1-rust-probe"
            };

            let redacted_summary = json!({
                "engine": "pure-rust-axum",
                "services_total": services.len(),
                "services_expected": expected_count,
                "services_measured": measured_count,
                "services_healthy": healthy_count,
                "infra_state": infra.get("measurement_state").cloned().unwrap_or(json!("not-measured")),
                "redacted": true,
                "secrets_included": false,
                "dsn_included": false
            });

            let body = json!({
                "source": source,
                "domain": "settings",
                "panel": "settings-diagnostics",
                "read_only": true,
                "editable_switches": 0,
                "dirty_bar": false,
                "measurement_status": overall_state,
                "measurement_state": overall_state,
                "services_total": services.len(),
                "services_expected": expected_count,
                "services_measured": measured_count,
                "services_healthy": healthy_count,
                "services": services,
                "infrastructure": infra,
                "redacted_support_summary": redacted_summary
            });
            if overall_state == "measured" {
                Ok(body)
            } else {
                Err(body)
            }
        })
        .await
    {
        Ok(v) => Some(v),
        Err(v) => (v.get("__busy").and_then(Value::as_bool) != Some(true)).then_some(v),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct MemoryQuery {
    pub(super) scope: Option<String>,
    pub(super) q: Option<String>,
}

pub(super) async fn api_settings_memory(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<MemoryQuery>,
) -> Response {
    let scope_filter = query
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");
    if !ALLOWED_MEMORY_SCOPES.contains(&scope_filter) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_scope",
                "message": "scope must be one of: all, subscription, resource-group, resource"
            }),
        );
    }

    let search_q = query.q.as_deref().map(str::trim).unwrap_or("");
    if search_q.len() > MAX_QUERY_LEN || has_control_chars(search_q) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_query",
                "message": "q must be <= 256 chars without control characters"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    let fact_owner = viewer.restriction().map(|(id, _)| id);
    let search_lower = search_q.to_ascii_lowercase();

    let up = state.upstream.get_json("/me/context", auth).await;
    if up.reachable && up.status == 200 {
        let mut items: Vec<Value> = up
            .payload
            .as_ref()
            .and_then(|p| p.get("memories"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                let scope_ok = scope_filter == "all"
                    || item
                        .get("scope")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(scope_filter));
                let text_ok = search_lower.is_empty()
                    || item
                        .to_string()
                        .to_ascii_lowercase()
                        .contains(&search_lower);
                scope_ok && text_ok
            })
            .collect();

        let mut db_enriched = false;
        let mut extra_db: Option<Value> = None;
        if state.db.is_configured() {
            if let Some(db_data) = repos::settings::fetch_settings_memory(
                &state.db,
                fact_owner,
                scope_filter,
                search_q,
            )
            .await
            {
                if items.is_empty() {
                    if let Some(db_items) = db_data.get("items").and_then(Value::as_array) {
                        if !db_items.is_empty() {
                            items = db_items.clone();
                            db_enriched = true;
                        }
                    }
                } else if let Some(actions) =
                    db_data.get("recent_actions").and_then(Value::as_array)
                {
                    let mut deleted_ids: std::collections::HashSet<String> =
                        std::collections::HashSet::new();
                    let mut extended_days: std::collections::HashMap<String, i64> =
                        std::collections::HashMap::new();
                    for entry in actions {
                        let Some(act) = entry.get("action") else {
                            continue;
                        };
                        let Some(mem_id) = act
                            .get("memory_id")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        match act.get("action").and_then(Value::as_str) {
                            Some("delete")
                                if act.get("confirmed").and_then(Value::as_bool) == Some(true) =>
                            {
                                deleted_ids.insert(mem_id.to_string());
                            }
                            Some("extend") => {
                                if let Some(days) = act.get("extend_days").and_then(Value::as_i64) {
                                    if days > 0 {
                                        extended_days.entry(mem_id.to_string()).or_insert(days);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if !deleted_ids.is_empty() || !extended_days.is_empty() {
                        items.retain(|it| {
                            it.get("memory_id")
                                .and_then(Value::as_str)
                                .map(|id| !deleted_ids.contains(id))
                                .unwrap_or(true)
                        });
                        for it in &mut items {
                            if let Some(mem_id) = it
                                .get("memory_id")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                            {
                                if let Some(&extra) = extended_days.get(&mem_id) {
                                    if let Some(obj) = it.as_object_mut() {
                                        let next_days = obj
                                            .get("expires_days")
                                            .and_then(Value::as_i64)
                                            .map(|base| base + extra)
                                            .unwrap_or(extra);
                                        obj.insert("expires_days".to_string(), json!(next_days));
                                    }
                                }
                            }
                        }
                        db_enriched = true;
                    }
                }
                if db_data
                    .get("retention_policies")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
                    || db_data
                        .get("observed_ontology_scopes")
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                    || db_data
                        .get("compactions")
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                {
                    db_enriched = true;
                }
                extra_db = Some(db_data);
            }
        }

        let mut resp = json!({
            "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
            "domain": "settings",
            "panel": "settings-memory",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "execution_authority": false,
            "pii_secret_storage_blocked": true,
            "filters": { "scope": scope_filter, "q": search_q },
            "count": items.len(),
            "items": items
        });
        if let Some(db_data) = extra_db {
            if let Some(obj) = resp.as_object_mut() {
                obj.insert(
                    "db_writes_allowed".to_string(),
                    json!(state.db.settings_mutations_allowed()),
                );
                obj.insert(
                    "retention_policies".to_string(),
                    db_data
                        .get("retention_policies")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "retention_policy_count".to_string(),
                    db_data
                        .get("retention_policy_count")
                        .cloned()
                        .unwrap_or(json!(0)),
                );
                obj.insert(
                    "compactions".to_string(),
                    db_data
                        .get("compactions")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "observed_ontology_scopes".to_string(),
                    db_data
                        .get("observed_ontology_scopes")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "available_scopes".to_string(),
                    db_data
                        .get("available_scopes")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "ontology_resources_count".to_string(),
                    db_data
                        .get("ontology_resources_count")
                        .cloned()
                        .unwrap_or(json!(0)),
                );
                obj.insert("data".to_string(), db_data);
            }
        }

        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        if let Some(db_data) =
            repos::settings::fetch_settings_memory(&state.db, fact_owner, scope_filter, search_q)
                .await
        {
            let items = db_data.get("items").cloned().unwrap_or_else(|| json!([]));
            let count = db_data.get("count").and_then(Value::as_u64).unwrap_or(0);
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-memory",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "execution_authority": false,
                    "pii_secret_storage_blocked": true,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "filters": { "scope": scope_filter, "q": search_q },
                    "count": count,
                    "items": items,
                    "retention_policies": db_data.get("retention_policies").cloned().unwrap_or_else(|| json!([])),
                    "retention_policy_count": db_data.get("retention_policy_count").cloned().unwrap_or(json!(0)),
                    "compactions": db_data.get("compactions").cloned().unwrap_or_else(|| json!([])),
                    "observed_ontology_scopes": db_data.get("observed_ontology_scopes").cloned().unwrap_or_else(|| json!([])),
                    "available_scopes": db_data.get("available_scopes").cloned().unwrap_or_else(|| json!([])),
                    "ontology_resources_count": db_data.get("ontology_resources_count").cloned().unwrap_or(json!(0)),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/me/context",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-memory"));
        obj.insert("execution_authority".to_string(), json!(false));
        obj.insert("pii_secret_storage_blocked".to_string(), json!(true));
        obj.insert(
            "filters".to_string(),
            json!({ "scope": scope_filter, "q": search_q }),
        );
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
pub(super) struct MemoryCreateRequest {
    pub(super) scope: String,
    pub(super) scope_ref: String,
    pub(super) body: String,
    pub(super) ttl_days: Option<u32>,
}

pub(super) async fn api_settings_memory_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MemoryCreateRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("memory", status, code),
    };
    let scope = req.scope.trim();
    if !matches!(scope, "subscription" | "resource-group" | "resource") {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_scope",
                "message": "Memory scope must be one of: subscription, resource-group, resource."
            }),
        );
    }
    let scope_ref = req.scope_ref.trim();
    if scope_ref.is_empty()
        || scope_ref.len() > MAX_ID_LEN
        || has_control_chars(scope_ref)
        || scope_ref.contains("..")
        || scope_ref.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_scope_ref",
                "message": "Select a valid target scope."
            }),
        );
    }
    let body = req.body.trim();
    if has_control_chars(body) || body.chars().count() < 10 || body.chars().count() > 500 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_memory_body",
                "message": "Operational memory note must be between 10 and 500 characters."
            }),
        );
    }
    if contains_secret_pattern(body) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "pii_or_secret_blocked",
                "message": "Secrets, tokens, and credentials cannot be stored in operational memory."
            }),
        );
    }
    let ttl_days = req.ttl_days.unwrap_or(30);
    if !(1..=90).contains(&ttl_days) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_ttl_days",
                "message": "Retention period must be between 1 and 90 days."
            }),
        );
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mem_id = format!("om-{}", now_ms % 100_000_000);
    let record = json!({
        "memory_id": mem_id,
        "scope": scope,
        "scope_ref": scope_ref,
        "category": "operator_note",
        "body": body,
        "expires_days": ttl_days,
        "execution_authority": false,
        "pii_secret_storage_blocked": true
    });

    if state.db.settings_mutations_allowed() {
        let kv_key = format!("settings:memory:item:{}", sanitize_kv_segment(&mem_id));
        let idem = extract_idempotency_key(&headers, "settings-memory-create");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                &actor,
                "settings.memory.create",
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
                        "panel": "settings-memory",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "persisted": true,
                        "execution_authority": false,
                        "db_receipt": receipt,
                        "item": record
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-memory", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-memory",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "persisted": false,
            "execution_authority": false,
            "item": record
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct MemoryExtendRequest {
    pub(super) memory_id: String,
    pub(super) extend_days: Option<u32>,
}

pub(super) async fn api_settings_memory_extend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MemoryExtendRequest>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_json_response(
                status,
                json!({
                    "error": code,
                    "message": "Extending memory retention requires verified operator credentials",
                    "persisted": false,
                    "execution_authority": false
                }),
            );
        }
    };
    let mem_id = req.memory_id.trim();
    if mem_id.is_empty() || mem_id.len() > MAX_ID_LEN || has_control_chars(mem_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_id",
                "message": "memory_id is required and must not contain control characters"
            }),
        );
    }
    let days = req.extend_days.unwrap_or(14);
    if !(1..=90).contains(&days) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_extend_days",
                "message": "extend_days must be within 1..=90"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/me/context", auth).await;
    let upstream_ok = up.reachable && up.status == 200;

    if state.db.settings_mutations_allowed() {
        let seg = sanitize_kv_segment(mem_id);
        let kv_key = format!("settings:memory:action:extend:{seg}");
        let idem = extract_idempotency_key(&headers, "settings-memory-extend");
        // One record per note: a second extension adds to the first instead of replacing it.
        let earlier = match repos::settings::fetch_kv_exact(&state.db, &kv_key).await {
            Ok(row) => row
                .and_then(|(value, _)| value.get("extend_days").and_then(Value::as_i64))
                .unwrap_or(0),
            Err(error) => return settings_persistence_failure("settings-memory", &error),
        };
        let rec = json!({
            "action": "extend",
            "memory_id": mem_id,
            "extend_days": earlier + i64::from(days),
            "added_days": days,
            "execution_authority": false
        });
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &rec.to_string(),
                &verified_actor,
                "settings.memory.extend",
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
                        "panel": "settings-memory",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "memory_id": mem_id,
                        "extended_by_days": days,
                        "persisted": true,
                        "db_receipt": receipt,
                        "execution_authority": false
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-memory", &error),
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
            "panel": "settings-memory",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "memory_id": mem_id,
            "extended_by_days": days,
            "persisted": false,
            "execution_authority": false
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct MemoryDeleteRequest {
    pub(super) memory_id: String,
    pub(super) confirmed: bool,
}

pub(super) async fn api_settings_memory_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MemoryDeleteRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("memory", status, code),
    };
    let mem_id = req.memory_id.trim();
    if mem_id.is_empty() || mem_id.len() > MAX_ID_LEN || has_control_chars(mem_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_id",
                "message": "memory_id is required and must not contain control characters"
            }),
        );
    }
    if !req.confirmed {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "delete_confirmation_required",
                "message": "Deleting an operational memory requires explicit two-step confirmed=true"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/me/context", auth).await;
    let upstream_ok = up.reachable && up.status == 200;

    if state.db.settings_mutations_allowed() {
        let seg = sanitize_kv_segment(mem_id);
        let kv_key = format!("settings:memory:action:delete:{seg}");
        let idem = extract_idempotency_key(&headers, "settings-memory-delete");
        let rec = json!({
            "action": "delete",
            "memory_id": mem_id,
            "confirmed": true,
            "execution_authority": false
        });
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &rec.to_string(),
                &actor,
                "settings.memory.delete",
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
                        "panel": "settings-memory",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "memory_id": mem_id,
                        "deleted": true,
                        "persisted": true,
                        "db_receipt": receipt,
                        "execution_authority": false
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-memory", &error),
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
            "panel": "settings-memory",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "memory_id": mem_id,
            "deleted": true,
            "persisted": false,
            "execution_authority": false
        }),
    )
}

#[cfg(test)]
mod expected_service_tests {
    use super::*;

    #[test]
    fn an_unconfigured_silent_service_is_not_counted_as_a_fault() {
        let mut services = vec![
            json!({ "service": "a", "measurement_state": "measured" }),
            json!({ "service": "b", "measurement_state": "not-measured" }),
            json!({ "service": "c", "measurement_state": "not-measured" }),
        ];
        assert_eq!(mark_expected_services(&mut services, &[false, true, false]), 2);
        assert_eq!(services[1]["expected"], json!(true));
        assert_eq!(services[2]["expected"], json!(false));
    }
}
