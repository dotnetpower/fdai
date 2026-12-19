//! Offline IoC Matcher (`--ioc-file`), Operator Allowlist (`--allowlist`), and
//! NAT Proxy / Maintenance Confounder False-Positive Suppression (`GAP-114`, `GAP-119`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::Path;

use fdai_domain_core::subscription_security_shield::security_ontology_distiller::{
    is_confounded_runner_or_maintenance, SecurityConfounderContext,
};

use crate::detectors::active_directory::make_finding;
use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};

/// Minimum distinct successful users behind an IP to treat it as a shared corporate NAT/VPN gateway.
const NAT_PROXY_MIN_SUCCESS_USERS: usize = 5;

/// Offline IoC indicator set loaded from `--ioc-file` (IPs, domains, URLs, hashes, filenames).
#[derive(Clone, Debug, Default)]
pub struct OfflineIocMatcher {
    pub ips: BTreeSet<String>,
    pub indicators_lower: Vec<String>,
    pub domains: BTreeSet<String>,
    pub urls: BTreeSet<String>,
    pub hashes: BTreeSet<String>,
    pub filenames: BTreeSet<String>,
}

impl OfflineIocMatcher {
    /// Load IoC indicators from a line-oriented or CSV file (comments `#` ignored).
    /// Fault-tolerant: returns empty matcher + warning string on unreadable path instead of panicking.
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read IoC file `{}`: {e}", path.display()))?;
        Ok(Self::parse_text(&text))
    }

    #[must_use]
    pub fn parse_text(text: &str) -> Self {
        let mut matcher = Self::default();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // Accept plain lines or CSV (`indicator,type,comment`)
            let mut columns = line.split([',', '\t', ';']);
            let token = columns.next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .to_ascii_lowercase();
            if token.len() < 4 || matches!(token.as_str(), "indicator" | "ioc" | "value" | "ip") { continue; }
            let kind = columns.next().unwrap_or("").trim().trim_matches('"').to_ascii_lowercase();
            let parsed_ip = token.parse::<IpAddr>().ok().map(|ip| ip.to_string());
            if kind == "ip" || kind == "ipv4" || kind == "ipv6" || parsed_ip.is_some() {
                if let Some(ip) = parsed_ip { matcher.ips.insert(ip); }
            } else if kind == "domain" || kind == "hostname" || kind == "dns" {
                matcher.domains.insert(token.trim_matches('.').to_string());
            } else if kind == "url" || kind == "uri" { matcher.urls.insert(token);
            } else if kind == "hash" || kind == "sha256" || kind == "md5" || kind == "sha1" || kind == "imphash" {
                if token.chars().all(|c| c.is_ascii_hexdigit()) { matcher.hashes.insert(token); }
            } else if kind == "filename" || kind == "file" {
                matcher.filenames.insert(token.rsplit(['\\', '/']).next().unwrap_or(&token).to_string());
            } else if matcher.indicators_lower.len() < 10_000 { matcher.indicators_lower.push(token); }
        }
        matcher
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ips.is_empty() && self.indicators_lower.is_empty() && self.domains.is_empty() && self.urls.is_empty() && self.hashes.is_empty() && self.filenames.is_empty()
    }

    pub fn evaluate(&self, ev: &OnPremEvent, domain: LogDomain, out: &mut Vec<ForensicFinding>) {
        if self.is_empty() {
            return;
        }
        if !ev.source_ip.is_empty() {
            let ip_low = ev.source_ip.trim().parse::<IpAddr>().ok().map(|ip| ip.to_string());
            if ip_low.as_deref().is_some_and(|ip| self.ips.contains(ip)) {
                out.push(make_finding(
                    ev,
                    "IOC-OFFLINE-MATCH-001",
                    domain,
                    Severity::Critical,
                    String::from("Offline IoC IP Match"),
                    ev.source_ip.clone(),
                    format!(
                        "Event matched operator-supplied Threat Intelligence IoC IP `{}`.",
                        ev.source_ip
                    ),
                    format!(
                        "입력된 위협 인텔리전스 IoC 목록의 악성 IP `{}` 와 일치하는 접속/행위가 탐지되었습니다.",
                        ev.source_ip
                    ),
                ));
                return;
            }
        }
        let field = |keys: &[&str]| keys.iter().filter_map(|key| ev.field_ci(key)).map(str::to_ascii_lowercase).collect::<Vec<_>>();
        let domains = field(&["QueryName", "DestinationHostname", "HostName", "DestinationHost"]);
        let mut files = field(&["TargetFilename", "ImageLoaded", "Image", "FileName", "NewProcessName", "ProcessName"]);
        if !ev.process_name.is_empty() { files.push(ev.process_name.to_ascii_lowercase()); }
        let hashes = field(&["Hashes", "SHA256", "MD5", "SHA1", "Hash", "FileHash", "Imphash"]);
        let mut urls = field(&["Url", "URI", "RequestUri", "TargetUrl"]);
        urls.extend([ev.http_uri.to_ascii_lowercase(), ev.http_query.to_ascii_lowercase()]);
        let target = ev.target_object.to_ascii_lowercase();
        let typed = self.domains.iter().find(|value| domains.iter().any(|v| v.trim_end_matches('.') == value.as_str()))
            .or_else(|| self.filenames.iter().find(|value| files.iter().chain(std::iter::once(&target)).any(|v| v.rsplit(['\\', '/']).next() == Some(value.as_str()))))
            .or_else(|| self.hashes.iter().find(|value| hashes.iter().any(|v| v.split(['=', ',', ';', ' ']).any(|part| part == value.as_str()))))
            .or_else(|| self.urls.iter().find(|value| urls.iter().any(|v| v == value.as_str() || v.split('?').next() == Some(value.as_str()))));
        if let Some(value) = typed {
            out.push(make_finding(ev, "IOC-OFFLINE-MATCH-001", domain, Severity::Critical, String::from("Offline IoC Indicator Match"), value.clone(), format!("Event matched operator-supplied typed threat intelligence indicator `{value}`."), format!("입력된 유형별 위협 인텔리전스 IoC 지표(`{value}`)와 일치합니다.")));
            return;
        }
        if !self.indicators_lower.is_empty() {
            let hay = format!("{} {} {} {} {}",
                ev.command_line, ev.http_uri, ev.target_object, ev.user_agent, ev.raw_excerpt
            )
            .to_ascii_lowercase();
            for ind in &self.indicators_lower {
                if indicator_boundary_match(&hay, ind) {
                    out.push(make_finding(
                        ev,
                        "IOC-OFFLINE-MATCH-001",
                        domain,
                        Severity::Critical,
                        String::from("Offline IoC Indicator Match"),
                        ind.clone(),
                        format!(
                            "Event matched operator-supplied Threat Intelligence IoC indicator `{ind}`."
                        ),
                        format!(
                            "입력된 위협 인텔리전스 IoC 지표(`{ind}`)와 일치하는 흔적이 로그에서 확인되었습니다."
                        ),
                    ));
                    break;
                }
            }
        }
    }
}

