// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Private-network egress profile for Lifecycle Hub `/setup`.
//!
//! Non-public network modes create no public ingress, so each new installation names its outbound
//! path: `udr` (default route to an appliance in a hub VNet, which can be in another
//! subscription) or `nat` (NAT gateway with one egress public IP). The rules here mirror
//! `scripts/deployment/azure/lib/network-egress.sh`; the script stays the authority at deploy time.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

pub const NETWORK_CHECK_SCRIPT_REL: &str = "scripts/deployment/azure/check-network-egress.sh";
pub const NETWORK_EGRESS_LIB_REL: &str = "scripts/deployment/azure/lib/network-egress.sh";
pub const NETWORK_CHECK_PREFIX: &str = "FDAI_NETWORK_CHECK_JSON=";
/// Result lines of `lib/plan-check.sh`: would Azure accept the planned resources?
pub const PLAN_CHECK_PREFIX: &str = "FDAI_PLAN_CHECK_JSON=";
/// An Azure read that the check runs now. Printed only on request.
pub const NETWORK_COMMAND_PREFIX: &str = "FDAI_NETWORK_COMMAND=";
/// Facts about a failed test for the network team. They are not checks and never change the result.
pub const NETWORK_EVIDENCE_PREFIX: &str = "FDAI_NETWORK_EVIDENCE_JSON=";
/// Budget for the read-only hub check. It makes at most a few dozen Azure reads.
pub const NETWORK_CHECK_TIMEOUT_SECS: u64 = 120;
const MAX_NETWORK_CHECKS: usize = 64;
const MAX_CHECK_DETAIL_CHARS: usize = 1500;
const MAX_EVIDENCE_FACTS: usize = 32;
const MAX_EVIDENCE_ITEMS: usize = 8;
const MAX_EVIDENCE_CHARS: usize = 240;
const EVIDENCE_KINDS: [&str; 6] = ["probe", "channel", "vnet", "peering", "route", "container"];

/// Outbound path of a non-public installation.
///
/// `egress_mode` is `udr`, `nat`, or `existing`. `existing` keeps the network of an installation
/// that is already deployed. An absent mode comes from a checkpoint saved before this field
/// existed and behaves like `existing`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EgressProfile {
    pub egress_mode: Option<String>,
    pub hub_vnet_id: Option<String>,
    pub egress_next_hop_ip: Option<String>,
    /// Name of the peering resource on the hub VNet. Absent means the name that the script builds.
    pub hub_peering_name: Option<String>,
    /// Name of the peering resource on the FDAI VNet.
    pub fdai_peering_name: Option<String>,
}

/// Azure rules for the name of a peering. The deploy script applies the same ones.
#[must_use]
pub fn is_peering_name(name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    name.len() <= 80
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.ends_with(word)
        && name.chars().all(|c| word(c) || matches!(c, '.' | '-'))
}

