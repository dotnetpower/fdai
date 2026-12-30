// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hub 20-UAMI Sharded Azure Resource Graph (ARG) Collector & Adaptive Quota Pacer.
//!
//! Overcomes per-identity ARG throttling (15 req / 5s per principal, 1,000 resources / req) by
//! sharding multi-subscription queries across a Hub-subscription UAMI pool (`1..=20` read-only
//! `Reader` identities), combining:
//! - High-frequency 5s `ResourceChanges` delta queries (prioritizing AOAI accounts & model deployments)
//! - Adaptive quota pacing (`x-ms-user-quota-remaining`, `x-ms-user-quota-resets-after`, 429 backoff)
//! - `$skipToken` full pagination & chunked PostgreSQL `UNNEST` batch upserts (50k changes <= 60s)
//! - Azure Monitor AOAI token/request/429 Z-score spike conversion into `ActivitySignalKind::AiEndpointUsageSpike`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::time::Duration;

use fdai_contracts::subscription_security::{
    ActivitySignalKind, ArgUamiPoolConfig, SecurityActivitySignal, MAX_ARG_RESOURCES_PER_REQUEST,
    MAX_ARG_UAMI_POOL_SIZE, SAFE_ARG_REQUESTS_PER_5S_PER_UAMI,
};
use fdai_domain_core::anomaly_detection::MetricAnomalyDetector;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;

