//! Inline Subscription-Wide Security Shield API for FDAI Console v4 (`/api/v4/subscription-shield/*`).
//!
//! Integrates Choke Point cards and shadow-mode attack-path alerts directly into the
//! existing Governance and Operations Inbox menus without adding a 9th top-level rail menu.
//! Enforces Console UI invariants: quiet neutral card borders (zero colored left/top accent rails),
//! localized semantic dots/badges, `not-measured` honest fallback, and `Cache-Control: no-store`.

use axum::{
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use fdai_domain_core::subscription_security_shield::SHADOW_AUTONOMY_MODE;
use serde_json::{json, Value};

use crate::AppState;

const MAX_AUTH_HEADER_BYTES: usize = 4096;
const EMBEDDED_ATTACK_PATH_CATALOG: &str =
    include_str!("../../../config/subscription-security-attack-paths.json");

fn json_no_store(status: StatusCode, payload: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::VARY, "Authorization"),
        ],
        Json(payload),
    )
        .into_response()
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
    if matches!(res.status, 401 | 403) {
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

async fn handle_overview(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/overview",
        "subscriptions",
    )
    .await
}

async fn handle_choke_points(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/choke-points",
        "choke_points",
    )
    .await
}

async fn handle_inbox_alerts(State(state): State<AppState>, headers: HeaderMap) -> Response {
    proxy_operator_shield(
        &state,
        &headers,
        "/api/v1/operator/security/subscription-shield/inbox-alerts",
        "alerts",
    )
    .await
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
        .route("/api/v4/subscription-shield/catalog", get(handle_catalog))
        .route(
            "/api/v4/subscription-shield/threat-intel/dynamic-rules",
            get(handle_threat_intel_dynamic_rules),
        )
        .route("/api/v4/subscription-shield/overview", get(handle_overview))
        .route(
            "/api/v4/subscription-shield/choke-points",
            get(handle_choke_points),
        )
        .route(
            "/api/v4/subscription-shield/inbox-alerts",
            get(handle_inbox_alerts),
        )
        .route(
            "/api/v4/subscription-shield/hot-causal",
            get(handle_hot_causal),
        )
        .route(
            "/api/v4/subscription-shield/hot-causal/{subscription_id}",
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
    async fn catalog_endpoint_serves_15_signatures_and_enforces_ui_invariants() -> Result<(), String>
    {
        let app = test_app();
        let req = Request::builder()
            .uri("/api/v4/subscription-shield/catalog")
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
        assert_eq!(sig_count, 15);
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

    #[tokio::test]
    async fn offline_operator_returns_not_measured_instead_of_fabricating_zero(
    ) -> Result<(), String> {
        let app = test_app();
        let req = Request::builder()
            .uri("/api/v4/subscription-shield/choke-points")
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
            .uri("/api/v4/subscription-shield/threat-intel/dynamic-rules")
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
            .uri("/api/v4/subscription-shield/threat-intel/dynamic-rules")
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
        assert!(js.contains("fdai-choke-point-card"));
        assert!(js.contains("/api/v4/subscription-shield/choke-points"));
        assert!(js.contains("/api/v4/subscription-shield/threat-intel/dynamic-rules"));
        assert!(js.contains("data-threat-intel-dynamic"));
        assert!(!js.contains("border-left"));
        assert!(!js.contains("border-top-color"));
        assert!(!js.contains("철통방어"));
    }
}
