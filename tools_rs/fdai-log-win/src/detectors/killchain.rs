//! Cross-domain intrusion kill-chain correlator & risk profiler for on-premises DFIR.
//!
//! Correlates findings across Active Directory, Exchange Server, IIS, and Windows Event Logs
//! by shared Source IP, Actor/Account, and Hostname to distinguish active multi-stage intrusions
//! from isolated noisy alerts.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    ActorRiskProfile, BreachVerdict, ForensicFinding, HostRiskProfile, IpRiskProfile,
    KillChainMatch, LogDomain, Severity, is_private_or_loopback_ip,
};
use crate::time_util::unix_ms_to_iso_utc;

/// Map any on-premises or FDAI 241-signature rule ID to its canonical ordered kill-chain stage (1..8).
#[must_use]
pub fn killchain_stage_for_rule(rule_id: &str) -> (u8, &'static str, &'static str) {
    match rule_id {
        "EXCH-PROXYLOGON-001"
        | "EXCH-PROXYSHELL-002"
        | "EXCH-PROXYNOTSHELL-003"
        | "HTTPERR-EXPLOIT-001"
        | "WEB-VIEWSTATE-RCE-002"
        | "WEB-SHAREPOINT-EXPLOIT-003"
        | "WEB-BLIND-SQLI-TIMING-006"
        | "EDGE-VPN-SPRAY-001"
        | "LIN-SSH-BRUTE-001"
        | "LIN-SSH-BREACH-002"
        | "DB-BRUTE-001"
        | "EXCH-SMTP-BRUTE-008"
        | "IOC-OFFLINE-MATCH-001" => (
            1,
            "1. Initial Access (Exploit / Edge / Brute-Force / IoC)",
            "1. 초기 침투 (취약점 익스플로잇 / 경계·인증 돌파 / IoC)",
        ),
        "EXCH-WEBSHELL-004"
        | "WIN-WEBSHELL-PROC-004"
        | "WEB-BEHAVIORAL-WEBSHELL-007"
        | "WIN-PROC-LOLBIN-005"
        | "WIN-PS-DECODED-001"
        | "WIN-PRINTNIGHTMARE-010"
        | "WIN-PROC-INJECT-012"
        | "WIN-SYS-EXEC-025"
        | "LIN-REVSHELL-009"
        | "LIN-FILELESS-DROP-010"
        | "LIN-WEBDAEMON-SHELL-013"
        | "DB-MSSQL-XPCMDSHELL-002"
        | "DB-POSTGRES-RCE-004"
        | "DB-MYSQL-OUTFILE-UDF-005"
        | "DB-ORACLE-RCE-006"
        | "DB-REDIS-RCE-007"
        | "K8S-CLUSTER-ABUSE-001" => (
            2,
            "2. Execution & Webshell / RCE / Memory Payload",
            "2. 악성 실행 · 웹셸 · 원격 코드 실행(RCE)",
        ),
        "WIN-SVC-PERSIST-002"
        | "WIN-SCHTASK-003"
        | "WIN-SYSMON-PERSIST-009"
        | "WIN-DLL-SIDELOAD-011"
        | "WIN-SVC-TAMPER-013"
        | "WIN-ADV-PERSIST-015"
        | "WIN-SYS-PERSIST-027"
        | "WIN-SYS-NET-033"
        | "WIN-PIVOT-TUNNEL-019"
        | "WEB-IIS-NATIVE-MODULE-001"
        | "EXCH-TRANSPORT-AGENT-007"
        | "AD-DSRM-BACKDOOR-031"
        | "LIN-SSH-PERSIST-003"
        | "LIN-CRON-SYSTEMD-006"
        | "LIN-PAM-PRELOAD-007"
        | "LIN-LKM-EBPF-008"
        | "NET-DNS-TUNNEL-001" => (
            3,
            "3. Persistence & C2 / Tunneling",
            "3. 지속성 백도어 확보 및 C2 · 터널링",
        ),
        "AD-DCSYNC-001"
        | "AD-KERBEROAST-002"
        | "AD-ASREPROAST-003"
        | "AD-SPRAY-006"
        | "AD-ADCS-009"
        | "AD-CRED-DUMP-010"
        | "AD-COERCION-016"
        | "AD-DPAPI-017"
        | "AD-CREDMGR-018"
        | "AD-SHADOWCOPY-019"
        | "AD-GOLDEN-TICKET-020"
        | "AD-NTLMV1-021"
        | "AD-ADCS-ESC-FULL-025"
        | "AD-GMSA-DUMP-026"
        | "AD-LAPS-HARVEST-027"
        | "AD-ADFS-GOLDEN-SAML-028"
        | "AD-HYBRID-ENTRA-029"
        | "AD-COERCION-RELAY-CHAIN-033"
        | "WIN-LSA-WDIGEST-014"
        | "WIN-SYS-CRED-028"
        | "DB-MSSQL-NTLM-COERCE-003"
        | "INFRA-VAULT-PAM-ABUSE-005"
        | "EXCH-SPRAY-HARVEST-006" => (
            4,
            "4. Credential Access (DCSync / Dump / Ticket / ADCS / Vault)",
            "4. 자격 증명 탈취 (DCSync / 덤프 / 위조티켓 / ADCS / 비밀금고)",
        ),
        "AD-PRIV-ESC-007"
        | "AD-PRIV-GROUP-004"
        | "WIN-SYS-UAC-026"
        | "WIN-SYS-MODULE-032"
        | "AD-ACL-GPO-008"
        | "AD-LDAP-DNS-022"
        | "AD-MAQ-RBCD-023"
        | "AD-NOPAC-024"
        | "AD-DCSHADOW-030"
        | "AD-ZEROLOGON-032"
        | "AD-TRUST-MOD-035"
        | "LIN-PRIV-ESC-SUDO-004"
        | "LIN-SUID-CAP-005"
        | "INFRA-SCCM-WSUS-003" => (
            5,
            "5. Privilege Escalation & Domain / Management Takeover",
            "5. 권한 상승 및 AD · 중앙 관리 서버 장악",
        ),
        "AD-PTH-005"
        | "WIN-LATERAL-008"
        | "AD-RECON-011"
        | "AD-DC-ACCESS-012"
        | "AD-SVC-INTERACTIVE-013"
        | "AD-FANOUT-014"
        | "AD-ACCT-HOP-015"
        | "AD-PTT-DRIFT-034"
        | "WIN-WMI-DCOM-LATERAL-017"
        | "WIN-SYS-LATERAL-031"
        | "WIN-SYS-DISC-030"
        | "WIN-RDP-HIJACK-018"
        | "NET-INTERNAL-PORTSCAN-002" => (
            6,
            "6. Discovery & Lateral Movement (DC / Pivot / Hijack)",
            "6. 내부 정찰 및 횡적 이동 (DC 접속 / 피벗 / 세션 하이재킹)",
        ),
        "EXCH-CMDLET-EXFIL-005"
        | "WEB-SENSITIVE-200-EXFIL-004"
        | "WEB-DATA-EXFIL-BYTES-005"
        | "DB-BULK-DUMP-EXFIL-009" => (
            7,
            "7. Collection & Data Exfiltration",
            "7. 메일 · DB · 기밀 데이터 수집 및 유출",
        ),
        "WIN-LOG-CLEAR-001"
        | "WIN-DEFENDER-TAMPER-007"
        | "WIN-RANSOM-006"
        | "WIN-PSV2-DOWNGRADE-016"
        | "WIN-AMSI-ETW-BYPASS-020"
        | "WIN-SYS-EVASION-029"
        | "WIN-FW-TAMPER-021"
        | "WIN-EDR-SYSMON-KILL-022"
        | "WIN-ANTIFORENSICS-USN-023"
        | "WIN-BITLOCKER-RANSOM-024"
        | "AD-GPO-TASK-DEPLOY-036"
        | "LIN-ANTIFORENSICS-011"
        | "LIN-DEFENSE-DISABLE-012"
        | "DB-AUDIT-DISABLE-008"
        | "INFRA-VIRT-VM-KILL-001"
        | "INFRA-BACKUP-TAMPER-002"
        | "INFRA-SMB-RANSOM-SPIKE-004"
        | "INFRA-BMC-OOB-006"
        | "HTTPERR-DOS-002"
        | "HTTPERR-APPPOOL-003" => (
            8,
            "8. Defense Evasion / Anti-Forensics / Ransomware Impact",
            "8. 보안 무력화 · 증거 인멸 · 랜섬웨어/서비스 파괴",
        ),
        // Map all 241 FDAI `threat_signature_engine` rule IDs accurately by standard prefix!
        id if id.starts_with("CISA-KEV-") || id.starts_with("OWASP-CRS-") || id.starts_with("OWASP-API") || id.starts_with("OWASP-A") || id.starts_with("OWASP-DB-") => (
            1,
            "1. Initial Access (OWASP / CISA KEV Exploit)",
            "1. 초기 침투 (OWASP / CISA KEV 취약점 공격)",
        ),
        id if id.contains("RMM") || id.contains("C2") || id.contains("PROXY") || id.contains("DNS") || id.contains("SSHTUN") || id.contains("COM-") || id.contains("SYSGEN") || id.contains("PAM-") => (
            3,
            "3. Persistence & C2 / RMM Tunneling",
            "3. 지속성 백도어 및 비인가 RMM · C2 통신",
        ),
        id if id.contains("ADCS") || id.contains("DPAPI") || id.contains("STEALER") || id.contains("KEYLOG") || id.contains("CRED") || id.contains("MITM") || id.contains("LLMNR") || id.contains("SMB-RELAY") => (
            4,
            "4. Credential Access (ADCS / Stealer / MITM)",
            "4. 자격 증명 탈취 (ADCS / 정보탈취 / 내부 MITM)",
        ),
        id if id.contains("POTATO") || id.contains("UAC") || id.contains("SUID") || id.contains("CAP-") || id.contains("ADMINSD") || id.contains("ADIDNS") || id.starts_with("MITRE-CLOUD-") || id.starts_with("MS-K8S-") => (
            5,
            "5. Privilege Escalation & Cloud/K8s/AD Control",
            "5. 권한 상승 및 AD · 클라우드 · K8s 장악",
        ),
        id if id.contains("EXFIL") || id.contains("ARCHIVE") || id.contains("EDR-DB-") => (
            7,
            "7. Collection & Exfiltration (Archive / Rclone / DB)",
            "7. 데이터 스테이징 및 대량 유출",
        ),
        id if id.contains("RANSOM") || id.contains("BYOVD") || id.contains("TIMESTOMP") || id.contains("HIST-") || id.contains("DDOS") || id.contains("MINER") || id.contains("BIOS") || id.contains("ICS-OT-") => (
            8,
            "8. Defense Evasion / Ransomware / DDoS / Impact",
            "8. 방어 무력화 · 랜섬웨어 · DDoS · 파괴적 영향",
        ),
        _ => (2, "2. Execution (FDAI Threat Signature)", "2. 악성 실행 (FDAI 표준 위협 시그니처)"),
    }
}

