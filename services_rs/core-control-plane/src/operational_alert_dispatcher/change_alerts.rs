// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells people about resources that changed without an approved change request.
//!
//! The inventory observer only records the findings. This worker turns them into messages the way
//! somebody chose on the change calendar: together once per period, one by one, or not at all. Many
//! changes at once, as after the first registered request, always leave in one message.

use super::{
    alert_dedup_key, build_operational_alert_persist_sql, dispatch_alert, ledger, sha256_hex,
    AlertPart, AlertSeverity, OperationalAlertEvent,
};
use fdai_domain_core::change_alerts::{
    ChangeAlertMode, CHANGE_ALERT_SETTINGS_KEY, CHANGE_ALERT_STATE_KEY,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};

const SOURCE: &str = "azure_inventory_observer";
const KIND: &str = "unauthorized_change";
/// More new changes than this leave in one message, also when each should come at once.
const MAX_SINGLE: usize = 3;
/// Changes of one burst arrive over several readings, so a message waits for the rest of them.
const SETTLE_SECS: i64 = 300;
/// A finding gets its time before its row can be seen, so the newest ones wait for the next round.
const COMMIT_SECS: i64 = 10;
const LEASE_SECS: i64 = 600;

struct Finding {
    id: String,
    resource: String,
    severity: AlertSeverity,
    detected_at: String,
    at: i64,
}

fn claim_sql(now: i64) -> String {
    format!(
        "UPDATE state_kv SET updated_at = now(), value = value || jsonb_build_object('lease_until', {}) \
         WHERE key = '{CHANGE_ALERT_STATE_KEY}' AND COALESCE((value->>'lease_until')::bigint, 0) <= {now} \
         RETURNING value::text",
        now + LEASE_SECS
    )
}

fn release_sql(now: i64, change: &Value) -> String {
    format!(
        "UPDATE state_kv SET updated_at = now(), value = value || {}::jsonb || '{{\"lease_until\": 0}}'::jsonb \
         WHERE key = '{CHANGE_ALERT_STATE_KEY}' AND (value->>'lease_until')::bigint = {}",
        pg_quote_literal(&change.to_string()),
        now + LEASE_SECS
    )
}

fn event(resource_id: &str, title: String, summary: String, severity: AlertSeverity, digest: String, at: &str) -> OperationalAlertEvent {
    OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: KIND.into(),
        severity,
        subscription_id: resource_id.split('/').next().unwrap_or_default().to_string(),
        resource_id: resource_id.into(),
        title,
        summary,
        recommended_guard: Some("azure_policy_change_gate_and_drift_alert".into()),
        evidence_digest: digest,
        observed_at: at.into(),
    }
}

fn leaf(resource: &str) -> &str {
    resource.trim_end_matches('/').rsplit('/').next().unwrap_or(resource)
}

/// The one alert about all changes that nobody has looked at yet. `total` counts them, `new` holds
/// the ones since the last message.
fn group_event(new: &[Finding], total: i64) -> OperationalAlertEvent {
    let mut names: Vec<&str> = Vec::new();
    for finding in new.iter().rev() {
        if !names.contains(&leaf(&finding.resource)) {
            names.push(leaf(&finding.resource));
        }
    }
    let more = names.len().saturating_sub(5);
    names.truncate(5);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    let severity = new.iter().map(|finding| finding.severity).max().unwrap_or(AlertSeverity::High);
    let last = new.last();
    event(
        "multi-subscription",
        format!("{total} change{} without an approved change request", if total == 1 { "" } else { "s" }),
        format!("{} new: {}{more}", new.len(), names.join(", ")),
        severity,
        last.map(|finding| finding.id.clone()).unwrap_or_default(),
        last.map_or("", |finding| &finding.detected_at),
    )
}

async fn text(pg: &mut PgWireClient, sql: &str) -> Result<Option<String>, &'static str> {
    let result = pg.simple_query(sql).await.map_err(|_| "change_alert_query_failed")?;
    Ok(result.rows.into_iter().next().and_then(|row| row.into_iter().next().flatten()))
}

async fn document(pg: &mut PgWireClient, key: &str) -> Result<Option<Value>, &'static str> {
    let raw = text(pg, &format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key))).await?;
    Ok(raw.map(|raw| serde_json::from_str(&raw).unwrap_or_default()))
}

async fn new_findings(pg: &mut PgWireClient, since: i64, until: i64) -> Result<Vec<Finding>, &'static str> {
    let sql = format!(
        "SELECT finding_id, resource_id, severity, to_char(detected_at_utc AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
           floor(extract(epoch FROM detected_at_utc))::bigint::text \
         FROM unauthorized_change_finding WHERE matched_change_id IS NULL AND source_feed = '{SOURCE}' \
           AND detected_at_utc > to_timestamp({since}) AND detected_at_utc <= to_timestamp({until}) \
         ORDER BY detected_at_utc, finding_id"
    );
    let rows = pg.simple_query(&sql).await.map_err(|_| "change_alert_query_failed")?.rows;
    let mut found = Vec::with_capacity(rows.len());
    for row in rows {
        let mut cells = row.into_iter().map(Option::unwrap_or_default);
        let mut next = || cells.next().unwrap_or_default();
        found.push(Finding {
            id: next(),
            resource: next(),
            severity: AlertSeverity::parse_lossy(&next()),
            detected_at: next(),
            at: next().parse().unwrap_or(until),
        });
    }
    Ok(found)
}