/// Operator-supplied allowlist (`--allowlist`) and enterprise AD baseline profile (`--profile`).
#[derive(Clone, Debug, Default)]
pub struct OperatorAllowlist {
    pub ips: BTreeSet<String>,
    pub actors: BTreeSet<String>,
    /// Enterprise AD baseline profile: known Domain Controllers (`dc:DC01`)
    pub dc_hosts: BTreeSet<String>,
    /// Known shared Exchange / VDI / NAT / proxy relay hosts or IPs (`relay:`/`exchange:`/`vdi:`/`nat:`)
    pub relay_hosts: BTreeSet<String>,
    /// Authorized IAM / SharePoint / Entra Connect DirSync accounts (`sync_account:` — allowed `1131f6aa` read)
    pub sync_accounts: BTreeSet<String>,
    /// Authorized backup service accounts (`backup_account:`) and backup process names (`backup_process:`)
    pub backup_accounts: BTreeSet<String>,
    pub backup_processes: BTreeSet<String>,
    pub confounder_ctx: SecurityConfounderContext,
}

impl OperatorAllowlist {
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read allowlist/profile `{}`: {e}", path.display()))?;
        Ok(Self::parse_text(&text))
    }

    pub fn merge(&mut self, other: Self) {
        self.ips.extend(other.ips);
        self.actors.extend(other.actors);
        self.dc_hosts.extend(other.dc_hosts);
        self.relay_hosts.extend(other.relay_hosts);
        self.sync_accounts.extend(other.sync_accounts);
        self.backup_accounts.extend(other.backup_accounts);
        self.backup_processes.extend(other.backup_processes);
        self.confounder_ctx
            .ci_runner_ip_prefixes
            .extend(other.confounder_ctx.ci_runner_ip_prefixes);
    }

    #[must_use]
    pub fn parse_text(text: &str) -> Self {
        let mut al = Self::default();
        let trimmed = text.trim();
        if trimmed.starts_with('{') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                let push_list = |key: &str, dest: &mut BTreeSet<String>| {
                    if let Some(arr) = val.get(key).and_then(|v| v.as_array()) {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                let clean = s.trim().to_ascii_lowercase();
                                if !clean.is_empty() {
                                    dest.insert(clean);
                                }
                            }
                        }
                    }
                };
                push_list("ips", &mut al.ips);
                push_list("actors", &mut al.actors);
                push_list("users", &mut al.actors);
                push_list("dc_hosts", &mut al.dc_hosts);
                push_list("exchange_hosts", &mut al.relay_hosts);
                push_list("vdi_hosts", &mut al.relay_hosts);
                push_list("relay_hosts", &mut al.relay_hosts);
                push_list("nat_ips", &mut al.relay_hosts);
                push_list("sync_accounts", &mut al.sync_accounts);
                push_list("backup_accounts", &mut al.backup_accounts);
                push_list("backup_processes", &mut al.backup_processes);
                al.confounder_ctx.ci_runner_ip_prefixes = al.ips.iter().cloned().collect();
                return al;
            }
        }

        let mut ip_prefixes = Vec::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let low = line.to_ascii_lowercase();
            if let Some(ip) = low.strip_prefix("ip:") {
                let clean = ip.trim().to_string();
                ip_prefixes.push(clean.clone());
                al.ips.insert(clean);
            } else if let Some(user) = low
                .strip_prefix("user:")
                .or_else(|| low.strip_prefix("account:"))
            {
                al.actors.insert(user.trim().to_string());
            } else if let Some(dc) = low.strip_prefix("dc:") {
                al.dc_hosts.insert(dc.trim().to_string());
            } else if let Some(relay) = low
                .strip_prefix("relay:")
                .or_else(|| low.strip_prefix("exchange:"))
                .or_else(|| low.strip_prefix("vdi:"))
                .or_else(|| low.strip_prefix("nat:"))
            {
                al.relay_hosts.insert(relay.trim().to_string());
            } else if let Some(sync) = low.strip_prefix("sync_account:") {
                al.sync_accounts.insert(sync.trim().to_string());
            } else if let Some(bk) = low.strip_prefix("backup_account:") {
                al.backup_accounts.insert(bk.trim().to_string());
            } else if let Some(bp) = low.strip_prefix("backup_process:") {
                al.backup_processes.insert(bp.trim().to_string());
            } else if is_ipv4_literal(&low) {
                ip_prefixes.push(low.clone());
                al.ips.insert(low);
            } else {
                al.actors.insert(low);
            }
        }
        al.confounder_ctx.ci_runner_ip_prefixes = ip_prefixes;
        al
    }

    /// Returns true if an account is registered as an authorized IAM/SharePoint DirSync account
    /// (suppresses `1131f6aa`-only High alert, never suppresses `1131f6ad` hash-replication Critical).
    #[must_use]
    pub fn is_authorized_sync_account(&self, actor: &str) -> bool {
        let low = actor.trim().to_ascii_lowercase();
        let short = low.rsplit('\\').next().unwrap_or(&low);
        self.sync_accounts.contains(&low) || self.sync_accounts.contains(short)
    }

    /// Returns true if a host or IP is registered as an enterprise Exchange/VDI/NAT relay.
    #[must_use]
    pub fn is_registered_relay(&self, ip_or_host: &str) -> bool {
        let low = ip_or_host.trim().to_ascii_lowercase();
        !low.is_empty() && self.relay_hosts.contains(&low)
    }

    /// Returns true if an actor/process matches an authorized enterprise backup profile.
    #[must_use]
    pub fn is_authorized_backup(&self, actor: &str, proc_name: &str) -> bool {
        let a_low = actor.trim().to_ascii_lowercase();
        let a_short = a_low.rsplit('\\').next().unwrap_or(&a_low);
        let p_low = proc_name.trim().to_ascii_lowercase();
        (!a_low.is_empty()
            && (self.backup_accounts.contains(&a_low) || self.backup_accounts.contains(a_short)))
            || (!p_low.is_empty()
                && self
                    .backup_processes
                    .iter()
                    .any(|bp| !bp.is_empty() && p_low.contains(bp)))
    }

    /// Returns true if a Medium/Low/High finding should be suppressed due to explicit allowlist or
    /// FDAI `is_confounded_runner_or_maintenance` match (Critical findings are never silently hidden).
    #[must_use]
    pub fn should_suppress(&self, f: &ForensicFinding, ua: &str) -> bool {
        if f.severity == Severity::Critical {
            return false;
        }
        let ip_low = f.source_ip.trim().to_ascii_lowercase();
        let actor_low = f.actor.trim().to_ascii_lowercase();
        let host_low = f.source_host.trim().to_ascii_lowercase();
        let spray = matches!(f.rule_id.as_str(), "AD-SPRAY-006" | "EXCH-SPRAY-HARVEST-006" | "EDGE-VPN-SPRAY-001" | "LIN-SSH-BRUTE-001");
        if spray && ((!ip_low.is_empty() && self.ips.contains(&ip_low)) || (!actor_low.is_empty() && self.actors.contains(&actor_low))) {
            return true;
        }
        if f.rule_id == "AD-DCSYNC-001" && self.is_authorized_sync_account(&f.actor) {
            return true;
        }
        if matches!(
            f.rule_id.as_str(),
            "AD-SPRAY-006" | "EXCH-SPRAY-HARVEST-006" | "EDGE-VPN-SPRAY-001"
        ) && (self.is_registered_relay(&ip_low) || self.is_registered_relay(&host_low))
        {
            return true;
        }
        if spray && !self.confounder_ctx.ci_runner_ip_prefixes.is_empty()
            && is_confounded_runner_or_maintenance(&f.source_ip, ua, &self.confounder_ctx)
        {
            return true;
        }
        false
    }
}

