// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Response time objectives. An owner sets the slowest acceptable response time of a service, and
//! Heimdall reports a service that is slower for too long.

use super::*;
use fdai_agents::objective::{
    judge, BudgetState, Counts, FAST_ENOUGH_PERCENT, MIN_READINGS, RESPONSE_TIMES, WINDOW_DAYS,
};
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::json;
use std::collections::BTreeSet;

pub(crate) const RESPONSE_KEY: &str = "agents:lat:";
const DAY_S: i64 = 86_400;
/// An owner chooses from this many resources without an objective.
const CANDIDATES: usize = 200;

/// The measurements of a service for the window, six hours and one hour. Without a limit, no
/// measurement is too slow.
struct Service {
    resource: String,
    kind: String,
    metric: String,
    limit_ms: Option<f64>,
    average_ms: Option<f64>,
    readings: [Counts; 3],
    hours: i64,
}

/// A minute without a request has the value 0, so it is no fast answer. Hours older than a few days are
/// only in the hourly table, and one of them counts as slow when its average is.
async fn measure(tx: &mut AgentTx<'_>) -> Result<Vec<Service>, String> {
    let metrics: Vec<String> = RESPONSE_TIMES.iter().map(|metric| pg_quote_literal(metric)).collect();
    let metrics = metrics.join(", ");
    let within = |period: &str| {
        format!(
            "count(*) FILTER (WHERE s.valid_at > statement_timestamp() - interval '{period}'), \
             count(*) FILTER (WHERE s.value > g.target AND s.valid_at > statement_timestamp() - interval '{period}')"
        )
    };
    let rows = tx
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted part is a constant of this program, and the metric names are quoted
        .sql(&format!(
            "WITH goal AS (SELECT substr(key, {start}) AS resource_id, (value->>'target')::float8 AS target \
               FROM state_kv WHERE starts_with(key, '{RESPONSE_KEY}')), \
             near AS ( \
               SELECT s.resource_id, max(s.resource_type) AS type, s.metric_or_change_concept AS metric, \
                 count(*) AS seen, count(*) FILTER (WHERE s.value > g.target) AS slow, \
                 {six_hours}, {hour}, count(DISTINCT date_trunc('hour', s.valid_at)) AS hours, \
                 avg(s.value) FILTER (WHERE s.valid_at > statement_timestamp() - interval '1 day') AS day_average, \
                 min(s.valid_at) AS since \
               FROM azure_telemetry_series s LEFT JOIN goal g ON g.resource_id = s.resource_id \
               WHERE s.metric_or_change_concept IN ({metrics}) AND s.value > 0 \
                 AND s.valid_at > statement_timestamp() - interval '{WINDOW_DAYS} days' \
                 AND (g.resource_id IS NOT NULL OR s.valid_at > statement_timestamp() - interval '1 day') \
               GROUP BY s.resource_id, s.metric_or_change_concept), \
             far AS ( \
               SELECT h.resource_id, h.metric_or_change_concept AS metric, sum(h.sample_count) AS seen, \
                 sum(h.sample_count) FILTER (WHERE h.avg_val > g.target) AS slow, count(*) AS hours \
               FROM azure_telemetry_rollup_hourly h JOIN goal g ON g.resource_id = h.resource_id \
                 JOIN near n ON n.resource_id = h.resource_id AND n.metric = h.metric_or_change_concept \
               WHERE h.avg_val > 0 AND h.bucket_hour < date_trunc('hour', n.since) \
                 AND h.bucket_hour > statement_timestamp() - interval '{WINDOW_DAYS} days' \
               GROUP BY h.resource_id, h.metric_or_change_concept) \
             SELECT COALESCE(n.resource_id, g.resource_id), g.target, n.*, far.seen, far.slow, far.hours \
             FROM near n FULL JOIN goal g ON g.resource_id = n.resource_id \
               LEFT JOIN far ON far.resource_id = n.resource_id AND far.metric = n.metric \
             ORDER BY 1",
            start = RESPONSE_KEY.len() + 1,
            six_hours = within("6 hours"),
            hour = within("1 hour"),
        ))
        .await?;
    let mut found: Vec<Service> = Vec::new();
    for row in &rows {
        let number = |index: usize| cell(row, index).parse::<f64>().unwrap_or(0.0);
        let counts = |all: usize| Counts::of_requests(number(all + 1), number(all));
        let near = counts(5);
        let service = Service {
            resource: cell(row, 0).to_string(),
            limit_ms: cell(row, 1).parse().ok(),
            kind: cell(row, 3).to_string(),
            metric: cell(row, 4).to_string(),
            average_ms: cell(row, 12).parse().ok(),
            readings: [
                Counts { total: near.total + number(14), bad: near.bad + number(15) },
                counts(7),
                counts(9),
            ],
            hours: number(11) as i64 + number(16) as i64,
        };
        let rank = |metric: &str| RESPONSE_TIMES.iter().position(|known| *known == metric);
        match found.last_mut().filter(|last| last.resource == service.resource) {
            Some(last) if rank(&service.metric) < rank(&last.metric) => *last = service,
            Some(_) => {}
            None => found.push(service),
        }
    }
    Ok(found)
}

