//! Shared bilingual (KO/EN) security glossary, attack-pattern explanations, log-format
//! labels, and server-by-server executive summary builders for HTML and Excel reports.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::model::OnPremAnalysisReport;
use crate::ontology_inference::EpistemicStatus;
use crate::rules_catalog::lookup_rule_display;
use crate::xlsx_report::Masker;

/// Detailed bilingual explanation for a security term, attack technique, or key Event ID.
#[derive(Clone, Copy, Debug)]
pub struct GlossaryEntry {
    pub id: &'static str,
    pub category_ko: &'static str,
    pub category_en: &'static str,
    pub term_ko: &'static str,
    pub term_en: &'static str,
    pub summary_ko: &'static str,
    pub summary_en: &'static str,
    pub risk_ko: &'static str,
    pub risk_en: &'static str,
    pub action_ko: &'static str,
    pub action_en: &'static str,
    /// Optional rule-ID prefixes or keywords that mark this entry as directly relevant to the run.
    pub match_prefixes: &'static [&'static str],
}

/// Aggregated summary of analyzed log files grouped by human-friendly log format.
#[derive(Clone, Debug)]
pub struct LogFormatSummary {
    pub format_code: String,
    pub label: String,
    pub file_count: usize,
    pub events_seen: u64,
    pub total_bytes: u64,
}

/// High-level status for one analyzed server in the top executive overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerStatusLevel {
    Critical,
    High,
    Watch,
    Clean,
}

impl ServerStatusLevel {
    #[must_use]
    pub const fn label(self, loc: WorkbookLocale) -> &'static str {
        match (self, loc) {
            (Self::Critical, WorkbookLocale::Ko) => "즉시 대응 필요",
            (Self::Critical, WorkbookLocale::En) => "Immediate Action",
            (Self::High, WorkbookLocale::Ko) => "정밀 점검 필요",
            (Self::High, WorkbookLocale::En) => "Needs Investigation",
            (Self::Watch, WorkbookLocale::Ko) => "방어됨 · 주의",
            (Self::Watch, WorkbookLocale::En) => "Blocked / Watch",
            (Self::Clean, WorkbookLocale::Ko) => "이상 없음",
            (Self::Clean, WorkbookLocale::En) => "Normal",
        }
    }

    #[must_use]
    pub const fn pill_class(self) -> &'static str {
        match self {
            Self::Critical => "pill-crit",
            Self::High => "pill-high",
            Self::Watch => "pill-med",
            Self::Clean => "pill-ok",
        }
    }
}

/// Server-by-server executive overview row shared by HTML top summary and Excel Server Summary sheet.
#[derive(Clone, Debug)]
pub struct ServerOverviewRow {
    pub host_display: String,
    pub status: ServerStatusLevel,
    pub risk_score: u32,
    pub critical_hits: u64,
    pub high_hits: u64,
    pub medium_hits: u64,
    pub total_hits: u64,
    pub issue_summary: String,
    pub top_patterns: String,
    pub first_action: String,
}

/// Convert internal parser format codes into clear Korean/English log source labels.
#[must_use]
pub fn format_display_label(format_code: &str, loc: WorkbookLocale) -> &'static str {
    let f = format_code.to_ascii_lowercase();
    if f.contains("evtx") || f.contains("winevt") {
        loc.pick("Windows Event Log (EVTX)", "Windows 이벤트 로그 (EVTX)")
    } else if f.contains("windowsxml") || f.contains("windows_xml") || f.contains("xml") {
        loc.pick("Windows Event Log (XML)", "Windows 이벤트 로그 (XML)")
    } else if f.contains("windowseventcsv") || f.contains("windows_event") {
        loc.pick("Windows Event Log (CSV)", "Windows 이벤트 로그 (CSV)")
    } else if f.contains("httperr") {
        loc.pick("HTTP.SYS Error Log (HTTPERR)", "HTTP.SYS 커널 오류 로그 (HTTPERR)")
    } else if f.contains("iis") || f.contains("w3c") {
        loc.pick("IIS Web Server Log (W3C)", "IIS 웹 서버 로그 (W3C)")
    } else if f.contains("exchange") || f.contains("httpproxy") || f.contains("smtpreceive") {
        loc.pick("Exchange Server Log", "Exchange Server 로그")
    } else if f.contains("firewall") || f.contains("pfirewall") {
        loc.pick("Windows Firewall Log", "Windows 방화벽 로그")
    } else if f.contains("psreadline") || f.contains("powershell") {
        loc.pick("PowerShell History / Log", "PowerShell 명령 이력 로그")
    } else if f.contains("netstat") {
        loc.pick("Network Connection Snapshot (Netstat)", "네트워크 연결 정보 (Netstat)")
    } else if f.contains("syslog") || f.contains("auth") {
        loc.pick("Linux / Appliance Syslog", "시스템 · 장비 로그 (Syslog)")
    } else if f.contains("json") || f.contains("jsonl") {
        loc.pick("Structured JSON Log", "JSON 구조화 로그")
    } else if f.contains("csv") {
        loc.pick("CSV Audit / Export Log", "CSV 감사 · 추출 로그")
    } else if f.contains("zip") {
        loc.pick("Compressed Log Archive (ZIP)", "압축 로그 아카이브 (ZIP)")
    } else {
        loc.pick("Text / General Server Log", "일반 텍스트 서버 로그")
    }
}

