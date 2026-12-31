// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Collects the alerts of the digest severities and mails them together once per period.
//!
//! Once a day the digest also lists the problems that were told before and are still there.
//!
//! One row in `state_kv` holds when the last digest left and which alerts it named, so a restart or a
//! second Core neither repeats a digest nor skips one.

use super::{
    build_alert_delivery_receipt_sql, build_channel_breaker_upsert_sql, console_base,
    current_unix_secs, graph_mail, is_channel_circuit_open, ledger, record_channel_outcome,
    send_timeout, standing_alerts, send_to_target, MailSettings, WebhookDispatchOutcome,
};
use fdai_adapter_cloud::alert_mail::{
    render_digest_mail, AlertMail, DigestMail, MailTiming, RenderedMail, SEVERITIES,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

pub(super) const STATE_KEY: &str = "runtime:alert-mail-digest:v1";
/// Also the wait before a digest that never left is tried again.
const LEASE_SECS: u64 = 600;
const REPEAT_SECS: u64 = 86_400;
const MAX_ALERTS: usize = 1000;
const TICK: Duration = Duration::from_secs(60);

/// Takes the digest of this period, or nothing when it is not due or another Core has it. The daily list does
/// not wait for the end of a period, and without a period only the list is due.
fn claim_sql(now: u64, period: Option<u64>, slot: Option<i64>) -> String {
    let is_over = period.map_or_else(
        || "false".to_string(),
        |period| format!("COALESCE((state_kv.value->>'last_sent')::bigint, 0) + {period} <= {now}"),
    );
    let lists = standing_alerts::due_sql(slot);
    let lease = now + LEASE_SECS;
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{STATE_KEY}', \
           jsonb_build_object('last_sent', 0, 'lease_until', {lease}, 'reported', '{{}}'::jsonb), now()) \
         ON CONFLICT (key) DO UPDATE SET updated_at = now(), \
           value = state_kv.value || jsonb_build_object('lease_until', {lease}) \
         WHERE COALESCE((state_kv.value->>'lease_until')::bigint, 0) <= {now} \
           AND ({is_over} OR {lists}) \
         RETURNING value::text"
    )
}

fn finish_sql(lease: u64, change: &Value) -> String {
    let change = pg_quote_literal(&change.to_string());
    format!(
        "UPDATE state_kv SET value = value || {change}::jsonb, updated_at = now() \
         WHERE key = '{STATE_KEY}' AND (value->>'lease_until')::bigint = {lease}"
    )
}

fn alert_key(record: &Value) -> String {
    let text = |key: &str| record[key].as_str().unwrap_or_default();
    // A changed severity is news, and so are new changes in an alert that stands for many of them.
    let news = record["news_key"].as_i64().map(|key| format!("|{key}")).unwrap_or_default();
    format!("{}|{}{news}", text("alert_id"), text("severity"))
}

/// Alerts that were named, each with the last digest that found it, without those not found for two days.
fn recently_reported(state: &Value, now: u64) -> BTreeMap<String, u64> {
    let saved = state["reported"].as_object().into_iter().flatten();
    saved
        .filter_map(|(key, at)| Some((key.clone(), at.as_u64()?)))
        .filter(|(_, at)| at + 2 * REPEAT_SECS > now)
        .collect()
}

/// Whether no digest named this alert, or it came back since the last one that found it.
fn is_news(reported: &BTreeMap<String, u64>, record: &Value) -> bool {
    reported.get(&alert_key(record)).is_none_or(|at| record["told_at"].as_u64().is_some_and(|told| told > *at))
}

/// Where the period starts. A Core that was off looks back at most two periods.
fn window_start(state: &Value, now: u64, period: u64) -> u64 {
    let last = state["last_sent"].as_u64().unwrap_or_default();
    last.max(now.saturating_sub(2 * period))
}

