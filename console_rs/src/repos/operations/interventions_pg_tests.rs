// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    let own = own_request(&graph.db, &asked_id, "PERSON-1").await;
    let of_another = own_request(&graph.db, &asked_id, "person-2").await;
    let unknown = own_request(&graph.db, "it's not there", "person-1").await;
    let mut restarts = Vec::new();
    graph.run("INSERT INTO state_kv (key, value) VALUES ('hil_park:r', \
        '{\"submitter_oid\": \"person-1\", \"action_type\": \"ops.restart-service\"}')").await;
    for enabled in [false, true] {
        graph.run(&format!("INSERT INTO state_kv (key, value) VALUES ('settings:runtime:v1', \
            '{{\"changes\": {{\"own_restart_approval\": {{\"enabled\": {enabled}}}}}}}') \
            ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value")).await;
        restarts.push(own_request(&graph.db, "r", "person-1").await);
    }
    let other_action = own_request(&graph.db, &asked_id, "person-1").await;
    drop(db);
    graph.remove().await;

    assert_eq!([own, of_another, unknown], [OwnRequest::Refused, OwnRequest::No, OwnRequest::No]);
    assert_eq!(restarts, [OwnRequest::RestartRefused, OwnRequest::RestartAllowed]);
    assert_eq!(other_action, OwnRequest::Refused, "the setting holds only for a restart");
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
async fn a_question_in_a_freeze_says_so_and_needs_an_administrator() {
    let graph = TestGraph::create("hil_freeze", &[], &[]).await;
    let ask = |id: &str, mode: &str, target: &str, more: &str| {
        format!(
            "INSERT INTO state_kv (key, value) VALUES ('hil_park:{id}', '{{\"approval_id\": \"{id}\", \
               \"status\": \"pending\", \"action_type\": \"remediate.tag-add\", \
               \"action\": {{\"mode\": \"{mode}\", \"target_resource_ref\": \"{target}\"}}{more}}}');"
        )
    };
    graph
        .run(&format!(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
               updated_at timestamptz NOT NULL DEFAULT now()); \
             CREATE TABLE audit_log (seq bigint, correlation_id text, action_kind text, entry jsonb); \
             CREATE TABLE change_window (window_id text, window_kind text, title text, scope_pattern text, \
               start_utc timestamptz, end_utc timestamptz, timezone text, \
               emergency_override_allowed boolean, active boolean); \
             CREATE TABLE change_request (change_id text, summary text, state text, target_scope text, \
               affected_resources jsonb, planned_start_utc timestamptz, planned_end_utc timestamptz, \
               updated_at timestamptz DEFAULT now()); \
             INSERT INTO change_request VALUES \
               ('chg-1', 'New disk', 'implementing', 's/rg-w', '[]', now() - interval '3 h', now() - interval '1 h'), \
               ('chg-2', 'Later', 'approved', 's/rg-b', '[]', now() + interval '3 h', now() + interval '4 h'), \
               ('chg-3', 'Forgotten', 'verifying', 's/rg-b', '[]', now() - interval '3 d', now() - interval '2 d'); \
             INSERT INTO change_window VALUES \
               ('win-1', 'freeze', 'Year end', 's/rg-a/*', now() - interval '1 h', now() + interval '1 h', 'UTC', true, true), \
               ('win-2', 'freeze', 'Over', '*', now() - interval '3 h', now() - interval '2 h', 'UTC', true, true), \
               ('win-3', 'freeze', 'Off', '*', now() - interval '1 h', now() + interval '1 h', 'UTC', true, false); \
             {}{}{}{}{}{}",
            ask("real", "enforce", "s/rg-a/vm-1", ""),
            ask("two", "enforce", "s/rg-a/vm-2", ", \"effective_quorum_required\": \"2\""),
            ask("practice", "shadow", "s/rg-a/vm-1", ""),
            ask("elsewhere", "enforce", "s/rg-b/vm-1", ""),
            ask("at-work", "enforce", "s/rg-w/vm-1", ""),
            ask("passed", "enforce", "s/rg-a/vm-3", ", \"administrator_name\": \"kim\", \
                \"during_freeze\": [{\"window_id\": \"win-1\"}]")
        ))
        .await;
    let queue = fetch_hil_queue(&graph.db).await;
    let calendar = crate::repos::change_registration::calendar_with_records(&graph.db).await;
    let mut needs = Vec::new();
    for id in ["real", "two", "practice", "elsewhere", "at-work", "unknown"] {
        needs.push(needs_an_administrator(&graph.db, id).await);
    }
    graph.run("DROP TABLE change_window").await;
    let unread = fetch_hil_queue(&graph.db).await;
    graph.remove().await;

    let of = |queue: &Value, id: &str| {
        let items = queue["items"].as_array().expect("items").clone();
        items.into_iter().find(|item| item["approval_id"] == id).expect("item")
    };
    for (id, count) in [("real", 1), ("two", 1), ("practice", 0), ("elsewhere", 0), ("at-work", 1)] {
        assert_eq!(of(&queue, id)["freezes"].as_array().map(Vec::len), Some(count), "{id}");
    }
    assert_eq!(of(&queue, "real")["freezes"][0]["title"], "Year end");
    // Of two people, the first one may be another approver. The agents wait for the owner.
    let (freeze, work) = (Some("freeze_needs_administrator"), Some("work_needs_administrator"));
    assert_eq!(needs, [freeze, None, None, None, work, None]);
    assert_eq!(of(&queue, "at-work")["freezes"][0]["kind"], "work", "it takes longer than planned");
    assert!(of(&unread, "real")["freezes"].is_null(), "an unread calendar is not an empty one");
    assert_eq!(calendar["let_through"][0]["window_ids"], json!(["win-1"]), "{calendar}");
    assert_eq!(calendar["let_through"][0]["by"], "kim");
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
