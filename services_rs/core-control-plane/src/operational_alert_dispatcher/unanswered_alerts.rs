// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reminds the alert channels of critical alerts that nobody has answered.
//!
//! One message names everything that waits, so that a reminder never looks like the same alert again. Each
//! alert is named at most twice, and there are hours between two messages. An answer is an acknowledgement,
//! a decision, a mute, or the end of the alert. One row in `state_kv` holds what was named.
//!
//! With a saved on-call schedule the message names who is on call and goes to this person by mail as well.

use super::alert_mutes::{deleted, documents, host, named, texts};
use super::finding_delivery::enqueue_notice;
use super::incident_shares::{in_path, rows};
use super::graph_mail::{mail_target, recent_mail_settings, MailSettings};
use super::{current_unix_secs, render_event, AlertSeverity, AlertTarget, OperationalAlertEvent};
use fdai_adapter_cloud::alert_mail::chat::{ChatAlert, Reach};
use fdai_adapter_cloud::alert_mail::{AlertMail, MailLang};
use fdai_domain_core::alert_mute::LASTING_KINDS;
use fdai_domain_core::on_call::{OnCall, Turn};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{json, Map, Value};

pub(super) const SOURCE: &str = "alert_reminder";
const KIND: &str = "alerts_unanswered";
/// The binding of the mail to the person on call.
pub(super) const ON_CALL: &str = "on_call";
const STATE_KEY: &str = "runtime:alert-reminder:v1";
/// The ID of the alert follows when the message is about a single one.
const ONE: &str = "alert:";
const HOUR: i64 = 3600;
/// How long after its message an alert is named for the first time, and after that for the last time.
const WAITS: [i64; 2] = [HOUR, 8 * HOUR];
/// The time between two reminders, however many alerts wait.
const GAP: i64 = 6 * HOUR;
/// An older alert is left to the daily summary and the Console.
const LOOK_BACK: i64 = 48 * HOUR;
/// Kinds of alerts named in one message.
const NAMED: usize = 5;

/// The Console page that a reminder opens.
pub(super) fn link_path(event: &OperationalAlertEvent) -> Option<String> {
    (event.source == SOURCE).then(|| match event.evidence_digest.strip_prefix(ONE) {
        Some(id) => format!("/operations/live?alert={}", in_path(id)),
        None => "/operations/alert-quality?list=alerts".to_string(),
    })
}

pub(super) async fn tick(client: &mut PgWireClient) -> Result<(), &'static str> {
    let settings = recent_mail_settings().await;
    tick_at(client, current_unix_secs() as i64, settings.lang, settings.on_call.as_ref()).await
}

/// The mail to the person on call now, unless this person gets the usual mail anyway.
pub(super) fn on_call_target(
    alert_id: &str,
    event: &OperationalAlertEvent,
    console_url: &str,
    settings: &MailSettings,
    others: &[AlertTarget],
) -> Option<AlertTarget> {
    if event.source != SOURCE {
        return None;
    }
    let turn = settings.on_call.as_ref()?.at(current_unix_secs() as i64)?;
    let is_told = others.iter().filter(|target| target.0 == "email").flat_map(|target| target.3["to"].as_array().into_iter().flatten())
        .any(|to| to.as_str().is_some_and(|to| to.eq_ignore_ascii_case(&turn.person.mail)));
    if is_told {
        return None;
    }
    let mail = render_event(alert_id, event, console_url, settings);
    match mail_target(alert_id, event.severity.as_str(), &mail, console_url, settings, Some(&turn.person.mail)) {
        Ok(target) => target.map(|(channel, _, url, body)| (channel, ON_CALL, url, body)),
        Err(code) => {
            eprintln!("[operational-alert-dispatcher] channel=email alert={alert_id} on_call code={code}");
            None
        }
    }
}

