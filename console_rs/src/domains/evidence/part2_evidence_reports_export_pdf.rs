//! SRP submodule `part2_evidence_reports_export_pdf` split from `evidence`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_evidence_reports_export_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_enum_param(&pairs, "window", &REPORT_ALLOWED_WINDOWS) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "variant", &["executive", "detailed"]) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "lang", &["ko", "en"]) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "mode", &["live", "sample"]) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "scope", "invalid_scope") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "report_id", "invalid_report_id") {
        return err.into_response();
    }

    let win = find_query(&pairs, "window").unwrap_or("7d").to_string();
    let sc = find_query(&pairs, "scope").unwrap_or("all").to_string();
    let variant = match find_query(&pairs, "variant").unwrap_or("executive") {
        "detailed" => wef_vector_pdf::PdfVariant::Detailed,
        _ => wef_vector_pdf::PdfVariant::Executive,
    };
    let lang = match find_query(&pairs, "lang").unwrap_or("ko") {
        "en" => wef_vector_pdf::PdfLang::En,
        _ => wef_vector_pdf::PdfLang::Ko,
    };
    let is_sample = find_query(&pairs, "mode").unwrap_or("live") == "sample";
    let report_id = find_query(&pairs, "report_id").map(ToString::to_string);

    let payload = if is_sample {
        wef_vector_pdf::sample_report_payload(&win, &sc)
    } else {
        if !state.db.is_configured() {
            return json_api_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "measurement_state": "not-measured",
                    "reason": "postgres_unconfigured",
                    "read_only": true,
                    "execution_authority": false
                }),
            );
        }
        let mut live_payload = crate::repos::evidence::fetch_reports_detailed(
            &state.db,
            Some(&win),
            Some(&sc),
            report_id.as_deref(),
        )
        .await;
        if !is_db_measured(&live_payload) {
            return json_api_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "measurement_state": "not-measured",
                    "reason": live_payload
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("postgres_unreachable"),
                    "read_only": true,
                    "execution_authority": false
                }),
            );
        }
        enrich_operational_rules_from_upstream(&state, extract_auth(&headers), &mut live_payload)
            .await;
        live_payload
    };

    let canonical_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let content_sha = format!("sha256:{}", wef_vector_pdf::sha256_hex(&canonical_bytes));
    let credits: Vec<wef_vector_pdf::CreditItem> = crate::pdf_engine::editorial_credits()
        .into_iter()
        .map(|c| wef_vector_pdf::CreditItem {
            slot: c.slot,
            file: c.file,
            photographer: c.photographer,
            title: c.title,
            url: c.url,
            license: c.license,
        })
        .collect();

    static PDF_COMPILE_SEM: std::sync::OnceLock<tokio::sync::Semaphore> =
        std::sync::OnceLock::new();
    static PDF_RESULT_CACHE: std::sync::OnceLock<
        crate::perf_http::SingleflightTtlCache<String, hyper::body::Bytes>,
    > = std::sync::OnceLock::new();

    let variant_slug = match variant {
        wef_vector_pdf::PdfVariant::Detailed => "detailed",
        wef_vector_pdf::PdfVariant::Executive => "executive",
    };
    let lang_slug = match lang {
        wef_vector_pdf::PdfLang::En => "en",
        wef_vector_pdf::PdfLang::Ko => "ko",
    };
    let is_security_report = report_id.as_deref() == Some("security-posture-live");
    let entra_snapshot = if is_security_report {
        crate::repos::operations::entra_log_monitor::load_latest_entra_snapshot_value(
            &state.db,
            &win,
            is_sample,
        )
        .await
    } else {
        Value::Null
    };
    let (site_captures, site_pngs) = if is_security_report {
        let capture_dir =
            crate::repos::evidence::site_login_probe::default_capture_dir(&state.workspace_root);
        let snap = crate::repos::evidence::site_login_probe::load_latest_site_login_captures(
            &state.db,
            &capture_dir,
        )
        .await;
        let pngs = crate::repos::evidence::site_login_probe::load_captured_site_pngs(
            &state.db,
            &snap,
            &capture_dir,
        )
        .await;
        (snap, pngs)
    } else {
        (Value::Null, Vec::new())
    };
    let mut payload = payload;
    if is_security_report {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(String::from("site_login_captures"), site_captures.clone());
        }
    }
    let capture_ts = site_captures
        .get("captured_at_utc")
        .and_then(Value::as_str)
        .unwrap_or("");
    let report_slug = if is_security_report {
        "security"
    } else {
        "evidence"
    };
    let cache_key = format!(
        "{report_slug}:{variant_slug}:{lang_slug}:{is_sample}:{content_sha}:{capture_ts}:{}",
        site_pngs.len()
    );
    let pdf_cache = PDF_RESULT_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(60), 8)
    });

    let pdf_result = pdf_cache
        .get_or_try_load(cache_key, false, || async {
            let sem = PDF_COMPILE_SEM.get_or_init(|| tokio::sync::Semaphore::new(3));
            let _permit = tokio::time::timeout(std::time::Duration::from_secs(10), sem.acquire())
                .await
                .map_err(|_| String::from("vector_pdf_busy_timeout"))?
                .map_err(|_| String::from("vector_pdf_semaphore_closed"))?;

            let composed = if is_security_report {
                wef_vector_pdf::compose_security_report_typst_with_captures(
                    &payload,
                    &entra_snapshot,
                    variant,
                    lang,
                    is_sample,
                    &content_sha,
                    site_pngs,
                )
            } else {
                wef_vector_pdf::compose_wef_report_typst(
                    &payload,
                    variant,
                    lang,
                    is_sample,
                    &credits,
                    &content_sha,
                )
            };
            if composed.content_sha256_hint.is_empty() {
                return Err(String::from("vector_pdf_missing_content_digest"));
            }
            let source = composed.typst_source;
            let vassets: Vec<crate::pdf_engine::VirtualAsset> = composed
                .virtual_svgs
                .into_iter()
                .map(|(path, bytes)| crate::pdf_engine::VirtualAsset { path, bytes })
                .collect();

            let raw = tokio::task::spawn_blocking(move || {
                crate::pdf_engine::compile_typst_to_pdf(&source, &vassets)
            })
            .await
            .map_err(|_| String::from("vector_pdf_worker_failed"))??;
            Ok::<hyper::body::Bytes, String>(hyper::body::Bytes::from(raw))
        })
        .await;

    let pdf_bytes = match pdf_result {
        Ok(bytes) => bytes,
        Err(err_msg) if err_msg == "vector_pdf_busy_timeout" => {
            let mut resp = json_api_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "error": "vector_pdf_busy_timeout",
                    "detail": "PDF compiler queue saturated; retry shortly",
                    "read_only": true
                }),
            );
            resp.headers_mut().insert(
                header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("5"),
            );
            return resp;
        }
        Err(_err_msg) => {
            return json_api_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "error": "vector_pdf_compile_failed",
                    "detail": "PDF document compilation failed; retry or inspect server logs",
                    "read_only": true
                }),
            );
        }
    };
    let raw_id = report_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            payload
                .get("report_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(if is_sample {
            "weekly-operations-2026-w48"
        } else {
            "executive-brief-live"
        });
    let safe_id_raw: String = raw_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .take(48)
        .collect();
    let safe_id_trimmed = safe_id_raw.trim_matches(|c| c == '.' || c == '-');
    let safe_id = if safe_id_trimmed.is_empty() {
        "report"
    } else {
        safe_id_trimmed
    };
    let disp_val = format!(
        "attachment; filename=\"fdai-report-{safe_id}-{variant_slug}-{win}-{lang_slug}.pdf\""
    );
    let mut resp = Response::new(axum::body::Body::from(pdf_bytes));
    *resp.status_mut() = StatusCode::OK;
    let hdrs = resp.headers_mut();
    hdrs.insert(
        header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/pdf"),
    );
    hdrs.insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, max-age=0"),
    );
    hdrs.insert(
        header::PRAGMA,
        axum::http::HeaderValue::from_static("no-cache"),
    );
    hdrs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&disp_val) {
        hdrs.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = axum::http::HeaderValue::from_str(&content_sha) {
        hdrs.insert(
            axum::http::HeaderName::from_static("x-fdai-content-sha256"),
            v,
        );
    }
    hdrs.insert(
        axum::http::HeaderName::from_static("x-fdai-pdf-engine"),
        axum::http::HeaderValue::from_static("typst-vector-rust"),
    );
    resp
}

