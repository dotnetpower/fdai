// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the Operator needs to write an alert into a chat: the language of the alerts, the names of the
//! subscriptions, and a stored alert whose details somebody asks for.

use fdai_adapter_cloud::alert_mail::chat::{
    slack_message, telegram_detail, ChatAlert, Reach, SignalText, SubscriptionNames, REACH_SETTING, SUBSCRIPTIONS_SQL,
};
use fdai_adapter_cloud::alert_mail::{AlertMail, MailLang};
use fdai_contracts::subscription_security::{AttackPathSeverity, SecurityAlertNotification};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};
use fdai_http_runtime::tokio::time::{timeout, Duration};

const READ_TIMEOUT: Duration = Duration::from_secs(5);

fn database() -> Option<String> {
    ["FDAI_STATE_STORE_DSN", "FDAI_DATABASE_URL"]
        .iter()
        .find_map(|name| std::env::var(name).ok().map(|dsn| dsn.trim().to_string()).filter(|dsn| !dsn.is_empty()))
}

pub(crate) fn has_database() -> bool {
    database().is_some()
}

pub(crate) async fn rows(sql: &str) -> Option<Vec<Vec<Option<String>>>> {
    let config = PgConnectionConfig::from_dsn(&database()?).ok()?;
    match timeout(READ_TIMEOUT, PgWireClient::query_once(&config, sql)).await {
        Ok(Ok(found)) => Some(found.rows),
        _ => None,
    }
}

/// The number of a stored alert. Anything else never reaches the database.
#[must_use]
pub(crate) fn is_alert_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The details of a stored alert for Telegram.
///
/// # Errors
/// `true` when the alert is no longer stored, `false` when the database gave no answer.
pub(crate) async fn stored_detail(id: &str) -> Result<String, bool> {
    if !is_alert_id(id) {
        return Err(true);
    }
    let sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key IN ('runtime:operational-alert:{id}', 'settings:integrations:v1')"
    );
    detail_of(&rows(&sql).await.ok_or(false)?).ok_or(true)
}

fn detail_of(rows: &[Vec<Option<String>>]) -> Option<String> {
    let document = |start: &str| {
        let row = rows.iter().find(|row| row.first().and_then(Option::as_deref).is_some_and(|key| key.starts_with(start)))?;
        serde_json::from_str::<Value>(row.get(1)?.as_deref()?).ok()
    };
    let record = document("runtime:operational-alert:")?;
    let lang = lang_of(document("settings:").as_ref());
    Some(telegram_detail(&ChatAlert::of_alert(&AlertMail::from_record(&record, lang, ""), None, Reach::Unknown)))
}

fn lang_of(settings: Option<&Value>) -> MailLang {
    MailLang::parse(settings.and_then(|saved| saved["email_lang"].as_str()).unwrap_or_default())
}

/// The language and the names for the alerts of one round.
pub(crate) async fn alert_words() -> (MailLang, SubscriptionNames) {
    let settings = rows("SELECT value::text FROM state_kv WHERE key = 'settings:integrations:v1'").await.unwrap_or_default();
    let saved = settings.first().and_then(|row| row.first()?.as_deref()).and_then(|raw| serde_json::from_str::<Value>(raw).ok());
    let names = rows(SUBSCRIPTIONS_SQL).await.unwrap_or_default();
    (lang_of(saved.as_ref()), SubscriptionNames::from_rows(&names))
}

/// A security alert of a subscription as a Slack message: `text` and `blocks`.
#[must_use]
pub(crate) fn security_alert(
    alert: &SecurityAlertNotification,
    subscription: &str,
    base: &str,
    (lang, names): &(MailLang, SubscriptionNames),
) -> Value {
    // An alert only informs. No request waits in the approvals because of it.
    let console_url = format!("{}/operations/live", base.trim_end_matches('/'));
    let action = alert.proposed_action_types.join(", ");
    let (title, body) = match lang {
        MailLang::Ko => (&alert.title_ko, &alert.body_ko),
        MailLang::En => (&alert.title_en, &alert.body_en),
    };
    let text = SignalText {
        lang: *lang,
        source: "subscription_shield",
        severity: match alert.severity {
            AttackPathSeverity::Critical => "critical",
            AttackPathSeverity::High => "high",
            AttackPathSeverity::Medium => "medium",
            AttackPathSeverity::Low => "low",
        },
        title,
        body,
        action: if action.is_empty() { "inspect_and_contain" } else { &action },
        console_url: &console_url,
    };
    let choice = fdai_contracts::runtime_settings::var(REACH_SETTING).unwrap_or_default();
    let reach = Reach::of(&choice, &std::env::var("FDAI_NETWORK_MODE").unwrap_or_default(), &console_url);
    slack_message(&ChatAlert::of_signal(&text, names.label(subscription).as_deref(), reach))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    fn row(key: &str, value: &Value) -> Vec<Option<String>> {
        vec![Some(key.to_string()), Some(value.to_string())]
    }

    #[test]
    fn details_come_from_the_stored_alert_in_the_language_of_the_settings() {
        let alert = json!({
            "alert_id": "abc1234567890def", "severity": "high", "category": "azure_policy", "source_table": "azure_policy",
            "vector": "storage-public-access", "observation": "", "resource": "vm-1", "detected_at": "2026-01-01T00:00:00Z",
        });
        let stored = row("runtime:operational-alert:abc1234567890def", &alert);
        let korean = detail_of(&[stored.clone(), row("settings:integrations:v1", &json!({ "email_lang": "ko" }))]).unwrap_or_default();
        assert!(korean.contains("지금 할 일"), "{korean}");
        let english = detail_of(&[row("settings:integrations:v1", &json!({ "email_lang": "en" })), stored]).unwrap_or_default();
        assert!(english.contains("What to do"), "{english}");
        assert_eq!(detail_of(&[row("settings:integrations:v1", &json!({}))]), None);
        assert!(is_alert_id("abc1234567890def") && !is_alert_id("a' OR '1'='1") && !is_alert_id(""));
    }
}