async fn tick_at(client: &mut PgWireClient, now: i64, lang: MailLang, on_call: Option<&OnCall>) -> Result<(), &'static str> {
    // The first run notes the time only, so an update of FDAI sends nothing about alerts from before it.
    let begin = json!({ "since": now, "last_sent": 0, "named": {} });
    rows(client, &format!(
        "INSERT INTO state_kv (key, value) VALUES ('{STATE_KEY}', {}::jsonb) ON CONFLICT (key) DO NOTHING",
        pg_quote_literal(&begin.to_string())
    )).await?;
    rows(client, "BEGIN").await?;
    let done = remind(client, now, lang, on_call.and_then(|schedule| schedule.at(now)).as_ref()).await;
    rows(client, if done.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
    done
}

/// Another Core that reads the row at the same time leaves this round out.
async fn remind(client: &mut PgWireClient, now: i64, lang: MailLang, turn: Option<&Turn>) -> Result<(), &'static str> {
    let read = format!("SELECT value::text FROM state_kv WHERE key = '{STATE_KEY}' FOR UPDATE SKIP LOCKED");
    let Some(state) = documents(client, &read).await?.pop() else { return Ok(()) };
    if state["last_sent"].as_i64().unwrap_or(0) + GAP > now {
        return Ok(());
    }
    let since = state["since"].as_i64().unwrap_or(now).max(now - LOOK_BACK);
    let mut due = documents(client, &unanswered_sql(since, now - WAITS[0])).await?;
    due.retain(|alert| is_due(&state["named"], alert, now));
    // What lasted on a deleted resource is over. The deed of somebody is not.
    let lasts = |alert: &Value| LASTING_KINDS.contains(&alert["category"].as_str().unwrap_or_default());
    let hosts: Vec<String> = due.iter().filter(|alert| lasts(alert)).map(host).filter(|path| !path.is_empty()).collect();
    let gone = deleted(client, &hosts).await?;
    due.retain(|alert| !lasts(alert) || !gone.contains(&host(alert)));
    if due.is_empty() {
        return Ok(());
    }
    // Without a channel nothing is counted as said.
    if enqueue_notice(client, &format!("reminder-{now}"), &message(&due, now, lang, turn)).await?.is_empty() {
        return Ok(());
    }
    let mut named: Map<String, Value> = state["named"].as_object().cloned().unwrap_or_default();
    named.retain(|_, entry| entry["at"].as_i64().is_some_and(|at| at > now - 2 * LOOK_BACK));
    for alert in &due {
        let times = times_named(&state["named"], alert) + 1;
        named.insert(id_of(alert).to_string(), json!({ "news": alert["news"], "times": times, "at": now }));
    }
    let change = json!({ "last_sent": now, "named": named });
    let write = format!(
        "UPDATE state_kv SET value = value || {}::jsonb, updated_at = now() WHERE key = '{STATE_KEY}' RETURNING '1'",
        pg_quote_literal(&change.to_string())
    );
    texts(client, &write).await.map(|_| ())
}

/// Critical alerts that became news in this period and that nobody has answered. `news` is that time.
fn unanswered_sql(since: i64, until: i64) -> String {
    format!(
        "SELECT (value || jsonb_build_object('news', news))::text FROM ( \
           SELECT key, value, COALESCE((value->>'told_at')::bigint, \
             CASE WHEN value->>'first_detected_at' ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d(\\.\\d+)?Z$' \
               THEN floor(extract(epoch FROM (value->>'first_detected_at')::timestamptz))::bigint END) AS news \
           FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
             AND value->>'severity' = 'critical' AND COALESCE(value->>'state', 'open') = 'open' \
             AND COALESCE(value->>'acknowledged_by', value->>'disposition') IS NULL \
             AND COALESCE(value->>'notification', '') NOT IN ('muted', 'together') \
             AND COALESCE(value->>'synthetic', 'false') <> 'true') open \
         WHERE news BETWEEN {since} AND {until} ORDER BY news, key"
    )
}

fn id_of(alert: &Value) -> &str {
    alert["alert_id"].as_str().unwrap_or_default()
}

/// An alert that ended and came back is a new one.
fn times_named(named: &Value, alert: &Value) -> usize {
    let entry = &named[id_of(alert)];
    if entry["news"] == alert["news"] { entry["times"].as_u64().unwrap_or(0) as usize } else { 0 }
}

