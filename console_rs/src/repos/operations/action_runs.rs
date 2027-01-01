// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Actions that the agents work on now, from the current run records of Thor.
//!
//! `process_runtime` holds records of the retired Python Core only. Nothing continues them.

use super::*;

/// Records of one group that the page can show. The counts always cover every record.
const PER_GROUP: usize = 100;

/// Whether nobody has been asked about a run yet. Var keeps 20 questions open at most and lines up the
/// rest under this key, so most runs that need an approval are on no list of a person.
const LINED_UP_SQL: &str = "EXISTS (SELECT 1 FROM agent_state line WHERE line.agent = 'Var' \
    AND line.key = 'ask:agent-' || (run.value->>'run_id') \
        || CASE WHEN COALESCE(run.value->>'ask_round', '0') <> '0' THEN '-' || (run.value->>'ask_round') ELSE '' END)";

/// How many changes wait until somebody is asked about them.
pub(crate) fn lined_up_sql() -> String {
    format!(
        "SELECT count(*) FROM agent_state run WHERE run.agent = 'Thor' AND starts_with(run.key, 'run:') \
           AND run.value->>'state' = 'awaiting_approval' AND {LINED_UP_SQL}"
    )
}

/// `effect_missing` and `stopped` still wait for the decision about the rollback.
fn group_sql() -> String {
    format!("CASE \
    WHEN value->>'state' IN ('executing', 'executed', 'drill_observed', 'effect_missing', 'stopped', 'rolling_back') THEN 'running' \
    WHEN value->>'state' IN ('planned', 'held', 'queued') THEN 'queued' \
    WHEN value->>'state' = 'awaiting_approval' AND {LINED_UP_SQL} THEN 'lined_up' \
    WHEN value->>'state' = 'awaiting_approval' THEN 'waiting' \
    WHEN value->>'state' = 'recommended' THEN 'recommended' \
    ELSE 'ended' END")
}

fn counts_sql() -> String {
    format!(
        "SELECT {} AS grp, count(*), \
                count(*) FILTER (WHERE updated_at > NOW() - interval '24 hours'), \
                count(*) FILTER (WHERE COALESCE(value->>'mode', '') <> 'enforce') \
         FROM agent_state run WHERE agent = 'Thor' AND starts_with(key, 'run:') GROUP BY 1",
        group_sql()
    )
}

/// The newest records of every group, each with the steps that were really recorded.
fn runs_sql() -> String {
    let group = group_sql();
    format!(
        "WITH run AS ( \
           SELECT value, updated_at, {group} AS grp, \
                  row_number() OVER (PARTITION BY {group} ORDER BY updated_at DESC, key) AS n \
           FROM agent_state run WHERE agent = 'Thor' AND starts_with(key, 'run:') \
         ), shown AS (SELECT * FROM run WHERE n <= {PER_GROUP}), step AS ( \
           SELECT payload->>'run_id' AS run_id, \
                  jsonb_agg(jsonb_build_object('state', payload->>'state', 'at', \
                    to_char(emitted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) ORDER BY seq) AS steps \
           FROM agent_event WHERE topic = 'object.action-run' \
             AND payload->>'run_id' IN (SELECT value->>'run_id' FROM shown) GROUP BY 1 \
         ) \
         SELECT grp, jsonb_strip_nulls(jsonb_build_object( \
                  'run_id', value->'run_id', 'state', value->'state', 'mode', value->'mode', \
                  'action_type', value->'action_type', 'rule_id', value->'rule_id', \
                  'reason', value->'reason', 'hold_reason', value->'hold_reason', 'by_hand', value->'by_hand', \
                  'severity', value->'severity', \
                  'resource_ref', value->'resource_ref', 'resource_name', value->'resource_name', \
                  'resource_type', value->'resource_type', 'correlation_id', value->'correlation_id', \
                  'requested_by', value->'requested_by', 'approver', value->'approver', \
                  'schedule_id', value->'schedule_id', 'rollback', value->'rollback', \
                  'rollback_contract', value->'rollback_contract', 'health', value->'health', \
                  'drill', value->'drill'))::text, \
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                COALESCE(steps, '[]'::jsonb)::text \
         FROM shown LEFT JOIN step ON step.run_id = value->>'run_id' ORDER BY updated_at DESC, value->>'run_id'"
    )
}