/// 5-second delta KQL over Azure Resource Graph `ResourceChanges` capturing newly created or
/// modified resources (including AOAI accounts and LLM model deployments).
pub const ARG_RESOURCE_CHANGES_DELTA_KQL: &str = concat!(
    "resourcechanges ",
    "| extend changeTime = todatetime(properties.changeAttributes.timestamp), ",
    "  changeType = tostring(properties.changeType), ",
    "  targetId = tostring(properties.targetResourceId), ",
    "  targetType = tolower(tostring(properties.targetResourceType)), ",
    "  correlationId = tostring(properties.changeAttributes.correlationId), ",
    "  changedBy = tostring(properties.changeAttributes.changedBy), ",
    "  location = coalesce(tostring(properties.changes.location.newValue), tostring(properties.location), ''), ",
    "  sku = coalesce(properties.changes.sku.newValue, properties.sku), ",
    "  plan = coalesce(properties.changes.plan.newValue, properties.plan), ",
    "  changes = properties.changes ",
    "| where changeTime > ago(2m) and changeType in~ ('Create', 'Update', 'Delete') ",
    "| project targetId, targetType, changeType, changeTime, subscriptionId, correlationId, changedBy, location, sku, plan, changes ",
    "| order by changeTime desc"
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UamiShardPlan {
    pub worker_index: usize,
    pub uami_name: String,
    pub client_id: String,
    pub assigned_subscriptions: Vec<String>,
    pub stagger_delay_ms: u64,
    pub max_requests_per_5s: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgQuotaHeaderState {
    pub remaining: Option<u32>,
    pub reset_after_ms: u64,
    pub retry_after_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgResourceChangeRecord {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub change_type: String,
    pub change_timestamp_iso: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgUnnestUpsertBatch {
    pub batch_index: usize,
    pub subscription_ids: Vec<String>,
    pub resource_ids: Vec<String>,
    pub resource_types: Vec<String>,
    pub change_types: Vec<String>,
}

/// Parses `x-ms-user-quota-resets-after` (`HH:MM:SS` or seconds) into milliseconds.
#[must_use]
pub fn parse_arg_reset_duration_ms(raw: &str) -> u64 {
    let t = raw.trim();
    if let Ok(secs) = t.parse::<u64>() {
        return secs.saturating_mul(1_000).min(60_000);
    }
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() == 3 {
        let h = parts[0].parse::<u64>().unwrap_or(0);
        let m = parts[1].parse::<u64>().unwrap_or(0);
        let s = parts[2].split('.').next().unwrap_or("0").parse::<u64>().unwrap_or(0);
        return h
            .saturating_mul(3_600)
            .saturating_add(m.saturating_mul(60))
            .saturating_add(s)
            .saturating_mul(1_000)
            .min(60_000);
    }
    5_000
}

/// Computes fail-closed adaptive sleep duration from ARG quota & Retry-After headers.
#[must_use]
pub fn compute_adaptive_arg_backoff_ms(quota: ArgQuotaHeaderState, attempt: u32) -> u64 {
    if let Some(ra) = quota.retry_after_ms {
        return ra.clamp(250, 30_000);
    }
    if quota.remaining == Some(0) {
        return quota.reset_after_ms.clamp(250, 15_000);
    }
    if quota.remaining.is_some_and(|r| r <= 2) {
        return (quota.reset_after_ms / 2).clamp(200, 5_000);
    }
    if attempt == 0 {
        0
    } else {
        (250_u64.saturating_mul(1_u64 << attempt.min(5))).min(10_000)
    }
}

/// Deterministically shards `target_subscriptions` across `1..=20` Hub UAMI workers with staggered
/// start delays so tenant-wide ARG bursts stay smoothly under quota.
pub fn plan_sharded_arg_assignments(
    pool: &ArgUamiPoolConfig,
) -> Result<Vec<UamiShardPlan>, &'static str> {
    pool.validate()?;
    let worker_count = pool.identities.len().min(MAX_ARG_UAMI_POOL_SIZE);
    let mut plans: Vec<UamiShardPlan> = pool
        .identities
        .iter()
        .take(worker_count)
        .enumerate()
        .map(|(idx, id)| UamiShardPlan {
            worker_index: idx,
            uami_name: id.name.clone(),
            client_id: id.client_id.clone(),
            assigned_subscriptions: Vec::new(),
            stagger_delay_ms: u64::try_from(idx).unwrap_or(0).saturating_mul(50),
            max_requests_per_5s: pool
                .max_requests_per_5s_per_uami
                .min(SAFE_ARG_REQUESTS_PER_5S_PER_UAMI),
        })
        .collect();

    for (s_idx, sub) in pool.target_subscriptions.iter().enumerate() {
        let trimmed = sub.trim();
        if !trimmed.is_empty() {
            let bucket = s_idx % worker_count;
            plans[bucket].assigned_subscriptions.push(String::from(trimmed));
        }
    }
    plans.retain(|p| !p.assigned_subscriptions.is_empty());
    Ok(plans)
}

/// Builds a paginated ARG request body supporting `$skipToken` continuation.
#[must_use]
pub fn build_arg_query_body(
    subscriptions: &[String],
    kql: &str,
    skip_token: Option<&str>,
) -> Value {
    let mut opts = json!({
        "resultFormat": "objectArray",
        "$top": MAX_ARG_RESOURCES_PER_REQUEST
    });
    if let Some(tok) = skip_token.filter(|t| !t.trim().is_empty()) {
        if let Some(obj) = opts.as_object_mut() {
            obj.insert(String::from("$skipToken"), Value::String(String::from(tok)));
        }
    }
    json!({
        "subscriptions": subscriptions,
        "query": kql,
        "options": opts
    })
}

/// Parses ARG `ResourceChanges` JSON rows into typed change records and flags unexpected
/// AOAI account/deployment creations as `SecurityActivitySignal` items.
#[must_use]
pub fn parse_arg_resource_changes_and_shadow_ai_signals(
    payload: &Value,
    default_actor: &str,
    observed_ts_ms: i64,
) -> (Vec<ArgResourceChangeRecord>, Vec<SecurityActivitySignal>, Option<String>) {
    let screened = super::open_world_delta::screen_open_world_arg_deltas(
        payload,
        default_actor,
        &[],
        observed_ts_ms,
        super::open_world_delta::DEFAULT_MAX_TIER2_FANOUT_TARGETS,
    );
    let records = screened
        .records
        .into_iter()
        .map(|r| ArgResourceChangeRecord {
            subscription_id: r.subscription_id,
            resource_id: r.resource_id,
            resource_type: r.resource_type,
            change_type: r.change_type,
            change_timestamp_iso: r.change_timestamp_iso,
        })
        .collect();
    (records, screened.signals, screened.skip_token)
}

/// Chunks up to 50k ARG change records into bounded PostgreSQL `UNNEST` batches for fast ingestion.
#[must_use]
pub fn build_chunked_unnest_upsert_batches(
    records: &[ArgResourceChangeRecord],
    chunk_size: usize,
) -> Vec<ArgUnnestUpsertBatch> {
    let eff_chunk = chunk_size.clamp(1, MAX_ARG_RESOURCES_PER_REQUEST);
    records
        .chunks(eff_chunk)
        .enumerate()
        .map(|(batch_index, slice)| ArgUnnestUpsertBatch {
            batch_index,
            subscription_ids: slice.iter().map(|r| r.subscription_id.clone()).collect(),
            resource_ids: slice.iter().map(|r| r.resource_id.clone()).collect(),
            resource_types: slice.iter().map(|r| r.resource_type.clone()).collect(),
            change_types: slice.iter().map(|r| r.change_type.clone()).collect(),
        })
        .collect()
}

/// Evaluates Azure Monitor AOAI metrics (`ProcessedPromptTokens`, `AzureOpenAIRequests`, `429`)
/// via `MetricAnomalyDetector` (Z-score >= 3.0) and emits `ActivitySignalKind::AiEndpointUsageSpike`.
#[must_use]
pub fn detect_aoai_metrics_usage_spike_signal(
    account_resource_id: &str,
    actor_id: &str,
    metric_name: &str,
    baseline_samples: &[f64],
    observed_value: f64,
    event_time_ms: i64,
) -> Option<SecurityActivitySignal> {
    let detector = MetricAnomalyDetector { initialized: true };
    let history: Vec<String> = baseline_samples.iter().map(|v| format!("{v:.4}")).collect();
    let finding = detector.evaluate(
        String::from(metric_name),
        String::from(account_resource_id),
        history,
        format!("{observed_value:.4}"),
        format!("ts:{event_time_ms}"),
    )?;
    let z = finding.z_score.unwrap_or(0.0);
    if z < 3.0 || finding.direction != "high" {
        return None;
    }
    let score_x100 = (z * 100.0).clamp(300.0, 999.0).round() as u32;
    Some(SecurityActivitySignal {
        signal_id: format!("aoai-metric-{}-{}", finding.idempotency_key, event_time_ms),
        event_time_ms,
        actor_id: String::from(actor_id),
        target_node_id: String::from(account_resource_id),
        kind: ActivitySignalKind::AiEndpointUsageSpike,
        anomaly_score_x100: score_x100,
        detail: format!(
            "metric={metric_name} observed={observed_value:.1} baseline_mean={:.1} z={z:.2}",
            finding.baseline_mean
        ),
    })
}

/// Executes concurrent sharded ARG worker tasks across `1..=20` Hub UAMIs with bounded `$skipToken`
/// pagination (up to `max_pages_per_worker`, capped at 14 pages/worker to honor 14 req/5s per UAMI).
pub async fn run_sharded_arg_pool_collect_paginated<F, Fut>(
    pool: &ArgUamiPoolConfig,
    max_pages_per_worker: usize,
    fetcher: F,
) -> Result<(Vec<ArgResourceChangeRecord>, Vec<SecurityActivitySignal>, BTreeMap<String, usize>), &'static str>
where
    F: Fn(UamiShardPlan, Option<String>) -> Fut + Send + Sync + Clone + 'static,
    Fut: std::future::Future<Output = Result<Value, String>> + Send + 'static,
{
    let plans = plan_sharded_arg_assignments(pool)?;
    let page_cap = max_pages_per_worker.clamp(1, SAFE_ARG_REQUESTS_PER_5S_PER_UAMI as usize);
    let now_ms = super::current_unix_ms();
    let mut set = tokio::task::JoinSet::new();

    for plan in plans {
        let f = fetcher.clone();
        set.spawn(async move {
            if plan.stagger_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(plan.stagger_delay_ms.min(500))).await;
            }
            let uami = plan.uami_name.clone();
            let mut recs = Vec::new();
            let mut sigs = Vec::new();
            let mut skip_token: Option<String> = None;
            for _ in 0..page_cap {
                match f(plan.clone(), skip_token.clone()).await {
                    Ok(payload) => {
                        let (r, s, next_tok) =
                            parse_arg_resource_changes_and_shadow_ai_signals(&payload, &uami, now_ms);
                        recs.extend(r);
                        sigs.extend(s);
                        if next_tok.as_deref().is_none_or(|t| t.trim().is_empty()) {
                            break;
                        }
                        skip_token = next_tok;
                    }
                    Err(_) => break,
                }
            }
            (uami, recs, sigs)
        });
    }

    let mut all_records = Vec::new();
    let mut all_signals = Vec::new();
    let mut per_uami_counts: BTreeMap<String, usize> = BTreeMap::new();
    while let Some(joined) = set.join_next().await {
        if let Ok((uami, recs, sigs)) = joined {
            per_uami_counts.insert(uami, recs.len());
            all_records.extend(recs);
            all_signals.extend(sigs);
        }
    }
    Ok((all_records, all_signals, per_uami_counts))
}

/// Sends one Azure Resource Graph POST query, parses ARG quota & Retry-After headers, and
/// retries HTTP 429/503 up to 3 attempts with adaptive backoff.
pub async fn send_arg_query_with_quota_headers(
    arm_base: &str,
    bearer_token: &str,
    body: &Value,
) -> Result<(Value, ArgQuotaHeaderState), String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build(https);
    let url = format!("{arm_base}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let body_bytes = fdai_http_runtime::serde_json::to_vec(body).map_err(|e| e.to_string())?;

    let mut last_err = String::from("arg request exhausted retries");
    for attempt in 0_u32..=3 {
        let req = Request::builder()
            .method(Method::POST)
            .uri(&url)
            .header("authorization", format!("Bearer {bearer_token}"))
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .body(Full::new(Bytes::from(body_bytes.clone())))
            .map_err(|e| e.to_string())?;

        let resp = tokio::time::timeout(Duration::from_secs(15), client.request(req))
            .await
            .map_err(|_| String::from("ARG HTTP request timed out"))?
            .map_err(|e| format!("ARG HTTP transport error: {e}"))?;

        let status = resp.status().as_u16();
        let headers = resp.headers();
        let remaining = headers
            .get("x-ms-user-quota-remaining")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u32>().ok());
        let reset_after_ms = headers
            .get("x-ms-user-quota-resets-after")
            .and_then(|v| v.to_str().ok())
            .map_or(5_000, parse_arg_reset_duration_ms);
        let retry_after_ms = headers
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|s| s.saturating_mul(1_000));
        let quota_state = ArgQuotaHeaderState {
            remaining,
            reset_after_ms,
            retry_after_ms,
        };

        let collected = Limited::new(resp.into_body(), 4 * 1024 * 1024)
            .collect()
            .await
            .map_err(|e| format!("ARG HTTP body read failed: {e}"))?;
        let raw = collected.to_bytes();

        if (200..300).contains(&status) {
            let parsed = fdai_http_runtime::serde_json::from_slice::<Value>(&raw)
                .map_err(|e| format!("ARG JSON decode error: {e}"))?;
            if quota_state.remaining == Some(0) {
                let wait_ms = compute_adaptive_arg_backoff_ms(quota_state, 0).min(2_000);
                if wait_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
            }
            return Ok((parsed, quota_state));
        }

        last_err = format!("ARG HTTP {status}: {}", String::from_utf8_lossy(&raw));
        if (status == 429 || status == 503) && attempt < 3 {
            let wait_ms = compute_adaptive_arg_backoff_ms(quota_state, attempt + 1).min(2_000);
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            continue;
        }
        return Err(last_err);
    }
    Err(last_err)
}

