// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One SQL reading of the state of an inventory resource, shared by every screen and chat answer.

/// State as Azure reports it, for example `PowerState/deallocated`, or `''` when none was collected.
///
/// The run state comes first, because `provisioningState` only says that the last deployment
/// ended: a stopped virtual machine or cluster still reports `Succeeded` there. A failed deployment
/// is the exception and wins over the run state.
macro_rules! resource_state_sql {
    () => {
        "COALESCE(\
         CASE WHEN LOWER(properties->'properties'->'properties'->>'provisioningState') = 'failed' THEN 'Failed' END, \
         NULLIF(properties->'properties'->'properties'->'powerState'->>'code', ''), \
         NULLIF(properties->'properties'->'properties'->'extended'->'instanceView'->'powerState'->>'code', ''), \
         NULLIF(properties->'properties'->'properties'->'instanceView'->'powerState'->>'code', ''), \
         NULLIF(properties->'properties'->>'state', ''), \
         NULLIF(properties->'properties'->'properties'->>'state', ''), \
         NULLIF(properties->'properties'->>'status', ''), \
         NULLIF(properties->'properties'->'properties'->>'provisioningState', ''), \
         NULLIF(properties->'properties'->>'provisioningState', ''), \
         NULLIF(properties->>'provisioningState', ''), \
         NULLIF(properties->>'status', ''), \
         '')"
    };
}
pub(crate) use resource_state_sql;

/// SQL list of the states of a resource that does not run. Match it against
/// [`effective_resource_state_sql`].
pub(crate) const STOPPED_STATES_SQL: &str =
    "('stopped', 'deallocated', 'disabled', 'paused', 'stopping', 'deallocating')";

/// SQL list of the states of a resource whose last operation has not ended. It is neither normal nor broken.
pub(crate) const MOVING_STATES_SQL: &str = "('starting', 'restarting', 'resuming', 'creating', 'updating', 'provisioning', \
     'inprogress', 'in progress', 'scaling', 'migrating', 'accepted', 'deleting', 'dropping', 'scheduledfordelete', 'canceled')";

/// Rust side of [`MOVING_STATES_SQL`].
#[must_use]
pub fn is_moving_state(normalized: &str) -> bool {
    matches!(
        normalized,
        "starting" | "restarting" | "resuming" | "creating" | "updating" | "provisioning" | "inprogress"
            | "in progress" | "scaling" | "migrating" | "accepted" | "deleting" | "dropping"
            | "scheduledfordelete" | "canceled"
    )
}

/// SQL list of the states that name a problem: a failed or degraded resource, or a security alert.
macro_rules! problem_states_sql {
    () => {
        "('failed', 'degraded', 'unhealthy', 'noncompliant', 'violated', 'exposed', 'quarantined', 'alert')"
    };
}
pub(crate) use problem_states_sql;
pub(crate) const PROBLEM_STATES_SQL: &str = problem_states_sql!();

/// Rust side of [`STOPPED_STATES_SQL`].
#[must_use]
pub fn is_stopped_state(normalized: &str) -> bool {
    matches!(
        normalized,
        "stopped" | "deallocated" | "disabled" | "paused" | "stopping" | "deallocating"
    )
}

/// Lowercase form of [`resource_state_sql`] without Azure's `PowerState/` and `VM ` prefixes. A
/// resource that reports only an `enabled` flag gets `enabled` or `disabled`.
macro_rules! effective_state_sql {
    () => {
        concat!(
            "COALESCE(NULLIF(REPLACE(REPLACE(LOWER(",
            $crate::repos::overview::resource_state_sql!(),
            "), 'powerstate/', ''), 'vm ', ''), ''), \
             CASE LOWER(properties->'properties'->'properties'->>'enabled') \
               WHEN 'true' THEN 'enabled' \
               WHEN 'false' THEN 'disabled' \
               ELSE '' \
             END)"
        )
    };
}
pub(crate) use effective_state_sql;

/// [`effective_state_sql!`] for a format argument.
#[must_use]
pub const fn effective_resource_state_sql() -> &'static str {
    effective_state_sql!()
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::db::cell_str;
    use crate::repos::test_graph::TestGraph;
    use serde_json::json;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    #[allow(clippy::expect_used)]
    async fn a_stopped_resource_is_not_running_although_its_deployment_succeeded() {
        let cases = [
            // The inventory copies the state next to the properties that Azure reports.
            ("vm", "deallocated", json!({"state": "PowerState/deallocated", "status": "PowerState/deallocated",
                "properties": {"provisioningState": "Succeeded"}})),
            ("vm-live", "running", json!({"state": "Succeeded", "properties": {"provisioningState": "Succeeded",
                "extended": {"instanceView": {"powerState": {"code": "PowerState/running"}}}}})),
            // A cluster reports an object, and older rows keep the deployment state beside it.
            ("aks", "stopped", json!({"state": "Succeeded",
                "properties": {"provisioningState": "Succeeded", "powerState": {"code": "Stopped"}}})),
            ("aks-core", "stopped", json!({"state": "Stopped", "properties": {"provisioningState": "Succeeded"}})),
            ("app", "stopped", json!({"properties": {"state": "Stopped"}})),
            ("db", "disabled", json!({"properties": {"enabled": false}})),
            ("broken", "failed", json!({"state": "Running",
                "properties": {"provisioningState": "Failed", "powerState": {"code": "Running"}}})),
            ("plain", "succeeded", json!({"properties": {"provisioningState": "Succeeded"}})),
            ("empty", "", json!({})),
        ];
        let graph = TestGraph::create("resource_state", &[], &[]).await;
        for (id, _, properties) in &cases {
            graph
                .run(&format!(
                    "INSERT INTO ontology_resource VALUES ('{id}', 'Resource', '{}')",
                    json!({"properties": properties})
                ))
                .await;
        }
        let state = effective_resource_state_sql();
        let read = graph
            .db
            .query_single_readonly(&format!(
                "SELECT id, {state}, ({state} IN {STOPPED_STATES_SQL})::text FROM ontology_resource"
            ))
            .await;
        graph.remove().await;
        let rows = read.expect("states").rows;
        assert_eq!(rows.len(), cases.len());
        for (id, expected, _) in cases {
            let row = rows.iter().find(|row| cell_str(row, 0) == id).expect("row");
            assert_eq!(cell_str(row, 1), expected, "{id}");
            assert_eq!(cell_str(row, 2) == "true", is_stopped_state(expected), "{id}");
        }
    }
}
