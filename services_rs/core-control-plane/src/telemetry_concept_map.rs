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

/// First words of the actions that change a resource. Most other actions of the Activity Log only read
/// something, such as `listKeys` or `getSecret`, or report an event.
const CHANGING_ACTIONS: &[&str] = &[
    "start", "stop", "restart", "reboot", "poweroff", "deallocate", "redeploy", "reimage", "reset", "regenerate",
    "rotate", "failover", "upgrade", "update", "apply", "swap", "slotsswap", "scale", "move", "enable", "disable",
    "approve", "reject", "add", "remove", "attach", "detach", "restore", "import", "runcommand", "convert",
    "rollback", "revoke", "suspend", "resume", "pause", "purge", "cancel",
];

/// Operations that only report a state. Some of their names look like a change.
const REPORTING_OPERATIONS: &[&str] = &[
    "microsoft.resourcehealth/",
    "microsoft.servicehealth/",
    "microsoft.authorization/policies/",
    "microsoft.insights/autoscalesettings/scale",
];

/// Results of an operation that took effect. An asynchronous operation first reports `Accepted`.
const DONE_STATUS: &[&str] = &["succeeded", "success"];

/// Whether an Activity Log event is a completed change of a resource. `category` is empty when the
/// event does not name it.
#[must_use]
pub fn is_config_change_activity(operation: &str, status: &str, category: &str) -> bool {
    let operation = operation.trim().to_ascii_lowercase();
    let mut parts = operation.rsplit('/');
    let changes = match parts.next() {
        Some("write" | "delete") => true,
        Some("action") => parts.next().is_some_and(|verb| CHANGING_ACTIONS.iter().any(|word| verb.starts_with(word))),
        _ => false,
    };
    changes
        && (category.is_empty() || category.eq_ignore_ascii_case("Administrative"))
        && DONE_STATUS.iter().any(|done| status.eq_ignore_ascii_case(done))
        && !REPORTING_OPERATIONS.iter().any(|prefix| operation.starts_with(prefix))
}

/// Concept of a stored Activity Log event. A long operation loses its middle and not its end, because
/// the end tells what it did.
#[must_use]
pub fn activity_concept(operation: &str) -> String {
    const LONGEST: usize = 110;
    let letters: Vec<char> = operation.trim().chars().collect();
    if letters.len() <= LONGEST {
        return format!("activity_{}", letters.iter().collect::<String>());
    }
    let (start, end) = (&letters[..LONGEST / 2], &letters[letters.len() - LONGEST / 2..]);
    format!("activity_{}{}", start.iter().collect::<String>(), end.iter().collect::<String>())
}

/// SQL condition with the rule of [`is_config_change_activity`] for the stored concept and status. Rows
/// that older versions stored for every event need it. Other concepts pass.
#[must_use]
pub fn stored_change_sql(concept: &str, status: &str) -> String {
    let done = DONE_STATUS.iter().map(|done| format!("'{done}'")).collect::<Vec<_>>().join(", ");
    let reporting = REPORTING_OPERATIONS
        .iter()
        .map(|prefix| prefix.replace('.', "[.]").replace('/', "_"))
        .collect::<Vec<_>>()
        .join("|");
    format!(
        "({concept} !~ '^activity_' OR (lower({status}) IN ({done}) \
          AND {concept} ~ '_(write|delete|({})[^_]*_action)$' AND {concept} !~ '^activity_({reporting})'))",
        CHANGING_ACTIONS.join("|")
    )
}

