//! SRP Submodule `azure_log_observer_telemetry`:
//! - Direct `azure_telemetry_series` ingestion for observed metrics, log error rates, and activity changes
//! - Expanded multi-resource, multi-SLO metric target catalog (VM, VMSS, AKS, PostgreSQL, Storage,
//!   App Service, Container Apps, Key Vault, Load Balancer, App Gateway, Redis, Cosmos DB, OpenAI)
//! - Multi-subscription & RG-batched Activity Log query builders (no >8 RG silent truncation)
//! - Resource-scoped Log Analytics error-burst KQL builder

#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_insert_azure_telemetry_point_sql, TelemetrySeriesInsertRecord,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::Value;

pub const MAX_METRIC_TARGETS_PER_CYCLE: usize = 24;
pub const MAX_METRIC_CONCURRENCY: usize = 8;
pub const MAX_ACTIVITY_LOG_PAGES: usize = 5;
pub const ACTIVITY_LOG_RG_BATCH_SIZE: usize = 8;

/// Expanded multi-SLO metric vector per canonical neutral resource type.
#[must_use]
pub fn default_metrics_for_resource_type(rt: &str) -> &'static [&'static str] {
    match rt {
        "compute.vm" | "compute.vm-scale-set" => &["Percentage CPU", "Available Memory Bytes"],
        "postgresql-server" => &["cpu_percent", "active_connections", "memory_percent"],
        "object-storage" => &["Availability", "Transactions", "SuccessE2ELatency"],
        "kubernetes-cluster" => &["node_cpu_usage_percentage", "node_memory_working_set_percentage"],
        "app-service" | "web-app" | "function-app" => &["Http5xx", "AverageResponseTime", "Requests"],
        "container-app" => &["Requests", "CpuPercentage", "MemoryPercentage"],
        "key-vault" => &["ServiceApiHit", "ServiceApiLatency", "Availability"],
        "network.load-balancer" => &["DipAvailability", "PacketCount"],
        "network.application-gateway" => &["FailedRequests", "TotalRequests", "BackendResponseStatus"],
        "cache.redis" => &["percentProcessorTime", "usedmemorypercentage", "errors"],
        "database.cosmos" => &["NormalizedRUConsumption", "TotalRequests"],
        "database.sql" => &["cpu_percent", "dtu_consumption_percent", "connection_failed"],
        "ai.openai" | "ai.cognitive-services" => &["TotalCalls", "ClientErrors", "Latency"],
        _ => &[],
    }
}

/// Primary single metric fallback for backward compatibility.
#[must_use]
pub fn primary_metric_for_resource_type(rt: &str) -> Option<&'static str> {
    default_metrics_for_resource_type(rt).first().copied()
}

/// Split authorized resource groups into OData-safe batches of <= 8 so >8 RGs are NEVER silently dropped.
#[must_use]
pub fn build_activity_log_rg_batches(rgs: Option<&[String]>) -> Vec<Option<Vec<String>>> {
    match rgs {
        None => vec![None],
        Some(list) if list.is_empty() => vec![None],
        Some(list) => list
            .chunks(ACTIVITY_LOG_RG_BATCH_SIZE)
            .map(|chunk| Some(chunk.to_vec()))
            .collect(),
    }
}

