//! Change Management Pure-Rust API (`/api/v4/changes/*`).
//!
//! Integrated inline across the existing 8 top-level Console domains (zero 9th rail menu),
//! backing the 3 minimal subpanels (`change-requests`, `change-calendar`, `change-policies`)
//! plus inline widgets across `overview`, `operations`, `governance`, `evidence`, and `settings`.

use std::collections::BTreeMap;

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_contracts::change_management::{
    ChangeRequestContract, ChangeWindowContract, StandardChangeTemplateContract,
};
use fdai_domain_core::change_management::ChangeGateInputs;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{repos::changes as changes_repo, AppState};

const MAX_AUTH_HEADER_BYTES: usize = 4096;

fn json_no_store(status: StatusCode, payload: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            ),
            (header::VARY, HeaderValue::from_static("Authorization")),
        ],
        Json(payload),
    )
        .into_response()
}

fn validate_auth_header(headers: &HeaderMap) -> Result<(), &'static str> {
    if let Some(val) = headers.get(header::AUTHORIZATION) {
        let bytes = val.as_bytes();
        if bytes.len() > MAX_AUTH_HEADER_BYTES {
            return Err("authorization header exceeds maximum length");
        }
        if bytes.iter().any(|&b| b < 0x20 || b == 0x7f) {
            return Err("authorization header contains forbidden control characters");
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct EvaluateChangeBody {
    pub request: ChangeRequestContract,
    #[serde(default)]
    pub gate_inputs: EvaluateGateInputsDto,
    #[serde(default)]
    pub windows: Vec<ChangeWindowContract>,
    #[serde(default)]
    pub peers: Vec<ChangeRequestContract>,
    #[serde(default)]
    pub dependency_neighbors: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub standard_template: Option<StandardChangeTemplateContract>,
}

#[derive(Debug, Default, Deserialize)]
pub struct EvaluateGateInputsDto {
    #[serde(default)]
    pub policy_what_if_passed: bool,
    #[serde(default)]
    pub policy_what_if_fresh: bool,
    #[serde(default)]
    pub baseline_drift_clear: bool,
    #[serde(default)]
    pub blast_radius_resources: u32,
    #[serde(default)]
    pub blast_radius_limit: u32,
    #[serde(default)]
    pub active_sev1_sev2_incidents: u32,
    #[serde(default)]
    pub has_blocking_conflict: bool,
    #[serde(default)]
    pub in_freeze_window: bool,
    #[serde(default)]
    pub emergency_freeze_override_allowed: bool,
    #[serde(default)]
    pub all_seven_safeguards_ready: bool,
}

pub fn router() -> Router<AppState> {
    Router::new()
        // Permanent redirects if any standalone /changes/* link is visited
        .route(
            "/changes",
            get(|| async { Redirect::permanent("/operations/change-requests") }),
        )
        .route(
            "/changes/calendar",
            get(|| async { Redirect::permanent("/operations/change-calendar") }),
        )
        .route(
            "/changes/policies",
            get(|| async { Redirect::permanent("/governance/change-policies") }),
        )
        // Versioned Pure-Rust REST APIs
        .route("/api/v4/changes/overview", get(api_changes_overview))
        .route("/api/v4/changes/requests", get(api_changes_requests))
        .route("/api/v4/changes/calendar", get(api_changes_calendar))
        .route("/api/v4/changes/policies", get(api_changes_policies))
        .route(
            "/api/v4/changes/unauthorized",
            get(api_changes_unauthorized),
        )
        .route("/api/v4/changes/evaluate", post(api_changes_evaluate))
}

async fn api_changes_overview(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(msg) = validate_auth_header(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let payload = changes_repo::fetch_change_overview(&state.db).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_changes_requests(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(msg) = validate_auth_header(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let payload = changes_repo::fetch_change_requests(&state.db).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_changes_calendar(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(msg) = validate_auth_header(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let payload = changes_repo::fetch_change_calendar(&state.db).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_changes_policies(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(msg) = validate_auth_header(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let payload = changes_repo::fetch_change_policies(&state.db).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_changes_unauthorized(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(msg) = validate_auth_header(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let payload = changes_repo::fetch_unauthorized_changes(&state.db).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_changes_evaluate(
    headers: HeaderMap,
    Json(body): Json<EvaluateChangeBody>,
) -> Response {
    if let Err(msg) = validate_auth_header(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let gate_inputs = ChangeGateInputs {
        policy_what_if_passed: body.gate_inputs.policy_what_if_passed,
        policy_what_if_fresh: body.gate_inputs.policy_what_if_fresh,
        baseline_drift_clear: body.gate_inputs.baseline_drift_clear,
        blast_radius_resources: body.gate_inputs.blast_radius_resources,
        blast_radius_limit: body.gate_inputs.blast_radius_limit,
        active_sev1_sev2_incidents: body.gate_inputs.active_sev1_sev2_incidents,
        has_blocking_conflict: body.gate_inputs.has_blocking_conflict,
        in_freeze_window: body.gate_inputs.in_freeze_window,
        emergency_freeze_override_allowed: body.gate_inputs.emergency_freeze_override_allowed,
        all_seven_safeguards_ready: body.gate_inputs.all_seven_safeguards_ready,
    };
    let payload = changes_repo::evaluate_change_dry_run(
        &body.request,
        &gate_inputs,
        &body.windows,
        &body.peers,
        &body.dependency_neighbors,
        body.standard_template.as_ref(),
        None,
    );
    json_no_store(StatusCode::OK, payload)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::{build_router, db::DbHandle, AppState};

    fn offline_state() -> AppState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut state = AppState::from_repo_root(root, "http://127.0.0.1:1".to_string());
        state.db = DbHandle::from_dsn_opt(None, false);
        state
    }

    #[tokio::test]
    async fn changes_endpoints_preserve_not_measured_and_redirect_standalone_paths() {
        let app = build_router(offline_state());

        for (legacy, target) in [
            ("/changes", "/operations/change-requests"),
            ("/changes/calendar", "/operations/change-calendar"),
            ("/changes/policies", "/governance/change-policies"),
        ] {
            if let Ok(req) = Request::builder().uri(legacy).body(Body::empty()) {
                let Ok(resp) = app.clone().oneshot(req).await;
                assert_eq!(resp.status(), StatusCode::PERMANENT_REDIRECT);
                assert_eq!(
                    resp.headers().get("location").and_then(|v| v.to_str().ok()),
                    Some(target)
                );
            }
        }

        if let Ok(req) = Request::builder()
            .uri("/api/v4/changes/overview")
            .body(Body::empty())
        {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(collected) = resp.into_body().collect().await {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&collected.to_bytes())
                {
                    assert_eq!(val["measurement_status"], "not_measured");
                }
            }
        }
    }

    #[tokio::test]
    async fn changes_evaluate_endpoint_enforces_fail_closed_five_gates() {
        let app = build_router(offline_state());
        let body = serde_json::json!({
            "request": {
                "change_id": "CHG-TEST-01",
                "change_model": "normal",
                "state": "assessed",
                "risk_tier": "A3",
                "promotion_mode": "enforce",
                "target_scope": "sub-prod/rg-api",
                "affected_resources": ["aks-api-01"],
                "summary": "Roll out ingress policy",
                "requested_by": "sre@example.com",
                "planned_start_utc": "2026-11-28T01:00:00Z",
                "planned_end_utc": "2026-11-28T02:00:00Z",
                "rollback_ref": "git:revert/1",
                "idempotency_key": "idem-test-01",
                "evidence_digest": "ev-01",
                "quorum_required": 1,
                "quorum_approved": 0,
                "external_ticket_ref": null
            },
            "gate_inputs": {
                "policy_what_if_passed": true,
                "policy_what_if_fresh": true,
                "baseline_drift_clear": true,
                "blast_radius_resources": 2,
                "blast_radius_limit": 5,
                "active_sev1_sev2_incidents": 1,
                "has_blocking_conflict": false,
                "in_freeze_window": false,
                "emergency_freeze_override_allowed": true,
                "all_seven_safeguards_ready": true
            }
        });
        let req = Request::builder()
            .method("POST")
            .uri("/api/v4/changes/evaluate")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()));
        assert!(req.is_ok());
        if let Ok(req) = req {
            let Ok(resp) = app.oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(collected) = resp.into_body().collect().await {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&collected.to_bytes())
                {
                    assert_eq!(val["evaluation"]["admitted"], false);
                    assert_eq!(val["evaluation"]["outcome"], "hold");
                    assert_eq!(val["evaluation"]["fail_closed"], true);
                }
            }
        }
    }
}
