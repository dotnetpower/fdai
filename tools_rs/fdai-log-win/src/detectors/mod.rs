//! Unified streaming on-premises intrusion analysis engine orchestrating:
//! - Active Directory / ADCS detector + Advanced AD/Hybrid/ADCS/Coercion rules
//! - Windows Event Log / Sysmon / PowerShell / Defender / BitLocker detector
//! - Exchange Server / IIS / SharePoint / ViewState / Behavioral Webshell detector
//! - Linux (`auth.log`/`auditd`/`syslog`), Database (MSSQL/Postgres/MySQL/Oracle/Redis),
//!   Edge VPN/Firewall, ESXi/Hyper-V/Backup/SCCM/SMB/Vault/BMC/K8s detectors
//! - Zero-loss FDAI `threat_signature_engine` (all 241 OWASP/KEV/MITRE/Sigma/K8s/Cloud/OT/AI rules)
//! - FDAI `offline_geoip` (Impossible Travel), `unknown_vuln_discovery` (First-Seen 5-Tuple,
//!   Silent Disappearance, Multi-Layer Weak Signals, Off-Hours), NAT/Confounder suppression,
//!   C2 Beaconing/DNS Entropy, Offline IoC Matcher, Choke Point & SHA-256 Chain-of-Custody.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod active_directory;
mod collection_evidence;
pub mod endpoint_script_rules;
pub mod endpoint_techniques;
pub mod exchange;
pub mod fdai_bridge;
pub mod ioc_and_allowlist;
pub mod killchain;
pub mod onprem_infra;
pub mod ransomware_precursor;
pub mod win110_coverage;
pub mod windows_event;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::corroboration::{
    build_host_time_coverage, derive_missing_log_requests, record_host_time_coverage,
    CorroborationInput, HostCoverageAccum,
};
use crate::detectors::active_directory::{
    is_legitimate_dc_backup_ntds_access, ActiveDirectoryDetector,
};
use crate::detectors::exchange::ExchangeDetector;
use crate::detectors::fdai_bridge::{
    build_inspection_checklist, compute_choke_points, evaluate_fdai_signatures_full,
    FdaiBehavioralBridge,
};
use crate::detectors::ioc_and_allowlist::{NatProxyTracker, OfflineIocMatcher, OperatorAllowlist};
use crate::detectors::killchain::{
    build_entity_profiles, compute_breach_verdict, correlate_kill_chains,
};
use crate::detectors::onprem_infra::OnPremInfraDetector;
use crate::detectors::win110_coverage::Win110CoverageDetector;
use crate::detectors::windows_event::WindowsEventDetector;
use crate::model::{
    AttackAttribution, DailyBucket, FileCoverageEntry, ForensicFinding, LogDomain,
    OnPremAnalysisReport, OnPremEvent, RuleHitSummary, Severity,
};
use crate::reader::{
    compute_file_hashes_with_progress, expand_input_paths_tolerant, is_archive_path,
    stream_input_path_dedup, stream_input_path_dedup_with_progress, DedupIndex,
};
use crate::stats::ad_stats::AdAccessProfiler;
use crate::stats::beacon_entropy::BeaconAndEntropyTracker;
use crate::stats::web_stats::{HttpErrAccumulator, WebStatsAccumulator};
use crate::storyline::{build_incident_storylines, extract_actionable_iocs};
use crate::time_util::{
    unix_ms_to_iso_utc, unix_ms_to_offset_date_str, unix_ms_to_offset_iso,
};

pub const WIN_REPORT_SCHEMA_VERSION: &str = "fdai.log_win_dfir.v4";
const MAX_FORENSIC_TIMELINE_ITEMS: usize = 5_000;
const MAX_TRACKED_HOSTS: usize = 16_384;
const MAX_EVTX_DEDUP_RECORDS: usize = 250_000;
const MIN_CRITICAL_PER_RULE_QUOTA: usize = 40;
const MIN_OTHER_PER_RULE_QUOTA: usize = 15;
const PARALLEL_BUFFERED_FILE_LIMIT_BYTES: u64 = 32 * 1024 * 1024;

/// High-volume benign Windows OS telemetry events that carry zero command execution, HTTP traffic,
/// authentication failures, or credential access (e.g., Schannel TLS handshakes, WFP filter info,
/// and CryptoAPI key-file info). Skipping redundant 241-rule string scans on these preserves
/// bounded fast-path evidence while accelerating 500k+ EVTX analysis.
#[inline]
fn is_benign_high_vol_windows_telemetry(ev: &OnPremEvent) -> bool {
    let Some(eid) = ev.event_id else {
        return false;
    };
    if matches!(eid, 12..=14) && ev.channel.to_ascii_lowercase().contains("sysmon")
        && ev.target_object.to_ascii_lowercase().starts_with("hklm\\schema\\wcm://")
        && ev.command_line.is_empty() && ev.http_uri.is_empty() && ev.source_ip.is_empty() {
        let process = ev.process_name.to_ascii_lowercase();
        let root = process.split_once(':').map_or(process.as_str(), |(_, rest)| rest);
        let name = root.rsplit('\\').next().unwrap_or("");
        if (root.starts_with("\\windows\\system32\\") || root.starts_with("\\windows\\servicing\\"))
            && matches!(name, "poqexec.exe" | "trustedinstaller.exe" | "tiworker.exe" | "dism.exe" | "wusa.exe") {
            return true;
        }
    }
    if !ev.command_line.is_empty() || !ev.http_uri.is_empty() || !ev.source_ip.is_empty()
        || !ev.target_object.is_empty() || !ev.process_name.is_empty() || !ev.user_agent.is_empty()
        || !ev.actor.is_empty() {
        return false;
    }
    match eid {
        // Component servicing imports its configuration schema under `HKLM\Schema\wcm://`; those
        // keys mirror setting names such as AppInit_DLLs without configuring anything.
        12..=14 => false,
        36867 | 36868 | 36875 | 36880 => ev.provider.eq_ignore_ascii_case("Schannel"),
        5156 | 5447 | 5449 | 5058 | 5061 => {
            ev.channel.eq_ignore_ascii_case("Security")
        }
        _ => false,
    }
}

/// Configuration options for [`run_onprem_analysis`].
#[derive(Clone, Debug)]
pub struct AnalyzeOptions {
    pub inputs: Vec<PathBuf>,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub tz_offset_min: i32,
    pub tz_label: String,
    pub dc_hosts: Vec<String>,
    /// Explicit host/channel pairs that must have dated evidence in the analysis window.
    pub required_channels: Vec<(String, String)>,
    pub top_n: usize,
    pub max_timeline_rows: usize,
    pub ioc_file: Option<PathBuf>,
    pub allowlist_file: Option<PathBuf>,
    pub profile_file: Option<PathBuf>,
    pub analysis_round: u32,
    pub execution_plane: fdai_contracts::invariant_defense::ExecutionPlane,
    pub probe_results_file: Option<PathBuf>,
    pub quiet: bool,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        Self {
            inputs: Vec::new(),
            from_ms: None,
            to_ms: None,
            tz_offset_min: 0,
            tz_label: String::from("UTC"),
            dc_hosts: Vec::new(),
            required_channels: Vec::new(),
            top_n: 20,
            max_timeline_rows: MAX_FORENSIC_TIMELINE_ITEMS,
            ioc_file: None,
            allowlist_file: None,
            profile_file: None,
            analysis_round: 1,
            execution_plane: fdai_contracts::invariant_defense::ExecutionPlane::OnPremOfflineDfir,
            probe_results_file: None,
            quiet: false,
        }
    }
}

/// Stateful streaming intrusion & operational analyzer.
pub struct OnPremStreamingEngine {
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    tz_offset_min: i32,
    tz_label: String,
    analysis_round: u32,
    max_findings: usize,
    ad: ActiveDirectoryDetector,
    win: WindowsEventDetector,
    exch: ExchangeDetector,
    infra: OnPremInfraDetector,
    win110: Win110CoverageDetector,
    web_stats: WebStatsAccumulator,
    httperr_stats: HttpErrAccumulator,
    ad_profiler: AdAccessProfiler,
    beacon_entropy: BeaconAndEntropyTracker,
    fdai_bridge: FdaiBehavioralBridge,
    invariant_acc: crate::invariant_defense::OnPremInvariantAccumulator,
    ioc_matcher: OfflineIocMatcher,
    allowlist: OperatorAllowlist,
    nat_tracker: NatProxyTracker,
    total_events_seen: u64,
    in_window_events: u64,
    skipped_out_of_window: u64,
    parse_warnings: u64,
    total_findings: u64,
    critical_count: u64,
    high_count: u64,
    medium_count: u64,
    low_count: u64,
    skipped_files_count: usize,
    duplicate_files_skipped: usize,
    duplicate_events_skipped: u64,
    seen_evtx_records: BTreeSet<(String, String, u64, i64)>,
    rule_stored_counts: BTreeMap<String, usize>,
    recovery_warnings: Vec<String>,
    input_gaps: Vec<crate::integrity::IntegrityIssue>,
    missing_required_channels: BTreeSet<(String, String)>,
    dedup_cap_warned: bool,
    host_cap_warned: bool,
    finding_cap_warned: bool,
    domain_event_counts: BTreeMap<String, u64>,
    event_id_u32_counts: BTreeMap<u32, u64>,
    event_id_counts: BTreeMap<String, u64>,
    cached_day_bucket: i64,
    cached_date_key: String,
    host_event_counts: BTreeMap<String, u64>,
    host_time_accum: BTreeMap<String, HostCoverageAccum>,
    rule_summaries: BTreeMap<String, RuleHitSummary>,
    daily_buckets: BTreeMap<String, DailyBucket>,
    findings: Vec<ForensicFinding>,
    file_coverage: Vec<FileCoverageEntry>,
    integrity: crate::integrity::EvidenceIntegrityTracker,
}

