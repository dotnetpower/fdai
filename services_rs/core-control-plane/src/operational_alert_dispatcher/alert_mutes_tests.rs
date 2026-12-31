// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::super::finding_delivery::enqueue_finding_deliveries;
use super::super::shared_message::record_security_alert;
use super::*;
use crate::test_database::{with_test_database, TestDatabase};

const SCOPE: &str = "scope-0000000000000001";
const ANN: &str = "ann@example.com";
const VAULT_DELETED: &str = "fdai.mon.al-25";
const PORT_OPENED: &str = "fdai.mon.al-10";

fn group(name: &str) -> String {
    format!("{SCOPE}/resource-group/{name}")
}

fn event(kind: &str, account: &str, group_name: &str, severity: AlertSeverity) -> OperationalAlertEvent {
    OperationalAlertEvent {
        source: "azure_activity_log".into(),
        alert_kind: kind.into(),
        severity,
        subscription_id: String::new(),
        resource_id: format!("{}/providers/microsoft.example/things/{group_name}-{}", group(group_name), &kind[kind.len() - 2..]),
        title: "Something changed".into(),
        summary: format!("Something changed [actor={account}; op=x]"),
        recommended_guard: None,
        evidence_digest: "d".into(),
        observed_at: format_utc_rfc3339_now(),
    }
}

async fn put(db: &TestDatabase, key: &str, value: &Value) {
    db.query(&format!(
        "INSERT INTO state_kv (key, value) VALUES ({}, {}::jsonb) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        pg_quote_literal(key),
        pg_quote_literal(&value.to_string())
    ))
    .await;
}

async fn mute(db: &TestDatabase, id: &str, kinds: &[&str], groups: &[&str], from: i64, hours: i64) {
    let places: Vec<String> = groups.iter().map(|name| group(name)).collect();
    put(db, &format!("{ALERT_MUTE_KEY_PREFIX}{id}"), &json!({
        "id": id, "account": ANN, "account_label": ANN, "kinds": kinds, "places": places, "name_start": "",
        "from": from, "until": from + hours * 3600, "muted_by": "bob@example.com", "ended_at": null,
    }))
    .await;
}

async fn stored(db: &TestDatabase, condition: &str) -> i64 {
    let sql = format!("SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND {condition}");
    db.scalar(&sql).await.parse().unwrap()
}

