// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Microsoft Graph mail shared by the Console (reports) and Core (operational alerts).
//!
//! Two setups work without a stored secret:
//! - Microsoft 365 in the Azure tenant: the service's managed identity calls Graph itself.
//! - Microsoft 365 in another tenant: the managed identity signs in as a multitenant app that is
//!   registered in the Azure tenant and provisioned in the Microsoft 365 tenant.
//!
//! A check cannot prove that a mailbox accepts mail, because Exchange RBAC grants do not appear in
//! the token. Only a sent mail does.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fmt;
use std::time::Duration;

use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD},
    Engine as _,
};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{body::Bytes, Method, Request};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cross_tenant_auth::{is_guid, FederatedSignInError};
use crate::model_provisioning::AzureAuthMode;
use crate::{form_encode, KeylessAzureAdapter};

/// `state_kv` key of the connection saved on the settings screen.
pub const GRAPH_MAIL_CONFIG_KV_KEY: &str = "settings:integrations:graph-mail:v1";
const GRAPH_RESOURCE: &str = "https://graph.microsoft.com";
const MAIL_SEND_ROLE: &str = "Mail.Send";
/// Graph takes attachments of up to 3 MB in one `sendMail` call; larger ones need an upload session.
pub(crate) const MAX_ATTACHMENT_BYTES: usize = 3 * 1024 * 1024;
const MAX_ERROR_BYTES: usize = 64 * 1024;
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// One plain address: no display name, list, or control character.
#[must_use]
pub fn is_mail_address(raw: &str) -> bool {
    let s = raw.trim();
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    (5..=254).contains(&s.len())
        && !s
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "<>,;".contains(c))
        && !local.is_empty()
        && !domain.contains('@')
        && domain.len() >= 3
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

/// Who sends the mail. `tenant_id` and `client_id` are both set when Microsoft 365 is in another
/// tenant, and both empty when the managed identity's own tenant has the mailbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphMailConfig {
    pub sender: String,
    #[serde(default)]
    pub tenant_id: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
}

impl GraphMailConfig {
    /// Trims and validates raw input. The error is a stable code for the settings screen.
    pub fn parse(
        sender: &str,
        tenant_id: Option<&str>,
        client_id: Option<&str>,
    ) -> Result<Self, &'static str> {
        let clean = |raw: Option<&str>| {
            raw.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
        };
        let sender = sender.trim();
        let (tenant_id, client_id) = (clean(tenant_id), clean(client_id));
        if sender.is_empty() {
            return Err("sender_required");
        }
        if !is_mail_address(sender) || sender.contains('/') || sender.contains("..") {
            return Err("invalid_sender");
        }
        if tenant_id.is_some() != client_id.is_some() {
            return Err("tenant_and_client_go_together");
        }
        if tenant_id.as_deref().is_some_and(|id| !is_guid(id)) {
            return Err("invalid_tenant_id");
        }
        if client_id.as_deref().is_some_and(|id| !is_guid(id)) {
            return Err("invalid_client_id");
        }
        Ok(Self {
            sender: sender.to_string(),
            tenant_id,
            client_id,
        })
    }

    /// The app to sign in as, when Microsoft 365 is in another tenant.
    fn other_tenant(&self) -> Option<(&str, &str)> {
        Some((self.tenant_id.as_deref()?, self.client_id.as_deref()?))
    }

    #[must_use]
    pub fn mode(&self) -> &'static str {
        if self.other_tenant().is_some() {
            "other_tenant"
        } else {
            "same_tenant"
        }
    }
}

/// The settings in effect and where they came from (`saved` or `environment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphMailSetting {
    NotConfigured,
    Ready(GraphMailConfig, &'static str),
    /// Someone set this up, but the values are unusable. Mail fails instead of taking another path.
    Invalid(&'static str, &'static str),
}

/// The connection in effect. One saved on the settings screen wins over the deployment's
/// `FDAI_GRAPH_MAIL_*` variables. `saved` is the `state_kv` document, if there is one.
#[must_use]
pub fn effective_setting(saved: Option<&Value>) -> GraphMailSetting {
    let env = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    resolve(
        saved,
        env("FDAI_GRAPH_MAIL_SENDER").as_deref(),
        env("FDAI_GRAPH_MAIL_TENANT_ID").as_deref(),
        env("FDAI_GRAPH_MAIL_CLIENT_ID").as_deref(),
    )
}

