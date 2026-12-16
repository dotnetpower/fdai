//! Unified streaming on-premises intrusion analysis engine orchestrating:
//! - Active Directory / ADCS detector
//! - Windows Event Log / Sysmon / PowerShell / Defender detector
//! - Exchange Server / IIS exploit & webshell detector
//! - Shared FDAI `threat_signature_engine` (130+ OWASP / CISA KEV / MITRE / Sigma rules)
//! - Cross-domain Kill-Chain correlator & bounded-memory stratified forensic reservoir
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod active_directory;
pub mod exchange;
pub mod killchain;
pub mod windows_event;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use fdai_domain_core::subscription_security_shield::threat_signature_engine::{
    evaluate_threat_text, ThreatSurface,
};

use crate::detectors::active_directory::{make_finding, ActiveDirectoryDetector};
use crate::detectors::exchange::ExchangeDetector;
use crate::detectors::killchain::{
    build_entity_profiles, compute_breach_verdict, correlate_kill_chains,
};
use crate::detectors::windows_event::WindowsEventDetector;
use crate::model::{
    AttackAttribution, DailyBucket, FileCoverageEntry, ForensicFinding, LogDomain,
    OnPremAnalysisReport, OnPremEvent, RuleHitSummary, Severity,
};
use crate::reader::{expand_input_paths, stream_input_path};
use crate::stats::ad_stats::AdAccessProfiler;
use crate::stats::web_stats::{HttpErrAccumulator, WebStatsAccumulator};
use crate::time_util::{
    unix_ms_to_iso_utc, unix_ms_to_offset_date_str, unix_ms_to_offset_iso,
};

pub const WIN_REPORT_SCHEMA_VERSION: &str = "fdai.log_win_dfir.v2";
const MAX_FORENSIC_TIMELINE_ITEMS: usize = 5_000;
const MAX_TRACKED_HOSTS: usize = 16_384;

