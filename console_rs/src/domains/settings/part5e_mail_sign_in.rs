// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5e_mail_sign_in`: the sender account that signs in to the deployment's mail
//! Logic App, as the simple alternative to the Microsoft Graph connection in `part5d_graph_mail`.
//!
//! - Starting a sign-in and choosing the account need an Owner: both decide who sends FDAI's mail.
//! - Azure keeps the sign-in. The browser comes back without any value, so the connection itself is
//!   read again, and the account it names takes effect only after an Owner confirms it.

use super::*;

use super::part5d_graph_mail::{
    check_core, error_response, last_test_record, save_mail_document, PANEL,
};
use crate::repos::evidence::graph_mail::{
    active_mail, check_mail_sign_in, current_sign_in, hydrate_graph_mail_config,
    matching_last_test, sign_in_document, ActiveMail, ConnectionStatus, MailLogicApp,
    MailLogicAppError, MailSignIn, MailSignInSetting, MAIL_SIGN_IN_KV_KEY, SIGN_IN_TRANSPORT,
};
use crate::repos::evidence::report_schedules::{format_utc_rfc3339, now_epoch_s};

/// Opens without a Console sign-in and drops every value in the address (`page_graph_mail_approval`).
const RETURN_PATH: &str = "/setup/mail-approval";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MailSignInRequest {
    /// The account that the Owner saw on the screen.
    #[serde(default)]
    pub(super) account: Option<String>,
    /// Stops sending through the signed-in account. Azure keeps the sign-in itself.
    #[serde(default)]
    pub(super) remove: bool,
}

async fn live_status() -> Result<ConnectionStatus, MailLogicAppError> {
    let app = MailLogicApp::from_env()
        .filter(MailLogicApp::manages_sign_in)
        .ok_or(MailLogicAppError::NotPrepared)?;
    app.connect().await?.connection_status().await
}

async fn sign_in_payload(state: &AppState) -> Value {
    let (settings, record) = tokio::join!(
        hydrate_graph_mail_config(&state.db),
        last_test_record(state)
    );
    let app = MailLogicApp::from_env();
    let active = active_mail();
    let (saved, saved_error) = match current_sign_in() {
        MailSignInSetting::NotConfigured => (None, None),
        MailSignInSetting::Ready(account) => (Some(account), None),
        MailSignInSetting::Invalid(code) => (None, Some(code)),
    };
    json!({
        "domain": "settings",
        "panel": PANEL,
        "prepared": app.as_ref().is_some_and(MailLogicApp::manages_sign_in),
        "account": saved,
        "transport": active.transport(),
        "in_use": active.transport() == Some(SIGN_IN_TRANSPORT),
        "settings_error": saved_error,
        "settings_readable": settings.is_ok(),
        "last_test": matches!(active, ActiveMail::SignIn(_))
            .then(|| matching_last_test(record, &active))
            .flatten(),
        "db_writes_allowed": state.db.settings_mutations_allowed(),
        "secrets_exposed": false,
    })
}

pub(super) async fn api_settings_mail_sign_in_get(State(state): State<AppState>) -> Response {
    settings_json_response(StatusCode::OK, sign_in_payload(&state).await)
}

/// Who is signed in right now. It asks Azure, so the card loads it after the saved settings.
pub(super) async fn api_settings_mail_sign_in_live() -> Response {
    let live = live_status().await;
    settings_json_response(
        StatusCode::OK,
        json!({
            "live_error": live.as_ref().err().map(ToString::to_string),
            "live": live.ok(),
        }),
    )
}

/// The address the browser is on, only when it is this Console's own.
pub(super) fn console_origin(headers: &HeaderMap) -> Option<String> {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let origin = text("origin")?.trim().to_ascii_lowercase();
    let host_of = |raw: &str| raw.split(',').next().unwrap_or("").trim().to_ascii_lowercase();
    let own = ["host", "x-forwarded-host"]
        .into_iter()
        .filter_map(text)
        .any(|raw| origin.strip_prefix("https://") == Some(host_of(raw).as_str()));
    (own || crate::allowed_browser_origins().contains(&origin)).then_some(origin)
}

/// Asks Azure for Microsoft's sign-in page. The address works for a short time and for anyone who
/// has it, so each click gets a new one and nothing stores or logs it.
pub(super) async fn api_settings_mail_sign_in_link(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await
    {
        return settings_auth_error_response(PANEL, status, code);
    }
    let Some(origin) = console_origin(&headers) else {
        return error_response(StatusCode::BAD_REQUEST, "console_address_unknown");
    };
    let Ok(_permit) = diagnostic_semaphore().try_acquire() else {
        return error_response(StatusCode::TOO_MANY_REQUESTS, "check_busy");
    };
    let link = async {
        let app = MailLogicApp::from_env()
            .filter(MailLogicApp::manages_sign_in)
            .ok_or(MailLogicAppError::NotPrepared)?;
        let return_url = format!("{origin}{RETURN_PATH}");
        app.connect().await?.sign_in_link(&return_url).await
    };
    match link.await {
        Ok(link) => settings_json_response(
            StatusCode::OK,
            json!({ "url": link.url, "requested_by": link.requested_by }),
        ),
        Err(MailLogicAppError::NotPrepared) => {
            error_response(StatusCode::CONFLICT, "mail_logic_app_not_prepared")
        }
        Err(failure) => error_response(StatusCode::BAD_GATEWAY, &failure.to_string()),
    }
}

