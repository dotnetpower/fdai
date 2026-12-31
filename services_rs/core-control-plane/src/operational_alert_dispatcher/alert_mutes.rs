// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps back the messages that a person muted for a while, and says so when a mute starts and ends.
//!
//! The alert is stored before anything here runs, so a mute never hides a finding from the Console. When
//! the mutes cannot be read, or the record cannot be marked, the message is sent.

use super::alert_exceptions;
use super::finding_delivery::enqueue_notice;
use super::{current_unix_secs, graph_mail::recent_mail_settings, AlertSeverity, OperationalAlertEvent};
use fdai_adapter_cloud::alert_mail::MailLang;
use fdai_domain_core::alert_mute::{
    can_be_muted, group_name, group_path, is_always_told, kinds_of_change, neutral_path, recorded_account, Act, AlertMute,
    ALERT_MUTE_KEY_PREFIX, KEEP_ENDED_SECS, LASTING_KINDS, PRODUCTION_GROUPS_SQL,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::BTreeSet;

pub(super) const SOURCE: &str = "alert_mutes";
/// Resources named in the message about what is left.
const NAMED: usize = 5;

/// The rows of all mutes. Their IDs are hexadecimal, so this reads only their part of the key index, in
/// every sort order of a database.
fn mutes_where(condition: &str) -> String {
    let start = ALERT_MUTE_KEY_PREFIX;
    format!("FROM state_kv WHERE key >= '{start}0' AND key < '{start}g' AND key LIKE '{start}%' AND {condition}")
}

/// The mutes that are on now.
#[derive(Debug, Default)]
pub(crate) struct ActiveMutes {
    mutes: Vec<AlertMute>,
    production: BTreeSet<String>,
    now: i64,
}

impl ActiveMutes {
    /// Empty when anything cannot be read, so that everything is told.
    pub(crate) async fn load(client: &mut PgWireClient) -> Self {
        Self::load_at(client, current_unix_secs() as i64).await.unwrap_or_else(|code| {
            eprintln!("[alert-mutes] {code}: every message is sent");
            Self::default()
        })
    }

    async fn load_at(client: &mut PgWireClient, now: i64) -> Result<Self, &'static str> {
        let rows = documents(client, &format!("SELECT value::text {}", mutes_where("value->>'ended_at' IS NULL"))).await?;
        let mutes: Vec<AlertMute> = rows.iter().filter_map(AlertMute::read).filter(|mute| mute.is_on(now)).collect();
        if mutes.is_empty() {
            return Ok(Self::default());
        }
        let production = texts(client, PRODUCTION_GROUPS_SQL).await?.into_iter().collect();
        Ok(Self { mutes, production, now })
    }

    /// One mute that is on, for the tests of the live messages.
    #[cfg(test)]
    pub(crate) fn of(mute: AlertMute) -> Self {
        Self { now: mute.from, mutes: vec![mute], production: BTreeSet::new() }
    }

    fn covering(&self, kind: &str, severity: &str, account: &str, resource: &str, title: &str) -> Option<&AlertMute> {
        let path = neutral_path(resource);
        let is_production = group_path(&path).is_some_and(|group| self.production.contains(group));
        let act = Act { kind, severity, title, account, path: &path, is_production };
        self.mutes.iter().find(|mute| mute.covers(&act, self.now))
    }

    /// Whether a live message about a change by this account is muted together with the alert about it.
    pub(crate) fn covers_change(&self, operation_or_type: &str, account: &str, resource: &str, severity: &str) -> bool {
        !account.trim().is_empty()
            && kinds_of_change(operation_or_type)
                .iter()
                .any(|kind| self.covering(kind, severity, account.trim(), resource, "").is_some())
    }

    /// Whether the deletion of this resource may be missing from a message about many deletions.
    pub(crate) fn covers_mass_deletion(&self, account: &str, resource: &str) -> bool {
        !account.trim().is_empty()
            && !is_always_told(resource)
            && self.covering("fdai.mon.ex-12", "critical", account.trim(), resource, "").is_some()
    }
}

pub(super) async fn texts(client: &mut PgWireClient, sql: &str) -> Result<Vec<String>, &'static str> {
    let answer = client.simple_query(sql).await.map_err(|_| "alert_mutes_query_failed")?;
    Ok(answer.rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect())
}

