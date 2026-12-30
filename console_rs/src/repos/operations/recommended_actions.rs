// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Changes that the agents recommend and that nobody has to approve. Reads only.
//!
//! An edition without the approval queue asks nobody. Thor keeps the change as `recommended` until
//! the problem is gone. With an approval queue the same change is a question, so this list is empty.
//! Drills are left out: they test FDAI itself, and nobody carries one out by hand.

use super::*;

const LISTED: usize = 1000;

pub async fn fetch_recommended_actions(db: &DbHandle) -> Value {
    let sql = format!(
        "SELECT value->>'run_id', value->>'action_type', value->>'resource_ref', \
                COALESCE(value->>'resource_name', ''), COALESCE(value->>'rule_id', ''), \
                lower(COALESCE(value->>'severity', '')) \
         FROM agent_state WHERE agent = 'Thor' AND starts_with(key, 'run:') \
           AND value->>'state' = 'recommended' \
           AND COALESCE(value->'drill', 'null'::jsonb) IN ('null'::jsonb, 'false'::jsonb) \
         ORDER BY array_position(ARRAY['critical', 'high', 'medium', 'low'], lower(value->>'severity')), key \
         LIMIT {}",
        LISTED + 1
    );
    let Ok(rows) = db.query_single_readonly(&sql).await else {
        return json!({ "measurement_status": "not-measured", "reason": "postgres_unreachable", "actions": [] });
    };
    let fields = ["run_id", "action_type", "resource_ref", "resource_name", "rule_id", "severity"];
    let actions: Vec<Value> = rows
        .rows
        .iter()
        .take(LISTED)
        .map(|row| fields.iter().enumerate().map(|(i, name)| (name.to_string(), json!(cell_str(row, i)))).collect())
        .collect();
    json!({ "measurement_status": "measured", "actions": actions, "more": rows.rows.len() > LISTED })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn without_a_database_nothing_is_claimed() {
        let answer = fetch_recommended_actions(&DbHandle::from_dsn_opt(None, Default::default())).await;
        assert_eq!(answer["measurement_status"], "not-measured");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_recommended_changes_are_listed_the_most_severe_first() {
        let graph = crate::repos::test_graph::TestGraph::create("recommended_actions", &[], &[]).await;
        let mut sql = String::from(
            "DROP TABLE IF EXISTS agent_state; \
             CREATE TABLE agent_state (agent text, key text, value jsonb, updated_at timestamptz DEFAULT now());",
        );
        for (id, state, severity, drill) in [
            ("a-low", "recommended", "low", "null"),
            ("b-none", "recommended", "", "null"),
            ("c-high", "recommended", "High", "null"),
            ("d-asked", "awaiting_approval", "critical", "null"),
            ("e-drill", "recommended", "critical", "{\"kind\": \"undo\"}"),
        ] {
            sql.push_str(&format!(
                "INSERT INTO agent_state VALUES ('Thor', 'run:{id}', '{{\"run_id\": \"{id}\", \
                 \"action_type\": \"remediate.tag-add\", \"resource_ref\": \"scope-1/vm\", \"rule_id\": \"r\", \
                 \"severity\": \"{severity}\", \"state\": \"{state}\", \"drill\": {drill}}}');"
            ));
        }
        graph.run(&sql).await;
        let answer = fetch_recommended_actions(&graph.writable()).await;
        graph.remove().await;

        let ids: Vec<&str> = answer["actions"].as_array().unwrap().iter().filter_map(|a| a["run_id"].as_str()).collect();
        assert_eq!(ids, ["c-high", "a-low", "b-none"]);
        assert_eq!((&answer["more"], &answer["actions"][0]["severity"]), (&json!(false), &json!("high")));
    }
}
