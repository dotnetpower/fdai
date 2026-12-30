// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Changes the record of an alert that was already sent, when more about it becomes known.

use super::*;

/// Replaces the text of the alert that `first` raised for `actor` with the text of `whole`. What people did
/// with the alert stays, and so does the time at which it was found.
pub(crate) async fn amend_security_alert(
    client: &mut PgWireClient,
    first: &OperationalAlertEvent,
    actor: &str,
    whole: &OperationalAlertEvent,
) -> Result<(), &'static str> {
    let id = sha256_hex(&alert_dedup_key(first, Some(actor)))[..16].to_string();
    let sql = format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('observation', {}::text, 'vector', {}::text) WHERE key = {};",
        pg_quote_literal(&whole.summary),
        pg_quote_literal(&whole.title),
        pg_quote_literal(&format!("runtime:operational-alert:{id}")),
    );
    execute_alert_pg_sql(Some(client), &sql).await
}

/// Opens the alert again when a person has checked it or it was resolved, because something new came after
/// that. `true` means that it was opened, so the next dispatch sends a message at once. The earlier
/// decision stays readable. An alert that a person promoted keeps that, because its incident goes on.
pub(crate) async fn reopen_security_alert(
    client: &mut PgWireClient,
    event: &OperationalAlertEvent,
    actor: &str,
) -> Result<bool, &'static str> {
    let key = alert_dedup_key(event, Some(actor));
    let sql = format!(
        // The mail digest names an alert once a day unless its `news_key` changes.
        "UPDATE state_kv SET value = CASE WHEN value->>'disposition' = 'promoted' THEN value \
             ELSE value - ARRAY['acknowledged_by', 'acknowledged_at', 'disposition', 'disposition_reason', 'disposition_class', 'resolved_at'] END \
             || jsonb_build_object('state', 'open', 'earlier_decision', jsonb_strip_nulls(jsonb_build_object( \
                 'by', value->'acknowledged_by', 'at', COALESCE(value->'acknowledged_at', value->'resolved_at'), \
                 'decision', value->'disposition', 'reason', value->'disposition_reason')), \
                 'news_key', floor(extract(epoch FROM NOW()))::bigint) \
             || CASE WHEN value->>'state' = 'resolved' THEN jsonb_build_object('detected_at', {now}::text, 'first_detected_at', {now}::text) \
                ELSE '{{}}'::jsonb END, \
             updated_at = NOW() \
         WHERE key = {} AND value->>'state' IN ('acknowledged', 'resolved') RETURNING 1;",
        pg_quote_literal(&format!("runtime:operational-alert:{}", &sha256_hex(&key)[..16])),
        now = pg_quote_literal(&event.observed_at),
    );
    let answer = client.simple_query(&sql).await.map_err(|_| "alert_database_write_failed")?;
    if answer.rows.is_empty() {
        return Ok(false);
    }
    if let Ok(mut guard) = ledger().lock() {
        guard.last_seen.remove(&key);
        guard.last_digest.remove(&key);
    }
    Ok(true)
}

/// Lets the next dispatch of an open alert send a message at once, because the act became much worse.
pub(crate) async fn forget_told_alert(
    client: &mut PgWireClient,
    event: &OperationalAlertEvent,
    actor: &str,
) -> Result<(), &'static str> {
    let id = &sha256_hex(&alert_dedup_key(event, Some(actor)))[..16];
    let sql = format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('news_key', floor(extract(epoch FROM NOW()))::bigint) WHERE key = {};",
        pg_quote_literal(&format!("runtime:operational-alert:{id}")),
    );
    execute_alert_pg_sql(Some(client), &sql).await?;
    forget_sent_alert(event, actor);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_reopened_alert_is_sent_at_once_even_within_the_cooldown() {
        with_test_database(|db| async move {
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            let event = |digest: &str| OperationalAlertEvent {
                source: String::from("reopen_test"),
                alert_kind: String::from("fdai.mon.ex-12"),
                severity: AlertSeverity::Critical,
                subscription_id: String::from("s"),
                resource_id: String::from("/subscriptions/s/resourceGroups/reopen"),
                title: String::from("T"),
                summary: String::from("S"),
                recommended_guard: None,
                evidence_digest: String::from(digest),
                observed_at: format_utc_rfc3339_now(),
            };
            assert_eq!(reopen_security_alert(&mut client, &event("a"), "who").await, Ok(false), "no record yet");
            assert_eq!(dispatch_security_alert(Some(&mut client), event("a"), "who").await, Ok(AlertDeltaDecision::EmitFirst));
            assert_eq!(reopen_security_alert(&mut client, &event("b"), "who").await, Ok(false), "nobody checked it");
            assert_eq!(dispatch_security_alert(Some(&mut client), event("b"), "who").await, Ok(AlertDeltaDecision::SuppressCooldown));
            forget_told_alert(&mut client, &event("b"), "who").await.expect("forgotten");
            assert_eq!(dispatch_security_alert(Some(&mut client), event("b"), "who").await, Ok(AlertDeltaDecision::EmitFirst), "much worse");
            assert_eq!(dispatch_security_alert(Some(&mut client), event("b2"), "who").await, Ok(AlertDeltaDecision::SuppressCooldown));
            db.scalar("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%' RETURNING 'x'").await;
            assert_eq!(reopen_security_alert(&mut client, &event("c"), "other").await, Ok(false), "another person's alert");
            assert_eq!(reopen_security_alert(&mut client, &event("c"), "who").await, Ok(true));
            assert_eq!(dispatch_security_alert(Some(&mut client), event("c"), "who").await, Ok(AlertDeltaDecision::EmitFirst));
        })
        .await;
    }
}
