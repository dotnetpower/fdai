//! Multi-Host Incident Storyline Reconstructor & Actionable IoC Extractor (v4).
//!
//! Transforms raw forensic findings & kill-chain correlations into:
//! 1. Human-readable [`IncidentStoryline`] narratives grouped by attacker pivot (IP / Account / Host),
//!    computing Patient Zero host/time, Dwell Time, Blast Radius, Attack Path (`IP -> HostA -> HostB`),
//!    and confidence level.
//! 2. Deduplicated, severity-ranked [`ExtractedIoc`] artifacts ready for immediate Firewall / AD / EDR
//!    containment (and optional `--export-ioc` CSV export).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::detectors::killchain::killchain_stage_for_rule;
use crate::model::{
    ExtractedIoc, ForensicFinding, IncidentStoryline, KillChainMatch, Severity,
    WebOperationalStats, is_private_or_loopback_ip,
};
use crate::time_util::unix_ms_to_offset_iso;

const MAX_STORYLINES: usize = 25;
const MAX_EXTRACTED_IOCS: usize = 300;

fn is_valid_pivot_token(v: &str) -> bool {
    let s = v.trim();
    if s.len() < 2 || s == "-" || s == "*" {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "unknown"
            | "n/a"
            | "none"
            | "system"
            | "nt authority\\system"
            | "local service"
            | "network service"
            | "anonymous logon"
            | "localhost"
            | "127.0.0.1"
            | "::1"
    )
}

fn select_storyline_pivot(f: &ForensicFinding) -> (String, String) {
    // Prefer external attacker IP first, then compromised actor, then internal source IP, then target host.
    if is_valid_pivot_token(&f.source_ip) && !is_private_or_loopback_ip(&f.source_ip) {
        return (
            format!("ip:{}", f.source_ip.trim()),
            format!("External IP {}", f.source_ip.trim()),
        );
    }
    if is_valid_pivot_token(&f.actor) {
        return (
            format!("actor:{}", f.actor.trim().to_ascii_lowercase()),
            format!("Account {}", f.actor.trim()),
        );
    }
    if is_valid_pivot_token(&f.source_ip) {
        return (
            format!("ip:{}", f.source_ip.trim()),
            format!("Internal IP {}", f.source_ip.trim()),
        );
    }
    let host = if is_valid_pivot_token(&f.host) {
        f.host.trim()
    } else {
        "unknown-host"
    };
    (
        format!("host:{}", host.to_ascii_lowercase()),
        format!("Host {host}"),
    )
}

