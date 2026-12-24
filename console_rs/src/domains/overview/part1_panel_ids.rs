//! SRP submodule `part1_panel_ids` split from `overview`.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_OVERVIEW;

pub(super) const PANELS: [&str; 7] = [
    "dashboard",
    "resources",
    "operating-outcomes",
    "control-assurance",
    "verticals",
    "cost-governance",
    "llm-cost",
];

pub(super) const API_ENDPOINTS: [&str; 8] = [
    "/api/v1/overview/summary",
    "/api/v1/overview/dashboard",
    "/api/v1/overview/resources",
    "/api/v1/overview/outcomes",
    "/api/v1/overview/control-assurance",
    "/api/v1/overview/verticals",
    "/api/v1/overview/cost-governance",
    "/api/v1/overview/llm-cost",
];

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(page_overview))
        .route("/overview", get(page_overview))
        .route(
            "/overview/resources/resource/{*resource_path}",
            get(page_overview_resource),
        )
        .route(
            "/overview/dashboard-v2/resource/{*resource_path}",
            get(redirect_short_resource),
        )
        .route("/resource/{*resource_path}", get(redirect_short_resource))
        .route("/api/v1/overview/summary", get(api_overview_summary))
        .route("/api/v1/overview/dashboard", get(api_overview_dashboard))
        .route("/api/v1/overview/resources", get(api_overview_resources))
        .route("/api/v1/overview/outcomes", get(api_overview_outcomes))
        .route(
            "/api/v1/overview/control-assurance",
            get(api_overview_control_assurance),
        )
        .route("/api/v1/overview/verticals", get(api_overview_verticals))
        .route(
            "/api/v1/overview/cost-governance",
            get(api_overview_cost_governance),
        )
        .route("/api/v1/overview/llm-cost", get(api_overview_llm_cost))
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct DashboardQuery {
    pub(super) subscription: Option<String>,
    pub(super) window: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ResourcesQuery {
    pub(super) subscription: Option<String>,
    pub(super) sub: Option<String>,
    pub(super) scope: Option<String>,
    pub(super) rg: Option<String>,
    pub(super) resource_group: Option<String>,
    pub(super) resource_type: Option<String>,
    #[serde(rename = "type")]
    pub(super) resource_type_alias: Option<String>,
    pub(super) status: Option<String>,
    pub(super) env: Option<String>,
    pub(super) tag: Option<String>,
    pub(super) search: Option<String>,
    pub(super) q: Option<String>,
    pub(super) lens: Option<String>,
    pub(super) limit: Option<usize>,
    pub(super) offset: Option<usize>,
    pub(super) sort: Option<String>,
    pub(super) dir: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct OutcomesQuery {
    pub(super) period: Option<String>,
    pub(super) metric: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct VerticalsQuery {
    pub(super) period: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct CostGovernanceQuery {
    pub(super) surface: Option<String>,
    pub(super) budget: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct LlmCostQuery {
    pub(super) range: Option<String>,
}

pub(super) const MAX_AUTH_HEADER_BYTES: usize = 8192;

pub(super) fn auth_header(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)?;
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES {
        return None;
    }
    if raw.chars().any(char::is_control) {
        return None;
    }
    let mut parts = raw.split_whitespace();
    let scheme = parts.next()?;
    let token = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
        return None;
    }
    Some(raw)
}

pub(super) fn sanitize_window(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim) {
        Some("1m") => "1m",
        Some("1h") => "1h",
        Some("24h") => "24h",
        Some("7d") => "7d",
        Some("30d") => "30d",
        _ => "15m",
    }
}

pub(super) fn sanitize_period(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim) {
        Some("1d") => "1d",
        Some("7d") => "7d",
        Some("90d") => "90d",
        _ => "30d",
    }
}

pub(super) fn sanitize_llm_range(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim) {
        Some("24h") => "24h",
        Some("7d") => "7d",
        _ => "30d",
    }
}

pub(super) fn sanitize_outcome_metric(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim) {
        Some("human-touchpoints") => "human-touchpoints",
        Some("mttr") => "mttr",
        Some("change-lead-time") => "change-lead-time",
        Some("cost-per-event") | Some("cost-per-resolved-event") => "cost-per-event",
        _ => "auto-resolution",
    }
}

pub(super) fn sanitize_lens(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim) {
        Some("operation") => "operation",
        Some("provisioning") => "provisioning",
        Some("serving") => "serving",
        Some("availability") => "availability",
        Some("observation") => "observation",
        _ => "resource",
    }
}

pub(super) fn sanitize_cost_surface(raw: Option<&str>) -> (&'static str, &'static str) {
    match raw.map(str::trim) {
        Some("efficiency") | Some("resource-efficiency") => ("efficiency", "resource-efficiency"),
        Some("cases") | Some("optimization-cases") => ("cases", "optimization-cases"),
        Some("outcomes") => ("outcomes", "outcomes"),
        _ => ("overview", "overview"),
    }
}

pub(super) fn validate_overview_auth_header(headers: &HeaderMap) -> Result<(), &'static str> {
    let Some(val) = headers.get(header::AUTHORIZATION) else {
        return Ok(());
    };
    let Ok(s) = val.to_str() else {
        return Err("malformed Authorization header encoding");
    };
    if s.len() > MAX_AUTH_HEADER_BYTES || s.chars().any(char::is_control) {
        return Err("invalid Authorization header");
    }
    Ok(())
}

pub(super) fn sanitize_filter_token(raw: Option<&str>, fallback: &str) -> String {
    let Some(s) = raw else {
        return fallback.to_string();
    };
    let cleaned: String = s
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

pub(super) fn sanitize_rg_token(raw: Option<&str>, fallback: &str) -> String {
    let Some(s) = raw else {
        return fallback.to_string();
    };
    let cleaned: String = s
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')'))
        .take(90)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

pub(super) fn sanitize_search_query(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let cleaned: String = s.chars().filter(|c| !c.is_control()).take(120).collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

pub(super) fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let b = *byte;
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            let hi = (b >> 4) & 0x0f;
            let lo = b & 0x0f;
            out.push(hex_nibble(hi));
            out.push(hex_nibble(lo));
        }
    }
    out
}