impl OnPremStreamingEngine {
    #[must_use]
    pub fn new(from_ms: Option<i64>, to_ms: Option<i64>, max_findings: usize) -> Self {
        Self::with_config(from_ms, to_ms, max_findings, 0, "UTC", &[], 20)
    }

    #[must_use]
    pub fn with_config(
        from_ms: Option<i64>,
        to_ms: Option<i64>,
        max_findings: usize,
        tz_offset_min: i32,
        tz_label: &str,
        dc_hosts: &[String],
        top_n: usize,
    ) -> Self {
        Self {
            from_ms,
            to_ms,
            tz_offset_min,
            tz_label: tz_label.to_string(),
            analysis_round: 1,
            max_findings: max_findings.max(100),
            ad: ActiveDirectoryDetector::default(),
            win: WindowsEventDetector::default(),
            exch: ExchangeDetector::default(),
            infra: OnPremInfraDetector::default(),
            win110: Win110CoverageDetector::new(),
            web_stats: WebStatsAccumulator::new(tz_offset_min, top_n),
            httperr_stats: HttpErrAccumulator::new(tz_offset_min),
            ad_profiler: AdAccessProfiler::new(tz_offset_min, dc_hosts),
            beacon_entropy: BeaconAndEntropyTracker::default(),
            fdai_bridge: FdaiBehavioralBridge::new(tz_offset_min),
            invariant_acc: crate::invariant_defense::OnPremInvariantAccumulator::new(
                fdai_contracts::invariant_defense::ExecutionPlane::OnPremOfflineDfir,
                dc_hosts,
            ),
            ioc_matcher: OfflineIocMatcher::default(),
            allowlist: OperatorAllowlist::default(),
            nat_tracker: NatProxyTracker::default(),
            total_events_seen: 0,
            in_window_events: 0,
            skipped_out_of_window: 0,
            parse_warnings: 0,
            total_findings: 0,
            critical_count: 0,
            high_count: 0,
            medium_count: 0,
            low_count: 0,
            skipped_files_count: 0,
            duplicate_files_skipped: 0,
            duplicate_events_skipped: 0,
            seen_evtx_records: BTreeSet::new(),
            rule_stored_counts: BTreeMap::new(),
            recovery_warnings: Vec::new(),
            input_gaps: Vec::new(),
            missing_required_channels: BTreeSet::new(),
            dedup_cap_warned: false,
            host_cap_warned: false,
            finding_cap_warned: false,
            domain_event_counts: BTreeMap::new(),
            event_id_u32_counts: BTreeMap::new(),
            event_id_counts: BTreeMap::new(),
            cached_day_bucket: i64::MIN,
            cached_date_key: String::new(),
            host_event_counts: BTreeMap::new(),
            host_time_accum: BTreeMap::new(),
            rule_summaries: BTreeMap::new(),
            daily_buckets: BTreeMap::new(),
            findings: Vec::new(),
            file_coverage: Vec::new(),
            integrity: crate::integrity::EvidenceIntegrityTracker::default(),
        }
    }

    pub fn set_analysis_round(&mut self, round: u32) {
        self.analysis_round = round.max(1);
    }

    pub fn set_execution_plane(
        &mut self,
        plane: fdai_contracts::invariant_defense::ExecutionPlane,
    ) {
        self.invariant_acc.set_plane(plane);
    }

    pub fn set_probe_observations(
        &mut self,
        obs: Vec<fdai_contracts::invariant_defense::ProbeObservationResult>,
    ) {
        self.invariant_acc.set_probe_observations(obs);
    }

    pub fn set_ioc_matcher(&mut self, matcher: OfflineIocMatcher) {
        self.ioc_matcher = matcher;
    }

    pub fn set_allowlist(&mut self, allowlist: OperatorAllowlist) {
        self.allowlist = allowlist;
    }

    pub fn add_recovery_warning(&mut self, warning: String) {
        if self.recovery_warnings.len() < 512 {
            self.recovery_warnings.push(warning);
        }
    }

    #[must_use]
    pub fn total_findings(&self) -> u64 {
        self.total_findings
    }

    #[must_use]
    pub fn skipped_files_count(&self) -> usize {
        self.skipped_files_count
    }

    pub fn add_duplicate_file_skipped(&mut self) {
        self.duplicate_files_skipped = self.duplicate_files_skipped.saturating_add(1);
    }

