// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Huginn turns outside signals into events, once each.

use super::*;
use fdai_agents::python_task::Cron;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::{self, json};

/// Each series reads three days of single points, so a round stays short.
const SERIES_PER_TICK: usize = 250;
/// The collectors read the last points of an hour a few minutes after it ends.
const SETTLE_MINUTES: i64 = 10;
const HANDOVER_TAG: &str = "lifecycle-stage";

/// A signal that a collector or a webhook received.
#[derive(Clone, Debug, Default)]
pub struct IncomingSignal {
    /// A resource id, or `*` when every resource may have changed.
    pub resource_id: String,
    pub resource_type: String,
    pub change_kind: String,
    pub source: String,
    /// The sender's own id. A signal that is sent again with the same id is ignored.
    pub source_event_id: Option<String>,
    /// Who caused the change, when the sender knows it.
    pub initiator: Option<String>,
    /// What the sender measured, in words. Without it the symptom's name is the reason.
    pub detail: Option<String>,
}

fn is_security(signal: &IncomingSignal) -> bool {
    let kind = signal.change_kind.to_ascii_lowercase();
    let from = format!("{} {}", signal.resource_type, signal.source).to_ascii_lowercase();
    ["threat", "security", "defender", "attack", "access_denied"]
        .iter()
        .any(|word| kind.contains(word) || from.contains(word))
}

/// The events for one signal. Every signal can mean a new configuration, so Forseti checks the
/// resource again. A symptom is also an event of its own.
pub(crate) fn normalize(signal: &IncomingSignal, now_s: i64) -> Vec<NewEvent> {
    let IncomingSignal { resource_id, resource_type, change_kind, source, .. } = signal;
    // Without a sender id, equal symptoms within half a minute count as one. A change counts each
    // time, because the policy check may have read the resource between the two.
    let sender = signal.source_event_id.clone().filter(|id| !id.trim().is_empty());
    let seed_of = |without_id: i64| {
        let identity = sender.clone().unwrap_or_else(|| without_id.to_string());
        format!("{source}|{change_kind}|{resource_id}|{identity}")
    };
    let (seed, symptom_seed) = (seed_of(now_s), seed_of(now_s / 30));
    let correlation = short_id("signal", &seed);
    let payload = json!({
        "kind": format!("change.{change_kind}"),
        "resource_ref": resource_id,
        "resource_type": resource_type,
        "change_kind": change_kind,
        "source": source,
        "initiator": signal.initiator,
    });
    let mut events = vec![NewEvent::new(
        topic::CHANGE,
        correlation.clone(),
        format!("change:{seed}"),
        payload.clone(),
    )
    .ordered_by(resource_id.clone())];
    // A team hands a scope over to another team, so Forseti reviews what is still open there.
    let handover = change_kind.to_ascii_lowercase().ends_with("ownership_transfer");
    let symptom = matches!(
        change_kind.as_str(),
        "anomaly" | "metric_stress_critical" | super::super::LOG_ERROR_BURST | super::super::METRIC_STRESS
    );
    if (symptom || handover || is_security(signal)) && resource_id != "*" {
        let mut payload = payload;
        payload["kind"] = json!(if handover {
            "signal.handover"
        } else if is_security(signal) {
            "signal.security"
        } else {
            "signal.symptom"
        });
        payload["symptom"] = json!(change_kind);
        if let Some(detail) = &signal.detail {
            payload["reason"] = json!(detail);
        }
        events.push(
            NewEvent::new(topic::EVENT, correlation, format!("signal:{symptom_seed}"), payload)
                .ordered_by(resource_id.clone()),
        );
    }
    events
}

/// Publishes the newest hour of every metric and the newest day of every cost series, with the
/// history that the detecting agents need.
pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<u64, String> {
    let metrics = publish_metric_samples(tx).await?;
    publish_cost_samples(tx).await?;
    publish_handovers(tx).await?;
    publish_schedules(tx).await?;
    Ok(if metrics == SERIES_PER_TICK { 0 } else { 60 })
}

/// A tag on a resource or on its group asks for a handover review. Each tag asks once.
async fn publish_handovers(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let rows = tx
        .sql(&format!(
            "SELECT COALESCE(tagged.id, substr(asked.key, 10)), tagged.id IS NOT NULL, \
               COALESCE(tagged.type, '') FROM \
               (SELECT id, properties->>'type' AS type FROM ontology_resource \
                WHERE object_type = 'Resource' \
                  AND properties->'properties'->'tags'->>'{HANDOVER_TAG}' = 'handoff') AS tagged \
             FULL JOIN (SELECT key FROM agent_state \
                WHERE agent = 'Huginn' AND starts_with(key, 'handover:')) AS asked \
               ON asked.key = 'handover:' || tagged.id \
             WHERE tagged.id IS NULL OR asked.key IS NULL ORDER BY 1 LIMIT 50"
        ))
        .await?;
    for row in &rows {
        let (resource, key) = (cell(row, 0), format!("handover:{}", cell(row, 0)));
        if cell(row, 1) != "t" {
            tx.delete_state(&key).await?;
            continue;
        }
        tx.set_state(&key, &json!({"at_s": tx.now_s})).await?;
        let signal = IncomingSignal {
            resource_id: resource.to_string(),
            resource_type: cell(row, 2).to_string(),
            change_kind: String::from("ownership_transfer"),
            source: String::from("fdai.inventory.tag"),
            ..IncomingSignal::default()
        };
        for event in normalize(&signal, tx.now_s) {
            tx.publish(event).await?;
        }
    }
    Ok(())
}

