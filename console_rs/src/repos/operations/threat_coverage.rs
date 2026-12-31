// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live Multi-Subscription Fleet 15-Trend Threat Coverage Repository (`repos::operations::threat_coverage`).
//!
//! Concurrently queries `operator-service` Subscription Shield overview and local PostgreSQL
//! (`ontology_resource`, `state_kv`) and projects all
//! observed subscriptions through `fdai_domain_core::threat_fleet_lifecycle::aggregate_fleet_15_trend_matrix`.
//! Never fabricates coverage when upstream/DB telemetry is absent (`false_healthy_blocked = true`).

use crate::db::DbHandle;
use crate::upstream::UpstreamClient;
use fdai_domain_core::threat_coverage_control_plane::{
    CANONICAL_SECURITY_ACTION_TYPES, CANONICAL_THREAT_TRENDS,
};
use fdai_domain_core::threat_fleet_lifecycle::{
    aggregate_fleet_15_trend_matrix, LiveShieldTelemetryInput,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn is_surface_observed(val: Option<&Value>) -> bool {
    val.and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("observed"))
}

fn parse_upstream_shield_subscriptions(payload: &Value) -> Vec<LiveShieldTelemetryInput> {
    let subs = payload
        .get("subscriptions")
        .or_else(|| payload.get("items"))
        .and_then(Value::as_array);
    let Some(arr) = subs else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let sub_id = item
            .get("subscription_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if sub_id.is_empty() {
            continue;
        }
        let ms = item
            .get("multi_surface_coverage")
            .or_else(|| item.get("multi_surface"));
        // A record without a time must not look new.
        let Some(age) = item
            .get("freshness_seconds")
            .or_else(|| item.get("snapshot_age_secs"))
            .and_then(Value::as_u64)
        else {
            continue;
        };
        let resources = item
            .get("resource_count")
            .or_else(|| item.get("nodes_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let edges = item
            .get("role_binding_count")
            .or_else(|| item.get("edges_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let signals = item
            .get("activity_signal_count")
            .or_else(|| item.get("signals_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let healthy_sensors = item
            .get("healthy_sensor_count")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let expected_sensors = item
            .get("expected_sensor_count")
            .and_then(Value::as_u64)
            .unwrap_or(healthy_sensors);
        let dynamic_rules = item
            .get("active_dynamic_rule_count")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let l7 = is_surface_observed(ms.and_then(|m| m.get("l7_waf_status")));
        let ddos = is_surface_observed(ms.and_then(|m| m.get("ddos_status")));
        out.push(LiveShieldTelemetryInput {
            subscription_id: sub_id.to_owned(),
            business_service_id: item
                .get("business_service_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            snapshot_age_secs: age,
            resource_count: resources,
            role_binding_count: edges,
            nsg_exposure_count: item.get("nsg_exposure_count").and_then(Value::as_u64).unwrap_or(0),
            activity_signal_count: signals,
            entra_graph_observed: is_surface_observed(ms.and_then(|m| m.get("entra_graph_status"))),
            entra_la_observed: is_surface_observed(ms.and_then(|m| m.get("entra_la_status"))),
            defender_xdr_observed: is_surface_observed(
                ms.and_then(|m| m.get("defender_xdr_status")),
            ),
            l7_waf_observed: l7,
            ddos_observed: ddos,
            dataplane_pii_observed: is_surface_observed(
                ms.and_then(|m| m.get("dataplane_pii_status")),
            ),
            healthy_sensor_count: healthy_sensors,
            expected_sensor_count: expected_sensors,
            active_dynamic_rule_count: dynamic_rules,
            cleanroom_dr_verified: item
                .get("cleanroom_dr_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            ai_mlbom_verified: item
                .get("ai_mlbom_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            cicd_perimeter_observed: item
                .get("cicd_perimeter_observed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            edge_gateway_observed: l7 || ddos,
            telemetry_source: String::from("operator_shield_overview"),
        });
    }
    out
}

/// The collectors whose records can show an attack. One that never reported counts as missing.
const THREAT_COLLECTORS: [&str; 6] =
    ["activity-log", "logs", "guest-logs", "network-config", "resource-health", "rules"];

/// A collector that has not reported for this long does not watch any more.
const COLLECTOR_SILENT_SECS: i64 = 3_600;

/// What the collectors of this installation prove. A record that nothing collects stays unobserved:
/// a running network collector does not show that a web firewall is watched, and a running backup
/// collector does not show that a restore was tried.
fn telemetry_inputs(
    subscriptions: &[Vec<Option<String>>],
    collectors: &[Vec<Option<String>>],
) -> Vec<LiveShieldTelemetryInput> {
    let text = |row: &[Option<String>], at: usize| row.get(at).cloned().flatten().unwrap_or_default();
    let count = |row: &[Option<String>], at: usize| text(row, at).parse::<i64>().unwrap_or(0).max(0) as u64;
    let healthy: Vec<String> = collectors
        .iter()
        .filter(|row| text(row, 1) == "healthy")
        .filter(|row| text(row, 2).parse::<i64>().is_ok_and(|age| age <= COLLECTOR_SILENT_SECS))
        .map(|row| text(row, 0))
        .collect();
    let reports = |name: &str| healthy.iter().any(|one| one == name);
    subscriptions
        .iter()
        .filter(|row| !text(row, 0).is_empty())
        .map(|row| LiveShieldTelemetryInput {
            subscription_id: text(row, 0),
            business_service_id: String::new(),
            snapshot_age_secs: count(row, 3),
            resource_count: count(row, 1),
            role_binding_count: 0,
            nsg_exposure_count: if reports("network-config") { count(row, 2) } else { 0 },
            activity_signal_count: u64::from(reports("activity-log")),
            entra_graph_observed: false,
            entra_la_observed: false,
            defender_xdr_observed: false,
            l7_waf_observed: false,
            ddos_observed: false,
            dataplane_pii_observed: false,
            healthy_sensor_count: THREAT_COLLECTORS.iter().filter(|name| reports(name)).count() as u64,
            expected_sensor_count: THREAT_COLLECTORS.len() as u64,
            active_dynamic_rule_count: u64::from(reports("rules")),
            cleanroom_dr_verified: false,
            ai_mlbom_verified: false,
            cicd_perimeter_observed: false,
            edge_gateway_observed: false,
            telemetry_source: String::from("pg_ontology_coverage"),
        })
        .collect()
}

async fn query_db_telemetry_inputs(db: &DbHandle) -> Vec<LiveShieldTelemetryInput> {
    if !db.is_configured() {
        return Vec::new();
    }
    // A resource row keeps its time while nothing changes, so the age is the one of the last read.
    let subs_sql = "WITH read AS (SELECT to_timestamp((value->>'synced_epoch_ms')::bigint / 1000.0) AS at \
                      FROM state_kv WHERE key = 'inventory-observer:latest-status' \
                        AND value->>'synced_epoch_ms' ~ '^[0-9]{1,15}$') \
                    SELECT COALESCE(NULLIF(properties->>'subscriptionId',''), \
                    NULLIF(properties->'properties'->>'subscriptionId',''), '') AS sub_id, \
                    count(*)::bigint, \
                    count(*) FILTER (WHERE properties->>'type' = 'network.nsg')::bigint, \
                    GREATEST(0, EXTRACT(EPOCH FROM (NOW() - \
                      COALESCE((SELECT at FROM read), MAX(updated_at)))))::bigint \
                    FROM ontology_resource \
                    WHERE object_type = 'Resource' \
                    GROUP BY 1 ORDER BY 2 DESC LIMIT 64";
    let collectors_sql = "SELECT replace(key, 'observation-campaign:source:', ''), value->>'status', \
                    GREATEST(0, EXTRACT(EPOCH FROM (NOW() - updated_at)))::bigint \
                    FROM state_kv WHERE key LIKE 'observation-campaign:source:%' LIMIT 64";
    let (subs, collectors) =
        tokio::join!(db.query_single_readonly(subs_sql), db.query_single_readonly(collectors_sql));
    let Ok(subs) = subs else {
        return Vec::new();
    };
    telemetry_inputs(&subs.rows, &collectors.map(|read| read.rows).unwrap_or_default())
}

/// Builds the live 15-trend Fleet Threat Coverage Matrix payload for Console Operations.
pub async fn fetch_live_threat_coverage_matrix(
    db: &DbHandle,
    upstream: &UpstreamClient,
    auth_header: Option<&str>,
) -> Value {
    let default_sub = fdai_contracts::runtime_settings::var("FDAI_PRIMARY_SUBSCRIPTION_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| String::from("unassigned_subscription"));

    let (up_outcome, db_inputs) = tokio::join!(
        upstream.get_json(
            "/api/v1/operator/security/subscription-shield/overview",
            auth_header,
        ),
        query_db_telemetry_inputs(db),
    );

    let upstream_inputs = up_outcome
        .payload
        .as_ref()
        .map(parse_upstream_shield_subscriptions)
        .unwrap_or_default();

    let mut merged: BTreeMap<String, LiveShieldTelemetryInput> = BTreeMap::new();
    for item in db_inputs {
        merged.insert(item.subscription_id.clone(), item);
    }
    for item in upstream_inputs {
        merged.insert(item.subscription_id.clone(), item);
    }
    let inputs: Vec<LiveShieldTelemetryInput> = merged.into_values().collect();
    let fleet = aggregate_fleet_15_trend_matrix(&inputs, &default_sub, 300);

    json!({
        "schema_version": "fdai.console.operations.threat_coverage_matrix.v2",
        "execution_authority": false,
        "false_healthy_blocked": true,
        "total_trends": CANONICAL_THREAT_TRENDS.len(),
        "registered_security_action_types": CANONICAL_SECURITY_ACTION_TYPES,
        "specs": CANONICAL_THREAT_TRENDS,
        "fleet_summary": fleet.fleet_summary,
        "per_subscription_rollups": fleet.per_subscription_rollups,
        "summary": fleet.summary,
        "entries": fleet.entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(rows: &[&[&str]]) -> Vec<Vec<Option<String>>> {
        rows.iter().map(|row| row.iter().map(|cell| Some(cell.to_string())).collect()).collect()
    }

    #[test]
    fn a_running_collector_proves_only_what_it_reads() {
        let collectors = rows(&[
            &["network-config", "healthy", "60"],
            &["recovery", "healthy", "60"],
            &["activity-log", "healthy", "9000"],
            &["rules", "failed", "60"],
        ]);
        let inputs = telemetry_inputs(&rows(&[&["s1", "500", "4", "30"], &["", "3", "0", "30"]]), &collectors);
        let [input] = inputs.as_slice() else { panic!("one subscription") };
        assert!(!input.cleanroom_dr_verified && !input.l7_waf_observed && !input.entra_la_observed);
        assert_eq!((input.nsg_exposure_count, input.snapshot_age_secs), (4, 30));
        // The silent, the failed and the missing collectors are not healthy.
        assert_eq!((input.healthy_sensor_count, input.expected_sensor_count), (1, 6));
        let fleet = aggregate_fleet_15_trend_matrix(&inputs, "s1", 300);
        let entries = json!(fleet.entries);
        let state = |id: &str| {
            entries.as_array().unwrap().iter().find(|e| e["trend_id"] == id).unwrap_or_else(|| panic!("{entries}"))["coverage_state"].clone()
        };
        assert_eq!(state("T07"), state("T15"));
        assert_ne!(state("T02"), state("T07"));
    }
}
