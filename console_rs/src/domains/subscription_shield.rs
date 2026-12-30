// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Inline Subscription-Wide Security Shield API for FDAI Console v1 (`/api/v1/subscription-shield/*`).
//!
//! Integrates Choke Point cards and shadow-mode attack-path alerts directly into the
//! existing Governance and Operations Inbox menus without adding a 9th top-level rail menu.
//! Enforces Console UI invariants: quiet neutral card borders (zero colored left/top accent rails),
//! localized semantic dots/badges, `not-measured` honest fallback, and `Cache-Control: no-store`.

use axum::{
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_domain_core::subscription_security_shield::SHADOW_AUTONOMY_MODE;
use serde_json::{json, Value};

use crate::AppState;

const MAX_AUTH_HEADER_BYTES: usize = 4096;
const EMBEDDED_ATTACK_PATH_CATALOG: &str =
    include_str!("../../../config/subscription-security-attack-paths.json");

fn json_no_store(status: StatusCode, payload: Value) -> Response {
    fdai_http_runtime::json_no_store(status, payload)
}

fn extract_validated_auth(headers: &HeaderMap) -> Result<Option<&str>, &'static str> {
    let Some(val) = headers.get(header::AUTHORIZATION) else {
        return Ok(None);
    };
    let bytes = val.as_bytes();
    if bytes.len() > MAX_AUTH_HEADER_BYTES {
        return Err("authorization header exceeds maximum length");
    }
    if bytes.iter().any(|&b| b < 0x20 || b == 0x7f) {
        return Err("authorization header contains forbidden control characters");
    }
    let s = val
        .to_str()
        .map_err(|_| "authorization header must be valid UTF-8")?;
    Ok(Some(s))
}

/// Canonical component-first card design specification for Choke Point & Attack-Path widgets
/// embedded inside Governance and Operations Inbox (no colored left/top accent borders).
#[must_use]
pub fn choke_point_card_ui_contract() -> Value {
    json!({
        "component_id": "fdai-choke-point-card-v1",
        "owner_domains": ["governance", "operations"],
        "adds_top_level_rail_menu": false,
        "border_style": "quiet-neutral-1px",
        "colored_left_accent_border": false,
        "colored_top_accent_border": false,
        "severity_indicator": "localized-semantic-dot-and-badge",
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true
    })
}

async fn handle_catalog(headers: HeaderMap) -> Response {
    if let Err(msg) = extract_validated_auth(&headers) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let catalog: Value = serde_json::from_str(EMBEDDED_ATTACK_PATH_CATALOG)
        .unwrap_or_else(|_| json!({ "error": "catalog_unavailable" }));
    json_no_store(
        StatusCode::OK,
        json!({
            "catalog": catalog,
            "threat_signature_catalog": fdai_domain_core::subscription_security_shield::threat_catalog_summary_json(),
            "ui_contract": choke_point_card_ui_contract(),
        }),
    )
}

async fn proxy_operator_shield(
    state: &AppState,
    headers: &HeaderMap,
    operator_path: &str,
    empty_key: &str,
) -> Response {
    let auth = match extract_validated_auth(headers) {
        Ok(a) => a,
        Err(msg) => return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    };
    let res = state.upstream.get_json(operator_path, auth).await;
    if res.reachable && (200..300).contains(&res.status) {
        if let Some(body) = res.payload {
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "operator-service",
                    "data": body,
                    "ui_contract": choke_point_card_ui_contract(),
                }),
            );
        }
    }
    if auth.is_some() && matches!(res.status, 401 | 403) {
        return json_no_store(
            StatusCode::from_u16(res.status).unwrap_or(StatusCode::UNAUTHORIZED),
            json!({
                "error": "operator-service authentication or RBAC authorization required",
                "measurement_status": "not-measured",
            }),
        );
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-fallback",
            "measurement_status": "not-measured",
            "reason": "operator-service subscription shield projection unavailable or not yet collected",
            empty_key: [],
            "ui_contract": choke_point_card_ui_contract(),
        }),
    )
}

fn is_measured_shield_payload(body: &Value, empty_key: &str) -> bool {
    let status = body
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("");
    if status == "not-measured" {
        return false;
    }
    if empty_key == "subscriptions" {
        return status == "measured"
            && body
                .get("subscriptions")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());
    }
    status == "measured"
        || body
            .get(empty_key)
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
}

