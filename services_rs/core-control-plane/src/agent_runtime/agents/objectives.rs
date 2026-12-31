// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Service objectives. Heimdall compares what the collectors measured with the objective that an
//! owner set, and reports a service that uses its error budget too fast or used it up.

use super::*;
use fdai_agents::objective::{judge, BudgetState, Counts, Judgment, MEASURES, MIN_REQUESTS, WINDOW_DAYS};
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::json;
use std::collections::BTreeMap;

pub(crate) const OBJECTIVE_KEY: &str = "agents:slo:";
const CHECK_S: i64 = 15 * 60;
/// Heimdall watches a change for ten minutes, so an objective that breaks must show within them.
const CHECK_DURING_CHANGE_S: i64 = 2 * 60;
const DAY_S: i64 = 86_400;
/// An owner chooses from this many resources without an objective.
const CANDIDATES: usize = 200;

/// The sum and the number of the stored values of one metric, for each period.
type Values = [(f64, f64); 3];

#[derive(Default)]
struct Measured {
    kind: String,
    target: Option<f64>,
    hours: i64,
    metrics: BTreeMap<String, Values>,
}

impl Measured {
    /// The bad metric, whether it counts requests, and the counts of each period.
    fn counts(&self) -> Option<(&'static str, bool, [Counts; 3])> {
        MEASURES.iter().find_map(|(metric, all)| {
            let values = self.metrics.get(*metric)?;
            let counts = match all {
                Some(all) => {
                    let all = self.metrics.get(*all)?;
                    [0, 1, 2].map(|n| Counts::of_requests(values[n].0, all[n].0))
                }
                None => values.map(|(sum, count)| Counts::of_percentages(sum, count)),
            };
            Some((*metric, all.is_some(), counts))
        })
    }
}

/// Reads the whole window for a resource with an objective, and one day for the others. Hours older
/// than a few days are only in the hourly table.
async fn measure(tx: &mut AgentTx<'_>) -> Result<BTreeMap<String, Measured>, String> {
    let metrics: std::collections::BTreeSet<&str> =
        MEASURES.iter().flat_map(|(bad, all)| [Some(*bad), *all]).flatten().collect();
    let metrics: Vec<String> = metrics.into_iter().map(pg_quote_literal).collect();
    let metrics = metrics.join(", ");
    let within = |period: &str| {
        format!(
            "COALESCE(sum(s.value) FILTER (WHERE s.valid_at > statement_timestamp() - interval '{period}'), 0), \
             count(*) FILTER (WHERE s.valid_at > statement_timestamp() - interval '{period}')"
        )
    };
    let rows = tx
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted part is a constant of this program, and the metric names are quoted
        .sql(&format!(
            "WITH goal AS (SELECT substr(key, {start}) AS resource_id, value->>'target' AS target \
               FROM state_kv WHERE starts_with(key, '{OBJECTIVE_KEY}')), \
             found AS ( \
               SELECT s.resource_id, max(s.resource_type) AS type, s.metric_or_change_concept AS metric, \
                 sum(s.value), count(*), {six_hours}, {hour}, \
                 count(DISTINCT date_trunc('hour', s.valid_at)) \
               FROM azure_telemetry_series s LEFT JOIN goal g ON g.resource_id = s.resource_id \
               WHERE s.metric_or_change_concept IN ({metrics}) \
                 AND s.valid_at > statement_timestamp() - interval '{WINDOW_DAYS} days' \
                 AND (g.resource_id IS NOT NULL OR s.valid_at > statement_timestamp() - interval '1 day') \
               GROUP BY 1, 3 \
               UNION ALL \
               SELECT h.resource_id, max(h.resource_type), h.metric_or_change_concept, \
                 sum(h.avg_val * h.sample_count), sum(h.sample_count), 0, 0, 0, 0, \
                 count(DISTINCT h.bucket_hour) \
               FROM azure_telemetry_rollup_hourly h JOIN goal g ON g.resource_id = h.resource_id \
               WHERE h.metric_or_change_concept IN ({metrics}) \
                 AND h.bucket_hour > statement_timestamp() - interval '{WINDOW_DAYS} days' \
               GROUP BY 1, 3) \
             SELECT COALESCE(f.resource_id, g.resource_id), g.target, f.* \
             FROM found f FULL JOIN goal g ON g.resource_id = f.resource_id",
            start = OBJECTIVE_KEY.len() + 1,
            six_hours = within("6 hours"),
            hour = within("1 hour"),
        ))
        .await?;
    let mut found: BTreeMap<String, Measured> = BTreeMap::new();
    for row in &rows {
        let number = |index: usize| cell(row, index).parse::<f64>().unwrap_or(0.0);
        let known = found.entry(cell(row, 0).to_string()).or_default();
        known.target = cell(row, 1).parse().ok();
        if cell(row, 4).is_empty() {
            continue;
        }
        known.kind = cell(row, 3).to_string();
        let values = known.metrics.entry(cell(row, 4).to_string()).or_default();
        for (period, value) in values.iter_mut().enumerate() {
            value.0 += number(5 + 2 * period);
            value.1 += number(6 + 2 * period);
        }
        // Each metric has the same hours, except for one that Azure reports only now and then.
        known.hours = known.hours.max(cell(row, 11).parse().unwrap_or(0));
    }
    Ok(found)
}

