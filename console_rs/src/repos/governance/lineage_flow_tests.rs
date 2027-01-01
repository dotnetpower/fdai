// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The data lineage against a real PostgreSQL server.
#![allow(clippy::expect_used, clippy::panic)]

use super::lineage_flow::{snapshot, Ask};
use super::lineage_records::{fetch_original, fetch_reads, fetch_trace};
use super::relation_map::{fetch_changes, fetch_relations};
use super::setting_history::fetch_setting_history;
use crate::repos::operations::undeclared_argument;
use crate::repos::test_graph::TestGraph;
use crate::DbHandle;
use serde_json::Value;

const ONE: &str = "00000000-0000-0000-0000-000000000001";
const TABLES: &str = "DROP TABLE ontology_finding; \
    CREATE TABLE ontology_finding (id uuid PRIMARY KEY, rule_id text, resource_ref text, severity text, \
      state text, details jsonb NOT NULL DEFAULT '{}', detected_at timestamptz, resolved_at timestamptz); \
    CREATE TABLE audit_log (seq bigserial PRIMARY KEY, created_at timestamptz DEFAULT now(), actor text, \
      action_kind text, correlation_id text, entry jsonb); \
    CREATE INDEX ON audit_log (correlation_id); \
    CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
    CREATE TABLE inventory_observation_journal (watermark bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, \
      subject_kind text DEFAULT 'object', subject_ref text, subject_type text DEFAULT 'x', mutation_kind text DEFAULT 'upsert', \
      source_identity text, properties jsonb DEFAULT '{}', properties_complete boolean DEFAULT false, content_digest text, idempotency_key text, \
      observed_at timestamptz DEFAULT now() - interval '1 hour', recorded_at timestamptz DEFAULT now() - interval '1 hour'); \
    CREATE INDEX ON inventory_observation_journal (subject_kind, subject_ref);";

