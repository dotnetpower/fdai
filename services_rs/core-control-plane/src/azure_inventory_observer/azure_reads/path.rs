// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether one resource can reach another over the network, step by step: power, the rules on the way out, the
//! route, the peering, the rules on the way in, and for a private endpoint the name.
//!
//! The steps are worked out from the stored configuration in Azure. When both the address and a running VM
//! are known, Network Watcher of Azure gives its own verdict beside it, and where the two differ Azure is
//! right. Network Watcher needs a role that could also change networks, so FDAI does not hold it: a person
//! can lend their own right for the one question.

use super::*;
use std::net::Ipv4Addr;

const NETWORK_API: &str = "2024-05-01";
/// Stands for the Internet in a question to Azure, which wants one address.
const SOME_PUBLIC: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
/// Network Watcher answers after two to six seconds.
const VERDICT_DEADLINE: Duration = Duration::from_secs(11);
/// All of the read ends before its own deadline, so a slow verdict never costs the result that is there already.
const ALL_DEADLINE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Addr {
    Ip(Ipv4Addr),
    /// Some address on the Internet.
    Public,
}

impl Addr {
    fn is_private(self) -> bool {
        // 100.64.0.0/10 is for carriers, and no address of the Internet either.
        matches!(self, Self::Ip(ip) if ip.is_private() || ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
    }
    fn is_in(self, cidr: &str) -> Option<bool> {
        let whole = if cidr.contains('/') { cidr.to_string() } else { format!("{cidr}/32") };
        let (first, last) = block(&whole)?;
        match self {
            Self::Ip(ip) => Some((first..=last).contains(&u32::from(ip))),
            Self::Public => (first == 0 && last == u32::MAX).then_some(true),
        }
    }
}

impl std::fmt::Display for Addr {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ip(ip) => ip.fmt(out),
            Self::Public => out.write_str("the Internet"),
        }
    }
}

/// One end of the way.
#[derive(Clone, Debug, Default)]
struct End {
    label: String,
    id: String,
    address: Option<Addr>,
    /// The interface with its rules, when the end has one of its own.
    card: Value,
    subnet: String,
    vm: String,
    power: String,
    region: String,
    /// The private endpoint that stands for a service of Azure.
    endpoint: String,
    /// Why the service takes no connection over its public address.
    shut: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Open,
    Blocked,
    Unknown,
}

#[derive(Debug)]
struct Step {
    of: &'static str,
    is: Is,
    why: String,
}

fn low(value: &Value) -> String {
    value.as_str().unwrap_or("").to_ascii_lowercase()
}

fn list_of(own: &Value, one: &str, many: &str) -> Vec<String> {
    own[one].as_str().into_iter().chain(own[many].as_array().into_iter().flatten().filter_map(Value::as_str)).filter(|t| !t.is_empty()).map(String::from).collect()
}

fn network_of(subnet: &str) -> &str {
    subnet.split("/subnets/").next().unwrap_or("")
}

/// `name` or `network/subnet`.
fn short(id: &str) -> String {
    if id.contains("/subnets/") { format!("{}/{}", last_part(network_of(id)), last_part(id)) } else { last_part(id).to_string() }
}

/// What counts as the own network for a rule: its ranges, those of its peers, and those of its routes.
struct Inside {
    ranges: Vec<String>,
    has_default_route: bool,
    has_gateway: bool,
}

impl Inside {
    fn has(&self, address: Addr) -> Option<bool> {
        if self.ranges.iter().any(|range| address.is_in(range) == Some(true)) {
            return Some(true);
        }
        // A range behind a gateway belongs to it too, and so can a default route.
        (!self.has_default_route && !(self.has_gateway && address.is_private())).then_some(false)
    }
}

/// Whether one side of a rule is meant. `None` means that it cannot be told from the configuration.
fn side(rule: &Value, which: &str, address: Addr, card: &Value, inside: &Inside) -> Option<bool> {
    let groups: Vec<String> = rule[format!("{which}ApplicationSecurityGroups")].as_array().into_iter().flatten().map(|g| low(&g["id"])).collect();
    if !groups.is_empty() {
        let own: Vec<String> = parts_of(card).flat_map(|part| part["properties"]["applicationSecurityGroups"].as_array().into_iter().flatten()).map(|g| low(&g["id"])).collect();
        return Some(groups.iter().any(|group| own.contains(group)));
    }
    let mut known = true;
    for prefix in list_of(rule, &format!("{which}AddressPrefix"), &format!("{which}AddressPrefixes")) {
        let meant = match prefix.to_ascii_lowercase().as_str() {
            "*" | "any" => Some(true),
            "virtualnetwork" => inside.has(address),
            "internet" => inside.has(address).map(|own| !own && !address.is_private()),
            "azureloadbalancer" => Some(false),
            // A tag of a service holds only public addresses.
            tag if tag.starts_with(char::is_alphabetic) => address.is_private().then_some(false),
            cidr if cidr.contains(':') => Some(false),
            cidr => address.is_in(cidr),
        };
        match meant {
            Some(true) => return Some(true),
            Some(false) => {}
            None => known = false,
        }
    }
    known.then_some(false)
}

fn parts_of(card: &Value) -> impl Iterator<Item = &Value> {
    card["ipConfigurations"].as_array().into_iter().flatten()
}

fn holds_port(rule: &Value, port: u16) -> bool {
    list_of(rule, "destinationPortRange", "destinationPortRanges").iter().any(|range| match range.split_once('-') {
        Some((from, to)) => from.trim().parse().is_ok_and(|from: u16| from <= port) && to.trim().parse().is_ok_and(|to: u16| port <= to),
        None => range == "*" || range.parse() == Ok(port),
    })
}

