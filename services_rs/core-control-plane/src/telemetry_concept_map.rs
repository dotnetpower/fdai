//! Canonical Telemetry Concept <-> Ontology Failure Class <-> Unless-Inhibitor Bridge.
//!
//! Eliminates the three-way namespace disconnect between:
//! 1. `ontology_topology_bitemporal` (CSP-neutral resource IDs)
//! 2. `azure_telemetry_series` (raw Azure Monitor / Log Analytics / ARM change metric slugs)
//! 3. `fdai_domain_core::temporal_causal::build_azure_failure_ontology_graph()` (abstract failure concepts)
//!
//! Also provides directional metric stress normalization (avoiding `x/(1+x)` saturation),
//! structured JSON guard/inhibitor extraction (replacing naive raw-text `.contains()`),
//! and deterministic SHA-256 canonical graph digests.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::causal_ontology::CausalGraph;
use fdai_domain_core::temporal_causal::AzureFailureClass;
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Maps raw Azure Monitor / Log Analytics / ARM change / K8s metric slugs into canonical
/// failure-ontology concept identifiers so backdoor adjustment & RCA graphs join cleanly.
#[must_use]
pub fn canonical_concept_for_metric(raw_concept: &str) -> &'static str {
    let low = raw_concept.trim().to_ascii_lowercase();
    if low.contains("cpu") || low.contains("processor") || low.contains("dtu") || low.contains("ruconsumption") {
        "cpu_saturation"
    } else if low.contains("memory") || low.contains("oom") || low.contains("working_set") {
        "memory_pressure"
    } else if low.contains("http5xx")
        || low.contains("error_rate")
        || low.contains("failedrequests")
        || low.contains("clienterrors")
        || low.contains("connection_failed")
        || low.contains("errors")
        || low.contains("k8s_workload_anomaly")
    {
        "error_rate_spike"
    } else if low.contains("latency") || low.contains("responsetime") {
        "latency_degradation"
    } else if low.contains("availability") || low.contains("resource-health") || low.contains("service-health") {
        "availability_drop"
    } else if low.contains("arm_change_") || low.contains("activity_") || low.contains("drift") {
        "config_change_event"
    } else if low.contains("cost_daily") || low.contains("cost_resource") {
        "cost_anomaly_spike"
    } else if low.contains("connection") || low.contains("requests") || low.contains("transactions") || low.contains("packet") {
        "traffic_load_surge"
    } else if low.contains("recovery") || low.contains("backup") {
        "recovery_readiness_gap"
    } else if low.contains("entra_mfa_block") || low.contains("mfa_challenge") {
        "entra_mfa_block_rate"
    } else if low.contains("entra_ropc") || low.contains("ropc_bypass") {
        "entra_ropc_success_rate"
    } else if low.contains("ephemeral_secret") || low.contains("app_credential") {
        "entra_ephemeral_secret_rate"
    } else if low.contains("ai_account_put") || low.contains("ai_sprawl") {
        "arm_ai_account_put_rate"
    } else if low.contains("ai_listkeys") || low.contains("api_key_extract") {
        "arm_ai_listkeys_rate"
    } else if low.contains("aoai_token") || low.contains("prompttokens") {
        "aoai_dataplane_token_rate"
    } else {
        "unclassified_telemetry_signal"
    }
}

/// Maps canonical neutral resource types to primary failure classes for horizontal guard abduction.
#[must_use]
pub fn failure_class_for_resource_type(resource_type: &str) -> AzureFailureClass {
    match resource_type.trim().to_ascii_lowercase().as_str() {
        "compute.vm" | "compute.vm-scale-set" | "app-service" | "web-app" | "function-app"
        | "container-app" => AzureFailureClass::ComputeLivenessFailure,
        "postgresql-server" | "kubernetes-cluster" | "database.sql" | "database.cosmos"
        | "cache.redis" | "ai.openai" | "ai.cognitive-services" => {
            AzureFailureClass::CapacityExhaustionFailure
        }
        "key-vault" => AzureFailureClass::CredentialOrCertExpiryFailure,
        "object-storage" | "network.load-balancer" | "network.application-gateway" => {
            AzureFailureClass::ControlPlaneDriftFailure
        }
        _ => AzureFailureClass::ObservabilityBlindspot,
    }
}