pub(super) fn json_api_response(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store, max-age=0"),
            (header::PRAGMA, "no-cache"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(body),
    )
        .into_response()
}

pub(super) fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES {
        return None;
    }
    if raw.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return None;
    }
    Some(raw)
}

pub(super) fn sanitize_upstream_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return "unconfigured".to_string();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    if host_port.is_empty() {
        return "unconfigured".to_string();
    }
    format!("{scheme}://{host_port}")
}

pub(super) fn is_measured(up: &UpstreamOutcome) -> bool {
    up.reachable && up.status == 200 && up.payload.is_some()
}

pub(super) fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status").and_then(Value::as_str) == Some("measured")
}

pub(super) fn is_auth_denied(up: &UpstreamOutcome) -> bool {
    up.reachable && matches!(up.status, 401 | 403)
}

pub(super) fn is_migrated_stub_payload(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return false;
    };
    obj.contains_key("handler")
        && !obj.contains_key("items")
        && !obj.contains_key("cases")
        && !obj.contains_key("case_id")
        && !obj.contains_key("spans")
        && !obj.contains_key("conversations")
}

pub(super) fn payload_has_non_empty_array(payload: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|key| {
        payload
            .get(*key)
            .and_then(Value::as_array)
            .is_some_and(|arr| !arr.is_empty())
    })
}