pub(super) async fn documents(client: &mut PgWireClient, sql: &str) -> Result<Vec<Value>, &'static str> {
    Ok(texts(client, sql).await?.iter().filter_map(|raw| serde_json::from_str(raw).ok()).collect())
}

/// Whether the message of this stored alert stays away. The record then names the mute.
pub(super) async fn keeps_quiet(client: &mut PgWireClient, alert_id: &str, event: &OperationalAlertEvent) -> bool {
    if !can_be_muted(&event.alert_kind) {
        return false;
    }
    let active = ActiveMutes::load(client).await;
    let account = recorded_account(&event.summary);
    let Some(mute) = active.covering(&event.alert_kind, event.severity.as_str(), account, &event.resource_id, &event.title) else {
        return false;
    };
    let sql = format!(
        "UPDATE state_kv SET value = value || {}::jsonb WHERE key = {} RETURNING '1'",
        pg_quote_literal(&json!({ "notification": "muted", "mute_id": mute.id }).to_string()),
        pg_quote_literal(&format!("runtime:operational-alert:{alert_id}")),
    );
    texts(client, &sql).await.is_ok_and(|marked| !marked.is_empty())
}

/// Tells about mutes that started or ended, and forgets those that ended long ago.
pub(super) async fn tick(client: &mut PgWireClient) -> Result<(), &'static str> {
    tick_at(client, current_unix_secs() as i64, recent_mail_settings().await.lang).await
}

async fn tick_at(client: &mut PgWireClient, now: i64, lang: MailLang) -> Result<(), &'static str> {
    let open = format!("SELECT value::text {} ORDER BY key", mutes_where("value->>'closed_at' IS NULL"));
    let (mut starting, mut ending) = (Vec::new(), Vec::new());
    for stored in documents(client, &open).await? {
        let Some(mute) = AlertMute::read(&stored) else { continue };
        let is_over = mute.is_ended || now >= mute.until;
        if !is_over && !stored["told_at"].is_null() {
            continue;
        }
        if mute.is_exception() {
            if is_over { &mut ending } else { &mut starting }.push((mute, stored));
            continue;
        }
        texts(client, "BEGIN").await?;
        let done = if is_over { close(client, &mute, &stored, now, lang).await } else { start(client, &mute, &stored, now, lang).await };
        let end = if done.is_ok() { "COMMIT" } else { "ROLLBACK" };
        texts(client, end).await?;
        done?;
    }
    if !starting.is_empty() || !ending.is_empty() {
        texts(client, "BEGIN").await?;
        let mut done = alert_exceptions::start(client, &starting, now, lang).await;
        if done.is_ok() {
            done = alert_exceptions::close(client, &ending, now, lang).await;
        }
        texts(client, if done.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
        done?;
    }
    let old = format!("DELETE {}", mutes_where(&format!("(value->>'closed_at')::bigint < {}", now - KEEP_ENDED_SECS)));
    texts(client, &old).await.map(|_| ())
}

/// Notes `change` once, also when two Cores run. `false` when it was noted before.
pub(super) async fn note(client: &mut PgWireClient, mute: &AlertMute, once: &str, change: &Value) -> Result<bool, &'static str> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the field is a constant name of this program, and the values are quoted literals
    let sql = format!(
        "UPDATE state_kv SET value = value || {}::jsonb, updated_at = now() WHERE key = {} AND value->>'{once}' IS NULL RETURNING '1'",
        pg_quote_literal(&change.to_string()),
        pg_quote_literal(&format!("{ALERT_MUTE_KEY_PREFIX}{}", mute.id)),
    );
    Ok(!texts(client, &sql).await?.is_empty())
}

async fn start(client: &mut PgWireClient, mute: &AlertMute, stored: &Value, now: i64, lang: MailLang) -> Result<(), &'static str> {
    if !note(client, mute, "told_at", &json!({ "told_at": now })).await? {
        return Ok(());
    }
    let (whose, until) = (whose(mute, stored, lang), clock(mute.until, lang));
    let (kinds, by) = (mute.kinds.len(), who_muted(stored, lang));
    let place = place_text(mute, lang);
    let (title, text) = match lang {
        MailLang::Ko => ("알림 메시지를 잠시 껐습니다", format!("{whose} 알림 {kinds}종류를 {until}까지 보내지 않습니다. 범위: {place}. 끈 사람: {by}.")),
        MailLang::En => ("Alert messages are muted for a while", format!("{whose}: {kinds} kinds of alert are not sent until {until}. Where: {place}. Muted by: {by}.")),
    };
    tell(client, mute, "alert_mute_started", AlertSeverity::Low, title.to_string(), text).await
}

