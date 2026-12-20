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
    HttpErr,
    LinuxSystem,
    DatabaseAudit,
    EdgeNetworkVpn,
    VirtualizationBackup,
    ContainerCiCd,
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
            Self::HttpErr => "httperr",
            Self::LinuxSystem => "linux_system",
            Self::DatabaseAudit => "database_audit",
            Self::EdgeNetworkVpn => "edge_network_vpn",
            Self::VirtualizationBackup => "virtualization_backup",
            Self::ContainerCiCd => "container_cicd",
            Self::GenericOnPrem => "generic_onprem",
        }
    }

    #[must_use]
    pub fn label(self, locale: WorkbookLocale) -> &'static str {
        match self {
            Self::ActiveDirectory => locale.pick("Active Directory / ADCS", "Active Directory / ADCS"),
            Self::ExchangeServer => locale.pick("Exchange Server", "Exchange Server"),
            Self::WindowsEvent => locale.pick("Windows Event Log", "Windows 이벤트 로그"),
            Self::IisW3c => locale.pick("IIS / Web Front-End", "IIS / 웹 프론트엔드"),
            Self::HttpErr => locale.pick("HTTP.sys Error Log (HTTPERR)", "HTTP.sys 커널 오류 로그 (HTTPERR)"),
            Self::LinuxSystem => locale.pick("Linux / UNIX Server Log", "Linux / UNIX 서버 로그"),
            Self::DatabaseAudit => locale.pick("Database Audit / Error Log", "데이터베이스 감사·오류 로그"),
            Self::EdgeNetworkVpn => locale.pick("VPN / Firewall / Network Log", "VPN · 방화벽 · 네트워크 로그"),
            Self::VirtualizationBackup => locale.pick("ESXi / Hyper-V / Backup / Mgmt", "가상화(ESXi/Hyper-V) · 백업 · 관리서버"),
            Self::ContainerCiCd => locale.pick("Kubernetes / Container / CI-CD", "Kubernetes · 컨테이너 · CI/CD"),
            Self::GenericOnPrem => locale.pick("On-Prem General Log", "온프레미스 일반 로그"),
        }
    }
}

/// PII / sensitive-identifier masking scope selected via CLI flags or interactive prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskScope {
    /// Output original IPs and account names verbatim (best for internal incident investigation).
    #[default]
    None,
    /// Pseudonymize both IP addresses and account/user names (best for external/executive sharing).
    All,
    /// Pseudonymize IP addresses only; keep account names readable.
    IpOnly,
    /// Pseudonymize account/user names only; keep IP addresses readable.
    AccountOnly,
}

impl MaskScope {
    #[must_use]
    pub const fn mask_ips(self) -> bool {
        matches!(self, Self::All | Self::IpOnly)
    }

    #[must_use]
    pub const fn mask_accounts(self) -> bool {
        matches!(self, Self::All | Self::AccountOnly)
    }

    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    #[must_use]
    pub fn label(self, locale: WorkbookLocale) -> &'static str {
        match self {
            Self::None => locale.pick("Off (raw IPs & accounts)", "미적용 (원본 IP·계정 그대로 출력)"),
            Self::All => locale.pick("All (IPs + accounts masked)", "전체 마스킹 (IP 주소 + 계정명 가명화)"),
            Self::IpOnly => locale.pick("IP addresses only", "IP 주소만 마스킹"),
            Self::AccountOnly => locale.pick("Accounts only", "계정명만 마스킹"),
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
    /// The logs are too damaged, tampered with, or incomplete for the absence of findings to
    /// mean "clean".
    InsufficientEvidence,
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
                "의심 행위 탐지 (원본 로그 확인 및 점검 필요)",
            ),
            Self::NoMajorIndicators => locale.pick(
                "NO MAJOR BREACH INDICATORS",
                "주요 침해 징후 없음 (로그 범위 확인 권장)",
            ),
            Self::InsufficientEvidence => locale.pick(
                "INSUFFICIENT EVIDENCE (NOT CLEARED)",
                "증거 불충분 (정상으로 확정할 수 없음)",
            ),
        }
    }
}

