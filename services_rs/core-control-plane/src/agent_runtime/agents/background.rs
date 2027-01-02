// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What FDAI already knows about a problem: measured causes and its own earlier fixes. The agents
//! discuss with it and people read it before they decide. It never changes a judgment.

use super::*;
use crate::telemetry_concept_map::canonical_concept_for_metric;
use fdai_http_runtime::serde_json;

/// Adds `likely_causes` and `fixed_before` to a problem, each only when something is known.
pub(super) async fn add(tx: &mut AgentTx<'_>, problem: &mut Value) -> Result<(), String> {
    let (rule, resource) = (text(problem, "rule_id"), text(problem, "resource_ref"));
    if resource.is_empty() {
        return Ok(());
    }
    let metric = ["signal.anomaly.", "signal.forecast."].iter().find_map(|kind| rule.strip_prefix(kind));
    let found = match metric {
        Some(metric) => ("likely_causes", likely_causes(tx, resource, metric).await?),
        None => ("fixed_before", fixed_before(tx, rule, resource).await?),
    };
    if !found.1.is_null() {
        problem[found.0] = found.1;
    }
    Ok(())
}

/// What the comparison of the telemetry found to change before this metric, the strongest first. A
/// pass of the comparison renews what it still finds, so an old entry supports nothing.
async fn likely_causes(tx: &mut AgentTx<'_>, resource: &str, metric: &str) -> Result<Value, String> {
    let rows = tx
        .sql(&format!(
            "SELECT jsonb_agg(jsonb_build_object('resource_ref', cause, 'concept', concept, \
               'strength', strength, 'evidence', id) ORDER BY strength DESC, id)::text FROM ( \
               SELECT id, properties->>'cause_ref' AS cause, \
                 split_part(properties->>'mechanism', ' -> ', 1) AS concept, \
                 (properties->>'confidence')::float8 AS strength \
               FROM ontology_resource WHERE object_type = 'CausalHypothesis' \
                 AND properties->>'status' = 'supported' \
                 AND lower(properties->>'effect_ref') = lower({}) \
                 AND split_part(properties->>'mechanism', ' -> ', 2) = {} \
                 AND updated_at > statement_timestamp() - interval '1 day' \
               ORDER BY strength DESC, id LIMIT 3) AS found",
            pg_quote_literal(resource),
            pg_quote_literal(canonical_concept_for_metric(metric))
        ))
        .await?;
    Ok(first_json(&rows))
}

/// Changes of FDAI that worked for the same rule on the same resource. The problem is open again, so
/// something put the old setting back. A rehearsal fixed nothing and comes again by plan.
async fn fixed_before(tx: &mut AgentTx<'_>, rule: &str, resource: &str) -> Result<Value, String> {
    if rule == super::learning::UNDO_REHEARSAL {
        return Ok(Value::Null);
    }
    let rows = tx
        .sql(&format!(
            "SELECT CASE WHEN count(*) > 0 THEN jsonb_build_object('times', count(*), \
               'last', to_char(max(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD'))::text END \
             FROM case_history WHERE purpose = 'agent_learning' AND outcome_label = 'succeeded' \
               AND metadata->>'mode' = 'enforce' AND metadata->>'rule_id' = {} \
               AND metadata->>'resource_ref' = {}",
            pg_quote_literal(rule),
            pg_quote_literal(resource)
        ))
        .await?;
    Ok(first_json(&rows))
}

fn first_json(rows: &[Vec<Option<String>>]) -> Value {
    rows.first().and_then(|row| serde_json::from_str(cell(row, 0)).ok()).unwrap_or(Value::Null)
}

/// The same for a person who approves, or nothing.
pub(super) fn describe(request: &Value) -> String {
    let causes: Vec<String> = request["likely_causes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|cause| {
            let resource = text(cause, "resource_ref");
            let name = resource.rsplit('/').next().unwrap_or(resource);
            format!("{} on {name}", text(cause, "concept").replace('_', " "))
        })
        .collect();
    let mut told = String::new();
    if !causes.is_empty() {
        told = format!(
            " In the measurements, this came before the problem: {}. That is a hint and no proof.",
            causes.join(", ")
        );
    }
    let fixed = &request["fixed_before"];
    match fixed["times"].as_u64() {
        Some(1) => told += &format!(" FDAI fixed this on {}, and it came back.", text(fixed, "last")),
        Some(times) => {
            told += &format!(
                " FDAI fixed this {times} times, the last time on {}, and it came back.",
                text(fixed, "last")
            );
        }
        None => {}
    }
    told
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn a_person_reads_only_what_is_known() {
        assert_eq!(describe(&json!({"likely_causes": null, "fixed_before": null})), "");
        let known = json!({
            "likely_causes": [{"resource_ref": "/s/db-1", "concept": "latency_degradation"}],
            "fixed_before": {"times": 2, "last": "2026-12-20"},
        });
        let told = describe(&known);
        assert!(told.contains("latency degradation on db-1. That is a hint"), "{told}");
        assert!(told.contains("2 times, the last time on 2026-12-20"), "{told}");
    }
}
