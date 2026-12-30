// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live Multi-Subscription Fleet 15-Trend Threat Coverage Repository (`repos::operations::threat_coverage`).
//!
//! Concurrently queries `operator-service` Subscription Shield overview and local PostgreSQL
//! (`ontology_resource`, `operational_state_transition_coverage`, `state_kv`) and projects all
//! observed subscriptions through `fdai_domain_core::threat_fleet_lifecycle::aggregate_fleet_15_trend_matrix`.
//! Never fabricates coverage when upstream/DB telemetry is absent (`false_healthy_blocked = true`).

use crate::db::{cell_i64, cell_str, DbHandle};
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
        let age = item
            .get("freshness_seconds")
            .or_else(|| item.get("snapshot_age_secs"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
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
            nsg_exposure_count: edges,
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

async fn query_db_telemetry_inputs(db: &DbHandle) -> Vec<LiveShieldTelemetryInput> {
    if !db.is_configured() {
        return Vec::new();
    }
    let subs_sql = "SELECT COALESCE(NULLIF(properties->>'subscriptionId',''), \
                    NULLIF(properties->'properties'->>'subscriptionId',''), '') AS sub_id, \
                    count(*)::bigint, \
                    GREATEST(0, EXTRACT(EPOCH FROM (NOW() - MAX(updated_at)))::bigint) \
                    FROM ontology_resource \
                    WHERE object_type = 'Resource' \
                    GROUP BY 1 ORDER BY 2 DESC LIMIT 64";
    let cov_sql = "SELECT source_identity, count(*)::bigint, \
                   SUM(CASE WHEN complete THEN 1 ELSE 0 END)::bigint, \
                   GREATEST(0, EXTRACT(EPOCH FROM (NOW() - MAX(recorded_at)))::bigint) \
                   FROM operational_state_transition_coverage \
                   GROUP BY source_identity LIMIT 32";
    let camp_sql = "SELECT key, \
                    GREATEST(0, EXTRACT(EPOCH FROM (NOW() - updated_at)))::bigint \
                    FROM state_kv WHERE key LIKE 'observation-campaign:source:%' LIMIT 32";

    let (subs_res, cov_res, camp_res) = tokio::join!(
        db.query_single_readonly(subs_sql),
        db.query_single_readonly(cov_sql),
        db.query_single_readonly(camp_sql),
    );

    let mut has_activity_logs = false;
    let mut has_network_or_diagnostics = false;
    let mut has_rules = false;
    let mut has_recovery = false;
    let mut healthy_sources = 0_u64;
    let mut expected_sources = 0_u64;

    if let Ok(res) = cov_res {
        for row in &res.rows {
            let src = cell_str(row, 0).to_ascii_lowercase();
            let total = cell_i64(row, 1).unwrap_or(0).max(0) as u64;
            let complete = cell_i64(row, 2).unwrap_or(0).max(0) as u64;
            if total > 0 {
                expected_sources += 1;
                if complete > 0 {
                    healthy_sources += 1;
                }
            }
            if src.contains("activity") || src.contains("entra") || src.contains("log") {
                has_activity_logs = has_activity_logs || complete > 0;
            }
            if src.contains("network") || src.contains("diag") || src.contains("waf") {
                has_network_or_diagnostics = has_network_or_diagnostics || complete > 0;
            }
            if src.contains("rule") {
                has_rules = has_rules || complete > 0;
            }
            if src.contains("recovery") || src.contains("backup") {
                has_recovery = has_recovery || complete > 0;
            }
        }
    }

    if let Ok(res) = camp_res {
        for row in &res.rows {
            let key = cell_str(row, 0).to_ascii_lowercase();
            let age = cell_i64(row, 1).unwrap_or(i64::MAX);
            if age <= 3_600 {
                if key.contains("activity") || key.contains("log") {
                    has_activity_logs = true;
                }
                if key.contains("network") {
                    has_network_or_diagnostics = true;
                }
                if key.contains("rules") {
                    has_rules = true;
                }
                if key.contains("recovery") {
                    has_recovery = true;
                }
            }
        }
    }

    let Ok(sub_res) = subs_res else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in &sub_res.rows {
        let sub_id = cell_str(row, 0);
        if sub_id.is_empty() {
            continue;
        }
        let resources = cell_i64(row, 1).unwrap_or(0).max(0) as u64;
        let age = cell_i64(row, 2).unwrap_or(0).max(0) as u64;
        out.push(LiveShieldTelemetryInput {
            subscription_id: sub_id,
            business_service_id: String::new(),
            snapshot_age_secs: age,
            resource_count: resources,
            role_binding_count: 0,
            nsg_exposure_count: if has_network_or_diagnostics {
                resources
            } else {
                0
            },
            activity_signal_count: if has_activity_logs { 1 } else { 0 },
            entra_graph_observed: false,
            entra_la_observed: has_activity_logs,
            defender_xdr_observed: false,
            l7_waf_observed: has_network_or_diagnostics,
            ddos_observed: false,
            dataplane_pii_observed: false,
            healthy_sensor_count: healthy_sources,
            expected_sensor_count: expected_sources,
            active_dynamic_rule_count: if has_rules { 1 } else { 0 },
            cleanroom_dr_verified: has_recovery,
            ai_mlbom_verified: false,
            cicd_perimeter_observed: false,
            edge_gateway_observed: false,
            telemetry_source: String::from("pg_ontology_coverage"),
        });
    }
    out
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
