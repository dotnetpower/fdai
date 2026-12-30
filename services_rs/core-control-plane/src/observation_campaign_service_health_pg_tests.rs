// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL tests of the one alert that an Azure Service Health event has over all subscriptions.
//!
//! The alert dispatcher remembers what it sent for the whole process, so every test uses events of its own.
#![allow(clippy::expect_used, clippy::panic)]

use super::impacted::{ImpactedList, ImpactedResource};
use super::*;
use crate::test_database::{with_test_database, TestDatabase};

const DAY_ONE: &str = "2026-12-24T10:00:00Z";
const DAY_ONE_LATER: &str = "2026-12-24T10:05:00Z";
const DAY_TWO: &str = "2026-12-25T00:05:00Z";
const DAY_THREE: &str = "2026-12-26T00:05:00Z";
const A: &str = "aaaaaaaa-example";
const B: &str = "bbbbbbbb-example";
const REF: &str = "resource-group/rg-example/providers/microsoft.compute/virtualmachines/vm-example";

fn event(id: &str, event_type: &str, status: EventStatus) -> ObservedServiceHealthEvent {
    ObservedServiceHealthEvent {
        tracking_id: id.to_string(),
        event_type: event_type.to_string(),
        status,
        title: String::from("Example event"),
        event_level: None,
        impact_start_time: None,
        last_update_time: None,
        services: vec![String::from("Virtual Machines")],
        regions: vec![String::from("Korea Central")],
        region_count: 1,
    }
}

fn read(subscription: &str, events: Vec<ObservedServiceHealthEvent>) -> ServiceHealthRead {
    ServiceHealthRead { subscription_id: subscription.to_string(), events, gap: None, unparsed_events: 0 }
}

fn active(subscription: &str, id: &str) -> ServiceHealthRead {
    read(subscription, vec![event(id, "ServiceIssue", EventStatus::Active)])
}

fn over(subscription: &str, id: &str) -> ServiceHealthRead {
    read(subscription, vec![event(id, "ServiceIssue", EventStatus::Resolved)])
}

/// One resource in the first subscription.
fn listed(id: &str) -> ImpactedRead {
    let item = ImpactedResource {
        done: false,
        start: Some(String::from("2027-01-02T07:05:00Z")),
        end: None,
        resource_ref: format!("{}/{REF}", scope_for(A)),
    };
    ImpactedRead {
        complete: true,
        asked: BTreeSet::from([id.to_string()]),
        lists: BTreeMap::from([(
            (scope_for(A), id.to_string()),
            ImpactedList { total: 1, outside: 0, items: vec![item] },
        )]),
    }
}

/// Runs one cycle and returns how many messages people got.
async fn cycle(db: &TestDatabase, reads: &[ServiceHealthRead], impacted: &ImpactedRead, now: &str) -> usize {
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
    let (sent, result) = apply_service_health_reads(&mut client, reads, impacted, now).await;
    result.expect("cycle");
    sent.len()
}

async fn alerts(db: &TestDatabase) -> Vec<Value> {
    db.query("SELECT value::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' ORDER BY value->>'state', key")
        .await
        .into_iter()
        .map(|row| serde_json::from_str(&row[0]).expect("json"))
        .collect()
}

async fn acknowledge(db: &TestDatabase) {
    db.query(
        "UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\", \"acknowledged_by\": \"operator\"}' \
         WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = 'open'",
    )
    .await;
}

