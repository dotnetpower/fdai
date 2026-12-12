//! SRP submodule `part2_agents_stream` split from `agents`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_agents_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Ok(sse_permit) = agents_sse_limiter().try_acquire_owned() else {
        let mut resp = json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "domain": "agents",
                "error": "agents_sse_capacity_reached",
                "max_connections": MAX_AGENTS_SSE_CONNECTIONS,
                "reason": "agents SSE concurrent connection cap reached"
            }),
        );
        resp.headers_mut().insert(
            header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("5"),
        );
        return resp;
    };
    let lease = SseLeaseDropGuard::acquire(state.active_sse.clone());
    ensure_observer_relay_started(&state.operator_url);
    let observer_rx = observer_relay_sender().subscribe();
    let auth = extract_auth(&headers).map(str::to_string);
    let (source, measured, upstream_status, db_latency_ms, active_payload) =
        resolve_stream_probe(&state, auth.as_deref()).await;
    let initial_total = stream_audit_total(&active_payload);
    let now_secs = unix_epoch_secs();
    let initial_payload = json!({
        "event": "agents-snapshot",
        "tick": 0,
        "domain": "agents",
        "source": source,
        "measurement_state": if measured { "measured" } else { "not-measured" },
        "measurement_status": if measured { "measured" } else { "not-measured" },
        "read_only_surface": true,
        "grants_execution_authority": false,
        "observed_at": utc_iso_from_unix_secs(now_secs),
        "observed_at_unix": now_secs,
        "observed_epoch_ms": unix_epoch_ms(),
        "db_latency_ms": db_latency_ms,
        "delta_audit": 0,
        "poll_interval_secs": SSE_POLL_BASE_SECS,
        "pantheon_count": PANTHEON_CATALOG.len(),
        "max_heartbeats": MAX_SSE_HEARTBEATS,
        "upstream_reachable": source.starts_with("operator-service"),
        "upstream_status": upstream_status,
        "active_agents": active_payload
    });
    let initial_event = Event::default()
        .event("agents-snapshot")
        .data(initial_payload.to_string());

    let initial_misses: u32 = if measured { 0 } else { 1 };
    let first_wait = if initial_misses >= 2 {
        SSE_POLL_BACKOFF_SECS
    } else {
        SSE_POLL_BASE_SECS
    };
    let next_hb = tokio::time::Instant::now() + Duration::from_secs(first_wait);
    let heartbeat = stream::unfold(
        (
            state,
            auth,
            1_u64,
            initial_misses,
            initial_total,
            next_hb,
            observer_rx,
            lease,
            sse_permit,
        ),
        |(st, auth_hdr, seq, misses, prev_total, next_hb_at, mut obs_rx, guard, permit)| async move {
            if seq > MAX_SSE_HEARTBEATS {
                drop(permit);
                drop(guard);
                return None;
            }
            loop {
                tokio::select! {
                    recv = obs_rx.recv() => {
                        match recv {
                            Ok(obs_ev) => {
                                let ev_kind = obs_ev
                                    .get("event_kind")
                                    .and_then(Value::as_str)
                                    .unwrap_or("pulse");
                                if ev_kind == "snapshot" {
                                    continue;
                                }
                                let relay_body = json!({
                                    "event": "agents-observer-pulse",
                                    "domain": "agents",
                                    "source": "core-observer-broadcast",
                                    "measurement_state": "measured",
                                    "measurement_status": "measured",
                                    "observed_at": utc_iso_from_unix_secs(unix_epoch_secs()),
                                    "observed_epoch_ms": unix_epoch_ms(),
                                    "observer_event": obs_ev
                                });
                                let ev = Event::default()
                                    .event("agents-observer-pulse")
                                    .data(relay_body.to_string());
                                return Some((
                                    Ok::<Event, Infallible>(ev),
                                    (st, auth_hdr, seq, misses, prev_total, next_hb_at, obs_rx, guard, permit),
                                ));
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(broadcast::error::RecvError::Closed) => {
                                tokio::time::sleep_until(next_hb_at).await;
                                break;
                            }
                        }
                    }
                    () = tokio::time::sleep_until(next_hb_at) => {
                        break;
                    }
                }
            }
            let tick_secs = unix_epoch_secs();
            if seq == MAX_SSE_HEARTBEATS {
                let end_body = json!({
                    "event": "agents-stream-end",
                    "seq": seq,
                    "tick": seq,
                    "domain": "agents",
                    "reason": "max_heartbeats_reached",
                    "observed_at": utc_iso_from_unix_secs(tick_secs),
                    "observed_at_unix": tick_secs
                });
                let ev = Event::default()
                    .event("agents-stream-end")
                    .data(end_body.to_string());
                return Some((
                    Ok::<Event, Infallible>(ev),
                    (
                        st,
                        auth_hdr,
                        seq.saturating_add(1),
                        misses,
                        prev_total,
                        tokio::time::Instant::now() + Duration::from_secs(SSE_POLL_BASE_SECS),
                        obs_rx,
                        guard,
                        permit,
                    ),
                ));
            }
            let (probe_src, ok, probe_status, probe_latency_ms, probe_payload) =
                resolve_stream_probe(&st, auth_hdr.as_deref()).await;
            let next_misses = if ok { 0 } else { misses.saturating_add(1) };
            let next_total = if ok {
                stream_audit_total(&probe_payload)
            } else {
                prev_total
            };
            let delta_audit = if ok && next_total > prev_total {
                next_total.saturating_sub(prev_total)
            } else {
                0
            };
            let next_wait = if next_misses >= 2 {
                SSE_POLL_BACKOFF_SECS
            } else {
                SSE_POLL_BASE_SECS
            };
            let body = json!({
                "event": "agents-heartbeat",
                "seq": seq,
                "tick": seq,
                "domain": "agents",
                "source": probe_src,
                "measurement_state": if ok { "measured" } else { "not-measured" },
                "measurement_status": if ok { "measured" } else { "not-measured" },
                "read_only_surface": true,
                "grants_execution_authority": false,
                "observed_at": utc_iso_from_unix_secs(tick_secs),
                "observed_at_unix": tick_secs,
                "observed_epoch_ms": unix_epoch_ms(),
                "db_latency_ms": probe_latency_ms,
                "delta_audit": delta_audit,
                "poll_interval_secs": SSE_POLL_BASE_SECS,
                "pantheon_count": PANTHEON_CATALOG.len(),
                "upstream_reachable": probe_src.starts_with("operator-service"),
                "upstream_status": probe_status,
                "active_agents": probe_payload
            });
            let ev = Event::default()
                .event("agents-heartbeat")
                .data(body.to_string());
            Some((
                Ok::<Event, Infallible>(ev),
                (
                    st,
                    auth_hdr,
                    seq.saturating_add(1),
                    next_misses,
                    next_total,
                    tokio::time::Instant::now() + Duration::from_secs(next_wait),
                    obs_rx,
                    guard,
                    permit,
                ),
            ))
        },
    );

    let combined =
        stream::once(async move { Ok::<Event, Infallible>(initial_event) }).chain(heartbeat);

    let sse = Sse::new(combined).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(SSE_POLL_BASE_SECS))
            .text("keep-alive"),
    );
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (X_ACCEL_BUFFERING, "no"),
        ],
        sse,
    )
        .into_response()
}

