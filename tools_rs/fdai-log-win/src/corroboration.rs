//! Evidence-Gap & Corroboration Inference Engine (v4).
//!
//! Automatically detects when forensic findings or operational anomalies cannot be conclusively
//! proven from the supplied logs alone, and generates concrete, actionable [`MissingLogRequest`]
//! items with exact target hosts, default paths, read-only collection commands, and forensic
//! purpose. Also computes per-host timestamp coverage & clock-skew diagnostics.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    AdOperationalStats, AttackAttribution, FileCoverageEntry, ForensicFinding, HostTimeCoverage,
    HttpErrStats, KillChainMatch, LogDomain, MissingLogRequest, Severity, WebOperationalStats,
};
use crate::time_util::unix_ms_to_offset_iso;

const MAX_TRACKED_COVERAGE_HOSTS: usize = 4_096;

/// Streaming accumulator for per-host time coverage and observed domains.
#[derive(Clone, Debug, Default)]
pub struct HostCoverageAccum {
    pub total_events: u64,
    pub domains: BTreeSet<String>,
    pub min_ts_ms: Option<i64>,
    pub max_ts_ms: Option<i64>,
}

impl HostCoverageAccum {
    pub fn observe(&mut self, domain: LogDomain, ts_ms: i64) {
        self.total_events = self.total_events.saturating_add(1);
        self.domains.insert(domain.as_str().to_string());
        if ts_ms > 0 {
            self.min_ts_ms = Some(self.min_ts_ms.map_or(ts_ms, |m| m.min(ts_ms)));
            self.max_ts_ms = Some(self.max_ts_ms.map_or(ts_ms, |m| m.max(ts_ms)));
        }
    }
}

/// Update bounded host coverage map during streaming ingest.
pub fn record_host_time_coverage(
    map: &mut BTreeMap<String, HostCoverageAccum>,
    host: &str,
    domain: LogDomain,
    ts_ms: i64,
) {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed.eq_ignore_ascii_case("unknown") {
        return;
    }
    if !map.contains_key(trimmed) && map.len() >= MAX_TRACKED_COVERAGE_HOSTS {
        return;
    }
    map.entry(trimmed.to_string())
        .or_default()
        .observe(domain, ts_ms);
}

/// Build per-host coverage rows with future-timestamp & multi-host clock-skew / overlap checks.
#[must_use]
pub fn build_host_time_coverage(
    accum: &BTreeMap<String, HostCoverageAccum>,
    now_ms: i64,
    tz_offset_min: i32,
) -> Vec<HostTimeCoverage> {
    let mut rows: Vec<HostTimeCoverage> = Vec::with_capacity(accum.len());
    // Compute global span across hosts with valid timestamps to spot non-overlapping windows.
    let valid_spans: Vec<(i64, i64)> = accum
        .values()
        .filter_map(|v| match (v.min_ts_ms, v.max_ts_ms) {
            (Some(a), Some(b)) if a > 0 && b >= a => Some((a, b)),
            _ => None,
        })
        .collect();
    let multi_host = valid_spans.len() >= 2;
    let global_median_mid = if multi_host {
        let mut mids: Vec<i64> = valid_spans.iter().map(|(a, b)| a + (b - a) / 2).collect();
        mids.sort_unstable();
        Some(mids[mids.len() / 2])
    } else {
        None
    };

    for (host, info) in accum {
        let min_str = info
            .min_ts_ms
            .map(|t| unix_ms_to_offset_iso(t, tz_offset_min))
            .unwrap_or_else(|| String::from("unknown"));
        let max_str = info
            .max_ts_ms
            .map(|t| unix_ms_to_offset_iso(t, tz_offset_min))
            .unwrap_or_else(|| String::from("unknown"));

        let mut warnings: Vec<String> = Vec::new();
        if let Some(max_t) = info.max_ts_ms {
            // > 10 minutes into the future strongly suggests clock skew or UTC/KST timezone mismatch.
            if now_ms > 0 && max_t > now_ms + 600_000 {
                let ahead_min = (max_t - now_ms) / 60_000;
                warnings.push(format!(
                    "Future timestamp (+{ahead_min}m ahead of analyzer clock; verify NTP/timezone)"
                ));
            }
        }
        if let (Some(a), Some(b), Some(med)) = (info.min_ts_ms, info.max_ts_ms, global_median_mid) {
            // If this host's entire log range ends >24h before or starts >24h after median host activity
            let day_ms = 86_400_000i64;
            if b + day_ms < med || a > med + day_ms {
                warnings.push(String::from(
                    "Log window does not overlap median multi-host timeline (>24h drift or partial collection)",
                ));
            }
        }

        rows.push(HostTimeCoverage {
            host: host.clone(),
            total_events: info.total_events,
            domains: info.domains.iter().cloned().collect(),
            min_ts_ms: info.min_ts_ms,
            max_ts_ms: info.max_ts_ms,
            min_ts_utc: min_str,
            max_ts_utc: max_str,
            clock_skew_warning: warnings.join("; "),
        });
    }

    rows.sort_by(|a, b| {
        b.total_events
            .cmp(&a.total_events)
            .then_with(|| a.host.cmp(&b.host))
    });
    rows
}

/// Inputs required to infer missing corroborating logs.
pub struct CorroborationInput<'a> {
    pub findings: &'a [ForensicFinding],
    pub attack_attributions: &'a [AttackAttribution],
    pub kill_chains: &'a [KillChainMatch],
    pub domain_event_counts: &'a BTreeMap<String, u64>,
    pub event_id_counts: &'a BTreeMap<String, u64>,
    pub file_coverage: &'a [FileCoverageEntry],
    pub host_time_coverage: &'a [HostTimeCoverage],
    pub detected_log_gaps: &'a [String],
    pub web_stats: &'a WebOperationalStats,
    pub httperr_stats: &'a HttpErrStats,
    pub ad_stats: &'a AdOperationalStats,
    pub anti_forensics_detected: bool,
}