/// Evaluates structured JSON properties of an `ontology_resource` into explicit 3-valued
/// `unless_inhibitors` (`Some(true)` active, `Some(false)` absent/disabled, `None` unmeasured)
/// and returns the list of verified active guard slugs.
#[must_use]
pub fn evaluate_resource_guards_from_json(
    resource_type: &str,
    props: &Value,
) -> (Vec<String>, BTreeMap<String, Option<bool>>) {
    let inner = props.get("properties").unwrap_or(props);
    let mut active_guards: Vec<String> = Vec::new();
    let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();

    let nsg_present = inner
        .pointer("/networkSecurityGroup/id")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
        || inner
            .get("networkProfile")
            .and_then(|np| np.get("networkInterfaces"))
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
    let public_net_disabled = inner
        .get("publicNetworkAccess")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("Disabled"));
    if nsg_present || public_net_disabled {
        active_guards.push(String::from("zero_trust_nsg_guard"));
        inhibitors.insert(String::from("zero_trust_nsg_guard"), Some(true));
    } else if inner
        .get("publicNetworkAccess")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("Enabled"))
    {
        inhibitors.insert(String::from("zero_trust_nsg_guard"), Some(false));
    } else {
        inhibitors.insert(String::from("zero_trust_nsg_guard"), None);
    }

    let has_autoscale = inner
        .get("agentPoolProfiles")
        .and_then(Value::as_array)
        .is_some_and(|pools| {
            pools
                .iter()
                .any(|p| p.get("enableAutoScaling").and_then(Value::as_bool) == Some(true))
        })
        || inner.get("enableAutoScaling").and_then(Value::as_bool) == Some(true)
        || inner.get("autoScaleSettings").is_some_and(|v| !v.is_null())
        || inner
            .pointer("/storage/autoGrow")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("Enabled"));
    if has_autoscale {
        active_guards.push(String::from("azure_capacity_watermark_and_autoscale_guard"));
        inhibitors.insert(String::from("autoscale_enabled"), Some(true));
    } else if inner.get("agentPoolProfiles").is_some() || inner.get("enableAutoScaling").is_some() {
        inhibitors.insert(String::from("autoscale_enabled"), Some(false));
    } else {
        inhibitors.insert(String::from("autoscale_enabled"), None);
    }

    let has_diag = inner
        .pointer("/addonProfiles/omsagent/config/logAnalyticsWorkspaceResourceID")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
        || inner
            .get("workspaceResourceId")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
        || inner
            .get("diagnosticSettings")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
    if has_diag {
        active_guards.push(String::from("azure_diagnostic_settings_and_telemetry_watchdog"));
        inhibitors.insert(String::from("telemetry_watchdog_active"), Some(true));
    } else {
        inhibitors.insert(String::from("telemetry_watchdog_active"), None);
    }

    let has_ha_or_probe = inner
        .pointer("/highAvailability/mode")
        .and_then(Value::as_str)
        .is_some_and(|m| !m.eq_ignore_ascii_case("Disabled") && !m.is_empty())
        || inner.get("zones").and_then(Value::as_array).is_some_and(|z| z.len() >= 2)
        || props.get("zones").and_then(Value::as_array).is_some_and(|z| z.len() >= 2)
        || inner.get("probes").and_then(Value::as_array).is_some_and(|p| !p.is_empty());
    if has_ha_or_probe {
        active_guards.push(String::from("azure_health_probe_and_availability_alert"));
        inhibitors.insert(String::from("zone_redundant"), Some(true));
    } else if inner.pointer("/highAvailability/mode").is_some() {
        inhibitors.insert(String::from("zone_redundant"), Some(false));
    } else {
        inhibitors.insert(String::from("zone_redundant"), None);
    }

    if resource_type.eq_ignore_ascii_case("key-vault") {
        let purge = inner.get("enablePurgeProtection").and_then(Value::as_bool) == Some(true);
        let soft = inner.get("enableSoftDelete").and_then(Value::as_bool) == Some(true);
        if purge && soft {
            active_guards.push(String::from("azure_keyvault_expiry_countdown_alert"));
            inhibitors.insert(String::from("keyvault_purge_protected"), Some(true));
        } else if inner.get("enablePurgeProtection").is_some() {
            inhibitors.insert(String::from("keyvault_purge_protected"), Some(false));
        }
    }

    let has_backup = inner
        .pointer("/backup/backupRetentionDays")
        .and_then(Value::as_u64)
        .is_some_and(|d| d >= 7)
        || inner
            .pointer("/backup/geoRedundantBackup")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("Enabled"));
    if has_backup {
        active_guards.push(String::from("azure_policy_change_gate_and_drift_alert"));
        inhibitors.insert(String::from("geo_backup_enabled"), Some(true));
    }

    (active_guards, inhibitors)
}