fn clean(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl EgressProfile {
    /// Reads launcher defaults from the environment. A malformed combination is ignored, so
    /// `/setup` asks for the values instead.
    #[must_use]
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok();
        Self::parse_launcher(
            var("FDAI_BOOTSTRAP_EGRESS_MODE").as_deref(),
            var("FDAI_BOOTSTRAP_HUB_VNET_ID").as_deref(),
            var("FDAI_BOOTSTRAP_EGRESS_NEXT_HOP_IP").as_deref(),
        )
        .unwrap_or_default()
    }

    /// Validates the option combination for a non-public network mode.
    pub fn parse(
        mode: Option<&str>,
        hub_vnet_id: Option<&str>,
        next_hop: Option<&str>,
    ) -> Result<Self, &'static str> {
        let profile = Self::parse_launcher(mode, hub_vnet_id, next_hop)?;
        if profile.is_udr() && profile.hub_vnet_id.is_none() {
            return Err("hub_vnet_id_required");
        }
        if profile.is_udr() && profile.egress_next_hop_ip.is_none() {
            return Err("egress_next_hop_ip_required");
        }
        Ok(profile)
    }

    /// Validates the launcher options. `udr` may leave out the hub VNet or the next hop, because
    /// Step 2 of `/setup` finds them. Planning and every script call use [`Self::parse`] instead.
    pub fn parse_launcher(
        mode: Option<&str>,
        hub_vnet_id: Option<&str>,
        next_hop: Option<&str>,
    ) -> Result<Self, &'static str> {
        let egress_mode = clean(mode).map(|m| m.to_ascii_lowercase());
        let hub_vnet_id = clean(hub_vnet_id);
        let egress_next_hop_ip = clean(next_hop);
        match egress_mode.as_deref() {
            None | Some("existing") => {
                if hub_vnet_id.is_some() || egress_next_hop_ip.is_some() {
                    return Err("egress_mode_required");
                }
            }
            Some("nat") => {
                if egress_next_hop_ip.is_some() {
                    return Err("egress_next_hop_requires_udr");
                }
            }
            Some("udr") => {
                if egress_next_hop_ip.as_deref().is_some_and(|ip| !is_private_ipv4(ip)) {
                    return Err("invalid_egress_next_hop_ip");
                }
            }
            Some(_) => return Err("invalid_egress_mode"),
        }
        if hub_vnet_id.as_deref().is_some_and(|id| parse_hub_vnet_id(id).is_none()) {
            return Err("invalid_hub_vnet_id");
        }
        Ok(Self { egress_mode, hub_vnet_id, egress_next_hop_ip, ..Self::default() })
    }

    /// Adds the optional names of the two peering resources. They need a hub to connect to.
    pub fn with_peering_names(mut self, hub: Option<&str>, fdai: Option<&str>) -> Result<Self, &'static str> {
        self.hub_peering_name = clean(hub);
        self.fdai_peering_name = clean(fdai);
        if self.hub_peering_name.as_deref().is_some_and(|n| !is_peering_name(n)) {
            return Err("invalid_hub_peering_name");
        }
        if self.fdai_peering_name.as_deref().is_some_and(|n| !is_peering_name(n)) {
            return Err("invalid_fdai_peering_name");
        }
        if self.hub_vnet_id.is_none() && (self.hub_peering_name.is_some() || self.fdai_peering_name.is_some()) {
            return Err("hub_vnet_id_required");
        }
        Ok(self)
    }

    /// Reads the flat request fields. Returns `None` when the request names none of them.
    pub fn from_payload(payload: &serde_json::Map<String, Value>) -> Result<Option<Self>, &'static str> {
        let mut seen = false;
        let mut field = |key: &str, code: &'static str| -> Result<Option<String>, &'static str> {
            match payload.get(key) {
                None => Ok(None),
                Some(Value::Null) => {
                    seen = true;
                    Ok(None)
                }
                Some(Value::String(s)) => {
                    seen = true;
                    Ok(Some(s.clone()))
                }
                Some(_) => Err(code),
            }
        };
        let mode = field("egress_mode", "invalid_egress_mode")?;
        let hub = field("hub_vnet_id", "invalid_hub_vnet_id")?;
        let hop = field("egress_next_hop_ip", "invalid_egress_next_hop_ip")?;
        let hub_peering = field("hub_peering_name", "invalid_hub_peering_name")?;
        let fdai_peering = field("fdai_peering_name", "invalid_fdai_peering_name")?;
        if !seen {
            return Ok(None);
        }
        Self::parse(mode.as_deref(), hub.as_deref(), hop.as_deref())?
            .with_peering_names(hub_peering.as_deref(), fdai_peering.as_deref())
            .map(Some)
    }

    /// Names that the support log has to mask, with the kind of each.
    pub fn identifiers(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let hub = self.hub_vnet_id.as_deref().and_then(parse_hub_vnet_id);
        let hub = hub.into_iter().flat_map(|hub| [("sub", hub.subscription_id), ("rg", hub.resource_group), ("vnet", hub.name)]);
        let peerings = [&self.hub_peering_name, &self.fdai_peering_name].into_iter().flatten();
        hub.chain(peerings.map(|name| ("peering", name.as_str())))
    }

    /// Mode passed to the deploy scripts: `udr` or `nat`.
    #[must_use]
    pub fn configured_mode(&self) -> Option<&str> {
        self.egress_mode.as_deref().filter(|m| matches!(*m, "udr" | "nat"))
    }

    #[must_use]
    pub fn is_udr(&self) -> bool {
        self.configured_mode() == Some("udr")
    }

    /// True when the workload has only internal ingress in `net_mode`. A `private-backends`
    /// installation without an egress mode predates internal ingress and keeps its public IP.
    #[must_use]
    pub fn internal_ingress(&self, net_mode: &str) -> bool {
        net_mode == "full-private" || (net_mode == "private-backends" && self.configured_mode().is_some())
    }

    /// Allowed CIDRs filter public ingress, so only an existing external installation uses them.
    #[must_use]
    pub fn accepts_allowed_cidrs(&self, net_mode: &str) -> bool {
        net_mode == "private-backends" && !self.internal_ingress(net_mode)
    }

    /// Command-line options for the deploy and check scripts. Empty for public installations and
    /// for an installation that keeps its network.
    pub fn cli_args(&self, net_mode: &str) -> Result<Vec<String>, &'static str> {
        if net_mode == "public" {
            return Ok(Vec::new());
        }
        let valid = Self::parse(
            self.egress_mode.as_deref(),
            self.hub_vnet_id.as_deref(),
            self.egress_next_hop_ip.as_deref(),
        )?
        .with_peering_names(self.hub_peering_name.as_deref(), self.fdai_peering_name.as_deref())?;
        let Some(mode) = valid.configured_mode() else {
            return Ok(Vec::new());
        };
        let mut args = vec![String::from("--egress-mode"), mode.to_string()];
        if let Some(id) = &valid.hub_vnet_id {
            args.extend([String::from("--hub-vnet-id"), id.clone()]);
        }
        if let Some(ip) = &valid.egress_next_hop_ip {
            args.extend([String::from("--egress-next-hop-ip"), ip.clone()]);
        }
        for (flag, name) in [("--hub-peering-name", &valid.hub_peering_name), ("--fdai-peering-name", &valid.fdai_peering_name)] {
            if let Some(name) = name {
                args.extend([String::from(flag), name.clone()]);
            }
        }
        Ok(args)
    }

    /// Text appended to the equivalent CLI command. Every value passed validation, so a resource
    /// group name with parentheses is the only reason for the quotes.
    #[must_use]
    pub fn cli_suffix(&self, net_mode: &str) -> String {
        self.cli_args(net_mode)
            .unwrap_or_default()
            .iter()
            .map(|a| if a.starts_with('/') { format!(" \"{a}\"") } else { format!(" {a}") })
            .collect()
    }

    /// One-line plan summary, or `None` when there is nothing to say.
    #[must_use]
    pub fn plan_summary(&self, net_mode: &str) -> Option<String> {
        if net_mode == "public" {
            return None;
        }
        let hub = self
            .hub_vnet_id
            .as_deref()
            .and_then(parse_hub_vnet_id)
            .map(|h| format!("hub VNet {} in subscription {}", h.name, h.subscription_id));
        Some(match self.configured_mode() {
            Some("udr") => format!(
                "Outbound path: route to {} through {}; no public IP is created",
                self.egress_next_hop_ip.as_deref().unwrap_or("the next hop"),
                hub.unwrap_or_else(|| String::from("the hub VNet"))
            ),
            Some(_) => format!(
                "Outbound path: NAT gateway in the FDAI resource group; one egress public IP is created{}",
                hub.map(|h| format!("; peered with {h}")).unwrap_or_default()
            ),
            None => String::from("Outbound path: unchanged from the existing installation"),
        })
    }

    /// Adjusts the always-on Hub plan text for a private installation.
    pub fn describe_hub_plan(&self, net_mode: &str, details: &mut Vec<String>) {
        if self.internal_ingress(net_mode) {
            for line in details.iter_mut().filter(|l| l.starts_with("Container App: ")) {
                *line = line.replace("(external HTTPS", "(internal HTTPS");
            }
        }
        if let Some(summary) = self.plan_summary(net_mode) {
            let insert_at = details.len().saturating_sub(1);
            details.insert(insert_at, summary);
        }
    }

    /// The flat fields shown in status, review and decision payloads.
    #[must_use]
    pub fn to_fields(&self) -> [(&'static str, Value); 5] {
        [
            ("egress_mode", json!(self.egress_mode)),
            ("hub_vnet_id", json!(self.hub_vnet_id)),
            ("egress_next_hop_ip", json!(self.egress_next_hop_ip)),
            ("hub_peering_name", json!(self.hub_peering_name)),
            ("fdai_peering_name", json!(self.fdai_peering_name)),
        ]
    }

    /// Adds [`Self::to_fields`] to a JSON object.
    pub fn insert_into(&self, target: &mut Value) {
        if let Some(map) = target.as_object_mut() {
            for (key, value) in self.to_fields() {
                map.insert(key.to_string(), value);
            }
        }
    }

    /// Reads the flat fields back from a reviewed target. Missing keys keep `fallback`.
    #[must_use]
    pub fn from_review_target(target: Option<&Value>, fallback: &Self) -> Self {
        let Some(map) = target.and_then(Value::as_object).filter(|m| m.contains_key("egress_mode")) else {
            return fallback.clone();
        };
        let field = |k: &str| clean(map.get(k).and_then(Value::as_str));
        Self {
            egress_mode: field("egress_mode"),
            hub_vnet_id: field("hub_vnet_id"),
            egress_next_hop_ip: field("egress_next_hop_ip"),
            hub_peering_name: field("hub_peering_name"),
            fdai_peering_name: field("fdai_peering_name"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubVnetRef<'a> {
    pub subscription_id: &'a str,
    pub resource_group: &'a str,
    pub name: &'a str,
}

/// Splits a complete VNet resource ID. The literal segments are case-sensitive, as in the script.
#[must_use]
pub fn parse_hub_vnet_id(raw: &str) -> Option<HubVnetRef<'_>> {
    let parts: Vec<&str> = raw.split('/').collect();
    let ["", "subscriptions", sub, "resourceGroups", rg, "providers", "Microsoft.Network", "virtualNetworks", name] =
        parts.as_slice()
    else {
        return None;
    };
    let allowed = |s: &str, extra: &[u8]| {
        s.bytes().all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
    };
    let valid = sub.len() == 36
        && sub.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        && (1..=90).contains(&rg.len())
        && allowed(rg, b"_.()-")
        && (2..=64).contains(&name.len())
        && allowed(name, b"_.-");
    valid.then_some(HubVnetRef { subscription_id: sub, resource_group: rg, name })
}

pub(crate) fn is_private_ipv4(raw: &str) -> bool {
    raw.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_private())
}

#[path = "hub_bootstrap_egress_ko.rs"]
mod ko;

/// One result line of the network check or the live probe. Only `pass` is proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkCheck {
    pub id: String,
    pub status: String,
    pub detail: String,
}