pub(super) fn hex_nibble(n: u8) -> char {
    match n {
        0..=9 => char::from(b'0' + n),
        10..=15 => char::from(b'A' + (n - 10)),
        _ => '0',
    }
}

pub(super) fn is_measured(out: &UpstreamOutcome) -> bool {
    out.reachable && out.status == 200 && out.payload.is_some()
}

pub(super) fn source_record(path: &str, out: &UpstreamOutcome) -> Value {
    let state = if is_measured(out) {
        "measured"
    } else if !out.reachable {
        "offline"
    } else if out.status == 401 || out.status == 403 {
        "unauthenticated"
    } else {
        "unavailable"
    };
    json!({
        "path": path,
        "state": state,
        "reachable": out.reachable,
        "status": out.status,
    })
}

pub(super) fn failure_reason(outcomes: &[(&str, &UpstreamOutcome)]) -> String {
    if outcomes
        .iter()
        .any(|(_, o)| o.reachable && (o.status == 401 || o.status == 403))
    {
        return "operator-service requires authentication (401/403)".to_string();
    }
    if outcomes.iter().all(|(_, o)| !o.reachable) {
        return "operator-service offline or unreachable".to_string();
    }
    let unavailable: Vec<&str> = outcomes
        .iter()
        .filter(|(_, o)| !is_measured(o))
        .map(|(p, _)| *p)
        .collect();
    if unavailable.is_empty() {
        "upstream data unavailable".to_string()
    } else {
        format!(
            "upstream collector unavailable for {}",
            unavailable.join(", ")
        )
    }
}

pub(super) fn with_security_headers(mut resp: Response) -> Response {
    let headers = resp.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    resp
}

pub(super) fn json_ok_no_store(body: Value) -> Response {
    with_security_headers((StatusCode::OK, Json(body)).into_response())
}

pub(super) fn summarize_upstream_status(sources: &[(&str, &UpstreamOutcome)]) -> (u16, bool, bool) {
    let upstream_reachable = sources.iter().any(|(_, o)| o.reachable);
    let auth_status = sources
        .iter()
        .find(|(_, o)| o.reachable && (o.status == 401 || o.status == 403))
        .map(|(_, o)| o.status);
    if let Some(st) = auth_status {
        return (st, true, true);
    }
    if let Some(st) = sources
        .iter()
        .find(|(_, o)| o.reachable && o.status != 200)
        .map(|(_, o)| o.status)
    {
        return (st, true, false);
    }
    if sources.iter().any(|(_, o)| is_measured(o)) {
        return (200, true, false);
    }
    (0, upstream_reachable, false)
}

pub(super) fn build_envelope(
    state: &AppState,
    panel: &str,
    endpoint: &str,
    sources: &[(&str, &UpstreamOutcome)],
    data: Option<Value>,
    extra_not_measured_fields: &[&str],
) -> Response {
    let measured_count = sources.iter().filter(|(_, o)| is_measured(o)).count();
    let total_sources = sources.len();
    let (upstream_status, upstream_reachable, auth_required) = summarize_upstream_status(sources);
    let upstream_sources: Vec<Value> = sources.iter().map(|(p, o)| source_record(p, o)).collect();

    if data.is_none() || measured_count == 0 {
        return json_ok_no_store(json!({
            "source": "console-v1-rust",
            "domain": "overview",
            "panel": panel,
            "endpoint": endpoint,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "zero_substitution_forbidden": true,
            "upstream_url": state.upstream.base_url(),
            "upstream_status": upstream_status,
            "upstream_reachable": upstream_reachable,
            "auth_required": auth_required,
            "upstream_sources": upstream_sources,
            "not_measured_fields": extra_not_measured_fields,
            "reason": failure_reason(sources),
            "data": Value::Null,
        }));
    }

    let measurement_state =
        if measured_count == total_sources && extra_not_measured_fields.is_empty() {
            "measured"
        } else {
            "partial"
        };

    let reason = if measurement_state == "partial" {
        Some(failure_reason(sources))
    } else {
        None
    };

    json_ok_no_store(json!({
        "source": "operator-service",
        "domain": "overview",
        "panel": panel,
        "endpoint": endpoint,
        "measurement_state": measurement_state,
        "measurement_status": measurement_state,
        "zero_substitution_forbidden": true,
        "upstream_url": state.upstream.base_url(),
        "upstream_status": upstream_status,
        "upstream_reachable": upstream_reachable,
        "auth_required": auth_required,
        "upstream_sources": upstream_sources,
        "not_measured_fields": extra_not_measured_fields,
        "reason": reason,
        "data": data.unwrap_or(Value::Null),
    }))
}

pub(super) fn should_fallback_to_db(
    state: &AppState,
    sources: &[(&str, &UpstreamOutcome)],
) -> bool {
    if !state.db.is_configured() {
        return false;
    }
    if sources.iter().any(|(_, o)| is_measured(o)) {
        return false;
    }
    let (_, _, auth_required) = summarize_upstream_status(sources);
    !auth_required
}

pub(super) fn should_enrich_with_db(
    state: &AppState,
    sources: &[(&str, &UpstreamOutcome)],
) -> bool {
    if !state.db.is_configured() {
        return false;
    }
    let (_, _, auth_required) = summarize_upstream_status(sources);
    !auth_required
}

pub(super) fn is_zero_override_count_key(key: &str) -> bool {
    matches!(
        key,
        "hil_pending"
            | "pending_approvals"
            | "hil_requested_total"
            | "active_incidents"
            | "total_incidents"
            | "active_risks"
            | "human_review_pending"
            | "audit_events"
            | "event_count"
            | "total_count"
            | "observed_resources"
            | "azure_resources"
            | "code_security_issues"
            | "analyzer_findings_count"
    )
}

pub(super) fn json_is_zero_number(v: &Value) -> bool {
    v.as_u64() == Some(0) || v.as_i64() == Some(0) || v.as_f64() == Some(0.0)
}

