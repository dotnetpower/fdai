// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks on PostgreSQL which state transitions a cause analysis rules out.
#![allow(clippy::expect_used)]

use super::*;
use crate::repos::test_graph::TestGraph;

const TABLES: &str = "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
       updated_at timestamptz NOT NULL DEFAULT now()); \
     CREATE TABLE operational_state_transition (transition_id text, subject_ref text, \
       subject_type text, state_type text, from_state text, to_state text, lane text, \
       authority text, effective_at timestamptz, source_identity text, \
       completeness_basis_points int, correlation_refs text[], evidence_refs text[]); \
     CREATE TABLE operator_incident_projection (correlation_id text, valid_to_seq bigint, \
       last_seq bigint, projected_state text, projected_vertical text, projected_severity text, \
       search_document text, group_history_count bigint, has_canonical_incident boolean, \
       canonical_incident_id text, canonical_incident_number text, canonical_opened_at text, \
       history jsonb); \
     CREATE TABLE audit_log (seq bigint, correlation_id text, actor text, action_kind text, \
       mode text, entry jsonb, created_at timestamptz DEFAULT now()); \
     CREATE TABLE inventory_snapshot (resource_count bigint, link_count bigint, status text, \
       started_at timestamptz);";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn only_a_transition_shortly_before_the_incident_is_ruled_out() {
    let graph = TestGraph::create("rca_exclusion", &[], &[]).await;
    let transitions: Vec<String> = [
        ("weeks-before", "2026-11-07T00:00:00Z", "{}"),
        ("minutes-before", "2026-12-28T15:40:00Z", "{}"),
        ("after", "2026-12-28T16:10:00Z", "{}"),
        ("linked", "2026-12-28T15:50:00Z", "{corr-1}"),
        ("own", "2026-12-28T15:51:00Z", "{}"),
        ("linked-old", "2026-12-20T00:00:00Z", "{corr-1}"),
    ]
    .iter()
    .map(|(id, at, refs)| {
        format!("('{id}', 'scope-1/disks/{id}', 'disk', 'health', 'ready', 'stopped', 'observed', 'azure', '{at}', 'x', 0, '{refs}', '{{}}')")
    })
    .collect();
    graph
        .run(&format!(
            "{TABLES} INSERT INTO operational_state_transition VALUES {}; \
             INSERT INTO ontology_resource (id, object_type, properties) VALUES ('c-1', 'Change', \
               '{{\"change_type\": \"create\", \"effective_at\": \"2026-12-29T01:00:00Z\"}}'); \
             INSERT INTO operator_incident_projection VALUES \
               ('corr-1', NULL, 1, 'open', 'resilience', 'high', '', 1, true, 'id-1', 'INC-1', \
                '2026-12-28T15:52:17.553200+00:00', '[{{\"entry\": {{\"title\": \"Outage\", \"resource_ref\": \"scope-1/disks/own\"}}}}]'), \
               ('corr-2', NULL, 2, 'open', 'resilience', 'high', '', 1, true, 'id-2', 'INC-2', \
                'no time', '[{{\"entry\": {{\"title\": \"Outage\"}}}}]')",
            transitions.join(", ")
        ))
        .await;
    let answer = fetch_rca(&graph.db, None, None).await;
    graph.remove().await;

    let ids = |list: &Value| -> Vec<String> {
        list.as_array()
            .expect("a list")
            .iter()
            .map(|t| t["transition_id"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    let case = |number: &str| {
        answer["cases"]
            .as_array()
            .and_then(|cases| cases.iter().find(|c| c["canonical_incident_number"] == number))
            .unwrap_or_else(|| panic!("{number} is missing: {answer}"))
    };
    assert_eq!(answer["summary"]["latest_change_at"], "2026-12-29T01:00:00Z");
    let first = case("INC-1");
    assert_eq!(first["changes_before"], json!([]));
    assert_eq!(ids(&first["matched_transitions"]), ["linked", "linked-old"]);
    assert_eq!(ids(&first["excluded_transitions"]), ["minutes-before"]);
    let own = first["timeline_events"].as_array().expect("list").iter().filter(|e| e["title"] == "own (ready → stopped)").count();
    assert_eq!(own, 1, "the state of the resource itself is no unrelated event: {first}");
    let refuted = |c: &Value| c["competing_hypotheses"].as_array().expect("list").iter().filter(|h| h["verdict"] == "refuted").count();
    assert_eq!((refuted(first), refuted(case("INC-2"))), (1, 0));
    assert_eq!(ids(&case("INC-2")["excluded_transitions"]), Vec::<String>::new());
    let gate = case("INC-2")["causal_gates"].as_array().and_then(|g| g.iter().find(|g| g["key"] == "exclusion")).expect("gate");
    assert_eq!(gate["status"], "not-measured");
}
