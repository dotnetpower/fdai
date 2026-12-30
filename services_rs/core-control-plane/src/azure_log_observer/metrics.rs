// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure Monitor platform-metrics probe (`Heimdall`): reads bounded metric windows for inventory
//! resources and reduces them to one read-only [`MetricsOutcome`] per cycle.

use super::{
    http_json_request, is_auth_token_error, load_saved_scope_subscriptions_from_pg, AzureLogObserverState,
    ARM_BASE_URL, ARM_SCOPE,
};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::Value;
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone)]
pub(super) struct MetricTarget {
    period: &'static str,
    pub(super) neutral_id: String,
    pub(super) arm_id: String,
    pub(super) name: String,
    pub(super) resource_type: String,
    pub(super) metric_name: String,
}

#[derive(Debug, Clone)]
pub(super) struct ParsedMetricSample { pub(super) unit: String, pub(super) latest_value: Option<f64>, pub(super) latest_timestamp: String, pub(super) points: usize, pub(super) series_points: Vec<(String, f64)> }

#[derive(Debug, Clone)]
pub(super) struct MetricSampleItem { pub(super) resource_id: String, pub(super) resource_name: String, pub(super) resource_type: String, pub(super) metric_name: String, pub(super) unit: String, pub(super) latest_value: Option<f64>, pub(super) latest_timestamp: String, pub(super) points: usize, pub(super) series_points: Vec<(String, f64)> }

#[derive(Debug, Clone)]
pub(super) struct MetricsOutcome {
    pub(super) subscription_id: String,
    pub(super) status: String,
    pub(super) coverage: String,
    pub(super) freshness: String,
    pub(super) duration_ms: u64,
    pub(super) targets_probed: usize,
    pub(super) targets_succeeded: usize,
    pub(super) points_collected: usize,
    pub(super) samples: Vec<MetricSampleItem>,
    pub(super) error: Option<String>,
}

impl AzureLogObserverState {
    pub(super) async fn probe_azure_metrics(&self, dsn: &str) -> Option<MetricsOutcome> {
        let saved_subs = load_saved_scope_subscriptions_from_pg(dsn).await;
        let all_subs = crate::azure_log_observer_telemetry::parse_all_configured_subscriptions();
        let sub_id = saved_subs
            .first()
            .map(String::as_str)
            .or(self.config.subscription_id.as_deref())
            .or_else(|| all_subs.first().map(String::as_str))
            .unwrap_or("multi-subscription");
        let started = Instant::now();
        let token = match Self::acquire_cached_token(&self.arm_token_cache, ARM_SCOPE, false).await {
            Ok(t) => t,
            Err(err) => {
                return Some(MetricsOutcome {
                    subscription_id: sub_id.to_string(),
                    status: String::from("degraded"),
                    coverage: String::from("unreachable"),
                    freshness: String::from("unavailable"),
                    duration_ms: started.elapsed().as_millis() as u64,
                    targets_probed: 0,
                    targets_succeeded: 0,
                    points_collected: 0,
                    samples: Vec::new(),
                    error: Some(format!("arm token error: {err}")),
                });
            }
        };

        let targets = load_metric_targets_from_pg(dsn).await;
        if targets.is_empty() {
            return Some(MetricsOutcome {
                subscription_id: sub_id.to_string(),
                status: String::from("degraded"),
                coverage: String::from("partial"),
                freshness: String::from("unavailable"),
                duration_ms: started.elapsed().as_millis() as u64,
                targets_probed: 0,
                targets_succeeded: 0,
                points_collected: 0,
                samples: Vec::new(),
                error: Some(String::from("no_metric_targets_in_inventory")),
            });
        }

        let probe_with_token = |targets_in: &[MetricTarget], tok_in: &str| {
            let sem = Arc::new(tokio::sync::Semaphore::new(
                crate::azure_log_observer_telemetry::MAX_METRIC_CONCURRENCY,
            ));
            let futs = targets_in.iter().cloned().map(|t| {
                let tok = tok_in.to_string();
                let permit_sem = Arc::clone(&sem);
                async move {
                    let _permit = permit_sem.acquire_owned().await;
                    let encoded_metric = t.metric_name.replace(' ', "%20");
                    let url = format!(
                        "{ARM_BASE_URL}{}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&{}&metricnames={encoded_metric}&aggregation=Average,Maximum,Total,Count",
                        t.arm_id, t.period
                    );
                    match http_json_request(Method::GET, &url, &tok, None).await {
                        Ok(val) => {
                            let parsed = parse_azure_metric_sample(&t.resource_type, &t.metric_name, &val);
                            Ok((t, parsed))
                        }
                        Err(err) => Err((t, err)),
                    }
                }
            });
            futures_util::future::join_all(futs)
        };
        let mut results = probe_with_token(&targets, &token).await;
        let all_auth_failed = !results.is_empty()
            && results
                .iter()
                .all(|r| matches!(r, Err((_, err)) if is_auth_token_error(err)));
        if all_auth_failed {
            if let Ok(refreshed) =
                Self::acquire_cached_token(&self.arm_token_cache, ARM_SCOPE, true).await
            {
                results = probe_with_token(&targets, &refreshed).await;
            }
        }
        let duration_ms = started.elapsed().as_millis() as u64;
        let mut targets_probed = results.len();
        let mut targets_succeeded = 0usize;
        let mut points_collected = 0usize;
        let mut samples = Vec::new();
        let mut failures: Vec<(String, String, String)> = Vec::new();

        for res in results {
            match res {
                Ok((target, parsed)) => {
                    targets_succeeded += 1;
                    points_collected += parsed.points;
                    samples.push(MetricSampleItem {
                        resource_id: target.neutral_id,
                        resource_name: target.name,
                        resource_type: target.resource_type,
                        metric_name: target.metric_name,
                        unit: parsed.unit,
                        latest_value: parsed.latest_value,
                        latest_timestamp: parsed.latest_timestamp,
                        points: parsed.points,
                        series_points: parsed.series_points,
                    });
                }
                Err((target, err)) => failures.push((target.resource_type, target.metric_name, err)),
            }
        }
        targets_probed -= crate::azure_log_observer_telemetry::drop_plan_dependent_gaps(&mut failures);
        let error_summary = crate::azure_log_observer_telemetry::summarize_metric_failures(&failures);

        if targets_succeeded > 0 {
            let is_partial = targets_succeeded < targets_probed;
            Some(MetricsOutcome {
                subscription_id: sub_id.to_string(),
                status: String::from(if is_partial { "partial" } else { "healthy" }),
                coverage: String::from(if is_partial { "partial" } else { "ready" }),
                freshness: String::from("fresh"),
                duration_ms,
                targets_probed,
                targets_succeeded,
                points_collected,
                samples,
                error: error_summary,
            })
        } else {
            Some(MetricsOutcome {
                subscription_id: sub_id.to_string(),
                status: String::from("degraded"),
                coverage: String::from("unreachable"),
                freshness: String::from("unavailable"),
                duration_ms,
                targets_probed,
                targets_succeeded: 0,
                points_collected: 0,
                samples: Vec::new(),
                error: error_summary.or_else(|| Some(String::from("metrics_probe_failed"))),
            })
        }
    }
}