/// Normalized streaming event record emitted by EVTX, XML, JSONL, W3C, HTTPERR, Exchange CSV, or text parsers.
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
    /// Original reverse-proxy / LB IP when `X-Forwarded-For` / `OriginalClientIp` is promoted to `source_ip`.
    pub proxy_ip: String,
    /// Originating workstation / server hostname (`WorkstationName`, `CallerComputerName`, `ClientHost`).
    pub source_host: String,
    pub logon_type: Option<u32>,
    pub auth_package: String,
    pub status_code: String,
    pub sub_status: String,
    pub process_name: String,
    pub parent_process: String,
    pub command_line: String,
    pub target_object: String,
    pub http_method: String,
    pub http_uri: String,
    pub http_query: String,
    pub http_status: Option<u16>,
    pub http_substatus: Option<u16>,
    pub win32_status: Option<u32>,
    pub sc_bytes: Option<u64>,
    pub cs_bytes: Option<u64>,
    pub time_taken_ms: Option<u64>,
    pub httperr_reason: String,
    pub httperr_queue: String,
    pub user_agent: String,
    pub fields: BTreeMap<String, String>,
    pub raw_excerpt: String,
    pub source_file: String,
    pub source_pointer: String,
}

impl OnPremEvent {
    pub(crate) fn is_sysmon(&self) -> bool {
        self.provider.eq_ignore_ascii_case("Microsoft-Windows-Sysmon")
            || self.channel.eq_ignore_ascii_case("Microsoft-Windows-Sysmon/Operational")
    }

    pub(crate) fn is_sysmon_file_operation(&self) -> bool {
        matches!(self.event_id, Some(11 | 15 | 23 | 26..=29)) && self.is_sysmon()
    }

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

/// Representative raw-field forensic sample attached to a rule summary or incident episode
/// so an operator can verify true-positive vs false-positive within 5 seconds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SampleEvidence {
    pub timestamp_utc: String,
    #[serde(default)]
    pub event_id: Option<u32>,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub source_ip: String,
    #[serde(default)]
    pub process_name: String,
    #[serde(default)]
    pub target_object: String,
    #[serde(default)]
    pub access_mask: String,
    #[serde(default)]
    pub guid: String,
    #[serde(default)]
    pub status_code: String,
    #[serde(default)]
    pub source_file: String,
    #[serde(default)]
    pub excerpt: String,
}