pub(super) async fn api_agents_skills(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/skills", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            let needs_skills_db = match payload.as_object() {
                None => true,
                Some(obj) => {
                    !has_non_empty_array(obj, &["workflows", "action_types", "skills", "items"])
                }
            };
            if state.db.is_configured() && needs_skills_db {
                let db_val = repos::agents::fetch_skills(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "skills",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_boundary": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "authority_escalation": "not_applicable",
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let db_val = repos::agents::fetch_skills(&state.db).await;
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "skills",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_boundary": true,
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "authority_escalation": "not_applicable",
                    "observed_at_unix": unix_epoch_secs(),
                    "data": db_val
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "agents",
        "/skills",
        "skills catalog projection unavailable (not-measured; never fabricated as 0)",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("skills"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("read_only_boundary".to_string(), json!(true));
        obj.insert("authority_escalation".to_string(), json!("not_applicable"));
        obj.insert("skills".to_string(), Value::Null);
    }
    json_no_store(StatusCode::OK, env)
}

pub(super) async fn api_agents_capabilities(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/capabilities", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut source = "operator-service";
            let needs_caps_db = match payload.as_object() {
                None => true,
                Some(obj) => !has_non_empty_array(obj, &["capabilities", "items"]),
            };
            if state.db.is_configured() && needs_caps_db {
                let db_val = repos::agents::fetch_capabilities(&state.db).await;
                if merge_agents_db_enrichment(&mut payload, &db_val) {
                    source = "operator-service+postgres";
                }
            }
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": source,
                    "domain": "agents",
                    "panel": "capabilities",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "five_state_axes": CAPABILITY_FIVE_STATES,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        static CAPABILITIES_DB_CACHE: std::sync::OnceLock<
            crate::perf_http::SingleflightTtlCache<u64, Value>,
        > = std::sync::OnceLock::new();
        let cache = CAPABILITIES_DB_CACHE.get_or_init(|| {
            crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(15), 8)
        });
        let scope = state.db.cache_scope_key();
        let db = state.db.clone();
        let db_val = match cache
            .get_or_try_load(scope, false, || async move {
                let v = repos::agents::fetch_capabilities(&db).await;
                if is_db_measured(&v) {
                    Ok(v)
                } else {
                    Err(v)
                }
            })
            .await
        {
            Ok(v) | Err(v) => v,
        };
        if is_db_measured(&db_val) {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "capabilities",
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "five_state_axes": CAPABILITY_FIVE_STATES,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": db_val
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "agents",
        "/capabilities",
        "capabilities catalog projection unavailable (not-measured; never fabricated as 0)",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("panel".to_string(), json!("capabilities"));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("read_only_surface".to_string(), json!(true));
        obj.insert("observed_at_unix".to_string(), json!(unix_epoch_secs()));
        obj.insert("upstream_status".to_string(), json!(up.status));
        obj.insert("five_state_axes".to_string(), json!(CAPABILITY_FIVE_STATES));
        obj.insert("grants_execution_authority".to_string(), json!(false));
        obj.insert("capabilities".to_string(), Value::Null);
    }
    json_no_store(StatusCode::OK, env)
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct DeliberationsListQuery {
    pub(super) category: Option<String>,
    pub(super) cadence: Option<String>,
    pub(super) limit: Option<u16>,
}

pub(super) fn resolve_core_base_url(operator_url: &str) -> Option<String> {
    if let Ok(raw) = std::env::var("FDAI_CORE_URL") {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Some(trimmed.to_string());
        }
    }
    #[cfg(not(test))]
    if crate::upstream::is_loopback_base_url(operator_url) {
        return Some(String::from("http://127.0.0.1:8014"));
    }
    #[cfg(test)]
    let _ = operator_url;
    None
}

