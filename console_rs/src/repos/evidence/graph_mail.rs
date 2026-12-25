//! Report mail through Microsoft Graph: the saved connection, the test mail, and its record.
//! Sign-in, the connection check, and `sendMail` are shared with Core in `fdai_adapter_cloud`.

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
use serde_json::{json, Value};
use std::sync::{OnceLock, RwLock};

pub const GRAPH_MAIL_LAST_TEST_KV_KEY: &str = "settings:integrations:graph-mail-last-test:v1";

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

/// The connection in effect for report mail.
#[must_use]
pub fn current_setting() -> GraphMailSetting {
    let saved = saved_store().read().ok().and_then(|guard| guard.clone());
    effective_setting(saved.as_ref())
}

/// Sends one report mail. Success means Graph accepted it, not that it was delivered.
pub(super) async fn send_via_graph_mail(
    config: &GraphMailConfig,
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
    let session = sign_in(config).await.map_err(|e| e.to_string())?;
    session.send(&mail).await.map_err(|e| e.to_string())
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
}