async fn proxy_operator_shield_with_db_fallback(
    state: &AppState,
    headers: &HeaderMap,
    operator_path: &str,
    empty_key: &str,
) -> Response {
    let auth = match extract_validated_auth(headers) {
        Ok(a) => a,
        Err(msg) => return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    };
    let res = state.upstream.get_json(operator_path, auth).await;
    if res.reachable && (200..300).contains(&res.status) {
        if let Some(body) = res.payload {
            if is_measured_shield_payload(&body, empty_key) || !state.db.is_configured() {
                return json_no_store(
                    StatusCode::OK,
                    json!({
                        "source": "operator-service",
                        "data": body,
                        "ui_contract": choke_point_card_ui_contract(),
                    }),
                );
            }
        }
    } else if auth.is_some() && matches!(res.status, 401 | 403) {
        return json_no_store(
            StatusCode::from_u16(res.status).unwrap_or(StatusCode::UNAUTHORIZED),
            json!({
                "error": "operator-service authentication or RBAC authorization required",
                "measurement_status": "not-measured",
            }),
        );
    }

    if state.db.is_configured() {
        let proj = crate::domains::governance::load_live_subscription_shield_cached(&state.db).await;
        if proj.get("measurement_status").and_then(Value::as_str) == Some("measured") {
            let db_data = match empty_key {
                "choke_points" => json!({
                    "measurement_status": "measured",
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                    "requires_hil_approval": true,
                    "choke_point_count": proj["choke_point_count"],
                    "choke_points": proj.get("choke_points").cloned().unwrap_or_else(|| json!([])),
                }),
                "alerts" => json!({
                    "measurement_status": "measured",
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                    "requires_hil_approval": true,
                    "alert_count": proj["alert_count"],
                    "alerts": proj.get("alerts").cloned().unwrap_or_else(|| json!([])),
                }),
                _ => proj,
            };
            return json_no_store(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "data": db_data,
                    "ui_contract": choke_point_card_ui_contract(),
                }),
            );
        }
    }

    json_no_store(
        StatusCode::OK,
        json!({
            "source": "console-fallback",
            "measurement_status": "not-measured",
            "reason": "operator-service subscription shield projection unavailable or not yet collected",
            empty_key: [],
            "ui_contract": choke_point_card_ui_contract(),
        }),
    )
}

async fn handle_overview(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield_with_db_fallback(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/overview",
        "subscriptions",
    )
    .await
}

async fn handle_choke_points(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield_with_db_fallback(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/choke-points",
        "choke_points",
    )
    .await
}

async fn handle_inbox_alerts(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield_with_db_fallback(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/inbox-alerts",
        "alerts",
    )
    .await
}

async fn handle_inbox_alert_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let auth = match extract_validated_auth(&headers) {
        Ok(a) => a,
        Err(msg) => return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    };
    let op_token = match headers.get("x-fdai-operator-token") {
        Some(raw) => {
            let bytes = raw.as_bytes();
            if bytes.len() > 512 || bytes.iter().any(|&b| b < 0x20 || b == 0x7f) {
                return json_no_store(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid operator token header" }),
                );
            }
            raw.to_str()
                .ok()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        }
        None => None,
    };
    if auth.is_none() && op_token.is_none() {
        return json_no_store(
            StatusCode::UNAUTHORIZED,
            json!({
                "error": "authentication_required",
                "message": "Authorization or operator token header is required for inbox alert actions."
            }),
        );
    }
    let mut extra_hdrs: Vec<(&str, &str)> = Vec::new();
    if let Some(tok) = op_token {
        extra_hdrs.push(("x-fdai-operator-token", tok));
    }
    let res = state
        .upstream
        .post_json_with_headers(
            "/api/v1/operator/security/subscription-shield/inbox-alerts/action",
            body,
            auth,
            &extra_hdrs,
        )
        .await;
    if res.reachable {
        let status = StatusCode::from_u16(res.status).unwrap_or(StatusCode::BAD_GATEWAY);
        let payload = res.payload.unwrap_or_else(|| {
            json!({
                "error": "operator_empty_response",
                "status": res.status
            })
        });
        return json_no_store(status, payload);
    }
    json_no_store(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({
            "error": "operator_service_unavailable",
            "message": "operator-service inbox alert action endpoint is unreachable."
        }),
    )
}

fn is_valid_sub_id(sub_id: &str) -> bool {
    let s = sub_id.trim();
    !s.is_empty()
        && s.len() <= 128
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

async fn handle_hot_causal(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/hot-causal",
        "subscriptions",
    )
    .await
}

async fn handle_hot_causal_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(subscription_id): AxumPath<String>,
) -> Response {
    if !is_valid_sub_id(&subscription_id) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id" }),
        );
    }
    let path = format!(
        "/api/v1/operator/security/subscription-shield/hot-causal/{}",
        subscription_id.trim()
    );
    proxy_operator_shield(&state, &headers, &path, "report").await
}