async fn name_subscriptions(db: &TestDatabase) {
    for (id, name) in [(A, "Example production"), (B, "Example test")] {
        db.query(&format!(
            "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) VALUES \
             ('{}', 'Resource', '{{\"type\": \"subscription\", \"name\": \"{name}\"}}', now(), now())",
            scope_for(id)
        ))
        .await;
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn one_event_in_two_subscriptions_is_one_alert_with_both_names() {
    with_test_database(|db| async move {
        name_subscriptions(&db).await;
        let reads = [active(A, "ONE-1"), active(B, "ONE-1")];
        assert_eq!(cycle(&db, &reads, &listed("ONE-1"), DAY_ONE).await, 1);
        let found = alerts(&db).await;
        assert_eq!(found.len(), 1, "{found:?}");
        let text = found[0]["observation"].as_str().expect("text");
        for expected in [
            "Subscriptions: Example ", "Example production", "Example test", "Services: Virtual Machines",
            "Regions: Korea Central", "Resources: vm-example (rg-example)",
        ] {
            assert!(text.contains(expected), "{expected} in {text}");
        }
        let affected = &found[0]["affected"];
        assert_eq!(affected["subscriptions"].as_array().expect("list").len(), 2);
        assert_eq!(affected["resource_state"], "listed");
        assert_eq!(affected["resources"][0]["ref"], json!(format!("{}/{REF}", scope_for(A))));

        // It lasts for days: nobody hears about it again, and the list still shows it as current.
        assert_eq!(cycle(&db, &reads, &listed("ONE-1"), DAY_ONE_LATER).await, 0);
        assert_eq!(cycle(&db, &reads, &listed("ONE-1"), DAY_TWO).await, 0);
        let later = alerts(&db).await;
        assert_eq!((later.len(), later[0]["detected_at"].as_str()), (1, Some(DAY_TWO)));
        assert_eq!(later[0]["first_detected_at"], DAY_ONE);

        // A read of the resources that fails keeps what Azure said before.
        assert_eq!(cycle(&db, &reads, &ImpactedRead::default(), DAY_TWO).await, 0);
        assert_eq!(alerts(&db).await[0]["affected"]["resource_count"], 1);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_alert_ends_when_the_last_subscription_recovers() {
    with_test_database(|db| async move {
        name_subscriptions(&db).await;
        let none = ImpactedRead { complete: true, asked: BTreeSet::from([String::from("END-1")]), ..ImpactedRead::default() };
        assert_eq!(cycle(&db, &[active(A, "END-1"), active(B, "END-1")], &none, DAY_ONE).await, 1);
        assert!(alerts(&db).await[0]["observation"].as_str().expect("text").contains("Resources: Azure named none"));
        assert_eq!(cycle(&db, &[over(A, "END-1"), active(B, "END-1")], &none, DAY_ONE_LATER).await, 0);
        let part = alerts(&db).await;
        assert_eq!((part.len(), part[0]["state"].as_str()), (1, Some("open")));
        assert_eq!(part[0]["affected"]["subscriptions"], json!([scope_for(B)]));
        assert_eq!(part[0]["affected"]["ended_subscriptions"], json!([scope_for(A)]));

        // A failed read proves nothing about an end.
        let failed = ServiceHealthRead { gap: Some("read_failed"), ..over(B, "END-1") };
        assert_eq!(cycle(&db, &[over(A, "END-1"), failed], &none, DAY_ONE_LATER).await, 0);
        assert_eq!(alerts(&db).await[0]["state"], "open");
        // Neither does an event that Azure does not list any more.
        assert_eq!(cycle(&db, &[read(A, vec![]), read(B, vec![])], &none, DAY_ONE_LATER).await, 0);
        assert_eq!(alerts(&db).await[0]["state"], "open");

        assert_eq!(cycle(&db, &[over(A, "END-1"), over(B, "END-1")], &none, DAY_TWO).await, 0);
        let ended = alerts(&db).await;
        assert_eq!((ended.len(), ended[0]["state"].as_str()), (1, Some("resolved")));

        // The same event begins again: people hear about it, once.
        assert_eq!(cycle(&db, &[active(A, "END-1"), active(B, "END-1")], &none, DAY_THREE).await, 1);
        assert_eq!(cycle(&db, &[active(A, "END-1"), active(B, "END-1")], &none, DAY_THREE).await, 0);
        assert_eq!(alerts(&db).await.iter().filter(|alert| alert["state"] == "open").count(), 1);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn another_subscription_opens_only_an_alert_that_somebody_checked() {
    with_test_database(|db| async move {
        let none = ImpactedRead::default();
        assert_eq!(cycle(&db, &[active(A, "JOIN-1"), read(B, vec![])], &none, DAY_ONE).await, 1);
        let text = alerts(&db).await[0]["observation"].as_str().expect("text").to_string();
        assert!(text.contains("Subscriptions: subscription aaaaaaaa"), "{text}");
        assert!(text.contains("Resources: the list could not be read"), "{text}");
        assert_eq!(cycle(&db, &[active(A, "JOIN-1"), active(B, "JOIN-1")], &none, DAY_ONE_LATER).await, 0);
        assert_eq!(alerts(&db).await[0]["affected"]["subscriptions"].as_array().map(Vec::len), Some(2));

        assert_eq!(cycle(&db, &[active(A, "JOIN-2"), read(B, vec![])], &none, DAY_ONE).await, 1);
        acknowledge(&db).await;
        assert_eq!(cycle(&db, &[active(A, "JOIN-2")], &none, DAY_TWO).await, 0, "a new day changes no decision");
        assert!(alerts(&db).await.iter().all(|alert| alert["state"] == "acknowledged"));
        let both = [active(A, "JOIN-2"), active(B, "JOIN-2")];
        assert_eq!(cycle(&db, &both, &none, DAY_TWO).await, 1);
        let open: Vec<_> = alerts(&db).await.into_iter().filter(|alert| alert["state"] == "open").collect();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0]["earlier_decision"]["by"], "operator");
        assert_eq!(open[0]["first_detected_at"], DAY_ONE);
        assert_eq!(cycle(&db, &both, &none, DAY_TWO).await, 0);

        // It leaves and comes back while somebody has it checked: no news.
        acknowledge(&db).await;
        assert_eq!(cycle(&db, &[active(A, "JOIN-2"), over(B, "JOIN-2")], &none, DAY_TWO).await, 0);
        assert_eq!(cycle(&db, &both, &none, DAY_TWO).await, 0);
        assert!(alerts(&db).await.iter().all(|alert| alert["state"] == "acknowledged"));
    })
    .await;
}

/// The records and alerts that a version with one alert per subscription left behind.
async fn older_version(db: &TestDatabase, id: &str) {
    for (subscription, state, began) in [(A, "acknowledged", DAY_ONE), (B, "open", "2026-12-23T10:00:00Z")] {
        let scope = scope_for(subscription);
        let resource = node_id(&scope, id);
        let alert_id = whole_alert_id(ALERT_SOURCE, OUTAGE_ALERT_KIND, &resource);
        let alert = json!({
            "alert_id": alert_id, "source_table": ALERT_SOURCE, "category": OUTAGE_ALERT_KIND, "state": state,
            "vector": "Azure Service Health ServiceIssue: Example event", "observation": "old text",
            "resource_ref": resource, "detected_at": DAY_ONE, "first_detected_at": began,
        });
        let observed = [event(id, "ServiceIssue", EventStatus::Active)];
        let record = advance_service_health_state(&ServiceHealthState::default(), &scope, &observed, None, DAY_ONE).state;
        for (key, value) in [
            (format!("runtime:operational-alert:{alert_id}"), alert),
            (format!("{STATE_KEY_PREFIX}{scope}"), serde_json::to_value(&record).expect("record")),
        ] {
            db.query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ('{key}', {}::jsonb, now())",
                pg_quote_literal(&value.to_string())
            ))
            .await;
        }
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_update_joins_old_alerts_without_a_message_and_keeps_the_decision() {
    with_test_database(|db| async move {
        older_version(&db, "OLD-1").await;
        let reads = [active(A, "OLD-1"), active(B, "OLD-1")];
        for now in [DAY_ONE_LATER, DAY_TWO] {
            assert_eq!(cycle(&db, &reads, &listed("OLD-1"), now).await, 0);
            let found = alerts(&db).await;
            assert_eq!(found.len(), 2);
            assert_eq!(found[0]["state"], "acknowledged");
            assert_eq!(found[0]["affected"]["subscriptions"].as_array().map(Vec::len), Some(2));
            assert_eq!(found[1]["state"], "resolved", "the second alert of the same event is over");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_changed_kind_replaces_the_alert_and_a_removed_one_stays_away() {
    with_test_database(|db| async move {
        let none = ImpactedRead::default();
        assert_eq!(cycle(&db, &[active(A, "KIND-1")], &none, DAY_ONE).await, 1);
        let advisory = [read(A, vec![event("KIND-1", "SecurityAdvisory", EventStatus::Active)])];
        let empty = ImpactedRead { complete: true, asked: BTreeSet::from([String::from("KIND-1")]), ..ImpactedRead::default() };
        assert_eq!(cycle(&db, &advisory, &empty, DAY_ONE_LATER).await, 1);
        let found = alerts(&db).await;
        assert_eq!((found[0]["state"].as_str(), found[0]["category"].as_str()), (Some("open"), Some("service_health_security_advisory")));
        assert_eq!(found[0]["affected"]["resource_state"], "restricted");
        assert_eq!((found[1]["state"].as_str(), found[1]["category"].as_str()), (Some("resolved"), Some(OUTAGE_ALERT_KIND)));
        db.query("DELETE FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await;
        assert_eq!(cycle(&db, &advisory, &empty, DAY_TWO).await, 0);
        assert!(alerts(&db).await.is_empty());
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_scope_that_is_no_longer_watched_holds_no_alert_open() {
    with_test_database(|db| async move {
        let none = ImpactedRead::default();
        assert_eq!(cycle(&db, &[active(A, "GONE-1"), active(B, "GONE-1")], &none, DAY_ONE).await, 1);
        assert_eq!(cycle(&db, &[over(A, "GONE-1")], &none, DAY_ONE_LATER).await, 0);
        assert_eq!(alerts(&db).await[0]["state"], "open", "the other subscription may only be late");
        assert_eq!(cycle(&db, &[over(A, "GONE-1")], &none, DAY_THREE).await, 0);
        assert_eq!(alerts(&db).await[0]["state"], "resolved");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_record_that_cannot_be_read_is_kept_and_ends_nothing() {
    with_test_database(|db| async move {
        let none = ImpactedRead::default();
        assert_eq!(cycle(&db, &[active(A, "BAD-1"), active(B, "BAD-1")], &none, DAY_ONE).await, 1);
        let key = format!("{STATE_KEY_PREFIX}{}", scope_for(B));
        db.query(&format!("UPDATE state_kv SET value = '[]' WHERE key = '{key}'")).await;
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        let reads = [over(A, "BAD-1"), over(B, "BAD-1")];
        let (sent, result) = apply_service_health_reads(&mut client, &reads, &none, DAY_ONE_LATER).await;
        assert!(sent.is_empty());
        assert_eq!(result, Err(String::from("state_unreadable")));
        assert_eq!(db.scalar(&format!("SELECT value::text FROM state_kv WHERE key = '{key}'")).await, "[]");
        assert_eq!(alerts(&db).await[0]["state"], "open");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_alert_that_cannot_be_stored_or_ended_is_tried_again() {
    with_test_database(|db| async move {
        let none = ImpactedRead::default();
        let block = "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
                       IF NEW.key LIKE 'runtime:operational-alert:%' THEN RAISE EXCEPTION 'secret-value'; END IF; \
                       RETURN NEW; END $$; \
                     CREATE TRIGGER refuse BEFORE INSERT OR UPDATE ON state_kv FOR EACH ROW EXECUTE FUNCTION refuse();";
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        db.query(block).await;
        let reads = [active(A, "TRY-1")];
        let (_, result) = apply_service_health_reads(&mut client, &reads, &none, DAY_ONE).await;
        assert!(result.is_err_and(|reason| !reason.contains("secret-value")));
        db.query("ALTER TABLE state_kv DISABLE TRIGGER refuse").await;
        cycle(&db, &reads, &none, DAY_ONE_LATER).await;
        assert_eq!(alerts(&db).await.len(), 1, "the next cycle stores it");

        db.query("ALTER TABLE state_kv ENABLE TRIGGER refuse").await;
        let ended = [over(A, "TRY-1")];
        let (_, result) = apply_service_health_reads(&mut client, &ended, &none, DAY_TWO).await;
        assert!(result.is_err_and(|reason| reason.starts_with("alert_resolve_failed:")));
        db.query("ALTER TABLE state_kv DISABLE TRIGGER refuse").await;
        cycle(&db, &ended, &none, DAY_TWO).await;
        assert_eq!(alerts(&db).await[0]["state"], "resolved");
    })
    .await;
}