/// The app registration that the installer or updater prepared for a Microsoft 365 in another tenant.
/// It only fills in the settings screen; mail uses the saved connection.
#[must_use]
pub fn prepared_app_id() -> Option<String> {
    std::env::var("FDAI_GRAPH_MAIL_APP_ID")
        .ok()
        .map(|id| id.trim().to_ascii_lowercase())
        .filter(|id| is_guid(id))
}

/// The document kept in `state_kv`. `None` removes the saved connection.
#[must_use]
pub fn stored_document(config: Option<&GraphMailConfig>) -> Value {
    json!({ "schema_version": "fdai.settings.graph_mail.v1", "connection": config })
}

/// Why a mail was not accepted. Never carries a token or the provider's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphMailError {
    /// No Graph token, so nothing was sent. `transient` means a later try can work unchanged.
    SignIn {
        step: &'static str,
        code: String,
        transient: bool,
    },
    AttachmentsTooLarge,
    /// No connection to Graph, so nothing was sent.
    Unreachable,
    /// Graph answered, but not with success.
    Rejected {
        http_status: u16,
        code: Option<String>,
    },
    /// The request left without an answer: the mail may or may not have been accepted.
    Unconfirmed(&'static str),
}

impl GraphMailError {
    fn reason(&self) -> String {
        match self {
            Self::SignIn { code, .. } => code.clone(),
            other => other.to_string(),
        }
    }
}

impl fmt::Display for GraphMailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignIn { step, code, .. } => write!(f, "graph_{step}_failed:{code}"),
            Self::AttachmentsTooLarge => f.write_str("graph_attachments_over_3mb"),
            Self::Unreachable => f.write_str("graph_unreachable"),
            Self::Rejected {
                http_status,
                code: Some(code),
            } => write!(f, "graph_mail_http_status_{http_status}:{code}"),
            Self::Rejected {
                http_status,
                code: None,
            } => write!(f, "graph_mail_http_status_{http_status}"),
            Self::Unconfirmed(reason) => write!(f, "graph_{reason}"),
        }
    }
}

fn resolve(
    saved: Option<&Value>,
    env_sender: Option<&str>,
    env_tenant: Option<&str>,
    env_client: Option<&str>,
) -> GraphMailSetting {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(ToString::to_string);
    let (parsed, source) = match saved.map(|doc| doc.get("connection")) {
        Some(None) => return GraphMailSetting::Invalid("saved_settings_unreadable", "saved"),
        Some(Some(conn)) if !conn.is_null() => (
            GraphMailConfig::parse(
                &text(conn, "sender").unwrap_or_default(),
                text(conn, "tenant_id").as_deref(),
                text(conn, "client_id").as_deref(),
            ),
            "saved",
        ),
        _ => match env_sender {
            None => return GraphMailSetting::NotConfigured,
            Some(sender) => (
                GraphMailConfig::parse(sender, env_tenant, env_client),
                "environment",
            ),
        },
    };
    match parsed {
        Ok(config) => GraphMailSetting::Ready(config, source),
        Err(code) => GraphMailSetting::Invalid(code, source),
    }
}

/// Which identity this service runs as. Read from the token to guide setup, never to authorize.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RuntimeIdentity {
    pub object_id: Option<String>,
    pub client_id: Option<String>,
    pub tenant_id: Option<String>,
    /// `None` when the token does not say. Entra accepts only user-assigned identities here.
    pub user_assigned: Option<bool>,
}

pub(crate) fn token_claims(token: &str) -> Value {
    token
        .split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or(Value::Null)
}

pub(crate) fn runtime_identity(claims: &Value) -> RuntimeIdentity {
    let text = |key: &str| claims.get(key).and_then(Value::as_str).map(String::from);
    RuntimeIdentity {
        object_id: text("oid"),
        client_id: text("appid"),
        tenant_id: text("tid"),
        user_assigned: text("xms_mirid")
            .map(|id| id.to_ascii_lowercase().contains("/userassignedidentities/")),
    }
}

fn sign_in_error(err: &FederatedSignInError) -> GraphMailError {
    let (code, transient) = match err {
        FederatedSignInError::InvalidInput(field) => (format!("invalid_{field}"), false),
        FederatedSignInError::Transport(reason) => (format!("entra_{reason}"), true),
        FederatedSignInError::Rejected {
            http_status,
            aadsts,
        } => (
            aadsts.map_or_else(
                || format!("entra_http_{http_status}"),
                |code| format!("aadsts_{code}"),
            ),
            *http_status == 429 || *http_status >= 500,
        ),
        FederatedSignInError::InvalidResponse => (String::from("entra_invalid_response"), true),
    };
    GraphMailError::SignIn {
        step: "m365_sign_in",
        code,
        transient,
    }
}

