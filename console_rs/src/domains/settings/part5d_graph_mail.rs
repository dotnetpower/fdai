// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5d_graph_mail`: the Microsoft 365 mail connection (Microsoft Graph), and the
//! test mail for whichever connection is in effect.
//!
//! - Saving or removing the connection needs an Owner: it decides which mailbox, in which tenant,
//!   FDAI reports leave through.
//! - The check signs in but sends nothing. Only the explicit test mail sends, and only through the
//!   settings in effect, so an unsaved form can never send.
//! - No secret is accepted, stored, or returned.

use super::*;

use axum::response::Redirect;

use crate::domains::operations::{core_client, core_document, CoreServiceTokens, CoreUnavailable};
use crate::repos::evidence::graph_mail::{
    active_mail, check_connection, current_setting, current_sign_in, hydrate_graph_mail_config,
    last_test_document, matching_last_test, prepared_app_id, send_test_mail, sign_in_document,
    stored_document, ActiveMail, GraphMailConfig, GraphMailSetting, MailSignInSetting,
    GRAPH_MAIL_CONFIG_KV_KEY, GRAPH_MAIL_LAST_TEST_KV_KEY, GRAPH_TRANSPORT, MAIL_SIGN_IN_KV_KEY,
};
use crate::repos::evidence::report_schedules::{format_utc_rfc3339, now_epoch_s};

/// Core sends the alert mail and can run as another managed identity, so it checks for itself.
const CORE_MAIL_CHECK_PATH: &str = "/internal/alerts/mail-check";
pub(super) const PANEL: &str = "settings-integrations";
const MAX_FIELD_LEN: usize = 320;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GraphMailRequest {
    #[serde(default)]
    pub(super) sender: Option<String>,
    #[serde(default)]
    pub(super) tenant_id: Option<String>,
    #[serde(default)]
    pub(super) client_id: Option<String>,
    /// Removes the saved connection. The deployment's environment settings, if any, apply again.
    #[serde(default)]
    pub(super) remove: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GraphMailTestRequest {
    #[serde(default)]
    pub(super) recipient: Option<String>,
    /// The connection the operator sees, so a mail never leaves through another one.
    #[serde(default)]
    pub(super) transport: Option<String>,
}

fn parse_request(req: &GraphMailRequest) -> Result<GraphMailConfig, &'static str> {
    let fields = [&req.sender, &req.tenant_id, &req.client_id];
    if fields
        .into_iter()
        .flatten()
        .any(|v| v.len() > MAX_FIELD_LEN)
    {
        return Err("value_too_long");
    }
    GraphMailConfig::parse(
        req.sender.as_deref().unwrap_or_default(),
        req.tenant_id.as_deref(),
        req.client_id.as_deref(),
    )
}

pub(super) fn error_response(status: StatusCode, code: &str) -> Response {
    settings_json_response(
        status,
        json!({ "domain": "settings", "panel": PANEL, "error": code, "persisted": false }),
    )
}

