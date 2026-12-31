// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::serde_json::json;

async fn request(db: &TestDatabase, id: &str, mode: &str, more: &str, minutes_left: i64) {
    let value = json!({"status": "pending", "severity": "high", "action_type": "ops.scale-out",
        "action": {"mode": mode, "target_resource_ref": "s/web-1"}});
    db.query(&format!(
        "INSERT INTO state_kv (key, value) VALUES ('hil_park:{id}', '{value}'::jsonb || '{more}'::jsonb \
           || jsonb_build_object('approval_context', jsonb_build_object('origin', 'agent', 'expires_at', \
             to_char((now() + interval '{minutes_left} minutes') AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'))))"
    ))
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_real_change_is_announced_once_and_once_more_before_it_ends() {
    // Only queued. Nothing sends it, because the worker of this process has no database.
    std::env::set_var("FDAI_ALERT_WEBHOOK_URL", "https://relay.example.com/alerts");
    with_test_database(|db| async move {
        request(&db, "agent-1", "enforce", "{}", 600).await;
        request(&db, "practice", "shadow", "{}", 600).await;
        request(&db, "checking", "enforce", "{\"checks\": \"running\"}", 600).await;
        db.query("UPDATE state_kv SET value = value #- '{approval_context,origin}' WHERE key = 'hil_park:checking'").await;
        request(&db, "ended", "enforce", "{}", -5).await;
        request(&db, "decided", "enforce", "{}", 600).await;
        request(&db, "old", "enforce", "{}", 600).await;
        db.query("INSERT INTO state_kv (key, value) VALUES ('console_v1:operations:hil_decision:decided', '{}')").await;
        db.query("UPDATE state_kv SET updated_at = now() - interval '2 hours' WHERE key = 'hil_park:old'").await;
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let told = async |pg: &mut PgWireClient| {
            for _ in 0..2 {
                tick(pg).await.expect("tick");
            }
            db.query("SELECT value->'event'->>'alert_kind', value->'event'->>'evidence_digest' FROM state_kv \
                WHERE key LIKE 'runtime:alert-delivery:%' AND value->>'channel_kind' = 'webhook' ORDER BY 1 DESC").await
        };
        assert_eq!(told(&mut pg).await, [["approval_waits", "approval:agent-1"]]);
        // Ten hours were left when people were told. Now two of them are.
        db.query("UPDATE state_kv SET value = jsonb_set(value, '{told,approval_waits}', \
            to_jsonb(extract(epoch FROM now())::bigint + 7200 - 36000)) || jsonb_build_object('approval_context', \
              jsonb_build_object('origin', 'agent', 'expires_at', to_char((now() + interval '2 hours') AT TIME ZONE 'UTC', \
                'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'))) WHERE key = 'hil_park:agent-1'").await;
        assert_eq!(told(&mut pg).await,
            [["approval_waits", "approval:agent-1"], ["approval_ends_soon", "approval:agent-1"]]);
    })
    .await;
}

#[test]
fn the_message_names_the_change_and_opens_the_request() {
    assert_eq!(change_in_words("ops.scale-out", MailLang::Ko), "인스턴스 늘리기");
    assert_eq!(change_in_words("new.action", MailLang::En), "new.action");
    assert_eq!(time_left(72 * 3600, MailLang::Ko), "72시간");
    assert_eq!(time_left(5_400, MailLang::En), "90 minutes");
    let event = OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: WAITS.into(),
        severity: AlertSeverity::High,
        subscription_id: String::new(),
        resource_id: String::new(),
        title: String::new(),
        summary: String::new(),
        recommended_guard: None,
        evidence_digest: format!("{REQUEST}agent-1"),
        observed_at: String::new(),
    };
    let link = super::super::build_console_alert_deep_link(Some("https://console.example.com/"), "n-1", &event);
    assert_eq!(link, "https://console.example.com/operations/hil-queue?item=agent-1");
}
