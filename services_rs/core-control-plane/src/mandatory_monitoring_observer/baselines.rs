// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Rolling 14-day KST same-hour metric baselines (`pq-01` ②, `ex-10` usage) and learned identity
//! baselines (`ex-08` SP IPs, `al-04`/`al-19` caller IPs, `ex-09` Key Vault callers, `ex-10` AOAI
//! IPs/callers) for the Mandatory 35-Control observer.
//!
//! Evidence-governed: baselines are computed from PRIOR KST days only (the current window never
//! contaminates its own baseline) and report `sample_days`, so the engine abstains until
//! `policy.baseline_min_days` (default 14) days have been observed. Learned identity sets are merged
//! with policy seeds into an effective per-cycle policy and never replace operator-supplied seeds.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    kst_hour_of_day, AoaiUsageWindowSample, AppServiceTrafficSample, KeyVaultAccessSample,
    MandatoryArmEvent, MandatoryMonitoringPolicy, SpSignInSample, KST_OFFSET_MS,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};

pub const BASELINE_WINDOW_DAYS: i64 = 14;
pub const DAY_MS: i64 = 86_400_000;
pub const QUARTER_HOUR_MS: i64 = 15 * 60 * 1_000;
/// Room for 512 apps with three metrics and 128 AI accounts with two, each by hour of the day.
const MAX_BASELINE_SERIES: usize = 45_056;
const MAX_LEARNED_KEYS: usize = 4_096;
const MAX_LEARNED_VALUES_PER_KEY: usize = 256;

pub const METRIC_BYTES_SENT: &str = "BytesSent";
pub const METRIC_CPU_TIME_MS: &str = "CpuTimeMs";
pub const METRIC_APP_CONNECTIONS: &str = "AppConnections";
pub const METRIC_AOAI_TOKENS: &str = "AoaiTokens";
pub const METRIC_AOAI_REQUESTS: &str = "AoaiRequests";

/// KST calendar day index (days since 1970-01-01 KST) for a UTC epoch-ms timestamp.
#[must_use]
pub fn kst_day_index(utc_ms: i64) -> i64 {
    utc_ms.saturating_add(KST_OFFSET_MS).div_euclid(DAY_MS)
}

/// 15-minute quarter (0..=3) within the KST hour for a UTC epoch-ms timestamp.
#[must_use]
pub fn kst_quarter_of_hour(utc_ms: i64) -> u8 {
    (utc_ms
        .saturating_add(KST_OFFSET_MS)
        .rem_euclid(3_600_000)
        .div_euclid(QUARTER_HOUR_MS)) as u8
}

/// Aggregate of one KST day x hour for a metric series (idempotent per 15-minute quarter).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct DayHourBucket {
    pub sum: f64,
    pub samples: u32,
    pub quarters_mask: u8,
}

/// One series key: resource (lowercased) x metric x KST hour.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct BaselineSeriesKey {
    pub resource_id: String,
    pub metric: String,
    pub kst_hour: u8,
}

/// Rolling 14-day KST same-hour baseline store (persisted per series, see `persistence.rs`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KstHourBaselineStore {
    pub series: BTreeMap<BaselineSeriesKey, BTreeMap<i64, DayHourBucket>>,
    dirty: BTreeSet<BaselineSeriesKey>,
}

/// Same-hour baseline over prior KST days.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SameHourBaseline {
    pub avg: f64,
    pub sample_days: u16,
}

impl KstHourBaselineStore {
    fn key(resource_id: &str, metric: &str, at_ms: i64) -> BaselineSeriesKey {
        BaselineSeriesKey {
            resource_id: resource_id.trim().trim_end_matches('/').to_ascii_lowercase(),
            metric: metric.to_string(),
            kst_hour: kst_hour_of_day(at_ms),
        }
    }

    /// Same KST hour average over the prior `BASELINE_WINDOW_DAYS` days (excluding `at_ms`'s day).
    #[must_use]
    pub fn baseline_for(&self, resource_id: &str, metric: &str, at_ms: i64) -> SameHourBaseline {
        let key = Self::key(resource_id, metric, at_ms);
        let today = kst_day_index(at_ms);
        let Some(days) = self.series.get(&key) else {
            return SameHourBaseline::default();
        };
        let mut sum = 0.0_f64;
        let mut samples = 0_u64;
        let mut day_count = 0_u16;
        for (day, b) in days.range((today - BASELINE_WINDOW_DAYS)..today) {
            let _ = day;
            if b.samples > 0 {
                sum += b.sum;
                samples += u64::from(b.samples);
                day_count = day_count.saturating_add(1);
            }
        }
        if samples == 0 {
            return SameHourBaseline::default();
        }
        SameHourBaseline {
            avg: sum / samples as f64,
            sample_days: day_count,
        }
    }