async fn notices(db: &TestDatabase) -> Vec<String> {
    let sql = "SELECT DISTINCT value->'event'->>'alert_kind' FROM state_kv WHERE key LIKE 'runtime:alert-delivery:%' \
        AND value->'event'->>'source' = 'alert_mutes' ORDER BY 1";
    db.query(sql).await.into_iter().map(|mut row| row.remove(0)).collect()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_muted_alert_is_stored_and_not_sent_and_everything_else_is_sent() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let now = current_unix_secs() as i64;
        // It also names a kind that nobody may mute.
        mute(&db, "a1", &[VAULT_DELETED, "fdai.mon.al-14"], &["rg-mute-a", "rg-mute-prod"], now - 60, 72).await;
        db.query(&format!(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{}', 'Resource', \
             '{{\"type\": \"resource-group\", \"properties\": {{\"tags\": {{\"Env\": \"PROD\"}}}}}}'::jsonb)",
            group("rg-mute-prod")
        ))
        .await;

        let own = record_security_alert(&mut pg, &event(VAULT_DELETED, "Ann@Example.com", "rg-mute-a", AlertSeverity::High), "").await;
        assert!(own.is_muted && !own.is_untold && own.stored.is_ok());
        assert_eq!(stored(&db, "value->>'notification' = 'muted' AND value->>'mute_id' = 'a1'").await, 1);

        for (why, told) in [
            ("another account", event(VAULT_DELETED, "eve@example.com", "rg-mute-a", AlertSeverity::High)),
            ("another place", event(VAULT_DELETED, ANN, "rg-mute-b", AlertSeverity::High)),
            ("production", event(VAULT_DELETED, ANN, "rg-mute-prod", AlertSeverity::High)),
            ("critical in a mute of three days", event(VAULT_DELETED, ANN, "rg-mute-a", AlertSeverity::Critical)),
            ("a kind that must be seen", event("fdai.mon.al-14", ANN, "rg-mute-a", AlertSeverity::High)),
            ("a kind that was not chosen", event(PORT_OPENED, ANN, "rg-mute-a", AlertSeverity::High)),
        ] {
            let recorded = record_security_alert(&mut pg, &told, why).await;
            assert!(recorded.is_untold && !recorded.is_muted && recorded.stored.is_ok(), "{why}");
        }

        // The mute is over, also without anybody ending it, and the same act is told at once.
        mute(&db, "a1", &[VAULT_DELETED], &["rg-mute-a"], now - 7200, 1).await;
        let again = record_security_alert(&mut pg, &event(VAULT_DELETED, ANN, "rg-mute-a", AlertSeverity::High), "").await;
        assert!(again.is_untold && !again.is_muted);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn mutes_that_cannot_be_read_keep_nothing_back() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let now = current_unix_secs() as i64;
        mute(&db, "a1", &[VAULT_DELETED], &["rg-mute-c"], now - 60, 3).await;
        put(&db, &format!("{ALERT_MUTE_KEY_PREFIX}00"), &json!({"id": "00", "kinds": "all"})).await;
        let vault = format!("{}/providers/microsoft.keyvault/vaults/kv", group("rg-mute-c"));
        let change = "Microsoft.KeyVault/vaults/delete";
        let active = ActiveMutes::load(&mut pg).await;
        assert!(active.covers_change(change, ANN, &vault, "high"));
        assert!(!active.covers_change("Microsoft.Authorization/roleAssignments/write", ANN, &vault, "high"));
        assert!(!active.covers_change(change, "", &vault, "high") && !active.covers_mass_deletion(ANN, &vault));

        // Which groups are production is unknown.
        db.query("ALTER TABLE ontology_resource RENAME TO ontology_resource_away").await;
        assert!(!ActiveMutes::load(&mut pg).await.covers_change(change, ANN, &vault, "high"));
        let recorded = record_security_alert(&mut pg, &event(VAULT_DELETED, ANN, "rg-mute-c", AlertSeverity::High), "").await;
        assert!(recorded.is_untold && !recorded.is_muted);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_mute_says_when_it_starts_and_ends_and_what_is_left() {
    // Only queued. Nothing sends it, because the worker of this process has no database.
    std::env::set_var("FDAI_ALERT_WEBHOOK_URL", "https://relay.example.com/alerts");
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let now = current_unix_secs() as i64;
        mute(&db, "a1", &[VAULT_DELETED, PORT_OPENED], &["rg-mute-d", "rg-mute-e"], now - 60, 3).await;
        for _ in 0..2 {
            tick_at(&mut pg, now, MailLang::Ko).await.unwrap();
        }
        assert_eq!(notices(&db).await, ["alert_mute_started"]);

        let open = event(PORT_OPENED, ANN, "rg-mute-d", AlertSeverity::High);
        let gone = event(PORT_OPENED, ANN, "rg-mute-e", AlertSeverity::High);
        let done = event(VAULT_DELETED, ANN, "rg-mute-d", AlertSeverity::High);
        for one in [&open, &gone, &done] {
            assert!(record_security_alert(&mut pg, one, "").await.is_muted);
            enqueue_finding_deliveries(&mut pg, "a-finding", one).await.unwrap();
        }
        db.query(
            "INSERT INTO ontology_object_type (name, version, key_field, properties) VALUES ('Change', '1', 'id', '{}'::jsonb) \
             ON CONFLICT DO NOTHING",
        )
        .await;
        db.query(&format!(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('change-1', 'Change', \
             '{{\"type\": \"arm.resourcechange.delete\", \"target_resource_id\": \"{}\"}}'::jsonb)",
            gone.resource_id
        ))
        .await;

        let end = now + 3 * 3600;
        for _ in 0..2 {
            tick_at(&mut pg, end, MailLang::Ko).await.unwrap();
        }
        assert_eq!(notices(&db).await, ["alert_mute_ended", "alert_mute_left", "alert_mute_started"]);
        let text = db
            .scalar("SELECT value->'event'->>'summary' FROM state_kv WHERE key LIKE 'runtime:alert-delivery:%' AND value->'event'->>'alert_kind' = 'alert_mute_left' LIMIT 1")
            .await;
        assert!(text.contains("rg-mute-d-10 (rg-mute-d)") && !text.contains("rg-mute-e"), "{text}");
        let closed = db.query(&format!("SELECT value->>'recorded', value->>'left' FROM state_kv WHERE key = '{ALERT_MUTE_KEY_PREFIX}a1'")).await;
        assert_eq!(closed, [["3", "1"]]);
        assert_eq!(stored(&db, "value->>'notification' = 'told_after_mute'").await, 1);

        tick_at(&mut pg, end + KEEP_ENDED_SECS + 1, MailLang::Ko).await.unwrap();
        assert_eq!(db.scalar(&format!("SELECT count(*)::text {}", mutes_where("true"))).await, "0");
        assert_eq!(stored(&db, "true").await, 3);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_mute_taken_back_at_once_sends_nothing() {
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let now = current_unix_secs() as i64;
        mute(&db, "a1", &[VAULT_DELETED], &["rg-mute-f"], now - 5, 3).await;
        db.query(&format!("UPDATE state_kv SET value = value || '{{\"ended_at\": {now}}}'::jsonb WHERE key = '{ALERT_MUTE_KEY_PREFIX}a1'")).await;
        assert!(!record_security_alert(&mut pg, &event(VAULT_DELETED, ANN, "rg-mute-f", AlertSeverity::High), "").await.is_muted);
        tick_at(&mut pg, now, MailLang::En).await.unwrap();
        assert!(notices(&db).await.is_empty());
        assert_eq!(db.scalar(&format!("SELECT value->>'closed_at' {}", mutes_where("true"))).await, now.to_string());
    })
    .await;
}

#[test]
fn a_message_names_the_person_and_never_an_account_id() {
    let id = "00000000-0000-0000-0000-0000000000a1";
    for (stored, said) in [
        (json!({ "muted_by": id, "muted_by_name": "Bob Kim" }), "Bob Kim"),
        (json!({ "muted_by": id, "muted_by_name": "" }), "이름 확인 안 된 계정"),
        (json!({ "muted_by": id }), "이름 확인 안 된 계정"),
        (json!({ "muted_by": "local-azure-cli:bob@example.com" }), "bob@example.com"),
    ] {
        assert_eq!(who_muted(&stored, MailLang::Ko), said);
    }
}

const UNSAFE_STORE: &str = "cloud_security_posture_drift";

/// Records an exception for the alert about this resource.
async fn except(db: &TestDatabase, id: &str, alert: &OperationalAlertEvent, from: i64, days: i64) {
    put(db, &format!("{ALERT_MUTE_KEY_PREFIX}{id}"), &json!({
        "id": id, "account": "", "account_label": "", "kinds": [], "places": [], "name_start": "",
        "from": from, "until": from + days * 86_400, "muted_by": "bob@example.com", "ended_at": null,
        "exception": { "incident": "inc-1", "problems": [{ "alert_id": "before", "kind": alert.alert_kind,
            "path": alert.resource_id, "title": alert.title, "severity": alert.severity.as_str(), "account": "" }] },
    }))
    .await;
}

fn finding(group_name: &str, severity: AlertSeverity) -> OperationalAlertEvent {
    OperationalAlertEvent { summary: "a rule is not met".into(), ..event(UNSAFE_STORE, "", group_name, severity) }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn exceptions_keep_back_repeats_share_one_message_and_name_what_is_left() {
    std::env::set_var("FDAI_ALERT_WEBHOOK_URL", "https://relay.example.com/alerts");
    with_test_database(|db| async move {
        let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
        let now = current_unix_secs() as i64;
        let (one, two) = (finding("rg-shop-a", AlertSeverity::Medium), finding("rg-shop-b", AlertSeverity::Medium));
        except(&db, "e1", &one, now - 60, 30).await;
        except(&db, "e2", &two, now - 60, 30).await;
        for _ in 0..2 {
            tick_at(&mut pg, now, MailLang::Ko).await.unwrap();
        }
        assert_eq!(notices(&db).await, ["alert_mute_started"]);
        let texts = |kind: &str| format!("SELECT DISTINCT value->'event'->>'summary' FROM state_kv WHERE key LIKE 'runtime:alert-delivery:%' AND value->'event'->>'alert_kind' = '{kind}'");
        let started = db.query(&texts("alert_mute_started")).await;
        assert_eq!(started.len(), 1);
        assert!(started[0][0].contains("2건") && started[0][0].contains("rg-shop-a") && started[0][0].contains("bob@example.com"), "{started:?}");

        assert!(record_security_alert(&mut pg, &one, "").await.is_muted);
        assert!(!record_security_alert(&mut pg, &finding("rg-shop-a", AlertSeverity::High), "worse").await.is_muted);
        let other = OperationalAlertEvent { title: "Another rule".into(), ..finding("rg-shop-a", AlertSeverity::Medium) };
        assert!(!record_security_alert(&mut pg, &other, "other").await.is_muted);
        assert!(!record_security_alert(&mut pg, &finding("rg-shop-c", AlertSeverity::Medium), "").await.is_muted);

        let end = now + 30 * 86_400;
        for _ in 0..2 {
            tick_at(&mut pg, end, MailLang::Ko).await.unwrap();
        }
        assert_eq!(notices(&db).await, ["alert_mute_left", "alert_mute_started"]);
        let left = db.query(&texts("alert_mute_left")).await;
        assert!(left.len() == 1 && left[0][0].contains("rg-shop-a") && !left[0][0].contains("rg-shop-b"), "{left:?}");
    })
    .await;
}