/// Resource types whose failures have a known class. The second half are names of older inventories.
const FAILURE_CLASSES: &[(&str, AzureFailureClass)] = &[
    ("compute.vm", AzureFailureClass::ComputeLivenessFailure),
    ("compute.vm-scale-set", AzureFailureClass::ComputeLivenessFailure),
    ("compute.web-app", AzureFailureClass::ComputeLivenessFailure),
    ("compute.function", AzureFailureClass::ComputeLivenessFailure),
    ("compute.container-app", AzureFailureClass::ComputeLivenessFailure),
    ("kubernetes-cluster", AzureFailureClass::CapacityExhaustionFailure),
    ("postgresql-server", AzureFailureClass::CapacityExhaustionFailure),
    ("mysql-server", AzureFailureClass::CapacityExhaustionFailure),
    ("sql-server", AzureFailureClass::CapacityExhaustionFailure),
    ("sql-database", AzureFailureClass::CapacityExhaustionFailure),
    ("nosql-database", AzureFailureClass::CapacityExhaustionFailure),
    ("cache", AzureFailureClass::CapacityExhaustionFailure),
    ("redis-enterprise", AzureFailureClass::CapacityExhaustionFailure),
    ("llm-endpoint", AzureFailureClass::CapacityExhaustionFailure),
    ("secret-store", AzureFailureClass::CredentialOrCertExpiryFailure),
    ("object-storage", AzureFailureClass::ControlPlaneDriftFailure),
    ("network.load-balancer", AzureFailureClass::ControlPlaneDriftFailure),
    ("network.application-gateway", AzureFailureClass::ControlPlaneDriftFailure),
    ("app-service", AzureFailureClass::ComputeLivenessFailure),
    ("web-app", AzureFailureClass::ComputeLivenessFailure),
    ("function-app", AzureFailureClass::ComputeLivenessFailure),
    ("container-app", AzureFailureClass::ComputeLivenessFailure),
    ("database.sql", AzureFailureClass::CapacityExhaustionFailure),
    ("database.cosmos", AzureFailureClass::CapacityExhaustionFailure),
    ("cache.redis", AzureFailureClass::CapacityExhaustionFailure),
    ("ai.openai", AzureFailureClass::CapacityExhaustionFailure),
    ("ai.cognitive-services", AzureFailureClass::CapacityExhaustionFailure),
    ("key-vault", AzureFailureClass::CredentialOrCertExpiryFailure),
];

/// Resource types with a known failure class.
pub fn guarded_resource_types() -> impl Iterator<Item = &'static str> {
    FAILURE_CLASSES.iter().map(|(name, _)| *name)
}

/// Maps canonical neutral resource types to primary failure classes for horizontal guard abduction.
#[must_use]
pub fn failure_class_for_resource_type(resource_type: &str) -> AzureFailureClass {
    let name = resource_type.trim();
    FAILURE_CLASSES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map_or(AzureFailureClass::ObservabilityBlindspot, |(_, class)| *class)
}

