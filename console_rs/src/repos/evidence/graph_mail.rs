//! Microsoft Graph mail: connection settings, a connection check, and `sendMail`.
//!
//! Two setups work without a stored secret:
//! - Microsoft 365 in the Azure tenant: the console's managed identity calls Graph itself.
//! - Microsoft 365 in another tenant: the managed identity signs in as a multitenant app that is
//!   registered in the Azure tenant and provisioned in the Microsoft 365 tenant.
//!
//! The settings hold no secret, so they are kept in `state_kv`. A check cannot prove that a mailbox
//! accepts mail, because Exchange RBAC grants do not appear in the token. Only a test mail does.

use super::email_attachment_sender::{
    is_valid_email_addr, mask_sender_address, percent_encode_path_segment, post_https_json,
    read_trimmed_env, EmailMessage,
};
use crate::db::DbHandle;
use crate::repos::settings::fetch_kv_exact;
use fdai_adapter_cloud::cross_tenant_auth::FederatedSignInError;
use fdai_adapter_cloud::model_provisioning::AzureAuthMode;
use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_http_runtime::base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD},
    Engine as _,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{OnceLock, RwLock};

pub const GRAPH_MAIL_CONFIG_KV_KEY: &str = "settings:integrations:graph-mail:v1";
pub const GRAPH_MAIL_LAST_TEST_KV_KEY: &str = "settings:integrations:graph-mail-last-test:v1";
const GRAPH_RESOURCE: &str = "https://graph.microsoft.com";
const MAIL_SEND_ROLE: &str = "Mail.Send";
/// Graph takes attachments of up to 3 MB in one `sendMail` call; larger ones need an upload session.
const MAX_ATTACHMENT_BYTES: usize = 3 * 1024 * 1024;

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
        if !is_valid_email_addr(sender) || sender.contains('/') || sender.contains("..") {
            return Err("invalid_sender");
        }
        if tenant_id.is_some() != client_id.is_some() {
            return Err("tenant_and_client_go_together");
        }
        let is_guid = super::acs_email_activator::is_valid_uuid;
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

static SAVED: OnceLock<RwLock<Option<Value>>> = OnceLock::new();

fn saved_store() -> &'static RwLock<Option<Value>> {
    SAVED.get_or_init(|| RwLock::new(None))
}

/// Re-reads the saved settings, so a change made through another replica takes effect here too.
/// A failed read keeps the last known settings and is reported to the caller.
pub async fn hydrate_graph_mail_config(db: &DbHandle) -> Result<(), String> {
    if !db.is_configured() {
        return Ok(());
    }
    let row = fetch_kv_exact(db, GRAPH_MAIL_CONFIG_KV_KEY).await?;
    if let Ok(mut guard) = saved_store().write() {
        *guard = row.map(|(value, _)| value);
    }
    Ok(())
}

/// The document kept in `state_kv`. `None` removes the saved connection.
#[must_use]
pub fn stored_document(config: Option<&GraphMailConfig>) -> Value {
    json!({ "schema_version": "fdai.settings.graph_mail.v1", "connection": config })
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

/// Settings saved in the console win over the deployment's `FDAI_GRAPH_MAIL_*` variables.
#[must_use]
pub fn current_setting() -> GraphMailSetting {
    let saved = saved_store().read().ok().and_then(|guard| guard.clone());
    resolve(
        saved.as_ref(),
        read_trimmed_env("FDAI_GRAPH_MAIL_SENDER").as_deref(),
        read_trimmed_env("FDAI_GRAPH_MAIL_TENANT_ID").as_deref(),
        read_trimmed_env("FDAI_GRAPH_MAIL_CLIENT_ID").as_deref(),
    )
}

/// Which identity the console runs as. Read from the token to guide setup, never to authorize.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RuntimeIdentity {
    pub object_id: Option<String>,
    pub client_id: Option<String>,
    pub tenant_id: Option<String>,
    /// `None` when the token does not say. Entra accepts only user-assigned identities here.
    pub user_assigned: Option<bool>,
}

fn token_claims(token: &str) -> Value {
    token
        .split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or(Value::Null)
}

fn runtime_identity(claims: &Value) -> RuntimeIdentity {
    let text = |key: &str| claims.get(key).and_then(Value::as_str).map(String::from);
    RuntimeIdentity {
        object_id: text("oid"),
        client_id: text("appid"),
        tenant_id: text("tid"),
        user_assigned: text("xms_mirid")
            .map(|id| id.to_ascii_lowercase().contains("/userassignedidentities/")),
    }
}

/// A failed sign-in step with a stable code for the settings screen.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SignInFailure {
    step: &'static str,
    code: String,
}

