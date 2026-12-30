// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Bounded-Memory Streaming Evaluators for Unbounded Multi-Hundred-GB Security Logs.
//!
//! Designed for local CLI & offline forensic streaming over millions/billions of records
//! without the 250,000-row in-memory batch cap of the browser attachment path.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde::{Deserialize, Serialize};

use super::entra_advanced_detectors::{
    is_ai_application_surface, is_ropc_protocol, is_single_factor_auth,
};
use super::entra_signin_detector::{
    classify_entra_error_code, haversine_km, EntraSignInDetectionSummary, EntraSignInErrorClass,
    EntraSignInRecord, CA_BLOCK_BURST_THRESHOLD, IMPOSSIBLE_TRAVEL_MAX_WINDOW_MS,
    IMPOSSIBLE_TRAVEL_MIN_KM, IMPOSSIBLE_TRAVEL_MIN_KMH, IP_SPRAY_DISTINCT_USER_THRESHOLD,
    MFA_FATIGUE_MIN_DENIALS, MFA_FATIGUE_WINDOW_MS, NAT_PROXY_MIN_SUCCESS_USERS,
    NAT_PROXY_SUCCESS_TO_FAIL_RATIO, POST_DENIAL_BREAKOUT_MIN_FAILS,
    POST_DENIAL_BREAKOUT_WINDOW_MS, USER_BRUTE_FORCE_FAILURE_THRESHOLD,
};
use super::offline_geoip::resolve_ip_offline;

pub mod extended_bridge;
pub mod m365_and_cross_plane;
pub mod m365_extended_rules;
pub mod sp_secret_and_advanced;
#[cfg(test)]
mod tests;
pub use extended_bridge::{
    classify_arm_high_risk_operation, parse_aoai_diagnostic_record_from_value,
    parse_mg_rbac_record_from_value, synthesize_extended_runtime_events,
};
pub use m365_and_cross_plane::{
    parse_arm_activity_record_from_value, StreamingCrossPlaneAggregator, StreamingCrossPlaneReport,
    StreamingM365AuditEvaluator, StreamingM365Report,
};
pub use sp_secret_and_advanced::SpSecretTrackingEntry;

/// Memory & window bounds controlling streaming log evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamingWindowBudget {
    pub max_tracked_actors: usize,
    pub max_tracked_ips: usize,
    pub max_signals: usize,
    pub max_forensic_items: usize,
    pub eviction_horizon_ms: i64,
    pub report_from_ms: Option<i64>,
    pub report_to_ms: Option<i64>,
}

impl Default for StreamingWindowBudget {
    fn default() -> Self {
        Self {
            max_tracked_actors: 65_536,
            max_tracked_ips: 65_536,
            max_signals: 4_096,
            max_forensic_items: 2_048,
            eviction_horizon_ms: 24 * 3_600 * 1_000,
            report_from_ms: None,
            report_to_ms: None,
        }
    }
}

impl StreamingWindowBudget {
    #[must_use]
    pub fn in_report_window(&self, ts_ms: i64) -> bool {
        if let Some(from) = self.report_from_ms {
            if ts_ms < from {
                return false;
            }
        }
        if let Some(to) = self.report_to_ms {
            if ts_ms > to {
                return false;
            }
        }
        true
    }
}

/// Detailed forensic evidence entry emitted by streaming evaluators.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForensicEvidenceItem {
    pub timestamp_ms: i64,
    pub plane: String,
    pub category: String,
    pub severity: String,
    pub score_x100: u32,
    pub actor: String,
    pub ip_address: String,
    pub country: String,
    pub user_agent: String,
    pub app_or_workload: String,
    pub target_resource: String,
    pub source_file: String,
    pub source_line: u64,
    pub detail: String,
}

fn is_high_risk_event_token(tok: &str) -> bool {
    matches!(
        tok,
        "maliciousipaddress"
            | "anonymizedipaddress"
            | "unlikelytravel"
            | "unfamiliarfeatures"
            | "passwordspray"
            | "leakedcredentials"
            | "verifiedthreatactorip"
            | "mcasimpossibletravel"
            | "tokenissueranomaly"
            | "anomaloustoken"
            | "investigationsuspiciousinboxmanipulationrules"
            | "suspiciousinboxforwarding"
            | "maliciousipaddressvalidcredentialsblockedip"
            | "nationstateip"
            | "aitm"
    )
}

#[derive(Clone, Debug)]
struct GeoStamp {
    ts_ms: i64,
    ip: String,
    lat: f64,
    lon: f64,
    country: String,
    device_id: String,
}

const MAX_DEDUP_EVENT_IDS: usize = 65_536;

/// Optional offline/operator IOC & Named Location blocklist matchers for streaming Entra evaluation.
#[derive(Clone, Debug, Default)]
pub struct EntraStreamingWatchlists {
    pub prior_ioc_ips: BTreeSet<String>,
    pub prior_ioc_actors: BTreeSet<String>,
    pub prior_ioc_apps: BTreeSet<String>,
    pub blocked_location_ips: BTreeSet<String>,
    pub corp_nat_ips: BTreeSet<String>,
}

const MAX_PER_ACTOR_NOISY_SAMPLES: u16 = 16;

/// Inserts a forensic item into a bounded severity/category-stratified reservoir so
/// high-frequency categories (e.g. legacy ROPC) can never starve Critical/High evidence.
pub(super) fn push_forensic_stratified(
    items: &mut Vec<ForensicEvidenceItem>,
    cap: usize,
    item: ForensicEvidenceItem,
) {
    if cap == 0 {
        return;
    }
    if items.len() < cap {
        items.push(item);
        return;
    }
    let mut cat_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for existing in items.iter() {
        *cat_counts.entry(existing.category.as_str()).or_insert(0) += 1;
    }
    let incoming_cat_count = cat_counts.get(item.category.as_str()).copied().unwrap_or(0);
    let dominant = cat_counts
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| a.0.cmp(b.0)))
        .map(|(&cat, &cnt)| (cat.to_string(), cnt));

    if let Some((dom_cat, dom_cnt)) = dominant {
        let should_rebalance = dom_cat != item.category
            && dom_cnt > 16
            && incoming_cat_count < (dom_cnt / 2).max(16);
        if should_rebalance {
            if let Some((evict_idx, _)) = items
                .iter()
                .enumerate()
                .filter(|(_, e)| e.category == dom_cat)
                .min_by_key(|(idx, e)| (e.score_x100, std::cmp::Reverse(*idx)))
            {
                items[evict_idx] = item;
                return;
            }
        }
    }
    if let Some((min_idx, min_item)) = items
        .iter()
        .enumerate()
        .min_by_key(|(idx, e)| (e.score_x100, std::cmp::Reverse(*idx)))
    {
        if item.score_x100 > min_item.score_x100 {
            items[min_idx] = item;
        }
    }
}

