// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which resources the internet can reach, read from their settings.
//!
//! The change history of Azure names a new resource without its settings, and a changed one with only
//! the values that changed. So nothing here is concluded from a change: every full read of the
//! resources judges what the settings say now. A resource is open only when its settings prove it, and
//! the ports are the ones of the rules. What cannot be judged is `None`, raises nothing, and is judged
//! again with the next read.
use super::*;
use fdai_domain_core::inbound_rules::{inbound_rules, joined, PortRange as Range, Rule};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{ipv4_in_cidr, is_internet_open_nsg_prefix};

/// The rows of one read by their lowercase id.
pub(super) type Rows<'a> = HashMap<String, &'a Value>;

/// One way in from the internet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Opening {
    /// The same for as long as this way stays as it is.
    pub(super) key: String,
    pub(super) korean: String,
    pub(super) english: String,
    /// Empty when the resource has no port of its own, such as a storage account.
    pub(super) ports: Vec<Range>,
    /// The network security groups that let it in.
    pub(super) through: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Ports {
    tcp: Vec<Range>,
    udp: Vec<Range>,
}

const EVERY: Range = (0, u16::MAX);

fn common(one: &[Range], other: &[Range]) -> Vec<Range> {
    let pairs = one.iter().flat_map(|a| other.iter().map(move |b| (a.0.max(b.0), a.1.min(b.1))));
    joined(pairs.filter(|(from, to)| from <= to).collect())
}

impl Ports {
    fn is_empty(&self) -> bool {
        self.tcp.is_empty() && self.udp.is_empty()
    }

    fn and(&self, other: &Self) -> Self {
        Self { tcp: common(&self.tcp, &other.tcp), udp: common(&self.udp, &other.udp) }
    }

    fn add(&mut self, other: Self) {
        self.tcp = joined([std::mem::take(&mut self.tcp), other.tcp].concat());
        self.udp = joined([std::mem::take(&mut self.udp), other.udp].concat());
    }

    fn all(&self) -> Vec<Range> {
        joined([self.tcp.clone(), self.udp.clone()].concat())
    }

    fn text(&self, every: &str) -> String {
        let list = |ranges: &[Range]| {
            if ranges == [EVERY] {
                return every.to_string();
            }
            let one = |(from, to): &Range| if from == to { from.to_string() } else { format!("{from}-{to}") };
            ranges.iter().map(one).collect::<Vec<_>>().join(", ")
        };
        let parts = [("TCP", &self.tcp), ("UDP", &self.udp)];
        parts.iter().filter(|(_, r)| !r.is_empty()).map(|(name, r)| format!("{name} {}", list(r))).collect::<Vec<_>>().join(" / ")
    }
}

fn opening(key: &str, korean: &str, english: &str, ports: &Ports, through: Vec<String>) -> Opening {
    let (ko, en) = (ports.text("모든 포트"), ports.text("every port"));
    Opening {
        key: format!("{key}|{en}"),
        korean: format!("{korean} {ko}에 접근할 수 있습니다"),
        english: format!("{english} {en}"),
        ports: ports.all(),
        through,
    }
}

/// A resource that is reached by its own address and not by a port.
fn reachable(key: &str, korean: &str, english: &str) -> Opening {
    Opening { key: key.into(), korean: korean.into(), english: english.into(), ports: Vec::new(), through: Vec::new() }
}

fn text<'a>(value: &'a Value, path: &str) -> &'a str {
    value.pointer(path).and_then(Value::as_str).unwrap_or("").trim()
}

fn is(value: &Value, path: &str, wanted: &str) -> bool {
    text(value, path).eq_ignore_ascii_case(wanted)
}

