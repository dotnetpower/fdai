// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Odin's weekly review: what the agents did, how well it worked, and what waits for people.

use super::*;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::{self, json};

const REVIEW_EVERY_S: i64 = 7 * 24 * 3600;
/// A rule that keeps the agents quiet for this long deserves another look.
const OLD_RULE_DAYS: i64 = 90;

pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    if !super::domain::is_due(tx, "review", REVIEW_EVERY_S).await? {
        return Ok(());
    }
    let Some(mut review) = measure(tx).await? else {
        return Ok(());
    };
    let portfolio = tx.state("portfolio").await?.unwrap_or(Value::Null);
    let unhealthy: Vec<&String> = portfolio["agents"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, state)| *state != "active")
        .map(|(agent, _)| agent)
        .collect();
    review["unhealthy_agents"] = json!(unhealthy);
    review["reason"] = json!(sentence(&review));
    let id = format!("portfolio-review:{}", tx.now_s / REVIEW_EVERY_S);
    tx.publish(NewEvent::new(topic::PORTFOLIO_REVIEW, id.clone(), id, review)).await.map(|_| ())
}

/// The numbers of the last seven days, from the event log.
async fn measure(tx: &mut AgentTx<'_>) -> Result<Option<Value>, String> {
    let rows = tx
        .sql(&format!(
            "WITH week AS (SELECT topic, payload, emitted_at FROM agent_event \
               WHERE emitted_at > statement_timestamp() - interval '7 days' AND topic IN \
                 ('{verdict}', '{run}', '{rollback}', '{approval}', '{outcome}', '{decision}', '{score}')), \
             verdicts AS (SELECT COALESCE(NULLIF(payload->>'goal', ''), 'other') AS goal, \
                 payload->>'route' AS route, count(*) AS n FROM week \
               WHERE topic = '{verdict}' AND payload->>'kind' = 'resource_verdict' GROUP BY 1, 2), \
             runs AS (SELECT payload->>'state' AS state, count(*) AS n FROM week \
               WHERE topic = '{run}' AND payload->>'state' IN ('succeeded', 'unverified', 'failed', \
                 'rolled_back', 'rollback_failed', 'replaced_by_another_change', 'expired') \
               GROUP BY 1), \
             restored AS (SELECT done.emitted_at - min(asked.emitted_at) AS took \
               FROM week done JOIN week asked ON asked.topic = '{rollback}' \
                 AND asked.payload->>'state' = 'requested' \
                 AND asked.payload->>'run_id' = done.payload->>'run_id' \
               WHERE done.topic = '{run}' AND done.payload->>'state' = 'rolled_back' \
               GROUP BY done.payload->>'run_id', done.emitted_at), \
             answered AS (SELECT answer.payload->>'decision' AS decision, \
                 answer.emitted_at - asked.emitted_at AS took \
               FROM week answer LEFT JOIN week asked ON asked.topic = '{approval}' \
                 AND asked.payload->>'decision' = 'requested' \
                 AND asked.payload->>'approval_id' = answer.payload->>'approval_id' \
               WHERE answer.topic = '{approval}' \
                 AND answer.payload->>'decision' IN ('approved', 'rejected', 'expired')) \
             SELECT jsonb_build_object( \
               'verdicts', (SELECT COALESCE(jsonb_object_agg(goal, routes), '{{}}') FROM \
                 (SELECT goal, jsonb_object_agg(route, n) AS routes FROM verdicts GROUP BY goal) g), \
               'proposals', (SELECT COALESCE(sum(n), 0) FROM verdicts WHERE route IN ('auto', 'hil')), \
               'changes', (SELECT COALESCE(jsonb_object_agg(state, n), '{{}}') FROM runs), \
               'median_minutes_to_restore', (SELECT round((percentile_cont(0.5) WITHIN GROUP \
                 (ORDER BY extract(epoch FROM took)) / 60)::numeric, 1) FROM restored), \
               'answers', (SELECT COALESCE(jsonb_object_agg(decision, n), '{{}}') FROM \
                 (SELECT decision, count(*) AS n FROM answered GROUP BY 1) a), \
               'median_minutes_to_answer', (SELECT round((percentile_cont(0.5) WITHIN GROUP \
                 (ORDER BY extract(epoch FROM took)) / 60)::numeric, 1) FROM answered \
                 WHERE decision <> 'expired' AND took IS NOT NULL), \
               'forecasts', (SELECT jsonb_build_object( \
                 'correct', count(*) FILTER (WHERE payload->>'outcome' = 'correct'), \
                 'wrong', count(*) FILTER (WHERE payload->>'outcome' = 'wrong'), \
                 'prevented', count(*) FILTER (WHERE payload->>'outcome' = 'prevented')) \
                 FROM week WHERE topic = '{outcome}'), \
               'forecast_kinds_with_too_few_outcomes', (SELECT count(*) FROM agent_state \
                 WHERE agent = 'Norns' AND starts_with(key, 'experience:{forecast_rule}') \
                   AND value->>'too_few' = 'true'), \
               'conflicts_for_people', (SELECT count(*) FROM week WHERE topic = '{decision}' \
                 AND payload->>'decision' = 'needs_a_person'), \
               'weakest_resources', (SELECT COALESCE(jsonb_agg(jsonb_build_object( \
                   'resource_ref', resource, 'score', score) ORDER BY score, resource), '[]') FROM \
                 (SELECT payload->>'resource_ref' AS resource, min((payload->>'score')::int) AS score \
                  FROM week WHERE topic = '{score}' GROUP BY 1 ORDER BY 2, 1 LIMIT 3) weak), \
               'old_quiet_rules', (SELECT count(*) FROM agent_state WHERE agent = 'Mimir' \
                 AND starts_with(key, 'active:') AND value->>'effect' = 'stop_proposing' \
                 AND updated_at < statement_timestamp() - interval '{OLD_RULE_DAYS} days'))::text",
            verdict = topic::VERDICT,
            run = topic::ACTION_RUN,
            rollback = topic::ROLLBACK,
            approval = topic::APPROVAL,
            outcome = topic::FORECAST_OUTCOME,
            decision = topic::ARBITRATION_DECISION,
            score = topic::RESILIENCE_SCORE,
            forecast_rule = super::learning::FORECAST_RULE,
        ))
        .await?;
    rows.first()
        .map(|row| {
            serde_json::from_str(cell(row, 0)).map_err(|_| String::from("weekly_review_not_readable"))
        })
        .transpose()
}