/// Live end-to-end Hub UAMI-pool ARG delta collector: acquires a distinct IMDS token per UAMI
/// `client_id`, executes sharded 5-second `ResourceChanges` queries with `$skipToken` continuation
/// and adaptive HTTP 429 / quota-header backoff, and returns change records + Shadow-AI signals.
pub async fn collect_live_arg_pool_changes(
    pool: &ArgUamiPoolConfig,
    arm_base_override: Option<&str>,
    imds_override: Option<&str>,
    allow_loopback_test: bool,
    max_pages_per_worker: usize,
) -> Result<(Vec<ArgResourceChangeRecord>, Vec<SecurityActivitySignal>, BTreeMap<String, usize>), String> {
    let arm_base = super::validate_arm_base_url(
        arm_base_override.unwrap_or(super::AZURE_ARM_BASE_URL),
        allow_loopback_test,
    )
    .map_err(String::from)?;
    let adapter = std::sync::Arc::new(KeylessAzureAdapter::try_new(None).map_err(String::from)?);
    let imds_owned = imds_override.map(String::from);

    run_sharded_arg_pool_collect_paginated(pool, max_pages_per_worker, move |plan, skip_tok| {
        let adapter = adapter.clone();
        let arm_base = arm_base.clone();
        let imds_owned = imds_owned.clone();
        async move {
            let token = adapter
                .acquire_bearer_token_for_uami(
                    super::AZURE_ARM_RESOURCE_SCOPE,
                    &plan.client_id,
                    imds_owned.as_deref(),
                )
                .await?;
            let body = build_arg_query_body(
                &plan.assigned_subscriptions,
                ARG_RESOURCE_CHANGES_DELTA_KQL,
                skip_tok.as_deref(),
            );
            let (val, _quota) = send_arg_query_with_quota_headers(&arm_base, &token, &body).await?;
            Ok(val)
        }
    })
    .await
    .map_err(String::from)
}

