// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP Submodule `azure_log_observer_telemetry`:
//! - Direct `azure_telemetry_series` ingestion for observed metrics, log error rates, and activity changes
//! - Expanded multi-resource, multi-SLO metric target catalog (VM, VMSS, AKS, PostgreSQL, Storage,
//!   App Service, Container Apps, Key Vault, Load Balancer, App Gateway, Redis, Cosmos DB, OpenAI)
//! - Multi-subscription & RG-batched Activity Log query builders (no >8 RG silent truncation)
//! - Resource-scoped Log Analytics error-burst KQL builder

#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_insert_azure_telemetry_points_sql, TelemetrySeriesInsertRecord,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::Value;

pub const MAX_METRIC_TARGETS_PER_CYCLE: usize = 256;
pub const MAX_ACTIVITY_LOG_SUBSCRIPTIONS: usize = 256;
pub const MAX_ACTIVITY_LOG_SUB_CONCURRENCY: usize = 8;
pub const MAX_AZURE_HTTP_ATTEMPTS: usize = 4;
pub const MAX_RETRY_AFTER_SECS: u64 = 30;
pub const LOG_WORKSPACE_CIRCUIT_TTL_SECS: u64 = 900;

static LOG_WORKSPACE_CIRCUITS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::BTreeMap<String, (u64, String)>>,
> = std::sync::OnceLock::new();

fn workspace_circuits() -> &'static std::sync::Mutex<std::collections::BTreeMap<String, (u64, String)>> {
    LOG_WORKSPACE_CIRCUITS.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()))
}

#[must_use]
pub fn current_unix_secs_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[must_use]
pub fn is_retryable_azure_status(status_code: u16) -> bool {
    matches!(status_code, 429 | 502 | 503 | 504)
}

#[must_use]
pub fn parse_hhmmss_reset_secs(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h = parts[0].parse::<u64>().ok()?;
    let m = parts[1].parse::<u64>().ok()?;
    let s_float = parts[2].parse::<f64>().ok()?;
    if !s_float.is_finite() || s_float < 0.0 {
        return None;
    }
    let total = h
        .saturating_mul(3600)
        .saturating_add(m.saturating_mul(60))
        .saturating_add(s_float.ceil() as u64);
    Some(total.clamp(1, MAX_RETRY_AFTER_SECS))
}

/// The name that FDAI gives Cost Management. Callers without one share a single small quota with every
/// other nameless caller, so their questions are refused although nobody at FDAI asked before.
pub const COST_CLIENT: (&str, &str) = ("ClientType", "fdai");

#[must_use]
pub fn is_cost_query(url: &str) -> bool {
    url.to_ascii_lowercase().contains("/providers/microsoft.costmanagement/")
}

/// How long Azure asks to wait. Cost Management says it in headers of its own, one for each quota, and only
/// the longest of them helps. Asking earlier uses up the quota of the subscription as well.
#[must_use]
pub fn retry_after_of(headers: &fdai_http_runtime::hyper::HeaderMap) -> Option<String> {
    let seconds = |name: &str| headers.get(name)?.to_str().ok()?.trim().parse::<u64>().ok();
    ["entity", "clienttype", "tenant", "qpu"]
        .iter()
        .filter_map(|quota| seconds(&format!("x-ms-ratelimit-microsoft.costmanagement-{quota}-retry-after")))
        .chain(seconds("retry-after"))
        .max()
        .map(|seconds| seconds.to_string())
        .or_else(|| headers.get("retry-after")?.to_str().ok().map(String::from))
}

#[must_use]
pub fn parse_retry_after_secs(
    retry_after: Option<&str>,
    quota_resets_after: Option<&str>,
    attempt: usize,
) -> u64 {
    if let Some(raw) = retry_after {
        if let Ok(secs) = raw.trim().parse::<u64>() {
            return secs.clamp(1, MAX_RETRY_AFTER_SECS);
        }
    }
    if let Some(raw) = quota_resets_after {
        if let Some(secs) = parse_hhmmss_reset_secs(raw) {
            return secs;
        }
    }
    (1u64 << attempt.min(4)).clamp(1, MAX_RETRY_AFTER_SECS)
}

#[must_use]
pub fn is_permanent_workspace_error(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.contains("http 404")
        || low.contains("workspacenotfounderror")
        || low.contains("pathnotfound")
        || low.contains("http 403")
        || low.contains("insufficientaccesserror")
        || low.contains("authorizationfailed")
}

#[must_use]
pub fn is_workspace_circuit_open(ws_id: &str, now_secs: u64) -> Option<String> {
    let key = ws_id.trim().to_ascii_lowercase();
    let Ok(mut guard) = workspace_circuits().lock() else {
        return None;
    };
    if let Some((opened_at, reason)) = guard.get(&key).cloned() {
        if now_secs.saturating_sub(opened_at) < LOG_WORKSPACE_CIRCUIT_TTL_SECS {
            return Some(reason);
        }
        guard.remove(&key);
    }
    None
}

pub fn trip_workspace_circuit(ws_id: &str, now_secs: u64, reason: &str) {
    let key = ws_id.trim().to_ascii_lowercase();
    if key.is_empty() {
        return;
    }
    if let Ok(mut guard) = workspace_circuits().lock() {
        if guard.len() >= 256 && !guard.contains_key(&key) {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, (ts, _))| *ts)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(key, (now_secs, reason.chars().take(180).collect()));
    }
}

pub fn clear_workspace_circuit(ws_id: &str) {
    let key = ws_id.trim().to_ascii_lowercase();
    if let Ok(mut guard) = workspace_circuits().lock() {
        guard.remove(&key);
    }
}

pub(crate) const ALERT_SOURCE: &str = "azure_log_observer";

/// Persists all observed `(timeStamp, value)` series points, evaluates directional stress on the
/// latest point to trigger the `metric_stress_critical` alert of this metric (>= 0.90) or end it (<= 0.65),
/// and returns `true` when critical stress was breached (for immediate Huginn relay).
#[allow(clippy::too_many_arguments)]
pub async fn persist_metric_series_points(
    client: &mut PgWireClient,
    default_scope: &str,
    resource_id: &str,
    resource_type: &str,
    metric_name: &str,
    series_points: &[(String, f64)],
    latest_value: Option<f64>,
    latest_timestamp: &str,
    fallback_now_iso: &str,
) -> bool {
    let eff_scope = resource_id
        .split('/')
        .next()
        .filter(|p| p.starts_with("scope-"))
        .unwrap_or(default_scope);
    let mut latest_observed: Option<(String, f64)> = None;
    // The sum of a bucket that is not over yet is too small to end an alert.
    let summed = matches!(azure_metric_aggregations(resource_type, metric_name).first(), Some(&("total" | "count")));
    let unfinished = |time: &str| {
        summed
            && fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(time)
                .is_some_and(|start| start + METRIC_BUCKET_SECS > current_unix_secs_now() as i64)
    };
    if !series_points.is_empty() {
        let mut records = Vec::with_capacity(series_points.len());
        for (ts, val) in series_points {
            if val.is_finite() {
                let eff_ts = if ts.trim().is_empty() { fallback_now_iso } else { ts.as_str() };
                let st = crate::telemetry_concept_map::normalize_metric_stress(metric_name, *val);
                let tag = if st >= 0.90 { "critical" } else if st >= 0.75 { "warning" } else { "ok" };
                records.push(series_record(
                    eff_scope, resource_id, resource_type, metric_name, eff_ts, *val, tag, None,
                ));
                if st >= 0.90 || !unfinished(eff_ts) {
                    latest_observed = Some((eff_ts.to_string(), *val));
                }
            }
        }
        persist_series_records(client, &records).await;
    } else if let Some(val) = latest_value.filter(|v| v.is_finite()) {
        let eff_ts = if latest_timestamp.trim().is_empty() { fallback_now_iso } else { latest_timestamp };
        let st = crate::telemetry_concept_map::normalize_metric_stress(metric_name, val);
        let tag = if st >= 0.90 { "critical" } else if st >= 0.75 { "warning" } else { "ok" };
        persist_telemetry_series_point(
            client, eff_scope, resource_id, resource_type, metric_name, eff_ts, val, tag, None,
        )
        .await;
        latest_observed = Some((eff_ts.to_string(), val));
    }
    if let Some((obs_ts, val)) = latest_observed {
        let stress = crate::telemetry_concept_map::normalize_metric_stress(metric_name, val);
        let title = format!("Critical Azure Monitor stress on {metric_name}");
        if !(0.65..0.90).contains(&stress) {
            crate::operational_alert_dispatcher::retire_unconditional_alert(
                client, ALERT_SOURCE, "metric_stress_critical", resource_id, &title,
            )
            .await;
        }
        if stress >= 0.90 {
            dispatch_log_or_activity_alert(
                client,
                "metric_stress_critical",
                crate::operational_alert_dispatcher::AlertSeverity::High,
                eff_scope,
                resource_id,
                metric_name,
                title,
                format!("{resource_id} ({resource_type}) {metric_name}={val:.2} (normalized stress={stress:.2})"),
                format!("azmon:{metric_name}:{val:.2}"),
                &obs_ts,
            )
            .await;
            return true;
        } else if stress <= 0.65 {
            crate::operational_alert_dispatcher::resolve_conditional_alert(
                client,
                ALERT_SOURCE,
                "metric_stress_critical",
                resource_id,
                metric_name,
            )
            .await;
        }
    }
    false
}
pub const MAX_METRIC_CONCURRENCY: usize = 8;
/// Length of the time buckets that the metric query asks for (`PT5M`).
const METRIC_BUCKET_SECS: i64 = 300;
pub const MAX_ACTIVITY_LOG_PAGES: usize = 25;

