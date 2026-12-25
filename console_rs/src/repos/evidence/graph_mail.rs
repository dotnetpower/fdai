//! Report mail through Microsoft 365: the saved connections, the test mail, and its record.
//!
//! Two ways exist and one is in effect: a sender account that signed in to the deployment's Logic App,
//! or Microsoft Graph with an application. Both are shared with Core in `fdai_adapter_cloud`.

use super::email_attachment_sender::{is_valid_email_addr, mask_sender_address, EmailMessage};
use crate::db::DbHandle;
use crate::repos::settings::fetch_kv_exact;
pub use fdai_adapter_cloud::graph_mail::{
    check_connection, prepared_app_id, stored_document, GraphMailConfig, GraphMailSetting,
    GRAPH_MAIL_CONFIG_KV_KEY,
};
use fdai_adapter_cloud::graph_mail::{
    effective_setting, sign_in, GraphAttachment, GraphBody, GraphMail,
};
pub use fdai_adapter_cloud::mail_logic_app::{
    check_mail_sign_in, sign_in_document, ConnectionStatus, MailLogicApp, MailLogicAppError,
    MailSignIn, MailSignInSetting, MAIL_SIGN_IN_KV_KEY,
};
use fdai_adapter_cloud::mail_logic_app::sign_in_setting;
use serde_json::{json, Value};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

pub const GRAPH_MAIL_LAST_TEST_KV_KEY: &str = "settings:integrations:graph-mail-last-test:v1";

/// A report can carry 3 MB of attachments, and the Logic App waits up to a minute for Outlook.
const SIGN_IN_SEND_TIMEOUT: Duration = Duration::from_secs(75);

#[derive(Clone, Default)]
struct Saved {
    graph: Option<Value>,
    sign_in: Option<Value>,
}

static SAVED: OnceLock<RwLock<Saved>> = OnceLock::new();

fn saved_store() -> &'static RwLock<Saved> {
    SAVED.get_or_init(RwLock::default)
}

fn saved() -> Saved {
    saved_store()
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Re-reads the saved settings, so a change made through another replica takes effect here too.
/// A failed read keeps the last known settings and is reported to the caller.
pub async fn hydrate_graph_mail_config(db: &DbHandle) -> Result<(), String> {
    if !db.is_configured() {
        return Ok(());
    }
    let read = |key| async move {
        Ok::<_, String>(fetch_kv_exact(db, key).await?.map(|(value, _)| value))
    };
    let (graph, sign_in) = tokio::try_join!(
        read(GRAPH_MAIL_CONFIG_KV_KEY),
        read(MAIL_SIGN_IN_KV_KEY)
    )?;
    if let Ok(mut guard) = saved_store().write() {
        *guard = Saved { graph, sign_in };
    }
    Ok(())
}

/// The Microsoft Graph connection, used when no signed-in account is.
#[must_use]
pub fn current_setting() -> GraphMailSetting {
    effective_setting(saved().graph.as_ref())
}

/// The confirmed account that signed in to the Logic App.
#[must_use]
pub fn current_sign_in() -> MailSignInSetting {
    sign_in_setting(
        saved().sign_in.as_ref(),
        MailLogicApp::from_env().is_some(),
    )
}

/// The Microsoft 365 connection that report mail leaves through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActiveMail {
    None,
    SignIn(MailSignIn),
    Graph(GraphMailConfig),
    /// Chosen but unusable: mail fails here instead of moving to another path.
    Invalid {
        transport: &'static str,
        code: &'static str,
    },
}

pub const SIGN_IN_TRANSPORT: &str = "mail_sign_in";
pub const GRAPH_TRANSPORT: &str = "graph_mail";

/// A confirmed sign-in goes before Microsoft Graph.
#[must_use]
pub fn active_mail() -> ActiveMail {
    choose_mail(current_sign_in(), current_setting())
}

fn choose_mail(sign_in: MailSignInSetting, graph: GraphMailSetting) -> ActiveMail {
    match (sign_in, graph) {
        (MailSignInSetting::Ready(account), _) => ActiveMail::SignIn(account),
        (MailSignInSetting::Invalid(code), _) => ActiveMail::Invalid {
            transport: SIGN_IN_TRANSPORT,
            code,
        },
        (_, GraphMailSetting::Ready(config, _)) => ActiveMail::Graph(config),
        (_, GraphMailSetting::Invalid(code, _)) => ActiveMail::Invalid {
            transport: GRAPH_TRANSPORT,
            code,
        },
        (_, GraphMailSetting::NotConfigured) => ActiveMail::None,
    }
}

impl ActiveMail {
    #[must_use]
    pub fn sender(&self) -> Option<&str> {
        match self {
            Self::SignIn(account) => Some(&account.sender),
            Self::Graph(config) => Some(&config.sender),
            Self::None | Self::Invalid { .. } => None,
        }
    }