/// State of every preventive guard whose setting was read. A guard that is not in the map is unknown.
#[must_use]
pub fn preventive_guard_states(resource_type: &str, props: &Value) -> BTreeMap<String, Option<bool>> {
    let (active, settings) = evaluate_resource_guards_from_json(resource_type, props);
    let mut states: BTreeMap<String, Option<bool>> = [
        ("azure_capacity_watermark_and_autoscale_guard", "autoscale_enabled"),
        ("azure_health_probe_and_availability_alert", "zone_redundant"),
        ("azure_keyvault_expiry_countdown_alert", "keyvault_purge_protected"),
    ]
    .into_iter()
    .filter(|(_, setting)| settings.get(*setting) == Some(&Some(false)))
    .map(|(guard, _)| (guard.to_string(), Some(false)))
    .collect();
    states.extend(active.into_iter().map(|guard| (guard, Some(true))));
    states
}

/// True when a value in `0..=1` is known to be a fraction of a whole (ratio, utilization, rate) or a
/// change-event presence flag. Any other metric is a count, so `1` means one item, not 100%.
fn is_unit_interval_metric(low_concept: &str) -> bool {
    ["ratio", "fraction", "utilization", "_rate"]
        .iter()
        .any(|unit| low_concept.contains(unit))
        || low_concept.starts_with("arm_change_")
        || low_concept.starts_with("activity_")
}

/// Directional, domain-aware stress normalization in `[0.0, 1.0]` avoiding `x/(1+x)` saturation:
/// - Higher is worse for CPU/DTU/RU/errors/latency/degraded counts.
/// - Lower is worse for Availability (%) and Available Memory Bytes.
#[must_use]
pub fn normalize_metric_stress(concept: &str, raw: f64) -> f64 {
    if !raw.is_finite() {
        return 0.0;
    }
    let low = concept.trim().to_ascii_lowercase();
    if low.contains("availability") {
        let avail_pct = if (0.0..=1.0).contains(&raw) {
            raw * 100.0
        } else {
            raw.clamp(0.0, 100.0)
        };
        return ((100.0 - avail_pct) / 100.0).clamp(0.0, 1.0);
    }
    if low.contains("available_memory") || low.contains("available memory") {
        let gib = (raw.max(0.0)) / (1024.0 * 1024.0 * 1024.0);
        return (1.0 / (1.0 + gib)).clamp(0.0, 1.0);
    }
    if low.contains("percent")
        || low.contains("cpu")
        || low.contains("dtu")
        || low.contains("ruconsumption")
        || low.contains("memory")
    {
        return if raw <= 1.0 && raw >= 0.0 && !low.contains("percent") {
            raw
        } else {
            (raw / 100.0).clamp(0.0, 1.0)
        };
    }
    if low.contains("error_rate") {
        return raw.clamp(0.0, 1.0);
    }
    if low.contains("latency") || low.contains("responsetime") {
        let ms = raw.max(0.0);
        return (ms / (ms + 1000.0)).clamp(0.0, 1.0);
    }
    if low.contains("http5xx")
        || low.contains("fail")
        || low.contains("errors")
        || low.contains("degraded")
        || low.contains("anomaly")
    {
        let c = raw.max(0.0);
        return ((1.0 + c).ln() / (1.0 + 150.0_f64).ln()).clamp(0.0, 1.0);
    }
    if (0.0..=1.0).contains(&raw) && is_unit_interval_metric(&low) {
        return raw;
    }
    ((1.0 + raw.abs()).log10() / 6.0).clamp(0.0, 1.0)
}

