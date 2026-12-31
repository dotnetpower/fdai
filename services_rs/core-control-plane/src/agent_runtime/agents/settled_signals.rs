// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ends the alerts "The agents need help" whose signal is over.
//!
//! No agent could act on such a signal, so no later step of the agents ends its alert. Three records of
//! others prove that it is over: Azure reported the deletion of the resource, the collector that measured
//! the signal ended its own alert about the resource, or the cost of the service is usual again. An alert
//! without such a proof stays open for a person. The reason is kept with the alert.

use super::*;
use crate::operational_alert_dispatcher::OPERATIONAL_ALERT_NOTIFY_CHANNEL;

/// Azure needs this long until the cost of a day is complete.
const COMPLETE_AFTER_DAYS: u64 = crate::cost_collection::COMPLETE_AFTER_DAYS;

/// `(alert ID, reason)` of the open alerts whose signal is over.
fn settled_sql() -> String {
    format!(
        "WITH asked AS MATERIALIZED ( \
           SELECT value->>'alert_id' AS id, lower(value->>'resource') AS resource, value->>'detected_at' AS seen, \
             replace(value->>'vector', 'The agents need help: signal.', '') AS signal, \
             CASE WHEN value->>'evidence_digest' ~ '^agent-event:[0-9]{{1,18}}$' \
               THEN substr(value->>'evidence_digest', 13)::bigint END AS event \
           FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'agent_verdict' \
             AND value->>'surface' = 'agents' AND starts_with(value->>'vector', 'The agents need help: signal.') \
             AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') \
             AND COALESCE(value->>'disposition', '') <> 'promoted'), \
         measured AS MATERIALIZED ( \
           SELECT lower(value->>'resource') AS resource, value->>'category' AS kind, \
             COALESCE(value->>'state', 'open') AS state, value->>'resolved_at' AS ended \
           FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'surface' = 'azure_log_observer' \
             AND value->>'category' IN ('log_error_burst', 'metric_stress_critical') \
             AND lower(value->>'resource') IN (SELECT resource FROM asked)), \
         watched AS (SELECT asked.*, CASE signal WHEN 'anomaly.log_error_burst' THEN '{{log_error_burst}}' \
             WHEN 'anomaly.metric_stress' THEN '{{metric_stress_critical}}' \
             WHEN 'anomaly.anomaly' THEN '{{log_error_burst,metric_stress_critical}}' ELSE '{{}}' END::text[] AS kinds FROM asked), \
         costly AS (SELECT asked.id, cost.payload->>'scope' AS scope, cost.payload->>'service' AS service, \
             cost.payload->>'currency' AS currency, cost.payload->>'day' AS day, \
             (cost.payload->>'expected_amount')::numeric AS usual, \
             COALESCE((cost.payload->>'alert_min')::numeric, \
               CASE cost.payload->>'currency' WHEN 'USD' THEN {smallest} ELSE 0 END) AS worth \
           FROM asked JOIN agent_event verdict ON verdict.seq = asked.event \
             JOIN agent_event cost ON cost.seq = verdict.causation_seq AND cost.topic = 'object.cost-anomaly' \
           WHERE asked.signal = 'cost-anomaly' AND COALESCE(cost.payload->>'service', '') <> ''), \
         newest AS (SELECT costly.*, (SELECT max(known.event_day) FROM cost_observation_current known \
             WHERE known.scope_id = costly.scope AND known.currency = costly.currency \
               AND known.event_day <= (now() AT TIME ZONE 'UTC')::date - {COMPLETE_AFTER_DAYS}) AS last_day FROM costly), \
         spent AS (SELECT newest.*, COALESCE((SELECT sum(paid.amount) FROM cost_observation_current known \
             JOIN cost_observation paid USING (observation_id) \
             WHERE known.scope_id = newest.scope AND known.service_id = newest.service \
               AND known.currency = newest.currency AND known.event_day = newest.last_day), 0) AS amount \
           FROM newest WHERE last_day::text > day) \
         SELECT id, 'the_resource_was_deleted' FROM asked WHERE position('/' in resource) > 0 \
           AND NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.object_type <> 'Change' AND lower(r.id) = asked.resource) \
           AND EXISTS (SELECT 1 FROM ontology_resource c WHERE c.object_type = 'Change' \
             AND 'arm.resourcechange.delete' IN (c.properties->>'type', c.properties->>'change_kind') \
             AND lower(COALESCE(NULLIF(c.properties->>'target_resource_id', ''), c.properties->>'target_ref')) = asked.resource \
             AND COALESCE(NULLIF(c.properties->>'effective_at', ''), \
                   to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) >= asked.seen) \
         UNION ALL SELECT id, 'the_measurement_is_normal_again' FROM watched \
           WHERE EXISTS (SELECT 1 FROM measured m WHERE m.resource = watched.resource AND m.kind = ANY(watched.kinds) \
               AND m.state = 'resolved' AND m.ended > watched.seen) \
             AND NOT EXISTS (SELECT 1 FROM measured m WHERE m.resource = watched.resource AND m.kind = ANY(watched.kinds) \
               AND m.state <> 'resolved') \
         UNION ALL SELECT id, 'the_cost_is_usual_again' FROM spent WHERE amount <= usual * 1.5 OR amount - usual < worth",
        smallest = fdai_agents::promotion::default_cost_alert_min("USD"),
    )
}

/// Ends each alert with its reason.
pub(super) async fn end_settled_signals(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let mut told = std::collections::BTreeSet::new();
    for row in tx.sql(&settled_sql()).await? {
        let id = cell(&row, 0);
        if !told.insert(id.to_string()) {
            continue;
        }
        let sql = format!(
            "WITH ended AS (UPDATE state_kv SET updated_at = clock_timestamp(), \
                 value = value || jsonb_build_object('state', 'resolved', 'resolved_reason', {reason}::text, 'resolved_at', \
                   to_char(to_timestamp({now}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
               WHERE key = {key} AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') \
               RETURNING value->>'alert_id' AS id) \
             SELECT pg_notify({channel}, jsonb_build_object('alert_id', id, 'state', 'resolved')::text) FROM ended",
            reason = pg_quote_literal(cell(&row, 1)),
            now = tx.now_s,
            key = pg_quote_literal(&format!("runtime:operational-alert:{id}")),
            channel = pg_quote_literal(OPERATIONAL_ALERT_NOTIFY_CHANNEL),
        );
        tx.sql(&sql).await?;
    }
    Ok(())
}
