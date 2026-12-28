//! Checks on PostgreSQL that the incident list shows what the shared recorder stored.
#![allow(clippy::expect_used)]

use super::*;
use crate::repos::test_graph::TestGraph;
use fdai_http_runtime::incident_interventions::{
    Intervention, InterventionOutcome, RequestedAction,
};

fn request(incident: &str, action: &str, key: &str) -> Intervention {
    Intervention {
        correlation_id: incident.to_string(),
        action: action.to_string(),
        reason: String::from("handled by hand"),
        actor: String::from("person-1"),
        idempotency_key: key.to_string(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_recorded_intervention_changes_what_the_incident_list_shows() {
    let graph = TestGraph::create("interventions", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
               updated_at timestamptz NOT NULL DEFAULT now()); \
             CREATE TABLE audit_log (seq bigint, correlation_id text, action_kind text, entry jsonb); \
             CREATE TABLE operator_incident_projection (correlation_id text, valid_to_seq bigint, \
               last_seq bigint, projected_state text, projected_vertical text, \
               projected_severity text, search_document text, group_history_count bigint, \
               has_canonical_incident boolean, canonical_incident_id text, \
               canonical_incident_number text, canonical_opened_at text, history jsonb); \
             INSERT INTO operator_incident_projection VALUES ('corr-1', NULL, 1, 'open', 'sre', \
               'high', '', 1, true, 'id-1', 'INC-1', '', '[]'); \
             INSERT INTO state_kv (key, value) VALUES \
               ('console_v1:operations:incident:INC-MAN', '{\"id\": \"INC-MAN\", \"title\": \"By hand\"}')",
        )
        .await;
    let db = graph.writable();
    let mut outcomes = Vec::new();
    for incident in ["corr-1", "INC-MAN"] {
        let close = request(incident, "close", &format!("close-{incident}"));
        outcomes.push(db.record_intervention(&close).await);
        let owner = Intervention {
            owner: Some(String::from("team-a")),
            ..request(incident, "assign_owner", &format!("owner-{incident}"))
        };
        outcomes.push(db.record_intervention(&owner).await);
    }
    let ask = Intervention {
        requested: Some(RequestedAction {
            action_type: String::from("ops.start-vm"),
            target_resource_ref: String::from(
                "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1",
            ),
            ..Default::default()
        }),
        ..request("corr-1", "hil_request", "ask")
    };
    let asked = db.record_intervention(&ask).await;
    let repeated = db.record_intervention(&ask).await;
    let without_rights = graph.db.record_intervention(&ask).await;
    let incidents = fetch_incidents(&graph.db, None).await;
    let queue = fetch_hil_queue(&graph.db).await;
    let asked_id = queue["items"][0]["approval_id"].as_str().unwrap_or_default().to_string();
    let own = is_own_request(&graph.db, &asked_id, "PERSON-1").await;
    let of_another = is_own_request(&graph.db, &asked_id, "person-2").await;
    let unknown = is_own_request(&graph.db, "it's not there", "person-1").await;
    drop(db);
    graph.remove().await;

    assert!(own && !of_another && !unknown, "nobody approves an own request");
    assert!(
        outcomes.iter().all(|outcome| matches!(outcome, Ok(InterventionOutcome::Recorded(_)))),
        "{outcomes:?}"
    );
    let Ok(InterventionOutcome::Recorded(asked)) = asked else { panic!("{asked:?}") };
    let Ok(InterventionOutcome::Replayed(repeated)) = repeated else { panic!("{repeated:?}") };
    assert_eq!(asked["approval_id"], repeated["approval_id"]);
    assert!(without_rights.is_err(), "{without_rights:?}");
    let items = incidents["items"].as_array().expect("items");
    for incident in ["corr-1", "INC-MAN"] {
        let item = items.iter().find(|item| item["correlation_id"] == incident).expect("incident");
        assert_eq!((&item["state"], &item["owner"]), (&json!("resolved"), &json!("team-a")), "{item}");
        assert!(item["interventions"].as_array().is_some_and(|list| list.len() >= 2), "{item}");
    }
    let open = &queue["items"][0];
    assert_eq!(open["approval_id"], asked["approval_id"], "{queue}");
    assert_eq!(open["submitter_oid"], "person-1", "{queue}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_queue_counts_the_questions_that_still_wait_behind_it() {
    let graph = TestGraph::create("hil_waiting", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
               updated_at timestamptz NOT NULL DEFAULT now()); \
             CREATE TABLE audit_log (seq bigint, correlation_id text, action_kind text, entry jsonb); \
             INSERT INTO state_kv SELECT 'hil_park:done-' || n, '{\"status\": \"resolved\"}', now() \
               FROM generate_series(1, 90) n; \
             INSERT INTO state_kv VALUES ('hil_park:old', \
               '{\"approval_id\": \"old\", \"status\": \"pending\"}', now() - interval '20 hours')",
        )
        .await;
    let unread = fetch_hil_queue(&graph.db).await;
    graph
        .run(
            "CREATE TABLE agent_state (agent text, key text, value jsonb); \
             INSERT INTO agent_state VALUES \
               ('Var', 'ask:1', '{\"rank\": 0, \"request\": {\"mode\": \"enforce\"}}'), \
               ('Var', 'ask:2', '{\"rank\": 4, \"request\": {\"mode\": \"shadow\"}}'), \
               ('Var', 'open:3', '{\"mode\": \"enforce\"}'), \
               ('Thor', 'ask:4', '{}')",
        )
        .await;
    let queue = fetch_hil_queue(&graph.db).await;
    graph.remove().await;

    assert_eq!(unread["measurement_status"], "measured", "{unread}");
    assert!(unread["waiting_questions"].is_null(), "an unread count is not zero: {unread}");
    assert_eq!(queue["waiting_questions"], json!({"total": 2, "real": 1}));
    assert_eq!(queue["items"][0]["approval_id"], "old", "finished requests hide no open one");
}
