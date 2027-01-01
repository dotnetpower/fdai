// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a person can ask the agents to do for an incident or a finding.

use super::*;
use fdai_agents::change;
use fdai_http_runtime::pg_adapter::pg_quote_literal;

/// The actions that the executor can carry out on the resource of an incident.
pub(super) fn executable_actions(resource: &str) -> Vec<&'static str> {
    change::requestable(resource.trim_start_matches("resource:"))
}

/// Whether the executor can make this change on the resource, also when nobody saw it work on Azure yet.
pub(super) fn can_change(action: &str, resource: &str) -> bool {
    change::possible(resource.trim_start_matches("resource:")).contains(&action)
}

/// The values that Forseti chose for this action on this resource, such as the missing tag. A
/// request without them could not be carried out.
pub async fn judged_parameters(db: &DbHandle, action: &str, resource: &str) -> Value {
    let sql = format!(
        "SELECT (payload->'parameters')::text FROM agent_event WHERE topic = 'object.verdict' \
           AND payload->>'action_type' = {} AND payload->>'resource_ref' = {} \
           AND jsonb_typeof(payload->'parameters') = 'object' ORDER BY seq DESC LIMIT 1",
        pg_quote_literal(action),
        pg_quote_literal(resource),
    );
    let found = db.query_single_readonly(&sql).await.ok();
    found
        .and_then(|found| found.rows.first().map(|row| cell_str(row, 0)))
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

/// The first value that the catalog does not declare for this action, as a code. The agents check it
/// again, so a catalog that cannot be read only means that the answer comes later.
pub async fn undeclared_argument(db: &DbHandle, action: &str, parameters: &Value) -> Option<String> {
    let sql = format!(
        "SELECT (entry->'argument_schema')::text FROM state_kv, jsonb_array_elements(value->'action_types') entry \
         WHERE key = 'operator-projection:workflow:workflow.action-type-list' AND entry->>'name' = {} LIMIT 1",
        pg_quote_literal(action)
    );
    let found = db.query_single_readonly(&sql).await.ok()?;
    let schema = serde_json::from_str(&cell_str(found.rows.first()?, 0)).ok()?;
    fdai_agents::arguments::problem(&schema, parameters)
}

/// The number of copies that a person asked for. It belongs to an app in a cluster and to nothing else,
/// and a number from an earlier judgment never counts for this request.
pub fn with_replica_count(mut parameters: Value, action: &str, resource: &str, count: Option<i64>) -> Value {
    if fdai_agents::workload::Workload::of(resource).is_none() {
        return parameters;
    }
    if let Some(parameters) = parameters.as_object_mut() {
        parameters.remove(change::REPLICA_COUNT);
    }
    match count.filter(|_| action.starts_with("ops.scale-")) {
        Some(count) if parameters.is_object() => parameters[change::REPLICA_COUNT] = json!(count),
        Some(count) => parameters = json!({change::REPLICA_COUNT: count}),
        None => {}
    }
    parameters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_of_replicas_belongs_to_the_scaling_of_an_app_in_a_cluster() {
        const APP: &str = "scope-1/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks/namespaces/shop/deployments/web";
        let with = |old: Value, action: &str, resource: &str, count| with_replica_count(old, action, resource, count);
        assert_eq!(with(Value::Null, "ops.scale-out", APP, Some(5)), json!({"replica_count": 5}));
        assert_eq!(with(json!({"replica_count": 9}), "ops.scale-out", APP, None), json!({}));
        assert_eq!(with(Value::Null, "ops.restart-service", APP, Some(5)), Value::Null);
        assert_eq!(with(Value::Null, "ops.scale-out", "vm-1", Some(5)), Value::Null);
    }

    #[test]
    fn a_change_that_was_never_proven_is_still_one_that_fdai_can_make() {
        let vault = "scope-1/resource-group/rg/providers/microsoft.keyvault/vaults/kv";
        assert!(can_change("remediate.enable-purge-protection", &format!("resource:{vault}")));
        assert_eq!(fdai_agents::proof::of("remediate.enable-purge-protection", vault), Value::Null);
        assert!(!can_change("remediate.rotate-secret", vault));
    }

    const LABELS: &str = include_str!("../../../templates/operations/scripts/16-readable-text.js");

    #[test]
    fn every_action_that_a_person_can_ask_for_has_a_name() {
        let vm = "resource:scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm";
        assert!(executable_actions(vm).contains(&"ops.start-vm"));
        assert!(executable_actions("service-health:scope-1:event").is_empty());
        for action in change::EXECUTABLE_ACTIONS.iter().filter(|action| !action.starts_with("tool.")) {
            assert!(LABELS.contains(&format!("\"{action}\": [")), "{action}");
        }
    }
}
