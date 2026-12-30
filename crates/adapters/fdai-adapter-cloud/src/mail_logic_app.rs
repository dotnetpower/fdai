// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mail through a Logic App whose Outlook connection holds a person's sign-in. Shared by the Console
//! (reports) and Core (operational alerts).
//!
//! The installer or updater creates the Logic App and the connection. An Owner signs in to the sender
//! account from the settings screen: Azure keeps that sign-in, and FDAI never sees it. The Logic App
//! accepts only the managed identities of the Console and Core, and has its shared access key off.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fmt;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{body::Bytes, Method, Request};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::graph_mail::{
    is_mail_address, runtime_identity, token_claims, GraphBody, GraphMail, RuntimeIdentity,
    MAX_ATTACHMENT_BYTES,
};
use crate::model_provisioning::AzureAuthMode;
use crate::KeylessAzureAdapter;

/// `state_kv` key of the sign-in that an Owner confirmed on the settings screen.
pub const MAIL_SIGN_IN_KV_KEY: &str = "settings:integrations:mail-sign-in:v1";
const URL_ENV: &str = "FDAI_MAIL_LOGIC_APP_URL";
const CONNECTION_ENV: &str = "FDAI_MAIL_CONNECTION_ID";
const ARM: &str = "https://management.azure.com";
/// The Logic App compares the audience as text, so the trailing slash matters.
const ARM_AUDIENCE: &str = "https://management.azure.com/";
const CONNECTION_API: &str = "2016-06-01";
const TRIGGER_API: &str = "2016-10-01";
const MAX_ANSWER_BYTES: usize = 256 * 1024;
const ARM_TIMEOUT: Duration = Duration::from_secs(15);
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// The sender account that an Owner confirmed after signing in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailSignIn {
    pub sender: String,
    #[serde(default)]
    pub tenant_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailSignInSetting {
    /// Nobody chose this way of sending, so another one can apply.
    NotConfigured,
    Ready(MailSignIn),
    /// It was chosen, but cannot work. Mail fails instead of taking another path.
    Invalid(&'static str),
}

/// The document kept in `state_kv`. `None` stops sending through the signed-in account.
#[must_use]
pub fn sign_in_document(account: Option<&MailSignIn>) -> Value {
    json!({ "schema_version": "fdai.settings.mail_sign_in.v1", "connection": account })
}

/// The confirmed sign-in in effect. `saved` is the `state_kv` document, if there is one.
#[must_use]
pub fn sign_in_setting(saved: Option<&Value>, prepared: bool) -> MailSignInSetting {
    let account = match saved.map(|doc| doc.get("connection")) {
        None | Some(Some(Value::Null)) => return MailSignInSetting::NotConfigured,
        Some(None) => return MailSignInSetting::Invalid("saved_settings_unreadable"),
        Some(Some(account)) => serde_json::from_value::<MailSignIn>(account.clone()),
    };
    match account {
        Ok(account) if !is_mail_address(&account.sender) => {
            MailSignInSetting::Invalid("saved_settings_unreadable")
        }
        Ok(_) if !prepared => MailSignInSetting::Invalid("mail_logic_app_not_prepared"),
        Ok(account) => MailSignInSetting::Ready(account),
        Err(_) => MailSignInSetting::Invalid("saved_settings_unreadable"),
    }
}

/// Why a mail or a check did not succeed. Never carries a token or the provider's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailLogicAppError {
    NotPrepared,
    NoIdentity,
    AttachmentsTooLarge,
    /// No connection, so nothing was sent.
    Unreachable,
    /// The Logic App did not start for this caller, so nothing was sent.
    NotStarted(u16),
    /// Outlook refused the mail.
    Refused(u16),
    /// Azure Resource Manager answered, but not with success.
    Azure(u16),
    InvalidResponse,
    /// The request left without a clear answer: the mail may or may not have been sent.
    Unconfirmed(&'static str),
}

impl fmt::Display for MailLogicAppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPrepared => f.write_str("mail_logic_app_not_prepared"),
            Self::NoIdentity => f.write_str("managed_identity_unavailable"),
            Self::AttachmentsTooLarge => f.write_str("mail_attachments_over_3mb"),
            Self::Unreachable => f.write_str("mail_logic_app_unreachable"),
            Self::NotStarted(status) => write!(f, "mail_logic_app_http_{status}"),
            Self::Refused(status) => write!(f, "outlook_refused_{status}"),
            Self::Azure(status) => write!(f, "azure_http_{status}"),
            Self::InvalidResponse => f.write_str("azure_invalid_response"),
            Self::Unconfirmed(reason) => write!(f, "mail_logic_app_{reason}"),
        }
    }
}

