// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sends an incident to the configured alert channels when an operator asks for it, and writes back to
//! the request which channels took the message.

use super::finding_delivery::enqueue_notice;
use super::{graph_mail::recent_mail_settings, AlertSeverity, OperationalAlertEvent};
use fdai_adapter_cloud::alert_mail::MailLang;
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::incident_interventions::KEY_PREFIX;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};

pub(super) const SOURCE: &str = "incident_share";
pub(super) const KIND: &str = "incident_shared";
/// The correlation ID of the incident follows, so that the message links to it.
pub(super) const INCIDENT: &str = "incident:";
/// Requests handled in one round.
const BATCH: usize = 5;

/// The Console page of the incident that a shared message is about.
pub(super) fn link_path(event: &OperationalAlertEvent) -> Option<String> {
    let incident = event.evidence_digest.strip_prefix(INCIDENT).filter(|_| event.alert_kind == KIND)?;
    Some(format!("/operations/incidents?item={}", in_path(incident)))
}

pub(super) fn in_path(id: &str) -> String {
    id.bytes()
        .map(|b| match b {
            b'-' | b'_' | b'.' => char::from(b).to_string(),
            b if b.is_ascii_alphanumeric() => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

pub(super) async fn rows(client: &mut PgWireClient, sql: &str) -> Result<Vec<Vec<Option<String>>>, &'static str> {
    Ok(client.simple_query(sql).await.map_err(|_| "incident_share_query_failed")?.rows)
}

pub(super) fn cell(row: &[Option<String>], index: usize) -> &str {
    row.get(index).and_then(Option::as_deref).unwrap_or("")
}

/// The requests of the last day in this state. Their keys end in a hexadecimal digest, so this reads only
/// their part of the key index. An earlier version only recorded such a request, and it is not sent now.
fn requests_where(condition: &str) -> String {
    format!(
        "FROM state_kv r WHERE r.key >= '{KEY_PREFIX}0' AND r.key < '{KEY_PREFIX}g' \
           AND r.value->>'action' = 'escalate' AND r.value->'receipt'->>'dispatch_status' = 'queued' \
           AND r.updated_at > now() - interval '1 day' AND {condition} \
         ORDER BY r.updated_at LIMIT {BATCH}"
    )
}

/// Sends the new requests, and notes the result of those that were sent.
pub(super) async fn tick(client: &mut PgWireClient) -> Result<(), &'static str> {
    let new = format!(
        "SELECT r.key, r.value->>'correlation_id', r.value->>'reason', \
           COALESCE(known.projected_severity, own.value->>'severity', 'high'), \
           COALESCE(known.history->0->'entry'->>'resource_ref', '') \
         FROM (SELECT r.key, r.value, r.updated_at {}) r \
         LEFT JOIN LATERAL (SELECT p.projected_severity, p.history FROM operator_incident_projection p \
           WHERE p.valid_to_seq IS NULL AND r.value->>'correlation_id' IN \
             (p.correlation_id, p.canonical_incident_id, p.canonical_incident_number) \
           ORDER BY p.last_seq DESC LIMIT 1) known ON true \
         LEFT JOIN state_kv own ON own.key = 'console_v1:operations:incident:' || (r.value->>'correlation_id') \
         ORDER BY r.updated_at",
        requests_where("r.value->'delivery' IS NULL")
    );
    for request in rows(client, &new).await? {
        rows(client, "BEGIN").await?;
        let sent = send(client, &request).await;
        rows(client, if sent.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
        sent?;
    }
    settle(client).await
}

/// Queues one message for each channel. Two Cores send it once, because only one can note it first.
async fn send(client: &mut PgWireClient, request: &[Option<String>]) -> Result<(), &'static str> {
    let key = cell(request, 0);
    let note = |delivery: &Value, only_new: &str| {
        format!(
            "UPDATE state_kv SET value = jsonb_set(value, '{{delivery}}', {}::jsonb) WHERE key = {}{only_new} RETURNING '1'",
            pg_quote_literal(&delivery.to_string()),
            pg_quote_literal(key),
        )
    };
    let first = note(&json!({"state": "queued", "ids": {}}), " AND value->'delivery' IS NULL");
    if rows(client, &first).await?.is_empty() {
        return Ok(());
    }
    let resource = cell(request, 4);
    let title = match recent_mail_settings().await.lang {
        MailLang::Ko => "운영자가 인시던트를 공유했습니다",
        MailLang::En => "An operator shared an incident",
    };
    let event = OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: KIND.into(),
        severity: AlertSeverity::parse_lossy(cell(request, 3)),
        subscription_id: resource.split('/').next().unwrap_or_default().to_string(),
        resource_id: resource.to_string(),
        title: title.into(),
        summary: cell(request, 2).to_string(),
        recommended_guard: None,
        evidence_digest: format!("{INCIDENT}{}", cell(request, 1)),
        observed_at: format_utc_rfc3339_now(),
    };
    let id = key.trim_start_matches(KEY_PREFIX);
    let id = format!("share-{}", &id[..id.len().min(16)]);
    let queued = enqueue_notice(client, &id, &event).await?;
    let delivery = if queued.is_empty() {
        json!({"state": "no_channel"})
    } else {
        let ids: serde_json::Map<String, Value> =
            queued.into_iter().map(|(channel, id)| (id, json!(channel))).collect();
        json!({"state": "queued", "ids": ids})
    };
    rows(client, &note(&delivery, "")).await.map(|_| ())
}

/// A message counts as sent only when its channel confirmed it.
async fn settle(client: &mut PgWireClient) -> Result<(), &'static str> {
    let sql = format!(
        "UPDATE state_kv done SET value = jsonb_set(done.value, '{{delivery}}', jsonb_build_object( \
           'state', 'done', 'sent', found.sent, 'failed', found.failed)) \
         FROM (SELECT one.key, \
             COALESCE(jsonb_agg(DISTINCT id.value) FILTER (WHERE d.value->>'state' = 'accepted'), '[]') AS sent, \
             COALESCE(jsonb_agg(DISTINCT id.value) FILTER (WHERE d.value->>'state' IS DISTINCT FROM 'accepted'), '[]') AS failed, \
             bool_or(d.value IS NOT NULL AND d.value->>'state' <> 'accepted' AND d.value->>'terminal_at' IS NULL) AS waits \
           FROM (SELECT r.key, r.value {}) one \
             CROSS JOIN LATERAL jsonb_each(one.value->'delivery'->'ids') id \
             LEFT JOIN state_kv d ON d.key = 'runtime:alert-delivery:' || id.key \
           GROUP BY one.key) found \
         WHERE done.key = found.key AND NOT found.waits",
        requests_where("r.value->'delivery'->>'state' = 'queued'")
    );
    rows(client, &sql).await.map(|_| ())
}

#[cfg(test)]
#[path = "incident_shares_tests.rs"]
mod tests;