pub(super) const MAX_CORE_DELIB_RESP_BYTES: usize = 2 * 1024 * 1024;
pub(super) const MAX_DELIB_REQ_JSON_BYTES: usize = 16 * 1024;

pub(super) static CORE_DELIB_HTTP_CLIENT: OnceLock<HyperClient<HttpConnector, Full<Bytes>>> =
    OnceLock::new();
pub(super) static CORE_DELIB_COOLDOWN_UNTIL_SECS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub(super) fn core_delib_http_client() -> &'static HyperClient<HttpConnector, Full<Bytes>> {
    CORE_DELIB_HTTP_CLIENT.get_or_init(|| {
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(Duration::from_millis(150)));
        connector.set_nodelay(true);
        HyperClient::builder(TokioExecutor::new())
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Duration::from_secs(60))
            .build(connector)
    })
}

pub(super) fn is_loopback_origin(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.starts_with("http://127.0.0.1")
        || low.starts_with("http://localhost")
        || low.starts_with("http://[::1]")
        || low.starts_with("https://127.0.0.1")
        || low.starts_with("https://localhost")
}

pub(super) fn require_deliberation_write_guard(
    headers: &HeaderMap,
    operator_url: &str,
) -> Result<(), Response> {
    if let Some(auth_val) = headers.get(header::AUTHORIZATION) {
        let Ok(auth_str) = auth_val.to_str() else {
            return Err(json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_authorization_header" }),
            ));
        };
        if auth_str.len() > MAX_AUTH_HEADER_LEN || auth_str.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_authorization_header" }),
            ));
        }
    }
    if let Some(origin_val) = headers.get(header::ORIGIN) {
        let Ok(origin_str) = origin_val.to_str() else {
            return Err(json_no_store(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "cross_origin_deliberation_write_denied" }),
            ));
        };
        if origin_str.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(json_no_store(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_origin_header" }),
            ));
        }
        let has_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| {
                s.trim_start().len() > 7 && s.trim_start()[..7].eq_ignore_ascii_case("bearer ")
            });
        if !is_loopback_origin(origin_str) && !has_bearer {
            return Err(json_no_store(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "cross_origin_deliberation_write_denied" }),
            ));
        }
    }
    if !crate::upstream::is_loopback_base_url(operator_url) {
        let has_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| {
                s.trim_start().len() > 7 && s.trim_start()[..7].eq_ignore_ascii_case("bearer ")
            });
        if !has_bearer {
            return Err(json_no_store(
                StatusCode::UNAUTHORIZED,
                json!({ "ok": false, "error": "deliberation_write_requires_authorization" }),
            ));
        }
    }
    Ok(())
}