impl NetworkCheck {
    #[must_use]
    pub fn new(id: &str, status: &str, detail: impl Into<String>) -> Self {
        Self { id: id.to_string(), status: status.to_string(), detail: detail.into() }
    }

    /// Setup check row. An `unverified` row keeps its status, so it never reads as a pass.
    #[must_use]
    pub fn to_check_row(&self) -> Value {
        let (label, label_ko) = check_label(&self.id);
        json!({
            "id": format!("network:{}", self.id),
            "label": label,
            "label_ko": label_ko,
            "status": self.status,
            "detail": self.detail,
            "detail_ko": ko::detail_ko(&self.detail),
        })
    }
}

fn check_label(id: &str) -> (String, String) {
    if let Some(host) = id.strip_prefix("channel:") {
        return (format!("Outbound channel: {host}"), format!("아웃바운드 채널: {host}"));
    }
    let (en, ko) = match id {
        "egress" => ("Outbound path", "아웃바운드 경로"),
        "hub-vnet" => ("Hub VNet", "허브 VNet"),
        "address-overlap" => ("Address ranges", "주소 대역 중복"),
        "reserved-range" => ("Reserved address range", "Azure 예약 대역"),
        "hub-peering-permission" => ("Peering permission on the hub", "허브 피어링 권한"),
        "hub-peering-dead" => ("Broken peering on the hub VNet", "허브에 남은 끊긴 피어링"),
        "hub-peering-name" => ("Peering name on the hub VNet", "허브 쪽 피어링 이름"),
        "peering-settings" => ("Peering settings", "피어링 설정"),
        "fdai-peering-name" => ("Peering name on the FDAI VNet", "FDAI 쪽 피어링 이름"),
        "hub-gateway" => ("Hub VPN or ExpressRoute gateway", "허브 VPN 또는 ExpressRoute 게이트웨이"),
        "next-hop" => ("Next hop", "다음 홉"),
        "appliance-forwarding" => ("Firewall IP forwarding", "방화벽 IP 전달"),
        "appliance-health" => ("Firewall health", "방화벽 상태"),
        "hub-tenant" => ("Entra tenant", "Entra 테넌트"),
        "channel-probe" => ("Live channel test", "실시간 채널 테스트"),
        "address-range" => ("VNet address range", "VNet 주소 대역"),
        "existing-installation" => ("FDAI already installed", "이미 설치된 FDAI"),
        "azure-limits" => ("Azure limits of the region", "리전 할당량"),
        "entra-secret" => ("Entra app and client secret", "Entra 앱과 클라이언트 시크릿"),
        "policy" => ("Azure Policy", "Azure Policy"),
        "plan" => ("Deployment validation by Azure", "Azure의 배포 검증"),
        "database" => ("PostgreSQL in the region", "리전의 PostgreSQL"),
        "node-size" => ("AKS node size", "AKS 노드 크기"),
        "release" => ("Release and images", "릴리스와 이미지"),
        "image" => ("Container image", "컨테이너 이미지"),
        "names" => ("Names that must be unique in Azure", "Azure 전역 고유 이름"),
        "owner" => ("Resources of FDAI", "FDAI 리소스와 겹침"),
        "locks" => ("Resource locks", "리소스 잠금"),
        "tools" => ("Tools on this computer", "이 컴퓨터의 도구"),
        "dns-zones" => ("Existing private DNS zones", "기존 프라이빗 DNS 영역"),
        "vnet-dns" => ("DNS of the VNet", "VNet의 DNS"),
        "app-subnet" => ("Subnet for the applications", "애플리케이션 서브넷"),
        "pe-subnet" => ("Subnet for the private endpoints", "Private Endpoint 서브넷"),
        "app-route" => ("Route table of the subnet", "서브넷의 라우팅 테이블"),
        "app-nsg" => ("Security group of the subnet", "서브넷의 네트워크 보안 그룹"),
        "drift" => ("Changes since the last run", "지난 실행 이후 변경"),
        "drift-missing" => ("Missing resources", "없어진 리소스"),
        "drift-public" => ("Public network access", "공용 네트워크 접속"),
        "drift-endpoint" => ("Private endpoint connection", "Private Endpoint 연결"),
        "drift-address" => ("Public IP addresses", "공인 IP"),
        "drift-route" => ("Changed route", "바뀐 경로"),
        "drift-peering" => ("Peering with the hub", "허브 피어링"),
        "drift-stopped" => ("Stopped apps", "중지된 앱"),
        "drift-apps" => ("Apps that do not run", "실행되지 않는 앱"),
        "drift-image" => ("Changed app image", "바뀐 앱 이미지"),
        "console-path" => ("Way from this computer to the Console", "이 컴퓨터에서 콘솔로 가는 길"),
        "nat-path" => ("NAT gateway path", "NAT 게이트웨이 경로"),
        _ => ("Network check", "네트워크 확인"),
    };
    (en.to_string(), ko.to_string())
}