impl MailLogicAppError {
    /// True when no mail can have left, so sending it again cannot create a second one.
    #[must_use]
    pub fn not_sent(&self) -> bool {
        !matches!(self, Self::Unconfirmed(_) | Self::Refused(_))
    }

    /// True when the same request will fail again until someone changes the setup.
    #[must_use]
    pub fn permanent(&self) -> bool {
        match self {
            Self::NotPrepared | Self::AttachmentsTooLarge => true,
            Self::NotStarted(status) | Self::Refused(status) => {
                matches!(status, 400 | 401 | 403 | 404 | 405 | 410 | 422)
            }
            _ => false,
        }
    }

    #[must_use]
    pub fn http_status(&self) -> Option<u16> {
        match self {
            Self::NotStarted(status) | Self::Refused(status) | Self::Azure(status) => Some(*status),
            _ => None,
        }
    }
}

/// Who is signed in to the Outlook connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConnectionStatus {
    pub connected: bool,
    pub account: Option<String>,
    pub tenant_id: Option<String>,
    /// Azure's own code when the connection does not work, such as `Unauthenticated`.
    pub code: Option<String>,
}

/// Microsoft's page where the sender account signs in, and the identity that asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInLink {
    pub url: String,
    pub requested_by: RuntimeIdentity,
}

/// The Logic App and connection that the installer or updater prepared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailLogicApp {
    url: String,
    connection_id: Option<String>,
}

/// Only an Azure Logic Apps address may receive the managed identity's token.
fn is_trigger_url(raw: &str) -> bool {
    let Some((host, path)) = raw
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    let parts: Vec<&str> = path.split('/').collect();
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    host.strip_suffix(".logic.azure.com")
        .is_some_and(|name| name.split('.').all(plain))
        && matches!(parts.as_slice(), ["workflows", id, "triggers", "manual", "paths", "invoke"] if plain(id))
}

fn is_connection_id(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split('/').collect();
    let plain = |s: &str| {
        !s.is_empty()
            && !s.contains("..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.()".contains(&b))
    };
    matches!(parts.as_slice(), ["", subs, sub, rgs, rg, "providers", ns, kind, name]
        if subs.eq_ignore_ascii_case("subscriptions") && rgs.eq_ignore_ascii_case("resourceGroups")
            && ns.eq_ignore_ascii_case("Microsoft.Web") && kind.eq_ignore_ascii_case("connections")
            && plain(sub) && plain(rg) && plain(name))
}

fn is_sign_in_url(raw: &str) -> bool {
    raw.strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|host| {
            host.ends_with(".consent.azure-apim.net") || host == "login.microsoftonline.com"
        })
}

impl MailLogicApp {
    /// `None` when the deployment did not prepare one, or its address is not usable.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let env = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Self::parse(&env(URL_ENV)?, env(CONNECTION_ENV).as_deref())
    }

    fn parse(url: &str, connection_id: Option<&str>) -> Option<Self> {
        is_trigger_url(url).then(|| Self {
            url: url.to_string(),
            connection_id: connection_id
                .filter(|id| is_connection_id(id))
                .map(String::from),
        })
    }

    /// Only the Console manages the sign-in; Core knows the Logic App alone.
    #[must_use]
    pub fn manages_sign_in(&self) -> bool {
        self.connection_id.is_some()
    }

    pub async fn connect(self) -> Result<MailLogicAppSession, MailLogicAppError> {
        let adapter =
            KeylessAzureAdapter::try_new(None).map_err(|_| MailLogicAppError::NoIdentity)?;
        let (token, _via) = adapter
            .acquire_bearer_token_for_mode(
                ARM_AUDIENCE,
                AzureAuthMode::FdaiExecutionIdentity,
                None,
                None,
            )
            .await
            .map_err(|_| MailLogicAppError::NoIdentity)?;
        Ok(MailLogicAppSession {
            app: self,
            adapter,
            token,
        })
    }
}

