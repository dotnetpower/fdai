// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};

const START: i64 = 1_800_000_000;

async fn alert(db: &TestDatabase, id: &str, told_at: i64, more: Value) {
    let mut value = json!({ "alert_id": id, "severity": "critical", "state": "open", "category": "fdai.mon.al-10",
        "resource": format!("s/resource-group/rg-example/providers/microsoft.compute/virtualmachines/{id}"),
        "vector": "A port is open", "observation": "", "told_at": told_at });
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:operational-alert:{id}', '{value}') \
        ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value")).await;
}

async fn sent(db: &TestDatabase) -> Vec<Vec<String>> {
    db.query("SELECT value->'event'->>'evidence_digest' FROM state_kv \
        WHERE key LIKE 'runtime:alert-delivery:%' AND value->>'channel_kind' = 'webhook' ORDER BY value->>'alert_id'").await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_unanswered_critical_alert_is_named_twice_and_never_again() {
    // Only queued. Nothing sends it, because the worker of this process has no database.
    std::env::set_var("FDAI_ALERT_WEBHOOK_URL", "https://relay.example.com/alerts");
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        alert(&db, "before", START - 2 * HOUR, json!({})).await;
        tick_at(&mut pg, START, MailLang::Ko).await.expect("first run");
        for (id, more) in [
            ("open", json!({})),
            ("high", json!({ "severity": "high" })),
            ("known", json!({ "state": "acknowledged" })),
            ("over", json!({ "state": "resolved" })),
            ("mute", json!({ "notification": "muted" })),
            ("joined", json!({ "notification": "together" })),
            ("decided", json!({ "disposition": "promoted" })),
        ] {
            alert(&db, id, START + 60, more).await;
        }
        let hours = [0, 1, 2, 4, 6, 8, 9, 10, 12, 20, 40, 47];
        let mut seen = Vec::new();
        for hour in hours {
            // Twice, as two Cores would.
            for _ in 0..2 {
                tick_at(&mut pg, START + 120 + hour * HOUR, MailLang::Ko).await.expect("tick");
            }
            seen.push(sent(&db).await.len());
        }
        assert_eq!(seen, [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2]);
        assert!(sent(&db).await.iter().all(|row| row == &["alert:open"]));

        // It came back after it had ended, and others wait too: one message for all of them.
        let back = START + 50 * HOUR;
        for id in ["open", "second", "third"] {
            alert(&db, id, back, json!({})).await;
        }
        tick_at(&mut pg, back + HOUR, MailLang::En).await.expect("tick");
        // A new one has to wait until some hours have passed.
        alert(&db, "fourth", back + HOUR, json!({})).await;
        tick_at(&mut pg, back + 3 * HOUR, MailLang::En).await.expect("tick");
        assert_eq!(sent(&db).await.last().unwrap(), &["alerts"]);
        assert_eq!(sent(&db).await.len(), 3);
        tick_at(&mut pg, back + 7 * HOUR, MailLang::En).await.expect("tick");
        assert_eq!(sent(&db).await.last().unwrap(), &["alert:fourth"]);
    })
    .await;
}

#[test]
fn a_reminder_reads_as_one_message_and_opens_what_waits() {
    let one = json!({ "alert_id": "a1", "category": "agent_agent_health", "vector": "Agent Thor is stopped", "observation": "",
        "resource": "", "news": START, "severity": "critical" });
    let mut other = one.clone();
    other["vector"] = json!("Agent Odin is stopped");
    let single = message(&[one.clone()], START + 3 * HOUR, MailLang::Ko);
    assert_eq!(single.title, "아직 확인하지 않은 심각 알림: 에이전트가 멈췄습니다: Thor");
    assert!(single.summary.contains("3시간 전에 알렸지만"));
    assert_eq!(link_path(&single).unwrap(), "/operations/live?alert=a1");
    let several = message(&[one.clone(), one.clone(), other], START + HOUR, MailLang::En);
    assert_eq!(several.title, "3 critical alerts wait for an answer");
    assert!(several.summary.starts_with("An agent stopped: Thor (2), An agent stopped: Odin. The oldest"), "{}", several.summary);
    assert_eq!(link_path(&several).unwrap(), "/operations/alert-quality?list=alerts");
}