/// The account to save, only if it is the one that is signed in right now.
fn confirmed(
    asked: &str,
    live: &Result<ConnectionStatus, MailLogicAppError>,
) -> Result<MailSignIn, (StatusCode, String)> {
    let live = live
        .as_ref()
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    let conflict = |code: &str| (StatusCode::CONFLICT, String::from(code));
    match &live.account {
        Some(name) if live.connected && name.eq_ignore_ascii_case(asked.trim()) => Ok(MailSignIn {
            sender: name.clone(),
            tenant_id: live.tenant_id.clone(),
        }),
        Some(_) if live.connected => Err(conflict("signed_in_account_changed")),
        _ => Err(conflict("sign_in_needed")),
    }
}

pub(super) async fn api_settings_mail_sign_in_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MailSignInRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await
    {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    let asked = req.account.as_deref().unwrap_or_default();
    if !req.remove && !fdai_adapter_cloud::graph_mail::is_mail_address(asked.trim()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_sender");
    }
    if !state.db.settings_mutations_allowed() {
        return error_response(StatusCode::CONFLICT, "settings_read_only");
    }
    let (account, action) = if req.remove {
        (None, "settings.integrations.mail_sign_in.remove")
    } else {
        match confirmed(asked, &live_status().await) {
            Ok(account) => (Some(account), "settings.integrations.mail_sign_in.save"),
            Err((status, code)) => return error_response(status, &code),
        }
    };
    let document = sign_in_document(account.as_ref());
    let idem = extract_idempotency_key(&headers, "settings-mail-sign-in");
    if let Err(err) =
        save_mail_document(&state, MAIL_SIGN_IN_KV_KEY, &document, &actor, action, &idem).await
    {
        return settings_persistence_failure(PANEL, &err);
    }
    let mut payload = sign_in_payload(&state).await;
    payload["persisted"] = json!(true);
    settings_json_response(StatusCode::OK, payload)
}

/// Sends nothing. The result under `core` is Core's own check of the same Logic App.
pub(super) async fn api_settings_mail_sign_in_check(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response(PANEL, status, code);
    }
    let Ok(_permit) = diagnostic_semaphore().try_acquire() else {
        return error_response(StatusCode::TOO_MANY_REQUESTS, "check_busy");
    };
    let _ = hydrate_graph_mail_config(&state.db).await;
    let saved = match current_sign_in() {
        MailSignInSetting::Ready(account) => Some(account),
        _ => None,
    };
    let (mut check, core) = tokio::join!(
        check_mail_sign_in(saved.as_ref()),
        check_core(&state, &headers, json!({ "method": "sign_in" }))
    );
    check["core"] = core;
    check["checked_at_utc"] = json!(format_utc_rfc3339(now_epoch_s()));
    settings_json_response(StatusCode::OK, check)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_account_that_is_signed_in_now_can_be_confirmed() {
        let live = |connected| {
            Ok(ConnectionStatus {
                connected,
                account: Some(String::from("fdai@example.com")),
                tenant_id: Some(String::from("t")),
                code: None,
            })
        };
        let good = confirmed(" FDAI@example.com ", &live(true));
        assert_eq!(good.map(|a| a.sender), Ok(String::from("fdai@example.com")));
        let code = |asked, live| confirmed(asked, &live).map_err(|(_, code)| code);
        assert_eq!(
            code("other@example.com", live(true)),
            Err(String::from("signed_in_account_changed"))
        );
        assert_eq!(
            code("fdai@example.com", live(false)),
            Err(String::from("sign_in_needed"))
        );
        assert_eq!(
            code("fdai@example.com", Err(MailLogicAppError::Azure(403))),
            Err(String::from("azure_http_403"))
        );
    }

    #[test]
    fn the_browser_returns_only_to_this_console() {
        let origin = |origin: &'static str, host: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert("origin", HeaderValue::from_static(origin));
            headers.insert("host", HeaderValue::from_static(host));
            console_origin(&headers)
        };
        assert_eq!(
            origin("https://console.example.com", "console.example.com").as_deref(),
            Some("https://console.example.com")
        );
        assert!(origin("http://localhost:5290", "localhost:5290").is_some());
        assert_eq!(origin("https://evil.example", "console.example.com"), None);
        assert_eq!(origin("http://console.example.com", "console.example.com"), None);
        assert_eq!(origin("null", "null"), None);
        assert_eq!(console_origin(&HeaderMap::new()), None);
    }
}
