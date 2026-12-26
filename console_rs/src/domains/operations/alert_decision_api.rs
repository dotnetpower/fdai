//! What a person decides about a sign: it is an incident, or it was planned work.
//!
//! The decision is one write on the alert. Core opens the incident of a promoted alert, so an alert
//! has one incident whether a person or the evidence opened it.

use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct AlertDecisionRequest {
    alert_id: String,
    /// `promote` or `expected`.
    decision: String,
    reason: String,
}

fn refusal(status: StatusCode, error: &str) -> Response {
    json_no_store_response(
        status,
        json!({ "recorded": false, "fail_closed": true, "execution_authority": false, "error": error }),
    )
}

pub(super) async fn api_operations_alert_decision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<AlertDecisionRequest>,
) -> Response {
    if let Err(code) = crate::mutation_auth::validate_authorization_header_syntax(&headers) {
        return refusal(StatusCode::BAD_REQUEST, code);
    }
    if crate::mutation_auth::has_non_loopback_browser_origin(&headers) {
        return refusal(StatusCode::FORBIDDEN, "cross_origin_mutation_denied");
    }
    let reason = request.reason.trim();
    if !(5..=500).contains(&reason.chars().count()) || has_disallowed_control_chars(reason) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_reason");
    }
    let disposition = match request.decision.as_str() {
        "promote" => "promoted",
        "expected" => "expected_work",
        _ => return refusal(StatusCode::BAD_REQUEST, "invalid_decision"),
    };
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return refusal(status, code),
    };
    let alert_id = request.alert_id.trim();
    let alert = match ops_repo::read_open_alert(&state.db, alert_id).await {
        Ok(alert) => alert,
        Err((code, error)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            return refusal(status, error);
        }
    };
    if !ops_repo::record_alert_disposition(&state.db, alert_id, alert, &actor, disposition, reason).await {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "alert_not_marked");
    }
    json_no_store_response(
        StatusCode::OK,
        json!({
            "recorded": true,
            "alert_id": alert_id,
            "disposition": disposition,
            "execution_authority": false
        }),
    )
}