impl SampleEvidence {
    /// Extract structured high-signal verification fields from a normalized [`OnPremEvent`].
    #[must_use]
    pub fn from_event(ev: &OnPremEvent, timestamp_utc: &str) -> Self {
        let access_mask = ev
            .field_ci("AccessMask")
            .or_else(|| ev.field_ci("AccessList"))
            .unwrap_or("")
            .trim()
            .to_string();
        let guid = ev
            .field_ci("Properties")
            .or_else(|| ev.field_ci("ObjectType"))
            .and_then(extract_guid_snippet)
            .unwrap_or_default();
        let status_code = if !ev.sub_status.is_empty() && ev.sub_status != "0x0" {
            if !ev.status_code.is_empty() && ev.status_code != ev.sub_status {
                format!("{}/{}", ev.status_code, ev.sub_status)
            } else {
                ev.sub_status.clone()
            }
        } else if !ev.status_code.is_empty() {
            ev.status_code.clone()
        } else if let Some(st) = ev.http_status {
            format!("HTTP {st}")
        } else {
            String::new()
        };
        let target_object = if !ev.target_object.is_empty() {
            ev.target_object.clone()
        } else if !ev.http_uri.is_empty() {
            ev.http_uri.clone()
        } else {
            ev.field_ci("RelativeTargetName")
                .or_else(|| ev.field_ci("ShareName"))
                .or_else(|| ev.field_ci("ObjectName"))
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let process_name = if !ev.process_name.is_empty() {
            ev.process_name.clone()
        } else if !ev.command_line.is_empty() {
            truncate_chars(&ev.command_line, 140)
        } else {
            String::new()
        };
        let excerpt_src = if !ev.command_line.is_empty() {
            ev.command_line.as_str()
        } else {
            ev.raw_excerpt.as_str()
        };
        Self {
            timestamp_utc: timestamp_utc.to_string(),
            event_id: ev.event_id,
            channel: ev.channel.clone(),
            host: ev.computer.clone(),
            actor: ev.effective_actor().to_string(),
            source_ip: ev.source_ip.clone(),
            process_name: truncate_chars(&process_name, 140),
            target_object: truncate_chars(&target_object, 180),
            access_mask: truncate_chars(&access_mask, 80),
            guid,
            status_code: truncate_chars(&status_code, 48),
            source_file: ev.source_file.clone(),
            excerpt: truncate_chars(excerpt_src, 220),
        }
    }
}

fn extract_guid_snippet(s: &str) -> Option<String> {
    for tok in s.split(|c: char| !c.is_ascii_hexdigit() && c != '-') {
        if tok.len() == 36
            && tok.as_bytes().get(8) == Some(&b'-')
            && tok.as_bytes().get(13) == Some(&b'-')
            && tok.as_bytes().get(18) == Some(&b'-')
            && tok.as_bytes().get(23) == Some(&b'-')
        {
            return Some(tok.to_ascii_lowercase());
        }
    }
    None
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push_str("...");
    out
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
    pub target_account: String,
    pub source_ip: String,
    pub source_host: String,
    pub proxy_ip: String,
    pub method: String,
    pub outcome: String,
    pub target: String,
    pub evidence_summary_en: String,
    pub evidence_summary_ko: String,
    pub source_file: String,
    pub source_pointer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_evidence: Option<SampleEvidence>,
}

/// Structured Who / When / From-Server -> To-Server / How / Outcome forensic attribution record.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttackAttribution {
    pub timestamp_ms: i64,
    pub timestamp_display: String,
    pub severity: Severity,
    pub rule_id: String,
    pub domain: LogDomain,
    pub mitre_id: String,
    pub actor: String,
    pub target_account: String,
    pub source_ip: String,
    pub source_host: String,
    pub proxy_ip: String,
    pub target_server: String,
    pub method: String,
    pub outcome: String,
    pub target_detail: String,
    pub explanation_en: String,
    pub explanation_ko: String,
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
    #[serde(default)]
    pub sample_evidence: Vec<SampleEvidence>,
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

/// Per-day event & alert volume bucket (in the configured display timezone).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DailyBucket {
    pub date_utc: String,
    pub total_events: u64,
    pub ad_events: u64,
    pub exchange_events: u64,
    pub windows_events: u64,
    pub iis_events: u64,
    pub httperr_events: u64,
    pub linux_events: u64,
    pub db_events: u64,
    pub network_events: u64,
    pub infra_events: u64,
    pub critical_findings: u64,
    pub high_findings: u64,
    pub medium_findings: u64,
    pub top_rules: BTreeMap<String, u64>,
}

/// Per-input-file inspection, Chain-of-Custody SHA-256 & header-recognition coverage summary.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FileCoverageEntry {
    pub path: String,
    pub format: String,
    pub detected_version: String,
    pub domain: String,
    pub events_seen: u64,
    pub findings_emitted: u64,
    pub min_ts_ms: Option<i64>,
    pub max_ts_ms: Option<i64>,
    pub parse_warnings: u64,
    pub recognized_headers: usize,
    pub unmapped_headers: Vec<String>,
    pub timestamp_parse_pct: f64,
    pub proxy_header_detected: bool,
    pub sha256_hex: String,
    pub file_size_bytes: u64,
    pub status: String,
    pub error_note: String,
}

