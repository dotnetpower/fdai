//! Offline IoC Matcher (`--ioc-file`), Operator Allowlist (`--allowlist`), and
//! NAT Proxy / Maintenance Confounder False-Positive Suppression (`GAP-114`, `GAP-119`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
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
            let token = line
                .split([',', '\t', ';'])
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .to_ascii_lowercase();
            if token.len() < 4 || matches!(token.as_str(), "indicator" | "ioc" | "value" | "ip") {
                continue;
            }
            if is_ipv4_literal(&token) {
                matcher.ips.insert(token);
            } else if matcher.indicators_lower.len() < 10_000 {
                matcher.indicators_lower.push(token);
            }
        }
        matcher
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ips.is_empty() && self.indicators_lower.is_empty()
    }

    pub fn evaluate(&self, ev: &OnPremEvent, domain: LogDomain, out: &mut Vec<ForensicFinding>) {
        if self.is_empty() {
            return;
        }
        if !ev.source_ip.is_empty() {
            let ip_low = ev.source_ip.to_ascii_lowercase();
            if self.ips.contains(&ip_low) {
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
        if !self.indicators_lower.is_empty() {
            let hay = format!(
                "{} {} {} {} {}",
                ev.command_line, ev.http_uri, ev.target_object, ev.user_agent, ev.raw_excerpt
            )
            .to_ascii_lowercase();
            for ind in &self.indicators_lower {
                if hay.contains(ind.as_str()) {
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
        if !ip_low.is_empty() && self.ips.contains(&ip_low) {
            return true;
        }
        if !actor_low.is_empty() && self.actors.contains(&actor_low) {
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
        if !self.confounder_ctx.ci_runner_ip_prefixes.is_empty()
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

fn is_ipv4_literal(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.parse::<u8>().is_ok())
}