/// A caller with the service's managed identity token.
pub struct MailLogicAppSession {
    app: MailLogicApp,
    adapter: KeylessAzureAdapter,
    token: String,
}

impl MailLogicAppSession {
    #[must_use]
    pub fn identity(&self) -> RuntimeIdentity {
        runtime_identity(&token_claims(&self.token))
    }

    async fn call(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
        limit: Duration,
    ) -> Result<(u16, Value), MailLogicAppError> {
        let req = Request::builder()
            .method(method)
            .uri(url)
            .header("authorization", format!("Bearer {}", self.token.trim()))
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .header("user-agent", "fdai-mail/1.0")
            .body(Full::new(Bytes::from(
                body.map(Value::to_string).unwrap_or_default(),
            )))
            .map_err(|_| MailLogicAppError::Unreachable)?;
        let answer = async {
            let resp = self.adapter.http_client.request(req).await.map_err(|e| {
                if e.is_connect() {
                    MailLogicAppError::Unreachable
                } else {
                    MailLogicAppError::Unconfirmed("connection_lost")
                }
            })?;
            let status = resp.status().as_u16();
            let body = Limited::new(resp.into_body(), MAX_ANSWER_BYTES)
                .collect()
                .await
                .map_err(|_| MailLogicAppError::Unconfirmed("connection_lost"))?;
            Ok((
                status,
                serde_json::from_slice(&body.to_bytes()).unwrap_or(Value::Null),
            ))
        };
        tokio::time::timeout(limit, answer)
            .await
            .map_err(|_| MailLogicAppError::Unconfirmed("timeout"))?
    }

    async fn arm(
        &self,
        method: Method,
        action: &str,
        body: Option<&Value>,
    ) -> Result<Value, MailLogicAppError> {
        let id = self
            .app
            .connection_id
            .as_deref()
            .ok_or(MailLogicAppError::NotPrepared)?;
        let url = format!("{ARM}{id}{action}?api-version={CONNECTION_API}");
        match self.call(method, &url, body, ARM_TIMEOUT).await? {
            (200..=299, value) => Ok(value),
            (status, _) => Err(MailLogicAppError::Azure(status)),
        }
    }

    pub async fn connection_status(&self) -> Result<ConnectionStatus, MailLogicAppError> {
        read_status(&self.arm(Method::GET, "", None).await?)
    }

    /// Asks Azure for the page where the sender account signs in. `return_url` is where the browser
    /// comes back; it carries no result, so the caller reads the connection again.
    pub async fn sign_in_link(&self, return_url: &str) -> Result<SignInLink, MailLogicAppError> {
        let identity = self.identity();
        // Azure hands out a link only to the identity that the request names.
        let body = json!({ "parameters": [{
            "parameterName": "token",
            "redirectUrl": return_url,
            "objectId": identity.object_id,
            "tenantId": identity.tenant_id,
        }] });
        let answer = self
            .arm(Method::POST, "/listConsentLinks", Some(&body))
            .await?;
        let url = answer
            .pointer("/value/0/link")
            .and_then(Value::as_str)
            .filter(|url| is_sign_in_url(url))
            .ok_or(MailLogicAppError::InvalidResponse)?;
        Ok(SignInLink {
            url: url.to_string(),
            requested_by: identity,
        })
    }

    fn trigger(&self) -> String {
        format!("{}?api-version={TRIGGER_API}", self.app.url)
    }

    /// Proves that the Logic App accepts this service. Sends no mail.
    pub async fn check(&self) -> Result<(), MailLogicAppError> {
        self.check_at(&self.trigger()).await
    }

    async fn check_at(&self, url: &str) -> Result<(), MailLogicAppError> {
        let body = json!({ "check": true });
        match self
            .call(Method::POST, url, Some(&body), CHECK_TIMEOUT)
            .await?
        {
            (200, answer) if answer["status"] == "ready" => Ok(()),
            (200..=299, _) => Err(MailLogicAppError::InvalidResponse),
            (status, _) => Err(MailLogicAppError::NotStarted(status)),
        }
    }

    /// Success means Outlook accepted the mail, not that it was delivered.
    pub async fn send(
        &self,
        mail: &GraphMail<'_>,
        limit: Duration,
    ) -> Result<(), MailLogicAppError> {
        self.send_to(&self.trigger(), mail, limit).await
    }