    /// Feed a single normalized [`OnPremEvent`] through all applicable detectors & stats accumulators.
    pub fn ingest_event(&mut self, ev: &OnPremEvent) -> usize {
        // Integrity accounting sees every record, including duplicates and out-of-window ones.
        self.integrity.observe_event(ev);
        // Record-level EVTX deduplication safety net (prevents 2x counting across overlapping
        // rolling archives or .evtx + .evtx.gz/.tar pairs with identical EventRecordID).
        if let Some(rec_id) = ev.record_id {
            if rec_id > 0
                && ev.timestamp_ms > 0
                && !ev.channel.trim().is_empty()
                && !ev.computer.trim().is_empty()
            {
                let key = (
                    ev.computer.to_ascii_lowercase(),
                    ev.channel.to_ascii_lowercase(),
                    rec_id,
                    ev.timestamp_ms,
                );
                if self.seen_evtx_records.contains(&key) {
                    self.duplicate_events_skipped =
                        self.duplicate_events_skipped.saturating_add(1);
                    return 0;
                }
                if self.seen_evtx_records.len() < MAX_EVTX_DEDUP_RECORDS {
                    self.seen_evtx_records.insert(key);
                } else if !self.dedup_cap_warned {
                    self.dedup_cap_warned = true;
                    self.add_recovery_warning(format!("EVTX deduplication tracking cap ({MAX_EVTX_DEDUP_RECORDS}) reached; additional distinct records are not deduplicated."));
                }
            }
        }
        self.total_events_seen = self.total_events_seen.saturating_add(1);
        if !self.in_window(ev.timestamp_ms) {
            self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
            return 0;
        }
        self.in_window_events = self.in_window_events.saturating_add(1);
        if ev.timestamp_ms > 0 && !self.missing_required_channels.is_empty() {
            self.missing_required_channels.remove(&(
                ev.computer.trim().to_ascii_lowercase(),
                ev.channel.trim().to_ascii_lowercase(),
            ));
        }

        let domain = ev.domain.unwrap_or(LogDomain::GenericOnPrem);
        let dom_str = domain.as_str();
        if let Some(c) = self.domain_event_counts.get_mut(dom_str) {
            *c += 1;
        } else {
            self.domain_event_counts.insert(dom_str.to_string(), 1);
        }

        if let Some(eid) = ev.event_id {
            *self.event_id_u32_counts.entry(eid).or_insert(0) += 1;
        } else if domain == LogDomain::HttpErr && !ev.httperr_reason.is_empty() {
            let key = format!("HTTPERR {}", ev.httperr_reason);
            *self.event_id_counts.entry(key).or_insert(0) += 1;
        } else if let Some(st) = ev.http_status {
            let key = format!("HTTP {st}");
            *self.event_id_counts.entry(key).or_insert(0) += 1;
        }

        if !ev.computer.trim().is_empty() && (self.host_event_counts.len() < MAX_TRACKED_HOSTS || self.host_event_counts.contains_key(&ev.computer)) {
            if let Some(c) = self.host_event_counts.get_mut(&ev.computer) {
                *c += 1;
            } else {
                self.host_event_counts.insert(ev.computer.clone(), 1);
            }
            record_host_time_coverage(
                &mut self.host_time_accum,
                &ev.computer,
                domain,
                ev.timestamp_ms,
            );
        } else if !ev.computer.trim().is_empty() && !self.host_cap_warned {
            self.host_cap_warned = true;
            self.add_recovery_warning(format!("Host tracking cap ({MAX_TRACKED_HOSTS}) reached; additional distinct hosts are not included in host coverage."));
        }

        let date_key = if ev.timestamp_ms > 0 {
            let shifted = ev
                .timestamp_ms
                .saturating_add(i64::from(self.tz_offset_min) * 60_000);
            let day_num = shifted.div_euclid(86_400_000);
            if day_num != self.cached_day_bucket {
                self.cached_day_bucket = day_num;
                self.cached_date_key = unix_ms_to_offset_date_str(ev.timestamp_ms, self.tz_offset_min);
            }
            self.cached_date_key.as_str()
        } else {
            "unknown"
        };
        let bucket = if let Some(b) = self.daily_buckets.get_mut(date_key) {
            b
        } else {
            let owned = date_key.to_string();
            self.daily_buckets
                .entry(owned.clone())
                .or_insert_with(|| DailyBucket {
                    date_utc: owned,
                    ..DailyBucket::default()
                })
        };
        bucket.total_events += 1;
        match domain {
            LogDomain::ActiveDirectory => bucket.ad_events += 1,
            LogDomain::ExchangeServer => bucket.exchange_events += 1,
            LogDomain::WindowsEvent => bucket.windows_events += 1,
            LogDomain::IisW3c => bucket.iis_events += 1,
            LogDomain::HttpErr => bucket.httperr_events += 1,
            LogDomain::LinuxSystem => bucket.linux_events += 1,
            LogDomain::DatabaseAudit => bucket.db_events += 1,
            LogDomain::EdgeNetworkVpn => bucket.network_events += 1,
            LogDomain::VirtualizationBackup | LogDomain::ContainerCiCd => bucket.infra_events += 1,
            LogDomain::GenericOnPrem => {}
        }

        // Fast-path for high-volume benign Windows TLS/WFP/Crypto telemetry events that carry no
        // command lines, HTTP requests, auth failures, or credential access (e.g., Schannel
        // 36867/36868/36875/36880 TLS handshakes, WFP 5156/5447/5449, Crypto 5058/5061).
        if is_benign_high_vol_windows_telemetry(ev) {
            return 0;
        }

        // Single-pass operational, NAT-proxy & behavioral analytics
        self.web_stats.ingest(ev);
        self.nat_tracker.observe(ev);

        let mut emitted: Vec<ForensicFinding> = Vec::new();
        self.httperr_stats.ingest(ev, &mut emitted);
        self.ad_profiler.ingest(ev, &mut emitted);
        self.ad.evaluate(ev, &mut emitted);
        self.win.evaluate(ev, &mut emitted);
        self.exch.evaluate(ev, &mut emitted);
        self.infra.evaluate(ev, domain, &mut emitted);
        self.win110.process(ev, &mut emitted);
        self.beacon_entropy.ingest(ev, &mut emitted);
        self.ioc_matcher.evaluate(ev, domain, &mut emitted);

        // Zero-loss full evaluation of ALL 241 FDAI `threat_signature_engine` rules + Base64 decoding
        // (no 20-keyword filter, no `emitted.is_empty()` short-circuit, multi-match preserved).
        evaluate_fdai_signatures_full(ev, domain, &mut emitted);

        // Deduplicate overlapping NTDS/ShadowCopy rules on the same event and suppress benign DC self-backup.
        let has_shadowcopy_019 = emitted.iter().any(|f| f.rule_id == "AD-SHADOWCOPY-019");
        let has_sigma_ntds = emitted.iter().any(|f| f.rule_id == "SIGMA-AD-NTDS-004");
        let is_benign_dc_backup = is_legitimate_dc_backup_ntds_access(ev)
            || self
                .allowlist
                .is_authorized_backup(ev.effective_actor(), &ev.process_name);
        // Only allocate lowercase text when SIGMA-AD-NTDS-004 actually fired on this event.
        if has_sigma_ntds || (is_benign_dc_backup && has_shadowcopy_019) {
            let mentions_ntds = if has_sigma_ntds && !has_shadowcopy_019 && !is_benign_dc_backup {
                let hay = format!("{} {}", ev.command_line, ev.raw_excerpt).to_ascii_lowercase();
                hay.contains("ntds") || hay.contains("ifm")
            } else {
                false
            };
            let ntds_registry_mention = ev.is_sysmon() && matches!(ev.event_id, Some(12..=14));
            let omit_ntds_signature =
                has_shadowcopy_019 || is_benign_dc_backup || !mentions_ntds || ntds_registry_mention;
            if omit_ntds_signature {
                emitted.retain(|f| {
                    if f.rule_id == "SIGMA-AD-NTDS-004" {
                        return false;
                    }
                    if is_benign_dc_backup && f.rule_id == "AD-SHADOWCOPY-019" {
                        return false;
                    }
                    true
                });
            }
        }

        // Apply operator allowlist & NAT-proxy false-positive suppression on non-Critical spray alerts.
        let ua = ev.user_agent.as_str();
        emitted.retain(|f| {
            if self.allowlist.should_suppress(f, ua) {
                return false;
            }
            if f.severity < Severity::Critical
                && matches!(
                    f.rule_id.as_str(),
                    "AD-SPRAY-006"
                        | "EXCH-SPRAY-HARVEST-006"
                        | "EDGE-VPN-SPRAY-001"
                        | "LIN-SSH-BRUTE-001"
                )
                && self.nat_tracker.is_likely_shared_nat_proxy(&f.source_ip)
            {
                return false;
            }
            true
        });

        // Feed FDAI GeoIP + unknown_vuln_discovery behavioral bridge + Invariant Defense core
        self.fdai_bridge.observe_event(ev, domain, &emitted);
        self.invariant_acc.observe_event(ev, is_benign_dc_backup);

        let count = emitted.len();
        if count > 0 {
            let owned_date = date_key.to_string();
            for f in emitted {
                self.record_finding(f, &owned_date);
            }
        }
        count
    }

    fn in_window(&self, ts_ms: i64) -> bool {
        if ts_ms <= 0 {
            // Retain undated lines only if no explicit date filter was requested.
            return self.from_ms.is_none() && self.to_ms.is_none();
        }
        if let Some(from) = self.from_ms {
            if ts_ms < from {
                return false;
            }
        }
        if let Some(to) = self.to_ms {
            if ts_ms > to {
                return false;
            }
        }
        true
    }

    fn record_finding(&mut self, f: ForensicFinding, date_key: &str) {
        self.total_findings = self.total_findings.saturating_add(1);
        match f.severity {
            Severity::Critical => self.critical_count += 1,
            Severity::High => self.high_count += 1,
            Severity::Medium => self.medium_count += 1,
            Severity::Low => self.low_count += 1,
        }

        if let Some(bucket) = self.daily_buckets.get_mut(date_key) {
            match f.severity {
                Severity::Critical => bucket.critical_findings += 1,
                Severity::High => bucket.high_findings += 1,
                Severity::Medium => bucket.medium_findings += 1,
                Severity::Low => {}
            }
            *bucket.top_rules.entry(f.rule_id.clone()).or_insert(0) += 1;
        }

        let summary = self
            .rule_summaries
            .entry(f.rule_id.clone())
            .or_insert_with(|| RuleHitSummary {
                rule_id: f.rule_id.clone(),
                domain: Some(f.domain),
                severity: Some(f.severity),
                count: 0,
                first_seen_ms: f.timestamp_ms,
                last_seen_ms: f.timestamp_ms,
                ..RuleHitSummary::default()
            });
        summary.count += 1;
        if let Some(prev) = summary.severity {
            if f.severity > prev {
                summary.severity = Some(f.severity);
            }
        }
        if f.timestamp_ms > 0 {
            if summary.first_seen_ms == 0 || f.timestamp_ms < summary.first_seen_ms {
                summary.first_seen_ms = f.timestamp_ms;
            }
            if f.timestamp_ms > summary.last_seen_ms {
                summary.last_seen_ms = f.timestamp_ms;
            }
        }
        if !f.host.is_empty() && summary.sample_hosts.len() < 12 {
            summary.sample_hosts.insert(f.host.clone());
        }
        if !f.actor.is_empty() && summary.sample_actors.len() < 12 {
            summary.sample_actors.insert(f.actor.clone());
        }
        if !f.source_ip.is_empty() && summary.sample_ips.len() < 12 {
            summary.sample_ips.insert(f.source_ip.clone());
        }
        if !f.target.is_empty() && summary.sample_targets.len() < 8 {
            summary.sample_targets.insert(f.target.clone());
        }
        if summary.sample_evidence.len() < 5 {
            if let Some(ev_sample) = &f.sample_evidence {
                let is_distinct = !summary.sample_evidence.iter().any(|prev| {
                    prev.host == ev_sample.host
                        && prev.actor == ev_sample.actor
                        && prev.source_ip == ev_sample.source_ip
                        && prev.target_object == ev_sample.target_object
                        && prev.event_id == ev_sample.event_id
                        && prev.access_mask == ev_sample.access_mask
                        && prev.guid == ev_sample.guid
                        && prev.status_code == ev_sample.status_code
                });
                if is_distinct || summary.sample_evidence.is_empty() {
                    summary.sample_evidence.push(ev_sample.clone());
                }
            }
        }

        // Stratified per-rule & severity-guaranteed reservoir:
        // Exact totals remain in `total_findings` / `rule_summaries`, while `findings` guarantees
        // every distinct rule (especially rare Critical/High rules like Zerologon, DCSync, Ransom Spike,
        // Priv Group, DC RDP, Pre-Ransomware) keeps a dedicated quota and is NEVER evicted by a noisy rule.
        let rule_quota = if f.severity == Severity::Critical {
            MIN_CRITICAL_PER_RULE_QUOTA
        } else {
            MIN_OTHER_PER_RULE_QUOTA
        };
        let cur_rule_stored = self
            .rule_stored_counts
            .get(&f.rule_id)
            .copied()
            .unwrap_or(0);

        if self.findings.len() < self.max_findings {
            *self.rule_stored_counts.entry(f.rule_id.clone()).or_insert(0) += 1;
            self.findings.push(f);
        } else {
            if !self.finding_cap_warned {
                self.finding_cap_warned = true;
                self.add_recovery_warning(format!("Finding timeline cap ({}) reached; totals and per-rule summaries remain complete, but some details are omitted.", self.max_findings));
            }
            let needs_quota_slot = cur_rule_stored < rule_quota;
            if needs_quota_slot || f.severity >= Severity::High {
                // Find the most over-quota victim rule (prefer lowest severity first, then largest excess above quota).
                let mut best_victim_idx: Option<usize> = None;
                let mut best_victim_key: (u8, usize) = (u8::MAX, 0);
                for (idx, existing) in self.findings.iter().enumerate() {
                    if existing.rule_id == f.rule_id {
                        continue;
                    }
                    let ex_quota = if existing.severity == Severity::Critical {
                        MIN_CRITICAL_PER_RULE_QUOTA
                    } else {
                        MIN_OTHER_PER_RULE_QUOTA
                    };
                    let ex_count = self
                        .rule_stored_counts
                        .get(&existing.rule_id)
                        .copied()
                        .unwrap_or(0);
                    let excess = ex_count.saturating_sub(ex_quota);
                    if excess == 0 && existing.severity >= f.severity {
                        continue;
                    }
                    let sev_rank = match existing.severity {
                        Severity::Low => 0,
                        Severity::Medium => 1,
                        Severity::High => 2,
                        Severity::Critical => 3,
                    };
                    // Higher priority to evict: lower severity first, then larger excess above quota.
                    let is_better = best_victim_idx.is_none()
                        || sev_rank < best_victim_key.0
                        || (sev_rank == best_victim_key.0 && excess > best_victim_key.1);
                    if is_better {
                        best_victim_idx = Some(idx);
                        best_victim_key = (sev_rank, excess);
                    }
                }
                if let Some(evict_idx) = best_victim_idx {
                    let old_rule = self.findings[evict_idx].rule_id.clone();
                    if let Some(c) = self.rule_stored_counts.get_mut(&old_rule) {
                        *c = c.saturating_sub(1);
                    }
                    *self.rule_stored_counts.entry(f.rule_id.clone()).or_insert(0) += 1;
                    self.findings[evict_idx] = f;
                }
            }
        }
    }