/// Configuration options for [`run_onprem_analysis`].
#[derive(Clone, Debug)]
pub struct AnalyzeOptions {
    pub inputs: Vec<PathBuf>,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub tz_offset_min: i32,
    pub tz_label: String,
    pub dc_hosts: Vec<String>,
    pub top_n: usize,
    pub max_timeline_rows: usize,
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
            top_n: 20,
            max_timeline_rows: MAX_FORENSIC_TIMELINE_ITEMS,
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
    max_findings: usize,
    ad: ActiveDirectoryDetector,
    win: WindowsEventDetector,
    exch: ExchangeDetector,
    web_stats: WebStatsAccumulator,
    httperr_stats: HttpErrAccumulator,
    ad_profiler: AdAccessProfiler,
    total_events_seen: u64,
    in_window_events: u64,
    skipped_out_of_window: u64,
    parse_warnings: u64,
    total_findings: u64,
    critical_count: u64,
    high_count: u64,
    medium_count: u64,
    low_count: u64,
    domain_event_counts: BTreeMap<String, u64>,
    event_id_counts: BTreeMap<String, u64>,
    host_event_counts: BTreeMap<String, u64>,
    rule_summaries: BTreeMap<String, RuleHitSummary>,
    daily_buckets: BTreeMap<String, DailyBucket>,
    findings: Vec<ForensicFinding>,
    file_coverage: Vec<FileCoverageEntry>,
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
            max_findings: max_findings.max(100),
            ad: ActiveDirectoryDetector::default(),
            win: WindowsEventDetector::default(),
            exch: ExchangeDetector::default(),
            web_stats: WebStatsAccumulator::new(tz_offset_min, top_n),
            httperr_stats: HttpErrAccumulator::new(tz_offset_min),
            ad_profiler: AdAccessProfiler::new(tz_offset_min, dc_hosts),
            total_events_seen: 0,
            in_window_events: 0,
            skipped_out_of_window: 0,
            parse_warnings: 0,
            total_findings: 0,
            critical_count: 0,
            high_count: 0,
            medium_count: 0,
            low_count: 0,
            domain_event_counts: BTreeMap::new(),
            event_id_counts: BTreeMap::new(),
            host_event_counts: BTreeMap::new(),
            rule_summaries: BTreeMap::new(),
            daily_buckets: BTreeMap::new(),
            findings: Vec::new(),
            file_coverage: Vec::new(),
        }
    }

    /// Feed a single normalized [`OnPremEvent`] through all applicable detectors & stats accumulators.
    pub fn ingest_event(&mut self, ev: &OnPremEvent) -> usize {
        self.total_events_seen = self.total_events_seen.saturating_add(1);
        if !self.in_window(ev.timestamp_ms) {
            self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
            return 0;
        }
        self.in_window_events = self.in_window_events.saturating_add(1);

        let domain = ev.domain.unwrap_or(LogDomain::GenericOnPrem);
        *self
            .domain_event_counts
            .entry(domain.as_str().to_string())
            .or_insert(0) += 1;

        if let Some(eid) = ev.event_id {
            let key = format!("EventID {eid}");
            *self.event_id_counts.entry(key).or_insert(0) += 1;
        } else if domain == LogDomain::HttpErr && !ev.httperr_reason.is_empty() {
            let key = format!("HTTPERR {}", ev.httperr_reason);
            *self.event_id_counts.entry(key).or_insert(0) += 1;
        } else if let Some(st) = ev.http_status {
            let key = format!("HTTP {st}");
            *self.event_id_counts.entry(key).or_insert(0) += 1;
        }

        if !ev.computer.trim().is_empty() && self.host_event_counts.len() < MAX_TRACKED_HOSTS {
            *self
                .host_event_counts
                .entry(ev.computer.clone())
                .or_insert(0) += 1;
        }

        let date_key = if ev.timestamp_ms > 0 {
            unix_ms_to_offset_date_str(ev.timestamp_ms, self.tz_offset_min)
        } else {
            String::from("unknown")
        };
        let bucket = self
            .daily_buckets
            .entry(date_key.clone())
            .or_insert_with(|| DailyBucket {
                date_utc: date_key.clone(),
                ..DailyBucket::default()
            });
        bucket.total_events += 1;
        match domain {
            LogDomain::ActiveDirectory => bucket.ad_events += 1,
            LogDomain::ExchangeServer => bucket.exchange_events += 1,
            LogDomain::WindowsEvent => bucket.windows_events += 1,
            LogDomain::IisW3c => bucket.iis_events += 1,
            LogDomain::HttpErr => bucket.httperr_events += 1,
            LogDomain::GenericOnPrem => {}
        }

        // Single-pass operational & behavioral analytics
        self.web_stats.ingest(ev);

        let mut emitted: Vec<ForensicFinding> = Vec::new();
        self.httperr_stats.ingest(ev, &mut emitted);
        self.ad_profiler.ingest(ev, &mut emitted);
        self.ad.evaluate(ev, &mut emitted);
        self.win.evaluate(ev, &mut emitted);
        self.exch.evaluate(ev, &mut emitted);

        // Pre-filtered shared FDAI threat_signature_engine hook (zero overhead on normal benign rows).
        if emitted.is_empty() {
            self.check_shared_threat_signatures(ev, domain, &mut emitted);
        }

        let count = emitted.len();
        for f in emitted {
            self.record_finding(f, &date_key);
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

    fn check_shared_threat_signatures(
        &self,
        ev: &OnPremEvent,
        domain: LogDomain,
        out: &mut Vec<ForensicFinding>,
    ) {
        let candidate = if !ev.command_line.is_empty() {
            ev.command_line.as_str()
        } else {
            ev.raw_excerpt.as_str()
        };
        if candidate.len() < 14 || !looks_like_embedded_threat(candidate) {
            return;
        }
        let hits = evaluate_threat_text(ThreatSurface::Any, candidate);
        if let Some(first) = hits.first() {
            let sev = match first.rule.severity.as_str() {
                "critical" => Severity::Critical,
                "high" => Severity::High,
                _ => Severity::Medium,
            };
            out.push(make_finding(
                ev,
                "SIG-THREAT-ENGINE-001",
                domain,
                sev,
                format!("Sig:{}", first.rule.id),
                ev.target_object.clone(),
                format!(
                    "Authoritative signature [{}] matched: {} ({})",
                    first.rule.id, first.rule.title, first.rule.mitre
                ),
                format!(
                    "표준 위협 시그니처 [{}] 탐지: {} ({})",
                    first.rule.id, first.rule.title, first.rule.mitre
                ),
            ));
        }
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

        // Severity-preserving bounded reservoir so Critical/High evidence is never evicted by Medium noise.
        if self.findings.len() < self.max_findings {
            self.findings.push(f);
        } else if f.severity >= Severity::High {
            if let Some(evict_idx) = self
                .findings
                .iter()
                .position(|existing| existing.severity < f.severity)
            {
                self.findings[evict_idx] = f;
            }
        }
    }

    pub fn add_file_coverage(&mut self, entry: FileCoverageEntry) {
        self.parse_warnings = self.parse_warnings.saturating_add(entry.parse_warnings);
        self.file_coverage.push(entry);
    }

    /// Finalize streaming state, run kill-chain correlation, build risk profiles, and return report.
    #[must_use]
    pub fn finalize(mut self, elapsed_ms: u64) -> OnPremAnalysisReport {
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
        let detected_log_gaps = detect_log_gaps(&daily_buckets, self.win.anti_forensics_detected);

        let verdict = compute_breach_verdict(
            self.critical_count,
            self.high_count,
            self.medium_count,
            &kill_chains,
            self.win.anti_forensics_detected,
        );

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        OnPremAnalysisReport {
            schema: String::from(WIN_REPORT_SCHEMA_VERSION),
            tool_version: String::from(env!("CARGO_PKG_VERSION")),
            generated_at_utc: unix_ms_to_iso_utc(now_ms),
            tz_label: self.tz_label,
            tz_offset_minutes: self.tz_offset_min,
            from_utc: self.from_ms.map(unix_ms_to_iso_utc),
            to_utc: self.to_ms.map(unix_ms_to_iso_utc),
            verdict,
            elapsed_ms,
            files_scanned: self.file_coverage.len(),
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
            ad_stats,
            web_stats,
            httperr_stats,
        }
    }
}

/// Run end-to-end streaming analysis across all input paths (files, folders, archives, EVTX, etc.).
pub fn run_onprem_analysis(opts: &AnalyzeOptions) -> Result<OnPremAnalysisReport, String> {
    let started = Instant::now();
    let files = expand_input_paths(&opts.inputs)?;
    let mut engine = OnPremStreamingEngine::with_config(
        opts.from_ms,
        opts.to_ms,
        opts.max_timeline_rows,
        opts.tz_offset_min,
        &opts.tz_label,
        &opts.dc_hosts,
        opts.top_n,
    );

    for (idx, path) in files.iter().enumerate() {
        if !opts.quiet && (idx == 0 || (idx + 1) % 25 == 0 || idx + 1 == files.len()) {
            eprintln!(
                "[fdai-log-win] scanning {}/{}: {}",
                idx + 1,
                files.len(),
                path.display()
            );
        }
        let mut min_ts: Option<i64> = None;
        let mut max_ts: Option<i64> = None;
        let mut file_findings: u64 = 0;
        let mut last_domain = LogDomain::GenericOnPrem;

        match stream_input_path(path, |ev| {
            if ev.timestamp_ms > 0 {
                min_ts = Some(min_ts.map_or(ev.timestamp_ms, |m| m.min(ev.timestamp_ms)));
                max_ts = Some(max_ts.map_or(ev.timestamp_ms, |m| m.max(ev.timestamp_ms)));
            }
            if let Some(d) = ev.domain {
                last_domain = d;
            }
            file_findings = file_findings.saturating_add(engine.ingest_event(&ev) as u64);
        }) {
            Ok(streams) => {
                for s in streams {
                    let ts_pct = if s.events_seen > 0 {
                        (s.timestamps_parsed as f64 * 100.0) / (s.events_seen as f64)
                    } else {
                        0.0
                    };
                    engine.add_file_coverage(FileCoverageEntry {
                        path: s.entry_id,
                        format: s.format,
                        detected_version: s.detected_version,
                        domain: last_domain.as_str().to_string(),
                        events_seen: s.events_seen,
                        findings_emitted: file_findings,
                        min_ts_ms: min_ts,
                        max_ts_ms: max_ts,
                        parse_warnings: s.parse_warnings,
                        recognized_headers: s.recognized_headers,
                        unmapped_headers: s.unmapped_headers,
                        timestamp_parse_pct: ts_pct,
                        proxy_header_detected: s.proxy_header_detected,
                    });
                }
            }
            Err(err) => {
                if !opts.quiet {
                    eprintln!("[fdai-log-win] warning: skipped `{}` ({err})", path.display());
                }
                engine.add_file_coverage(FileCoverageEntry {
                    path: path.display().to_string(),
                    format: String::from("unreadable"),
                    detected_version: String::from("Skipped"),
                    domain: String::from("skipped"),
                    events_seen: 0,
                    findings_emitted: 0,
                    min_ts_ms: None,
                    max_ts_ms: None,
                    parse_warnings: 1,
                    recognized_headers: 0,
                    unmapped_headers: Vec::new(),
                    timestamp_parse_pct: 0.0,
                    proxy_header_detected: false,
                });
            }
        }
    }

    Ok(engine.finalize(started.elapsed().as_millis() as u64))
}

fn detect_log_gaps(daily: &[DailyBucket], anti_forensics: bool) -> Vec<String> {
    let mut warnings = Vec::new();
    if anti_forensics {
        warnings.push(String::from(
            "Anti-forensics indicator detected (Event 1102/104 log clear or 4719 audit policy change). Local logs may be incomplete.",
        ));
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

fn looks_like_embedded_threat(raw: &str) -> bool {
    let low = raw.to_ascii_lowercase();
    low.contains("jndi:")
        || low.contains("union select")
        || low.contains("xp_cmdshell")
        || low.contains("invoke-")
        || low.contains("cobalt")
        || low.contains("meterpreter")
        || low.contains("anydesk")
        || low.contains("teamviewer")
        || low.contains("ngrok")
        || low.contains("chisel")
        || low.contains("frpc")
        || low.contains("rclone")
        || low.contains("megasync")
        || low.contains("certify")
        || low.contains("certipy")
        || low.contains("psexec")
        || low.contains("impacket")
        || low.contains("<script")
        || low.contains("eval(")
        || low.contains("base64")
}
