//! Cross-layer False-Negative synthesis (`ONTO-FN-001`..`009`), 6-pillar telemetry completeness
//! auditing, and dependency-ordered `P0 -> P1 -> P2 -> P3` remediation planning.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{LogDomain, Severity, is_private_or_loopback_ip};

use super::graph::{
    clean_token, is_builtin_or_machine_account, is_confirmed_execution_or_effect,
    is_deflected_http_finding,
};
use super::{
    CrossLayerInference, EpistemicStatus, OntologyEpisode, OntologyInput,
    RemediationPriorityItem, TelemetryPillarStatus,
};

/// Longest gap between a deflected probe and a later verified effect that still counts as one chain.
const PROBE_TO_EFFECT_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
/// Longest span within which failures followed by a success form a password-guessing chain.
const SPRAY_TO_LOGON_WINDOW_MS: i64 = 6 * 60 * 60 * 1000;

/// Synthesize cross-layer false-negative recovery inferences that isolated single rules miss.
pub(crate) fn synthesize_cross_layer_inferences(
    input: &OntologyInput<'_>,
    dc_hosts: &BTreeSet<String>,
) -> Vec<CrossLayerInference> {
    let mut out = Vec::new();

    // ONTO-FN-001: Probe-to-Breach Escalation. The same external IP must first be deflected (3xx/4xx)
    // and LATER, within the window, produce a verified execution/effect. Unordered or untimed
    // co-occurrence is not an escalation: internet scanners routinely hit 404s and valid pages.
    let mut ip_deflected: BTreeMap<String, i64> = BTreeMap::new();
    let mut ip_confirmed: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    for f in input.findings {
        let Some(ip) = clean_token(&f.source_ip) else {
            continue;
        };
        if is_private_or_loopback_ip(ip) || f.timestamp_ms <= 0 {
            continue;
        }
        if is_deflected_http_finding(f) {
            ip_deflected
                .entry(ip.to_string())
                .and_modify(|t| *t = (*t).min(f.timestamp_ms))
                .or_insert(f.timestamp_ms);
        } else if is_confirmed_execution_or_effect(f) {
            ip_confirmed
                .entry(ip.to_string())
                .or_default()
                .push((f.rule_id.clone(), f.timestamp_ms));
        }
    }
    for (ip, hits) in ip_confirmed {
        let Some(&probe_ts) = ip_deflected.get(&ip) else {
            continue;
        };
        let rules: Vec<String> = hits
            .iter()
            .filter(|(_, ts)| *ts > probe_ts && *ts - probe_ts <= PROBE_TO_EFFECT_WINDOW_MS)
            .map(|(rule, _)| rule.clone())
            .collect();
        if !rules.is_empty() {
            let sample = rules.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            out.push(CrossLayerInference {
                inference_id: String::from("CHAIN-001"),
                severity: Severity::Critical,
                confidence: String::from("HIGH"),
                title_ko: format!("외부 스캔 후 실제 실행/성공 전환 연쇄 ({ip})"),
                title_en: format!("Probe-to-Execution Escalation Chain ({ip})"),
                pivot: ip.clone(),
                pivot_mask_kind: String::from("IP"),
                evidence_layers: vec![String::from("recon"), String::from("execution")],
                reasoning_ko: format!(
                    "동일 외부 IP({ip})가 차단/리다이렉트(3xx/4xx) 스캔을 수행한 뒤 2xx 실행 또는 내부 보안 경보({sample})로 전환되었습니다. 단순 스캐너가 아닌 실제 침투 성공 가능성이 높습니다."
                ),
                reasoning_en: format!(
                    "External IP {ip} transitioned from deflected HTTP 3xx/4xx probes into verified execution/host hits ({sample}), indicating active exploitation rather than benign scanning."
                ),
                recommended_action_ko: format!(
                    "경계 방화벽/WAF에서 {ip} 즉시 차단 및 해당 시간대 웹·프로세스·세션 전수 점검"
                ),
                recommended_action_en: format!(
                    "Block {ip} at perimeter/WAF immediately and inspect web/process/session telemetry in that window"
                ),
            });
        }
    }

    // ONTO-FN-002: Low-and-Slow AD Spray -> Auth Success -> Privilege / DC Access
    for row in &input.ad_stats.dc_access_matrix {
        if row.failure_count >= 5
            && row.success_count >= 1
            && (row.privileged_4672_count >= 1 || row.is_dc_target)
            && row.first_failure_ms > 0
            && row.last_success_ms > row.first_failure_ms
            && row.last_success_ms - row.first_failure_ms <= SPRAY_TO_LOGON_WINDOW_MS
        {
            let pivot = clean_token(&row.actor)
                .or_else(|| clean_token(&row.source_ip))
                .unwrap_or("unknown");
            let mask_kind = if clean_token(&row.actor).is_some() {
                "USER"
            } else {
                "IP"
            };
            out.push(CrossLayerInference {
                inference_id: String::from("CHAIN-002"),
                // A short run of typos before a correct password is routine; only a privileged
                // logon on a domain controller after sustained guessing is treated as critical.
                severity: if row.privileged_4672_count >= 1 && row.is_dc_target {
                    Severity::Critical
                } else {
                    Severity::High
                },
                confidence: String::from("HIGH"),
                title_ko: format!(
                    "저빈도 로그인 실패 후 권한/DC 접속 성공 ({pivot} → {})",
                    row.target_server
                ),
                title_en: format!(
                    "Low-and-Slow Auth Failure to Privileged/DC Logon ({pivot} -> {})",
                    row.target_server
                ),
                pivot: pivot.to_string(),
                pivot_mask_kind: String::from(mask_kind),
                evidence_layers: vec![String::from("initial_access"), String::from("priv_cred")],
                reasoning_ko: format!(
                    "계정 `{}`(출발지 `{}`)가 `{}`에 {}회 로그인 실패 후 {}회 성공했으며, 특권 부여(4672) {}회·DC 대상={} 조건이 결합되어 저빈도 자격증명 침투가 의심됩니다.",
                    row.actor,
                    row.source_ip,
                    row.target_server,
                    row.failure_count,
                    row.success_count,
                    row.privileged_4672_count,
                    row.is_dc_target
                ),
                reasoning_en: format!(
                    "Account `{}` from `{}` recorded {} failure(s) followed by {} success(es) on `{}` (4672={}, DC={}), signaling a low-and-slow credential compromise.",
                    row.actor,
                    row.source_ip,
                    row.failure_count,
                    row.success_count,
                    row.target_server,
                    row.privileged_4672_count,
                    row.is_dc_target
                ),
                recommended_action_ko: format!(
                    "계정 `{}` 즉시 암호 재설정·Kerberos TGT 무효화 및 출발지 `{}` 원격 접속 경위 확인",
                    row.actor, row.source_ip
                ),
                recommended_action_en: format!(
                    "Reset password and revoke Kerberos TGT for `{}` immediately; verify logon origin `{}`",
                    row.actor, row.source_ip
                ),
            });
            if out.len() >= 8 {
                break;
            }
        }
    }

    // ONTO-FN-003: Multi-Host Lateral Blast Radius (same non-builtin actor touching >= 2 servers including DC/Exchange)
    let mut actor_hosts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in input.findings {
        if f.severity < Severity::Medium || is_deflected_http_finding(f) {
            continue;
        }
        if let (Some(a), Some(h)) = (clean_token(&f.actor), clean_token(&f.host)) {
            if is_builtin_or_machine_account(a) {
                continue;
            }
            actor_hosts
                .entry(a.to_string())
                .or_default()
                .insert(h.to_string());
        }
    }
    for (actor, hosts) in actor_hosts {
        let touches_tier0 = hosts.iter().any(|h| {
            let hl = h.to_ascii_lowercase();
            dc_hosts.contains(&hl) || hl.contains("dc") || hl.contains("exch")
        });
        if hosts.len() >= 2 && touches_tier0 {
            let host_list = hosts.iter().take(4).cloned().collect::<Vec<_>>().join(" → ");
            out.push(CrossLayerInference {
                inference_id: String::from("CHAIN-003"),
                severity: Severity::Critical,
                confidence: String::from("HIGH"),
                title_ko: format!("핵심 서버(DC/Exchange) 포함 다중 호스트 횡적 확산 ({actor})"),
                title_en: format!("Multi-Host Lateral Spread Touching Tier-0 Assets ({actor})"),
                pivot: actor.clone(),
                pivot_mask_kind: String::from("USER"),
                evidence_layers: vec![String::from("lateral"), String::from("priv_cred")],
                reasoning_ko: format!(
                    "계정 `{actor}`가 핵심 자산(DC/Exchange)을 포함한 {}개 호스트({host_list})에서 연속 경보를 발생시켜 횡적 이동 및 권한 확대 위험이 높습니다.",
                    hosts.len()
                ),
                reasoning_en: format!(
                    "Account `{actor}` triggered correlated alerts across {} hosts including Tier-0 assets ({host_list}), signaling active lateral movement.",
                    hosts.len()
                ),
                recommended_action_ko: format!(
                    "계정 `{actor}` 즉시 비활성화, 연관 호스트({host_list}) 원격 세션 강제 종료 및 지속성(서비스/예약작업) 점검"
                ),
                recommended_action_en: format!(
                    "Disable `{actor}`, terminate active sessions on ({host_list}), and inspect services/scheduled tasks"
                ),
            });
        }
    }

    // ONTO-FN-004: Anti-Forensics + Weak Signal Elevation
    if input.anti_forensics_detected
        && (input.findings.iter().any(|finding| finding.rule_id != "WIN-LOG-CLEAR-001")
            || !input.behavioral_anomalies.is_empty()
            || !input.geo_anomalies.is_empty())
    {
        out.push(CrossLayerInference {
            inference_id: String::from("CHAIN-004"),
            severity: Severity::Critical,
            confidence: String::from("HIGH"),
            title_ko: String::from("감사 로그 삭제·약화(안티포렌식)와 이상 징후 동반 탐지"),
            title_en: String::from("Anti-Forensics Log Tampering Combined with Anomalies"),
            pivot: String::from("감사 로그 삭제 · 변조 연쇄"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![String::from("evasion"), String::from("execution")],
            reasoning_ko: String::from(
                "이벤트 로그 삭제(1102/104) 또는 감사 정책 변경(4719) 흔적이 다른 이상 징후와 함께 발견되었습니다. 로컬 로그가 일부 소실되어 실제 침해 흔적이 누락되었을 가능성이 높습니다.",
            ),
            reasoning_en: String::from(
                "Audit log clearing (1102/104) or policy tampering (4719) co-occurred with other anomalies; local evidence is likely truncated and requires out-of-band SIEM/DC/Firewall correlation.",
            ),
            recommended_action_ko: String::from(
                "대상 서버 즉시 네트워크 격리, 중앙 SIEM·방화벽·AD DC 원본 로그 확보 및 메모리/디스크 포렌식 착수",
            ),
            recommended_action_en: String::from(
                "Isolate host immediately, collect central SIEM/Firewall/DC logs, and initiate memory/disk forensics",
            ),
        });
    }

    // ONTO-FN-005: Cross-Domain Web-to-Host/AD Pivot
    let has_web_exec = input.findings.iter().any(|f| {
        matches!(f.domain, LogDomain::IisW3c | LogDomain::ExchangeServer)
            && is_confirmed_execution_or_effect(f)
            && f.severity >= Severity::High
    });
    let has_host_ad = input.findings.iter().any(|f| {
        matches!(f.domain, LogDomain::WindowsEvent | LogDomain::ActiveDirectory)
            && f.severity >= Severity::High
    });
    if has_web_exec && has_host_ad {
        out.push(CrossLayerInference {
            inference_id: String::from("CHAIN-005"),
            severity: Severity::Critical,
            confidence: String::from("HIGH"),
            title_ko: String::from("웹/Exchange 침투에서 내부 Windows·AD 계층으로 이어지는 교차 연쇄"),
            title_en: String::from("Cross-Domain Pivot from Web/Exchange to Windows/AD Layer"),
            pivot: String::from("웹/Exchange → 내부 AD 연쇄"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![
                String::from("initial_access"),
                String::from("execution"),
                String::from("lateral"),
            ],
            reasoning_ko: String::from(
                "외부 노출 웹/Exchange 계층의 고위험 침투 징후와 내부 Windows/Sysmon/AD 계층의 고위험 실행·권한 징후가 동일 분석 범위에서 함께 관측되었습니다.",
            ),
            reasoning_en: String::from(
                "High-severity Web/Exchange exploitation findings co-occur with Windows/Sysmon/AD execution/privilege alerts in the same investigation window.",
            ),
            recommended_action_ko: String::from(
                "DMZ 웹/Exchange 서버와 내부 AD DC 간 통신 차단 점검, 웹쉘 경로 삭제 및 영향 계정 자격증명 전면 교체",
            ),
            recommended_action_en: String::from(
                "Audit DMZ Web/Exchange-to-DC traffic, purge webshells, and rotate impacted credentials",
            ),
        });
    }

    // ONTO-FN-006: Stealth C2 / Beaconing or Impossible Travel + Corroborating Hit
    if (!input.behavioral_anomalies.is_empty() || !input.geo_anomalies.is_empty())
        && input
            .findings
            .iter()
            .any(is_confirmed_execution_or_effect)
    {
        let pivot = input
            .behavioral_anomalies
            .first()
            .map(|b| b.actor_or_host.clone())
            .or_else(|| input.geo_anomalies.first().map(|g| g.ip.clone()))
            .unwrap_or_else(|| String::from("은밀한 비코닝 · 이상 통신"));
        out.push(CrossLayerInference {
            inference_id: String::from("CHAIN-006"),
            severity: Severity::High,
            confidence: String::from("MEDIUM"),
            title_ko: format!("행위 이상(비코닝/엔트로피) 또는 불가능한 지리 이동 동반 탐지 ({pivot})"),
            title_en: format!("Stealth Behavioral / Impossible Travel Correlation ({pivot})"),
            pivot,
            pivot_mask_kind: String::from("HOST"),
            evidence_layers: vec![String::from("exfil_impact")],
            reasoning_ko: format!(
                "비시그니처 행위 이상 {}건 · GeoIP 이상 {}건이 보안 경보와 함께 관측되어 은밀한 C2 통신 또는 데이터 유출 가능성을 점검해야 합니다.",
                input.behavioral_anomalies.len(),
                input.geo_anomalies.len()
            ),
            reasoning_en: format!(
                "{} behavioral anomaly(ies) and {} GeoIP anomaly(ies) co-occurred with security alerts, warranting C2/exfiltration inspection.",
                input.behavioral_anomalies.len(),
                input.geo_anomalies.len()
            ),
            recommended_action_ko: String::from(
                "아웃바운드 프록시/방화벽·DNS 로그에서 주기적 비코닝 대상 도메인/IP 차단 및 해당 호스트 프로세스 점검",
            ),
            recommended_action_en: String::from(
                "Block beaconing destinations in egress firewall/DNS and inspect originating host processes",
            ),
        });
    }

    // ONTO-FN-007: Credential Theft -> Lateral Movement / Remote Execution Escalation
    let cred_hits: Vec<&str> = input
        .findings
        .iter()
        .filter(|f| {
            let m = f.mitre_id.to_ascii_uppercase();
            f.severity >= Severity::High
                && (m.starts_with("T1003") || m.starts_with("T1558") || m.starts_with("T1649"))
        })
        .map(|f| f.rule_id.as_str())
        .collect();
    let lat_hits: Vec<&str> = input
        .findings
        .iter()
        .filter(|f| {
            let m = f.mitre_id.to_ascii_uppercase();
            f.severity >= Severity::Medium
                && !is_deflected_http_finding(f)
                && (m.starts_with("T1021")
                    || m.starts_with("T1550")
                    || m.starts_with("T1047")
                    || m.starts_with("T1053")
                    || m.starts_with("T1543"))
        })
        .map(|f| f.rule_id.as_str())
        .collect();
    if !cred_hits.is_empty() && !lat_hits.is_empty() {
        out.push(CrossLayerInference {
            inference_id: String::from("CHAIN-007"),
            severity: Severity::Critical,
            confidence: String::from("HIGH"),
            title_ko: String::from("자격증명 탈취(LSASS/NTDS/Kerberos) → 횡적 이동·지속성 확산 연쇄"),
            title_en: String::from("Credential Theft to Lateral Movement / Persistence Chain"),
            pivot: String::from("자격증명 탈취 → 내부 확산 연쇄"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![
                String::from("priv_cred"),
                String::from("lateral"),
                String::from("persistence"),
            ],
            reasoning_ko: format!(
                "자격증명 탈취 신호 {}건({})과 원격 횡적이동·지속성 확보 신호 {}건({})이 동일 조사 구간에서 결합되었습니다. 도메인 전역 장악(Domain Dominance) 직전 단계일 가능성이 높습니다.",
                cred_hits.len(),
                cred_hits.iter().take(2).copied().collect::<Vec<_>>().join(", "),
                lat_hits.len(),
                lat_hits.iter().take(2).copied().collect::<Vec<_>>().join(", "),
            ),
            reasoning_en: format!(
                "{} credential theft alert(s) combined with {} lateral/persistence signal(s) in the same scope, indicating imminent domain-wide escalation.",
                cred_hits.len(),
                lat_hits.len(),
            ),
            recommended_action_ko: String::from(
                "krbtgt 이중 재설정 검토, 영향 호스트 즉시 격리 및 관리자 그룹/예약작업/신규 서비스 전수 감사",
            ),
            recommended_action_en: String::from(
                "Evaluate double krbtgt reset, isolate affected hosts immediately, and audit admin groups, tasks, and services",
            ),
        });
    }

    // ONTO-FN-008: Defense Impairment (Defender/AMSI/BYOVD/Firewall) -> Pre-Ransomware / Destructive Impact
    let has_defense_evasion = input.findings.iter().any(|f| {
        let m = f.mitre_id.to_ascii_uppercase();
        f.severity >= Severity::High && (m.starts_with("T1562") || m.starts_with("T1014"))
    });
    let has_impact_or_mass = input.findings.iter().any(|f| {
        let m = f.mitre_id.to_ascii_uppercase();
        f.severity >= Severity::High
            && (m.starts_with("T1490")
                || m.starts_with("T1486")
                || m.starts_with("T1485")
                || m.starts_with("T1484"))
    });
    if has_defense_evasion && has_impact_or_mass {
        out.push(CrossLayerInference {
            inference_id: String::from("CHAIN-008"),
            severity: Severity::Critical,
            confidence: String::from("HIGH"),
            title_ko: String::from("보안 기능 무력화(Defender/BYOVD) + 백업 삭제·랜섬웨어 전조 결합"),
            title_en: String::from("Defense Impairment Combined with Pre-Ransomware / Backup Destruction"),
            pivot: String::from("보안 무력화 → 백업 파괴 연쇄"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![String::from("evasion"), String::from("exfil_impact")],
            reasoning_ko: String::from(
                "백신/EDR·방화벽 무력화(T1562/BYOVD)와 섀도 복사본 삭제·GPO 변조·랜섬웨어/와이퍼 징후(T1490/T1486/T1484)가 동시 관측되었습니다. 즉각적인 망 분리 및 오프라인 백업 보호가 필요합니다.",
            ),
            reasoning_en: String::from(
                "Security-control tampering (T1562/BYOVD) co-occurred with shadow-copy deletion, GPO abuse, or ransomware/wiper indicators — immediate network containment and immutable backup protection are urgent.",
            ),
            recommended_action_ko: String::from(
                "즉시 영향 세그먼트 및 AD DC/백업 서버 네트워크 격리, 오프라인·불변 백업 저장소 분리 확인",
            ),
            recommended_action_en: String::from(
                "Immediately isolate impacted network segments, protect AD DC and backup repositories, and verify immutable offline backups",
            ),
        });
    }

    // ONTO-FN-009: Distributed Low-and-Slow Password Spray (1 IP failing against >= 3 distinct accounts)
    let mut ip_failed_accounts: BTreeMap<String, (BTreeSet<String>, u64, u64)> = BTreeMap::new();
    for row in &input.ad_stats.dc_access_matrix {
        if row.failure_count == 0 {
            continue;
        }
        let Some(ip) = clean_token(&row.source_ip) else {
            continue;
        };
        // The rule is about one network source; a host name or the loopback address is the machine
        // itself (console and service logons), not a sprayer.
        if !ip
            .parse::<std::net::IpAddr>()
            .is_ok_and(|addr| !addr.is_loopback() && !addr.is_unspecified())
        {
            continue;
        }
        let Some(acct) = clean_token(&row.actor) else {
            continue;
        };
        if is_builtin_or_machine_account(acct) {
            continue;
        }
        let entry = ip_failed_accounts
            .entry(ip.to_string())
            .or_insert_with(|| (BTreeSet::new(), 0, 0));
        entry.0.insert(acct.to_ascii_lowercase());
        entry.1 = entry.1.saturating_add(row.failure_count);
        entry.2 = entry.2.saturating_add(row.success_count);
    }
    for (ip, (accounts, fails, succs)) in ip_failed_accounts {
        if accounts.len() >= 3 {
            let sev = if succs > 0 {
                Severity::Critical
            } else {
                Severity::High
            };
            out.push(CrossLayerInference {
                inference_id: String::from("CHAIN-009"),
                severity: sev,
                confidence: String::from("HIGH"),
                title_ko: format!(
                    "다중 계정 대상 저빈도 패스워드 스프레이 탐지 ({ip} → {}개 계정)",
                    accounts.len()
                ),
                title_en: format!(
                    "Distributed Low-and-Slow Password Spray ({ip} -> {} accounts)",
                    accounts.len()
                ),
                pivot: ip.clone(),
                pivot_mask_kind: String::from("IP"),
                evidence_layers: vec![String::from("initial_access")],
                reasoning_ko: format!(
                    "단일 출발지 `{ip}`가 계정 잠금 임계치를 우회하며 {}개 서로 다른 계정에 총 {}회 인증 실패(성공 {}건)를 발생시켰습니다.",
                    accounts.len(),
                    fails,
                    succs
                ),
                reasoning_en: format!(
                    "Single source `{ip}` generated {fails} authentication failure(s) ({succs} success) spread across {} distinct accounts to evade per-account lockout thresholds.",
                    accounts.len()
                ),
                recommended_action_ko: format!(
                    "출발지 `{ip}` 접근 차단 및 대상 계정 {}개(특히 성공 기록 계정) 암호 재설정·MFA 점검",
                    accounts.len()
                ),
                recommended_action_en: format!(
                    "Block source `{ip}` and audit/reset the {} targeted accounts (prioritizing any with successful logons)",
                    accounts.len()
                ),
            });
            if out.len() >= 12 {
                break;
            }
        }
    }

    // ONTO-FN-010: Pre-Ransomware 6-Stage Kill-Chain Early Warning
    let pr_stages = assess_pre_ransomware_stages(input.findings);
    let has_late_stage = pr_stages.iter().any(|(k, _, _, _)| {
        matches!(k.as_str(), "defense_evasion" | "mass_deploy_prep" | "encryption_impact")
    });
    if pr_stages.len() >= 2 && (has_late_stage || pr_stages.len() >= 3) {
        let stage_labels_ko: Vec<&str> = pr_stages.iter().map(|(_, ko, _, _)| ko.as_str()).collect();
        let stage_labels_en: Vec<&str> = pr_stages.iter().map(|(_, _, en, _)| en.as_str()).collect();
        let sample_rules: Vec<String> = pr_stages
            .iter()
            .flat_map(|(_, _, _, rs)| rs.iter().take(2).cloned())
            .take(6)
            .collect();
        let sev = if pr_stages.len() >= 3
            || pr_stages
                .iter()
                .any(|(k, _, _, _)| matches!(k.as_str(), "mass_deploy_prep" | "encryption_impact"))
        {
            Severity::Critical
        } else {
            Severity::High
        };
        out.push(CrossLayerInference {
            inference_id: String::from("CHAIN-010"),
            severity: sev,
            confidence: String::from("HIGH"),
            title_ko: format!(
                "랜섬웨어 전조 다단계 킬체인 조기경보 ({}/6단계 관측)",
                pr_stages.len()
            ),
            title_en: format!(
                "Pre-Ransomware Kill-Chain Early Warning ({}/6 Stages Observed)",
                pr_stages.len()
            ),
            pivot: String::from("Pre-Ransomware-KillChain"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![
                String::from("priv_cred"),
                String::from("defense_evasion"),
                String::from("lateral"),
                String::from("impact_exfil"),
            ],
            reasoning_ko: format!(
                "랜섬웨어 배포 직전에 나타나는 6개 전조 단계 중 {}개 단계([{}])가 동시·연속 관측되었습니다(관련 규칙: {}). 암호화 개시 전 골든타임 내 SYSVOL·백업·EDR·특권 계정을 즉시 점검해야 합니다.",
                pr_stages.len(),
                stage_labels_ko.join(" → "),
                sample_rules.join(", ")
            ),
            reasoning_en: format!(
                "Observed {} of 6 Pre-Ransomware Kill-Chain stages ([{}]) across rules [{}]. Immediate pre-encryption containment of SYSVOL/GPO, backups, EDR exclusions, and Tier-0 accounts is required.",
                pr_stages.len(),
                stage_labels_en.join(" -> "),
                sample_rules.join(", ")
            ),
            recommended_action_ko: String::from(
                "1) SYSVOL ScheduledTasks.xml·GPO 스크립트 및 백업 격리 상태 즉시 확인 2) Defender 예외경로·RMM 서비스·활성 SMB/RDP 세션 점검 3) `--emit-triage-script`로 생성된 읽기전용 PowerShell 현장 조사 스크립트 실행 후 Round-2 재분석"
            ),
            recommended_action_en: String::from(
                "1) Audit SYSVOL ScheduledTasks.xml/GPO scripts and immutable backup health 2) Inspect Defender exclusions, active RMM agents, and SMB/RDP sessions 3) Run the generated read-only PowerShell triage script (`--emit-triage-script`) and ingest Round-2 snapshot"
            ),
        });
    }

    out
}

/// Evaluate which of the 6 canonical Pre-Ransomware Kill-Chain stages have active non-deflected signals.
/// Returns `Vec<(stage_key, label_ko, label_en, matched_rule_ids)>`.
pub(crate) fn assess_pre_ransomware_stages(
    findings: &[crate::model::ForensicFinding],
) -> Vec<(String, String, String, Vec<String>)> {
    let stage_defs: [(&str, &str, &str); 6] = [
        ("recon_spray", "1. AD 정찰·계정열거", "1. AD Recon & Spray"),
        ("cred_tier0", "2. 자격증명·Tier-0 탈취", "2. Credential & Tier-0"),
        ("defense_evasion", "3. 백신·백업·복구 무력화", "3. Defense & Backup Sabotage"),
        ("rmm_exfil", "4. RMM 장악·이중협박 유출", "4. RMM & Exfiltration"),
        ("mass_deploy_prep", "5. GPO/SYSVOL·측면 배포준비", "5. Mass GPO/Lateral Prep"),
        ("encryption_impact", "6. 대량 암호화·파괴 징후", "6. Encryption / Wiper Impact"),
    ];
    let mut hits: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for f in findings {
        if is_deflected_http_finding(f) {
            continue;
        }
        let r = f.rule_id.as_str();
        let stage = if matches!(
            r,
            "AD-SPRAY-006" | "AD-LDAP-DNS-022" | "WIN-AD-RECON-001" | "AD-RECON-BLOODHOUND-024"
        ) || r.contains("BLOODHOUND")
            || r.contains("ADFIND")
        {
            Some("recon_spray")
        } else if matches!(
            r,
            "AD-DCSYNC-001"
                | "AD-SHADOWCOPY-019"
                | "AD-CRED-DUMP-010"
                | "AD-DPAPI-017"
                | "AD-KERBEROAST-002"
                | "AD-GOLDEN-TICKET-020"
                | "AD-ZEROLOGON-032"
                | "AD-PRIV-GROUP-004"
                | "AD-ADCS-ESC-008"
                | "AD-COERCION-RELAY-CHAIN-033"
                | "WIN-LSASS-DUMP-001"
        ) || r.contains("LSASS")
            || r.contains("NTDS")
            || r.contains("DCSYNC")
        {
            Some("cred_tier0")
        } else if matches!(
            r,
            "RANSOM-PRE-DEFENDER-TAMPER-001"
                | "RANSOM-PRE-BACKUP-STOP-002"
                | "RANSOM-PRE-SAFEBOOT-004"
                | "RANSOM-PRE-TRIAGE-ARTIFACT-006"
                | "WIN-LOG-CLEAR-001"
                | "WIN-AUDIT-TAMPER-003"
                | "WIN-DEFENDER-DISABLE-006"
                | "WIN-BYOVD-DRIVER-001"
        ) || r.contains("VSS")
            || r.contains("DEFENDER")
            || r.contains("BYOVD")
        {
            Some("defense_evasion")
        } else if matches!(
            r,
            "RANSOM-PRE-RMM-ABUSE-003" | "NET-TUNNEL-EXFIL-EXT-001"
        ) || r.contains("RCLONE")
            || r.contains("EXFIL")
        {
            Some("rmm_exfil")
        } else if matches!(
            r,
            "AD-GPO-TASK-DEPLOY-036"
                | "RANSOM-PRE-SYSVOL-STAGE-005"
                | "WIN-PSEXEC-LATERAL-004"
                | "WIN-SMB-ADMIN-SHARE-008"
                | "WIN-WMI-LATERAL-001"
                | "WIN-WINRM-LATERAL-001"
        ) || r.contains("PSEXEC")
            || r.contains("GPO-TASK")
        {
            Some("mass_deploy_prep")
        } else if matches!(
            r,
            "INFRA-SMB-RANSOM-SPIKE-004" | "WIN-RANSOM-WIPER-MBR-001"
        ) || r.contains("RANSOM-SPIKE")
            || r.contains("WIPER")
        {
            Some("encryption_impact")
        } else {
            None
        };
        if let Some(st) = stage {
            hits.entry(st).or_default().insert(f.rule_id.clone());
        }
    }
    let mut out = Vec::new();
    for (k, ko, en) in stage_defs {
        if let Some(rules) = hits.get(k) {
            out.push((
                k.to_string(),
                ko.to_string(),
                en.to_string(),
                rules.iter().cloned().collect(),
            ));
        }
    }
    out
}

/// Identify Tier-0 / core enterprise infrastructure accounts (`DC$`, `EX$`, `krbtgt`, `SYSTEM`,
/// or machine accounts matching known DC hostnames) that MUST NEVER receive naive "block/disable account" advice.
pub(crate) fn is_tier0_infra_account(token: &str, dc_hosts: &BTreeSet<String>) -> bool {
    let raw = token.trim();
    if raw.is_empty() {
        return false;
    }
    let short = raw.rsplit('\\').next().unwrap_or(raw).to_ascii_lowercase();
    if matches!(
        short.as_str(),
        "system" | "local service" | "network service" | "krbtgt" | "administrator"
    ) {
        return true;
    }
    if let Some(stem) = short.strip_suffix('$') {
        if dc_hosts
            .iter()
            .any(|dc| dc.to_ascii_lowercase().starts_with(stem) || stem.starts_with(&dc.to_ascii_lowercase()))
        {
            return true;
        }
        if stem.starts_with("dc")
            || stem.contains("-dc")
            || stem.starts_with("ad")
            || stem.starts_with("exch")
            || (stem.starts_with("ex") && stem.len() >= 3 && stem.as_bytes()[2].is_ascii_digit())
            || stem.contains("mail")
        {
            return true;
        }
    }
    false
}

/// Evaluate 6 canonical on-premises telemetry pillars so evidence blind spots are
/// quantitatively transparent (`0..100%` completeness).
pub(crate) fn evaluate_telemetry_pillars(
    input: &OntologyInput<'_>,
) -> (Vec<TelemetryPillarStatus>, u32) {
    let specs: [(&str, &str, &str, &[&str]); 6] = [
        (
            "web_edge",
            "웹 · IIS · HTTPERR",
            "Web / IIS / HTTPERR",
            &["iis", "w3c", "httperr", "nginx", "apache", "haproxy"],
        ),
        (
            "win_security",
            "Windows 보안 · 인증 (Security.evtx)",
            "Windows Security / Auth",
            &["security", "evtx", "windows", "xml", "json"],
        ),
        (
            "exec_sysmon",
            "프로세스 실행 · Sysmon · PowerShell",
            "Process / Sysmon / PowerShell",
            &["sysmon", "powershell", "psreadline", "scriptblock", "defender"],
        ),
        (
            "ad_dc",
            "Active Directory · 도메인 컨트롤러",
            "Active Directory / DC",
            &["active directory", "ad", "ntds", "kerberos", "directory", "dc"],
        ),
        (
            "exchange_gw",
            "Exchange · 그룹웨어",
            "Exchange / Groupware",
            &["exchange", "owa", "ecp", "ews", "smtp", "sharepoint"],
        ),
        (
            "net_backup",
            "방화벽 · 네트워크 · 백업/가상화",
            "Firewall / Network / Backup",
            &["firewall", "pfirewall", "netstat", "vpn", "esxi", "veeam", "sql"],
        ),
    ];

    let mut pillars = Vec::with_capacity(specs.len());
    let mut observed_pillars = 0u32;

    for (key, ko, en, tokens) in specs {
        let mut files = 0usize;
        let mut events = 0u64;
        for fc in input.file_coverage {
            let hay = format!(
                "{} {} {}",
                fc.path.to_ascii_lowercase(),
                fc.format.to_ascii_lowercase(),
                fc.domain.to_ascii_lowercase()
            );
            let matched = match key {
                "win_security" => {
                    hay.contains("security")
                        || (hay.contains("evtx") && !hay.contains("sysmon") && !hay.contains("powershell"))
                        || hay.contains("windows event")
                }
                _ => tokens.iter().any(|t| hay.contains(t)),
            };
            if matched {
                files += 1;
                events = events.saturating_add(fc.events_seen);
            }
        }
        // Also credit domains observed directly in findings
        let domain_hit = input.findings.iter().any(|f| match key {
            "web_edge" => matches!(f.domain, LogDomain::IisW3c | LogDomain::HttpErr),
            "win_security" => matches!(f.domain, LogDomain::WindowsEvent),
            "exec_sysmon" => {
                f.rule_id.contains("SYSMON")
                    || f.rule_id.contains("PS-")
                    || f.rule_id.contains("LOLBIN")
            }
            "ad_dc" => matches!(f.domain, LogDomain::ActiveDirectory),
            "exchange_gw" => matches!(f.domain, LogDomain::ExchangeServer),
            "net_backup" => matches!(
                f.domain,
                LogDomain::EdgeNetworkVpn | LogDomain::VirtualizationBackup | LogDomain::DatabaseAudit
            ),
            _ => false,
        });

        let missing_requested = input.missing_log_requests.iter().any(|r| {
            let hay = format!(
                "{} {}",
                r.missing_log_type_en.to_ascii_lowercase(),
                r.missing_log_type_ko
            );
            tokens.iter().any(|t| hay.contains(t))
        });

        let (status, note_ko, note_en) = if files > 0 && !missing_requested {
            observed_pillars += 2;
            (
                String::from("observed"),
                format!("{files}개 파일 ({events}건) 정상 관측 완료"),
                format!("{files} file(s) ({events} events) observed"),
            )
        } else if files > 0 {
            observed_pillars += 1;
            (
                String::from("partial"),
                format!("{files}개 파일 부분 관측 (교차 로그 보강 권장)"),
                format!("{files} file(s) partially observed (corroboration advised)"),
            )
        } else if domain_hit {
            (
                String::from("missing"),
                String::from("직접 로그 미제출 (타 채널 간접 신호만 관측 — 해당 원본 로그 수집 필요)"),
                String::from("Not supplied directly (indirect signals only — collect raw logs)"),
            )
        } else {
            (
                String::from("missing"),
                String::from("제출 로그 없음 — 해당 계층 침해 흔적은 추가 수집 필요"),
                String::from("Not supplied — collect this layer to eliminate blind spots"),
            )
        };

        pillars.push(TelemetryPillarStatus {
            pillar_key: key.to_string(),
            label_ko: ko.to_string(),
            label_en: en.to_string(),
            status,
            observed_files: files,
            observed_events: events,
            note_ko,
            note_en,
        });
    }

    let pct = ((observed_pillars * 100) / ((specs.len() as u32) * 2)).min(100);
    (pillars, pct)
}

/// Build dependency-ordered, responder-friendly P0..P3 remediation roadmap.
pub(crate) fn build_priority_remediations(
    input: &OntologyInput<'_>,
    episodes: &[OntologyEpisode],
    cross_layer: &[CrossLayerInference],
    confirmed_cnt: usize,
    deflected_cnt: usize,
) -> Vec<RemediationPriorityItem> {
    let mut plan: Vec<RemediationPriorityItem> = Vec::new();
    let mut order = 1usize;

    // P0: Confirmed Intrusion Containment (Host isolation, IP block, Credential revocation)
    for ep in episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::ConfirmedIntrusion)
        .take(4)
    {
        let scope = if !ep.affected_hosts.is_empty() {
            ep.affected_hosts.join(", ")
        } else {
            ep.pivot_token.clone()
        };
        let mask_kind = if !ep.affected_hosts.is_empty() {
            String::from("HOST")
        } else {
            ep.pivot_mask_kind.clone()
        };
        let is_tier0_pivot = is_tier0_infra_account(&ep.pivot_token, &BTreeSet::new());
        let step3_ko = if is_tier0_pivot {
            String::from("핵심 인프라 계정(DC$/EX$/SYSTEM)은 즉시 비활성화 금지 — 호스트 프로세스·권한 위임·SYSVOL·백업 무결성 검증 후 침해 확정 시 안전 암호 순환 및 세그먼트 격리")
        } else {
            String::from("연관 계정 암호 재설정·활성 세션 강제 종료 및 방화벽/EDR 차단 규칙 즉시 적용")
        };
        let step3_en = if is_tier0_pivot {
            String::from("Do NOT disable Tier-0 infra account (DC$/EX$/SYSTEM) blindly — verify host processes/delegation/SYSVOL/backups first, then perform segmented containment and safe credential rotation if confirmed")
        } else {
            String::from("Reset impacted credentials, revoke active sessions, and apply firewall/EDR containment blocks")
        };
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P0"),
            sla_ko: String::from("즉시 조치 (15분 이내)"),
            sla_en: String::from("Immediate (Within 15 min)"),
            category_ko: String::from("확정 침해 격리 · 차단"),
            category_en: String::from("Confirmed Intrusion Containment"),
            title_ko: format!("[{}] {}", ep.episode_id, ep.title_ko),
            title_en: format!("[{}] {}", ep.episode_id, ep.title_en),
            why_now_ko: ep.verification_rationale_ko.clone(),
            why_now_en: ep.verification_rationale_en.clone(),
            target_scope: scope,
            target_mask_kind: mask_kind,
            concrete_steps_ko: vec![
                ep.recommended_first_step_ko.clone(),
                String::from("조치 전 메모리 덤프 및 원본 이벤트(.evtx)·웹로그 사본을 읽기전용으로 별도 보전"),
                step3_ko,
            ],
            concrete_steps_en: vec![
                ep.recommended_first_step_en.clone(),
                String::from("Preserve volatile memory and read-only copies of raw .evtx / web logs before remediation"),
                step3_en,
            ],
            verification_check_ko: String::from("격리·차단 후 30분간 동일 피벗(IP/계정)의 신규 인증·웹 실행 이벤트 0건 확인"),
            verification_check_en: String::from("Verify zero new auth/execution events from this pivot for 30 minutes post-containment"),
        });
        order += 1;
    }

    // P0: Anti-forensics specific emergency action
    if input.anti_forensics_detected {
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P0"),
            sla_ko: String::from("즉시 조치 (15분 이내)"),
            sla_en: String::from("Immediate (Within 15 min)"),
            category_ko: String::from("증거 보전 · 감사 정책 복구"),
            category_en: String::from("Evidence Preservation & Audit Recovery"),
            title_ko: String::from("삭제된 로컬 로그 대체 증거(SIEM·DC·방화벽) 즉시 확보"),
            title_en: String::from("Acquire Out-of-Band SIEM / DC / Firewall Evidence Immediately"),
            why_now_ko: String::from(
                "이벤트 로그 삭제(1102/104) 또는 감사 정책 약화(4719)가 탐지되어 로컬 증거만으로는 침해 범위를 단정할 수 없습니다.",
            ),
            why_now_en: String::from(
                "Event log clearing (1102/104) or audit tampering (4719) means local logs are incomplete.",
            ),
            target_scope: String::from("SIEM / AD DC / Perimeter Firewall"),
            target_mask_kind: String::from("CONCEPT"),
            concrete_steps_ko: vec![
                String::from("로테이션으로 덮어쓰기 전에 중앙 SIEM·AD DC·방화벽/WAF 원본 로그를 즉시 추출"),
                String::from("대상 서버 감사 정책(`auditpol /get /category:*`) 점검 및 강제 복구"),
            ],
            concrete_steps_en: vec![
                String::from("Export central SIEM, AD DC, and Firewall/WAF logs before log rotation overwrites them"),
                String::from("Audit and restore host logging policy via `auditpol /get /category:*`"),
            ],
            verification_check_ko: String::from("추가 확보한 로그를 `fdai-log-win`에 병합 재분석하여 공백 구간 해소 확인"),
            verification_check_en: String::from("Re-run `fdai-log-win` with the newly collected logs to close the evidence gap"),
        });
        order += 1;
    }

    // P1: Suspected Compromise verification
    for ep in episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::SuspectedCompromise)
        .take(3)
    {
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P1"),
            sla_ko: String::from("긴급 검증 (1시간 이내)"),
            sla_en: String::from("Urgent Verification (Within 1 hr)"),
            category_ko: String::from("침해 의심 정밀 대조"),
            category_en: String::from("Suspected Compromise Verification"),
            title_ko: format!("[{}] {}", ep.episode_id, ep.title_ko),
            title_en: format!("[{}] {}", ep.episode_id, ep.title_en),
            why_now_ko: ep.verification_rationale_ko.clone(),
            why_now_en: ep.verification_rationale_en.clone(),
            target_scope: ep.pivot_token.clone(),
            target_mask_kind: ep.pivot_mask_kind.clone(),
            concrete_steps_ko: vec![
                ep.recommended_first_step_ko.clone(),
                String::from("해당 시각 전후 15분의 Windows Security/Sysmon·PowerShell 로그와 교차 대조"),
            ],
            concrete_steps_en: vec![
                ep.recommended_first_step_en.clone(),
                String::from("Cross-check +/-15 min Windows Security/Sysmon/PowerShell telemetry around the event"),
            ],
            verification_check_ko: String::from("정상 업무 행위 여부 확인 후, 비인가 행위 확인 시 즉시 P0 격리 절차로 승격"),
            verification_check_en: String::from("Confirm authorization; escalate immediately to P0 containment if unauthorized"),
        });
        order += 1;
    }

    // P1/P2: Missing Corroborating Log Collection (Eliminate FN Blind Spots)
    if !input.missing_log_requests.is_empty() {
        let top_missing: Vec<String> = input
            .missing_log_requests
            .iter()
            .take(3)
            .map(|r| format!("{} ({})", r.missing_log_type_ko, r.target_hosts.join(", ")))
            .collect();
        let top_missing_en: Vec<String> = input
            .missing_log_requests
            .iter()
            .take(3)
            .map(|r| format!("{} ({})", r.missing_log_type_en, r.target_hosts.join(", ")))
            .collect();
        plan.push(RemediationPriorityItem {
            order,
            priority: if confirmed_cnt > 0 {
                String::from("P1")
            } else {
                String::from("P2")
            },
            sla_ko: if confirmed_cnt > 0 {
                String::from("긴급 수집 (1시간 이내)")
            } else {
                String::from("교차 검증 (24시간 이내)")
            },
            sla_en: if confirmed_cnt > 0 {
                String::from("Urgent Collection (Within 1 hr)")
            } else {
                String::from("Corroboration (Within 24 hr)")
            },
            category_ko: String::from("추가 로그 확보 및 정밀 확인"),
            category_en: String::from("Additional Log Collection & Verification"),
            title_ko: format!(
                "교차 검증용 누락 로그 {}건 추가 수집 및 통합 재분석",
                input.missing_log_requests.len()
            ),
            title_en: format!(
                "Collect {} Missing Corroborating Log Source(s) & Re-Analyze",
                input.missing_log_requests.len()
            ),
            why_now_ko: String::from(
                "현재 제출된 로그만으로는 웹→호스트→AD 간 연쇄 실행 여부를 완전히 단정할 수 없어 정확한 판정을 위해 추가 로그 확인이 필요합니다.",
            ),
            why_now_en: String::from(
                "Supplied logs alone cannot completely rule out downstream host/AD execution; collect missing logs for full visibility.",
            ),
            target_scope: format!("{}개 누락 로그 유형", input.missing_log_requests.len()),
            target_mask_kind: String::from("CONCEPT"),
            concrete_steps_ko: top_missing,
            concrete_steps_en: top_missing_en,
            verification_check_ko: String::from("`fdai-log-win`의 `[C]` 수집 스크립트 실행 후 기존 로그와 병합 재분석 완료"),
            verification_check_en: String::from("Run the read-only `[C]` collector script and re-run unified analysis"),
        });
        order += 1;
    }

    // P2: Hardening for Deflected External Probes
    if deflected_cnt > 0 {
        let probe_ips: Vec<String> = episodes
            .iter()
            .filter(|e| e.epistemic_status == EpistemicStatus::DeflectedProbe)
            .take(5)
            .map(|e| e.pivot_token.clone())
            .collect();
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P2"),
            sla_ko: String::from("방어 강화 (24시간 이내)"),
            sla_en: String::from("Hardening (Within 24 hr)"),
            category_ko: String::from("외부 공격 시도 예방 · WAF 보강"),
            category_en: String::from("External Probe Prevention & WAF Hardening"),
            title_ko: format!(
                "차단/리다이렉트된 외부 공격 시도({deflected_cnt}개 IP/에피소드) 선제 방어 보강"
            ),
            title_en: format!(
                "Harden Perimeter Against {deflected_cnt} Deflected External Probe Episode(s)"
            ),
            why_now_ko: String::from(
                "이번 로그에서는 HTTP 3xx/4xx로 방어되어 실제 침해로 이어지지 않았으나, 동일 파라미터/경로에 대한 반복 공격에 대비해 WAF 규칙과 입력값 검증을 보강해야 합니다.",
            ),
            why_now_en: String::from(
                "Although deflected with HTTP 3xx/4xx in this window, repeated SQLi/path probes warrant WAF and parameterized-query hardening.",
            ),
            target_scope: probe_ips.join(", "),
            target_mask_kind: String::from("IP"),
            concrete_steps_ko: vec![
                String::from("WAF/IPS에서 SQLi·경로탐색 시그니처 차단 모드 및 동일 IP 자동 속도제한(Rate-Limit) 활성화"),
                String::from("공격 시도가 집중된 웹 엔드포인트의 SQL 파라미터 바인딩(Prepared Statement) 적용 여부 코드 점검"),
                String::from("IIS W3C 로깅 필드에 `cs(Referer)`, `X-Forwarded-For`를 포함해 향후 포렌식 가시성 확보"),
            ],
            concrete_steps_en: vec![
                String::from("Enable WAF SQLi/traversal blocking and automated per-IP rate-limiting"),
                String::from("Audit targeted endpoints to confirm strict parameterized queries (Prepared Statements)"),
                String::from("Enable `cs(Referer)` and `X-Forwarded-For` fields in IIS W3C logging for full visibility"),
            ],
            verification_check_ko: String::from("WAF 차단 규칙 반영 후 동일 공격 페이로드 테스트 시 403 차단 로그 정상 기록 확인"),
            verification_check_en: String::from("Verify WAF returns HTTP 403 and logs block events for test attack payloads"),
        });
        order += 1;
    }

    // P3: Baseline Audit Hygiene
    if plan.is_empty() || (confirmed_cnt == 0 && cross_layer.is_empty()) {
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P3"),
            sla_ko: String::from("상시 관리 (주간 점검)"),
            sla_en: String::from("Routine Hygiene (Weekly)"),
            category_ko: String::from("감사 가시성 · 보안 기준 유지"),
            category_en: String::from("Audit Visibility & Security Baseline"),
            title_ko: String::from("Windows 고급 감사 정책(4688 명령줄 · PowerShell 4104 · Sysmon) 상시 유지"),
            title_en: String::from("Maintain Windows Advanced Audit Policy (4688 CLI, PS 4104, Sysmon)"),
            why_now_ko: String::from(
                "현재 분석 범위에서는 긴급 침해 징후가 확인되지 않았으나, 향후 침해사고 발생 시 빠짐없이 추적하려면 핵심 감사 로그 보존이 필수입니다.",
            ),
            why_now_en: String::from(
                "No confirmed intrusion was detected in this scope; retaining process, script, and authentication logs ensures reliable future investigations.",
            ),
            target_scope: String::from("All Windows / AD / Web Servers"),
            target_mask_kind: String::from("CONCEPT"),
            concrete_steps_ko: vec![
                String::from("GPO로 4688 프로세스 명령줄 포함, PowerShell 4104 스크립트 블록 로깅, Security.evtx 최소 512MB 이상 확보"),
                String::from("주간 단위로 `fdai-log-win` 정기 점검을 수행하고 기준선(Baseline) 변화 추적"),
            ],
            concrete_steps_en: vec![
                String::from("Enforce 4688 command-line logging, PowerShell 4104 ScriptBlock logging, and >=512MB Security.evtx retention"),
                String::from("Run periodic `fdai-log-win` baseline reviews to track posture changes"),
            ],
            verification_check_ko: String::from("`auditpol /get /category:*` 기준 필수 감사 항목 Success/Failure 활성화 확인"),
            verification_check_en: String::from("Confirm mandatory audit subcategories show Success/Failure via `auditpol /get /category:*`"),
        });
    }

    plan
}
