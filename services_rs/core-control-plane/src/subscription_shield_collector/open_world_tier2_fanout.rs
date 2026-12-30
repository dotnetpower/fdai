// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tier-2 Parallel Multi-Service Azure Monitor Metrics + Non-Fatal DCGM GPU Probe +
//! Live Open-World 20-UAMI ARG Pool Collector (SRP submodule of `subscription_shield_collector`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fdai_contracts::subscription_security::{
    ActivitySignalKind, ArgUamiIdentitySpec, SecurityActivitySignal,
};
use fdai_domain_core::anomaly_detection::MetricAnomalyDetector;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::Value;
use fdai_http_runtime::KeylessAzureAdapter;

use super::arg_uami_pool::{parse_azure_monitor_metrics_values, validate_arm_resource_id};
use super::open_world_delta::{
    gpu_dcgm_metrics_spec_for_resource_type, metrics_spec_for_resource_type,
    screen_open_world_arg_deltas, MonitorFanoutTarget, OpenWorldDeltaRecord,
    DEFAULT_MAX_TIER2_FANOUT_TARGETS,
};
use super::{validate_arm_base_url, AZURE_ARM_RESOURCE_SCOPE};

/// Evaluates any multi-service Azure Monitor time series via `MetricAnomalyDetector` (Z >= 3.0)
/// and emits `AiEndpointUsageSpike` (for AOAI) or `DataPlaneConsumptionSurge` (all other services).
#[must_use]
pub fn detect_generic_monitor_consumption_spike(
    resource_id: &str,
    resource_type: &str,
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
        String::from(resource_id),
        history,
        format!("{observed_value:.4}"),
        format!("ts:{event_time_ms}"),
    )?;
    let z = finding.z_score.unwrap_or(0.0);
    if z < 3.0 || finding.direction != "high" {
        return None;
    }
    let score_x100 = (z * 100.0).clamp(300.0, 999.0).round() as u32;
    let is_aoai = resource_type
        .trim()
        .eq_ignore_ascii_case("microsoft.cognitiveservices/accounts");
    Some(SecurityActivitySignal {
        signal_id: format!(
            "tier2-metric-{}-{event_time_ms}",
            finding.idempotency_key
        ),
        event_time_ms,
        actor_id: String::from(actor_id),
        target_node_id: String::from(resource_id),
        kind: if is_aoai {
            ActivitySignalKind::AiEndpointUsageSpike
        } else {
            ActivitySignalKind::DataPlaneConsumptionSurge
        },
        anomaly_score_x100: score_x100,
        detail: format!(
            "resource_type={resource_type} metric={metric_name} observed={observed_value:.1} baseline_mean={:.1} z={z:.2}",
            finding.baseline_mean
        ),
    })
}

/// Read-only multi-service Azure Monitor Metrics HTTP connector with SSRF guard & 429 retry.
pub async fn fetch_generic_monitor_metrics_live(
    arm_base_url: &str,
    bearer_token: &str,
    resource_id: &str,
    resource_type: &str,
    actor_id: &str,
    ts_ms: i64,
    allow_loopback_test: bool,
) -> Result<Vec<SecurityActivitySignal>, String> {
    let base = validate_arm_base_url(arm_base_url, allow_loopback_test).map_err(String::from)?;
    let clean_rid = validate_arm_resource_id(resource_id).map_err(String::from)?;
    let (metric_names, aggregation) = metrics_spec_for_resource_type(resource_type)
        .ok_or_else(|| format!("unsupported monitor metrics resource_type: {resource_type}"))?;
    let url = format!(
        "{base}{clean_rid}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={metric_names}&interval=PT1M&aggregation={aggregation}"
    );
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);

    let mut last_err = String::from("azure monitor generic metrics query failed");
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
                    if let Some(sig) = detect_generic_monitor_consumption_spike(
                        &clean_rid,
                        resource_type,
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
            let wait_ms = retry_ms.unwrap_or(400).min(2_000);
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            continue;
        }
        return Err(last_err);
    }
    Err(last_err)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tier2FanoutSummary {
    pub signals: Vec<SecurityActivitySignal>,
    pub uamis_used: BTreeSet<String>,
    pub targets_probed: usize,
    pub failed_targets: usize,
}

