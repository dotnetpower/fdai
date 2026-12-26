//! SRP submodule `part1_panel_ids` split from `labs`.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_LABS;

pub(super) const PANELS: [&str; 14] = [
    "labs",
    "aks-commerce",
    "assurance-twin",
    "forecast-learning",
    "conversation-assurance",
    "context-selection-comparisons",
    "agent-gateway",
    "threat-map",
    "components-overview",
    "components-drawer",
    "components-actions",
    "components-data",
    "components-chat",
    "components-visuals",
];

pub(super) const SANDBOX_SCOPE: &str = "lab-sandbox";
pub(super) const SCHEMA_VERSION: &str = "v4.labs.1";
pub(super) const DEFAULT_AKS_SERVICE_ID: &str = "order-fulfillment";
pub(super) const MAX_REVIEW_KEY_LEN: usize = 128;
pub(super) const MAX_AUTH_HEADER_LEN: usize = 4096;

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/labs", get(page_labs))
        .route(
            "/labs/labs",
            get(|| async { axum::response::Redirect::permanent("/labs") }),
        )
        .route("/api/v1/labs/summary", get(api_labs_summary))
        .route("/api/v1/labs/aks-commerce", get(api_labs_aks_commerce))
        .route("/api/v1/labs/assurance-twin", get(api_labs_assurance_twin))
        .route(
            "/api/v1/labs/assurance-twin/simulate",
            post(api_labs_assurance_twin_simulate),
        )
        .route(
            "/api/v1/labs/forecast-learning",
            get(api_labs_forecast_learning),
        )
        .route(
            "/api/v1/labs/conversation-assurance",
            get(api_labs_conversation_assurance),
        )
        .route(
            "/api/v1/labs/context-comparisons",
            get(api_labs_context_comparisons),
        )
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct AksCommerceQuery {
    pub(super) service_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct AssuranceTwinQuery {
    pub(super) review: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TwinSimulateBranchInput {
    pub(super) branch_id: String,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) action_type_id: Option<String>,
    pub(super) do_value: f64,
    #[serde(default)]
    pub(super) cost_delta_hint: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TwinSimulateRequest {
    pub(super) target_resource: String,
    #[serde(default = "default_sim_scenario_kind")]
    pub(super) scenario_kind: String,
    #[serde(default)]
    pub(super) branches: Vec<TwinSimulateBranchInput>,
    #[serde(default)]
    pub(super) inhibitors: BTreeMap<String, Option<bool>>,
    #[serde(default = "default_sim_steps")]
    pub(super) steps: usize,
    #[serde(default = "default_sim_damping")]
    pub(super) damping: f64,
}

pub(super) fn default_sim_scenario_kind() -> String {
    String::from("scale_capacity")
}

pub(super) fn default_sim_steps() -> usize {
    24
}

pub(super) fn default_sim_damping() -> f64 {
    0.6
}

pub(super) fn lab_isolation_boundary() -> Value {
    json!({
        "dev_only": true,
        "sandbox_scope": SANDBOX_SCOPE,
        "production_subscription_link": "blocked",
        "mutation_authority": "none",
        "side_effects": 0
    })
}

pub(super) fn lab_modules_catalog() -> Value {
    json!([
        {
            "id": "aks-commerce",
            "api": "/api/v1/labs/aks-commerce",
            "upstream": "/aks-commerce/overview",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "assurance-twin",
            "api": "/api/v1/labs/assurance-twin",
            "upstream": "/assurance-twin/posture",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "forecast-learning",
            "api": "/api/v1/labs/forecast-learning",
            "upstream": "/forecast-learning",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "conversation-assurance",
            "api": "/api/v1/labs/conversation-assurance",
            "upstream": "/conversation-assurance",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "context-selection-comparisons",
            "api": "/api/v1/labs/context-comparisons",
            "upstream": "/context-selection-comparisons",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "agent-gateway",
            "api": "/api/v1/labs/agent-gateway/summary",
            "upstream": "/api/v1/labs/agent-gateway",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "threat-map",
            "api": "/api/v1/operations/threat-map",
            "upstream": "/api/v1/operations/threat-map",
            "sandbox_scope": SANDBOX_SCOPE
        }
    ])
}

pub(super) fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?
        .trim();
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_LEN {
        return None;
    }
    if raw.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return None;
    }
    Some(raw)
}