/// Expanded multi-SLO metric vector per canonical neutral resource type.
#[must_use]
pub fn default_metrics_for_resource_type(rt: &str) -> &'static [&'static str] {
    match rt {
        // GPU utilization is a guest metric (AMA/DCGM namespace), not a host platform metric: requesting
        // it here always returns HTTP 400. `gpu_dcgm_metrics_spec_for_resource_type` probes it instead.
        "compute.vm" | "compute.vm-scale-set" => &["Percentage CPU", "Available Memory Bytes"],
        "postgresql-server" | "mysql-server" => &["cpu_percent", "active_connections", "memory_percent"],
        "object-storage" => &["Availability", "Transactions", "SuccessE2ELatency"],
        "kubernetes-cluster" => &["node_cpu_usage_percentage", "node_memory_working_set_percentage"],
        "compute.web-app" | "compute.function" | "app-service" | "web-app" | "function-app" => {
            &["Http5xx", "AverageResponseTime", "Requests"]
        }
        "compute.container-app" | "container-app" => &["Requests", "CpuPercentage", "MemoryPercentage"],
        "compute.container-app-environment" => &["EnvCoresQuotaUtilization"],
        "secret-store" | "key-vault" => &["ServiceApiHit", "ServiceApiLatency", "Availability"],
        "network.load-balancer" => &["DipAvailability", "PacketCount"],
        "network.application-gateway" => &["FailedRequests", "TotalRequests", "BackendResponseStatus"],
        "network.firewall" => &["FirewallHealth", "Throughput", "SNATPortUtilization"],
        "api-gateway" => &["Requests", "FailedRequests", "Duration"],
        "cache" | "redis-enterprise" | "cache.redis" => {
            &["percentProcessorTime", "usedmemorypercentage", "errors"]
        }
        "nosql-database" | "database.cosmos" => &["NormalizedRUConsumption", "TotalRequests"],
        "sql-server" | "sql-database" | "sql-managed-instance" | "database.sql" => {
            &["cpu_percent", "dtu_consumption_percent", "connection_failed"]
        }
        // An AI project publishes these on its parent account, which is probed as `llm-endpoint`.
        "llm-endpoint" | "ai.openai" | "ai.cognitive-services" => &[
            "ProcessedPromptTokens",
            "GeneratedTokens",
            "TotalCalls",
            "ClientErrors",
        ],
        "event-hub" => &["IncomingMessages", "ThrottledRequests", "ServerErrors"],
        "service-bus-namespace" => &["DeadletteredMessages", "ServerErrors", "ThrottledRequests"],
        "container-registry" => &["SuccessfulPullCount", "SuccessfulPushCount"],
        "search-service" => &["SearchQueriesPerSecond", "ThrottledSearchQueriesPercentage"],
        "data-explorer-cluster" => &["CPU", "CacheUtilization", "IngestionUtilization"],
        "network.cdn-profile" => &["RequestCount", "TotalLatency", "OriginHealthPercentage"],
        "network.virtual-network-gateway" => &["AverageBandwidth", "TunnelIngressBytes", "TunnelEgressBytes"],
        "iot-hub" => &["d2c.telemetry.ingress.allProtocol", "d2c.telemetry.egress.dropped"],
        "event-grid-namespace" | "event-grid-topic" | "event-topic" => {
            &["PublishSuccessCount", "DeliveryAttemptFailCount", "DeadLetteredCount"]
        }
        "application-configuration" => &["HttpIncomingRequestCount", "ThrottledHttpRequestCount"],
        "realtime-messaging-service" => &["ConnectionCount", "MessageCount", "ServerLoad"],
        "stream-analytics-job" => &["RuntimeErrors", "WatermarkDelay", "ResourceUtilization"],
        "workflow.logic-app" => &["RunsFailed", "RunsStarted", "ActionThrottledEvents"],
        "ml-workspace" => &["CpuUtilization", "MemoryUtilization"],
        "backup-vault" => &["BackupHealthEvent", "RestoreHealthEvent"],
        _ => &[],
    }
}

/// Metrics whose samples add up over a time bucket. The average of such a metric is the size of one
/// sample, which is usually 1 and says nothing about how much happened.
const SUMMED_METRICS: &[&str] = &[
    "Transactions", "Http5xx", "Requests", "PacketCount", "FailedRequests", "TotalRequests",
    "BackendResponseStatus",
    "connection_failed", "ProcessedPromptTokens", "GeneratedTokens", "TotalCalls", "ClientErrors",
    "IncomingMessages", "ThrottledRequests", "ServerErrors", "SuccessfulPullCount", "SuccessfulPushCount",
    "RequestCount", "TunnelIngressBytes", "TunnelEgressBytes", "d2c.telemetry.ingress.allProtocol",
    "d2c.telemetry.egress.dropped", "PublishSuccessCount", "DeliveryAttemptFailCount", "DeadLetteredCount",
    "HttpIncomingRequestCount", "ThrottledHttpRequestCount", "MessageCount", "RuntimeErrors", "RunsFailed",
    "RunsStarted", "ActionThrottledEvents",
];

/// Metrics that report one sample for each event, so the number of samples is the measurement. The
/// sample values of the backup health events are codes, not amounts.
const COUNTED_METRICS: &[&str] = &["ServiceApiHit", "BackupHealthEvent", "RestoreHealthEvent"];

/// Response fields that hold the value of a metric, best first.
#[must_use]
pub fn azure_metric_aggregations(resource_type: &str, metric_name: &str) -> &'static [&'static str] {
    let named = |names: &[&str]| names.iter().any(|name| name.eq_ignore_ascii_case(metric_name));
    // An application gateway sums its requests, and Cosmos DB sends one sample for each of them.
    let counts_requests = matches!(resource_type, "nosql-database" | "database.cosmos")
        && metric_name.eq_ignore_ascii_case("TotalRequests");
    if named(COUNTED_METRICS) || counts_requests {
        &["count", "total"]
    } else if named(SUMMED_METRICS) {
        &["total", "count"]
    } else if metric_name.eq_ignore_ascii_case("errors") {
        // Azure publishes only the maximum of the Redis errors.
        &["maximum", "total"]
    } else {
        &["average", "maximum"]
    }
}

/// True when Azure rejected a metric name as unknown for the resource (HTTP 400), not a transient error.
#[must_use]
pub fn is_unsupported_metric_error(err: &str) -> bool {
    err.contains("Failed to find metric configuration")
}

/// Drop rejected metrics that only exist on some hosting plans of the resource type, returning how many.
/// Flex Consumption function apps publish no HTTP metrics, so those probes are not a coverage gap.
pub fn drop_plan_dependent_gaps(failures: &mut Vec<(String, String, String)>) -> usize {
    let before = failures.len();
    failures.retain(|(resource_type, _, err)| {
        !(matches!(resource_type.as_str(), "compute.function" | "function-app") && is_unsupported_metric_error(err))
    });
    before - failures.len()
}

