//! Ontology graph construction, semantic classification helpers, and kill-chain stage metrics.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::detectors::killchain::killchain_stage_for_rule;
use crate::model::{ForensicFinding, LogDomain, Severity, is_private_or_loopback_ip};

use super::{
    KillChainStageMetric, OntologyEdge, OntologyEpisode, OntologyInput, OntologyNode,
    OntologyNodeKind,
};

const MAX_GRAPH_NODES: usize = 36;
const MAX_GRAPH_EDGES: usize = 64;

pub(crate) fn clean_token(s: &str) -> Option<&str> {
    let t = s.trim();
    if t.is_empty() || t == "-" || t == "*" {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "unknown" | "n/a" | "none" | "null" | "anonymous logon" | "localhost" | "127.0.0.1" | "::1"
    ) {
        return None;
    }
    Some(t)
}

/// Returns true if an account is a built-in OS/AD/Exchange service or computer account
/// that should NOT act as a cross-pivot compromise merge key and may qualify for
/// baseline operational refutation when isolated from high-risk attack signals.
pub(crate) fn is_builtin_or_machine_account(actor: &str) -> bool {
    let lower = actor.trim().to_ascii_lowercase();
    let short = lower.rsplit('\\').next().unwrap_or(&lower);
    if short.ends_with('$') {
        return true;
    }
    matches!(
        short,
        "system"
            | "local service"
            | "network service"
            | "s-1-5-18"
            | "s-1-5-19"
            | "s-1-5-20"
            | "s-1-5-7"
            | "iusr"
            | "iusrs"
            | "w3wp"
            | "defaultapppool"
            | "trustedinstaller"
    ) || short.starts_with("dwm-")
        || short.starts_with("umfd-")
        || short.starts_with("healthmailbox")
        || short.starts_with("msol_")
        || short.starts_with("sm_")
}

/// Returns true when a rule ID reflects operational service health / availability
/// (HTTPERR queue drops, generic 5xx spikes, connection timeouts) rather than
/// an attacker exploit payload.
pub(crate) fn is_operational_availability_rule(rule_id: &str) -> bool {
    let u = rule_id.to_ascii_uppercase();
    u.starts_with("HTTPERR-")
        || u.starts_with("IIS-5XX-")
        || u.starts_with("IIS-AVAIL-")
        || u.starts_with("IIS-QUEUE-")
        || u.starts_with("IIS-LATENCY-")
        || u.starts_with("IIS-CONN-")
        || u.contains("QUEUE_FULL")
        || u.contains("APP_OFFLINE")
}

/// Normalize a host/computer name so short NetBIOS names (`EXCH-MAIL01`) and FQDNs
/// (`EXCH-MAIL01.corp.local`) merge into one canonical server key while IPv4/IPv6 addresses
/// remain intact.
pub(crate) fn canonical_host_key(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('.');
    let lower = trimmed.to_ascii_lowercase();
    if lower.is_empty() {
        return lower;
    }
    if lower.parse::<std::net::IpAddr>().is_ok() {
        return lower;
    }
    lower.split('.').next().unwrap_or(&lower).to_string()
}

/// Exchange rules describing exploitation, webshell, or cmdlet abuse rather than a mere probe.
pub(crate) fn is_exchange_exploit_rule(rule_id: &str) -> bool {
    let u = rule_id.to_ascii_uppercase();
    u.starts_with("EXCH-PROXY") || u.starts_with("EXCH-WEBSHELL") || u.starts_with("EXCH-CMDLET")
}

fn short_identity(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    lower.rsplit('\\').next().unwrap_or(&lower).to_string()
}

/// `true` when a finding's actor, source IP, or host is the given inference pivot.
pub(crate) fn finding_ties_to_pivot(f: &ForensicFinding, pivot: &str) -> bool {
    let p = short_identity(pivot);
    if p.is_empty() {
        return false;
    }
    let same = |raw: &str| clean_token(raw).is_some_and(|v| short_identity(v) == p);
    same(&f.actor)
        || same(&f.source_ip)
        || clean_token(&f.host)
            .is_some_and(|h| canonical_host_key(h) == canonical_host_key(pivot))
}

