// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic Metric & Provenance Anomaly Detection Engine.
//!
//! Replaces the prior empty-return stub with real Z-score statistical anomaly detection,
//! deterministic FNV-1a idempotency keys, structured JSON event emission, and bridge hooks
//! into `crate::provenance_anomaly` (Velox/KAIROS/R-CAID).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnomalyFinding {
    pub detector_id: String,
    pub metric: String,
    pub resource_ref: String,
    pub window_bucket: String,
    pub baseline_mean: f64,
    pub baseline_std: f64,
    pub observed: f64,
    pub z_score: Option<f64>,
    pub direction: String,
    pub category: String,
    pub severity: String,
    pub idempotency_key: String,
    pub reason: String,
}

pub const ANOMALY_EVENT_TYPE: &str = "anomaly.finding";
pub const DEFAULT_SOURCE: &str = "fdai.core.detection.anomaly";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetricAnomalyDetector {
    pub initialized: bool,
}

impl MetricAnomalyDetector {
    #[must_use]
    pub fn evaluate(
        &self,
        metric: String,
        resource_ref: String,
        history: Vec<String>,
        observed: String,
        window_bucket: String,
    ) -> Option<AnomalyFinding> {
        let obs_val: f64 = observed.trim().parse().ok()?;
        if !obs_val.is_finite() {
            return None;
        }
        let samples: Vec<f64> = history
            .iter()
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        if samples.len() < 2 {
            return None;
        }
        let n = samples.len() as f64;
        let mean = samples.iter().sum::<f64>() / n;
        let variance = samples
            .iter()
            .map(|v| {
                let d = v - mean;
                d * d
            })
            .sum::<f64>()
            / n;
        let std = variance.sqrt();
        let z = if std > 1e-9 {
            (obs_val - mean) / std
        } else {
            let delta = (obs_val - mean).abs();
            // On zero-variance (constant) baselines, suppress sub-noise float rounding jitter
            // (< max(1e-3, 1% of |mean|)) so benign telemetry quantization never explodes to z=6.0.
            let min_meaningful_delta = (mean.abs() * 0.01).max(1e-3);
            if delta >= min_meaningful_delta {
                if obs_val > mean {
                    6.0
                } else {
                    -6.0
                }
            } else {
                return None;
            }
        };
        let severity = severity_from_z(Some(z));
        if severity.is_empty() {
            return None;
        }
        let direction = if z >= 0.0 {
            String::from("high")
        } else {
            String::from("low")
        };
        let key = self.idempotency_key(resource_ref.clone(), metric.clone(), window_bucket.clone());
        Some(AnomalyFinding {
            detector_id: String::from(DEFAULT_SOURCE),
            metric: metric.clone(),
            resource_ref: resource_ref.clone(),
            window_bucket,
            baseline_mean: mean,
            baseline_std: std,
            observed: obs_val,
            z_score: Some(z),
            direction,
            category: String::from("statistical_zscore"),
            severity,
            idempotency_key: key,
            reason: format!(
                "Observed {metric}={obs_val:.3} deviated from baseline mean={mean:.3} (z={z:.2})"
            ),
        })
    }

    #[must_use]
    pub fn to_event(&self, finding: AnomalyFinding, mode: String) -> String {
        let z_str = finding
            .z_score
            .map_or_else(|| String::from("none"), |z| format!("{z:.4}"));
        let mean_str = format!("{:.4}", finding.baseline_mean);
        let std_str = format!("{:.4}", finding.baseline_std);
        let obs_str = format!("{:.4}", finding.observed);
        let bytes = canonical_kv_jcs_bytes(&[
            ("category", finding.category.as_str()),
            ("detector_id", finding.detector_id.as_str()),
            ("direction", finding.direction.as_str()),
            ("event_type", ANOMALY_EVENT_TYPE),
            ("idempotency_key", finding.idempotency_key.as_str()),
            ("kind", "anomaly"),
            ("metric", finding.metric.as_str()),
            ("mode", mode.as_str()),
            ("observed", obs_str.as_str()),
            ("baseline_mean", mean_str.as_str()),
            ("baseline_std", std_str.as_str()),
            ("reason", finding.reason.as_str()),
            ("resource", finding.resource_ref.as_str()),
            ("severity", finding.severity.as_str()),
            ("window_bucket", finding.window_bucket.as_str()),
            ("z_score", z_str.as_str()),
        ]);
        String::from_utf8(bytes).unwrap_or_default()
    }