fn list<'a>(value: &'a Value, path: &str) -> &'a [Value] {
    value.pointer(path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn id_at(value: &Value, path: &str) -> String {
    text(value, path).to_ascii_lowercase()
}

/// Where the traffic of an address goes: the address itself and the groups of the network card.
struct Target {
    address: String,
    groups: Vec<String>,
}

impl Target {
    fn is_reached_by(&self, rule: &Rule<'_>) -> bool {
        let groups = rule.group_ids("destinationApplicationSecurityGroups");
        if !groups.is_empty() {
            return groups.iter().any(|group| self.groups.contains(group));
        }
        rule.values("destinationAddressPrefix", "destinationAddressPrefixes").iter().any(|place| {
            let place = place.to_ascii_lowercase();
            matches!(place.as_str(), "*" | "any" | "virtualnetwork" | "0.0.0.0/0")
                || place == self.address
                || ipv4_in_cidr(&self.address, &place)
        })
    }
}

/// The ports that a rule leaves open after the rules before it, for every rule that lets the internet
/// in. A `target` leaves out the rules for other addresses.
fn open_ports<'a>(rules: &'a [Rule<'a>], target: Option<&Target>) -> Vec<(&'a Rule<'a>, Ports)> {
    rules
        .iter()
        .filter(|rule| rule.is("access", "allow"))
        .filter(|rule| rule.values("sourceAddressPrefix", "sourceAddressPrefixes").iter().any(|s| is_internet_open_nsg_prefix(s)))
        .filter(|rule| target.is_none_or(|target| target.is_reached_by(rule)))
        .filter_map(|rule| {
            let ports = Ports { tcp: rule.open_ports(rules, "tcp"), udp: rule.open_ports(rules, "udp") };
            (!ports.is_empty()).then_some((rule, ports))
        })
        .collect()
}

fn network_group(row: &Value) -> Option<Vec<Opening>> {
    let rules = inbound_rules(row.pointer("/properties/securityRules").filter(|rules| rules.is_array())?);
    let open = open_ports(&rules, None);
    let told = open.into_iter().map(|(rule, ports)| {
        let name = rule.name;
        opening(
            &format!("rule {name}"),
            &format!("인바운드 규칙 {name}: 인터넷에서"),
            &format!("Inbound rule {name} lets the internet reach"),
            &ports,
            Vec::new(),
        )
    });
    Some(told.collect())
}

/// The network security group of a subnet. `None` when the network was not read, and an empty id when
/// the subnet has no group.
fn group_of_subnet(subnet: &str, rows: &Rows<'_>) -> Option<String> {
    let network = rows.get(subnet.split("/subnets/").next()?)?;
    let row = list(network, "/properties/subnets").iter().find(|row| id_at(row, "/id") == subnet)?;
    Some(id_at(row, "/properties/networkSecurityGroup/id"))
}

/// What these network security groups let in from the internet together.
fn let_in(groups: &[String], target: Option<&Target>, rows: &Rows<'_>) -> Option<Ports> {
    let mut all = Ports { tcp: vec![EVERY], udp: vec![EVERY] };
    for group in groups {
        let rules = rows.get(group)?.pointer("/properties/securityRules").filter(|rules| rules.is_array())?;
        let mut open = Ports::default();
        for (_, ports) in open_ports(&inbound_rules(rules), target) {
            open.add(ports);
        }
        all = all.and(&open);
    }
    Some(all)
}

/// A public address opens nothing by itself. It counts when it belongs to a network card whose groups
/// let the internet in. Load balancers and gateways are judged by their own rules.
fn public_address(row: &Value, rows: &Rows<'_>) -> Option<Vec<Opening>> {
    let config = id_at(row, "/properties/ipConfiguration/id");
    let Some((card_id, _)) = config.split_once("/ipconfigurations/") else { return Some(Vec::new()) };
    if !card_id.contains("/microsoft.network/networkinterfaces/") {
        return Some(Vec::new());
    }
    let card = rows.get(card_id)?;
    let place = list(card, "/properties/ipConfigurations").iter().find(|row| id_at(row, "/id") == config)?;
    let on_card = id_at(card, "/properties/networkSecurityGroup/id");
    let on_subnet = group_of_subnet(&id_at(place, "/properties/subnet/id"), rows)?;
    let groups: Vec<String> = [on_card, on_subnet].into_iter().filter(|id| !id.is_empty()).collect();
    // A Standard address lets nothing in until a group allows it.
    if groups.is_empty() && !is(row, "/sku/name", "basic") {
        return Some(Vec::new());
    }
    let target = Target {
        address: text(place, "/properties/privateIPAddress").to_string(),
        groups: list(place, "/properties/applicationSecurityGroups").iter().map(|group| id_at(group, "/id")).collect(),
    };
    let ports = let_in(&groups, Some(&target), rows)?;
    if ports.is_empty() {
        return Some(Vec::new());
    }
    let (address, name) = (text(row, "/properties/ipAddress"), text(card, "/name"));
    Some(vec![opening(
        &format!("card {name}"),
        &format!("네트워크 카드 {name}에 연결된 공용 IP {address}: 인터넷에서"),
        &format!("Public address {address} on network card {name} lets the internet reach"),
        &ports,
        groups,
    )])
}

/// The rules of an Azure Firewall that send traffic from the internet to an inner address. Its other
/// rules open nothing by themselves.
fn firewall_rules<'a>(rules: impl Iterator<Item = &'a Value>, protocols: &str) -> Vec<Opening> {
    rules
        .filter(|rule| list(rule, "/sourceAddresses").iter().filter_map(Value::as_str).any(is_internet_open_nsg_prefix))
        .filter_map(|rule| {
            let ranges = joined(list(rule, "/destinationPorts").iter().filter_map(Value::as_str).filter_map(range).collect());
            let over = |name: &str| list(rule, protocols).iter().filter_map(Value::as_str).any(|p| p.eq_ignore_ascii_case(name) || p.eq_ignore_ascii_case("any"));
            let part = |name: &str| if over(name) { ranges.clone() } else { Vec::new() };
            let ports = Ports { tcp: part("tcp"), udp: part("udp") };
            let name = text(rule, "/name");
            (!ports.is_empty()).then(|| {
                opening(
                    &format!("nat {name}"),
                    &format!("방화벽 DNAT 규칙 {name}: 인터넷에서 내부 주소의"),
                    &format!("Firewall DNAT rule {name} lets the internet reach an inner address on"),
                    &ports,
                    Vec::new(),
                )
            })
        })
        .collect()
}