/// Split a host name into lowercase alphanumeric tokens (`EXCH-MAIL01.corp` -> exch, mail01, corp).
fn host_tokens(canon: &str) -> Vec<&str> {
    canon
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect()
}

fn token_is_exchange_name(t: &str) -> bool {
    let alpha_len = t.find(|c: char| c.is_ascii_digit()).unwrap_or(t.len());
    let (stem, digits) = t.split_at(alpha_len);
    matches!(stem, "exch" | "exchange" | "owa" | "mbx" | "mail" | "ex")
        && digits.chars().all(|c| c.is_ascii_digit())
}

fn token_is_dc_name(t: &str) -> bool {
    let alpha_len = t.find(|c: char| c.is_ascii_digit()).unwrap_or(t.len());
    let (stem, digits) = t.split_at(alpha_len);
    matches!(stem, "dc" | "pdc" | "bdc" | "adds" | "domaincontroller")
        && digits.chars().all(|c| c.is_ascii_digit())
}

pub(crate) fn is_dc_specific_rule(rule_id: &str) -> bool {
    let u = rule_id.to_ascii_uppercase();
    u.starts_with("AD-DCSYNC")
        || u.starts_with("AD-KERBEROAST")
        || u.starts_with("AD-ASREPROAST")
        || u.starts_with("AD-GOLDEN")
        || u.starts_with("AD-ZEROLOGON")
        || u.starts_with("AD-NOPAC")
        || u.starts_with("AD-DCSHADOW")
        || u.starts_with("AD-ADCS")
        || u.starts_with("AD-ADFS")
        || u.starts_with("AD-DSRM")
        || u.starts_with("AD-TRUST")
        || u.starts_with("AD-ACL-GPO")
        || u.starts_with("AD-DC-ACCESS")
        || u.starts_with("AD-PRIV-GROUP")
}

pub(crate) fn infer_asset_kind(
    host: &str,
    dc_hosts: &BTreeSet<String>,
    domains: &BTreeSet<LogDomain>,
    has_dc_rule: bool,
) -> OntologyNodeKind {
    let lower = host.to_ascii_lowercase();
    let canon = canonical_host_key(host);
    let explicit_dc = dc_hosts
        .iter()
        .any(|d| d.eq_ignore_ascii_case(&lower) || canonical_host_key(d) == canon);
    let looks_like_exch = domains.contains(&LogDomain::ExchangeServer)
        || host_tokens(&canon).into_iter().any(token_is_exchange_name);
    let looks_like_dc_name = host_tokens(&canon).into_iter().any(token_is_dc_name);

    if explicit_dc || looks_like_dc_name {
        return OntologyNodeKind::DomainController;
    }
    if looks_like_exch {
        return OntologyNodeKind::ExchangeServer;
    }
    if has_dc_rule {
        return OntologyNodeKind::DomainController;
    }
    OntologyNodeKind::ServerAsset
}

pub(crate) fn is_deflected_http_finding(f: &ForensicFinding) -> bool {
    let is_web_domain = matches!(
        f.domain,
        LogDomain::IisW3c | LogDomain::HttpErr | LogDomain::ExchangeServer
    );
    if !is_web_domain {
        return false;
    }
    // Exchange exploit chains routinely answer with redirects, 401s, or 500s while still reaching
    // the backend, so a status code alone never proves these were blocked.
    if is_exchange_exploit_rule(&f.rule_id) {
        return false;
    }
    let outcome_l = f.outcome.to_ascii_lowercase();
    let status_l = f.event_or_status.to_ascii_lowercase();
    if outcome_l.contains("redirected")
        || outcome_l.contains("blocked")
        || outcome_l.contains("denied")
        || outcome_l.contains("not found")
    {
        return true;
    }
    if let Some(code) = status_l
        .strip_prefix("http ")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse::<u16>().ok())
    {
        return (300..500).contains(&code);
    }
    false
}