/// Deterministic SHA-256 digest of a `CausalGraph`'s canonical sorted edge set.
#[must_use]
pub fn canonical_sha256_graph_digest(graph: &CausalGraph) -> String {
    let mut lines: Vec<String> = graph
        .edges
        .iter()
        .map(|e| {
            let mut inh = e.unless_inhibitors.clone();
            inh.sort();
            format!("{}->{}|{:.4}|{}", e.from, e.to, e.weight, inh.join(","))
        })
        .collect();
    lines.sort();
    let payload = lines.join("\n");
    let d = digest(&SHA256, payload.as_bytes());
    let mut out = String::with_capacity(71);
    out.push_str("sha256:");
    for b in d.as_ref() {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn canonical_concept_bridges_azure_metrics_into_failure_ontology() {
        assert_eq!(canonical_concept_for_metric("percentage_cpu"), "cpu_saturation");
        assert_eq!(canonical_concept_for_metric("Available Memory Bytes"), "memory_pressure");
        assert_eq!(canonical_concept_for_metric("resource_log_error_rate_AppExceptions"), "error_rate_spike");
        assert_eq!(canonical_concept_for_metric("arm_change_update"), "config_change_event");
        assert_eq!(canonical_concept_for_metric("cost_daily_actual_usd"), "cost_anomaly_spike");
    }

    #[test]
    fn directional_stress_normalization_separates_healthy_free_ram_from_http_errors() {
        let healthy_8gb_free = normalize_metric_stress("Available Memory Bytes", 8.0 * 1024.0 * 1024.0 * 1024.0);
        let low_128mb_free = normalize_metric_stress("Available Memory Bytes", 128.0 * 1024.0 * 1024.0);
        assert!(healthy_8gb_free < 0.15, "8 GiB free RAM must be low stress: {healthy_8gb_free}");
        assert!(low_128mb_free > 0.80, "128 MiB free RAM must be high stress: {low_128mb_free}");

        let avail_99_9 = normalize_metric_stress("Availability", 99.9);
        let avail_50 = normalize_metric_stress("Availability", 50.0);
        assert!(avail_99_9 < 0.01);
        assert!((avail_50 - 0.5).abs() < 1e-6);

        let err_1 = normalize_metric_stress("Http5xx", 1.0);
        let err_100 = normalize_metric_stress("Http5xx", 100.0);
        assert!(err_1 < err_100 && err_1 < 0.25 && err_100 > 0.80);
    }

    #[test]
    fn a_count_of_one_is_not_read_as_a_full_ratio() {
        for count_metric in [
            "Transactions",
            "SuccessfulPullCount",
            "Requests",
            "TotalRequests",
            "ServiceApiHit",
        ] {
            let one = normalize_metric_stress(count_metric, 1.0);
            let two = normalize_metric_stress(count_metric, 2.0);
            assert!(
                one < 0.65 && one < two,
                "{count_metric}=1 must not alert: {one}"
            );
        }
    }

    #[test]
    fn ratio_and_percentage_metrics_still_reach_the_critical_threshold() {
        for (metric, raw) in [
            ("Percentage CPU", 95.0),
            ("cpu_percent", 100.0),
            ("MemoryPercentage", 92.0),
            ("resource_log_error_rate_AppRequests", 1.0),
            ("EnvCoresQuotaUtilization", 0.95),
            ("disk_used_ratio", 0.97),
        ] {
            let stress = normalize_metric_stress(metric, raw);
            assert!(
                stress >= 0.90,
                "{metric}={raw} must stay critical: {stress}"
            );
        }
        assert_eq!(normalize_metric_stress("arm_change_update", 1.0), 1.0);
    }

    #[test]
    fn structured_guard_evaluator_distinguishes_active_disabled_and_unmeasured() {
        let props = json!({
            "properties": {
                "publicNetworkAccess": "Disabled",
                "agentPoolProfiles": [{"enableAutoScaling": true}],
                "highAvailability": {"mode": "ZoneRedundant"},
                "backup": {"backupRetentionDays": 14, "geoRedundantBackup": "Enabled"}
            }
        });
        let (guards, inh) = evaluate_resource_guards_from_json("kubernetes-cluster", &props);
        assert!(guards.contains(&String::from("zero_trust_nsg_guard")));
        assert!(guards.contains(&String::from("azure_capacity_watermark_and_autoscale_guard")));
        assert_eq!(inh.get("autoscale_enabled"), Some(&Some(true)));
        assert_eq!(inh.get("zone_redundant"), Some(&Some(true)));
        assert_eq!(inh.get("telemetry_watchdog_active"), Some(&None));
    }

    #[test]
    fn canonical_graph_digest_is_deterministic_sha256_independent_of_edge_order() {
        let mut g1 = CausalGraph::default();
        g1.add_edge("cpu_saturation", "latency_degradation", 0.75, &["autoscale_enabled"]);
        g1.add_edge("config_change_event", "error_rate_spike", 0.80, &[]);

        let mut g2 = CausalGraph::default();
        g2.add_edge("config_change_event", "error_rate_spike", 0.80, &[]);
        g2.add_edge("cpu_saturation", "latency_degradation", 0.75, &["autoscale_enabled"]);

        let d1 = canonical_sha256_graph_digest(&g1);
        let d2 = canonical_sha256_graph_digest(&g2);
        assert!(d1.starts_with("sha256:") && d1.len() == 71);
        assert_eq!(d1, d2);
    }
}