pub(super) fn payload_is_empty_items_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    match payload.get("items") {
        Some(Value::Array(arr)) => arr.is_empty(),
        Some(Value::Null) => true,
        _ => false,
    }
}

pub(super) fn payload_is_empty_rca_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    if payload
        .get("case_id")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
    {
        return false;
    }
    if payload.get("items").is_some() || payload.get("cases").is_some() {
        return !payload_has_non_empty_array(payload, &["cases", "items"]);
    }
    false
}

pub(super) fn payload_is_empty_trace_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    if payload.get("spans").is_some() || payload.get("items").is_some() {
        return !payload_has_non_empty_array(payload, &["spans", "items"]);
    }
    false
}

pub(super) fn payload_is_empty_conversations_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    if payload.get("items").is_some() || payload.get("conversations").is_some() {
        return !payload_has_non_empty_array(payload, &["items", "conversations"]);
    }
    false
}

pub(super) fn normalize_upstream_audit_payload(payload: &mut Value) {
    crate::repos::evidence::adopt_upstream_audit_paging(payload);
    if let Some(items) = payload.get_mut("items").and_then(Value::as_array_mut) {
        for item in items.iter_mut() {
            if let Some(obj) = item.as_object_mut() {
                crate::repos::evidence::normalize_and_humanize_audit_item(obj);
            }
        }
    }
}

pub(super) fn normalize_timestamp_aliases(obj: &mut serde_json::Map<String, Value>) {
    let ts = [
        "recorded_at",
        "timestamp",
        "occurred_at",
        "created_at",
        "event_time",
    ]
    .iter()
    .find_map(|k| {
        obj.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    });
    if let Some(ts_val) = ts {
        for alias in ["recorded_at", "timestamp", "created_at"] {
            let missing = obj
                .get(alias)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .is_empty();
            if missing {
                obj.insert(alias.to_string(), Value::String(ts_val.clone()));
            }
        }
    }
}

pub(super) fn normalize_upstream_trace_timestamps(payload: &mut Value) {
    for array_key in ["spans", "items"] {
        if let Some(arr) = payload.get_mut(array_key).and_then(Value::as_array_mut) {
            for item in arr.iter_mut() {
                if let Some(obj) = item.as_object_mut() {
                    normalize_timestamp_aliases(obj);
                }
            }
        }
    }
}