/// An open alert of a kind that goes on, whose resource Azure did not report as deleted.
fn left_sql(mute: &AlertMute) -> String {
    let kinds: Vec<String> = LASTING_KINDS.iter().map(|kind| format!("'{kind}'")).collect();
    format!(
        "SELECT value::text FROM state_kv alert WHERE key LIKE 'runtime:operational-alert:%' AND value->>'mute_id' = {} \
           AND value->>'notification' = 'muted' AND COALESCE(value->>'state', 'open') = 'open' AND value->>'category' IN ({}) \
         ORDER BY array_position(ARRAY['critical','high','medium','low'], value->>'severity') NULLS LAST, key",
        pg_quote_literal(&mute.id),
        kinds.join(", ")
    )
}

/// Neutral IDs of the resources in `paths` that were deleted and did not come back.
pub(super) async fn deleted(client: &mut PgWireClient, paths: &[String]) -> Result<BTreeSet<String>, &'static str> {
    if paths.is_empty() {
        return Ok(BTreeSet::new());
    }
    let list: Vec<String> = paths.iter().map(|path| pg_quote_literal(path)).collect();
    let list = list.join(", ");
    let sql = format!(
        "SELECT DISTINCT lower(COALESCE(NULLIF(properties->>'target_resource_id', ''), properties->>'target_ref')) AS gone \
         FROM ontology_resource WHERE object_type = 'Change' \
           AND 'arm.resourcechange.delete' IN (properties->>'type', properties->>'change_kind') \
           AND lower(COALESCE(NULLIF(properties->>'target_resource_id', ''), properties->>'target_ref')) IN ({list}) \
         EXCEPT SELECT lower(id) FROM ontology_resource WHERE object_type = 'Resource' AND lower(id) IN ({list})"
    );
    Ok(texts(client, &sql).await?.into_iter().collect())
}

/// The resource of this alert. What a resource holds, such as a rule, goes with the resource.
pub(super) fn host(alert: &Value) -> String {
    neutral_path(alert["resource"].as_str().unwrap_or_default()).splitn(8, '/').take(7).collect::<Vec<_>>().join("/")
}

async fn close(client: &mut PgWireClient, mute: &AlertMute, stored: &Value, now: i64, lang: MailLang) -> Result<(), &'static str> {
    let id = pg_quote_literal(&mute.id);
    let count = format!("SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'mute_id' = {id}");
    let recorded: i64 = texts(client, &count).await?.first().and_then(|count| count.parse().ok()).unwrap_or(0);
    let mut left = documents(client, &left_sql(mute)).await?;
    let hosts: Vec<String> = left.iter().map(host).filter(|path| !path.is_empty()).collect();
    let gone = deleted(client, &hosts).await?;
    left.retain(|alert| !gone.contains(&host(alert)));
    if !note(client, mute, "closed_at", &json!({ "closed_at": now, "recorded": recorded, "left": left.len() })).await? {
        return Ok(());
    }
    // Taken back before anybody heard of it, and nothing was kept from anybody.
    if stored["told_at"].is_null() && recorded == 0 {
        return Ok(());
    }
    let whose = whose(mute, stored, lang);
    let (title, text) = match lang {
        MailLang::Ko => ("꺼 둔 알림이 다시 켜졌습니다", format!("{whose} 알림을 지금부터 다시 보냅니다. 꺼 둔 동안 {recorded}건을 기록했습니다.")),
        MailLang::En => ("Muted alerts are on again", format!("{whose}: alerts are sent again from now on. {recorded} were recorded while they were muted.")),
    };
    tell(client, mute, "alert_mute_ended", AlertSeverity::Low, title.to_string(), text).await?;
    if left.is_empty() {
        return Ok(());
    }
    // From now on these are ordinary open alerts again, also for the collected mail.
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
    let names: Vec<String> = left.iter().take(NAMED).map(|alert| named(alert, lang)).collect();
    let (n, names) = (left.len(), names.join(", "));
    let more = n.saturating_sub(NAMED);
    let (title, text) = match lang {
        MailLang::Ko => {
            let more = if more > 0 { format!(" 외 {more}건") } else { String::new() };
            (format!("꺼 둔 동안 생긴 문제 {n}건이 아직 남아 있습니다"), format!("{whose} 알림을 꺼 둔 동안 생겼고 아직 처리하지 않았습니다. 대상: {names}{more}."))
        }
        MailLang::En => {
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            (format!("Problems from the muted time that are still open: {n}"), format!("{whose}: found while the alerts were muted, and nobody has handled them. Resources: {names}{more}."))
        }
    };
    let worst = left.iter().any(|alert| alert["severity"] == "critical");
    tell(client, mute, "alert_mute_left", if worst { AlertSeverity::Critical } else { AlertSeverity::High }, title, text).await
}