/// Where Microsoft returns after the administrator approval. It opens without a Console sign-in.
///
/// Microsoft adds `scope` to the address. When the browser has no Console session, the sign-in of
/// Azure Container Apps copies that value into its own request, loses `openid`, and fails. This
/// address passes on only the values that the mail card reads, under names no sign-in uses. The card
/// checks the state against the request it sent, so nothing here is trusted.
pub(super) async fn page_graph_mail_approval(
    Query(answer): Query<Vec<(String, String)>>,
) -> Response {
    let mut state = None;
    let mut tenant = None;
    let mut approved = false;
    let mut refused = false;
    for (key, value) in answer {
        match key.as_str() {
            "state" => state = Some(value).filter(|v| is_plain_id(v)),
            "tenant" => tenant = Some(value).filter(|v| is_plain_id(v)),
            "admin_consent" => approved = value.eq_ignore_ascii_case("true"),
            "error" => refused = true,
            _ => {}
        }
    }
    let mut next = String::from("/settings/integrations");
    if let Some(state) = state {
        let answer = if approved && !refused { "done" } else { "refused" };
        next.push_str(&format!("?mail_approval={answer}&mail_state={state}"));
        if let Some(tenant) = tenant {
            next.push_str(&format!("&mail_tenant={tenant}"));
        }
    }
    let mut resp = Redirect::to(&next).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// A GUID or another short ID, which needs no escaping in an address.
fn is_plain_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The stored record of the last test mail, whichever connection it went through.
pub(super) async fn last_test_record(state: &AppState) -> Option<Value> {
    if !state.db.is_configured() {
        return None;
    }
    repos::settings::fetch_kv_exact(&state.db, GRAPH_MAIL_LAST_TEST_KV_KEY)
        .await
        .ok()
        .flatten()
        .map(|(value, _)| value)
}

pub(super) async fn save_mail_document(
    state: &AppState,
    key: &str,
    document: &Value,
    actor: &str,
    action: &str,
    idempotency_key: &str,
) -> Result<(), String> {
    state
        .db
        .execute_audited_kv_mutation(key, &document.to_string(), actor, action, idempotency_key)
        .await
        .map(|_| ())
}

async fn connection_payload(state: &AppState) -> Value {
    let settings_readable = hydrate_graph_mail_config(&state.db).await.is_ok();
    let setting = current_setting();
    let (config, source, error) = match &setting {
        GraphMailSetting::NotConfigured => (None, None, None),
        GraphMailSetting::Ready(config, source) => (Some(config), Some(*source), None),
        GraphMailSetting::Invalid(code, source) => (None, Some(*source), Some(*code)),
    };
    let record = last_test_record(state).await;
    json!({
        "domain": "settings",
        "panel": PANEL,
        "connection": config,
        "mode": config.map(GraphMailConfig::mode),
        "source": source,
        "prepared_app_id": prepared_app_id(),
        "settings_error": error,
        "settings_readable": settings_readable,
        "last_test": config.and_then(|c| matching_last_test(record, &ActiveMail::Graph(c.clone()))),
        // False while a signed-in sender account sends the mail instead.
        "in_use": active_mail().transport() == Some(GRAPH_TRANSPORT),
        "db_writes_allowed": state.db.settings_mutations_allowed(),
        "secrets_exposed": false,
    })
}

pub(super) async fn api_settings_graph_mail_get(State(state): State<AppState>) -> Response {
    settings_json_response(StatusCode::OK, connection_payload(&state).await)
}

pub(super) async fn api_settings_graph_mail_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GraphMailRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await
    {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    let config = if req.remove {
        None
    } else {
        match parse_request(&req) {
            Ok(config) => Some(config),
            Err(code) => return error_response(StatusCode::BAD_REQUEST, code),
        }
    };
    if !state.db.settings_mutations_allowed() {
        return error_response(StatusCode::CONFLICT, "settings_read_only");
    }
    let idem = extract_idempotency_key(&headers, "settings-graph-mail");
    let document = stored_document(config.as_ref());
    let action = if req.remove {
        "settings.integrations.graph_mail.remove"
    } else {
        "settings.integrations.graph_mail.save"
    };
    if let Err(err) = save_mail_document(
        &state,
        GRAPH_MAIL_CONFIG_KV_KEY,
        &document,
        &actor,
        action,
        &idem,
    )
    .await
    {
        return settings_persistence_failure(PANEL, &err);
    }
    // One connection sends at a time. The new one is stored first, so mail always has a path.
    let _ = hydrate_graph_mail_config(&state.db).await;
    if !req.remove && current_sign_in() != MailSignInSetting::NotConfigured {
        if let Err(err) = save_mail_document(
            &state,
            MAIL_SIGN_IN_KV_KEY,
            &sign_in_document(None),
            &actor,
            "settings.integrations.mail_sign_in.remove",
            &format!("{idem}-sign-in"),
        )
        .await
        {
            return settings_persistence_failure(PANEL, &err);
        }
    }
    let mut payload = connection_payload(&state).await;
    payload["persisted"] = json!(true);
    settings_json_response(StatusCode::OK, payload)
}

/// Core's own check of the same connection, or why there is none.
pub(super) async fn check_core(state: &AppState, headers: &HeaderMap, body: Value) -> Value {
    match ask_core(state, headers, body).await {
        Ok(result) => json!({ "availability": "live", "check": result }),
        Err(reason) => json!({ "availability": reason.code(), "check": null }),
    }
}

async fn ask_core(
    state: &AppState,
    headers: &HeaderMap,
    body: Value,
) -> Result<Value, CoreUnavailable> {
    let core = core_client(&state.operator_url).ok_or(CoreUnavailable::NotConfigured)?;
    let auth = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let tokens = CoreServiceTokens::from_env();
    let outcome = core
        .post_json_with_headers(CORE_MAIL_CHECK_PATH, body, auth, &tokens.headers())
        .await;
    core_document(outcome, "steps")
}

/// Checks the values in the form, or the settings in effect when the form sends none. The
/// result under `core` is Core's own check of the same values.
pub(super) async fn api_settings_graph_mail_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GraphMailRequest>,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response(PANEL, status, code);
    }
    let Ok(_permit) = diagnostic_semaphore().try_acquire() else {
        return error_response(StatusCode::TOO_MANY_REQUESTS, "check_busy");
    };
    let from_form = [&req.sender, &req.tenant_id, &req.client_id]
        .into_iter()
        .flatten()
        .any(|v| !v.trim().is_empty());
    let config = if from_form {
        parse_request(&req)
    } else {
        let _ = hydrate_graph_mail_config(&state.db).await;
        match current_setting() {
            GraphMailSetting::Ready(config, _) => Ok(config),
            GraphMailSetting::Invalid(code, _) => Err(code),
            GraphMailSetting::NotConfigured => Err("not_configured"),
        }
    };
    // Without usable settings Core still names its identity, which the setup steps need first.
    let core_body = config
        .as_ref()
        .map_or_else(|_| json!({ "sender": "" }), |c| json!(c));
    let (mut check, core) = tokio::join!(
        check_connection(config.as_ref().map_err(|code| *code)),
        check_core(&state, &headers, core_body)
    );
    check["core"] = core;
    check["checked_at_utc"] = json!(format_utc_rfc3339(now_epoch_s()));
    settings_json_response(StatusCode::OK, check)
}