/// Reconstruct multi-host, chronological [`IncidentStoryline`] records from findings & kill chains.
#[must_use]
pub fn build_incident_storylines(
    findings: &[ForensicFinding],
    kill_chains: &[KillChainMatch],
    tz_offset_min: i32,
) -> Vec<IncidentStoryline> {
    if findings.is_empty() {
        return Vec::new();
    }

    let mut groups: BTreeMap<String, (String, Vec<&ForensicFinding>)> = BTreeMap::new();
    for f in findings {
        if f.severity < Severity::Medium {
            continue;
        }
        let (key, label) = select_storyline_pivot(f);
        groups
            .entry(key)
            .or_insert_with(|| (label, Vec::new()))
            .1
            .push(f);
    }

    let kc_pivots: BTreeSet<String> = kill_chains
        .iter()
        .map(|k| k.pivot_value.trim().to_ascii_lowercase())
        .collect();

    let mut storylines: Vec<IncidentStoryline> = Vec::new();
    for (_key, (pivot_label, mut items)) in groups {
        items.sort_by_key(|f| f.timestamp_ms);

        let mut max_sev = Severity::Low;
        let mut crit_count = 0u64;
        let mut high_count = 0u64;
        let mut min_ts: Option<i64> = None;
        let mut max_ts: Option<i64> = None;
        let mut patient_zero_host = String::from("unknown");
        let mut hosts_ordered: Vec<String> = Vec::new();
        let mut hosts_seen: BTreeSet<String> = BTreeSet::new();
        let mut actors: BTreeSet<String> = BTreeSet::new();
        let mut ips: BTreeSet<String> = BTreeSet::new();
        let mut stages: Vec<String> = Vec::new();
        let mut stages_seen: BTreeSet<String> = BTreeSet::new();
        let mut top_rules: BTreeSet<String> = BTreeSet::new();

        for f in &items {
            if f.severity > max_sev {
                max_sev = f.severity;
            }
            match f.severity {
                Severity::Critical => crit_count += 1,
                Severity::High => high_count += 1,
                _ => {}
            }
            if f.timestamp_ms > 0 {
                if min_ts.is_none() || f.timestamp_ms < min_ts.unwrap_or(i64::MAX) {
                    min_ts = Some(f.timestamp_ms);
                    if is_valid_pivot_token(&f.host) {
                        patient_zero_host = f.host.trim().to_string();
                    }
                }
                max_ts = Some(max_ts.map_or(f.timestamp_ms, |m| m.max(f.timestamp_ms)));
            }
            if is_valid_pivot_token(&f.source_host) {
                let h = f.source_host.trim().to_string();
                if hosts_seen.insert(h.to_ascii_lowercase()) {
                    hosts_ordered.push(h);
                }
            }
            if is_valid_pivot_token(&f.host) {
                let h = f.host.trim().to_string();
                if patient_zero_host == "unknown" {
                    patient_zero_host = h.clone();
                }
                if hosts_seen.insert(h.to_ascii_lowercase()) {
                    hosts_ordered.push(h);
                }
            }
            if is_valid_pivot_token(&f.actor) {
                actors.insert(f.actor.trim().to_string());
            }
            if is_valid_pivot_token(&f.target_account) {
                actors.insert(f.target_account.trim().to_string());
            }
            if is_valid_pivot_token(&f.source_ip) {
                ips.insert(f.source_ip.trim().to_string());
            }
            let (stage_ord, stage_name, _stage_ko) = killchain_stage_for_rule(&f.rule_id);
            if stage_ord > 0 && stages_seen.insert(stage_name.to_string()) {
                stages.push(stage_name.to_string());
            }
            top_rules.insert(f.rule_id.clone());
        }

        // Build readable attack path chain: e.g. `198.51.100.7 -> WEB-01 -> DC01 -> DB-01`
        let mut path_nodes: Vec<String> = Vec::new();
        if let Some(ext_ip) = ips.iter().find(|ip| !is_private_or_loopback_ip(ip)) {
            path_nodes.push(ext_ip.clone());
        } else if let Some(first_ip) = ips.iter().next() {
            path_nodes.push(first_ip.clone());
        }
        for h in hosts_ordered.iter().take(6) {
            if !path_nodes.iter().any(|p| p.eq_ignore_ascii_case(h)) {
                path_nodes.push(h.clone());
            }
        }
        let attack_path_chain = if path_nodes.is_empty() {
            pivot_label.clone()
        } else {
            path_nodes.join(" -> ")
        };

        let dwell_hours = match (min_ts, max_ts) {
            (Some(a), Some(b)) if b > a => ((b - a) as f64) / 3_600_000.0,
            _ => 0.0,
        };
        let min_str = min_ts
            .map(|t| unix_ms_to_offset_iso(t, tz_offset_min))
            .unwrap_or_else(|| String::from("unknown"));
        let max_str = max_ts
            .map(|t| unix_ms_to_offset_iso(t, tz_offset_min))
            .unwrap_or_else(|| String::from("unknown"));

        let in_kc = ips
            .iter()
            .chain(actors.iter())
            .chain(hosts_ordered.iter())
            .any(|tok| kc_pivots.contains(&tok.to_ascii_lowercase()));

        let confidence = if in_kc || stages.len() >= 2 || crit_count >= 2 {
            String::from("CONFIRMED")
        } else if crit_count >= 1 || high_count >= 2 {
            String::from("LIKELY")
        } else {
            String::from("SUSPECTED")
        };

        let stage_summary = if stages.is_empty() {
            String::from("Single-Stage Intrusion / Anomaly")
        } else {
            stages.join(" -> ")
        };
        let rule_preview = top_rules
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");

        let narrative_en = format!(
            "[{confidence}] Pivot `{pivot_label}` triggered {} findings ({crit_count} Critical, {high_count} High) across {} host(s) via path `{attack_path_chain}` ({min_str} .. {max_str}, dwell {:.1}h). Observed stages: {stage_summary}. Key rules: {rule_preview}.",
            items.len(),
            hosts_ordered.len().max(1),
            dwell_hours
        );
        let narrative_ko = format!(
            "[{confidence}] 피벗 `{pivot_label}` 기준으로 {}개 서버에서 총 {}건(Critical {crit_count}, High {high_count})의 침해 징후가 경로 `{attack_path_chain}`로 연결되었습니다 ({min_str} ~ {max_str}, 체류 {:.1}시간). 관측 단계: {stage_summary}. 주요 규칙: {rule_preview}.",
            hosts_ordered.len().max(1),
            items.len(),
            dwell_hours
        );

        storylines.push(IncidentStoryline {
            incident_id: String::new(),
            confidence,
            severity: max_sev,
            pivot_label,
            patient_zero_host,
            patient_zero_time_utc: min_str,
            last_activity_utc: max_str,
            dwell_time_hours: (dwell_hours * 10.0).round() / 10.0,
            blast_radius_hosts: hosts_ordered,
            involved_actors: actors.into_iter().take(12).collect(),
            involved_ips: ips.into_iter().take(12).collect(),
            attack_path_chain,
            stages_observed: stages,
            finding_count: items.len() as u64,
            narrative_en,
            narrative_ko,
        });
    }

    storylines.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| b.stages_observed.len().cmp(&a.stages_observed.len()))
            .then_with(|| b.finding_count.cmp(&a.finding_count))
            .then_with(|| a.pivot_label.cmp(&b.pivot_label))
    });
    storylines.truncate(MAX_STORYLINES);
    for (idx, s) in storylines.iter_mut().enumerate() {
        s.incident_id = format!("INC-{:03}", idx + 1);
    }
    storylines
}