/// Tracks distinct successful users per IP to identify shared corporate NAT/VPN proxies and
/// downgrade noisy spray false positives (`GAP-114`).
#[derive(Default)]
pub struct NatProxyTracker {
    success_users_by_ip: BTreeMap<String, BTreeSet<String>>,
    fail_count_by_ip: BTreeMap<String, u64>,
    success_count_by_ip: BTreeMap<String, u64>,
}

impl NatProxyTracker {
    pub fn observe(&mut self, ev: &OnPremEvent) {
        if ev.source_ip.is_empty() {
            return;
        }
        let is_success = ev.event_id == Some(4624)
            || matches!(ev.http_status, Some(200..=299))
            || ev.raw_excerpt.contains("Accepted password")
            || ev.raw_excerpt.contains("Accepted publickey");
        let is_fail = ev.event_id == Some(4625)
            || ev.http_status == Some(401)
            || ev.raw_excerpt.contains("Failed password");

        if is_success && self.success_count_by_ip.len() < 8_192 {
            *self
                .success_count_by_ip
                .entry(ev.source_ip.clone())
                .or_insert(0) += 1;
            let actor = ev.effective_actor();
            if !actor.is_empty() {
                let users = self
                    .success_users_by_ip
                    .entry(ev.source_ip.clone())
                    .or_default();
                if users.len() < 64 {
                    users.insert(actor.to_ascii_lowercase());
                }
            }
        } else if is_fail && self.fail_count_by_ip.len() < 8_192 {
            *self
                .fail_count_by_ip
                .entry(ev.source_ip.clone())
                .or_insert(0) += 1;
        }
    }