/// Correlate multi-stage kill chains across IP, Actor, and Host pivots.
#[must_use]
pub fn correlate_kill_chains(findings: &[ForensicFinding]) -> Vec<KillChainMatch> {
    let mut by_ip: BTreeMap<String, Vec<&ForensicFinding>> = BTreeMap::new();
    let mut by_actor: BTreeMap<String, Vec<&ForensicFinding>> = BTreeMap::new();
    let mut by_host: BTreeMap<String, Vec<&ForensicFinding>> = BTreeMap::new();

    for f in findings {
        let ip = f.source_ip.trim();
        if !ip.is_empty() && ip != "-" && ip != "127.0.0.1" && ip != "::1" {
            by_ip.entry(ip.to_string()).or_default().push(f);
        }
        let actor = f.actor.trim();
        if !actor.is_empty()
            && actor != "-"
            && !actor.eq_ignore_ascii_case("system")
            && !actor.eq_ignore_ascii_case("nt authority\\system")
            && !actor.eq_ignore_ascii_case("local service")
        {
            by_actor.entry(actor.to_string()).or_default().push(f);
        }
        let host = f.host.trim();
        if !host.is_empty() && host != "-" {
            by_host.entry(host.to_string()).or_default().push(f);
        }
    }

    let mut chains: Vec<KillChainMatch> = Vec::new();
    let mut seq = 0usize;

    for (pivot_type, map) in [("source_ip", by_ip), ("actor", by_actor), ("host", by_host)] {
        for (pivot_val, group) in map {
            let mut stage_map: BTreeMap<u8, (&'static str, &'static str)> = BTreeMap::new();
            let mut domains: BTreeSet<LogDomain> = BTreeSet::new();
            let mut rules: BTreeSet<String> = BTreeSet::new();
            let mut min_ts = i64::MAX;
            let mut max_ts = i64::MIN;
            let mut max_sev = Severity::Low;

            for f in &group {
                let (ord, st_en, st_ko) = killchain_stage_for_rule(&f.rule_id);
                stage_map.entry(ord).or_insert((st_en, st_ko));
                domains.insert(f.domain);
                rules.insert(f.rule_id.clone());
                if f.timestamp_ms > 0 {
                    min_ts = min_ts.min(f.timestamp_ms);
                    max_ts = max_ts.max(f.timestamp_ms);
                }
                if f.severity > max_sev {
                    max_sev = f.severity;
                }
            }

            // Emit a kill-chain when >=2 distinct attack stages are correlated on the same pivot.
            if stage_map.len() < 2 {
                continue;
            }
            seq += 1;
            let stages_en: Vec<String> = stage_map.values().map(|(e, _)| (*e).to_string()).collect();
            let stages_ko: Vec<String> = stage_map.values().map(|(_, k)| (*k).to_string()).collect();
            let domain_list: Vec<LogDomain> = domains.into_iter().collect();
            let rule_list: Vec<String> = rules.into_iter().collect();
            let start_ms = if min_ts == i64::MAX { 0 } else { min_ts };
            let end_ms = if max_ts == i64::MIN { 0 } else { max_ts };
            let span_str = if start_ms > 0 && end_ms > 0 {
                format!("{} ~ {}", unix_ms_to_iso_utc(start_ms), unix_ms_to_iso_utc(end_ms))
            } else {
                String::from("observed window")
            };

            let chain_sev = if stage_map.len() >= 3 || max_sev == Severity::Critical {
                Severity::Critical
            } else {
                Severity::High
            };

            let pivot_ko = match pivot_type {
                "source_ip" => "출발지 IP",
                "actor" => "계정",
                _ => "호스트",
            };

            let narrative_en = format!(
                "Correlated {}-stage intrusion chain pivoting on {pivot_type} `{pivot_val}` ({span_str}, {} alerts): {}.",
                stages_en.len(),
                group.len(),
                stages_en.join(" -> ")
            );
            let narrative_ko = format!(
                "{pivot_ko} `{pivot_val}`을(를) 중심으로 총 {}단계 침해 킬체인이 시간순 연결되었습니다({span_str}, 관련 경보 {}건): {}. 실제 해킹 침해 가능성이 매우 높습니다.",
                stages_ko.len(),
                group.len(),
                stages_ko.join(" -> ")
            );
            let action_en = match pivot_type {
                "source_ip" => format!("Block `{pivot_val}` immediately at perimeter/internal firewall and inspect all hosts it touched."),
                "actor" => format!("Disable `{pivot_val}`, revoke Kerberos/NTLM sessions, reset password, and audit all hosts accessed by this account."),
                _ => format!("Isolate host `{pivot_val}` from the network, preserve volatile memory & EVTX/IIS logs, and hunt for webshells/persistence."),
            };
            let action_ko = match pivot_type {
                "source_ip" => format!("출발지 IP `{pivot_val}`을(를) 방화벽에서 즉시 차단하고, 이 IP가 접촉한 모든 서버의 웹셸/프로세스/로그온 흔적을 전수 조사하세요."),
                "actor" => format!("계정 `{pivot_val}`을(를) 즉시 비활성화·암호 초기화하고, 해당 계정이 접근한 모든 서버 및 그룹 권한 변경 내역을 원복하세요."),
                _ => format!("호스트 `{pivot_val}`을(를) 즉시 네트워크 격리한 뒤 메모리·로그 증거를 보전하고 웹셸·서비스·예약작업 백도어를 제거하세요."),
            };

            chains.push(KillChainMatch {
                chain_id: format!("KC-{seq:03}"),
                pivot_type: pivot_type.to_string(),
                pivot_value: pivot_val,
                severity: chain_sev,
                start_ms,
                end_ms,
                stages: stages_ko,
                domains: domain_list,
                matched_rule_ids: rule_list,
                finding_count: group.len(),
                narrative_en,
                narrative_ko,
                recommended_action_en: action_en,
                recommended_action_ko: action_ko,
            });
        }
    }

    chains.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| b.stages.len().cmp(&a.stages.len()))
            .then_with(|| b.finding_count.cmp(&a.finding_count))
    });
    chains.truncate(64);
    chains
}

