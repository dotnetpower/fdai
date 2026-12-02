//! Domain 7: 실험실 (`labs`, 6 panels).
//! Owned by the `labs` domain stream.
//! Pure-Rust Axum handlers enforcing `lab-sandbox` isolation, strict input validation,
//! security headers, and `not-measured` fallback without fabricating zeros.

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_domain_core::assurance_twin_core::{simulate_twin_branches, TwinBranchSpec};
use fdai_domain_core::causal_ontology::{
    CausalMechanismKind, CausalPolarity, DynamicalCausalEdge,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use crate::{
    repos::labs as labs_repo,
    upstream::UpstreamOutcome,
    AppState,
};

#[cfg(test)]
const TEMPLATE: &str = crate::template_loader::EMBEDDED_LABS;

const PANELS: [&str; 7] = [
    "labs",
    "aks-commerce",
    "assurance-twin",
    "forecast-learning",
    "conversation-assurance",
    "context-selection-comparisons",
    "agent-gateway",
];

const SANDBOX_SCOPE: &str = "lab-sandbox";
const SCHEMA_VERSION: &str = "v4.labs.1";
const DEFAULT_AKS_SERVICE_ID: &str = "order-fulfillment";
const MAX_REVIEW_KEY_LEN: usize = 128;
const MAX_AUTH_HEADER_LEN: usize = 4096;

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/labs", get(page_labs))
        .route("/api/v4/labs/summary", get(api_labs_summary))
        .route("/api/v4/labs/aks-commerce", get(api_labs_aks_commerce))
        .route("/api/v4/labs/assurance-twin", get(api_labs_assurance_twin))
        .route(
            "/api/v4/labs/assurance-twin/simulate",
            post(api_labs_assurance_twin_simulate),
        )
        .route(
            "/api/v4/labs/forecast-learning",
            get(api_labs_forecast_learning),
        )
        .route(
            "/api/v4/labs/conversation-assurance",
            get(api_labs_conversation_assurance),
        )
        .route(
            "/api/v4/labs/context-comparisons",
            get(api_labs_context_comparisons),
        )
}