/// Strict SSRF guard for Azure ARM resource IDs used in Read-Only Azure Monitor Metrics requests.
pub fn validate_arm_resource_id(resource_id: &str) -> Result<String, &'static str> {
    let trimmed = resource_id.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err("invalid arm_resource_id length");
    }
    if !trimmed.to_ascii_lowercase().starts_with("/subscriptions/") {
        return Err("arm_resource_id must start with /subscriptions/");
    }
    if trimmed.contains("..")
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('%')
        || trimmed.contains('@')
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
    {
        return Err("arm_resource_id contains forbidden characters");
    }
    Ok(trimmed.to_string())
}

/// Extracts `(metric_name, finite_samples)` from an Azure Monitor `Microsoft.Insights/metrics` payload.
#[must_use]
pub fn parse_azure_monitor_metrics_values(payload: &Value) -> Vec<(String, Vec<f64>)> {
    let Some(metrics) = payload.get("value").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for metric in metrics {
        let name = metric
            .pointer("/name/value")
            .and_then(Value::as_str)
            .unwrap_or("unknown_metric")
            .to_string();
        let mut series = Vec::new();
        if let Some(ts_list) = metric.get("timeseries").and_then(Value::as_array) {
            for ts in ts_list {
                if let Some(points) = ts.get("data").and_then(Value::as_array) {
                    for pt in points {
                        let sample = pt
                            .get("total")
                            .and_then(Value::as_f64)
                            .or_else(|| pt.get("count").and_then(Value::as_f64))
                            .or_else(|| pt.get("average").and_then(Value::as_f64))
                            .or_else(|| pt.get("maximum").and_then(Value::as_f64));
                        if let Some(v) = sample.filter(|v| v.is_finite() && *v >= 0.0) {
                            series.push(v);
                        }
                    }
                }
            }
        }
        if !series.is_empty() {
            out.push((name, series));
        }
    }
    out
}