fn no_identity() -> GraphMailError {
    GraphMailError::SignIn {
        step: "identity",
        code: String::from("managed_identity_unavailable"),
        transient: true,
    }
}

/// Gets the managed identity's token: for the exchange with the other tenant, or for Graph itself.
async fn identity_token(
    adapter: &KeylessAzureAdapter,
    for_other_tenant: bool,
) -> Result<String, GraphMailError> {
    let token = if for_other_tenant {
        adapter.acquire_federation_assertion(None).await
    } else {
        adapter
            .acquire_bearer_token_for_mode(
                GRAPH_RESOURCE,
                AzureAuthMode::FdaiExecutionIdentity,
                None,
                None,
            )
            .await
            .map(|(token, _via)| token)
    };
    token.map_err(|_| no_identity())
}

async fn graph_token(
    adapter: &KeylessAzureAdapter,
    config: &GraphMailConfig,
    identity_token: String,
) -> Result<String, GraphMailError> {
    let Some((tenant_id, client_id)) = config.other_tenant() else {
        return Ok(identity_token);
    };
    adapter
        .acquire_federated_app_token(tenant_id, client_id, &identity_token, GRAPH_RESOURCE, None)
        .await
        .map_err(|e| sign_in_error(&e))
}

fn step(id: &str, status: &str, code: Option<&str>) -> Value {
    json!({ "id": id, "status": status, "code": code })
}

/// Turns what each step returned into the list on the settings screen. Later steps are `skipped`
/// after a failure, and the mailbox permission is never reported as confirmed. `m365_app` names the
/// service principal that signed in, because the Exchange permission is granted to its object ID.
fn build_check(
    config: Result<&GraphMailConfig, &'static str>,
    identity: Result<&RuntimeIdentity, &GraphMailError>,
    graph_claims: Option<Result<&Value, &GraphMailError>>,
) -> Value {
    let settings_step = match config {
        Ok(_) => step("settings", "passed", None),
        Err(code) => step("settings", "failed", Some(code)),
    };
    let wrong_kind = config.is_ok_and(|c| c.other_tenant().is_some())
        && identity.is_ok_and(|i| i.user_assigned == Some(false));
    let identity_step = match identity {
        Ok(_) if wrong_kind => step("identity", "failed", Some("system_assigned_identity")),
        Ok(_) => step("identity", "passed", None),
        Err(failure) => step("identity", "failed", Some(&failure.reason())),
    };
    let (sign_in_step, permission_step) = match graph_claims {
        None => (
            step("m365_sign_in", "skipped", None),
            step("permission", "skipped", None),
        ),
        Some(Err(failure)) => (
            step("m365_sign_in", "failed", Some(&failure.reason())),
            step("permission", "skipped", None),
        ),
        Some(Ok(claims)) => {
            let tenant_wide = claims
                .get("roles")
                .and_then(Value::as_array)
                .is_some_and(|roles| roles.iter().any(|r| r.as_str() == Some(MAIL_SEND_ROLE)));
            (
                step("m365_sign_in", "passed", None),
                if tenant_wide {
                    step("permission", "warning", Some("tenant_wide_mail_send"))
                } else {
                    step("permission", "unknown", Some("confirm_with_test_mail"))
                },
            )
        }
    };
    let ready = matches!(graph_claims, Some(Ok(_)));
    json!({
        "result": if ready { "ready_for_test_mail" } else { "failed" },
        "steps": [settings_step, identity_step, sign_in_step, permission_step],
        "identity": identity.ok(),
        "m365_app": match graph_claims {
            Some(Ok(claims)) => json!({ "object_id": claims.get("oid"), "tenant_id": claims.get("tid") }),
            _ => Value::Null,
        },
    })
}

/// Checks the connection without sending mail. The identity step also runs without usable settings,
/// because the operator needs the identity's IDs to create the app registration.
pub async fn check_connection(config: Result<&GraphMailConfig, &'static str>) -> Value {
    let for_other_tenant = config.map_or(true, |c| c.other_tenant().is_some());
    let token = match KeylessAzureAdapter::try_new(None) {
        Ok(adapter) => identity_token(&adapter, for_other_tenant)
            .await
            .map(|token| (adapter, token)),
        Err(_) => Err(no_identity()),
    };
    let (adapter, token) = match token {
        Ok(found) => found,
        Err(failure) => return build_check(config, Err(&failure), None),
    };
    let identity = runtime_identity(&token_claims(&token));
    let Ok(ready) = config else {
        return build_check(config, Ok(&identity), None);
    };
    if for_other_tenant && identity.user_assigned == Some(false) {
        return build_check(config, Ok(&identity), None);
    }
    let claims = graph_token(&adapter, ready, token)
        .await
        .map(|token| token_claims(&token));
    build_check(config, Ok(&identity), Some(claims.as_ref()))
}