fn domain_count(counts: &BTreeMap<String, u64>, d: LogDomain) -> u64 {
    counts.get(d.as_str()).copied().unwrap_or(0)
}

fn has_file_hint(files: &[FileCoverageEntry], needles: &[&str]) -> bool {
    files.iter().any(|f| {
        let lower = format!("{} {} {}", f.path, f.format, f.detected_version).to_ascii_lowercase();
        needles.iter().any(|n| lower.contains(n))
    })
}

fn has_event_id(counts: &BTreeMap<String, u64>, eid: u32) -> bool {
    counts.get(&format!("EventID {eid}")).copied().unwrap_or(0) > 0
}

fn is_meaningful_host(h: &str) -> bool {
    let s = h.trim();
    if s.len() < 2 || s == "-" || s == "*" {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "unknown" | "localhost" | "127.0.0.1" | "::1" | "n/a" | "none" | "local" | "w3svc1"
    ) {
        return false;
    }
    // Exclude bare IPv4 addresses when checking hostnames
    if s.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    true
}

fn normalize_host_key(h: &str) -> String {
    let trimmed = h.trim().trim_end_matches('$');
    let short = trimmed.split('.').next().unwrap_or(trimmed);
    short.to_ascii_lowercase()
}

/// Infer all missing corroborating logs required to confirm, scope, or rule out detected threats.
#[must_use]
pub fn derive_missing_log_requests(input: &CorroborationInput<'_>) -> Vec<MissingLogRequest> {
    let mut requests: Vec<MissingLogRequest> = Vec::new();

    let win_events = domain_count(input.domain_event_counts, LogDomain::WindowsEvent);
    let ad_events = domain_count(input.domain_event_counts, LogDomain::ActiveDirectory);
    let iis_events = domain_count(input.domain_event_counts, LogDomain::IisW3c);
    let httperr_events = domain_count(input.domain_event_counts, LogDomain::HttpErr);
    let exch_events = domain_count(input.domain_event_counts, LogDomain::ExchangeServer);
    let linux_events = domain_count(input.domain_event_counts, LogDomain::LinuxSystem);
    let db_events = domain_count(input.domain_event_counts, LogDomain::DatabaseAudit);
    let net_events = domain_count(input.domain_event_counts, LogDomain::EdgeNetworkVpn);
    let virt_events = domain_count(input.domain_event_counts, LogDomain::VirtualizationBackup);

    let has_security_evtx = has_file_hint(input.file_coverage, &["security"])
        || has_event_id(input.event_id_counts, 4624)
        || has_event_id(input.event_id_counts, 4625)
        || has_event_id(input.event_id_counts, 4688);
    let has_sysmon = has_file_hint(input.file_coverage, &["sysmon"])
        || has_event_id(input.event_id_counts, 1)
        || has_event_id(input.event_id_counts, 3)
        || has_event_id(input.event_id_counts, 11);
    let has_powershell = has_file_hint(input.file_coverage, &["powershell", "consolehost_history"])
        || has_event_id(input.event_id_counts, 4104);
    let has_dns_log = has_file_hint(input.file_coverage, &["dns"])
        || input.event_id_counts.contains_key("EventID 22");

    // Hosts whose own logs are actually present in this dataset
    let collected_host_keys: BTreeSet<String> = input
        .host_time_coverage
        .iter()
        .filter(|h| h.total_events >= 1)
        .map(|h| normalize_host_key(&h.host))
        .collect();

    // -------------------------------------------------------------------------
    // 1. Lateral Movement Target / Source Host Blind-Spot Detection (CRITICAL)
    // -------------------------------------------------------------------------
    let mut missing_lateral_hosts: BTreeSet<String> = BTreeSet::new();
    let mut lateral_rule_samples: BTreeSet<String> = BTreeSet::new();
    for attr in input.attack_attributions {
        let is_lateral_or_remote = attr.severity >= Severity::Medium
            && (attr.rule_id.contains("LATERAL")
                || attr.rule_id.contains("PSEXEC")
                || attr.rule_id.contains("WMI")
                || attr.rule_id.contains("WINRM")
                || attr.rule_id.contains("RDP")
                || attr.rule_id.contains("SMB")
                || attr.rule_id.contains("RELAY")
                || attr.rule_id.contains("COERCE")
                || attr.rule_id.contains("DCSYNC")
                || attr.rule_id.contains("DC-")
                || attr.rule_id.contains("PTH")
                || attr.rule_id.contains("PTT")
                || attr.method.to_ascii_lowercase().contains("rdp")
                || attr.method.to_ascii_lowercase().contains("smb")
                || attr.method.to_ascii_lowercase().contains("winrm"));
        if !is_lateral_or_remote {
            continue;
        }
        for candidate in [&attr.target_server, &attr.source_host] {
            if is_meaningful_host(candidate) {
                let key = normalize_host_key(candidate);
                if !collected_host_keys.contains(&key) {
                    missing_lateral_hosts.insert(candidate.trim().to_string());
                    lateral_rule_samples.insert(attr.rule_id.clone());
                }
            }
        }
    }
    if !missing_lateral_hosts.is_empty() {
        let hosts_vec: Vec<String> = missing_lateral_hosts.into_iter().take(12).collect();
        let rules_str = lateral_rule_samples
            .into_iter()
            .take(5)
            .collect::<Vec<_>>()
            .join(", ");
        let host_list_str = hosts_vec.join(", ");
        requests.push(MissingLogRequest {
            priority: String::from("CRITICAL"),
            gap_id: String::from("GAP-REQ-LATERAL-TARGET"),
            trigger_summary_en: format!(
                "Lateral/remote attack activity ({rules_str}) referenced host(s) [{host_list_str}] whose own event logs are absent."
            ),
            trigger_summary_ko: format!(
                "측면 이동/원격 공격 징후({rules_str})에서 언급된 호스트 [{host_list_str}]의 자체 이벤트 로그가 현재 입력에 없습니다."
            ),
            missing_log_type_en: String::from(
                "Target/Source Host Security.evtx, System.evtx, Sysmon, WinRM, RDP TerminalServices logs",
            ),
            missing_log_type_ko: String::from(
                "연관 서버의 Security.evtx, System.evtx, Sysmon, WinRM, RDP(TerminalServices) 이벤트 로그",
            ),
            target_hosts: hosts_vec,
            expected_paths: vec![
                String::from(r"C:\Windows\System32\winevt\Logs\Security.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\System.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-Sysmon%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-TerminalServices-LocalSessionManager%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-WinRM%4Operational.evtx"),
            ],
            collection_command: String::from(
                r#"wevtutil epl Security .\Security.evtx /ow:true; wevtutil epl System .\System.evtx /ow:true; wevtutil epl Microsoft-Windows-Sysmon/Operational .\Sysmon.evtx /ow:true"#,
            ),
            forensic_purpose_en: String::from(
                "Confirms whether lateral movement actually succeeded on the destination server (4624 Type 3/10, 7045 service install, process execution).",
            ),
            forensic_purpose_ko: String::from(
                "대상 서버에서 실제 침투 성공 여부(4624 Type 3/10 로그온, 7045 악성 서비스 생성, 프로세스 실행)를 확정하기 위해 필수입니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 2. Web / Exchange Attack -> Missing Host Execution Logs (Security/Sysmon/PS)
    // -------------------------------------------------------------------------
    let web_attack_findings: Vec<&ForensicFinding> = input
        .findings
        .iter()
        .filter(|f| {
            f.severity >= Severity::Medium
                && matches!(
                    f.domain,
                    LogDomain::IisW3c | LogDomain::ExchangeServer | LogDomain::HttpErr
                )
        })
        .collect();
    if !web_attack_findings.is_empty() && (!has_security_evtx || (!has_sysmon && !has_powershell)) {
        let web_hosts: Vec<String> = web_attack_findings
            .iter()
            .map(|f| f.host.clone())
            .filter(|h| is_meaningful_host(h))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(8)
            .collect();
        let top_rules: Vec<String> = web_attack_findings
            .iter()
            .map(|f| f.rule_id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(5)
            .collect();
        let mut missing_items = Vec::new();
        let mut collect_cmds = Vec::new();
        let mut expected_paths = Vec::new();
        if !has_security_evtx {
            missing_items.push("Security.evtx (Event 4688/4624)");
            collect_cmds.push(r"wevtutil epl Security .\Security.evtx /ow:true");
            expected_paths.push(String::from(r"C:\Windows\System32\winevt\Logs\Security.evtx"));
        }
        if !has_sysmon {
            missing_items.push("Sysmon/Operational.evtx (Event 1/3/11)");
            collect_cmds.push(r"wevtutil epl Microsoft-Windows-Sysmon/Operational .\Sysmon.evtx /ow:true");
            expected_paths.push(String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-Sysmon%4Operational.evtx"));
        }
        if !has_powershell {
            missing_items.push("PowerShell/Operational.evtx (Event 4104)");
            collect_cmds.push(r"wevtutil epl Microsoft-Windows-PowerShell/Operational .\PowerShell.evtx /ow:true");
            expected_paths.push(String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-PowerShell%4Operational.evtx"));
        }
        let (trigger_en, trigger_ko, prio) = if !has_security_evtx {
            (
                format!(
                    "{} web/Exchange security finding(s) detected ({}), but host OS execution logs are missing.",
                    web_attack_findings.len(),
                    top_rules.join(", ")
                ),
                format!(
                    "웹/Exchange 침해 의심 탐지 {}건({})이 발견되었으나, 웹서버 내부 프로세스 실행(OS) 로그가 없습니다.",
                    web_attack_findings.len(),
                    top_rules.join(", ")
                ),
                String::from("CRITICAL"),
            )
        } else {
            (
                format!(
                    "{} web/Exchange security finding(s) detected ({}); Security log is present, but deeper Sysmon/PowerShell telemetry is recommended for complete process & script verification.",
                    web_attack_findings.len(),
                    top_rules.join(", ")
                ),
                format!(
                    "웹/Exchange 침해 의심 탐지 {}건({})에 대해 기본 Security 로그는 확보되었으나, 정밀 프로세스·스크립트 교차 검증을 위한 Sysmon/PowerShell 로그가 추가 필요합니다.",
                    web_attack_findings.len(),
                    top_rules.join(", ")
                ),
                String::from("HIGH"),
            )
        };
        requests.push(MissingLogRequest {
            priority: prio,
            gap_id: String::from("GAP-REQ-WEB-TO-HOST"),
            trigger_summary_en: trigger_en,
            trigger_summary_ko: trigger_ko,
            missing_log_type_en: missing_items.join(", "),
            missing_log_type_ko: format!("웹서버 호스트 실행 로그: {}", missing_items.join(", ")),
            target_hosts: if web_hosts.is_empty() {
                vec![String::from("(Affected Web/IIS/Exchange Server)")]
            } else {
                web_hosts
            },
            expected_paths,
            collection_command: collect_cmds.join("; "),
            forensic_purpose_en: String::from(
                "Proves whether a web exploit/webshell actually spawned w3wp.exe -> cmd.exe/powershell.exe, dropped files, or pivoted internally.",
            ),
            forensic_purpose_ko: String::from(
                "웹쉘·RCE 시도가 실제로 w3wp.exe 하위 cmd/PowerShell 실행, 파일 드롭, 내부 정찰로 이어졌는지 교차 증명합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 3. Anti-Forensics / Log Clearing / Multi-Day Log Gap -> External Corroboration
    // -------------------------------------------------------------------------
    // Only raise a CRITICAL anti-forensics request when genuine log clearing/tampering was detected,
    // or a MEDIUM advisory when multi-day log gaps co-occur with security findings. A clean
    // workstation/DevBox powered off over a weekend with 0 findings is NOT an anti-forensics incident.
    if input.anti_forensics_detected
        || (!input.detected_log_gaps.is_empty() && !input.findings.is_empty())
    {
        let gap_preview = input
            .detected_log_gaps
            .first()
            .cloned()
            .unwrap_or_else(|| String::from("Event 1102/104 log clearing or audit tampering detected"));
        let (prio, summary_en, summary_ko) = if input.anti_forensics_detected {
            (
                String::from("CRITICAL"),
                format!("Anti-forensics log tampering detected: {gap_preview}"),
                format!("로그 삭제(1102/104)·감사 정책 변조(4719) 감지: {gap_preview}"),
            )
        } else {
            (
                String::from("MEDIUM"),
                format!("Multi-day log coverage gap observed alongside alerts: {gap_preview}"),
                format!("보안 경보와 함께 다일 로그 수집 공백 감지(장비 종료 또는 로테이션 여부 확인): {gap_preview}"),
            )
        };
        requests.push(MissingLogRequest {
            priority: prio,
            gap_id: String::from("GAP-REQ-ANTIFORENSICS"),
            trigger_summary_en: summary_en,
            trigger_summary_ko: summary_ko,
            missing_log_type_en: String::from(
                "External Firewall/NAT/Proxy logs, AD Domain Controller logs, Central SIEM/Syslog export, DNS Server logs",
            ),
            missing_log_type_ko: String::from(
                "외부 방화벽/NAT/프록시 로그, AD 도메인 컨트롤러 로그, 중앙 SIEM/Syslog 서버 사본, DNS 쿼리 로그",
            ),
            target_hosts: vec![String::from("(Perimeter Firewall / AD DC / Central Syslog)")],
            expected_paths: vec![
                String::from("Firewall CEF/LEEF/Syslog export covering the missing dates"),
                String::from(r"DC: C:\Windows\System32\winevt\Logs\Security.evtx"),
                String::from(r"DNS: C:\Windows\System32\dns\dns.log"),
            ],
            collection_command: String::from(
                "Export perimeter firewall/NAT/DNS logs & AD DC Security.evtx for the entire gap window (+/- 48h)",
            ),
            forensic_purpose_en: String::from(
                "Reconstructs attacker activity during windows where local server logs were erased or rotated.",
            ),
            forensic_purpose_ko: String::from(
                "로컬 로그가 삭제되었거나 공백이 발생한 구간의 공격자 행적을 외부 장비·DC 로그로 복원합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 4. AD / Credential Theft -> Missing DC / ADCS / NTLM / DNS Channels
    // -------------------------------------------------------------------------
    let ad_findings_count = input
        .findings
        .iter()
        .filter(|f| f.domain == LogDomain::ActiveDirectory || f.rule_id.starts_with("AD-"))
        .count();
    let has_ntlm_log = has_file_hint(input.file_coverage, &["ntlm"]);
    let has_ds_log = has_file_hint(input.file_coverage, &["directory service", "adfs", "adcs"]);
    if ad_findings_count > 0 && (!has_ntlm_log || !has_ds_log || !has_dns_log) {
        let mut missing_dc = Vec::new();
        if !has_ds_log {
            missing_dc.push("Directory Service.evtx / ADCS / ADFS");
        }
        if !has_ntlm_log {
            missing_dc.push("Microsoft-Windows-NTLM/Operational.evtx");
        }
        if !has_dns_log {
            missing_dc.push("DNS Server.evtx / DNS Debug log");
        }
        requests.push(MissingLogRequest {
            priority: if input.ad_stats.cred_funnel_dc_takeover > 0
                || input.ad_stats.cred_funnel_ticket_pth_relay > 0
            {
                String::from("CRITICAL")
            } else {
                String::from("HIGH")
            },
            gap_id: String::from("GAP-REQ-AD-DC-CHANNELS"),
            trigger_summary_en: format!(
                "{ad_findings_count} Active Directory / credential-theft finding(s) detected, but auxiliary DC channels are missing."
            ),
            trigger_summary_ko: format!(
                "Active Directory·자격증명 탈취 탐지 {ad_findings_count}건이 발생했으나 보조 DC 채널 로그가 누락되었습니다."
            ),
            missing_log_type_en: missing_dc.join(", "),
            missing_log_type_ko: format!("AD 도메인 컨트롤러 추가 채널: {}", missing_dc.join(", ")),
            target_hosts: vec![String::from("(All Active Directory Domain Controllers & ADCS CA)")],
            expected_paths: vec![
                String::from(r"C:\Windows\System32\winevt\Logs\Directory Service.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-NTLM%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\DNS Server.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\AD FS%4Admin.evtx"),
            ],
            collection_command: String::from(
                r#"wevtutil epl "Directory Service" .\DirectoryService.evtx /ow:true; wevtutil epl Microsoft-Windows-NTLM/Operational .\NTLM.evtx /ow:true; wevtutil epl "DNS Server" .\DNSServer.evtx /ow:true"#,
            ),
            forensic_purpose_en: String::from(
                "Correlates NTLM relay sources, ADCS ESC1-15 certificate abuse, LDAP/DCSync queries, and internal DNS reconnaissance.",
            ),
            forensic_purpose_ko: String::from(
                "NTLM 릴레이 출발지, ADCS 인증서 악용(ESC1~15), LDAP/DCSync 복제, 내부 DNS 정찰을 완결 검증합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 5. Exchange Findings -> Missing Exchange Sub-Channels (HttpProxy/Cmdlet/MsgTracking/IIS)
    // -------------------------------------------------------------------------
    let exch_findings_count = input
        .findings
        .iter()
        .filter(|f| f.domain == LogDomain::ExchangeServer || f.rule_id.starts_with("EXCH-"))
        .count();
    let has_exch_cmdlet = has_file_hint(input.file_coverage, &["cmdletinfra", "cmdlet"]);
    let has_exch_msgtrack = has_file_hint(input.file_coverage, &["messagetracking", "msgtrk"]);
    if exch_findings_count > 0 && (!has_exch_cmdlet || !has_exch_msgtrack || iis_events == 0) {
        let mut missing_exch = Vec::new();
        if !has_exch_cmdlet {
            missing_exch.push("Exchange CmdletInfra (PowerShell/ECP)");
        }
        if !has_exch_msgtrack {
            missing_exch.push("Exchange MessageTracking");
        }
        if iis_events == 0 {
            missing_exch.push("IIS W3SVC1/W3SVC2 logs");
        }
        requests.push(MissingLogRequest {
            priority: String::from("HIGH"),
            gap_id: String::from("GAP-REQ-EXCHANGE-CHAIN"),
            trigger_summary_en: format!(
                "{exch_findings_count} Exchange intrusion finding(s) detected, but full Exchange forensic channels are incomplete."
            ),
            trigger_summary_ko: format!(
                "Exchange 서버 침해 의심 {exch_findings_count}건이 탐지되었으나 교차 검증용 Exchange 하위 로그가 일부 누락되었습니다."
            ),
            missing_log_type_en: missing_exch.join(", "),
            missing_log_type_ko: format!("Exchange 교차 검증 로그: {}", missing_exch.join(", ")),
            target_hosts: vec![String::from("(Exchange Mailbox / Client Access Server)")],
            expected_paths: vec![
                String::from(r"C:\Program Files\Microsoft\Exchange Server\V15\Logging\HttpProxy\"),
                String::from(r"C:\Program Files\Microsoft\Exchange Server\V15\Logging\CmdletInfra\"),
                String::from(r"C:\Program Files\Microsoft\Exchange Server\V15\TransportRoles\Logs\MessageTracking\"),
                String::from(r"C:\inetpub\logs\LogFiles\W3SVC1\"),
            ],
            collection_command: String::from(
                r#"Copy-Item -Recurse -ErrorAction SilentlyContinue "C:\Program Files\Microsoft\Exchange Server\V15\Logging\CmdletInfra","C:\Program Files\Microsoft\Exchange Server\V15\TransportRoles\Logs\MessageTracking" .\ExchangeExtra\"#,
            ),
            forensic_purpose_en: String::from(
                "Checks New-MailboxExportRequest/Transport Agent persistence and confirms whether confidential mail was exfiltrated.",
            ),
            forensic_purpose_ko: String::from(
                "사서함 내보내기(New-MailboxExportRequest)·Transport Agent 영속화 및 실제 메일 유출 여부를 확정합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 6. Ransomware / ShadowCopy / EDR Tampering -> Missing Backup / ESXi / NAS Logs
    // -------------------------------------------------------------------------
    let has_ransom_or_edr = input.findings.iter().any(|f| {
        f.rule_id.contains("SHADOW")
            || f.rule_id.contains("RANSOM")
            || f.rule_id.contains("BITLOCKER")
            || f.rule_id.contains("EDR")
            || f.rule_id.contains("DEFENDER")
            || f.rule_id.contains("BACKUP")
            || f.rule_id.contains("MASS-WRITE")
    });
    if has_ransom_or_edr && virt_events == 0 {
        requests.push(MissingLogRequest {
            priority: String::from("CRITICAL"),
            gap_id: String::from("GAP-REQ-RANSOMWARE-BACKUP"),
            trigger_summary_en: String::from(
                "Ransomware / ShadowCopy deletion / EDR tampering indicator detected, but virtualization & backup server logs are absent.",
            ),
            trigger_summary_ko: String::from(
                "랜섬웨어·섀도복사 삭제·EDR 무력화 징후가 탐지되었으나 백업/가상화(ESXi·Hyper-V)/NAS 로그가 없습니다.",
            ),
            missing_log_type_en: String::from(
                "ESXi/vCenter (hostd.log, vobd.log, shell.log), Hyper-V, Backup Server (Veeam/Commvault), File Server SMB 5145 logs",
            ),
            missing_log_type_ko: String::from(
                "ESXi/vCenter(hostd/vobd/shell.log), Hyper-V, 백업 서버(Veeam 등), 파일서버 SMB 5145 로그",
            ),
            target_hosts: vec![String::from("(ESXi / vCenter / Backup Server / File Server)")],
            expected_paths: vec![
                String::from("/var/log/hostd.log, /var/log/vobd.log, /var/log/shell.log (ESXi)"),
                String::from(r"C:\ProgramData\Veeam\Backup\ (Veeam)"),
                String::from(r"C:\Windows\System32\winevt\Logs\Security.evtx (File Server)"),
            ],
            collection_command: String::from(
                "Collect ESXi /var/log/{hostd,vobd,shell,auth}.log and Backup server job/audit logs immediately (read-only)",
            ),
            forensic_purpose_en: String::from(
                "Verifies whether attackers tampered with hypervisor snapshots, immutable backups, or SMB shares before encryption.",
            ),
            forensic_purpose_ko: String::from(
                "암호화 직전 백업 삭제·하이퍼바이저 SSH 침투·공유폴더 대량 변조 범위를 즉시 확인합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 7. C2 / DNS Tunneling / Large Exfiltration -> Missing Firewall / Proxy / DNS Debug
    // -------------------------------------------------------------------------
    let has_c2_or_exfil = !input.web_stats.top_large_downloads.is_empty()
        || input.findings.iter().any(|f| {
            f.rule_id.contains("BEACON")
                || f.rule_id.contains("DNS")
                || f.rule_id.contains("EXFIL")
                || f.rule_id.contains("TUNNEL")
                || f.rule_id.contains("C2")
                || f.rule_id.contains("REV-SHELL")
        });
    if has_c2_or_exfil && (net_events == 0 || !has_dns_log) {
        requests.push(MissingLogRequest {
            priority: String::from("HIGH"),
            gap_id: String::from("GAP-REQ-C2-FIREWALL-DNS"),
            trigger_summary_en: String::from(
                "C2 beaconing, tunneling, or large data transfer indicators detected without perimeter Firewall/Proxy or DNS Debug logs.",
            ),
            trigger_summary_ko: String::from(
                "C2 비커닝·터널링·대용량 전송 의심 징후가 있으나 경계 방화벽/프록시 또는 DNS 디버그 로그가 없습니다.",
            ),
            missing_log_type_en: String::from(
                "Perimeter Firewall/Proxy (CEF/LEEF/pfirewall.log) and Windows DNS Server Debug/Analytical logs",
            ),
            missing_log_type_ko: String::from(
                "경계 방화벽·프록시(CEF/LEEF/pfirewall.log) 및 Windows DNS 서버 디버그 로그",
            ),
            target_hosts: vec![String::from("(Firewall / Proxy / Internal DNS Server)")],
            expected_paths: vec![
                String::from(r"C:\Windows\System32\LogFiles\Firewall\pfirewall.log"),
                String::from(r"C:\Windows\System32\dns\dns.log"),
                String::from("Perimeter Firewall/WAF CEF or LEEF export"),
            ],
            collection_command: String::from(
                r#"Copy-Item -ErrorAction SilentlyContinue "C:\Windows\System32\LogFiles\Firewall\pfirewall*.log","C:\Windows\System32\dns\dns*.log" .\NetworkExtra\"#,
            ),
            forensic_purpose_en: String::from(
                "Quantifies actual outbound bytes exfiltrated and enumerates all C2 destination IPs/domains.",
            ),
            forensic_purpose_ko: String::from(
                "실제 외부 유출 바이트량과 전체 C2 목적지 IP/도메인 목록을 확정합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 8. IIS Traffic with Errors/Attacks -> Missing HTTPERR Log
    // -------------------------------------------------------------------------
    if iis_events > 0
        && httperr_events == 0
        && (input.web_stats.total_5xx > 0
            || input.web_stats.total_4xx > 50
            || !web_attack_findings.is_empty())
    {
        requests.push(MissingLogRequest {
            priority: String::from("MEDIUM"),
            gap_id: String::from("GAP-REQ-IIS-HTTPERR"),
            trigger_summary_en: format!(
                "IIS logs show {} 5xx / {} 4xx responses or web alerts, but kernel-level HTTPERR logs were not supplied.",
                input.web_stats.total_5xx, input.web_stats.total_4xx
            ),
            trigger_summary_ko: format!(
                "IIS 로그에 5xx {}건 / 4xx {}건 또는 웹 공격 경보가 있으나 커널 레벨 HTTPERR 로그가 미입력되었습니다.",
                input.web_stats.total_5xx, input.web_stats.total_4xx
            ),
            missing_log_type_en: String::from("Windows HTTP.sys HTTPERR logs (httperr*.log)"),
            missing_log_type_ko: String::from("Windows HTTP.sys 커널 에러 로그 (HTTPERR)"),
            target_hosts: vec![String::from("(IIS / Exchange Web Server)")],
            expected_paths: vec![String::from(r"C:\Windows\System32\LogFiles\HTTPERR\httperr*.log")],
            collection_command: String::from(
                r#"Copy-Item -ErrorAction SilentlyContinue "C:\Windows\System32\LogFiles\HTTPERR\*.log" .\HTTPERR\"#,
            ),
            forensic_purpose_en: String::from(
                "Captures malformed exploit packets, connection drops, AppOffline/QueueFull DoS, and requests rejected before reaching IIS W3C logs.",
            ),
            forensic_purpose_ko: String::from(
                "IIS W3C 로그에 남기 전에 HTTP.sys가 차단한 변조 익스플로잇 패킷, AppOffline, QueueFull DoS 원인을 확인합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 9. Proxy / NAT Blind-Spot (all attacking IPs are private RFC1918 & no XFF)
    // -------------------------------------------------------------------------
    let any_proxy_header = input.file_coverage.iter().any(|f| f.proxy_header_detected);
    let private_only_web_alerts = !web_attack_findings.is_empty()
        && !any_proxy_header
        && web_attack_findings
            .iter()
            .filter(|f| !f.source_ip.is_empty() && f.source_ip != "-")
            .all(|f| crate::model::is_private_or_loopback_ip(&f.source_ip));
    if private_only_web_alerts && net_events == 0 {
        requests.push(MissingLogRequest {
            priority: String::from("HIGH"),
            gap_id: String::from("GAP-REQ-NAT-PROXY-BLIND"),
            trigger_summary_en: String::from(
                "All web attack source IPs are internal/private addresses with no X-Forwarded-For header detected.",
            ),
            trigger_summary_ko: String::from(
                "웹 공격 출발지 IP가 모두 내부/사설 IP로만 기록되어 있으며 X-Forwarded-For 헤더가 없어 실제 외부 공격자 IP 식별이 불가합니다.",
            ),
            missing_log_type_en: String::from("WAF / L4 Load Balancer / Reverse Proxy / VPN Access Logs"),
            missing_log_type_ko: String::from("WAF · L4 로드밸런서 · 리버스 프록시 · VPN 접속 로그"),
            target_hosts: vec![String::from("(WAF / L4 Load Balancer / Reverse Proxy)")],
            expected_paths: vec![String::from("WAF/LB access log export matching the incident timestamps")],
            collection_command: String::from(
                "Export WAF / L4 / Reverse Proxy logs with original client IP, timestamp, URL, and NAT translation table",
            ),
            forensic_purpose_en: String::from(
                "Maps proxy/NAT internal IPs back to the real external attacker IP for blocking and GeoIP attribution.",
            ),
            forensic_purpose_ko: String::from(
                "프록시/NAT 뒤의 실제 외부 공격자 원본 IP를 식별해 방화벽 차단 및 GeoIP 추적을 완료합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 10. Linux Intrusion without auditd
    // -------------------------------------------------------------------------
    let linux_findings = input
        .findings
        .iter()
        .filter(|f| f.domain == LogDomain::LinuxSystem || f.rule_id.starts_with("LIN-"))
        .count();
    let has_auditd = has_file_hint(input.file_coverage, &["audit"]);
    if linux_findings > 0 && !has_auditd {
        requests.push(MissingLogRequest {
            priority: String::from("HIGH"),
            gap_id: String::from("GAP-REQ-LINUX-AUDITD"),
            trigger_summary_en: format!(
                "{linux_findings} Linux security finding(s) detected, but Linux auditd (EXECVE/SYSCALL) logs are missing."
            ),
            trigger_summary_ko: format!(
                "Linux 침해 의심 {linux_findings}건이 탐지되었으나 상세 명령 실행(auditd) 로그가 없습니다."
            ),
            missing_log_type_en: String::from("Linux /var/log/audit/audit.log, /var/log/cron, bash histories"),
            missing_log_type_ko: String::from("Linux auditd(/var/log/audit/audit.log), cron 및 웹/방화벽 로그"),
            target_hosts: vec![String::from("(Affected Linux Server)")],
            expected_paths: vec![
                String::from("/var/log/audit/audit.log*"),
                String::from("/var/log/auth.log* or /var/log/secure*"),
                String::from("/var/log/cron*"),
            ],
            collection_command: String::from(
                "sudo tar -czf linux_extra_logs.tar.gz /var/log/audit/ /var/log/auth.log* /var/log/secure* /var/log/cron* 2>/dev/null",
            ),
            forensic_purpose_en: String::from(
                "Reveals exact binary arguments (PROCTITLE/EXECVE), privilege escalation syscalls, and persistence cron jobs.",
            ),
            forensic_purpose_ko: String::from(
                "정확한 실행 명령 인자(PROCTITLE/EXECVE), 권한 상승 시스템콜, 영속화 크론탭 내역을 확인합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 11. Database Attack without OS / Firewall Corroboration
    // -------------------------------------------------------------------------
    let db_findings = input
        .findings
        .iter()
        .filter(|f| f.domain == LogDomain::DatabaseAudit || f.rule_id.starts_with("DB-"))
        .count();
    if db_findings > 0 && win_events == 0 && linux_events == 0 {
        requests.push(MissingLogRequest {
            priority: String::from("HIGH"),
            gap_id: String::from("GAP-REQ-DB-HOST-CORR"),
            trigger_summary_en: format!(
                "{db_findings} Database security finding(s) detected without underlying OS event logs."
            ),
            trigger_summary_ko: format!(
                "DB 침해/이상 탐지 {db_findings}건(xp_cmdshell 등)이 있으나 DB 서버의 OS 이벤트 로그가 없습니다."
            ),
            missing_log_type_en: String::from("DB Host OS Security.evtx / Sysmon or Linux auth/auditd logs"),
            missing_log_type_ko: String::from("DB 서버 OS Security.evtx / Sysmon 또는 Linux auth/auditd 로그"),
            target_hosts: vec![String::from("(Affected Database Server)")],
            expected_paths: vec![
                String::from(r"C:\Windows\System32\winevt\Logs\Security.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-Sysmon%4Operational.evtx"),
            ],
            collection_command: String::from(
                r#"wevtutil epl Security .\DB_Security.evtx /ow:true; wevtutil epl Microsoft-Windows-Sysmon/Operational .\DB_Sysmon.evtx /ow:true"#,
            ),
            forensic_purpose_en: String::from(
                "Verifies OS command execution spawned from DB engine (sqlservr.exe/postgres/mysqld) and data staging.",
            ),
            forensic_purpose_ko: String::from(
                "DB 엔진(sqlservr/postgres/mysqld)에서 실제 OS 명령 실행 및 파일 덤프/유출 여부를 확인합니다.",
            ),
        });
    }

    // -------------------------------------------------------------------------
    // 12. Clock Skew / Incomplete Core Security Channel Advisory
    // -------------------------------------------------------------------------
    let skewed_hosts: Vec<String> = input
        .host_time_coverage
        .iter()
        .filter(|h| !h.clock_skew_warning.is_empty())
        .map(|h| format!("{} ({})", h.host, h.clock_skew_warning))
        .take(6)
        .collect();
    if !skewed_hosts.is_empty() {
        requests.push(MissingLogRequest {
            priority: String::from("MEDIUM"),
            gap_id: String::from("GAP-REQ-CLOCK-SKEW"),
            trigger_summary_en: format!(
                "Timestamp drift or non-overlapping collection window detected: {}",
                skewed_hosts.join(" | ")
            ),
            trigger_summary_ko: format!(
                "서버 간 시계 오차 또는 로그 수집 기간 불일치 감지: {}",
                skewed_hosts.join(" | ")
            ),
            missing_log_type_en: String::from(
                "Time-aligned logs covering the same incident period across all servers (verify UTC vs local TZ)",
            ),
            missing_log_type_ko: String::from(
                "동일 사건 기간을 포괄하는 시간 정렬 로그(서버 NTP/UTC-KST 타임존 오차 확인 및 누락 기간 보충)",
            ),
            target_hosts: input
                .host_time_coverage
                .iter()
                .filter(|h| !h.clock_skew_warning.is_empty())
                .map(|h| h.host.clone())
                .take(8)
                .collect(),
            expected_paths: vec![String::from(
                "Re-export logs covering the exact incident date range across all servers",
            )],
            collection_command: String::from("w32tm /query /status  # Verify NTP offset on affected Windows hosts"),
            forensic_purpose_en: String::from(
                "Ensures accurate cross-host kill-chain ordering when correlating multiple servers.",
            ),
            forensic_purpose_ko: String::from(
                "여러 서버 로그를 교차 상관분석할 때 공격 단계 순서가 뒤바뀌지 않도록 타임라인을 정밀 동기화합니다.",
            ),
        });
    }

    // Also warn if Windows logs exist (or AD/Exchange/DB exist) yet Security.evtx itself is completely absent
    if (win_events > 0 || ad_events > 0 || exch_events > 0 || db_events > 0)
        && !has_security_evtx
        && !requests.iter().any(|r| r.gap_id == "GAP-REQ-WEB-TO-HOST")
    {
        requests.push(MissingLogRequest {
            priority: String::from("HIGH"),
            gap_id: String::from("GAP-REQ-WINDOWS-SECURITY"),
            trigger_summary_en: String::from(
                "Windows/AD/Exchange logs were scanned, but Windows Security.evtx (logon/process/privilege events) was not found.",
            ),
            trigger_summary_ko: String::from(
                "Windows/AD/Exchange 로그가 분석되었으나 핵심 보안 채널인 Security.evtx(로그온·프로세스·권한 이벤트)가 누락되었습니다.",
            ),
            missing_log_type_en: String::from("Windows Security.evtx"),
            missing_log_type_ko: String::from("Windows Security.evtx (필수 보안 감사 로그)"),
            target_hosts: vec![String::from("(Investigated Windows Server)")],
            expected_paths: vec![String::from(r"C:\Windows\System32\winevt\Logs\Security.evtx")],
            collection_command: String::from(r#"wevtutil epl Security .\Security.evtx /ow:true"#),
            forensic_purpose_en: String::from(
                "Without Security.evtx (4624/4625/4672/4688/4768/4769), absence of findings cannot rule out compromise.",
            ),
            forensic_purpose_ko: String::from(
                "Security.evtx 없이는 침해가 없었다고 단정할 수 없으므로 반드시 함께 수집해 통합 분석해야 합니다.",
            ),
        });
    }

    // 14. Pre-Ransomware High-Signal Channel Blind-Spot Detection (Defender / SMBServer / TaskScheduler / BITS / RDPClient / CodeIntegrity)
    let has_pre_ransom_trigger = input.findings.iter().any(|f| {
        f.severity >= Severity::High
            && (f.rule_id.starts_with("RANSOM-PRE-")
                || matches!(
                    f.rule_id.as_str(),
                    "AD-DCSYNC-001"
                        | "AD-GPO-TASK-DEPLOY-036"
                        | "AD-SHADOWCOPY-019"
                        | "AD-ZEROLOGON-032"
                        | "AD-PRIV-GROUP-004"
                        | "INFRA-SMB-RANSOM-SPIKE-004"
                        | "WIN-RANSOM-WIPER-MBR-001"
                        | "WIN-PSEXEC-LATERAL-004"
                        | "WIN-LOG-CLEAR-001"
                ))
    });
    let has_defender_evtx = has_file_hint(input.file_coverage, &["defender"])
        || has_event_id(input.event_id_counts, 5001)
        || has_event_id(input.event_id_counts, 5007)
        || has_event_id(input.event_id_counts, 1116);
    let has_smb_audit = has_file_hint(input.file_coverage, &["smbserver", "smbclient"]);
    let has_tasksched = has_file_hint(input.file_coverage, &["taskscheduler"])
        || has_event_id(input.event_id_counts, 106)
        || has_event_id(input.event_id_counts, 200);
    let has_rdp_client = has_file_hint(input.file_coverage, &["rdpclient"]);
    let has_codeintegrity = has_file_hint(input.file_coverage, &["codeintegrity", "applocker"]);

    if has_pre_ransom_trigger
        && (!has_defender_evtx || !has_smb_audit || !has_tasksched || !has_rdp_client || !has_codeintegrity)
    {
        let mut missing_pr = Vec::new();
        if !has_defender_evtx {
            missing_pr.push("Windows Defender/Operational (5001/5007/1116)");
        }
        if !has_smb_audit {
            missing_pr.push("SMBServer/Security & Audit");
        }
        if !has_tasksched {
            missing_pr.push("TaskScheduler/Operational (106/200)");
        }
        if !has_rdp_client {
            missing_pr.push("TerminalServices-RDPClient/Operational (outbound RDP)");
        }
        if !has_codeintegrity {
            missing_pr.push("CodeIntegrity/Operational (BYOVD driver loads)");
        }
        requests.push(MissingLogRequest {
            priority: String::from("CRITICAL"),
            gap_id: String::from("GAP-REQ-RANSOMWARE-PRECURSOR"),
            trigger_summary_en: String::from(
                "High-risk AD / Pre-Ransomware precursor indicators were detected, but key ransomware-investigation EVTX channels are absent.",
            ),
            trigger_summary_ko: String::from(
                "AD 핵심 자산·랜섬웨어 전조 의심 신호가 탐지되었으나, 랜섬웨어 사전 준비(Defender 예외·SMB 스테이징·예약작업·아웃바운드 RDP·BYOVD)를 확정할 핵심 EVTX 채널이 누락되었습니다.",
            ),
            missing_log_type_en: missing_pr.join(", "),
            missing_log_type_ko: format!("랜섬웨어 전조 정밀 검증 채널: {}", missing_pr.join(", ")),
            target_hosts: vec![String::from("(Domain Controllers, File/Backup Servers & Jump Hosts)")],
            expected_paths: vec![
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-Windows Defender%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-SMBServer%4Security.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-SMBServer%4Audit.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-TaskScheduler%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-Bits-Client%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-TerminalServices-RDPClient%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Microsoft-Windows-CodeIntegrity%4Operational.evtx"),
                String::from(r"C:\Windows\System32\winevt\Logs\Application.evtx"),
            ],
            collection_command: String::from(
                r#"fdai-log-win analyze <logs> --emit-collect-script collect_extra.ps1 --emit-triage-script investigate_incident.ps1"#,
            ),
            forensic_purpose_en: String::from(
                "Confirms or rules out active pre-ransomware preparation: AV exclusions, BYOVD EDR killers, SMB payload staging, GPO task execution, and outbound lateral RDP pivots.",
            ),
            forensic_purpose_ko: String::from(
                "백신 예외 추가·BYOVD EDR 무력화·SMB 페이로드 배포·GPO 예약작업 실행·아웃바운드 RDP 확산을 확정/배제하여 암호화 직전 골든타임 대응을 가능하게 합니다.",
            ),
        });
    }

    // Sort strictly by priority: CRITICAL > HIGH > MEDIUM, then gap_id
    let prio_rank = |p: &str| -> u8 {
        match p {
            "CRITICAL" => 0,
            "HIGH" => 1,
            _ => 2,
        }
    };
    requests.sort_by(|a, b| {
        prio_rank(&a.priority)
            .cmp(&prio_rank(&b.priority))
            .then_with(|| a.gap_id.cmp(&b.gap_id))
    });

    let _ = (input.kill_chains, input.httperr_stats);
    requests
}