fn sign_in_failure(err: &FederatedSignInError) -> SignInFailure {
    let code = match err {
        FederatedSignInError::InvalidInput(field) => format!("invalid_{field}"),
        FederatedSignInError::Transport(reason) => format!("entra_{reason}"),
        FederatedSignInError::Rejected {
            aadsts: Some(code), ..
        } => format!("aadsts_{code}"),
        FederatedSignInError::Rejected { http_status, .. } => format!("entra_http_{http_status}"),
        FederatedSignInError::InvalidResponse => String::from("entra_invalid_response"),
    };
    SignInFailure {
        step: "m365_sign_in",
        code,
    }
}

/// Gets the managed identity's token: for the exchange with the other tenant, or for Graph itself.
async fn identity_token(
    adapter: &KeylessAzureAdapter,
    for_other_tenant: bool,
) -> Result<String, SignInFailure> {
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
    token.map_err(|_| SignInFailure {
        step: "identity",
        code: String::from("managed_identity_unavailable"),
    })
}

async fn graph_token(
    adapter: &KeylessAzureAdapter,
    config: &GraphMailConfig,
    identity_token: String,
) -> Result<String, SignInFailure> {
    let Some((tenant_id, client_id)) = config.other_tenant() else {
        return Ok(identity_token);
    };
    adapter
        .acquire_federated_app_token(tenant_id, client_id, &identity_token, GRAPH_RESOURCE, None)
        .await
        .map_err(|e| sign_in_failure(&e))
}

fn step(id: &str, status: &str, code: Option<&str>) -> Value {
    json!({ "id": id, "status": status, "code": code })
}