pub(super) fn json_is_positive_number(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| n > 0)
        || v.as_i64().is_some_and(|n| n > 0)
        || v.as_f64().is_some_and(|n| n > 0.0)
}

/// Deep-merge local PostgreSQL measured data into a partial upstream payload:
/// fills missing, `null`, empty-array, empty-string, `"not-measured"`, or stale zero-count
/// fields from `db_data` while preserving valid non-empty upstream values.
pub(super) fn merge_db_enrichment(target: &mut Value, db_data: &Value) {
    match (target, db_data) {
        (Value::Object(t_map), Value::Object(d_map)) => {
            for (k, dv) in d_map {
                match t_map.get_mut(k) {
                    None => {
                        t_map.insert(k.clone(), dv.clone());
                    }
                    Some(tv) => {
                        if tv.is_null() {
                            *tv = dv.clone();
                        } else if tv.is_object() && dv.is_object() {
                            merge_db_enrichment(tv, dv);
                        } else if is_zero_override_count_key(k)
                            && json_is_zero_number(tv)
                            && json_is_positive_number(dv)
                        {
                            *tv = dv.clone();
                        } else if matches!(
                            (&*tv, dv),
                            (Value::Array(ta), Value::Array(da)) if ta.is_empty() && !da.is_empty()
                        ) || matches!(
                            (&*tv, dv),
                            (Value::String(ts), Value::String(ds))
                                if (ts.trim().is_empty() && !ds.trim().is_empty())
                                    || (ts == "not-measured" && ds == "measured")
                        ) {
                            *tv = dv.clone();
                        }
                    }
                }
            }
            // If `hil_pending` is still 0 while `pending_approvals` has a measured positive count,
            // align `hil_pending` with the measured DB pending count.
            let pending_alt = d_map
                .get("pending_approvals")
                .filter(|v| json_is_positive_number(v))
                .cloned();
            if let (Some(alt), Some(cur)) = (pending_alt, t_map.get_mut("hil_pending")) {
                if cur.is_null() || json_is_zero_number(cur) {
                    *cur = alt;
                }
            }
        }
        (t, d) if t.is_null() && !d.is_null() => {
            *t = d.clone();
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_enriched_envelope(
    state: &AppState,
    panel: &str,
    endpoint: &str,
    sources: &[(&str, &UpstreamOutcome)],
    mut upstream_payload: Value,
    repo_val: Value,
    db_not_measured_fields: &[&str],
    upstream_missing: &[&str],
) -> Response {
    let status = repo_val
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    if status != "measured" {
        return build_envelope(
            state,
            panel,
            endpoint,
            sources,
            Some(upstream_payload),
            upstream_missing,
        );
    }

    let db_data = repo_val.get("data").unwrap_or(&repo_val);
    merge_db_enrichment(&mut upstream_payload, db_data);

    let (upstream_status, upstream_reachable, auth_required) = summarize_upstream_status(sources);
    let upstream_sources: Vec<Value> = sources.iter().map(|(p, o)| source_record(p, o)).collect();

    json_ok_no_store(json!({
        "source": "operator-service+postgres",
        "domain": "overview",
        "panel": panel,
        "endpoint": endpoint,
        "measurement_state": "measured",
        "measurement_status": "measured",
        "zero_substitution_forbidden": true,
        "upstream_url": state.upstream.base_url(),
        "upstream_status": upstream_status,
        "upstream_reachable": upstream_reachable,
        "auth_required": auth_required,
        "upstream_sources": upstream_sources,
        "not_measured_fields": db_not_measured_fields,
        "reason": Value::Null,
        "data": upstream_payload,
    }))
}

pub(super) fn build_db_envelope(
    state: &AppState,
    panel: &str,
    endpoint: &str,
    sources: &[(&str, &UpstreamOutcome)],
    repo_val: Value,
    db_not_measured_fields: &[&str],
    offline_not_measured_fields: &[&str],
) -> Response {
    let status = repo_val
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    if status != "measured" {
        return build_envelope(
            state,
            panel,
            endpoint,
            sources,
            None,
            offline_not_measured_fields,
        );
    }

    let (upstream_status, upstream_reachable, auth_required) = summarize_upstream_status(sources);
    let upstream_sources: Vec<Value> = sources.iter().map(|(p, o)| source_record(p, o)).collect();
    let data = repo_val.get("data").cloned().unwrap_or(repo_val);

    json_ok_no_store(json!({
        "source": "postgres-direct",
        "domain": "overview",
        "panel": panel,
        "endpoint": endpoint,
        "measurement_state": "measured",
        "measurement_status": "measured",
        "zero_substitution_forbidden": true,
        "upstream_url": state.upstream.base_url(),
        "upstream_status": upstream_status,
        "upstream_reachable": upstream_reachable,
        "auth_required": auth_required,
        "upstream_sources": upstream_sources,
        "not_measured_fields": db_not_measured_fields,
        "reason": Value::Null,
        "data": data,
    }))
}

pub(super) fn value_u64(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

pub(super) fn value_f64(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

/// Validates and safely percent-encodes each path segment of a hierarchical resource subpath
/// (preserving `/` separators literally so Azure Portal-style URLs stay readable without `%2F`).
/// Rejects empty paths, `.`/`..` traversal segments, control characters, backslashes, and oversized paths.
pub(super) fn encode_resource_subpath_segments(raw: &str) -> Option<String> {
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 512 || trimmed.starts_with('/') {
        return None;
    }
    let mut encoded_segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        if seg
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | '?' | '#'))
        {
            return None;
        }
        let mut enc = String::with_capacity(seg.len());
        for b in seg.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
                enc.push(b as char);
            } else {
                enc.push('%');
                enc.push(hex_nibble(b >> 4));
                enc.push(hex_nibble(b & 0x0f));
            }
        }
        encoded_segments.push(enc);
    }
    if encoded_segments.is_empty() {
        return None;
    }
    Some(encoded_segments.join("/"))
}

pub(super) async fn page_overview(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("overview");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "overview",
        "dashboard",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "endpoints": API_ENDPOINTS,
        }),
        state.stencil_script_tag(),
    );
    with_security_headers(crate::shell::html_response_with_stencil_injected(html))
}

