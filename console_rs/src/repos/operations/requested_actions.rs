//! What a person can ask the agents to do for an incident or a finding.

use super::*;
use fdai_agents::change;
use fdai_http_runtime::pg_adapter::pg_quote_literal;

/// The actions that the executor can carry out on the resource of an incident.
pub(super) fn executable_actions(resource: &str) -> Vec<&'static str> {
    change::requestable(resource.trim_start_matches("resource:"))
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

#[cfg(test)]
mod tests {
    use super::*;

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