fn sanitize_graph_code(raw: &str) -> String {
    raw.chars()
        .filter(char::is_ascii_alphanumeric)
        .take(64)
        .collect()
}

pub struct GraphAttachment<'a> {
    pub filename: &'a str,
    pub content_type: &'a str,
    pub bytes: &'a [u8],
}

pub enum GraphBody<'a> {
    Text(&'a str),
    Html(&'a str),
}

pub struct GraphMail<'a> {
    pub to: &'a [String],
    pub subject: &'a str,
    pub body: GraphBody<'a>,
    pub attachments: Vec<GraphAttachment<'a>>,
}

impl GraphMail<'_> {
    fn check_size(&self) -> Result<(), GraphMailError> {
        let total: usize = self.attachments.iter().map(|a| a.bytes.len()).sum();
        if total > MAX_ATTACHMENT_BYTES {
            return Err(GraphMailError::AttachmentsTooLarge);
        }
        Ok(())
    }

    fn payload(&self) -> Value {
        let (content_type, content) = match self.body {
            GraphBody::Text(text) => ("Text", text),
            GraphBody::Html(html) => ("HTML", html),
        };
        let recipients: Vec<Value> = self
            .to
            .iter()
            .map(|r| json!({ "emailAddress": { "address": r.trim() } }))
            .collect();
        let attachments: Vec<Value> = self
            .attachments
            .iter()
            .map(|a| {
                json!({
                    "@odata.type": "#microsoft.graph.fileAttachment",
                    "name": a.filename.trim(),
                    "contentType": a.content_type.trim(),
                    "contentBytes": B64.encode(a.bytes),
                })
            })
            .collect();
        json!({
            "message": {
                "subject": self.subject,
                "body": { "contentType": content_type, "content": content },
                "toRecipients": recipients,
                "attachments": attachments,
            },
            "saveToSentItems": true
        })
    }
}

/// A signed-in connection to one sender mailbox.
pub struct GraphMailSession {
    adapter: KeylessAzureAdapter,
    token: String,
    sender: String,
}

/// Signs in without sending. A caller with a deadline can bound this apart from the send, because a
/// mail that never left is safe to try again.
pub async fn sign_in(config: &GraphMailConfig) -> Result<GraphMailSession, GraphMailError> {
    let adapter = KeylessAzureAdapter::try_new(None).map_err(|_| no_identity())?;
    let token = identity_token(&adapter, config.other_tenant().is_some()).await?;
    let token = graph_token(&adapter, config, token).await?;
    Ok(GraphMailSession {
        adapter,
        token,
        sender: config.sender.clone(),
    })
}

impl GraphMailSession {
    /// Sends through `POST /users/{sender}/sendMail` and returns Graph's request ID. Success means
    /// Graph accepted the message (202), not that it was delivered.
    pub async fn send(&self, mail: &GraphMail<'_>) -> Result<Option<String>, GraphMailError> {
        self.send_to(GRAPH_RESOURCE, mail).await
    }