    async fn send_to(
        &self,
        url: &str,
        mail: &GraphMail<'_>,
        limit: Duration,
    ) -> Result<(), MailLogicAppError> {
        let total: usize = mail.attachments.iter().map(|a| a.bytes.len()).sum();
        if total > MAX_ATTACHMENT_BYTES {
            return Err(MailLogicAppError::AttachmentsTooLarge);
        }
        let (status, answer) = self
            .call(Method::POST, url, Some(&payload(mail)), limit)
            .await?;
        read_send_answer(status, &answer)
    }
}

fn read_status(connection: &Value) -> Result<ConnectionStatus, MailLogicAppError> {
    let properties = connection
        .get("properties")
        .ok_or(MailLogicAppError::InvalidResponse)?;
    let status = properties.pointer("/statuses/0");
    let connected = status.and_then(|s| s["status"].as_str()) == Some("Connected");
    let user = &properties["authenticatedUser"];
    let text = |key: &str| {
        user[key]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(String::from)
    };
    Ok(ConnectionStatus {
        connected,
        account: text("name"),
        tenant_id: text("tenantId"),
        code: if connected {
            None
        } else {
            status
                .and_then(|s| s.pointer("/error/code")?.as_str())
                .map(|code| {
                    code.chars()
                        .filter(char::is_ascii_alphanumeric)
                        .take(64)
                        .collect()
                })
        },
    })
}

/// The Logic App answers `accepted`, `refused` with Outlook's status, or `unconfirmed`. Anything else
/// comes from Azure itself.
fn read_send_answer(status: u16, answer: &Value) -> Result<(), MailLogicAppError> {
    let outlook = answer["code"].as_u64().and_then(|c| u16::try_from(c).ok());
    match (status, answer["status"].as_str(), outlook) {
        (200, Some("accepted"), _) => Ok(()),
        // Only an answer in the 400s says that Outlook did not take the mail.
        (_, Some("refused"), Some(code @ 400..=499)) => Err(MailLogicAppError::Refused(code)),
        (_, Some("refused" | "unconfirmed"), _) => Err(MailLogicAppError::Unconfirmed("no_answer")),
        (400..=499, _, _) => Err(MailLogicAppError::NotStarted(status)),
        _ => Err(MailLogicAppError::Unconfirmed("no_answer")),
    }
}

fn payload(mail: &GraphMail<'_>) -> Value {
    let html = match mail.body {
        GraphBody::Html(html) => html.to_string(),
        // The Outlook connector takes HTML only.
        GraphBody::Text(text) => format!(
            "<div style=\"white-space:pre-wrap\">{}</div>",
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace("\r\n", "\n")
                .replace('\n', "<br>")
        ),
    };
    json!({
        "to": mail.to.iter().map(|to| to.trim()).collect::<Vec<_>>(),
        "subject": mail.subject,
        "html": html,
        "attachments": mail.attachments.iter().map(|a| json!({
            "Name": a.filename.trim(),
            "ContentBytes": B64.encode(a.bytes),
        })).collect::<Vec<_>>(),
    })
}

fn step(id: &str, status: &str, code: Option<String>) -> Value {
    json!({ "id": id, "status": status, "code": code })
}

/// Checks without sending: the Logic App accepts this service, and (on the Console) the confirmed
/// account is still the one signed in. Only a test mail proves that Outlook sends.
pub async fn check_mail_sign_in(expected: Option<&MailSignIn>) -> Value {
    let Some(app) = MailLogicApp::from_env() else {
        return build_check(Err(&MailLogicAppError::NotPrepared), None, None);
    };
    let manages = app.manages_sign_in();
    let session = match app.connect().await {
        Ok(session) => session,
        Err(failure) => return build_check(Err(&failure), None, None),
    };
    let account = async {
        if manages {
            Some(session.connection_status().await)
        } else {
            None
        }
    };
    let (started, account) = tokio::join!(session.check(), account);
    build_check(started.as_ref().copied(), account, expected)
}