struct IocAccum {
    ioc_type: String,
    value: String,
    severity: Severity,
    min_ts: Option<i64>,
    max_ts: Option<i64>,
    hits: u64,
    rules: BTreeSet<String>,
    hosts: BTreeSet<String>,
}

fn upsert_ioc(
    map: &mut BTreeMap<(String, String), IocAccum>,
    ioc_type: &str,
    value: &str,
    sev: Severity,
    ts_ms: i64,
    rule_id: &str,
    host: &str,
) {
    let clean = value.trim();
    if !is_valid_pivot_token(clean) || clean.len() > 240 {
        return;
    }
    let key = (ioc_type.to_string(), clean.to_ascii_lowercase());
    let entry = map.entry(key).or_insert_with(|| IocAccum {
        ioc_type: ioc_type.to_string(),
        value: clean.to_string(),
        severity: sev,
        min_ts: None,
        max_ts: None,
        hits: 0,
        rules: BTreeSet::new(),
        hosts: BTreeSet::new(),
    });
    if sev > entry.severity {
        entry.severity = sev;
    }
    entry.hits = entry.hits.saturating_add(1);
    if ts_ms > 0 {
        entry.min_ts = Some(entry.min_ts.map_or(ts_ms, |m| m.min(ts_ms)));
        entry.max_ts = Some(entry.max_ts.map_or(ts_ms, |m| m.max(ts_ms)));
    }
    entry.rules.insert(rule_id.to_string());
    if is_valid_pivot_token(host) {
        entry.hosts.insert(host.trim().to_string());
    }
}