/// Keeps one record for all changes that nobody has looked at yet, and sends it unless it is muted.
async fn report_together(pg: &mut PgWireClient, new: &[Finding], since: i64, until: i64, muted: bool) -> Result<(), &'static str> {
    let part = AlertPart::Actor("together");
    let dedup = alert_dedup_key(&group_event(new, 0), Some("together"));
    let id = sha256_hex(&dedup)[..16].to_string();
    let key = pg_quote_literal(&format!("runtime:operational-alert:{id}"));
    // After somebody confirmed the earlier changes, the new ones start a new count.
    let open = document(pg, &format!("runtime:operational-alert:{id}")).await?;
    let first = open
        .filter(|record| record["state"] == "open")
        .and_then(|record| record["changes_since"].as_i64())
        .unwrap_or(since);
    let total = text(pg, &format!(
        "SELECT count(*)::text FROM unauthorized_change_finding WHERE matched_change_id IS NULL AND source_feed = '{SOURCE}' \
           AND detected_at_utc > to_timestamp({first}) AND detected_at_utc <= to_timestamp({until})"
    )).await?.and_then(|count| count.parse().ok()).unwrap_or(new.len() as i64);
    let event = group_event(new, total);
    let reopen = format!(
        "UPDATE state_kv SET value = value || '{{\"state\": \"resolved\"}}'::jsonb \
         WHERE key = {key} AND value->>'state' = 'acknowledged'"
    );
    text(pg, &reopen).await?;
    if muted {
        text(pg, &build_operational_alert_persist_sql(&id, &event)).await?;
    } else {
        // The stored state decides when a message is due, so the cooldown for repeats stays out of it.
        if let Ok(mut guard) = ledger().lock() {
            guard.last_seen.remove(&dedup);
        }
        dispatch_alert(Some(&mut *pg), event, part).await;
    }
    let more = json!({
        "changes": total, "changes_new": new.len(), "changes_since": first,
        "notification": if muted { "muted" } else { "together" },
        // The mail digest names an alert once a day. New changes are news.
        "news_key": until,
    });
    text(pg, &format!(
        "UPDATE state_kv SET value = value || {}::jsonb WHERE key = {key}",
        pg_quote_literal(&more.to_string())
    )).await?;
    Ok(())
}

async fn report_alone(pg: &mut PgWireClient, finding: &Finding) {
    let what = if finding.severity == AlertSeverity::Critical { "delete" } else { "change" };
    let event = event(
        &finding.resource,
        format!("Unauthorized ARM {what} detected"),
        format!("Observed ARM {what} on {} with no matching approved change_request", finding.resource),
        finding.severity,
        finding.id.clone(),
        &finding.detected_at,
    );
    // A message that cannot leave now is queued instead of dropped.
    dispatch_alert(Some(pg), event, AlertPart::Actor("")).await;
}

/// One round. `now` is the time of the database, which also dates the findings.
pub(crate) async fn run(pg: &mut PgWireClient, now: i64) -> Result<(), &'static str> {
    // Changes from before the first round were reported by an earlier version.
    let until = now - COMMIT_SECS;
    let begin = json!({ "told_until": until, "last_sent": 0, "lease_until": 0 });
    let created = text(pg, &format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{CHANGE_ALERT_STATE_KEY}', {}::jsonb, now()) \
         ON CONFLICT (key) DO NOTHING RETURNING key",
        pg_quote_literal(&begin.to_string())
    )).await?;
    if created.is_some() {
        return Ok(());
    }
    let Some(state) = text(pg, &claim_sql(now)).await? else { return Ok(()) };
    let state: Value = serde_json::from_str(&state).unwrap_or_default();
    let done = tell(pg, &state, now, until).await;
    let change = done.as_ref().ok().cloned().unwrap_or_else(|| json!({}));
    text(pg, &release_sql(now, &change)).await?;
    done.map(|_| ())
}

/// Tells about what is new and returns what to remember.
async fn tell(pg: &mut PgWireClient, state: &Value, now: i64, until: i64) -> Result<Value, &'static str> {
    let since = state["told_until"].as_i64().unwrap_or(until);
    let new = new_findings(pg, since, until).await?;
    let Some(oldest) = new.first() else { return Ok(json!({})) };
    let mode = document(pg, CHANGE_ALERT_SETTINGS_KEY).await?;
    let mode = ChangeAlertMode::from_settings(&mode.unwrap_or_default());
    if mode == ChangeAlertMode::Off {
        report_together(pg, &new, since, until, true).await?;
        return Ok(json!({ "told_until": until }));
    }
    if mode == ChangeAlertMode::Instant && new.len() <= MAX_SINGLE {
        for finding in &new {
            report_alone(pg, finding).await;
        }
        return Ok(json!({ "told_until": until, "last_sent": now, "last_sent_at": format_utc_rfc3339_now() }));
    }
    let due = state["last_sent"].as_i64().unwrap_or(0) + mode.period_secs();
    if now < due || now - oldest.at < SETTLE_SECS {
        return Ok(json!({}));
    }
    report_together(pg, &new, since, until, false).await?;
    Ok(json!({ "told_until": until, "last_sent": now, "last_sent_at": format_utc_rfc3339_now() }))
}

pub(super) async fn tick(pg: &mut PgWireClient) -> Result<(), &'static str> {
    let now = text(pg, "SELECT floor(extract(epoch FROM now()))::bigint::text").await?;
    run(pg, now.and_then(|now| now.parse().ok()).ok_or("change_alert_clock_unread")?).await
}