pub(super) async fn page_overview_resource(
    State(state): State<AppState>,
    Path(resource_path): Path<String>,
) -> Response {
    if encode_resource_subpath_segments(&resource_path).is_none() {
        return with_security_headers(
            (StatusCode::BAD_REQUEST, "invalid resource path").into_response(),
        );
    }
    let tpl = crate::template_loader::domain_html("overview");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "overview",
        "resources",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "endpoints": API_ENDPOINTS,
        }),
        state.stencil_script_tag(),
    );
    with_security_headers(crate::shell::html_response_with_stencil_injected(html))
}

pub(super) async fn redirect_short_resource(
    Path(resource_path): Path<String>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let Some(encoded) = encode_resource_subpath_segments(&resource_path) else {
        return with_security_headers(
            (StatusCode::BAD_REQUEST, "invalid resource path").into_response(),
        );
    };
    let dest = match uri.query() {
        Some(q) if !q.is_empty() => format!("/overview/resources/resource/{encoded}?{q}"),
        _ => format!("/overview/resources/resource/{encoded}"),
    };
    with_security_headers(Redirect::permanent(&dest).into_response())
}

pub(super) async fn api_overview_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header(&headers);
    let (kpi, resources, hil, incidents, data_sources) = tokio::join!(
        state.upstream.get_json("/kpi", auth),
        state
            .upstream
            .get_json("/ontology/instances/states?summary=count", auth),
        state.upstream.get_json("/hil-queue", auth),
        state.upstream.get_json("/incidents", auth),
        state.upstream.get_json("/system/data-sources", auth),
    );

    let sources = [
        ("/kpi", &kpi),
        ("/ontology/instances/states?summary=count", &resources),
        ("/hil-queue", &hil),
        ("/incidents", &incidents),
        ("/system/data-sources", &data_sources),
    ];

    let any_measured = sources.iter().any(|(_, o)| is_measured(o));
    if !any_measured {
        if should_fallback_to_db(&state, &sources) {
            static SUMMARY_DB_CACHE: std::sync::OnceLock<
                crate::perf_http::SingleflightTtlCache<u64, Value>,
            > = std::sync::OnceLock::new();
            let cache = SUMMARY_DB_CACHE.get_or_init(|| {
                crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(5), 8)
            });
            let db_scope = state.db.cache_scope_key();
            let db = state.db.clone();
            let db_val = match cache
                .get_or_try_load(db_scope, false, || async move {
                    let v = overview_repo::fetch_summary(&db).await;
                    if v.get("measurement_status").and_then(Value::as_str) == Some("measured") {
                        Ok(v)
                    } else {
                        Err(v)
                    }
                })
                .await
            {
                Ok(v) | Err(v) => v,
            };
            return build_db_envelope(
                &state,
                "summary",
                "/api/v1/overview/summary",
                &sources,
                db_val,
                &[],
                &[
                    "observed_resources",
                    "active_risks",
                    "human_review_pending",
                    "audit_events",
                ],
            );
        }
        return build_envelope(
            &state,
            "summary",
            "/api/v1/overview/summary",
            &sources,
            None,
            &[
                "observed_resources",
                "active_risks",
                "human_review_pending",
                "audit_events",
            ],
        );
    }

    let mut missing = Vec::new();
    let observed_resources = resources
        .payload
        .as_ref()
        .and_then(|v| value_u64(v, "total_count"));
    if observed_resources.is_none() {
        missing.push("observed_resources");
    }

    let audit_events = kpi
        .payload
        .as_ref()
        .and_then(|v| value_u64(v, "event_count"));
    if audit_events.is_none() {
        missing.push("audit_events");
    }

    let human_review_pending = hil
        .payload
        .as_ref()
        .and_then(|v| {
            value_u64(v, "total").or_else(|| {
                v.get("items")
                    .and_then(Value::as_array)
                    .map(|arr| arr.len() as u64)
            })
        })
        .or_else(|| {
            kpi.payload
                .as_ref()
                .and_then(|v| value_u64(v, "hil_pending"))
        });
    if human_review_pending.is_none() {
        missing.push("human_review_pending");
    }

    let active_risks = incidents.payload.as_ref().and_then(|v| {
        v.get("items")
            .and_then(Value::as_array)
            .map(|arr| arr.len() as u64)
    });
    if active_risks.is_none() {
        missing.push("active_risks");
    }

    let payload = json!({
        "observed_resources": observed_resources,
        "active_risks": active_risks,
        "human_review_pending": human_review_pending,
        "audit_events": audit_events,
        "shadow_share": kpi.payload.as_ref().and_then(|v| value_f64(v, "shadow_share")),
        "enforce_share": kpi.payload.as_ref().and_then(|v| value_f64(v, "enforce_share")),
        "last_recorded_at": kpi.payload.as_ref().and_then(|v| v.get("last_recorded_at").cloned()).unwrap_or(Value::Null),
        "kpi": kpi.payload.clone().unwrap_or(Value::Null),
        "data_sources": data_sources.payload.clone().unwrap_or(Value::Null),
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = overview_repo::fetch_summary(&state.db).await;
        return build_enriched_envelope(
            &state,
            "summary",
            "/api/v1/overview/summary",
            &sources,
            payload,
            db_val,
            &[],
            &missing,
        );
    }

    build_envelope(
        &state,
        "summary",
        "/api/v1/overview/summary",
        &sources,
        Some(payload),
        &missing,
    )
}

