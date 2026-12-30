// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What stored settings and telemetry of a resource say: which guards are on, and how much stress a
//! metric value means. The control plane and the Console both read them here, so they agree.

#![deny(clippy::all)]

use serde_json::Value;
use std::collections::BTreeMap;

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
        // A running system always has some memory left. Azure reports exactly 0 for the first minute of a
        // virtual machine that starts, before anything was measured.
        if raw == 0.0 {
            return 0.0;
        }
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

/// State of every setting and of every preventive guard, by name. Links name a guard in either way.
#[must_use]
pub fn guard_states(resource_type: &str, props: &Value) -> BTreeMap<String, Option<bool>> {
    let (_, mut states) = evaluate_resource_guards_from_json(resource_type, props);
    states.extend(preventive_guard_states(resource_type, props));
    states
}

/// State of a guard on the link between two resources. Only the two ends count, because the guard of
/// another resource protects nothing here.
#[must_use]
pub fn link_guard(ends: [Option<&BTreeMap<String, Option<bool>>>; 2], guard: &str) -> Option<bool> {
    let states = ends.map(|end| end?.get(guard).copied().flatten());
    if states.contains(&Some(false)) {
        Some(false)
    } else {
        states.contains(&Some(true)).then_some(true)
    }
}

/// True for a series that measures a resource. The series of changes and costs do not tell how much it
/// suffers.
#[must_use]
pub fn is_stress_series(concept: &str) -> bool {
    !["activity_", "arm_change_", "domain_", "cost_"].iter().any(|prefix| concept.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_guard_holds_a_link_only_from_its_ends() {
        let open = guard_states("postgresql-server", &json!({ "properties": { "publicNetworkAccess": "Enabled" } }));
        let closed = guard_states("postgresql-server", &json!({ "properties": { "publicNetworkAccess": "Disabled" } }));
        let guard = "public_network_disabled";
        assert_eq!(link_guard([Some(&closed), None], guard), Some(true));
        assert_eq!(link_guard([Some(&closed), Some(&open)], guard), Some(false));
        assert_eq!(link_guard([None, None], guard), None);
        assert_eq!(link_guard([Some(&closed), None], "zero_trust_nsg_guard"), None);
    }

    #[test]
    fn changes_and_costs_are_no_stress() {
        assert!(is_stress_series("percentage_cpu") && is_stress_series("resource_log_error_rate_Syslog"));
        assert!(!is_stress_series("activity_Microsoft.Compute/virtualMachines/write"));
        assert!(!is_stress_series("arm_change_update") && !is_stress_series("cost_daily"));
    }
}