    pub fn add_evtx_integrity(&mut self, path: &str, integrity: crate::evtx_parser::EvtxIntegrity) {
        self.integrity.add_evtx_file(path, integrity);
    }

    pub fn add_file_coverage(&mut self, entry: FileCoverageEntry) {
        self.parse_warnings = self.parse_warnings.saturating_add(entry.parse_warnings);
        if entry.status == "skipped" {
            self.skipped_files_count = self.skipped_files_count.saturating_add(1);
        }
        self.file_coverage.push(entry);
    }

    /// Finalize streaming state, run kill-chain correlation, FDAI behavioral engines, Choke Points,
    /// full inspection checklist, and return report.
    #[must_use]
    pub fn finalize(mut self, elapsed_ms: u64) -> OnPremAnalysisReport {
        // Materialize integer EventID counters into display keys once at finalize time.
        for (eid, cnt) in std::mem::take(&mut self.event_id_u32_counts) {
            *self
                .event_id_counts
                .entry(format!("EventID {eid}"))
                .or_insert(0) += cnt;
        }

        // Flush any deferred Windows Event findings (e.g., un-reapplied SYSTEM Event 4719
        // audit-policy removals that were NOT followed by a GPO/MDM re-enable).
        let mut deferred_findings = Vec::new();
        self.win.finalize(&mut deferred_findings);
        for f in deferred_findings {
            let dk = if f.timestamp_ms > 0 {
                unix_ms_to_offset_date_str(f.timestamp_ms, self.tz_offset_min)
            } else {
                String::from("undated")
            };
            self.record_finding(f, &dk);
        }

        self.findings.sort_by(|a, b| {
            a.timestamp_ms
                .cmp(&b.timestamp_ms)
                .then_with(|| b.severity.cmp(&a.severity))
        });

        let kill_chains = correlate_kill_chains(&self.findings);
        let (host_profiles, actor_profiles, ip_profiles) =
            build_entity_profiles(&self.findings, &self.host_event_counts);

        let attack_attributions: Vec<AttackAttribution> = self
            .findings
            .iter()
            .map(|f| AttackAttribution {
                timestamp_ms: f.timestamp_ms,
                timestamp_display: if f.timestamp_ms > 0 {
                    unix_ms_to_offset_iso(f.timestamp_ms, self.tz_offset_min)
                } else {
                    String::from("unknown")
                },
                severity: f.severity,
                rule_id: f.rule_id.clone(),
                domain: f.domain,
                mitre_id: f.mitre_id.clone(),
                actor: f.actor.clone(),
                target_account: f.target_account.clone(),
                source_ip: f.source_ip.clone(),
                source_host: f.source_host.clone(),
                proxy_ip: f.proxy_ip.clone(),
                target_server: f.host.clone(),
                method: f.method.clone(),
                outcome: f.outcome.clone(),
                target_detail: f.target.clone(),
                explanation_en: f.evidence_summary_en.clone(),
                explanation_ko: f.evidence_summary_ko.clone(),
                source_file: f.source_file.clone(),
                source_pointer: f.source_pointer.clone(),
            })
            .collect();

        let beacon_anomalies = self.beacon_entropy.finalize_beacons();
        let (geo_anomalies, behavioral_anomalies) = self.fdai_bridge.finalize(beacon_anomalies);
        let choke_points = compute_choke_points(&self.findings, &kill_chains);

        let ad_stats = self.ad_profiler.finalize(&self.findings);
        let web_stats = self.web_stats.finalize();
        let httperr_stats = self.httperr_stats.finalize();

        let mut rule_summaries: Vec<RuleHitSummary> = self.rule_summaries.into_values().collect();
        rule_summaries.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then_with(|| b.count.cmp(&a.count))
                .then_with(|| a.rule_id.cmp(&b.rule_id))
        });

        let daily_buckets: Vec<DailyBucket> = self.daily_buckets.into_values().collect();
        let detected_log_gaps = detect_log_gaps(
            &daily_buckets,
            self.win.anti_forensics_detected,
            &self.integrity.host_day_gaps(),
            self.integrity.has_host_days(),
        );

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        let host_time_coverage =
            build_host_time_coverage(&self.host_time_accum, now_ms, self.tz_offset_min);
        let incident_storylines =
            build_incident_storylines(&self.findings, &kill_chains, self.tz_offset_min);
        let extracted_iocs =
            extract_actionable_iocs(&self.findings, &web_stats, self.tz_offset_min);
        let missing_log_requests = derive_missing_log_requests(&CorroborationInput {
            findings: &self.findings,
            attack_attributions: &attack_attributions,
            kill_chains: &kill_chains,
            domain_event_counts: &self.domain_event_counts,
            event_id_counts: &self.event_id_counts,
            file_coverage: &self.file_coverage,
            host_time_coverage: &host_time_coverage,
            detected_log_gaps: &detected_log_gaps,
            web_stats: &web_stats,
            httperr_stats: &httperr_stats,
            ad_stats: &ad_stats,
            anti_forensics_detected: self.win.anti_forensics_detected,
        });

        let inspection_checklist = build_inspection_checklist(
            &self.domain_event_counts,
            &rule_summaries,
            &geo_anomalies,
            &behavioral_anomalies,
            missing_log_requests.len() as u64,
            incident_storylines.len() as u64,
            self.in_window_events,
        );

        let base_verdict = compute_breach_verdict(
            self.critical_count,
            self.high_count,
            self.medium_count,
            &kill_chains,
            self.win.anti_forensics_detected,
        );

        let mut evidence_integrity = self.integrity.finalize();
        for (host, channel) in self.missing_required_channels {
            let mut issue = collection_evidence::gap(
                "INT-REQUIRED-CHANNEL",
                1,
                "No dated events from this required host and channel were observed in the selected window.",
                "선택한 기간에 이 필수 호스트와 채널에서 시각을 확인할 수 있는 이벤트가 관측되지 않았습니다.",
            );
            issue.host = host;
            issue.channel = channel;
            self.input_gaps.push(issue);
        }
        if self.in_window_events == 0 {
            self.input_gaps.push(collection_evidence::gap(
                "INT-NO-EVENTS", 0,
                "No events were recovered in the selected scope and time range.",
                "선택한 범위와 기간에 복구한 이벤트가 없습니다.",
            ));
        }
        if self.skipped_files_count > 0 {
            self.input_gaps.push(collection_evidence::gap(
                "INT-INPUT-SKIPPED", self.skipped_files_count as u64,
                "One or more inputs could not be read. Review the input coverage and recovery warnings.",
                "읽지 못한 입력이 있습니다. 입력 범위와 복구 경고를 확인하세요.",
            ));
        }
        let untracked_file_activity = self.infra.untracked_file_activity();
        if untracked_file_activity > 0 {
            self.input_gaps.push(collection_evidence::gap(
                "INT-FILE-ACTIVITY", untracked_file_activity,
                "Some file activity could not be correlated because of late arrival, missing identity or time, or the tracking limit.",
                "역순 도착, 식별자 또는 시각 누락, 추적 한도로 인해 일부 파일 활동을 연결하지 못했습니다.",
            ));
        }
        let mut detected_log_gaps = detected_log_gaps;
        for issue in evidence_integrity
            .issues
            .iter()
            .filter(|i| i.severity >= crate::model::Severity::Medium)
        {
            detected_log_gaps.push(format!("[{}] {}", issue.issue_id, issue.detail_en));
        }

        let ontology_inference = crate::ontology_inference::run_ontology_inference(
            &crate::ontology_inference::OntologyInput {
                findings: &self.findings,
                kill_chains: &kill_chains,
                geo_anomalies: &geo_anomalies,
                behavioral_anomalies: &behavioral_anomalies,
                missing_log_requests: &missing_log_requests,
                file_coverage: &self.file_coverage,
                detected_log_gaps: &detected_log_gaps,
                ad_stats: &ad_stats,
                web_stats: &web_stats,
                httperr_stats: &httperr_stats,
                anti_forensics_detected: self.win.anti_forensics_detected,
                tz_offset_min: self.tz_offset_min,
                base_verdict,
            },
        );
        let unobserved_layers: Vec<(String, String)> = ontology_inference
            .telemetry_pillars
            .iter()
            .filter(|p| p.status == "missing")
            .map(|p| (p.label_en.clone(), p.label_ko.clone()))
            .collect();
        evidence_integrity.apply_coverage(
            ontology_inference.telemetry_completeness_pct,
            &unobserved_layers,
        );
        evidence_integrity.apply_input_gaps(self.input_gaps);
        let invariant_defense = self.invariant_acc.finalize(&host_time_coverage);

        let mut verdict = ontology_inference.calibrated_verdict.unwrap_or(base_verdict);
        if invariant_defense.confirmed_attack_count > 0
            && verdict == crate::model::BreachVerdict::NoMajorIndicators
        {
            verdict = crate::model::BreachVerdict::LikelyCompromised;
        }
        if evidence_integrity.level == crate::integrity::EvidenceSufficiency::Insufficient
            && verdict == crate::model::BreachVerdict::NoMajorIndicators
        {
            verdict = crate::model::BreachVerdict::InsufficientEvidence;
        }

        OnPremAnalysisReport {
            schema: String::from(WIN_REPORT_SCHEMA_VERSION),
            tool_version: String::from(env!("CARGO_PKG_VERSION")),
            generated_at_utc: unix_ms_to_iso_utc(now_ms),
            analysis_round: self.analysis_round,
            tz_label: self.tz_label,
            tz_offset_minutes: self.tz_offset_min,
            from_utc: self.from_ms.map(unix_ms_to_iso_utc),
            to_utc: self.to_ms.map(unix_ms_to_iso_utc),
            verdict,
            elapsed_ms,
            files_scanned: self.file_coverage.len(),
            skipped_files_count: self.skipped_files_count,
            duplicate_files_skipped: self.duplicate_files_skipped,
            duplicate_events_skipped: self.duplicate_events_skipped,
            total_events_seen: self.total_events_seen,
            in_window_events: self.in_window_events,
            skipped_out_of_window: self.skipped_out_of_window,
            parse_warnings: self.parse_warnings,
            total_findings: self.total_findings,
            critical_count: self.critical_count,
            high_count: self.high_count,
            medium_count: self.medium_count,
            low_count: self.low_count,
            anti_forensics_detected: self.win.anti_forensics_detected,
            domain_event_counts: self.domain_event_counts,
            event_id_counts: self.event_id_counts,
            rule_summaries,
            kill_chains,
            findings: self.findings,
            attack_attributions,
            host_profiles,
            actor_profiles,
            ip_profiles,
            daily_buckets,
            file_coverage: self.file_coverage,
            detected_log_gaps,
            recovery_warnings: self.recovery_warnings,
            geo_anomalies,
            behavioral_anomalies,
            choke_points,
            inspection_checklist,
            missing_log_requests,
            incident_storylines,
            extracted_iocs,
            host_time_coverage,
            ontology_inference,
            evidence_integrity,
            invariant_defense,
            ad_stats,
            web_stats,
            httperr_stats,
        }
    }
}

