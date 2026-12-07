//! Open-World 5-Second ARG Delta Tier-1 Risk Screener & Tier-2 Parallel Multi-Service
//! Azure Monitor Metrics + Activity Log `caller` Correlator.
//!
//! Removes the static 15-type whitelist bottleneck by screening EVERY `Create`/`Update`/`Delete`
//! record from `ARG_RESOURCE_CHANGES_DELTA_KQL` in O(N) pure Rust (zero extra API calls in Tier-1),
//! then dispatching bounded priority targets via `tokio::task::JoinSet` round-robin across up to
//! 20 Hub UAMIs with strict partial-failure isolation and SSRF protection.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fdai_contracts::subscription_security::{
    ActivitySignalKind, ArgUamiIdentitySpec, SecurityActivitySignal,
};
use fdai_domain_core::migrated::detection::anomaly::MetricAnomalyDetector;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::Value;
use fdai_http_runtime::KeylessAzureAdapter;

use super::arg_uami_pool::{parse_azure_monitor_metrics_values, validate_arm_resource_id};
use super::{validate_arm_base_url, AZURE_ARM_RESOURCE_SCOPE};

pub const DEFAULT_MAX_TIER2_FANOUT_TARGETS: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWorldDeltaRecord {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub change_type: String,
    pub change_timestamp_iso: String,
    pub correlation_id: String,
    pub changed_by: String,
    pub location: String,
    pub sku_name: String,
    pub sku_capacity: u64,
    pub estimated_hourly_cost_cents: u64,
    pub has_marketplace_plan: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorFanoutTarget {
    pub resource_id: String,
    pub resource_type: String,
    pub actor_id: String,
    pub priority_score: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWorldScreeningResult {
    pub records: Vec<OpenWorldDeltaRecord>,
    pub signals: Vec<SecurityActivitySignal>,
    pub priority_targets: Vec<MonitorFanoutTarget>,
    pub skip_token: Option<String>,
}

/// Deterministic conservative hourly cost estimator (in USD cents/hour) for high-cost Azure SKUs,
/// PTU deployments, GPU VMs, AKS nodepool bursts, Cosmos RU/s, Ultra Disks, and Marketplace SaaS.
#[must_use]
pub fn estimate_hourly_cost_cents(
    resource_type: &str,
    sku_name: &str,
    capacity: u64,
    has_marketplace_plan: bool,
) -> u64 {
    let rtype = resource_type.trim().to_ascii_lowercase();
    let sku = sku_name.trim().to_ascii_lowercase();
    let eff_cap = capacity.max(1);

    if has_marketplace_plan || rtype == "microsoft.saas/resources" {
        return 60_000_u64.saturating_mul(eff_cap.min(100));
    }
    if sku.contains("provisionedmanaged") || (rtype.contains("cognitiveservices") && sku.contains("ptu")) {
        // AOAI PTU: ~$2/hr per PTU -> 200 cents/PTU/hr
        return 200_u64.saturating_mul(eff_cap);
    }
    if sku.contains("h100") || sku.contains("nd96") {
        return 98_000_u64.saturating_mul(eff_cap);
    }
    if sku.contains("a100") || sku.contains("standard_nd") || sku.contains("standard_nc") {
        return 32_000_u64.saturating_mul(eff_cap);
    }
    if sku.contains("standard_nv") {
        return 12_000_u64.saturating_mul(eff_cap);
    }
    if rtype.contains("managedclusters/agentpools") || rtype.contains("virtualmachinescalesets") {
        if capacity >= 20 {
            return 2_500_u64.saturating_mul(capacity);
        }
    }
    if rtype.contains("documentdb/databaseaccounts") && capacity >= 20_000 {
        // Cosmos DB RU/s: ~$0.008/hr per 100 RU/s -> ~0.8 cents per 100 RU/s
        return (capacity / 100).saturating_mul(1).saturating_mul(100);
    }
    if sku.contains("ultrassd_lrs") {
        return 35_000_u64.saturating_mul(eff_cap);
    }
    if rtype == "microsoft.network/natgateways" {
        return 5_000;
    }
    0
}

fn extract_str_from_changes(changes: Option<&Value>, keys: &[&str]) -> String {
    let Some(obj) = changes.and_then(Value::as_object) else {
        return String::new();
    };
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if keys.iter().any(|needle| kl.contains(needle)) {
            if let Some(s) = v.get("newValue").and_then(Value::as_str).or_else(|| v.as_str()) {
                let t = s.trim();
                if !t.is_empty() {
                    return String::from(t);
                }
            }
        }
    }
    String::new()
}

fn extract_u64_from_changes(changes: Option<&Value>, keys: &[&str]) -> u64 {
    let Some(obj) = changes.and_then(Value::as_object) else {
        return 0;
    };
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if keys.iter().any(|needle| kl.contains(needle)) {
            if let Some(n) = v
                .get("newValue")
                .and_then(Value::as_u64)
                .or_else(|| v.as_u64())
                .or_else(|| {
                    v.get("newValue")
                        .and_then(Value::as_str)
                        .and_then(|s| s.trim().parse::<u64>().ok())
                })
            {
                return n;
            }
        }
    }
    0
}