/// Sends one real mail through the settings in effect. Without a recipient it goes to the sender's
/// own mailbox.
pub(super) async fn api_settings_graph_mail_test(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GraphMailTestRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    if hydrate_graph_mail_config(&state.db).await.is_err() {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "settings_unreadable");
    }
    let active = active_mail();
    if req.transport.is_some() && req.transport.as_deref() != active.transport() {
        return error_response(StatusCode::CONFLICT, "mail_connection_changed");
    }
    let sender = match (&active, active.sender()) {
        (_, Some(sender)) => sender,
        (ActiveMail::Invalid { code, .. }, _) => return error_response(StatusCode::CONFLICT, code),
        _ => return error_response(StatusCode::CONFLICT, "not_configured"),
    };
    let Ok(_permit) = diagnostic_semaphore().try_acquire() else {
        return error_response(StatusCode::TOO_MANY_REQUESTS, "check_busy");
    };
    let recipient = req
        .recipient
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .unwrap_or(sender);
    let outcome = send_test_mail(&active, recipient).await;
    if outcome
        .as_ref()
        .is_err_and(|code| code == "invalid_recipient")
    {
        return error_response(StatusCode::BAD_REQUEST, "invalid_recipient");
    }
    let record = last_test_document(
        &active,
        recipient,
        &format_utc_rfc3339(now_epoch_s()),
        &outcome,
    );
    let recorded = state.db.settings_mutations_allowed()
        && state
            .db
            .execute_audited_kv_mutation(
                GRAPH_MAIL_LAST_TEST_KV_KEY,
                &record.to_string(),
                &actor,
                "settings.integrations.graph_mail.test",
                &extract_idempotency_key(&headers, "settings-graph-mail-test"),
            )
            .await
            .is_ok();
    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": PANEL,
            "last_test": matching_last_test(Some(record), &active),
            "recorded": recorded,
        }),
    )
}