pub(super) async fn core_json_request(
    operator_url: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    timeout_secs: u64,
) -> Option<(u16, Value)> {
    let is_loopback = crate::upstream::is_loopback_base_url(operator_url);
    if is_loopback && unix_epoch_secs() < CORE_DELIB_COOLDOWN_UNTIL_SECS.load(Ordering::Relaxed) {
        return None;
    }
    let base = resolve_core_base_url(operator_url)?;
    let url = format!("{base}{path}");
    let client = core_delib_http_client();
    let bytes = match body {
        Some(v) => Bytes::from(serde_json::to_vec(&v).unwrap_or_default()),
        None => Bytes::new(),
    };
    let mut builder = HyperRequest::builder()
        .method(method)
        .uri(&url)
        .header(header::ACCEPT, "application/json");
    if !bytes.is_empty() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let req = builder.body(Full::new(bytes)).ok()?;
    let resp =
        match tokio::time::timeout(Duration::from_secs(timeout_secs), client.request(req)).await {
            Ok(Ok(r)) => {
                if is_loopback {
                    CORE_DELIB_COOLDOWN_UNTIL_SECS.store(0, Ordering::Relaxed);
                }
                r
            }
            _ => {
                if is_loopback {
                    CORE_DELIB_COOLDOWN_UNTIL_SECS
                        .store(unix_epoch_secs().saturating_add(15), Ordering::Relaxed);
                }
                return None;
            }
        };
    let status = resp.status().as_u16();
    let collected = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        resp.into_body().collect(),
    )
    .await
    .ok()?
    .ok()?;
    let raw_bytes = collected.to_bytes();
    if raw_bytes.len() > MAX_CORE_DELIB_RESP_BYTES {
        return Some((
            StatusCode::BAD_GATEWAY.as_u16(),
            json!({ "ok": false, "error": "upstream_deliberation_response_too_large" }),
        ));
    }
    let parsed = serde_json::from_slice::<Value>(&raw_bytes).unwrap_or(Value::Null);
    Some((status, parsed))
}

pub(super) fn normalize_deliberation_artifact_routes(val: &mut Value) {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(route)) = map.get_mut("target_route") {
                if route == "/governance/approvals" {
                    *route = String::from("/operations/hil-queue");
                } else if route.starts_with("/governance/approvals?") {
                    *route = route.replacen("/governance/approvals", "/operations/hil-queue", 1);
                } else if route == "/agents/deliberations"
                    || route.starts_with("/agents/deliberations?")
                {
                    *route = String::from("/agents/agent-activity?view=deliberations");
                }
            }
            for v in map.values_mut() {
                normalize_deliberation_artifact_routes(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize_deliberation_artifact_routes(item);
            }
        }
        _ => {}
    }
}