fn range(raw: &str) -> Option<Range> {
    if raw.trim() == "*" {
        return Some(EVERY);
    }
    let (from, to) = raw.split_once('-').unwrap_or((raw, raw));
    Some((from.trim().parse().ok()?, to.trim().parse().ok()?))
}

fn application_gateway(row: &Value, rows: &Rows<'_>) -> Option<Vec<Opening>> {
    let find = |path: &str, id: &str| list(row, path).iter().find(|part| id_at(part, "/id") == id);
    let mut listening = Vec::new();
    for listener in list(row, "/properties/httpListeners") {
        let front = find("/properties/frontendIPConfigurations", &id_at(listener, "/properties/frontendIPConfiguration/id"))?;
        if id_at(front, "/properties/publicIPAddress/id").is_empty() {
            continue;
        }
        let port = find("/properties/frontendPorts", &id_at(listener, "/properties/frontendPort/id"))?;
        let port = u16::try_from(port.pointer("/properties/port")?.as_u64()?).ok()?;
        listening.push((port, port));
    }
    if listening.is_empty() {
        return Some(Vec::new());
    }
    let subnet = list(row, "/properties/gatewayIPConfigurations").first().map(|part| id_at(part, "/properties/subnet/id"))?;
    let group = group_of_subnet(&subnet, rows)?;
    let groups: Vec<String> = [group].into_iter().filter(|id| !id.is_empty()).collect();
    let ports = Ports { tcp: joined(listening), udp: Vec::new() }.and(&let_in(&groups, None, rows)?);
    let told = opening("listener", "공용 IP의 수신기: 인터넷에서", "The listeners on its public address let the internet reach", &ports, groups);
    Some(if ports.is_empty() { Vec::new() } else { vec![told] })
}