/// Run end-to-end fault-tolerant streaming analysis across all input paths.
/// NEVER stops on individual unreadable files, corrupt archives, bad encodings, or unexpected parser panics.
struct FileStreamMeta<'a> {
    last_domain: LogDomain,
    file_events: u64,
    file_findings: u64,
    min_ts: Option<i64>,
    max_ts: Option<i64>,
    sha256_hex: &'a str,
    file_size_bytes: u64,
}

fn record_stream_summaries(
    engine: &mut OnPremStreamingEngine,
    streams: Vec<crate::reader::StreamSummary>,
    meta: &FileStreamMeta<'_>,
) {
    for s in streams {
        if let Some(integrity) = s.evtx_integrity.clone() {
            engine.add_evtx_integrity(&s.entry_id, integrity);
        }
        if s.deduplicated {
            engine.add_duplicate_file_skipped();
            engine.add_file_coverage(FileCoverageEntry {
                path: s.entry_id,
                format: s.format,
                detected_version: s.detected_version,
                domain: String::from("deduplicated"),
                events_seen: 0,
                findings_emitted: 0,
                min_ts_ms: None,
                max_ts_ms: None,
                parse_warnings: 0,
                recognized_headers: 0,
                unmapped_headers: Vec::new(),
                timestamp_parse_pct: 0.0,
                proxy_header_detected: false,
                sha256_hex: meta.sha256_hex.to_string(),
                file_size_bytes: meta.file_size_bytes,
                status: String::from("deduplicated"),
                error_note: String::from(
                    "Automatic deduplication: identical archive member already analyzed",
                ),
            });
            continue;
        }
        let ts_pct = if s.events_seen > 0 {
            (s.timestamps_parsed as f64 * 100.0) / (s.events_seen as f64)
        } else {
            0.0
        };
        let status = if s.parse_warnings > 0 {
            String::from("partial")
        } else {
            String::from("ok")
        };
        let note = if s.parse_warnings == 0 {
            String::new()
        } else if s.evtx_integrity.is_some() {
            format!(
                "{} EVTX record parsing warning(s); see evidence integrity for record loss",
                s.parse_warnings
            )
        } else {
            format!("{} malformed record(s) safely skipped", s.parse_warnings)
        };
        engine.add_file_coverage(FileCoverageEntry {
            path: s.entry_id,
            format: s.format,
            detected_version: s.detected_version,
            domain: meta.last_domain.as_str().to_string(),
            events_seen: s.events_seen,
            findings_emitted: meta.file_findings,
            min_ts_ms: meta.min_ts,
            max_ts_ms: meta.max_ts,
            parse_warnings: s.parse_warnings,
            recognized_headers: s.recognized_headers,
            unmapped_headers: s.unmapped_headers,
            timestamp_parse_pct: ts_pct,
            proxy_header_detected: s.proxy_header_detected,
            sha256_hex: meta.sha256_hex.to_string(),
            file_size_bytes: meta.file_size_bytes,
            status,
            error_note: note,
        });
    }
}

fn record_file_error(
    engine: &mut OnPremStreamingEngine,
    path: &std::path::Path,
    meta: &FileStreamMeta<'_>,
    err: String,
    is_panic: bool,
) {
    let warn_msg = if is_panic {
        format!(
            "recovered from unexpected parser panic on `{}` (file safely skipped)",
            path.display()
        )
    } else {
        format!("skipped `{}`: {err}", path.display())
    };
    engine.add_recovery_warning(warn_msg.clone());
    engine.add_file_coverage(FileCoverageEntry {
        path: path.display().to_string(),
        format: if is_panic {
            String::from("recovered_panic")
        } else {
            String::from("unreadable")
        },
        detected_version: if is_panic {
            String::from("Skipped (Panic Isolated)")
        } else {
            String::from("Skipped (Safe Recovery)")
        },
        domain: String::from("skipped"),
        events_seen: meta.file_events,
        findings_emitted: meta.file_findings,
        min_ts_ms: meta.min_ts,
        max_ts_ms: meta.max_ts,
        parse_warnings: 1,
        recognized_headers: 0,
        unmapped_headers: Vec::new(),
        timestamp_parse_pct: 0.0,
        proxy_header_detected: false,
        sha256_hex: meta.sha256_hex.to_string(),
        file_size_bytes: meta.file_size_bytes,
        status: String::from("skipped"),
        error_note: if is_panic { warn_msg } else { err },
    });
}