/// Inserts a security signal into a bounded severity-preserving reservoir.
pub(super) fn push_signal_stratified(
    signals: &mut Vec<SecurityActivitySignal>,
    cap: usize,
    sig: SecurityActivitySignal,
) {
    if cap == 0 {
        return;
    }
    if signals.len() < cap {
        signals.push(sig);
        return;
    }
    if let Some((min_idx, min_sig)) = signals
        .iter()
        .enumerate()
        .min_by_key(|(idx, s)| (s.anomaly_score_x100, std::cmp::Reverse(*idx)))
    {
        if sig.anomaly_score_x100 > min_sig.anomaly_score_x100 {
            signals[min_idx] = sig;
        }
    }
}

/// Retains top-K entries from an actor hit counter map to keep report payloads compact.
pub(super) fn retain_top_actor_hits(map: &mut BTreeMap<String, u64>, keep: usize) {
    if map.len() <= keep {
        return;
    }
    let mut pairs: Vec<(String, u64)> = std::mem::take(map).into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs.truncate(keep);
    for (k, v) in pairs {
        map.insert(k, v);
    }
}

#[derive(Clone, Debug, Default)]
struct StreamActorState {
    last_seen_ms: i64,
    last_access_seq: u64,
    cred_fail_ts: VecDeque<i64>,
    recent_success_ts: VecDeque<i64>,
    mfa_deny_ts: VecDeque<i64>,
    recent_geos: VecDeque<GeoStamp>,
    total_cred_fails: u64,
    total_ca_blocks: u64,
    total_success: u64,
    ropc_samples: u16,
    mfa_less_ai_samples: u16,
    high_risk_samples: u16,
    impossible_travel_samples: u16,
    is_anomalous: bool,
    emitted_bruteforce: bool,
    emitted_ca_burst: bool,
    emitted_mfa_fatigue: bool,
    emitted_mfa_fatigue_compromise: bool,
    emitted_impossible_travel: bool,
    emitted_breakout: bool,
}

#[derive(Clone, Debug, Default)]
struct StreamIpState {
    last_seen_ms: i64,
    last_access_seq: u64,
    failed_users: BTreeSet<String>,
    success_users: BTreeSet<String>,
    total_fails: u64,
    total_success: u64,
    is_anomalous: bool,
    sample_file: String,
    sample_line: u64,
    sample_country: String,
    sample_ua: String,
}

/// Result of streaming evaluation over arbitrarily large Entra ID Sign-in logs.
#[derive(Clone, Debug, Default)]
pub struct StreamingEntraReport {
    pub summary: EntraSignInDetectionSummary,
    pub signals: Vec<SecurityActivitySignal>,
    pub forensic_items: Vec<ForensicEvidenceItem>,
    pub category_totals: BTreeMap<String, u64>,
    pub actor_hit_totals: BTreeMap<String, u64>,
    pub total_rows_seen: u64,
    pub in_window_rows: u64,
    pub prewarm_rows: u64,
    pub evicted_actors: u64,
    pub evicted_ips: u64,
    pub suspicious_actors: BTreeSet<String>,
    pub suspicious_ips: BTreeSet<String>,
    pub compromised_actors: BTreeMap<String, i64>,
    pub retained_suspicious_records: Vec<EntraSignInRecord>,
    pub sp_secret_tracking: Vec<SpSecretTrackingEntry>,
}

/// Bounded-memory, sliding-window Entra ID Sign-in streaming detector.
pub struct StreamingEntraSignInEvaluator {
    budget: StreamingWindowBudget,
    summary: EntraSignInDetectionSummary,
    signals: Vec<SecurityActivitySignal>,
    forensic_items: Vec<ForensicEvidenceItem>,
    category_totals: BTreeMap<String, u64>,
    actor_hit_totals: BTreeMap<String, u64>,
    actors: BTreeMap<String, StreamActorState>,
    ips: BTreeMap<String, StreamIpState>,
    advanced: sp_secret_and_advanced::StreamingAdvancedEntraState,
    watchlists: EntraStreamingWatchlists,
    blocked_location_pre_ca_hits: usize,
    emitted_blocked_loc_pre_ca: bool,
    seen_event_ids: BTreeSet<String>,
    seen_event_order: VecDeque<String>,
    suspicious_actors: BTreeSet<String>,
    suspicious_ips: BTreeSet<String>,
    compromised_actors: BTreeMap<String, i64>,
    retained_suspicious_records: Vec<EntraSignInRecord>,
    total_rows_seen: u64,
    in_window_rows: u64,
    prewarm_rows: u64,
    evicted_actors: u64,
    evicted_ips: u64,
    max_ts_ms: i64,
    access_seq: u64,
    signal_seq: u64,
}

impl StreamingEntraSignInEvaluator {
    #[must_use]
    pub fn new(budget: StreamingWindowBudget) -> Self {
        Self {
            budget,
            summary: EntraSignInDetectionSummary::default(),
            signals: Vec::new(),
            forensic_items: Vec::new(),
            category_totals: BTreeMap::new(),
            actor_hit_totals: BTreeMap::new(),
            actors: BTreeMap::new(),
            ips: BTreeMap::new(),
            advanced: sp_secret_and_advanced::StreamingAdvancedEntraState::default(),
            watchlists: EntraStreamingWatchlists::default(),
            blocked_location_pre_ca_hits: 0,
            emitted_blocked_loc_pre_ca: false,
            seen_event_ids: BTreeSet::new(),
            seen_event_order: VecDeque::new(),
            suspicious_actors: BTreeSet::new(),
            suspicious_ips: BTreeSet::new(),
            compromised_actors: BTreeMap::new(),
            retained_suspicious_records: Vec::new(),
            total_rows_seen: 0,
            in_window_rows: 0,
            prewarm_rows: 0,
            evicted_actors: 0,
            evicted_ips: 0,
            max_ts_ms: i64::MIN,
            access_seq: 0,
            signal_seq: 0,
        }
    }

    fn record_category_and_actor(&mut self, category: &str, actor: &str) {
        *self
            .category_totals
            .entry(category.to_string())
            .or_insert(0) += 1;
        if !actor.trim().is_empty() && actor != "unknown-actor" {
            let entry_cap = self.budget.max_tracked_actors.max(256);
            if self.actor_hit_totals.contains_key(actor) || self.actor_hit_totals.len() < entry_cap
            {
                *self
                    .actor_hit_totals
                    .entry(actor.to_string())
                    .or_insert(0) += 1;
            }
        }
    }