pub(super) fn parse_aks_service_id(raw: Option<&str>) -> Result<&'static str, &'static str> {
    match raw.map(str::trim) {
        None | Some("") | Some("order-fulfillment") => Ok(DEFAULT_AKS_SERVICE_ID),
        Some("catalog-browse") => Ok("catalog-browse"),
        Some(_) => Err("unsupported service_id; allowed values: order-fulfillment, catalog-browse"),
    }
}

pub(super) fn validate_review_key(raw: &str) -> Result<&str, &'static str> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_REVIEW_KEY_LEN {
        return Err("review key exceeds maximum length of 128 bytes");
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err("review key contains disallowed control characters");
    }
    if trimmed.contains("..") || trimmed.contains('\\') {
        return Err("review key contains disallowed path traversal sequence");
    }
    Ok(trimmed)
}

pub(super) fn percent_encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    out
}

pub(super) fn outcome_reason(up: &UpstreamOutcome) -> String {
    if !up.reachable {
        return "operator-service offline or unreachable".to_string();
    }
    match up.status {
        401 | 403 => format!(
            "operator-service unauthenticated or forbidden (HTTP {})",
            up.status
        ),
        404 | 503 => format!(
            "operator-service projection unavailable (HTTP {})",
            up.status
        ),
        200 => "operator-service returned non-JSON payload".to_string(),
        code => format!("operator-service returned HTTP {code}"),
    }
}

pub(super) fn outcome_reason_code(up: &UpstreamOutcome) -> &'static str {
    if !up.reachable {
        return "upstream_unreachable";
    }
    match up.status {
        401 | 403 => "upstream_unauthenticated",
        404 | 503 => "projection_unavailable",
        200 => "invalid_upstream_json",
        _ => "upstream_http_error",
    }
}

pub(super) fn json_lab_response(status: StatusCode, payload: Value) -> Response {
    let mut resp = (status, Json(payload)).into_response();
    let headers = resp.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-fdai-sandbox-scope"),
        HeaderValue::from_static(SANDBOX_SCOPE),
    );
    headers.insert(
        HeaderName::from_static("x-fdai-mutation-authority"),
        HeaderValue::from_static("none"),
    );
    // Keep canonical casing marker in documentation and tests: X-FDAI-Sandbox-Scope
    resp
}

pub(super) fn build_bad_request_response(panel: &str, endpoint: &str, message: &str) -> Response {
    json_lab_response(
        StatusCode::BAD_REQUEST,
        json!({
            "source": "console-v1-rust",
            "schema_version": SCHEMA_VERSION,
            "domain": "labs",
            "panel": panel,
            "endpoint": endpoint,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "reason_code": "invalid_query_parameter",
            "reason": message,
            "isolation": lab_isolation_boundary(),
            "data": Value::Null
        }),
    )
}

pub(super) fn build_measured_response_with_source(
    source: &str,
    panel: &str,
    endpoint: &str,
    data: Value,
    extra: Vec<(&str, Value)>,
) -> Response {
    let mut obj = Map::new();
    obj.insert("source".to_string(), json!(source));
    obj.insert("schema_version".to_string(), json!(SCHEMA_VERSION));
    obj.insert("domain".to_string(), json!("labs"));
    obj.insert("panel".to_string(), json!(panel));
    obj.insert("endpoint".to_string(), json!(endpoint));
    obj.insert("measurement_state".to_string(), json!("measured"));
    obj.insert("measurement_status".to_string(), json!("measured"));
    obj.insert("isolation".to_string(), lab_isolation_boundary());
    for (k, v) in extra {
        obj.insert(k.to_string(), v);
    }
    obj.insert("data".to_string(), data);
    json_lab_response(StatusCode::OK, Value::Object(obj))
}

pub(super) fn build_measured_response(
    panel: &str,
    endpoint: &str,
    data: Value,
    extra: Vec<(&str, Value)>,
) -> Response {
    build_measured_response_with_source("operator-service", panel, endpoint, data, extra)
}

