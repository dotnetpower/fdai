// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Says when the exceptions of incidents start and end.
//!
//! A person can record exceptions for many incidents at once, so all that start or end in one pass share one
//! message. At the end the message also counts the problems that are still there.

use super::alert_mutes::{clock, deleted, documents, host, named, note, tell, texts, who_muted};
use super::AlertSeverity;
use fdai_adapter_cloud::alert_mail::MailLang;
use fdai_domain_core::alert_mute::{AlertMute, LASTING_KINDS};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};

/// Problems named in one message.
const NAMED: usize = 5;

/// `vm-example (rg-example), kv-example (rg-example) 외 3건`
fn names(problems: &[Value], lang: MailLang) -> String {
    let mut names: Vec<String> = Vec::new();
    for one in problems {
        let name = named(one, lang);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let more = names.len().saturating_sub(NAMED);
    names.truncate(NAMED);
    let names = names.join(", ");
    match lang {
        _ if more == 0 => names,
        MailLang::Ko => format!("{names} 외 {more}곳"),
        MailLang::En => format!("{names} and {more} more"),
    }
}

fn problems_of(mute: &AlertMute) -> impl Iterator<Item = Value> + '_ {
    mute.problems.iter().map(|problem| json!({ "resource": problem.path, "vector": problem.title }))
}

/// One message about all exceptions that began.
pub(super) async fn start(client: &mut PgWireClient, all: &[(AlertMute, Value)], now: i64, lang: MailLang) -> Result<(), &'static str> {
    let mut told: Vec<&(AlertMute, Value)> = Vec::new();
    for one in all {
        if note(client, &one.0, "told_at", &json!({ "told_at": now })).await? {
            told.push(one);
        }
    }
    let Some((first, stored)) = told.first() else { return Ok(()) };
    let problems: Vec<Value> = told.iter().flat_map(|(mute, _)| problems_of(mute)).collect();
    let (n, names) = (problems.len(), names(&problems, lang));
    let is_same = told.iter().all(|(_, other)| other["muted_by"] == stored["muted_by"]);
    let by = match lang {
        _ if is_same => who_muted(stored, lang),
        MailLang::Ko => "여러 사람",
        MailLang::En => "several people",
    };
    let until = clock(told.iter().map(|(mute, _)| mute.until).min().unwrap_or(first.until), lang);
    let is_one_end = told.iter().all(|(mute, _)| (mute.until - first.until).abs() < 60);
    let (title, text) = match lang {
        MailLang::Ko => (
            "사고 예외로 알림을 껐습니다",
            format!(
                "예외로 기록한 문제 {n}건의 알림을 {until}{}까지 보내지 않습니다. 더 심각해지거나 다른 문제가 생기면 알립니다. 대상: {names}. 기록한 사람: {by}.",
                if is_one_end { "" } else { " 또는 그 뒤" }
            ),
        ),
        MailLang::En => (
            "Alerts are muted by an exception",
            format!(
                "Alerts about problems recorded as an exception ({n}) are not sent until {until}{}. A worse or another problem is still told. Resources: {names}. Recorded by: {by}.",
                if is_one_end { "" } else { " or later" }
            ),
        ),
    };
    tell(client, first, "alert_mute_started", AlertSeverity::Low, title.to_string(), text).await
}

/// The open alerts of the problem: those that were kept back, and the one from before the exception.
fn left_sql(mute: &AlertMute) -> String {
    let list = |items: Vec<String>| items.join(", ");
    let keys = list(mute.problems.iter().map(|one| pg_quote_literal(&format!("runtime:operational-alert:{}", one.alert_id))).collect());
    let kinds = list(LASTING_KINDS.iter().map(|kind| format!("'{kind}'")).collect());
    format!(
        "SELECT value::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND ((value->>'mute_id' = {} AND value->>'notification' = 'muted') OR key IN ({keys})) \
           AND COALESCE(value->>'state', 'open') = 'open' AND value->>'category' IN ({kinds}) ORDER BY key",
        pg_quote_literal(&mute.id)
    )
}

/// One message about all exceptions that ended, with what is still there.
pub(super) async fn close(client: &mut PgWireClient, all: &[(AlertMute, Value)], now: i64, lang: MailLang) -> Result<(), &'static str> {
    let mut over: Vec<&AlertMute> = Vec::new();
    let (mut recorded, mut left) = (0, Vec::new());
    for (mute, stored) in all {
        let id = pg_quote_literal(&mute.id);
        let count = format!("SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'mute_id' = {id}");
        let kept: i64 = texts(client, &count).await?.first().and_then(|count| count.parse().ok()).unwrap_or(0);
        let mut open = documents(client, &left_sql(mute)).await?;
        let hosts: Vec<String> = open.iter().map(host).filter(|path| !path.is_empty()).collect();
        let gone = deleted(client, &hosts).await?;
        open.retain(|alert| !gone.contains(&host(alert)));
        // One problem counts once, however often it was seen.
        open.dedup_by(|a, b| a["resource"] == b["resource"] && a["vector"] == b["vector"]);
        if !note(client, mute, "closed_at", &json!({ "closed_at": now, "recorded": kept, "left": open.len() })).await? {
            continue;
        }
        // Taken back before anybody heard of it, and nothing was kept from anybody.
        if stored["told_at"].is_null() && kept == 0 {
            continue;
        }
        over.push(mute);
        recorded += kept;
        left.append(&mut open);
    }
    let Some(first) = over.first() else { return Ok(()) };
    let keys: Vec<String> = left
        .iter()
        .filter_map(|alert| alert["alert_id"].as_str())
        .map(|id| pg_quote_literal(&format!("runtime:operational-alert:{id}")))
        .collect();
    if !keys.is_empty() {
        let again = format!(
            "UPDATE state_kv SET value = value || jsonb_build_object('notification', 'told_after_mute', 'news_key', {now}::bigint), \
             updated_at = now() WHERE key IN ({})",
            keys.join(", ")
        );
        texts(client, &again).await?;
    }
    let problems: Vec<Value> = over.iter().flat_map(|mute| problems_of(mute)).collect();
    let (n, open) = (problems.len(), left.len());
    let shown = names(if open > 0 { &left } else { &problems }, lang);
    let (title, text) = match (lang, open) {
        (MailLang::Ko, 0) => (
            "사고 예외가 끝나 알림을 다시 보냅니다".to_string(),
            format!("예외였던 문제 {n}건의 알림을 지금부터 다시 보냅니다. 그동안 {recorded}건을 기록했습니다. 대상: {shown}."),
        ),
        (MailLang::Ko, _) => (
            format!("예외가 끝난 문제 {open}건이 아직 남아 있습니다"),
            format!("예외였던 문제 {n}건의 알림을 지금부터 다시 보냅니다. 그 가운데 아직 해결되지 않은 대상: {shown}."),
        ),
        (MailLang::En, 0) => (
            "The exception is over and alerts are sent again".to_string(),
            format!("Problems that were an exception: {n}. Their alerts are sent again from now on. Recorded in the meantime: {recorded}. Resources: {shown}."),
        ),
        (MailLang::En, _) => (
            format!("Problems whose exception is over and that are still open: {open}"),
            format!("Problems that were an exception: {n}. Their alerts are sent again from now on. Not solved yet: {shown}."),
        ),
    };
    let (kind, severity) = if open > 0 { ("alert_mute_left", AlertSeverity::High) } else { ("alert_mute_ended", AlertSeverity::Low) };
    tell(client, first, kind, severity, title, text).await
}
