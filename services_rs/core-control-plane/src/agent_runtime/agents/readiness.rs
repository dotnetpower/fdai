// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Heimdall decides for each resource whether the agents see enough of it, and whether each agent
//! works as well as it usually does.

use super::*;
use fdai_agents::readiness::Dimensions;
use fdai_agents::{detect, spec::topic};
use fdai_http_runtime::serde_json::{self, json};

const RESOURCES_PER_EVENT: usize = 200;
const EVENTS_PER_ROUND: usize = 25;
const ROUND_EVERY_S: i64 = 300;
const HOURS_KEPT: usize = 72;
/// Fewer events than this in an hour say nothing about an agent.
const MIN_EVENTS: f64 = 20.0;
/// An agent that still answers this fast is not slow, whatever it usually needs.
const FAST_ENOUGH_S: f64 = 30.0;

/// Publishes the resources whose readiness changed. Forseti treats an unknown one as not ready.
pub(super) async fn check_resources(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let last = tx.state("readiness-round").await?.and_then(|value| value["at_s"].as_i64());
    if last.is_some_and(|at| at + ROUND_EVERY_S > tx.now_s) {
        return Ok(());
    }
    let limit = RESOURCES_PER_EVENT * EVENTS_PER_ROUND;
    let rows = tx
        .sql(&format!(
            "WITH seen AS (SELECT r.id AS resource_id FROM ontology_resource r \
                 WHERE r.object_type = 'Resource' AND COALESCE(( \
                   SELECT true FROM azure_telemetry_series s WHERE s.resource_id = r.id \
                     AND s.valid_at > statement_timestamp() - interval '25 hours' LIMIT 1), false)), \
               judged AS (SELECT DISTINCT to_id FROM ontology_link WHERE link_type = 'applies_to'), \
               stuck AS (SELECT DISTINCT ordering_key FROM agent_event_delivery \
                 WHERE state = 'dead'), \
               limits AS (SELECT EXISTS (SELECT 1 FROM state_kv WHERE key = '{}') AS loaded), \
               now AS (SELECT r.id, jsonb_build_object('discovery', true, \
                   'collector_configuration', seen.resource_id IS NOT NULL OR jsonb_array_length( \
                     CASE jsonb_typeof(r.properties#>'{{properties,properties,fdaiObservedSettings,diagnostic_settings}}') \
                       WHEN 'array' THEN r.properties#>'{{properties,properties,fdaiObservedSettings,diagnostic_settings}}' \
                       ELSE '[]' END) > 0, \
                   'telemetry', seen.resource_id IS NOT NULL, \
                   'detector_binding', judged.to_id IS NOT NULL, \
                   'pipeline_coverage', stuck.ordering_key IS NULL, \
                   'action_governance', limits.loaded) AS dimensions \
                 FROM ontology_resource r CROSS JOIN limits \
                 LEFT JOIN seen ON seen.resource_id = r.id \
                 LEFT JOIN judged ON judged.to_id = r.properties->>'type' \
                 LEFT JOIN stuck ON stuck.ordering_key = r.id WHERE r.object_type = 'Resource') \
             SELECT COALESCE(now.id, substr(known.key, 7)), now.dimensions::text FROM now \
             FULL JOIN (SELECT key, value FROM agent_state \
                 WHERE agent = 'Heimdall' AND starts_with(key, 'ready:')) AS known \
               ON known.key = 'ready:' || now.id \
             WHERE now.dimensions IS DISTINCT FROM known.value ORDER BY 1 LIMIT {limit}",
            crate::catalog_materializer::ACTION_TYPE_LIST_KEY
        ))
        .await?;
    for batch in rows.chunks(RESOURCES_PER_EVENT) {
        let mut decisions = serde_json::Map::new();
        for row in batch {
            let (id, dimensions) = (cell(row, 0), cell(row, 1));
            let key = format!("ready:{id}");
            if dimensions.is_empty() {
                tx.delete_state(&key).await?;
                decisions.insert(id.to_string(), Value::Null);
                continue;
            }
            let known: Dimensions = serde_json::from_str(dimensions)
                .map_err(|_| String::from("readiness_dimensions_invalid"))?;
            tx.set_state(&key, &json!(known)).await?;
            decisions.insert(
                id.to_string(),
                json!({"readiness": known.readiness(), "dimensions": known}),
            );
        }
        let round = tx.state("readiness-events").await?.and_then(|v| v["count"].as_i64()).unwrap_or(0) + 1;
        tx.set_state("readiness-events", &json!({"count": round})).await?;
        let payload = json!({"kind": "resource_readiness", "severity": "low", "resources": decisions});
        let key = format!("readiness:{round}");
        tx.publish(NewEvent::new(topic::DRIFT, "readiness", key, payload)).await?;
    }
    if rows.len() == limit {
        return Ok(());
    }
    tx.set_state("readiness-round", &json!({"at_s": tx.now_s})).await
}

/// Measures each agent once an hour and compares it with its own usual hour.
pub(super) async fn measure_agents(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let hour = tx.now_s / 3600;
    if tx.state("kpi-hour").await?.and_then(|value| value["hour"].as_i64()) == Some(hour) {
        return Ok(());
    }
    tx.set_state("kpi-hour", &json!({"hour": hour})).await?;
    let rows = tx
        .sql(
            "SELECT d.agent, count(*), \
               percentile_cont(0.95) WITHIN GROUP (ORDER BY \
                 extract(epoch FROM d.completed_at - e.emitted_at)), \
               avg((d.attempts > 1)::int) \
             FROM agent_event_delivery d JOIN agent_event e USING (seq) \
             WHERE d.state = 'done' AND d.completed_at > statement_timestamp() - interval '1 hour' \
             GROUP BY d.agent",
        )
        .await?;
    for row in &rows {
        let number = |index| cell(row, index).parse::<f64>().unwrap_or(0.0);
        if number(1) < MIN_EVENTS {
            continue;
        }
        let key = format!("kpi:{}", cell(row, 0));
        let mut kpi = tx.state(&key).await?.unwrap_or_else(|| json!({}));
        let mut worse = Vec::new();
        for (name, value, harmless, unit) in
            [("delay", number(2), FAST_ENOUGH_S, "s"), ("retries", number(3) * 100.0, 5.0, "%")]
        {
            let mut values: Vec<f64> = serde_json::from_value(kpi[name].clone()).unwrap_or_default();
            values.push(value);
            if values.len() > HOURS_KEPT {
                values.remove(0);
            }
            let found = detect::unusual_latest(&values, 0.5);
            if let Some(found) = found.filter(|found| found.score > 0.0 && found.latest > harmless) {
                worse.push(format!(
                    "{name} is {:.0} {unit}, usually {:.0} {unit}",
                    found.latest, found.expected
                ));
            }
            kpi[name] = json!(values);
        }
        kpi["worse"] = json!(worse.join(". "));
        tx.set_state(&key, &kpi).await?;
    }
    Ok(())
}