async fn handle_threat_intel_dynamic_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    proxy_operator_shield(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules",
        "rules",
    )
    .await
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/subscription-shield/catalog", get(handle_catalog))
        .route(
            "/api/v1/subscription-shield/threat-intel/dynamic-rules",
            get(handle_threat_intel_dynamic_rules),
        )
        .route("/api/v1/subscription-shield/overview", get(handle_overview))
        .route(
            "/api/v1/subscription-shield/choke-points",
            get(handle_choke_points),
        )
        .route(
            "/api/v1/subscription-shield/inbox-alerts",
            get(handle_inbox_alerts),
        )
        .route(
            "/api/v1/subscription-shield/inbox-alerts/action",
            post(handle_inbox_alert_action),
        )
        .route(
            "/api/v1/subscription-shield/hot-causal",
            get(handle_hot_causal),
        )
        .route(
            "/api/v1/subscription-shield/hot-causal/{subscription_id}",
            get(handle_hot_causal_detail),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn test_app() -> Router {
        let state = AppState::from_repo_root(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map_or_else(|| PathBuf::from("."), PathBuf::from),
            String::from("http://127.0.0.1:1"),
        );
        router().with_state(state)
    }

    #[tokio::test]
    async fn catalog_endpoint_serves_30_signatures_and_enforces_ui_invariants() -> Result<(), String>
    {
        let app = test_app();
        let req = Request::builder()
            .uri("/api/v1/subscription-shield/catalog")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let sig_count = body
            .pointer("/catalog/signatures")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(sig_count, 30);
        assert_eq!(
            body.pointer("/ui_contract/colored_left_accent_border"),
            Some(&Value::Bool(false))
        );
        assert_eq!(
            body.pointer("/ui_contract/colored_top_accent_border"),
            Some(&Value::Bool(false))
        );
        assert_eq!(
            body.pointer("/ui_contract/adds_top_level_rail_menu"),
            Some(&Value::Bool(false))
        );
        Ok(())
    }

    #[test]
    fn unmeasured_operator_shield_triggers_db_fallback() {
        assert!(!is_measured_shield_payload(
            &json!({"measurement_status": "not-measured", "subscriptions": []}),
            "subscriptions"
        ));
        assert!(!is_measured_shield_payload(
            &json!({"measurement_status": "measured", "subscriptions": []}),
            "subscriptions"
        ));
        assert!(is_measured_shield_payload(
            &json!({"measurement_status": "measured", "subscriptions": [{"id": "s1"}]}),
            "subscriptions"
        ));
        assert!(!is_measured_shield_payload(
            &json!({"measurement_status": "not-measured", "choke_points": []}),
            "choke_points"
        ));
        assert!(is_measured_shield_payload(
            &json!({"measurement_status": "measured", "choke_points": []}),
            "choke_points"
        ));
    }

    #[tokio::test]
    async fn offline_operator_returns_not_measured_instead_of_fabricating_zero(
    ) -> Result<(), String> {
        let app = test_app();
        let req = Request::builder()
            .uri("/api/v1/subscription-shield/choke-points")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            body.get("measurement_status").and_then(Value::as_str),
            Some("not-measured")
        );
        Ok(())
    }

    #[tokio::test]
    async fn offline_threat_intel_dynamic_rules_returns_honest_not_measured() -> Result<(), String>
    {
        let app = test_app();
        let req = Request::builder()
            .uri("/api/v1/subscription-shield/threat-intel/dynamic-rules")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            body.get("measurement_status").and_then(Value::as_str),
            Some("not-measured")
        );
        assert_eq!(
            body.pointer("/ui_contract/adds_top_level_rail_menu"),
            Some(&Value::Bool(false))
        );
        Ok(())
    }

    #[tokio::test]
    async fn online_3tier_threat_intel_dynamic_rules_proxies_measured_operator_payload(
    ) -> Result<(), String> {
        let mock_operator = Router::new().route(
            "/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules",
            get(|| async {
                Json(json!({
                    "measurement_status": "measured",
                    "count": 1,
                    "rules": [{
                        "pattern_id": "ti-cve-2026-77101",
                        "status": "active",
                        "severity": "high"
                    }],
                    "active_hot_cves": { "CVE-2026-77101": 1_900_000_000_000_i64 }
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_operator).await;
        });

        let state = AppState::from_repo_root(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map_or_else(|| PathBuf::from("."), PathBuf::from),
            format!("http://{addr}"),
        );
        let app = router().with_state(state);
        let req = Request::builder()
            .uri("/api/v1/subscription-shield/threat-intel/dynamic-rules")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            body.get("source").and_then(Value::as_str),
            Some("operator-service")
        );
        assert_eq!(
            body.pointer("/data/measurement_status")
                .and_then(Value::as_str),
            Some("measured")
        );
        assert_eq!(
            body.pointer("/data/rules/0/pattern_id")
                .and_then(Value::as_str),
            Some("ti-cve-2026-77101")
        );
        assert_eq!(
            body.pointer("/ui_contract/colored_left_accent_border"),
            Some(&Value::Bool(false))
        );
        Ok(())
    }

    #[test]
    fn inline_widget_asset_forbids_colored_left_or_top_accent_borders() {
        let js = crate::assets::SUBSCRIPTION_SHIELD_INLINE_JS;
        assert!(js.contains("/api/v1/subscription-shield/choke-points"));
        assert!(js.contains("/api/v1/subscription-shield/threat-intel/dynamic-rules"));
        assert!(js.contains("data-shield-extra"));
        assert!(!js.contains("border-left"));
        assert!(!js.contains("border-top-color"));
        assert!(!js.contains("철통방어"));
    }

    #[tokio::test]
    async fn inbox_alert_action_proxy_fails_closed_without_auth_and_forwards_operator_verdicts()
    -> Result<(), String> {
        use tower::ServiceExt;

        let mock_op = Router::new().route(
            "/api/v1/operator/security/subscription-shield/inbox-alerts/action",
            post(|Json(body): Json<Value>| async move {
                if body.get("dedup_key").and_then(Value::as_str) == Some("inv:SILENT:sub-1") {
                    return (
                        StatusCode::CONFLICT,
                        Json(json!({ "error": "locked_constitutional_floor_cannot_be_snoozed" })),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "action": body.get("action").cloned().unwrap_or(Value::Null) })),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_op).await;
        });

        let state = AppState::from_repo_root(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map_or_else(|| PathBuf::from("."), PathBuf::from),
            format!("http://{addr}"),
        );
        let app = router().with_state(state);

        // 1. Unauthenticated caller fails closed (401)
        let unauth = Request::builder()
            .method("POST")
            .uri("/api/v1/subscription-shield/inbox-alerts/action")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "subscription_id": "sub-1", "dedup_key": "k1", "action": "ack" }).to_string(),
            ))
            .map_err(|e| e.to_string())?;
        let Ok(resp_unauth) = app.clone().oneshot(unauth).await;
        assert_eq!(resp_unauth.status(), StatusCode::UNAUTHORIZED);

        // 2. Authenticated snooze of constitutional floor propagates 409 fail-closed
        let conflict = Request::builder()
            .method("POST")
            .uri("/api/v1/subscription-shield/inbox-alerts/action")
            .header("x-fdai-operator-token", "test-op-token-123456")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "subscription_id": "sub-1", "dedup_key": "inv:SILENT:sub-1", "action": "snooze" })
                    .to_string(),
            ))
            .map_err(|e| e.to_string())?;
        let Ok(resp_conflict) = app.clone().oneshot(conflict).await;
        assert_eq!(resp_conflict.status(), StatusCode::CONFLICT);

        // 3. Authenticated ack propagates 200 OK
        let ok_req = Request::builder()
            .method("POST")
            .uri("/api/v1/subscription-shield/inbox-alerts/action")
            .header("x-fdai-operator-token", "test-op-token-123456")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "subscription_id": "sub-1", "dedup_key": "k1", "action": "ack" }).to_string(),
            ))
            .map_err(|e| e.to_string())?;
        let Ok(resp_ok) = app.oneshot(ok_req).await;
        assert_eq!(resp_ok.status(), StatusCode::OK);

        srv.abort();
        Ok(())
    }

    #[tokio::test]
    async fn upstream_401_falls_back_when_no_auth_header_and_preserves_401_when_auth_sent(
    ) -> Result<(), String> {
        let mock_operator = Router::new().route(
            "/api/v1/operator/security/subscription-shield/overview",
            get(|| async {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "unauthorized" })),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_operator).await;
        });

        let mut state = AppState::from_repo_root(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map_or_else(|| PathBuf::from("."), PathBuf::from),
            format!("http://{addr}"),
        );
        state.db = crate::db::DbHandle::from_dsn_opt(None, false);
        let app = router().with_state(state);

        // 1. Anonymous loopback request falls through cleanly to honest not-measured (no 401 spam).
        let anon_req = Request::builder()
            .uri("/api/v1/subscription-shield/overview")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(anon_resp) = app.clone().oneshot(anon_req).await;
        assert_eq!(anon_resp.status(), StatusCode::OK);
        let anon_bytes = to_bytes(anon_resp.into_body(), 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let anon_body: Value = serde_json::from_slice(&anon_bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            anon_body.get("measurement_status").and_then(Value::as_str),
            Some("not-measured")
        );

        // 2. Explicit Authorization header rejected by upstream preserves 401 fail-closed.
        let authed_req = Request::builder()
            .uri("/api/v1/subscription-shield/overview")
            .header(header::AUTHORIZATION, "Bearer invalid-token")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(authed_resp) = app.oneshot(authed_req).await;
        assert_eq!(authed_resp.status(), StatusCode::UNAUTHORIZED);

        srv.abort();
        Ok(())
    }
}
