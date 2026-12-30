// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-I/O Hot / Warm / Cold Tiered Storage Policy, Hourly Telemetry Rollup Aggregator,
//! Content-Addressed Cold Archive Summarizer, and Bounded-Growth Compaction Planner.
//!
//! Prevents unbounded storage growth across long-running subscriptions while preserving
//! deterministic `as_of` replayability and legal-hold safety.

use crate::ontology_catalog::canonical_json_digest;
use crate::temporal_causal::TelemetryPoint;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const HOUR_MS: i64 = 3_600_000;
const DAY_SECS: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageTier {
    Hot,
    Warm,
    Cold,
    Expired,
}

impl StorageTier {
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Hot => "hot",
            Self::Warm => "warm",
            Self::Cold => "cold",
            Self::Expired => "expired",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageTierPolicy {
    pub hot_retention_days: u32,
    pub warm_retention_days: u32,
    pub cold_retention_days: u32,
    pub closed_topology_hot_days: u32,
    pub max_hot_rows_per_scope: u64,
}

impl Default for StorageTierPolicy {
    fn default() -> Self {
        Self {
            hot_retention_days: 7,
            warm_retention_days: 90,
            cold_retention_days: 365,
            closed_topology_hot_days: 30,
            max_hot_rows_per_scope: 250_000,
        }
    }
}

impl StorageTierPolicy {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=30).contains(&self.hot_retention_days) {
            return Err("hot_retention_days must be within 1..=30");
        }
        if !(7..=365).contains(&self.warm_retention_days)
            || self.warm_retention_days < self.hot_retention_days
        {
            return Err("warm_retention_days must be >= hot_retention_days and within 7..=365");
        }
        if !(30..=3650).contains(&self.cold_retention_days)
            || self.cold_retention_days < self.warm_retention_days
        {
            return Err("cold_retention_days must be >= warm_retention_days and within 30..=3650");
        }
        if !(1..=180).contains(&self.closed_topology_hot_days) {
            return Err("closed_topology_hot_days must be within 1..=180");
        }
        if !(1_000..=50_000_000).contains(&self.max_hot_rows_per_scope) {
            return Err("max_hot_rows_per_scope must be within 1000..=50000000");
        }
        Ok(())
    }
}

