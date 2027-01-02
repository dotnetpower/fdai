// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule extracted from `domains::chat` (`chat_session_endpoints`).

use super::turn_record::{add_votes, chat_quality};
use super::*;

pub(super) async fn page_chat_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Response {
    let clean = sanitize_session_id(Some(&session_id), "");
    let page_chat_session_valid_id = !clean.is_empty()
        && clean == session_id.trim()
        && !clean.contains("..")
        && clean.len() <= 80;
    if !page_chat_session_valid_id {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::SEE_OTHER;
        resp.headers_mut()
            .insert(header::LOCATION, HeaderValue::from_static("/chat"));
        apply_security_headers(resp.headers_mut(), None);
        return resp;
    }
    page_chat(State(state)).await
}

pub(super) async fn page_chat(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("chat");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "chat",
        "command-deck-chat",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "sseStream": "/api/v1/chat/stream",
            "healthEndpoint": "/api/v1/chat/health",
            "sessionsEndpoint": "/api/v1/chat/sessions",
            "contextEndpoint": "/api/v1/chat/context",
            "readOnlyBoundary": true,
            "unmeasuredNeverZero": true
        }),
        state.stencil_script_tag(),
    );
    let mut resp = crate::shell::html_response_with_stencil_injected(html);
    apply_security_headers(resp.headers_mut(), None);
    // `request_guard` sets the page policy, which allows only the inline scripts rendered here.
    resp.headers_mut().remove("content-security-policy");
    resp
}

pub(super) async fn api_chat_health(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_safe_auth_headers(&headers);
    let up = state
        .upstream
        .get_json("/chat/health", auth.authorization.as_deref())
        .await;
    if up.reachable && up.status == 200 {
        if let Some(payload) = up.payload {
            let model_connected = chat_model_connected(&payload);
            let mut payload = payload;
            if let Some(obj) = payload.as_object_mut() {
                // The service reports `available: true` even without a model binding.
                obj.insert("available".to_string(), json!(model_connected));
            }
            let mut out = json!({
                "source": "operator-service",
                "domain": "chat",
                "available": model_connected,
                "model_connected": model_connected,
                "measurement_status": "measured",
                "measurement_state": "measured",
                "read_only_boundary": true,
                "unmeasured_never_zero": true,
                "sse_endpoint": "/api/v1/chat/stream",
                "answer_verification_metrics": snapshot_answer_verification_metrics(),
                "measured_quality": chat_quality(&state.db).await,
                "data": payload
            });
            if state.db.is_configured() {
                let db_payload = fetch_chat_health(&state.db).await;
                if db_payload.get("measurement_status").and_then(Value::as_str) == Some("measured")
                {
                    if let Some(obj) = out.as_object_mut() {
                        for key in [
                            "counts",
                            "latest_audit_seq",
                            "latest_audit_at",
                            "latest_resource_at",
                        ] {
                            if let Some(v) = db_payload.get(key) {
                                obj.insert(key.to_string(), v.clone());
                            }
                        }
                    }
                }
            }
            return secure_json_response(StatusCode::OK, out);
        }
    }

    if state.db.is_configured() {
        let mut db_payload = fetch_chat_health(&state.db).await;
        if db_payload.get("measurement_status").and_then(Value::as_str) == Some("measured") {
            if let Some(obj) = db_payload.as_object_mut() {
                obj.insert("upstream_status".to_string(), json!(up.status));
                obj.insert("upstream_reachable".to_string(), json!(up.reachable));
                obj.insert("available".to_string(), json!(false));
                obj.insert("model_connected".to_string(), json!(false));
                obj.insert(
                    "answer_verification_metrics".to_string(),
                    snapshot_answer_verification_metrics(),
                );
            }
            return secure_json_response(StatusCode::OK, db_payload);
        }
    }

    let mut envelope = state.upstream.not_measured_envelope(
        "chat",
        "/chat/health",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = envelope.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("available".to_string(), json!(false));
        obj.insert("model_connected".to_string(), json!(false));
        obj.insert("mode".to_string(), json!("offline-not-measured"));
        obj.insert("read_only_boundary".to_string(), json!(true));
        obj.insert("unmeasured_never_zero".to_string(), json!(true));
        obj.insert("sse_endpoint".to_string(), json!("/api/v1/chat/stream"));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("upstream_reachable".to_string(), json!(up.reachable));
        obj.insert(
            "answer_verification_metrics".to_string(),
            snapshot_answer_verification_metrics(),
        );
    }
    secure_json_response(StatusCode::OK, envelope)
}