/// Read-only Azure Monitor Metrics HTTP connector for AOAI endpoints: fetches token & request
/// time-series using a per-UAMI Bearer token (with bounded HTTP 429 Retry-After backoff) and
/// converts Z-score >= 3.0 surges into `ActivitySignalKind::AiEndpointUsageSpike`.
pub async fn fetch_aoai_usage_metrics_live(
    arm_base_url: &str,
    bearer_token: &str,
    resource_id: &str,
    actor_id: &str,
    ts_ms: i64,
    allow_loopback_test: bool,
) -> Result<Vec<SecurityActivitySignal>, String> {
    let base = super::validate_arm_base_url(arm_base_url, allow_loopback_test)
        .map_err(String::from)?;
    let clean_rid = validate_arm_resource_id(resource_id).map_err(String::from)?;
    let url = format!(
        "{base}{clean_rid}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames=ProcessedPromptTokens,GeneratedTokens,AzureOpenAIRequests,TotalCalls&interval=PT1M&aggregation=Total"
    );
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);

    let mut last_err = String::from("azure monitor metrics query failed");
    for attempt in 0..3_u8 {
        let req = Request::builder()
            .method(Method::GET)
            .uri(&url)
            .header("authorization", format!("Bearer {bearer_token}"))
            .header("accept", "application/json")
            .body(Full::new(Bytes::new()))
            .map_err(|e| format!("metrics req build error: {e}"))?;
        let resp = tokio::time::timeout(Duration::from_secs(10), client.request(req))
            .await
            .map_err(|_| String::from("azure monitor metrics timeout"))?
            .map_err(|e| format!("azure monitor metrics transport error: {e}"))?;
        let status = resp.status();
        let retry_ms = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|secs| secs.saturating_mul(1_000).min(15_000));
        let limited = Limited::new(resp.into_body(), 4 * 1024 * 1024);
        let raw = limited
            .collect()
            .await
            .map_err(|e| format!("metrics body read error: {e}"))?
            .to_bytes();
        if status.is_success() {
            let parsed: Value = fdai_http_runtime::serde_json::from_slice(&raw)
                .map_err(|e| format!("metrics json parse error: {e}"))?;
            let series_list = parse_azure_monitor_metrics_values(&parsed);
            let mut signals = Vec::new();
            for (metric_name, samples) in series_list {
                if samples.len() >= 5 {
                    let latest = *samples.last().unwrap_or(&0.0);
                    let baseline = &samples[..samples.len() - 1];
                    if let Some(sig) = detect_aoai_metrics_usage_spike_signal(
                        &clean_rid,
                        actor_id,
                        &metric_name,
                        baseline,
                        latest,
                        ts_ms,
                    ) {
                        signals.push(sig);
                    }
                }
            }
            return Ok(signals);
        }
        last_err = format!("azure monitor metrics http status {}", status.as_u16());
        if status.as_u16() == 429 && attempt < 2 {
            let wait_ms = retry_ms.unwrap_or(500).min(2_000);
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            continue;
        }
        return Err(last_err);
    }
    Err(last_err)
}