pub(super) async fn check(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let mut candidates = 0;
    let mut kept = BTreeSet::new();
    for service in &measure(tx).await? {
        if service.limit_ms.is_none() {
            if candidates == CANDIDATES {
                continue;
            }
            candidates += 1;
        }
        compare(tx, service).await?;
        kept.insert(format!("lat:{}", service.resource));
    }
    for (key, _) in tx.states("lat:", 10_000).await? {
        if !kept.contains(&key) {
            tx.delete_state(&key).await?;
        }
    }
    Ok(())
}

async fn compare(tx: &mut AgentTx<'_>, service: &Service) -> Result<(), String> {
    let Service { resource, kind, metric, limit_ms, average_ms, readings, hours } = service;
    let [window, six_hours, hour] = *readings;
    let found = judge(FAST_ENOUGH_PERCENT, MIN_READINGS, window, six_hours, hour);
    let state = if limit_ms.is_some() { found.state } else { BudgetState::NotMeasured };
    let key = format!("lat:{resource}");
    let before = tx.state(&key).await?.unwrap_or(Value::Null);
    tx.set_state(
        &key,
        &json!({
            "measure": "response_time", "resource_ref": resource, "resource_type": kind, "metric": metric,
            "state": state.as_str(), "average_ms": average_ms, "measured_hours": hours,
            "good_percent": limit_ms.and(window.good_percent()),
        }),
    )
    .await?;
    let Some(limit) = limit_ms else { return Ok(()) };
    let slow = |counts: Counts| 100.0 * counts.bad / counts.total.max(1.0);
    let (severity, share, period) = match state {
        BudgetState::NotMeasured | BudgetState::Kept => return Ok(()),
        BudgetState::UsedUp if text(&before, "state") == state.as_str() => return Ok(()),
        BudgetState::UsedUp => ("medium", slow(window), format!("{WINDOW_DAYS} days")),
        BudgetState::BurnsFast => ("high", slow(hour), String::from("hour")),
        BudgetState::BurnsSlowly => ("medium", slow(six_hours), String::from("six hours")),
    };
    let reason = format!(
        "The service was slower than {limit} ms in {share:.0}% of the measurements of the last {period}. \
         The objective allows {:.0}%",
        100.0 - FAST_ENOUGH_PERCENT
    );
    let symptom = if state == BudgetState::UsedUp { "slo_used_up" } else { "slo_burn" };
    let symptom = format!("{metric}_{symptom}");
    let payload =
        super::heimdall::anomaly_payload(tx, resource, kind, &symptom, severity, &reason, "").await?;
    // Each state is reported at most once a day.
    let key = format!("lat:{resource}:{}:{limit}:{}", state.as_str(), tx.now_s / DAY_S);
    let event = NewEvent::new(topic::ANOMALY, short_id("lat", &key), key, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}