async fn run<F, Fut>(
    pg: &mut PgWireClient,
    settings: &MailSettings,
    now: u64,
    send: F,
) -> Result<(), &'static str>
where
    F: FnOnce(String, Value) -> Fut,
    Fut: Future<Output = WebhookDispatchOutcome>,
{
    // Without a way to send, alerts keep waiting instead of using up the period.
    let told_at_all: Vec<&str> =
        SEVERITIES.into_iter().filter(|severity| settings.levels.timing(severity) != MailTiming::Off).collect();
    if told_at_all.is_empty()
        || graph_mail::email_target("", "", &RenderedMail::default(), "", settings)
            .ok()
            .flatten()
            .is_none()
        || ledger().lock().is_ok_and(|mut guard| is_channel_circuit_open(&mut guard, "email", now))
    {
        return Ok(());
    }
    let collects = !settings.levels.digest_severities().is_empty();
    // When every alert leaves at once, only the daily list is left for the digest.
    let period = if collects { settings.levels.digest_hours * 3600 } else { 3600 };
    let slot = settings.daily_summary.slot(now as i64);
    standing_alerts::prepare(pg, settings.daily_summary, now as i64).await?;
    let claim = pg
        .simple_query(&claim_sql(now, collects.then_some(period), slot))
        .await
        .map_err(|_| "alert_digest_claim_failed")?;
    let Some(state) = claim.rows.first().and_then(|row| row.first()?.as_deref()) else {
        return Ok(());
    };
    let state: Value = serde_json::from_str(state).unwrap_or_default();
    let lease = now + LEASE_SECS;
    let since = if collects { window_start(&state, now, period) } else { now.saturating_sub(period) };
    let rows = match settings.levels.digest_sql(since as i64, MAX_ALERTS) {
        Some(sql) => pg.simple_query(&sql).await.map_err(|_| "alert_digest_read_failed")?.rows,
        None => Vec::new(),
    };
    let lists_standing = standing_alerts::is_due(&state, slot);
    let standing = if lists_standing {
        standing_alerts::load(pg, &told_at_all, since as i64, now as i64, settings.lang, MAX_ALERTS).await?
    } else {
        Vec::new()
    };
    let more = rows.len() >= MAX_ALERTS;
    let mut reported = recently_reported(&state, now);
    let found: Vec<Value> = rows.iter().filter_map(|row| serde_json::from_str(row.first()?.as_deref()?).ok()).collect();
    let found_keys: Vec<String> = found.iter().map(alert_key).collect();
    let records: Vec<Value> = found
        .into_iter()
        .filter(|record| is_news(&reported, record))
        .filter(|record| !standing.iter().any(|known| known["alert_id"] == record["alert_id"]))
        .collect();
    reported.extend(found_keys.into_iter().map(|key| (key, now)));
    let mut done = json!({ "last_sent": now, "lease_until": 0, "reported": reported });
    if lists_standing {
        done["standing_at"] = json!(now);
    }
    if records.is_empty() && standing.is_empty() {
        pg.simple_query(&finish_sql(lease, &done))
            .await
            .map_err(|_| "alert_digest_result_write_failed")?;
        return Ok(());
    }

    let console_url = console_base(settings)
        .map(|base| format!("{base}/operations/live"))
        .unwrap_or_default();
    let mails = |records| -> Vec<AlertMail<'_>> {
        <[Value]>::iter(records).map(|record| AlertMail::from_record(record, settings.lang, "")).collect()
    };
    let (alerts, still_there) = (mails(&records), mails(&standing));
    let mail = render_digest_mail(&DigestMail {
        lang: settings.lang,
        alerts: &alerts,
        standing: &still_there,
        more,
        since: since as i64,
        until: now as i64,
        console_url: &console_url,
    });
    let digest_id = format!("digest-{now}");
    let highest = SEVERITIES
        .into_iter()
        .find(|severity| records.iter().chain(&standing).any(|record| record["severity"] == *severity))
        .unwrap_or_default();
    let Some(target) = graph_mail::email_target(&digest_id, highest, &mail, &console_url, settings)?
    else {
        return Ok(());
    };
    let sent = tokio::time::timeout(send_timeout(&target.2), send(target.2, target.3)).await;
    let Ok(outcome) = sent else {
        // It may have arrived, so it is not sent again.
        pg.simple_query(&finish_sql(lease, &done))
            .await
            .map_err(|_| "alert_digest_result_write_failed")?;
        return Err("alert_digest_unconfirmed");
    };
    let now_iso = format_utc_rfc3339_now();
    let mut sql = String::new();
    // A mail that surely did not arrive waits for the lease and is then collected again.
    let refused = outcome.not_sent
        || outcome.permanent_client_error
        || outcome.http_status.is_some_and(|status| (400..500).contains(&status));
    if outcome.ok || !refused {
        sql.push_str(&finish_sql(lease, &done));
        sql.push_str("; ");
    }
    sql.push_str(&build_alert_delivery_receipt_sql(
        &format!("email-{digest_id}"),
        &digest_id,
        "email",
        if outcome.ok { "accepted" } else { "failed" },
        &outcome,
        "alert-digest",
        &now_iso,
    ));
    if let Ok(mut guard) = ledger().lock() {
        let (mode, reason) = record_channel_outcome(&mut guard, "email", &outcome, now, &now_iso);
        sql.push_str(&build_channel_breaker_upsert_sql("email", &mode, &reason, &now_iso));
    }
    pg.simple_query(&sql).await.map_err(|_| "alert_digest_result_write_failed")?;
    eprintln!(
        "[operational-alert-dispatcher] channel=email digest={digest_id} alerts={} ok={} code={}",
        records.len(),
        outcome.ok,
        outcome.error_code.as_deref().unwrap_or("")
    );
    Ok(())
}