/// Extract deduplicated, severity-ranked IoCs for immediate firewall / AD / EDR containment.
#[must_use]
pub fn extract_actionable_iocs(
    findings: &[ForensicFinding],
    web_stats: &WebOperationalStats,
    tz_offset_min: i32,
) -> Vec<ExtractedIoc> {
    let mut map: BTreeMap<(String, String), IocAccum> = BTreeMap::new();

    for f in findings {
        if f.severity < Severity::Medium {
            continue;
        }
        if is_valid_pivot_token(&f.source_ip) {
            upsert_ioc(
                &mut map,
                "IP",
                &f.source_ip,
                f.severity,
                f.timestamp_ms,
                &f.rule_id,
                &f.host,
            );
        }
        let actor_short = f
            .actor
            .rsplit('\\')
            .next()
            .unwrap_or(&f.actor)
            .trim()
            .to_ascii_lowercase();
        if is_valid_pivot_token(&f.actor)
            && !crate::stats::ad_stats::is_windows_builtin_identity(&actor_short)
        {
            upsert_ioc(
                &mut map,
                "ACCOUNT",
                &f.actor,
                f.severity,
                f.timestamp_ms,
                &f.rule_id,
                &f.host,
            );
        }
        let target_acct_short = f
            .target_account
            .rsplit('\\')
            .next()
            .unwrap_or(&f.target_account)
            .trim()
            .to_ascii_lowercase();
        if is_valid_pivot_token(&f.target_account)
            && f.severity >= Severity::High
            && !crate::stats::ad_stats::is_windows_builtin_identity(&target_acct_short)
        {
            upsert_ioc(
                &mut map,
                "ACCOUNT",
                &f.target_account,
                f.severity,
                f.timestamp_ms,
                &f.rule_id,
                &f.host,
            );
        }
        if is_valid_pivot_token(&f.host) && f.severity >= Severity::High {
            upsert_ioc(
                &mut map,
                "HOST",
                &f.host,
                f.severity,
                f.timestamp_ms,
                &f.rule_id,
                &f.host,
            );
        }
        let target_trimmed = f.target.trim();
        if target_trimmed.starts_with('/') && target_trimmed.len() >= 3 {
            let short_uri = target_trimmed
                .split('?')
                .next()
                .unwrap_or(target_trimmed);
            if !matches!(short_uri, "/" | "/index.html" | "/favicon.ico") {
                upsert_ioc(
                    &mut map,
                    "URI_OR_WEBSHELL",
                    short_uri,
                    f.severity,
                    f.timestamp_ms,
                    &f.rule_id,
                    &f.host,
                );
            }
        } else if f.rule_id.contains("DNS") && target_trimmed.contains('.') {
            upsert_ioc(
                &mut map,
                "DOMAIN",
                target_trimmed,
                f.severity,
                f.timestamp_ms,
                &f.rule_id,
                &f.host,
            );
        } else if (f.rule_id.contains("PROC")
            || f.rule_id.contains("POWERSHELL")
            || f.rule_id.contains("SYSMON")
            || f.rule_id.contains("LOLBIN")
            || f.rule_id.contains("CRED"))
            && target_trimmed.len() >= 4
            && !target_trimmed.contains('\n')
        {
            upsert_ioc(
                &mut map,
                "PROCESS_OR_CMD",
                &target_trimmed.chars().take(120).collect::<String>(),
                f.severity,
                f.timestamp_ms,
                &f.rule_id,
                &f.host,
            );
        }
    }

    // Also include high-risk external attacker IPs that generated heavy 401/403/500 spikes in IIS
    for ip_row in &web_stats.top_client_ips {
        if !is_private_or_loopback_ip(&ip_row.client_ip)
            && (ip_row.err_4xx >= 100 || ip_row.err_5xx >= 30)
        {
            upsert_ioc(
                &mut map,
                "IP",
                &ip_row.client_ip,
                Severity::Medium,
                0,
                "WEB-ABUSE-SPIKE",
                "web-server",
            );
        }
    }

    let mut out: Vec<ExtractedIoc> = map
        .into_values()
        .map(|acc| {
            let (act_en, act_ko) = match acc.ioc_type.as_str() {
                "IP" if !is_private_or_loopback_ip(&acc.value) => (
                    "Block IP immediately at perimeter Firewall / WAF and hunt historical sessions",
                    "경계 방화벽·WAF에서 즉시 차단하고 과거 접속 이력 전체 추적",
                ),
                "IP" => (
                    "Isolate internal host at switch/EDR and audit lateral movement sessions",
                    "내부 침해 의심 단말/서버 네트워크 격리(EDR) 및 측면 이동 이력 점검",
                ),
                "ACCOUNT" => (
                    "Disable/reset account credentials, revoke Kerberos TGT/sessions, inspect group memberships",
                    "계정 잠금·비밀번호 강제 초기화, Kerberos/세션 무효화 및 권한 그룹 변조 점검",
                ),
                "HOST" => (
                    "Contain host, collect volatile memory/Sysmon/Security logs, and verify persistence",
                    "호스트 네트워크 격리 검토, 메모리·Security/Sysmon 추가 수집 및 영속화 점검",
                ),
                "URI_OR_WEBSHELL" => (
                    "Inspect webroot file on disk, quarantine suspected webshell, and block URI at WAF",
                    "웹루트 실물 파일 무결성 확인, 의심 웹쉘 격리 및 WAF 차단 규칙 등록",
                ),
                "DOMAIN" => (
                    "Sinkhole/block domain at DNS & Proxy and trace all internal querying hosts",
                    "내부 DNS·프록시에서 도메인 차단/싱크홀 처리 및 질의한 내부 호스트 전수 조사",
                ),
                _ => (
                    "Hunt process/command across all endpoints via EDR and verify binary hash",
                    "EDR로 전체 서버/단말에서 동일 프로세스·명령 패턴 추적 및 바이너리 해시 검증",
                ),
            };
            ExtractedIoc {
                ioc_type: acc.ioc_type,
                value: acc.value,
                severity: acc.severity,
                first_seen_utc: acc
                    .min_ts
                    .map(|t| unix_ms_to_offset_iso(t, tz_offset_min))
                    .unwrap_or_else(|| String::from("unknown")),
                last_seen_utc: acc
                    .max_ts
                    .map(|t| unix_ms_to_offset_iso(t, tz_offset_min))
                    .unwrap_or_else(|| String::from("unknown")),
                hit_count: acc.hits,
                related_rules: acc.rules.into_iter().take(6).collect(),
                related_hosts: acc.hosts.into_iter().take(6).collect(),
                recommended_action_en: act_en.to_string(),
                recommended_action_ko: act_ko.to_string(),
            }
        })
        .collect();

    let type_rank = |t: &str| -> u8 {
        match t {
            "IP" => 0,
            "ACCOUNT" => 1,
            "URI_OR_WEBSHELL" => 2,
            "HOST" => 3,
            "DOMAIN" => 4,
            _ => 5,
        }
    };
    out.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| type_rank(&a.ioc_type).cmp(&type_rank(&b.ioc_type)))
            .then_with(|| b.hit_count.cmp(&a.hit_count))
            .then_with(|| a.value.cmp(&b.value))
    });
    out.truncate(MAX_EXTRACTED_IOCS);
    out
}
