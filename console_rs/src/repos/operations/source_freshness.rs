// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dynamic Observation Source Freshness Evaluator (`repos::operations::source_freshness`).
//!
//! Computes live source freshness from actual `observed_at` presence and per-source
//! observation-campaign policy thresholds instead of trusting frozen `"fresh"` strings
//! persisted in `state_kv`.

use super::{cell_i64, cell_str, num_field, parse_json_cell, str_field};
use serde_json::{json, Value};

/// Returns `(freshness_state, stale_threshold_secs, expire_threshold_secs)`.
/// Missing or empty `observed_at` ALWAYS yields `"unavailable"`.
#[must_use]
pub fn compute_dynamic_source_freshness(
    source_id: &str,
    observed_at: &str,
    age_seconds: i64,
) -> (&'static str, i64, i64) {
    let (stale_after, expire_after) = match source_id.trim() {
        "metrics" | "pg-direct-access" => (300_i64, 1_800_i64),
        "activity-log" | "logs" | "resource-health" | "service-health" | "recovery" | "rules" => {
            (1_800_i64, 7_200_i64)
        }
        "inventory" | "network-config" | "guest-logs" => (3_600_i64, 21_600_i64),
        "cost" => (172_800_i64, 604_800_i64),
        _ => (3_600_i64, 21_600_i64),
    };
    if observed_at.trim().is_empty() {
        return ("unavailable", stale_after, expire_after);
    }
    let state = if age_seconds >= expire_after {
        "expired"
    } else if age_seconds >= stale_after {
        "stale"
    } else {
        "fresh"
    };
    (state, stale_after, expire_after)
}

#[must_use]
pub(super) fn build_source_health_entry(row: &[Option<String>]) -> Value {
    let v = parse_json_cell(row, 1);
    let source_id = str_field(&v, &["source_id"]);
    let observed_at = str_field(&v, &["observed_at"]);
    let age_seconds = cell_i64(row, 3).unwrap_or(0).max(0);
    let (freshness_state, stale_threshold_secs, expire_threshold_secs) =
        compute_dynamic_source_freshness(&source_id, &observed_at, age_seconds);
    let raw_status = str_field(&v, &["status"]);
    let effective_status = if freshness_state == "unavailable" {
        "unmeasured"
    } else if freshness_state == "expired" && raw_status == "healthy" {
        "stale"
    } else {
        raw_status.as_str()
    };
    json!({
        "key": cell_str(row, 0),
        "source_id": source_id,
        "domain": str_field(&v, &["domain"]),
        "status": effective_status,
        "raw_status": raw_status,
        "coverage": str_field(&v, &["coverage"]),
        "freshness": freshness_state,
        "freshness_state": freshness_state,
        "observed_at": observed_at,
        "age_seconds": age_seconds,
        "stale_threshold_seconds": stale_threshold_secs,
        "expire_threshold_seconds": expire_threshold_secs,
        "owner_agent": str_field(&v, &["owner_agent"]),
        "duration_ms": num_field(&v, &["duration_ms"]),
        "reason_codes": v.get("reason_codes").cloned().unwrap_or_else(|| json!([])),
        "updated_at": cell_str(row, 2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_observed_at_is_never_marked_fresh() {
        let (st, _, _) = compute_dynamic_source_freshness("resource-health", "", 10);
        assert_eq!(st, "unavailable");
    }

    #[test]
    fn policy_thresholds_distinguish_fresh_stale_and_expired_per_source() {
        assert_eq!(
            compute_dynamic_source_freshness("metrics", "2026-12-09T00:00:00Z", 120).0,
            "fresh"
        );
        assert_eq!(
            compute_dynamic_source_freshness("metrics", "2026-12-09T00:00:00Z", 600).0,
            "stale"
        );
        assert_eq!(
            compute_dynamic_source_freshness("metrics", "2026-12-09T00:00:00Z", 3600).0,
            "expired"
        );
        assert_eq!(
            compute_dynamic_source_freshness("cost", "2026-12-09T00:00:00Z", 86_400).0,
            "fresh"
        );
    }
}
