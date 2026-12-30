// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL tests for the incidents that evidence opens and that rule violations no longer do.
#![allow(clippy::expect_used, clippy::panic)]

use super::canonical_incident_projection::build_incident_envelopes_from_db;
use super::*;
use crate::operational_alert_dispatcher::{
    build_operational_alert_persist_sql, build_operational_alert_resolve_sql, AlertSeverity,
    OperationalAlertEvent,
};
use crate::test_database::{with_test_database, TestDatabase};

const NOW: &str = "2026-12-20T12:00:00Z";

/// Stores events in the audit chain the way Saga does.
async fn audit(db: &TestDatabase, events: &[(String, Value)]) {
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
    for (correlation, payload) in events {
        let kind = payload["action_kind"].as_str().expect("kind").to_string();
        client.simple_query("BEGIN").await.expect("begin");
        append_chained_audit_entry(
            &mut client, &new_audit_event_id(), correlation, "Forseti", &kind, "shadow",
            &payload.to_string(),
        )
        .await
        .expect("append");
        client.simple_query("COMMIT").await.expect("commit");
    }
}

/// Runs one pass, stores its events, and returns `(correlation_id, kind, to_state)` of each.
async fn pass(db: &TestDatabase) -> Vec<(String, String, String)> {
    let envelopes = build_incident_envelopes_from_db(&db.dsn, NOW).await.expect("pass");
    let events: Vec<_> =
        envelopes.into_iter().map(|envelope| (envelope.correlation_id, envelope.payload)).collect();
    audit(db, &events).await;
    let text = |payload: &Value, field: &str| payload[field].as_str().unwrap_or("").to_string();
    events
        .iter()
        .map(|(id, payload)| (id.clone(), text(payload, "kind"), text(payload, "to_state")))
        .collect()
}

async fn finding(db: &TestDatabase, rule: &str, resource: &str, state: &str, category: &str) {
    db.query(&format!(
        "INSERT INTO ontology_resource (id, object_type) VALUES ('{resource}', 'Resource') \
         ON CONFLICT (id) DO NOTHING"
    ))
    .await;
    db.query(&format!(
        "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) \
         VALUES ('{rule}', '{resource}', 'high', '{state}', now(), \
                 '{{\"category\": \"{category}\"}}')"
    ))
    .await;
}

fn rule_incident(name: &str, rule: &str) -> (String, Value) {
    let payload = json!({
        "kind": "incident.open", "action_kind": "incident.open", "state": "open",
        "incident_id": format!("inc-{name}"), "incident_number": format!("INC-{name}"),
        "opened_at": NOW, "rule_id": rule, "scope_key": "scope-a", "severity": "high",
    });
    (format!("inc-corr-{name}"), payload)
}

async fn alert(db: &TestDatabase, id: &str, kind: &str, resource: &str, seen: &str) {
    let event = OperationalAlertEvent {
        source: String::from("test"),
        alert_kind: kind.to_string(),
        severity: AlertSeverity::High,
        subscription_id: String::from("scope-a"),
        resource_id: resource.to_string(),
        title: String::from("title"),
        summary: String::from("summary"),
        recommended_guard: None,
        evidence_digest: String::from("digest"),
        observed_at: seen.to_string(),
    };
    db.query(&build_operational_alert_persist_sql(id, &event)).await;
}