    /// Folds one 15-minute window value into its KST day x hour bucket. Returns `false` when the
    /// quarter was already folded (idempotent re-runs) or the value is invalid.
    pub fn fold(&mut self, resource_id: &str, metric: &str, window_start_ms: i64, value: f64) -> bool {
        if !value.is_finite() || value < 0.0 || resource_id.trim().is_empty() {
            return false;
        }
        let key = Self::key(resource_id, metric, window_start_ms);
        if !self.series.contains_key(&key) && self.series.len() >= MAX_BASELINE_SERIES {
            return false;
        }
        let day = kst_day_index(window_start_ms);
        let quarter_bit = 1_u8 << kst_quarter_of_hour(window_start_ms);
        let days = self.series.entry(key.clone()).or_default();
        let bucket = days.entry(day).or_default();
        if bucket.quarters_mask & quarter_bit != 0 {
            return false;
        }
        bucket.quarters_mask |= quarter_bit;
        bucket.sum += value;
        bucket.samples = bucket.samples.saturating_add(1);
        // Keep today + 14 prior days only.
        let cutoff = day - BASELINE_WINDOW_DAYS;
        days.retain(|d, _| *d >= cutoff);
        self.dirty.insert(key);
        true
    }

    /// Drains series changed since the last call (for PostgreSQL upsert).
    pub fn take_dirty(&mut self) -> Vec<(BaselineSeriesKey, BTreeMap<i64, DayHourBucket>)> {
        let keys: Vec<BaselineSeriesKey> = std::mem::take(&mut self.dirty).into_iter().collect();
        keys.into_iter()
            .filter_map(|k| self.series.get(&k).cloned().map(|v| (k, v)))
            .collect()
    }

    /// Merges hydrated series (from PostgreSQL) without overwriting in-memory newer buckets.
    pub fn hydrate_series(&mut self, key: BaselineSeriesKey, days: BTreeMap<i64, DayHourBucket>) {
        let entry = self.series.entry(key).or_default();
        for (d, b) in days {
            entry.entry(d).or_insert(b);
        }
    }

    /// Fills `*_14d_avg` + `baseline_sample_days` from prior same-hour buckets, then folds the
    /// current window so it contributes to FUTURE baselines only.
    pub fn apply_and_fold_traffic(&mut self, sample: &mut AppServiceTrafficSample, fold_cpu_and_connections: bool) {
        let at = sample.timestamp_ms;
        let rid = sample.resource_id.clone();
        let b = self.baseline_for(&rid, METRIC_BYTES_SENT, at);
        let c = self.baseline_for(&rid, METRIC_CPU_TIME_MS, at);
        let n = self.baseline_for(&rid, METRIC_APP_CONNECTIONS, at);
        sample.bytes_sent_14d_avg = b.avg.round() as u64;
        sample.cpu_time_14d_avg_ms = c.avg.round() as u64;
        sample.app_connections_14d_avg = n.avg.round() as u64;
        // Conservative: the least-observed metric with any history bounds the evidence.
        let days: Vec<u16> = [b, c, n]
            .iter()
            .filter(|x| x.sample_days > 0)
            .map(|x| x.sample_days)
            .collect();
        sample.baseline_sample_days = days.into_iter().min().unwrap_or(0);
        self.fold(&rid, METRIC_BYTES_SENT, at, sample.bytes_sent as f64);
        if fold_cpu_and_connections {
            self.fold(&rid, METRIC_CPU_TIME_MS, at, sample.cpu_time_ms as f64);
            self.fold(&rid, METRIC_APP_CONNECTIONS, at, sample.app_connections as f64);
        }
    }