    async fn send_to(
        &self,
        base: &str,
        mail: &GraphMail<'_>,
    ) -> Result<Option<String>, GraphMailError> {
        mail.check_size()?;
        let sender = form_encode(self.sender.trim());
        let req = Request::builder()
            .method(Method::POST)
            .uri(format!("{base}/v1.0/users/{sender}/sendMail"))
            .header("authorization", format!("Bearer {}", self.token.trim()))
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .header("user-agent", "fdai-mail/1.0")
            .body(Full::new(Bytes::from(mail.payload().to_string())))
            .map_err(|_| GraphMailError::Unreachable)?;
        let resp = tokio::time::timeout(SEND_TIMEOUT, self.adapter.http_client.request(req))
            .await
            .map_err(|_| GraphMailError::Unconfirmed("timeout"))?
            .map_err(|e| {
                if e.is_connect() {
                    GraphMailError::Unreachable
                } else {
                    GraphMailError::Unconfirmed("connection_lost")
                }
            })?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp
                .headers()
                .get("request-id")
                .and_then(|v| v.to_str().ok())
                .map(String::from));
        }
        let body = tokio::time::timeout(
            SEND_TIMEOUT,
            Limited::new(resp.into_body(), MAX_ERROR_BYTES).collect(),
        )
        .await;
        let code = match body {
            Ok(Ok(body)) => serde_json::from_slice::<Value>(&body.to_bytes())
                .ok()
                .and_then(|v| v.pointer("/error/code")?.as_str().map(sanitize_graph_code))
                .filter(|code| !code.is_empty()),
            _ => None,
        };
        Err(GraphMailError::Rejected {
            http_status: status.as_u16(),
            code,
        })
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    const TENANT: &str = "11111111-2222-3333-4444-555555555555";
    const APP: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

    fn other_tenant() -> GraphMailConfig {
        GraphMailConfig {
            sender: String::from("fdai@example.com"),
            tenant_id: Some(String::from(TENANT)),
            client_id: Some(String::from(APP)),
        }
    }

    fn token_with(claims: &Value) -> String {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()))
    }

    #[test]
    fn parse_requires_a_complete_and_safe_connection() {
        let parse = GraphMailConfig::parse;
        assert_eq!(
            parse(" fdai@example.com ", Some(TENANT), Some(APP)),
            Ok(other_tenant())
        );
        assert_eq!(
            parse("fdai@example.com", Some(" "), None).map(|c| c.mode()),
            Ok("same_tenant")
        );
        for (sender, tenant, client, code) in [
            ("", None, None, "sender_required"),
            ("fdai", None, None, "invalid_sender"),
            ("a/../b@example.com", None, None, "invalid_sender"),
            (
                "fdai@example.com",
                Some(TENANT),
                None,
                "tenant_and_client_go_together",
            ),
            (
                "fdai@example.com",
                None,
                Some(APP),
                "tenant_and_client_go_together",
            ),
            (
                "fdai@example.com",
                Some("common"),
                Some(APP),
                "invalid_tenant_id",
            ),
            (
                "fdai@example.com",
                Some(TENANT),
                Some("app"),
                "invalid_client_id",
            ),
        ] {
            assert_eq!(
                parse(sender, tenant, client),
                Err(code),
                "{sender} {tenant:?} {client:?}"
            );
        }
    }

    #[test]
    fn saved_settings_win_and_a_broken_setup_is_not_hidden() {
        let saved = stored_document(Some(&other_tenant()));
        let env = Some("env@example.com");
        assert_eq!(
            resolve(Some(&saved), env, None, None),
            GraphMailSetting::Ready(other_tenant(), "saved")
        );
        let removed = stored_document(None);
        assert!(matches!(
            resolve(Some(&removed), env, None, None),
            GraphMailSetting::Ready(c, "environment") if c.sender == "env@example.com"
        ));
        assert_eq!(
            resolve(Some(&removed), None, None, None),
            GraphMailSetting::NotConfigured
        );
        assert_eq!(
            resolve(None, None, Some(TENANT), None),
            GraphMailSetting::NotConfigured
        );
        assert_eq!(
            resolve(None, env, Some(TENANT), None),
            GraphMailSetting::Invalid("tenant_and_client_go_together", "environment")
        );
        assert_eq!(
            resolve(Some(&json!({})), env, None, None),
            GraphMailSetting::Invalid("saved_settings_unreadable", "saved")
        );
    }

    #[test]
    fn check_never_reports_the_mailbox_permission_as_confirmed() {
        let config = other_tenant();
        let identity = runtime_identity(&token_claims(&token_with(&json!({
            "oid": "o", "tid": "t", "appid": "a",
            "xms_mirid": "/subscriptions/s/resourcegroups/r/providers/Microsoft.ManagedIdentity/userAssignedIdentities/fdai"
        }))));
        assert_eq!(identity.user_assigned, Some(true));

        let scoped = json!({ "aud": GRAPH_RESOURCE, "oid": "app-in-m365", "tid": TENANT });
        let check = build_check(Ok(&config), Ok(&identity), Some(Ok(&scoped)));
        assert_eq!(check["result"], "ready_for_test_mail");
        assert_eq!(check["steps"][3]["status"], "unknown");
        assert_eq!(check["identity"]["object_id"], "o");
        assert_eq!(check["m365_app"]["object_id"], "app-in-m365");
        assert_eq!(check["m365_app"]["tenant_id"], TENANT);

        let tenant_wide = json!({ "roles": ["Mail.Send"] });
        let check = build_check(Ok(&config), Ok(&identity), Some(Ok(&tenant_wide)));
        assert_eq!(check["steps"][3]["code"], "tenant_wide_mail_send");
        assert_eq!(check["steps"][3]["status"], "warning");
    }

    #[test]
    fn check_stops_at_the_first_failure() {
        let config = other_tenant();
        let no_identity = super::no_identity();
        let check = build_check(Ok(&config), Err(&no_identity), None);
        assert_eq!(check["result"], "failed");
        assert_eq!(check["steps"][1]["status"], "failed");
        assert_eq!(check["steps"][2]["status"], "skipped");

        let system_assigned = RuntimeIdentity {
            user_assigned: Some(false),
            ..RuntimeIdentity::default()
        };
        let check = build_check(Ok(&config), Ok(&system_assigned), None);
        assert_eq!(check["steps"][1]["code"], "system_assigned_identity");

        let rejected = sign_in_error(&FederatedSignInError::Rejected {
            http_status: 401,
            aadsts: Some(700_213),
        });
        let check = build_check(
            Ok(&config),
            Ok(&RuntimeIdentity::default()),
            Some(Err(&rejected)),
        );
        assert_eq!(check["steps"][2]["code"], "aadsts_700213");
        assert!(check["m365_app"].is_null());
        assert_eq!(check["result"], "failed");
    }

    /// Answers one connection with `response` and returns the raw request.
    async fn send_once(response: &'static str) -> (Result<Option<String>, GraphMailError>, String) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut raw = vec![0_u8; 16 * 1024];
            let mut len = 0;
            while !String::from_utf8_lossy(&raw[..len]).ends_with("}") {
                let n = stream.read(&mut raw[len..]).await.expect("read");
                if n == 0 {
                    break;
                }
                len += n;
            }
            stream.write_all(response.as_bytes()).await.expect("write");
            String::from_utf8_lossy(&raw[..len]).to_string()
        });
        let to = [String::from("ops@example.com")];
        let result = session()
            .send_to(
                &base,
                &GraphMail {
                    to: &to,
                    subject: "s",
                    body: GraphBody::Text("line 1\nline 2"),
                    attachments: Vec::new(),
                },
            )
            .await;
        (result, server.await.expect("server"))
    }

    fn session() -> GraphMailSession {
        GraphMailSession {
            adapter: KeylessAzureAdapter::try_new(None).expect("adapter"),
            token: String::from("graph-token"),
            sender: String::from("fdai@example.com"),
        }
    }

    #[tokio::test]
    async fn sends_as_the_sender_mailbox_and_reads_the_answer() {
        let (sent, request) = send_once(
            "HTTP/1.1 202 Accepted\r\nrequest-id: r1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(sent, Ok(Some(String::from("r1"))));
        assert!(request.starts_with("POST /v1.0/users/fdai%40example.com/sendMail "));
        assert!(request.contains("Bearer graph-token"));
        assert!(request.contains(r#""contentType":"Text""#));

        let (refused, _) = send_once(
            "HTTP/1.1 403 Forbidden\r\nconnection: close\r\n\r\n{\"error\":{\"code\":\"ErrorAccessDenied\",\"message\":\"secret\"}}",
        )
        .await;
        assert_eq!(
            refused.map_err(|e| e.to_string()),
            Err(String::from("graph_mail_http_status_403:ErrorAccessDenied"))
        );

        let (lost, _) = send_once("").await;
        assert_eq!(lost, Err(GraphMailError::Unconfirmed("connection_lost")));
    }

    #[tokio::test]
    async fn a_mail_that_never_left_is_told_apart() {
        let to = [String::from("ops@example.com")];
        let mail = |bytes| GraphMail {
            to: &to,
            subject: "s",
            body: GraphBody::Html(""),
            attachments: vec![GraphAttachment {
                filename: "a.pdf",
                content_type: "application/pdf",
                bytes,
            }],
        };
        let too_big = vec![0; MAX_ATTACHMENT_BYTES + 1];
        // Nothing listens here any more, so this also proves the size is checked first.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let closed = format!("http://{}", listener.local_addr().expect("address"));
        drop(listener);
        assert_eq!(
            session().send_to(&closed, &mail(&too_big)).await,
            Err(GraphMailError::AttachmentsTooLarge)
        );
        assert_eq!(
            session().send_to(&closed, &mail(b"x")).await,
            Err(GraphMailError::Unreachable)
        );
    }
}