pub(super) fn build_not_measured_response(
    state: &AppState,
    panel: &str,
    endpoint: &str,
    up: &UpstreamOutcome,
    extra: Vec<(&str, Value)>,
) -> Response {
    let reason = outcome_reason(up);
    let mut envelope = state
        .upstream
        .not_measured_envelope("labs", endpoint, &reason);
    if let Value::Object(ref mut obj) = envelope {
        obj.insert("schema_version".to_string(), json!(SCHEMA_VERSION));
        obj.insert("panel".to_string(), json!(panel));
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("reason_code".to_string(), json!(outcome_reason_code(up)));
        obj.insert("isolation".to_string(), lab_isolation_boundary());
        obj.insert("upstream_reachable".to_string(), json!(up.reachable));
        obj.insert("upstream_status".to_string(), json!(up.status));
        for (k, v) in extra {
            obj.insert(k.to_string(), v);
        }
    }
    json_lab_response(StatusCode::OK, envelope)
}

pub(super) fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "measured")
}

pub(super) fn is_empty_json_value(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(arr) => arr.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

pub(super) fn payload_needs_db_enrichment(panel: &str, payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return true;
    };
    if obj.is_empty() {
        return true;
    }
    match panel {
        "aks-commerce" => {
            obj.get("topology_nodes").is_none_or(is_empty_json_value)
                || (obj.get("signals").is_none_or(is_empty_json_value)
                    && obj.get("transitions").is_none_or(is_empty_json_value))
        }
        "forecast-learning" => {
            obj.get("summary").is_none_or(is_empty_json_value)
                || (obj.get("calibration_bins").is_none_or(is_empty_json_value)
                    && obj.get("outcomes").is_none_or(is_empty_json_value))
        }
        "conversation-assurance" => {
            obj.get("cases").is_none_or(is_empty_json_value)
                && obj.get("agent_summary").is_none_or(is_empty_json_value)
        }
        "context-selection-comparisons" => obj.get("comparisons").is_none_or(is_empty_json_value),
        _ => false,
    }
}

pub(super) async fn proxy_lab_endpoint_with_db<F, Fut>(
    state: &AppState,
    headers: &HeaderMap,
    panel: &str,
    endpoint: &str,
    extra: Vec<(&str, Value)>,
    db_fallback: F,
) -> Response
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Value>,
{
    let auth = extract_auth(headers);
    let up = state.upstream.get_json(endpoint, auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            if state.db.is_configured() && payload_needs_db_enrichment(panel, &payload) {
                let db_val = db_fallback().await;
                if is_db_measured(&db_val) {
                    merge_db_enrichment(&mut payload, &db_val);
                }
            }
            return build_measured_response(panel, endpoint, payload, extra);
        }
    }
    if state.db.is_configured() {
        let db_val = db_fallback().await;
        if is_db_measured(&db_val) {
            return build_measured_response_with_source(
                "postgres-direct",
                panel,
                endpoint,
                db_val,
                extra,
            );
        }
    }
    build_not_measured_response(state, panel, endpoint, &up, extra)
}