pub(super) async fn api_agents_deliberations(
    State(state): State<AppState>,
    Query(q): Query<DeliberationsListQuery>,
) -> Response {
    let lim = q.limit.unwrap_or(24).clamp(1, 100);
    let cat_clean = q
        .category
        .as_deref()
        .map(sanitize_query_token)
        .filter(|s| !s.is_empty());
    let cad_clean = q
        .cadence
        .as_deref()
        .map(sanitize_query_token)
        .filter(|s| !s.is_empty());
    let mut path = format!("/internal/deliberations?limit={lim}");
    if let Some(cat) = cat_clean.as_deref() {
        path.push_str("&category=");
        path.push_str(cat);
    }
    if let Some(cad) = cad_clean.as_deref() {
        path.push_str("&cadence=");
        path.push_str(cad);
    }
    if let Some((status, mut payload)) =
        core_json_request(&state.operator_url, "GET", &path, None, 4).await
    {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "core-control-plane",
                    "domain": "agents",
                    "panel": "agent-activity",
                    "measurement_status": payload.get("measurement_status").and_then(Value::as_str).unwrap_or("measured"),
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }
    if state.db.is_configured() {
        if let Some(mut payload) = repos::agents::fetch_deliberations_list(
            &state.db,
            lim,
            cat_clean.as_deref(),
            cad_clean.as_deref(),
        )
        .await
        {
            normalize_deliberation_artifact_routes(&mut payload);
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "agents",
                    "panel": "agent-activity",
                    "measurement_status": "measured",
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "observed_at_unix": unix_epoch_secs(),
                    "data": payload
                }),
            );
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "domain": "agents",
            "panel": "agent-activity",
            "measurement_status": "not-measured",
            "reason": "core_deliberation_unavailable",
            "read_only_surface": true,
            "grants_execution_authority": false,
            "observed_at_unix": unix_epoch_secs(),
            "data": Value::Null
        }),
    )
}

pub(super) async fn api_agents_deliberation_one(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_deliberation_id" }),
        );
    }
    let path = format!("/internal/deliberations/{trimmed}");
    if let Some((status, mut payload)) =
        core_json_request(&state.operator_url, "GET", &path, None, 4).await
    {
        if status < 500 {
            if status == 200 {
                normalize_deliberation_artifact_routes(&mut payload);
            }
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            return json_no_store(
                code,
                json!({
                    "source": "core-control-plane",
                    "domain": "agents",
                    "panel": "agent-activity",
                    "measurement_status": if status == 200 { "measured" } else { "not-measured" },
                    "read_only_surface": true,
                    "grants_execution_authority": false,
                    "data": payload
                }),
            );
        }
    }
    if state.db.is_configured() {
        match repos::agents::fetch_deliberation_one(&state.db, trimmed).await {
            Ok(Some(mut payload)) => {
                normalize_deliberation_artifact_routes(&mut payload);
                return json_no_store(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "agents",
                        "panel": "agent-activity",
                        "measurement_status": "measured",
                        "read_only_surface": true,
                        "grants_execution_authority": false,
                        "data": payload
                    }),
                );
            }
            Ok(None) => {
                return json_no_store(
                    StatusCode::NOT_FOUND,
                    json!({
                        "source": "postgres-direct",
                        "domain": "agents",
                        "panel": "agent-activity",
                        "measurement_status": "measured",
                        "error": "deliberation_not_found",
                        "data": Value::Null
                    }),
                );
            }
            Err(_) => {}
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "measurement_status": "not-measured",
            "reason": "core_deliberation_unavailable",
            "data": Value::Null
        }),
    )
}

pub(super) async fn api_agents_deliberation_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_deliberation_id" }),
        );
    }
    if body.len() > 16_384 {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "payload_too_large" }),
        );
    }
    let payload_val: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid_json" }));
        }
    };
    let path = format!("/internal/deliberations/{trimmed}/feedback");
    if let Some((status, payload)) = core_json_request(
        &state.operator_url,
        "POST",
        &path,
        Some(payload_val.clone()),
        15,
    )
    .await
    {
        if status < 500 {
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            return json_no_store(
                code,
                json!({
                    "source": "core-control-plane",
                    "measurement_status": if status == 200 { "measured" } else { "not-measured" },
                    "data": payload
                }),
            );
        }
    }
    if state.db.is_configured() {
        match repos::agents::save_deliberation_feedback(&state.db, trimmed, &payload_val).await {
            Ok(data) => {
                return json_no_store(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "measurement_status": "measured",
                        "data": data
                    }),
                );
            }
            Err(err) if err == "deliberation_not_found" => {
                return json_no_store(StatusCode::NOT_FOUND, json!({ "error": err }));
            }
            Err(err)
                if err == "invalid_feedback_decision" || err == "artifact_index_out_of_bounds" =>
            {
                return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": err }));
            }
            Err(_) => {}
        }
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "error": "core_deliberation_unavailable" }),
    )
}

