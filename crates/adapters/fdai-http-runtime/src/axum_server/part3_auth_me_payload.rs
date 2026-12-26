//! SRP submodule `part3_auth_me_payload` split from `axum_server`.

#[allow(unused_imports)]
use super::*;


pub(super) fn build_auth_me_payload(id: &VerifiedOperatorIdentity, auth_mode: &str) -> serde_json::Value {
    let roles: Vec<&str> = id.principal.roles.iter().map(|r| r.as_str()).collect();
    serde_json::json!({
        "subject_id": id.principal.subject_id,
        "principal_kind": id.principal.principal_kind,
        "username": id.username,
        "authorized_party": id.authorized_party,
        "roles": roles,
        "auth_mode": auth_mode,
        "authenticated_via_credential": id.authenticated_via_credential
    })
}

pub(super) fn build_single_shot_sse_response(
    leases: Arc<AtomicUsize>,
    events: Vec<Event>,
    entitlement: Option<&str>,
) -> Response {
    if leases.load(Ordering::SeqCst) >= MAX_CONCURRENT_SSE_STREAMS {
        let err = serde_json::json!({"error":{"status":503,"message":"SSE connection limit reached"}});
        return json_api_response(StatusCode::SERVICE_UNAVAILABLE, &err, entitlement, &[], false);
    }
    leases.fetch_add(1, Ordering::SeqCst);
    let guard = SseLeaseGuard { leases };
    let ev_stream = stream::iter(events.into_iter().map(Ok::<Event, Infallible>));
    let held_stream = stream::unfold((ev_stream, Some(guard)), |(mut inner, g)| async move {
        use futures_util::StreamExt as _;
        match inner.next().await {
            Some(item) => Some((item, (inner, g))),
            None => {
                drop(g);
                None
            }
        }
    });
    decorate_sse_headers(
        Sse::new(held_stream)
            .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("keepalive"))
            .into_response(),
        entitlement,
    )
}

pub(super) fn build_channel_sse_response(
    leases: Arc<AtomicUsize>,
    rx: tokio::sync::mpsc::Receiver<Event>,
    entitlement: Option<&str>,
) -> Response {
    if leases.load(Ordering::SeqCst) >= MAX_CONCURRENT_SSE_STREAMS {
        let err = serde_json::json!({"error":{"status":503,"message":"SSE connection limit reached"}});
        return json_api_response(StatusCode::SERVICE_UNAVAILABLE, &err, entitlement, &[], false);
    }
    leases.fetch_add(1, Ordering::SeqCst);
    let guard = SseLeaseGuard { leases };
    let live_stream = stream::unfold((rx, guard), |(mut rx, guard)| async move {
        match rx.recv().await {
            Some(ev) => Some((Ok::<Event, Infallible>(ev), (rx, guard))),
            None => {
                drop(guard);
                None
            }
        }
    });
    decorate_sse_headers(
        Sse::new(live_stream)
            .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("keepalive"))
            .into_response(),
        entitlement,
    )
}