/// Returns true ONLY when the finding provides positive evidence of execution,
/// server-side exploit response (excluding operational 5xx health errors), or
/// high-confidence host/AD/Exchange compromise.
pub(crate) fn is_confirmed_execution_or_effect(f: &ForensicFinding) -> bool {
    let lsass_handle_only = f.rule_id == "AD-CRED-DUMP-010"
        && f.sample_evidence.as_ref().is_some_and(|sample| sample.event_id == Some(10));
    if is_deflected_http_finding(f) || is_operational_availability_rule(&f.rule_id)
        || matches!(
            f.rule_id.as_str(),
            "WIN-LOG-CLEAR-001" | "INFRA-SMB-RANSOM-SPIKE-004" | "DB-MSSQL-XPCMDSHELL-002"
        )
        || lsass_handle_only
    {
        return false;
    }
    let outcome_l = f.outcome.to_ascii_lowercase();
    if outcome_l.contains("success (http 2") {
        return f.severity >= Severity::Medium;
    }
    if outcome_l.contains("server error (http 5") {
        // HTTP 5xx only indicates exploit impact when paired with a high-confidence exploit/injection rule,
        // never for operational availability/timeout noise.
        return f.severity >= Severity::High;
    }
    matches!(
        f.domain,
        LogDomain::WindowsEvent
            | LogDomain::ActiveDirectory
            | LogDomain::ExchangeServer
            | LogDomain::LinuxSystem
            | LogDomain::DatabaseAudit
            | LogDomain::VirtualizationBackup
    ) && f.severity >= Severity::High
}

pub(crate) fn is_high_risk_attack_mitre(mitre_id: &str) -> bool {
    let m = mitre_id.to_ascii_uppercase();
    m.starts_with("T1003")
        || m.starts_with("T1558")
        || m.starts_with("T1649")
        || m.starts_with("T1070")
        || m.starts_with("T1562")
        || m.starts_with("T1484")
        || m.starts_with("T1486")
        || m.starts_with("T1485")
        || m.starts_with("T1490")
        || m.starts_with("T1505")
        || m.starts_with("T1550")
}