pub(super) const MAX_DELIB_SSE_PROXY_LEASES: usize = 16;
pub(super) static DELIB_SSE_ACTIVE_LEASES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

pub(super) struct DelibSseProxyLease;

impl DelibSseProxyLease {
    pub(super) fn try_acquire() -> Option<Self> {
        let mut cur = DELIB_SSE_ACTIVE_LEASES.load(std::sync::atomic::Ordering::Acquire);
        loop {
            if cur >= MAX_DELIB_SSE_PROXY_LEASES {
                return None;
            }
            match DELIB_SSE_ACTIVE_LEASES.compare_exchange_weak(
                cur,
                cur + 1,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for DelibSseProxyLease {
    fn drop(&mut self) {
        let _ = DELIB_SSE_ACTIVE_LEASES.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

pub(super) struct LeaseGuardedBody<B> {
    pub(super) inner: B,
    pub(super) _lease: DelibSseProxyLease,
}

impl<B> hyper::body::Body for LeaseGuardedBody<B>
where
    B: hyper::body::Body + Unpin,
{
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>> {
        std::pin::Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }
}

fn postgres_direct_delib_sse_response(lease: DelibSseProxyLease) -> Response {
    let initial_event = Event::default()
        .event("status")
        .data(r#"{"mode":"postgres-direct","connected":true}"#);
    let keepalive_stream = stream::unfold((lease, 0_u64), |(lease, tick)| async move {
        if tick >= MAX_SSE_HEARTBEATS {
            drop(lease);
            return None;
        }
        tokio::time::sleep(Duration::from_secs(SSE_POLL_BASE_SECS)).await;
        let ev = Event::default().comment("keep-alive");
        Some((Ok::<Event, Infallible>(ev), (lease, tick + 1)))
    });
    let combined =
        stream::once(async move { Ok::<Event, Infallible>(initial_event) }).chain(keepalive_stream);
    let sse = Sse::new(combined).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(SSE_POLL_BASE_SECS))
            .text("keep-alive"),
    );
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (X_ACCEL_BUFFERING, "no"),
        ],
        sse,
    )
        .into_response()
}

pub(super) async fn api_agents_deliberation_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let is_loopback = crate::upstream::is_loopback_base_url(&state.operator_url);
    if !is_loopback {
        let has_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| {
                s.trim_start().len() > 7 && s.trim_start()[..7].eq_ignore_ascii_case("bearer ")
            });
        if !has_bearer {
            return json_no_store(
                StatusCode::UNAUTHORIZED,
                json!({ "error": "deliberation_stream_requires_authorization" }),
            );
        }
    }
    let Some(lease) = DelibSseProxyLease::try_acquire() else {
        return json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "deliberation_sse_capacity_reached" }),
        );
    };
    if is_loopback && unix_epoch_secs() < CORE_DELIB_COOLDOWN_UNTIL_SECS.load(Ordering::Relaxed) {
        return postgres_direct_delib_sse_response(lease);
    }
    let Some(base) = resolve_core_base_url(&state.operator_url) else {
        return postgres_direct_delib_sse_response(lease);
    };
    let url = format!("{base}/internal/deliberations/stream");
    let client = core_delib_http_client();
    let Ok(req) = HyperRequest::builder()
        .method("GET")
        .uri(&url)
        .header(header::ACCEPT, "text/event-stream")
        .body(Full::new(Bytes::new()))
    else {
        return postgres_direct_delib_sse_response(lease);
    };
    let wait = if is_loopback {
        Duration::from_millis(400)
    } else {
        Duration::from_secs(6)
    };
    match tokio::time::timeout(wait, client.request(req)).await {
        Ok(Ok(upstream)) if upstream.status().is_success() => {
            if is_loopback {
                CORE_DELIB_COOLDOWN_UNTIL_SECS.store(0, Ordering::Relaxed);
            }
            let body = axum::body::Body::new(LeaseGuardedBody {
                inner: upstream.into_body(),
                _lease: lease,
            });
            axum::http::Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-store")
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => {
            if is_loopback {
                CORE_DELIB_COOLDOWN_UNTIL_SECS
                    .store(unix_epoch_secs().saturating_add(15), Ordering::Relaxed);
            }
            postgres_direct_delib_sse_response(lease)
        }
    }
}