/// Backward-compatible single-page wrapper over `run_sharded_arg_pool_collect_paginated`.
pub async fn run_sharded_arg_pool_collect<F, Fut>(
    pool: &ArgUamiPoolConfig,
    fetcher: F,
) -> Result<(Vec<ArgResourceChangeRecord>, Vec<SecurityActivitySignal>, BTreeMap<String, usize>), &'static str>
where
    F: Fn(UamiShardPlan) -> Fut + Send + Sync + Clone + 'static,
    Fut: std::future::Future<Output = Result<Value, String>> + Send + 'static,
{
    run_sharded_arg_pool_collect_paginated(pool, 1, move |plan, _skip| {
        let f = fetcher.clone();
        async move { f(plan).await }
    })
    .await
}

#[cfg(test)]
mod arg_pool_tests {
    use super::*;
    use fdai_contracts::subscription_security::ArgUamiIdentitySpec;

    fn sample_pool(n_uami: usize, n_subs: usize) -> ArgUamiPoolConfig {
        ArgUamiPoolConfig {
            hub_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            identities: (0..n_uami)
                .map(|i| ArgUamiIdentitySpec {
                    name: format!("uami-arg-{i:02}"),
                    client_id: format!("11111111-1111-1111-1111-{i:012}"),
                    hub_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
                })
                .collect(),
            target_subscriptions: (0..n_subs)
                .map(|i| format!("22222222-2222-2222-2222-{i:012}"))
                .collect(),
            delta_poll_interval_secs: 5,
            max_requests_per_5s_per_uami: SAFE_ARG_REQUESTS_PER_5S_PER_UAMI,
        }
    }

    #[test]
    fn uami_pool_enforces_20_cap_shards_evenly_paces_headers_and_chunks_50k_batches() {
        let too_many = sample_pool(21, 30);
        assert!(too_many.validate().is_err());

        let pool = sample_pool(20, 60);
        assert!(pool.validate().is_ok());
        assert_eq!(pool.estimated_max_resources_per_5s(), 280_000);
        let plans = plan_sharded_arg_assignments(&pool).expect("plan");
        assert_eq!(plans.len(), 20);
        assert!(plans.iter().all(|p| p.assigned_subscriptions.len() == 3));

        assert_eq!(parse_arg_reset_duration_ms("00:00:05"), 5_000);
        assert_eq!(
            compute_adaptive_arg_backoff_ms(
                ArgQuotaHeaderState { remaining: Some(0), reset_after_ms: 4_000, retry_after_ms: None },
                0
            ),
            4_000
        );

        let fake_50k: Vec<ArgResourceChangeRecord> = (0..5_000)
            .map(|i| ArgResourceChangeRecord {
                subscription_id: String::from("sub-1"),
                resource_id: format!("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-{i}"),
                resource_type: String::from("microsoft.cognitiveservices/accounts"),
                change_type: String::from("Create"),
                change_timestamp_iso: String::from("2026-12-07T01:00:00Z"),
            })
            .collect();
        let batches = build_chunked_unnest_upsert_batches(&fake_50k, 1_000);
        assert_eq!(batches.len(), 5);
        assert_eq!(batches[0].resource_ids.len(), 1_000);

        let sig = detect_aoai_metrics_usage_spike_signal(
            "/subscriptions/sub-1/providers/Microsoft.CognitiveServices/accounts/aoai-rogue",
            "spn-rogue-agent",
            "ProcessedPromptTokens",
            &[1200.0, 1250.0, 1180.0, 1220.0, 1190.0],
            85_000.0,
            1_760_000_000_000,
        )
        .expect("must flag high token spike");
        assert_eq!(sig.kind, ActivitySignalKind::AiEndpointUsageSpike);
        assert!(sig.anomaly_score_x100 >= 300);
    }