fn container_app(row: &Value, rows: &Rows<'_>) -> Option<Vec<Opening>> {
    let ingress = "/properties/configuration/ingress";
    row.pointer("/properties/configuration")?;
    if row.pointer(&format!("{ingress}/external")).and_then(Value::as_bool) != Some(true) {
        return Some(Vec::new());
    }
    // One allowed range shuts every other address out.
    let mut allowed = list(row, &format!("{ingress}/ipSecurityRestrictions")).iter().filter(|rule| is(rule, "/action", "allow")).peekable();
    if allowed.peek().is_some() && !allowed.any(|rule| is_internet_open_nsg_prefix(text(rule, "/ipAddressRange"))) {
        return Some(Vec::new());
    }
    let environment = ["/properties/managedEnvironmentId", "/properties/environmentId"].iter().map(|path| id_at(row, path)).find(|id| !id.is_empty())?;
    let environment = rows.get(&environment)?;
    if environment.pointer("/properties/vnetConfiguration/internal").and_then(Value::as_bool) == Some(true)
        || is(environment, "/properties/publicNetworkAccess", "disabled")
    {
        return Some(Vec::new());
    }
    let own = row.pointer(&format!("{ingress}/exposedPort")).and_then(Value::as_u64).and_then(|port| u16::try_from(port).ok());
    let port = own.filter(|port| *port > 0 && is(row, &format!("{ingress}/transport"), "tcp")).unwrap_or(443);
    let ports = Ports { tcp: vec![(port, port)], udp: Vec::new() };
    Some(vec![opening("ingress", "외부 수신이 켜져 있어 인터넷에서", "External ingress lets the internet reach", &ports, Vec::new())])
}

fn cluster(row: &Value) -> Option<Vec<Opening>> {
    let access = "/properties/apiServerAccessProfile";
    row.pointer("/properties/provisioningState")?;
    let is_private = row.pointer(&format!("{access}/enablePrivateCluster")).and_then(Value::as_bool) == Some(true);
    let ranges = list(row, &format!("{access}/authorizedIPRanges"));
    let is_limited = !ranges.is_empty() && !ranges.iter().filter_map(Value::as_str).any(is_internet_open_nsg_prefix);
    if is_private || is_limited || is(row, "/properties/publicNetworkAccess", "disabled") {
        return Some(Vec::new());
    }
    let ports = Ports { tcp: vec![(443, 443)], udp: Vec::new() };
    Some(vec![opening("api server", "클러스터 관리 주소에 IP 제한이 없어 인터넷에서", "The API server has no address limit and lets the internet reach", &ports, Vec::new())])
}

const ANY_NETWORK: (&str, &str) = (
    "모든 네트워크에서 접근할 수 있습니다. 데이터를 읽으려면 로그인이나 키가 필요합니다",
    "Every network can reach it. Reading data still needs a sign-in or a key",
);

/// A data service with one switch for public access and one list of allowed addresses.
fn data_service(row: &Value, limits: &[&str], is_default_open: bool) -> Option<Vec<Opening>> {
    let public = text(row, "/properties/publicNetworkAccess").to_ascii_lowercase();
    match public.as_str() {
        "enabled" => {}
        "" if is_default_open => {}
        "" => return None,
        _ => return Some(Vec::new()),
    }
    let is_limited = limits.iter().any(|path| match row.pointer(path) {
        Some(Value::Array(addresses)) => !addresses.is_empty(),
        Some(Value::Bool(is_on)) => *is_on,
        Some(Value::String(action)) => action.eq_ignore_ascii_case("deny"),
        _ => false,
    });
    Some(if is_limited { Vec::new() } else { vec![reachable("network", ANY_NETWORK.0, ANY_NETWORK.1)] })
}