/// One entry for each conversation, the last used first. A regular check and another Console add turns in
/// the database only, so the copy in memory counts only while it is not older.
fn newest_of_each_session(in_memory: Vec<Value>, persisted: Vec<Value>) -> Vec<Value> {
    let time = |v: &Value| v["updated_at"].as_str().unwrap_or("").to_string();
    let mut all: Vec<Value> = in_memory.into_iter().chain(persisted).filter(|v| v["id"].as_str().is_some_and(|id| !id.is_empty())).collect();
    all.sort_by_key(|v| std::cmp::Reverse(time(v)));
    let mut seen = std::collections::BTreeSet::new();
    all.retain(|v| seen.insert(v["id"].to_string()));
    all
}

#[cfg(test)]
mod session_list_tests {
    use super::*;

    #[test]
    fn a_turn_that_only_the_database_has_moves_its_conversation_up() {
        let session = |id: &str, at: &str, turns: u64| json!({"id": id, "updated_at": at, "turn_count": turns});
        let list = newest_of_each_session(
            vec![session("a", "2027-01-02T00:02:00Z", 5), session("check", "2027-01-02T00:01:00Z", 2)],
            vec![session("check", "2027-01-02T00:03:00Z", 3), session("a", "2027-01-02T00:02:00Z", 4), session("", "2027-01-02T00:09:00Z", 1)],
        );
        let shown: Vec<_> = list.iter().map(|v| (v["id"].as_str().unwrap_or(""), v["turn_count"].as_u64().unwrap_or(0))).collect();
        assert_eq!(shown, [("check", 3), ("a", 5)]);
    }
}

pub(super) async fn api_chat_sessions(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    Query(query): Query<SessionsQuery>,
) -> Response {
    let viewer = private_data_viewer(&state, &headers).await;
    let filter_norm = normalize_session_filter(query.filter.as_deref());
    let q_norm = sanitize_short_label(query.q.as_deref(), "").to_ascii_lowercase();

    if state.db.is_configured() {
        let mut db_payload = fetch_chat_sessions_filtered(&state.db, &viewer, filter_norm, &q_norm).await;
        if db_payload.get("measurement_status").and_then(Value::as_str) == Some("measured") {
            let mut stored_vals = list_stored_session_values(&store, filter_norm, &q_norm, &viewer).await;
            if filter_norm != "incidents" && filter_norm != "unread" && filter_norm != "starred" {
                let mut persisted = list_persisted_chat_sessions(&state.db, &viewer, &q_norm).await;
                persisted.iter_mut().for_each(redact_session_summary_title);
                stored_vals = newest_of_each_session(stored_vals, persisted);
            }
            if let Some(obj) = db_payload.as_object_mut() {
                if !stored_vals.is_empty() {
                    let updated_len =
                        obj.get_mut("sessions")
                            .and_then(Value::as_array_mut)
                            .map(|arr| {
                                stored_vals.append(arr);
                                *arr = stored_vals;
                                arr.len()
                            });
                    if let Some(n) = updated_len {
                        obj.insert("count".to_string(), json!(n));
                    }
                }
            }
            return secure_json_response(StatusCode::OK, db_payload);
        }
    }

    let stored_vals = list_stored_session_values(&store, filter_norm, &q_norm, &viewer).await;
    let mut envelope = state.upstream.not_measured_envelope(
        "chat",
        "postgres-direct",
        "the Console could not read the stored conversations",
    );
    if let Some(obj) = envelope.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_boundary".to_string(), json!(true));
        obj.insert("unmeasured_never_zero".to_string(), json!(true));
        obj.insert("filter".to_string(), json!(filter_norm));
        obj.insert("query".to_string(), json!(q_norm));
        obj.insert("count".to_string(), json!(stored_vals.len()));
        obj.insert("sessions".to_string(), json!(stored_vals));
        obj.insert("reference_sessions".to_string(), json!([]));
    }
    secure_json_response(StatusCode::OK, envelope)
}