// =============================================================================
// IIS / Web / Exchange Operational & Performance Analytics (IISHC + DFIR)
// =============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebUrlHitStat {
    pub uri: String,
    pub hits: u64,
    pub pct_of_total: f64,
    pub unique_ips: u64,
    pub error_hits: u64,
    pub total_sc_bytes: u64,
    pub total_cs_bytes: u64,
    pub avg_time_ms: f64,
    pub min_time_ms: u64,
    pub max_time_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebHourlyBucket {
    pub hour_label: String,
    pub total_requests: u64,
    pub unique_client_ips: u64,
    pub err_4xx: u64,
    pub err_5xx: u64,
    pub avg_time_all_ms: f64,
    pub avg_time_ok_ms: f64,
    pub avg_time_err_ms: f64,
    pub total_sc_bytes: u64,
    pub total_cs_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebExtensionStat {
    pub extension: String,
    pub hits: u64,
    pub total_sc_bytes: u64,
    pub pct_sc_bytes: f64,
    pub total_cs_bytes: u64,
    pub total_time_ms: u64,
    pub pct_time_taken: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebClientIpStat {
    pub client_ip: String,
    pub is_private: bool,
    pub hits: u64,
    pub unique_uris: u64,
    pub err_4xx: u64,
    pub err_5xx: u64,
    pub auth_401_403: u64,
    pub total_sc_bytes: u64,
    pub total_cs_bytes: u64,
    pub sample_ua: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebErrorGroupStat {
    pub uri: String,
    pub sc_status: u16,
    pub sc_substatus: Option<u16>,
    pub win32_status: Option<u32>,
    pub win32_meaning: String,
    pub count: u64,
    pub unique_ips: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebStatusCodeStat {
    pub status_code: u16,
    pub count: u64,
    pub pct: f64,
    pub meaning_en: String,
    pub meaning_ko: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebSlowOrLargeRequest {
    pub timestamp_display: String,
    pub client_ip: String,
    pub proxy_ip: String,
    pub method: String,
    pub uri: String,
    pub query_excerpt: String,
    pub status: u16,
    pub win32_status: Option<u32>,
    pub sc_bytes: u64,
    pub cs_bytes: u64,
    pub time_taken_ms: u64,
    pub source_pointer: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebOperationalStats {
    pub total_requests: u64,
    pub unique_client_ips: u64,
    pub total_sc_bytes: u64,
    pub total_cs_bytes: u64,
    pub total_4xx: u64,
    pub total_5xx: u64,
    pub total_auth_failures: u64,
    pub avg_time_taken_ms: f64,
    pub max_time_taken_ms: u64,
    pub top_urls: Vec<WebUrlHitStat>,
    pub top_dynamic_urls: Vec<WebUrlHitStat>,
    pub hourly: Vec<WebHourlyBucket>,
    pub by_extension: Vec<WebExtensionStat>,
    pub top_client_ips: Vec<WebClientIpStat>,
    pub top_user_agents: Vec<(String, u64)>,
    pub status_distribution: Vec<WebStatusCodeStat>,
    pub top_errors: Vec<WebErrorGroupStat>,
    pub top_auth_failures: Vec<WebErrorGroupStat>,
    pub top_avg_slow_urls: Vec<WebUrlHitStat>,
    pub top_single_slow_requests: Vec<WebSlowOrLargeRequest>,
    pub top_large_downloads: Vec<WebSlowOrLargeRequest>,
    pub top_large_uploads: Vec<WebSlowOrLargeRequest>,
}

// =============================================================================
// HTTP.sys Kernel Error Log (HTTPERR) Analytics
// =============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HttpErrReasonStat {
    pub reason: String,
    pub count: u64,
    pub pct: f64,
    pub unique_ips: u64,
    pub severity_hint: String,
    pub explanation_en: String,
    pub explanation_ko: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HttpErrHourlyBucket {
    pub hour_label: String,
    pub total_errors: u64,
    pub unique_ips: u64,
    pub top_reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HttpErrSampleEvent {
    pub timestamp_display: String,
    pub client_ip: String,
    pub server_ip_port: String,
    pub method: String,
    pub uri: String,
    pub status: String,
    pub reason: String,
    pub queue_name: String,
    pub source_pointer: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HttpErrStats {
    pub total_errors: u64,
    pub unique_client_ips: u64,
    pub app_pool_drop_count: u64,
    pub malformed_probe_count: u64,
    pub slow_timer_count: u64,
    pub by_reason: Vec<HttpErrReasonStat>,
    pub by_queue: Vec<(String, u64)>,
    pub top_client_ips: Vec<(String, u64, String)>,
    pub hourly: Vec<HttpErrHourlyBucket>,
    pub samples: Vec<HttpErrSampleEvent>,
}

// =============================================================================
// Active Directory / Credential Theft & DC Access Pattern Analytics
// =============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AdAccessPatternRow {
    pub actor: String,
    pub source_ip: String,
    pub source_host: String,
    pub target_server: String,
    pub is_dc_target: bool,
    pub logon_types: Vec<String>,
    pub auth_packages: Vec<String>,
    pub success_count: u64,
    pub failure_count: u64,
    pub privileged_4672_count: u64,
    pub off_hours_count: u64,
    /// Earliest failed authentication (UTC ms, 0 when unknown).
    #[serde(default)]
    pub first_failure_ms: i64,
    /// Latest successful authentication (UTC ms, 0 when unknown).
    #[serde(default)]
    pub last_success_ms: i64,
    pub distinct_targets_for_actor: usize,
    pub first_seen_display: String,
    pub last_seen_display: String,
    pub anomaly_flags_en: String,
    pub anomaly_flags_ko: String,
    pub risk_score: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AdHourlyLogonBucket {
    pub hour_label: String,
    pub logon_success: u64,
    pub logon_failure: u64,
    pub privileged_logons: u64,
    pub kerberos_tickets: u64,
    pub ntlm_auths: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AdOperationalStats {
    pub total_logon_success: u64,
    pub total_logon_failure: u64,
    pub total_privileged_4672: u64,
    pub kerberos_aes_count: u64,
    pub kerberos_rc4_count: u64,
    pub ntlm_v2_count: u64,
    pub ntlm_v1_count: u64,
    pub inferred_dc_hosts: Vec<String>,
    pub logon_type_counts: BTreeMap<String, u64>,
    pub substatus_counts: BTreeMap<String, u64>,
    pub cred_funnel_enum_spray: u64,
    pub cred_funnel_dump_dpapi: u64,
    pub cred_funnel_ticket_pth_relay: u64,
    pub cred_funnel_dc_takeover: u64,
    pub hourly_logons: Vec<AdHourlyLogonBucket>,
    pub dc_access_matrix: Vec<AdAccessPatternRow>,
}

// =============================================================================
// FDAI Core Bridge Outputs (GeoIP, Non-Signature Anomalies, Choke Points, Checklist)
// =============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GeoAnomalyRow {
    pub ip: String,
    pub country_code: String,
    pub country_name: String,
    pub rir: String,
    pub network_class: String,
    pub actor: String,
    pub anomaly_type: String,
    pub distance_km: f64,
    pub delta_minutes: f64,
    pub severity: Option<Severity>,
    pub detail_en: String,
    pub detail_ko: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BehavioralAnomalyRow {
    pub kind: String,
    pub engine_source: String,
    pub actor_or_host: String,
    pub target: String,
    pub risk_score: u32,
    pub severity: Option<Severity>,
    pub detail_en: String,
    pub detail_ko: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChokePointItem {
    pub rank: usize,
    pub entity_type: String,
    pub entity: String,
    pub total_findings: u64,
    pub critical_findings: u64,
    pub linked_stages: usize,
    pub impact_score: u64,
    pub priority_action_en: String,
    pub priority_action_ko: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InspectionCheckRow {
    pub check_id: String,
    pub source: String,
    pub domain: String,
    pub title_en: String,
    pub title_ko: String,
    pub mitre_or_ref: String,
    pub severity: String,
    /// `"detected"` | `"clean"` | `"log_not_provided"`
    pub status: String,
    pub hit_count: u64,
    pub explanation_en: String,
    pub explanation_ko: String,
}

/// Actionable request for additional corroborating logs when findings reveal an evidence blind spot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MissingLogRequest {
    /// `"CRITICAL"` | `"HIGH"` | `"MEDIUM"`
    pub priority: String,
    pub gap_id: String,
    pub trigger_summary_en: String,
    pub trigger_summary_ko: String,
    pub missing_log_type_en: String,
    pub missing_log_type_ko: String,
    pub target_hosts: Vec<String>,
    pub expected_paths: Vec<String>,
    pub collection_command: String,
    pub forensic_purpose_en: String,
    pub forensic_purpose_ko: String,
}

/// Reconstructed multi-host / multi-layer incident storyline grouped by attacker pivot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncidentStoryline {
    pub incident_id: String,
    /// `"CONFIRMED"` | `"LIKELY"` | `"SUSPECTED"`
    pub confidence: String,
    pub severity: Severity,
    pub pivot_label: String,
    pub patient_zero_host: String,
    pub patient_zero_time_utc: String,
    pub last_activity_utc: String,
    pub dwell_time_hours: f64,
    pub blast_radius_hosts: Vec<String>,
    pub involved_actors: Vec<String>,
    pub involved_ips: Vec<String>,
    pub attack_path_chain: String,
    pub stages_observed: Vec<String>,
    pub finding_count: u64,
    pub narrative_en: String,
    pub narrative_ko: String,
}

/// Actionable Indicator of Compromise extracted from findings for firewall/AD/EDR containment.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExtractedIoc {
    /// `"IP"` | `"ACCOUNT"` | `"HOST"` | `"URI_OR_WEBSHELL"` | `"DOMAIN"` | `"PROCESS_OR_CMD"`
    pub ioc_type: String,
    pub value: String,
    pub severity: Severity,
    pub first_seen_utc: String,
    pub last_seen_utc: String,
    pub hit_count: u64,
    pub related_rules: Vec<String>,
    pub related_hosts: Vec<String>,
    pub recommended_action_en: String,
    pub recommended_action_ko: String,
}

/// Per-host timestamp coverage and clock-skew / overlap diagnostic summary.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HostTimeCoverage {
    pub host: String,
    pub total_events: u64,
    pub domains: Vec<String>,
    pub min_ts_ms: Option<i64>,
    pub max_ts_ms: Option<i64>,
    pub min_ts_utc: String,
    pub max_ts_utc: String,
    pub clock_skew_warning: String,
}

/// Complete analysis output produced by `OnPremStreamingEngine::finalize`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnPremAnalysisReport {
    pub schema: String,
    pub tool_version: String,
    pub generated_at_utc: String,
    #[serde(default)]
    pub analysis_round: u32,
    pub tz_label: String,
    pub tz_offset_minutes: i32,
    pub from_utc: Option<String>,
    pub to_utc: Option<String>,
    pub verdict: BreachVerdict,
    pub elapsed_ms: u64,
    pub files_scanned: usize,
    pub skipped_files_count: usize,
    #[serde(default)]
    pub duplicate_files_skipped: usize,
    #[serde(default)]
    pub duplicate_events_skipped: u64,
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
    pub attack_attributions: Vec<AttackAttribution>,
    pub host_profiles: Vec<HostRiskProfile>,
    pub actor_profiles: Vec<ActorRiskProfile>,
    pub ip_profiles: Vec<IpRiskProfile>,
    pub daily_buckets: Vec<DailyBucket>,
    pub file_coverage: Vec<FileCoverageEntry>,
    pub detected_log_gaps: Vec<String>,
    pub recovery_warnings: Vec<String>,
    pub geo_anomalies: Vec<GeoAnomalyRow>,
    pub behavioral_anomalies: Vec<BehavioralAnomalyRow>,
    pub choke_points: Vec<ChokePointItem>,
    pub inspection_checklist: Vec<InspectionCheckRow>,
    #[serde(default)]
    pub missing_log_requests: Vec<MissingLogRequest>,
    #[serde(default)]
    pub incident_storylines: Vec<IncidentStoryline>,
    #[serde(default)]
    pub extracted_iocs: Vec<ExtractedIoc>,
    #[serde(default)]
    pub host_time_coverage: Vec<HostTimeCoverage>,
    #[serde(default)]
    pub ontology_inference: crate::ontology_inference::OntologyInferenceReport,
    #[serde(default)]
    pub evidence_integrity: crate::integrity::EvidenceIntegrityReport,
    #[serde(default)]
    pub invariant_defense: fdai_contracts::invariant_defense::InvariantDefenseReport,
    pub ad_stats: AdOperationalStats,
    pub web_stats: WebOperationalStats,
    pub httperr_stats: HttpErrStats,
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