pub(crate) fn stage_bucket_key(rule_id: &str, mitre_id: &str) -> &'static str {
    let u = rule_id.to_ascii_uppercase();
    let m = mitre_id.to_ascii_uppercase();

    // 1) Explicit Impact / Ransomware / Exfiltration / C2 checks first so they are never
    //    swallowed by combined stage labels (e.g., "Defense Evasion & Ransomware Impact").
    if u.contains("RANSOM")
        || u.contains("WIPER")
        || u.contains("EXFIL")
        || u.contains("TUNNEL")
        || u.contains("BITLOCKER")
        || m.starts_with("T1486")
        || m.starts_with("T1490")
        || m.starts_with("T1485")
        || m.starts_with("T1489")
        || m.starts_with("T1041")
        || m.starts_with("T1048")
        || m.starts_with("T1071")
        || m.starts_with("T1567")
    {
        return "exfil_impact";
    }

    // 2) Defense Evasion / Anti-Forensics
    if u.contains("LOG-CLEAR")
        || u.contains("DEFENDER")
        || u.contains("AMSI")
        || u.contains("ETW")
        || u.contains("FW-TAMPER")
        || u.contains("EDR-")
        || u.contains("BYOVD")
        || u.contains("ANTIFORENSIC")
        || u.contains("TIMESTOMP")
        || u.contains("PSV2-DOWNGRADE")
        || m.starts_with("T1070")
        || m.starts_with("T1562")
        || m.starts_with("T1014")
    {
        return "evasion";
    }

    // 3) Ordered kill-chain stage lookup (check credential/priv & lateral before initial/recon
    //    because "Credential Access" contains "access" and "Discovery & Lateral" contains "discovery").
    let (ord, st, _) = killchain_stage_for_rule(rule_id);
    if !st.is_empty() && st != "Other" {
        match ord {
            1 => return "initial_access",
            2 => return "execution",
            3 => return "persistence",
            4 | 5 => return "priv_cred",
            6 => {
                if u.contains("RECON") || u.contains("PORTSCAN") || u.contains("LDAP-ENUM") {
                    return "recon";
                }
                return "lateral";
            }
            7 => return "exfil_impact",
            8 => return "evasion",
            _ => {}
        }
    }

    // 4) MITRE ATT&CK fallback
    if m.starts_with("T1003")
        || m.starts_with("T1558")
        || m.starts_with("T1484")
        || m.starts_with("T1649")
        || m.starts_with("T1548")
        || m.starts_with("T1134")
        || m.starts_with("T1555")
        || m.starts_with("T1552")
    {
        "priv_cred"
    } else if m.starts_with("T1021") || m.starts_with("T1550") || m.starts_with("T1047") {
        "lateral"
    } else if m.starts_with("T1053") || m.starts_with("T1543") || m.starts_with("T1547") || m.starts_with("T1546") {
        "persistence"
    } else if m.starts_with("T1059") || m.starts_with("T1505") || m.starts_with("T1218") {
        "execution"
    } else if m.starts_with("T159") || m.starts_with("T1046") || m.starts_with("T1087") || m.starts_with("T1018") {
        "recon"
    } else if m.starts_with("T1190") || m.starts_with("T1110") || m.starts_with("T1078") {
        "initial_access"
    } else {
        "execution"
    }
}