pub(super) fn build_live_broadcast_sse_response(
    leases: Arc<AtomicUsize>,
    initial_events: Vec<Event>,
    emit_source_keepalive: bool,
    rx: tokio::sync::broadcast::Receiver<crate::state_store::LiveStreamEvent>,
    entitlement: Option<&str>,
) -> Response {
    if leases.load(Ordering::SeqCst) >= MAX_CONCURRENT_SSE_STREAMS {
        let err = serde_json::json!({"error":{"status":503,"message":"SSE connection limit reached"}});
        return json_api_response(StatusCode::SERVICE_UNAVAILABLE, &err, entitlement, &[], false);
    }
    leases.fetch_add(1, Ordering::SeqCst);
    let guard = SseLeaseGuard { leases };
    let queue: std::collections::VecDeque<Event> = initial_events.into_iter().collect();
    let live_stream = stream::unfold(
        (queue, emit_source_keepalive, rx, guard),
        |(mut q, keepalive_src, mut rx, guard)| async move {
            if let Some(ev) = q.pop_front() {
                return Some((Ok::<Event, Infallible>(ev), (q, keepalive_src, rx, guard)));
            }
            loop {
                if keepalive_src {
                    tokio::select! {
                        recv = rx.recv() => match recv {
                            Ok(msg) => {
                                let ev = Event::default()
                                    .id(msg.seq.to_string())
                                    .event(msg.event_type)
                                    .data(msg.payload_json);
                                return Some((Ok::<Event, Infallible>(ev), (q, keepalive_src, rx, guard)));
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                        },
                        () = tokio::time::sleep(Duration::from_secs(10)) => {
                            let src = serde_json::json!({
                                "status": "ready",
                                "source": "runtime-observed",
                                "ts": format_utc_rfc3339_now()
                            });
                            let ev = Event::default().event("source").data(src.to_string());
                            return Some((Ok::<Event, Infallible>(ev), (q, keepalive_src, rx, guard)));
                        }
                    }
                } else {
                    match rx.recv().await {
                        Ok(msg) => {
                            let ev = Event::default()
                                .id(msg.seq.to_string())
                                .event(msg.event_type)
                                .data(msg.payload_json);
                            return Some((Ok::<Event, Infallible>(ev), (q, keepalive_src, rx, guard)));
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                    }
                }
            }
        },
    );
    decorate_sse_headers(
        Sse::new(live_stream)
            .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("keepalive"))
            .into_response(),
        entitlement,
    )
}

pub(super) fn decorate_sse_headers(mut resp: Response, entitlement: Option<&str>) -> Response {
    let h = resp.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-transform"),
    );
    h.insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(stamp) = entitlement {
        if let Ok(val) = HeaderValue::from_str(stamp) {
            h.insert(HeaderName::from_static("x-fdai-entitlement"), val);
        }
    }
    resp
}

pub(super) fn serve_runtime_config_js(cfg: &ServerRuntimeConfig, head_only: bool) -> Response {
    let payload = if let Some(ref raw_json) = cfg.console_runtime_config_json {
        format!("globalThis.__FDAI_CONSOLE_CONFIG__ = {raw_json};\n").into_bytes()
    } else if let Some(ref sdir) = cfg.static_dir {
        let p = sdir.join("fdai-config.js");
        if fs::symlink_metadata(&p).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file()) {
            fs::read(&p).unwrap_or_else(|_| b"globalThis.__FDAI_CONSOLE_CONFIG__ = null;\n".to_vec())
        } else {
            b"globalThis.__FDAI_CONSOLE_CONFIG__ = null;\n".to_vec()
        }
    } else {
        b"globalThis.__FDAI_CONSOLE_CONFIG__ = null;\n".to_vec()
    };
    raw_bytes_response(
        StatusCode::OK,
        "application/javascript; charset=utf-8",
        payload,
        "no-store",
        head_only,
    )
}

pub(super) fn try_serve_static_spa(
    static_dir: &Path,
    req_path: &str,
    accept: &str,
    explicit_api: bool,
    head_only: bool,
) -> Option<Response> {
    if explicit_api || req_path.starts_with("/v1/") || req_path.starts_with("/v2/") {
        return None;
    }
    let lower_path = req_path.to_ascii_lowercase();
    if lower_path.contains("%2e")
        || lower_path.contains("%2f")
        || lower_path.contains("%5c")
        || lower_path.contains("%00")
        || req_path.contains('\\')
        || req_path.contains('\0')
    {
        return None;
    }
    let Ok(canon_root) = fs::canonicalize(static_dir) else {
        return None;
    };
    let trimmed = req_path.trim_start_matches('/');
    let rel_target = if trimmed.is_empty() { "index.html" } else { trimmed };
    let mut clean_rel = PathBuf::new();
    for comp in Path::new(rel_target).components() {
        match comp {
            Component::Normal(seg) => clean_rel.push(seg),
            _ => return None,
        }
    }
    let full = canon_root.join(&clean_rel);
    if let Ok(meta) = fs::symlink_metadata(&full) {
        if !meta.file_type().is_symlink()
            && meta.is_file()
            && fs::canonicalize(&full).is_ok_and(|c| c.starts_with(&canon_root))
        {
            if let Ok(bytes) = fs::read(&full) {
                let cache = if trimmed.starts_with("assets/") {
                    "public, max-age=31536000, immutable"
                } else {
                    "no-store"
                };
                return Some(raw_bytes_response(
                    StatusCode::OK,
                    content_type_for_ext(&full),
                    bytes,
                    cache,
                    head_only,
                ));
            }
        }
    }
    let has_file_ext = clean_rel.extension().is_some();
    let wants_html =
        (accept.contains("text/html") && !accept.contains("application/json")) || trimmed.is_empty();
    let is_machine_only = matches!(
        req_path,
        "/healthz"
            | "/readyz"
            | "/metrics"
            | "/routes"
            | "/auth/me"
            | "/local-auth/me"
            | "/live/stream"
            | "/incidents/stream"
            | "/access-grants/stream"
            | "/agents/stream"
            | "/chat/health"
            | "/chat/stream"
            | "/chat/question-form"
            | "/chat/evidence-plan"
            | "/ontology/instances/stream"
            | "/ontology/causal/intervene"
            | "/ontology/causal/counterfactual"
            | "/ontology/causal/simulate-feedback"
            | "/ontology/temporal/infer"
            | "/ontology/temporal/predict-change-risk"
            | "/ontology/twin/simulate"
            | "/ontology/catalog/validate"
            | "/ontology/catalog/sync"
            | "/ontology/telemetry/ingest"
            | "/ontology/storage/compact"
            | "/ontology/storage/tiers"
    );
    if !has_file_ext && !is_machine_only && wants_html {
        let idx = static_dir.join("index.html");
        if fs::symlink_metadata(&idx).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file()) {
            if let Ok(bytes) = fs::read(&idx) {
                return Some(raw_bytes_response(
                    StatusCode::OK,
                    "text/html; charset=utf-8",
                    bytes,
                    "no-store",
                    head_only,
                ));
            }
        }
    }
    None
}