/// Turns each due time of a Python schedule into one signal.
async fn publish_schedules(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let rows = tx
        .sql(&format!(
            "SELECT task_id, cron_expression, resource_ref, event_payload::text, \
               GREATEST(extract(epoch FROM last_run)::bigint, \
                 (event_payload->>'since_s')::bigint), created_by, \
               (SELECT created_by FROM python_task_artifact \
                 WHERE artifact_ref = event_payload->>'artifact_ref') FROM scheduled_task \
             WHERE enabled AND event_type = '{}' AND resource_ref IS NOT NULL \
             ORDER BY last_run NULLS FIRST LIMIT 200 FOR UPDATE SKIP LOCKED",
            super::super::tasks::EVENT_TYPE
        ))
        .await?;
    for row in &rows {
        let since = cell(row, 4).parse().unwrap_or(tx.now_s);
        let due: Option<i64> = Cron::parse(cell(row, 1)).and_then(|cron| cron.due(since, tx.now_s));
        let Some(due) = due else {
            continue;
        };
        let plan: Value = serde_json::from_str(cell(row, 3)).unwrap_or(Value::Null);
        let people = [cell(row, 5), cell(row, 6)];
        let event = super::super::tasks::due_event(cell(row, 0), cell(row, 2), &plan, &people, due);
        tx.publish(event).await?;
        tx.sql(&format!(
            "UPDATE scheduled_task SET last_run = to_timestamp({due}) WHERE task_id = {}",
            pg_quote_literal(cell(row, 0))
        ))
        .await?;
    }
    Ok(())
}

/// Publishes each finished hour of each metric once, with the 72 hours before it.
///
/// The collectors write single points, and those points move to the hourly table only after days. So
/// the hours are built from both tables. One pass per hour looks at everything that arrived since the
/// pass before the last one, because a collector can deliver an hour late.
async fn publish_metric_samples(tx: &mut AgentTx<'_>) -> Result<usize, String> {
    let now = tx
        .sql(&format!(
            "SELECT to_char(date_trunc('hour', clock_timestamp() - interval '{SETTLE_MINUTES} minutes') \
               AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             (SELECT COALESCE(max(id), 0) FROM azure_telemetry_series)"
        ))
        .await?;
    let Some(now) = now.first() else {
        return Ok(0);
    };
    let mut pass = tx.state("metric-cursor").await?.unwrap_or_else(|| json!({}));
    if text(&pass, "until").is_empty() || (pass["done"] == true && text(&pass, "until") != cell(now, 0)) {
        let newest: i64 = cell(now, 1).parse().map_err(|_| String::from("metric_id_invalid"))?;
        let (before_last, last) = (pass["marks"][0].as_i64(), pass["marks"][1].as_i64());
        // The first pass starts with the newest hours, because older ones tell nothing new.
        let hours = if before_last.is_some() { 24 } else { 2 };
        pass = json!({
            "until": cell(now, 0), "from_id": before_last.unwrap_or(0), "hours": hours,
            "marks": [last, newest], "done": false,
        });
    } else if pass["done"] == true {
        return Ok(0);
    }
    let until = pg_quote_literal(text(&pass, "until"));
    // The scalar subquery makes PostgreSQL look up each key. As `NOT EXISTS` it compared every series
    // with every event, which took longer than the time limit with 15,000 resources.
    let rows = tx
        .sql(&format!(
            "WITH due AS ( \
               SELECT * FROM ( \
                 SELECT date_trunc('hour', valid_at) AS hour, subscription_id, resource_id, \
                   metric_or_change_concept AS concept, max(resource_type) AS resource_type, \
                   'sample:' || resource_id || '|' || metric_or_change_concept || ':' || \
                     to_char(date_trunc('hour', valid_at) AT TIME ZONE 'UTC', \
                       'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS key \
                 FROM azure_telemetry_series \
                 WHERE id > {from_id} AND valid_at < {until}::timestamptz \
                   AND valid_at >= {until}::timestamptz - interval '{hours} hours' \
                   AND metric_or_change_concept !~ '^(activity|arm_change|domain|cost)_' \
                 GROUP BY 1, 2, 3, 4) AS found \
               WHERE COALESCE((SELECT false FROM agent_event e \
                 WHERE e.topic = '{topic}' AND e.idempotency_key = found.key), true) \
               ORDER BY hour, key LIMIT {SERIES_PER_TICK}) \
             SELECT due.key, due.resource_id, due.resource_type, due.concept, \
               to_char(due.hour AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
               due.hour < {until}::timestamptz - interval '1 hour', \
               (SELECT jsonb_agg(value ORDER BY hour)::text FROM ( \
                  SELECT hour, sum(total) / sum(points) AS value FROM ( \
                    SELECT date_trunc('hour', s.valid_at) AS hour, sum(s.value) AS total, \
                      count(*) AS points FROM azure_telemetry_series s \
                    WHERE s.resource_id = due.resource_id \
                      AND s.metric_or_change_concept = due.concept \
                      AND s.subscription_id = due.subscription_id \
                      AND s.valid_at >= due.hour - interval '71 hours' \
                      AND s.valid_at < due.hour + interval '1 hour' GROUP BY 1 \
                    UNION ALL \
                    SELECT h.bucket_hour, h.avg_val * h.sample_count, h.sample_count \
                    FROM azure_telemetry_rollup_hourly h \
                    WHERE h.resource_id = due.resource_id \
                      AND h.metric_or_change_concept = due.concept \
                      AND h.subscription_id = due.subscription_id \
                      AND h.bucket_hour BETWEEN due.hour - interval '71 hours' AND due.hour \
                  ) AS parts GROUP BY hour) AS hours) \
             FROM due ORDER BY due.hour, due.key",
            from_id = pass["from_id"].as_i64().unwrap_or(0),
            hours = pass["hours"].as_i64().unwrap_or(2),
            topic = topic::EVENT,
        ))
        .await?;
    for row in &rows {
        let (key, resource, concept) = (cell(row, 0), cell(row, 1), cell(row, 3));
        let values: Value = serde_json::from_str(cell(row, 6)).unwrap_or(Value::Null);
        let payload = json!({
            "kind": "sample.metric", "resource_ref": resource, "resource_type": cell(row, 2),
            "concept": concept, "hour": cell(row, 4), "late": cell(row, 5) == "t", "values": values,
        });
        tx.publish(
            NewEvent::new(topic::EVENT, short_id("sample", key), key, payload)
                .ordered_by(format!("{resource}|{concept}")),
        )
        .await?;
    }
    pass["done"] = json!(rows.len() < SERIES_PER_TICK);
    tx.set_state("metric-cursor", &pass).await?;
    Ok(rows.len())
}

