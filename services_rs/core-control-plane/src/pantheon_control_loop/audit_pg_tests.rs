//! PostgreSQL tests for the audit chain and the current-finding projection.
#![allow(clippy::expect_used, clippy::panic)]

use super::part2_forseti_evaluate_with_opa::{coverage_pct, upsert_current_finding};
use super::*;
use crate::test_database::with_test_database;

fn verdict(rule: &str, resource: &str) -> PantheonEnvelope {
    let event_id = new_audit_event_id();
    PantheonEnvelope {
        correlation_id: event_id.clone(),
        idempotency_key: format!("test:{event_id}"),
        event_id,
        topic: TOPIC_OBJECT_VERDICT.into(),
        publisher: PantheonAgent::Forseti.as_str().into(),
        emitted_at: format_utc_rfc3339_now(),
        payload: json!({
            "kind": "resource_verdict", "action_kind": "control_loop.t0_evaluate",
            "actor": "fdai.pantheon.forseti", "tier": "t0", "gate_route": "hil",
            "rule_id": rule, "resource_ref": resource, "execution_authority": false,
        }),
    }
}

#[test]
fn abstained_checks_are_not_covered() {
    assert_eq!(coverage_pct(0, 0), 0.0);
    assert_eq!(coverage_pct(9, 10), 90.0);
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn saga_audits_each_rule_of_a_resource_once_and_all_of_a_large_burst() {
    with_test_database(|db| async move {
        let mut state = PantheonControlLoopState::from_env();
        let mut config = (*state.config).clone();
        config.database_url = Some(db.dsn.clone());
        state.config = Arc::new(config);
        state.spawn_saga_agent();
        for _ in 0..3 {
            for rule in ["rule-a", "rule-b"] {
                state.bus.verdict_tx.send(verdict(rule, "resource-1")).expect("saga listens");
            }
        }
        for n in 0..60 {
            let env = verdict("rule-a", &format!("burst-{n}"));
            state.bus.verdict_tx.send(env).expect("saga listens");
        }
        let expected = 62;
        for _ in 0..200 {
            if db.scalar("SELECT count(*) FROM audit_log").await == expected.to_string() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(db.scalar("SELECT count(*) FROM audit_log").await, expected.to_string());
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn concurrent_audit_writers_extend_one_chain_that_covers_the_previous_entry() {
    with_test_database(|db| async move {
        let writers = (0..12).map(|n| {
            let cfg = db.cfg.clone();
            tokio::spawn(async move {
                let mut client = PgWireClient::connect(&cfg).await.expect("connect");
                client.simple_query("BEGIN").await.expect("begin");
                append_chained_audit_entry(
                    &mut client, &new_audit_event_id(), "corr", "actor", "test.entry", "shadow",
                    &json!({"n": n}).to_string(),
                )
                .await
                .expect("append");
                client.simple_query("COMMIT").await.expect("commit");
            })
        });
        for writer in writers.collect::<Vec<_>>() {
            writer.await.expect("writer");
        }
        let rows = db
            .query(
                "SELECT event_id, correlation_id, actor, action_kind, mode, entry::text, \
                 previous_hash, entry_hash FROM audit_log ORDER BY seq",
            )
            .await;
        assert_eq!(rows.len(), 12);
        let mut head = "0".repeat(64);
        for row in rows {
            let entry: Value = serde_json::from_str(&row[5]).expect("entry");
            assert_eq!(row[6], head);
            let preimage =
                format!("{head}|{}|{}|{}|{}|{}|{entry}", row[0], row[1], row[2], row[3], row[4]);
            assert_eq!(row[7], sha256_hex(preimage.as_bytes()));
            head = row[7].clone();
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_current_finding_keeps_its_first_seen_time_and_counts_changes() {
    with_test_database(|db| async move {
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        let finding = |digest: &str, at: &str| {
            json!({
                "observation_digest": digest, "first_seen_at": at, "occurred_at": at,
                "recorded_at": at, "notification_changed_at": at, "revision": 1,
                "notification_version": 1, "notification_reason": "opened",
            })
        };
        for (digest, at) in [("d1", "t1"), ("d1", "t2"), ("d2", "t3"), ("d2", "t4")] {
            upsert_current_finding(&mut client, "finding", &finding(digest, at)).await.expect("upsert");
        }
        let stored = db.scalar("SELECT value::text FROM state_kv WHERE key = 'finding'").await;
        let stored: Value = serde_json::from_str(&stored).expect("json");
        assert_eq!(stored["first_seen_at"], "t1");
        assert_eq!(stored["recorded_at"], "t4");
        assert_eq!(stored["revision"], 2);
        assert_eq!(stored["notification_reason"], "observation_changed");
        assert_eq!(stored["notification_changed_at"], "t3");
    })
    .await;
}
