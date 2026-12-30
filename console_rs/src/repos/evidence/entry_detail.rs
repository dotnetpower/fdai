// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The stored values of an audit record that the screens need for a sentence.

/// The parts of a stored record that say what happened, in the shape the operator service returns
/// (`entry`). Filtered lists and older pages read the ledger directly and need them too.
const ENTRY_DETAIL_KEYS: &[&str] = &[
    "agent",
    "approver",
    "cause_topic",
    "changes_in_hour",
    "contract",
    "decision",
    "drill",
    "gate_route",
    "hypothesis",
    "initiator",
    "kind",
    "measured_severity",
    "outcome",
    "own_request",
    "predicted_outcome",
    "previous_state",
    "reason",
    "requested_by",
    "resource_name",
    "resource_ref",
    "resource_type",
    "rollback",
    "route",
    "rule_title",
    "score",
    "severity",
    "state",
    "symptom",
    "title",
];

/// Settings that a person changed in the Console. Their sentences need the values, in stored types.
const SETTING_CHANGE_KINDS: &str = "'governance.monitoring_setting_changed', \
    'governance.azure_setting_changed', 'governance.normal_work_changed'";
const SETTING_DETAIL_KEYS: &[&str] = &[
    "actor_id",
    "actor_name",
    "amount",
    "amount_before",
    "changed",
    "details",
    "failed",
    "kept",
    "name",
    "phase",
    "principal",
    "registered",
];

pub(super) fn entry_detail_sql() -> String {
    let mut pairs: Vec<String> = ENTRY_DETAIL_KEYS
        .iter()
        .map(|k| format!("'{k}', entry->>'{k}'"))
        .collect();
    let of_setting = |stored: &str| {
        format!("CASE WHEN action_kind IN ({SETTING_CHANGE_KINDS}) THEN entry->'{stored}' END")
    };
    pairs.extend(SETTING_DETAIL_KEYS.iter().map(|k| format!("'{k}', {}", of_setting(k))));
    pairs.push(format!("'actor_id_name', {}", of_setting("actor_name")));
    format!("json_strip_nulls(json_build_object({}))::text", pairs.join(", "))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::db::cell_str;
    use serde_json::{json, Value};

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_setting_change_keeps_the_values_of_its_sentence() {
        let graph = crate::repos::test_graph::TestGraph::create("setting_entry", &[], &[]).await;
        let stored = json!({
            "kind": "budget", "phase": "applied", "changed": 1, "failed": 0, "kept": true, "name": "",
            "amount": 40, "amount_before": null, "actor_id": "account-1", "actor_name": "a@example.com",
            "details": [{ "name": "sub-1", "amount": 5 }]
        });
        let sql = format!(
            "SELECT {} FROM (VALUES (1, 'governance.azure_setting_changed', '{stored}'::jsonb), \
             (2, 'incident.opened', '{stored}'::jsonb)) AS log(seq, action_kind, entry) ORDER BY seq",
            entry_detail_sql()
        );
        let found = graph.db.query_single_readonly(&sql).await;
        graph.remove().await;
        let shown: Vec<Value> = found
            .expect("rows")
            .rows
            .iter()
            .map(|row| serde_json::from_str(&cell_str(row, 0)).expect("json"))
            .collect();
        let mut wanted = stored.clone();
        wanted["actor_id_name"] = json!("a@example.com");
        wanted.as_object_mut().expect("object").remove("amount_before");
        assert_eq!(shown, [wanted, json!({ "kind": "budget" })]);
    }
}
