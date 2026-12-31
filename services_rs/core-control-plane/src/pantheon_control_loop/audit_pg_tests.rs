// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL tests for the audit chain and the current-finding projection.
#![allow(clippy::expect_used, clippy::panic)]

use super::part2_forseti_evaluate_with_opa::{coverage_pct, upsert_current_finding};
use super::*;
use crate::test_database::with_test_database;

#[test]
fn abstained_checks_are_not_covered() {
    assert_eq!(coverage_pct(0, 0), 0.0);
    assert_eq!(coverage_pct(9, 10), 90.0);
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

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_pass_over_changed_resources_leaves_the_counts_of_the_full_pass_alone() {
    let Some(opa) = resolve_opa_binary() else { return };
    let policies = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies");
    with_test_database(|db| async move {
        let database = |name: &str| format!("s/resource-group/rg/providers/microsoft.sql/servers/x/databases/{name}");
        let (master, orders) = (database("master"), database("orders"));
        let rules = json!({ "rules": [{
            "id": "sql-database.zone-redundant", "resource_type": "sql-database", "severity": "high", "origin": "active",
            "check_logic": { "kind": "rego", "reference": "policies/sql_database/zone_redundant.rego" }
        }] });
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES ('operator-projection:workflow:rule.list', '{rules}')"
        ))
        .await;
        for (id, kind) in [(&master, "sql-database"), (&orders, "sql-database"), (&String::from("pod"), "kubernetes.pod")] {
            let properties = json!({ "name": id, "type": kind, "properties": { "properties": { "zoneRedundant": false } } });
            db.query(&format!(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', 'Resource', '{properties}')"
            ))
            .await;
        }
        // An earlier version judged the system database.
        db.query(&format!(
            "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) VALUES \
               ('sql-database.zone-redundant', '{master}', 'high', 'open', \
                '{{\"evaluator\":\"fdai.pantheon.forseti.t0_opa\"}}', NOW())"
        ))
        .await;
        let health = "SELECT value->>'resources_scanned', value->>'open_findings' FROM state_kv \
             WHERE key = 'observation-campaign:source:rules'";
        let dsn = db.dsn.clone();
        let changed = BTreeSet::from([orders.clone()]);
        let nothing = BTreeSet::from([String::from("s/none")]);
        let run = |filter| forseti_evaluate_with_opa(&dsn, Some(&opa), &policies, filter, "2026-12-26T00:00:00Z");

        run(Some(&changed)).await.expect("partial pass");
        assert!(db.query(health).await.is_empty());
        let report = run(None).await.expect("full pass");
        assert_eq!((report.resources_evaluated, report.open_findings, report.newly_resolved), (1, 1, 1));
        assert_eq!(db.query(health).await, [["1", "1"]]);
        run(Some(&nothing)).await.expect("partial pass");
        assert_eq!(db.query(health).await, [["1", "1"]]);
        let states = "SELECT regexp_replace(resource_ref, '.*/', ''), state, coalesce(details->>'resolved_reason', '') \
             FROM ontology_finding ORDER BY 1";
        assert_eq!(db.query(states).await, [["master", "resolved", RULE_DOES_NOT_APPLY], ["orders", "open", ""]]);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_open_finding_tells_the_reason_of_the_latest_pass() {
    let Some(opa) = resolve_opa_binary() else { return };
    let policies = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies");
    with_test_database(|db| async move {
        let rule = "resource-group.cost-center-tag.required";
        let rules = json!({ "rules": [{
            "id": rule, "resource_type": "resource-group", "severity": "low", "origin": "active",
            "check_logic": { "kind": "rego", "reference": "policies/resource_group/cost_center_tag_required.rego" }
        }] });
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES ('operator-projection:workflow:rule.list', '{rules}')"
        ))
        .await;
        for id in ["s/resource-group/old", "s/resource-group/new"] {
            let properties = json!({ "name": id, "type": "resource-group", "properties": { "tags": {} } });
            db.query(&format!(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', 'Resource', '{properties}')"
            ))
            .await;
        }
        // An earlier evaluator named the tag differently.
        db.query(&format!(
            "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) VALUES \
               ('{rule}', 's/resource-group/old', 'low', 'open', \
                '{{\"evaluator\":\"fdai.delivery.rule_evaluator\",\"reason\":\"missing_required_tag:cost-center\"}}', \
                '2026-11-29T00:00:00Z')"
        ))
        .await;
        let id = "SELECT id::text FROM ontology_finding WHERE resource_ref = 's/resource-group/old'";
        let before = db.scalar(id).await;
        let run = || forseti_evaluate_with_opa(&db.dsn, Some(&opa), &policies, None, "2026-12-26T00:00:00Z");
        let report = run().await.expect("first pass");
        assert_eq!((report.open_findings, report.newly_opened, report.newly_resolved), (2, 1, 0));
        assert_eq!(db.scalar(id).await, before);
        let rows = "SELECT regexp_replace(resource_ref, '.*/', ''), state, details->>'reason', \
             (detected_at < '2026-12-01')::text FROM ontology_finding ORDER BY 1";
        let expected = [
            ["new", "open", "missing_required_tag:cost_center", "false"],
            ["old", "open", "missing_required_tag:cost_center", "true"],
        ];
        assert_eq!(db.query(rows).await, expected);

        // A rule switched off by hand stays off, and its findings close.
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES \
               ('operator-state:governance:rule-activation:{rule}', '{{\"enabled\": false}}')"
        ))
        .await;
        let report = run().await.expect("pass with the rule off");
        assert_eq!((report.open_findings, report.newly_resolved), (0, 2));
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_ddos_rule_closes_for_a_network_without_a_public_address() {
    let Some(opa) = resolve_opa_binary() else { return };
    let policies = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies");
    with_test_database(|db| async move {
        let rule = "network.vnet.ddos-plan.required";
        let rules = json!({ "rules": [{
            "id": rule, "resource_type": "network.vnet", "severity": "medium", "origin": "active",
            "check_logic": { "kind": "rego", "reference": "policies/network/vnet_ddos_plan_required.rego" }
        }] });
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES ('operator-projection:workflow:rule.list', '{rules}')"
        ))
        .await;
        let card = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/networkInterfaces/web/ipConfigurations/a";
        let subnets = |cards: Value| json!({ "subnets": [{ "properties": { "ipConfigurations": cards } }] });
        for (kind, folder, name, arm) in [
            ("network.vnet", "virtualnetworks", "open", subnets(json!([{ "id": card.to_uppercase() }]))),
            ("network.vnet", "virtualnetworks", "inner", subnets(json!([]))),
            ("network.public-ip", "publicipaddresses", "pip", json!({ "ipConfiguration": { "id": card } })),
        ] {
            let id = format!("x/resource-group/rg/providers/microsoft.network/{folder}/{name}");
            let properties = json!({ "name": name, "type": kind, "properties": { "subscriptionId": "s", "properties": arm } });
            db.query(&format!(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', 'Resource', '{properties}')"
            ))
            .await;
            if kind == "network.vnet" {
                // An earlier version asked every network for a plan.
                db.query(&format!(
                    "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) VALUES \
                       ('{rule}', '{id}', 'medium', 'open', '{{\"evaluator\":\"fdai.pantheon.forseti.t0_opa\"}}', NOW())"
                ))
                .await;
            }
        }
        let report = forseti_evaluate_with_opa(&db.dsn, Some(&opa), &policies, None, "2026-12-26T00:00:00Z").await.expect("pass");
        assert_eq!((report.open_findings, report.newly_opened, report.newly_resolved), (1, 0, 1));
        assert_eq!((report.compliant_checks, report.abstained_checks), (0, 0));
        let states = "SELECT regexp_replace(resource_ref, '.*/', ''), state, coalesce(details->>'resolved_reason', '') \
             FROM ontology_finding ORDER BY 1";
        assert_eq!(db.query(states).await, [["inner", "resolved", RULE_DOES_NOT_APPLY], ["open", "open", ""]]);
    })
    .await;
}
