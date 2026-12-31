// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Recovery time objectives (RTO). An owner sets how long an incident of a resource may last, and
//! Heimdall reports an incident that lasts longer while it is still going on.

use super::*;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::json;
use std::collections::BTreeSet;

pub(crate) const RECOVERY_TIME_KEY: &str = "agents:rto:";
/// Incidents that ended before this time say nothing about the recovery of today.
const WINDOW_DAYS: i64 = 30;
/// An owner chooses from this many resources without an objective.
const CANDIDATES: usize = 200;

/// The incidents of one resource. Times are in hours.
struct Recoveries {
    resource: String,
    limit: Option<f64>,
    /// The incident that has lasted longest and is not mitigated yet.
    open: Option<(String, f64)>,
    longest: Option<f64>,
    recovered: i64,
}

/// An incident that was closed without a recovery, such as one that turned out to be a finding, has no
/// recovery time. A resource is offered when it had an incident or has another objective.
async fn measure(tx: &mut AgentTx<'_>) -> Result<Vec<Recoveries>, String> {
    let rows = tx
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted part is a constant of this program
        .sql(&format!(
            "WITH goal AS (SELECT substr(key, {start}) AS resource, value->>'target' AS target \
               FROM state_kv WHERE starts_with(key, '{RECOVERY_TIME_KEY}')), \
             known AS (SELECT DISTINCT ON (correlation_id) correlation_id, projected_state AS state, \
                 history->0->'entry'->>'resource_ref' AS resource, \
                 CASE WHEN canonical_opened_at ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
                   THEN left(canonical_opened_at, 19)::timestamp AT TIME ZONE 'UTC' END AS opened, \
                 (SELECT max((step->>'created_at')::timestamptz) FROM jsonb_array_elements(history) step \
                  WHERE step->'entry'->>'to_state' = 'resolved') AS recovered, \
                 (SELECT max((step->>'created_at')::timestamptz) FROM jsonb_array_elements(history) step) AS moved \
               FROM operator_incident_projection WHERE valid_to_seq IS NULL AND has_canonical_incident \
               ORDER BY correlation_id, last_seq DESC), \
             lasting AS (SELECT *, state NOT IN ('mitigated', 'resolved', 'closed') AS open, \
                 extract(epoch FROM statement_timestamp() - opened) / 3600 AS hours, \
                 CASE WHEN state IN ('resolved', 'closed') AND recovered >= opened \
                   THEN extract(epoch FROM recovered - opened) / 3600 END AS took \
               FROM known WHERE resource LIKE '%/%' AND opened IS NOT NULL \
                 AND (state NOT IN ('resolved', 'closed') \
                   OR moved > statement_timestamp() - interval '{WINDOW_DAYS} days')), \
             one AS (SELECT resource, max(hours) FILTER (WHERE open) AS hours, \
                 (array_agg(correlation_id ORDER BY hours DESC) FILTER (WHERE open))[1] AS incident, \
                 max(took) AS longest, count(took) AS recovered \
               FROM lasting GROUP BY resource), \
             other AS (SELECT DISTINCT regexp_replace(key, '^agents:(slo|lat|rpo):', '') AS resource \
               FROM state_kv WHERE key ~ '^agents:(slo|lat|rpo):') \
             SELECT resource, goal.target, one.incident, one.hours, one.longest, one.recovered \
             FROM goal FULL JOIN one USING (resource) FULL JOIN other USING (resource) \
             ORDER BY goal.target IS NULL, resource",
            start = RECOVERY_TIME_KEY.len() + 1,
        ))
        .await?;
    Ok(rows
        .iter()
        .map(|row| Recoveries {
            resource: cell(row, 0).to_string(),
            limit: cell(row, 1).parse().ok(),
            open: cell(row, 3).parse().ok().map(|hours| (cell(row, 2).to_string(), hours)),
            longest: cell(row, 4).parse().ok(),
            recovered: cell(row, 5).parse().unwrap_or(0),
        })
        .collect())
}

pub(super) async fn check(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let mut candidates = 0;
    let mut kept = BTreeSet::new();
    for one in &measure(tx).await? {
        if one.limit.is_none() {
            if candidates == CANDIDATES {
                continue;
            }
            candidates += 1;
        }
        compare(tx, one).await?;
        kept.insert(format!("rto:{}", one.resource));
    }
    for (key, _) in tx.states("rto:", 10_000).await? {
        if !kept.contains(&key) {
            tx.delete_state(&key).await?;
        }
    }
    Ok(())
}

async fn compare(tx: &mut AgentTx<'_>, one: &Recoveries) -> Result<(), String> {
    let Recoveries { resource, limit, open, longest, recovered } = one;
    let late = open.as_ref().zip(*limit).filter(|((_, hours), limit)| hours > limit);
    let state = match (limit, &late) {
        (Some(_), Some(_)) => "too_long",
        // When nothing goes on, nothing lasts too long.
        (Some(_), None) => "kept",
        (None, _) => "not_measured",
    };
    tx.set_state(
        &format!("rto:{resource}"),
        &json!({
            "measure": "recovery_time", "resource_ref": resource, "state": state,
            "open_hours": open.as_ref().map(|(_, hours)| hours), "longest_hours": longest,
            "recovered": recovered,
        }),
    )
    .await?;
    let Some(((incident, hours), limit)) = late else { return Ok(()) };
    let reason = format!(
        "An incident has lasted {hours:.1} hours. The owner accepts {limit} hours until the recovery"
    );
    let payload = super::heimdall::anomaly_payload(
        tx, resource, "", "recovery_takes_too_long", "medium", &reason, "",
    )
    .await?;
    // The same incident is reported once.
    let key = format!("rto:{resource}:{limit}:{incident}");
    let event = NewEvent::new(topic::ANOMALY, short_id("rto", &key), key, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}