/// Construct a bounded, clean Ontology Graph (Nodes + Causal Edges) for SVG visualization.
pub(crate) fn build_ontology_graph(
    input: &OntologyInput<'_>,
    dc_hosts: &BTreeSet<String>,
    episodes: &[OntologyEpisode],
) -> (Vec<OntologyNode>, Vec<OntologyEdge>) {
    let mut nodes_map: BTreeMap<String, OntologyNode> = BTreeMap::new();
    let mut edges_map: BTreeMap<(String, String, String), OntologyEdge> = BTreeMap::new();

    let mut host_domains: BTreeMap<String, BTreeSet<LogDomain>> = BTreeMap::new();
    let mut host_has_dc_rule: BTreeMap<String, bool> = BTreeMap::new();
    let mut host_display: BTreeMap<String, String> = BTreeMap::new();
    for f in input.findings {
        if let Some(h) = clean_token(&f.host) {
            let canon = canonical_host_key(h);
            host_domains
                .entry(canon.clone())
                .or_default()
                .insert(f.domain);
            if is_dc_specific_rule(&f.rule_id) {
                host_has_dc_rule.insert(canon.clone(), true);
            }
            // Prefer the most complete hostname (e.g. FQDN over NetBIOS shortname) as display label.
            host_display
                .entry(canon)
                .and_modify(|cur| {
                    if h.len() > cur.len() {
                        *cur = h.to_string();
                    }
                })
                .or_insert_with(|| h.to_string());
        }
    }

    let upsert_node = |map: &mut BTreeMap<String, OntologyNode>,
                       id: String,
                       kind: OntologyNodeKind,
                       label: String,
                       raw_token: String,
                       mask_kind: &str,
                       risk: u32,
                       role_ko: &str,
                       role_en: &str| {
        let e = map.entry(id.clone()).or_insert_with(|| OntologyNode {
            id,
            kind,
            label,
            raw_token,
            mask_kind: mask_kind.to_string(),
            risk_score: risk,
            hit_count: 0,
            role_note_ko: role_ko.to_string(),
            role_note_en: role_en.to_string(),
        });
        e.hit_count = e.hit_count.saturating_add(1);
        e.risk_score = e.risk_score.max(risk);
    };

    let upsert_edge = |map: &mut BTreeMap<(String, String, String), OntologyEdge>,
                       from_id: String,
                       to_id: String,
                       relation: &str,
                       label_ko: &str,
                       label_en: &str,
                       sev: Severity,
                       verified: bool| {
        let key = (from_id.clone(), to_id.clone(), relation.to_string());
        let e = map.entry(key).or_insert_with(|| OntologyEdge {
            from_id,
            to_id,
            relation: relation.to_string(),
            label_ko: label_ko.to_string(),
            label_en: label_en.to_string(),
            hit_count: 0,
            severity: sev,
            effect_verified: verified,
        });
        e.hit_count = e.hit_count.saturating_add(1);
        if sev > e.severity {
            e.severity = sev;
        }
        e.effect_verified |= verified;
    };

    for f in input.findings.iter().take(400) {
        let deflected = is_deflected_http_finding(f);
        let operational = is_operational_availability_rule(&f.rule_id);
        let verified = is_confirmed_execution_or_effect(f);
        let risk = match (f.severity, deflected, operational) {
            (_, _, true) => 15,
            (_, true, false) => 28,
            (Severity::Critical, false, false) => 95,
            (Severity::High, false, false) => 78,
            (Severity::Medium, false, false) => 52,
            (Severity::Low, false, false) => 20,
        };

        let src_node_id = if let Some(ip) = clean_token(&f.source_ip) {
            let is_priv = is_private_or_loopback_ip(ip);
            let id = format!("ip:{ip}");
            upsert_node(
                &mut nodes_map,
                id.clone(),
                if is_priv {
                    OntologyNodeKind::InternalClient
                } else {
                    OntologyNodeKind::ExternalActor
                },
                ip.to_string(),
                ip.to_string(),
                "IP",
                risk,
                if is_priv {
                    "내부 출발지 IP"
                } else {
                    "외부 공인 IP"
                },
                if is_priv {
                    "Internal Source IP"
                } else {
                    "External Actor IP"
                },
            );
            Some(id)
        } else {
            None
        };

        let mid_node_id = if let Some(actor) = clean_token(&f.actor) {
            let id = format!("user:{}", actor.to_ascii_lowercase());
            upsert_node(
                &mut nodes_map,
                id.clone(),
                OntologyNodeKind::Identity,
                actor.to_string(),
                actor.to_string(),
                "USER",
                risk,
                "관측된 계정",
                "Observed Identity",
            );
            Some(id)
        } else if matches!(f.domain, LogDomain::IisW3c | LogDomain::HttpErr) {
            let uri_short = f.target.split('?').next().unwrap_or("/").trim();
            let uri_clean = if uri_short.is_empty() || uri_short == "-" {
                "/web"
            } else {
                uri_short
            };
            let id = format!("web:{}", uri_clean.to_ascii_lowercase());
            upsert_node(
                &mut nodes_map,
                id.clone(),
                OntologyNodeKind::WebSurface,
                uri_clean.to_string(),
                uri_clean.to_string(),
                "URI",
                risk,
                if deflected {
                    "차단/리다이렉트된 웹 경로"
                } else {
                    "웹 접근 경로"
                },
                if deflected {
                    "Deflected Web Endpoint"
                } else {
                    "Web Endpoint"
                },
            );
            Some(id)
        } else {
            None
        };

        let raw_host = clean_token(&f.host).unwrap_or("target-server");
        let host_canon = canonical_host_key(raw_host);
        let host_label = host_display
            .get(&host_canon)
            .map(String::as_str)
            .unwrap_or(raw_host);
        let host_id = format!("host:{host_canon}");
        let doms = host_domains
            .get(&host_canon)
            .cloned()
            .unwrap_or_default();
        let has_dc_rule = host_has_dc_rule.get(&host_canon).copied().unwrap_or(false);
        let host_kind = infer_asset_kind(host_label, dc_hosts, &doms, has_dc_rule);
        let (role_ko, role_en) = match host_kind {
            OntologyNodeKind::DomainController => ("AD 도메인 컨트롤러", "AD Domain Controller"),
            OntologyNodeKind::ExchangeServer => ("Exchange 메일 서버", "Exchange Server"),
            _ => ("대상 운영 서버", "Target Server"),
        };
        upsert_node(
            &mut nodes_map,
            host_id.clone(),
            host_kind,
            host_label.to_string(),
            host_label.to_string(),
            "HOST",
            risk,
            role_ko,
            role_en,
        );

        let (rel, lbl_ko, lbl_en) = if deflected {
            ("PROBED_BLOCKED", "스캔 차단(3xx/4xx)", "Blocked Probe")
        } else if operational {
            ("OPERATIONAL", "운영 오류/가용성", "Operational Fault")
        } else if f.mitre_id.starts_with("T1070") || f.mitre_id.starts_with("T1562") {
            ("IMPAIRED_LOG", "로그 삭제/방어무력화", "Defense Evasion")
        } else if f.mitre_id.starts_with("T1021") || f.mitre_id.starts_with("T1550") {
            ("LATERAL", "횡적 이동", "Lateral Move")
        } else if f.mitre_id.starts_with("T1003")
            || f.mitre_id.starts_with("T1558")
            || f.mitre_id.starts_with("T1484")
            || f.mitre_id.starts_with("T1649")
        {
            ("ESCALATED", "자격증명/권한상승", "Priv/Cred Abuse")
        } else if f.mitre_id.starts_with("T1486")
            || f.mitre_id.starts_with("T1490")
            || f.mitre_id.starts_with("T1485")
        {
            ("IMPACT", "랜섬웨어/백업파괴", "Impact / Wipe")
        } else if verified {
            ("EXPLOITED", "실행/침투 확인", "Verified Exec")
        } else {
            ("AUTHENTICATED", "의심 접근", "Suspicious Access")
        };

        match (src_node_id, mid_node_id) {
            (Some(src), Some(mid)) => {
                upsert_edge(
                    &mut edges_map,
                    src,
                    mid.clone(),
                    rel,
                    lbl_ko,
                    lbl_en,
                    f.severity,
                    verified,
                );
                upsert_edge(
                    &mut edges_map,
                    mid,
                    host_id.clone(),
                    rel,
                    lbl_ko,
                    lbl_en,
                    f.severity,
                    verified,
                );
            }
            (Some(src), None) => {
                upsert_edge(
                    &mut edges_map,
                    src,
                    host_id.clone(),
                    rel,
                    lbl_ko,
                    lbl_en,
                    f.severity,
                    verified,
                );
            }
            (None, Some(mid)) => {
                upsert_edge(
                    &mut edges_map,
                    mid,
                    host_id.clone(),
                    rel,
                    lbl_ko,
                    lbl_en,
                    f.severity,
                    verified,
                );
            }
            (None, None) => {}
        }

        if f.mitre_id.starts_with("T1070") || f.mitre_id.starts_with("T1562") {
            let imp_id = String::from("impact:audit-tampering");
            upsert_node(
                &mut nodes_map,
                imp_id.clone(),
                OntologyNodeKind::ImpactOrEvasion,
                String::from("감사/방어 무력화"),
                String::from("AuditLog-Tampering"),
                "CONCEPT",
                98,
                "안티포렌식·방어회피",
                "Anti-Forensics / Evasion",
            );
            upsert_edge(
                &mut edges_map,
                host_id.clone(),
                imp_id,
                "IMPAIRED_LOG",
                "로그/방어 무력화",
                "Defense Impaired",
                Severity::Critical,
                true,
            );
        }
        if f.mitre_id.starts_with("T1486")
            || f.mitre_id.starts_with("T1490")
            || f.mitre_id.starts_with("T1485")
        {
            let imp_id = String::from("impact:ransomware-wiper");
            upsert_node(
                &mut nodes_map,
                imp_id.clone(),
                OntologyNodeKind::ImpactOrEvasion,
                String::from("랜섬웨어·백업 파괴"),
                String::from("Ransomware-Impact"),
                "CONCEPT",
                100,
                "가용성/데이터 파괴",
                "Ransomware / Wiper Impact",
            );
            upsert_edge(
                &mut edges_map,
                host_id,
                imp_id,
                "IMPACT",
                "파괴/암호화 시도",
                "Destructive Impact",
                Severity::Critical,
                true,
            );
        }
    }

    if nodes_map.is_empty() && !input.file_coverage.is_empty() {
        upsert_node(
            &mut nodes_map,
            String::from("host:analyzed-scope"),
            OntologyNodeKind::ServerAsset,
            format!("분석 대상 ({}개 파일)", input.file_coverage.len()),
            String::from("analyzed-scope"),
            "CONCEPT",
            0,
            "정상 운영 범위",
            "Clean Analyzed Scope",
        );
    }

    let mut nodes: Vec<OntologyNode> = nodes_map.into_values().collect();
    nodes.sort_by(|a, b| {
        b.risk_score
            .cmp(&a.risk_score)
            .then_with(|| b.hit_count.cmp(&a.hit_count))
            .then_with(|| a.id.cmp(&b.id))
    });
    nodes.truncate(MAX_GRAPH_NODES);
    let kept_ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();

    let mut edges: Vec<OntologyEdge> = edges_map
        .into_values()
        .filter(|e| kept_ids.contains(&e.from_id) && kept_ids.contains(&e.to_id))
        .collect();
    edges.sort_by(|a, b| {
        b.effect_verified
            .cmp(&a.effect_verified)
            .then_with(|| b.severity.cmp(&a.severity))
            .then_with(|| b.hit_count.cmp(&a.hit_count))
    });
    edges.truncate(MAX_GRAPH_EDGES);
    let _ = episodes;
    (nodes, edges)
}