pub(super) async fn page_labs(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("labs");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "labs",
        "labs",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "isolatedSandbox": true,
            "sandboxScope": SANDBOX_SCOPE,
            "schemaVersion": SCHEMA_VERSION,
            "apiBase": "/api/v1/labs"
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

pub(super) fn merge_db_enrichment(payload: &mut Value, db_val: &Value) {
    if let (Some(dst), Some(src)) = (payload.as_object_mut(), db_val.as_object()) {
        for (k, v) in src {
            if k == "source" || k == "measurement_status" {
                continue;
            }
            let should_fill = match dst.get(k) {
                None => true,
                Some(existing) => is_empty_json_value(existing) && !is_empty_json_value(v),
            };
            if should_fill {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
}

pub(super) async fn api_labs_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let extra = vec![
        ("panel_count", json!(PANELS.len())),
        ("modules", lab_modules_catalog()),
    ];
    let up = state.upstream.get_json("/system/data-sources", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let needs_db_enrichment = state.db.is_configured()
                && payload
                    .get("module_metrics")
                    .and_then(Value::as_object)
                    .is_none();
            if needs_db_enrichment {
                let db_val = labs_repo::fetch_labs_summary(&state.db).await;
                if is_db_measured(&db_val) {
                    merge_db_enrichment(&mut payload, &db_val);
                }
            }
            return build_measured_response("labs", "/system/data-sources", payload, extra);
        }
    }
    if state.db.is_configured() {
        let db_val = labs_repo::fetch_labs_summary(&state.db).await;
        if is_db_measured(&db_val) {
            return build_measured_response_with_source(
                "postgres-direct",
                "labs",
                "/system/data-sources",
                db_val,
                extra,
            );
        }
    }
    build_not_measured_response(&state, "labs", "/system/data-sources", &up, extra)
}

pub(super) async fn api_labs_aks_commerce(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AksCommerceQuery>,
) -> Response {
    let service_id = match parse_aks_service_id(query.service_id.as_deref()) {
        Ok(id) => id,
        Err(msg) => {
            return build_bad_request_response("aks-commerce", "/aks-commerce/overview", msg);
        }
    };
    let endpoint = format!("/aks-commerce/overview?service_id={service_id}");
    proxy_lab_endpoint_with_db(
        &state,
        &headers,
        "aks-commerce",
        &endpoint,
        vec![
            ("service_id", json!(service_id)),
            (
                "supported_services",
                json!(["order-fulfillment", "catalog-browse"]),
            ),
        ],
        || labs_repo::fetch_aks_commerce(&state.db, service_id),
    )
    .await
}

pub(super) async fn api_labs_assurance_twin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AssuranceTwinQuery>,
) -> Response {
    let auth = extract_auth(&headers);
    let review_key = match query.review.as_deref() {
        Some(raw) if !raw.trim().is_empty() => match validate_review_key(raw) {
            Ok(valid) => Some(valid),
            Err(msg) => {
                return build_bad_request_response("assurance-twin", "/assurance-twin/review", msg);
            }
        },
        _ => None,
    };

    let (posture_up, reviews_up) = tokio::join!(
        state.upstream.get_json("/assurance-twin/posture", auth),
        state.upstream.get_json("/assurance-twin/reviews", auth),
    );

    let detail_up = match review_key {
        Some(key) => {
            let encoded = percent_encode_query_component(key);
            let path = format!("/assurance-twin/review?review={encoded}");
            Some((path.clone(), state.upstream.get_json(&path, auth).await))
        }
        None => None,
    };

    let mut posture_data = if posture_up.reachable && posture_up.status == 200 {
        posture_up.payload.clone()
    } else {
        None
    };
    let mut reviews_data = if reviews_up.reachable && reviews_up.status == 200 {
        reviews_up.payload.clone()
    } else {
        None
    };
    let mut detail_data = detail_up.as_ref().and_then(|(_, outcome)| {
        if outcome.reachable && outcome.status == 200 {
            outcome.payload.clone()
        } else {
            None
        }
    });

    if posture_data.is_some() || reviews_data.is_some() || detail_data.is_some() {
        let missing_any = posture_data.is_none()
            || reviews_data.as_ref().is_none_or(is_empty_json_value)
            || (review_key.is_some() && detail_data.is_none());
        if missing_any && state.db.is_configured() {
            let db_val = labs_repo::fetch_assurance_twin(&state.db, review_key).await;
            if is_db_measured(&db_val) {
                if posture_data.is_none() {
                    if let Some(p) = db_val.get("posture").filter(|v| !is_empty_json_value(v)) {
                        posture_data = Some(p.clone());
                    }
                }
                if reviews_data.as_ref().is_none_or(is_empty_json_value) {
                    if let Some(r) = db_val.get("reviews").filter(|v| !is_empty_json_value(v)) {
                        reviews_data = Some(r.clone());
                    }
                }
                if review_key.is_some() && detail_data.is_none() {
                    if let Some(d) = db_val.get("detail").filter(|v| !is_empty_json_value(v)) {
                        detail_data = Some(d.clone());
                    }
                }
            }
        }
        let mut partial_gaps = Vec::new();
        if posture_data.is_none() {
            partial_gaps.push(json!({
                "surface": "posture",
                "endpoint": "/assurance-twin/posture",
                "status": posture_up.status,
                "reason_code": outcome_reason_code(&posture_up),
                "reason": outcome_reason(&posture_up)
            }));
        }
        if reviews_data.is_none() {
            partial_gaps.push(json!({
                "surface": "reviews",
                "endpoint": "/assurance-twin/reviews",
                "status": reviews_up.status,
                "reason_code": outcome_reason_code(&reviews_up),
                "reason": outcome_reason(&reviews_up)
            }));
        }
        if let Some((path, ref outcome)) = detail_up {
            if detail_data.is_none() {
                partial_gaps.push(json!({
                    "surface": "detail",
                    "endpoint": path,
                    "status": outcome.status,
                    "reason_code": outcome_reason_code(outcome),
                    "reason": outcome_reason(outcome)
                }));
            }
        }

        return build_measured_response(
            "assurance-twin",
            "/assurance-twin/posture",
            json!({
                "posture": posture_data,
                "reviews": reviews_data,
                "detail": detail_data
            }),
            vec![
                ("review_key", json!(review_key)),
                ("partial_gaps", Value::Array(partial_gaps)),
            ],
        );
    }

    if state.db.is_configured() {
        let db_val = labs_repo::fetch_assurance_twin(&state.db, review_key).await;
        if is_db_measured(&db_val) {
            return build_measured_response_with_source(
                "postgres-direct",
                "assurance-twin",
                "/assurance-twin/posture",
                db_val,
                vec![
                    ("review_key", json!(review_key)),
                    ("partial_gaps", json!([])),
                ],
            );
        }
    }

    build_not_measured_response(
        &state,
        "assurance-twin",
        "/assurance-twin/posture",
        &posture_up,
        vec![("review_key", json!(review_key))],
    )
}

pub(super) struct TwinScenarioModel {
    pub(super) action_type_id: &'static str,
    pub(super) treatment_node: &'static str,
    pub(super) outcome_node: &'static str,
    pub(super) outcome_unit: &'static str,
    pub(super) minimize_outcome: bool,
    pub(super) baseline_outcome: f64,
    pub(super) outcome_scale: f64,
    pub(super) min_outcome: f64,
    pub(super) conformal_half_width: f64,
    pub(super) edges: Vec<DynamicalCausalEdge>,
    pub(super) initial_state: BTreeMap<String, f64>,
}

pub(super) fn twin_scenario_model(
    scenario_kind: &str,
    blast_hops: usize,
) -> Option<TwinScenarioModel> {
    let blast_factor = 1.0 + (blast_hops.min(12) as f64 * 0.04);
    match scenario_kind {
        "scale_capacity" => {
            let edges = vec![
                DynamicalCausalEdge {
                    from: String::from("capacity_delta"),
                    to: String::from("queue_pressure"),
                    weight: 0.72,
                    polarity: CausalPolarity::Inhibitory,
                    mechanism: CausalMechanismKind::PiecewiseSaturation {
                        threshold: 2.0,
                        knee_gain: 0.35,
                    },
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("autoscaler_cap")],
                },
                DynamicalCausalEdge {
                    from: String::from("queue_pressure"),
                    to: String::from("p95_latency_ms"),
                    weight: (0.85 * blast_factor).min(2.0),
                    polarity: CausalPolarity::Excitatory,
                    mechanism: CausalMechanismKind::Linear,
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("circuit_breaker")],
                },
                DynamicalCausalEdge {
                    from: String::from("p95_latency_ms"),
                    to: String::from("queue_pressure"),
                    weight: 0.05,
                    polarity: CausalPolarity::Excitatory,
                    mechanism: CausalMechanismKind::Linear,
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("circuit_breaker")],
                },
            ];
            let mut init = BTreeMap::new();
            init.insert(String::from("capacity_delta"), 0.0);
            init.insert(String::from("queue_pressure"), 0.0);
            init.insert(String::from("p95_latency_ms"), 0.0);
            Some(TwinScenarioModel {
                action_type_id: "action.capacity.scale_pool",
                treatment_node: "capacity_delta",
                outcome_node: "p95_latency_ms",
                outcome_unit: "ms",
                minimize_outcome: true,
                baseline_outcome: 185.0,
                outcome_scale: 42.0,
                min_outcome: 25.0,
                conformal_half_width: 14.0,
                edges,
                initial_state: init,
            })
        }
        "network_policy" => {
            let edges = vec![
                DynamicalCausalEdge {
                    from: String::from("egress_openness"),
                    to: String::from("policy_exposure_score"),
                    weight: (2.2 * blast_factor).min(9.5),
                    polarity: CausalPolarity::Excitatory,
                    mechanism: CausalMechanismKind::ThresholdBreaker { trip_point: 0.5 },
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("policy_guard")],
                },
                DynamicalCausalEdge {
                    from: String::from("policy_exposure_score"),
                    to: String::from("blast_risk_index"),
                    weight: 0.85,
                    polarity: CausalPolarity::Excitatory,
                    mechanism: CausalMechanismKind::Linear,
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("policy_guard")],
                },
            ];
            let mut init = BTreeMap::new();
            init.insert(String::from("egress_openness"), 0.0);
            init.insert(String::from("policy_exposure_score"), 0.0);
            init.insert(String::from("blast_risk_index"), 0.0);
            Some(TwinScenarioModel {
                action_type_id: "action.network.policy_change",
                treatment_node: "egress_openness",
                outcome_node: "blast_risk_index",
                outcome_unit: "pts",
                minimize_outcome: true,
                baseline_outcome: 15.0,
                outcome_scale: 12.0,
                min_outcome: 5.0,
                conformal_half_width: 4.5,
                edges,
                initial_state: init,
            })
        }
        "region_failover" => {
            let edges = vec![
                DynamicalCausalEdge {
                    from: String::from("standby_readiness"),
                    to: String::from("failover_rto_sec"),
                    weight: (1.6 * blast_factor).min(9.5),
                    polarity: CausalPolarity::Inhibitory,
                    mechanism: CausalMechanismKind::PiecewiseSaturation {
                        threshold: 2.5,
                        knee_gain: 0.4,
                    },
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("circuit_breaker")],
                },
                DynamicalCausalEdge {
                    from: String::from("failover_rto_sec"),
                    to: String::from("standby_readiness"),
                    weight: 0.02,
                    polarity: CausalPolarity::Homeostatic,
                    mechanism: CausalMechanismKind::Linear,
                    lag_steps: 1,
                    unless_inhibitors: vec![],
                },
            ];
            let mut init = BTreeMap::new();
            init.insert(String::from("standby_readiness"), 0.0);
            init.insert(String::from("failover_rto_sec"), 0.0);
            Some(TwinScenarioModel {
                action_type_id: "action.dr.region_failover_rehearsal",
                treatment_node: "standby_readiness",
                outcome_node: "failover_rto_sec",
                outcome_unit: "s",
                minimize_outcome: true,
                baseline_outcome: 240.0,
                outcome_scale: 35.0,
                min_outcome: 15.0,
                conformal_half_width: 18.0,
                edges,
                initial_state: init,
            })
        }
        "cost_sku_rightsize" => {
            let edges = vec![
                DynamicalCausalEdge {
                    from: String::from("sku_reduction_tier"),
                    to: String::from("headroom_stress"),
                    weight: (0.65 * blast_factor).min(3.0),
                    polarity: CausalPolarity::Excitatory,
                    mechanism: CausalMechanismKind::PiecewiseSaturation {
                        threshold: 1.5,
                        knee_gain: 1.8,
                    },
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("autoscaler_cap")],
                },
                DynamicalCausalEdge {
                    from: String::from("headroom_stress"),
                    to: String::from("p95_latency_ms"),
                    weight: 1.8,
                    polarity: CausalPolarity::Excitatory,
                    mechanism: CausalMechanismKind::QueueingKingman {
                        capacity_ceiling: 3.2,
                    },
                    lag_steps: 1,
                    unless_inhibitors: vec![String::from("circuit_breaker")],
                },
            ];
            let mut init = BTreeMap::new();
            init.insert(String::from("sku_reduction_tier"), 0.0);
            init.insert(String::from("headroom_stress"), 0.0);
            init.insert(String::from("p95_latency_ms"), 0.0);
            Some(TwinScenarioModel {
                action_type_id: "action.cost.rightsize_sku",
                treatment_node: "sku_reduction_tier",
                outcome_node: "p95_latency_ms",
                outcome_unit: "ms",
                minimize_outcome: true,
                baseline_outcome: 120.0,
                outcome_scale: 24.0,
                min_outcome: 40.0,
                conformal_half_width: 12.0,
                edges,
                initial_state: init,
            })
        }
        _ => None,
    }
}