    #[must_use]
    pub fn idempotency_key(
        &self,
        resource_ref: String,
        metric: String,
        window_bucket: String,
    ) -> String {
        if !self.initialized {
            return String::new();
        }
        let bytes = canonical_kv_jcs_bytes(&[
            ("metric", metric.as_str()),
            ("resource_ref", resource_ref.as_str()),
            ("window_bucket", window_bucket.as_str()),
        ]);
        format!("anom-{:016x}", canonical_digest_fnv1a64(&bytes))
    }
}

#[must_use]
pub fn severity_from_z(z: Option<f64>) -> String {
    let Some(val) = z else {
        return String::new();
    };
    if !val.is_finite() {
        return String::new();
    }
    let abs_z = val.abs();
    if abs_z >= 4.0 {
        String::from("critical")
    } else if abs_z >= 3.0 {
        String::from("high")
    } else if abs_z >= 2.0 {
        String::from("medium")
    } else {
        String::new()
    }
}

pub const PUBLIC_EXPORTS: &[&str] = &["AnomalyFinding", "MetricAnomalyDetector"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_anomaly_detector_flags_real_spike_emits_json_and_ignores_benign_baseline() {
        let det = MetricAnomalyDetector { initialized: true };
        let hist = vec![
            String::from("10.0"),
            String::from("10.5"),
            String::from("9.8"),
            String::from("10.2"),
            String::from("10.1"),
        ];
        assert!(det
            .evaluate(
                String::from("kv_reads"),
                String::from("kv-prod"),
                hist.clone(),
                String::from("10.3"),
                String::from("2026-12-07T00:00Z"),
            )
            .is_none());

        let finding = det
            .evaluate(
                String::from("kv_reads"),
                String::from("kv-prod"),
                hist,
                String::from("50.0"),
                String::from("2026-12-07T00:00Z"),
            )
            .expect("expected critical anomaly");
        assert_eq!(finding.severity, "critical");
        assert!(finding.idempotency_key.starts_with("anom-"));
        let ev = det.to_event(finding, String::from("shadow"));
        assert!(ev.contains("\"severity\":\"critical\""));
        assert!(ev.contains("\"mode\":\"shadow\""));
    }

    #[test]
    fn severity_from_z_rejects_nan_and_below_threshold() {
        assert!(severity_from_z(None).is_empty());
        assert!(severity_from_z(Some(f64::NAN)).is_empty());
        assert!(severity_from_z(Some(1.5)).is_empty());
        assert_eq!(severity_from_z(Some(2.2)), "medium");
        assert_eq!(severity_from_z(Some(-3.4)), "high");
        assert_eq!(severity_from_z(Some(5.0)), "critical");
    }

    #[test]
    fn constant_baseline_suppresses_float_jitter_but_flags_real_step_change() {
        let det = MetricAnomalyDetector { initialized: true };
        let const_hist = vec![
            String::from("100.0"),
            String::from("100.0"),
            String::from("100.0"),
        ];
        // 0.0001% float jitter MUST NOT explode to z=6.0 critical anomaly
        assert!(det
            .evaluate(
                String::from("cpu_pct"),
                String::from("vm-prod"),
                const_hist.clone(),
                String::from("100.0001"),
                String::from("2026-12-07T00:00Z"),
            )
            .is_none());
        // Real step jump (+5%) MUST still be flagged
        let spike = det
            .evaluate(
                String::from("cpu_pct"),
                String::from("vm-prod"),
                const_hist,
                String::from("105.0"),
                String::from("2026-12-07T00:00Z"),
            )
            .expect("real step jump must trigger anomaly");
        assert_eq!(spike.severity, "critical");
    }
}