/// Parses `FDAI_NETWORK_CHECK_JSON=` lines. A later line replaces an earlier one with the same id.
/// An unknown status becomes `unverified`, so new script output never reads as a pass.
#[must_use]
pub fn parse_network_checks(output: &str) -> Vec<NetworkCheck> {
    parse_checks(output, NETWORK_CHECK_PREFIX)
}

/// Parses `FDAI_PLAN_CHECK_JSON=` lines of a dry run or an installation.
#[must_use]
pub fn parse_plan_checks(output: &str) -> Vec<NetworkCheck> {
    parse_checks(output, PLAN_CHECK_PREFIX)
}

fn parse_checks(output: &str, prefix: &str) -> Vec<NetworkCheck> {
    let mut out: Vec<NetworkCheck> = Vec::new();
    for line in output.lines() {
        let Some((_, raw)) = line.split_once(prefix) else {
            continue;
        };
        let Ok(mut check) = serde_json::from_str::<NetworkCheck>(raw.trim()) else {
            continue;
        };
        if !matches!(check.status.as_str(), "pass" | "warn" | "fail" | "unverified") {
            check.status = String::from("unverified");
        }
        check.detail = check.detail.chars().take(MAX_CHECK_DETAIL_CHARS).collect();
        if let Some(at) = out.iter().position(|c| c.id == check.id) {
            out[at] = check;
        } else if out.len() < MAX_NETWORK_CHECKS {
            out.push(check);
        }
    }
    out
}

