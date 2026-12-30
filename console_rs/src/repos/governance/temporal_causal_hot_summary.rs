// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP Submodule `repos::governance::temporal_causal_hot_summary`:
//! Read-only PostgreSQL telemetry, bitemporal topology, empirical causal evidence,
//! preventive guard gap, and HOT calibration/ticket summary exposed via
//! `/api/v1/governance/ontology/instances/states`.

use super::{cell_i64, cell_str, DbHandle};
use serde_json::{json, Value};

pub(super) async fn fetch_temporal_causal_hot_summary(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unconfigured",
            "execution_authority": false,
            "self_reward": 0.0
        });
    }
    let sql = "SELECT \
        (SELECT count(*) FROM ontology_topology_bitemporal WHERE valid_to IS NULL), \
        (SELECT count(*) FROM ontology_topology_bitemporal WHERE valid_to IS NOT NULL), \
        (SELECT count(*) FROM azure_telemetry_series WHERE valid_at >= NOW() - INTERVAL '24 hours'), \
        (SELECT count(*) FROM causal_edge_evidence), \
        (SELECT count(*) FROM causal_edge_evidence WHERE evidence_grade IN ('temporal_granger_supported', 'quasi_experimental', 'interventional_verified')), \
        (SELECT count(*) FROM preventive_guard_gaps WHERE resolved_at IS NULL), \
        (SELECT count(*) FROM hot_domain_calibration_state), \
        (SELECT ROUND(AVG(rolling_brier_ema)::numeric, 4)::text FROM hot_domain_calibration_state WHERE total_settlements > 0), \
        (SELECT count(*) FROM hot_forecast_ticket WHERE settlement_status = 'open'), \
        (SELECT count(*) FROM hot_forecast_ticket WHERE settlement_status = 'settled')";
    match db.query_single_readonly(sql).await {
        Ok(qr) => {
            let row = qr.rows.first();
            let avg_brier = row
                .map(|r| cell_str(r, 7))
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite());
            json!({
                "measurement_status": "measured",
                "execution_authority": false,
                "self_reward": 0.0,
                "bitemporal_open_edges": row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0),
                "bitemporal_closed_edges": row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0),
                "telemetry_points_24h": row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0),
                "causal_edges_total": row.and_then(|r| cell_i64(r, 3)).unwrap_or(0).max(0),
                "causal_edges_verified": row.and_then(|r| cell_i64(r, 4)).unwrap_or(0).max(0),
                "open_preventive_guard_gaps": row.and_then(|r| cell_i64(r, 5)).unwrap_or(0).max(0),
                "hot_calibration_domains": row.and_then(|r| cell_i64(r, 6)).unwrap_or(0).max(0),
                "hot_avg_brier_ema": avg_brier,
                "hot_open_tickets": row.and_then(|r| cell_i64(r, 8)).unwrap_or(0).max(0),
                "hot_settled_tickets": row.and_then(|r| cell_i64(r, 9)).unwrap_or(0).max(0)
            })
        }
        Err(_) => json!({
            "measurement_status": "not-measured",
            "reason": "temporal_causal_tables_unavailable",
            "execution_authority": false,
            "self_reward": 0.0
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unconfigured_db_returns_honest_not_measured_temporal_causal_hot_summary() {
        let db = DbHandle::from_dsn_opt(None, false);
        let out = fetch_temporal_causal_hot_summary(&db).await;
        assert_eq!(out["measurement_status"], "not-measured");
        assert_eq!(out["execution_authority"], false);
        assert_eq!(out["self_reward"], 0.0);
    }
}