/// Classify a record's storage tier based on its age in seconds relative to `as_of`.
#[must_use]
pub fn classify_tier_by_age_secs(age_secs: i64, policy: &StorageTierPolicy) -> StorageTier {
    let clamped = age_secs.max(0);
    let hot_cap = i64::from(policy.hot_retention_days) * DAY_SECS;
    let warm_cap = i64::from(policy.warm_retention_days) * DAY_SECS;
    let cold_cap = i64::from(policy.cold_retention_days) * DAY_SECS;
    if clamped <= hot_cap {
        StorageTier::Hot
    } else if clamped <= warm_cap {
        StorageTier::Warm
    } else if clamped <= cold_cap {
        StorageTier::Cold
    } else {
        StorageTier::Expired
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HourlyRollupBucket {
    pub bucket_hour_ms: i64,
    pub sample_count: u64,
    pub min_val: f64,
    pub max_val: f64,
    pub avg_val: f64,
    pub p95_val: f64,
    pub sum_sq: f64,
}

/// Deterministically downsample raw Hot telemetry points into 1-hour Warm rollup buckets.
/// Non-finite values are rejected (never interpolated).
#[must_use]
pub fn rollup_telemetry_points_hourly(points: &[TelemetryPoint]) -> Vec<HourlyRollupBucket> {
    let mut grouped: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
    for pt in points {
        if !pt.value.is_finite() {
            continue;
        }
        let bucket = pt.valid_at_ms.div_euclid(HOUR_MS) * HOUR_MS;
        grouped.entry(bucket).or_default().push(pt.value);
    }
    let mut out = Vec::with_capacity(grouped.len());
    for (bucket_hour_ms, mut vals) in grouped {
        if vals.is_empty() {
            continue;
        }
        vals.sort_by(f64::total_cmp);
        let n = vals.len();
        let min_val = vals[0];
        let max_val = vals[n - 1];
        let sum: f64 = vals.iter().copied().sum();
        let avg_val = sum / (n as f64);
        let sum_sq: f64 = vals.iter().map(|v| v * v).sum();
        let p95_idx = ((n.saturating_sub(1)) * 95) / 100;
        let p95_val = vals[p95_idx.min(n - 1)];
        out.push(HourlyRollupBucket {
            bucket_hour_ms,
            sample_count: n as u64,
            min_val,
            max_val,
            avg_val,
            p95_val,
            sum_sq,
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColdArchiveSummary {
    pub archive_id: String,
    pub tier_source: String,
    pub subscription_id: String,
    pub window_start_iso: String,
    pub window_end_iso: String,
    pub row_count: u64,
    pub summary_json: String,
    pub payload_sha256: String,
}

/// Build a deterministic content-addressed Cold archive manifest summary.
#[must_use]
pub fn build_cold_archive_summary(
    subscription_id: &str,
    tier_source: &str,
    window_start_iso: &str,
    window_end_iso: &str,
    row_count: u64,
    stats: Value,
) -> ColdArchiveSummary {
    let payload = json!({
        "subscription_id": subscription_id,
        "tier_source": tier_source,
        "window_start": window_start_iso,
        "window_end": window_end_iso,
        "row_count": row_count,
        "stats": stats,
    });
    let payload_sha256 = canonical_json_digest(&payload);
    let short_hex = payload_sha256
        .strip_prefix("sha256:")
        .unwrap_or(&payload_sha256)
        .chars()
        .take(16)
        .collect::<String>();
    ColdArchiveSummary {
        archive_id: format!("cold-{tier_source}-{short_hex}"),
        tier_source: tier_source.to_string(),
        subscription_id: subscription_id.to_string(),
        window_start_iso: window_start_iso.to_string(),
        window_end_iso: window_end_iso.to_string(),
        row_count,
        summary_json: payload.to_string(),
        payload_sha256,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactionBudgetPlan {
    pub age_expired_rows: u64,
    pub cap_overflow_rows: u64,
    pub total_rows_to_rollup_and_evict: u64,
    pub projected_remaining_hot_rows: u64,
}

/// Compute how many Hot rows must be rolled up to Warm and evicted to satisfy both age TTL
/// and the hard `max_hot_rows_per_scope` cap (guaranteeing bounded growth).
#[must_use]
pub fn plan_hot_scope_compaction(
    current_hot_rows: u64,
    age_expired_rows: u64,
    policy: &StorageTierPolicy,
) -> CompactionBudgetPlan {
    let expired = age_expired_rows.min(current_hot_rows);
    let after_age = current_hot_rows.saturating_sub(expired);
    let overflow = after_age.saturating_sub(policy.max_hot_rows_per_scope);
    let total_evict = expired.saturating_add(overflow);
    CompactionBudgetPlan {
        age_expired_rows: expired,
        cap_overflow_rows: overflow,
        total_rows_to_rollup_and_evict: total_evict,
        projected_remaining_hot_rows: current_hot_rows.saturating_sub(total_evict),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_classification_and_hard_cap_compaction_bound_growth() -> Result<(), &'static str> {
        let policy = StorageTierPolicy::default();
        policy.validate()?;
        assert_eq!(classify_tier_by_age_secs(3_600, &policy), StorageTier::Hot);
        assert_eq!(classify_tier_by_age_secs(10 * DAY_SECS, &policy), StorageTier::Warm);
        assert_eq!(classify_tier_by_age_secs(120 * DAY_SECS, &policy), StorageTier::Cold);
        assert_eq!(classify_tier_by_age_secs(400 * DAY_SECS, &policy), StorageTier::Expired);

        let plan = plan_hot_scope_compaction(310_000, 20_000, &policy);
        assert_eq!(plan.age_expired_rows, 20_000);
        assert_eq!(plan.cap_overflow_rows, 40_000);
        assert_eq!(plan.total_rows_to_rollup_and_evict, 60_000);
        assert_eq!(plan.projected_remaining_hot_rows, 250_000);
        Ok(())
    }

    #[test]
    fn hourly_rollup_and_cold_archive_are_deterministic_and_reject_nan() {
        let pts = vec![
            TelemetryPoint { valid_at_ms: 3_600_000, value: 10.0 },
            TelemetryPoint { valid_at_ms: 3_660_000, value: 20.0 },
            TelemetryPoint { valid_at_ms: 3_720_000, value: f64::NAN },
            TelemetryPoint { valid_at_ms: 3_780_000, value: 30.0 },
            TelemetryPoint { valid_at_ms: 7_200_000, value: 50.0 },
        ];
        let buckets = rollup_telemetry_points_hourly(&pts);
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].sample_count, 3);
        assert!((buckets[0].avg_val - 20.0).abs() < 1e-9);
        assert!((buckets[0].min_val - 10.0).abs() < 1e-9);
        assert!((buckets[0].max_val - 30.0).abs() < 1e-9);

        let cold1 = build_cold_archive_summary(
            "sub-1",
            "telemetry_hourly",
            "2026-08-01T00:00:00Z",
            "2026-09-01T00:00:00Z",
            1440,
            json!({"avg": 20.0, "p95": 30.0}),
        );
        let cold2 = build_cold_archive_summary(
            "sub-1",
            "telemetry_hourly",
            "2026-08-01T00:00:00Z",
            "2026-09-01T00:00:00Z",
            1440,
            json!({"p95": 30.0, "avg": 20.0}),
        );
        assert_eq!(cold1.payload_sha256, cold2.payload_sha256);
        assert!(cold1.archive_id.starts_with("cold-telemetry_hourly-"));
    }
}