/// Parses `FDAI_NETWORK_EVIDENCE_JSON=` lines. Unknown kinds are dropped and long values are cut, so
/// the retained facts stay small whatever a command printed.
#[must_use]
pub fn parse_network_evidence(output: &str) -> Vec<Value> {
    fn cut(value: &mut Value, depth: usize) {
        match value {
            Value::String(text) => *text = text.chars().filter(|c| !c.is_control()).take(MAX_EVIDENCE_CHARS).collect(),
            Value::Array(items) => {
                items.truncate(if depth > 2 { 0 } else { MAX_EVIDENCE_ITEMS });
                items.iter_mut().for_each(|item| cut(item, depth + 1));
            }
            Value::Object(fields) => {
                if depth > 2 {
                    fields.clear();
                }
                fields.values_mut().for_each(|field| cut(field, depth + 1));
            }
            _ => {}
        }
    }
    output
        .lines()
        .filter_map(|line| line.split_once(NETWORK_EVIDENCE_PREFIX))
        .filter_map(|(_, raw)| serde_json::from_str::<Value>(raw.trim()).ok())
        .filter(|fact| fact["kind"].as_str().is_some_and(|kind| EVIDENCE_KINDS.contains(&kind)))
        .take(MAX_EVIDENCE_FACTS)
        .map(|mut fact| {
            cut(&mut fact, 0);
            fact
        })
        .collect()
}

/// One log line for a fact, for example `Network detail channel: host=a.example, stage=tcp`.
#[must_use]
pub fn evidence_line(fact: &Value) -> String {
    fn plain(value: &Value) -> String {
        match value {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            Value::Array(items) => items.iter().map(plain).filter(|v| !v.is_empty()).collect::<Vec<_>>().join("; "),
            Value::Object(fields) => fields.values().map(plain).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" "),
            other => other.to_string(),
        }
    }
    let fields = fact.as_object().into_iter().flatten().filter(|(key, _)| key.as_str() != "kind");
    let values: Vec<String> =
        fields.map(|(key, value)| (key, plain(value))).filter(|(_, v)| !v.is_empty()).map(|(key, v)| format!("{key}={v}")).collect();
    format!("Network detail {}: {}", fact["kind"].as_str().unwrap_or("fact"), values.join(", "))
}

/// Result of a network test run.
///
/// `pass` needs exit code 0, a proven channel and a `udr` route. A NAT probe can leave through the
/// platform, so it never counts as proof. An unfinished probe is `unverified`; every other
/// non-zero exit is `fail`, because the network itself may be incomplete.
#[must_use]
pub fn network_test_status(exit_code: i32, profile: &EgressProfile, checks: &[NetworkCheck]) -> &'static str {
    let has = |id: &str, status: &str| checks.iter().any(|c| c.id == id && c.status == status);
    let channels: Vec<&NetworkCheck> = checks.iter().filter(|c| c.id.starts_with("channel:")).collect();
    if checks.iter().any(|c| c.status == "fail") {
        "fail"
    } else if exit_code != 0 {
        if has("channel-probe", "unverified") { "unverified" } else { "fail" }
    } else if profile.is_udr()
        && channels.iter().any(|c| c.status == "pass")
        && !channels.iter().any(|c| c.status == "unverified")
        && !has("channel-probe", "unverified")
    {
        "pass"
    } else {
        "unverified"
    }
}

/// Everything that decides which network a test proved. A change to any value voids the result.
#[derive(Clone, Copy, Debug)]
pub struct NetworkTestScope<'a> {
    pub install_target: &'a str,
    pub runtime_platform: &'a str,
    pub network_access_mode: &'a str,
    pub subscription_id: Option<&'a str>,
    pub resource_group: &'a str,
    pub region: &'a str,
    pub vnet_name: Option<&'a str>,
    pub vnet_cidr: Option<&'a str>,
    pub release_hub_url: &'a str,
    pub egress: &'a EgressProfile,
}

impl NetworkTestScope<'_> {
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let lower = |s: Option<&str>| s.unwrap_or_default().trim().to_ascii_lowercase();
        // JSON keeps field boundaries, so two different scopes never join into the same text.
        let mut canonical = json!([
            "fdai.network-test.v1",
            self.install_target,
            self.runtime_platform,
            self.network_access_mode,
            lower(self.subscription_id),
            lower(Some(self.resource_group)),
            lower(Some(self.region)),
            lower(self.vnet_name),
            lower(self.vnet_cidr),
            self.release_hub_url.trim(),
            self.egress.egress_mode,
            lower(self.egress.hub_vnet_id.as_deref()),
            self.egress.egress_next_hop_ip,
        ]);
        // The test creates the peering, so new names need a new test. Without names, an earlier result stays valid.
        let names = [&self.egress.hub_peering_name, &self.egress.fdai_peering_name];
        if let Some(list) = canonical.as_array_mut().filter(|_| names.iter().any(|n| n.is_some())) {
            list.extend(names.map(|n| json!(n)));
        }
        crate::hub_state::sha256_hex(canonical.to_string().as_bytes())
    }
}