pub(super) async fn api_overview_dashboard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<DashboardQuery>,
) -> Response {
    let auth = auth_header(&headers);
    let window = sanitize_window(query.window.as_deref());
    let subscription = sanitize_filter_token(query.subscription.as_deref(), "all");

    let (kpi, incidents, hil, rules_summary, autonomy, gates) = tokio::join!(
        state.upstream.get_json("/kpi", auth),
        state.upstream.get_json("/incidents", auth),
        state.upstream.get_json("/hil-queue", auth),
        state.upstream.get_json("/rules/findings-summary", auth),
        state.upstream.get_json("/kpi/autonomy", auth),
        state.upstream.get_json("/kpi/promotion-gates", auth),
    );

    let sources = [
        ("/kpi", &kpi),
        ("/incidents", &incidents),
        ("/hil-queue", &hil),
        ("/rules/findings-summary", &rules_summary),
        ("/kpi/autonomy", &autonomy),
        ("/kpi/promotion-gates", &gates),
    ];

    if !sources.iter().any(|(_, o)| is_measured(o)) {
        if should_fallback_to_db(&state, &sources) {
            let db_val = fetch_dashboard_cached(&state, &subscription, window).await;
            return build_db_envelope(
                &state,
                "dashboard",
                "/api/v1/overview/dashboard",
                &sources,
                db_val,
                &[],
                &["kpi", "incidents", "hil_queue", "routing", "posture"],
            );
        }
        return build_envelope(
            &state,
            "dashboard",
            "/api/v1/overview/dashboard",
            &sources,
            None,
            &["kpi", "incidents", "hil_queue", "routing", "posture"],
        );
    }

    let mut missing = Vec::new();
    if !is_measured(&kpi) {
        missing.push("kpi");
    }
    if !is_measured(&autonomy) {
        missing.push("autonomy");
    }
    if !is_measured(&gates) {
        missing.push("promotion_gates");
    }

    // The upstream list is one page and can hold several rows per incident, so the projection count
    // is used whenever the database is available. Null lets the enrichment fill it in.
    let incident_page = if state.db.is_configured() {
        None
    } else {
        incidents.payload.as_ref()
    };
    let incident_count = incident_page.and_then(|v| {
        v.get("items").and_then(Value::as_array).map(|arr| {
            arr.iter()
                .filter(|item| {
                    let st = item
                        .get("disposition")
                        .or_else(|| item.get("status"))
                        .or_else(|| item.get("projected_state"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    !matches!(st.to_ascii_lowercase().as_str(), "resolved" | "closed")
                })
                .count() as u64
        })
    });
    let hil_count = hil
        .payload
        .as_ref()
        .and_then(|v| {
            value_u64(v, "total").or_else(|| {
                v.get("items")
                    .and_then(Value::as_array)
                    .map(|arr| arr.len() as u64)
            })
        })
        .or_else(|| {
            kpi.payload
                .as_ref()
                .and_then(|v| value_u64(v, "hil_pending"))
        });

    let payload = json!({
        "filters": {
            "subscription": &subscription,
            "window": window,
        },
        "kpi": kpi.payload.clone().unwrap_or(Value::Null),
        "posture": {
            "event_count": kpi.payload.as_ref().and_then(|v| value_u64(v, "event_count")),
            "shadow_share": kpi.payload.as_ref().and_then(|v| value_f64(v, "shadow_share")),
            "enforce_share": kpi.payload.as_ref().and_then(|v| value_f64(v, "enforce_share")),
            "audit_sample": kpi.payload.as_ref().and_then(|v| v.get("audit_sample").cloned()).unwrap_or(Value::Null),
        },
        "routing": {
            "by_tier": kpi.payload.as_ref().and_then(|v| v.get("by_tier").cloned()).unwrap_or(Value::Null),
            "by_outcome": kpi.payload.as_ref().and_then(|v| v.get("by_outcome").cloned()).unwrap_or(Value::Null),
            "by_action_kind": kpi.payload.as_ref().and_then(|v| v.get("by_action_kind").cloned()).unwrap_or(Value::Null),
        },
        "signals": {
            "active_incidents": incident_count,
            "hil_pending": hil_count,
            "rules_findings": rules_summary.payload.clone().unwrap_or(Value::Null),
        },
        "autonomy": autonomy.payload.clone().unwrap_or(Value::Null),
        "promotion_gates": gates.payload.clone().unwrap_or(Value::Null),
        "scatter_points": [],
        "timeline_meta": {
            "window": window,
            "forecast_status": "not-measured",
            "forecast_reason": "실측 예측 시계열이 수집되지 않아 미래(+5m) 영역은 미측정으로 분리 표시합니다."
        },
        "forecast": {
            "measurement_status": "not-measured",
            "horizon": "+5m",
            "points": [],
            "reason": "no_measured_forecast_series"
        },
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = fetch_dashboard_cached(&state, &subscription, window).await;
        return build_enriched_envelope(
            &state,
            "dashboard",
            "/api/v1/overview/dashboard",
            &sources,
            payload,
            db_val,
            &[],
            &missing,
        );
    }

    build_envelope(
        &state,
        "dashboard",
        "/api/v1/overview/dashboard",
        &sources,
        Some(payload),
        &missing,
    )
}

async fn fetch_dashboard_cached(state: &AppState, subscription: &str, window: &str) -> Value {
    static DASHBOARD_DB_CACHE: std::sync::OnceLock<
        crate::perf_http::SingleflightTtlCache<String, Value>,
    > = std::sync::OnceLock::new();
    let cache = DASHBOARD_DB_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(5), 32)
    });
    let cache_key = format!("{}:{subscription}:{window}", state.db.cache_scope_key());
    let db = state.db.clone();
    let sub_owned = subscription.to_string();
    let win_owned = window.to_string();
    match cache
        .get_or_try_load(cache_key, false, || async move {
            let value = overview_repo::fetch_dashboard(&db, &sub_owned, &win_owned).await;
            if value.get("measurement_status").and_then(Value::as_str) == Some("measured") {
                Ok(value)
            } else {
                Err(value)
            }
        })
        .await
    {
        Ok(value) | Err(value) => value,
    }
}