    fn push_signal(&mut self, sig: SecurityActivitySignal) {
        push_signal_stratified(&mut self.signals, self.budget.max_signals, sig);
    }

    fn push_forensic(&mut self, item: ForensicEvidenceItem) {
        push_forensic_stratified(&mut self.forensic_items, self.budget.max_forensic_items, item);
    }

    fn retain_suspicious_record(&mut self, rec: &EntraSignInRecord) {
        if self.retained_suspicious_records.len() < 4_096 {
            self.retained_suspicious_records.push(rec.clone());
        }
    }

    fn next_sig_id(&mut self, prefix: &str) -> String {
        self.signal_seq = self.signal_seq.saturating_add(1);
        format!("{prefix}-{:06}", self.signal_seq)
    }

    fn evict_actors_if_needed(&mut self) {
        if self.actors.len() <= self.budget.max_tracked_actors {
            return;
        }
        // Pure LRU eviction by monotonic access_seq (anomalous actors protected) so out-of-order
        // multi-stream ZIP archives never prematurely evict earlier-dated streams.
        let target_drop = self
            .actors
            .len()
            .saturating_sub((self.budget.max_tracked_actors * 7) / 8);
        let mut candidates: Vec<(bool, u64, String)> = self
            .actors
            .iter()
            .map(|(k, st)| (st.is_anomalous, st.last_access_seq, k.clone()))
            .collect();
        candidates.sort_by_key(|(anom, seq, _)| (*anom, *seq));
        for (_, _, k) in candidates.into_iter().take(target_drop) {
            if self.actors.remove(&k).is_some() {
                self.evicted_actors = self.evicted_actors.saturating_add(1);
            }
        }
    }

    fn evict_ips_if_needed(&mut self) {
        if self.ips.len() <= self.budget.max_tracked_ips {
            return;
        }
        let target_drop = self
            .ips
            .len()
            .saturating_sub((self.budget.max_tracked_ips * 7) / 8);
        let mut candidates: Vec<(bool, usize, u64, String)> = self
            .ips
            .iter()
            .map(|(k, st)| (st.is_anomalous, st.failed_users.len(), st.last_access_seq, k.clone()))
            .collect();
        candidates.sort_by_key(|(anom, fu, seq, _)| (*anom, *fu, *seq));
        for (_, _, _, k) in candidates.into_iter().take(target_drop) {
            if self.ips.remove(&k).is_some() {
                self.evicted_ips = self.evicted_ips.saturating_add(1);
            }
        }
    }

    /// Configures optional prior-incident IOCs, Named Location blocked IPs, and corporate NAT IPs.
    pub fn set_watchlists(&mut self, watchlists: EntraStreamingWatchlists) {
        self.watchlists = watchlists;
    }

    fn is_duplicate_event_id(&mut self, event_id: &str) -> bool {
        let eid = event_id.trim();
        if eid.is_empty() {
            return false;
        }
        if self.seen_event_ids.contains(eid) {
            return true;
        }
        if self.seen_event_order.len() >= MAX_DEDUP_EVENT_IDS {
            if let Some(oldest) = self.seen_event_order.pop_front() {
                let _ = self.seen_event_ids.remove(&oldest);
            }
        }
        let owned = eid.to_string();
        self.seen_event_ids.insert(owned.clone());
        self.seen_event_order.push_back(owned);
        false
    }