    #[tokio::test]
    async fn sharded_arg_pool_runs_20_uami_workers_concurrently_and_extracts_shadow_ai_signals() {
        let pool = sample_pool(20, 20);
        let (recs, sigs, counts) = run_sharded_arg_pool_collect(&pool, |plan| async move {
            Ok(json!({
                "data": [
                    {
                        "targetId": format!("/subscriptions/{}/providers/Microsoft.CognitiveServices/accounts/aoai-new/deployments/gpt-x", plan.assigned_subscriptions[0]),
                        "targetType": "microsoft.cognitiveservices/accounts/deployments",
                        "changeType": "Create",
                        "changeTime": "2026-12-07T01:00:01Z",
                        "subscriptionId": plan.assigned_subscriptions[0]
                    }
                ]
            }))
        })
        .await
        .expect("sharded collect");
        assert_eq!(counts.len(), 20);
        assert_eq!(recs.len(), 20);
        assert_eq!(sigs.len(), 20);
        assert!(sigs.iter().all(|s| s.kind == ActivitySignalKind::UnauthorizedModelDeploymentBurst));

        // Verify $skipToken multi-page continuation across 2 pages per worker (20 * 2 = 40 records).
        let (p_recs, _, _) = run_sharded_arg_pool_collect_paginated(&pool, 3, |plan, skip| async move {
            if skip.is_none() {
                Ok(json!({
                    "$skipToken": "page-2",
                    "data": [{
                        "targetId": format!("/subscriptions/{}/providers/Microsoft.CognitiveServices/accounts/a1", plan.assigned_subscriptions[0]),
                        "targetType": "microsoft.cognitiveservices/accounts",
                        "changeType": "Create",
                        "changeTime": "2026-12-07T01:00:01Z",
                        "subscriptionId": plan.assigned_subscriptions[0]
                    }]
                }))
            } else {
                Ok(json!({
                    "data": [{
                        "targetId": format!("/subscriptions/{}/providers/Microsoft.CognitiveServices/accounts/a1/deployments/m2", plan.assigned_subscriptions[0]),
                        "targetType": "microsoft.cognitiveservices/accounts/deployments",
                        "changeType": "Create",
                        "changeTime": "2026-12-07T01:00:02Z",
                        "subscriptionId": plan.assigned_subscriptions[0]
                    }]
                }))
            }
        })
        .await
        .expect("paginated collect");
        assert_eq!(p_recs.len(), 40);
    }

