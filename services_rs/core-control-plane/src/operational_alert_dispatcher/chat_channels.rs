// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an alert looks like in Slack, Teams and Telegram, for alerts that are stored and for live signals.

use super::{
    console_base, graph_mail::{recent_mail_settings, MailSettings}, post_webhook_bounded, sanitize_console_base_url,
    OperationalAlertEvent, WebhookDispatchOutcome,
};
use crate::realtime_admin_alert_bridge::AdminAlertSignal;
use fdai_adapter_cloud::alert_mail::chat::{
    telegram_message, ChatAlert, Reach, SignalText, SubscriptionNames, TelegramStyle, FALLBACKS, REACH_SETTING, TELEGRAM_STYLE_SETTING,
};
use fdai_adapter_cloud::alert_mail::{AlertMail, MailLang};
use fdai_http_runtime::serde_json::Value;

fn reach(url: &str) -> Reach {
    let choice = fdai_contracts::runtime_settings::var(REACH_SETTING).unwrap_or_default();
    Reach::of(&choice, &std::env::var("FDAI_NETWORK_MODE").unwrap_or_default(), url)
}

/// The alert as mail and chat describe it.
pub(super) fn alert_text<'a>(
    alert_id: &'a str,
    ev: &'a OperationalAlertEvent,
    console_url: &'a str,
    lang: MailLang,
    planned_work: &'a Value,
) -> AlertMail<'a> {
    AlertMail {
        lang,
        planned_work: Some(planned_work),
        alert_id,
        severity: ev.severity.as_str(),
        kind: &ev.alert_kind,
        source: &ev.source,
        title: &ev.title,
        summary: &ev.summary,
        resource_id: &ev.resource_id,
        rule: ev.recommended_guard.as_deref(),
        observed_at: &ev.observed_at,
        console_url,
    }
}

pub(super) fn chat_alert(alert_id: &str, ev: &OperationalAlertEvent, console_url: &str, settings: &MailSettings) -> ChatAlert {
    let work = settings.planned_work(&ev.resource_id);
    let alert = alert_text(alert_id, ev, console_url, settings.lang, &work);
    ChatAlert::of_alert(&alert, settings.subscriptions.label(&ev.subscription_id).as_deref(), reach(console_url))
}

/// A live signal in the language and with the links of the alert settings.
pub(crate) async fn chat_signal(signal: &AdminAlertSignal) -> ChatAlert {
    let settings = recent_mail_settings().await;
    signal_text(signal, console_base(&settings).as_deref(), settings.lang, &settings.subscriptions)
}

fn signal_text(signal: &AdminAlertSignal, base: Option<&str>, lang: MailLang, names: &SubscriptionNames) -> ChatAlert {
    // A signal only informs. No request waits in the approvals because of it.
    let console_url = base.and_then(sanitize_console_base_url).map(|base| format!("{base}/operations/live")).unwrap_or_default();
    let (title, body) = match (&signal.korean, lang) {
        (Some((title, body)), MailLang::Ko) => (title, body),
        _ => (&signal.title, &signal.body),
    };
    let text = SignalText {
        lang,
        source: &signal.source,
        severity: &signal.severity,
        title,
        body,
        action: &signal.recommended_action,
        console_url: &console_url,
    };
    ChatAlert::of_signal(&text, names.label(&signal.scope).as_deref(), reach(&console_url))
}

/// The address and the body for Telegram. `url` names the plain method; the format may need another one.
pub(crate) fn telegram_request(alert: &ChatAlert, url: &str, chat: &str) -> (String, Value) {
    let choice = fdai_contracts::runtime_settings::var(TELEGRAM_STYLE_SETTING).unwrap_or_default();
    let (method, body) = telegram_message(alert, chat, TelegramStyle::of(&choice, chat));
    (with_method(url, method), body)
}

fn with_method(url: &str, method: &str) -> String {
    url.rsplit_once('/').map_or_else(|| url.to_string(), |(bot, _)| format!("{bot}/{method}"))
}

/// Slack's own incoming webhooks take blocks. A workflow trigger or another chat program behind a Slack
/// setting expects the fields it was set up with.
pub(crate) fn takes_slack_blocks(url: &str) -> bool {
    ["https://hooks.slack.com/services/", "https://hooks.slack-gov.com/services/"].iter().any(|start| url.trim().starts_with(start))
}

/// Splits a body from the simpler ones that go out when the channel refuses it.
pub(crate) fn split_fallbacks(payload: &Value) -> (Value, Vec<Value>) {
    let mut body = payload.clone();
    let rest = body.as_object_mut().and_then(|body| body.remove(FALLBACKS)).and_then(|rest| rest.as_array().cloned());
    (body, rest.unwrap_or_default())
}

/// Status 400 also says that the chat is gone. Another format does not help then.
pub(super) async fn post_with_fallbacks(url: &str, payload: &Value) -> WebhookDispatchOutcome {
    let (body, rest) = split_fallbacks(payload);
    let mut outcome = post_webhook_bounded(url, &body).await;
    for simpler in &rest {
        if outcome.http_status != Some(400) || outcome.error_code.as_deref() != Some("http_400") {
            break;
        }
        outcome = post_webhook_bounded(&with_method(url, "sendMessage"), simpler).await;
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_adapter_cloud::alert_mail::chat::slack_message;
    use fdai_http_runtime::serde_json::json;

    const ID: &str = "00000000-0000-0000-0000-000000000001";

    fn names(rows: &[(&str, &str)]) -> SubscriptionNames {
        SubscriptionNames::from_rows(&rows.iter().map(|(a, b)| vec![Some((*a).to_string()), Some((*b).to_string())]).collect::<Vec<_>>())
    }

    #[test]
    fn a_signal_speaks_the_language_of_the_settings_and_asks_for_no_approval() {
        let signal = AdminAlertSignal {
            dedup_key: String::from("k"),
            source: String::from("subscription_shield"),
            severity: String::from("high"),
            scope: String::from(ID),
            title: String::from("English title"),
            body: String::from("English body"),
            korean: Some((String::from("한국어 제목"), String::from("한국어 내용"))),
            recommended_action: String::from("inspect"),
            target: String::new(),
            requires_hil_approval: true,
        };
        let sent = |lang| slack_message(&signal_text(&signal, Some("https://console.example.com"), lang, &names(&[]))).to_string();
        assert!(sent(MailLang::Ko).contains("한국어 제목") && !sent(MailLang::Ko).contains("English"));
        assert!(sent(MailLang::En).contains("English title") && !sent(MailLang::En).contains("한국어"));
        assert!(sent(MailLang::Ko).contains("https://console.example.com/operations/live"));
        assert!(!sent(MailLang::Ko).contains("승인") && !sent(MailLang::En).contains("approv"));
    }

    #[test]
    fn fallbacks_never_leave_and_go_to_the_plain_method() {
        let (body, rest) = split_fallbacks(&json!({ "chat_id": "1", FALLBACKS: [{ "text": "a" }] }));
        assert_eq!((body, rest), (json!({ "chat_id": "1" }), vec![json!({ "text": "a" })]));
        assert_eq!(with_method("https://api.telegram.org/bot1:a/sendMessage", "sendRichMessage"), "https://api.telegram.org/bot1:a/sendRichMessage");
        assert!(takes_slack_blocks("https://hooks.slack.com/services/T/B/x"));
        assert!(!takes_slack_blocks("https://hooks.slack.com/triggers/T/1/x"));
    }
}