pub(super) async fn api_agents_deliberation_intervene(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_deliberation_id" }),
        );
    }
    if body.len() > 16_384 {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "payload_too_large" }),
        );
    }
    let payload_val: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid_json" }));
        }
    };
    let path = format!("/internal/deliberations/{trimmed}/intervene");
    if let Some((status, mut payload)) =
        core_json_request(&state.operator_url, "POST", &path, Some(payload_val), 50).await
    {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
        }
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(
            code,
            json!({
                "source": "core-control-plane",
                "measurement_status": if status == 200 { "measured" } else { "not-measured" },
                "data": payload
            }),
        );
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "error": "core_deliberation_unavailable" }),
    )
}

pub(super) async fn api_agents_deliberation_policy_get(State(state): State<AppState>) -> Response {
    if let Some((200, payload)) = core_json_request(
        &state.operator_url,
        "GET",
        "/internal/deliberations/policy",
        None,
        4,
    )
    .await
    {
        return json_no_store(
            StatusCode::OK,
            json!({
                "source": "core-control-plane",
                "measurement_status": "measured",
                "data": payload
            }),
        );
    }
    if state.db.is_configured() {
        if let Some(payload) = repos::agents::fetch_deliberation_policy(&state.db).await {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "measurement_status": "measured",
                    "data": payload
                }),
            );
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "measurement_status": "not-measured",
            "reason": "core_deliberation_unavailable",
            "data": Value::Null
        }),
    )
}

pub(super) async fn api_agents_deliberation_policy_put(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    if serde_json::to_vec(&body).map_or(true, |v| v.len() > MAX_DELIB_REQ_JSON_BYTES) {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "ok": false, "error": "deliberation_payload_too_large" }),
        );
    }
    if let Some((status, payload)) = core_json_request(
        &state.operator_url,
        "PUT",
        "/internal/deliberations/policy",
        Some(body.clone()),
        10,
    )
    .await
    {
        if status < 500 {
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            return json_no_store(code, payload);
        }
    }
    if state.db.is_configured() {
        match repos::agents::save_deliberation_policy(&state.db, &body).await {
            Ok(payload) => return json_no_store(StatusCode::OK, payload),
            Err(err) if err == "invalid_policy_payload" => {
                return json_no_store(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": err }),
                );
            }
            Err(_) => {}
        }
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "ok": false, "error": "core_deliberation_unavailable" }),
    )
}

pub(super) async fn api_agents_deliberation_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    if serde_json::to_vec(&body).map_or(true, |v| v.len() > MAX_DELIB_REQ_JSON_BYTES) {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "ok": false, "error": "deliberation_payload_too_large" }),
        );
    }
    if let Some((status, mut payload)) = core_json_request(
        &state.operator_url,
        "POST",
        "/internal/deliberations/run",
        Some(body),
        150,
    )
    .await
    {
        if status == 200 {
            normalize_deliberation_artifact_routes(&mut payload);
        }
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return json_no_store(code, payload);
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "ok": false, "error": "core_deliberation_unavailable" }),
    )
}

pub(super) async fn api_agents_deliberation_calibrate(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_deliberation_write_guard(&headers, &state.operator_url) {
        return resp;
    }
    if let Some((status, payload)) = core_json_request(
        &state.operator_url,
        "POST",
        "/internal/deliberations/calibrate",
        Some(json!({})),
        120,
    )
    .await
    {
        if status < 500 {
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            return json_no_store(code, payload);
        }
    }
    if state.db.is_configured() {
        if let Some(calibration) = repos::agents::fetch_deliberation_calibration(&state.db).await {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "source": "postgres-direct",
                    "calibration": calibration
                }),
            );
        }
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "ok": false, "error": "core_deliberation_unavailable" }),
    )
}