/// Reads the settings of an `ontology_resource` that can hold back a failure. `Some(true)` is on,
/// `Some(false)` is off, and `None` means that the properties do not tell. Also returns the guards that
/// are on.
///
/// A setting stands only for itself. A vault with purge protection still lets its certificates expire,
/// a server that keeps backups still drifts, and a machine with a network interface can be open to all.
#[must_use]
pub fn evaluate_resource_guards_from_json(
    resource_type: &str,
    props: &Value,
) -> (Vec<String>, BTreeMap<String, Option<bool>>) {
    let inner = props.get("properties").unwrap_or(props);
    let switch = |path: &str| {
        inner.pointer(path).and_then(Value::as_str).map(str::trim).filter(|state| !state.is_empty()).map(|state| {
            !state.eq_ignore_ascii_case("Disabled")
        })
    };
    let named = |path: &str| inner.pointer(path).and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty());
    let filled = |path: &str| inner.pointer(path).and_then(Value::as_array).map(|items| !items.is_empty());

    let network_filter = named("/networkSecurityGroup/id").then_some(true);
    let private_only = switch("/publicNetworkAccess").map(|public| !public);

    let pools = inner.get("agentPoolProfiles").and_then(Value::as_array).filter(|pools| !pools.is_empty());
    let scales = |item: &Value| item.get("enableAutoScaling").and_then(Value::as_bool) == Some(true);
    let autoscale = if pools.is_some_and(|pools| pools.iter().any(scales))
        || scales(inner)
        || inner.get("autoScaleSettings").is_some_and(|settings| !settings.is_null())
    {
        Some(true)
    } else {
        (pools.is_some() || inner.get("enableAutoScaling").is_some()).then_some(false)
    };

    let diagnostics = (named("/addonProfiles/omsagent/config/logAnalyticsWorkspaceResourceID")
        || named("/workspaceResourceId")
        || filled("/diagnosticSettings") == Some(true))
    .then_some(true);

    let several_zones = |holder: &Value| holder.get("zones").and_then(Value::as_array).is_some_and(|zones| zones.len() >= 2);
    let zones = if several_zones(inner) || several_zones(props) {
        Some(true)
    } else {
        switch("/highAvailability/mode")
    };
    let probe = if named("/healthCheckPath") || named("/siteConfig/healthCheckPath") {
        Some(true)
    } else {
        filled("/probes")
    };

    let mut settings = BTreeMap::from([
        ("zero_trust_nsg_guard", network_filter),
        ("public_network_disabled", private_only),
        ("autoscale_enabled", autoscale),
        ("storage_autogrow_enabled", switch("/storage/autoGrow")),
        ("telemetry_watchdog_active", diagnostics),
        ("zone_redundant", zones),
        ("health_probe_configured", probe),
        ("geo_backup_enabled", switch("/backup/geoRedundantBackup")),
    ]);
    if ["secret-store", "key-vault"].iter().any(|vault| resource_type.eq_ignore_ascii_case(vault)) {
        let flag = |name: &str| inner.get(name).and_then(Value::as_bool);
        let kept = match (flag("enablePurgeProtection"), flag("enableSoftDelete")) {
            (Some(purge), Some(soft)) => Some(purge && soft),
            (Some(false), None) | (None, Some(false)) => Some(false),
            _ => None,
        };
        settings.insert("keyvault_purge_protected", kept);
    }
    let guards = [("zero_trust_nsg_guard", "zero_trust_nsg_guard")]
        .into_iter()
        .chain(GUARD_SETTINGS)
        .filter(|(_, setting)| settings.get(setting) == Some(&Some(true)))
        .map(|(guard, _)| guard.to_string())
        .collect();
    (guards, settings.into_iter().map(|(name, state)| (name.to_string(), state)).collect())
}

/// Preventive guards that a setting of the resource proves, and that setting. No setting tells whether
/// someone watches the expiry of certificates or a change of policies.
const GUARD_SETTINGS: [(&str, &str); 3] = [
    ("azure_capacity_watermark_and_autoscale_guard", "autoscale_enabled"),
    ("azure_health_probe_and_availability_alert", "health_probe_configured"),
    ("azure_diagnostic_settings_and_telemetry_watchdog", "telemetry_watchdog_active"),
];