pub(super) async fn run_worker(cfg: PgConnectionConfig) {
    let mut ticks = tokio::time::interval(TICK);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let Ok(mut pg) = PgWireClient::checkout_pooled(&cfg).await else {
            eprintln!("alert_digest_database_unavailable");
            continue;
        };
        if let Err(code) = super::change_alerts::tick(&mut pg).await {
            eprintln!("{code}");
        }
        if let Err(code) = super::alert_mutes::tick(&mut pg).await {
            eprintln!("{code}");
        }
        if let Err(code) = standing_alerts::tick(&mut pg).await {
            eprintln!("standing_alerts: {code}");
        }
        if let Err(code) = super::unanswered_alerts::tick(&mut pg).await {
            eprintln!("unanswered_alerts: {code}");
        }
        let settings = graph_mail::load_mail_settings().await;
        let send = |url: String, payload: Value| async move { send_to_target(&url, &payload).await };
        match run(&mut pg, &settings, current_unix_secs(), send).await {
            Ok(()) => PgWireClient::checkin_pooled(&cfg, pg).await,
            Err(code) => eprintln!("{code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_alert_is_named_once_and_again_when_its_severity_changes_or_it_comes_back() {
        let now = 1_000_000;
        let state = json!({ "reported": { "a|high": now - 100, "b|high": now - 2 * REPEAT_SECS } });
        let reported = recently_reported(&state, now);
        assert!(reported.contains_key("a|high") && !reported.contains_key("b|high"));
        let news = |severity: &str, told: u64| is_news(&reported, &json!({ "alert_id": "a", "severity": severity, "told_at": told }));
        assert!(!news("high", now - 200) && news("high", now - 50) && news("medium", now - 200));
        assert!(recently_reported(&Value::Null, now).is_empty());
    }

    #[test]
    fn a_period_starts_at_the_last_digest_but_not_long_ago() {
        let start = |last: u64| window_start(&json!({ "last_sent": last }), 100_000, 3600);
        assert_eq!(start(99_000), 99_000);
        assert_eq!(start(10), 100_000 - 7200);
        assert_eq!(window_start(&Value::Null, 100, 3600), 0);
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod pg_tests {
    use super::super::{instant_mail, AlertSeverity, OperationalAlertEvent};
    use super::*;
    use fdai_adapter_cloud::alert_mail::{DailySummary, MailLang, MailLevels, RECENT_COUNTS_SQL};
    use std::sync::{Arc, Mutex};

    const HOUR: u64 = 3600;

    fn outcome(ok: bool, not_sent: bool) -> WebhookDispatchOutcome {
        WebhookDispatchOutcome {
            ok,
            http_status: ok.then_some(202),
            error_code: None,
            error_detail: None,
            latency_ms: 1,
            permanent_client_error: false,
            not_sent,
        }
    }

    fn event() -> OperationalAlertEvent {
        OperationalAlertEvent {
            source: "fixture".into(),
            alert_kind: "fixture_kind".into(),
            severity: AlertSeverity::Low,
            subscription_id: "scope".into(),
            resource_id: "resource".into(),
            title: "Finding".into(),
            summary: "Observation".into(),
            recommended_guard: None,
            evidence_digest: "digest".into(),
            observed_at: "2026-12-25T00:00:00Z".into(),
        }
    }

    async fn alert(pg: &mut PgWireClient, id: &str, severity: &str, state: &str, at: u64) {
        let record = json!({
            "alert_id": id, "severity": severity, "state": state, "vector": format!("Finding {id}"),
            "resource": format!("resource-{id}"), "detected_at": "2026-12-25T00:00:00Z",
        });
        let sql = format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ('runtime:operational-alert:{id}', {}::jsonb, to_timestamp({at})) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at",
            pg_quote_literal(&record.to_string())
        );
        assert!(pg.simple_query(&sql).await.is_ok(), "alert {id}");
    }

    /// Runs the digest of `now` and returns the subject and body of what it sent.
    async fn digest(
        pg: &mut PgWireClient,
        settings: &MailSettings,
        now: u64,
        answer: WebhookDispatchOutcome,
    ) -> Option<String> {
        let sent = Arc::new(Mutex::new(None));
        let seen = sent.clone();
        let result = run(pg, settings, now, |_, payload| async move {
            if let Ok(mut guard) = seen.lock() {
                *guard = Some(format!("{}\n{}", payload["subject"], payload["body_text"]));
            }
            answer
        })
        .await;
        assert_eq!(result, Ok(()));
        let sent = sent.lock().ok()?.take();
        sent
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_digest_names_each_open_alert_once_and_a_failed_one_is_sent_again() {
        let dsn = std::env::var("FDAI_VALIDATION_DATABASE_URL").unwrap_or_default();
        let Ok(cfg) = PgConnectionConfig::from_dsn(&dsn) else { panic!("invalid DSN") };
        let (Ok(mut pg), Ok(mut other)) =
            (PgWireClient::connect(&cfg).await, PgWireClient::connect(&cfg).await)
        else {
            panic!("no PostgreSQL")
        };
        // A schema of its own keeps the real settings and alerts out of reach.
        let schema = format!("alert_digest_{}", std::process::id());
        for (at, client) in [&mut pg, &mut other].into_iter().enumerate() {
            let create = if at == 0 { format!("CREATE SCHEMA {schema}; ") } else { String::new() };
            let table = if at == 0 {
                "; CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL); \
                 CREATE TABLE ontology_resource (id text, object_type text, properties jsonb)"
            } else {
                ""
            };
            let sql = format!("{create}SET search_path TO {schema}{table}");
            assert!(client.simple_query(&sql).await.is_ok());
        }
        std::env::set_var("FDAI_EMAIL_WEBHOOK_URL", "https://relay.example.com/mail");
        let mut settings = MailSettings::default();
        settings.lang = MailLang::En;
        settings.daily_summary = DailySummary::from_settings(&json!({ "daily_summary_hour": "off" }));
        settings.levels = MailLevels::from_settings(&json!({ "email_levels": { "medium": "digest" } }));
        let mut leaves_at_once = Vec::new();
        for severity in [AlertSeverity::Low, AlertSeverity::Medium, AlertSeverity::High, AlertSeverity::Critical] {
            let event = OperationalAlertEvent { severity, ..event() };
            if let Ok(Some(target)) = instant_mail("id", &event, "", &settings) {
                leaves_at_once.push(target.3["severity"].clone());
            }
        }
        assert_eq!(leaves_at_once, [json!("critical")]);

        let now = current_unix_secs();
        alert(&mut pg, "a", "high", "open", now - 60).await;
        alert(&mut pg, "b", "medium", "open", now - 60).await;
        alert(&mut pg, "now", "critical", "open", now - 60).await;
        alert(&mut pg, "off", "low", "open", now - 60).await;
        alert(&mut pg, "done", "high", "resolved", now - 60).await;
        alert(&mut pg, "old", "high", "open", now - 3 * HOUR).await;

        let counts = pg.simple_query(RECENT_COUNTS_SQL).await.map(|r| r.rows).unwrap_or_default();
        assert!(counts.contains(&vec![Some("high".into()), Some("3".into())]), "{counts:?}");

        // Nothing left the first time, so the same alerts wait for the lease and then leave.
        let first = digest(&mut pg, &settings, now, outcome(false, true)).await.unwrap_or_default();
        assert!(first.contains("2 new alerts") && first.contains("High 1, Medium 1"), "{first}");
        for hidden in ["Finding now", "Finding off", "Finding done", "Finding old"] {
            assert!(!first.contains(hidden), "{hidden}");
        }
        assert_eq!(digest(&mut pg, &settings, now + 60, outcome(true, false)).await, None);
        let retry = now + LEASE_SECS + 1;
        // Two Cores at the same moment: one sends.
        let (one, two) = tokio::join!(
            digest(&mut pg, &settings, retry, outcome(true, false)),
            digest(&mut other, &settings, retry, outcome(true, false)),
        );
        assert_eq!(u8::from(one.is_some()) + u8::from(two.is_some()), 1);

        // Not due yet, then only what is new or changed its severity.
        let next = retry + HOUR;
        // The daily list is due between two and three hours later.
        let hour = (next / HOUR + 3) % 24;
        settings.daily_summary = DailySummary::from_settings(&json!({ "daily_summary_hour": hour.to_string() }));
        assert_eq!(digest(&mut pg, &settings, next - 5, outcome(true, false)).await, None);
        alert(&mut pg, "a", "high", "open", next - 10).await;
        alert(&mut pg, "b", "high", "open", next - 10).await;
        alert(&mut pg, "c", "medium", "open", next - 10).await;
        let second = digest(&mut pg, &settings, next, outcome(true, false)).await.unwrap_or_default();
        assert!(second.contains("Finding b") && second.contains("Finding c"), "{second}");
        assert!(!second.contains("Finding a"), "{second}");
        // Nothing new: no mail.
        assert_eq!(digest(&mut pg, &settings, next + HOUR, outcome(true, false)).await, None);

        // What was told and stays is listed once a day, also when it left at once.
        let day = next + REPEAT_SECS;
        let sql = format!(
            "UPDATE state_kv SET value = value || '{{\"category\": \"resource_health_unavailable\", \"told_at\": {now}}}', updated_at = to_timestamp({day}) \
             WHERE key IN ('runtime:operational-alert:now', 'runtime:operational-alert:a')"
        );
        assert!(pg.simple_query(&sql).await.is_ok());
        let third = digest(&mut pg, &settings, day, outcome(true, false)).await.unwrap_or_default();
        assert!(third.contains("2 problems are still there") && third.contains("Critical 1, High 1"), "{third}");
        assert_eq!(digest(&mut pg, &settings, day + HOUR, outcome(true, false)).await, None);
        settings.levels = MailLevels::from_settings(&json!({ "email_levels": { "high": "now" } }));
        assert_eq!(digest(&mut pg, &settings, day + 2 * HOUR, outcome(true, false)).await, None);
        assert!(digest(&mut pg, &settings, day + REPEAT_SECS + HOUR, outcome(true, false)).await.is_some());

        std::env::remove_var("FDAI_EMAIL_WEBHOOK_URL");
        assert!(pg.simple_query(&format!("DROP SCHEMA {schema} CASCADE")).await.is_ok());
    }
}
