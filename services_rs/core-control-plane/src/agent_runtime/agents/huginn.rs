//! Huginn turns outside signals into events, once each.

use super::*;
use fdai_agents::python_task::Cron;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::{self, json};

const SERIES_PER_TICK: usize = 200;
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
    // Without a sender id, equal signals within half a minute count as one.
    let identity = signal
        .source_event_id
        .clone()
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| (now_s / 30).to_string());
    let seed = format!("{source}|{change_kind}|{resource_id}|{identity}");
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
    let symptom = matches!(change_kind.as_str(), "anomaly" | "metric_stress_critical");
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
        events.push(
            NewEvent::new(topic::EVENT, correlation, format!("signal:{seed}"), payload)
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
        let due = Cron::parse(cell(row, 1)).and_then(|cron| cron.due(since, tx.now_s));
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

async fn publish_metric_samples(tx: &mut AgentTx<'_>) -> Result<usize, String> {
    let cursor = tx.state("metric-cursor").await?.unwrap_or_else(|| json!({}));
    let (hour, series) = (text(&cursor, "hour").to_string(), text(&cursor, "series").to_string());
    // Only finished hours count. The cursor walks through all series of one hour before the next.
    let rows = tx
        .sql(&format!(
            "WITH due AS ( \
               SELECT bucket_hour, resource_id || '|' || metric_or_change_concept AS series, \
                 subscription_id, resource_id, resource_type, metric_or_change_concept AS concept \
               FROM azure_telemetry_rollup_hourly \
               WHERE bucket_hour < date_trunc('hour', clock_timestamp()) \
                 AND bucket_hour >= clock_timestamp() - interval '6 hours' \
                 AND (bucket_hour, resource_id || '|' || metric_or_change_concept) \
                   > ({}::timestamptz, {}) \
               ORDER BY 1, 2 LIMIT {SERIES_PER_TICK}) \
             SELECT to_char(due.bucket_hour AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
               due.series, due.resource_id, due.resource_type, due.concept, \
               (SELECT jsonb_agg(h.avg_val ORDER BY h.bucket_hour)::text \
                FROM azure_telemetry_rollup_hourly h \
                WHERE h.subscription_id = due.subscription_id AND h.resource_id = due.resource_id \
                  AND h.metric_or_change_concept = due.concept \
                  AND h.bucket_hour <= due.bucket_hour \
                  AND h.bucket_hour > due.bucket_hour - interval '72 hours') \
             FROM due ORDER BY due.bucket_hour, due.series",
            pg_quote_literal(if hour.is_empty() { "1970-01-01T00:00:00Z" } else { &hour }),
            pg_quote_literal(&series),
        ))
        .await?;
    for row in &rows {
        let (hour, series, concept) = (cell(row, 0), cell(row, 1), cell(row, 4));
        let values: Value = serde_json::from_str(cell(row, 5)).unwrap_or(Value::Null);
        let key = format!("sample:{series}:{hour}");
        let payload = json!({
            "kind": "sample.metric", "resource_ref": cell(row, 2), "resource_type": cell(row, 3),
            "concept": concept, "hour": hour, "values": values,
        });
        tx.publish(
            NewEvent::new(topic::EVENT, short_id("sample", &key), key, payload).ordered_by(series),
        )
        .await?;
    }
    if let Some(row) = rows.last() {
        let cursor = json!({"hour": cell(row, 0), "series": cell(row, 1)});
        tx.set_state("metric-cursor", &cursor).await?;
    }
    Ok(rows.len())
}

async fn publish_cost_samples(tx: &mut AgentTx<'_>) -> Result<(), String> {
    // The latest day is still incomplete, so the day before it is the newest usable one.
    let rows = tx
        .sql(
            "WITH daily AS ( \
               SELECT c.scope_id, c.service_id, c.currency, c.event_day, sum(o.amount) AS amount \
               FROM cost_observation_current c JOIN cost_observation o USING (observation_id) \
               WHERE c.event_day < (clock_timestamp() AT TIME ZONE 'UTC')::date - 1 \
                 AND c.event_day >= (clock_timestamp() AT TIME ZONE 'UTC')::date - 45 \
               GROUP BY 1, 2, 3, 4) \
             SELECT scope_id, service_id, currency, max(event_day)::text, \
               jsonb_agg(amount ORDER BY event_day)::text \
             FROM daily GROUP BY 1, 2, 3 HAVING max(event_day) \
               > (clock_timestamp() AT TIME ZONE 'UTC')::date - 5 \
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
        });
        tx.publish(
            NewEvent::new(topic::EVENT, short_id("sample", &key), key, payload).ordered_by(series),
        )
        .await?;
    }
    Ok(())
}