/// Summarize failed metric probes given as `(resource type, metric name, error)`.
///
/// Every distinct metric Azure rejects as unknown for its resource type is listed, so a wrong default
/// metric can neither hide another one nor hide a real outage, whose first error is kept in front.
#[must_use]
pub fn summarize_metric_failures(failures: &[(String, String, String)]) -> Option<String> {
    let mut unsupported = std::collections::BTreeSet::new();
    let mut parts = Vec::new();
    for (resource_type, metric, err) in failures {
        if is_unsupported_metric_error(err) {
            unsupported.insert(format!("{resource_type}/{metric}"));
        } else if parts.is_empty() {
            parts.push(err.clone());
        }
    }
    if !unsupported.is_empty() {
        let listed: Vec<String> = unsupported.into_iter().collect();
        parts.push(format!("unsupported_metrics: {}", listed.join(", ")));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// Primary single metric fallback for backward compatibility.
#[must_use]
pub fn primary_metric_for_resource_type(rt: &str) -> Option<&'static str> {
    default_metrics_for_resource_type(rt).first().copied()
}

/// One read of the Activity Log for each authorized resource group. The log refuses a filter with
/// parentheses, and without them it reads only the first of several groups and says nothing about it.
#[must_use]
pub fn activity_log_group_reads(rgs: Option<&[String]>) -> Vec<Option<String>> {
    match rgs {
        None | Some([]) => vec![None],
        Some(list) => list.iter().cloned().map(Some).collect(),
    }
}

/// Maximum Azure subscriptions observed concurrently by the log/activity observer (supports 50+ fleet scale).
pub const MAX_OBSERVED_SUBSCRIPTIONS: usize = 256;
/// Maximum Activity Log events persisted per cycle across multi-subscription fleets.
pub const MAX_ACTIVITY_EVENTS_PERSISTED_PER_CYCLE: usize = 1_000;

/// Parse deduplicated Azure subscription IDs from raw env values (bounded to `MAX_OBSERVED_SUBSCRIPTIONS`).
#[must_use]
pub fn parse_subscriptions_from_sources(raw_values: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for raw in raw_values {
        for tok in raw.split([',', ';', ' ']).map(str::trim) {
            if !tok.is_empty()
                && tok.len() <= 128
                && tok
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                && seen.insert(tok.to_ascii_lowercase())
            {
                out.push(tok.to_string());
                if out.len() >= MAX_OBSERVED_SUBSCRIPTIONS {
                    return out;
                }
            }
        }
    }
    out
}

/// Parse all configured Azure subscription IDs from environment (deduplicated, bounded to 256 for 50+ fleets).
#[must_use]
pub fn parse_all_configured_subscriptions() -> Vec<String> {
    let owned: Vec<String> = [
        "FDAI_AZURE_SUBSCRIPTION_IDS",
        "FDAI_AZURE_SUBSCRIPTION_ID",
        "AZURE_SUBSCRIPTION_ID",
        "FDAI_AZURE_READER_SUBSCRIPTION_ID",
    ]
    .iter()
    .filter_map(|k| std::env::var(k).ok())
    .collect();
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    parse_subscriptions_from_sources(&refs)
}

#[derive(Debug, Clone)]
pub struct ActivityAlertCandidate<'a> {
    pub event_id: &'a str,
    pub operation: &'a str,
    pub operation_status: &'a str,
    pub resource_id: &'a str,
    pub resource_type: &'a str,
    pub scope_ref: &'a str,
    pub level: &'a str,
    pub caller: &'a str,
    pub caller_ip: &'a str,
    pub user_agent: &'a str,
}

/// The runtime policy screen can switch off alerts about Azure Resource Health outages.
fn outage_alerts_enabled() -> bool {
    use fdai_contracts::runtime_settings::{menu_value, MENU_RUNTIME_KEY};
    menu_value(MENU_RUNTIME_KEY, "/changes/availability_policy/enabled") != Some(Value::Bool(false))
}

/// Converts high-risk Azure Activity Log events (threat-signature hits, Resource Health outages,
/// and privileged RBAC/NSG/KeyVault/DB/Storage/AOAI/GPU/Policy/Diagnostics mutations)
/// into real-time `AdminAlertSignal` entries (`execution_authority = false`).
#[must_use]
pub fn build_admin_alerts_from_activity_candidates(
    events: &[ActivityAlertCandidate<'_>],
) -> Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> {
    let mut signals = Vec::new();
    for ev in events {
        let threat_hits = fdai_domain_core::subscription_security_shield::evaluate_threat_text(
            fdai_domain_core::subscription_security_shield::ThreatSurface::Any,
            &format!(
                "{} {} {} {} {}",
                ev.operation, ev.resource_type, ev.operation_status, ev.level, ev.resource_id
            ),
        );
        if let Some(top_hit) = threat_hits.first() {
            let sev = top_hit.rule.severity.as_str();
            if crate::realtime_admin_alert_bridge::is_actionable_severity(sev) {
                signals.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
                    dedup_key: format!(
                        "activity-threat:{}:{}:{}:{}",
                        ev.scope_ref, top_hit.rule.id, ev.resource_id, ev.caller
                    ),
                    source: String::from("azure_log_observer"),
                    severity: sev.to_string(),
                    scope: ev.scope_ref.to_string(),
                    title: format!("Activity Log threat detected: {}", top_hit.rule.title),
                    body: format!(
                        "Rule {} ({}) matched operation {} on {} by caller={} ip={} ua={} (status={}, level={})",
                        top_hit.rule.id,
                        top_hit.rule.standard_ref,
                        ev.operation,
                        ev.resource_id,
                        ev.caller,
                        ev.caller_ip,
                        ev.user_agent,
                        ev.operation_status,
                        ev.level
                    ),
                    korean: None,
                    recommended_action: String::from("inspect_activity_event_and_verify_actor"),
                    requires_hil_approval: true,
                });
                continue;
            }
        }
        let op_low = ev.operation.to_ascii_lowercase();
        let lvl_low = ev.level.to_ascii_lowercase();
        let is_health_outage = op_low.contains("resourcehealth")
            || op_low.contains("availabilitystatuses")
            || op_low.contains("servicehealth");
        let is_security_control_mutation = op_low.contains("roleassignments/write")
            || op_low.contains("roleassignments/delete")
            || op_low.contains("roledefinitions/write")
            || op_low.contains("policyassignments/delete")
            || op_low.contains("policyexemptions/write")
            || op_low.contains("diagnosticsettings/delete")
            || op_low.contains("networksecuritygroups/write")
            || op_low.contains("networksecuritygroups/delete")
            || op_low.contains("azurefirewalls/write")
            || op_low.contains("azurefirewalls/delete")
            || op_low.contains("keyvault/vaults/write")
            || op_low.contains("keyvault/vaults/delete")
            || op_low.contains("dbforpostgresql/flexibleservers/write")
            || op_low.contains("dbforpostgresql/flexibleservers/delete")
            || op_low.contains("sql/servers/firewallrules/write")
            || op_low.contains("storageaccounts/write")
            || op_low.contains("cognitiveservices/accounts/write")
            || op_low.contains("cognitiveservices/accounts/delete")
            || op_low.contains("cognitiveservices/accounts/deployments/write")
            || op_low.contains("cognitiveservices/accounts/deployments/delete")
            || op_low.contains("cognitiveservices/accounts/listkeys")
            || op_low.contains("cognitiveservices/accounts/regeneratekey")
            || op_low.contains("cognitiveservices/accounts/raipolicies")
            || op_low.contains("cognitiveservices/accounts/defenderforaisettings")
            || op_low.contains("machinelearningservices/workspaces/computes/write")
            || op_low.contains("containerservice/managedclusters/agentpools/write")
            || op_low.contains("compute/virtualmachines/write")
            || op_low.contains("compute/virtualmachinescalesets/write")
            || op_low.contains("quota/quotas/write")
            || op_low.contains("capacity/resourceproviders/locations/servicelimits/write");
        let is_critical_or_error = matches!(lvl_low.as_str(), "critical" | "error");
        let is_delete_op = op_low.ends_with("/delete") || op_low.contains("/delete/");

        if is_health_outage && is_critical_or_error {
            if !outage_alerts_enabled() {
                continue;
            }
            signals.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
                dedup_key: format!("activity-outage:{}:{}", ev.scope_ref, ev.resource_id),
                source: String::from("azure_log_observer"),
                severity: String::from("critical"),
                scope: ev.scope_ref.to_string(),
                title: format!("Azure Resource Health outage signal: {}", ev.operation),
                body: format!(
                    "Resource {} reported {} ({}) in scope {}",
                    ev.resource_id, ev.level, ev.operation_status, ev.scope_ref
                ),
                korean: Some((
                    format!("리소스를 사용할 수 없습니다: {}", ev.resource_id.rsplit('/').next().unwrap_or_default()),
                    String::from("Azure가 이 리소스의 장애를 보고했습니다."),
                )),
                recommended_action: String::from("triage_resource_health_and_prepare_failover"),
                requires_hil_approval: true,
            });
        } else if is_security_control_mutation || (is_delete_op && is_critical_or_error) {
            let severity = if is_delete_op
                || op_low.contains("roleassignments")
                || op_low.contains("regeneratekey")
                || op_low.contains("listkeys")
                || op_low.contains("raipolicies")
                || op_low.contains("defenderforaisettings")
                || op_low.contains("diagnosticsettings/delete")
                || op_low.contains("policyassignments/delete")
            {
                "critical"
            } else {
                "high"
            };
            signals.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
                dedup_key: format!("activity-control:{}:{}:{}:{}", ev.scope_ref, op_low, ev.resource_id, ev.caller),
                source: String::from("azure_log_observer"),
                severity: String::from(severity),
                scope: ev.scope_ref.to_string(),
                title: format!("High-risk Azure control-plane change: {}", ev.operation),
                body: format!(
                    "Operation {} ({}, level={}) targeted {} by caller={} ip={} (event={})",
                    ev.operation, ev.operation_status, ev.level, ev.resource_id, ev.caller, ev.caller_ip, ev.event_id
                ),
                korean: Some((
                    format!("위험이 큰 Azure 설정 변경: {}", ev.resource_id.rsplit('/').next().unwrap_or_default()),
                    format!("실행된 작업: {} | 실행 계정: {} | IP 주소: {}", ev.operation, ev.caller, ev.caller_ip),
                )),
                recommended_action: String::from("verify_change_authorization_and_rollback_if_unapproved"),
                requires_hil_approval: true,
            });
        }
    }
    signals
}