fn without_owner(mut session: Value) -> Value {
    if let Some(obj) = session.as_object_mut() {
        obj.remove("owner");
    }
    session
}

/// One conversation as the viewer may see it, from the memory or from the database.
pub(super) async fn session_for(state: &AppState, store: &SharedChatStore, viewer: &PrivateDataViewer, clean_id: &str) -> Option<Value> {
    drop_stale_session(store, &state.db, clean_id).await;
    {
        let guard = store.read().await;
        if let Some(sess) = guard.sessions.iter().find(|s| s.id == clean_id && viewer.may_access(&s.owner)) {
            let mut session = without_owner(serialize_stored_session(sess));
            drop(guard);
            mark_turns_without_model_answer(&mut session);
            add_votes(&state.db, viewer, &mut session).await;
            return Some(session);
        }
    }
    if !state.db.is_configured() {
        return None;
    }
    if let Some(mut persisted) = load_persisted_chat_session(&state.db, clean_id)
        .await
        .filter(|v| viewer.may_access(persisted_session_owner(v)))
        .map(without_owner)
    {
        redact_db_session_turns(&mut persisted);
        mark_turns_without_model_answer(&mut persisted);
        add_votes(&state.db, viewer, &mut persisted).await;
        return Some(persisted);
    }
    let mut session = fetch_chat_session_turns_from_db(&state.db, viewer, clean_id).await?;
    redact_db_session_turns(&mut session);
    Some(session)
}

pub(super) async fn api_chat_session_turns(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Response {
    let viewer = private_data_viewer(&state, &headers).await;
    let clean_id = sanitize_session_id(Some(&session_id), "");
    if clean_id.is_empty() {
        return secure_json_response(
            StatusCode::OK,
            json!({
                "found": false,
                "session_id": "",
                "turns": []
            }),
        );
    }
    if let Some(session) = session_for(&state, &store, &viewer, &clean_id).await {
        return secure_json_response(StatusCode::OK, session);
    }
    secure_json_response(
        StatusCode::OK,
        json!({
            "found": false,
            "session_id": clean_id,
            "turns": []
        }),
    )
}

pub(super) async fn api_chat_session_delete(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "deleted": false, "error": code }),
        );
    }
    let Some(_write_lease) = try_acquire_chat_write_lease() else {
        return secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "deleted": false, "error": "session_delete_concurrency_limit" }),
        );
    };
    let clean_id = sanitize_session_id(Some(&session_id), "");
    if clean_id.is_empty() {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "deleted": false,
                "session_id": "",
                "error": "invalid_session_id"
            }),
        );
    }
    let viewer = private_data_viewer(&state, &headers).await;
    let mut guard = store.write().await;
    let before = guard.sessions.len();
    guard
        .sessions
        .retain(|s| s.id != clean_id || !viewer.may_access(&s.owner));
    let mut deleted = guard.sessions.len() < before;
    drop(guard);
    if state.db.is_configured() {
        if load_persisted_chat_session(&state.db, &clean_id)
            .await
            .is_some_and(|v| viewer.may_access(persisted_session_owner(&v)))
        {
            delete_persisted_chat_session(&state.db, &clean_id).await;
            if let Some(focus) = crate::repos::chat::SharedFocus::of(&state.db, viewer.owner_id(), &clean_id) {
                if let Err(reason) = focus.clear().await {
                    eprintln!("[fdai-console] the item of a deleted conversation stays until it expires: {reason}");
                }
            }
            deleted = true;
        }
    }
    secure_json_response(
        StatusCode::OK,
        json!({
            "deleted": deleted,
            "session_id": clean_id
        }),
    )
}