/// Maps any Azure resource type to its read-only Azure Monitor Metrics specification
/// (`(metricnames, aggregation)`) for Tier-2 Data-Plane consumption surge probing.
#[must_use]
pub fn metrics_spec_for_resource_type(resource_type: &str) -> Option<(&'static str, &'static str)> {
    let low = resource_type.trim().to_ascii_lowercase();
    if low == "microsoft.cognitiveservices/accounts" {
        Some((
            "ProcessedPromptTokens,GeneratedTokens,AzureOpenAIRequests,TotalCalls",
            "Total",
        ))
    } else if low == "microsoft.compute/virtualmachines"
        || low == "microsoft.compute/virtualmachinescalesets"
    {
        Some(("Percentage CPU,Network Out Total", "Average"))
    } else if low == "microsoft.containerservice/managedclusters"
        || low == "microsoft.containerservice/managedclusters/agentpools"
    {
        Some(("node_cpu_usage_percentage,kube_node_status_allocatable_cpu_cores", "Average"))
    } else if low == "microsoft.documentdb/databaseaccounts" {
        Some(("NormalizedRUConsumption,TotalRequestUnits", "Maximum"))
    } else if low == "microsoft.operationalinsights/workspaces" {
        Some(("IngestedDataVolume", "Total"))
    } else if low == "microsoft.network/natgateways" {
        Some(("ByteCount,SNATConnectionCount", "Total"))
    } else if low == "microsoft.logic/workflows" {
        Some(("RunsStarted,BillableActionExecutions", "Total"))
    } else if low == "microsoft.web/sites" {
        Some(("FunctionExecutionCount,Requests", "Total"))
    } else if low == "microsoft.storage/storageaccounts" {
        Some(("Egress,Transactions", "Total"))
    } else {
        None
    }
}