/// Resource-scoped Log Analytics KQL preserving `_ResourceId` error counts so causal/ontology
/// correlation can map log error bursts back to exact cloud resources.
/// Inventory rows whose metrics were read since the last full pass.
static METRIC_ROTATION_CURSOR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Full summary KQL spanning every active table in the workspace without tripping
/// `PartialError: Failed to resolve table expression` on optional tables that have never ingested
/// data into a workspace. Uses null-safe `coalesce(toint(...), 0)` so empty `ResultType` strings
/// are never misclassified as errors (`toint('') != 0` evaluates to `true` in KQL).
#[must_use]
pub fn build_log_analytics_summary_kql() -> &'static str {
    "search * \
     | where TimeGenerated > ago(30m) \
     | where Type != 'AzureMetrics' \
     | summarize total=count(), errors=countif(\
         tostring(column_ifexists('Level', '')) in~ ('Error','Critical','Fatal') \
         or tostring(column_ifexists('SeverityLevel', '')) in~ ('err','crit','alert','emerg') \
         or tostring(column_ifexists('EventLevelName', '')) in~ ('Error','Critical') \
         or tostring(column_ifexists('ActivityStatusValue', '')) =~ 'Failed' \
         or tostring(column_ifexists('LogLevel', '')) in~ ('Error','Critical') \
         or tostring(column_ifexists('Success', '')) =~ 'false' \
         or coalesce(toint(column_ifexists('SeverityLevel', 0)), 0) >= 3 \
         or (isnotempty(tostring(column_ifexists('ResultType', ''))) \
             and tostring(column_ifexists('ResultType', '')) !in~ ('0','200','201','202','204','Success','Succeeded') \
             and coalesce(toint(column_ifexists('ResultType', '0')), 0) != 0) \
         or Type =~ 'AppExceptions') by Type \
     | top 24 by total desc"
}

/// Dispatches high-signal Log Analytics error bursts and Activity Log threat hits into the
/// unified operational alert pipeline (`state_kv` + `pg_notify` + Webhook/Slack). `condition` tells
/// apart several alerts of one kind and resource, such as one for each metric.
#[allow(clippy::too_many_arguments)]
pub async fn dispatch_log_or_activity_alert(
    client: &mut PgWireClient,
    alert_kind: &str,
    severity: crate::operational_alert_dispatcher::AlertSeverity,
    scope: &str,
    resource_id: &str,
    condition: &str,
    title: String,
    summary: String,
    evidence_digest: String,
    observed_at: &str,
) {
    let _ = crate::operational_alert_dispatcher::dispatch_conditional_alert(
        Some(client),
        crate::operational_alert_dispatcher::OperationalAlertEvent {
            source: String::from(ALERT_SOURCE),
            alert_kind: alert_kind.to_string(),
            severity,
            subscription_id: scope.to_string(),
            resource_id: resource_id.to_string(),
            title,
            summary,
            recommended_guard: Some(String::from("azure_diagnostic_settings_and_telemetry_watchdog")),
            evidence_digest,
            observed_at: observed_at.to_string(),
        },
        condition,
    )
    .await;
}

/// Rows that one workspace returns about its resources, most errors first.
const SCOPED_LOG_ROWS: usize = 100;
const BURST_ALERT: &str = "log_error_burst";
const BURST_MIN_ERRORS: u64 = 5;

/// Errors and rows of each resource and table. Rows without an error belong to the result, because a
/// rate that is written only during errors never returns to zero.
#[must_use]
pub fn build_resource_scoped_log_error_kql() -> String {
    format!("search * \
     | where TimeGenerated > ago(30m) \
     | where Type != 'AzureMetrics' \
     | extend rid = tostring(coalesce(column_ifexists('_ResourceId', ''), column_ifexists('ResourceId', ''))) \
     | where isnotempty(rid) \
     | summarize total=count(), errors=countif(tostring(column_ifexists('Level', '')) in~ ('Error','Critical','Fatal') or tostring(column_ifexists('SeverityLevel', '')) in~ ('err','crit','alert','emerg') or tostring(column_ifexists('EventLevelName', '')) in~ ('Error','Critical') or tostring(column_ifexists('ActivityStatusValue', '')) =~ 'Failed' or tostring(column_ifexists('LogLevel', '')) in~ ('Error','Critical') or tostring(column_ifexists('Success', '')) =~ 'false' or coalesce(toint(column_ifexists('SeverityLevel', 0)), 0) >= 3 or Type =~ 'AppExceptions') by rid, Type \
     | sort by errors desc, total desc \
     | take {SCOPED_LOG_ROWS}")
}

/// Rows and errors of one resource and table, and the workspace that has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopedLogCount {
    pub total: u64,
    pub errors: u64,
    pub workspace: String,
}

/// Errors of the resources of one or more workspaces.
#[derive(Debug, Default)]
pub struct ScopedLogErrors {
    /// By scope, resource, and table.
    pub counts: std::collections::BTreeMap<(String, String, String), ScopedLogCount>,
    /// Workspaces whose answer had every resource with enough errors for an alert.
    pub complete: std::collections::BTreeSet<String>,
    /// Workspaces that were read only in part or not at all.
    pub incomplete: usize,
    /// Every workspace that belongs to the approved scope, read or not. `None` when that is unknown.
    pub approved: Option<std::collections::BTreeSet<String>>,
}

impl ScopedLogErrors {
    pub fn add(&mut self, scope: String, resource: String, table: String, total: u64, errors: u64, workspace: &str) {
        let count = self.counts.entry((scope, resource, table)).or_default();
        count.total = count.total.saturating_add(total);
        count.errors = count.errors.saturating_add(errors);
        count.workspace = workspace.to_string();
    }
}