#[derive(Debug, Default, Deserialize)]
struct AksCommerceQuery {
    service_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct AssuranceTwinQuery {
    review: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TwinSimulateBranchInput {
    branch_id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    action_type_id: Option<String>,
    do_value: f64,
    #[serde(default)]
    cost_delta_hint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TwinSimulateRequest {
    target_resource: String,
    #[serde(default = "default_sim_scenario_kind")]
    scenario_kind: String,
    #[serde(default)]
    branches: Vec<TwinSimulateBranchInput>,
    #[serde(default)]
    inhibitors: BTreeMap<String, Option<bool>>,
    #[serde(default = "default_sim_steps")]
    steps: usize,
    #[serde(default = "default_sim_damping")]
    damping: f64,
}

fn default_sim_scenario_kind() -> String {
    String::from("scale_capacity")
}

fn default_sim_steps() -> usize {
    24
}

fn default_sim_damping() -> f64 {
    0.6
}

fn lab_isolation_boundary() -> Value {
    json!({
        "dev_only": true,
        "sandbox_scope": SANDBOX_SCOPE,
        "production_subscription_link": "blocked",
        "mutation_authority": "none",
        "side_effects": 0
    })
}

fn lab_modules_catalog() -> Value {
    json!([
        {
            "id": "aks-commerce",
            "api": "/api/v4/labs/aks-commerce",
            "upstream": "/aks-commerce/overview",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "assurance-twin",
            "api": "/api/v4/labs/assurance-twin",
            "upstream": "/assurance-twin/posture",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "forecast-learning",
            "api": "/api/v4/labs/forecast-learning",
            "upstream": "/forecast-learning",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "conversation-assurance",
            "api": "/api/v4/labs/conversation-assurance",
            "upstream": "/conversation-assurance",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "context-selection-comparisons",
            "api": "/api/v4/labs/context-comparisons",
            "upstream": "/context-selection-comparisons",
            "sandbox_scope": SANDBOX_SCOPE
        },
        {
            "id": "agent-gateway",
            "api": "/api/v4/labs/agent-gateway/summary",
            "upstream": "/api/v4/labs/agent-gateway",
            "sandbox_scope": SANDBOX_SCOPE
        }
    ])
}

fn extract_auth(headers: &HeaderMap) -> Option<&str> {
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

fn parse_aks_service_id(raw: Option<&str>) -> Result<&'static str, &'static str> {
    match raw.map(str::trim) {
        None | Some("") | Some("order-fulfillment") => Ok(DEFAULT_AKS_SERVICE_ID),
        Some("catalog-browse") => Ok("catalog-browse"),
        Some(_) => Err("unsupported service_id; allowed values: order-fulfillment, catalog-browse"),
    }
}

fn validate_review_key(raw: &str) -> Result<&str, &'static str> {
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

fn percent_encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let is_unreserved = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~');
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

fn outcome_reason(up: &UpstreamOutcome) -> String {
    if !up.reachable {
        return "operator-service offline or unreachable".to_string();
    }
    match up.status {
        401 | 403 => format!("operator-service unauthenticated or forbidden (HTTP {})", up.status),
        404 | 503 => format!("operator-service projection unavailable (HTTP {})", up.status),
        200 => "operator-service returned non-JSON payload".to_string(),
        code => format!("operator-service returned HTTP {code}"),
    }
}

fn outcome_reason_code(up: &UpstreamOutcome) -> &'static str {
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

fn json_lab_response(status: StatusCode, payload: Value) -> Response {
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

fn build_bad_request_response(panel: &str, endpoint: &str, message: &str) -> Response {
    json_lab_response(
        StatusCode::BAD_REQUEST,
        json!({
            "source": "console-v4-rust",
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

fn build_measured_response_with_source(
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

fn build_measured_response(
    panel: &str,
    endpoint: &str,
    data: Value,
    extra: Vec<(&str, Value)>,
) -> Response {
    build_measured_response_with_source("operator-service", panel, endpoint, data, extra)
}

fn build_not_measured_response(
    state: &AppState,
    panel: &str,
    endpoint: &str,
    up: &UpstreamOutcome,
    extra: Vec<(&str, Value)>,
) -> Response {
    let reason = outcome_reason(up);
    let mut envelope = state.upstream.not_measured_envelope("labs", endpoint, &reason);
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

fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "measured")
}

fn is_empty_json_value(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(arr) => arr.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

fn payload_needs_db_enrichment(panel: &str, payload: &Value) -> bool {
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

async fn proxy_lab_endpoint_with_db<F, Fut>(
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

async fn page_labs(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("labs");
    let html = crate::shell::finalize_v4_html_with_stencil(
        &tpl,
        "labs",
        "labs",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "isolatedSandbox": true,
            "sandboxScope": SANDBOX_SCOPE,
            "schemaVersion": SCHEMA_VERSION,
            "apiBase": "/api/v4/labs"
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

fn merge_db_enrichment(payload: &mut Value, db_val: &Value) {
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

async fn api_labs_summary(State(state): State<AppState>, headers: HeaderMap) -> Response {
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

async fn api_labs_aks_commerce(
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

async fn api_labs_assurance_twin(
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

struct TwinScenarioModel {
    action_type_id: &'static str,
    treatment_node: &'static str,
    outcome_node: &'static str,
    outcome_unit: &'static str,
    minimize_outcome: bool,
    baseline_outcome: f64,
    outcome_scale: f64,
    min_outcome: f64,
    conformal_half_width: f64,
    edges: Vec<DynamicalCausalEdge>,
    initial_state: BTreeMap<String, f64>,
}

fn twin_scenario_model(scenario_kind: &str, blast_hops: usize) -> Option<TwinScenarioModel> {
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

fn validate_sim_target_id(raw: &str) -> Result<&str, &'static str> {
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

async fn api_labs_assurance_twin_simulate(
    State(state): State<AppState>,
    Json(req): Json<TwinSimulateRequest>,
) -> Response {
    let target = match validate_sim_target_id(&req.target_resource) {
        Ok(valid) => valid,
        Err(msg) => {
            return build_bad_request_response(
                "assurance-twin",
                "/api/v4/labs/assurance-twin/simulate",
                msg,
            );
        }
    };

    if req.branches.is_empty() || req.branches.len() > 8 {
        return build_bad_request_response(
            "assurance-twin",
            "/api/v4/labs/assurance-twin/simulate",
            "branches must contain between 1 and 8 scenarios",
        );
    }
    if !(1..=32).contains(&req.steps) || !req.damping.is_finite() || !(0.05..=0.95).contains(&req.damping) {
        return build_bad_request_response(
            "assurance-twin",
            "/api/v4/labs/assurance-twin/simulate",
            "steps must be 1..=32 and damping must be within 0.05..=0.95",
        );
    }

    let blast = if state.db.is_configured() {
        labs_repo::fetch_twin_target_blast_radius(&state.db, target).await
    } else {
        None
    };
    let blast_count = blast.as_ref().map_or(0, |b| b.two_hop_nodes.len());

    let Some(model) = twin_scenario_model(req.scenario_kind.trim(), blast_count) else {
        return build_bad_request_response(
            "assurance-twin",
            "/api/v4/labs/assurance-twin/simulate",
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
                    "/api/v4/labs/assurance-twin/simulate",
                    "each branch_id must be a safe non-empty identifier",
                );
            }
        };
        if !b.do_value.is_finite() || b.do_value.abs() > 100.0 {
            return build_bad_request_response(
                "assurance-twin",
                "/api/v4/labs/assurance-twin/simulate",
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
                "/api/v4/labs/assurance-twin/simulate",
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

    let (ontology_grounding, ontology_rev, target_label, target_type, direct_links, blast_nodes_json) =
        match blast {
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
        "/api/v4/labs/assurance-twin/simulate",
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
                "blast_radius_count": blast_nodes_json.len()
            },
            "blast_radius_nodes": blast_nodes_json,
            "branches": branches_json
        }),
        vec![("execution_authority", json!(false))],
    )
}

async fn api_labs_forecast_learning(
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

async fn api_labs_conversation_assurance(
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

async fn api_labs_context_comparisons(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_router;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn test_state(operator_url: &str) -> AppState {
        let mut st = AppState::from_repo_root(repo_root(), operator_url.to_string());
        st.db = crate::db::DbHandle::from_dsn_opt(None, false);
        st
    }

    fn test_state_with_dsn(operator_url: &str, dsn: &str) -> AppState {
        let mut st = AppState::from_repo_root(repo_root(), operator_url.to_string());
        st.db = crate::db::DbHandle::from_dsn_opt(Some(dsn), false);
        st
    }

    async fn get_raw(app: &Router, uri: &str) -> Option<(StatusCode, HeaderMap, String)> {
        let req = Request::builder().uri(uri).body(Body::empty()).ok()?;
        let resp = app.clone().oneshot(req).await.ok()?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.ok()?.to_bytes();
        let text = String::from_utf8(bytes.to_vec()).ok()?;
        Some((status, headers, text))
    }

    async fn get_json_val(app: &Router, uri: &str) -> Option<(StatusCode, HeaderMap, Value)> {
        let (status, headers, text) = get_raw(app, uri).await?;
        let val = serde_json::from_str::<Value>(&text).ok()?;
        Some((status, headers, val))
    }

    #[test]
    fn labs_panel_ids_match_exact_six_panels() {
        assert_eq!(
            panel_ids(),
            &[
                "labs",
                "aks-commerce",
                "assurance-twin",
                "forecast-learning",
                "conversation-assurance",
                "context-selection-comparisons",
                "agent-gateway",
            ]
        );
    }

    #[test]
    fn labs_percent_encode_preserves_safe_chars_and_escapes_special_bytes() {
        assert_eq!(
            percent_encode_query_component("owner/infra#412?a=1&b=2"),
            "owner%2Finfra%23412%3Fa%3D1%26b%3D2"
        );
        assert_eq!(
            percent_encode_query_component("review-key_1.0~ok"),
            "review-key_1.0~ok"
        );
    }

    #[test]
    fn labs_parse_aks_service_id_and_validate_review_key_enforce_guards() {
        assert_eq!(
            parse_aks_service_id(Some("catalog-browse")),
            Ok("catalog-browse")
        );
        assert_eq!(
            parse_aks_service_id(Some("order-fulfillment")),
            Ok("order-fulfillment")
        );
        assert_eq!(parse_aks_service_id(None), Ok("order-fulfillment"));
        assert!(parse_aks_service_id(Some("../evil?x=1")).is_err());

        assert_eq!(
            validate_review_key("owner/infra#412"),
            Ok("owner/infra#412")
        );
        assert!(validate_review_key("../etc/passwd").is_err());
        assert!(validate_review_key("owner\\infra#1").is_err());
        assert!(validate_review_key("owner\n#1").is_err());
        let too_long = "a".repeat(MAX_REVIEW_KEY_LEN + 1);
        assert!(validate_review_key(&too_long).is_err());
    }

    #[tokio::test]
    async fn labs_page_renders_labs_as_default_panel_with_sandbox_bootstrap() {
        let app = build_router(test_state("http://127.0.0.1:1"));
        let res = get_raw(&app, "/labs").await;
        assert!(res.is_some(), "GET /labs failed");
        if let Some((status, _headers, html)) = res {
            assert_eq!(status, StatusCode::OK);
            assert!(
                html.contains("\"defaultPanel\":\"labs\""),
                "bootstrap defaultPanel must be labs"
            );
            assert!(
                html.contains("\"isolatedSandbox\":true"),
                "bootstrap must mark isolatedSandbox=true"
            );
            assert!(
                html.contains("lab-sandbox"),
                "HTML must declare lab-sandbox isolation boundary"
            );
            assert!(html.contains("data-panel-id=\"labs\""));
            assert!(
                html.contains("id=\"slLiveBoundaryBar\""),
                "/labs template must include #slLiveBoundaryBar for live pulse telemetry"
            );
            assert!(
                html.contains("fdai:live-pulse"),
                "/labs template must subscribe to fdai:live-pulse SSE events"
            );
            assert!(
                html.contains("fdai:data-mode-change"),
                "/labs template must subscribe to fdai:data-mode-change for Live/Sample switching"
            );
            assert!(
                html.contains("fdaiV4Humanize"),
                "/labs template must integrate shared fdaiV4Humanize adapter"
            );
            assert!(
                html.contains("fdaiV4Selection"),
                "/labs template must integrate shared fdaiV4Selection deep-link API"
            );
            assert!(
                html.contains("fdaiV4Shimmer"),
                "/labs template must integrate shared fdaiV4Shimmer for live pulse emphasis"
            );
            assert!(
                html.contains("fdai-svg-live-ring"),
                "/labs template must render fdai-svg-live-ring on active live topology/chart indicators"
            );
            assert!(
                html.contains("id=\"slAksTransTable\""),
                "/labs template must render individual AKS state transition records table"
            );
            assert!(
                html.contains("drawer-tech-details"),
                "/labs template must isolate technical identifiers inside collapsible drawer-tech-details"
            );
            assert!(
                !html.contains(".innerHTML"),
                "/labs template must not assign innerHTML (XSS guard)"
            );
            assert!(
                !html.contains("data-panel-id=\"settings-general\""),
                "/labs template must not mount settings-general as first panel"
            );
            assert!(
                html.contains("<title>FDAI 운영 콘솔 · 실험실</title>"),
                "/labs page title must be standardized to FDAI 운영 콘솔: 실험실"
            );
            let ssr_markup = TEMPLATE.split("<script").next().unwrap_or("");
            for leaked in [
                "lab-run-1126-01",
                "owner/infra#412",
                "Rev #4812",
                "ECE 0.031",
                "turn_8841c",
                "eval-ctx-1125-04",
                "hybrid-vector-v2",
                "복구 19초",
                "8 / 8 (평균 19초)",
                "120문항",
                "94.2% (162 / 172)",
                "4,820 tok",
                "orders-api",
                "compute.vm-scale-set",
                "Pure-Rust",
            ] {
                assert!(
                    !ssr_markup.contains(leaked),
                    "/labs SSR markup must not leak sample literal `{leaked}` in default Live mode"
                );
            }
        }
    }

    #[tokio::test]
    async fn labs_rejects_invalid_service_id_and_unsafe_review_keys_with_400() {
        let app = build_router(test_state("http://127.0.0.1:1"));
        let long_review = "r".repeat(MAX_REVIEW_KEY_LEN + 8);
        let bad_uris = [
            "/api/v4/labs/aks-commerce?service_id=unknown-service".to_string(),
            "/api/v4/labs/assurance-twin?review=..%2Fsecret".to_string(),
            "/api/v4/labs/assurance-twin?review=owner%5Cbad".to_string(),
            format!("/api/v4/labs/assurance-twin?review={long_review}"),
        ];
        for uri in bad_uris {
            let res = get_json_val(&app, &uri).await;
            assert!(res.is_some(), "GET {uri} did not return JSON");
            if let Some((status, headers, body)) = res {
                assert_eq!(status, StatusCode::BAD_REQUEST, "expected 400 on {uri}");
                assert_eq!(body["reason_code"], "invalid_query_parameter");
                assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
                assert_eq!(
                    headers
                        .get("x-fdai-sandbox-scope")
                        .and_then(|v| v.to_str().ok()),
                    Some("lab-sandbox")
                );
                assert_eq!(
                    headers
                        .get(header::CACHE_CONTROL)
                        .and_then(|v| v.to_str().ok()),
                    Some("no-store")
                );
            }
        }
    }

    #[tokio::test]
    async fn labs_all_six_apis_return_not_measured_isolation_and_security_headers_when_offline() {
        let app = build_router(test_state("http://127.0.0.1:1"));
        for (uri, expected_panel) in [
            ("/api/v4/labs/summary", "labs"),
            ("/api/v4/labs/aks-commerce", "aks-commerce"),
            (
                "/api/v4/labs/aks-commerce?service_id=catalog-browse",
                "aks-commerce",
            ),
            ("/api/v4/labs/assurance-twin", "assurance-twin"),
            (
                "/api/v4/labs/assurance-twin?review=owner/infra%23412",
                "assurance-twin",
            ),
            ("/api/v4/labs/forecast-learning", "forecast-learning"),
            (
                "/api/v4/labs/conversation-assurance",
                "conversation-assurance",
            ),
            (
                "/api/v4/labs/context-comparisons",
                "context-selection-comparisons",
            ),
        ] {
            let res = get_json_val(&app, uri).await;
            assert!(res.is_some(), "GET {uri} did not return valid JSON");
            if let Some((status, headers, body)) = res {
                assert_eq!(status, StatusCode::OK, "expected 200 on {uri}");
                assert_eq!(body["domain"], "labs", "domain mismatch on {uri}");
                assert_eq!(body["panel"], expected_panel, "panel mismatch on {uri}");
                assert_eq!(body["schema_version"], SCHEMA_VERSION);
                assert_eq!(
                    body["measurement_state"], "not-measured",
                    "offline upstream must return not-measured on {uri}"
                );
                assert_eq!(body["reason_code"], "upstream_unreachable");
                assert!(
                    body["data"].is_null(),
                    "not-measured response must keep data=null on {uri}"
                );
                assert_eq!(body["isolation"]["dev_only"], true);
                assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
                assert_eq!(body["isolation"]["production_subscription_link"], "blocked");
                assert_eq!(body["isolation"]["mutation_authority"], "none");
                assert_eq!(body["isolation"]["side_effects"], 0);
                assert_eq!(
                    headers
                        .get(header::CACHE_CONTROL)
                        .and_then(|v| v.to_str().ok()),
                    Some("no-store")
                );
                assert_eq!(
                    headers
                        .get(header::X_CONTENT_TYPE_OPTIONS)
                        .and_then(|v| v.to_str().ok()),
                    Some("nosniff")
                );
                assert_eq!(
                    headers
                        .get("x-fdai-sandbox-scope")
                        .and_then(|v| v.to_str().ok()),
                    Some("lab-sandbox")
                );
                assert_eq!(
                    headers
                        .get("x-fdai-mutation-authority")
                        .and_then(|v| v.to_str().ok()),
                    Some("none")
                );
            }
        }
    }

    #[tokio::test]
    async fn labs_all_six_apis_return_measured_when_mock_upstream_responds_200() {
        let mock_upstream = Router::new()
            .route(
                "/system/data-sources",
                get(|| async { Json(json!({ "sources": ["arg", "aks"], "healthy": 2 })) }),
            )
            .route(
                "/aks-commerce/overview",
                get(|Query(q): Query<AksCommerceQuery>| async move {
                    Json(json!({
                        "service_id": q.service_id.unwrap_or_else(|| "order-fulfillment".to_string()),
                        "status": "healthy"
                    }))
                }),
            )
            .route(
                "/assurance-twin/posture",
                get(|| async { Json(json!({ "revision": "graph-rev-4812", "reports": 3 })) }),
            )
            .route(
                "/assurance-twin/reviews",
                get(|| async { Json(json!({ "reviews": [{ "key": "owner/infra#412" }] })) }),
            )
            .route(
                "/assurance-twin/review",
                get(|Query(q): Query<AssuranceTwinQuery>| async move {
                    Json(json!({ "review": q.review, "verdict": "needs_review" }))
                }),
            )
            .route(
                "/forecast-learning",
                get(|| async { Json(json!({ "ece": 0.031, "closure_completeness": 0.942 })) }),
            )
            .route(
                "/conversation-assurance",
                get(|| async { Json(json!({ "total_turns": 120, "hard_zero_fail": 0 })) }),
            )
            .route(
                "/context-selection-comparisons",
                get(|| async { Json(json!({ "evaluations": 16, "omissions": 0 })) }),
            );

        let listener_res = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        assert!(listener_res.is_ok(), "failed to bind ephemeral mock upstream");
        if let Ok(listener) = listener_res {
            let addr_res = listener.local_addr();
            assert!(addr_res.is_ok(), "failed to read mock upstream addr");
            if let Ok(addr) = addr_res {
                let server_handle = tokio::spawn(async move {
                    let _ = axum::serve(listener, mock_upstream).await;
                });

                let app = build_router(test_state(&format!("http://{addr}")));

                let checks = [
                    ("/api/v4/labs/summary", "labs"),
                    (
                        "/api/v4/labs/aks-commerce?service_id=catalog-browse",
                        "aks-commerce",
                    ),
                    (
                        "/api/v4/labs/assurance-twin?review=owner/infra%23412",
                        "assurance-twin",
                    ),
                    ("/api/v4/labs/forecast-learning", "forecast-learning"),
                    (
                        "/api/v4/labs/conversation-assurance",
                        "conversation-assurance",
                    ),
                    (
                        "/api/v4/labs/context-comparisons",
                        "context-selection-comparisons",
                    ),
                ];

                for (uri, expected_panel) in checks {
                    let res = get_json_val(&app, uri).await;
                    assert!(res.is_some(), "GET {uri} failed against mock upstream");
                    if let Some((status, headers, body)) = res {
                        assert_eq!(status, StatusCode::OK, "non-200 on {uri}");
                        assert_eq!(body["source"], "operator-service");
                        assert_eq!(body["schema_version"], SCHEMA_VERSION);
                        assert_eq!(body["panel"], expected_panel);
                        assert_eq!(body["measurement_state"], "measured");
                        assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
                        assert!(!body["data"].is_null(), "measured data null on {uri}");
                        assert_eq!(
                            headers
                                .get("x-fdai-sandbox-scope")
                                .and_then(|v| v.to_str().ok()),
                            Some("lab-sandbox")
                        );
                    }
                }

                if let Some((_, _, aks_body)) =
                    get_json_val(&app, "/api/v4/labs/aks-commerce?service_id=catalog-browse").await
                {
                    assert_eq!(aks_body["service_id"], "catalog-browse");
                    assert_eq!(aks_body["data"]["service_id"], "catalog-browse");
                }
                if let Some((_, _, twin_body)) =
                    get_json_val(&app, "/api/v4/labs/assurance-twin?review=owner/infra%23412").await
                {
                    assert_eq!(twin_body["data"]["posture"]["revision"], "graph-rev-4812");
                    assert_eq!(twin_body["data"]["detail"]["review"], "owner/infra#412");
                    assert_eq!(twin_body["data"]["detail"]["verdict"], "needs_review");
                }

                server_handle.abort();
            }
        }
    }

    #[tokio::test]
    async fn labs_all_six_apis_fall_back_honestly_when_db_dsn_unreachable() {
        let app = build_router(test_state_with_dsn(
            "http://127.0.0.1:1",
            "postgresql://fdai:fdai@127.0.0.1:1/fdai",
        ));
        for (uri, expected_panel) in [
            ("/api/v4/labs/summary", "labs"),
            ("/api/v4/labs/aks-commerce", "aks-commerce"),
            ("/api/v4/labs/assurance-twin", "assurance-twin"),
            ("/api/v4/labs/forecast-learning", "forecast-learning"),
            (
                "/api/v4/labs/conversation-assurance",
                "conversation-assurance",
            ),
            (
                "/api/v4/labs/context-comparisons",
                "context-selection-comparisons",
            ),
        ] {
            let res = get_json_val(&app, uri).await;
            assert!(res.is_some(), "GET {uri} did not return valid JSON");
            if let Some((status, headers, body)) = res {
                assert_eq!(status, StatusCode::OK, "expected 200 on {uri}");
                assert_eq!(body["panel"], expected_panel);
                assert_eq!(body["measurement_state"], "not-measured");
                assert_eq!(body["measurement_status"], "not-measured");
                assert!(body["data"].is_null());
                assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
                assert_eq!(
                    headers
                        .get("x-fdai-sandbox-scope")
                        .and_then(|v| v.to_str().ok()),
                    Some("lab-sandbox")
                );
            }
        }
    }

    #[tokio::test]
    async fn labs_postgres_direct_envelope_preserves_sandbox_isolation_and_status_fields() {
        let resp = build_measured_response_with_source(
            "postgres-direct",
            "labs",
            "/system/data-sources",
            json!({ "measurement_status": "measured", "transition_batch_count": 885 }),
            vec![("panel_count", json!(6))],
        );
        assert_eq!(resp.status(), StatusCode::OK);
        let headers = resp.headers().clone();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map(|c| c.to_bytes())
            .unwrap_or_default();
        let parsed = serde_json::from_slice::<Value>(&bytes).ok();
        assert!(parsed.is_some());
        if let Some(body) = parsed {
            assert_eq!(body["source"], "postgres-direct");
            assert_eq!(body["measurement_state"], "measured");
            assert_eq!(body["measurement_status"], "measured");
            assert_eq!(body["isolation"]["sandbox_scope"], "lab-sandbox");
            assert_eq!(body["isolation"]["mutation_authority"], "none");
            assert_eq!(body["data"]["transition_batch_count"], 885);
            assert_eq!(
                headers
                    .get("x-fdai-sandbox-scope")
                    .and_then(|v| v.to_str().ok()),
                Some("lab-sandbox")
            );
            assert_eq!(
                headers
                    .get("x-fdai-mutation-authority")
                    .and_then(|v| v.to_str().ok()),
                Some("none")
            );
        }
    }

    #[test]
    fn labs_summary_db_enrichment_preserves_upstream_sources_and_fills_module_metrics() {
        let mut upstream = json!({
            "surface": "read-data-sources",
            "sources": [{ "key": "incidents", "availability": "available" }]
        });
        let db_val = json!({
            "source": "postgres-direct",
            "measurement_status": "measured",
            "ontology_resource_count": 2221,
            "transition_batch_count": 885,
            "rule_count": 52,
            "module_metrics": {
                "aks-commerce": { "badge": "전환 35건", "badge_tone": "tone-live" }
            },
            "recent_runs": [{ "run_id": "twin-rev-60" }]
        });
        merge_db_enrichment(&mut upstream, &db_val);
        assert_eq!(upstream["surface"], "read-data-sources");
        assert!(upstream["sources"].is_array());
        assert_eq!(upstream["ontology_resource_count"], 2221);
        assert_eq!(upstream["transition_batch_count"], 885);
        assert_eq!(upstream["module_metrics"]["aks-commerce"]["badge"], "전환 35건");
        assert!(upstream.get("source").is_none());
    }

    #[test]
    fn labs_template_enforces_local_clock_humanizers_and_honest_visuals() {
        let ssr_markup = TEMPLATE.split("<script").next().unwrap_or("");
        let body_markup = ssr_markup.split("<body").nth(1).unwrap_or("");
        assert!(
            body_markup.contains("(KST)"),
            "labs heatmap and time labels must use local KST timezone"
        );
        assert!(
            !body_markup.contains("(UTC+9)"),
            "labs template must standardize on (KST) instead of (UTC+9)"
        );
        assert!(
            !body_markup.contains("((") && !body_markup.contains("))"),
            "labs SSR body markup must not contain double parentheses"
        );
        assert!(
            !TEMPLATE.contains("투명 프로즈"),
            "labs template must not contain awkward translationese"
        );
        for required_id in ["slHmLegend1", "slHmLegend2", "slHmLegend3", "slTwinRawType"] {
            assert!(
                body_markup.contains(&format!("id=\"{required_id}\"")),
                "labs template must include #{required_id}"
            );
        }
        for fn_name in [
            "localClock",
            "ruleId",
            "remediationAction",
            "severity",
            "localizeIsoTimestamps",
        ] {
            assert!(
                TEMPLATE.contains(fn_name),
                "labs template must wire fdaiV4Humanize.{fn_name}"
            );
        }
    }

    #[test]
    fn labs_template_round2_ux_polish_and_shared_primitives_contract() {
        let ssr_markup = TEMPLATE.split("<script").next().unwrap_or("");
        let style_block = ssr_markup
            .split("<style>")
            .nth(1)
            .and_then(|s| s.split("</style>").next())
            .unwrap_or("");
        let body_markup = ssr_markup.split("<body").nth(1).unwrap_or("");

        assert!(
            !ssr_markup.contains("sl-iso-bar"),
            "redundant per-panel .sl-iso-bar must be removed from labs template"
        );
        for required_id in [
            "slIsoSummaryCard",
            "slRunsFilterGroup",
            "slChaosLiveCard",
            "slChaosSwitchSampleBtn",
            "slChaosSampleControls",
            "slSlo1Primary",
            "slSlo2Primary",
            "slTwinSearch",
            "slTwinFilterGroup",
            "slCalCrosshair",
            "slRubricLabel1",
            "slRubricLabel2",
            "slRubricLabel3",
            "slRubricLabel4",
            "slDisputeDetails",
            "slAbDeltaStrip",
            "slAbKpiAcc",
            "slAbKpiTok",
            "slAbKpiMiss",
            "slAbBaseTrack",
            "slAbCandTrack",
        ] {
            assert!(
                body_markup.contains(&format!("id=\"{required_id}\"")),
                "labs template must include #{required_id}"
            );
        }
        for shared_cls in [
            "cs-sticky-aside",
            "cs-diff-line-neutral",
            "cs-track-unmeasured",
            "cs-flow-arrow",
            "cs-subpanel",
        ] {
            assert!(
                TEMPLATE.contains(shared_cls),
                "labs template must use shared CSS primitive .{shared_cls}"
            );
        }
        assert!(
            !body_markup.contains("<details class=\"cs-disclosure\" id=\"slConvAgentDisclosure\" open"),
            "conversation-assurance model summary disclosure must be collapsed by default"
        );
        assert!(
            !style_block.contains("border-left:"),
            "labs scoped CSS must never add left accent borders"
        );
        for line in style_block.lines() {
            let trimmed = line.trim();
            if trimmed.contains("border-top:") {
                assert!(
                    trimmed.contains("var(--cs-hairline"),
                    "labs scoped CSS border-top must be a neutral hairline only, found: {trimmed}"
                );
            }
        }
    }

    #[test]
    fn labs_template_wave1_zero_overlap_typography_and_alignment_contract() {
        let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
        let style_block = ssr
            .split("<style>")
            .nth(1)
            .and_then(|s| s.split("</style>").next())
            .unwrap_or("");

        // R001: collapsed <details> bodies must be display:none and hidden by default to avoid
        // Chromium content-visibility bounding-box overlap with following sections.
        assert!(
            style_block.contains("details:not([open]) > :not(summary)"),
            "collapsed details selector must explicitly hide non-summary children"
        );
        assert!(
            style_block.contains("display: none !important;"),
            "collapsed details rule must use display: none !important"
        );
        assert!(
            ssr.contains("<div class=\"disc-body\" hidden>"),
            "conversation-assurance model disclosure body must start hidden"
        );
        assert!(
            TEMPLATE.contains("function syncDisclosureBodies("),
            "labs script must sync hidden state on details toggle"
        );
        assert!(
            !TEMPLATE.contains("\"티어\""),
            "conversation-assurance Live header must consistently use 단계 instead of 티어"
        );

        // R002/R003/R006/R007: width caps, expanded SVG viewBox, tabular-nums, keep-all.
        for required in [
            "viewBox=\"0 0 580 248\"",
            "#slTwinPrSelect {",
            "max-width: min(360px, 100%);",
            "font-variant-numeric: tabular-nums;",
            "word-break: keep-all;",
            "class=\"sl-table-num\"",
            "function syncTableColumnAlignment(",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 1 hardening contract: {required}"
            );
        }

        // R010: no font-size strictly below 12px anywhere in SSR markup or scoped CSS.
        for line in ssr.lines() {
            let mut rest = line;
            while let Some(idx) = rest.find("font-size:") {
                let after = rest[idx + "font-size:".len()..].trim_start();
                let num_str: String = after
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                if let (Ok(px), true) = (num_str.parse::<f64>(), after[num_str.len()..].starts_with("px")) {
                    assert!(
                        px >= 12.0,
                        "labs template font-size must be >= 12px, found {px}px in: {line}"
                    );
                }
                rest = &rest[idx + "font-size:".len()..];
            }
        }
    }

    #[test]
    fn labs_template_wave2_cognitive_diet_and_heatmap_delegation_contract() {
        let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
        let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

        // R011: Badge diet — use low-noise .cs-status-inline for tables, legends, and cards.
        let ssr_badge_count = body_markup.matches("cs-badge").count();
        assert!(
            ssr_badge_count <= 12,
            "SSR cs-badge count should be drastically trimmed (<=12), found {ssr_badge_count}"
        );
        assert!(
            body_markup.matches("cs-status-inline").count() >= 20,
            "labs SSR must adopt low-noise .cs-status-inline across cards, legends, and summaries"
        );
        assert!(
            TEMPLATE.contains("function makeInlineStatusSpan("),
            "table status cells must use makeInlineStatusSpan"
        );

        // R012: 84-cell forecast heatmap uses delegated role="gridcell" (.sl-hm-cell), never 84 <button>s.
        assert!(
            !TEMPLATE.contains("sl-hm-btn"),
            "forecast heatmap must not use per-cell .sl-hm-btn buttons"
        );
        assert!(
            TEMPLATE.contains("cell.setAttribute(\"role\", \"gridcell\")")
                && TEMPLATE.contains("hmGrid.dataset.slDelegated"),
            "forecast heatmap must use role=gridcell with delegated container listeners"
        );

        // R014: Cap repeated lab-sandbox mentions in SSR chrome.
        let sandbox_mentions = body_markup.matches("lab-sandbox").count();
        assert!(
            (1..=5).contains(&sandbox_mentions),
            "SSR lab-sandbox mentions should be concise (1..=5), found {sandbox_mentions}"
        );

        // R016/R017/R019/R020: progressive table row cap, no dashed SLO border, collapsible AKS tech details, beginner-friendly labels.
        for required in [
            "function applyTableRowCap(",
            "id=\"slRunsMoreBar\"",
            "id=\"slTwinMoreBar\"",
            "id=\"slConvMoreBar\"",
            "id=\"slAbMoreBar\"",
            "id=\"slAksTechDetails\"",
            "예측 +1~2h",
            "변경 사전 검증 · 적용 전/후 정책 비교",
            "기준 정책 (A)",
            "후보 정책 (B)",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 2 contract item: {required}"
            );
        }
        assert!(
            !ssr.contains(".sl-slo-box.is-unmeasured { border-style: dashed; }"),
            "unmeasured SLO card should avoid noisy dashed border"
        );
    }

    #[test]
    fn labs_template_wave3_human_centered_korean_and_zero_jargon_contract() {
        let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
        let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

        // R021-R024: Humanization & redaction helpers wired into display output.
        for fn_name in [
            "function cleanParens(",
            "function redactMachineIds(",
            "function humanizeSlugLabel(",
            "function humanizeDisplayText(",
        ] {
            assert!(
                TEMPLATE.contains(fn_name),
                "labs template must wire Wave 3 helper: {fn_name}"
            );
        }

        // R022/R025/R030: Zero raw ML/DB jargon or English token abbreviations in SSR visible markup.
        for forbidden in [
            "Calibration",
            "(Outbox)",
            "시맨틱 턴",
            "포스처",
            "불변식",
            "평균 입력 tok",
            "평균 출력 tok",
            "Live: 미측정 (not-measured)",
        ] {
            assert!(
                !body_markup.contains(forbidden),
                "labs SSR body must not expose jargon or raw abbreviation: {forbidden}"
            );
        }

        // R027/R030: Operator-friendly, action-oriented labels consistently used across all 6 panels.
        for required in [
            "3단계 안전 장애 모의훈련",
            "Sample 모드에서 장애 모의훈련 체험하기",
            "예측 정확도 검증 곡선",
            "참조 정보 선택 정책 비교 (A/B)",
            "평가 결과 검토 의견 남기기",
            "세션 의견 추가",
            "평균 입력 토큰",
            "평균 출력 토큰",
            "로컬 영구 저장소",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 3 human-centered Korean term: {required}"
            );
        }
    }

    #[test]
    fn labs_template_wave4_perf_debounce_abort_lazy_and_delegation_contract() {
        for required in [
            "function debounce(",
            "debouncedFilterTwin = debounce(",
            "filterConv();",
            "filterAbRows();",
            "function delegateTableRows(",
            "delegateTableRows(\"slRecentRunsTable\"",
            "delegateTableRows(\"slAksSignalTable\"",
            "delegateTableRows(\"slAksTransTable\"",
            "delegateTableRows(\"slTwinPrTable\"",
            "delegateTableRows(\"slConvTable\"",
            "delegateTableRows(\"slAbTable\"",
            "new AbortController()",
            "lastLabPulseSig",
            "pendingPulseWhileHidden",
            "visibilitychange",
            "pendingPanelRender",
            "cachedCalRect",
            "window.requestAnimationFrame(",
            "{ passive: true }",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 4 performance contract: {required}"
            );
        }
        assert!(
            !TEMPLATE.contains("bindRowKeyActivation(tr,"),
            "dynamic table rows must use delegated tbody listeners instead of per-row listeners"
        );
    }

    #[test]
    fn labs_template_wave5_interaction_sort_csv_keyboard_and_race_guard_contract() {
        for required in [
            "data-sortable=\"text\"",
            "data-sortable=\"num\"",
            "aria-sort=\"none\"",
            "function initSortableTables(",
            "function exportTableToCsv(",
            "function csvCellSafe(",
            "id=\"slRunsCsvBtn\"",
            "id=\"slTwinCsvBtn\"",
            "id=\"slConvCsvBtn\"",
            "id=\"slAbCsvBtn\"",
            "id=\"slRunsActiveFilterBtn\"",
            "id=\"slTwinActiveFilterBtn\"",
            "id=\"slConvActiveFilterBtn\"",
            "id=\"slAbActiveFilterBtn\"",
            "id=\"slTwinCopyHashBtn\"",
            "id=\"slDisputeSubmitBtn\"",
            "id=\"slDisputeValidationHint\"",
            "function flashButtonMicroFeedback(",
            "복사됨 ✓",
            "disputeSubmitLocked",
            "chaosStepBusy",
            "LAB_FILTER_STORAGE_KEY",
            "activePanelEpoch",
            "ev.key !== \"Escape\"",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 5 interaction contract: {required}"
            );
        }
    }

    #[test]
    fn labs_template_wave6_drawer_deeplink_journey_and_scope_sync_contract() {
        for required in [
            "data-no-float-open=\"true\"",
            "overscroll-behavior: contain;",
            "id=\"slAksInspector\"",
            "id=\"slAksCopyLinkBtn\"",
            "id=\"slAksOntLink\"",
            "id=\"slTwinRulesLink\"",
            "id=\"slForecastOntLink\"",
            "id=\"slConvModelsLink\"",
            "id=\"slAbModelsLink\"",
            "href=\"/governance/ontology\"",
            "href=\"/governance/rules\"",
            "href=\"/evidence/audit\"",
            "href=\"/settings/models\"",
            "function updateLabChatContext(",
            "function getGlobalSubscriptionFilter(",
            "function syncGlobalSubscriptionScope(",
            "fdai:urlstatechange",
            "Sel.clear(",
            "window.addEventListener(\"popstate\", syncLabFromUrl);",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 6 drawer/deeplink/journey contract: {required}"
            );
        }
    }

    #[test]
    fn labs_template_wave7_charts_heatmap_tokens_and_colorblind_contract() {
        for required in [
            "preserveAspectRatio=\"xMidYMid meet\"",
            "shape-rendering: geometricPrecision;",
            "id=\"slCalCrosshairDot\"",
            "이상적 기준선",
            "id=\"slForecastActiveSource\"",
            "function syncForecastInspectorFocus(",
            "class=\"sl-topo-step-num\"",
            ".sl-hm-cell.hm-0",
            ".sl-hm-cell.hm-fc",
            "corner.textContent = \"KST\";",
            "function formatColorblindDelta(",
            ".sl-token-track.is-deterministic",
            "규칙 처리 (0 토큰)",
            "✓ 규칙 처리 · 0 토큰 (모델 미호출)",
            "• 미수집 (0으로 추정하지 않음)",
            "adv-drawer-head",
            "adv-inline-confirm",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 7 visualization contract: {required}"
            );
        }
        assert!(
            !TEMPLATE.contains("window.confirm("),
            "labs template must use .adv-inline-confirm instead of blocking window.confirm()"
        );
    }

    #[test]
    fn labs_template_wave8_empty_loading_error_stale_and_isolation_contract() {
        for required in [
            "class=\"cs-empty-state\"",
            "id=\"slConvZeroStateCard\"",
            "id=\"slConvSwitchSampleBtn\"",
            "id=\"slApiErrorBanner\"",
            "id=\"slApiRetryBtn\"",
            "id=\"slApiSampleBtn\"",
            "다시 시도",
            "aria-busy",
            "function switchToSampleMode(",
            "function setApiErrorBanner(",
            "function syncLiveFreshnessStale(",
            "동기화 지연 (Stale)",
            "postgres_unreachable",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 8 resilience/empty/stale contract: {required}"
            );
        }
    }

    #[test]
    fn labs_template_wave9_responsive_dark_a11y_motion_and_print_contract() {
        let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
        let style_block = ssr
            .split("<style>")
            .nth(1)
            .and_then(|s| s.split("</style>").next())
            .unwrap_or("");
        for required in [
            "@media (max-width: 1280px)",
            "@media (max-width: 1024px)",
            ":root[data-theme=\"dark\"]",
            "@media (prefers-reduced-motion: reduce)",
            "data-reduced-motion=\"true\"",
            "@media print",
            "break-inside: avoid;",
            "th[data-sortable]:focus-visible",
            "aria-label=\"1단계 에지 로드밸런서 계층 상세 보기\"",
            "aria-label=\"요일 및 시간대별 관측 히트맵 스크롤 영역\"",
            "attributeFilter: [\"data-theme\", \"data-reduced-motion\"]",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 9 responsive/dark/a11y/print contract: {required}"
            );
        }
        assert!(
            !style_block.contains("#fff") && !style_block.contains("#000") && !style_block.contains("rgba("),
            "labs scoped CSS must rely on theme CSS variables without hardcoded hex/rgba colors"
        );
    }

    #[test]
    fn labs_template_wave10_zero_defect_security_shimmer_and_final_lock_contract() {
        let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
        let style_block = ssr
            .split("<style>")
            .nth(1)
            .and_then(|s| s.split("</style>").next())
            .unwrap_or("");
        let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

        // R093/R095/R096: Zero XSS sinks, zero broken links, zero secrets.
        for forbidden in [
            ".innerHTML",
            ".outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "javascript:",
            "href=\"#\"",
            "new Function(",
        ] {
            assert!(
                !TEMPLATE.contains(forbidden),
                "labs template must never contain unsafe or broken construct: {forbidden}"
            );
        }

        // R091/R092/R094/R097: Localized Shimmer, offline/online & stale sync recovery, transparent agent reply, isolation clarity.
        for required in [
            "id=\"slLiveSyncNowBtn\"",
            "function isReducedMotionActive(",
            "window.addEventListener(\"offline\"",
            "window.addEventListener(\"online\"",
            "#fdaiMain .agent-prose",
            "background: transparent;",
            "lab-sandbox",
            "운영 변이 0건",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 10 zero-defect contract: {required}"
            );
        }
        assert!(
            body_markup.contains("class=\"chat-bubble-user\"") && body_markup.contains("class=\"agent-prose\""),
            "conversation-assurance must preserve user neutral bubble + transparent agent reply contract"
        );
        assert!(
            !style_block.contains("border-left:"),
            "labs template must never introduce left colored accent rails"
        );
    }

    #[tokio::test]
    async fn labs_assurance_twin_simulate_executes_cow_branches_with_zero_authority() {
        let app = build_router(test_state("http://127.0.0.1:1"));
        let payload = json!({
            "target_resource": "orders-api",
            "scenario_kind": "scale_capacity",
            "steps": 24,
            "damping": 0.6,
            "inhibitors": { "circuit_breaker": false, "autoscaler_cap": false },
            "branches": [
                { "branch_id": "noop", "label": "현상 유지", "do_value": 0.0 },
                { "branch_id": "branch-a", "label": "보수안 (+1x)", "do_value": 1.0 },
                { "branch_id": "branch-b", "label": "적극안 (+2x)", "do_value": 2.0 }
            ]
        });
        let req = Request::builder()
            .method("POST")
            .uri("/api/v4/labs/assurance-twin/simulate")
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .ok();
        assert!(req.is_some());
        if let Some(request) = req {
            let resp = tower::ServiceExt::oneshot(app, request).await.ok();
            assert!(resp.is_some());
            if let Some(resp) = resp {
                assert_eq!(resp.status(), StatusCode::OK);
                assert_eq!(
                    resp.headers()
                        .get("x-fdai-sandbox-scope")
                        .and_then(|v| v.to_str().ok()),
                    Some("lab-sandbox")
                );
                let bytes = resp
                    .into_body()
                    .collect()
                    .await
                    .map(|c| c.to_bytes())
                    .unwrap_or_default();
                let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                assert_eq!(body["execution_authority"], false);
                assert_eq!(body["data"]["execution_authority"], false);
                assert_eq!(body["data"]["branches"].as_array().map(Vec::len), Some(3));
                assert!(body["data"]["comparison_digest"].as_str().is_some());
                assert_eq!(body["data"]["recommended_branch_id"], "branch-b");
                if let Some(branches) = body["data"]["branches"].as_array() {
                    for b in branches {
                        let pred = b["predicted_outcome"].as_f64().unwrap_or(0.0);
                        assert!(pred >= 25.0, "predicted_outcome must respect physical baseline floor: {pred}");
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn labs_assurance_twin_simulate_rejects_invalid_payloads_with_400() {
        let app = build_router(test_state("http://127.0.0.1:1"));
        let bad = json!({
            "target_resource": "../etc/passwd",
            "scenario_kind": "scale_capacity",
            "branches": [{ "branch_id": "noop", "do_value": 0.0 }]
        });
        let req = Request::builder()
            .method("POST")
            .uri("/api/v4/labs/assurance-twin/simulate")
            .header("content-type", "application/json")
            .body(Body::from(bad.to_string()))
            .ok();
        assert!(req.is_some());
        if let Some(request) = req {
            let resp = tower::ServiceExt::oneshot(app, request).await.ok();
            assert!(resp.is_some());
            if let Some(resp) = resp {
                assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
                assert_eq!(
                    resp.headers()
                        .get("x-fdai-sandbox-scope")
                        .and_then(|v| v.to_str().ok()),
                    Some("lab-sandbox")
                );
            }
        }
    }

    #[test]
    fn labs_template_wave8_domain_refinement_contract() {
        let ssr = TEMPLATE.split("<script").next().unwrap_or(TEMPLATE);
        let style_block = ssr
            .split("<style>")
            .nth(1)
            .and_then(|s| s.split("</style>").next())
            .unwrap_or("");
        let body_markup = ssr.split("<body").nth(1).unwrap_or(ssr);

        // W8-103: SSR cs-badge count must remain <= 12.
        let ssr_badge_count = body_markup.matches("cs-badge").count();
        assert!(
            ssr_badge_count <= 12,
            "Wave 8 SSR cs-badge count must stay <= 12, found {ssr_badge_count}"
        );

        // W8-101: Every non-checkbox <input> in SSR body must declare maxlength.
        let mut rest = body_markup;
        while let Some(idx) = rest.find("<input") {
            let after = &rest[idx..];
            let end = after.find('>').unwrap_or(after.len());
            let tag = &after[..end];
            if !tag.contains("type=\"checkbox\"") {
                assert!(
                    tag.contains("maxlength="),
                    "labs non-checkbox <input> must declare maxlength: {tag}"
                );
            }
            rest = &after[end..];
        }

        // W8-102: Zero em-dash (U+2014) in labs templates, styles, and scripts.
        assert!(
            !TEMPLATE.contains('\u{2014}'),
            "labs template must replace em-dash (U+2014) with plain punctuation"
        );

        // W8-104..W8-109: Motion/a11y, tabular-nums, keyboard row nav, copy chip, reltime, empty-elegant, announce, hit targets.
        for required in [
            "data-fdai-nav-row",
            "fdai-copy-chip",
            "data-fdai-reltime",
            "fdai-empty-elegant",
            "fdaiAnnounce",
            "aria-pressed=\"true\"",
            "aria-pressed=\"false\"",
            "font-variant-numeric: tabular-nums;",
            "min-height: 28px;",
            "pagehide",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "labs template missing Wave 8 refinement contract item: {required}"
            );
        }

        assert!(
            !style_block.contains("dashed"),
            "labs scoped CSS must not use dashed borders"
        );
        assert!(
            !style_block.contains("border-left:"),
            "labs scoped CSS must not add colored left accent rails"
        );
    }
}