/// Group analyzed evidence files by human-readable log type.
#[must_use]
pub fn summarize_analyzed_logs(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> Vec<LogFormatSummary> {
    let mut map: BTreeMap<String, LogFormatSummary> = BTreeMap::new();
    for fc in &report.file_coverage {
        let label = format_display_label(&fc.format, loc).to_string();
        let entry = map.entry(label.clone()).or_insert_with(|| LogFormatSummary {
            format_code: fc.format.clone(),
            label,
            file_count: 0,
            events_seen: 0,
            total_bytes: 0,
        });
        entry.file_count += 1;
        entry.events_seen = entry.events_seen.saturating_add(fc.events_seen);
        entry.total_bytes = entry.total_bytes.saturating_add(fc.file_size_bytes);
    }
    let mut out: Vec<LogFormatSummary> = map.into_values().collect();
    out.sort_by(|a, b| {
        b.events_seen
            .cmp(&a.events_seen)
            .then_with(|| b.file_count.cmp(&a.file_count))
            .then_with(|| a.label.cmp(&b.label))
    });
    out
}

/// Return a human-friendly title & plain-language explanation for a kill-chain stage key.
#[must_use]
pub fn stage_label_and_explanation(stage_key: &str, loc: WorkbookLocale) -> (&'static str, &'static str) {
    match stage_key {
        "recon" => (
            loc.pick("Reconnaissance", "사전 정찰"),
            loc.pick(
                "Scanning open ports, directory paths, Active Directory accounts, or vulnerable web endpoints before exploiting.",
                "본격적인 침투 전 열린 포트, 웹 경로, AD 계정·그룹 구조 등 공격 대상을 탐색하는 단계입니다.",
            ),
        ),
        "initial_access" => (
            loc.pick("Initial Access", "최초 침투"),
            loc.pick(
                "Gaining an initial foothold via exposed web apps, Exchange/IIS vulnerabilities, VPN, or brute-forced RDP/SMB logins.",
                "외부 노출 웹 취약점, Exchange/IIS, VPN, RDP/SMB 무차별 대입 등을 통해 서버 내부로 처음 진입하는 단계입니다.",
            ),
        ),
        "execution" => (
            loc.pick("Execution", "악성 코드 실행"),
            loc.pick(
                "Running attacker-controlled commands or scripts such as webshells, encoded PowerShell, or built-in Windows tools (LOLBins).",
                "웹쉘, 인코딩된 PowerShell, 시스템 내장 도구(LOLBins) 등을 이용해 서버에서 공격자 명령을 실행하는 단계입니다.",
            ),
        ),
        "persistence" => (
            loc.pick("Persistence", "지속성 확보"),
            loc.pick(
                "Planting scheduled tasks, hidden services, registry Run keys, or rogue accounts so access survives reboots.",
                "재부팅 후에도 접근을 유지하기 위해 예약 작업, 위장 서비스, 레지스트리, 숨김 계정 등을 심어두는 단계입니다.",
            ),
        ),
        "privilege_escalation" => (
            loc.pick("Privilege Escalation", "권한 상승"),
            loc.pick(
                "Elevating from a normal user or web worker account to local Administrator, SYSTEM, or Domain Admin.",
                "일반 계정이나 웹 서비스 계정에서 로컬 관리자(SYSTEM) 또는 도메인 관리자 권한으로 권한을 높이는 단계입니다.",
            ),
        ),
        "priv_cred" => (
            loc.pick("Privilege & Credential Theft", "권한 상승 · 자격 증명 탈취"),
            loc.pick(
                "Stealing LSASS/NTDS credentials, Kerberos tickets, or elevating privileges toward SYSTEM and Domain Admin.",
                "LSASS 메모리·NTDS 해시·Kerberos 티켓을 탈취하거나 SYSTEM·도메인 관리자 권한으로 상승하는 치명적 단계입니다.",
            ),
        ),
        "defense_evasion" | "evasion" => (
            loc.pick("Defense Evasion", "방어 회피 · 흔적 인멸"),
            loc.pick(
                "Disabling antivirus/Defender, clearing Windows Event Logs (1102/104), or obfuscating commands to hide activity.",
                "보안 로그 삭제(Event 1102/104), 백신 비활성화, 명령 난독화 등으로 탐지와 추적을 방해하는 단계입니다.",
            ),
        ),
        "credential_access" => (
            loc.pick("Credential Access", "자격 증명 탈취"),
            loc.pick(
                "Stealing passwords, NTLM hashes, Kerberos tickets, LSASS memory, or AD NTDS.dit secrets for broader takeover.",
                "LSASS 메모리, NTLM 해시, Kerberos 티켓(Kerberoasting), AD 복제(DCSync) 등으로 계정 암호를 탈취하는 단계입니다.",
            ),
        ),
        "lateral_movement" | "lateral" => (
            loc.pick("Lateral Movement", "내부 확산 (횡적 이동)"),
            loc.pick(
                "Moving from the initial server to other internal servers or Domain Controllers via RDP, SMB, WinRM, remote services, or WMI.",
                "최초 침투 서버에서 RDP, SMB, WinRM, 원격 서비스, WMI 등을 통해 다른 내부 서버나 AD 서버로 확산하는 단계입니다.",
            ),
        ),
        "impact_exfil" | "exfil_impact" => (
            loc.pick("Impact & Exfiltration", "피해 유발 · 데이터 유출"),
            loc.pick(
                "Deleting backups/shadow copies, encrypting volumes (ransomware), wiping disks, or transferring sensitive files outside.",
                "볼륨 섀도 복사본·백업 삭제, 랜섬웨어 암호화, 대량 기밀 파일 외부 유출 등 직접적인 피해를 일으키는 단계입니다.",
            ),
        ),
        _ => (
            loc.pick("Security Stage", "보안 분석 단계"),
            loc.pick(
                "Correlated security event stage mapped to the MITRE ATT&CK lifecycle.",
                "MITRE ATT&CK 공격 수명 주기에 매핑된 보안 활동 단계입니다.",
            ),
        ),
    }
}

fn canonical_server_key(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('.');
    let lower = trimmed.to_ascii_lowercase();
    if lower.is_empty() || lower.parse::<std::net::IpAddr>().is_ok() {
        return lower;
    }
    lower.split('.').next().unwrap_or(&lower).to_string()
}

/// Build a concise server-by-server problem overview for the top of both HTML and Excel reports.
/// Merges NetBIOS shortnames (`EXCH-MAIL01`) and FQDNs (`EXCH-MAIL01.corp.local`) into a single
/// canonical row per physical/virtual server.
#[must_use]
pub(crate) fn summarize_affected_servers(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> Vec<ServerOverviewRow> {
    // Map canonical host key -> highest-severity episode status & details.
    let mut host_episode_status: BTreeMap<String, EpistemicStatus> = BTreeMap::new();
    let mut host_episode_risk: BTreeMap<String, u32> = BTreeMap::new();
    let mut host_episode_action: BTreeMap<String, String> = BTreeMap::new();
    let mut host_episode_rules: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for ep in &report.ontology_inference.episodes {
        let action_txt = loc.pick(&ep.recommended_first_step_en, &ep.recommended_first_step_ko);
        for h in &ep.affected_hosts {
            let key = canonical_server_key(h);
            if key.is_empty() || key == "-" || key == "unknown" {
                continue;
            }
            let cur_st = host_episode_status
                .entry(key.clone())
                .or_insert(ep.epistemic_status);
            if ep.epistemic_status > *cur_st {
                *cur_st = ep.epistemic_status;
                host_episode_action.insert(key.clone(), action_txt.to_string());
            } else {
                host_episode_action
                    .entry(key.clone())
                    .or_insert_with(|| action_txt.to_string());
            }
            let cur_risk = host_episode_risk.entry(key.clone()).or_insert(0);
            if ep.risk_score > *cur_risk {
                *cur_risk = ep.risk_score;
            }
            let rset = host_episode_rules.entry(key).or_default();
            for r in &ep.rule_ids {
                rset.insert(r.clone());
            }
        }
    }

    // Merge host_profiles that share the same canonical shortname (e.g. EXCH-MAIL01 & EXCH-MAIL01.corp.local).
    struct MergedHost {
        display_raw: String,
        critical_hits: u64,
        high_hits: u64,
        medium_hits: u64,
        risk_score: u64,
        rule_ids: BTreeSet<String>,
    }
    let mut merged: BTreeMap<String, MergedHost> = BTreeMap::new();
    for hp in &report.host_profiles {
        let raw_host = hp.host.trim();
        if raw_host.is_empty() || raw_host == "-" {
            continue;
        }
        let key = canonical_server_key(raw_host);
        let entry = merged.entry(key).or_insert_with(|| MergedHost {
            display_raw: raw_host.to_string(),
            critical_hits: 0,
            high_hits: 0,
            medium_hits: 0,
            risk_score: 0,
            rule_ids: BTreeSet::new(),
        });
        if raw_host.len() > entry.display_raw.len() {
            entry.display_raw = raw_host.to_string();
        }
        entry.critical_hits = entry.critical_hits.saturating_add(hp.critical_hits);
        entry.high_hits = entry.high_hits.saturating_add(hp.high_hits);
        entry.medium_hits = entry.medium_hits.saturating_add(hp.medium_hits);
        entry.risk_score = entry.risk_score.max(hp.risk_score);
        for r in &hp.rule_ids {
            entry.rule_ids.insert(r.clone());
        }
    }

    let mut rows: Vec<ServerOverviewRow> = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();

    for (key, hp) in merged {
        seen_keys.insert(key.clone());

        let ep_st = host_episode_status.get(&key).copied();
        let ep_risk = host_episode_risk.get(&key).copied().unwrap_or(0);
        let risk = ep_risk.max(hp.risk_score.min(100) as u32);
        let total_hits = hp
            .critical_hits
            .saturating_add(hp.high_hits)
            .saturating_add(hp.medium_hits);

        let status = match ep_st {
            Some(EpistemicStatus::ConfirmedIntrusion) => ServerStatusLevel::Critical,
            Some(EpistemicStatus::SuspectedCompromise) => ServerStatusLevel::High,
            Some(EpistemicStatus::DeflectedProbe) => ServerStatusLevel::Watch,
            Some(EpistemicStatus::OperationalOrBenign) => {
                if hp.critical_hits > 0 {
                    ServerStatusLevel::High
                } else {
                    ServerStatusLevel::Clean
                }
            }
            None => {
                if hp.critical_hits > 0 {
                    ServerStatusLevel::Critical
                } else if hp.high_hits > 0 {
                    ServerStatusLevel::High
                } else if hp.medium_hits > 0 {
                    ServerStatusLevel::Watch
                } else {
                    ServerStatusLevel::Clean
                }
            }
        };

        let mut rule_titles: Vec<String> = Vec::new();
        let mut rule_ids: Vec<String> = hp.rule_ids.iter().cloned().collect();
        if let Some(extra) = host_episode_rules.get(&key) {
            for r in extra {
                if !rule_ids.contains(r) {
                    rule_ids.push(r.clone());
                }
            }
        }
        for rid in rule_ids.iter().take(3) {
            let (title_en, title_ko, _, _, _) = lookup_rule_display(rid);
            let t = loc.pick(&title_en, &title_ko);
            if !t.is_empty() && !rule_titles.iter().any(|x| x == t) {
                rule_titles.push(t.to_string());
            }
        }
        let top_patterns = if rule_titles.is_empty() {
            loc.pick("No high-risk pattern detected", "특이 공격 패턴 없음").to_string()
        } else {
            rule_titles.join(" · ")
        };

        let issue_summary = match status {
            ServerStatusLevel::Critical => match loc {
                WorkbookLocale::Ko => format!(
                    "실제 실행 또는 다단계 침투 정황이 확인되었습니다 (긴급 {}건 · 높음 {}건). 주요 패턴: {}",
                    hp.critical_hits, hp.high_hits, top_patterns
                ),
                WorkbookLocale::En => format!(
                    "Verified execution or multi-stage intrusion indicators observed ({} CRITICAL, {} HIGH). Key patterns: {}",
                    hp.critical_hits, hp.high_hits, top_patterns
                ),
            },
            ServerStatusLevel::High => match loc {
                WorkbookLocale::Ko => format!(
                    "의심 보안 이벤트가 탐지되어 원본 로그 확인이 필요합니다 (긴급 {}건 · 높음 {}건 · 보통 {}건). 주요 패턴: {}",
                    hp.critical_hits, hp.high_hits, hp.medium_hits, top_patterns
                ),
                WorkbookLocale::En => format!(
                    "Suspicious security activity requires verification ({} CRITICAL, {} HIGH, {} MEDIUM). Key patterns: {}",
                    hp.critical_hits, hp.high_hits, hp.medium_hits, top_patterns
                ),
            },
            ServerStatusLevel::Watch => match loc {
                WorkbookLocale::Ko => format!(
                    "외부 스캔·차단 시도 또는 경미한 이상 징후 {}건이 관측되었으나 실제 침해 실행 흔적은 확인되지 않았습니다.",
                    total_hits
                ),
                WorkbookLocale::En => format!(
                    "{} deflected probe(s) or minor anomaly event(s) observed with no confirmed execution impact.",
                    total_hits
                ),
            },
            ServerStatusLevel::Clean => loc
                .pick(
                    "No intrusion indicators detected; only routine operational or benign events were observed.",
                    "침해 징후가 발견되지 않았으며 정상 운영 또는 단순 가용성 이벤트만 관측되었습니다.",
                )
                .to_string(),
        };

        let first_action = host_episode_action
            .get(&key)
            .cloned()
            .unwrap_or_else(|| match status {
                ServerStatusLevel::Critical => loc
                    .pick(
                        "Isolate host, inspect running processes/sessions, reset exposed credentials, and preserve logs.",
                        "즉시 서버 격리 검토, 활성 세션·프로세스 점검, 관련 계정 암호 초기화 및 원본 로그 보전",
                    )
                    .to_string(),
                ServerStatusLevel::High => loc
                    .pick(
                        "Verify alerts against raw Windows/IIS/AD logs and confirm whether activity was authorized.",
                        "원본 Windows·IIS·AD 로그에서 정상 작업 여부를 교차 확인하고 미승인 시 즉시 차단",
                    )
                    .to_string(),
                ServerStatusLevel::Watch => loc
                    .pick(
                        "Review WAF/firewall blocking policies and confirm no 200 OK responses occurred on probed paths.",
                        "WAF·방화벽 차단 정책을 점검하고 공격 경로에 200 OK 정상 응답이 없었는지 재확인",
                    )
                    .to_string(),
                ServerStatusLevel::Clean => loc
                    .pick(
                        "Maintain audit logging and periodic monitoring.",
                        "현재 감사 로그 수집 상태를 유지하며 정기 점검 지속",
                    )
                    .to_string(),
            });

        rows.push(ServerOverviewRow {
            host_display: masker.mask_host(&hp.display_raw),
            status,
            risk_score: risk,
            critical_hits: hp.critical_hits,
            high_hits: hp.high_hits,
            medium_hits: hp.medium_hits,
            total_hits,
            issue_summary,
            top_patterns,
            first_action,
        });
    }

    // Also include observed clean hosts from `host_time_coverage` that had zero findings so the
    // reader explicitly sees which servers were analyzed and found clean.
    for htc in &report.host_time_coverage {
        let raw_host = htc.host.trim();
        if raw_host.is_empty() || raw_host == "-" || raw_host.eq_ignore_ascii_case("unknown") {
            continue;
        }
        let key = canonical_server_key(raw_host);
        if seen_keys.contains(&key) {
            continue;
        }
        seen_keys.insert(key);
        rows.push(ServerOverviewRow {
            host_display: masker.mask_host(raw_host),
            status: ServerStatusLevel::Clean,
            risk_score: 0,
            critical_hits: 0,
            high_hits: 0,
            medium_hits: 0,
            total_hits: 0,
            issue_summary: loc
                .pick(
                    "Analyzed logs for this server show no intrusion indicators.",
                    "해당 서버의 분석 로그에서 보안 침해 징후가 확인되지 않았습니다.",
                )
                .to_string(),
            top_patterns: loc.pick("None detected", "탐지된 위협 없음").to_string(),
            first_action: loc
                .pick("Maintain standard monitoring", "정상 상태 유지 및 감사 로그 보관 지속")
                .to_string(),
        });
    }

    rows.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| b.risk_score.cmp(&a.risk_score))
            .then_with(|| b.total_hits.cmp(&a.total_hits))
            .then_with(|| a.host_display.cmp(&b.host_display))
    });
    rows
}

