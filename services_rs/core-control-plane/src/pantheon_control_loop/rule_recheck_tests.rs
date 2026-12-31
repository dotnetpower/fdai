// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1
#![allow(clippy::expect_used)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use std::sync::atomic::AtomicUsize;

async fn ask(db: &TestDatabase, at: &str, rules: &[&str]) {
    for rule in rules {
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES ('{REQUEST_KEY_PREFIX}{rule}', '{}'::jsonb) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
            json!({ "rule_id": rule, "requested_at": at })
        ))
        .await;
    }
}

async fn answer(db: &TestDatabase, rule: &str) -> Value {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = '{ANSWER_KEY_PREFIX}{rule}'");
    serde_json::from_str(&db.scalar(&sql).await).expect("answer")
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_request_is_answered_once_from_a_new_read_and_never_guessed() {
    with_test_database(|db| async move {
        let dsn = db.dsn.clone();
        db.query(
            "INSERT INTO ontology_resource (id, object_type, properties) \
             SELECT 'subscription/s/' || n, 'Resource', '{}' FROM unnest(ARRAY['a', 'b', 'c']) n",
        )
        .await;
        db.query(
            "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at) VALUES \
             ('tls', 'subscription/s/a', 'high', 'open', NOW()), ('tls', 'subscription/s/b', 'high', 'open', NOW()), \
             ('other', 'subscription/s/c', 'high', 'open', NOW())",
        )
        .await;
        let checks = AtomicUsize::new(0);
        // The new check sees that one of the two resources was fixed.
        let check = || async {
            checks.fetch_add(1, Ordering::SeqCst);
            db.query("UPDATE ontology_finding SET state = 'resolved' WHERE resource_ref = 'subscription/s/a'").await;
            let rows = [(String::from("tls"), String::from("subscription/s/a"), "compliant")];
            for sql in super::super::part2_forseti_evaluate_with_opa::outcome_upsert_sqls(&rows, &format_utc_rfc3339_now()) {
                db.query(&sql).await;
            }
            Ok(())
        };
        let asked_for = Mutex::new(Vec::new());
        let read = |resources: Vec<String>| {
            asked_for.lock().expect("lock").extend(resources);
            async { Ok(1) }
        };

        assert_eq!(answer_requests(&dsn, read, check).await, Ok(0));
        ask(&db, "2026-01-01T00:00:00Z", &["tls", "off", "sub-shield.ap-01"]).await;
        assert_eq!(answer_requests(&dsn, read, check).await, Ok(3));
        let mut resources = asked_for.lock().expect("lock").clone();
        resources.sort();
        assert_eq!(resources, ["subscription/s/a", "subscription/s/b"]);
        let tls = answer(&db, "tls").await;
        assert_eq!(tls["state"], "checked");
        assert_eq!([&tls["violated"], &tls["compliant"], &tls["settings_not_read"]], [&json!(1), &json!(1), &json!(1)]);
        assert_eq!(tls["requested_at"], "2026-01-01T00:00:00Z");
        assert_eq!(answer(&db, "off").await["reason"], "nothing_to_judge");
        assert_eq!(answer(&db, "sub-shield.ap-01").await["state"], "read_again");
        // The same requests are not answered twice.
        assert_eq!(answer_requests(&dsn, read, check).await, Ok(0));
        assert_eq!(checks.load(Ordering::SeqCst), 1);

        // Without Azure nothing is judged, because the stored inventory would only repeat the old result.
        ask(&db, "2026-01-02T00:00:00Z", &["tls"]).await;
        let failed = |_: Vec<String>| async { Err(String::from("HTTP 403")) };
        assert_eq!(answer_requests(&dsn, failed, check).await, Ok(1));
        let tls = answer(&db, "tls").await;
        assert_eq!([&tls["state"], &tls["reason"], &tls["violated"]], [&json!("not_checked"), &json!("azure_not_read"), &Value::Null]);
        assert_eq!(checks.load(Ordering::SeqCst), 1);

        ask(&db, "2026-01-03T00:00:00Z", &["tls"]).await;
        let no_engine = || async { Err(String::from("opa_binary_unavailable_abstain")) };
        assert_eq!(answer_requests(&dsn, read, no_engine).await, Ok(1));
        assert_eq!(answer(&db, "tls").await["reason"], "rules_not_checked");
    })
    .await;
}