/// Build sorted Host, Actor, and Source-IP risk profiles from all collected findings.
pub fn build_entity_profiles(
    findings: &[ForensicFinding],
    host_event_counts: &BTreeMap<String, u64>,
) -> (Vec<HostRiskProfile>, Vec<ActorRiskProfile>, Vec<IpRiskProfile>) {
    let mut hosts: BTreeMap<String, HostRiskProfile> = BTreeMap::new();
    let mut actors: BTreeMap<String, ActorRiskProfile> = BTreeMap::new();
    let mut ips: BTreeMap<String, IpRiskProfile> = BTreeMap::new();

    for (h, &cnt) in host_event_counts {
        hosts.entry(h.clone()).or_insert_with(|| HostRiskProfile {
            host: h.clone(),
            total_events: cnt,
            ..HostRiskProfile::default()
        });
    }

    for f in findings {
        let w = u64::from(f.severity.weight());
        if !f.host.trim().is_empty() && f.host != "-" {
            let entry = hosts.entry(f.host.clone()).or_insert_with(|| HostRiskProfile {
                host: f.host.clone(),
                ..HostRiskProfile::default()
            });
            match f.severity {
                Severity::Critical => entry.critical_hits += 1,
                Severity::High => entry.high_hits += 1,
                Severity::Medium => entry.medium_hits += 1,
                Severity::Low => {}
            }
            entry.risk_score = entry.risk_score.saturating_add(w);
            entry.domains.insert(f.domain.as_str().to_string());
            entry.rule_ids.insert(f.rule_id.clone());
            if !f.actor.is_empty() {
                entry.actors.insert(f.actor.clone());
            }
            if !f.source_ip.is_empty() {
                entry.source_ips.insert(f.source_ip.clone());
            }
            update_ts_bounds(&mut entry.first_seen_ms, &mut entry.last_seen_ms, f.timestamp_ms);
        }

        if !f.actor.trim().is_empty() && f.actor != "-" {
            let entry = actors.entry(f.actor.clone()).or_insert_with(|| ActorRiskProfile {
                actor: f.actor.clone(),
                ..ActorRiskProfile::default()
            });
            entry.finding_count += 1;
            match f.severity {
                Severity::Critical => entry.critical_hits += 1,
                Severity::High => entry.high_hits += 1,
                _ => {}
            }
            entry.risk_score = entry.risk_score.saturating_add(w);
            if !f.host.is_empty() {
                entry.hosts.insert(f.host.clone());
            }
            if !f.source_ip.is_empty() {
                entry.source_ips.insert(f.source_ip.clone());
            }
            entry.rule_ids.insert(f.rule_id.clone());
            update_ts_bounds(&mut entry.first_seen_ms, &mut entry.last_seen_ms, f.timestamp_ms);
        }

        if !f.source_ip.trim().is_empty() && f.source_ip != "-" {
            let entry = ips.entry(f.source_ip.clone()).or_insert_with(|| IpRiskProfile {
                ip: f.source_ip.clone(),
                is_private: is_private_or_loopback_ip(&f.source_ip),
                ..IpRiskProfile::default()
            });
            entry.finding_count += 1;
            match f.severity {
                Severity::Critical => entry.critical_hits += 1,
                Severity::High => entry.high_hits += 1,
                _ => {}
            }
            entry.risk_score = entry.risk_score.saturating_add(w);
            if !f.host.is_empty() {
                entry.hosts.insert(f.host.clone());
            }
            if !f.actor.is_empty() {
                entry.actors.insert(f.actor.clone());
            }
            entry.rule_ids.insert(f.rule_id.clone());
            update_ts_bounds(&mut entry.first_seen_ms, &mut entry.last_seen_ms, f.timestamp_ms);
        }
    }

    let mut host_vec: Vec<HostRiskProfile> = hosts.into_values().filter(|h| h.risk_score > 0).collect();
    host_vec.sort_by(|a, b| b.risk_score.cmp(&a.risk_score).then_with(|| a.host.cmp(&b.host)));
    host_vec.truncate(200);

    let mut actor_vec: Vec<ActorRiskProfile> = actors.into_values().collect();
    actor_vec.sort_by(|a, b| b.risk_score.cmp(&a.risk_score).then_with(|| a.actor.cmp(&b.actor)));
    actor_vec.truncate(200);

    let mut ip_vec: Vec<IpRiskProfile> = ips.into_values().collect();
    ip_vec.sort_by(|a, b| b.risk_score.cmp(&a.risk_score).then_with(|| a.ip.cmp(&b.ip)));
    ip_vec.truncate(200);

    (host_vec, actor_vec, ip_vec)
}

/// Compute overall breach verdict from severity counts, kill-chains, and anti-forensics flags.
#[must_use]
pub fn compute_breach_verdict(
    critical_count: u64,
    high_count: u64,
    medium_count: u64,
    kill_chains: &[KillChainMatch],
    anti_forensics: bool,
) -> BreachVerdict {
    if !kill_chains.is_empty() || anti_forensics || critical_count >= 2 {
        BreachVerdict::LikelyCompromised
    } else if critical_count >= 1 || high_count >= 3 {
        BreachVerdict::HighRiskIndicators
    } else if high_count >= 1 || medium_count >= 1 {
        BreachVerdict::SuspiciousActivity
    } else {
        BreachVerdict::NoMajorIndicators
    }
}

fn update_ts_bounds(first: &mut i64, last: &mut i64, ts: i64) {
    if ts <= 0 {
        return;
    }
    if *first == 0 || ts < *first {
        *first = ts;
    }
    if ts > *last {
        *last = ts;
    }
}