fn build_check(
    started: Result<(), &MailLogicAppError>,
    account: Option<Result<ConnectionStatus, MailLogicAppError>>,
    expected: Option<&MailSignIn>,
) -> Value {
    let logic_app = match started {
        Ok(()) => step("logic_app", "passed", None),
        Err(failure) => step("logic_app", "failed", Some(failure.to_string())),
    };
    let mut steps = vec![logic_app];
    let mut connection = Value::Null;
    if let Some(account) = account {
        let changed = |status: &ConnectionStatus| {
            expected.is_some_and(|e| {
                !status
                    .account
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&e.sender))
            })
        };
        steps.push(match &account {
            Err(failure) => step("account", "failed", Some(failure.to_string())),
            Ok(status) if !status.connected => {
                step("account", "failed", Some(String::from("sign_in_needed")))
            }
            Ok(status) if changed(status) => step(
                "account",
                "failed",
                Some(String::from("signed_in_account_changed")),
            ),
            Ok(_) => step("account", "passed", None),
        });
        connection = json!(account.ok());
    }
    let ready = steps.iter().all(|s| s["status"] == "passed");
    json!({
        "result": if ready { "ready_for_test_mail" } else { "failed" },
        "steps": steps,
        "connection": connection,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::graph_mail::GraphAttachment;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    const URL: &str = "https://prod-17.koreacentral.logic.azure.com/workflows/7f02/triggers/manual/paths/invoke";
    const CONNECTION: &str =
        "/subscriptions/s-1/resourceGroups/rg-x/providers/Microsoft.Web/connections/fdai-mail";

    #[test]
    fn only_azure_addresses_can_receive_the_token() {
        assert!(MailLogicApp::parse(URL, Some(CONNECTION)).is_some_and(|a| a.manages_sign_in()));
        for bad in [
            "http://prod-17.koreacentral.logic.azure.com/workflows/7f02/triggers/manual/paths/invoke",
            "https://logic.azure.com.evil.example/workflows/7f02/triggers/manual/paths/invoke",
            "https://evil.example/?x=.logic.azure.com/workflows/7f02/triggers/manual/paths/invoke",
            "https://a@b.logic.azure.com/workflows/7f02/triggers/manual/paths/invoke",
            "https://p.logic.azure.com/workflows/7f02/triggers/manual/paths/invoke?sig=x",
            "https://p.logic.azure.com/workflows/../triggers/manual/paths/invoke",
            "",
        ] {
            assert_eq!(MailLogicApp::parse(bad, None), None, "{bad}");
        }
        for bad in [
            "/subscriptions/s/resourceGroups/../providers/Microsoft.Web/connections/x",
            "/subscriptions/s/resourceGroups/r/providers/Microsoft.Web/sites/x",
            "/subscriptions/s/resourceGroups/r/providers/Microsoft.Web/connections/x/../y",
            "/subscriptions/s/resourceGroups/r/providers/Microsoft.Web/connections/x?y",
        ] {
            assert!(!is_connection_id(bad), "{bad}");
        }
        assert!(is_sign_in_url(
            "https://logic-apis-koreacentral-001.consent.azure-apim.net/login?data=x"
        ));
        assert!(!is_sign_in_url("https://evil.example/.consent.azure-apim.net"));
        assert!(!is_sign_in_url("javascript:alert(1)"));
    }

    fn account() -> MailSignIn {
        MailSignIn {
            sender: String::from("fdai@example.com"),
            tenant_id: None,
        }
    }

    #[test]
    fn a_chosen_sign_in_never_falls_back_silently() {
        let saved = sign_in_document(Some(&account()));
        assert_eq!(
            sign_in_setting(Some(&saved), true),
            MailSignInSetting::Ready(account())
        );
        assert_eq!(
            sign_in_setting(Some(&saved), false),
            MailSignInSetting::Invalid("mail_logic_app_not_prepared")
        );
        assert_eq!(
            sign_in_setting(Some(&Value::Null), true),
            MailSignInSetting::Invalid("saved_settings_unreadable")
        );
        for unset in [None, Some(&sign_in_document(None))] {
            assert_eq!(
                sign_in_setting(unset, true),
                MailSignInSetting::NotConfigured
            );
        }
    }

    #[test]
    fn the_check_reports_a_missing_or_changed_account() {
        let status = |connected, name: &str| {
            Some(Ok(ConnectionStatus {
                connected,
                account: Some(String::from(name)),
                tenant_id: None,
                code: None,
            }))
        };
        let expected = account();
        let check = |started, status| build_check(started, status, Some(&expected));
        let good = check(Ok(()), status(true, "FDAI@example.com"));
        assert_eq!(good["result"], "ready_for_test_mail");
        let changed = check(Ok(()), status(true, "other@example.com"));
        assert_eq!(changed["steps"][1]["code"], "signed_in_account_changed");
        let lost = check(Ok(()), status(false, "fdai@example.com"));
        assert_eq!(lost["steps"][1]["code"], "sign_in_needed");
        assert_eq!(lost["result"], "failed");
        // Core knows no connection, so its check has one step.
        let core = check(Err(&MailLogicAppError::NotStarted(401)), None);
        assert_eq!(core["steps"].as_array().map(Vec::len), Some(1));
        assert_eq!(core["steps"][0]["code"], "mail_logic_app_http_401");
    }

    #[test]
    fn azure_names_the_signed_in_account() {
        let connected = json!({ "properties": {
            "statuses": [{ "status": "Connected" }],
            "authenticatedUser": { "name": "fdai@example.com", "tenantId": "t" },
        } });
        let status = read_status(&connected).expect("status");
        assert!(status.connected && status.code.is_none());
        assert_eq!(status.account.as_deref(), Some("fdai@example.com"));
        let new = json!({ "properties": {
            "statuses": [{ "status": "Error", "error": { "code": "Unauthenticated", "message": "x" } }],
            "authenticatedUser": {},
        } });
        let status = read_status(&new).expect("status");
        assert_eq!(
            (status.connected, status.code.as_deref()),
            (false, Some("Unauthenticated"))
        );
        assert_eq!(
            read_status(&json!({})),
            Err(MailLogicAppError::InvalidResponse)
        );
    }

    #[test]
    fn only_a_clear_refusal_counts_as_not_accepted() {
        let read = |status, body: Value| read_send_answer(status, &body);
        assert_eq!(read(200, json!({ "status": "accepted" })), Ok(()));
        let refused = read(502, json!({ "status": "refused", "code": 400 }));
        assert_eq!(refused, Err(MailLogicAppError::Refused(400)));
        for (status, body) in [
            (502, json!({ "status": "refused", "code": 504 })),
            (504, json!({ "status": "unconfirmed" })),
            (502, Value::Null),
            (200, Value::Null),
        ] {
            let failure = read(status, body).expect_err("unclear");
            assert!(!failure.not_sent() && !failure.permanent(), "{failure}");
        }
        let denied = read(401, json!({ "error": {} })).expect_err("denied");
        assert!(denied.not_sent() && denied.permanent());
        let busy = read(429, Value::Null).expect_err("busy");
        assert!(busy.not_sent() && !busy.permanent());
    }

    #[tokio::test]
    async fn sends_text_as_escaped_html_with_attachments() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}/x", listener.local_addr().expect("address"));
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut raw = vec![0_u8; 16 * 1024];
            let mut len = 0;
            while !String::from_utf8_lossy(&raw[..len]).ends_with('}') {
                len += stream.read(&mut raw[len..]).await.expect("read");
            }
            let body = "{\"status\":\"accepted\"}";
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(head.as_bytes()).await.expect("write");
            String::from_utf8_lossy(&raw[..len]).to_string()
        });
        let session = MailLogicAppSession {
            app: MailLogicApp::parse(URL, None).expect("app"),
            adapter: KeylessAzureAdapter::try_new(None).expect("adapter"),
            token: String::from("arm-token"),
        };
        let to = [String::from("ops@example.com")];
        let mail = |bytes| GraphMail {
            to: &to,
            subject: "s",
            body: GraphBody::Text("a <b> & c\nd"),
            attachments: vec![GraphAttachment {
                filename: "a.pdf",
                content_type: "application/pdf",
                bytes,
            }],
        };
        let limit = Duration::from_secs(5);
        assert_eq!(session.send_to(&base, &mail(b"x"), limit).await, Ok(()));
        let request = server.await.expect("server");
        assert!(request.contains("Bearer arm-token"));
        assert!(request.contains("a &lt;b&gt; &amp; c<br>d"));
        assert!(request.contains(r#""ContentBytes":"eA==""#));

        // Nothing listens any more, so this also proves that the size is checked first.
        let too_big = vec![0; MAX_ATTACHMENT_BYTES + 1];
        assert_eq!(
            session.send_to(&base, &mail(&too_big), limit).await,
            Err(MailLogicAppError::AttachmentsTooLarge)
        );
        assert_eq!(
            session.check_at(&base).await,
            Err(MailLogicAppError::Unreachable)
        );
    }
}
