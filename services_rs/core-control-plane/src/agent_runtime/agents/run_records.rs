// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps each governed change, its approval and what was seen afterwards as objects of the ontology.
//!
//! Thor, Var and Heimdall own these records and publish them. This module only copies them, so that a
//! question about a resource also finds who changed it, with whose approval, and whether it worked. It
//! only adds and updates. What is no longer in the event log stays in the ontology.

use super::*;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::json;

/// The time up to which the records were copied.
const MARK: &str = "run_records";
const EVERY_S: i64 = 60;
/// Transactions commit in another order than they started, so each round looks back this far.
const OVERLAP_S: i64 = 15 * 60;
/// States before anybody was asked or anything started. Such a run is only a proposal.
const PROPOSAL_STATES: &str = "'planned', 'recommended', 'awaiting_approval', 'held', 'superseded'";
/// States that no later event of the run follows.
const LAST_STATES: &str = "'succeeded', 'recorded', 'rejected', 'failed', 'rollback_failed', 'rolled_back', \
    'superseded', 'expired', 'unverified', 'replaced_by_another_change'";
const UTC: &str = "AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";

/// Copies what changed since the last round. A failure leaves the mark, so the next round repeats it.
pub(super) async fn copy(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let mark = tx.state(MARK).await?.and_then(|value| value["at_s"].as_i64()).unwrap_or(0);
    if mark + EVERY_S > tx.now_s {
        return Ok(());
    }
    tx.begin_part().await?;
    let copied = copy_since(tx, (mark - OVERLAP_S).max(0)).await;
    if let Some(error) = tx.end_part(copied).await? {
        eprintln!("[agents] Muninn copies the records of changes again later: {error}");
        return Ok(());
    }
    tx.set_state(MARK, &json!({"at_s": tx.now_s})).await
}

async fn copy_since(tx: &mut AgentTx<'_>, since_s: i64) -> Result<(), String> {
    let since = format!("to_timestamp({since_s})");
    tx.sql("SELECT set_config('fdai.ontology_writer_protocol', '2', true)").await?;
    for statement in [runs_sql(&since), approvals_sql(&since), outcomes_sql(&since), undo_sql(&since)] {
        tx.sql(&statement).await?;
    }
    tx.sql(&links_sql(&since)).await.map(|_| ())
}

/// Stores the rows `(id, properties)` of `found` as objects of one type and leaves equal ones alone.
fn store_sql(object_type: &str, found: &str) -> String {
    format!(
        "WITH found AS ({found}) \
         INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
         SELECT id, '{object_type}', jsonb_strip_nulls(properties), clock_timestamp(), clock_timestamp() FROM found \
         ON CONFLICT (id) DO UPDATE SET properties = ontology_resource.properties || EXCLUDED.properties, \
           revision = ontology_resource.revision + 1, updated_at = clock_timestamp() \
         WHERE ontology_resource.object_type = EXCLUDED.object_type \
           AND NOT ontology_resource.properties @> EXCLUDED.properties"
    )
}

/// A run becomes an object when a person was asked about it or when it started. Each event holds the
/// whole run, so the newest one tells the present state.
fn runs_sql(since: &str) -> String {
    let (run, approval) = (topic::ACTION_RUN, topic::APPROVAL);
    store_sql(
        "ActionRun",
        &format!(
            "SELECT run_id AS id, jsonb_build_object('id', run_id, \
               'action_type_ref', last->>'action_type', \
               'action_type_version', COALESCE((SELECT a.properties->>'version' FROM ontology_resource a \
                 WHERE a.id = last->>'action_type' AND a.object_type = 'ActionType'), 'unknown'), \
               'target_ref', last->>'resource_ref', 'status', last->>'state', 'mode', last->>'mode', \
               'idempotency_key', 'agent-run:' || run_id, \
               'started_at', COALESCE((SELECT o.properties->>'started_at' FROM ontology_resource o \
                 WHERE o.id = run_id), to_char(first_at {UTC})), \
               'ended_at', CASE WHEN last->>'state' IN ({LAST_STATES}) THEN to_char(last_at {UTC}) END, \
               'receipt_ref', last->>'execution_id') AS properties \
             FROM (SELECT e.payload->>'run_id' AS run_id, min(e.emitted_at) AS first_at, \
                 max(e.emitted_at) AS last_at, (array_agg(e.payload ORDER BY e.seq DESC))[1] AS last, \
                 bool_or(e.payload->>'state' NOT IN ({PROPOSAL_STATES})) AS started \
               FROM agent_event e \
               WHERE e.topic = '{run}' AND (e.correlation_id, e.payload->>'run_id') IN ( \
                 SELECT correlation_id, payload->>'run_id' FROM agent_event \
                 WHERE topic IN ('{run}', '{approval}') AND emitted_at >= {since}) \
               GROUP BY 1) runs \
             WHERE started OR EXISTS (SELECT 1 FROM ontology_resource o WHERE o.id = run_id) \
               OR EXISTS (SELECT 1 FROM agent_event asked WHERE asked.topic = '{approval}' \
                 AND asked.correlation_id = last->>'correlation_id' AND asked.payload->>'run_id' = run_id)"
        ),
    )
}