/// `Null` when the records could not be read, so the page never shows a missing answer as "none".
pub(super) async fn fetch_action_runs(db: &DbHandle) -> Value {
    let (counts_sql, runs_sql) = (counts_sql(), runs_sql());
    let (Ok(counts), Ok(runs)) = tokio::join!(
        db.query_single_readonly(&counts_sql),
        db.query_single_readonly(&runs_sql),
    ) else {
        return Value::Null;
    };
    let of = |group: &str, column: usize| {
        counts
            .rows
            .iter()
            .find(|row| cell_str(row, 0) == group)
            .and_then(|row| cell_i64(row, column))
            .unwrap_or(0)
    };
    let items: Vec<Value> = runs
        .rows
        .iter()
        .map(|row| {
            let mut item = parse_json_cell(row, 1);
            if let Some(fields) = item.as_object_mut() {
                fields.insert(String::from("group"), json!(cell_str(row, 0)));
                fields.insert(String::from("updated_at"), json!(cell_str(row, 2)));
                fields.insert(String::from("steps"), parse_json_cell(row, 3));
            }
            item
        })
        .collect();
    json!({
        "counts": {
            "running": of("running", 1),
            "queued": of("queued", 1),
            "waiting": of("waiting", 1),
            "lined_up": of("lined_up", 1),
            "waiting_practice": of("waiting", 3),
            "recommended": of("recommended", 1),
            "ended": of("ended", 1),
            "ended_24h": of("ended", 2),
        },
        "items": items,
    })
}

/// The actions of today together with the stored process records of the earlier version.
pub async fn fetch_processes(db: &DbHandle) -> Value {
    let (mut data, runs) = tokio::join!(fetch_workflows_and_processes(db), fetch_action_runs(db));
    if data["measurement_status"] == "measured" {
        data["action_runs"] = runs;
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn runs_are_grouped_by_what_they_do_now_and_keep_their_recorded_steps() {
        let graph = TestGraph::create("action_runs", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE agent_state (agent text, key text, value jsonb, updated_at timestamptz DEFAULT now()); \
                 CREATE TABLE agent_event (seq bigint, topic text, payload jsonb, emitted_at timestamptz DEFAULT now()); \
                 INSERT INTO agent_state (agent, key, value, updated_at) VALUES \
                   ('Thor', 'run:a', '{\"run_id\": \"a\", \"state\": \"executing\", \"mode\": \"enforce\"}', now()), \
                   ('Thor', 'run:b', '{\"run_id\": \"b\", \"state\": \"awaiting_approval\", \"mode\": \"shadow\"}', now()), \
                   ('Thor', 'run:l', '{\"run_id\": \"l\", \"state\": \"awaiting_approval\", \"mode\": \"shadow\", \"ask_round\": 2}', now()), \
                   ('Var', 'ask:agent-l-2', '{}', now()), ('Var', 'open:agent-b', '{}', now()), \
                   ('Thor', 'run:r', '{\"run_id\": \"r\", \"state\": \"recommended\", \"mode\": \"shadow\"}', now()), \
                   ('Thor', 'run:c', '{\"run_id\": \"c\", \"state\": \"held\", \"mode\": \"enforce\"}', now()), \
                   ('Thor', 'run:d', '{\"run_id\": \"d\", \"state\": \"succeeded\", \"mode\": \"enforce\"}', now()), \
                   ('Thor', 'run:e', '{\"run_id\": \"e\", \"state\": \"failed\", \"mode\": \"enforce\"}', now() - interval '3 days'), \
                   ('Thor', 'waiting:c', '{\"run_id\": \"c\"}', now()), \
                   ('Var', 'run:x', '{\"run_id\": \"x\", \"state\": \"executing\"}', now()); \
                 INSERT INTO agent_event (seq, topic, payload) VALUES \
                   (2, 'object.action-run', '{\"run_id\": \"a\", \"state\": \"executing\"}'), \
                   (1, 'object.action-run', '{\"run_id\": \"a\", \"state\": \"planned\"}'), \
                   (3, 'object.verdict', '{\"run_id\": \"a\", \"state\": \"other\"}')",
            )
            .await;
        let runs = fetch_action_runs(&graph.writable()).await;
        assert_eq!(
            runs["counts"],
            json!({"running": 1, "queued": 1, "waiting": 1, "lined_up": 1, "waiting_practice": 1, "recommended": 1, "ended": 2, "ended_24h": 1})
        );
        let items = runs["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(items.len(), 7);
        let lined_up = graph.writable().query_single_readonly(&lined_up_sql()).await.expect("count");
        assert_eq!(cell_str(&lined_up.rows[0], 0), "1", "the chat names the same number");
        let running = items.iter().find(|item| item["run_id"] == "a").cloned().unwrap_or_default();
        assert_eq!(running["group"], "running");
        assert_eq!(running["steps"][0]["state"], "planned");
        assert_eq!(running["steps"].as_array().map(Vec::len), Some(2));
    }
}