pub(super) fn enrich_trace_payload_from_audit_items_if_needed(
    payload: &mut Value,
    requested_corr: Option<&str>,
    integrity: &Value,
) {
    if payload_has_non_empty_array(payload, &["spans"]) {
        return;
    }
    let Some(items) = payload
        .get("items")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .cloned()
    else {
        return;
    };
    let synthesized =
        crate::repos::evidence::build_trace_from_audit_items(&items, requested_corr, integrity);
    if let (Some(dst), Some(src)) = (payload.as_object_mut(), synthesized.as_object()) {
        for (k, v) in src {
            dst.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

pub(super) fn source_status_json(endpoint: &str, up: &UpstreamOutcome) -> Value {
    let measured = is_measured(up);
    json!({
        "endpoint": endpoint,
        "measurement_state": if measured { "measured" } else { "not-measured" },
        "reachable": up.reachable,
        "status": up.status
    })
}

pub(super) fn extract_audit_integrity(payload: &Value) -> Value {
    if let Some(integrity) = payload.get("audit_integrity").filter(|v| v.is_object()) {
        return integrity.clone();
    }
    if let Some(integrity) = payload
        .get("summary")
        .and_then(|s| s.get("integrity"))
        .filter(|v| v.is_object())
    {
        return integrity.clone();
    }
    if let Some(integrity) = payload.get("integrity").filter(|v| v.is_object()) {
        return integrity.clone();
    }
    not_measured_integrity("upstream payload omitted audit integrity block")
}

pub(super) fn audit_integrity_flags(integrity: &Value) -> (Value, bool) {
    let status = integrity
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured")
        .to_ascii_lowercase();
    let gap_count = integrity
        .get("current_link_gap_count")
        .and_then(Value::as_u64);

    if matches!(gap_count, Some(n) if n > 0) {
        return (Value::Bool(false), true);
    }
    match status.as_str() {
        "verified" => (Value::Bool(true), false),
        "not-measured" => (Value::Null, false),
        "compromised" | "broken" | "tampered" | "gap_detected" | "failed" | "mismatch"
        | "invalid" => (Value::Bool(false), true),
        _ => (Value::Null, false),
    }
}

pub(super) fn scrub_browser_evidence_payload(value: Value) -> (Value, usize) {
    match value {
        Value::Object(map) => {
            let mut removed = 0usize;
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if SENSITIVE_BROWSER_KEYS.iter().any(|bad| *bad == lower) {
                    removed = removed.saturating_add(1);
                    continue;
                }
                let (clean_v, child_removed) = scrub_browser_evidence_payload(v);
                removed = removed.saturating_add(child_removed);
                out.insert(k, clean_v);
            }
            (Value::Object(out), removed)
        }
        Value::Array(items) => {
            let mut removed = 0usize;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let (clean_v, child_removed) = scrub_browser_evidence_payload(item);
                removed = removed.saturating_add(child_removed);
                out.push(clean_v);
            }
            (Value::Array(out), removed)
        }
        other => (other, 0),
    }
}

pub(super) fn not_measured_integrity(reason: &str) -> Value {
    json!({
        "status": "not-measured",
        "reason": reason,
        "verified_at": Value::Null,
        "current_record_count": Value::Null,
        "current_link_gap_count": Value::Null
    })
}

pub(super) fn upstream_unavailable_reason(up: &UpstreamOutcome) -> String {
    if !up.reachable {
        return "operator-service offline or unreachable".to_string();
    }
    match up.status {
        401 | 403 => "operator-service authentication or role authorization required".to_string(),
        404 | 503 => "operator-service projection unavailable".to_string(),
        code => format!("operator-service returned HTTP {code}"),
    }
}

pub(super) fn resolve_fallback_reason(
    primary: &UpstreamOutcome,
    secondary: &UpstreamOutcome,
) -> String {
    if matches!(primary.status, 401 | 403) {
        return upstream_unavailable_reason(primary);
    }
    if matches!(secondary.status, 401 | 403) {
        return upstream_unavailable_reason(secondary);
    }
    if !primary.reachable && !secondary.reachable {
        return upstream_unavailable_reason(primary);
    }
    upstream_unavailable_reason(primary)
}

pub(super) fn bad_request_response(code: &str, message: &str) -> Response {
    json_api_response(
        StatusCode::BAD_REQUEST,
        json!({
            "schema_version": SCHEMA_VERSION,
            "error": {
                "code": code,
                "message": message
            }
        }),
    )
}

pub(super) fn is_safe_correlation_id(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 || value.contains("..") {
        return false;
    }
    value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub(super) struct ValidationError {
    pub(super) code: &'static str,
    pub(super) message: String,
}

impl ValidationError {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(super) fn into_response(self) -> Response {
        bad_request_response(self.code, &self.message)
    }
}

pub(super) fn validate_optional_identifier(
    pairs: &[(String, String)],
    key: &str,
    error_code: &'static str,
) -> Result<(), ValidationError> {
    if let Some(val) = find_query(pairs, key) {
        if !val.is_empty() && !is_safe_correlation_id(val) {
            return Err(ValidationError::new(
                error_code,
                format!("{key} must be 1..=128 ASCII [A-Za-z0-9._:-] characters without '..'"),
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_limit_param(pairs: &[(String, String)]) -> Result<(), ValidationError> {
    if let Some(raw) = find_query(pairs, "limit") {
        if raw.is_empty() {
            return Ok(());
        }
        let parsed = raw.parse::<u64>().map_err(|_| {
            ValidationError::new(
                "invalid_limit",
                "limit must be an integer between 1 and 100",
            )
        })?;
        if !(MIN_LIMIT..=MAX_LIMIT).contains(&parsed) {
            return Err(ValidationError::new(
                "invalid_limit",
                "limit must be an integer between 1 and 100",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_u64_param(
    pairs: &[(String, String)],
    key: &str,
) -> Result<Option<u64>, ValidationError> {
    let Some(raw) = find_query(pairs, key) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    let parsed = raw.parse::<u64>().map_err(|_| {
        ValidationError::new(
            "invalid_sequence",
            format!("{key} must be a non-negative integer"),
        )
    })?;
    if parsed > i64::MAX as u64 {
        return Err(ValidationError::new(
            "invalid_sequence",
            format!("{key} must not exceed {}", i64::MAX),
        ));
    }
    Ok(Some(parsed))
}

pub(super) fn validate_enum_param(
    pairs: &[(String, String)],
    key: &str,
    allowed: &[&str],
) -> Result<(), ValidationError> {
    if let Some(raw) = find_query(pairs, key) {
        if !raw.is_empty() && !allowed.iter().any(|item| item.eq_ignore_ascii_case(raw)) {
            return Err(ValidationError::new(
                "invalid_filter_value",
                format!("{key} must be one of: {}", allowed.join(", ")),
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_search_query(
    pairs: &[(String, String)],
    key: &str,
) -> Result<(), ValidationError> {
    if let Some(raw) = find_query(pairs, key) {
        if raw.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(ValidationError::new(
                "query_too_long",
                "search query must be at most 256 bytes",
            ));
        }
        if raw.bytes().any(|b| b < 0x20 || b == 0x7F) {
            return Err(ValidationError::new(
                "invalid_query_characters",
                "search query must not contain control characters",
            ));
        }
    }
    Ok(())
}

pub(super) fn parse_query_pairs(raw_query: Option<&str>) -> Vec<(String, String)> {
    let Some(raw) = raw_query else {
        return Vec::new();
    };
    let bounded = if raw.len() > MAX_QUERY_BYTES {
        let mut end = MAX_QUERY_BYTES;
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        &raw[..end]
    } else {
        raw
    };
    let mut out = Vec::new();
    for segment in bounded.split('&').take(MAX_QUERY_PARAMS) {
        if segment.is_empty() {
            continue;
        }
        let (raw_k, raw_v) = match segment.split_once('=') {
            Some((k, v)) => (k, v),
            None => (segment, ""),
        };
        let key = percent_decode(raw_k);
        if !key.is_empty() && !out.iter().any(|(ek, _)| ek == &key) {
            out.push((key, percent_decode(raw_v)));
        }
    }
    out
}

pub(super) fn find_query<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

pub(super) fn build_forwarded_path(
    base: &str,
    pairs: &[(String, String)],
    allowed_keys: &[&str],
) -> String {
    let mut encoded = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for (k, v) in pairs {
        if allowed_keys.contains(&k.as_str()) && !v.is_empty() && !seen.contains(&k.as_str()) {
            seen.push(k.as_str());
            encoded.push(format!(
                "{}={}",
                encode_query_component(k),
                encode_query_component(v)
            ));
        }
    }
    if encoded.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", encoded.join("&"))
    }
}

pub(super) fn encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0F)]));
        }
    }
    out
}

pub(super) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn hex_val(byte: u8) -> Option<u8> {
    fdai_contracts::digest::hex_nibble(byte)
}