/// Non-fatal secondary AMA/DCGM GPU utilization metrics probe (catches pure-CUDA abuse even
/// when host `Percentage CPU` stays flat).
pub async fn fetch_gpu_dcgm_utilization_metrics_live(
    arm_base_url: &str,
    bearer_token: &str,
    resource_id: &str,
    resource_type: &str,
    actor_id: &str,
    ts_ms: i64,
    allow_loopback_test: bool,
) -> Result<Vec<SecurityActivitySignal>, String> {
    let base = validate_arm_base_url(arm_base_url, allow_loopback_test).map_err(String::from)?;
    let clean_rid = validate_arm_resource_id(resource_id).map_err(String::from)?;
    let Some((metric_names, aggregation, metric_ns)) =
        gpu_dcgm_metrics_spec_for_resource_type(resource_type)
    else {
        return Ok(Vec::new());
    };
    let url = format!(
        "{base}{clean_rid}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={metric_names}&metricnamespace={metric_ns}&interval=PT1M&aggregation={aggregation}"
    );
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let req = Request::builder()
        .method(Method::GET)
        .uri(&url)
        .header("authorization", format!("Bearer {bearer_token}"))
        .header("accept", "application/json")
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("gpu dcgm req build error: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(6), client.request(req))
        .await
        .map_err(|_| String::from("gpu dcgm metrics timeout"))?
        .map_err(|e| format!("gpu dcgm transport error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("gpu dcgm metrics status {}", resp.status().as_u16()));
    }
    let limited = Limited::new(resp.into_body(), 4 * 1024 * 1024);
    let raw = limited
        .collect()
        .await
        .map_err(|e| format!("gpu dcgm body read error: {e}"))?
        .to_bytes();
    let parsed: Value = fdai_http_runtime::serde_json::from_slice(&raw)
        .map_err(|e| format!("gpu dcgm json parse error: {e}"))?;
    let series_list = parse_azure_monitor_metrics_values(&parsed);
    let mut signals = Vec::new();
    for (metric_name, samples) in series_list {
        if samples.len() >= 5 {
            let latest = *samples.last().unwrap_or(&0.0);
            let baseline = &samples[..samples.len() - 1];
            if let Some(sig) = detect_generic_monitor_consumption_spike(
                &clean_rid,
                resource_type,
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
    Ok(signals)
}

/// Runs Tier-2 multi-service Azure Monitor Metrics fan-out concurrently via `tokio::task::JoinSet`
/// distributed round-robin across up to 20 Hub UAMIs with strict partial-failure isolation.
/// For GPU-capable compute planes, also executes a non-fatal secondary DCGM/AMA GPU utilization
/// probe so pure-CUDA abuse with flat host CPU is still captured.
pub async fn run_parallel_tier2_monitor_fanout(
    identities: &[ArgUamiIdentitySpec],
    targets: &[MonitorFanoutTarget],
    arm_base_url: &str,
    imds_override: Option<&str>,
    now_ms: i64,
    allow_loopback_test: bool,
) -> Tier2FanoutSummary {
    let mut summary = Tier2FanoutSummary {
        targets_probed: targets.len(),
        ..Tier2FanoutSummary::default()
    };
    if identities.is_empty() || targets.is_empty() {
        return summary;
    }
    let Ok(adapter) = KeylessAzureAdapter::try_new(None) else {
        summary.failed_targets = targets.len();
        return summary;
    };
    let adapter = Arc::new(adapter);
    let mut join_set = tokio::task::JoinSet::new();

    for (idx, target) in targets.iter().cloned().enumerate() {
        let uami = &identities[idx % identities.len()];
        let client_id = uami.client_id.clone();
        let uami_name = uami.name.clone();
        let adapter = adapter.clone();
        let arm_base = String::from(arm_base_url);
        let imds_owned = imds_override.map(String::from);
        join_set.spawn(async move {
            let token = adapter
                .acquire_bearer_token_for_uami(
                    AZURE_ARM_RESOURCE_SCOPE,
                    &client_id,
                    imds_owned.as_deref(),
                )
                .await
                .map_err(|_| ())?;
            let mut sigs = fetch_generic_monitor_metrics_live(
                &arm_base,
                &token,
                &target.resource_id,
                &target.resource_type,
                &target.actor_id,
                now_ms,
                allow_loopback_test,
            )
            .await
            .map_err(|_| ())?;
            if gpu_dcgm_metrics_spec_for_resource_type(&target.resource_type).is_some() {
                if let Ok(mut gpu_sigs) = fetch_gpu_dcgm_utilization_metrics_live(
                    &arm_base,
                    &token,
                    &target.resource_id,
                    &target.resource_type,
                    &target.actor_id,
                    now_ms,
                    allow_loopback_test,
                )
                .await
                {
                    sigs.append(&mut gpu_sigs);
                }
            }
            Ok::<(String, Vec<SecurityActivitySignal>), ()>((uami_name, sigs))
        });
    }

    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok((uami_name, mut sigs))) => {
                summary.uamis_used.insert(uami_name);
                summary.signals.append(&mut sigs);
            }
            _ => {
                summary.failed_targets += 1;
            }
        }
    }
    summary
}

/// Live Open-World 20-UAMI parallel ARG 5s delta collector preserving full `OpenWorldDeltaRecord`
/// metadata (`location`, `sku_name`, `estimated_hourly_cost_cents`, `correlation_id`, `changed_by`)
/// and applying `allowed_regions` Tier-1 screening directly during collection.
pub async fn collect_live_arg_pool_changes_open_world(
    pool: &fdai_contracts::subscription_security::ArgUamiPoolConfig,
    allowed_regions: &[String],
    arm_base_override: Option<&str>,
    imds_override: Option<&str>,
    allow_loopback_test: bool,
    max_pages_per_worker: usize,
) -> Result<(Vec<OpenWorldDeltaRecord>, Vec<SecurityActivitySignal>, BTreeMap<String, usize>), String> {
    let (recs, sigs, counts, _targets) = collect_live_arg_pool_changes_open_world_with_targets(
        pool,
        allowed_regions,
        arm_base_override,
        imds_override,
        allow_loopback_test,
        max_pages_per_worker,
    )
    .await?;
    Ok((recs, sigs, counts))
}

/// Extended Open-World ARG delta collector preserving priority-sorted Tier-2 Monitor fanout
/// targets (skipping `Delete` records and retaining true `changed_by` actors).
pub async fn collect_live_arg_pool_changes_open_world_with_targets(
    pool: &fdai_contracts::subscription_security::ArgUamiPoolConfig,
    allowed_regions: &[String],
    arm_base_override: Option<&str>,
    imds_override: Option<&str>,
    allow_loopback_test: bool,
    max_pages_per_worker: usize,
) -> Result<
    (
        Vec<OpenWorldDeltaRecord>,
        Vec<SecurityActivitySignal>,
        BTreeMap<String, usize>,
        Vec<MonitorFanoutTarget>,
    ),
    String,
> {
    let arm_base = validate_arm_base_url(
        arm_base_override.unwrap_or(super::AZURE_ARM_BASE_URL),
        allow_loopback_test,
    )
    .map_err(String::from)?;
    let plans = super::arg_uami_pool::plan_sharded_arg_assignments(pool).map_err(String::from)?;
    let page_cap = max_pages_per_worker.clamp(
        1,
        fdai_contracts::subscription_security::SAFE_ARG_REQUESTS_PER_5S_PER_UAMI as usize,
    );
    let adapter = Arc::new(KeylessAzureAdapter::try_new(None).map_err(String::from)?);
    let imds_owned = imds_override.map(String::from);
    let regions_arc = Arc::new(allowed_regions.to_vec());

    let mut join_set = tokio::task::JoinSet::new();
    for plan in plans {
        let adapter = adapter.clone();
        let arm_base = arm_base.clone();
        let imds_owned = imds_owned.clone();
        let regions = regions_arc.clone();
        join_set.spawn(async move {
            if plan.stagger_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(plan.stagger_delay_ms.min(500))).await;
            }
            let token = adapter
                .acquire_bearer_token_for_uami(
                    AZURE_ARM_RESOURCE_SCOPE,
                    &plan.client_id,
                    imds_owned.as_deref(),
                )
                .await?;
            let mut skip_token: Option<String> = None;
            let mut worker_recs = Vec::new();
            let mut worker_sigs = Vec::new();
            let mut worker_targets = Vec::new();
            for _ in 0..page_cap {
                let body = super::arg_uami_pool::build_arg_query_body(
                    &plan.assigned_subscriptions,
                    super::arg_uami_pool::ARG_RESOURCE_CHANGES_DELTA_KQL,
                    skip_token.as_deref(),
                );
                let (val, _quota) = super::arg_uami_pool::send_arg_query_with_quota_headers(
                    &arm_base, &token, &body,
                )
                .await?;
                let now_ms = super::current_unix_ms();
                let mut screened = screen_open_world_arg_deltas(
                    &val,
                    &plan.uami_name,
                    &regions,
                    now_ms,
                    DEFAULT_MAX_TIER2_FANOUT_TARGETS,
                );
                worker_recs.append(&mut screened.records);
                worker_sigs.append(&mut screened.signals);
                worker_targets.append(&mut screened.priority_targets);
                match screened.skip_token {
                    Some(tok) if !tok.trim().is_empty() => skip_token = Some(tok),
                    _ => break,
                }
            }
            Ok::<
                (
                    String,
                    Vec<OpenWorldDeltaRecord>,
                    Vec<SecurityActivitySignal>,
                    Vec<MonitorFanoutTarget>,
                ),
                String,
            >((plan.uami_name, worker_recs, worker_sigs, worker_targets))
        });
    }

    let mut all_recs = Vec::new();
    let mut all_sigs = Vec::new();
    let mut merged_targets: BTreeMap<String, MonitorFanoutTarget> = BTreeMap::new();
    let mut per_uami_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut last_err: Option<String> = None;
    let mut any_succeeded = false;
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok((uami_name, mut recs, mut sigs, targets))) => {
                any_succeeded = true;
                *per_uami_counts.entry(uami_name).or_insert(0) += recs.len();
                all_recs.append(&mut recs);
                all_sigs.append(&mut sigs);
                for t in targets {
                    let key = t.resource_id.to_ascii_lowercase();
                    merged_targets
                        .entry(key)
                        .and_modify(|existing| {
                            if t.priority_score > existing.priority_score {
                                *existing = t.clone();
                            }
                        })
                        .or_insert(t);
                }
            }
            Ok(Err(e)) => last_err = Some(e),
            Err(e) => last_err = Some(format!("worker join error: {e}")),
        }
    }
    if !any_succeeded {
        return Err(last_err.unwrap_or_else(|| String::from("all open-world ARG workers failed")));
    }
    let mut priority_targets: Vec<MonitorFanoutTarget> = merged_targets.into_values().collect();
    priority_targets.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| a.resource_id.cmp(&b.resource_id))
    });
    priority_targets.truncate(DEFAULT_MAX_TIER2_FANOUT_TARGETS);
    Ok((all_recs, all_sigs, per_uami_counts, priority_targets))
}