pub fn run_onprem_analysis(opts: &AnalyzeOptions) -> Result<OnPremAnalysisReport, String> {
    let ui = crate::cli_ui::Palette::auto();
    let started = Instant::now();
    if opts.required_channels.len() > 512 {
        return Err(String::from("at most 512 required host and channel pairs are supported"));
    }
    let mut required_channels = BTreeSet::new();
    for (host, channel) in &opts.required_channels {
        let host = host.trim();
        let channel = channel.trim();
        if matches!(host, "" | "-") || matches!(channel, "" | "-")
            || [host, channel].iter().any(|value| value.len() > 255 || value.chars().any(char::is_control))
        {
            return Err(String::from("required host and channel must be nonempty, at most 255 bytes, and contain no control characters"));
        }
        required_channels.insert((host.to_ascii_lowercase(), channel.to_ascii_lowercase()));
    }
    let (mut files, expand_warnings) = expand_input_paths_tolerant(&opts.inputs);
    let mut input_gaps = Vec::new();
    files.retain(|path| !collection_evidence::consume_sidecar(path, &mut input_gaps));
    if !expand_warnings.is_empty() {
        input_gaps.push(collection_evidence::gap(
            "INT-INPUT-EXPAND", expand_warnings.len() as u64,
            "One or more requested paths could not be enumerated. Review the recovery warnings.",
            "열거할 수 없는 요청 경로가 있습니다. 복구 경고를 확인하세요.",
        ));
    }
    if files.is_empty() {
        if let Some(first_warn) = expand_warnings.first() {
            return Err(first_warn.clone());
        }
        return Err(String::from("no readable log files found in input paths"));
    }

    // Sort uncompressed files BEFORE compressed archives (`.zip`, `.tar.gz`, `.gz`) so extracted
    // `.evtx` files register their CRC32+size before sibling `.evtx.zip` archives are visited.
    files.sort_by(|a, b| is_archive_path(a).cmp(&is_archive_path(b)).then_with(|| a.cmp(b)));

    let mut combined_allowlist = OperatorAllowlist::default();
    let mut startup_warnings = expand_warnings;
    if let Some(al_path) = &opts.allowlist_file {
        match OperatorAllowlist::load_from_path(al_path) {
            Ok(a) => combined_allowlist.merge(a),
            Err(e) => startup_warnings.push(e),
        }
    }
    if let Some(prof_path) = &opts.profile_file {
        match OperatorAllowlist::load_from_path(prof_path) {
            Ok(p) => combined_allowlist.merge(p),
            Err(e) => startup_warnings.push(e),
        }
    }
    let mut merged_dc_hosts = opts.dc_hosts.clone();
    for dc in &combined_allowlist.dc_hosts {
        if !merged_dc_hosts.iter().any(|x| x.eq_ignore_ascii_case(dc)) {
            merged_dc_hosts.push(dc.clone());
        }
    }

    let mut engine = OnPremStreamingEngine::with_config(
        opts.from_ms,
        opts.to_ms,
        opts.max_timeline_rows,
        opts.tz_offset_min,
        &opts.tz_label,
        &merged_dc_hosts,
        opts.top_n,
    );
    engine.input_gaps = input_gaps;
    engine.missing_required_channels = required_channels;
    engine.set_analysis_round(opts.analysis_round);
    engine.set_execution_plane(opts.execution_plane);
    if let Some(probe_path) = opts.probe_results_file.as_deref() {
        let raw = std::fs::read_to_string(probe_path)
            .map_err(|e| format!("failed to read --ingest-probe-result `{}`: {e}", probe_path.display()))?;
        let obs: Vec<fdai_contracts::invariant_defense::ProbeObservationResult> =
            serde_json::from_str(&raw).map_err(|e| {
                format!(
                    "failed to parse probe observation results JSON `{}`: {e}",
                    probe_path.display()
                )
            })?;
        engine.set_probe_observations(obs);
    }
    engine.set_allowlist(combined_allowlist);

    for w in startup_warnings {
        if !opts.quiet {
            eprintln!("  {} {w}", ui.med("[주의]"));
        }
        engine.add_recovery_warning(w);
    }

    if let Some(ioc_path) = &opts.ioc_file {
        match OfflineIocMatcher::load_from_path(ioc_path) {
            Ok(m) => engine.set_ioc_matcher(m),
            Err(e) => {
                if !opts.quiet {
                    eprintln!("  {} {e}", ui.med("[주의]"));
                }
                engine.add_recovery_warning(e);
            }
        }
    }

    let total_files = files.len();
    let total_input_bytes: u64 = files
        .iter()
        .filter(|p| p.as_os_str() != "-")
        .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
        .sum();
    if !opts.quiet {
        let size_note = if total_input_bytes > 0 {
            format!(" ({})", crate::cli_ui::format_bytes(total_input_bytes))
        } else {
            String::new()
        };
        eprintln!(
            "\n{} {}",
            ui.step("[1/4]"),
            ui.bold(&format!("총 {total_files}개 로그 파일{size_note} 스트리밍 분석 시작"))
        );
    }

    // Parallel SHA-256 + CRC32 pre-hashing with 1 MiB buffers and live byte-throughput progress
    // (capped to 2 concurrent readers on large multi-GB inputs to avoid SSD/HDD seek thrashing).
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 6))
        .unwrap_or(2);
    let hash_workers = if total_input_bytes >= 256 * 1024 * 1024 {
        workers.min(2)
    } else {
        workers
    };
    let hash_started = Instant::now();
    let hashed_bytes = AtomicU64::new(0);
    let hash_done = AtomicBool::new(false);
    let show_hash_progress = !opts.quiet && total_input_bytes >= 16 * 1024 * 1024;
    let file_hashes: Vec<(String, u32, u64)> = {
        let mut results: Vec<(String, u32, u64)> = vec![(String::new(), 0, 0); total_files];
        let effective_workers = hash_workers.min(total_files.max(1));
        let chunk_sz = total_files.div_ceil(effective_workers);
        std::thread::scope(|s| {
            let progress_handle = if show_hash_progress {
                let ui_copy = ui;
                let hb = &hashed_bytes;
                let hd = &hash_done;
                Some(s.spawn(move || {
                    loop {
                        let done_bytes = hb.load(Ordering::Relaxed).min(total_input_bytes);
                        let pct = if total_input_bytes > 0 {
                            (done_bytes as f64 * 100.0) / (total_input_bytes as f64)
                        } else {
                            100.0
                        };
                        let elapsed = hash_started.elapsed().as_secs_f64().max(0.05);
                        let mb_per_s = (done_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
                        eprint!(
                            "\r  {}  {} {}   ",
                            ui_copy.render_percent_bar(pct, "[ 해시  ]"),
                            ui_copy.accent("무결성 SHA-256 계산 중"),
                            ui_copy.muted(&format!(
                                "{} / {} · {:.0} MB/s · {}s",
                                crate::cli_ui::format_bytes(done_bytes),
                                crate::cli_ui::format_bytes(total_input_bytes),
                                mb_per_s,
                                hash_started.elapsed().as_secs()
                            )),
                        );
                        let _ = std::io::stderr().flush();
                        if hd.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }))
            } else {
                None
            };

            let mut handles = Vec::new();
            for (chunk_idx, res_chunk) in results.chunks_mut(chunk_sz).enumerate() {
                let start = chunk_idx * chunk_sz;
                let path_slice = &files[start..start + res_chunk.len()];
                let hb = &hashed_bytes;
                handles.push(s.spawn(move || {
                    for (slot, p) in res_chunk.iter_mut().zip(path_slice.iter()) {
                        *slot = compute_file_hashes_with_progress(p, Some(hb));
                    }
                }));
            }
            for h in handles {
                let _ = h.join();
            }
            hash_done.store(true, Ordering::Relaxed);
            if let Some(ph) = progress_handle {
                let _ = ph.join();
            }
        });
        if show_hash_progress {
            eprintln!(
                "\r  {}  {} {}          ",
                ui.render_percent_bar(100.0, "[ 해시  ]"),
                ui.ok("✓ 무결성 해시 완료"),
                ui.muted(&format!(
                    "({} · {}s)",
                    crate::cli_ui::format_bytes(total_input_bytes),
                    hash_started.elapsed().as_secs()
                )),
            );
        }
        results
    };

    let mut dedup = DedupIndex::default();
    let mut active_indices: Vec<usize> = Vec::with_capacity(total_files);
    for (idx, path) in files.iter().enumerate() {
        let (ref sha256_hex, crc32, file_size_bytes) = file_hashes[idx];
        if !is_archive_path(path)
            && dedup.check_and_register_file(sha256_hex, crc32, file_size_bytes)
        {
            engine.add_duplicate_file_skipped();
            engine.add_file_coverage(FileCoverageEntry {
                path: path.display().to_string(),
                format: String::from("deduplicated_file"),
                detected_version: String::from("Skipped exact duplicate (matched SHA-256)"),
                domain: String::from("deduplicated"),
                events_seen: 0,
                findings_emitted: 0,
                min_ts_ms: None,
                max_ts_ms: None,
                parse_warnings: 0,
                recognized_headers: 0,
                unmapped_headers: Vec::new(),
                timestamp_parse_pct: 0.0,
                proxy_header_detected: false,
                sha256_hex: sha256_hex.clone(),
                file_size_bytes,
                status: String::from("deduplicated"),
                error_note: String::from(
                    "Automatic deduplication: identical content already analyzed",
                ),
            });
            continue;
        }
        active_indices.push(idx);
    }

    let mut processed = total_files.saturating_sub(active_indices.len());
    let mut pos = 0usize;
    while pos < active_indices.len() {
        let idx = active_indices[pos];
        let path = &files[idx];
        let (_, _, fsize) = file_hashes[idx];

        // Parallel batch parsing for small/medium uncompressed files (<= 32 MiB)
        if workers > 1
            && !is_archive_path(path)
            && path.as_os_str() != "-"
            && fsize <= PARALLEL_BUFFERED_FILE_LIMIT_BYTES
        {
            let mut batch_idxs = vec![idx];
            let mut look = pos + 1;
            while batch_idxs.len() < workers && look < active_indices.len() {
                let next_idx = active_indices[look];
                let next_path = &files[next_idx];
                let (_, _, next_sz) = file_hashes[next_idx];
                if !is_archive_path(next_path)
                    && next_path.as_os_str() != "-"
                    && next_sz <= PARALLEL_BUFFERED_FILE_LIMIT_BYTES
                {
                    batch_idxs.push(next_idx);
                    look += 1;
                } else {
                    break;
                }
            }

            if batch_idxs.len() >= 2 {
                type BatchRes =
                    Result<(Vec<crate::reader::StreamSummary>, Vec<OnPremEvent>), String>;
                let mut batch_out: Vec<Option<std::thread::Result<BatchRes>>> =
                    (0..batch_idxs.len()).map(|_| None).collect();
                std::thread::scope(|s| {
                    let mut handles = Vec::with_capacity(batch_idxs.len());
                    for &bidx in &batch_idxs {
                        let p = &files[bidx];
                        handles.push(s.spawn(move || {
                            catch_unwind(AssertUnwindSafe(|| {
                                let mut evs = Vec::new();
                                let sums =
                                    stream_input_path_dedup(p, None, |ev| evs.push(ev))?;
                                Ok((sums, evs))
                            }))
                        }));
                    }
                    for (slot, h) in batch_out.iter_mut().zip(handles) {
                        *slot = Some(h.join().unwrap_or_else(Err));
                    }
                });

                for (&bidx, res_opt) in batch_idxs.iter().zip(batch_out) {
                    processed += 1;
                    let bpath = &files[bidx];
                    let (ref sha256_hex, _, file_size_bytes) = file_hashes[bidx];
                    if !opts.quiet {
                        let display_name = bpath
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| bpath.display().to_string());
                        eprint!(
                            "\r  {}  {} {} {}   ",
                            ui.render_progress_bar(processed, total_files),
                            ui.accent(&display_name),
                            ui.muted(&format!(
                                "· 경보 {} · 스킵 {}",
                                engine.total_findings(),
                                engine.skipped_files_count()
                            )),
                            ui.muted(&format!("· {}s", started.elapsed().as_secs())),
                        );
                        let _ = std::io::stderr().flush();
                    }
                    match res_opt.unwrap_or_else(|| Ok(Err(String::from("worker aborted")))) {
                        Ok(Ok((streams, evs))) => {
                            let mut meta = FileStreamMeta {
                                last_domain: LogDomain::GenericOnPrem,
                                file_events: evs.len() as u64,
                                file_findings: 0,
                                min_ts: None,
                                max_ts: None,
                                sha256_hex,
                                file_size_bytes,
                            };
                            for ev in &evs {
                                if ev.timestamp_ms > 0 {
                                    meta.min_ts = Some(
                                        meta.min_ts.map_or(ev.timestamp_ms, |m| m.min(ev.timestamp_ms)),
                                    );
                                    meta.max_ts = Some(
                                        meta.max_ts.map_or(ev.timestamp_ms, |m| m.max(ev.timestamp_ms)),
                                    );
                                }
                                if let Some(d) = ev.domain {
                                    meta.last_domain = d;
                                }
                                meta.file_findings = meta
                                    .file_findings
                                    .saturating_add(engine.ingest_event(ev) as u64);
                            }
                            record_stream_summaries(&mut engine, streams, &meta);
                        }
                        Ok(Err(err)) => {
                            let meta = FileStreamMeta {
                                last_domain: LogDomain::GenericOnPrem,
                                file_events: 0,
                                file_findings: 0,
                                min_ts: None,
                                max_ts: None,
                                sha256_hex,
                                file_size_bytes,
                            };
                            record_file_error(&mut engine, bpath, &meta, err, false);
                        }
                        Err(_) => {
                            let meta = FileStreamMeta {
                                last_domain: LogDomain::GenericOnPrem,
                                file_events: 0,
                                file_findings: 0,
                                min_ts: None,
                                max_ts: None,
                                sha256_hex,
                                file_size_bytes,
                            };
                            record_file_error(&mut engine, bpath, &meta, String::new(), true);
                        }
                    }
                }
                pos = look;
                continue;
            }
        }

        // Zero-buffer streaming path for large files (> 32 MiB) and archives (with ZIP dedup)
        processed += 1;
        let current = processed;
        let (ref sha256_hex, _, file_size_bytes) = file_hashes[idx];
        let display_name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());

        if !opts.quiet {
            let elapsed_s = started.elapsed().as_secs();
            eprint!(
                "\r  {}  {} {} {}   ",
                ui.render_progress_bar(current, total_files),
                ui.accent(&display_name),
                ui.muted(&format!(
                    "· 경보 {} · 스킵 {}",
                    engine.total_findings(),
                    engine.skipped_files_count()
                )),
                ui.muted(&format!("· {elapsed_s}s")),
            );
            let _ = std::io::stderr().flush();
        }

        let mut meta = FileStreamMeta {
            last_domain: LogDomain::GenericOnPrem,
            file_events: 0,
            file_findings: 0,
            min_ts: None,
            max_ts: None,
            sha256_hex,
            file_size_bytes,
        };
        let file_started = Instant::now();
        let last_tick_ms = Cell::new(0u64);
        let cur_member_idx = Cell::new(0usize);
        let cur_member_total = Cell::new(0usize);
        let label_str = format!("[{:>3}/{:<3}]", current, total_files);

        let stream_outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut on_member = |m_idx: usize, m_total: usize, _m_name: &str| {
                cur_member_idx.set(m_idx);
                cur_member_total.set(m_total);
                let now_ms = file_started.elapsed().as_millis() as u64;
                if !opts.quiet && now_ms.saturating_sub(last_tick_ms.get()) >= 150 {
                    last_tick_ms.set(now_ms);
                    let frac_pct = if total_files > 0 {
                        let base = (current.saturating_sub(1)) as f64;
                        let inner = if m_total > 0 {
                            (m_idx.saturating_sub(1) as f64) / (m_total as f64)
                        } else {
                            0.0
                        };
                        ((base + inner) * 100.0) / (total_files as f64)
                    } else {
                        100.0
                    };
                    let member_tag = if m_total > 0 {
                        format!(" [{m_idx}/{m_total}]")
                    } else {
                        format!(" [#{m_idx}]")
                    };
                    eprint!(
                        "\r  {}  {}{} {}   ",
                        ui.render_percent_bar(frac_pct, &label_str),
                        ui.accent(&display_name),
                        ui.muted(&member_tag),
                        ui.muted(&format!("· {}s", started.elapsed().as_secs())),
                    );
                    let _ = std::io::stderr().flush();
                }
            };
            stream_input_path_dedup_with_progress(path, Some(&mut dedup), Some(&mut on_member), |ev| {
                meta.file_events = meta.file_events.saturating_add(1);
                if ev.timestamp_ms > 0 {
                    meta.min_ts =
                        Some(meta.min_ts.map_or(ev.timestamp_ms, |m| m.min(ev.timestamp_ms)));
                    meta.max_ts =
                        Some(meta.max_ts.map_or(ev.timestamp_ms, |m| m.max(ev.timestamp_ms)));
                }
                if let Some(d) = ev.domain {
                    meta.last_domain = d;
                }
                meta.file_findings = meta
                    .file_findings
                    .saturating_add(engine.ingest_event(&ev) as u64);

                if !opts.quiet && meta.file_events.is_multiple_of(512) {
                    let now_ms = file_started.elapsed().as_millis() as u64;
                    if now_ms.saturating_sub(last_tick_ms.get()) >= 250 {
                        last_tick_ms.set(now_ms);
                        let m_idx = cur_member_idx.get();
                        let m_total = cur_member_total.get();
                        let frac_pct = if total_files > 0 {
                            let base = (current.saturating_sub(1)) as f64;
                            let inner = if m_total > 0 {
                                (m_idx as f64) / (m_total as f64)
                            } else {
                                0.5
                            };
                            ((base + inner) * 100.0) / (total_files as f64)
                        } else {
                            100.0
                        };
                        let member_tag = if m_total > 0 {
                            format!(" [{m_idx}/{m_total}]")
                        } else if m_idx > 0 {
                            format!(" [#{m_idx}]")
                        } else {
                            String::new()
                        };
                        let ev_str = crate::cli_ui::format_u64_commas(meta.file_events);
                        let rate = (meta.file_events as f64 / file_started.elapsed().as_secs_f64().max(0.1)) as u64;
                        let rate_str = crate::cli_ui::format_u64_commas(rate);
                        eprint!(
                            "\r  {}  {}{} {}   ",
                            ui.render_percent_bar(frac_pct, &label_str),
                            ui.accent(&display_name),
                            ui.muted(&member_tag),
                            ui.muted(&format!(
                                "({ev_str}건 · {rate_str}/s) · 경보 {} · {}s",
                                engine.total_findings(),
                                started.elapsed().as_secs()
                            )),
                        );
                        let _ = std::io::stderr().flush();
                    }
                }
            })
        }));

        match stream_outcome {
            Ok(Ok(streams)) => record_stream_summaries(&mut engine, streams, &meta),
            Ok(Err(err)) => record_file_error(&mut engine, path, &meta, err, false),
            Err(_) => record_file_error(&mut engine, path, &meta, String::new(), true),
        }
        pos += 1;
    }

    if engine.duplicate_files_skipped > 0 || engine.duplicate_events_skipped > 0 {
        let dup_note = format!(
            "Automatic deduplication skipped {} duplicate file/archive member(s) and {} overlapping EVTX record(s) to prevent double-counting.",
            engine.duplicate_files_skipped, engine.duplicate_events_skipped
        );
        if !opts.quiet {
            eprintln!("\n  {} {dup_note}", ui.accent("[중복 제거]"));
        }
        engine.add_recovery_warning(dup_note);
    }

    if !opts.quiet {
        eprintln!(
            "\r  {}  {} {}          ",
            ui.render_progress_bar(total_files, total_files),
            ui.ok(&format!("✓ 전체 {total_files}개 파일 완료")),
            ui.muted(&format!(
                "(경보 {} · 중복제거 {} · 스킵 {} · {}s)",
                engine.total_findings(),
                engine.duplicate_files_skipped,
                engine.skipped_files_count(),
                started.elapsed().as_secs()
            ))
        );
        eprintln!(
            "{} {}",
            ui.step("[2/4]"),
            ui.muted("행위 이상 탐지 · GeoIP · 킬체인 · Choke Point 상관분석 중...")
        );
    }

    let report = engine.finalize(started.elapsed().as_millis() as u64);

    if !opts.quiet {
        eprintln!(
            "{} {} {}",
            ui.step("[3/4]"),
            ui.ok("✓ 연관 분석 완료"),
            ui.muted(&format!(
                "(위험도 {}/100 · 주요 사건 {}건 · 차단·정상 분류 {}건 · 다계층 연관 {}건 · 추가 로그 권장 {}건 · 검사 항목 {}건)",
                report.ontology_inference.overall_risk_score,
                report.ontology_inference.deduplicated_episode_count,
                report.ontology_inference.fp_refuted_alerts,
                report.ontology_inference.fn_recovered_inferences,
                report.missing_log_requests.len(),
                report.inspection_checklist.len(),
            ))
        );
    }

    Ok(report)
}