/// Retained result of the last network test.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkTestRecord {
    pub fingerprint: String,
    pub status: String,
    pub checks: Vec<NetworkCheck>,
    pub tested_at: String,
    /// Address range of the network that the test prepared.
    #[serde(default)]
    pub vnet_cidr: Option<String>,
    /// Facts about a failed test, for the network team.
    #[serde(default)]
    pub evidence: Vec<Value>,
}

/// Tells whether a live run may use this egress profile without a word from the operator.
///
/// Only `udr` is checked: a wrong route stops the installation halfway, and the probe is conclusive
/// for it. The test is recommended, not mandatory, so the caller lets the operator accept the error.
pub fn network_gate(
    net_mode: &str,
    profile: &EgressProfile,
    fingerprint: &str,
    record: Option<&NetworkTestRecord>,
) -> Result<(), &'static str> {
    if net_mode == "public" || !profile.is_udr() {
        return Ok(());
    }
    match record.filter(|r| r.fingerprint == fingerprint).map(|r| r.status.as_str()) {
        Some("pass") => Ok(()),
        Some("unverified") | None => Err("network_unverified_ack_required"),
        Some(_) => Err("network_test_failed"),
    }
}

/// The always-on Hub pulls its image from this registry at every start. Same hosts as `fdai_hub_image_hosts`
/// in `hub-image.sh` for a published image.
pub const HUB_IMAGE_HOSTS: [&str; 2] = ["crfdairh2610release.azurecr.io", "crfdairh2610release.koreacentral.data.azurecr.io"];

/// Hosts the live probe tests from inside the spoke. Same list as `fdai_net_channels` in
/// `network-egress.sh`; a test compares both. Returns `(required, host)`.
#[must_use]
pub fn egress_channels(
    is_aks: bool,
    aad_host: &str,
    arm_host: &str,
    graph_host: &str,
    release_hub_host: &str,
    image_hosts: &[&str],
) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = [aad_host, arm_host, graph_host, "mcr.microsoft.com", release_hub_host]
        .into_iter()
        .chain(image_hosts.iter().copied())
        .filter(|h| !h.is_empty())
        .map(|h| (true, h.to_string()))
        .collect();
    out.push((false, String::from("global.handler.control.monitor.azure.com")));
    if is_aks {
        for host in ["packages.microsoft.com", "acs-mirror.azureedge.net", "packages.aks.azure.com"] {
            out.push((true, host.to_string()));
        }
    }
    out
}

/// Added to the completion message of an installation without public ingress.
pub const INTERNAL_ACCESS_NOTE: &str = "It has no public address: open it from an internal network that is connected to this VNet and can resolve its private DNS zone.";

/// Outbound path for the architecture diagram. A public installation uses the Azure default path.
#[must_use]
pub fn egress_summary(egress: &EgressProfile, net_mode: &str) -> Value {
    let mode = if net_mode == "public" { "default" } else { egress.configured_mode().unwrap_or("existing") };
    let udr = mode == "udr";
    json!({
        "mode": mode,
        "hub_vnet_id": egress.hub_vnet_id.as_deref().filter(|_| udr || mode == "nat"),
        "next_hop_ip": egress.egress_next_hop_ip.as_deref().filter(|_| udr),
    })
}

/// Firewall rules for the channels that the live probe tests, for every private installation.
#[must_use]
pub fn egress_rules(
    input: &crate::hub_bootstrap_whitelist::NetworkWhitelistInput<'_>,
    cloud: &crate::hub_bootstrap_cloud::CloudEndpoints,
    release_hub_host: &str,
) -> Vec<Value> {
    if input.network_access_mode == "public" {
        return Vec::new();
    }
    let is_aks = input.install_target != "lifecycle-hub" && input.runtime_platform == "aks";
    let channels = egress_channels(
        is_aks,
        cloud.active_directory_host(),
        cloud.arm_host(),
        cloud.graph_host(),
        release_hub_host,
        if input.install_target == "lifecycle-hub" { &HUB_IMAGE_HOSTS } else { &[] },
    );
    let hosts = |required: bool| -> Vec<String> {
        channels.iter().filter(|(r, _)| *r == required).map(|(_, h)| h.clone()).collect()
    };
    let path = match input.egress.configured_mode() {
        Some("udr") => format!(
            "0.0.0.0/0 -> {} (hub next hop)",
            input.egress.egress_next_hop_ip.as_deref().unwrap_or("next hop")
        ),
        Some(_) => String::from("NAT gateway public IP (assigned at deploy)"),
        None => String::from("Existing outbound path"),
    };
    let rule = |id: &str, required: bool, purpose: &str, purpose_ko: &str, lifecycle: &str| {
        crate::hub_bootstrap_whitelist::rule_row(
            id,
            "outbound",
            "runtime-outbound",
            "FDAI spoke VNet",
            "FDAI 스포크 VNet",
            "Channels tested before Dry Run",
            purpose,
            purpose_ko,
            hosts(required),
            &path,
            "Internet",
            "TCP 443",
            lifecycle,
            "deterministic",
            "Allow these hosts on the hub firewall and exclude them from TLS inspection.",
            "허브 방화벽에서 이 호스트를 허용하고 TLS 검사 대상에서 제외하세요.",
        )
    };
    vec![
        rule(
            "spoke-egress-channels",
            true,
            "Sign-in, Azure management, images and releases",
            "로그인, Azure 관리, 이미지 및 릴리스",
            "always-on",
        ),
        rule(
            "spoke-egress-channels-optional",
            false,
            "Azure Monitor agent configuration",
            "Azure Monitor 에이전트 구성",
            "optional",
        ),
    ]
}