    /// Stream one normalized Entra ID Sign-in record into the evaluator.
    pub fn push_record(&mut self, rec: &EntraSignInRecord, source_file: &str, source_line: u64) {
        if self.is_duplicate_event_id(&rec.event_id) {
            self.summary.duplicate_rows_skipped =
                self.summary.duplicate_rows_skipped.saturating_add(1);
            return;
        }
        self.total_rows_seen = self.total_rows_seen.saturating_add(1);
        if rec.timestamp_ms > self.max_ts_ms {
            self.max_ts_ms = rec.timestamp_ms;
        }
        let in_window = self.budget.in_report_window(rec.timestamp_ms);
        if in_window {
            self.in_window_rows = self.in_window_rows.saturating_add(1);
            self.summary.records_evaluated = self.summary.records_evaluated.saturating_add(1);
        } else {
            self.prewarm_rows = self.prewarm_rows.saturating_add(1);
        }

        let err_class = match rec.error_code {
            Some(code) => classify_entra_error_code(code),
            None if rec.explicit_failure => EntraSignInErrorClass::OtherFailure,
            None => EntraSignInErrorClass::Success,
        };

        let actor_key = if rec.user_principal_name.trim().is_empty() {
            String::from("unknown-actor")
        } else {
            rec.user_principal_name.trim().to_ascii_lowercase()
        };
        let ip_key = rec.ip_address.trim().to_string();
        let offline_geo = if !ip_key.is_empty()
            && (rec.country_or_region.trim().is_empty()
                || rec.latitude.is_none()
                || rec.longitude.is_none())
        {
            Some(resolve_ip_offline(&ip_key))
        } else {
            None
        };
        let country = if !rec.country_or_region.trim().is_empty() {
            rec.country_or_region.trim().to_string()
        } else {
            offline_geo
                .as_ref()
                .and_then(|g| g.country_code.clone())
                .unwrap_or_default()
        };

        let coords = match (rec.latitude, rec.longitude) {
            (Some(lat), Some(lon)) if lat.is_finite() && lon.is_finite() => Some((lat, lon)),
            _ => offline_geo
                .as_ref()
                .and_then(|g| match (g.lat, g.lon) {
                    (Some(lat), Some(lon)) if lat.is_finite() && lon.is_finite() => Some((lat, lon)),
                    _ => None,
                }),
        };

        let mut record_is_suspicious = false;

        if in_window {
            match err_class {
                EntraSignInErrorClass::Success => {
                    self.summary.success_count = self.summary.success_count.saturating_add(1);
                }
                EntraSignInErrorClass::CredentialOrLockout => {
                    self.summary.credential_failure_count =
                        self.summary.credential_failure_count.saturating_add(1);
                }
                EntraSignInErrorClass::MfaChallengeRequired => {
                    self.summary.mfa_challenge_required_count =
                        self.summary.mfa_challenge_required_count.saturating_add(1);
                }
                EntraSignInErrorClass::MfaDenied => {
                    self.summary.mfa_denied_count = self.summary.mfa_denied_count.saturating_add(1);
                }
                EntraSignInErrorClass::InvalidClientSecret => {
                    self.summary.invalid_client_secret_count =
                        self.summary.invalid_client_secret_count.saturating_add(1);
                    self.summary.sp_secret_replay_events =
                        self.summary.sp_secret_replay_events.saturating_add(1);
                }
                EntraSignInErrorClass::ExpiredClientSecret => {
                    self.summary.expired_client_secret_count =
                        self.summary.expired_client_secret_count.saturating_add(1);
                }
                EntraSignInErrorClass::InvalidClientCertificate => {
                    self.summary.invalid_client_cert_count =
                        self.summary.invalid_client_cert_count.saturating_add(1);
                }
                EntraSignInErrorClass::UnregisteredAppOrSp => {
                    self.summary.unregistered_app_probe_count =
                        self.summary.unregistered_app_probe_count.saturating_add(1);
                }
                EntraSignInErrorClass::ConditionalAccessBlocked => {
                    self.summary.ca_blocked_count = self.summary.ca_blocked_count.saturating_add(1);
                }
                EntraSignInErrorClass::BenignDeviceOrSessionNoise => {
                    self.summary.benign_noise_suppressed =
                        self.summary.benign_noise_suppressed.saturating_add(1);
                }
                EntraSignInErrorClass::OtherFailure => {}
            }
        }

        let risk_state_low = rec.risk_state.trim().to_ascii_lowercase();
        let risk_level_low = rec.risk_level_during_signin.trim().to_ascii_lowercase();
        let has_high_risk_tok = rec
            .risk_event_types
            .iter()
            .any(|t| is_high_risk_event_token(&t.to_ascii_lowercase()));
        let objective_compromise = err_class == EntraSignInErrorClass::Success
            && (is_ropc_protocol(rec)
                || super::entra_advanced_detectors::is_script_tool_user_agent(&rec.user_agent)
                || super::entra_advanced_detectors::is_cross_tenant_signin(rec));
        let risk_dismissed_compromise = risk_state_low == "dismissed" && objective_compromise;
        let is_high_risk = (risk_state_low == "atrisk"
            || risk_state_low == "confirmedcompromised"
            || risk_level_low == "high"
            || risk_level_low == "medium"
            || has_high_risk_tok)
            && risk_state_low != "remediated"
            && (risk_state_low != "dismissed" || objective_compromise);

        self.access_seq = self.access_seq.saturating_add(1);
        let cur_access_seq = self.access_seq;

        if in_window && objective_compromise && actor_key.contains('@') {
            let entry = self
                .compromised_actors
                .entry(actor_key.clone())
                .or_insert(rec.timestamp_ms);
            if rec.timestamp_ms > *entry {
                *entry = rec.timestamp_ms;
            }
        }

        if in_window && risk_dismissed_compromise {
            record_is_suspicious = true;
            self.summary.dismissed_risk_compromises =
                self.summary.dismissed_risk_compromises.saturating_add(1);
            self.record_category_and_actor("dismissed_risk_compromise", &actor_key);
            let sid = self.next_sig_id("entra-dismissed-risk-compromise");
            let detail = format!(
                "Objective compromise succeeded despite riskState=dismissed (proto={}, app={})",
                rec.authentication_protocol, rec.app_display_name
            );
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.app_display_name.clone(),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 965,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from("dismissed_risk_compromise"),
                severity: String::from("critical"),
                score_x100: 965,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: country.clone(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }

        // Prior IOC reappearance & Named Location blocked-IP bypass (C07 / C08)
        if in_window && !ip_key.is_empty() && !self.watchlists.corp_nat_ips.contains(&ip_key) {
            let ioc_ip_hit = self.watchlists.prior_ioc_ips.contains(&ip_key);
            let ioc_actor_hit = self.watchlists.prior_ioc_actors.contains(&actor_key);
            let app_low = rec.app_id.trim().to_ascii_lowercase();
            let ioc_app_hit =
                !app_low.is_empty() && self.watchlists.prior_ioc_apps.contains(&app_low);
            if ioc_ip_hit || ioc_actor_hit || ioc_app_hit {
                record_is_suspicious = true;
                self.summary.prior_ioc_hits = self.summary.prior_ioc_hits.saturating_add(1);
                let succeeded = err_class == EntraSignInErrorClass::Success;
                self.record_category_and_actor("prior_ioc_reappearance", &actor_key);
                let sid = self.next_sig_id("entra-prior-ioc");
                let score = if succeeded { 950 } else { 820 };
                let detail = format!(
                    "Prior incident IOC reappearance (ip_hit={ioc_ip_hit}, actor_hit={ioc_actor_hit}, app_hit={ioc_app_hit}, succeeded={succeeded})"
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.app_display_name.clone(),
                    kind: if succeeded {
                        ActivitySignalKind::RbacEscalation
                    } else {
                        ActivitySignalKind::DeniedProbeAttempt
                    },
                    anomaly_score_x100: score,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("entra_signin"),
                    category: String::from("prior_ioc_reappearance"),
                    severity: String::from(if succeeded { "critical" } else { "high" }),
                    score_x100: score,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: country.clone(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.app_display_name.clone(),
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if err_class == EntraSignInErrorClass::Success
                && self.watchlists.blocked_location_ips.contains(&ip_key)
            {
                record_is_suspicious = true;
                self.summary.blocked_location_bypasses =
                    self.summary.blocked_location_bypasses.saturating_add(1);
                self.record_category_and_actor("blocked_location_signin_bypass", &actor_key);
                let sid = self.next_sig_id("entra-blocked-loc-bypass");
                let detail = format!(
                    "Sign-in SUCCEEDED from Named Location blocked IP `{ip_key}` (ca=`{}`, app=`{}`)",
                    rec.conditional_access_status, rec.app_display_name
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: String::from("entra:named-location-blocklist"),
                    kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                    anomaly_score_x100: 955,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("entra_signin"),
                    category: String::from("blocked_location_signin_bypass"),
                    severity: String::from("critical"),
                    score_x100: 955,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: country.clone(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.app_display_name.clone(),
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            } else if err_class != EntraSignInErrorClass::Success
                && err_class != EntraSignInErrorClass::ConditionalAccessBlocked
                && self.watchlists.blocked_location_ips.contains(&ip_key)
            {
                self.blocked_location_pre_ca_hits =
                    self.blocked_location_pre_ca_hits.saturating_add(1);
                if self.blocked_location_pre_ca_hits >= 3 && !self.emitted_blocked_loc_pre_ca {
                    self.emitted_blocked_loc_pre_ca = true;
                    record_is_suspicious = true;
                    self.record_category_and_actor("blocked_location_pre_ca_spray", &actor_key);
                    let sid = self.next_sig_id("entra-blocked-loc-preca");
                    let detail = format!(
                        "Named Location blocked-IP pre-CA password spray/lockout exposure: {} attempts reached 1st-factor auth without CA block (latest ip=`{ip_key}`, err_class={err_class:?})",
                        self.blocked_location_pre_ca_hits
                    );
                    self.push_signal(SecurityActivitySignal {
                        signal_id: sid,
                        event_time_ms: rec.timestamp_ms,
                        actor_id: format!("ip:{ip_key}"),
                        target_node_id: String::from("entra:named-location-blocklist"),
                        kind: ActivitySignalKind::DeniedProbeAttempt,
                        anomaly_score_x100: 850,
                        detail: detail.clone(),
                    });
                    self.push_forensic(ForensicEvidenceItem {
                        timestamp_ms: rec.timestamp_ms,
                        plane: String::from("entra_signin"),
                        category: String::from("blocked_location_pre_ca_spray"),
                        severity: String::from("high"),
                        score_x100: 850,
                        actor: actor_key.clone(),
                        ip_address: ip_key.clone(),
                        country: country.clone(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.app_display_name.clone(),
                        target_resource: rec.resource_display_name.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail,
                    });
                }
            }
        }

        if is_high_risk && in_window {
            record_is_suspicious = true;
            self.summary.high_risk_events = self.summary.high_risk_events.saturating_add(1);
            let succeeded = err_class == EntraSignInErrorClass::Success;
            let cat = if succeeded {
                "high_risk_compromise"
            } else {
                "high_risk_signin"
            };
            if succeeded {
                self.summary.high_risk_compromises =
                    self.summary.high_risk_compromises.saturating_add(1);
            }
            self.record_category_and_actor(cat, &actor_key);
            let emit_sample = if succeeded {
                true
            } else {
                let st = self.actors.entry(actor_key.clone()).or_default();
                st.high_risk_samples = st.high_risk_samples.saturating_add(1);
                st.high_risk_samples <= MAX_PER_ACTOR_NOISY_SAMPLES
            };
            if emit_sample {
                let score = if succeeded { 950 } else { 780 };
                let sid = self.next_sig_id(if succeeded {
                    "entra-high-risk-compromise"
                } else {
                    "entra-high-risk"
                });
                let detail = format!(
                    "risk_state={} risk_level={} events=[{}] error_code={:?}",
                    rec.risk_state,
                    rec.risk_level_during_signin,
                    rec.risk_event_types.join(","),
                    rec.error_code
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: if rec.app_display_name.is_empty() {
                        String::from("entra:signin")
                    } else {
                        rec.app_display_name.clone()
                    },
                    kind: if succeeded {
                        ActivitySignalKind::RbacEscalation
                    } else {
                        ActivitySignalKind::DeniedProbeAttempt
                    },
                    anomaly_score_x100: score,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("entra_signin"),
                    category: String::from(cat),
                    severity: String::from(if succeeded { "critical" } else { "high" }),
                    score_x100: score,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: country.clone(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.app_display_name.clone(),
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
        }

        if in_window && err_class == EntraSignInErrorClass::Success {
            if is_ropc_protocol(rec) {
                record_is_suspicious = true;
                self.summary.ropc_bypass_events = self.summary.ropc_bypass_events.saturating_add(1);
                self.record_category_and_actor("ropc_bypass", &actor_key);
                let emit_sample = {
                    let st = self.actors.entry(actor_key.clone()).or_default();
                    st.ropc_samples = st.ropc_samples.saturating_add(1);
                    st.ropc_samples <= MAX_PER_ACTOR_NOISY_SAMPLES
                };
                if emit_sample {
                    let sid = self.next_sig_id("entra-ropc-bypass");
                    self.push_signal(SecurityActivitySignal {
                        signal_id: sid,
                        event_time_ms: rec.timestamp_ms,
                        actor_id: actor_key.clone(),
                        target_node_id: rec.app_display_name.clone(),
                        kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                        anomaly_score_x100: 820,
                        detail: format!(
                            "ROPC sign-in bypass via protocol={}",
                            rec.authentication_protocol
                        ),
                    });
                    self.push_forensic(ForensicEvidenceItem {
                        timestamp_ms: rec.timestamp_ms,
                        plane: String::from("entra_signin"),
                        category: String::from("ropc_bypass"),
                        severity: String::from("high"),
                        score_x100: 820,
                        actor: actor_key.clone(),
                        ip_address: ip_key.clone(),
                        country: country.clone(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.app_display_name.clone(),
                        target_resource: rec.resource_display_name.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail: format!("ROPC legacy auth bypass ({})", rec.authentication_protocol),
                    });
                }
            }
            if is_single_factor_auth(rec) && is_ai_application_surface(rec) {
                record_is_suspicious = true;
                self.summary.mfa_less_ai_app_events =
                    self.summary.mfa_less_ai_app_events.saturating_add(1);
                self.record_category_and_actor("mfa_less_ai_app", &actor_key);
                let emit_sample = {
                    let st = self.actors.entry(actor_key.clone()).or_default();
                    st.mfa_less_ai_samples = st.mfa_less_ai_samples.saturating_add(1);
                    st.mfa_less_ai_samples <= MAX_PER_ACTOR_NOISY_SAMPLES
                };
                if emit_sample {
                    let sid = self.next_sig_id("entra-mfaless-ai");
                    let detail = format!(
                        "Single-factor sign-in to AI surface app={} resource={}",
                        rec.app_display_name, rec.resource_display_name
                    );
                    self.push_signal(SecurityActivitySignal {
                        signal_id: sid,
                        event_time_ms: rec.timestamp_ms,
                        actor_id: actor_key.clone(),
                        target_node_id: rec.app_display_name.clone(),
                        kind: ActivitySignalKind::UnapprovedAiResourceCreated,
                        anomaly_score_x100: 760,
                        detail: detail.clone(),
                    });
                    self.push_forensic(ForensicEvidenceItem {
                        timestamp_ms: rec.timestamp_ms,
                        plane: String::from("entra_signin"),
                        category: String::from("mfa_less_ai_app"),
                        severity: String::from("medium"),
                        score_x100: 760,
                        actor: actor_key.clone(),
                        ip_address: ip_key.clone(),
                        country: country.clone(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.app_display_name.clone(),
                        target_resource: rec.resource_display_name.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail,
                    });
                }
            }
        }

        // A1..A8 & SP KeyId/Certificate tracking via dedicated SRP state machine
        let mut adv_events = Vec::new();
        self.advanced.observe(
            rec,
            err_class,
            &actor_key,
            &ip_key,
            &country,
            source_file,
            source_line,
            in_window,
            cur_access_seq,
            self.budget.max_tracked_actors,
            self.budget.max_tracked_ips,
            &mut self.summary,
            &mut adv_events,
        );
        for ev in adv_events {
            record_is_suspicious = true;
            self.record_category_and_actor(ev.category, &ev.actor);
            if ev.emit_sample {
                let sid = self.next_sig_id(ev.sig_prefix);
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: ev.timestamp_ms,
                    actor_id: ev.actor.clone(),
                    target_node_id: ev.app_or_workload.clone(),
                    kind: ev.kind,
                    anomaly_score_x100: ev.score_x100,
                    detail: ev.detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: ev.timestamp_ms,
                    plane: String::from("entra_signin"),
                    category: String::from(ev.category),
                    severity: String::from(ev.severity),
                    score_x100: ev.score_x100,
                    actor: ev.actor,
                    ip_address: ev.ip_address,
                    country: ev.country,
                    user_agent: ev.user_agent,
                    app_or_workload: ev.app_or_workload,
                    target_resource: ev.target_resource,
                    source_file: ev.source_file,
                    source_line: ev.source_line,
                    detail: ev.detail,
                });
            }
        }

        let mut emit_breakout = false;
        let mut emit_mfa_fatigue = false;
        let mut emit_mfa_fatigue_compromise = false;
        let mut emit_bruteforce = false;
        let mut emit_ca_burst = false;
        let mut impossible_travel_hit: Option<(String, String, f64, f64, bool)> = None;

        {
            let st = self.actors.entry(actor_key.clone()).or_default();
            st.last_access_seq = cur_access_seq;
            if rec.timestamp_ms > st.last_seen_ms {
                st.last_seen_ms = rec.timestamp_ms;
            }
            if record_is_suspicious {
                st.is_anomalous = true;
            }
            match err_class {
                EntraSignInErrorClass::CredentialOrLockout => {
                    st.total_cred_fails = st.total_cred_fails.saturating_add(1);
                    st.cred_fail_ts.push_back(rec.timestamp_ms);
                    while st.cred_fail_ts.len() > 64 {
                        let _ = st.cred_fail_ts.pop_front();
                    }
                    if in_window
                        && !st.emitted_bruteforce
                        && st.total_cred_fails >= USER_BRUTE_FORCE_FAILURE_THRESHOLD as u64
                    {
                        st.emitted_bruteforce = true;
                        st.is_anomalous = true;
                        emit_bruteforce = true;
                    }
                    // Order-invariant check for reverse-chronological portal exports where Success arrived first.
                    if !st.emitted_breakout && !st.recent_success_ts.is_empty() {
                        let triggered = st.recent_success_ts.iter().any(|&succ_ts| {
                            self.budget.in_report_window(succ_ts)
                                && succ_ts >= rec.timestamp_ms
                                && (succ_ts - rec.timestamp_ms) <= POST_DENIAL_BREAKOUT_WINDOW_MS
                                && st
                                    .cred_fail_ts
                                    .iter()
                                    .filter(|&&ft| {
                                        ft <= succ_ts
                                            && (succ_ts - ft) <= POST_DENIAL_BREAKOUT_WINDOW_MS
                                    })
                                    .count()
                                    >= POST_DENIAL_BREAKOUT_MIN_FAILS
                        });
                        if triggered {
                            st.emitted_breakout = true;
                            st.is_anomalous = true;
                            emit_breakout = true;
                        }
                    }
                }
                EntraSignInErrorClass::MfaDenied => {
                    st.mfa_deny_ts.push_back(rec.timestamp_ms);
                    while st.mfa_deny_ts.len() > 32 {
                        let _ = st.mfa_deny_ts.pop_front();
                    }
                    let recent_denies = st
                        .mfa_deny_ts
                        .iter()
                        .filter(|&&t| (rec.timestamp_ms - t).abs() <= MFA_FATIGUE_WINDOW_MS)
                        .count();
                    if in_window
                        && !st.emitted_mfa_fatigue
                        && recent_denies >= MFA_FATIGUE_MIN_DENIALS
                    {
                        st.emitted_mfa_fatigue = true;
                        st.is_anomalous = true;
                        emit_mfa_fatigue = true;
                    }
                    // A9 order-invariant: MFA fatigue followed by Success within 15m (reverse-chronological safe)
                    if !st.emitted_mfa_fatigue_compromise
                        && recent_denies >= MFA_FATIGUE_MIN_DENIALS
                        && st.recent_success_ts.iter().any(|&succ_ts| {
                            self.budget.in_report_window(succ_ts)
                                && succ_ts >= rec.timestamp_ms
                                && (succ_ts - rec.timestamp_ms) <= POST_DENIAL_BREAKOUT_WINDOW_MS
                        })
                    {
                        st.emitted_mfa_fatigue_compromise = true;
                        st.is_anomalous = true;
                        emit_mfa_fatigue_compromise = true;
                    }
                }
                EntraSignInErrorClass::ConditionalAccessBlocked => {
                    st.total_ca_blocks = st.total_ca_blocks.saturating_add(1);
                    if in_window
                        && !st.emitted_ca_burst
                        && st.total_ca_blocks >= CA_BLOCK_BURST_THRESHOLD as u64
                    {
                        st.emitted_ca_burst = true;
                        st.is_anomalous = true;
                        emit_ca_burst = true;
                    }
                }
                EntraSignInErrorClass::Success => {
                    st.total_success = st.total_success.saturating_add(1);
                    st.recent_success_ts.push_back(rec.timestamp_ms);
                    while st.recent_success_ts.len() > 16 {
                        let _ = st.recent_success_ts.pop_front();
                    }
                    let recent_fails = st
                        .cred_fail_ts
                        .iter()
                        .filter(|&&t| {
                            t <= rec.timestamp_ms
                                && (rec.timestamp_ms - t) <= POST_DENIAL_BREAKOUT_WINDOW_MS
                        })
                        .count();
                    if in_window
                        && !st.emitted_breakout
                        && recent_fails >= POST_DENIAL_BREAKOUT_MIN_FAILS
                    {
                        st.emitted_breakout = true;
                        st.is_anomalous = true;
                        emit_breakout = true;
                    }
                    // A9: MFA fatigue (>=3 denials) followed by sign-in success within 15m
                    let recent_mfa_denies = st
                        .mfa_deny_ts
                        .iter()
                        .filter(|&&t| {
                            t <= rec.timestamp_ms
                                && (rec.timestamp_ms - t) <= MFA_FATIGUE_WINDOW_MS
                        })
                        .count();
                    let recent_mfa_close = st.mfa_deny_ts.iter().any(|&t| {
                        t <= rec.timestamp_ms
                            && (rec.timestamp_ms - t) <= POST_DENIAL_BREAKOUT_WINDOW_MS
                    });
                    if in_window
                        && !st.emitted_mfa_fatigue_compromise
                        && recent_mfa_denies >= MFA_FATIGUE_MIN_DENIALS
                        && recent_mfa_close
                    {
                        st.emitted_mfa_fatigue_compromise = true;
                        st.is_anomalous = true;
                        emit_mfa_fatigue_compromise = true;
                    }
                    if let Some((lat, lon)) = coords {
                        let cur_dev = rec.device_id.trim().to_ascii_lowercase();
                        for prev in &st.recent_geos {
                            if prev.ip == ip_key || ip_key.is_empty() {
                                continue;
                            }
                            let dt_ms = (rec.timestamp_ms - prev.ts_ms).abs();
                            if dt_ms > IMPOSSIBLE_TRAVEL_MAX_WINDOW_MS {
                                continue;
                            }
                            let dist_km = haversine_km(prev.lat, prev.lon, lat, lon);
                            let hours = (dt_ms as f64 / 3_600_000.0).max(0.05);
                            let kmh = dist_km / hours;
                            if dist_km >= IMPOSSIBLE_TRAVEL_MIN_KM
                                && kmh >= IMPOSSIBLE_TRAVEL_MIN_KMH
                            {
                                if in_window {
                                    let same_dev =
                                        !cur_dev.is_empty() && prev.device_id == cur_dev;
                                    st.is_anomalous = true;
                                    impossible_travel_hit = Some((
                                        prev.country.clone(),
                                        country.clone(),
                                        dist_km,
                                        kmh,
                                        same_dev,
                                    ));
                                }
                                break;
                            }
                        }
                        st.recent_geos.push_back(GeoStamp {
                            ts_ms: rec.timestamp_ms,
                            ip: ip_key.clone(),
                            lat,
                            lon,
                            country: country.clone(),
                            device_id: cur_dev,
                        });
                        while st.recent_geos.len() > 12 {
                            let _ = st.recent_geos.pop_front();
                        }
                    }
                }
                _ => {}
            }
        }

        if emit_breakout {
            record_is_suspicious = true;
            self.summary.post_denial_breakout_users =
                self.summary.post_denial_breakout_users.saturating_add(1);
            self.record_category_and_actor("post_denial_breakout", &actor_key);
            let sid = self.next_sig_id("entra-post-denial-breakout");
            let detail = String::from(
                "Post-denial breakout: >=5 credential failures followed by sign-in success within 15m",
            );
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.app_display_name.clone(),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 930,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from("post_denial_breakout"),
                severity: String::from("critical"),
                score_x100: 930,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: country.clone(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if emit_mfa_fatigue {
            record_is_suspicious = true;
            self.summary.mfa_fatigue_users = self.summary.mfa_fatigue_users.saturating_add(1);
            self.record_category_and_actor("mfa_fatigue", &actor_key);
            let sid = self.next_sig_id("entra-mfa-fatigue");
            let detail = String::from("MFA fatigue burst: >=3 MFA denials (500121) within 30m");
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.app_display_name.clone(),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 870,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from("mfa_fatigue"),
                severity: String::from("high"),
                score_x100: 870,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: country.clone(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if emit_mfa_fatigue_compromise {
            record_is_suspicious = true;
            self.summary.mfa_fatigue_compromises =
                self.summary.mfa_fatigue_compromises.saturating_add(1);
            self.record_category_and_actor("mfa_fatigue_compromise", &actor_key);
            let sid = self.next_sig_id("entra-mfa-fatigue-compromise");
            let detail = String::from(
                "MFA fatigue compromise: >=3 MFA denials (500121) followed by successful sign-in within 15m",
            );
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.app_display_name.clone(),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 960,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from("mfa_fatigue_compromise"),
                severity: String::from("critical"),
                score_x100: 960,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: country.clone(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if emit_bruteforce {
            record_is_suspicious = true;
            self.summary.user_bruteforce_actors =
                self.summary.user_bruteforce_actors.saturating_add(1);
            self.record_category_and_actor("user_bruteforce", &actor_key);
            let sid = self.next_sig_id("entra-user-bruteforce");
            let detail =
                String::from("Sustained credential brute-force against single user (>=15 failures)");
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.app_display_name.clone(),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 810,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from("user_bruteforce"),
                severity: String::from("high"),
                score_x100: 810,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: country.clone(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if emit_ca_burst {
            record_is_suspicious = true;
            self.record_category_and_actor("ca_block_burst", &actor_key);
            let sid = self.next_sig_id("entra-ca-block-burst");
            let detail = String::from("Repeated Conditional Access blocks (>=5)");
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.app_display_name.clone(),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 710,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from("ca_block_burst"),
                severity: String::from("medium"),
                score_x100: 710,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: country.clone(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if let Some((from_c, to_c, dist_km, kmh, same_dev)) = impossible_travel_hit {
            record_is_suspicious = true;
            self.summary.impossible_travel_pairs =
                self.summary.impossible_travel_pairs.saturating_add(1);
            self.record_category_and_actor("impossible_travel", &actor_key);
            let emit_sample = if let Some(st) = self.actors.get_mut(&actor_key) {
                if !st.emitted_impossible_travel {
                    st.emitted_impossible_travel = true;
                    self.summary.impossible_travel_users =
                        self.summary.impossible_travel_users.saturating_add(1);
                }
                st.impossible_travel_samples = st.impossible_travel_samples.saturating_add(1);
                st.impossible_travel_samples <= MAX_PER_ACTOR_NOISY_SAMPLES
            } else {
                true
            };
            if emit_sample {
                let sid = self.next_sig_id("entra-impossible-travel");
                let (sev, score) = if same_dev {
                    ("low", 680_u32)
                } else {
                    ("critical", 900_u32)
                };
                let detail = format!(
                    "Impossible travel {from_c} -> {to_c}: {dist_km:.0} km (~{kmh:.0} km/h{})",
                    if same_dev { ", same_device_vpn_likely=true" } else { "" }
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.app_display_name.clone(),
                    kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                    anomaly_score_x100: score,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("entra_signin"),
                    category: String::from("impossible_travel"),
                    severity: String::from(sev),
                    score_x100: score,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: country.clone(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.app_display_name.clone(),
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
        }

        if !ip_key.is_empty() && in_window {
            let ip_st = self.ips.entry(ip_key.clone()).or_default();
            ip_st.last_access_seq = cur_access_seq;
            if rec.timestamp_ms > ip_st.last_seen_ms {
                ip_st.last_seen_ms = rec.timestamp_ms;
            }
            if ip_st.sample_file.is_empty() {
                ip_st.sample_file = source_file.to_string();
                ip_st.sample_line = source_line;
                ip_st.sample_country = country.clone();
                ip_st.sample_ua = rec.user_agent.clone();
            }
            match err_class {
                EntraSignInErrorClass::CredentialOrLockout => {
                    ip_st.total_fails = ip_st.total_fails.saturating_add(1);
                    if ip_st.failed_users.len() < 1_024 {
                        ip_st.failed_users.insert(actor_key.clone());
                    }
                    if ip_st.failed_users.len() >= IP_SPRAY_DISTINCT_USER_THRESHOLD {
                        ip_st.is_anomalous = true;
                    }
                }
                EntraSignInErrorClass::Success => {
                    ip_st.total_success = ip_st.total_success.saturating_add(1);
                    if ip_st.success_users.len() < 1_024 {
                        ip_st.success_users.insert(actor_key.clone());
                    }
                }
                _ => {}
            }
        }

        if record_is_suspicious {
            if self.suspicious_actors.len() < 4_096 {
                self.suspicious_actors.insert(actor_key);
            }
            if !ip_key.is_empty() && self.suspicious_ips.len() < 4_096 {
                self.suspicious_ips.insert(ip_key);
            }
            self.retain_suspicious_record(rec);
        }

        if self.total_rows_seen.is_multiple_of(4_096) {
            self.evict_actors_if_needed();
            self.evict_ips_if_needed();
        }
    }

    /// Finalize IP-fanout Password Spray evaluation (with NAT proxy dampening) and return report.
    #[must_use]
    pub fn finish(mut self) -> StreamingEntraReport {
        let ips_snapshot: Vec<(String, StreamIpState)> = self
            .ips
            .iter()
            .filter(|(_, st)| st.failed_users.len() >= IP_SPRAY_DISTINCT_USER_THRESHOLD)
            .map(|(k, st)| (k.clone(), st.clone()))
            .collect();

        for (ip, st) in ips_snapshot {
            let distinct_fail = st.failed_users.len();
            let distinct_succ = st.success_users.len();
            let is_corp_nat = distinct_succ >= NAT_PROXY_MIN_SUCCESS_USERS
                && distinct_succ >= distinct_fail.saturating_mul(NAT_PROXY_SUCCESS_TO_FAIL_RATIO)
                && distinct_fail < 100;
            if is_corp_nat {
                self.summary.nat_proxy_dampened_ips =
                    self.summary.nat_proxy_dampened_ips.saturating_add(1);
                continue;
            }
            self.summary.spray_ips_detected = self.summary.spray_ips_detected.saturating_add(1);
            let compromised_users: Vec<String> = st
                .failed_users
                .intersection(&st.success_users)
                .take(16)
                .cloned()
                .collect();
            let compromised = !compromised_users.is_empty();
            if compromised {
                self.summary.spray_ips_compromised =
                    self.summary.spray_ips_compromised.saturating_add(1);
                for u in &compromised_users {
                    if self.suspicious_actors.len() < 4_096 {
                        self.suspicious_actors.insert(u.clone());
                    }
                }
            }
            if self.suspicious_ips.len() < 4_096 {
                self.suspicious_ips.insert(ip.clone());
            }
            let score = if compromised { 960 } else { 840 };
            let sid = self.next_sig_id(if compromised {
                "entra-spray-compromise"
            } else {
                "entra-password-spray"
            });
            let detail = format!(
                "IP-fanout password spray: {distinct_fail} distinct failed users ({} total fails), compromised_users={}",
                st.total_fails,
                compromised_users.len()
            );
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: st.last_seen_ms,
                actor_id: compromised_users
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("ip:{ip}")),
                target_node_id: String::from("entra:signin"),
                kind: if compromised {
                    ActivitySignalKind::RbacEscalation
                } else {
                    ActivitySignalKind::DeniedProbeAttempt
                },
                anomaly_score_x100: score,
                detail: detail.clone(),
            });
            let spray_cat = if compromised {
                "password_spray_compromise"
            } else {
                "password_spray"
            };
            let spray_actor = compromised_users
                .first()
                .cloned()
                .unwrap_or_else(|| format!("{distinct_fail} distinct users"));
            self.record_category_and_actor(spray_cat, &spray_actor);
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: st.last_seen_ms,
                plane: String::from("entra_signin"),
                category: String::from(spray_cat),
                severity: String::from(if compromised { "critical" } else { "high" }),
                score_x100: score,
                actor: spray_actor,
                ip_address: ip,
                country: st.sample_country,
                user_agent: st.sample_ua,
                app_or_workload: String::from("Entra ID Sign-in"),
                target_resource: String::from("tenant-identity"),
                source_file: st.sample_file,
                source_line: st.sample_line,
                detail,
            });
        }

        let ip_counts: BTreeMap<String, (usize, usize)> = self
            .ips
            .iter()
            .map(|(ip, st)| (ip.clone(), (st.success_users.len(), st.failed_users.len())))
            .collect();
        let (final_adv_events, sp_secret_tracking) =
            self.advanced.finalize(&ip_counts, &mut self.summary);
        for ev in final_adv_events {
            self.record_category_and_actor(ev.category, &ev.actor);
            if !ev.actor.is_empty() && self.suspicious_actors.len() < 4_096 {
                self.suspicious_actors.insert(ev.actor.clone());
            }
            if !ev.ip_address.is_empty() && self.suspicious_ips.len() < 4_096 {
                self.suspicious_ips.insert(ev.ip_address.clone());
            }
            let sid = self.next_sig_id(ev.sig_prefix);
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: ev.timestamp_ms,
                actor_id: ev.actor.clone(),
                target_node_id: ev.app_or_workload.clone(),
                kind: ev.kind,
                anomaly_score_x100: ev.score_x100,
                detail: ev.detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: ev.timestamp_ms,
                plane: String::from("entra_signin"),
                category: String::from(ev.category),
                severity: String::from(ev.severity),
                score_x100: ev.score_x100,
                actor: ev.actor,
                ip_address: ev.ip_address,
                country: ev.country,
                user_agent: ev.user_agent,
                app_or_workload: ev.app_or_workload,
                target_resource: ev.target_resource,
                source_file: ev.source_file,
                source_line: ev.source_line,
                detail: ev.detail,
            });
        }

        retain_top_actor_hits(&mut self.actor_hit_totals, 256);

        StreamingEntraReport {
            summary: self.summary,
            signals: self.signals,
            forensic_items: self.forensic_items,
            category_totals: self.category_totals,
            actor_hit_totals: self.actor_hit_totals,
            total_rows_seen: self.total_rows_seen,
            in_window_rows: self.in_window_rows,
            prewarm_rows: self.prewarm_rows,
            evicted_actors: self.evicted_actors,
            evicted_ips: self.evicted_ips,
            suspicious_actors: self.suspicious_actors,
            suspicious_ips: self.suspicious_ips,
            compromised_actors: self.compromised_actors,
            retained_suspicious_records: self.retained_suspicious_records,
            sp_secret_tracking,
        }
    }
}