struct Asked<'a> {
    from: (Addr, &'a Value),
    to: (Addr, &'a Value),
    port: u16,
    protocol: &'a str,
    inbound: bool,
}

/// The rule of one NSG that decides, by priority.
fn decided(nsg: &Value, asked: &Asked<'_>, inside: &Inside) -> (Is, String) {
    let direction = if asked.inbound { "inbound" } else { "outbound" };
    let mut rules: Vec<&Value> = ["securityRules", "defaultSecurityRules"].iter().flat_map(|key| nsg["properties"][*key].as_array().into_iter().flatten()).filter(|rule| low(&rule["properties"]["direction"]) == direction).collect();
    rules.sort_by_key(|rule| rule["properties"]["priority"].as_i64().unwrap_or(i64::MAX));
    let mut open: Vec<(Is, String)> = Vec::new();
    for rule in rules {
        let own = &rule["properties"];
        let protocol = low(&own["protocol"]);
        if !holds_port(own, asked.port) || protocol != "*" && protocol != asked.protocol {
            continue;
        }
        let of = [side(own, "source", asked.from.0, asked.from.1, inside), side(own, "destination", asked.to.0, asked.to.1, inside)];
        if of.contains(&Some(false)) {
            continue;
        }
        let is = if low(&own["access"]) == "allow" { Is::Open } else { Is::Blocked };
        let name = format!("rule {} ({}, {})", rule["name"].as_str().unwrap_or(""), own["priority"], own["access"].as_str().unwrap_or(""));
        let from_any_port = list_of(own, "sourcePortRange", "sourcePortRanges").iter().any(|range| range == "*");
        if of.contains(&None) || !from_any_port {
            open.push((is, name));
            continue;
        }
        // A rule that may apply before this one only matters when it says the opposite.
        return match open.iter().find(|(earlier, _)| *earlier != is) {
            Some((_, earlier)) => (Is::Unknown, format!("{earlier} may apply before {name}, and the configuration does not tell")),
            None => (is, name),
        };
    }
    (Is::Unknown, String::from("no rule decides"))
}

/// Networks, NSGs and route tables that the way touches.
#[derive(Default)]
struct Net {
    networks: Vec<Value>,
    groups: Vec<Value>,
    tables: Vec<Value>,
}

impl Net {
    fn network(&self, id: &str) -> Option<&Value> {
        self.networks.iter().find(|row| !id.is_empty() && low(&row["id"]) == id)
    }

    fn subnet(&self, id: &str) -> Value {
        let rows = self.network(network_of(id)).and_then(|row| row["subnets"].as_array());
        rows.into_iter().flatten().find(|one| low(&one["id"]) == id).map(|one| one["properties"].clone()).unwrap_or_default()
    }

    fn peering<'a>(&'a self, from: &str, to: &str) -> Option<&'a Value> {
        self.network(from)?["peerings"].as_array()?.iter().map(|one| &one["properties"]).find(|one| low(&one["remoteVirtualNetwork"]["id"]) == to)
    }

    fn routes(&self, subnet: &str) -> Vec<&Value> {
        let table = low(&self.subnet(subnet)["routeTable"]["id"]);
        let rows = self.tables.iter().filter(|row| !table.is_empty() && low(&row["id"]) == table);
        rows.flat_map(|row| row["properties"]["routes"].as_array().into_iter().flatten()).collect()
    }

    fn ranges(&self, network: &str) -> Vec<String> {
        strings(self.network(network).unwrap_or(&Value::Null), "spaces").into_iter().map(String::from).collect()
    }

    fn inside(&self, subnet: &str) -> Inside {
        let network = network_of(subnet);
        let peers = self.network(network).and_then(|row| row["peerings"].as_array()).into_iter().flatten().filter(|one| low(&one["properties"]["peeringState"]) == "connected");
        let of_peer = |one: &Value| ["remoteAddressSpace", "remoteVirtualNetworkAddressSpace"].iter().flat_map(|key| strings(&one["properties"][*key], "addressPrefixes").into_iter().map(String::from).collect::<Vec<_>>()).collect::<Vec<_>>();
        let (all, own): (Vec<String>, Vec<String>) = self.routes(subnet).into_iter().filter_map(|route| route["properties"]["addressPrefix"].as_str().map(String::from)).partition(|prefix| prefix.ends_with("/0"));
        Inside { ranges: self.ranges(network).into_iter().chain(peers.flat_map(of_peer)).chain(own).collect(), has_default_route: !all.is_empty(), has_gateway: self.has_gateway(network) }
    }

    /// The rules of the interface and of its subnet, in the order in which the traffic meets them.
    fn filters(&self, end: &End, asked: &Asked<'_>, inside: &Inside) -> Vec<Step> {
        let of = if asked.inbound { "rules on the way in" } else { "rules on the way out" };
        let mut all = vec![(low(&end.card["networkSecurityGroup"]["id"]), format!("the interface of {}", end.label))];
        if !end.subnet.is_empty() {
            all.push((low(&self.subnet(&end.subnet)["networkSecurityGroup"]["id"]), format!("subnet {}", short(&end.subnet))));
        }
        if asked.inbound {
            all.reverse();
        }
        all.retain(|(id, _)| !id.is_empty());
        if all.is_empty() {
            return vec![Step { of, is: Is::Open, why: format!("no NSG on {} or its subnet", end.label) }];
        }
        all.into_iter().map(|(id, place)| match self.groups.iter().find(|row| low(&row["id"]) == id) {
            Some(nsg) => {
                let (is, why) = decided(nsg, asked, inside);
                Step { of, is, why: format!("NSG {} on {place}: {why}", last_part(&id)) }
            }
            None => Step { of, is: Is::Unknown, why: format!("NSG {} on {place} could not be read", last_part(&id)) },
        }).collect()
    }

    /// The route that the traffic of a subnet takes: its kind, the address of the next hop, and its words.
    fn route(&self, subnet: &str, to: Addr, to_endpoint: bool) -> (String, String, String) {
        let network = network_of(subnet);
        let mut all: Vec<(u32, u8, String, String, String)> = Vec::new();
        let bits = |cidr: &str| cidr.split_once('/').and_then(|(_, bits)| bits.parse().ok()).unwrap_or(32);
        for route in self.routes(subnet) {
            let own = &route["properties"];
            let prefix = own["addressPrefix"].as_str().unwrap_or("");
            if to.is_in(prefix) == Some(true) {
                let hop = own["nextHopIpAddress"].as_str().unwrap_or("").to_string();
                all.push((bits(prefix), 1, own["nextHopType"].as_str().unwrap_or("").to_string(), hop, format!("route {} ({prefix}) of the route table", route["name"].as_str().unwrap_or(""))));
            }
        }
        let mut of_azure: Vec<(u32, u8, String, String, String)> = Vec::new();
        let mut system = |ranges: Vec<String>, kind: &str, what: String| {
            of_azure.extend(ranges.iter().filter(|range| to.is_in(range) == Some(true)).map(|range| (bits(range), 0, kind.to_string(), String::new(), format!("{what} ({range})"))));
        };
        system(self.ranges(network), "VnetLocal", String::from("the own network"));
        for peering in self.network(network).and_then(|row| row["peerings"].as_array()).into_iter().flatten() {
            let (own, remote) = (&peering["properties"], low(&peering["properties"]["remoteVirtualNetwork"]["id"]));
            if low(&own["peeringState"]) == "connected" && own["allowVirtualNetworkAccess"] != false {
                let mut ranges = self.ranges(&remote);
                if ranges.is_empty() {
                    ranges = strings(&own["remoteAddressSpace"], "addressPrefixes").into_iter().map(String::from).collect();
                }
                system(ranges, "VNetPeering", format!("the peering with {}", last_part(&remote)));
            }
        }
        system(vec!["0.0.0.0/0".into()], "Internet", String::from("the default of Azure"));
        system(["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "100.64.0.0/10"].map(String::from).to_vec(), "None", String::from("the default of Azure for private addresses"));
        let is_near = of_azure.iter().any(|(_, _, kind, ..)| kind == "VnetLocal" || kind == "VNetPeering");
        all.extend(of_azure);
        if let (true, true, Addr::Ip(_)) = (to_endpoint, is_near, to) {
            all.push((32, 0, String::from("InterfaceEndpoint"), String::new(), String::from("the private endpoint")));
        }
        all.sort_by_key(|(bits, own, ..)| std::cmp::Reverse((*bits, *own)));
        all.into_iter().next().map_or_else(|| (String::new(), String::new(), String::from("no route")), |(_, _, kind, hop, words)| (kind, hop, words))
    }

    fn has_gateway(&self, network: &str) -> bool {
        let Some(row) = self.network(network) else { return false };
        let own = row["subnets"].as_array().into_iter().flatten().any(|one| one["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case("GatewaySubnet")));
        own || row["peerings"].as_array().into_iter().flatten().any(|one| one["properties"]["useRemoteGateways"] == true)
    }
}

/// What holds the address of a next hop.
#[derive(Default)]
struct Hop {
    name: String,
    /// Azure Firewall, a load balancer, or a VM with its power state.
    machines: Vec<(String, String)>,
    network: String,
}

fn route_steps(net: &Net, from: &End, to: &End, address: Addr, hop: Option<&Hop>) -> Vec<Step> {
    let of = "route";
    if from.subnet.is_empty() {
        return Vec::new();
    }
    let (kind, next, words) = net.route(&from.subnet, address, !to.endpoint.is_empty());
    let mut steps = Vec::new();
    let mut add = |of, is, why| steps.push(Step { of, is, why });
    match kind.to_ascii_lowercase().as_str() {
        "none" if words.starts_with("the default") => {
            let (own, other) = (network_of(&from.subnet), network_of(&to.subnet));
            match net.peering(own, other) {
                Some(peering) => add("peering", Is::Blocked, format!("the peering from {} to {} is {} (access to the network: {})", last_part(own), last_part(other), peering["peeringState"].as_str().unwrap_or("unknown"), peering["allowVirtualNetworkAccess"] != false)),
                None if net.has_gateway(own) => add(of, Is::Unknown, format!("{address} is in no known network. A route learned from the gateway may lead there, and only Azure knows it")),
                None => add(of, Is::Blocked, format!("nothing leads from {} to {address}: no peering{} and no route", last_part(own), if other.is_empty() { String::new() } else { format!(" with {}", last_part(other)) })),
            }
        }
        "none" => add(of, Is::Blocked, format!("{words} drops the traffic (next hop None)")),
        "virtualappliance" => {
            let Some(hop) = hop.filter(|hop| !hop.name.is_empty()) else {
                add(of, Is::Unknown, format!("{words} sends it to {next}, and nothing in the observed subscriptions holds this address"));
                return steps;
            };
            let off = !hop.machines.is_empty() && !hop.machines.iter().any(|(_, power)| power.eq_ignore_ascii_case("PowerState/running"));
            let machines = hop.machines.iter().map(|(name, power)| format!(", VM {name} is {power}")).collect::<String>();
            add(of, if off { Is::Blocked } else { Is::Open }, format!("{words} sends it to {next}, which is {}{machines}", hop.name));
            add("rules of the appliance", Is::Unknown, format!("{} filters the traffic with rules of its own, which are not read here", hop.name));
            let other = network_of(&to.subnet);
            if !other.is_empty() && !hop.network.is_empty() && other != hop.network {
                let peering = net.peering(&hop.network, other);
                let state = peering.map_or("missing", |own| own["peeringState"].as_str().unwrap_or("unknown"));
                let is = if state.eq_ignore_ascii_case("connected") { Is::Open } else if peering.is_some() { Is::Blocked } else { Is::Unknown };
                add("peering", is, format!("from {} to {}: {state}", last_part(&hop.network), last_part(other)));
            }
        }
        "internet" if address.is_private() => add(of, Is::Blocked, format!("{words} sends the private address {address} to the Internet")),
        "" => add(of, Is::Unknown, String::from("the network of the source could not be read")),
        "vnetpeering" => {
            let (own, other) = (network_of(&from.subnet), network_of(&to.subnet));
            let back = net.network(other).map(|_| net.peering(other, own).map_or("missing", |one| one["peeringState"].as_str().unwrap_or("unknown")));
            let is = if back.is_none_or(|state| state.eq_ignore_ascii_case("connected")) { Is::Open } else { Is::Blocked };
            add("peering", is, format!("{words} is connected{}", back.map_or(String::new(), |state| format!(", and the way back is {state}"))));
        }
        _ => add(of, Is::Open, format!("{words}, next hop {kind}")),
    }
    steps
}

/// Every step of the way, in order.
fn steps_of(net: &Net, from: &End, to: &End, port: u16, protocol: &str, hop: Option<&Hop>) -> Vec<Step> {
    let mut steps = Vec::new();
    for end in [from, to] {
        if !end.vm.is_empty() {
            let runs = end.power.eq_ignore_ascii_case("PowerState/running");
            let is = if runs { Is::Open } else if end.power.is_empty() { Is::Unknown } else { Is::Blocked };
            steps.push(Step { of: "power", is, why: format!("VM {} is {}", end.label, if end.power.is_empty() { "in an unknown state" } else { &end.power }) });
        }
    }
    let (Some(source), Some(target)) = (from.address, to.address) else {
        let missing = if from.address.is_none() { from } else { to };
        steps.push(Step { of: "address", is: Is::Unknown, why: format!("the address of {} is not known", missing.label) });
        return steps;
    };
    let inside = |end: &End| if end.subnet.is_empty() { Inside { ranges: Vec::new(), has_default_route: false, has_gateway: false } } else { net.inside(&end.subnet) };
    let asked = |inbound| Asked { from: (source, &from.card), to: (target, &to.card), port, protocol, inbound };
    if source != Addr::Public && !from.subnet.is_empty() {
        steps.extend(net.filters(from, &asked(false), &inside(from)));
    }
    if source == Addr::Public && !to.subnet.is_empty() {
        let own = parts_of(&to.card).any(|part| part["properties"]["publicIPAddress"]["id"].is_string());
        let behind = parts_of(&to.card).any(|part| ["loadBalancerBackendAddressPools", "applicationGatewayBackendAddressPools"].iter().any(|key| part["properties"][*key].as_array().is_some_and(|pools| !pools.is_empty())));
        let (is, why) = if own { (Is::Open, "has a public address") } else if behind { (Is::Unknown, "has no public address of its own, but is behind a load balancer or gateway") } else { (Is::Blocked, "has no public address") };
        steps.push(Step { of: "public address", is, why: format!("{} {why}", to.label) });
    } else {
        steps.extend(route_steps(net, from, to, target, hop));
    }
    if let Some(why) = to.shut.filter(|_| to.endpoint.is_empty()) {
        steps.push(Step { of: "way into the service", is: Is::Blocked, why: format!("{}: {why}", to.label) });
    }
    if !to.subnet.is_empty() {
        let policies = low(&net.subnet(&to.subnet)["privateEndpointNetworkPolicies"]);
        if !to.endpoint.is_empty() && !["enabled", "networksecuritygroupenabled"].contains(&policies.as_str()) {
            steps.push(Step { of: "rules on the way in", is: Is::Open, why: format!("subnet {} does not apply its NSG to private endpoints", short(&to.subnet)) });
        } else {
            steps.extend(net.filters(to, &asked(true), &inside(to)));
        }
    }
    steps
}

/// What the name of a service leads to: the record of its private zone, and whether the source sees that zone.
fn name_steps(configs: &[Value], linked: &[String], own_dns: &[&str], from: &End, to: &End) -> Vec<Step> {
    let of = "name";
    let network = network_of(&from.subnet);
    if configs.is_empty() {
        return vec![Step { of, is: Is::Unknown, why: format!("private endpoint {} writes no record into a private DNS zone, so the name may still lead to the public address", last_part(&to.endpoint)) }];
    }
    let mut steps = Vec::new();
    for config in configs {
        let own = &config["properties"];
        let zone = low(&own["privateDnsZoneId"]);
        for record in own["recordSets"].as_array().into_iter().flatten() {
            let addresses = strings(record, "ipAddresses");
            let fits = to.address.is_some_and(|address| addresses.contains(&address.to_string().as_str()));
            let name = record["fqdn"].as_str().unwrap_or("");
            // An endpoint with several names has an address for each.
            let is = if fits || addresses.iter().all(|a| a.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_private())) && !addresses.is_empty() { Is::Open } else { Is::Blocked };
            steps.push(Step { of, is, why: format!("{name} leads to {}", if addresses.is_empty() { String::from("nothing") } else { addresses.join(", ") }) });
        }
        if network.is_empty() {
            continue;
        }
        let seen = linked.iter().any(|link| *link == format!("{zone}|{network}"));
        let (is, why) = if seen {
            (Is::Open, format!("zone {} is linked to {}", last_part(&zone), last_part(network)))
        } else if own_dns.is_empty() {
            (Is::Blocked, format!("zone {} is not linked to {}, so the name leads to the public address there", last_part(&zone), last_part(network)))
        } else {
            (Is::Unknown, format!("zone {} is not linked to {}, which asks its own DNS servers {}", last_part(&zone), last_part(network), own_dns.join(", ")))
        };
        steps.push(Step { of, is, why });
    }
    steps
}

fn step_lines(steps: &[Step], from: &End, to: &End, port: u16, protocol: &str) -> Vec<String> {
    let what = format!("{} ({}) to {} ({}), {protocol} port {port}", from.label, from.address.map_or_else(|| String::from("address unknown"), |a| a.to_string()), to.label, to.address.map_or_else(|| String::from("address unknown"), |a| a.to_string()));
    let blocked: Vec<String> = steps.iter().filter(|step| step.is == Is::Blocked).map(|step| format!("{}: {}", step.of, step.why)).collect();
    let unknown: Vec<&str> = steps.iter().filter(|step| step.is == Is::Unknown).map(|step| step.of).collect();
    let verdict = if !blocked.is_empty() {
        format!("BLOCKED by {}", blocked.join(" AND by "))
    } else if unknown.is_empty() {
        String::from("NOT BLOCKED by the network configuration. Whether something listens there is not tested")
    } else {
        format!("NO BLOCK FOUND, but not known: {}", unknown.join(", "))
    };
    let words = |is| match is { Is::Open => "open", Is::Blocked => "BLOCKED", Is::Unknown => "not known" };
    std::iter::once(format!("{what}: {verdict}")).chain(steps.iter().enumerate().map(|(at, step)| format!("step {} | {} | {} | {}", at + 1, step.of, words(step.is), step.why))).collect()
}

/// The names in a step for the drawing, without the sentence around them: which NSG, which rule, which route.
fn names_in(step: &Step) -> String {
    let word = |before: &str| step.why.split_once(before).and_then(|(_, rest)| rest.split([' ', ',', ':']).next()).unwrap_or("").to_string();
    let parts = match step.of {
        "power" => vec![word("VM ")],
        "rules on the way out" | "rules on the way in" => vec![word("NSG "), word("rule ")],
        "route" => vec![if step.why.starts_with("route ") { word("route ") } else { String::new() }],
        _ => Vec::new(),
    };
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The same steps for the drawing under the answer.
fn drawn(steps: &[Step], from: &End, to: &End, port: u16, protocol: &str) -> Value {
    let end = |one: &End| json!({"name": one.label.split(" (").next(), "address": match one.address { Some(Addr::Ip(ip)) => ip.to_string(), _ => String::new() }});
    let word = |is| match is { Is::Open => "open", Is::Blocked => "blocked", Is::Unknown => "unknown" };
    json!({"from": end(from), "to": end(to), "port": port, "protocol": protocol,
        "steps": steps.iter().map(|step| json!({"of": step.of, "is": word(step.is), "names": names_in(step)})).collect::<Vec<_>>()})
}

/// Two networks with the same range cannot reach each other: the source looks for the address at home.
fn shared_range(net: &Net, from: &End, to: &End) -> Option<Step> {
    let address = to.address.filter(|address| matches!(address, Addr::Ip(_)))?;
    let (home, away) = (network_of(&from.subnet), network_of(&to.subnet));
    if home.is_empty() || away.is_empty() || home == away {
        return None;
    }
    let range = strings(net.network(home)?, "spaces").into_iter().find(|range| address.is_in(range) == Some(true))?;
    Some(Step { of: "address ranges", is: Is::Blocked, why: format!("the address of the target also belongs to the source's own network {} ({range}), so traffic never leaves it; networks with the same range cannot be connected, one of them needs another range", last_part(home)) })
}

/// A verdict of Network Watcher beside the one that was worked out here. Azure has the last word.
fn settled(steps: &mut Vec<Step>, of: &'static str, direction: &str, answer: &Value) -> String {
    let access = answer["access"].as_str().unwrap_or("unknown");
    let rule = last_part(answer["ruleName"].as_str().unwrap_or("unknown")).to_string();
    let is = match access { "Allow" => Is::Open, "Deny" => Is::Blocked, _ => Is::Unknown };
    let own = |steps: &[Step], what| steps.iter().any(|step| step.of == of && step.is == what);
    let here = if own(steps, Is::Blocked) { Is::Blocked } else if own(steps, Is::Unknown) { Is::Unknown } else { Is::Open };
    let note = if here == is { "the same as worked out here" } else if here == Is::Unknown { "which settles what the configuration did not tell" } else { "NOT the same as worked out here, and Azure is right" };
    if here != is && is != Is::Unknown {
        // The step that differs must not decide any more.
        steps.iter_mut().filter(|step| step.of == of && step.is != Is::Open).for_each(|step| step.is = Is::Open);
        let at = steps.iter().rposition(|step| step.of == of).map_or(steps.len(), |at| at + 1);
        steps.insert(at, Step { of, is, why: format!("Azure Network Watcher says {access} by rule {rule}") });
    }
    format!("Azure Network Watcher, {direction}: {access} by rule {rule}, {note}")
}

impl Reader<'_> {
    pub(super) async fn rows_by_id(&self, ids: &[String], fields: &str) -> Result<Vec<Value>, String> {
        let ids: BTreeSet<String> = ids.iter().filter(|id| id.starts_with('/') && !id.contains('\'')).map(|id| format!("'{}'", id.to_ascii_lowercase())).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.fixed(&format!("resources | where tolower(id) in ({}) | project {fields}", ids.into_iter().collect::<Vec<_>>().join(", "))).await
    }

    /// An action of the network that only answers a question. Azure accepts it first and answers later.
    pub(super) async fn ask_later(&self, action: &str, body: Option<Value>) -> Result<Value, String> {
        let url = format!("{}{action}?api-version={NETWORK_API}", self.base);
        let (answer, later) = send_arm_json_later(Method::POST, &url, self.token, body).await?;
        let Some(later) = later else { return Ok(answer) };
        let url = validate_arm_next_link(&later, self.base.starts_with("http://"))?;
        for _ in 0..14 {
            tokio::time::sleep(Duration::from_millis(1_200)).await;
            let (answer, later) = send_arm_json_later(Method::GET, &url, self.token, None).await?;
            if later.is_none() && answer.is_object() {
                return Ok(answer);
            }
        }
        Err(String::from("no answer in time"))
    }

    async fn end_of(&self, asked: &str) -> Result<End, String> {
        if asked.eq_ignore_ascii_case("internet") {
            return Ok(End { label: String::from("the Internet"), address: Some(Addr::Public), ..End::default() });
        }
        if let Ok(ip) = asked.parse::<Ipv4Addr>() {
            let cards = self.fixed(&format!(
                "resources | where type =~ 'microsoft.network/networkinterfaces' | where tostring(properties.ipConfigurations) has '\"{ip}\"' | project id = tolower(id), name, location, properties"
            )).await?;
            let mut end = End { label: ip.to_string(), address: Some(Addr::Ip(ip)), ..End::default() };
            if let [card] = cards.as_slice() {
                self.with_card(&mut end, card).await?;
                end.address = Some(Addr::Ip(ip));
            }
            return Ok(end);
        }
        if asked.to_ascii_lowercase().contains("/subnets/") {
            return Ok(End { label: format!("subnet {}", short(asked)), subnet: asked.to_ascii_lowercase(), id: asked.to_ascii_lowercase(), ..End::default() });
        }
        let id = the_one(asked, self.real_ids(&[asked]).await)?;
        checked_read(&json!({"kind": "diagnose", "target": id}), self.scope)?;
        let row = self.rows_by_id(std::slice::from_ref(&id), "id = tolower(id), name, type = tolower(type), location, properties").await?.into_iter().next().ok_or_else(|| format!("{asked} was not found"))?;
        let own = &row["properties"];
        let mut end = End { label: row["name"].as_str().unwrap_or(asked).to_string(), id: low(&row["id"]), region: low(&row["location"]), ..End::default() };
        match row["type"].as_str().unwrap_or("") {
            "microsoft.network/networkinterfaces" => self.with_card(&mut end, &row).await?,
            "microsoft.compute/virtualmachines" => {
                let cards: Vec<&Value> = own["networkProfile"]["networkInterfaces"].as_array().into_iter().flatten().collect();
                let card = cards.iter().find(|card| card["properties"]["primary"] == true).or(cards.first()).map(|card| low(&card["id"])).unwrap_or_default();
                if let Some(card) = self.rows_by_id(&[card], "id = tolower(id), name, location, properties").await?.first() {
                    self.with_card(&mut end, card).await?;
                }
            }
            kind => self.with_service(&mut end, kind, own).await?,
        }
        Ok(end)
    }

    /// The private address of a machine, an interface or a load balancer.
    pub(super) async fn address_of(&self, id: &str) -> Result<Option<String>, String> {
        Ok(match self.end_of(id).await?.address {
            Some(Addr::Ip(ip)) => Some(ip.to_string()),
            _ => None,
        })
    }

    async fn with_card(&self, end: &mut End, card: &Value) -> Result<(), String> {
        end.card = card["properties"].clone();
        end.region = low(&card["location"]);
        let parts: Vec<&Value> = parts_of(&end.card).collect();
        if let Some(part) = parts.iter().find(|part| part["properties"]["primary"] == true).or(parts.first()) {
            end.subnet = low(&part["properties"]["subnet"]["id"]);
            end.address = part["properties"]["privateIPAddress"].as_str().and_then(|ip| ip.parse().ok()).map(Addr::Ip);
        }
        end.vm = low(&end.card["virtualMachine"]["id"]);
        if !end.vm.is_empty() {
            let rows = self.rows_by_id(std::slice::from_ref(&end.vm), "name, power = tostring(properties.extended.instanceView.powerState.code)").await?;
            end.power = rows.first().and_then(|row| row["power"].as_str()).unwrap_or("").to_string();
        }
        Ok(())
    }

    /// A service without an interface of its own: its private endpoint, its subnet, or its public address.
    async fn with_service(&self, end: &mut End, kind: &str, own: &Value) -> Result<(), String> {
        let endpoints = if kind == "microsoft.network/privateendpoints" {
            vec![json!({"id": end.id, "properties": own})]
        } else {
            self.fixed(&format!(
                "resources | where type =~ 'microsoft.network/privateendpoints' | where tolower(tostring(properties)) has '\"{}\"' | project id = tolower(id), properties", end.id.replace('\'', "")
            )).await?
        };
        if let Some(endpoint) = endpoints.first() {
            let card = low(&endpoint["properties"]["networkInterfaces"][0]["id"]);
            if let Some(card) = self.rows_by_id(&[card], "id = tolower(id), name, location, properties").await?.first() {
                self.with_card(end, card).await?;
            }
            end.endpoint = low(&endpoint["id"]);
            return Ok(());
        }
        let inner = match own["managedEnvironmentId"].as_str().or(own["environmentId"].as_str()) {
            Some(environment) => self.rows_by_id(&[environment.to_string()], "properties").await?.first().map(|row| row["properties"].clone()).unwrap_or_default(),
            None => own.clone(),
        };
        end.subnet = first_subnet(&inner).unwrap_or_default();
        end.address = first_private_address(&inner).map(Addr::Ip);
        if end.subnet.is_empty() && end.address.is_none() {
            end.address = Some(Addr::Public);
            let closed = [&own["publicNetworkAccess"], &own["network"]["publicNetworkAccess"]].iter().any(|value| low(value) == "disabled");
            let listed = low(&own["networkAcls"]["defaultAction"]) == "deny";
            end.shut = if closed { Some("its public access is off, and it has no private endpoint") } else { None };
            if listed && !closed {
                end.label.push_str(" (only listed networks and addresses may enter)");
            }
        }
        Ok(())
    }

    async fn hop_at(&self, address: &str) -> Hop {
        let Ok(address) = address.parse::<Ipv4Addr>() else {
            return Hop::default();
        };
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the only inserted value is a parsed IPv4 address
        let query = format!(
            "resources | where type in~ ('microsoft.network/networkinterfaces', 'microsoft.network/loadbalancers', 'microsoft.network/azurefirewalls') \
             | mv-expand part = iff(type =~ 'microsoft.network/loadbalancers', properties.frontendIPConfigurations, properties.ipConfigurations) \
             | where tostring(part.properties.privateIPAddress) == '{address}' \
             | project id = tolower(id), name, type = tolower(type), machine = tolower(tostring(properties.virtualMachine.id)), subnet = tolower(tostring(part.properties.subnet.id)), pools = properties.backendAddressPools"
        );
        let rows = self.fixed(&query).await.unwrap_or_default();
        let Some(row) = rows.iter().find(|row| row["type"] != "microsoft.network/networkinterfaces").or(rows.first()) else { return Hop::default() };
        let mut machines = vec![low(&row["machine"])];
        let pools = row["pools"].to_string().to_ascii_lowercase();
        let cards: Vec<String> = pools.split('"').filter(|part| part.contains("/networkinterfaces/")).filter_map(|part| part.split("/ipconfigurations").next().map(String::from)).collect();
        for card in self.rows_by_id(&cards, "machine = tolower(tostring(properties.virtualMachine.id))").await.unwrap_or_default() {
            machines.push(low(&card["machine"]));
        }
        machines.retain(|id| !id.is_empty());
        let states = self.rows_by_id(&machines, "name, power = tostring(properties.extended.instanceView.powerState.code)").await.unwrap_or_default();
        let kind = match row["type"].as_str().unwrap_or("") {
            "microsoft.network/azurefirewalls" => "Azure Firewall",
            "microsoft.network/loadbalancers" => "load balancer",
            _ => "interface",
        };
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
        Hop { name: format!("{kind} {}", text(row, "name")), machines: states.iter().map(|one| (text(one, "name"), text(one, "power"))).collect(), network: network_of(&low(&row["subnet"])).to_string() }
    }

    /// Azure's own verdict for a VM that runs: may it leave, by which route, and may it enter.
    async fn verdicts(&self, from: &End, to: &End, port: u16, protocol: &str, steps: &mut Vec<Step>, watchers: &[Value], within: Duration) -> (Vec<String>, Vec<String>) {
        let ip = |address| match address { Some(Addr::Ip(ip)) => Some(ip), Some(Addr::Public) => Some(SOME_PUBLIC), None => None };
        let (Some(source), Some(target)) = (ip(from.address), ip(to.address)) else { return (Vec::new(), Vec::new()) };
        let runs = |end: &End| !end.vm.is_empty() && end.power.eq_ignore_ascii_case("PowerState/running");
        if !matches!(protocol, "tcp" | "udp") || !runs(from) && !runs(to) {
            return (Vec::new(), Vec::new());
        }
        let watcher = |end: &End| {
            let own = watchers.iter().find(|row| low(&row["location"]) == end.region && end.vm.contains(&format!("/{}/", low(&row["subscriptionId"]))));
            own.and_then(|row| row["id"].as_str())
        };
        let flow = |end: &End, inbound: bool| {
            let (own, other) = if inbound { (target, source) } else { (source, target) };
            let (near, far) = if inbound { (port.to_string(), String::from("50000")) } else { (String::from("50000"), port.to_string()) };
            json!({"targetResourceId": end.vm, "direction": if inbound { "Inbound" } else { "Outbound" }, "protocol": protocol.to_ascii_uppercase(),
                "localIPAddress": own.to_string(), "localPort": near, "remoteIPAddress": other.to_string(), "remotePort": far})
        };
        let ask = |end: &End, action: &'static str, body: Value| {
            let at = if runs(end) { watcher(end).map(String::from) } else { None };
            async move {
                let at = at?;
                Some(tokio::time::timeout(within, self.ask_later(&format!("{at}/{action}"), Some(body))).await.unwrap_or_else(|_| Err(String::from("no answer in time"))))
            }
        };
        let (out, hop, into) = tokio::join!(
            ask(from, "ipFlowVerify", flow(from, false)),
            ask(from, "nextHop", json!({"targetResourceId": from.vm, "sourceIPAddress": source.to_string(), "destinationIPAddress": target.to_string()})),
            ask(to, "ipFlowVerify", flow(to, true))
        );
        let (mut lines, mut notes) = (Vec::new(), Vec::new());
        let mut told = |answer: Option<Result<Value, String>>| match answer? {
            Ok(answer) => Some(answer),
            Err(why) if why.contains("AuthorizationFailed") => {
                notes.push(String::from("the verdict of Azure Network Watcher needs the role Network Contributor, which FDAI does not hold because it could also change networks"));
                None
            }
            Err(why) => {
                notes.push(format!("Azure Network Watcher gave no verdict: {}", plain_error(&why, "").chars().take(160).collect::<String>()));
                None
            }
        };
        lines.extend(told(out).map(|answer| settled(steps, "rules on the way out", "out of the source", &answer)));
        lines.extend(told(hop).map(|answer| {
            let text = |key: &str| last_part(answer[key].as_str().unwrap_or("")).to_string();
            let next = text("nextHopIpAddress");
            format!("Azure Network Watcher, next hop: {}{} ({})", text("nextHopType"), if next.is_empty() { next } else { format!(" {next}") }, text("routeTableId"))
        }));
        lines.extend(told(into).map(|answer| settled(steps, "rules on the way in", "into the target", &answer)));
        notes.sort();
        notes.dedup();
        (lines, notes)
    }

    async fn names_of(&self, from: &End, to: &End, net: &Net) -> Result<Vec<Step>, String> {
        if to.endpoint.is_empty() {
            return Ok(Vec::new());
        }
        let links = self.fixed(
            "resources | where type =~ 'microsoft.network/privatednszones/virtualnetworklinks' \
             | project link = strcat(tolower(tostring(split(id, '/virtualNetworkLinks/', 0)[0])), '|', tolower(tostring(properties.virtualNetwork.id)))",
        );
        let groups = format!("{}/privateDnsZoneGroups?api-version={NETWORK_API}", to.endpoint);
        let (groups, links) = tokio::join!(self.pages(&groups), links);
        let configs: Vec<Value> = groups?.iter().flat_map(|group| group["properties"]["privateDnsZoneConfigs"].as_array().cloned().unwrap_or_default()).collect();
        // Resource Graph keeps the letters of the id, so the type in it is cut without regard to them.
        let links: Vec<String> = links?.iter().map(|row| low(&row["link"])).map(|link| {
            let (zone, network) = link.split_once('|').unwrap_or((&link, ""));
            format!("{}|{network}", zone.split("/virtualnetworklinks/").next().unwrap_or(""))
        }).collect();
        let own_dns = net.network(network_of(&from.subnet)).map(|row| strings(row, "dns")).unwrap_or_default();
        Ok(name_steps(&configs, &links, &own_dns, from, to))
    }

    pub(super) async fn path(&self, read: &Value) -> Result<Found, String> {
        let started = std::time::Instant::now();
        let (port, protocol) = (read["port"].as_u64().and_then(|port| u16::try_from(port).ok()).unwrap_or(443), read["protocol"].as_str().unwrap_or("tcp"));
        let networks = self.fixed(
            "resources | where type =~ 'microsoft.network/virtualnetworks' | project id = tolower(id), name, spaces = properties.addressSpace.addressPrefixes, \
             subnets = properties.subnets, peerings = properties.virtualNetworkPeerings, dns = properties.dhcpOptions.dnsServers | order by id asc",
        );
        let (from, to, networks, watchers) = tokio::join!(
            self.end_of(read["from"].as_str().unwrap_or("")),
            self.end_of(read["to"].as_str().unwrap_or("")),
            networks,
            self.fixed("resources | where type =~ 'microsoft.network/networkwatchers' | project id, location, subscriptionId")
        );
        let (mut from, mut to, watchers) = (from?, to?, watchers.unwrap_or_default());
        let mut net = Net { networks: networks?, ..Net::default() };
        for end in [&mut from, &mut to] {
            // An application has no fixed address in its subnet, so the first usable one stands for all of them.
            if end.address.is_none() && !end.subnet.is_empty() {
                let own = net.subnet(&end.subnet);
                let range = list_of(&own, "addressPrefix", "addressPrefixes").into_iter().find_map(|cidr| block(&cidr));
                end.address = range.map(|(first, _)| Addr::Ip(Ipv4Addr::from(first + 4)));
            }
            // An address without an interface still lies in a subnet when only one network has its range.
            if let (true, Some(address @ Addr::Ip(_))) = (end.subnet.is_empty(), end.address) {
                let subnets = net.networks.iter().flat_map(|row| row["subnets"].as_array().into_iter().flatten());
                let holds: Vec<String> = subnets.filter(|one| list_of(&one["properties"], "addressPrefix", "addressPrefixes").iter().any(|cidr| address.is_in(cidr) == Some(true))).map(|one| low(&one["id"])).collect();
                if let [only] = holds.as_slice() {
                    end.subnet.clone_from(only);
                }
            }
        }
        let wanted: Vec<String> = [&from, &to].iter().flat_map(|end| {
            let subnet = net.subnet(&end.subnet);
            [low(&end.card["networkSecurityGroup"]["id"]), low(&subnet["networkSecurityGroup"]["id"]), low(&subnet["routeTable"]["id"])]
        }).filter(|id| !id.is_empty()).collect();
        let rules = self.rows_by_id(&wanted, "id = tolower(id), name, type = tolower(type), properties").await?;
        (net.tables, net.groups) = rules.into_iter().partition(|row| row["type"] == "microsoft.network/routetables");
        let next = match to.address {
            Some(address) if !from.subnet.is_empty() => net.route(&from.subnet, address, !to.endpoint.is_empty()).1,
            _ => String::new(),
        };
        let (hop, names) = tokio::join!(self.hop_at(&next), self.names_of(&from, &to, &net));
        let mut steps = steps_of(&net, &from, &to, port, protocol, Some(&hop));
        let mut notes = Vec::new();
        match names {
            Ok(more) => steps.extend(more),
            Err(why) => notes.push(format!("the DNS records of the private endpoint were not read: {why}")),
        }
        let twice = shared_range(&net, &from, &to);
        // Azure would answer for the own machine that has the address, which is not the one that was asked about.
        let verdicts = if let Some(step) = twice {
            steps.insert(0, step);
            Vec::new()
        } else {
            let (verdicts, more) = self.verdicts(&from, &to, port, protocol, &mut steps, &watchers, VERDICT_DEADLINE.min(ALL_DEADLINE.saturating_sub(started.elapsed()))).await;
            notes.extend(more);
            verdicts
        };
        if net.networks.iter().any(|row| row["left_out"].is_number()) {
            notes.push(String::from("not every network was read"));
        }
        let mut lines = step_lines(&steps, &from, &to, port, protocol);
        lines.extend(verdicts);
        Ok(Found { total: steps.len(), lines, notes, way: drawn(&steps, &from, &to, port, protocol), ..Found::default() })
    }
}

/// The first subnet that the settings of a service name.
fn first_subnet(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => {
            let text = text.to_ascii_lowercase();
            (text.contains("/virtualnetworks/") && text.contains("/subnets/")).then(|| text.split("/ipconfigurations").next().unwrap_or("").to_string())
        }
        Value::Array(items) => items.iter().find_map(first_subnet),
        Value::Object(fields) => fields.values().find_map(first_subnet),
        _ => None,
    }
}

fn first_private_address(value: &Value) -> Option<Ipv4Addr> {
    match value {
        Value::Array(items) => items.iter().find_map(first_private_address),
        Value::Object(fields) => fields.iter().find_map(|(key, inner)| match inner {
            Value::String(text) if ["privateipaddress", "staticip"].contains(&key.to_ascii_lowercase().as_str()) => text.parse().ok().filter(Ipv4Addr::is_private),
            _ => first_private_address(inner),
        }),
        _ => None,
    }
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