/// Turns what each step returned into the list on the settings screen. Later steps are `skipped`
/// after a failure, and the mailbox permission is never reported as confirmed.
fn build_check(
    config: Result<&GraphMailConfig, &'static str>,
    identity: Result<&RuntimeIdentity, &SignInFailure>,
    graph_claims: Option<Result<&Value, &SignInFailure>>,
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
        Err(failure) => step("identity", "failed", Some(&failure.code)),
    };
    let (sign_in_step, permission_step) = match graph_claims {
        None => (
            step("m365_sign_in", "skipped", None),
            step("permission", "skipped", None),
        ),
        Some(Err(failure)) => (
            step("m365_sign_in", "failed", Some(&failure.code)),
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
        Err(_) => Err(SignInFailure {
            step: "identity",
            code: String::from("managed_identity_unavailable"),
        }),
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

/// Sends through `POST /users/{sender}/sendMail`. Success means Graph accepted the message (202),
/// not that it was delivered.
pub(super) async fn send_via_graph_mail(
    config: &GraphMailConfig,
    msg: &EmailMessage,
) -> Result<Option<String>, String> {
    let attachment_bytes: usize = msg.attachments.iter().map(|a| a.bytes.len()).sum();
    if attachment_bytes > MAX_ATTACHMENT_BYTES {
        return Err(String::from("graph_attachments_over_3mb"));
    }
    let adapter = KeylessAzureAdapter::try_new(None).map_err(ToString::to_string)?;
    let sign_in = async {
        let token = identity_token(&adapter, config.other_tenant().is_some()).await?;
        graph_token(&adapter, config, token).await
    };
    let token = sign_in
        .await
        .map_err(|f| format!("graph_{}_failed:{}", f.step, f.code))?;

    let url = format!(
        "{GRAPH_RESOURCE}/v1.0/users/{}/sendMail",
        percent_encode_path_segment(&config.sender)
    );
    let recipients: Vec<Value> = msg
        .recipients
        .iter()
        .map(|r| json!({ "emailAddress": { "address": r.trim() } }))
        .collect();
    let attachments: Vec<Value> = msg
        .attachments
        .iter()
        .map(|a| {
            json!({
                "@odata.type": "#microsoft.graph.fileAttachment",
                "name": a.filename.trim(),
                "contentType": a.content_type.trim(),
                "contentBytes": B64.encode(&a.bytes),
            })
        })
        .collect();
    let payload = json!({
        "message": {
            "subject": msg.subject,
            "body": { "contentType": "HTML", "content": msg.html_body },
            "toRecipients": recipients,
            "attachments": attachments,
        },
        "saveToSentItems": true
    });
    let (status, request_id, body) = post_https_json(&url, &token, &payload).await?;
    if (200..300).contains(&status) {
        return Ok(request_id);
    }
    let code = body
        .as_ref()
        .and_then(|b| b.pointer("/error/code"))
        .and_then(Value::as_str)
        .map(sanitize_graph_code)
        .filter(|c| !c.is_empty());
    Err(match code {
        Some(code) => format!("graph_mail_http_status_{status}:{code}"),
        None => format!("graph_mail_http_status_{status}"),
    })
}

/// Sends one short mail to prove that the mailbox accepts this connection.
pub async fn send_test_mail(config: &GraphMailConfig, recipient: &str) -> Result<(), String> {
    if !is_valid_email_addr(recipient) {
        return Err(String::from("invalid_recipient"));
    }
    let text = "FDAI 메일 연결 시험입니다. 이 메일을 받았다면 연결이 정상입니다. / \
                This is an FDAI mail connection test. If you received it, the connection works.";
    let msg = EmailMessage {
        recipients: vec![recipient.trim().to_string()],
        subject: String::from("[FDAI] 메일 연결 시험 / Mail connection test"),
        text_body: text.to_string(),
        html_body: format!("<p>{text}</p>"),
        attachments: Vec::new(),
    };
    send_via_graph_mail(config, &msg).await.map(|_| ())
}

/// The record of a test mail. It keeps the connection it was sent through, so a later settings
/// change does not inherit an old success.
#[must_use]
pub fn last_test_document(
    config: &GraphMailConfig,
    recipient: &str,
    at_utc: &str,
    outcome: &Result<(), String>,
) -> Value {
    json!({
        "schema_version": "fdai.settings.graph_mail_last_test.v1",
        "connection": config,
        "at_utc": at_utc,
        "accepted": outcome.is_ok(),
        "code": outcome.as_ref().err(),
        "recipient_masked": mask_sender_address(recipient),
    })
}

/// The last test mail, only if it went through the connection that is in effect now.
#[must_use]
pub fn matching_last_test(record: Option<Value>, config: &GraphMailConfig) -> Option<Value> {
    let mut record = record?;
    let tested: GraphMailConfig =
        serde_json::from_value(record.get("connection").cloned()?).ok()?;
    record.as_object_mut()?.remove("connection");
    (tested == *config).then_some(record)
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let scoped = json!({ "aud": GRAPH_RESOURCE });
        let check = build_check(Ok(&config), Ok(&identity), Some(Ok(&scoped)));
        assert_eq!(check["result"], "ready_for_test_mail");
        assert_eq!(check["steps"][3]["status"], "unknown");
        assert_eq!(check["identity"]["object_id"], "o");

        let tenant_wide = json!({ "roles": ["Mail.Send"] });
        let check = build_check(Ok(&config), Ok(&identity), Some(Ok(&tenant_wide)));
        assert_eq!(check["steps"][3]["code"], "tenant_wide_mail_send");
        assert_eq!(check["steps"][3]["status"], "warning");
    }

    #[test]
    fn check_stops_at_the_first_failure() {
        let config = other_tenant();
        let no_identity = SignInFailure {
            step: "identity",
            code: String::from("managed_identity_unavailable"),
        };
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

        let rejected = sign_in_failure(&FederatedSignInError::Rejected {
            http_status: 401,
            aadsts: Some(700_213),
        });
        let check = build_check(
            Ok(&config),
            Ok(&RuntimeIdentity::default()),
            Some(Err(&rejected)),
        );
        assert_eq!(check["steps"][2]["code"], "aadsts_700213");
        assert_eq!(check["result"], "failed");
    }

    #[test]
    fn an_old_test_result_does_not_survive_a_settings_change() {
        let config = other_tenant();
        let record =
            last_test_document(&config, "ops@example.com", "2026-01-01T00:00:00Z", &Ok(()));
        let shown = matching_last_test(Some(record.clone()), &config);
        assert_eq!(shown.as_ref().map(|r| r["accepted"] == true), Some(true));
        assert!(shown.is_some_and(|r| r.get("connection").is_none()));
        let changed = GraphMailConfig {
            sender: String::from("other@example.com"),
            ..config
        };
        assert_eq!(matching_last_test(Some(record), &changed), None);
    }

    #[tokio::test]
    async fn refuses_attachments_that_graph_would_reject_before_signing_in() {
        let msg = EmailMessage {
            recipients: vec![String::from("ops@example.com")],
            subject: String::from("s"),
            text_body: String::new(),
            html_body: String::new(),
            attachments: vec![super::super::email_attachment_sender::EmailAttachment {
                filename: String::from("big.pdf"),
                content_type: String::from("application/pdf"),
                bytes: vec![0; MAX_ATTACHMENT_BYTES + 1],
            }],
        };
        assert_eq!(
            send_via_graph_mail(&other_tenant(), &msg).await,
            Err(String::from("graph_attachments_over_3mb"))
        );
    }
}
