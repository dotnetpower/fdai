//! Core normalized DFIR data models for on-premises Windows, Active Directory,
//! and Exchange Server intrusion detection.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::xlsx_workbook::WorkbookLocale;
use serde::{Deserialize, Serialize};

/// Canonical on-premises log domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogDomain {
    ActiveDirectory,
    ExchangeServer,
    WindowsEvent,
    IisW3c,
    GenericOnPrem,
}

impl LogDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ActiveDirectory => "active_directory",
            Self::ExchangeServer => "exchange_server",
            Self::WindowsEvent => "windows_event",
            Self::IisW3c => "iis_w3c",
            Self::GenericOnPrem => "generic_onprem",
        }
    }

    #[must_use]
    pub fn label(self, locale: WorkbookLocale) -> &'static str {
        match self {
            Self::ActiveDirectory => locale.pick("Active Directory / ADCS", "Active Directory / ADCS"),
            Self::ExchangeServer => locale.pick("Exchange Server", "Exchange Server"),
            Self::WindowsEvent => locale.pick("Windows Event Log", "Windows 이벤트 로그"),
            Self::IisW3c => locale.pick("IIS / HTTP Front-End", "IIS / HTTP 프론트엔드"),
            Self::GenericOnPrem => locale.pick("On-Prem General Log", "온프레미스 일반 로그"),
        }
    }
}

/// Detection severity level ordered from lowest to highest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    #[must_use]
    pub fn label(self, locale: WorkbookLocale) -> &'static str {
        match self {
            Self::Critical => locale.pick("CRITICAL", "치명적 (CRITICAL)"),
            Self::High => locale.pick("HIGH", "높음 (HIGH)"),
            Self::Medium => locale.pick("MEDIUM", "보통 (MEDIUM)"),
            Self::Low => locale.pick("LOW", "낮음 (LOW)"),
        }
    }

    #[must_use]
    pub const fn weight(self) -> u32 {
        match self {
            Self::Critical => 100,
            Self::High => 50,
            Self::Medium => 20,
            Self::Low => 5,
        }
    }
}

/// Overall compromise assessment verdict for executive reporting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreachVerdict {
    LikelyCompromised,
    HighRiskIndicators,
    SuspiciousActivity,
    NoMajorIndicators,
}

impl BreachVerdict {
    #[must_use]
    pub fn label(self, locale: WorkbookLocale) -> &'static str {
        match self {
            Self::LikelyCompromised => locale.pick(
                "LIKELY COMPROMISED (CRITICAL)",
                "침해 의심 매우 높음 (즉시 격리/대응 필요)",
            ),
            Self::HighRiskIndicators => locale.pick(
                "HIGH-RISK INTRUSION INDICATORS",
                "고위험 침해 징후 탐지 (긴급 정밀 조사 필요)",
            ),
            Self::SuspiciousActivity => locale.pick(
                "SUSPICIOUS ACTIVITY DETECTED",
                "의심 행위 탐지 (오탐 확인 및 점검 필요)",
            ),
            Self::NoMajorIndicators => locale.pick(
                "NO MAJOR BREACH INDICATORS",
                "주요 침해 징후 미탐지 (로그 공백/범위 확인 권장)",
            ),
        }
    }
}

/// Normalized streaming event record emitted by EVTX, XML, JSONL, W3C, Exchange CSV, or text parsers.
#[derive(Clone, Debug, Default)]
pub struct OnPremEvent {
    pub timestamp_ms: i64,
    pub domain: Option<LogDomain>,
    pub channel: String,
    pub provider: String,
    pub computer: String,
    pub event_id: Option<u32>,
    pub record_id: Option<u64>,
    pub actor: String,
    pub target_user: String,
    pub source_ip: String,
    pub logon_type: Option<u32>,
    pub status_code: String,
    pub process_name: String,
    pub parent_process: String,
    pub command_line: String,
    pub target_object: String,
    pub http_method: String,
    pub http_uri: String,
    pub http_query: String,
    pub http_status: Option<u16>,
    pub user_agent: String,
    pub fields: BTreeMap<String, String>,
    pub raw_excerpt: String,
    pub source_file: String,
    pub source_pointer: String,
}

impl OnPremEvent {
    /// Look up an EventData/parsed field case-insensitively.
    #[must_use]
    pub fn field_ci(&self, key: &str) -> Option<&str> {
        if let Some(v) = self.fields.get(key) {
            return Some(v.as_str());
        }
        self.fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// Best-effort effective actor (subject, target, or mailbox user).
    #[must_use]
    pub fn effective_actor(&self) -> &str {
        if !self.actor.is_empty() && self.actor != "-" {
            return &self.actor;
        }
        if !self.target_user.is_empty() && self.target_user != "-" {
            return &self.target_user;
        }
        ""
    }
}

/// Individual forensic finding emitted by deterministic or stateful intrusion detectors.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ForensicFinding {
    pub timestamp_ms: i64,
    pub timestamp_utc: String,
    pub rule_id: String,
    pub domain: LogDomain,
    pub severity: Severity,
    pub mitre_id: String,
    pub mitre_tactic: String,
    pub host: String,
    pub event_or_status: String,
    pub actor: String,
    pub source_ip: String,
    pub target: String,
    pub evidence_summary_en: String,
    pub evidence_summary_ko: String,
    pub source_file: String,
    pub source_pointer: String,
}