    #[must_use]
    pub fn transport(&self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::SignIn(_) => Some(SIGN_IN_TRANSPORT),
            Self::Graph(_) => Some(GRAPH_TRANSPORT),
            Self::Invalid { transport, .. } => Some(transport),
        }
    }

    /// What a test mail record is bound to.
    fn fingerprint(&self) -> Value {
        match self {
            Self::SignIn(account) => json!({ "sign_in": account }),
            Self::Graph(config) => json!(config),
            Self::None | Self::Invalid { .. } => Value::Null,
        }
    }
}

/// Sends one report mail. Success means Microsoft 365 accepted it, not that it was delivered.
pub(super) async fn send_report_mail(
    active: &ActiveMail,
    msg: &EmailMessage,
) -> Result<Option<String>, String> {
    let mail = GraphMail {
        to: &msg.recipients,
        subject: &msg.subject,
        body: GraphBody::Html(&msg.html_body),
        attachments: msg
            .attachments
            .iter()
            .map(|a| GraphAttachment {
                filename: &a.filename,
                content_type: &a.content_type,
                bytes: &a.bytes,
            })
            .collect(),
    };
    match active {
        ActiveMail::Graph(config) => {
            let session = sign_in(config).await.map_err(|e| e.to_string())?;
            session.send(&mail).await.map_err(|e| e.to_string())
        }
        ActiveMail::SignIn(_) => {
            let send = async {
                let app = MailLogicApp::from_env().ok_or(MailLogicAppError::NotPrepared)?;
                app.connect().await?.send(&mail, SIGN_IN_SEND_TIMEOUT).await
            };
            send.await.map(|()| None).map_err(|e| e.to_string())
        }
        ActiveMail::Invalid { code, .. } => Err(format!("mail_settings_invalid:{code}")),
        ActiveMail::None => Err(String::from("not_configured")),
    }
}

/// Sends one short mail to prove that the mailbox accepts this connection.
pub async fn send_test_mail(active: &ActiveMail, recipient: &str) -> Result<(), String> {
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
    send_report_mail(active, &msg).await.map(|_| ())
}

/// The record of a test mail. It keeps the connection it was sent through, so a later settings
/// change does not inherit an old success.
#[must_use]
pub fn last_test_document(
    active: &ActiveMail,
    recipient: &str,
    at_utc: &str,
    outcome: &Result<(), String>,
) -> Value {
    json!({
        "schema_version": "fdai.settings.graph_mail_last_test.v1",
        "connection": active.fingerprint(),
        "at_utc": at_utc,
        "accepted": outcome.is_ok(),
        "code": outcome.as_ref().err(),
        "recipient_masked": mask_sender_address(recipient),
    })
}

/// The last test mail, only if it went through the connection that is in effect now.
#[must_use]
pub fn matching_last_test(record: Option<Value>, active: &ActiveMail) -> Option<Value> {
    let mut record = record?;
    let tested = record.as_object_mut()?.remove("connection")?;
    (!tested.is_null() && tested == active.fingerprint()).then_some(record)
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

    #[test]
    fn an_old_test_result_does_not_survive_a_settings_change() {
        let config = other_tenant();
        let graph = ActiveMail::Graph(config.clone());
        let record =
            last_test_document(&graph, "ops@example.com", "2026-01-01T00:00:00Z", &Ok(()));
        let shown = matching_last_test(Some(record.clone()), &graph);
        assert_eq!(shown.as_ref().map(|r| r["accepted"] == true), Some(true));
        assert!(shown.is_some_and(|r| r.get("connection").is_none()));
        let changed = GraphMailConfig {
            sender: String::from("other@example.com"),
            ..config
        };
        let account = MailSignIn {
            sender: changed.sender.clone(),
            tenant_id: changed.tenant_id.clone(),
        };
        for other in [
            ActiveMail::Graph(changed),
            ActiveMail::SignIn(account),
            ActiveMail::None,
        ] {
            assert_eq!(matching_last_test(Some(record.clone()), &other), None);
        }
    }

    #[test]
    fn a_confirmed_sign_in_goes_before_graph_even_when_it_cannot_work() {
        let account = MailSignIn {
            sender: String::from("fdai@example.com"),
            tenant_id: None,
        };
        let graph = || GraphMailSetting::Ready(other_tenant(), "saved");
        assert_eq!(
            choose_mail(MailSignInSetting::Ready(account.clone()), graph()),
            ActiveMail::SignIn(account)
        );
        let broken = choose_mail(MailSignInSetting::Invalid("x"), graph());
        assert_eq!(broken.transport(), Some(SIGN_IN_TRANSPORT));
        assert_eq!(
            choose_mail(MailSignInSetting::NotConfigured, graph()),
            ActiveMail::Graph(other_tenant())
        );
    }
}