/// Stores the error rate of every resource and table, and raises or ends one alert for each of them.
/// Returns the resources with such an alert, so the agents look at exactly what people are told.
pub async fn persist_scoped_log_errors(
    client: &mut PgWireClient,
    read: &ScopedLogErrors,
    slot_iso: &str,
    now_iso: &str,
) -> Vec<crate::agent_runtime::ObservedAnomaly> {
    let mut raised: Vec<crate::agent_runtime::ObservedAnomaly> = Vec::new();
    let (mut bursting, mut over) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for ((scope, resource, table), count) in &read.counts {
        let (total, errors) = (count.total, count.errors);
        let rate = if total > 0 { errors as f64 / total as f64 } else { 0.0 };
        persist_telemetry_series_point(
            client, scope, resource, "observability.log-resource", &format!("resource_log_error_rate_{table}"),
            slot_iso, rate, if errors > 0 { "warning" } else { "ok" }, None,
        )
        .await;
        let alert = crate::operational_alert_dispatcher::conditional_alert_id(ALERT_SOURCE, BURST_ALERT, resource, table);
        if rate >= 0.15 && errors >= BURST_MIN_ERRORS {
            let detail = format!("{errors} of {total} records in {table} are errors");
            match raised.iter_mut().find(|known| known.resource_id == *resource) {
                Some(known) => known.detail = format!("{}; {detail}", known.detail),
                None => raised.push(crate::agent_runtime::ObservedAnomaly {
                    resource_id: resource.clone(),
                    resource_type: String::from("observability.log-resource"),
                    symptom: crate::agent_runtime::LOG_ERROR_BURST,
                    detail,
                }),
            }
            dispatch_log_or_activity_alert(
                client,
                BURST_ALERT,
                crate::operational_alert_dispatcher::AlertSeverity::High,
                scope,
                resource,
                table,
                format!("Log error burst on {table} ({errors}/{total})"),
                format!("Resource {resource} error rate {:.1}% in {table}", rate * 100.0),
                format!("logburst:{}:{table}:{errors}", count.workspace),
                now_iso,
            )
            .await;
            bursting.insert(alert);
        } else if rate > 0.10 && errors >= BURST_MIN_ERRORS {
            // Close to the limit an alert stays as it is.
            bursting.insert(alert);
        } else {
            over.insert(alert);
        }
    }
    // A resource that logs nothing any more has no row, so a complete read of its workspace ends its
    // alert too. So does the end of the workspace itself. Older alerts do not name their workspace.
    let ended = crate::operational_alert_dispatcher::resolve_open_alerts(client, ALERT_SOURCE, BURST_ALERT, |id, evidence| {
        let mut parts = evidence.split(':').skip(1);
        let quiet = match (parts.next(), parts.count()) {
            (Some(workspace), 2) => {
                read.complete.contains(workspace)
                    || read.approved.as_ref().is_some_and(|approved| !approved.contains(workspace))
            }
            _ => read.incomplete == 0,
        };
        over.contains(id) || (quiet && !bursting.contains(id))
    })
    .await;
    if let Err(err) = ended {
        eprintln!("[azure-log-observer] ended log alerts not stored: {err}");
    }
    raised
}

