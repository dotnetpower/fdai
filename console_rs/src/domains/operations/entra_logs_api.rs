//! Entra ID Sign-In & Directory Audit log monitoring HTTP API handlers.
//!
//! Exposes read-only analysis snapshots (`GET /api/v1/operations/entra-logs`) and
//! auth-gated on-demand refresh (`POST /api/v1/operations/entra-logs/refresh`) with
//! strict `Cache-Control: no-store` and Zero-PII enforcement.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;

fn parse_entra_window_param(uri: &Uri) -> &'static str {
    match query_param_value(uri, "window")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "24h" => "24h",
        "30d" => "30d",
        "90d" => "90d",
        _ => "7d",
    }
}

fn parse_entra_mode_param(uri: &Uri) -> &'static str {
    if query_param_value(uri, "mode")
        .unwrap_or_default()
        .eq_ignore_ascii_case("sample")
    {
        "sample"
    } else {
        "live"
    }
}

fn parse_entra_plane_param(uri: &Uri) -> &'static str {
    match query_param_value(uri, "plane")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "entra_signin" => "entra_signin",
        "entra_audit" => "entra_audit",
        _ => "all",
    }
}

fn parse_entra_severity_param(uri: &Uri) -> &'static str {
    match query_param_value(uri, "severity")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "critical" => "critical",
        "high" => "high",
        "medium" => "medium",
        _ => "all",
    }
}

pub(super) async fn api_operations_entra_logs(State(state): State<AppState>, uri: Uri) -> Response {
    let win = parse_entra_window_param(&uri);
    let mode = parse_entra_mode_param(&uri);
    let plane = parse_entra_plane_param(&uri);
    let severity = parse_entra_severity_param(&uri);
    let payload = ops_repo::entra_log_monitor::fetch_entra_log_analysis(
        &state.db, win, mode, plane, severity,
    )
    .await;
    json_no_store_response(StatusCode::OK, payload)
}

pub(super) async fn api_operations_entra_logs_refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let _actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(a) => a,
        Err((status, err)) => {
            return json_no_store_response(
                status,
                json!({ "ok": false, "fail_closed": true, "error": err }),
            );
        }
    };
    let payload = ops_repo::entra_log_monitor::trigger_entra_log_live_refresh(&state.db).await;
    json_no_store_response(StatusCode::OK, payload)
}