async fn publish_cost_samples(tx: &mut AgentTx<'_>) -> Result<(), String> {
    // A day without a row for a service cost nothing, so a new service starts from zero.
    // The latest day is still incomplete, so the day before it is the newest usable one.
    let rows = tx
        .sql(
            "WITH daily AS ( \
               SELECT c.scope_id, c.service_id, c.currency, c.event_day, sum(o.amount) AS amount \
               FROM cost_observation_current c JOIN cost_observation o USING (observation_id) \
               WHERE c.event_day < (statement_timestamp() AT TIME ZONE 'UTC')::date - 1 \
                 AND c.event_day >= (statement_timestamp() AT TIME ZONE 'UTC')::date - 45 \
               GROUP BY 1, 2, 3, 4), \
             days AS (SELECT DISTINCT scope_id, currency, event_day FROM daily), \
             services AS (SELECT DISTINCT scope_id, service_id, currency FROM daily) \
             SELECT s.scope_id, s.service_id, s.currency, max(event_day)::text, \
               jsonb_agg(COALESCE(amount, 0) ORDER BY event_day)::text, \
               sum(avg(COALESCE(amount, 0))) OVER (PARTITION BY s.scope_id, s.currency) \
             FROM services s JOIN days USING (scope_id, currency) \
               LEFT JOIN daily USING (scope_id, service_id, currency, event_day) \
             GROUP BY 1, 2, 3 HAVING max(event_day) \
               > (statement_timestamp() AT TIME ZONE 'UTC')::date - 5 \
             ORDER BY 1, 2, 3 LIMIT 500",
        )
        .await?;
    for row in &rows {
        let (scope, service, currency, day) = (cell(row, 0), cell(row, 1), cell(row, 2), cell(row, 3));
        let series = format!("cost:{scope}|{service}|{currency}");
        let key = format!("sample:{series}:{day}");
        let values: Value = serde_json::from_str(cell(row, 4)).unwrap_or(Value::Null);
        let payload = json!({
            "kind": "sample.cost", "scope": scope, "service": service, "currency": currency,
            "resource_ref": scope, "day": day, "values": values,
            "scope_amount": cell(row, 5).parse::<f64>().ok(),
        });
        tx.publish(
            NewEvent::new(topic::EVENT, short_id("sample", &key), key, payload).ordered_by(series),
        )
        .await?;
    }
    Ok(())
}