async fn load_metric_targets_from_pg(dsn: &str) -> Vec<MetricTarget> {
    crate::azure_log_observer_telemetry::load_expanded_metric_targets_from_pg(dsn)
        .await
        .into_iter()
        .map(|t| MetricTarget {
            neutral_id: t.neutral_id,
            period: t.period,
            arm_id: t.arm_id,
            name: t.name,
            resource_type: t.resource_type,
            metric_name: t.metric_name,
        })
        .collect()
}

pub(super) fn parse_azure_metric_sample(resource_type: &str, metric_name: &str, val: &Value) -> ParsedMetricSample {
    let Some(first) = val.get("value").and_then(Value::as_array).and_then(|arr| arr.first()) else {
        return ParsedMetricSample { unit: String::new(), latest_value: None, latest_timestamp: String::new(), points: 0, series_points: Vec::new() };
    };
    let unit = first.get("unit").and_then(Value::as_str).unwrap_or("").to_string();
    // Everything that reads a response time expects milliseconds.
    let (unit, scale) = if unit == "Seconds" && crate::telemetry_concept_map::is_response_time_metric(metric_name) {
        (String::from("MilliSeconds"), 1_000.0)
    } else {
        (unit, 1.0)
    };
    let aggregations = crate::azure_log_observer_telemetry::azure_metric_aggregations(resource_type, metric_name);
    let Some(rows) = first.get("timeseries").and_then(Value::as_array).and_then(|arr| arr.first()).and_then(|ts| ts.get("data")).and_then(Value::as_array) else {
        return ParsedMetricSample { unit, latest_value: None, latest_timestamp: String::new(), points: 0, series_points: Vec::new() };
    };
    let (mut points, mut latest_value, mut latest_timestamp, mut series_points) = (0usize, None, String::new(), Vec::new());
    for pt in rows {
        let v = aggregations
            .iter()
            .find_map(|name| pt.get(*name).and_then(Value::as_f64))
            .map(|n| n * scale)
            .filter(|n| n.is_finite());
        if let Some(num) = v {
            points += 1;
            latest_value = Some(num);
            if let Some(ts) = pt.get("timeStamp").and_then(Value::as_str) {
                latest_timestamp = ts.to_string();
                if series_points.len() < 12 { series_points.push((ts.to_string(), num)); }
            }
        }
    }
    ParsedMetricSample { unit, latest_value, latest_timestamp, points, series_points }
}