async fn state_of(db: &TestDatabase, correlation: &str) -> String {
    db.scalar(&format!(
        "SELECT projected_state FROM operator_incident_projection \
         WHERE correlation_id = '{correlation}' AND valid_to_seq IS NULL"
    ))
    .await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn rule_violations_open_no_incident_and_old_ones_become_findings() {
    with_test_database(|db| async move {
        finding(&db, "rule-a", "scope-a/vm-1", "open", "security").await;
        assert!(pass(&db).await.is_empty(), "a violated rule is not an incident");

        finding(&db, "rule-b", "scope-a/vm-1", "resolved", "").await;
        audit(
            &db,
            &[
                rule_incident("a", "rule-a"),
                rule_incident("worked", "rule-a"),
                rule_incident("verified", "rule-b"),
            ],
        )
        .await;
        for name in ["worked", "verified"] {
            db.query(&format!(
                "INSERT INTO state_kv (key, value) VALUES \
                 ('console_v1:operations:intervention:{name}:1', '{{\"correlation_id\": \"INC-{name}\"}}')"
            ))
            .await;
        }
        assert_eq!(pass(&db).await.len(), 2);
        assert_eq!(state_of(&db, "inc-corr-a").await, "closed");
        assert_eq!(state_of(&db, "inc-corr-worked").await, "open");
        assert_eq!(state_of(&db, "inc-corr-verified").await, "resolved");
        assert!(pass(&db).await.is_empty(), "the second pass changes nothing");
        let open = db.scalar("SELECT count(*) FROM ontology_finding WHERE state = 'open'").await;
        assert_eq!(open, "1", "the finding stays open");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_outage_opens_one_incident_that_ends_with_it_and_comes_back_with_the_next() {
    with_test_database(|db| async move {
        alert(&db, "a1", "resource_health_outage", "scope-a/vm-1", "2026-12-20T11:00:00Z").await;
        alert(&db, "a2", "resource_health_outage", "scope-a/vm-2", "2026-12-20T11:00:00Z").await;
        alert(&db, "a3", "resource_health_unavailable", "scope-a/vm-3", "2026-12-20T11:00:00Z").await;
        let opened = pass(&db).await;
        assert_eq!(opened.len(), 1);
        let first = opened[0].0.clone();
        assert!(pass(&db).await.is_empty(), "an open incident is not opened again");

        let resolve = |id: &str| build_operational_alert_resolve_sql(id, NOW).expect("sql");
        db.query(&resolve("a1")).await;
        assert!(pass(&db).await.is_empty(), "one machine is still down");
        db.query(&resolve("a2")).await;
        assert_eq!(pass(&db).await[0].2, "resolved");
        assert_eq!(state_of(&db, &first).await, "resolved");
        assert!(pass(&db).await.is_empty());

        // The audit rows carry the real time, so the next outage must lie after it.
        alert(&db, "a1", "resource_health_outage", "scope-a/vm-1", "2999-01-01T00:00:00Z").await;
        let again = pass(&db).await;
        assert_eq!(again.len(), 1);
        assert_ne!(again[0].0, first);
    })
    .await;
}

/// Stores an Azure request with a caller, or an observed power state.
async fn power_record(db: &TestDatabase, machine: &str, operation: &str, at: &str) {
    let (operation, status, properties) = if operation.starts_with("PowerState/") {
        let state = json!({"code": operation});
        let view = json!({"extended": {"instanceView": {"powerState": state}}});
        ("azure.resource_graph.observe", "Observed", json!({"properties": {"properties": view}}))
    } else {
        (operation, "Started", json!({"caller": "caller-1"}))
    };
    let id = format!("{machine}-{operation}-{at}");
    let digest = format!("sha256:{}", sha256_hex(id.as_bytes()));
    db.query(&format!(
        "INSERT INTO inventory_observation_journal (observation_id, content_digest, schema_version, \
           idempotency_key, subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
           properties, property_mask, properties_complete, links_complete, tombstone_confirmed, \
           scope_ref, operation, operation_status, source_identity, source_event_id, source_revision, \
           effective_at, observed_at, evidence_cutoff, recorded_at, projection_mode, ingested_at) \
         VALUES ('{digest}', '{digest}', '1.0.0', '{id}', 'object', 'partial', 'upsert', \
           '{machine}', 'compute.vm', '{properties}'::jsonb, ARRAY[]::text[], false, false, false, \
           'scope-a', '{operation}', '{status}', 'test', '{id}', 'live', \
           '{at}', '{at}', '{at}', '{at}', 'shadow', '{at}')"
    ))
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_requested_power_change_opens_no_incident_and_a_real_outage_does() {
    with_test_database(|db| async move {
        const STOP: &str = "Microsoft.Compute/virtualMachines/deallocate/action";
        const START: &str = "Microsoft.Compute/virtualMachines/start/action";
        let vm = |name: &str| format!("scope-a/providers/microsoft.compute/virtualmachines/{name}");
        let outage = "resource_health_outage";

        // Stopped as asked, and stopped and started a moment ago.
        alert(&db, "stopped", outage, &vm("stopped"), "2026-12-20T11:00:00Z").await;
        power_record(&db, &vm("stopped"), STOP, "2026-12-20T11:00:50Z").await;
        alert(&db, "cycled", outage, &vm("cycled"), "2026-12-20T11:55:00Z").await;
        power_record(&db, &vm("cycled"), STOP, "2026-12-20T11:54:05Z").await;
        power_record(&db, &vm("cycled"), START, "2026-12-20T11:54:30Z").await;
        // Switched itself off, and a stop request confirmed it.
        alert(&db, "idle", outage, &vm("idle"), "2026-12-20T11:40:00Z").await;
        power_record(&db, &vm("idle"), "PowerState/stopped", "2026-12-20T11:41:10Z").await;
        power_record(&db, &vm("idle"), STOP, "2026-12-20T11:43:50Z").await;
        // Too new: the record of a request can still arrive.
        alert(&db, "new", outage, &vm("new"), "2026-12-20T11:58:00Z").await;
        assert!(pass(&db).await.is_empty());

        // One machine went down by itself and is back already. Another did not come back.
        alert(&db, "short", outage, &vm("short"), "2026-12-20T11:45:00Z").await;
        power_record(&db, &vm("short"), "PowerState/running", "2026-12-20T09:00:00Z").await;
        db.query(&build_operational_alert_resolve_sql("short", NOW).expect("sql")).await;
        alert(&db, "stuck", outage, &vm("stuck"), "2026-12-20T11:20:00Z").await;
        power_record(&db, &vm("stuck"), STOP, "2026-12-20T11:19:30Z").await;
        power_record(&db, &vm("stuck"), START, "2026-12-20T11:20:30Z").await;
        alert(&db, "stuck", outage, &vm("stuck"), "2026-12-20T11:50:00Z").await;
        let envelopes = build_incident_envelopes_from_db(&db.dsn, NOW).await.expect("pass");
        assert_eq!(envelopes.len(), 1, "one incident for the subscription");
        assert_eq!(envelopes[0].payload["source_alert_ids"].as_array().map(Vec::len), Some(2));
        for id in ["short", "stuck"] {
            assert!(envelopes[0].payload["source_alert_ids"].to_string().contains(id), "{id}");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_lasting_outage_keeps_its_start_and_does_not_undo_a_person() {
    with_test_database(|db| async move {
        alert(&db, "a1", "service_health_outage", "scope-a/issue", "2020-01-01T00:00:00Z").await;
        let incident = pass(&db).await[0].0.clone();
        db.query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES \
             ('console_v1:operations:intervention:x:1', \
              '{{\"correlation_id\": \"{incident}\", \"target_status\": \"resolved\"}}', now())"
        ))
        .await;
        // Azure still reports the outage: the alert is seen again and keeps its start.
        alert(&db, "a1", "service_health_outage", "scope-a/issue", "2999-01-01T00:00:00Z").await;
        let start = db
            .scalar(
                "SELECT value->>'first_detected_at' FROM state_kv \
                 WHERE key = 'runtime:operational-alert:a1'",
            )
            .await;
        assert_eq!(start, "2020-01-01T00:00:00Z");
        assert!(pass(&db).await.is_empty());
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_weaker_defender_alert_needs_a_vulnerability_on_the_same_resource() {
    with_test_database(|db| async move {
        let seen = "2026-12-20T11:00:00Z";
        alert(&db, "d1", "defender_security_signal", "scope-a/VM-1", seen).await;
        finding(&db, "rule-tags", "scope-a/vm-1", "open", "config_drift").await;
        finding(&db, "rule-ssh", "scope-a/vm-2", "open", "security").await;
        assert!(pass(&db).await.is_empty());
        finding(&db, "rule-ssh", "scope-a/vm-1", "open", "security").await;
        assert_eq!(pass(&db).await.len(), 1);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_promoted_sign_opens_one_incident_that_a_person_can_close() {
    with_test_database(|db| async move {
        let seen = "2026-12-20T11:00:00Z";
        alert(&db, "s1", "fdai.mon.al-14", "scope-a/kv-1", seen).await;
        assert!(pass(&db).await.is_empty(), "a sign is not an incident");
        // What the Console stores when a person promotes the alert.
        db.query(
            "UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\", \
               \"acknowledged_at\": \"2026-12-20T11:30:00Z\", \"disposition\": \"promoted\", \
               \"disposition_class\": \"security\", \"disposition_reason\": \"not planned\"}' \
             WHERE key = 'runtime:operational-alert:s1'",
        )
        .await;
        // The alert fires again before the pass runs, and keeps the decision.
        alert(&db, "s1", "fdai.mon.al-14", "scope-a/kv-1", "2026-12-20T11:31:00Z").await;
        let opened = pass(&db).await;
        assert_eq!(opened.len(), 1);
        let incident = opened[0].0.clone();
        assert_eq!(state_of(&db, &incident).await, "open");
        let class = db
            .scalar(&format!(
                "SELECT history->0->'entry'->>'incident_class' FROM operator_incident_projection \
                 WHERE correlation_id = '{incident}' AND valid_to_seq IS NULL"
            ))
            .await;
        assert_eq!(class, "security");
        assert!(pass(&db).await.is_empty());
        db.query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES \
             ('console_v1:operations:intervention:x:1', \
              '{{\"correlation_id\": \"{incident}\", \"target_status\": \"closed\"}}', now())"
        ))
        .await;
        alert(&db, "s1", "fdai.mon.al-14", "scope-a/kv-1", "2026-12-20T11:40:00Z").await;
        assert!(pass(&db).await.is_empty(), "a closed incident stays closed");
    })
    .await;
}