/// State of every preventive guard whose setting was read. A guard that is not in the map is unknown.
#[must_use]
pub fn preventive_guard_states(resource_type: &str, props: &Value) -> BTreeMap<String, Option<bool>> {
    let (_, settings) = evaluate_resource_guards_from_json(resource_type, props);
    GUARD_SETTINGS
        .into_iter()
        .filter_map(|(guard, setting)| Some((guard.to_string(), Some((*settings.get(setting)?)?))))
        .collect()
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

/// Highest stress of a plain amount of work. It is below the level that ends an alert.
const MAX_LOAD_STRESS: f64 = 0.6;

/// True for metrics that measure how long an answer takes.
#[must_use]
pub fn is_response_time_metric(metric: &str) -> bool {
    let low = metric.trim().to_ascii_lowercase();
    low.contains("latency") || low.contains("responsetime")
}

/// Directional, domain-aware stress normalization in `[0.0, 1.0]` avoiding `x/(1+x)` saturation:
/// - Higher is worse for CPU/DTU/RU/errors/latency/degraded counts.
/// - Lower is worse for Availability (%) and Available Memory Bytes.
/// - The amount of work, such as requests, tokens or bytes, is load and not stress. It grows with the
///   amount but stays below every alert threshold.
///
/// Counts are the sum of five minutes, and response times are milliseconds.
#[must_use]
pub fn normalize_metric_stress(concept: &str, raw: f64) -> f64 {
    if !raw.is_finite() {
        return 0.0;
    }
    let low = concept.trim().to_ascii_lowercase();
    // Comes first, because the name of the log table behind a rate can contain any other word.
    if low.contains("error_rate") && !low.contains("percent") {
        return raw.clamp(0.0, 1.0);
    }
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
    if is_response_time_metric(&low) {
        let ms = raw.max(0.0);
        return (ms / (ms + 1000.0)).clamp(0.0, 1.0);
    }
    if low.contains("http5xx")
        || low.contains("fail")
        || low.contains("errors")
        || low.contains("degraded")
        || low.contains("anomaly")
        || low.contains("throttled")
        || low.contains("dropped")
    {
        let c = raw.max(0.0);
        return ((1.0 + c).ln() / (1.0 + 150.0_f64).ln()).clamp(0.0, 1.0);
    }
    if (0.0..=1.0).contains(&raw) && is_unit_interval_metric(&low) {
        return raw;
    }
    MAX_LOAD_STRESS * ((1.0 + raw.abs()).log10() / 12.0).clamp(0.0, 1.0)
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
    fn an_amount_of_work_never_counts_as_stress_but_failures_do() {
        // Sums of five minutes of a busy but healthy resource.
        for (metric, sum) in [
            ("Transactions", 4_000_000.0),
            ("ProcessedPromptTokens", 90_000_000.0),
            ("TunnelEgressBytes", 5.0e12),
            ("BackendResponseStatus", 2_000_000.0),
            ("ActionThrottledEvents", 0.0),
        ] {
            let stress = normalize_metric_stress(metric, sum);
            assert!(stress < 0.65, "{metric}={sum}: {stress}");
        }
        // More load is still visible as more load.
        let load = |sum| normalize_metric_stress("processedprompttokens", sum);
        assert!(load(1.0e6) < load(1.0e8));
        for (metric, sum) in [("Http5xx", 100.0), ("ThrottledRequests", 100.0), ("connection_failed", 100.0)] {
            assert!(normalize_metric_stress(metric, sum) >= 0.90, "{metric}");
            assert!(normalize_metric_stress(metric, 3.0) < 0.65, "{metric}");
        }
    }

    #[test]
    fn the_error_rate_of_an_availability_table_is_an_error_rate() {
        for metric in ["log_error_rate_appavailabilityresults", "resource_log_error_rate_AppAvailabilityResults"] {
            assert_eq!(normalize_metric_stress(metric, 0.0), 0.0);
            assert_eq!(normalize_metric_stress(metric, 0.4), 0.4);
            assert_eq!(canonical_concept_for_metric(metric), "error_rate_spike");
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
                "networkSecurityGroup": {"id": "/nsg"},
                "agentPoolProfiles": [{"enableAutoScaling": true}],
                "highAvailability": {"mode": "ZoneRedundant"},
                "backup": {"backupRetentionDays": 14, "geoRedundantBackup": "Disabled"}
            }
        });
        let (guards, inh) = evaluate_resource_guards_from_json("kubernetes-cluster", &props);
        assert_eq!(guards, ["zero_trust_nsg_guard", "azure_capacity_watermark_and_autoscale_guard"]);
        assert_eq!(inh["autoscale_enabled"], Some(true));
        assert_eq!(inh["zone_redundant"], Some(true));
        assert_eq!(inh["geo_backup_enabled"], Some(false));
        assert_eq!(inh["telemetry_watchdog_active"], None);
        assert_eq!(inh["health_probe_configured"], None);
    }

    #[test]
    fn a_setting_proves_only_the_guard_that_it_is() {
        let guards = |kind: &str, props: Value| {
            let (active, settings) = evaluate_resource_guards_from_json(kind, &json!({ "properties": props.clone() }));
            (active, settings, preventive_guard_states(kind, &json!({ "properties": props })))
        };
        let machine = json!({ "networkProfile": { "networkInterfaces": [{ "id": "/nic" }] } });
        let (active, settings, states) = guards("compute.vm", machine);
        assert!(active.is_empty() && states.is_empty());
        assert_eq!(settings["zero_trust_nsg_guard"], None);

        let database = json!({
            "publicNetworkAccess": "Disabled", "storage": { "autoGrow": "Enabled" },
            "highAvailability": { "mode": "ZoneRedundant" }, "backup": { "backupRetentionDays": 30 }
        });
        let (active, settings, states) = guards("postgresql-server", database);
        assert!(active.is_empty() && states.is_empty(), "{active:?}");
        assert_eq!(settings["public_network_disabled"], Some(true));
        assert_eq!(settings["storage_autogrow_enabled"], Some(true));
        assert_eq!((settings["autoscale_enabled"], settings["geo_backup_enabled"]), (None, None));

        for kind in ["secret-store", "key-vault"] {
            let vault = json!({ "enablePurgeProtection": true, "enableSoftDelete": true });
            let (active, settings, _) = guards(kind, vault);
            assert!(active.is_empty(), "{active:?}");
            assert_eq!(settings["keyvault_purge_protected"], Some(true));
            assert_eq!(failure_class_for_resource_type(kind), AzureFailureClass::CredentialOrCertExpiryFailure);
        }

        let probe = "azure_health_probe_and_availability_alert";
        assert_eq!(guards("network.load-balancer", json!({ "probes": [{ "name": "p" }] })).2[probe], Some(true));
        assert_eq!(guards("network.load-balancer", json!({ "probes": [] })).2[probe], Some(false));
        assert!(guards("compute.web-app", json!({ "siteConfig": { "healthCheckPath": null } })).2.is_empty());
        assert_eq!(guards("compute.web-app", json!({ "siteConfig": { "healthCheckPath": "/up" } })).2[probe], Some(true));
    }

    #[test]
    fn only_a_completed_administrative_change_is_a_config_change() {
        for operation in [
            "Microsoft.Compute/virtualMachines/write",
            "Microsoft.Network/networkSecurityGroups/securityRules/delete",
            "Microsoft.Compute/virtualMachines/restart/action",
            "Microsoft.Storage/storageAccounts/regenerateKey/action",
        ] {
            assert!(is_config_change_activity(operation, "Succeeded", "Administrative"), "{operation}");
            assert!(is_config_change_activity(operation, "Success", ""), "{operation}");
            assert!(!is_config_change_activity(operation, "Started", "Administrative"));
            assert!(!is_config_change_activity(operation, "Accepted", "Administrative"));
            assert!(!is_config_change_activity(operation, "Failed", "Administrative"));
            assert!(!is_config_change_activity(operation, "Succeeded", "Policy"));
        }
        for operation in [
            "Microsoft.Storage/storageAccounts/listKeys/action",
            "Microsoft.KeyVault/vaults/read",
            "Microsoft.Authorization/policies/audit/action",
            "Microsoft.Resourcehealth/healthevent/Updated/action",
            "Microsoft.ServiceHealth/incident/action",
            "Microsoft.Insights/AutoscaleSettings/Scaleup/Action",
            "Microsoft.Insights/metricAlerts/Activated/action",
        ] {
            assert!(!is_config_change_activity(operation, "Succeeded", ""), "{operation}");
        }
        let long = format!("Microsoft.Example/{}/write", "nested/".repeat(40));
        let stored = crate::azure_log_observer_telemetry::sanitize_telemetry_concept_slug(&activity_concept(&long));
        assert!(stored.starts_with("activity_microsoft.example_") && stored.ends_with("_write"), "{stored}");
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