/// Pure-Rust O(N) Tier-1 Open-World screener over `ARG_RESOURCE_CHANGES_DELTA_KQL` rows.
/// Evaluates EVERY Azure resource type across `Create`, `Update`, and `Delete` with zero whitelist.
#[must_use]
pub fn screen_open_world_arg_deltas(
    payload: &Value,
    default_actor: &str,
    allowed_regions: &[String],
    observed_ts_ms: i64,
    max_tier2_targets: usize,
) -> OpenWorldScreeningResult {
    let skip_token = payload
        .get("$skipToken")
        .and_then(Value::as_str)
        .map(String::from);
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let allowed_set: BTreeSet<String> = allowed_regions
        .iter()
        .map(|r| r.trim().to_ascii_lowercase())
        .filter(|r| !r.is_empty())
        .collect();

    let mut records = Vec::with_capacity(rows.len());
    let mut signals = Vec::new();
    let mut target_map: BTreeMap<String, MonitorFanoutTarget> = BTreeMap::new();

    for (idx, row) in rows.iter().enumerate() {
        let rid = row.get("targetId").and_then(Value::as_str).unwrap_or("").trim();
        let rtype = row
            .get("targetType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let ctype = row.get("changeType").and_then(Value::as_str).unwrap_or("").trim();
        let sub = row
            .get("subscriptionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let cts = row.get("changeTime").and_then(Value::as_str).unwrap_or("").trim();
        if rid.is_empty() || rtype.is_empty() {
            continue;
        }

        let correlation_id = row
            .get("correlationId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let changed_by = row
            .get("changedBy")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_actor);
        let changes = row.get("changes");

        let location = row
            .get("location")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| extract_str_from_changes(changes, &["location"]));
        let sku_name = row
            .get("sku")
            .and_then(|s| s.get("name").and_then(Value::as_str).or_else(|| s.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| extract_str_from_changes(changes, &["sku.name", "vmsize", "tier"]));
        let sku_capacity = row
            .get("sku")
            .and_then(|s| s.get("capacity").and_then(Value::as_u64))
            .unwrap_or_else(|| {
                extract_u64_from_changes(
                    changes,
                    &["sku.capacity", "maxcount", "count", "throughput", "maxthroughput"],
                )
            });
        let has_plan = row.get("plan").is_some_and(|p| !p.is_null())
            || rtype == "microsoft.saas/resources"
            || !extract_str_from_changes(changes, &["plan.name", "plan.product"]).is_empty();
        let est_cost = estimate_hourly_cost_cents(&rtype, &sku_name, sku_capacity, has_plan);
        let changes_text = changes
            .map(|c| c.to_string().to_ascii_lowercase())
            .unwrap_or_default();

        let is_create = ctype.eq_ignore_ascii_case("Create");
        let is_update = ctype.eq_ignore_ascii_case("Update");
        let is_delete = ctype.eq_ignore_ascii_case("Delete");

        let mut priority: u16 = 0;

        // 1. Delete of guardrails, locks, diagnostic settings, Defender, or Private Endpoints (INV-10)
        if is_delete
            && (rtype.contains("authorization/locks")
                || rtype.contains("authorization/policyassignments")
                || rtype.contains("insights/diagnosticsettings")
                || rtype.contains("security/pricings")
                || rtype.contains("network/privateendpoints"))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-del-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                anomaly_score_x100: 490,
                detail: format!("ARG 5s delta detected guardrail Delete `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(95);
        }

        // 2. Policy Exemptions / DoNotEnforce bypass & Quota increase requests (INV-10)
        if (is_create || is_update)
            && (rtype.contains("authorization/policyexemptions")
                || (rtype.contains("authorization/policyassignments")
                    && changes_text.contains("donotenforce")))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-exemp-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                anomaly_score_x100: 485,
                detail: format!("ARG 5s delta detected policy bypass `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(95);
        }
        if (is_create || is_update)
            && (rtype.contains("microsoft.quota/quotas")
                || rtype.contains("microsoft.support/supporttickets"))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-quota-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::QuotaIncreaseRequested,
                anomaly_score_x100: 430,
                detail: format!("ARG 5s delta detected quota request `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(85);
        }

        // 3. Stealth Persistence: Custom Role, Runbook/Hybrid Worker, Cross-Tenant Peering, FIC, Slots (INV-09)
        if (is_create || is_update)
            && (rtype.contains("authorization/roledefinitions")
                || rtype.contains("automationaccounts/runbooks")
                || rtype.contains("hybridrunbookworkergroups")
                || rtype.contains("virtualnetworkpeerings")
                || rtype.contains("privateendpointconnections")
                || rtype.contains("federatedidentitycredentials")
                || rtype.contains("microsoft.web/sites/slots"))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-stealth-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 460,
                detail: format!("ARG 5s delta detected stealth persistence `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(90);
        }

        // 4. Rare Region Deployment (T1535 -> INV-09)
        if (is_create || is_update)
            && !allowed_set.is_empty()
            && !location.is_empty()
            && !allowed_set.contains(&location.to_ascii_lowercase())
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-region-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::RareRegionDeployment,
                anomaly_score_x100: 440,
                detail: format!("ARG 5s delta detected rare region `{location}` for `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(88);
        }

        // 5. Shadow-AI AOAI Create & PTU Update / High-Cost SKU / Marketplace SaaS (AP-15 & INV-07)
        if is_create && rtype == "microsoft.cognitiveservices/accounts/deployments" {
            signals.push(SecurityActivitySignal {
                signal_id: format!("arg-delta-dep-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::UnauthorizedModelDeploymentBurst,
                anomaly_score_x100: 440,
                detail: format!("ARG 5s delta detected new LLM deployment `{rid}` (sku={sku_name}, cap={sku_capacity}, corr={correlation_id})"),
            });
            priority = priority.max(96);
        } else if is_create && rtype == "microsoft.cognitiveservices/accounts" {
            signals.push(SecurityActivitySignal {
                signal_id: format!("arg-delta-aoai-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::UnapprovedAiResourceCreated,
                anomaly_score_x100: 410,
                detail: format!("ARG 5s delta detected new AOAI account `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(94);
        }

        let capacity_cost_bomb = (rtype.contains("documentdb/databaseaccounts") && sku_capacity >= 20_000)
            || ((rtype.contains("managedclusters/agentpools")
                || rtype.contains("virtualmachinescalesets"))
                && sku_capacity >= 20)
            || rtype.contains("machinelearningservices/workspaces/computes");
        if (is_create || is_update) && (est_cost >= 25_000 || has_plan || capacity_cost_bomb) {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-cost-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::HighCostResourceProvisioned,
                anomaly_score_x100: if est_cost >= 100_000 || capacity_cost_bomb { 495 } else { 425 },
                detail: format!(
                    "ARG 5s delta detected high-cost {ctype} `{rtype}` sku=`{sku_name}` cap={sku_capacity} est_hourly_cents={est_cost} (corr={correlation_id})"
                ),
            });
            priority = priority.max(95);
        }

        // 6. Enqueue Tier-2 Monitor Metrics target if resource type supports consumption metrics
        if !is_delete && metrics_spec_for_resource_type(&rtype).is_some() {
            let eff_prio = priority.max(60);
            target_map
                .entry(rid.to_ascii_lowercase())
                .and_modify(|e| {
                    if eff_prio > e.priority_score {
                        e.priority_score = eff_prio;
                    }
                })
                .or_insert_with(|| MonitorFanoutTarget {
                    resource_id: String::from(rid),
                    resource_type: rtype.clone(),
                    actor_id: String::from(changed_by),
                    priority_score: eff_prio,
                });
        }

        records.push(OpenWorldDeltaRecord {
            subscription_id: String::from(sub),
            resource_id: String::from(rid),
            resource_type: rtype,
            change_type: String::from(ctype),
            change_timestamp_iso: String::from(cts),
            correlation_id: String::from(correlation_id),
            changed_by: String::from(changed_by),
            location,
            sku_name,
            sku_capacity,
            estimated_hourly_cost_cents: est_cost,
            has_marketplace_plan: has_plan,
        });
    }

    let mut priority_targets: Vec<MonitorFanoutTarget> = target_map.into_values().collect();
    priority_targets.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| a.resource_id.cmp(&b.resource_id))
    });
    let cap = max_tier2_targets.clamp(1, 64);
    priority_targets.truncate(cap);

    OpenWorldScreeningResult {
        records,
        signals,
        priority_targets,
        skip_token,
    }
}

/// Correlates ARG delta signals with ARM Activity Log events to replace fallback actors with
/// exact authenticated `caller` identities (matched via `correlationId` or target resource ID).
pub fn correlate_activity_log_callers(
    signals: &mut [SecurityActivitySignal],
    activity_rows: &[Value],
) -> usize {
    let mut by_corr: BTreeMap<String, String> = BTreeMap::new();
    let mut by_target: BTreeMap<String, String> = BTreeMap::new();
    for row in activity_rows {
        let caller = row
            .get("caller")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if caller.is_empty() {
            continue;
        }
        if let Some(corr) = row
            .get("correlationId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            by_corr.insert(corr.to_ascii_lowercase(), String::from(caller));
        }
        if let Some(res_id) = row
            .get("resourceId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            by_target.insert(res_id.to_ascii_lowercase(), String::from(caller));
        }
    }

    let mut updated = 0_usize;
    for sig in signals.iter_mut() {
        let corr_match = sig
            .detail
            .split("corr=")
            .nth(1)
            .and_then(|tail| tail.split([')', ' ', ',']).next())
            .map(|c| c.trim().to_ascii_lowercase())
            .filter(|c| !c.is_empty())
            .and_then(|c| by_corr.get(&c));
        if let Some(caller) = corr_match.or_else(|| by_target.get(&sig.target_node_id.to_ascii_lowercase())) {
            if sig.actor_id != *caller {
                sig.actor_id = caller.clone();
                updated += 1;
            }
        }
    }
    updated
}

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

/// Runs Tier-2 multi-service Azure Monitor Metrics fan-out concurrently via `tokio::task::JoinSet`
/// distributed round-robin across up to 20 Hub UAMIs with strict partial-failure isolation.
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
            let sigs = fetch_generic_monitor_metrics_live(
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
                match screened.skip_token {
                    Some(tok) if !tok.trim().is_empty() => skip_token = Some(tok),
                    _ => break,
                }
            }
            Ok::<(String, Vec<OpenWorldDeltaRecord>, Vec<SecurityActivitySignal>), String>((
                plan.uami_name,
                worker_recs,
                worker_sigs,
            ))
        });
    }

    let mut all_recs = Vec::new();
    let mut all_sigs = Vec::new();
    let mut per_uami_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut last_err: Option<String> = None;
    let mut any_succeeded = false;
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok((uami_name, mut recs, mut sigs))) => {
                any_succeeded = true;
                *per_uami_counts.entry(uami_name).or_insert(0) += recs.len();
                all_recs.append(&mut recs);
                all_sigs.append(&mut sigs);
            }
            Ok(Err(e)) => last_err = Some(e),
            Err(e) => last_err = Some(format!("worker join error: {e}")),
        }
    }
    if !any_succeeded {
        return Err(last_err.unwrap_or_else(|| String::from("all open-world ARG workers failed")));
    }
    Ok((all_recs, all_sigs, per_uami_counts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::axum::{
        extract::Query,
        http::StatusCode,
        response::IntoResponse,
        routing::get,
        Json, Router,
    };
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn open_world_screener_captures_cost_stealth_bypass_delete_rare_region_and_correlates_caller() {
        let payload = json!({
            "data": [
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-1/deployments/gpt4o-ptu",
                    "targetType": "microsoft.cognitiveservices/accounts/deployments",
                    "changeType": "Update",
                    "changeTime": "2026-12-07T13:00:00Z",
                    "correlationId": "corr-ptu-1",
                    "location": "brazilsouth",
                    "sku": { "name": "ProvisionedManaged", "capacity": 500 }
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/providers/Microsoft.Authorization/policyExemptions/ex-rogue",
                    "targetType": "microsoft.authorization/policyexemptions",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T13:00:01Z",
                    "correlationId": "corr-ex-1"
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/providers/Microsoft.Authorization/locks/lock-kv",
                    "targetType": "microsoft.authorization/locks",
                    "changeType": "Delete",
                    "changeTime": "2026-12-07T13:00:02Z",
                    "correlationId": "corr-del-1"
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/resourceGroups/rg-net/providers/Microsoft.Network/virtualNetworks/vnet-1/virtualNetworkPeerings/peer-ext",
                    "targetType": "microsoft.network/virtualnetworks/virtualnetworkpeerings",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T13:00:03Z",
                    "correlationId": "corr-peer-1"
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/providers/Microsoft.Quota/quotas/StandardNDSv5",
                    "targetType": "microsoft.quota/quotas",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T13:00:04Z",
                    "correlationId": "corr-quota-1"
                }
            ]
        });

        let mut screened = screen_open_world_arg_deltas(
            &payload,
            "fallback-actor",
            &[String::from("koreacentral"), String::from("eastus")],
            1_750_000_000_000,
            20,
        );
        assert_eq!(screened.records.len(), 5);
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::HighCostResourceProvisioned));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::RareRegionDeployment));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::PolicyExemptionOrBypassRegistered));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::GuardrailOrResourceDeleted));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::StealthPersistenceMutated));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::QuotaIncreaseRequested));

        let activity_rows = vec![
            json!({ "correlationId": "corr-ptu-1", "caller": "spn-malicious-agent@corp" }),
            json!({ "correlationId": "corr-ex-1", "caller": "spn-malicious-agent@corp" }),
        ];
        let matched = correlate_activity_log_callers(&mut screened.signals, &activity_rows);
        assert!(matched >= 2);
        assert!(screened
            .signals
            .iter()
            .any(|s| s.actor_id == "spn-malicious-agent@corp"));
    }

    #[tokio::test]
    async fn parallel_tier2_multiservice_fanout_isolates_partial_failures_across_uamis() {
        let imds_app = Router::new().route(
            "/metadata/identity/oauth2/token",
            get(|Query(q): Query<BTreeMap<String, String>>| async move {
                let cid = q.get("client_id").cloned().unwrap_or_default();
                Json(json!({ "access_token": format!("tok-{cid}"), "expires_in": "3600" }))
            }),
        );
        let imds_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind imds");
        let imds_addr = imds_listener.local_addr().expect("imds addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(imds_listener, imds_app).await;
        });

        let arm_app = Router::new().fallback(|req: Request<fdai_http_runtime::axum::body::Body>| async move {
            let path = req.uri().path().to_string();
            if path.contains("vm-fail-500") {
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "transient" })))
                    .into_response();
            }
            let metric_name = if path.contains("documentdb") {
                "NormalizedRUConsumption"
            } else if path.contains("natgateways") {
                "ByteCount"
            } else if path.contains("cognitiveservices") {
                "ProcessedPromptTokens"
            } else {
                "Percentage CPU"
            };
            let body = json!({
                "value": [{
                    "name": { "value": metric_name },
                    "timeseries": [{
                        "data": [
                            { "total": 10.0, "average": 10.0, "maximum": 10.0 },
                            { "total": 11.0, "average": 11.0, "maximum": 11.0 },
                            { "total": 10.5, "average": 10.5, "maximum": 10.5 },
                            { "total": 9.8, "average": 9.8, "maximum": 9.8 },
                            { "total": 10.2, "average": 10.2, "maximum": 10.2 },
                            { "total": 980.0, "average": 98.0, "maximum": 100.0 }
                        ]
                    }]
                }]
            });
            (StatusCode::OK, Json(body)).into_response()
        });
        let arm_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind arm");
        let arm_addr = arm_listener.local_addr().expect("arm addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(arm_listener, arm_app).await;
        });

        let identities: Vec<ArgUamiIdentitySpec> = (1..=4)
            .map(|i| ArgUamiIdentitySpec {
                name: format!("uami-{i}"),
                client_id: format!("cid-{i}"),
                hub_subscription_id: String::from("sub-hub"),
            })
            .collect();
        let targets = vec![
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.CognitiveServices/accounts/aoai-1"),
                resource_type: String::from("microsoft.cognitiveservices/accounts"),
                actor_id: String::from("spn-a"),
                priority_score: 96,
            },
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.DocumentDB/databaseAccounts/cosmos-1"),
                resource_type: String::from("microsoft.documentdb/databaseaccounts"),
                actor_id: String::from("spn-a"),
                priority_score: 95,
            },
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.Network/natGateways/nat-1"),
                resource_type: String::from("microsoft.network/natgateways"),
                actor_id: String::from("spn-a"),
                priority_score: 90,
            },
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/vm-fail-500"),
                resource_type: String::from("microsoft.compute/virtualmachines"),
                actor_id: String::from("spn-a"),
                priority_score: 85,
            },
        ];

        let summary = run_parallel_tier2_monitor_fanout(
            &identities,
            &targets,
            &format!("http://{arm_addr}"),
            Some(&format!("http://{imds_addr}/metadata/identity/oauth2/token")),
            1_750_000_000_000,
            true,
        )
        .await;
        assert_eq!(summary.targets_probed, 4);
        assert_eq!(summary.failed_targets, 1, "partial failure must be isolated");
        assert_eq!(summary.uamis_used.len(), 3);
        assert!(summary
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::AiEndpointUsageSpike));
        assert_eq!(
            summary
                .signals
                .iter()
                .filter(|s| s.kind == ActivitySignalKind::DataPlaneConsumptionSurge)
                .count(),
            2
        );
    }
}
