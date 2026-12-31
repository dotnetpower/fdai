// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::unwrap_used)]

use super::super::alert_mutes::{end_alert_mute, fetch_alert_mutes};
use super::*;

const SCOPE: &str = "scope-0000000000000001";
const BY: Person<'static> = ("bob-id", "Bob Kim");

fn store(group: &str) -> String {
    format!("{SCOPE}/resource-group/{group}/providers/microsoft.storage/storageaccounts/s")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_exception_keeps_back_only_its_own_problem_can_be_replaced_and_ended_and_never_returns() {
    let graph = crate::repos::test_graph::TestGraph::create("incident_exceptions", &[], &[]).await;
    let mut sql = format!(
        "DROP TABLE IF EXISTS ontology_resource, state_kv, operator_incident_projection; \
         CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
         CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now()); \
         CREATE TABLE operator_incident_projection (correlation_id text, canonical_incident_id text, canonical_incident_number text, \
           history jsonb, last_seq bigint); \
         INSERT INTO ontology_resource VALUES ('{SCOPE}/resource-group/rg-live', 'Resource', \
           '{{\"type\": \"resource-group\", \"properties\": {{\"tags\": {{\"env\": \"prod\"}}}}}}');"
    );
    let rule = "object-storage.https-only.required";
    for (id, group, rule, sources) in [
        ("inc-a", "rg-a", rule, json!([])),
        ("inc-live", "rg-live", rule, json!([])),
        ("inc-down", "rg-a", "fdai.alert.resource_health_outage", json!(["down"])),
        ("inc-none", "rg-none", rule, json!([])),
    ] {
        let history = json!([{ "entry": { "target_ref": store(group), "rule_id": rule, "source_alert_ids": sources } }]);
        sql += &format!("INSERT INTO operator_incident_projection VALUES ('{id}', '{id}-uuid', '{id}-1', '{history}', 1);");
    }
    for (id, kind, group, vector, observation) in [
        ("a1", "forseti_opa_violation", "rg-a", rule, format!("{rule} - s (https_only_disabled)")),
        ("a2", "forseti_opa_violation", "rg-a", "object-storage.soft-delete-blob", "object-storage.soft-delete-blob - s".into()),
        ("a3", "forseti_opa_violation", "rg-live", rule, format!("{rule} - s (https_only_disabled)")),
        ("down", "resource_health_outage", "rg-a", "Azure Resource Health: unplanned outage", "it is down".into()),
    ] {
        let alert = json!({ "alert_id": id, "category": kind, "resource": store(group), "vector": vector, "severity": "high", "observation": observation });
        sql += &format!("INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', '{alert}');");
    }
    graph.run(&sql).await;
    let db = &graph.writable();

    for (incident, why) in [("inc-live", "production"), ("inc-down", "must_be_told"), ("inc-none", "no_alert"), ("x' OR '1'='1", "no_alert")] {
        assert_eq!(mute_excepted_incident(db, incident, 30, incident, BY).await, json!({ "muted": 0, "why": why }), "{incident}");
    }
    let first = mute_excepted_incident(db, "inc-a-1", 30, "k1", BY).await;
    assert_eq!((&first["muted"], &first["told"]), (&json!(1), &json!(0)), "{first}");
    assert!((first["until"].as_i64().unwrap() - now() - 30 * DAY).abs() < 60);
    let all = read_exceptions(db).await.unwrap();
    let made = &all[&exception_id("k1")];
    assert_eq!(made["exception"]["problems"][0]["alert_id"], "a1");
    assert_eq!(made["exception"]["problems"].as_array().unwrap().len(), 1);
    let read = fdai_domain_core::alert_mute::AlertMute::read(made).unwrap();
    assert!(read.is_exception() && read.is_on(now()));

    // Sent twice, then replaced by a shorter one.
    assert_eq!(mute_excepted_incident(db, "inc-a", 30, "k1", BY).await["mute_id"], first["mute_id"]);
    let second = mute_excepted_incident(db, "inc-a", 7, "k2", BY).await;
    let mutes = fetch_alert_mutes(db).await;
    let on: Vec<&Value> = mutes["mutes"].as_array().unwrap().iter().filter(|mute| mute["is_on"] == true).collect();
    assert!(on.len() == 1 && on[0]["id"] == second["mute_id"] && on[0]["muted_by_name"] == "Bob Kim", "{mutes}");

    let recorded = |key: &str| json!({ "ttl_days": 7, "mute_id": exception_id(key), "recorded_at": "2026-12-31T00:00:00Z" });
    let all = read_exceptions(db).await;
    assert_eq!(exception_shown(&recorded("k2"), all.as_ref())["alerts"], "muted");
    assert_eq!(exception_shown(&recorded("k1"), all.as_ref()), Value::Null);
    // One from before this step existed: it is shown for its days and says that the alerts come.
    let old = json!({ "ttl_days": 36_500, "mute_id": "0", "recorded_at": "2026-12-31T00:00:00Z" });
    assert_eq!(exception_shown(&old, all.as_ref())["alerts"], "told");
    assert_eq!(exception_shown(&json!({ "ttl_days": 1, "mute_id": "0", "recorded_at": "2026-01-01T00:00:00Z" }), all.as_ref()), Value::Null);

    // Ended by a person. The same request again does not turn it on.
    let (code, _) = end_alert_mute(db, second["mute_id"].as_str().unwrap(), BY).await;
    assert_eq!(code, 200);
    assert_eq!(mute_excepted_incident(db, "inc-a", 7, "k2", BY).await["muted"], 0);
    assert_eq!(exception_shown(&recorded("k2"), read_exceptions(db).await.as_ref()), Value::Null);
    graph.remove().await;
}