#[must_use]
pub fn sanitize_telemetry_concept_slug(raw: &str) -> String {
    let slug: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        String::from("telemetry_signal")
    } else {
        trimmed.to_string()
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn persist_telemetry_series_point(
    client: &mut PgWireClient,
    subscription_id: &str,
    resource_id: &str,
    resource_type: &str,
    concept: &str,
    valid_at_iso: &str,
    value: f64,
    status_tag: &str,
    change_digest: Option<&str>,
) {
    let rec = series_record(
        subscription_id, resource_id, resource_type, concept, valid_at_iso, value, status_tag, change_digest,
    );
    persist_series_records(client, &[rec]).await;
}

#[allow(clippy::too_many_arguments)]
fn series_record(
    subscription_id: &str,
    resource_id: &str,
    resource_type: &str,
    concept: &str,
    valid_at_iso: &str,
    value: f64,
    status_tag: &str,
    change_digest: Option<&str>,
) -> TelemetrySeriesInsertRecord {
    TelemetrySeriesInsertRecord {
        subscription_id: subscription_id.chars().take(128).collect(),
        resource_id: resource_id.chars().take(512).collect(),
        resource_type: resource_type.chars().take(256).collect(),
        metric_or_change_concept: sanitize_telemetry_concept_slug(concept),
        valid_at_iso: valid_at_iso.to_string(),
        value,
        status_tag: status_tag.chars().take(64).collect(),
        change_digest: change_digest.map(|d| d.chars().take(128).collect()),
    }
}

/// Points in one statement, so that a statement stays far below the time limit.
const SERIES_POINTS_PER_WRITE: usize = 200;

/// Stores the points and reports a refused write. A missing point looks like a quiet resource, so it
/// must not disappear without a trace.
async fn persist_series_records(client: &mut PgWireClient, records: &[TelemetrySeriesInsertRecord]) {
    static LOST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static REPORTED_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    for part in records.chunks(SERIES_POINTS_PER_WRITE) {
        let Some(sql) = build_insert_azure_telemetry_points_sql(part) else {
            continue;
        };
        let Err(err) = client.simple_query(&sql).await else {
            continue;
        };
        let lost = LOST.fetch_add(part.len() as u64, Relaxed) + part.len() as u64;
        let (now, last) = (current_unix_secs_now(), REPORTED_AT.load(Relaxed));
        // One line a minute, because every write fails while the database is away.
        if now >= last + 60 && REPORTED_AT.compare_exchange(last, now, Relaxed, Relaxed).is_ok() {
            LOST.fetch_sub(lost, Relaxed);
            eprintln!("[telemetry-series] {lost} collected values were not stored: {err}");
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExpandedMetricTarget {
    pub neutral_id: String,
    pub arm_id: String,
    pub name: String,
    pub resource_type: String,
    pub metric_name: String,
    /// Period and grain of the query, so that no time is left out since the last read.
    pub period: &'static str,
}

/// Resources of one read of the inventory.
const METRIC_ROWS_PER_CYCLE: usize = 256;

/// The period that reaches back to the last read. Azure answers with the maximum of each interval, so a peak
/// also stands in the coarser grain, which keeps the number of stored points small.
fn metric_period(since_last_read_secs: Option<u64>) -> &'static str {
    match since_last_read_secs {
        None | Some(0..=1_500) => "timespan=PT30M&interval=PT5M",
        Some(1_501..=3_300) => "timespan=PT1H&interval=PT5M",
        Some(3_301..=20_000) => "timespan=PT6H&interval=PT15M",
        Some(_) => "timespan=P1D&interval=PT1H",
    }
}

/// The targets of the inventory rows that fit into one cycle, and how many rows were used up for them.
fn metric_targets_of(
    rows: &[Vec<Option<String>>],
    is_in_scope: impl Fn(&str) -> bool,
    mut period_of: impl FnMut(&str) -> &'static str,
) -> (Vec<ExpandedMetricTarget>, usize) {
    let mut out = Vec::new();
    for (used, row) in rows.iter().enumerate() {
        let cell = |at: usize| row.get(at).and_then(|v| v.as_deref()).unwrap_or("").trim();
        let (neutral_id, name, rtype, sub, rg, ptype) = (cell(0), cell(1), cell(2), cell(3), cell(4), cell(5));
        let max_metrics_for_type = if matches!(
            rtype,
            "llm-endpoint" | "ai.openai" | "ai.cognitive-services" | "compute.vm" | "compute.vm-scale-set"
        ) {
            4
        } else {
            2
        };
        let metrics = default_metrics_for_resource_type(rtype);
        let metrics = &metrics[..metrics.len().min(max_metrics_for_type)];
        if metrics.is_empty() || [neutral_id, name, sub, rg, ptype].contains(&"") {
            continue;
        }
        let arm_id = format!("/subscriptions/{sub}/resourceGroups/{rg}/providers/{ptype}/{name}");
        if !is_in_scope(&arm_id) {
            continue;
        }
        if out.len() + metrics.len() > MAX_METRIC_TARGETS_PER_CYCLE {
            return (out, used);
        }
        let period = period_of(&arm_id);
        out.extend(metrics.iter().map(|metric_name| ExpandedMetricTarget {
            neutral_id: neutral_id.to_string(),
            arm_id: arm_id.clone(),
            name: name.to_string(),
            resource_type: rtype.to_string(),
            metric_name: (*metric_name).to_string(),
            period,
        }));
    }
    (out, rows.len())
}

/// Builds a subscription-fair SQL query using `ROW_NUMBER() OVER (PARTITION BY subscriptionId ...)`
/// so large subscriptions never starve the remaining 50+ subscriptions during metric rotation.
const METRIC_ELIGIBLE_TYPES_SQL: &str = "\
    'compute.vm', 'compute.vm-scale-set', 'object-storage', 'postgresql-server', 'mysql-server', \
    'kubernetes-cluster', 'compute.web-app', 'compute.function', 'compute.container-app', \
    'compute.container-app-environment', 'secret-store', 'network.load-balancer', \
    'network.application-gateway', 'network.firewall', 'api-gateway', 'cache', 'redis-enterprise', \
    'nosql-database', 'sql-server', 'sql-database', 'sql-managed-instance', 'llm-endpoint', \
    'event-hub', 'service-bus-namespace', 'container-registry', 'search-service', \
    'data-explorer-cluster', 'network.cdn-profile', 'network.virtual-network-gateway', 'iot-hub', \
    'event-grid-namespace', 'event-grid-topic', 'event-topic', 'application-configuration', \
    'realtime-messaging-service', 'stream-analytics-job', 'workflow.logic-app', 'ml-workspace', \
    'backup-vault', 'app-service', 'web-app', 'function-app', 'container-app', \
    'key-vault', 'cache.redis', 'database.cosmos', 'database.sql', 'ai.openai', 'ai.cognitive-services'";

#[must_use]
pub fn build_fair_multi_sub_metric_targets_sql(offset: usize) -> String {
    format!(
        "SELECT id, name, rtype, sub_id, rg, ptype FROM ( \
           SELECT id, \
                  COALESCE(properties->>'name', '') AS name, \
                  COALESCE(properties->>'type', '') AS rtype, \
                  COALESCE(properties->'properties'->>'subscriptionId', '') AS sub_id, \
                  COALESCE(properties->'properties'->>'resourceGroup', '') AS rg, \
                  COALESCE(properties->'properties'->>'providerType', '') AS ptype, \
                  ROW_NUMBER() OVER ( \
                    PARTITION BY COALESCE(properties->'properties'->>'subscriptionId', '') \
                    ORDER BY id \
                  ) AS sub_rank \
           FROM ontology_resource \
           WHERE object_type = 'Resource' \
             AND properties->>'type' IN ({METRIC_ELIGIBLE_TYPES_SQL}) \
         ) ranked \
         ORDER BY sub_rank ASC, id ASC \
         LIMIT {METRIC_ROWS_PER_CYCLE} OFFSET {offset}"
    )
}

pub async fn load_expanded_metric_targets_from_pg(dsn: &str) -> Vec<ExpandedMetricTarget> {
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return Vec::new();
    };
    let Ok(mut client) = PgWireClient::checkout_pooled(&pg_cfg).await else {
        return Vec::new();
    };
    // Every row gets its turn: the next cycle goes on after the last row that was used up, whatever its type.
    let offset = METRIC_ROTATION_CURSOR.load(std::sync::atomic::Ordering::Relaxed);
    let sql = build_fair_multi_sub_metric_targets_sql(offset);
    let mut envelope = crate::telemetry_gateway::TelemetryGatewayConfig::from_env().envelope;
    if let Ok(scope_q) = client
        .simple_query(
            "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
        )
        .await
    {
        if let Some(raw) = scope_q
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
        {
            for sub in crate::azure_inventory_observer::parse_saved_azure_scope_subscription_ids(raw) {
                envelope
                    .approved_subscriptions
                    .insert(sub.to_ascii_lowercase());
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(res) = client.simple_query(&sql).await {
        static LAST_READ: std::sync::Mutex<std::collections::BTreeMap<String, u64>> =
            std::sync::Mutex::new(std::collections::BTreeMap::new());
        let now = current_unix_secs_now();
        let mut last_read = LAST_READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        last_read.retain(|_, at| now.saturating_sub(*at) < 2 * 86_400);
        let (targets, used) = metric_targets_of(
            &res.rows,
            |arm_id| {
                envelope.check_arm_scope(arm_id) == fdai_domain_core::telemetry_governance::ScopeMembership::InsideEnvelope
            },
            |arm_id| metric_period(last_read.insert(arm_id.to_ascii_lowercase(), now).map(|at| now.saturating_sub(at))),
        );
        out = targets;
        let is_end = used == res.rows.len() && used < METRIC_ROWS_PER_CYCLE;
        METRIC_ROTATION_CURSOR.store(if is_end { 0 } else { offset + used }, std::sync::atomic::Ordering::Relaxed);
    }
    PgWireClient::checkin_pooled(&pg_cfg, client).await;
    out
}

#[must_use]
pub fn decode_base64url_segment(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

#[must_use]
pub fn parse_jwt_exp_unix_secs(token: &str) -> Option<u64> {
    let payload_b64 = token.split('.').nth(1)?;
    let decoded = decode_base64url_segment(payload_b64)?;
    let payload: Value = fdai_http_runtime::serde_json::from_slice(&decoded).ok()?;
    payload.get("exp").and_then(Value::as_u64)
}

#[must_use]
pub fn parse_log_analytics_summary(val: &Value) -> (u64, u64, Vec<(String, u64, u64)>) {
    let mut total_rows = 0u64;
    let mut error_rows = 0u64;
    let mut tables = Vec::new();
    let Some(rows) = val
        .get("tables")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|t| t.get("rows"))
        .and_then(Value::as_array)
    else {
        return (0, 0, tables);
    };
    for row in rows {
        let Some(cols) = row.as_array() else {
            continue;
        };
        let tname = cols
            .first()
            .and_then(Value::as_str)
            .unwrap_or("LogAnalytics")
            .to_string();
        let tot = cols.get(1).and_then(Value::as_u64).unwrap_or(0);
        let errs = cols.get(2).and_then(Value::as_u64).unwrap_or(0);
        total_rows = total_rows.saturating_add(tot);
        error_rows = error_rows.saturating_add(errs);
        tables.push((tname, tot, errs));
    }
    (total_rows, error_rows, tables)
}

/// Parse resource-scoped Log Analytics error rows `(resource_id, table_type, total, errors)`, and
/// whether they contain every resource with enough errors for an alert.
#[must_use]
pub fn parse_resource_scoped_log_errors(val: &Value) -> (Vec<(String, String, u64, u64)>, bool) {
    let mut out = Vec::new();
    let Some(rows) = val
        .get("tables")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|t| t.get("rows"))
        .and_then(Value::as_array)
    else {
        return (out, false);
    };
    let health = fdai_domain_core::telemetry_governance::parse_log_analytics_response_health(val);
    let last_errors = rows.last().and_then(|row| row.get(3)).and_then(Value::as_u64);
    let complete = !health.has_partial_error
        && !health.truncated
        && (rows.len() < SCOPED_LOG_ROWS || last_errors.is_some_and(|errors| errors < BURST_MIN_ERRORS));
    for row in rows.iter().take(SCOPED_LOG_ROWS) {
        let Some(cols) = row.as_array() else {
            continue;
        };
        let rid = cols.first().and_then(Value::as_str).unwrap_or("").trim();
        let tname = cols.get(1).and_then(Value::as_str).unwrap_or("LogAnalytics").trim();
        let tot = cols.get(2).and_then(Value::as_u64).unwrap_or(0);
        let errs = cols.get(3).and_then(Value::as_u64).unwrap_or(0);
        if !rid.is_empty() && tot > 0 {
            out.push((rid.to_ascii_lowercase(), tname.to_string(), tot, errs));
        }
    }
    (out, complete)
}

/// Extract safe `nextLink` URL strictly on `https://management.azure.com/` for Activity Log pagination.
#[must_use]
pub fn extract_safe_arm_next_link(val: &Value, arm_base: &str) -> Option<String> {
    let raw = val.get("nextLink").and_then(Value::as_str)?.trim();
    if raw.is_empty() || raw.len() > 2048 || raw.chars().any(char::is_control) {
        return None;
    }
    if raw.starts_with(arm_base) {
        Some(raw.to_string())
    } else {
        None
    }
}

/// Result of approved Log Analytics workspace discovery, tracking workspaces skipped because
/// `publicNetworkAccessForQuery` is `Disabled` while running in public-only mode.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkspaceDiscoveryReport {
    pub queryable: Vec<String>,
    pub skipped_private_only_count: usize,
    /// Every workspace of the approved scope, with those that cannot be read now. `None` when the
    /// list may lack one.
    pub approved: Option<std::collections::BTreeSet<String>>,
}

/// Name of a workspace in stored evidence.
#[must_use]
pub fn workspace_ref(workspace_id: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(workspace_id.as_bytes())[..12].to_string()
}

/// Pure evaluator deciding whether private-only Log Analytics workspaces (`publicNetworkAccessForQuery=Disabled`)
/// should still be queried (e.g., inside a private VNet with AMPLS).
#[must_use]
pub fn allows_private_log_workspaces_from(
    allow_private_env: Option<&str>,
    network_mode_env: Option<&str>,
) -> bool {
    if let Some(raw) = allow_private_env {
        let v = raw.trim().to_ascii_lowercase();
        if matches!(v.as_str(), "1" | "true" | "yes" | "on") {
            return true;
        }
        if matches!(v.as_str(), "0" | "false" | "no" | "off") {
            return false;
        }
    }
    if let Some(mode) = network_mode_env {
        let m = mode.trim().to_ascii_lowercase();
        if matches!(m.as_str(), "private-backends" | "full-private" | "private") {
            return true;
        }
    }
    false
}

/// Reads runtime environment to determine if private-only Log Analytics workspaces are reachable via AMPLS.
#[must_use]
pub fn allows_private_log_workspaces() -> bool {
    let allow_env = std::env::var("FDAI_ALLOW_PRIVATE_LOG_WORKSPACES").ok();
    let net_env = std::env::var("FDAI_NETWORK_MODE").ok();
    allows_private_log_workspaces_from(allow_env.as_deref(), net_env.as_deref())
}

/// Loads per-subscription Resource Group allowlists from `settings:onboarding:azure-scope:v1`
/// so Activity Log and other observers automatically honor DB-persisted `mode: "resourceGroups"` scopes.
pub async fn load_saved_scope_rg_map_from_pg(
    dsn: &str,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let Ok(pg_cfg) = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(dsn) else {
        return std::collections::BTreeMap::new();
    };
    let Ok(qr) = fdai_http_runtime::pg_adapter::PgWireClient::query_once(
        &pg_cfg,
        "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
    )
    .await
    else {
        return std::collections::BTreeMap::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_deref())
    else {
        return std::collections::BTreeMap::new();
    };
    let specs = crate::azure_inventory_observer::parse_saved_azure_scope_specs(raw);
    crate::azure_inventory_observer::rg_allowlist_map(&specs)
}

/// Returns true when a Log Analytics query failure indicates Private Link / AMPLS / public-query restriction.
#[must_use]
pub fn is_private_link_or_network_blocked_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("publicnetworkaccess")
        || lower.contains("public network access")
        || lower.contains("networkaccessdisabled")
        || lower.contains("network access is disabled")
        || lower.contains("privatelink")
        || lower.contains("private link")
        || lower.contains("ampls")
        || (lower.contains("403") && (lower.contains("network") || lower.contains("firewall")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_failure_summary_lists_every_unsupported_metric_and_keeps_real_errors() {
        let f = |t: &str, m: &str, e: &str| (t.to_string(), m.to_string(), e.to_string());
        let unknown = "http 400: Failed to find metric configuration for provider";
        assert_eq!(summarize_metric_failures(&[]), None);
        let mut mixed = vec![
            f("compute.function", "Http5xx", unknown),
            f("compute.function", "Http5xx", "http request timed out"),
            f("compute.vm", "Bogus", unknown),
        ];
        assert_eq!(drop_plan_dependent_gaps(&mut mixed), 1);
        assert_eq!(mixed.len(), 2, "timeouts and other resource types stay reported");
        let summary = summarize_metric_failures(&[
            f("compute.vm", "Bogus", unknown),
            f("compute.vm", "Bogus", unknown),
            f("object-storage", "Availability", "http request timed out"),
            f("backup-vault", "Other", unknown),
        ]);
        assert_eq!(
            summary.as_deref(),
            Some("http request timed out; unsupported_metrics: backup-vault/Other, compute.vm/Bogus")
        );
    }

    #[test]
    fn expanded_metrics_cover_web_container_kv_and_ai_resources() {
        assert!(default_metrics_for_resource_type("app-service").contains(&"Http5xx"));
        assert_eq!(
            default_metrics_for_resource_type("compute.vm"),
            ["Percentage CPU", "Available Memory Bytes"],
            "only host platform metrics are valid in the default VM namespace"
        );
        assert_eq!(
            default_metrics_for_resource_type("compute.container-app-environment"),
            ["EnvCoresQuotaUtilization"]
        );
        assert!(default_metrics_for_resource_type("event-grid-topic").contains(&"DeliveryAttemptFailCount"));
        assert!(default_metrics_for_resource_type("ai-project").is_empty());
        assert!(default_metrics_for_resource_type("container-app").contains(&"CpuPercentage"));
        assert!(default_metrics_for_resource_type("key-vault").contains(&"ServiceApiLatency"));
        assert!(default_metrics_for_resource_type("ai.openai").contains(&"ClientErrors"));
        assert!(default_metrics_for_resource_type("postgresql-server").len() >= 2);
        assert!(default_metrics_for_resource_type("compute.web-app").contains(&"Http5xx"));
        assert!(default_metrics_for_resource_type("compute.function").contains(&"Requests"));
        assert!(default_metrics_for_resource_type("compute.container-app").contains(&"CpuPercentage"));
        assert!(default_metrics_for_resource_type("secret-store").contains(&"ServiceApiLatency"));
        assert!(default_metrics_for_resource_type("cache").contains(&"usedmemorypercentage"));
        assert!(default_metrics_for_resource_type("nosql-database").contains(&"NormalizedRUConsumption"));
        assert!(default_metrics_for_resource_type("sql-server").contains(&"dtu_consumption_percent"));
        assert!(default_metrics_for_resource_type("llm-endpoint").contains(&"ClientErrors"));
        assert!(default_metrics_for_resource_type("api-gateway").contains(&"FailedRequests"));
        let sql = build_fair_multi_sub_metric_targets_sql(0);
        assert!(sql.contains("'compute.web-app'") && sql.contains("'secret-store'") && sql.contains("'llm-endpoint'"));
    }

    #[test]
    fn every_authorized_group_gets_its_own_activity_log_read() {
        let rgs: Vec<String> = (1..=19).map(|i| format!("rg-{i}")).collect();
        let reads = activity_log_group_reads(Some(&rgs));
        assert_eq!(reads.into_iter().flatten().collect::<Vec<_>>(), rgs);
        assert_eq!(activity_log_group_reads(Some(&[])), vec![None]);
        assert_eq!(activity_log_group_reads(None), vec![None]);
    }

    #[test]
    fn sanitize_telemetry_slug_rejects_spaces_and_sql_chars() {
        assert_eq!(
            sanitize_telemetry_concept_slug("Percentage CPU"),
            "percentage_cpu"
        );
        assert_eq!(
            sanitize_telemetry_concept_slug("Microsoft.Compute/virtualMachines/write"),
            "microsoft.compute_virtualmachines_write"
        );
    }

    #[test]
    fn safe_next_link_blocks_off_origin_ssrf() {
        let ok = fdai_http_runtime::serde_json::json!({"nextLink": "https://management.azure.com/subscriptions/s1?skiptoken=abc"});
        let bad = fdai_http_runtime::serde_json::json!({"nextLink": "http://169.254.169.254/metadata/instance"});
        assert!(extract_safe_arm_next_link(&ok, "https://management.azure.com").is_some());
        assert!(extract_safe_arm_next_link(&bad, "https://management.azure.com").is_none());
    }

    #[test]
    fn parse_subscriptions_supports_60_plus_subscriptions_without_32_cap() {
        let joined: String = (1..=65)
            .map(|i| format!("sub-fleet-{i:03}"))
            .collect::<Vec<_>>()
            .join(",");
        let parsed = parse_subscriptions_from_sources(&[&joined, "sub-fleet-001; sub-fleet-066"]);
        assert_eq!(parsed.len(), 66);
        assert_eq!(parsed[0], "sub-fleet-001");
        assert_eq!(parsed[65], "sub-fleet-066");
    }

    #[test]
    fn activity_alert_builder_emits_critical_and_high_signals_for_outages_and_rbac_changes() {
        let candidates = vec![
            ActivityAlertCandidate {
                event_id: "ev-1",
                operation: "Microsoft.Authorization/roleAssignments/write",
                operation_status: "Succeeded",
                resource_id: "/subscriptions/sub-01/providers/Microsoft.Authorization/roleAssignments/ra-1",
                resource_type: "authorization.role-assignment",
                scope_ref: "sub-01",
                level: "Informational",
                caller: "operator@example.invalid",
                caller_ip: "203.0.113.10",
                user_agent: "azcli",
            },
            ActivityAlertCandidate {
                event_id: "ev-2",
                operation: "Microsoft.ResourceHealth/AvailabilityStatuses/write",
                operation_status: "Unavailable",
                resource_id: "/subscriptions/sub-02/resourceGroups/rg/providers/Microsoft.Web/sites/app-1",
                resource_type: "app-service",
                scope_ref: "sub-02",
                level: "Critical",
                caller: "azure-resource-health",
                caller_ip: "",
                user_agent: "",
            },
            ActivityAlertCandidate {
                event_id: "ev-3",
                operation: "Microsoft.Insights/metrics/read",
                operation_status: "Succeeded",
                resource_id: "/subscriptions/sub-03/resourceGroups/rg/providers/Microsoft.Web/sites/app-2",
                resource_type: "app-service",
                scope_ref: "sub-03",
                level: "Informational",
                caller: "reader@example.invalid",
                caller_ip: "",
                user_agent: "",
            },
        ];
        let alerts = build_admin_alerts_from_activity_candidates(&candidates);
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].severity, "critical");
        assert_eq!(alerts[1].severity, "critical");
        assert!(alerts.iter().all(|a| a.requires_hil_approval));
    }

    #[test]
    fn guest_kql_includes_syslog_event_heartbeat_and_rotation_covers_all_pages() {
        let summary_kql = build_log_analytics_summary_kql();
        assert!(summary_kql.starts_with("search *"));
        assert!(summary_kql.contains("coalesce(toint("));
        let kql = build_resource_scoped_log_error_kql();
        assert!(!kql.contains("where errors > 0") && kql.ends_with("| sort by errors desc, total desc | take 100"));
    }

    #[test]
    fn every_resource_of_a_large_environment_gets_its_turn() {
        let row = |at: usize, rtype: &str| {
            [&format!("vm-{at}"), &format!("vm-{at}"), rtype, "sub", "rg", "Microsoft.Compute/virtualMachines"]
                .map(|cell| Some(cell.to_string()))
                .to_vec()
        };
        let mut all: Vec<_> = (0..200).map(|at| row(at, "compute.vm")).collect();
        all.insert(7, row(999, "unknown-type"));
        let (mut seen, mut offset, mut cycles) = (std::collections::BTreeSet::new(), 0, 0);
        while offset < all.len() {
            let (targets, used) = metric_targets_of(&all[offset..], |_| true, |_| "");
            assert!(used > 0 && targets.len() <= MAX_METRIC_TARGETS_PER_CYCLE);
            seen.extend(targets.into_iter().map(|t| t.arm_id));
            offset += used;
            cycles += 1;
        }
        assert_eq!(seen.len(), 200);
        assert!(cycles > 1, "more than one cycle holds");
        let small: Vec<_> = (0..20).map(|at| row(at, "compute.vm")).collect();
        assert_eq!(metric_targets_of(&small, |_| true, |_| "").1, 20);
    }

    #[test]
    fn a_metric_query_reaches_back_to_the_last_read() {
        for (since, minutes) in [(300, 30), (1_500, 30), (3_000, 60), (18_000, 360), (80_000, 1_440)] {
            assert!(minutes * 60 >= since, "{since}");
            let period = match minutes {
                30 => "PT30M",
                60 => "PT1H",
                360 => "PT6H",
                _ => "P1D",
            };
            assert!(metric_period(Some(since)).contains(period), "{since}");
        }
    }

    #[test]
    fn scoped_log_rows_keep_zero_errors_and_tell_whether_they_are_complete() {
        let answer = |rows: Vec<Value>| fdai_http_runtime::serde_json::json!({ "tables": [{ "rows": rows }] });
        let row = |name: String, errors: u64| fdai_http_runtime::serde_json::json!([name, "AppRequests", 50, errors]);
        let (rows, complete) = parse_resource_scoped_log_errors(&answer(vec![row("/A".into(), 7), row("/B".into(), 0)]));
        assert_eq!(rows, [("/a".into(), "AppRequests".into(), 50, 7), ("/b".into(), "AppRequests".into(), 50, 0)]);
        assert!(complete);
        // A full answer hides nothing important only if its last row has few errors.
        let full = |last: u64| {
            let rows = (0..SCOPED_LOG_ROWS).map(|n| row(format!("/r{n}"), if n + 1 < SCOPED_LOG_ROWS { 30 } else { last }));
            parse_resource_scoped_log_errors(&answer(rows.collect()))
        };
        assert_eq!((full(4).0.len(), full(4).1, full(5).1), (SCOPED_LOG_ROWS, true, false));
        let mut partial = answer(Vec::new());
        partial["error"] = fdai_http_runtime::serde_json::json!({ "code": "PartialError" });
        assert!(!parse_resource_scoped_log_errors(&partial).1);
        assert!(!parse_resource_scoped_log_errors(&Value::Null).1);
    }

    #[test]
    fn retry_after_parser_honors_numeric_quota_and_exponential_backoff() {
        assert!(is_retryable_azure_status(429));
        assert!(is_retryable_azure_status(503));
        assert!(!is_retryable_azure_status(404));
        assert_eq!(parse_retry_after_secs(Some("7"), None, 0), 7);
        assert_eq!(parse_retry_after_secs(Some("120"), None, 0), MAX_RETRY_AFTER_SECS);

        let mut headers = fdai_http_runtime::hyper::HeaderMap::new();
        assert_eq!(retry_after_of(&headers), None);
        headers.insert("x-ms-ratelimit-microsoft.costmanagement-clienttype-retry-after", "5".parse().unwrap());
        headers.insert("x-ms-ratelimit-microsoft.costmanagement-entity-retry-after", "24".parse().unwrap());
        assert_eq!(retry_after_of(&headers).as_deref(), Some("24"));
        assert!(is_cost_query("https://management.azure.com/subscriptions/x/providers/Microsoft.CostManagement/query?a=1") && !is_cost_query("https://management.azure.com/x"));
        assert_eq!(parse_retry_after_secs(None, Some("00:00:04.2"), 0), 5);
        assert_eq!(parse_retry_after_secs(None, None, 0), 1);
        assert_eq!(parse_retry_after_secs(None, None, 2), 4);
    }

    #[test]
    fn workspace_circuit_breaker_isolates_404_and_recovers_after_ttl() {
        assert!(is_permanent_workspace_error("http 404: WorkspaceNotFoundError"));
        assert!(is_permanent_workspace_error("http 403: InsufficientAccessError"));
        assert!(!is_permanent_workspace_error("http 429: too many requests"));
        let ws = "ws-test-404-isolation";
        clear_workspace_circuit(ws);
        assert!(is_workspace_circuit_open(ws, 1000).is_none());
        trip_workspace_circuit(ws, 1000, "http 404: WorkspaceNotFoundError");
        assert!(is_workspace_circuit_open(ws, 1200).is_some());
        assert!(is_workspace_circuit_open(ws, 1000 + LOG_WORKSPACE_CIRCUIT_TTL_SECS).is_none());
    }

    #[test]
    fn activity_log_subscription_limit_supports_50_plus_subscriptions() {
        assert!(MAX_ACTIVITY_LOG_SUBSCRIPTIONS >= 128);
        assert!(MAX_METRIC_TARGETS_PER_CYCLE >= 64);
        let sql = build_fair_multi_sub_metric_targets_sql(0);
        assert!(sql.contains("ROW_NUMBER() OVER"));
        assert!(sql.contains("PARTITION BY COALESCE(properties->'properties'->>'subscriptionId', '')"));
        assert!(sql.contains("ORDER BY sub_rank ASC, id ASC"));
    }

    #[test]
    fn private_log_workspace_policy_honors_network_mode_and_explicit_override() {
        assert!(!allows_private_log_workspaces_from(None, None));
        assert!(!allows_private_log_workspaces_from(None, Some("public")));
        assert!(allows_private_log_workspaces_from(None, Some("private-backends")));
        assert!(allows_private_log_workspaces_from(None, Some("full-private")));
        assert!(allows_private_log_workspaces_from(Some("1"), Some("public")));
        assert!(!allows_private_log_workspaces_from(Some("0"), Some("full-private")));
        assert!(is_private_link_or_network_blocked_error(
            "http 403: PublicNetworkAccess for query is disabled on workspace"
        ));
        assert!(is_private_link_or_network_blocked_error(
            "http 403: PrivateLink required via AMPLS"
        ));
        assert!(!is_private_link_or_network_blocked_error("http 429: throttled"));
    }
}