pub(super) fn content_type_for_ext(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub(super) fn header_str(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

pub(super) fn auth_error_response(err: &AuthError) -> Response {
    let status = StatusCode::from_u16(err.status_code()).unwrap_or(StatusCode::UNAUTHORIZED);
    let body = serde_json::json!({"error": {"status": err.status_code(), "message": err.message()}});
    let mut resp = json_api_response(status, &body, None, &[], false);
    if status == StatusCode::UNAUTHORIZED {
        resp.headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    resp
}

pub(super) fn escape_prometheus_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c if c.is_ascii_control() => {}
            c => out.push(c),
        }
    }
    out
}

pub(super) fn json_api_response<T: serde::Serialize>(
    status: StatusCode,
    payload: &T,
    entitlement: Option<&str>,
    extra: &[(&str, &str)],
    head_only: bool,
) -> Response {
    let bytes = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::X_FRAME_OPTIONS, "DENY")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header("content-security-policy", "default-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'self'")
        .header("permissions-policy", "geolocation=(), microphone=(), camera=()")
        .header(header::VARY, "Origin");
    if let Some(stamp) = entitlement {
        builder = builder.header("x-fdai-entitlement", stamp);
    }
    for &(k, v) in extra {
        builder = builder.header(k, v);
    }
    let body = if head_only { Body::empty() } else { Body::from(bytes) };
    builder
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub(super) fn raw_bytes_response(
    status: StatusCode,
    content_type: &'static str,
    bytes: Vec<u8>,
    cache_control: &'static str,
    head_only: bool,
) -> Response {
    let body = if head_only { Body::empty() } else { Body::from(bytes) };
    let csp = if content_type.starts_with("text/html") {
        "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' http://127.0.0.1:8010 http://127.0.0.1:8011 http://127.0.0.1:8012 http://127.0.0.1:8013 http://127.0.0.1:8014 http://localhost:8010 http://localhost:8011 http://localhost:5273 http://127.0.0.1:5273 https://login.microsoftonline.com; frame-ancestors 'none'; object-src 'none'; base-uri 'self'"
    } else {
        "default-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'self'"
    };
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::X_FRAME_OPTIONS, "DENY")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header("content-security-policy", csp)
        .header("permissions-policy", "geolocation=(), microphone=(), camera=()")
        .header(header::VARY, "Origin")
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[must_use]
pub fn format_utc_rfc3339_now() -> String {
    format_utc_rfc3339(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0_u64, |d| d.as_secs()),
    )
}