/// The review in a few sentences. It names only what happened.
fn sentence(review: &Value) -> String {
    let number = |value: &Value| value.as_i64().unwrap_or(0);
    let (changes, answers) = (&review["changes"], &review["answers"]);
    let undone = number(&changes["rolled_back"]);
    let failed = number(&changes["failed"]) + number(&changes["rollback_failed"]);
    let mut parts = vec![format!(
        "The agents proposed {} changes. {} worked, {undone} were undone, and {failed} failed",
        number(&review["proposals"]),
        number(&changes["succeeded"]),
    )];
    if let Some(minutes) = review["median_minutes_to_restore"].as_f64() {
        parts.push(format!("An undo took {minutes} minutes in the middle case"));
    }
    parts.push(format!(
        "People approved {}, refused {}, and did not answer {} questions",
        number(&answers["approved"]),
        number(&answers["rejected"]),
        number(&answers["expired"]),
    ));
    if let Some(minutes) = review["median_minutes_to_answer"].as_f64() {
        parts.push(format!("An answer took {minutes} minutes in the middle case"));
    }
    let (right, wrong) = (number(&review["forecasts"]["correct"]), number(&review["forecasts"]["wrong"]));
    if right + wrong > 0 {
        parts.push(format!("{right} of {} forecasts were correct", right + wrong));
    }
    let prevented = number(&review["forecasts"]["prevented"]);
    if prevented > 0 {
        parts.push(format!("{prevented} forecast problems did not happen after a change by FDAI"));
    }
    let few = number(&review["forecast_kinds_with_too_few_outcomes"]);
    if few > 0 {
        parts.push(format!("Too few forecasts of {few} kinds were settled to say how good they are"));
    }
    if let Some(weakest) = review["weakest_resources"][0]["resource_ref"].as_str() {
        let name = weakest.rsplit('/').next().unwrap_or(weakest);
        parts.push(format!("The least resilient resource is {name}"));
    }
    let old = number(&review["old_quiet_rules"]);
    if old > 0 {
        parts.push(format!(
            "{old} learned rules have stopped proposals for {OLD_RULE_DAYS} days or more. Check whether \
             they still fit"
        ));
    }
    let stopped: Vec<&str> =
        review["unhealthy_agents"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !stopped.is_empty() {
        parts.push(format!("These agents do not work normally: {}", stopped.join(", ")));
    }
    parts.join(". ") + "."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_review_names_only_what_happened() {
        let quiet = json!({"proposals": 0, "changes": {}, "answers": {}, "forecasts": {}});
        let text = sentence(&quiet);
        assert!(!text.contains("forecast") && !text.contains("middle case"), "{text}");
        let busy = json!({"proposals": 4, "changes": {"succeeded": 2, "rolled_back": 1},
            "answers": {"approved": 3, "expired": 1}, "median_minutes_to_restore": 2.5,
            "forecasts": {"correct": 1, "wrong": 1, "prevented": 3}, "forecast_kinds_with_too_few_outcomes": 1,
            "old_quiet_rules": 2,
            "weakest_resources": [{"resource_ref": "rg/vm-1", "score": 10}],
            "unhealthy_agents": ["Loki"]});
        let text = sentence(&busy);
        for part in ["2 worked, 1 were undone", "took 2.5 minutes", "1 of 2 forecasts", "3 forecast problems", "vm-1", "Loki",
            "2 learned rules", "Too few forecasts of 1 kinds"]
        {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}
