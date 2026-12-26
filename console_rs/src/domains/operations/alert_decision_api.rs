//! What a person decides about a sign: it is an incident, or it was planned work.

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

fn clip(text: &str, max: usize) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect()
}

/// The incident that a promoted alert opens. The key names the episode of the alert, so a repeated
/// request of the same person for that episode opens no second incident.
fn incident_of(alert: &Value, alert_id: &str, reason: &str) -> CreateIncidentRequest {
    let text = |keys: &[&str]| {
        keys.iter()
            .filter_map(|key| alert.get(*key).and_then(Value::as_str))
            .map(str::trim)
            .find(|value| !value.is_empty())
            .unwrap_or("")
            .to_string()
    };
    let title = text(&["vector", "title"]);
    let resource = text(&["resource", "resource_ref"]);
    let name = resource.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let severity = text(&["severity"]).to_ascii_lowercase();
    let subscription = text(&["subscription"]);
    let since = text(&["first_detected_at", "detected_at"]);
    let is_security = ops_repo::is_security_alert(&text(&["category", "alert_kind"]));
    let episode = fdai_contracts::digest::sha256_hex_raw(format!("{alert_id}|{since}").as_bytes());
    CreateIncidentRequest {
        title: if title.chars().count() < 5 { format!("Alert {alert_id}") } else { clip(&title, 160) },
        severity: if matches!(severity.as_str(), "critical" | "high" | "medium" | "low") {
            severity
        } else {
            String::from("high")
        },
        subscription: if is_safe_path_segment(&subscription) {
            subscription
        } else {
            String::from("unattributed")
        },
        resource: if name.chars().count() < 2 { format!("alert {alert_id}") } else { clip(name, 120) },
        vertical: String::from(if is_security { "security" } else { "sre" }),
        summary: clip(
            &format!("Promoted from alert {alert_id}. {} Reason: {reason}", text(&["observation"])),
            2000,
        ),
        idempotency_key: Some(format!("alert-{}", &episode[..32])),
    }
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
    let is_promotion = match request.decision.as_str() {
        "promote" => true,
        "expected" => false,
        _ => return refusal(StatusCode::BAD_REQUEST, "invalid_decision"),
    };
    let actor = match validated_bearer_actor(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return refusal(status, code),
    };
    let alert_id = request.alert_id.trim();
    // Reads the alert and checks that it can be written, before an incident exists.
    let alert = match ops_repo::read_open_alert(&state.db, alert_id).await {
        Ok(alert) => alert,
        Err((code, error)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            return refusal(status, error);
        }
    };

    let mut incident_id = Value::Null;
    if is_promotion {
        let created = api_operations_create_incident(
            State(state.clone()),
            headers,
            Json(incident_of(&alert, alert_id, reason)),
        )
        .await;
        if created.status() != StatusCode::CREATED {
            return created;
        }
        if let Ok(body) = fdai_http_runtime::axum::body::to_bytes(created.into_body(), 1 << 20).await {
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            incident_id = ["/data/incident_id", "/data/id", "/incident_id", "/id"]
                .iter()
                .find_map(|field| body.pointer(field).filter(|id| id.is_string()))
                .cloned()
                .unwrap_or(Value::Null);
        }
    }
    let disposition = if is_promotion { "promoted" } else { "expected_work" };
    let marked = ops_repo::record_alert_disposition(
        &state.db, alert_id, alert, &actor, disposition, reason, &incident_id,
    )
    .await;
    if !is_promotion && !marked {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "alert_not_marked");
    }
    json_no_store_response(
        StatusCode::OK,
        json!({
            "recorded": true,
            "alert_id": alert_id,
            "disposition": disposition,
            "incident_id": incident_id,
            // The incident exists even when the alert could not be marked. A retry marks it.
            "alert_marked": marked,
            "execution_authority": false
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_alert_episode_opens_one_incident() {
        let alert = |since: &str| {
            json!({
                "vector": "Key Vault deleted", "severity": "critical", "category": "fdai.mon.al-25",
                "resource": "scope-a/providers/Microsoft.KeyVault/vaults/kv-1",
                "subscription": "scope-a", "observation": "deleted\nby someone",
                "first_detected_at": since, "detected_at": "2026-12-20T00:00:00Z"
            })
        };
        let first = incident_of(&alert("2026-12-19T00:00:00Z"), "a1", "not planned");
        assert_eq!((first.vertical.as_str(), first.resource.as_str()), ("security", "kv-1"));
        assert!(!has_disallowed_control_chars(&first.summary));
        assert!(is_safe_path_segment(first.idempotency_key.as_deref().unwrap()));
        let again = incident_of(&alert("2026-12-19T00:00:00Z"), "a1", "not planned");
        let later = incident_of(&alert("2026-12-20T00:00:00Z"), "a1", "not planned");
        assert_eq!(first.idempotency_key, again.idempotency_key);
        assert_ne!(first.idempotency_key, later.idempotency_key);
    }

    #[test]
    fn an_alert_with_missing_facts_still_makes_a_valid_incident() {
        let incident = incident_of(&json!({}), "a1", "not planned");
        assert_eq!(incident.subscription, "unattributed");
        assert_eq!((incident.severity.as_str(), incident.vertical.as_str()), ("high", "sre"));
        assert!(incident.title.len() >= 5 && incident.resource.len() >= 2 && incident.summary.len() >= 10);
    }
}