/// Parse all configured Azure subscription IDs from environment (deduplicated, bounded to 32).
#[must_use]
pub fn parse_all_configured_subscriptions() -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for key in [
        "FDAI_AZURE_SUBSCRIPTION_IDS",
        "FDAI_AZURE_SUBSCRIPTION_ID",
        "AZURE_SUBSCRIPTION_ID",
        "FDAI_AZURE_READER_SUBSCRIPTION_ID",
    ] {
        if let Ok(raw) = std::env::var(key) {
            for tok in raw.split([',', ';', ' ']).map(str::trim) {
                if !tok.is_empty()
                    && tok.len() <= 128
                    && tok
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    && seen.insert(tok.to_ascii_lowercase())
                {
                    out.push(tok.to_string());
                    if out.len() >= 32 {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Resource-scoped Log Analytics KQL preserving `_ResourceId` error counts so causal/ontology
/// correlation can map log error bursts back to exact cloud resources.
#[must_use]
pub fn build_resource_scoped_log_error_kql() -> &'static str {
    "union isfuzzy=true AzureDiagnostics, AzureActivity, ContainerLogV2, KubeEvents, AppExceptions, AppRequests, AppDependencies \
     | where TimeGenerated > ago(30m) \
     | extend rid = tostring(coalesce(column_ifexists('_ResourceId', ''), column_ifexists('ResourceId', ''))) \
     | where isnotempty(rid) \
     | summarize total=count(), errors=countif(tostring(column_ifexists('Level', '')) in~ ('Error','Critical','Fatal') or tostring(column_ifexists('ActivityStatusValue', '')) =~ 'Failed' or tostring(column_ifexists('LogLevel', '')) in~ ('Error','Critical') or tostring(column_ifexists('Success', '')) =~ 'false' or toint(column_ifexists('SeverityLevel', 0)) >= 3 or Type =~ 'AppExceptions') by rid, Type \
     | where errors > 0 \
     | top 32 by errors desc"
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
    if !value.is_finite() {
        return;
    }
    let rec = TelemetrySeriesInsertRecord {
        subscription_id: subscription_id.chars().take(128).collect(),
        resource_id: resource_id.chars().take(512).collect(),
        resource_type: resource_type.chars().take(256).collect(),
        metric_or_change_concept: sanitize_telemetry_concept_slug(concept),
        valid_at_iso: valid_at_iso.to_string(),
        value,
        status_tag: status_tag.chars().take(64).collect(),
        change_digest: change_digest.map(|d| d.chars().take(128).collect()),
    };
    if let Ok(sql) = build_insert_azure_telemetry_point_sql(&rec) {
        let _ = client.simple_query(&sql).await;
    }
}

#[derive(Debug, Clone)]
pub struct ExpandedMetricTarget {
    pub neutral_id: String,
    pub arm_id: String,
    pub name: String,
    pub resource_type: String,
    pub metric_name: String,
}

/// Load expanded metric targets across all supported resource types (up to 24 targets,
/// up to 4 per resource type, primary + secondary SLO metrics, strictly inside scope envelope).
pub async fn load_expanded_metric_targets_from_pg(dsn: &str) -> Vec<ExpandedMetricTarget> {
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return Vec::new();
    };
    let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
        return Vec::new();
    };
    let sql = "SELECT id, \
                      COALESCE(properties->>'name', ''), \
                      COALESCE(properties->>'type', ''), \
                      COALESCE(properties->'properties'->>'subscriptionId', ''), \
                      COALESCE(properties->'properties'->>'resourceGroup', ''), \
                      COALESCE(properties->'properties'->>'providerType', '') \
               FROM ontology_resource \
               WHERE object_type = 'Resource' \
                 AND properties->>'type' IN ( \
                   'compute.vm', 'compute.vm-scale-set', 'object-storage', 'postgresql-server', \
                   'kubernetes-cluster', 'app-service', 'web-app', 'function-app', 'container-app', \
                   'key-vault', 'network.load-balancer', 'network.application-gateway', \
                   'cache.redis', 'database.cosmos', 'database.sql', 'ai.openai', 'ai.cognitive-services' \
                 ) \
               ORDER BY updated_at DESC \
               LIMIT 64";
    let envelope = crate::telemetry_gateway::TelemetryGatewayConfig::from_env().envelope;
    let mut out = Vec::new();
    let mut per_type_count: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    if let Ok(res) = client.simple_query(sql).await {
        for row in &res.rows {
            if out.len() >= MAX_METRIC_TARGETS_PER_CYCLE {
                break;
            }
            let neutral_id = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim();
            let name = row.get(1).and_then(|v| v.as_deref()).unwrap_or("").trim();
            let rtype = row.get(2).and_then(|v| v.as_deref()).unwrap_or("").trim();
            let sub = row.get(3).and_then(|v| v.as_deref()).unwrap_or("").trim();
            let rg = row.get(4).and_then(|v| v.as_deref()).unwrap_or("").trim();
            let ptype = row.get(5).and_then(|v| v.as_deref()).unwrap_or("").trim();
            let metrics = default_metrics_for_resource_type(rtype);
            if metrics.is_empty()
                || neutral_id.is_empty()
                || name.is_empty()
                || sub.is_empty()
                || rg.is_empty()
                || ptype.is_empty()
            {
                continue;
            }
            let arm_id =
                format!("/subscriptions/{sub}/resourceGroups/{rg}/providers/{ptype}/{name}");
            if envelope.check_arm_scope(&arm_id)
                != fdai_domain_core::telemetry_governance::ScopeMembership::InsideEnvelope
            {
                continue;
            }
            let cnt = per_type_count.entry(rtype.to_string()).or_insert(0);
            if *cnt >= 4 {
                continue;
            }
            *cnt += 1;
            for &metric_name in metrics.iter().take(2) {
                if out.len() >= MAX_METRIC_TARGETS_PER_CYCLE {
                    break;
                }
                out.push(ExpandedMetricTarget {
                    neutral_id: neutral_id.to_string(),
                    arm_id: arm_id.clone(),
                    name: name.to_string(),
                    resource_type: rtype.to_string(),
                    metric_name: metric_name.to_string(),
                });
            }
        }
    }
    let _ = client.terminate().await;
    out
}

/// Parse resource-scoped Log Analytics error rows `(resource_id, table_type, total, errors)`.
#[must_use]
pub fn parse_resource_scoped_log_errors(val: &Value) -> Vec<(String, String, u64, u64)> {
    let mut out = Vec::new();
    let Some(rows) = val
        .get("tables")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|t| t.get("rows"))
        .and_then(Value::as_array)
    else {
        return out;
    };
    for row in rows.iter().take(32) {
        let Some(cols) = row.as_array() else {
            continue;
        };
        let rid = cols.first().and_then(Value::as_str).unwrap_or("").trim();
        let tname = cols.get(1).and_then(Value::as_str).unwrap_or("LogAnalytics").trim();
        let tot = cols.get(2).and_then(Value::as_u64).unwrap_or(0);
        let errs = cols.get(3).and_then(Value::as_u64).unwrap_or(0);
        if !rid.is_empty() && errs > 0 {
            out.push((rid.to_ascii_lowercase(), tname.to_string(), tot, errs));
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_metrics_cover_web_container_kv_and_ai_resources() {
        assert!(default_metrics_for_resource_type("app-service").contains(&"Http5xx"));
        assert!(default_metrics_for_resource_type("container-app").contains(&"CpuPercentage"));
        assert!(default_metrics_for_resource_type("key-vault").contains(&"ServiceApiLatency"));
        assert!(default_metrics_for_resource_type("ai.openai").contains(&"ClientErrors"));
        assert!(default_metrics_for_resource_type("postgresql-server").len() >= 2);
    }

    #[test]
    fn rg_batches_split_over_eight_without_silent_truncation() {
        let rgs: Vec<String> = (1..=19).map(|i| format!("rg-{i}")).collect();
        let batches = build_activity_log_rg_batches(Some(&rgs));
        assert_eq!(batches.len(), 3);
        let total: usize = batches.iter().filter_map(|b| b.as_ref().map(Vec::len)).sum();
        assert_eq!(total, 19);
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
}