pub(super) fn validate_sim_target_id(raw: &str) -> Result<&str, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("target_resource must not be empty");
    }
    if trimmed.len() > 512 {
        return Err("target_resource exceeds maximum length of 512 bytes");
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err("target_resource contains disallowed control characters");
    }
    if trimmed.contains("..") || trimmed.contains('\\') {
        return Err("target_resource contains disallowed path traversal sequence");
    }
    Ok(trimmed)
}

pub(super) async fn api_labs_assurance_twin_simulate(
    State(state): State<AppState>,
    Json(req): Json<TwinSimulateRequest>,
) -> Response {
    let target = match validate_sim_target_id(&req.target_resource) {
        Ok(valid) => valid,
        Err(msg) => {
            return build_bad_request_response(
                "assurance-twin",
                "/api/v1/labs/assurance-twin/simulate",
                msg,
            );
        }
    };

    if req.branches.is_empty() || req.branches.len() > 8 {
        return build_bad_request_response(
            "assurance-twin",
            "/api/v1/labs/assurance-twin/simulate",
            "branches must contain between 1 and 8 scenarios",
        );
    }
    if !(1..=32).contains(&req.steps)
        || !req.damping.is_finite()
        || !(0.05..=0.95).contains(&req.damping)
    {
        return build_bad_request_response(
            "assurance-twin",
            "/api/v1/labs/assurance-twin/simulate",
            "steps must be 1..=32 and damping must be within 0.05..=0.95",
        );
    }

    let blast = if state.db.is_configured() {
        labs_repo::fetch_twin_target_blast_radius(&state.db, target).await
    } else {
        None
    };
    let blast_count = blast.as_ref().map_or(0, |b| b.total_affected);

    let Some(model) = twin_scenario_model(req.scenario_kind.trim(), blast_count) else {
        return build_bad_request_response(
            "assurance-twin",
            "/api/v1/labs/assurance-twin/simulate",
            "unsupported scenario_kind; allowed: scale_capacity, network_policy, region_failover, cost_sku_rightsize",
        );
    };

    let mut specs = Vec::with_capacity(req.branches.len());
    let mut branch_meta: BTreeMap<String, (String, f64, Option<String>)> = BTreeMap::new();
    for b in &req.branches {
        let bid = match validate_review_key(&b.branch_id) {
            Ok(v) if !v.is_empty() => v.to_string(),
            _ => {
                return build_bad_request_response(
                    "assurance-twin",
                    "/api/v1/labs/assurance-twin/simulate",
                    "each branch_id must be a safe non-empty identifier",
                );
            }
        };
        if !b.do_value.is_finite() || b.do_value.abs() > 100.0 {
            return build_bad_request_response(
                "assurance-twin",
                "/api/v1/labs/assurance-twin/simulate",
                "branch do_value must be finite and within -100..=100",
            );
        }
        let action_id = b
            .action_type_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 96)
            .unwrap_or(model.action_type_id)
            .to_string();
        let label = b
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&bid)
            .to_string();
        branch_meta.insert(bid.clone(), (label, b.do_value, b.cost_delta_hint.clone()));
        specs.push(TwinBranchSpec {
            branch_id: bid,
            action_type_id: action_id,
            treatment_node: String::from(model.treatment_node),
            do_value: b.do_value,
            outcome_node: String::from(model.outcome_node),
        });
    }

    let report = match simulate_twin_branches(
        &model.edges,
        &model.initial_state,
        &specs,
        &req.inhibitors,
        req.steps,
        req.damping,
        model.conformal_half_width / model.outcome_scale,
        0.90,
        model.minimize_outcome,
    ) {
        Ok(rep) => rep,
        Err(err) => {
            return build_bad_request_response(
                "assurance-twin",
                "/api/v1/labs/assurance-twin/simulate",
                err,
            );
        }
    };

    let branches_json: Vec<Value> = report
        .branches
        .iter()
        .map(|o| {
            let (label, do_val, cost_hint) = branch_meta
                .get(&o.branch_id)
                .cloned()
                .unwrap_or_else(|| (o.branch_id.clone(), 0.0, None));
            let is_recommended = report
                .recommended_branch_id
                .as_deref()
                .is_some_and(|rec| rec == o.branch_id);
            let safety_status = if !o.converged {
                "unstable"
            } else if o.uncertain_edges > 0 {
                "needs_review"
            } else if is_recommended {
                "recommended"
            } else {
                "evaluated"
            };
            let phys_pred = (model.baseline_outcome + o.predicted_outcome * model.outcome_scale)
                .max(model.min_outcome);
            let phys_low = (phys_pred - model.conformal_half_width).max(model.min_outcome);
            let phys_high = phys_pred + model.conformal_half_width;
            json!({
                "branch_id": o.branch_id,
                "label": label,
                "action_type_id": o.action_type_id,
                "do_value": do_val,
                "predicted_outcome": (phys_pred * 10.0).round() / 10.0,
                "conformal_lower": (phys_low * 10.0).round() / 10.0,
                "conformal_upper": (phys_high * 10.0).round() / 10.0,
                "target_coverage": o.conformal_interval.target_coverage,
                "outcome_unit": model.outcome_unit,
                "converged": o.converged,
                "steps_executed": o.steps_executed,
                "inhibited_edges": o.inhibited_edges,
                "uncertain_edges": o.uncertain_edges,
                "safety_status": safety_status,
                "cost_delta": cost_hint.unwrap_or_else(|| String::from("미측정 (단가 미수집)")),
                "scenario_digest": o.scenario_digest
            })
        })
        .collect();

    let (
        ontology_grounding,
        ontology_rev,
        target_label,
        target_type,
        direct_links,
        blast_nodes_json,
    ) = match blast {
        Some(b) => {
            let nodes: Vec<Value> = b
                .two_hop_nodes
                .iter()
                .map(|n| {
                    json!({
                        "id": n.id,
                        "label": n.label,
                        "resource_type": n.resource_type,
                        "hop": n.hop,
                        "via_link": n.via_link
                    })
                })
                .collect();
            (
                "measured_postgres_ontology",
                format!("ontology-rev-{}", b.ontology_revision),
                b.target_label,
                b.target_resource_type,
                Some(b.direct_links),
                nodes,
            )
        }
        None => (
            "sandbox_structural_model",
            String::from("not-measured"),
            target.to_string(),
            String::from("SandboxTarget"),
            None,
            Vec::new(),
        ),
    };

    let source = if ontology_grounding == "measured_postgres_ontology" {
        "fdai-domain-core+postgres-ontology"
    } else {
        "fdai-domain-core"
    };

    build_measured_response_with_source(
        source,
        "assurance-twin",
        "/api/v1/labs/assurance-twin/simulate",
        json!({
            "execution_authority": report.execution_authority,
            "scenario_kind": req.scenario_kind,
            "action_type_id": model.action_type_id,
            "treatment_node": model.treatment_node,
            "outcome_node": model.outcome_node,
            "outcome_unit": model.outcome_unit,
            "objective": report.objective,
            "recommended_branch_id": report.recommended_branch_id,
            "comparison_digest": report.comparison_digest,
            "fidelity_status": "shadow_uncalibrated",
            "ontology_grounding": ontology_grounding,
            "ontology_revision": ontology_rev,
            "target": {
                "id": target,
                "label": target_label,
                "resource_type": target_type,
                "direct_links": direct_links,
                "blast_radius_count": blast_count,
                "blast_radius_shown": blast_nodes_json.len()
            },
            "blast_radius_nodes": blast_nodes_json,
            "branches": branches_json
        }),
        vec![("execution_authority", json!(false))],
    )
}

pub(super) async fn api_labs_forecast_learning(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    proxy_lab_endpoint_with_db(
        &state,
        &headers,
        "forecast-learning",
        "/forecast-learning",
        vec![],
        || labs_repo::fetch_forecast_learning(&state.db),
    )
    .await
}

pub(super) async fn api_labs_conversation_assurance(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    proxy_lab_endpoint_with_db(
        &state,
        &headers,
        "conversation-assurance",
        "/conversation-assurance",
        vec![],
        || labs_repo::fetch_conversation_assurance(&state.db),
    )
    .await
}

pub(super) async fn api_labs_context_comparisons(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    proxy_lab_endpoint_with_db(
        &state,
        &headers,
        "context-selection-comparisons",
        "/context-selection-comparisons",
        vec![],
        || labs_repo::fetch_context_comparisons(&state.db),
    )
    .await
}