/// Core bilingual security glossary & Windows/AD/Exchange/Web attack-pattern reference catalog.
pub const SECURITY_GLOSSARY: &[GlossaryEntry] = &[
    GlossaryEntry {
        id: "TERM-PRIORITY",
        category_ko: "보고서 읽는 법",
        category_en: "Reading Guide",
        term_ko: "대응 우선순위 (P0 · P1 · P2 · P3)",
        term_en: "Response Priority Tiers (P0 - P3)",
        summary_ko: "P0(15분 이내 즉시 격리·차단), P1(1시간 이내 정밀 검증 및 추가 로그 확보), P2(24시간 이내 방어 설정 강화), P3(주간 감사 정책·상시 관리) 순으로 조치 시급도를 구분한 기준입니다.",
        summary_en: "Action urgency tiers: P0 (contain within 15 min), P1 (verify within 1 hr), P2 (harden within 24 hr), and P3 (routine audit hygiene).",
        risk_ko: "P0 항목을 지연하면 공격자가 도메인 관리자 권한을 장악하거나 랜섬웨어 확산·증거 삭제로 이어질 수 있습니다.",
        risk_en: "Delaying P0 containment allows lateral spread, Domain Admin takeover, evidence wiping, or ransomware deployment.",
        action_ko: "반드시 P0 → P1 → P2 → P3 순서로 체크하며 조치하고, 조치 후 동일 계정·IP의 추가 활동이 없는지 확인하세요.",
        action_en: "Execute P0 before P1/P2/P3 and verify zero renewed activity from the same IP or account afterward.",
        match_prefixes: &[],
    },
    GlossaryEntry {
        id: "TERM-KILLCHAIN",
        category_ko: "보고서 읽는 법",
        category_en: "Reading Guide",
        term_ko: "공격 단계 (Kill-Chain / MITRE ATT&CK)",
        term_en: "Attack Lifecycle (Kill-Chain / MITRE ATT&CK)",
        summary_ko: "해킹 사고가 '정찰 → 최초 침투 → 실행 → 지속성 확보 → 권한 상승 → 방어 회피 → 자격 증명 탈취 → 내부 확산 → 피해 유발' 순으로 전개되는 국제 표준 분류 체계입니다.",
        summary_en: "Standardized progression of an intrusion from Reconnaissance and Initial Access through Execution, Credential Theft, Lateral Movement, and Impact.",
        risk_ko: "단일 단계 이벤트보다 2단계 이상이 시간순으로 연결될수록 실제 침해 사고일 가능성이 급격히 높아집니다.",
        risk_en: "Two or more chronologically linked stages sharply raise the likelihood of an active intrusion rather than an isolated scan.",
        action_ko: "공격 단계 히트맵에서 후반 단계(자격 증명 탈취·내부 확산·방어 회피·피해 유발)에 수치가 잡힌 항목부터 우선 조사하세요.",
        action_en: "Prioritize alerts in later lifecycle stages (Credential Access, Lateral Movement, Defense Evasion, Impact).",
        match_prefixes: &[],
    },
    GlossaryEntry {
        id: "TERM-IOC",
        category_ko: "보고서 읽는 법",
        category_en: "Reading Guide",
        term_ko: "침해 지표 (IoC, Indicator of Compromise)",
        term_en: "Indicator of Compromise (IoC)",
        summary_ko: "공격에 사용된 외부 IP 주소, 악성 웹쉘 경로(URI), 침해 의심 계정, 악성 파일 해시 등 침해 사실을 식별하고 차단 정책에 바로 입력할 수 있는 핵심 단서입니다.",
        summary_en: "Observable artifacts such as attacker IPs, webshell URIs, compromised accounts, or file hashes used for blocking and hunting.",
        risk_ko: "IoC를 방화벽·WAF·EDR·AD에 즉시 반영하지 않으면 공격자가 동일 경로로 재침투할 수 있습니다.",
        risk_en: "Failing to block confirmed IoCs across firewall, WAF, AD, and EDR leaves re-entry paths open.",
        action_ko: "보고서의 IoC 목록을 복사해 방화벽/WAF 차단, AD 계정 잠금 및 세션 만료, EDR 검색에 활용하세요.",
        action_en: "Use the extracted IoC list to update firewall/WAF deny rules, disable compromised accounts, and hunt in EDR.",
        match_prefixes: &[],
    },
    GlossaryEntry {
        id: "TERM-DEFLECTED",
        category_ko: "보고서 읽는 법",
        category_en: "Reading Guide",
        term_ko: "방어 성공 · 차단됨 (HTTP 3xx / 4xx)",
        term_en: "Blocked / Deflected Attempt (HTTP 3xx / 4xx)",
        summary_ko: "외부에서 취약점 스캔이나 SQLi/웹쉘 접근을 시도했으나 웹 서버 또는 WAF가 403(차단), 404(경로 없음), 301/302(리다이렉트)로 응답해 실제 실행에 실패한 상태입니다.",
        summary_en: "External exploitation or scanning requests rejected with HTTP 403/404 or redirected (3xx), with no evidence of successful execution.",
        risk_ko: "이번 요청 자체는 피해가 없었으나, 공격자가 다른 취약 경로나 유효 계정을 찾아 재시도할 수 있습니다.",
        risk_en: "No immediate compromise occurred, but persistent probing indicates active targeting of exposed services.",
        action_ko: "즉시 서버 격리 대상은 아니며, 동일 IP의 200 OK 응답 부재를 확인한 뒤 WAF/방화벽 차단 규칙을 보강하세요.",
        action_en: "Confirm zero 200 OK responses from the same IP and strengthen WAF/firewall rate-limiting.",
        match_prefixes: &["IIS-", "WEB-", "FDAI-WEB"],
    },
    GlossaryEntry {
        id: "PAT-WEBSHELL",
        category_ko: "웹 · IIS 공격 패턴",
        category_en: "Web & IIS Attacks",
        term_ko: "웹쉘 (WebShell) 업로드 및 실행",
        term_en: "WebShell Upload & Execution",
        summary_ko: "웹 서버의 공개 폴더(wwwroot, OWA 등)에 ASP/ASPX/JSP/PHP 악성 스크립트 파일을 업로드한 뒤 브라우저 HTTP 요청으로 서버 OS 명령을 원격 실행하는 백도어 기법입니다.",
        summary_en: "Uploading a server-side script (ASP/ASPX/PHP/JSP) into a web-accessible directory to execute OS commands remotely over HTTP.",
        risk_ko: "방화벽을 우회해 영구적인 원격 제어 통로를 열어주며, `w3wp.exe`에서 `cmd.exe`/`powershell.exe`가 실행되어 내부망 침투의 교두보가 됩니다.",
        risk_en: "Provides persistent firewall-bypassing command execution under the web worker process (`w3wp.exe`), leading to internal pivot.",
        action_ko: "의심 URI 경로의 파일 생성 시각·해시를 확인하고, `w3wp.exe` 하위 프로세스 실행 이력과 웹쉘 파일을 즉시 격리·삭제하세요.",
        action_en: "Inspect file creation timestamps under web roots, check `w3wp.exe` child processes, and remove confirmed webshells.",
        match_prefixes: &["EXCH-", "IIS-WEBSHELL", "WIN-W3WP", "WEB-SHELL"],
    },
    GlossaryEntry {
        id: "PAT-PROXYSHELL",
        category_ko: "Exchange 공격 패턴",
        category_en: "Exchange Attacks",
        term_ko: "Exchange ProxyShell / ProxyNotShell / ProxyLogon",
        term_en: "Exchange ProxyShell / ProxyNotShell / ProxyLogon",
        summary_ko: "Microsoft Exchange Server의 `/autodiscover/autodiscover.json`, `/mapi/nspi`, `/ecp/`, PowerShell 백엔드 취약점을 연쇄 악용해 인증 없이 관리자 권한 획득 및 웹쉘을 설치하는 대표적 원데이(1-Day) 공격입니다.",
        summary_en: "Chained Exchange Server vulnerabilities exploiting Autodiscover, ECP, and Remote PowerShell endpoints to achieve unauthenticated RCE and webshell drops.",
        risk_ko: "인터넷에 노출된 Exchange 서버가 수 분 내에 완전히 장악되어 사내 메일 유출 및 AD 전체 침해로 확산됩니다.",
        risk_en: "Allows rapid full takeover of internet-facing Exchange servers, mailbox exfiltration, and Active Directory pivot.",
        action_ko: "Exchange 최신 누적 업데이트(CU/SU) 적용 여부를 점검하고, HttpProxy·Cmdlet 로그 및 `inetpub`/`OWA` 폴더의 신규 `.aspx` 파일을 전수 확인하세요.",
        action_en: "Verify Exchange CU/SU patch level, audit HttpProxy/Cmdlet logs, and scan OWA/ECP directories for unauthorized `.aspx` files.",
        match_prefixes: &["EXCH-"],
    },
    GlossaryEntry {
        id: "PAT-SQLI",
        category_ko: "웹 · DB 공격 패턴",
        category_en: "Web & DB Attacks",
        term_ko: "SQL 인젝션 (SQLi) 및 MS-SQL SQL OS-command procedure 악용",
        term_en: "SQL Injection & MS-SQL SQL OS-command procedure Abuse",
        summary_ko: "웹 입력값에 악의적 SQL 구문을 삽입해 데이터베이스 내용을 탈취하거나, MS-SQL의 SQL OS-command procedure / SQL OLE-automation procedure 기능을 활성화해 OS 명령까지 실행하는 공격입니다.",
        summary_en: "Injecting malicious SQL via web inputs to extract database records or enabling MS-SQL SQL OS-command procedure/SQL OLE-automation procedure for OS command execution.",
        risk_ko: "고객·직원 개인정보 대량 유출은 물론 DB 서버의 운영체제 권한 탈취로 이어집니다.",
        risk_en: "Leads to mass database exfiltration and direct OS command execution on the database host.",
        action_ko: "해당 URI 응답 코드(200 OK 여부)와 전송 바이트(sc-bytes)를 확인하고, 파라미터 바인딩(Prepared Statement) 적용 및 SQL OS-command procedure 비활성화를 점검하세요.",
        action_en: "Check HTTP 200 responses and response sizes (`sc-bytes`), enforce parameterized queries, and disable SQL OS-command procedure.",
        match_prefixes: &["IIS-SQLI", "SQL-", "MSSQL-", "FDAI-WEB-SQLI"],
    },
    GlossaryEntry {
        id: "PAT-LOLBINS",
        category_ko: "Windows 실행 · 회피",
        category_en: "Windows Execution",
        term_ko: "LOLBins (정상 내장 도구 악용) 및 인코딩 PowerShell",
        term_en: "LOLBins & Encoded PowerShell (`-enc`)",
        summary_ko: "`powershell.exe -enc`, certificate-download utility, script-host utility, `rundll32.exe`, COM-registration utility, `wmic.exe`, transfer-service utility 등 Windows에 기본 탑재된 정상 관리 도구를 악용해 백신 탐지를 피하며 악성코드를 내려받고 실행하는 기법입니다.",
        summary_en: "Abusing trusted built-in Windows binaries (`powershell -enc`, certificate-download utility, script-host utility, `rundll32`, COM-registration utility, `wmic`) to download or execute payloads stealthily.",
        risk_ko: "정상 OS 파일이므로 단순 시그니처 백신에 잘 걸리지 않으며, 메모리 내 파일리스(Fileless) 실행으로 흔적이 적게 남습니다.",
        risk_en: "Bypasses naive allowlists and antivirus signatures while enabling stealthy fileless execution.",
        action_ko: "Event 4688(프로세스 생성)과 PowerShell 4104(스크립트 블록)에서 Base64 인코딩 명령을 복호화해 실제 실행 목적을 확인하세요.",
        action_en: "Decode Base64 payloads from Event 4688 and PowerShell Event 4104 to verify the exact executed command.",
        match_prefixes: &["WIN-PS-", "WIN-LOLBIN", "PS-"],
    },
    GlossaryEntry {
        id: "PAT-PERSIST",
        category_ko: "지속성 확보",
        category_en: "Persistence",
        term_ko: "지속성 확보 (예약 작업 · 위장 서비스 · 레지스트리)",
        term_en: "Persistence (Scheduled Tasks, Services, Registry)",
        summary_ko: "공격자가 서버 재부팅이나 암호 변경 이후에도 다시 접속할 수 있도록 숨겨진 예약 작업(Event 4698), 악성 Windows 서비스(Event 7045/4697), Run/Winlogon 레지스트리, WMI 구독 등을 등록하는 행위입니다.",
        summary_en: "Maintaining long-term access across reboots via rogue Scheduled Tasks (4698), Windows Services (7045/4697), Registry Run keys, or WMI subscriptions.",
        risk_ko: "최초 침투 경로만 막아도 심어둔 백도어 서비스·예약 작업이 남아 있으면 공격자가 즉시 재진입합니다.",
        risk_en: "Even after patching the initial entry vector, surviving tasks or services allow immediate re-entry.",
        action_ko: "Event 7045/4697(신규 서비스)와 4698(예약 작업)의 실행 경로가 `%TEMP%`, `Public`, `AppData` 등 비정상 경로인지 확인 후 제거하세요.",
        action_en: "Audit new services (7045/4697) and tasks (4698) pointing to temp/user paths or script interpreters and remove unauthorized entries.",
        match_prefixes: &["WIN-PERSIST", "WIN-SVC", "WIN-TASK", "WIN-WMI", "WIN-REG"],
    },
    GlossaryEntry {
        id: "PAT-PRIVESC",
        category_ko: "권한 상승",
        category_en: "Privilege Escalation",
        term_ko: "토큰 탈취 · 권한 상승 (Potato 계열 · PrintSpoofer · UAC 우회)",
        term_en: "Privilege Escalation (Potato, PrintSpoofer, UAC Bypass)",
        summary_ko: "IIS·SQL 서비스 계정의 `SeImpersonatePrivilege` 권한을 악용(Potato 계열·PrintSpoofer)하거나 UAC 우회·취약한 서비스 경로를 이용해 최고 권한(`NT AUTHORITY\\SYSTEM`)을 획득하는 기법입니다.",
        summary_en: "Abusing service token privileges (`SeImpersonatePrivilege`), named pipes, or UAC bypasses to elevate to `NT AUTHORITY\\SYSTEM`.",
        risk_ko: "SYSTEM 권한을 얻으면 보안 솔루션 무력화, LSASS 메모리 덤프, 로컬 관리자 생성 등 서버 내 모든 작업이 가능해집니다.",
        risk_en: "SYSTEM access enables credential dumping, EDR tampering, and full local host control.",
        action_ko: "서비스 계정 하위에서 비정상 실행 파일이나 Named Pipe 권한 상승 도구가 실행되었는지 확인하고 서버를 격리 점검하세요.",
        action_en: "Inspect service-account child processes for privilege escalation tools and isolate affected servers.",
        match_prefixes: &["WIN-PRIVESC", "WIN-POTATO", "WIN-UAC"],
    },
    GlossaryEntry {
        id: "PAT-CRED-LSASS",
        category_ko: "자격 증명 탈취",
        category_en: "Credential Access",
        term_ko: "authentication subsystem 메모리 덤프 · SAM/NTDS.dit 자격 증명 탈취",
        term_en: "authentication subsystem Dump & SAM / NTDS.dit Credential Theft",
        summary_ko: "authentication subsystem 메모리 덤프 도구, memory-dump utility, system-dump module, `reg save HKLM\\SAM`, shadow-copy utility/directory-maintenance utility 등으로 로그인 중인 계정의 암호·NTLM 해시·AD 전체 데이터베이스를 추출하는 공격입니다.",
        summary_en: "Extracting live credentials, NTLM hashes, or the AD database via authentication subsystem memory dumps (system-dump module, memory-dump utility, credential-dumping utilities), `reg save`, or directory-maintenance utility/shadow-copy utility.",
        risk_ko: "탈취된 관리자 해시 하나로 사내 전체 Windows 서버와 AD 도메인이 연쇄 장악될 수 있습니다.",
        risk_en: "A single stolen privileged hash can compromise every Windows server and the entire Active Directory forest.",
        action_ko: "해당 서버에 로그인 이력이 있는 모든 계정의 암호를 즉시 초기화하고, authentication subsystem 보호(RunAsPPL) 및 Credential Guard 적용을 점검하세요.",
        action_en: "Reset passwords for all accounts that logged onto the host and enforce authentication subsystem RunAsPPL / Credential Guard.",
        match_prefixes: &["AD-CRED", "AD-SHADOW", "WIN-LSASS", "AD-DPAPI"],
    },
    GlossaryEntry {
        id: "PAT-DCSYNC",
        category_ko: "Active Directory 공격",
        category_en: "Active Directory Attacks",
        term_ko: "DCSync 공격 (AD 복제 권한 악용 · Event 4662)",
        term_en: "DCSync Replication Abuse (Event 4662)",
        summary_ko: "도메인 컨트롤러(DC)가 아닌 계정이 AD 디렉터리 복제 API(`DS-Replication-Get-Changes-All`)를 호출해 DC로부터 모든 사용자·관리자 및 `krbtgt` 계정의 암호 해시를 통째로 내려받는 치명적 공격입니다.",
        summary_en: "A non-DC account abusing AD replication rights (`DS-Replication-Get-Changes-All`) to pull password hashes for every domain account including `krbtgt`.",
        risk_ko: "도메인 전체가 완전히 장악되며, 탈취한 `krbtgt` 해시로 무제한 위조 인증서(Golden Ticket)를 만들 수 있습니다.",
        risk_en: "Results in full domain compromise and enables forging long-lived Golden Tickets using the `krbtgt` key.",
        action_ko: "승인된 AD Connect(`MSOL_*`)나 정상 DC가 아니라면 즉시 행위 계정을 비활성화하고 `krbtgt` 암호를 10시간 이상 간격으로 2회 초기화하세요.",
        action_en: "Unless it is a verified DC or Entra Connect account, disable the actor immediately and perform a double `krbtgt` reset (>=10h apart).",
        match_prefixes: &["AD-DCSYNC"],
    },
    GlossaryEntry {
        id: "PAT-KERBEROAST",
        category_ko: "Active Directory 공격",
        category_en: "Active Directory Attacks",
        term_ko: "Kerberoasting / AS-REP Roasting (Event 4769 · 4768)",
        term_en: "Kerberoasting & AS-REP Roasting (Events 4769 / 4768)",
        summary_ko: "AD 내 서비스 계정(SPN)의 취약한 RC4(0x17) Kerberos 서비스 티켓을 대량 요청(4769)하거나 사전 인증이 꺼진 계정의 TGT를 수집(4768)해 오프라인에서 암호를 해독하는 공격입니다.",
        summary_en: "Requesting RC4-encrypted Kerberos service tickets (4769) or pre-auth-disabled TGTs (4768) to crack service account passwords offline.",
        risk_ko: "SQL·IIS·백업 등 고권한 서비스 계정의 암호가 풀리면 공격자가 합법 계정처럼 내부 서버에 자유롭게 접근합니다.",
        risk_en: "Cracking privileged service accounts grants stealthy, legitimate-looking access across internal servers.",
        action_ko: "대상 SPN 서비스 계정 암호를 25자 이상으로 즉시 변경(또는 gMSA 전환)하고 RC4 대신 AES 암호화를 강제하세요.",
        action_en: "Rotate targeted SPN account passwords (25+ chars or migrate to gMSA) and enforce AES Kerberos encryption.",
        match_prefixes: &["AD-KERBEROAST", "AD-ASREP"],
    },
    GlossaryEntry {
        id: "PAT-PTH-GOLDEN",
        category_ko: "Active Directory 공격",
        category_en: "Active Directory Attacks",
        term_ko: "Pass-the-Hash (PtH) · Golden / Silver Ticket",
        term_en: "Pass-the-Hash & Golden / Silver Ticket",
        summary_ko: "평문 비밀번호를 몰라도 탈취한 NTLM 해시만으로 원격 서버에 인증(PtH, Event 4624 LogonType 9/3)하거나, 탈취한 `krbtgt`/서비스 해시로 위조 Kerberos 티켓을 생성해 무제한 관리자 행세를 하는 공격입니다.",
        summary_en: "Authenticating remotely with stolen NTLM hashes without knowing the plaintext password, or forging Kerberos tickets (`Golden`/`Silver Ticket`) for unrestricted access.",
        risk_ko: "일반 암호 변경만으로는 위조 티켓이 무효화되지 않으며, 도메인 전역으로 조용히 확산됩니다.",
        risk_en: "Forged tickets survive ordinary password resets and allow silent domain-wide access.",
        action_ko: "의심 계정의 활성 Kerberos 티켓/세션을 즉시 파기하고, Golden Ticket 의심 시 `krbtgt` 2회 초기화 및 도메인 관리자 전체 암호를 변경하세요.",
        action_en: "Revoke active sessions, double-reset `krbtgt` if Golden Ticket is suspected, and rotate all privileged credentials.",
        match_prefixes: &["AD-PTH", "AD-GOLDEN", "AD-SILVER", "AD-TICKET"],
    },
    GlossaryEntry {
        id: "PAT-LATERAL",
        category_ko: "내부 확산",
        category_en: "Lateral Movement",
        term_ko: "내부 확산 · 측면 이동 (remote-service exec tool · WMI · WinRM · SMB Admin$ · RDP)",
        term_en: "Lateral Movement (remote-service exec tool, WMI, WinRM, SMB, RDP)",
        summary_ko: "최초 침투한 1대 서버에서 탈취한 관리자 계정으로 다른 내부 서버에 원격 접속하거나 명령을 실행(`remote-service exec tool`, `wmic /node:`, `Invoke-Command`, `\\\\server\\ADMIN$`, RDP 3389)해 피해 범위를 넓히는 단계입니다.",
        summary_en: "Spreading from the initial compromised host to other servers using remote administration channels (remote-service exec tool, WMI, WinRM, SMB Admin Shares, RDP).",
        risk_ko: "웹 서버 1대의 침해가 파일 서버·DB 서버·백업 서버·AD 도메인 컨트롤러 전체로 번지는 핵심 분기점입니다.",
        risk_en: "Turns a single-host compromise into an enterprise-wide incident reaching databases, backups, and Domain Controllers.",
        action_ko: "출발지 서버와 도착지 서버 간 SMB(445)/WinRM(5985)/RDP(3389) 통신을 일시 차단하고, 연루된 관리자 계정을 즉시 잠그세요.",
        action_en: "Segment SMB/WinRM/RDP between involved hosts and disable the compromised administrative account immediately.",
        match_prefixes: &["WIN-LATERAL", "AD-LATERAL", "WIN-PSEXEC", "WIN-RDP", "WIN-WINRM", "WIN-SMB"],
    },
    GlossaryEntry {
        id: "PAT-EVASION-LOGCLEAR",
        category_ko: "방어 회피",
        category_en: "Defense Evasion",
        term_ko: "보안 로그 삭제 (Event 1102 · 104) 및 백신 무력화",
        term_en: "Event Log Clearing (1102 / 104) & Antivirus Tampering",
        summary_ko: "event-log utility 등으로 Windows 보안(1102)·시스템(104) 이벤트 로그를 지우거나, Windows Defender 실시간 감시 해제·예외 경로 추가·취약 드라이버(vulnerable-driver abuse)로 보안 제품을 정지시키는 행위입니다.",
        summary_en: "Clearing Security (1102) or System (104) logs, disabling Defender real-time protection, adding exclusions, or terminating EDR via vulnerable drivers (vulnerable-driver abuse).",
        risk_ko: "로컬 서버 로그가 삭제되면 실제 침해 흔적이 기록되지 않으므로, 정상 운영 중 예고 없는 로그 삭제는 최상위 침해 신호로 취급합니다.",
        risk_en: "Destroys local forensic visibility; unscheduled log clearing is treated as a high-confidence compromise signal.",
        action_ko: "로컬 로그가 훼손되었을 수 있으므로 방화벽·DC·SIEM·백업 서버 등 외부 시스템 로그를 즉시 함께 확보해 교차 조사하세요.",
        action_en: "Immediately collect external firewall, Domain Controller, and SIEM logs since local evidence may have been erased.",
        match_prefixes: &["WIN-LOGCLEAR", "WIN-DEFENDER", "WIN-EVASION", "WIN-BYOVD", "WIN-AMSI"],
    },
    GlossaryEntry {
        id: "PAT-RANSOMWARE",
        category_ko: "피해 유발 · 유출",
        category_en: "Impact & Exfiltration",
        term_ko: "랜섬웨어 사전 행위 (섀도 복사본·백업 삭제) 및 데이터 유출",
        term_en: "Pre-mass-encryption event (Shadow Copy Deletion) & Data Exfiltration",
        summary_ko: "shadow-copy utility, backup-admin utility, boot-config utility 복구 차단 등 복원 수단을 먼저 파괴하거나, `Rclone`/`WinSCP`/터널링 도구로 대량 기밀 파일을 외부 전송하는 공격입니다.",
        summary_en: "Destroying Volume Shadow Copies/backups (shadow-copy utility, backup-admin utility, boot-config utility) prior to encryption, or exfiltrating bulk data via `Rclone`, `WinSCP`, or reverse tunnels.",
        risk_ko: "즉시 차단하지 않으면 수 분~수 시간 내 전사 서버·가상머신(ESXi/Hyper-V)·백업 스토리지까지 암호화될 수 있습니다.",
        risk_en: "Imminent risk of full-volume encryption across production servers, hypervisors, and backup repositories.",
        action_ko: "네트워크 즉시 격리(망 분리), 백업 스토리지 오프라인 보호, GPO/SCCM 배포 권한 점검을 최우선(P0)으로 실행하세요.",
        action_en: "Immediately isolate impacted segments, protect offline/immutable backups, and audit GPO/SCCM deployment channels.",
        match_prefixes: &["WIN-RANSOM", "WIN-VSS", "WIN-EXFIL", "WIN-TUNNEL", "WIN-WIPER"],
    },
    GlossaryEntry {
        id: "PAT-BRUTEFORCE",
        category_ko: "인증 공격",
        category_en: "Authentication Attacks",
        term_ko: "무차별 대입 (Brute Force) · 패스워드 스프레이 (Password Spray)",
        term_en: "Brute Force & Password Spraying",
        summary_ko: "RDP(3389)·SMB(445)·MS-SQL(1433)·OWA 등을 대상으로 한 계정에 수백~수천 회 암호를 대입하거나(Brute Force), 계정 잠금을 피하기 위해 다수 계정에 흔한 암호 1~2개를 천천히 시도(Password Spray)하는 공격입니다.",
        summary_en: "Repeatedly guessing passwords against one account (Brute Force) or trying a few common passwords across many accounts (Password Spraying) over RDP, SMB, SQL, or OWA.",
        risk_ko: "다수의 실패(Event 4625) 직후 단일 성공(Event 4624)이 이어지면 실제 계정 탈취로 직결됩니다.",
        risk_en: "A single successful logon (4624) following repeated failures (4625) strongly indicates account compromise.",
        action_ko: "공격 IP를 방화벽에서 차단하고, 실패 뒤 로그인에 성공한 계정의 암호 초기화 및 MFA/계정 잠금 정책을 적용하세요.",
        action_en: "Block source IPs at the perimeter, reset any account that succeeded after failures, and enforce MFA/lockout policies.",
        match_prefixes: &["AD-BRUTE", "AD-SPRAY", "WIN-RDP-BRUTE", "MSSQL-BRUTE"],
    },
    GlossaryEntry {
        id: "PAT-HTTPERR",
        category_ko: "웹 운영 · 가용성",
        category_en: "Web Availability",
        term_ko: "HTTPERR 로그 오류 (QueueFull · Connection_Dropped · Timer_MinBytesPerSecond)",
        term_en: "HTTP.SYS Errors (QueueFull, Connection_Dropped, Timeouts)",
        summary_ko: "IIS 앞단의 Windows 커널(`HTTP.SYS`)이 요청을 처리하지 못해 거부하거나 연결이 끊어졌을 때 남기는 오류 로그입니다. 주로 애플리케이션 풀 과부하, 연결 폭주(DDoS/봇), 네트워크 타임아웃을 의미합니다.",
        summary_en: "Kernel-level `HTTP.SYS` error records showing rejected or dropped requests before IIS processing, typically caused by app-pool overload, bot floods, or network timeouts.",
        risk_ko: "단독 발생 시 해킹 침해가 아닌 서비스 장애·과부하 신호인 경우가 많으나, 악성 페이로드와 동반될 경우 공격 유발 장애일 수 있습니다.",
        risk_en: "Usually indicates availability overload rather than intrusion on its own, though floods or exploit crashes can accompany attacks.",
        action_ko: "IIS 애플리케이션 풀 상태·CPU/메모리·요청 큐 길이를 점검하고, 특정 외부 IP의 비정상 폭주 여부만 함께 확인하세요.",
        action_en: "Inspect IIS AppPool health, queue depth, and whether a single external IP triggered a traffic spike.",
        match_prefixes: &["HTTPERR-", "IIS-5XX"],
    },
    GlossaryEntry {
        id: "EVID-4624-4625",
        category_ko: "핵심 Windows 이벤트 ID",
        category_en: "Key Windows Event IDs",
        term_ko: "Event 4624 (로그인 성공) · Event 4625 (로그인 실패)",
        term_en: "Event 4624 (Logon Success) & 4625 (Logon Failure)",
        summary_ko: "Windows 서버 로그인 성공/실패를 기록합니다. LogonType 3(네트워크/SMB), 10(원격 데스크톱 RDP), 9(NewCredentials, PtH 의심) 구분이 침해 추적의 핵심입니다.",
        summary_en: "Records successful (4624) and failed (4625) Windows logons. Key LogonTypes: 3 (Network/SMB), 10 (RDP), and 9 (NewCredentials / PtH).",
        risk_ko: "비업무 시간대 외부 IP에서의 RDP(Type 10) 성공이나 다수 실패(4625) 직후 성공(4624)은 침입의 직접적 단서입니다.",
        risk_en: "Off-hours RDP logins from external IPs or a 4624 immediately after 4625 bursts strongly indicate unauthorized access.",
        action_ko: "출발지 IP, 워크스테이션명, LogonType을 확인해 인가된 관리자 접속인지 검증하세요.",
        action_en: "Verify Source IP, Workstation Name, and LogonType against authorized administrator sessions.",
        match_prefixes: &["AD-BRUTE", "AD-SPRAY", "WIN-RDP", "AD-PTH"],
    },
    GlossaryEntry {
        id: "EVID-4688-4104",
        category_ko: "핵심 Windows 이벤트 ID",
        category_en: "Key Windows Event IDs",
        term_ko: "Event 4688 (프로세스 생성) · PowerShell 4104 (스크립트 실행)",
        term_en: "Event 4688 (Process Creation) & PowerShell 4104 (Script Block)",
        summary_ko: "서버에서 실행된 모든 프로그램과 전체 명령줄(4688), 그리고 난독화가 풀린 실제 PowerShell 스크립트 본문(4104)을 기록하는 가장 강력한 포렌식 로그입니다.",
        summary_en: "Captures newly spawned processes with command lines (4688) and de-obfuscated PowerShell script blocks (4104).",
        risk_ko: "이 두 감사가 꺼져 있으면 웹쉘 명령 실행이나 파일리스 PowerShell 공격의 실제 행위를 추적하기 어렵습니다.",
        risk_en: "Without these audit channels, attacker command lines and fileless PowerShell execution remain blind.",
        action_ko: "GPO에서 '프로세스 생성 감사 + 명령줄 포함'과 'PowerShell 스크립트 블록 로깅(4104)'을 반드시 활성화해 두세요.",
        action_en: "Enable Process Creation auditing with command-line logging and PowerShell Script Block Logging (4104) via GPO.",
        match_prefixes: &["WIN-PS-", "WIN-LOLBIN", "WIN-W3WP"],
    },
    GlossaryEntry {
        id: "EVID-7045-4698",
        category_ko: "핵심 Windows 이벤트 ID",
        category_en: "Key Windows Event IDs",
        term_ko: "Event 7045 (신규 서비스 설치) · Event 4698 (예약 작업 생성)",
        term_en: "Event 7045 (Service Installed) & 4698 (Scheduled Task Created)",
        summary_ko: "시스템에 새 Windows 서비스가 등록되거나(System 7045) 새 예약 작업이 만들어질 때(Security 4698) 남는 이벤트로, remote-service exec tool 원격 실행과 백도어 지속성 탐지의 핵심입니다.",
        summary_en: "Logs new Windows service installations (System 7045) and scheduled task creations (Security 4698), essential for catching remote-service exec tool and persistence.",
        risk_ko: "랜덤 이름의 서비스(예: `PSEXESVC`)나 `cmd.exe /c`, `powershell.exe`를 직접 실행하는 서비스는 대표적인 침해 흔적입니다.",
        risk_en: "Services with random names or running `cmd.exe`/`powershell.exe` directly are classic lateral-movement or backdoor indicators.",
        action_ko: "서비스 바이너리 경로와 등록 계정을 확인해 승인된 소프트웨어 설치가 아니라면 즉시 중지·삭제하세요.",
        action_en: "Inspect the service image path and creator account; stop and delete any unapproved service or task.",
        match_prefixes: &["WIN-SVC", "WIN-TASK", "WIN-PSEXEC", "WIN-PERSIST"],
    },
    GlossaryEntry {
        id: "WEB-HTTPERR",
        category_ko: "웹 · 커널 진단 용어",
        category_en: "Web & Kernel Diagnostics",
        term_ko: "HTTPERR (Windows HTTP.sys 커널 오류 로그)",
        term_en: "HTTPERR (Windows HTTP.sys Kernel Error Log)",
        summary_ko: "IIS 애플리케이션에 도달하기 전 Windows 커널(`HTTP.sys`) 단계에서 거절된 비정상 요청(`BadRequest`, `Url`, `Header`)이나 앱 풀 중단(`AppOffline`, `QueueFull`)을 기록하는 로그입니다.",
        summary_en: "Records malformed HTTP requests rejected by Windows `HTTP.sys` before reaching IIS, as well as AppPool drops (`AppOffline`, `QueueFull`).",
        risk_ko: "단순 503 장애는 운영 가용성 문제이지만, 특정 외부 IP가 `BadRequest`/`RequestLength`를 반복 유발하면 프로토콜 취약점 익스플로잇 시도일 수 있습니다.",
        risk_en: "While 503 `AppOffline` is usually operational, repeated `BadRequest` or malformed header bursts from an external IP often signal exploit probing.",
        action_ko: "가용성 오류(`AppOffline`/`QueueFull`)와 공격성 오류(`BadRequest`/`Malformed`)를 구분해 동일 IP의 IIS 200 OK 응답 여부를 교차 확인하세요.",
        action_en: "Separate availability errors from malformed exploit probes and cross-check whether the same IP achieved HTTP 200 in IIS logs.",
        match_prefixes: &["HTTPERR-"],
    },
    GlossaryEntry {
        id: "WEB-VIEWSTATE",
        category_ko: "웹 · DB 공격 패턴",
        category_en: "Web & DB Attack Patterns",
        term_ko: "ASP.NET ViewState 역직렬화 (machineKey 탈취)",
        term_en: "ASP.NET ViewState Deserialization (machineKey Abuse)",
        summary_ko: "유출되거나 기본값으로 남겨진 ASP.NET `machineKey`를 악용해 서명된 악성 `__VIEWSTATE` 페이로드를 전송하여 웹 서버에서 원격 명령을 실행(RCE)하는 기법입니다.",
        summary_en: "Uses a leaked or default ASP.NET `machineKey` to sign malicious `__VIEWSTATE` payloads and achieve Remote Code Execution on IIS servers.",
        risk_ko: "웹 방화벽이나 파일 업로드 차단 없이도 `POST` 요청 한 번으로 `w3wp.exe` 권한의 명령 실행과 메모리 상주 백도어가 설치됩니다.",
        risk_en: "Executes arbitrary code inside `w3wp.exe` via a single crafted `POST` request without dropping a visible webshell file.",
        action_ko: "비정상적으로 큰 `__VIEWSTATE` 요청과 `w3wp.exe` 하위 프로세스 생성(Event 4688)을 확인하고 즉시 모든 웹 서버의 `machineKey`를 새로 발급하세요.",
        action_en: "Inspect large `__VIEWSTATE` POSTs alongside `w3wp.exe` child processes (Event 4688) and immediately rotate `machineKey`.",
        match_prefixes: &["WEB-VIEWSTATE", "WEB-SHAREPOINT", "WEB-IIS-NATIVE"],
    },
    GlossaryEntry {
        id: "AD-GOLDEN-SILVER",
        category_ko: "AD · 도메인 공격 패턴",
        category_en: "Active Directory Attack Patterns",
        term_ko: "Golden Ticket · Silver Ticket · Skeleton Key",
        term_en: "Golden Ticket, Silver Ticket & Skeleton Key",
        summary_ko: "탈취한 `krbtgt` 해시(Golden)나 서비스 계정 해시(Silver)로 Kerberos 인증서를 임의 위조하거나, DC 메모리에 백도어(Skeleton Key)를 주입해 모든 계정에 마스터 암호로 로그인하는 공격입니다.",
        summary_en: "Forges Kerberos TGT/TGS tickets using stolen `krbtgt` or service account hashes, or patches DC memory (Skeleton Key) to bypass passwords.",
        risk_ko: "개별 사용자 암호를 바꿔도 공격자가 수년간 도메인 관리자 권한으로 재진입할 수 있는 최상위 도메인 장악 상태입니다.",
        risk_en: "Grants persistent Domain Admin access even after ordinary user passwords are changed.",
        action_ko: "도메인 전체 `krbtgt` 계정 암호를 최소 10시간 간격으로 2회 연속 초기화하고, 비정상 RC4(0x17) 티켓 및 DC 메모리 무결성을 점검하세요.",
        action_en: "Perform a double `krbtgt` password reset (at least 10 hours apart) and audit abnormal RC4 (0x17) tickets and DC authentication subsystem integrity.",
        match_prefixes: &["AD-GOLDEN", "AD-PTT", "AD-DCSHADOW", "AD-DSRM"],
    },
    GlossaryEntry {
        id: "AD-ADCS-ESC",
        category_ko: "AD · 도메인 공격 패턴",
        category_en: "Active Directory Attack Patterns",
        term_ko: "AD CS 인증서 서비스 악용 (ESC1~ESC8) · RBCD 위임",
        term_en: "AD CS Certificate Abuse (ESC1-ESC8) & RBCD Delegation",
        summary_ko: "Active Directory 인증서 서비스(CA)의 취약한 템플릿(ESC1~ESC8)이나 리소스 기반 제한된 위임(`msDS-AllowedToActOnBehalfOfOtherIdentity`)을 악용해 관리자 인증서·권한을 획득하는 공격입니다.",
        summary_en: "Abuses misconfigured AD CS certificate templates (ESC1-ESC8) or Resource-Based Constrained Delegation (RBCD) to impersonate Domain Admins.",
        risk_ko: "암호를 몰라도 유효한 도메인 관리자 인증서(PKINIT)로 즉시 인증할 수 있으며, 암호 변경 후에도 인증서가 유효기간 동안 살아남습니다.",
        risk_en: "Enables passwordless Domain Admin authentication via forged/abused certificates that survive password resets.",
        action_ko: "CA 발급 로그(Event 4886/4887)와 `msDS-AllowedToActOnBehalfOfOtherIdentity` 변경(Event 5136)을 점검하고, 악용된 인증서를 즉시 폐기(CRL)하세요.",
        action_en: "Audit CA issuance logs (Event 4886/4887) and RBCD edits (Event 5136), then revoke compromised certificates and lock down templates.",
        match_prefixes: &["AD-ADCS", "AD-MAQ-RBCD", "AD-ACL-GPO", "AD-ADFS"],
    },
    GlossaryEntry {
        id: "AD-COERCION-RELAY",
        category_ko: "AD · 도메인 공격 패턴",
        category_en: "Active Directory Attack Patterns",
        term_ko: "강제 인증 (PetitPotam · PrintBug) 및 NTLM Relay",
        term_en: "Authentication Coercion (PetitPotam) & NTLM Relay",
        summary_ko: "도메인 컨트롤러나 핵심 서버가 공격자 호스트로 SMB/HTTP 인증을 강제로 시도하게 유도(PetitPotam/PrinterBug)한 뒤, 해당 NTLM 인증을 AD CS나 LDAP로 중계(Relay)해 권한을 탈취하는 공격입니다.",
        summary_en: "Forces a DC or server to authenticate to an attacker host and relays the NTLM handshake to AD CS HTTP enrollment or LDAP to escalate privileges.",
        risk_ko: "단 한 번의 강제 인증 중계로 도메인 컨트롤러 컴퓨터 계정을 장악하고 DCSync까지 이어질 수 있습니다.",
        risk_en: "A single successful relay against a DC can lead directly to Domain Controller takeover and DCSync.",
        action_ko: "LDAP 서명·채널 바인딩, SMB 서명, AD CS EPA(확장 인증 보호)를 강제 적용하고 불필요한 EFS/Print Spooler RPC를 차단하세요.",
        action_en: "Enforce SMB/LDAP signing, LDAP Channel Binding, and AD CS Extended Protection for Authentication (EPA).",
        match_prefixes: &["AD-COERCION", "AD-NTLMV1", "AD-ZEROLOGON", "AD-NOPAC", "DB-MSSQL-NTLM"],
    },
    GlossaryEntry {
        id: "WIN-BYOVD-AMSI",
        category_ko: "방어 회피 · 안티포렌식",
        category_en: "Defense Evasion & Anti-Forensics",
        term_ko: "vulnerable-driver abuse (취약 드라이버 악용) · script-inspection 우회",
        term_en: "vulnerable-driver abuse (Vulnerable Driver Abuse) & script-inspection Bypass",
        summary_ko: "정상 서명되었지만 취약점이 있는 커널 드라이버를 로드해 백신·EDR 프로세스를 강제 종료(vulnerable-driver abuse)하거나, PowerShell 검사 인터페이스(script-inspection)와 이벤트 추적(ETW)을 메모리에서 패치해 탐지를 눈멀게 하는 기법입니다.",
        summary_en: "Loads signed vulnerable kernel drivers (vulnerable-driver abuse) to kill EDR/AV or patches script-inspection in memory to blind script and telemetry monitoring.",
        risk_ko: "보안 솔루션이 실행 중이어도 경보가 울리지 않은 채 LSASS 덤프나 랜섬웨어 실행이 조용히 진행될 수 있습니다.",
        risk_en: "Allows credential dumping or ransomware deployment to proceed silently while security controls appear online.",
        action_ko: "비인가 커널 드라이버 로드(Event 7045/Sysmon 6)를 조사하고 Windows 취약 드라이버 차단 목록(HVCI)을 활성화하세요.",
        action_en: "Investigate unexpected kernel driver loads (Event 7045 / Sysmon 6) and enforce the Microsoft Vulnerable Driver Blocklist.",
        match_prefixes: &["WIN-AMSI", "WIN-EDR", "WIN-DEFENDER", "WIN-PSV2"],
    },
    GlossaryEntry {
        id: "WIN-ADV-PERSIST",
        category_ko: "지속성 · 백도어 기법",
        category_en: "Persistence & Backdoor Techniques",
        term_ko: "WMI 영구 구독 · IFEO · DLL 하이재킹 · COM 변조",
        term_en: "WMI Event Subscription, IFEO, DLL & COM Hijacking",
        summary_ko: "파일을 직접 시작프로그램에 등록하지 않고 WMI 영구 이벤트 필터(Sysmon 19~21), 이미지 실행 디버거(IFEO), 정상 앱 경로의 악성 DLL 가로채기, COM 레지스트리 변조로 은밀하게 재실행되는 백도어 기법입니다.",
        summary_en: "Stealthy persistence mechanisms using WMI permanent consumers, IFEO debuggers, DLL search-order hijacking, or COM object redirection.",
        risk_ko: "일반 예약 작업이나 서비스 목록만 점검하면 놓치기 쉬워, 침해 복구 후에도 공격자가 다시 접속할 수 있습니다.",
        risk_en: "Often missed by basic service/task audits, allowing attackers to regain control after partial remediation.",
        action_ko: "Autoruns 및 Sysmon 이벤트(12/13/19/20/21)로 WMI 구독, `Run`/`Winlogon`/`IFEO`/`AppInit_DLLs` 키와 비서명 DLL을 전수 점검하세요.",
        action_en: "Audit WMI subscriptions, `Run`/`Winlogon`/`IFEO`/`AppInit_DLLs` keys, and unsigned DLLs via Autoruns and Sysmon 12/13/19-21.",
        match_prefixes: &["WIN-ADV-PERSIST", "WIN-SYSMON-PERSIST", "WIN-DLL-SIDELOAD", "WIN-SCHTASK"],
    },
    GlossaryEntry {
        id: "NET-TUNNEL-PIVOT",
        category_ko: "C2 · 터널링 · 데이터 유출",
        category_en: "C2, Tunneling & Exfiltration",
        term_ko: "포트 포워딩 · 리버스 터널링 (PortProxy · tunneling tool · DNS)",
        term_en: "Port Forwarding & Reverse Tunneling (PortProxy / tunneling tool / DNS)",
        summary_ko: "`netsh interface portproxy`, tunneling tool, tunneling tool, FRP, Cloudflare Quick Tunnel(`trycloudflare.com`), SSH 터널 또는 DNS 쿼리를 악용해 내부망 방화벽을 우회하는 은닉 통로 구축 기법입니다.",
        summary_en: "Bypasses internal firewalls using `netsh portproxy`, tunneling tool, tunneling tool, FRP, Cloudflare Quick Tunnels, SSH forwarding, or DNS tunneling.",
        risk_ko: "외부에서 직접 열려 있지 않은 내부 RDP(3389)·SMB(445)·AD 서버가 공격자의 외부 PC로 그대로 노출됩니다.",
        risk_en: "Exposes internal RDP, SMB, and Domain Controllers directly to the attacker's external infrastructure.",
        action_ko: "`netsh interface portproxy show all`로 비인가 포트 포워딩을 삭제하고, 방화벽 아웃바운드에서 터널 도메인 및 장기 TCP 세션을 차단하세요.",
        action_en: "Remove unauthorized rules via `netsh interface portproxy show all` and block tunneling domains and anomalous outbound sessions.",
        match_prefixes: &["WIN-PIVOT-TUNNEL", "NET-DNS-TUNNEL", "WIN-FW-TAMPER"],
    },
    GlossaryEntry {
        id: "WIN-TIMESTOMP",
        category_ko: "방어 회피 · 안티포렌식",
        category_en: "Defense Evasion & Anti-Forensics",
        term_ko: "타임스톰핑 (Timestomping) 및 USN 저널 삭제",
        term_en: "Timestomping & USN Journal Deletion",
        summary_ko: "악성코드나 웹쉘 파일의 생성·수정 시각을 정상 시스템 파일과 같게 조작(Timestomping)하거나 NTFS 변경 기록(filesystem journal utility)을 삭제해 사고 시간대 추적을 방해하는 기법입니다.",
        summary_en: "Modifies file creation/modification timestamps to blend with legitimate OS files or deletes the NTFS USN journal to obstruct timeline reconstruction.",
        risk_ko: "파일 수정일 기준 단순 검색만으로는 공격자가 심어둔 웹쉘·백도어 파일을 놓칠 수 있습니다.",
        risk_en: "Makes implanted webshells and tools invisible to simple file-date searches during incident response.",
        action_ko: "파일 타임스탬프 대신 MFT `$STANDARD_INFORMATION` vs `$FILE_NAME` 불일치, 파일 해시, 이벤트 로그(`Sysmon 2/11`)로 교차 검증하세요.",
        action_en: "Cross-check MFT `$STANDARD_INFORMATION` vs `$FILE_NAME` mismatches, file hashes, and Sysmon Event 2/11 logs.",
        match_prefixes: &["WIN-ANTIFORENSICS"],
    },
    GlossaryEntry {
        id: "CHAIN-CORRELATION",
        category_ko: "보고서 읽는 법 (기본 용어)",
        category_en: "Report Reading Guide",
        term_ko: "다계층 연관 분석 (CHAIN-001 ~ CHAIN-009)",
        term_en: "Multi-Layer Correlation Chains (CHAIN-001 ~ CHAIN-009)",
        summary_ko: "단일 로그만 보면 놓치기 쉬운 약한 신호들을 웹(IIS/Exchange)·호스트(Windows/Sysmon)·인증(AD) 계층에 걸쳐 동일 IP·계정·시간축으로 연결해 실제 연쇄 침해를 식별하는 분석 결과입니다.",
        summary_en: "Correlates signals across Web/Exchange, Windows Host, and Active Directory logs by shared IP, account, and time window to expose chained intrusions.",
        risk_ko: "단독 경고보다 훨씬 높은 신뢰도로 '침투 성공 → 권한 탈취 → 확산/파괴' 단계를 보여주므로 최우선(P0) 대응 대상입니다.",
        risk_en: "Indicates verified multi-stage attacker progression across layers and should be triaged as top-priority (P0) containment.",
        action_ko: "연관된 모든 서버와 계정을 하나의 사고 범위로 묶어 동시 격리·자격증명 교체·원본 로그 보전을 진행하세요.",
        action_en: "Treat all linked servers and accounts as a single incident scope for coordinated containment, credential reset, and evidence preservation.",
        match_prefixes: &["CHAIN-"],
    },
];

/// Return glossary entries sorted so terms directly relevant to findings in this run appear first.
#[must_use]
pub fn ordered_glossary_entries(report: &OnPremAnalysisReport) -> Vec<(&'static GlossaryEntry, bool)> {
    let triggered_ids: Vec<&str> = report
        .rule_summaries
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();

    let mut out: Vec<(&'static GlossaryEntry, bool)> = SECURITY_GLOSSARY
        .iter()
        .map(|entry| {
            let relevant = !entry.match_prefixes.is_empty()
                && triggered_ids.iter().any(|rid| {
                    entry
                        .match_prefixes
                        .iter()
                        .any(|pfx| rid.starts_with(pfx))
                });
            (entry, relevant)
        })
        .collect();

    // Keep Reading Guide at the very top, then directly relevant detected patterns, then general reference.
    out.sort_by_key(|(entry, relevant)| {
        if entry.id.starts_with("TERM-") {
            0u8
        } else if *relevant {
            1u8
        } else {
            2u8
        }
    });
    out
}