pub(crate) fn build_stage_metrics(findings: &[ForensicFinding]) -> Vec<KillChainStageMetric> {
    let stages: [(&str, &str, &str); 8] = [
        ("recon", "정찰 · 스캔", "Reconnaissance"),
        ("initial_access", "초기 침투", "Initial Access"),
        ("execution", "실행 · 웹쉘", "Execution"),
        ("persistence", "지속성 확보", "Persistence"),
        ("priv_cred", "권한 · 자격증명", "Priv & Creds"),
        ("lateral", "횡적 이동", "Lateral Movement"),
        ("evasion", "방어 회피 · 삭제", "Defense Evasion"),
        ("exfil_impact", "C2 · 유출 · 영향", "C2 / Exfil / Impact"),
    ];
    let mut metrics: Vec<KillChainStageMetric> = stages
        .iter()
        .map(|(k, ko, en)| KillChainStageMetric {
            stage_key: (*k).to_string(),
            label_ko: (*ko).to_string(),
            label_en: (*en).to_string(),
            hit_count: 0,
            confirmed_count: 0,
            max_severity: None,
        })
        .collect();

    for f in findings {
        if is_operational_availability_rule(&f.rule_id) {
            continue;
        }
        let key = stage_bucket_key(&f.rule_id, &f.mitre_id);
        if let Some(m) = metrics.iter_mut().find(|x| x.stage_key == key) {
            m.hit_count = m.hit_count.saturating_add(1);
            if !is_deflected_http_finding(f) {
                m.confirmed_count = m.confirmed_count.saturating_add(1);
            }
            m.max_severity = Some(m.max_severity.map_or(f.severity, |cur| cur.max(f.severity)));
        }
    }
    metrics
}