fn storage(row: &Value) -> Option<Vec<Opening>> {
    row.pointer("/properties/networkAcls/defaultAction")?;
    let mut open = data_service(row, &["/properties/networkAcls/defaultAction"], true)?;
    if !open.is_empty() && row.pointer("/properties/allowBlobPublicAccess").and_then(Value::as_bool) == Some(true) {
        open.push(reachable(
            "anonymous",
            "컨테이너를 공개로 설정하면 로그인 없이 읽을 수 있습니다",
            "A container that is set to public can be read without a sign-in",
        ));
    }
    Some(open)
}

fn registry(row: &Value) -> Option<Vec<Opening>> {
    let mut open = data_service(row, &["/properties/networkRuleSet/defaultAction"], false)?;
    if !open.is_empty() && row.pointer("/properties/anonymousPullEnabled").and_then(Value::as_bool) == Some(true) {
        open.push(reachable("anonymous", "로그인 없이 이미지를 내려받을 수 있습니다", "Images can be pulled without a sign-in"));
    }
    Some(open)
}

/// The content of a disk leaves Azure only through an active export link.
fn disk(row: &Value) -> Option<Vec<Opening>> {
    let state = text(row, "/properties/diskState").to_ascii_lowercase();
    if state.is_empty() {
        return None;
    }
    let is_open = state.starts_with("activesas")
        && is(row, "/properties/networkAccessPolicy", "allowall")
        && !is(row, "/properties/publicNetworkAccess", "disabled");
    let told = reachable(
        "export",
        "내보내기 링크가 켜져 있어 링크를 아는 사람은 어디서나 내려받을 수 있습니다",
        "An export link is active, and anyone who has the link can download it from anywhere",
    );
    Some(if is_open { vec![told] } else { Vec::new() })
}

/// The ways in from the internet, none when it is shut, and `None` when this cannot be judged. Kinds
/// whose firewall rules are not part of the read, such as SQL servers, are never called open here.
pub(super) fn openings(row: &Value, rows: &Rows<'_>) -> Option<Vec<Opening>> {
    row.get("properties")?.as_object().filter(|fields| !fields.is_empty())?;
    match text(row, "/type").to_ascii_lowercase().as_str() {
        "microsoft.network/networksecuritygroups" => network_group(row),
        "microsoft.network/publicipaddresses" => public_address(row, rows),
        "microsoft.network/azurefirewalls" => {
            let sets = list(row, "/properties/natRuleCollections").iter();
            Some(firewall_rules(sets.flat_map(|set| list(set, "/properties/rules")), "/protocols"))
        }
        "microsoft.network/firewallpolicies/rulecollectiongroups" => {
            let sets = list(row, "/properties/ruleCollections").iter();
            let sets = sets.filter(|set| is(set, "/ruleCollectionType", "FirewallPolicyNatRuleCollection"));
            Some(firewall_rules(sets.flat_map(|set| list(set, "/rules")), "/ipProtocols"))
        }
        "microsoft.network/applicationgateways" => application_gateway(row, rows),
        "microsoft.app/containerapps" => container_app(row, rows),
        "microsoft.containerservice/managedclusters" => cluster(row),
        "microsoft.storage/storageaccounts" => storage(row),
        "microsoft.containerregistry/registries" => registry(row),
        "microsoft.keyvault/vaults" | "microsoft.cognitiveservices/accounts" => {
            data_service(row, &["/properties/networkAcls/defaultAction"], true)
        }
        "microsoft.documentdb/databaseaccounts" => {
            data_service(row, &["/properties/ipRules", "/properties/isVirtualNetworkFilterEnabled"], true)
        }
        "microsoft.search/searchservices" => data_service(row, &["/properties/networkRuleSet/ipRules"], false),
        "microsoft.eventgrid/topics" | "microsoft.eventgrid/domains" | "microsoft.eventgrid/namespaces" => {
            data_service(row, &["/properties/inboundIpRules"], false)
        }
        "microsoft.compute/disks" | "microsoft.compute/snapshots" => disk(row),
        _ => None,
    }
}

#[cfg(test)]
#[path = "public_exposure_tests.rs"]
mod tests;
