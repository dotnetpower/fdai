// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sidecar `.fdai-idx.json` index cache & daily/hourly anomaly spike histogram for `fdai-log inspect`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::time_util::{unix_ms_to_date_hour_str, unix_ms_to_date_str, unix_ms_to_iso_utc};

pub const LOG_INDEX_SCHEMA_VERSION: &str = "fdai.log_index.v1";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFileFingerprint {
    pub path: String,
    pub size_bytes: u64,
    pub mtime_secs: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryTimeSpan {
    pub entry_id: String,
    pub plane: String,
    pub min_ts_ms: Option<i64>,
    pub max_ts_ms: Option<i64>,
    pub total_rows: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeBucketStats {
    pub total_rows: u64,
    pub benign_noise_rows: u64,
    pub anomaly_candidate_rows: u64,
    pub planes: BTreeMap<String, u64>,
    pub hints: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogInspectionIndex {
    pub schema: String,
    pub generated_at_utc: String,
    pub fingerprints: Vec<SourceFileFingerprint>,
    pub entries: Vec<EntryTimeSpan>,
    pub total_rows: u64,
    pub total_bytes_scanned: u64,
    pub min_ts_ms: Option<i64>,
    pub max_ts_ms: Option<i64>,
    pub daily_buckets: BTreeMap<String, TimeBucketStats>,
    pub hourly_buckets: BTreeMap<String, TimeBucketStats>,
}

impl LogInspectionIndex {
    #[must_use]
    pub fn new(fingerprints: Vec<SourceFileFingerprint>, now_ms: i64) -> Self {
        Self {
            schema: String::from(LOG_INDEX_SCHEMA_VERSION),
            generated_at_utc: unix_ms_to_iso_utc(now_ms),
            fingerprints,
            entries: Vec::new(),
            total_rows: 0,
            total_bytes_scanned: 0,
            min_ts_ms: None,
            max_ts_ms: None,
            daily_buckets: BTreeMap::new(),
            hourly_buckets: BTreeMap::new(),
        }
    }

    pub fn record_observation(
        &mut self,
        ts_ms: Option<i64>,
        plane: &str,
        is_noise: bool,
        anomaly_hint: Option<&str>,
        track_hourly: bool,
    ) {
        self.total_rows = self.total_rows.saturating_add(1);
        let Some(ts) = ts_ms else {
            return;
        };
        self.min_ts_ms = Some(self.min_ts_ms.map_or(ts, |m| m.min(ts)));
        self.max_ts_ms = Some(self.max_ts_ms.map_or(ts, |m| m.max(ts)));

        let day_key = unix_ms_to_date_str(ts);
        let day = self.daily_buckets.entry(day_key).or_default();
        day.total_rows = day.total_rows.saturating_add(1);
        if is_noise {
            day.benign_noise_rows = day.benign_noise_rows.saturating_add(1);
        }
        *day.planes.entry(plane.to_string()).or_insert(0) += 1;
        if let Some(hint) = anomaly_hint {
            day.anomaly_candidate_rows = day.anomaly_candidate_rows.saturating_add(1);
            if day.hints.len() < 16 || day.hints.contains_key(hint) {
                *day.hints.entry(hint.to_string()).or_insert(0) += 1;
            }
        }

        if track_hourly {
            let hour_key = unix_ms_to_date_hour_str(ts);
            let hr = self.hourly_buckets.entry(hour_key).or_default();
            hr.total_rows = hr.total_rows.saturating_add(1);
            if is_noise {
                hr.benign_noise_rows = hr.benign_noise_rows.saturating_add(1);
            }
            if let Some(hint) = anomaly_hint {
                hr.anomaly_candidate_rows = hr.anomaly_candidate_rows.saturating_add(1);
                if hr.hints.len() < 16 || hr.hints.contains_key(hint) {
                    *hr.hints.entry(hint.to_string()).or_insert(0) += 1;
                }
            }
        }
    }

    /// Identify dates with anomaly counts significantly above the baseline median.
    #[must_use]
    pub fn spike_dates(&self) -> Vec<String> {
        let mut counts: Vec<u64> = self
            .daily_buckets
            .values()
            .map(|b| b.anomaly_candidate_rows)
            .collect();
        if counts.is_empty() {
            return Vec::new();
        }
        counts.sort_unstable();
        let median = counts[counts.len() / 2];
        let threshold = median.saturating_mul(2).max(1);
        self.daily_buckets
            .iter()
            .filter(|(_, b)| b.anomaly_candidate_rows >= threshold && b.anomaly_candidate_rows > 0)
            .map(|(d, _)| d.clone())
            .collect()
    }

    /// Check whether a specific archive/file entry can be skipped because its time span does not
    /// intersect `[min_needed_ms, max_needed_ms]`.
    #[must_use]
    pub fn entry_can_be_skipped(
        &self,
        entry_id: &str,
        min_needed_ms: Option<i64>,
        max_needed_ms: Option<i64>,
    ) -> bool {
        let Some(span) = self.entries.iter().find(|e| e.entry_id == entry_id) else {
            return false;
        };
        let (Some(emin), Some(emax)) = (span.min_ts_ms, span.max_ts_ms) else {
            return false;
        };
        if let Some(req_min) = min_needed_ms {
            if emax < req_min {
                return true;
            }
        }
        if let Some(req_max) = max_needed_ms {
            if emin > req_max {
                return true;
            }
        }
        false
    }

    #[must_use]
    pub fn render_terminal_table(&self, include_hourly: bool) -> String {
        let mut out = String::new();
        let range_str = match (self.min_ts_ms, self.max_ts_ms) {
            (Some(a), Some(b)) => format!("{} ~ {}", unix_ms_to_iso_utc(a), unix_ms_to_iso_utc(b)),
            _ => String::from("no timestamps detected"),
        };
        out.push_str(&format!(
            "=== FDAI Log Inspection Summary ===\nSources: {} file(s) | Entries: {} | Total rows: {} | Range: {}\n\n",
            self.fingerprints.len(),
            self.entries.len(),
            self.total_rows,
            range_str
        ));
        let spikes = self.spike_dates();
        out.push_str("Date         | Total Rows   | Benign Noise | Anomaly Hits | Status / Top Signals\n");
        out.push_str("-------------|--------------|--------------|--------------|----------------------------------\n");
        for (date, b) in &self.daily_buckets {
            let is_spike = spikes.iter().any(|d| d == date);
            let marker = if is_spike { "★ SPIKE" } else if b.anomaly_candidate_rows > 0 { "review" } else { "normal" };
            let mut top_hints: Vec<(&String, &u64)> = b.hints.iter().collect();
            top_hints.sort_by(|a, b| b.1.cmp(a.1));
            let hint_str = top_hints
                .into_iter()
                .take(3)
                .map(|(k, v)| format!("{k}:{v}"))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "{date:12} | {:12} | {:12} | {:12} | {marker} {hint_str}\n",
                b.total_rows, b.benign_noise_rows, b.anomaly_candidate_rows
            ));
        }
        if include_hourly && !self.hourly_buckets.is_empty() {
            out.push_str("\nHourly Breakdown (UTC):\n");
            out.push_str("Hour (UTC)       | Total Rows   | Anomaly Hits\n");
            out.push_str("-----------------|--------------|-------------\n");
            for (hr, b) in &self.hourly_buckets {
                if b.anomaly_candidate_rows > 0 || self.hourly_buckets.len() <= 48 {
                    out.push_str(&format!(
                        "{hr:16} | {:12} | {:12}\n",
                        b.total_rows, b.anomaly_candidate_rows
                    ));
                }
            }
        }
        out
    }
}

#[must_use]
pub fn compute_fingerprint(path: &Path) -> Option<SourceFileFingerprint> {
    let meta = fs::metadata(path).ok()?;
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some(SourceFileFingerprint {
        path: path.to_string_lossy().to_string(),
        size_bytes: meta.len(),
        mtime_secs,
    })
}

#[must_use]
pub fn default_sidecar_index_path(primary_input: &Path) -> PathBuf {
    if primary_input.is_dir() {
        primary_input.join(".fdai-idx.json")
    } else {
        let mut s = primary_input.as_os_str().to_os_string();
        s.push(".fdai-idx.json");
        PathBuf::from(s)
    }
}

#[must_use]
pub fn load_valid_sidecar_index(
    index_path: &Path,
    expected_fingerprints: &[SourceFileFingerprint],
) -> Option<LogInspectionIndex> {
    let raw = fs::read_to_string(index_path).ok()?;
    let parsed: LogInspectionIndex = serde_json::from_str(&raw).ok()?;
    if parsed.schema != LOG_INDEX_SCHEMA_VERSION {
        return None;
    }
    if parsed.fingerprints == expected_fingerprints {
        Some(parsed)
    } else {
        None
    }
}

pub fn save_sidecar_index(index_path: &Path, index: &LogInspectionIndex) -> Result<(), String> {
    let serialized = serde_json::to_string_pretty(index)
        .map_err(|e| format!("failed to serialize index cache: {e}"))?;
    fs::write(index_path, serialized).map_err(|e| format!("failed to write index cache: {e}"))
}
