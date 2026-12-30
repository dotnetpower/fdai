// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure alert intake status BFF (`/api/v1/operations/mandatory-monitoring-alert-intake`).
//!
//! Read-only. Core owns the status (`/api/v1/mandatory-monitoring/alert-intake`); this handler
//! forwards an allowlist of fields and adds copyable Terraform settings. It creates nothing in
//! Azure, and accepts and returns no secret.

use super::mandatory_readiness_api::{
    core_client, fetch_core_document, CoreServiceTokens, CoreUnavailable,
};
use super::*;
use crate::upstream::UpstreamClient;

const CORE_ALERT_INTAKE_PATH: &str = "/api/v1/mandatory-monitoring/alert-intake";

const MAX_TEXT_CHARS: usize = 300;

/// Everything the card may show. A field Core adds later stays out until it is listed here.
const STATUS_KEYS: [&str; 10] = [
    "mode",
    "local_venue",
    "connected",
    "topic",
    "last_alert_ms",
    "last_alert_rule",
    "alerts_received",
    "alerts_dispatched",
    "webhook_auth_configured",
    "activity_log_direct",
];

/// Step 1 of the recommended option: a separate Action Group, so no existing alert is rerouted.
pub(super) const TF_EVENT_HUB: &str = "\
enable_monitoring                      = true
enable_mandatory_35_monitoring         = true
enable_mandatory_alert_eventhub_intake = true";

/// Step 2, offered only after a test alert was seen in FDAI.
pub(super) const TF_EVENT_HUB_VERIFIED: &str = "mandatory_alert_eventhub_verified = true";

pub(super) const TF_WEBHOOK: &str = "\
enable_monitoring              = true
enable_mandatory_35_monitoring = true

# alert_webhook_url can carry a credential. Do not write it in a file:
# pass it as TF_VAR_alert_webhook_url from your CI secret store.
# Path on your public FDAI address: /api/v1/mandatory-monitoring/webhook/azure-alert

mandatory_webhook_aad_object_id      = \"<entra-app-object-id>\"
mandatory_webhook_aad_identifier_uri = \"<entra-app-identifier-uri>\"
mandatory_webhook_aad_tenant_id      = \"<entra-tenant-id>\"";

/// Core promises no secret in `last_error`; an Azure SDK message could still quote one.
fn safe_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let suspicious = [
        "sharedaccess",
        "accountkey",
        "sig=",
        "code=",
        "token=",
        "bearer ",
        "password",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    if suspicious {
        return String::from("[details hidden: the message may contain a credential]");
    }
    raw.chars().take(MAX_TEXT_CHARS).collect()
}

fn project_status(raw: &Value) -> Value {
    let mut out = Map::new();
    for key in STATUS_KEYS {
        out.insert(key.into(), raw.get(key).cloned().unwrap_or(Value::Null));
    }
    let last_error = raw
        .get("last_error")
        .and_then(Value::as_str)
        .filter(|e| !e.trim().is_empty());
    out.insert(
        "last_error".into(),
        last_error.map_or(Value::Null, |e| json!(safe_error(e))),
    );
    if let Some(direct) = out
        .get_mut("activity_log_direct")
        .and_then(Value::as_object_mut)
    {
        if let Some(e) = direct
            .get("last_error")
            .and_then(Value::as_str)
            .map(safe_error)
        {
            direct.insert("last_error".into(), json!(e));
        }
    }
    Value::Object(out)
}

/// A test alert reached Core through the Event Hub, so step 2 is safe to offer.
fn event_hub_receipt_observed(status: &Value) -> bool {
    status["mode"] == "event_hub"
        && status["connected"] == true
        && status["last_alert_ms"].as_i64().is_some_and(|ms| ms > 0)
        && status["alerts_received"].as_u64().is_some_and(|n| n > 0)
}

pub(super) fn intake_payload(result: Result<Value, CoreUnavailable>) -> Value {
    let (availability, status) = match &result {
        Ok(raw) => ("live", project_status(raw)),
        Err(reason) => (reason.code(), Value::Null),
    };
    let verified = event_hub_receipt_observed(&status);
    json!({
        "availability": availability,
        "status": status,
        "event_hub_receipt_observed": verified,
        "terraform": {
            "event_hub": TF_EVENT_HUB,
            "event_hub_verified": if verified { json!(TF_EVENT_HUB_VERIFIED) } else { Value::Null },
            "webhook": TF_WEBHOOK,
        }
    })
}

pub(super) async fn fetch_core_alert_intake(
    core: &UpstreamClient,
    auth: Option<&str>,
    tokens: &CoreServiceTokens,
) -> Result<Value, CoreUnavailable> {
    fetch_core_document(core, CORE_ALERT_INTAKE_PATH, "mode", auth, tokens).await
}

pub(super) async fn api_operations_mandatory_monitoring_alert_intake(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let result = match core_client(&state.operator_url) {
        Some(core) => {
            fetch_core_alert_intake(
                core,
                auth_header_str(&headers),
                &CoreServiceTokens::from_env(),
            )
            .await
        }
        None => Err(CoreUnavailable::NotConfigured),
    };
    json_no_store_response(StatusCode::OK, intake_payload(result))
}
