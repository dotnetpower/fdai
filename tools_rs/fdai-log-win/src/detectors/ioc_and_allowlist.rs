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

/// Operator-supplied allowlist (`--allowlist`) for trusted scanners, backup servers, and NAT IPs.
#[derive(Clone, Debug, Default)]
pub struct OperatorAllowlist {
    pub ips: BTreeSet<String>,
    pub actors: BTreeSet<String>,
    pub confounder_ctx: SecurityConfounderContext,
}

impl OperatorAllowlist {
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read allowlist `{}`: {e}", path.display()))?;
        Ok(Self::parse_text(&text))
    }

    #[must_use]
    pub fn parse_text(text: &str) -> Self {
        let mut al = Self::default();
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
            } else if let Some(user) = low.strip_prefix("user:").or_else(|| low.strip_prefix("account:")) {
                al.actors.insert(user.trim().to_string());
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

    /// Returns true if a Medium/Low finding should be suppressed due to explicit allowlist or
    /// FDAI `is_confounded_runner_or_maintenance` match (Critical findings are never silently hidden).
    #[must_use]
    pub fn should_suppress(&self, f: &ForensicFinding, ua: &str) -> bool {
        if f.severity == Severity::Critical {
            return false;
        }
        let ip_low = f.source_ip.trim().to_ascii_lowercase();
        let actor_low = f.actor.trim().to_ascii_lowercase();
        if !ip_low.is_empty() && self.ips.contains(&ip_low) {
            return true;
        }
        if !actor_low.is_empty() && self.actors.contains(&actor_low) {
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