    /// True if `ip` behaves like a shared corporate NAT/VPN egress gateway (many distinct
    /// legitimate users succeeding alongside normal typo failures).
    #[must_use]
    pub fn is_likely_shared_nat_proxy(&self, ip: &str) -> bool {
        let distinct_ok = self
            .success_users_by_ip
            .get(ip)
            .map_or(0, BTreeSet::len);
        if distinct_ok < NAT_PROXY_MIN_SUCCESS_USERS {
            return false;
        }
        let ok = self.success_count_by_ip.get(ip).copied().unwrap_or(0);
        let fail = self.fail_count_by_ip.get(ip).copied().unwrap_or(0);
        ok >= fail.saturating_mul(2)
    }
}

#[cfg(test)]
fn ioc_hits(m: &OfflineIocMatcher, e: &OnPremEvent) -> usize { let mut o=Vec::new(); m.evaluate(e, LogDomain::WindowsEvent, &mut o); o.len() }
#[cfg(test)]
#[test]
fn ioc_ontology_typed_and_boundary_matches() {
    let m = OfflineIocMatcher::parse_text("2001:db8::1,ip\nattacker.example,domain\nmalware.exe,filename\nabcdef1234,hash\nsuspicious");
    let mut e = OnPremEvent { source_ip: "2001:0db8:0:0:0:0:0:1".into(), ..OnPremEvent::default() };
    assert_eq!(ioc_hits(&m,&e),1);
    e.source_ip="2001:db8::10".into(); assert_eq!(ioc_hits(&m,&e),0);
    e.fields.insert("QueryName".into(),"attacker.example".into()); assert_eq!(ioc_hits(&m,&e),1);
    e.fields.insert("QueryName".into(),"attacker.example.evil".into()); assert_eq!(ioc_hits(&m,&e),0);
    e.fields.insert("TargetFilename".into(),"C:\\Temp\\malware.exe".into()); assert_eq!(ioc_hits(&m,&e),1);
    e.fields.insert("TargetFilename".into(),"C:\\Temp\\not-malware.exe".into()); assert_eq!(ioc_hits(&m,&e),0);
    e.fields.insert("NewProcessName".into(),"C:\\Temp\\malware.exe".into()); assert_eq!(ioc_hits(&m,&e),1);
    e.fields.remove("NewProcessName"); e.process_name="C:\\Temp\\malware.exe".into(); assert_eq!(ioc_hits(&m,&e),1); e.process_name.clear();
    e.fields.insert("Hashes".into(),"SHA256=abcdef1234".into()); assert_eq!(ioc_hits(&m,&e),1);
    e.fields.insert("Hashes".into(),"SHA256=abcdef12340".into()); assert_eq!(ioc_hits(&m,&e),0);
    e.command_line="suspicious".into(); assert_eq!(ioc_hits(&m,&e),1);
    e.command_line="not-suspicious".into(); assert_eq!(ioc_hits(&m,&e),0);
    assert!(!indicator_boundary_match("prefix.attacker.example", "attacker.example"));
    assert!(!indicator_boundary_match("attacker.example.evil", "attacker.example"));
    let url = OfflineIocMatcher::parse_text("https://attacker.example/path,url");
    e.fields.insert("Url".into(), "https://attacker.example/path?query=1".into()); assert_eq!(ioc_hits(&url,&e),1);
    e.fields.insert("Url".into(), "https://attacker.example/path.evil".into()); assert_eq!(ioc_hits(&url,&e),0);
}

fn indicator_boundary_match(hay: &str, indicator: &str) -> bool {
    hay.match_indices(indicator).any(|(start, _)| {
        let before = hay[..start].chars().next_back();
        let after = hay[start + indicator.len()..].chars().next();
        let boundary = |ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-');
        before.is_none_or(|ch| boundary(ch) && (ch != '.' || !indicator.contains('.'))) && after.is_none_or(|ch| boundary(ch) && (ch != '.' || !indicator.contains('.')))
    })
}

fn is_ipv4_literal(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.parse::<u8>().is_ok())
}