pub(super) async fn api_chat_session_rename(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    body: Body,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "renamed": false, "error": code }),
        );
    }
    let Some(_write_lease) = try_acquire_chat_write_lease() else {
        return secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "renamed": false, "error": "session_rename_concurrency_limit" }),
        );
    };
    let clean_id = sanitize_session_id(Some(&session_id), "");
    if clean_id.is_empty() {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": {
                    "status": 400,
                    "code": "invalid_session_id",
                    "message": "invalid session identifier"
                }
            }),
        );
    }
    let raw_bytes = match to_bytes(body, MAX_CHAT_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            return secure_json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({
                    "error": {
                        "status": 413,
                        "code": "chat_payload_too_large",
                        "message": "rename payload exceeds 64 KiB limit"
                    }
                }),
            );
        }
    };
    let parsed: Value = match serde_json::from_slice(&raw_bytes) {
        Ok(v) => v,
        Err(_) => {
            return secure_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": {
                        "status": 400,
                        "code": "invalid_chat_payload",
                        "message": "invalid rename JSON payload"
                    }
                }),
            );
        }
    };
    let next_title =
        sanitize_prompt_contract_markers(&redact_sensitive_text(&strip_control_chars(
            parsed.get("title").and_then(Value::as_str).unwrap_or(""),
            80,
        )));
    if next_title.is_empty() {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": {
                    "status": 400,
                    "code": "empty_session_title",
                    "message": "session title must not be empty"
                }
            }),
        );
    }
    let viewer = private_data_viewer(&state, &headers).await;
    let mut guard = store.write().await;
    let mut renamed = false;
    if let Some(sess) = guard
        .sessions
        .iter_mut()
        .find(|s| s.id == clean_id && viewer.may_access(&s.owner))
    {
        sess.title = next_title.clone();
        let now_iso = now_utc_iso();
        sess.updated_at_iso = now_iso.clone();
        sess.updated_at_kst = format_iso_utc_to_kst(&now_iso);
        renamed = true;
    }
    let persisted_snap = {
        guard
            .sessions
            .iter()
            .find(|s| s.id == clean_id && viewer.may_access(&s.owner))
            .map(serialize_stored_session)
    };
    drop(guard);
    if state.db.is_configured() {
        if let Some(snap) = persisted_snap {
            upsert_persisted_chat_session(&state.db, &clean_id, &snap).await;
        } else if let Some(mut persisted) = load_persisted_chat_session(&state.db, &clean_id)
            .await
            .filter(|v| viewer.may_access(persisted_session_owner(v)))
        {
            if let Some(obj) = persisted.as_object_mut() {
                let now_iso = now_utc_iso();
                obj.insert(String::from("title"), Value::String(next_title.clone()));
                obj.insert(String::from("updated_at"), Value::String(now_iso.clone()));
                obj.insert(
                    String::from("updated_at_kst"),
                    Value::String(format_iso_utc_to_kst(&now_iso)),
                );
            }
            upsert_persisted_chat_session(&state.db, &clean_id, &persisted).await;
            renamed = true;
        }
    }
    secure_json_response(
        StatusCode::OK,
        json!({
            "renamed": renamed,
            "session_id": clean_id,
            "title": next_title
        }),
    )
}