/// Aggregated statistics per rule ID for executive rule-explanation tables.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RuleHitSummary {
    pub rule_id: String,
    pub domain: Option<LogDomain>,
    pub severity: Option<Severity>,
    pub count: u64,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub sample_hosts: BTreeSet<String>,
    pub sample_actors: BTreeSet<String>,
    pub sample_ips: BTreeSet<String>,
    pub sample_targets: BTreeSet<String>,
}

/// Correlated multi-stage intrusion kill-chain discovered across logs/domains.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KillChainMatch {
    pub chain_id: String,
    pub pivot_type: String,
    pub pivot_value: String,
    pub severity: Severity,
    pub start_ms: i64,
    pub end_ms: i64,
    pub stages: Vec<String>,
    pub domains: Vec<LogDomain>,
    pub matched_rule_ids: Vec<String>,
    pub finding_count: usize,
    pub narrative_en: String,
    pub narrative_ko: String,
    pub recommended_action_en: String,
    pub recommended_action_ko: String,
}

/// Per-host compromise risk profile.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HostRiskProfile {
    pub host: String,
    pub total_events: u64,
    pub critical_hits: u64,
    pub high_hits: u64,
    pub medium_hits: u64,
    pub risk_score: u64,
    pub domains: BTreeSet<String>,
    pub rule_ids: BTreeSet<String>,
    pub actors: BTreeSet<String>,
    pub source_ips: BTreeSet<String>,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
}

/// Per-account compromise risk profile.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ActorRiskProfile {
    pub actor: String,
    pub finding_count: u64,
    pub critical_hits: u64,
    pub high_hits: u64,
    pub risk_score: u64,
    pub hosts: BTreeSet<String>,
    pub source_ips: BTreeSet<String>,
    pub rule_ids: BTreeSet<String>,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
}

/// Per-source-IP risk profile.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IpRiskProfile {
    pub ip: String,
    pub is_private: bool,
    pub finding_count: u64,
    pub critical_hits: u64,
    pub high_hits: u64,
    pub risk_score: u64,
    pub hosts: BTreeSet<String>,
    pub actors: BTreeSet<String>,
    pub rule_ids: BTreeSet<String>,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
}

/// Per-UTC-day event & alert volume bucket.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DailyBucket {
    pub date_utc: String,
    pub total_events: u64,
    pub ad_events: u64,
    pub exchange_events: u64,
    pub windows_events: u64,
    pub iis_events: u64,
    pub critical_findings: u64,
    pub high_findings: u64,
    pub medium_findings: u64,
    pub top_rules: BTreeMap<String, u64>,
}

/// Per-input-file inspection summary.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FileCoverageEntry {
    pub path: String,
    pub format: String,
    pub domain: String,
    pub events_seen: u64,
    pub findings_emitted: u64,
    pub min_ts_ms: Option<i64>,
    pub max_ts_ms: Option<i64>,
    pub parse_warnings: u64,
}

/// Complete analysis output produced by `OnPremStreamingEngine::finalize`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnPremAnalysisReport {
    pub schema: String,
    pub tool_version: String,
    pub generated_at_utc: String,
    pub from_utc: Option<String>,
    pub to_utc: Option<String>,
    pub verdict: BreachVerdict,
    pub elapsed_ms: u64,
    pub files_scanned: usize,
    pub total_events_seen: u64,
    pub in_window_events: u64,
    pub skipped_out_of_window: u64,
    pub parse_warnings: u64,
    pub total_findings: u64,
    pub critical_count: u64,
    pub high_count: u64,
    pub medium_count: u64,
    pub low_count: u64,
    pub anti_forensics_detected: bool,
    pub domain_event_counts: BTreeMap<String, u64>,
    pub event_id_counts: BTreeMap<String, u64>,
    pub rule_summaries: Vec<RuleHitSummary>,
    pub kill_chains: Vec<KillChainMatch>,
    pub findings: Vec<ForensicFinding>,
    pub host_profiles: Vec<HostRiskProfile>,
    pub actor_profiles: Vec<ActorRiskProfile>,
    pub ip_profiles: Vec<IpRiskProfile>,
    pub daily_buckets: Vec<DailyBucket>,
    pub file_coverage: Vec<FileCoverageEntry>,
    pub detected_log_gaps: Vec<String>,
}

/// Classify whether an IPv4/IPv6 string is RFC 1918 / loopback / link-local private address.
#[must_use]
pub fn is_private_or_loopback_ip(ip: &str) -> bool {
    let s = ip.trim();
    if s.is_empty() || s == "-" || s == "::1" || s.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if s.starts_with("10.")
        || s.starts_with("127.")
        || s.starts_with("192.168.")
        || s.starts_with("169.254.")
        || s.starts_with("fe80:")
        || s.starts_with("fc")
        || s.starts_with("fd")
    {
        return true;
    }
    if let Some(rest) = s.strip_prefix("172.") {
        if let Some(oct2) = rest.split('.').next().and_then(|v| v.parse::<u8>().ok()) {
            if (16..=31).contains(&oct2) {
                return true;
            }
        }
    }
    false
}