async fn filled(name: &str) -> TestGraph {
    let graph = TestGraph::create(
        name,
        &["vm1 compute.vm", "vm2 compute.vm", "db1 sql-server", "net network.vnet"],
        &["net contains vm1"],
    )
    .await;
    graph.run(TABLES).await;
    graph
        .run(
            "INSERT INTO inventory_observation_journal (subject_ref, source_identity) \
               SELECT 'scope-1/vm1', 'list' FROM generate_series(1, 5); \
             INSERT INTO inventory_observation_journal (subject_ref, source_identity, properties) VALUES \
               ('scope-1/vm1', 'logs', '{\"adminPassword\": \"hunter2\"}'), ('scope-1/db1', 'list', '{}'), \
               ('scope-1/gone', 'logs', '{}'); \
             INSERT INTO inventory_observation_journal (subject_ref, source_identity, recorded_at) \
               VALUES ('scope-1/vm1', 'logs', now()); \
             INSERT INTO ontology_finding SELECT ('00000000-0000-0000-0000-00000000000' || i)::uuid, rule, 'scope-1/' || res, \
               sev, state, jsonb_build_object('observation', 'about ' || rule), now(), NULL \
               FROM (VALUES (1, 'disk.encrypt', 'vm1', 'high', 'open'), (2, 'disk.encrypt', 'vm2', 'low', 'open'), \
                 (3, 'backup', 'db1', 'critical', 'open'), (4, 'backup', 'gone', 'low', 'resolved'), \
                 (5, 'tag', 'vm1', 'low', 'resolved')) AS v(i, rule, res, sev, state)",
        )
        .await;
    for (n, kind, entry) in [
        (1, "control_loop.t0_evaluate", r#"{"route":"abstain"}"#),
        (1, "control_loop.t0_evaluate", r#"{"route":"hil","reason":"no_key"}"#),
        (1, "agent.action_run.planned", r#"{"action_type":"remediate.encrypt"}"#),
        (1, "agent.action_run.awaiting_approval", r#"{"action_type":"remediate.encrypt"}"#),
        (1, "hil.requested", "{}"),
        (4, "control_loop.t0_evaluate", r#"{"route":"hil"}"#),
        (4, "control_loop.compliant", r#"{"reason":"the_resource_was_deleted"}"#),
        (5, "control_loop.compliant", r#"{"reason":"the_policy_check_now_passes"}"#),
        (9, "control_loop.t0_evaluate", r#"{"route":"hil"}"#),
    ] {
        graph
            .run(&format!(
                "INSERT INTO audit_log (actor, action_kind, correlation_id, entry) VALUES ('Forseti', '{kind}', \
                 'finding:00000000-0000-0000-0000-00000000000{n}', '{entry}')"
            ))
            .await;
    }
    graph
}

fn count(flow: &Value, stage: usize, key: &str) -> (u64, u64) {
    let nodes = flow["columns"][stage]["nodes"].as_array().expect("nodes");
    let node = nodes.iter().find(|n| n["k"] == key);
    node.map_or((0, 0), |n| (n["n"].as_u64().unwrap_or(0), n["v"].as_u64().unwrap_or(0)))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_lineage_counts_every_read_resource_and_violation_once() {
    let graph = filled("lineage_flow").await;
    let kept = snapshot(&graph.db).await;
    graph.remove().await;
    let kept = kept.expect("snapshot");

    let open = kept.flow(&Ask::default(), 12);
    assert_eq!(open["reads_complete"], true);
    // Records of the last minutes count too, and so do reads of things that are gone.
    assert_eq!((count(&open, 0, "list").0, count(&open, 0, "logs").0), (6, 3));
    assert_eq!(count(&open, 1, "compute"), (2, 2));
    assert_eq!(count(&open, 1, "data"), (1, 1));
    assert_eq!(count(&open, 1, "network"), (1, 0));
    assert_eq!(count(&open, 2, "fdai").0, 3);
    assert_eq!((count(&open, 3, "hil").0, count(&open, 3, "none").0), (1, 2));
    assert_eq!((count(&open, 4, "asked").0, count(&open, 4, "none").0), (1, 2));
    assert_eq!(open["judged_without_record"], 1);
    let passing: u64 = open["paths"].as_array().expect("paths").iter().filter_map(|p| p[2].as_u64()).sum();
    assert_eq!(passing, 3, "each violation is in one path");

    let all = kept.flow(&Ask { all: true, ..Ask::default() }, 12);
    assert_eq!((count(&all, 5, "deleted").0, count(&all, 5, "passed").0, count(&all, 5, "open").0), (1, 1, 3));
    assert_eq!(count(&all, 1, "rest"), (0, 1), "a deleted resource is a violation and no resource");

    // A pick narrows every other column.
    let rule = Ask { origin: "fdai".into(), rule: "disk.encrypt".into(), ..Ask::default() };
    let narrowed = kept.flow(&rule, 12);
    assert_eq!(narrowed["totals"]["resources"], 2);
    assert_eq!(narrowed["totals"]["violations"], 2);
    assert_eq!(count(&narrowed, 1, "compute|compute.vm|scope-1/vm1"), (1, 1));
    assert_eq!((count(&narrowed, 0, "list").0, count(&narrowed, 0, "logs").0), (5, 2));
    let read = kept.flow(&Ask { source: "logs".into(), ..Ask::default() }, 12);
    assert_eq!((read["totals"]["resources"].as_u64(), read["totals"]["violations"].as_u64()), (Some(1), Some(1)));
    let other = kept.flow(&Ask { subscription: "scope-2".into(), ..Ask::default() }, 12);
    assert_eq!(other["totals"]["resources"], 0);

    // What does not fit becomes one entry, and nothing is lost.
    let short = kept.flow(&Ask::default(), 2);
    assert_eq!(count(&short, 1, "*rest"), (2, 1));

    // The lists behind the picture: areas, what is inside one, and the rules of everything open.
    let (total, areas) = kept.entries(&Ask::default(), 1, 0, "", "", 0, 10);
    assert_eq!((total, areas[0]["k"].as_str(), areas[0]["v"].as_u64()), (3, Some("compute"), Some(2)));
    let (total, machines) = kept.entries(&Ask::default(), 1, 2, "compute|compute.vm", "", 1, 10);
    assert_eq!((total, machines.len(), machines[0]["more"].as_bool()), (2, 1, Some(false)));
    let (_, rules) = kept.entries(&Ask::default(), 2, 1, "", "", 0, 10);
    assert_eq!((rules[0]["k"].as_str(), rules[0]["n"].as_u64()), (Some("fdai|disk.encrypt"), Some(2)));
    let (_, reads) = kept.entries(&Ask::default(), 0, 0, "", "", 0, 10);
    assert_eq!((reads.len(), reads.iter().filter_map(|r| r["n"].as_u64()).sum::<u64>()), (2, 9));
    let solved = kept.one("finding:00000000-0000-0000-0000-000000000005").expect("a solved one by its ID");
    assert_eq!((solved["result"].as_str(), solved["area"].as_str()), (Some("passed"), Some("compute")));
    assert_eq!(solved["read_by"].as_array().map(Vec::len), Some(2));

    let (total, page) = kept.page(&Ask::default(), "", 0, 2);
    assert_eq!((total, page.len()), (3, 2));
    assert_eq!(page[0]["severity"], "critical");
    assert_eq!(kept.page(&Ask::default(), "VM2", 0, 10).0, 1);
    assert_eq!(kept.page(&Ask::default(), "about backup", 0, 10).0, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_reads_of_a_source_are_the_same_before_and_after_they_are_counted() {
    let graph = filled("lineage_blocks").await;
    // Settled reads that are far apart, and one that is new.
    graph
        .run(
            "INSERT INTO inventory_observation_journal OVERRIDING SYSTEM VALUE SELECT (jsonb_populate_record(j, jsonb_build_object( \
               'watermark', j.watermark + n * 7000, 'recorded_at', now() - interval '1 day', \
               'observation_id', 'sha256:' || lpad(n::text || j.watermark::text, 64, '0'), \
               'idempotency_key', 'far-' || n || '-' || j.watermark))).* \
             FROM inventory_observation_journal j, generate_series(1, 5) n WHERE j.source_identity = 'logs'",
        )
        .await;
    let pages = async |db: &DbHandle| {
        let (mut all, mut before) = (Vec::new(), None);
        loop {
            let page = fetch_reads(db, "", "logs", before, 2).await.expect("reads");
            all.extend(page["items"].as_array().expect("items").iter().map(|i| i["number"].as_i64()));
            before = page["next_before"].as_i64();
            if before.is_none() {
                return all;
            }
        }
    };
    let walked = pages(&graph.db).await;
    let ranges = super::lineage_flow::where_source_reads(&graph.db, "logs", i64::MAX, 1).await;
    let kept = snapshot(&graph.db).await.map(|s| s.flow(&Ask::default(), 12)["reads_complete"].clone());
    let known = super::lineage_flow::where_source_reads(&graph.db, "logs", i64::MAX, 1).await;
    let found = pages(&graph.db).await;
    graph.remove().await;
    assert_eq!(kept, Ok(Value::Bool(true)));
    assert!(ranges.is_none() && known.is_some_and(|r| r.len() == 2));
    assert!(walked.len() > 5, "{walked:?}");
    assert_eq!(walked, found);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_relation_map_names_links_changes_and_the_same_open_violations() {
    let graph = filled("relation_map").await;
    graph
        .run(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('change-1', 'Change', '{\"title\": \"size\"}'), ('change-2', 'Change', '{}'); \
             INSERT INTO ontology_link (from_id, link_type, to_id) VALUES \
               ('change-1', 'change_targets_resource', 'scope-1/vm1'), ('change-2', 'change_targets_resource', 'scope-1/vm1')",
        )
        .await;
    let map = fetch_relations(&graph.db).await;
    let changes = fetch_changes(&graph.db, "scope-1/vm1").await;
    let none = fetch_changes(&graph.db, "x' OR '1'='1").await;
    graph.remove().await;
    let (map, changes, none) = (map.expect("map"), changes.expect("changes"), none.expect("none"));
    let nodes = map["nodes"].as_array().expect("nodes");
    assert_eq!(nodes.len(), 4, "a change is no resource");
    let at = |id: &str| nodes.iter().position(|n| n["id"] == id).expect("a node");
    assert_eq!(map["links"], serde_json::json!([["contains", at("scope-1/net"), at("scope-1/vm1")]]));
    let vm = &nodes[at("scope-1/vm1")];
    assert_eq!((vm["changes"].as_u64(), vm["open"].as_array().map(Vec::len)), (Some(2), Some(1)));
    assert_eq!(vm["open"][0][1], "disk.encrypt");
    assert_eq!(map["rules"]["disk.encrypt"]["say"], "about disk.encrypt");
    assert!(nodes[at("scope-1/net")].get("open").is_none());
    assert_eq!((changes["total"].as_i64(), none["total"].as_i64()), (Some(2), Some(0)));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_trace_and_the_original_records_come_from_the_stored_rows() {
    let graph = filled("lineage_records").await;
    let db = &graph.db;
    let trace = fetch_trace(db, &format!("finding:{ONE}")).await;
    let unknown = fetch_trace(db, "finding:00000000-0000-0000-0000-0000000000ff").await;
    let quoted = fetch_trace(db, "x' OR '1'='1").await;
    let first = fetch_reads(db, "scope-1/vm1", "", None, 4).await;
    let next = first.as_ref().ok().and_then(|p| p["next_before"].as_i64());
    let second = fetch_reads(db, "scope-1/vm1", "", next, 4).await;
    let logs = fetch_reads(db, "", "logs", None, 10).await;
    let original = fetch_original(db, "scope-1/vm1").await;
    graph.remove().await;

    let trace = trace.expect("trace");
    assert_eq!(trace["steps"].as_array().map(Vec::len), Some(5));
    assert_eq!(trace["steps"][1]["entry"]["reason"], "no_key");
    assert_eq!(trace["resource_id"], "scope-1/vm1");
    assert_eq!(trace["read_count"], 7);
    assert_eq!(trace["last_read"]["resource_id"], "scope-1/vm1");
    assert_eq!(unknown.expect("unknown")["found"], false);
    assert_eq!(quoted.expect("quoted")["found"], false);
    let (first, second) = (first.expect("first"), second.expect("second"));
    assert_eq!((first["total"].as_i64(), first["items"].as_array().map(Vec::len)), (Some(7), Some(4)));
    assert_eq!(second["items"].as_array().map(Vec::len), Some(3));
    assert!(second["next_before"].is_null());
    let logs = logs.expect("logs");
    assert_eq!(logs["items"].as_array().map(Vec::len), Some(3));
    assert!(!logs.to_string().contains("hunter2"), "a password is masked");
    assert_eq!(original.expect("original")["original"]["properties"]["name"], "vm1");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn only_complete_reads_make_the_history_of_settings() {
    let graph = filled("setting_history").await;
    graph
        .run(
            "INSERT INTO inventory_observation_journal (subject_ref, source_identity, properties_complete, properties) VALUES \
               ('scope-1/db1', 'list', true, '{\"properties\": {\"tls\": \"1.0\", \"mode\": \"a\"}}'), \
               ('scope-1/db1', 'logs', false, '{\"properties\": {\"tls\": \"9.9\"}}'), \
               ('scope-1/db1', 'list', true, '{\"properties\": {\"tls\": \"1.2\", \"mode\": \"a\"}}'); \
             INSERT INTO state_kv (key, value) VALUES ('operator-projection:workflow:workflow.action-type-list', \
               '{\"action_types\": [{\"name\": \"remediate.x\", \"argument_schema\": {\"type\": \"object\", \"additionalProperties\": false, \
                 \"required\": [\"level\"], \"properties\": {\"level\": {\"type\": \"string\"}}}}]}')",
        )
        .await;
    let history = fetch_setting_history(&graph.db, "scope-1/db1", 10).await;
    let other = fetch_setting_history(&graph.db, "scope-1/vm1", 10).await;
    let mut asked = Vec::new();
    for parameters in [serde_json::json!({"level": "a"}), serde_json::json!({}), serde_json::json!({"level": "a", "more": 1})] {
        asked.push(undeclared_argument(&graph.db, "remediate.x", &parameters).await);
    }
    graph.remove().await;

    let history = history.expect("history");
    assert_eq!(history["total"], 1, "{history}");
    assert_eq!(history["items"][0]["values"], serde_json::json!([{"path": "properties.tls", "from": "1.0", "to": "1.2"}]));
    assert_eq!(other.expect("other")["reads"], 0);
    let said: Vec<Option<&str>> = asked.iter().map(Option::as_deref).collect();
    assert_eq!(said, [None, Some("argument_missing:level"), Some("argument_unknown:more")]);
}