/// Failure text for the `azure_network_admin` handoff: the hub side of the VNet peering.
#[must_use]
pub fn network_handoff_classification(
    error_detail: Option<String>,
    handoff_commands: Option<String>,
) -> crate::hub_bootstrap_exec::FailureClassification {
    // Each peering command creates one side. Two commands need the role on both networks.
    let both = handoff_commands.as_deref().is_some_and(|c| c.matches("az network vnet peering create").count() > 1);
    crate::hub_bootstrap_exec::FailureClassification {
        category: String::from("azure_network_handoff_required"),
        retryable: false,
        is_handoff: true,
        remediation: String::from("The VNet peering with the hub is incomplete, and this account cannot create it. Ask an administrator with the role below to run every command, then test again or verify and resume."),
        remediation_ko: String::from("허브와의 VNet 피어링이 완성되지 않았고 이 계정으로는 만들 수 없습니다. 아래 역할이 있는 관리자에게 명령을 모두 실행하도록 요청한 뒤, 다시 테스트하거나 확인하고 재개하세요."),
        error_detail,
        handoff_role: Some(String::from(if both { "Network Contributor (hub VNet and FDAI VNet)" } else { "Network Contributor (hub VNet)" })),
        handoff_role_ko: Some(String::from(if both { "Network Contributor (허브 VNet과 FDAI VNet)" } else { "Network Contributor (허브 VNet)" })),
        handoff_wrong_role_note: Some(String::from("Contributor on the FDAI subscription or resource group is not enough. The role must apply to the hub VNet, which can be in another subscription. A command that names the FDAI VNet also needs the role on that VNet.")),
        handoff_wrong_role_note_ko: Some(String::from("FDAI 구독이나 리소스 그룹의 Contributor 권한으로는 부족합니다. 다른 구독에 있을 수 있는 허브 VNet에 역할이 있어야 합니다. FDAI VNet이 들어 있는 명령에는 그 VNet의 역할도 필요합니다.")),
        handoff_commands,
        missing_tags: Vec::new(),
        allowed_tag_values: std::collections::BTreeMap::new(),
        ..Default::default()
    }
}

/// Target of the peering command that the deploy script prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeeringHandoff {
    pub subscription_id: String,
    pub resource_group: String,
    pub vnet_name: String,
    pub peering_name: String,
    pub remote_vnet_id: String,
}

/// Reads the peering commands, one for each missing side. Empty for any other network handoff, and
/// when one command cannot be read, so that a partial list never counts as verified.
#[must_use]
pub fn parse_peering_handoffs(commands: &str) -> Vec<PeeringHandoff> {
    commands
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("az network vnet peering create "))
        .map(parse_peering_command)
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

fn parse_peering_command(line: &str) -> Option<PeeringHandoff> {
    let words: Vec<&str> = line.split_whitespace().map(|w| w.trim_matches('"')).collect();
    let value = |flag: &str| {
        words
            .iter()
            .position(|w| *w == flag)
            .and_then(|i| words.get(i + 1))
            .filter(|v| !v.is_empty() && !v.starts_with('-'))
            .map(|v| (*v).to_string())
    };
    let handoff = PeeringHandoff {
        subscription_id: value("--subscription")?,
        resource_group: value("-g")?,
        vnet_name: value("--vnet-name")?,
        peering_name: value("-n")?,
        remote_vnet_id: value("--remote-vnet")?,
    };
    let hub_id = format!(
        "/subscriptions/{}/resourceGroups/{}/providers/Microsoft.Network/virtualNetworks/{}",
        handoff.subscription_id, handoff.resource_group, handoff.vnet_name
    );
    (parse_hub_vnet_id(&hub_id).is_some() && parse_hub_vnet_id(&handoff.remote_vnet_id).is_some()).then_some(handoff)
}

/// True when the peering points to the expected VNet. `Initiated` is enough: the other side
/// completes the pair on resume.
#[must_use]
pub fn peering_is_ready(peering: &Value, remote_vnet_id: &str) -> bool {
    let remote = peering.pointer("/remoteVirtualNetwork/id").and_then(Value::as_str);
    let state = peering.get("peeringState").and_then(Value::as_str).unwrap_or_default();
    remote.is_some_and(|id| id.eq_ignore_ascii_case(remote_vnet_id)) && matches!(state, "Initiated" | "Connected")
}

/// The peering in an `az network vnet peering list` result that points to `remote_vnet_id`. The name
/// does not matter: an administrator can use another one than the printed command.
#[must_use]
pub fn peering_to(peerings: &Value, remote_vnet_id: &str) -> Option<Value> {
    let points_there = |p: &&Value| {
        p.pointer("/remoteVirtualNetwork/id").and_then(Value::as_str).is_some_and(|id| id.eq_ignore_ascii_case(remote_vnet_id))
    };
    peerings.as_array()?.iter().find(points_there).cloned()
}