    /// Fills AOAI token/request baselines for a per-resource usage sample.
    pub fn apply_aoai(&self, sample: &mut AoaiUsageWindowSample) {
        let at = sample.timestamp_ms;
        let t = self.baseline_for(&sample.resource_id, METRIC_AOAI_TOKENS, at);
        let r = self.baseline_for(&sample.resource_id, METRIC_AOAI_REQUESTS, at);
        sample.baseline_tokens_avg = t.avg.round() as u64;
        sample.baseline_requests_avg = r.avg.round() as u64;
        sample.baseline_sample_days = t.sample_days.min(r.sample_days);
    }

    /// Adds a finished quarter of AOAI usage to the baselines of later days.
    pub fn fold_aoai(&mut self, sample: &AoaiUsageWindowSample) {
        let at = sample.timestamp_ms;
        self.fold(&sample.resource_id, METRIC_AOAI_TOKENS, at, sample.total_tokens as f64);
        self.fold(&sample.resource_id, METRIC_AOAI_REQUESTS, at, sample.total_requests as f64);
    }
}

/// Learned values for one key (actor / vault / AOAI resource).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct LearnedKeyEntry {
    pub first_seen_ms: i64,
    /// value (lowercased) -> last_seen_ms
    pub values: BTreeMap<String, i64>,
}

/// Rolling 14-day learned identity baselines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub struct LearnedIdentityBaselines {
    pub learning_started_ms: i64,
    pub actor_ips: BTreeMap<String, LearnedKeyEntry>,
    pub kv_callers: BTreeMap<String, LearnedKeyEntry>,
    pub aoai_ips: BTreeMap<String, LearnedKeyEntry>,
    pub aoai_callers: BTreeMap<String, LearnedKeyEntry>,
}