pub(super) async fn api_overview_resources(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ResourcesQuery>,
) -> Response {
    if let Err(msg) = validate_overview_auth_header(&headers) {
        return with_security_headers(
            (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
        );
    }
    let auth = auth_header(&headers);
    let subscription = sanitize_rg_token(
        query
            .subscription
            .as_deref()
            .or(query.sub.as_deref())
            .or(query.scope.as_deref()),
        "all",
    );
    let resource_type = sanitize_filter_token(
        query
            .resource_type
            .as_deref()
            .or(query.resource_type_alias.as_deref()),
        "all",
    );
    let raw_status = sanitize_filter_token(query.status.as_deref(), "all");
    let status_filter = if raw_status.eq_ignore_ascii_case("unobserved") {
        String::from("uncollected")
    } else {
        raw_status
    };
    let lens = sanitize_lens(query.lens.as_deref());
    let rg_raw = sanitize_rg_token(
        query.rg.as_deref().or(query.resource_group.as_deref()),
        "all",
    );
    let resource_group = (!rg_raw.eq_ignore_ascii_case("all")).then_some(rg_raw.as_str());
    let env_raw = sanitize_filter_token(query.env.as_deref(), "all");
    let env_filter = (!env_raw.eq_ignore_ascii_case("all")).then_some(env_raw.as_str());
    let tag_filter = sanitize_search_query(query.tag.as_deref());
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let offset = query.offset.map(|o| o.min(100_000));
    let sort = query
        .sort
        .as_deref()
        .filter(|key| matches!(*key, "name" | "scope" | "rg" | "tags" | "axis" | "status"))
        .map(|key| (key, query.dir.as_deref() == Some("descending")));
    let search = sanitize_search_query(query.search.as_deref().or(query.q.as_deref()));

    let states_path = match &search {
        Some(q) => format!(
            "/ontology/instances/states?limit={limit}&search={}",
            percent_encode_query(q)
        ),
        None => format!("/ontology/instances/states?limit={limit}"),
    };

    let (states_out, coverage_out) = tokio::join!(
        state.upstream.get_json(&states_path, auth),
        state.upstream.get_json("/detection-coverage", auth),
    );

    let sources = [
        (states_path.as_str(), &states_out),
        ("/detection-coverage", &coverage_out),
    ];

    if !is_measured(&states_out) && !is_measured(&coverage_out) {
        if should_fallback_to_db(&state, &sources) {
            let filter = overview_repo::ResourceFilter {
                subscription: &subscription,
                resource_group,
                resource_type: &resource_type,
                status: &status_filter,
                env: env_filter,
                tag: tag_filter.as_deref(),
                search: search.as_deref(),
                lens,
                limit: Some(limit),
                offset,
            };
            let db_val = overview_repo::fetch_resources(&state.db, &filter, sort).await;
            return build_db_envelope(
                &state,
                "resources",
                "/api/v1/overview/resources",
                &sources,
                db_val,
                &[],
                &["resources", "total_count", "uncollected_count", "coverage"],
            );
        }
        return build_envelope(
            &state,
            "resources",
            "/api/v1/overview/resources",
            &sources,
            None,
            &["resources", "total_count", "uncollected_count", "coverage"],
        );
    }

    let mut missing = Vec::new();
    if !is_measured(&states_out) {
        missing.push("resources");
    }
    if !is_measured(&coverage_out) {
        missing.push("detection_coverage");
    }

    let total_count = states_out
        .payload
        .as_ref()
        .and_then(|v| value_u64(v, "total_count"));
    let resources_list = states_out
        .payload
        .as_ref()
        .and_then(|v| v.get("resources").cloned())
        .unwrap_or(Value::Null);
    let source_cutoff = states_out
        .payload
        .as_ref()
        .and_then(|v| v.get("source_cutoff").cloned())
        .unwrap_or(Value::Null);
    let complete = states_out
        .payload
        .as_ref()
        .and_then(|v| v.get("complete").and_then(Value::as_bool));
    if complete == Some(false) {
        missing.push("incomplete_snapshot");
    }

    let unobserved_count = coverage_out.payload.as_ref().and_then(|v| {
        let counts = v.get("counts")?;
        let unknown = counts.get("unknown").and_then(Value::as_u64);
        let stale = counts.get("stale").and_then(Value::as_u64);
        match (unknown, stale) {
            (Some(u), Some(s)) => Some(u.saturating_add(s)),
            (Some(u), None) => Some(u),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        }
    });

    let has_db_filter = !subscription.eq_ignore_ascii_case("all")
        || resource_group.is_some()
        || !resource_type.eq_ignore_ascii_case("all")
        || !status_filter.eq_ignore_ascii_case("all")
        || env_filter.is_some()
        || tag_filter.is_some()
        || search.is_some()
        || sort.is_some();

    let mut payload = json!({
        "filters": {
            "subscription": &subscription,
            "resource_group": resource_group,
            "resource_type": &resource_type,
            "status": &status_filter,
            "env": env_filter,
            "tag": &tag_filter,
            "search": &search,
            "lens": lens,
            "limit": limit,
        },
        "total_count": total_count,
        "unobserved_count": unobserved_count,
        "complete": complete,
        "source_cutoff": source_cutoff,
        "resources": resources_list,
        "detection_coverage": coverage_out.payload.clone().unwrap_or(Value::Null),
        "uncollected_policy": {
            "zero_substitution_forbidden": true,
            "recovery_route": "/settings/integrations",
        },
    });

    if should_enrich_with_db(&state, &sources) {
        let filter = overview_repo::ResourceFilter {
            subscription: &subscription,
            resource_group,
            resource_type: &resource_type,
            status: &status_filter,
            env: env_filter,
            tag: tag_filter.as_deref(),
            search: search.as_deref(),
            lens,
            limit: Some(limit),
            offset,
        };
        let db_val = overview_repo::fetch_resources(&state.db, &filter, sort).await;
        let upstream_lacks_enriched_items = payload
            .get("resources")
            .and_then(Value::as_array)
            .is_none_or(|arr| {
                arr.is_empty()
                    || arr
                        .iter()
                        .all(|r| r.get("tags").is_none() || r.get("category").is_none())
            });
        let should_override_with_db = (has_db_filter || upstream_lacks_enriched_items)
            && db_val.get("measurement_status").and_then(Value::as_str) == Some("measured");
        if should_override_with_db {
            if let (Some(p_obj), Some(d_obj)) = (
                payload.as_object_mut(),
                db_val.get("data").and_then(Value::as_object),
            ) {
                for key in [
                    "resources",
                    "items",
                    "filtered_count",
                    "total_count",
                    "unobserved_count",
                    "coverage_pct",
                    "last_observed_at",
                    "facets",
                    "status_counts",
                ] {
                    if let Some(v) = d_obj.get(key) {
                        p_obj.insert(key.to_string(), v.clone());
                    }
                }
            }
        }
        return build_enriched_envelope(
            &state,
            "resources",
            "/api/v1/overview/resources",
            &sources,
            payload,
            db_val,
            &[],
            &missing,
        );
    }

    build_envelope(
        &state,
        "resources",
        "/api/v1/overview/resources",
        &sources,
        Some(payload),
        &missing,
    )
}

pub(super) async fn api_overview_outcomes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OutcomesQuery>,
) -> Response {
    let auth = auth_header(&headers);
    let period = sanitize_period(query.period.as_deref());
    let metric = sanitize_outcome_metric(query.metric.as_deref());
    let assurance_path = format!("/kpi/outcome-assurance?period={period}");

    let (autonomy, assurance, kpi) = tokio::join!(
        state.upstream.get_json("/kpi/autonomy", auth),
        state.upstream.get_json(&assurance_path, auth),
        state.upstream.get_json("/kpi", auth),
    );

    let sources = [
        ("/kpi/autonomy", &autonomy),
        (assurance_path.as_str(), &assurance),
        ("/kpi", &kpi),
    ];

    if !sources.iter().any(|(_, o)| is_measured(o)) {
        if should_fallback_to_db(&state, &sources) {
            let db_val = overview_repo::fetch_outcomes(&state.db, period, metric).await;
            return build_db_envelope(
                &state,
                "operating-outcomes",
                "/api/v1/overview/outcomes",
                &sources,
                db_val,
                &["cost-per-event"],
                &[
                    "auto-resolution",
                    "human-touchpoints",
                    "mttr",
                    "change-lead-time",
                    "cost-per-event",
                ],
            );
        }
        return build_envelope(
            &state,
            "operating-outcomes",
            "/api/v1/overview/outcomes",
            &sources,
            None,
            &[
                "auto-resolution",
                "human-touchpoints",
                "mttr",
                "change-lead-time",
                "cost-per-event",
            ],
        );
    }

    let mut missing = Vec::new();
    if !is_measured(&autonomy) {
        missing.push("autonomy_outcomes");
    }
    if !is_measured(&assurance) {
        missing.push("outcome_assurance");
    }
    let has_metric = |field: &str| {
        autonomy
            .payload
            .as_ref()
            .and_then(|v| v.get(field))
            .is_some_and(|v| !v.is_null())
    };
    let has_auto = has_metric("auto_resolution_rate");
    let has_human = has_metric("human_touchpoints_per_100");
    let has_mttr = has_metric("mttr_seconds");
    let has_lead = has_metric("change_lead_time_seconds");
    let has_cost_per_event = has_metric("cost_per_resolved_event");

    if !has_auto {
        missing.push("auto-resolution");
    }
    if !has_human {
        missing.push("human-touchpoints");
    }
    if !has_mttr {
        missing.push("mttr");
    }
    if !has_lead {
        missing.push("change-lead-time");
    }
    if !has_cost_per_event {
        missing.push("cost-per-event");
    }

    let state_label = |present: bool| if present { "measured" } else { "not-measured" };

    let payload = json!({
        "filters": {
            "period": period,
            "metric": metric,
        },
        "metric_states": {
            "auto-resolution": state_label(has_auto),
            "human-touchpoints": state_label(has_human),
            "mttr": state_label(has_mttr),
            "change-lead-time": state_label(has_lead),
            "cost-per-event": state_label(has_cost_per_event),
        },
        "autonomy": autonomy.payload.clone().unwrap_or(Value::Null),
        "outcome_assurance": assurance.payload.clone().unwrap_or(Value::Null),
        "audit_sample": kpi.payload.as_ref().and_then(|v| v.get("audit_sample").cloned()).unwrap_or(Value::Null),
        "event_count": kpi.payload.as_ref().and_then(|v| value_u64(v, "event_count")),
        "unmeasured_boundaries": {
            "cost_per_event": {
                "measurement_state": state_label(has_cost_per_event),
                "reason": if has_cost_per_event { Value::Null } else { json!("missing_source:attributed_cost_usd") },
                "recovery_route": "/settings/integrations",
            }
        }
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = overview_repo::fetch_outcomes(&state.db, period, metric).await;
        let mut payload = payload;
        if let (Some("measured"), Some(win_cnt), Some(obj)) = (
            db_val.get("measurement_status").and_then(Value::as_str),
            db_val.pointer("/data/event_count").and_then(Value::as_i64),
            payload.as_object_mut(),
        ) {
            obj.insert("event_count".to_string(), json!(win_cnt));
        }
        let db_missing: &[&str] = if has_cost_per_event
            || db_val
                .pointer("/data/metric_states/cost-per-event")
                .and_then(Value::as_str)
                == Some("measured")
        {
            &[]
        } else {
            &["cost-per-event"]
        };
        return build_enriched_envelope(
            &state,
            "operating-outcomes",
            "/api/v1/overview/outcomes",
            &sources,
            payload,
            db_val,
            db_missing,
            &missing,
        );
    }

    build_envelope(
        &state,
        "operating-outcomes",
        "/api/v1/overview/outcomes",
        &sources,
        Some(payload),
        &missing,
    )
}

pub(super) async fn api_overview_control_assurance(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header(&headers);
    let (autonomy, gates, hil, kpi) = tokio::join!(
        state.upstream.get_json("/kpi/autonomy", auth),
        state.upstream.get_json("/kpi/promotion-gates", auth),
        state.upstream.get_json("/hil-queue", auth),
        state.upstream.get_json("/kpi", auth),
    );

    let sources = [
        ("/kpi/autonomy", &autonomy),
        ("/kpi/promotion-gates", &gates),
        ("/hil-queue", &hil),
        ("/kpi", &kpi),
    ];

    if !sources.iter().any(|(_, o)| is_measured(o)) {
        if should_fallback_to_db(&state, &sources) {
            let db_val = overview_repo::fetch_control_assurance(&state.db).await;
            let unmeasured_guards: &[&str] = if db_val
                .pointer("/data/guard_boundaries/external_settlement_guard/measurement_state")
                .and_then(Value::as_str)
                == Some("measured")
            {
                &[]
            } else {
                &["external_settlement_guard"]
            };
            return build_db_envelope(
                &state,
                "control-assurance",
                "/api/v1/overview/control-assurance",
                &sources,
                db_val,
                unmeasured_guards,
                &[
                    "shadow_enforce_maturity",
                    "deterministic_guards",
                    "intervention_signals",
                ],
            );
        }
        return build_envelope(
            &state,
            "control-assurance",
            "/api/v1/overview/control-assurance",
            &sources,
            None,
            &[
                "shadow_enforce_maturity",
                "deterministic_guards",
                "intervention_signals",
            ],
        );
    }

    let mut missing = Vec::new();
    if !is_measured(&autonomy) {
        missing.push("autonomy_guards");
    }
    if !is_measured(&gates) {
        missing.push("promotion_gates");
    }

    let hil_pending = hil
        .payload
        .as_ref()
        .and_then(|v| {
            value_u64(v, "total").or_else(|| {
                v.get("items")
                    .and_then(Value::as_array)
                    .map(|arr| arr.len() as u64)
            })
        })
        .or_else(|| {
            kpi.payload
                .as_ref()
                .and_then(|v| value_u64(v, "hil_pending"))
        });

    let has_external_settlement = autonomy
        .payload
        .as_ref()
        .and_then(|v| v.get("external_settlement_guard"))
        .is_some_and(|v| !v.is_null());

    let payload = json!({
        "policy_escape_tolerance": 0,
        "maturity": {
            "shadow_share": kpi.payload.as_ref().and_then(|v| value_f64(v, "shadow_share")),
            "enforce_share": kpi.payload.as_ref().and_then(|v| value_f64(v, "enforce_share")),
            "recall_precedence": true,
        },
        "guard_boundaries": {
            "external_settlement_guard": {
                "measurement_state": if has_external_settlement { "measured" } else { "not-measured" },
                "recovery_route": "/settings/integrations",
            }
        },
        "autonomy": autonomy.payload.clone().unwrap_or(Value::Null),
        "promotion_gates": gates.payload.clone().unwrap_or(Value::Null),
        "intervention_signals": {
            "hil_pending": hil_pending,
            "hil_route": "/operations/hil-queue",
            "promotion_gates_route": "/governance/promotion-gates",
        },
        "control_path": kpi.payload.as_ref().and_then(|v| v.get("by_outcome").cloned()).unwrap_or(Value::Null),
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = overview_repo::fetch_control_assurance(&state.db).await;
        let unmeasured_guards: &[&str] = if has_external_settlement
            || db_val
                .pointer("/data/guard_boundaries/external_settlement_guard/measurement_state")
                .and_then(Value::as_str)
                == Some("measured")
        {
            &[]
        } else {
            &["external_settlement_guard"]
        };
        return build_enriched_envelope(
            &state,
            "control-assurance",
            "/api/v1/overview/control-assurance",
            &sources,
            payload,
            db_val,
            unmeasured_guards,
            &missing,
        );
    }

    build_envelope(
        &state,
        "control-assurance",
        "/api/v1/overview/control-assurance",
        &sources,
        Some(payload),
        &missing,
    )
}

pub(super) async fn api_overview_verticals(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<VerticalsQuery>,
) -> Response {
    let auth = auth_header(&headers);
    let period = sanitize_period(query.period.as_deref());

    let (autonomy, reports, incidents, kpi) = tokio::join!(
        state.upstream.get_json("/kpi/autonomy", auth),
        state.upstream.get_json("/reports", auth),
        state.upstream.get_json("/incidents", auth),
        state.upstream.get_json("/kpi", auth),
    );

    let sources = [
        ("/kpi/autonomy", &autonomy),
        ("/reports", &reports),
        ("/incidents", &incidents),
        ("/kpi", &kpi),
    ];

    if !sources.iter().any(|(_, o)| is_measured(o)) {
        if should_fallback_to_db(&state, &sources) {
            let db_val = overview_repo::fetch_verticals(&state.db, period).await;
            return build_db_envelope(
                &state,
                "verticals",
                "/api/v1/overview/verticals",
                &sources,
                db_val,
                &[],
                &[
                    "resilience",
                    "change-safety",
                    "cost-governance",
                    "unattributed_events",
                ],
            );
        }
        return build_envelope(
            &state,
            "verticals",
            "/api/v1/overview/verticals",
            &sources,
            None,
            &[
                "resilience",
                "change-safety",
                "cost-governance",
                "unattributed_events",
            ],
        );
    }

    let mut missing = Vec::new();
    if !is_measured(&autonomy) {
        missing.push("autonomy_verticals");
    }
    if !is_measured(&reports) {
        missing.push("reports");
    }

    let unattributed_events = autonomy
        .payload
        .as_ref()
        .and_then(|v| value_u64(v, "unattributed_events"))
        .or_else(|| {
            reports
                .payload
                .as_ref()
                .and_then(|v| value_u64(v, "unattributed_events"))
        });

    let payload = json!({
        "filters": {
            "period": period,
        },
        "axes": ["resilience", "change-safety", "cost-governance"],
        "unattributed_events": unattributed_events,
        "autonomy": autonomy.payload.clone().unwrap_or(Value::Null),
        "reports": reports.payload.clone().unwrap_or(Value::Null),
        "incidents": incidents.payload.clone().unwrap_or(Value::Null),
        "event_count": kpi.payload.as_ref().and_then(|v| value_u64(v, "event_count")),
        "unattributed_policy": {
            "separated": true,
            "zero_substitution_forbidden": true,
            "zero_events_is_not_zero_percent": true,
        },
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = overview_repo::fetch_verticals(&state.db, period).await;
        return build_enriched_envelope(
            &state,
            "verticals",
            "/api/v1/overview/verticals",
            &sources,
            payload,
            db_val,
            &[],
            &missing,
        );
    }

    build_envelope(
        &state,
        "verticals",
        "/api/v1/overview/verticals",
        &sources,
        Some(payload),
        &missing,
    )
}