/// Reads every peering of the handoff back. `None` when the handoff holds no peering command.
pub async fn verify_peering_handoff(
    commands: &str,
) -> Option<crate::hub_bootstrap_permissions::HandoffVerificationResult> {
    let targets = parse_peering_handoffs(commands);
    if targets.is_empty() {
        return None;
    }
    let mut found = Vec::with_capacity(targets.len());
    for target in targets {
        let peerings = crate::hub_bootstrap_permissions::run_az_json(&[
            "network",
            "vnet",
            "peering",
            "list",
            "--subscription",
            &target.subscription_id,
            "-g",
            &target.resource_group,
            "--vnet-name",
            &target.vnet_name,
            "-o",
            "json",
        ])
        .await;
        let peering = peerings.and_then(|list| peering_to(&list, &target.remote_vnet_id));
        found.push((target, peering));
    }
    Some(peering_verification(&found))
}

/// Verification result for peering readbacks. A failed read is not proof that a peering is missing.
#[must_use]
pub fn peering_verification(
    found: &[(PeeringHandoff, Option<Value>)],
) -> crate::hub_bootstrap_permissions::HandoffVerificationResult {
    let items: Vec<_> = found
        .iter()
        .map(|(target, peering)| {
            let verified = peering.as_ref().is_some_and(|p| peering_is_ready(p, &target.remote_vnet_id));
            crate::hub_bootstrap_permissions::HandoffCheckItem {
                label: format!("VNet peering {} on {}", target.peering_name, target.vnet_name),
                required: true,
                verified,
                detail: String::from(if verified {
                    "The peering points to the expected VNet."
                } else {
                    "The peering was not found or this account cannot read it."
                }),
            }
        })
        .collect();
    let done = items.iter().filter(|item| item.verified).count();
    let verified = !items.is_empty() && done == items.len();
    let (summary, summary_ko) = if verified {
        (
            "The hub peering is in place. Resume the deployment.",
            "허브 피어링이 확인되었습니다. 배포를 재개하세요.",
        )
    } else {
        (
            "The hub peering is not confirmed. Run every command, or resume if this account cannot read the VNets; the deployment checks it again.",
            "허브 피어링을 확인하지 못했습니다. 명령을 모두 실행하세요. 이 계정이 VNet을 읽을 수 없으면 재개하세요. 배포 과정에서 다시 확인합니다.",
        )
    };
    crate::hub_bootstrap_permissions::HandoffVerificationResult {
        checked_at: crate::hub_state::format_unix_rfc3339(crate::hub_state::now_unix_secs()),
        category: String::from("azure_network_handoff_required"),
        verified,
        required_total: items.len() as _,
        required_verified: done as _,
        optional_total: 0,
        optional_verified: 0,
        items,
        summary: String::from(summary),
        summary_ko: String::from(summary_ko),
    }
}

/// Runs the read-only check script and passes each output line to `observe` while it runs. Every way it
/// can end without check lines is `unverified`.
pub async fn run_network_check(script: &Path, args: &[String], timeout_secs: u64, mut observe: impl FnMut(&str) + Send) -> Vec<NetworkCheck> {
    let mut cmd = tokio::process::Command::new("bash");
    cmd.arg(script)
        .args(args)
        .env("AZURE_CORE_NO_COLOR", "true")
        .env("FDAI_NETWORK_TRACE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let unverified = |detail: String| vec![NetworkCheck::new("network-check", "unverified", detail)];
    let run = async {
        let mut child = cmd.spawn()?;
        let (Some(stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(std::io::Error::other("no output"));
        };
        let read_lines = async {
            let mut lines = BufReader::new(stdout).split(b'\n');
            let mut all = String::new();
            while let Some(line) = lines.next_segment().await? {
                let line = String::from_utf8_lossy(&line);
                observe(&line);
                // The commands are for the screen only.
                if !line.starts_with(NETWORK_COMMAND_PREFIX) {
                    all.push_str(&line);
                    all.push('\n');
                }
            }
            Ok::<_, std::io::Error>(all)
        };
        let mut errors = Vec::new();
        let (output, read) = tokio::join!(read_lines, stderr.read_to_end(&mut errors));
        read?;
        Ok((output?, errors, child.wait().await?))
    };
    let (stdout, stderr, status) = match tokio::time::timeout(Duration::from_secs(timeout_secs), run).await {
        Err(_) => return unverified(format!("The network check did not finish within {timeout_secs} seconds.")),
        Ok(Err(_)) => return unverified(String::from("The network check could not start.")),
        Ok(Ok(out)) => out,
    };
    let mut checks = parse_network_checks(&stdout);
    let failed = checks.iter().any(|c| c.status == "fail");
    match status.code() {
        Some(0) if !checks.is_empty() => {}
        Some(1) if failed => {}
        Some(2) => {
            let stderr = crate::hub_bootstrap_exec::redact_log_secrets(&String::from_utf8_lossy(&stderr));
            let line = stderr.lines().next().unwrap_or("The network options were rejected.");
            checks.push(NetworkCheck::new("network-check", "fail", line.chars().take(MAX_CHECK_DETAIL_CHARS).collect::<String>()));
        }
        // The script stopped early, so the lines it did print are not the complete check.
        _ => checks.push(NetworkCheck::new(
            "network-check",
            "unverified",
            "The network check stopped before it finished. Check that az and jq are installed and signed in.",
        )),
    }
    checks
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
#[path = "hub_bootstrap_egress_tests.rs"]
mod tests;