pub(super) async fn check(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let last = tx.state("slo-check").await?.and_then(|value| value["at_s"].as_i64());
    if last.is_some_and(|at| at + CHECK_DURING_CHANGE_S > tx.now_s) {
        return Ok(());
    }
    if last.is_some_and(|at| at + CHECK_S > tx.now_s) && tx.states("effect:", 1).await?.is_empty() {
        return Ok(());
    }
    tx.set_state("slo-check", &json!({"at_s": tx.now_s})).await?;
    let found = measure(tx).await?;
    let mut candidates = 0;
    let mut kept = std::collections::BTreeSet::new();
    for (resource, measured) in &found {
        let counts = measured.counts();
        if measured.target.is_none() {
            // Without a measure of good and bad, nobody can set an objective.
            if counts.is_none() || candidates == CANDIDATES {
                continue;
            }
            candidates += 1;
        }
        let key = format!("slo:{resource}");
        store(tx, &key, resource, measured, counts).await?;
        kept.insert(key);
    }
    for (key, _) in tx.states("slo:", 10_000).await? {
        if !kept.contains(&key) {
            tx.delete_state(&key).await?;
        }
    }
    super::recovery_points::check(tx).await?;
    super::recovery_times::check(tx).await?;
    super::response_times::check(tx).await
}

async fn store(
    tx: &mut AgentTx<'_>,
    key: &str,
    resource: &str,
    measured: &Measured,
    counts: Option<(&'static str, bool, [Counts; 3])>,
) -> Result<(), String> {
    let mut known = json!({
        "resource_ref": resource, "resource_type": measured.kind, "measured_hours": measured.hours,
        "metric": counts.map(|(metric, ..)| metric),
        "good_percent": counts.and_then(|(_, _, [window, ..])| window.good_percent()),
        "state": BudgetState::NotMeasured.as_str(),
    });
    if let (Some(target), Some((metric, requests, [window, six_hours, hour]))) = (measured.target, counts) {
        let found = judge(target, if requests { MIN_REQUESTS } else { 1.0 }, window, six_hours, hour);
        known["state"] = json!(found.state.as_str());
        known["left_percent"] = json!(found.left_percent);
        known["hour_burn"] = json!(found.hour_burn);
        known["six_hour_burn"] = json!(found.six_hour_burn);
        let before = tx.state(key).await?.unwrap_or(Value::Null);
        report(tx, resource, &measured.kind, metric, target, &found, &before).await?;
    }
    tx.set_state(key, &known).await
}

/// Reports each state at most once a day, and a budget that stays used up only once.
async fn report(
    tx: &mut AgentTx<'_>,
    resource: &str,
    kind: &str,
    metric: &str,
    target: f64,
    found: &Judgment,
    before: &Value,
) -> Result<(), String> {
    let (severity, reason) = match found.state {
        BudgetState::NotMeasured | BudgetState::Kept => return Ok(()),
        BudgetState::UsedUp if text(before, "state") == found.state.as_str() => return Ok(()),
        // The past is no reason to stop a change that runs now, so this is not a high severity.
        BudgetState::UsedUp => (
            "medium",
            format!("The error budget of {WINDOW_DAYS} days for the objective of {target}% is used up"),
        ),
        BudgetState::BurnsFast => ("high", burn_reason(target, "hour", found.hour_burn)),
        BudgetState::BurnsSlowly => ("medium", burn_reason(target, "six hours", found.six_hour_burn)),
    };
    // The name of the metric stays in front, so the comparison of the telemetry finds its causes.
    let symptom = if found.state == BudgetState::UsedUp { "slo_used_up" } else { "slo_burn" };
    let symptom = format!("{metric}_{symptom}");
    let payload =
        super::heimdall::anomaly_payload(tx, resource, kind, &symptom, severity, &reason, "").await?;
    let key = format!("slo:{resource}:{}:{target}:{}", found.state.as_str(), tx.now_s / DAY_S);
    let event = NewEvent::new(topic::ANOMALY, short_id("slo", &key), key, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}

fn burn_reason(target: f64, period: &str, burn: Option<f64>) -> String {
    format!(
        "The last {period} used the error budget {:.0} times faster than the objective of {target}% allows",
        burn.unwrap_or(0.0)
    )
}