/// `vm-example (rg-example)`
pub(super) fn named(alert: &Value, lang: MailLang) -> String {
    let path = neutral_path(alert["resource"].as_str().unwrap_or_default());
    let name = path.rsplit('/').next().unwrap_or_default();
    match group_name(&path) {
        Some(group) if group != name => format!("{name} ({group})"),
        _ if name.is_empty() => alert["vector"].as_str().unwrap_or_default().to_string(),
        // The path of a whole subscription holds only the code of that subscription.
        _ if name == path && path.starts_with("scope-") => String::from(match lang {
            MailLang::Ko => "구독 전체",
            MailLang::En => "whole subscription",
        }),
        _ => name.to_string(),
    }
}

/// The name of the person. A bare account ID tells the reader nothing, so it is said to be unknown.
pub(super) fn who_muted(stored: &Value, lang: MailLang) -> &str {
    let text = |field: &str| stored[field].as_str().map(str::trim).filter(|text| !text.is_empty());
    let account = text("muted_by").map(|by| by.trim_start_matches("local-azure-cli:"));
    let is_id = |by: &&str| by.len() == 36 && by.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    text("muted_by_name").or(account.filter(|by| !is_id(by))).unwrap_or(match lang {
        MailLang::Ko => "이름 확인 안 된 계정",
        MailLang::En => "an account without a known name",
    })
}

fn whose(mute: &AlertMute, stored: &Value, lang: MailLang) -> String {
    let label = stored["account_label"].as_str().filter(|label| !label.is_empty()).unwrap_or(&mute.account);
    match (mute.account.is_empty(), lang) {
        (true, MailLang::Ko) => "시스템이 찾은 문제의".into(),
        (true, MailLang::En) => "Problems found by the system".into(),
        (false, MailLang::Ko) => format!("{label} 계정이 한 일의"),
        (false, MailLang::En) => format!("Work of {label}"),
    }
}

fn place_text(mute: &AlertMute, lang: MailLang) -> String {
    let start = &mute.name_start;
    match (mute.places.as_slice(), lang) {
        _ if !start.is_empty() => match lang {
            MailLang::Ko => format!("이름이 {start}로 시작하는 리소스 그룹"),
            MailLang::En => format!("resource groups whose name starts with {start}"),
        },
        ([one], _) => one.rsplit('/').next().unwrap_or_default().to_string(),
        (many, MailLang::Ko) => format!("리소스 그룹과 리소스 {}곳", many.len()),
        (many, MailLang::En) => format!("{} resource groups and resources", many.len()),
    }
}

/// The time as the mails of FDAI write it.
pub(super) fn clock(at: i64, lang: MailLang) -> String {
    fdai_adapter_cloud::alert_mail::epoch_text(at, lang)
}

pub(super) async fn tell(
    client: &mut PgWireClient,
    mute: &AlertMute,
    kind: &str,
    severity: AlertSeverity,
    title: String,
    summary: String,
) -> Result<(), &'static str> {
    let event = OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: kind.into(),
        severity,
        subscription_id: String::new(),
        resource_id: String::new(),
        title,
        summary,
        recommended_guard: None,
        evidence_digest: format!("{}:{kind}", mute.id),
        observed_at: format_utc_rfc3339_now(),
    };
    let step = kind.rsplit('_').next().unwrap_or_default();
    enqueue_notice(client, &format!("mute-{}-{step}", mute.id), &event).await.map(|_| ())
}

#[cfg(test)]
#[path = "alert_mutes_tests.rs"]
mod tests;