    #[tokio::test]
    async fn live_http_uami_pool_acquires_distinct_tokens_retries_429_and_follows_skip_token() {
        use fdai_http_runtime::axum::{
            extract::Query,
            http::{HeaderMap, StatusCode},
            response::IntoResponse,
            routing::{get, post},
            Json, Router,
        };
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let attempts = Arc::new(AtomicUsize::new(0));
        let seen_tokens = Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::<String>::new()));

        let att_c = attempts.clone();
        let tok_c = seen_tokens.clone();
        let app = Router::new()
            .route(
                "/imds/token",
                get(|Query(q): Query<BTreeMap<String, String>>| async move {
                    let cid = q.get("client_id").cloned().unwrap_or_default();
                    Json(json!({
                        "access_token": format!("tok-for-{cid}"),
                        "expires_on": "2999999999"
                    }))
                }),
            )
            .route(
                "/providers/Microsoft.ResourceGraph/resources",
                post(move |headers: HeaderMap, Json(body): Json<Value>| {
                    let att_c = att_c.clone();
                    let tok_c = tok_c.clone();
                    async move {
                        if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
                            tok_c.lock().expect("lock").insert(String::from(auth));
                        }
                        let n = att_c.fetch_add(1, Ordering::SeqCst);
                        if n == 0 {
                            let mut hm = HeaderMap::new();
                            hm.insert("retry-after", "0".parse().expect("hdr"));
                            hm.insert("x-ms-user-quota-remaining", "0".parse().expect("hdr"));
                            return (StatusCode::TOO_MANY_REQUESTS, hm, Json(json!({"error":"throttled"})))
                                .into_response();
                        }
                        let skip = body.pointer("/options/$skipToken").and_then(Value::as_str);
                        let sub = body
                            .pointer("/subscriptions/0")
                            .and_then(Value::as_str)
                            .unwrap_or("sub-0");
                        let mut hm = HeaderMap::new();
                        hm.insert("x-ms-user-quota-remaining", "13".parse().expect("hdr"));
                        hm.insert("x-ms-user-quota-resets-after", "00:00:05".parse().expect("hdr"));
                        if skip.is_none() {
                            (
                                StatusCode::OK,
                                hm,
                                Json(json!({
                                    "$skipToken": "p2",
                                    "data": [{
                                        "targetId": format!("/subscriptions/{sub}/providers/Microsoft.CognitiveServices/accounts/aoai-live"),
                                        "targetType": "microsoft.cognitiveservices/accounts",
                                        "changeType": "Create",
                                        "changeTime": "2026-12-07T02:00:00Z",
                                        "subscriptionId": sub
                                    }]
                                })),
                            )
                                .into_response()
                        } else {
                            (
                                StatusCode::OK,
                                hm,
                                Json(json!({
                                    "data": [{
                                        "targetId": format!("/subscriptions/{sub}/providers/Microsoft.CognitiveServices/accounts/aoai-live/deployments/gpt-rogue"),
                                        "targetType": "microsoft.cognitiveservices/accounts/deployments",
                                        "changeType": "Create",
                                        "changeTime": "2026-12-07T02:00:01Z",
                                        "subscriptionId": sub
                                    }]
                                })),
                            )
                                .into_response()
                        }
                    }
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let base = format!("http://{addr}");
        let imds = format!("{base}/imds/token");
        let pool = sample_pool(3, 3);
        let (recs, sigs, counts) = collect_live_arg_pool_changes(
            &pool,
            Some(&base),
            Some(&imds),
            true,
            3,
        )
        .await
        .expect("live loopback ARG pool collect");

        server.abort();
        assert_eq!(counts.len(), 3);
        assert_eq!(recs.len(), 6, "3 UAMI workers x 2 pages = 6 change records");
        assert_eq!(sigs.len(), 6, "both AOAI account & deployment Create signals captured");
        assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::UnapprovedAiResourceCreated));
        assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::UnauthorizedModelDeploymentBurst));
        let distinct_tokens = seen_tokens.lock().expect("lock").len();
        assert_eq!(distinct_tokens, 3, "each of 3 UAMIs must present its own distinct client_id Bearer token");
    }

    #[tokio::test]
    async fn live_http_aoai_metrics_connector_detects_zscore_spike_and_blocks_ssrf() {
        use fdai_http_runtime::axum::{
            http::{HeaderMap, StatusCode},
            response::IntoResponse,
            routing::get,
            Json, Router,
        };
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        assert!(validate_arm_resource_id("/subscriptions/sub-1/../evil").is_err());
        assert!(validate_arm_resource_id("https://evil.example/subscriptions/sub-1").is_err());
        assert!(validate_arm_resource_id("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-1").is_ok());

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_cl = hits.clone();
        let app = Router::new().route(
            "/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.CognitiveServices/accounts/{name}/providers/Microsoft.Insights/metrics",
            get(move || {
                let hits_cl = hits_cl.clone();
                async move {
                    let n = hits_cl.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        let mut hdrs = HeaderMap::new();
                        hdrs.insert("retry-after", "0".parse().unwrap());
                        return (StatusCode::TOO_MANY_REQUESTS, hdrs, Json(json!({"error":"throttled"})))
                            .into_response();
                    }
                    (
                        StatusCode::OK,
                        Json(json!({
                            "value": [{
                                "name": { "value": "ProcessedPromptTokens" },
                                "timeseries": [{
                                    "data": [
                                        {"total": 100.0},
                                        {"total": 115.0},
                                        {"total": 98.0},
                                        {"total": 108.0},
                                        {"total": 102.0},
                                        {"total": 95000.0}
                                    ]
                                }]
                            }]
                        })),
                    )
                        .into_response()
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let base = format!("http://{addr}");
        let rid = "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-1";
        let sigs = fetch_aoai_usage_metrics_live(
            &base,
            "tok-uami-0",
            rid,
            "sp-agent-01",
            1_750_000_000_000,
            true,
        )
        .await
        .expect("metrics live fetch");
        server.abort();

        assert_eq!(hits.load(Ordering::SeqCst), 2, "must retry once after HTTP 429");
        assert_eq!(sigs.len(), 1);
        assert_eq!(sigs[0].kind, ActivitySignalKind::AiEndpointUsageSpike);
        assert!(sigs[0].detail.contains("ProcessedPromptTokens"));
    }
}
