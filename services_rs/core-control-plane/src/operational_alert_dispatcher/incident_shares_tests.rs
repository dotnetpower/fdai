// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::incident_interventions::{record_intervention, Intervention, InterventionOutcome};

async fn share(db: &TestDatabase, key: &str, channel: &str) -> Value {
    let request = Intervention {
        correlation_id: "corr-1".into(),
        action: "escalate".into(),
        reason: "[INC-1] The VM does not answer".into(),
        actor: "person-1".into(),
        idempotency_key: key.into(),
        channel: Some(channel.into()),
        ..Default::default()
    };
    let now = super::super::current_unix_secs() * 1_000;
    match record_intervention(&db.cfg, &request, now).await.expect("stored") {
        InterventionOutcome::Recorded(receipt) => receipt["dispatch_status"].clone(),
        other => json!(format!("{other:?}")),
    }
}

async fn delivery(db: &TestDatabase, key: &str) -> Value {
    let sql = format!("SELECT COALESCE(value->'delivery', 'null')::text FROM state_kv WHERE value->>'idempotency_key' = '{key}' \
        AND key LIKE '{KEY_PREFIX}%'");
    serde_json::from_str(&db.scalar(&sql).await).expect("delivery")
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_shared_incident_goes_to_the_channels_once_and_tells_the_result() {
    // Only queued. Nothing sends it, because the worker of this process has no database.
    std::env::set_var("FDAI_ALERT_WEBHOOK_URL", "https://relay.example.com/alerts");
    with_test_database(|db| async move {
        db.query("INSERT INTO operator_incident_projection (correlation_id, valid_from_seq, last_seq, projected_state, \
               projected_vertical, projected_severity, search_document, group_history_count, has_incident_activity, history) \
             VALUES ('corr-1', 1, 1, 'open', 'sre', 'critical', '', 1, true, '[{\"entry\": {\"resource_ref\": \"s/vm-1\"}}]')").await;
        assert_eq!(share(&db, "k-1", "ops-channel").await, "queued");
        assert_eq!(share(&db, "k-2", "slack").await, "recorded", "the person pastes this one");
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        for _ in 0..2 {
            tick(&mut pg).await.expect("tick");
        }
        let queued = db.query("SELECT value->'event'->>'severity', value->'event'->>'resource_id', value->'event'->>'summary', \
            value->'event'->>'evidence_digest' FROM state_kv WHERE key LIKE 'runtime:alert-delivery:%' \
            AND value->>'channel_kind' = 'webhook'").await;
        assert_eq!(queued, [["critical", "s/vm-1", "[INC-1] The VM does not answer", "incident:corr-1"]]);
        assert_eq!(delivery(&db, "k-1").await["state"], "queued", "nobody confirmed it yet");
        assert_eq!(delivery(&db, "k-2").await, Value::Null);

        db.query("UPDATE state_kv SET value = value || '{\"state\": \"accepted\"}' WHERE key LIKE 'runtime:alert-delivery:%'").await;
        tick(&mut pg).await.expect("tick");
        assert_eq!(delivery(&db, "k-1").await, json!({"state": "done", "sent": ["webhook"], "failed": []}));

        assert_eq!(share(&db, "k-3", "ops-channel").await, "queued");
        tick(&mut pg).await.expect("tick");
        db.query("UPDATE state_kv SET value = value || '{\"state\": \"abandoned\", \"terminal_at\": \"t\"}' \
            WHERE key LIKE 'runtime:alert-delivery:%' AND value->>'state' = 'pending'").await;
        tick(&mut pg).await.expect("tick");
        assert_eq!(delivery(&db, "k-3").await, json!({"state": "done", "sent": [], "failed": ["webhook"]}));
    })
    .await;
}

#[test]
fn the_message_opens_the_incident() {
    let event = OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: KIND.into(),
        severity: AlertSeverity::High,
        subscription_id: String::new(),
        resource_id: String::new(),
        title: String::new(),
        summary: String::new(),
        recommended_guard: None,
        evidence_digest: format!("{INCIDENT}evidence:a b&c-1"),
        observed_at: String::new(),
    };
    let link = super::super::build_console_alert_deep_link(Some("https://console.example.com/"), "share-1", &event);
    assert_eq!(link, "https://console.example.com/operations/incidents?item=evidence%3Aa%20b%26c-1");
}