fn is_due(named: &Value, alert: &Value, now: i64) -> bool {
    let times = times_named(named, alert);
    let last = if times == 0 { &alert["news"] } else { &named[id_of(alert)]["at"] };
    !id_of(alert).is_empty() && WAITS.get(times).zip(last.as_i64()).is_some_and(|(wait, last)| last + wait <= now)
}

fn title_of(alert: &Value, lang: MailLang) -> String {
    ChatAlert::of_alert(&AlertMail::from_record(alert, lang, ""), None, Reach::Unknown).title().to_string()
}

fn message(due: &[Value], now: i64, lang: MailLang, turn: Option<&Turn>) -> OperationalAlertEvent {
    let hours = due.iter().filter_map(|alert| alert["news"].as_i64()).min().map_or(1, |first| ((now - first) / HOUR).max(1));
    let single = if let [one] = due { Some(one) } else { None };
    let (title, what) = if let Some(one) = single {
        let (title, place) = (title_of(one, lang), named(one, lang));
        (match lang {
            MailLang::Ko => format!("아직 확인하지 않은 심각 알림: {title}"),
            MailLang::En => format!("A critical alert waits for an answer: {title}"),
        }, match lang {
            _ if place.is_empty() => String::new(),
            MailLang::Ko => format!("대상: {place}. "),
            MailLang::En => format!("Resource: {place}. "),
        })
    } else {
        let mut kinds: Vec<(String, usize)> = Vec::new();
        for title in due.iter().map(|alert| title_of(alert, lang)) {
            match kinds.iter_mut().find(|(known, _)| *known == title) {
                Some((_, count)) => *count += 1,
                None => kinds.push((title, 1)),
            }
        }
        kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let more = kinds.len().saturating_sub(NAMED);
        let list: Vec<String> = kinds.iter().take(NAMED).map(|(title, count)| match lang {
            _ if *count == 1 => title.clone(),
            MailLang::Ko => format!("{title} ({count}건)"),
            MailLang::En => format!("{title} ({count})"),
        }).collect();
        let list = list.join(", ");
        (match lang {
            MailLang::Ko => format!("아직 확인하지 않은 심각 알림 {}건", due.len()),
            MailLang::En => format!("{} critical alerts wait for an answer", due.len()),
        }, match lang {
            _ if more == 0 => format!("{list}. "),
            MailLang::Ko => format!("{list} 외 {more}종류. "),
            MailLang::En => format!("{list} and {more} other kinds. "),
        })
    };
    let summary = match (lang, single.is_some()) {
        (MailLang::Ko, true) => format!("{what}{hours}시간 전에 알렸지만 아직 답이 없습니다. 같은 알림은 두 번까지만 다시 알립니다."),
        (MailLang::Ko, false) => format!("{what}가장 오래된 것은 {hours}시간 전에 알렸습니다. 같은 알림은 두 번까지만 다시 알립니다."),
        (MailLang::En, true) => format!("{what}It was sent {hours} h ago and nobody has answered. FDAI names an alert again at most twice."),
        (MailLang::En, false) => format!("{what}The oldest was sent {hours} h ago. FDAI names an alert again at most twice."),
    };
    let summary = match turn.map(|turn| turn.person.name.trim()) {
        None => summary,
        Some(name) => match lang {
            MailLang::Ko => format!("지금 당번: {name}. {summary}"),
            MailLang::En => format!("On call now: {name}. {summary}"),
        },
    };
    let text = |key: &str| single.and_then(|one| one[key].as_str()).unwrap_or_default().to_string();
    OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: KIND.into(),
        severity: AlertSeverity::Critical,
        subscription_id: text("subscription"),
        resource_id: text("resource"),
        title,
        summary,
        recommended_guard: None,
        evidence_digest: single.map_or_else(|| "alerts".to_string(), |one| format!("{ONE}{}", id_of(one))),
        observed_at: format_utc_rfc3339_now(),
    }
}

#[cfg(test)]
#[path = "unanswered_alerts_tests.rs"]
mod tests;