fn norm(s: &str) -> String {
    s.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// From this many addresses within the baseline on, another new one is nothing special.
const CHANGING_ADDRESSES: usize = 5;

fn is_meaningful_ip(ip: &str) -> bool {
    let t = ip.trim();
    !t.is_empty() && t != "0.0.0.0" && t != "::"
}

fn observe(map: &mut BTreeMap<String, LearnedKeyEntry>, key: &str, value: &str, ts_ms: i64) {
    let k = norm(key);
    let v = value.trim().to_ascii_lowercase();
    if k.is_empty() || v.is_empty() {
        return;
    }
    if !map.contains_key(&k) && map.len() >= MAX_LEARNED_KEYS {
        return;
    }
    let entry = map.entry(k).or_insert_with(|| LearnedKeyEntry {
        first_seen_ms: ts_ms,
        values: BTreeMap::new(),
    });
    entry.first_seen_ms = entry.first_seen_ms.min(ts_ms);
    if !entry.values.contains_key(&v) && entry.values.len() >= MAX_LEARNED_VALUES_PER_KEY {
        return;
    }
    let last = entry.values.entry(v).or_insert(ts_ms);
    *last = (*last).max(ts_ms);
}

fn sample_days(map: &BTreeMap<String, LearnedKeyEntry>, key: &str, now_ms: i64) -> u32 {
    map.get(&norm(key))
        .map(|e| (now_ms.saturating_sub(e.first_seen_ms)).max(0).div_euclid(DAY_MS) as u32)
        .unwrap_or(0)
}

fn merge_into(
    target: &mut BTreeMap<String, BTreeSet<String>>,
    learned: &BTreeMap<String, LearnedKeyEntry>,
) {
    for (k, entry) in learned {
        let set = target.entry(k.clone()).or_default();
        for v in entry.values.keys() {
            set.insert(v.clone());
        }
    }
}

impl LearnedIdentityBaselines {
    /// Folds the current cycle's observations AFTER evaluation (so a brand-new value is reported
    /// as new exactly once, then becomes part of the rolling baseline).
    pub fn observe_cycle(
        &mut self,
        now_ms: i64,
        arm_events: &[MandatoryArmEvent],
        sp_signins: &[SpSignInSample],
        kv: &[KeyVaultAccessSample],
        aoai: &[AoaiUsageWindowSample],
    ) {
        if self.learning_started_ms == 0 {
            self.learning_started_ms = now_ms;
        }
        for ev in arm_events {
            if is_meaningful_ip(&ev.caller_ip) {
                observe(&mut self.actor_ips, &ev.caller, &ev.caller_ip, ev.timestamp_ms);
            }
        }
        for sp in sp_signins {
            if is_meaningful_ip(&sp.source_ip) {
                observe(&mut self.actor_ips, &sp.sp_id, &sp.source_ip, sp.timestamp_ms);
            }
        }
        for s in kv {
            observe(&mut self.kv_callers, &s.vault_id, &s.caller, s.timestamp_ms);
        }
        for s in aoai {
            if is_meaningful_ip(&s.caller_ip) {
                observe(&mut self.aoai_ips, &s.resource_id, &s.caller_ip, s.timestamp_ms);
            }
            observe(&mut self.aoai_callers, &s.resource_id, &s.caller_identity, s.timestamp_ms);
        }
        self.prune(now_ms);
    }

    /// Drops values not seen in the rolling 14-day window.
    pub fn prune(&mut self, now_ms: i64) {
        let cutoff = now_ms.saturating_sub(BASELINE_WINDOW_DAYS * DAY_MS);
        for map in [
            &mut self.actor_ips,
            &mut self.kv_callers,
            &mut self.aoai_ips,
            &mut self.aoai_callers,
        ] {
            for entry in map.values_mut() {
                entry.values.retain(|_, last| *last >= cutoff);
            }
            map.retain(|_, e| !e.values.is_empty());
        }
    }

    /// Whether actor-IP learning has accumulated `min_days` of history (before that the learned
    /// actor map is NOT merged, because the engine treats any unseen actor as new once the map is
    /// non-empty).
    #[must_use]
    pub fn actor_ip_learning_mature(&self, now_ms: i64, min_days: u16) -> bool {
        self.learning_started_ms > 0
            && now_ms.saturating_sub(self.learning_started_ms) >= i64::from(min_days) * DAY_MS
    }

    /// Effective policy = operator seeds UNION learned 14-day sets.
    #[must_use]
    pub fn merge_into_policy(
        &self,
        policy: &MandatoryMonitoringPolicy,
        now_ms: i64,
    ) -> MandatoryMonitoringPolicy {
        let mut eff = policy.clone();
        if self.actor_ip_learning_mature(now_ms, policy.baseline_min_days) {
            merge_into(&mut eff.known_ips_by_actor, &self.actor_ips);
        }
        merge_into(&mut eff.known_kv_callers, &self.kv_callers);
        merge_into(&mut eff.known_aoai_ips, &self.aoai_ips);
        // Callers can start to be learned long after addresses; until then none of them is new.
        let min_ms = i64::from(policy.baseline_min_days) * DAY_MS;
        let is_seeded = |r: &str| policy.known_aoai_callers.keys().any(|k| norm(k) == r);
        let callers: BTreeMap<_, _> = self.aoai_callers.iter()
            .filter(|(r, e)| now_ms - e.first_seen_ms >= min_ms || is_seeded(r.as_str()))
            .map(|(r, e)| (r.clone(), e.clone()))
            .collect();
        merge_into(&mut eff.known_aoai_callers, &callers);
        eff
    }

    /// Sets `baseline_sample_days` on SP / KV / AOAI samples from learned history length.
    pub fn annotate_samples(
        &self,
        now_ms: i64,
        sp_signins: &mut [SpSignInSample],
        kv: &mut [KeyVaultAccessSample],
        aoai_per_caller: &mut [AoaiUsageWindowSample],
    ) {
        for sp in sp_signins {
            let d = sample_days(&self.actor_ips, &sp.sp_id, now_ms);
            sp.baseline_sample_days = sp.baseline_sample_days.max(d.min(u32::from(u16::MAX)) as u16);
            if let Some(known) = self.actor_ips.get(&norm(&sp.sp_id)) {
                sp.address_seen_before = known.values.contains_key(&sp.source_ip.trim().to_ascii_lowercase());
                sp.addresses_change = known.values.len() >= CHANGING_ADDRESSES;
            }
        }
        for s in kv {
            let d = sample_days(&self.kv_callers, &s.vault_id, now_ms);
            s.baseline_sample_days = Some(s.baseline_sample_days.unwrap_or(0).max(d));
        }
        for s in aoai_per_caller {
            let d = sample_days(&self.aoai_ips, &s.resource_id, now_ms)
                .max(sample_days(&self.aoai_callers, &s.resource_id, now_ms));
            s.baseline_sample_days = s.baseline_sample_days.max(d.min(u32::from(u16::MAX)) as u16);
        }
    }
}