pub(super) async fn api_chat_context(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ContextQuery>,
) -> Response {
    let auth = extract_safe_auth_headers(&headers);
    let panel = sanitize_short_label(query.panel.as_deref(), "command-deck-chat");
    let explicit_node = query
        .node
        .as_deref()
        .map(|s| sanitize_prompt_contract_markers(&strip_control_chars(s, 96)))
        .filter(|s| !s.is_empty());
    let node = explicit_node
        .clone()
        .unwrap_or_else(|| "active-scope".to_string());

    let sources_up = state
        .upstream
        .get_json("/system/data-sources", auth.authorization.as_deref())
        .await;
    let health_up = state
        .upstream
        .get_json("/chat/health", auth.authorization.as_deref())
        .await;

    if sources_up.reachable && sources_up.status == 200 {
        if let Some(payload) = sources_up.payload {
            let mut out = json!({
                "source": "operator-service",
                "domain": "chat",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "read_only_boundary": true,
                "unmeasured_never_zero": true,
                "panel": panel,
                "selected_node": node,
                "chat_health": health_up.payload,
                "safeguards": SEVEN_SAFEGUARDS,
                "pantheon": PANTHEON_AGENTS,
                "observed_at": now_utc_iso(),
                "data": payload
            });
            let mut merged_from_db = false;
            if state.db.is_configured() {
                let mut db_payload =
                    fetch_chat_context_for_node(&state.db, explicit_node.as_deref()).await;
                chat_scope::put_counts(&state.db, &node, &mut db_payload).await;
                if db_payload.get("measurement_status").and_then(Value::as_str) == Some("measured")
                {
                    merged_from_db = true;
                    if let Some(obj) = out.as_object_mut() {
                        for key in [
                            "summary",
                            "counts",
                            "latest_audit_seq",
                            "latest_audit_hash_prefix",
                            "latest_audit_at",
                            "latest_audit_at_kst",
                            "observed_at",
                            "subscriptions",
                            "top_rules",
                            "top_rule_entries",
                            "sources",
                            "grounded_resources",
                            "links",
                            "lineage_preview",
                            "incidents",
                            "recent_audits",
                        ] {
                            if let Some(v) = db_payload.get(key) {
                                obj.insert(key.to_string(), v.clone());
                            }
                        }
                    }
                }
            }
            if !merged_from_db {
                if let Some(obj) = out.as_object_mut() {
                    let up_sources = obj
                        .get("data")
                        .and_then(|d| d.get("sources").or_else(|| d.get("items")))
                        .and_then(Value::as_array)
                        .cloned();
                    obj.insert(
                        "sources".to_string(),
                        json!(up_sources.unwrap_or_else(offline_source_readiness)),
                    );
                }
            }
            return secure_json_response(StatusCode::OK, out);
        }
    }

    if state.db.is_configured() {
        let mut db_payload = fetch_chat_context_for_node(&state.db, explicit_node.as_deref()).await;
        chat_scope::put_counts(&state.db, &node, &mut db_payload).await;
        if db_payload.get("measurement_status").and_then(Value::as_str) == Some("measured") {
            let resolved_node = explicit_node.unwrap_or_else(|| {
                db_payload
                    .get("grounded_resources")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(|r| {
                        r.get("short_name")
                            .and_then(Value::as_str)
                            .or_else(|| r.get("name").and_then(Value::as_str))
                    })
                    .map(String::from)
                    .unwrap_or_else(|| "active-scope".to_string())
            });
            if let Some(obj) = db_payload.as_object_mut() {
                obj.insert("read_only_boundary".to_string(), json!(true));
                obj.insert("unmeasured_never_zero".to_string(), json!(true));
                obj.insert("panel".to_string(), json!(panel));
                obj.insert("selected_node".to_string(), json!(resolved_node));
                obj.insert("upstream_status".to_string(), json!(sources_up.status));
                obj.insert(
                    "upstream_reachable".to_string(),
                    json!(sources_up.reachable),
                );
                obj.insert("safeguards".to_string(), json!(SEVEN_SAFEGUARDS));
                obj.insert("pantheon".to_string(), json!(PANTHEON_AGENTS));
            }
            return secure_json_response(StatusCode::OK, db_payload);
        }
    }

    let mut envelope = state.upstream.not_measured_envelope(
        "chat",
        "/system/data-sources",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = envelope.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_boundary".to_string(), json!(true));
        obj.insert("unmeasured_never_zero".to_string(), json!(true));
        obj.insert("panel".to_string(), json!(panel));
        obj.insert("selected_node".to_string(), json!(node));
        obj.insert("upstream_status".to_string(), json!(sources_up.status));
        obj.insert("safeguards".to_string(), json!(SEVEN_SAFEGUARDS));
        obj.insert("pantheon".to_string(), json!(PANTHEON_AGENTS));
        obj.insert("sources".to_string(), json!(offline_source_readiness()));
    }
    secure_json_response(StatusCode::OK, envelope)
}