/// Formats seconds since 1970 as an RFC 3339 time in UTC.
#[must_use]
pub fn format_utc_rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hh = sod / 3600;
    let mm = (sod % 3600) / 60;
    let ss = sod % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub(super) async fn handle_fallback_get_projection(
    path_key: &str,
    query_str: &str,
    state: &AppState,
    identity: &VerifiedOperatorIdentity,
    entitlement: Option<&str>,
    now_iso: &str,
    head_only: bool,
) -> Response {
    if let Some(proj) = build_console_get_projection(
        path_key,
        query_str,
        &state.cfg.service_id,
        identity,
        &state.store,
        &state.infra,
        now_iso,
    )
    .await
    {
        json_api_response(StatusCode::OK, &proj, entitlement, &[], head_only)
    } else if let Some(reason) = crate::console_routes::unavailable_read_reason(path_key) {
        let body = crate::console_routes::unavailable_read_body(path_key, reason);
        json_api_response(StatusCode::SERVICE_UNAVAILABLE, &body, entitlement, &[], head_only)
    } else {
        let body = serde_json::json!({
            "error": {"status": 404, "message": "Optional source unavailable."},
            "detail": "Optional source unavailable."
        });
        json_api_response(StatusCode::NOT_FOUND, &body, entitlement, &[], head_only)
    }
}

pub(super) async fn handle_fallback_mutation(
    req: Request,
    eff_method: &str,
    norm_path: &str,
    state: &AppState,
    identity: &VerifiedOperatorIdentity,
    entitlement: Option<&str>,
    head_only: bool,
) -> Response {
    let raw_bytes = match to_bytes(req.into_body(), MAX_GENERAL_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            let err = serde_json::json!({"error":{"status":413,"message":"request payload exceeds 1 MiB limit"}});
            return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
        }
    };
    if !raw_bytes.is_empty() && serde_json::from_slice::<serde_json::Value>(&raw_bytes).is_err() {
        let err = serde_json::json!({"error":{"status":400,"message":"request body must be valid JSON"}});
        return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
    }
    if state.compat_router.matches_route(eff_method, norm_path) {
        // The route is registered, but no handler stores or acts on the request. Answering 2xx here
        // made callers report a write that never happened.
        let body = serde_json::json!({
            "error": {
                "status": 501,
                "code": "write_not_implemented",
                "message": "This service does not implement this write. Nothing was recorded."
            },
            "recorded": false,
            "service": state.cfg.service_id,
            "path": norm_path,
            "actor_subject_id": identity.principal.subject_id
        });
        json_api_response(StatusCode::NOT_IMPLEMENTED, &body, entitlement, &[], false)
    } else {
        let body = serde_json::json!({
            "error": {"status": 404, "message": "Optional source unavailable."},
            "detail": "Optional source unavailable."
        });
        json_api_response(StatusCode::NOT_FOUND, &body, entitlement, &[], head_only)
    }
}

pub(super) async fn handle_metrics_endpoint(
    headers: &HeaderMap,
    state: &AppState,
    head_only: bool,
) -> Response {
    if let Ok(expected) = std::env::var("FDAI_METRICS_BEARER") {
        if !expected.trim().is_empty() {
            let provided = header_str(headers, header::AUTHORIZATION)
                .and_then(|v| v.strip_prefix("Bearer "))
                .unwrap_or("");
            if !bool::from(subtle::ConstantTimeEq::ct_eq(
                provided.as_bytes(),
                expected.trim().as_bytes(),
            )) {
                let err = serde_json::json!({"error":{"status":401,"message":"metrics bearer token required"}});
                return json_api_response(StatusCode::UNAUTHORIZED, &err, None, &[], false);
            }
        }
    }
    let reqs = state.requests_total.load(Ordering::Relaxed);
    let sse = state.active_sse_leases.load(Ordering::Relaxed);
    let audits = state.store.audit_count().await;
    let causals = state.causal_inferences_total.load(Ordering::Relaxed);
    let svc_label = escape_prometheus_label(&state.cfg.service_id);
    let metrics_txt = format!(
        "# TYPE fdai_http_requests_total counter\nfdai_http_requests_total{{service=\"{svc_label}\"}} {reqs}\n# TYPE fdai_sse_active_streams gauge\nfdai_sse_active_streams{{service=\"{svc_label}\"}} {sse}\n# TYPE fdai_audit_events_total gauge\nfdai_audit_events_total{{service=\"{svc_label}\"}} {audits}\n# TYPE fdai_causal_inferences_total counter\nfdai_causal_inferences_total{{service=\"{svc_label}\"}} {causals}\n"
    );
    raw_bytes_response(
        StatusCode::OK,
        "text/plain; version=0.0.4; charset=utf-8",
        metrics_txt.into_bytes(),
        "no-store",
        head_only,
    )
}