/// The question to a person and its answer. Var withdraws a question without an event, so the state
/// comes from the question itself when it is still stored.
fn approvals_sql(since: &str) -> String {
    let approval = topic::APPROVAL;
    store_sql(
        "Approval",
        &format!(
            "SELECT id, jsonb_build_object('id', id, \
               'status', COALESCE(answer.payload->>'decision', park.value->>'status', 'pending'), \
               'required_role', 'approver', \
               'quorum', COALESCE((park.value->>'effective_quorum_required')::integer, 1), \
               'no_self_approval', COALESCE(answer.payload->>'own_request', 'false') <> 'true', \
               'requested_at', to_char(asked_at {UTC}), \
               'decided_at', to_char(answer.emitted_at {UTC}), \
               'approver_id', NULLIF(answer.payload->>'approver', ''), \
               'receipt_ref', 'agent-event:' || answer.seq) AS properties \
             FROM (SELECT payload->>'approval_id' AS id, min(emitted_at) AS asked_at FROM agent_event \
                 WHERE topic = '{approval}' AND payload->>'action_kind' = 'hil.requested' \
                   AND payload->>'run_id' <> '' GROUP BY 1) asked \
               LEFT JOIN state_kv park ON park.key = 'hil_park:' || id \
               LEFT JOIN agent_event answer ON answer.topic = '{approval}' \
                 AND answer.idempotency_key = 'approval:' || id \
             WHERE greatest(asked_at, answer.emitted_at, park.updated_at) >= {since}"
        ),
    )
}

/// What Heimdall saw after the change. It is the independent evidence, never the word of the executor.
fn outcomes_sql(since: &str) -> String {
    store_sql(
        "ObservedOutcome",
        &format!(
            "SELECT 'outcome:' || observation_id AS id, jsonb_build_object( \
               'id', 'outcome:' || observation_id, 'action_run_id', observation_id, \
               'verification', receipt->>'outcome', 'recovery_status', COALESCE(receipt->>'health', 'unknown'), \
               'observed_values', jsonb_strip_nulls(jsonb_build_object( \
                 'changed_value_seen', receipt->'changed_value_seen', 'reason', NULLIF(receipt->>'reason', ''), \
                 'health_reason', NULLIF(receipt->>'health_reason', ''), \
                 'anomalies_in_drill', receipt->'anomalies_in_drill')), \
               'telemetry_complete', receipt->>'outcome' <> 'not_measurable' \
                 AND COALESCE(receipt->>'health', 'unknown') <> 'unknown', \
               'scorable', receipt->>'outcome' <> 'not_measurable', \
               'observed_at', to_char(recorded_at {UTC})) AS properties \
             FROM independent_effect_observation \
             WHERE observer_instance_id = 'heimdall-inventory-observer' AND recorded_at >= {since} \
               AND {}",
            known_run("observation_id")
        ),
    )
}

/// What Heimdall saw after an undo.
fn undo_sql(since: &str) -> String {
    store_sql(
        "ObservedOutcome",
        &format!(
            "SELECT 'outcome:undo:' || (payload->>'run_id') AS id, jsonb_build_object( \
               'id', 'outcome:undo:' || (payload->>'run_id'), 'action_run_id', payload->>'run_id', \
               'verification', payload->>'outcome', \
               'recovery_status', CASE WHEN payload->>'outcome' = 'undo_verified' THEN 'restored' ELSE 'not_restored' END, \
               'observed_values', jsonb_build_object('restored_value', payload->'restored_value'), \
               'telemetry_complete', true, 'scorable', true, \
               'observed_at', to_char(emitted_at {UTC})) AS properties \
             FROM agent_event WHERE topic = '{}' AND payload ? 'undo_kind' AND emitted_at >= {since} AND {}",
            topic::RECOVERY_EFFECT_OBSERVATION,
            known_run("payload->>'run_id'")
        ),
    )
}

/// An observation says nothing without the change that it is about.
fn known_run(id: &str) -> String {
    format!("EXISTS (SELECT 1 FROM ontology_resource run WHERE run.id = {id} AND run.object_type = 'ActionRun')")
}

/// Links the copied objects. An end that is not in the ontology, such as a deleted resource, gets none.
fn links_sql(since: &str) -> String {
    let link = |kind: &str, from: &str, to: &str, target: &str| {
        format!(
            "SELECT '{kind}', o.id, t.id, '{{}}'::jsonb FROM ontology_resource o \
             JOIN ontology_resource t ON t.id = {to} AND t.object_type = '{target}' \
             WHERE o.object_type = '{from}' AND o.updated_at >= {since}"
        )
    };
    let asked = format!(
        "SELECT 'approval_decides_action_run', o.id, t.id, '{{}}'::jsonb FROM agent_event e \
         JOIN ontology_resource o ON o.id = e.payload->>'approval_id' AND o.object_type = 'Approval' \
         JOIN ontology_resource t ON t.id = e.payload->>'run_id' AND t.object_type = 'ActionRun' \
         WHERE e.topic = '{}' AND e.payload->>'action_kind' = 'hil.requested' AND e.emitted_at >= {since}",
        topic::APPROVAL
    );
    let outcome = "SELECT 'resulted_in', t.id, o.id, '{}'::jsonb FROM ontology_resource o \
         JOIN ontology_resource t ON t.id = o.properties->>'action_run_id' AND t.object_type = 'ActionRun' \
         WHERE o.object_type = 'ObservedOutcome'";
    format!(
        "INSERT INTO ontology_link (link_type, from_id, to_id, properties) {} UNION ALL {} UNION ALL {asked} \
         UNION ALL {outcome} AND o.updated_at >= {since} ON CONFLICT (from_id, link_type, to_id) DO NOTHING",
        link("action_run_of_type", "ActionRun", "o.properties->>'action_type_ref'", "ActionType"),
        link("action_run_targets_resource", "ActionRun", "o.properties->>'target_ref'", "Resource"),
    )
}