fn detect_log_gaps(
    daily: &[DailyBucket],
    anti_forensics: bool,
    host_gaps: &[crate::integrity::HostDayGap],
    host_days_known: bool,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if anti_forensics {
        warnings.push(String::from(
            "Anti-forensics indicator detected (Event 1102/104 log clear or 4719 audit policy change). Local logs may be incomplete.",
        ));
    }
    if host_days_known {
        // Per-host coverage: a host that goes silent while its peers keep logging points at that
        // host's log source, while a silence shared by every host is a collection or rotation gap.
        let mut shared: BTreeSet<(String, String)> = BTreeSet::new();
        for gap in host_gaps {
            if gap.peers_active {
                warnings.push(format!(
                    "Host `{}` has no logs for {} day(s) between {} and {} while other hosts kept logging (verify log source, rotation, or tampering).",
                    gap.host, gap.missing_days, gap.from_day, gap.to_day
                ));
            } else if shared.insert((gap.from_day.clone(), gap.to_day.clone())) {
                warnings.push(format!(
                    "No host logged for {} day(s) between {} and {} (verify collection scope or log rotation).",
                    gap.missing_days, gap.from_day, gap.to_day
                ));
            }
        }
        return warnings;
    }
    let dated: Vec<&DailyBucket> = daily.iter().filter(|d| d.date_utc != "unknown").collect();
    if dated.len() >= 2 {
        for win in dated.windows(2) {
            if let (Some(a), Some(b)) = (
                crate::time_util::parse_ymd_midnight_ms(&win[0].date_utc),
                crate::time_util::parse_ymd_midnight_ms(&win[1].date_utc),
            ) {
                let gap_days = (b - a) / crate::time_util::MS_PER_DAY;
                if gap_days >= 2 {
                    warnings.push(format!(
                        "Log coverage gap of {} day(s) between {} and {} (verify log rotation or tampering).",
                        gap_days - 1,
                        win[0].date_utc,
                        win[1].date_utc
                    ));
                }
            }
        }
    }
    warnings
}

