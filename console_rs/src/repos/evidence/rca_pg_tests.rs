//! Checks on PostgreSQL that the cause analysis shows the present state and resource of an incident.
#![allow(clippy::expect_used)]

use super::*;
use crate::repos::test_graph::TestGraph;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_case_uses_the_current_version_and_the_records_of_the_incident() {
    let graph = TestGraph::create("rca", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
               updated_at timestamptz NOT NULL DEFAULT now()); \
             CREATE TABLE operational_state_transition (transition_id text, subject_ref text, \
               subject_type text, state_type text, from_state text, to_state text, lane text, \
               authority text, effective_at timestamptz, source_identity text, \
               completeness_basis_points int, correlation_refs text[], evidence_refs text[]); \
             CREATE TABLE operator_incident_projection (correlation_id text, valid_to_seq bigint, \
               last_seq bigint, projected_state text, projected_vertical text, \
               projected_severity text, search_document text, group_history_count bigint, \
               has_canonical_incident boolean, canonical_incident_id text, \
               canonical_incident_number text, canonical_opened_at text, history jsonb); \
             CREATE TABLE audit_log (seq bigint); CREATE TABLE process_event (id int); \
             CREATE TABLE operational_retention_policy (id int); \
             CREATE TABLE browser_evidence_artifact (id int); \
             CREATE TABLE conversation_outbound_delivery (id int); \
             INSERT INTO operational_state_transition VALUES ('t-1', 'scope-1/disks/other-disk', \
               'disk', 'health', 'ok', 'down', 'observed', 'azure', '2026-11-07T00:00:00Z', 'x', 0, '{}', '{}'); \
             INSERT INTO operator_incident_projection VALUES \
               ('corr-1', 2, 1, 'open', 'resilience', 'high', '', 1, true, 'id-1', 'INC-1', '2026-12-28T15:52:17Z', \
                '[{\"created_at\": \"2026-12-28T15:52:17Z\", \"entry\": {\"title\": \"Outage\", \"target_ref\": \"scope-1/virtualmachines/vm-1\"}}]'), \
               ('corr-1', NULL, 2, 'resolved', 'resilience', 'high', '', 2, true, 'id-1', 'INC-1', '2026-12-28T15:52:17Z', \
                '[{\"created_at\": \"2026-12-28T15:52:17Z\", \"entry\": {\"title\": \"Outage\", \"target_ref\": \"scope-1/virtualmachines/vm-1\"}}, \
                  {\"created_at\": \"2026-12-28T15:58:31Z\", \"entry\": {\"title\": \"Resolved: the provider reports recovery\"}}]')",
        )
        .await;
    let all = fetch_rca(&graph.db, None, None).await;
    let linked = fetch_rca(&graph.db, None, Some("INC-1")).await;
    let summary = fetch_evidence_summary(&graph.db).await;
    graph.remove().await;

    assert_eq!(summary["counts"]["operator_incident_projection"], 1, "{summary}");
    for answer in [&all, &linked] {
        let cases = answer["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 1, "{answer}");
        let case = &cases[0];
        assert_eq!(case["projected_state"], "resolved", "{case}");
        assert_eq!(case["target_short"], "vm-1", "{case}");
        assert_eq!(case["blast_radius"]["target_label"], "vm-1", "{case}");
        assert_eq!(case["state_at"], "2026-12-28T15:58:31Z", "{case}");
        let refuted = &case["competing_hypotheses"][1];
        assert_eq!(refuted["observed_at"], "2026-11-07T00:00:00Z", "{case}");
        assert_eq!(refuted["subject_short"], "other-disk", "{case}");
    }
}