#[cfg(test)]
mod record_dedup_tests {
    use super::*;

    #[test]
    fn ontology_allowlist_never_hides_non_spray_findings() {
        let event = OnPremEvent { source_ip: "198.51.100.7".into(), actor: "operator".into(), ..OnPremEvent::default() };
        let allow = OperatorAllowlist::parse_text("198.51.100.7\noperator\n");
        let finding = |rule: &str, severity| crate::detectors::active_directory::make_finding(&event, rule, LogDomain::WindowsEvent, severity, "x".into(), "x".into(), "x".into(), "x".into());
        assert!(allow.should_suppress(&finding("AD-SPRAY-006", Severity::High), ""));
        assert!(!allow.should_suppress(&finding("WIN-SYS-EXEC-025", Severity::High), ""));
        assert!(!allow.should_suppress(&finding("WIN-SYS-MODULE-032", Severity::Medium), ""));
        assert!(!allow.should_suppress(&finding("WIN-SYS-CRED-028", Severity::Critical), ""));
    }

    #[test]
    fn ontology_high_volume_skip_preserves_meaningful_fields() {
        let mut ev = OnPremEvent { event_id: Some(36880), provider: "Schannel".into(), ..OnPremEvent::default() };
        assert!(is_benign_high_vol_windows_telemetry(&ev));
        ev.source_ip = "198.51.100.7".into();
        assert!(!is_benign_high_vol_windows_telemetry(&ev));
        ev.source_ip.clear(); ev.target_object = "certificate".into();
        assert!(!is_benign_high_vol_windows_telemetry(&ev));
        ev.target_object.clear(); ev.actor = "operator".into();
        assert!(!is_benign_high_vol_windows_telemetry(&ev));
        ev.actor.clear(); ev.command_line = "cmd.exe".into();
        assert!(!is_benign_high_vol_windows_telemetry(&ev));
        ev.command_line.clear(); ev.event_id = Some(5156); ev.channel = "Security".into();
        assert!(is_benign_high_vol_windows_telemetry(&ev));
        ev.target_object = "network".into();
        assert!(!is_benign_high_vol_windows_telemetry(&ev));
        ev.event_id = Some(13); ev.channel = "Microsoft-Windows-Sysmon/Operational".into();
        ev.target_object = "HKLM\\Schema\\wcm://test".into(); ev.process_name = "C:\\Windows\\System32\\poqexec.exe".into();
        assert!(is_benign_high_vol_windows_telemetry(&ev));
        ev.process_name = "C:\\Users\\operator\\Temp\\Windows\\System32\\poqexec.exe".into();
        assert!(!is_benign_high_vol_windows_telemetry(&ev));
    }

    #[test]
    fn ontology_engine_caps_warn_once_without_losing_totals() {
        let mut engine = OnPremStreamingEngine::new(None, None, 1);
        let event = OnPremEvent::default();
        let finding = crate::detectors::active_directory::make_finding(&event, "WIN-SYS-EXEC-025", LogDomain::WindowsEvent, Severity::Low, "x".into(), "x".into(), "x".into(), "x".into());
        for _ in 0..101 { engine.record_finding(finding.clone(), "unknown"); }
        assert_eq!(engine.total_findings(), 101);
        assert_eq!(engine.recovery_warnings.iter().filter(|w| w.contains("Finding timeline cap")).count(), 1);
    }

    #[test]
    fn hostless_exports_do_not_suppress_unrelated_records_with_same_id_and_time() {
        let mut engine = OnPremStreamingEngine::new(None, None, 100);
        let event = |host: &str, channel: &str| OnPremEvent {
            computer: host.to_string(),
            channel: channel.to_string(),
            record_id: Some(42),
            timestamp_ms: 1_700_000_000_000,
            event_id: Some(4624),
            ..OnPremEvent::default()
        };
        engine.ingest_event(&event("", "Security"));
        engine.ingest_event(&event(" ", "Security"));
        engine.ingest_event(&event("HOST1", "Security"));
        engine.ingest_event(&event("host1", "security"));
        engine.ingest_event(&event("HOST2", "Security"));
        engine.ingest_event(&event("HOST2", ""));
        let report = engine.finalize(0);
        assert_eq!(report.in_window_events, 5);
        assert_eq!(report.duplicate_events_skipped, 1);
    }
}
