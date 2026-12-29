//! Reads which ways to the internet exist, which of them are recorded, and what the records show.
//!
//! Original traffic stays in Azure. FDAI keeps one small row per way out, the time at which each
//! network was last recorded, and the alerts.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    ipv4_in_cidr, AzureEgressSample, EgressBypass, EgressEvidence, EgressFlowSample, EgressPath, EgressWatch,
    FirewallThreatSample, MandatoryArmEvent, WayOut,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::Value;
use futures_util::stream::{self, StreamExt as _};

use super::arg_and_kudu::ARG_PUBLIC_IPS_KQL;
use super::collectors::{build_metrics_path, map_egress_rows, parse_metric_series, s, subscription_from_resource_id, ts, u};
use super::flow_log_blobs::FlowLog;
use super::lanes::{bounded, LaneRun, ARM_CONCURRENCY, ROWS_SEEN};
use super::persistence::EGRESS_PATHS_BLOB_KEY;
use super::source_windows::{SourcePositions, INGESTION_OVERLAP_MS};
use super::telemetry_source::MandatoryTelemetrySource;
use super::MandatoryMonitoringObserverState;

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
/// A subnet or machine that is not seen for this long is forgotten.
const FORGET_AFTER_MS: i64 = 7 * DAY_MS;
/// Storage accounts whose received bytes are compared per cycle.
const MAX_STORAGE_READS: usize = 60;
const HOUR_MS: i64 = 60 * 60 * 1_000;

/// Networks with a gap; the abstention names it.
pub(crate) const SOURCE_PATHS: &str = "egress_paths";
pub(crate) const SOURCE_FIREWALL_LOG: &str = "la_firewall_15m";
pub(crate) const SOURCE_AZURE_EGRESS: &str = "la_azure_egress_15m";
pub(crate) const SOURCE_SEEN: &str = "la_egress_seen_15m";

pub const ARG_EGRESS_SUBNETS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/virtualnetworks' \
| mv-expand subnet = properties.subnets limit 2000 \
| extend p = subnet.properties \
| extend members = coalesce(array_length(p.ipConfigurations), 0) + coalesce(array_length(p.serviceAssociationLinks), 0), \
    endpoints = coalesce(array_length(p.privateEndpoints), 0) \
| where members > endpoints \
| project network = tolower(id), subscriptionId, subnet = tostring(subnet.name), \
    prefix = tostring(coalesce(p.addressPrefix, p.addressPrefixes[0])), \
    routeTable = tolower(tostring(p.routeTable.id)), delegation = tolower(tostring(p.delegations[0].properties.serviceName))";

pub const ARG_EGRESS_ROUTES_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/routetables' \
| project id = tolower(id), routes = properties.routes";

pub const ARG_FLOW_LOGS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/networkwatchers/flowlogs' \
| where tobool(properties.enabled) \
| project id = tolower(id), location, target = tolower(tostring(properties.targetResourceId)), \
    storage = tolower(tostring(properties.storageId)), \
    analytics = coalesce(tobool(properties.flowAnalyticsConfiguration.networkWatcherFlowAnalyticsConfiguration.enabled), false)";

/// Services of the customer that are reached over addresses shared with every other Azure customer.
pub const ARG_OWN_SERVICES_KQL: &str = "\
Resources \
| where type in~ ('microsoft.storage/storageaccounts', 'microsoft.keyvault/vaults', 'microsoft.sql/servers', \
    'microsoft.documentdb/databaseaccounts', 'microsoft.containerregistry/registries', 'microsoft.servicebus/namespaces', \
    'microsoft.eventhub/namespaces', 'microsoft.cognitiveservices/accounts', 'microsoft.web/sites', \
    'microsoft.dbforpostgresql/flexibleservers', 'microsoft.dbformysql/flexibleservers') \
| project id = tolower(id), type = tolower(type), name = tolower(name)";

/// Which networks and firewalls delivered records. One row per network, firewall, or `/29`.
pub const LA_EGRESS_SEEN_15M_KQL: &str = "\
union isfuzzy=true (datatable(Kind:string, Key:string, Allowed:long, Blocked:long)[]), \
  (AZFWApplicationRule | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ \
     | summarize Allowed = countif(Action =~ 'Allow'), Blocked = countif(Action !~ 'Allow') by Key = tolower(tostring(_ResourceId)) \
     | extend Kind = 'azure_firewall'), \
  (AZFWNetworkRule | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ \
     | summarize Allowed = countif(Action =~ 'Allow'), Blocked = countif(Action !~ 'Allow') by Key = tolower(tostring(_ResourceId)) \
     | extend Kind = 'azure_firewall'), \
  (NTANetAnalytics | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ \
     | where TargetResourceType =~ 'VirtualNetwork' \
     | extend P = split(TargetResourceId, '/') | where array_length(P) == 3 \
     | summarize Allowed = count() by Key = tolower(strcat('/subscriptions/', P[0], '/resourceGroups/', P[1], '/providers/Microsoft.Network/virtualNetworks/', P[2])) \
     | extend Kind = 'vnet_flow_log', Blocked = 0) \
| take 5000";

/// Firewall records in the Common Event Format, whoever made the firewall. Only sums leave the
/// workspace: let-through traffic to the internet, threats, and which `/29` was recorded at all.
pub const LA_FIREWALL_15M_KQL: &str = "\
let R = union isfuzzy=true (datatable(DeviceVendor:string, DeviceProduct:string, DeviceEventClassID:string, Activity:string, \
    DeviceAction:string, SimplifiedDeviceAction:string, LogSeverity:string, SourceIP:string, DestinationIP:string, \
    DestinationHostName:string, SentBytes:long, TimeGenerated:datetime)[]), \
  (CommonSecurityLog | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__) \
| where isnotempty(SourceIP) and isnotempty(DestinationIP) \
| extend Act = tolower(iff(isnotempty(SimplifiedDeviceAction), SimplifiedDeviceAction, DeviceAction)), \
    Inside = coalesce(ipv4_is_private(SourceIP), false), Outward = not(coalesce(ipv4_is_private(DestinationIP), true)), \
    Text = tolower(strcat(DeviceEventClassID, ' ', Activity, ' ', iff(DeviceVendor has 'Check Point', DeviceProduct, ''))) \
| extend Stopped = Act matches regex 'deny|denied|drop|block|reject|prevent|reset|sinkhole|quarantin|discard', \
    Threat = Text matches regex 'threat|spyware|virus|malware|vulnerab|intrusion|botnet|anti-bot|exploit|wildfire|smartdefense|emulation|\\\\bips\\\\b|43000[15]'; \
union \
  (R | where Threat and (Inside or not(Stopped)) \
     | summarize Rows = count(), Bytes = sum(SentBytes), LastTime = max(TimeGenerated) \
         by Vendor = DeviceVendor, Product = DeviceProduct, Class = DeviceEventClassID, Activity, \
         Severity = LogSeverity, Act, Inside, Source = SourceIP, Destination = DestinationIP, Host = DestinationHostName | extend Kind = 'threat'), \
  (R | where Inside and Outward and not(Stopped) and not(Threat) \
     | summarize Rows = count(), Bytes = sum(SentBytes), LastTime = max(TimeGenerated) \
         by Vendor = DeviceVendor, Product = DeviceProduct, Act, Inside, Source = SourceIP, \
         Destination = DestinationIP, Host = DestinationHostName | extend Kind = 'allowed'), \
  (R | where Inside and Outward | summarize Rows = countif(not(Stopped)), Blocked = countif(Stopped) by Source = format_ipv4(SourceIP, 29) | extend Kind = 'seen') \
| take 5000";

/// Large transfers to addresses that Microsoft owns, per sender and address.
pub const LA_AZURE_EGRESS_15M_KQL: &str = "\
union isfuzzy=true (datatable(Source:string, Destination:string, ResourceId:string, Bytes:long, FirstTime:datetime, LastTime:datetime)[]), \
  (NTANetAnalytics | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ \
     | where FlowDirection =~ 'O' and FlowType =~ 'AzurePublic' \
     | extend P = split(TargetResourceId, '/') \
     | mv-expand Entry = split(tostring(DestPublicIps), ' ') to typeof(string) \
     | extend Part = split(Entry, '|') \
     | where array_length(Part) >= 7 \
     | summarize Bytes = sum(tolong(tostring(Part[5]))), FirstTime = min(FlowStartTime), LastTime = max(TimeGenerated) \
         by Source = tostring(SrcIp), Destination = tostring(Part[0]), \
         ResourceId = iff(array_length(P) == 3, strcat('/subscriptions/', P[0], '/resourceGroups/', P[1], '/providers/Microsoft.Network/virtualNetworks/', P[2]), tostring(TargetResourceId)) \
     | where Bytes >= 1048576) \
| take 5000";

/// Rows seen per kind of record, kept as times only.
const SEEN_FLOW: &str = "egress_seen_flow";
const SEEN_AZURE_FIREWALL: &str = "egress_seen_azure_firewall";
const SEEN_FIREWALL_ALLOWED: &str = "egress_seen_firewall_allowed";
const SEEN_FIREWALL_BLOCKED: &str = "egress_seen_firewall_blocked";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Subnet {
    pub id: String,
    network: String,
    subscription: String,
    prefix: String,
    route_table: String,
    apps: bool,
    way_out: WayOut,
    hop: String,
    guard_id: String,
}

/// What a subnet passed on its way out when it was last seen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Guarded {
    guard: String,
    route_table: String,
    seen_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(crate) struct EgressPathState {
    pub paths: Vec<EgressPath>,
    guarded: BTreeMap<String, Guarded>,
    /// Machines that default routes led to, and when that was last so.
    appliances: BTreeMap<String, i64>,
}

fn name_of(id: &str) -> &str {
    id.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn prefix_len(prefix: &str) -> Option<u8> {
    prefix.rsplit_once('/')?.1.parse().ok()
}

struct Route {
    prefix: String,
    kind: String,
    hop: String,
}

fn routes_of(table: &Value) -> Vec<Route> {
    let part = |route: &Value, key: &str| route["properties"][key].as_str().unwrap_or("").to_string();
    table["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| Route { prefix: part(r, "addressPrefix"), kind: part(r, "nextHopType").to_ascii_lowercase(), hop: part(r, "nextHopIpAddress") })
        .collect()
}

/// Subnets that can start traffic to the internet, with their next hop.
fn map_subnets(subnets: &[Value], routes: &[Value], holders: &[Value]) -> Vec<Subnet> {
    let by_table: BTreeMap<String, Vec<Route>> = routes.iter().map(|table| (s(table, "id"), routes_of(table))).collect();
    let platform = ["azurefirewallsubnet", "azurefirewallmanagementsubnet", "gatewaysubnet", "azurebastionsubnet", "routeserversubnet"];
    let mut out = Vec::new();
    for row in subnets {
        let (network, name) = (s(row, "network"), s(row, "subnet"));
        if network.is_empty() || platform.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        let route_table = s(row, "routeTable");
        let own = by_table.get(&route_table).map(Vec::as_slice).unwrap_or_default();
        // A table in a place FDAI cannot read says nothing, and must not look like an open way.
        let unreadable = !route_table.is_empty() && !by_table.contains_key(&route_table);
        let default = own.iter().find(|r| r.prefix == "0.0.0.0/0");
        // Halves of the address space beat the default route, which is a known way around a firewall.
        let around = own.iter().any(|r| {
            r.kind == "internet" && prefix_len(&r.prefix).is_some_and(|n| (1..=4).contains(&n))
        });
        let hop = default.map_or_else(String::new, |r| r.hop.clone());
        let hop_type = default.map_or("", |r| r.kind.as_str());
        if hop_type == "none" && !around {
            continue;
        }
        let holder = holders.iter().find(|h| !hop.is_empty() && s(h, "address") == hop);
        let way_out = match (around, hop_type, holder) {
            _ if unreadable => WayOut::UnknownHop,
            (true, _, _) => WayOut::Direct,
            (_, "virtualappliance", Some(h)) if s(h, "type") == "microsoft.network/azurefirewalls" => WayOut::AzureFirewall,
            (_, "virtualappliance", Some(_)) => WayOut::Appliance,
            (_, "virtualappliance", None) => WayOut::UnknownHop,
            (_, "virtualnetworkgateway", _) => WayOut::Gateway,
            _ => WayOut::Direct,
        };
        let guarded = way_out.is_guarded();
        let machine = holder.map(|h| s(h, "machine")).filter(|m| !m.is_empty());
        out.push(Subnet {
            id: format!("{network}/subnets/{}", name.to_ascii_lowercase()),
            subscription: subscription_from_resource_id(&network),
            network,
            prefix: s(row, "prefix"),
            route_table,
            apps: ["microsoft.web/", "microsoft.app/", "microsoft.containerinstance/", "microsoft.logic/"]
                .iter()
                .any(|p| s(row, "delegation").starts_with(p)),
            way_out,
            hop: if guarded { hop } else { String::new() },
            guard_id: if guarded { machine.or_else(|| holder.map(|h| s(h, "id"))).unwrap_or_default() } else { String::new() },
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The only subnet that holds `ip`. Networks may use the same addresses; then nothing is claimed.
fn subnet_of<'a>(subnets: &'a [Subnet], ip: &str) -> Option<&'a Subnet> {
    let mut hits = subnets.iter().filter(|n| !n.prefix.is_empty() && ipv4_in_cidr(ip, &n.prefix));
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

/// `true` for a threat worth an alert. Vendors number the severity differently: PAN-OS from 1 to 5,
/// the others from 0 to 10.
fn is_threat_alert(row: &Value) -> bool {
    let class = s(row, "Class").to_ascii_lowercase();
    let palo_alto = s(row, "Vendor").to_ascii_lowercase().contains("palo alto");
    // PAN-OS writes web filtering and file transfers as THREAT records too.
    if palo_alto && ["url", "file", "data", "wildfire"].contains(&class.as_str()) {
        return false;
    }
    let severity = s(row, "Severity").to_ascii_lowercase();
    match severity.parse::<f64>() {
        Ok(n) if palo_alto => n >= 4.0,
        Ok(n) => n >= 5.0,
        Err(_) => !["low", "info", "informational", "very-low", "notice"].contains(&severity.as_str()),
    }
}

const STOPPED: [&str; 10] =
    ["deny", "denied", "drop", "block", "reject", "prevent", "reset", "sinkhole", "quarantin", "discard"];

type FirewallEvidence = (Vec<EgressFlowSample>, Vec<FirewallThreatSample>, Vec<(&'static str, String)>);

fn map_firewall_rows(rows: &[Value], subnets: &[Subnet], now_ms: i64) -> FirewallEvidence {
    let (mut flows, mut threats, mut seen) = (Vec::new(), Vec::new(), Vec::new());
    for row in rows {
        let source = s(row, "Source");
        let place = subnet_of(subnets, &source);
        let firewall = format!("{} {}", s(row, "Vendor"), s(row, "Product")).trim().to_string();
        let at = ts(row, "LastTime", now_ms);
        match s(row, "Kind").as_str() {
            "seen" => {
                let Some(place) = place else { continue };
                if u(row, "Rows") > 0 {
                    seen.push((SEEN_FIREWALL_ALLOWED, place.id.clone()));
                }
                if u(row, "Blocked") > 0 {
                    seen.push((SEEN_FIREWALL_BLOCKED, place.id.clone()));
                }
            }
            "allowed" => {
                let host = s(row, "Host");
                flows.push(EgressFlowSample {
                    timestamp_ms: at,
                    subscription_id: place.map(|p| p.subscription.clone()).unwrap_or_default(),
                    source_resource_id: source,
                    destination: if host.is_empty() { s(row, "Destination") } else { host },
                    bytes_sent: u(row, "Bytes"),
                    vnet_route_all_disabled: false,
                    telemetry_source: if firewall.is_empty() { String::from("firewall_log") } else { firewall },
                });
            }
            "threat" if is_threat_alert(row) => {
                let action = s(row, "Act");
                let threat = format!("{} {}", s(row, "Activity"), s(row, "Class")).trim().to_string();
                threats.push(FirewallThreatSample {
                    timestamp_ms: at,
                    firewall,
                    from_inside: row["Inside"].as_bool().unwrap_or_else(|| s(row, "Inside").eq_ignore_ascii_case("true")),
                    source,
                    destination: s(row, "Destination"),
                    threat,
                    blocked: STOPPED.iter().any(|word| action.contains(word)),
                    count: u(row, "Rows"),
                    resource_id: String::new(),
                    subscription_id: place.map(|p| p.subscription.clone()).unwrap_or_default(),
                });
            }
            _ => {}
        }
    }
    (flows, threats, seen)
}

/// `(host suffix, resource type)` of services whose addresses all Azure customers share.
const SHARED_HOSTS: [(&str, &str); 14] = [
    (".core.windows.net", "microsoft.storage/storageaccounts"),
    (".vault.azure.net", "microsoft.keyvault/vaults"),
    (".database.windows.net", "microsoft.sql/servers"),
    (".documents.azure.com", "microsoft.documentdb/databaseaccounts"),
    (".azurecr.io", "microsoft.containerregistry/registries"),
    (".servicebus.windows.net", "microsoft.servicebus/namespaces"),
    (".servicebus.windows.net", "microsoft.eventhub/namespaces"),
    (".openai.azure.com", "microsoft.cognitiveservices/accounts"),
    (".cognitiveservices.azure.com", "microsoft.cognitiveservices/accounts"),
    (".services.ai.azure.com", "microsoft.cognitiveservices/accounts"),
    (".scm.azurewebsites.net", "microsoft.web/sites"),
    (".azurewebsites.net", "microsoft.web/sites"),
    (".postgres.database.azure.com", "microsoft.dbforpostgresql/flexibleservers"),
    (".mysql.database.azure.com", "microsoft.dbformysql/flexibleservers"),
];

fn shared_host(host: &str) -> Option<(String, Vec<&'static str>)> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or("");
    let kinds: Vec<&'static str> = SHARED_HOSTS.iter().filter(|(suffix, _)| host.ends_with(suffix)).map(|(_, kind)| *kind).collect();
    let label = host.split('.').next().unwrap_or("").to_string();
    (!kinds.is_empty() && !label.is_empty()).then_some((label, kinds))
}

/// Whether a host name belongs to a service of the customer. These names exist only once in Azure.
fn is_own_host(host: &str, own: &BTreeSet<(String, String)>) -> bool {
    shared_host(host).is_some_and(|(label, kinds)| kinds.iter().any(|kind| own.contains(&((*kind).to_string(), label.clone()))))
}

/// Groups subnets that leave a network the same way, and says which of these ways are recorded.
fn build_paths(subnets: &[Subnet], flow_targets: &BTreeSet<String>, seen: &dyn Fn(&str, &str) -> bool) -> Vec<EgressPath> {
    let mut groups: BTreeMap<(String, bool, WayOut, String), Vec<&Subnet>> = BTreeMap::new();
    for n in subnets {
        groups.entry((n.network.clone(), n.apps, n.way_out, n.hop.clone())).or_default().push(n);
    }
    groups
        .into_values()
        .map(|members| {
            let first = members[0];
            let flow_log = !first.apps && members.iter().all(|m| flow_targets.contains(&m.network) || flow_targets.contains(&m.id));
            let mut watched_by = Vec::new();
            if !first.apps && seen(SEEN_FLOW, &first.network) {
                watched_by.push(String::from("vnet_flow_log"));
            }
            if first.way_out == WayOut::AzureFirewall && seen(SEEN_AZURE_FIREWALL, &first.guard_id) {
                watched_by.push(String::from("azure_firewall"));
            }
            if members.iter().all(|m| seen(SEEN_FIREWALL_ALLOWED, &m.id)) {
                watched_by.push(String::from("firewall_log"));
            }
            let watch = if !watched_by.is_empty() {
                EgressWatch::Watched
            } else if members.iter().any(|m| seen(SEEN_FIREWALL_BLOCKED, &m.id)) {
                EgressWatch::BlockedOnly
            } else if flow_log {
                EgressWatch::Waiting
            } else {
                EgressWatch::Unwatched
            };
            EgressPath {
                network_id: first.network.clone(),
                subscription_id: first.subscription.clone(),
                subnets: members.iter().map(|m| name_of(&m.id).to_string()).collect(),
                way_out: first.way_out,
                guard_id: first.guard_id.clone(),
                hop: first.hop.clone(),
                apps: first.apps,
                flow_log,
                watch,
                watched_by,
            }
        })
        .collect()
}

impl EgressPathState {
    /// Subnets that passed a firewall before and now reach the internet directly.
    fn bypasses(&self, subnets: &[Subnet], events: &[MandatoryArmEvent], now_ms: i64) -> Vec<EgressBypass> {
        let key = |id: &str| id.trim().trim_end_matches('/').to_ascii_lowercase();
        subnets
            .iter()
            .filter(|n| !n.way_out.is_guarded())
            .filter_map(|n| self.guarded.get(&n.id).map(|before| (n, before)))
            .map(|(n, before)| {
                let related = |resource: &str| {
                    let resource = key(resource);
                    resource == n.id
                        || resource == n.network
                        || [&before.route_table, &n.route_table]
                            .iter()
                            .any(|t| !t.is_empty() && (resource == **t || resource.starts_with(&format!("{t}/routes/"))))
                };
                let who = events.iter().filter(|e| related(&e.resource_id) && !e.caller.is_empty()).max_by_key(|e| e.timestamp_ms);
                EgressBypass {
                    timestamp_ms: who.map_or(now_ms, |e| e.timestamp_ms),
                    subnet_id: n.id.clone(),
                    subscription_id: n.subscription.clone(),
                    guard: before.guard.clone(),
                    caller: who.map(|e| e.caller.clone()).unwrap_or_default(),
                    caller_ip: who.map(|e| e.caller_ip.clone()).unwrap_or_default(),
                }
            })
            .collect()
    }

    fn remember(&mut self, subnets: &[Subnet], appliances: &BTreeSet<String>, now_ms: i64) {
        for n in subnets {
            if n.way_out.is_guarded() {
                let guard = if n.guard_id.is_empty() { n.hop.clone() } else { name_of(&n.guard_id).to_string() };
                let guard = if guard.is_empty() { String::from("gateway") } else { guard };
                self.guarded.insert(n.id.clone(), Guarded { guard, route_table: n.route_table.clone(), seen_ms: now_ms });
            } else {
                self.guarded.remove(&n.id);
            }
        }
        self.appliances.extend(appliances.iter().map(|id| (id.clone(), now_ms)));
        self.guarded.retain(|_, g| now_ms - g.seen_ms <= FORGET_AFTER_MS);
        self.appliances.retain(|_, at| now_ms - *at <= FORGET_AFTER_MS);
    }

    pub(crate) fn appliance_ids(&self) -> BTreeSet<String> {
        self.appliances.keys().cloned().collect()
    }
}

fn quoted(values: &BTreeSet<String>) -> String {
    values.iter().map(|v| format!("'{}'", v.replace(['\'', '\\'], ""))).collect::<Vec<_>>().join(", ")
}

/// Holders of the next hops: Azure Firewall, load balancer, or the network card of a machine.
pub(crate) fn holders_kql(hops: &BTreeSet<String>) -> String {
    format!(
        "Resources | where type in~ ('microsoft.network/networkinterfaces', 'microsoft.network/loadbalancers', 'microsoft.network/azurefirewalls') \
| extend parts = iff(type =~ 'microsoft.network/loadbalancers', properties.frontendIPConfigurations, properties.ipConfigurations) \
| mv-expand part = parts limit 2000 \
| extend address = tostring(part.properties.privateIPAddress) | where address in ({}) \
| project id = tolower(id), type = tolower(type), address, machine = tolower(tostring(properties.virtualMachine.id)), \
    pools = tolower(tostring(properties.backendAddressPools))",
        quoted(hops)
    )
}

pub(crate) fn cards_kql(cards: &BTreeSet<String>) -> String {
    format!(
        "Resources | where type =~ 'microsoft.network/networkinterfaces' | where tolower(id) in ({}) \
| project machine = tolower(tostring(properties.virtualMachine.id))",
        quoted(cards)
    )
}

/// Everything a firewall depends on: the holder itself, its machine, and the machines behind it.
fn pool_members(holder: &Value) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut cards, mut sets) = (BTreeSet::new(), BTreeSet::new());
    let pools = s(holder, "pools");
    for part in pools.split('"').filter(|p| p.contains("/networkinterfaces/")) {
        if let Some((set, _)) = part.split_once("/virtualmachines/").filter(|(set, _)| set.contains("/virtualmachinescalesets/")) {
            sets.insert(set.to_string());
        } else if let Some((card, _)) = part.split_once("/ipconfigurations/") {
            cards.insert(card.to_string());
        }
    }
    (cards, sets)
}

/// The answer of one cycle, taken over only after its alerts are saved.
pub(crate) struct EgressReading {
    subnets: Vec<Subnet>,
    flow_targets: BTreeSet<String>,
    /// Flow logs that only the storage account has.
    stored_logs: Vec<FlowLog>,
    appliances: BTreeSet<String>,
}

impl MandatoryMonitoringObserverState {
    /// Networks, their next hops, and their flow logs. `None` when a part could not be read, so a
    /// failed read never looks like a changed route.
    pub(crate) async fn read_ways_out(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, subs: &[String]) -> Option<EgressReading> {
        if subs.is_empty() {
            return None;
        }
        let subnets = run.call("arg_egress_subnets", src.query_resource_graph(subs, ARG_EGRESS_SUBNETS_KQL)).await?;
        if subnets.is_empty() {
            return Some(EgressReading { subnets: Vec::new(), flow_targets: BTreeSet::new(), stored_logs: Vec::new(), appliances: BTreeSet::new() });
        }
        let routes = run.call("arg_egress_routes", src.query_resource_graph(subs, ARG_EGRESS_ROUTES_KQL)).await?;
        let flow_logs = run.call("arg_flow_logs", src.query_resource_graph(subs, ARG_FLOW_LOGS_KQL)).await?;
        let hops: BTreeSet<String> = routes.iter().flat_map(routes_of).map(|r| r.hop).filter(|h| h.parse::<std::net::Ipv4Addr>().is_ok()).collect();
        let (mut holders, mut appliances) = (Vec::new(), BTreeSet::new());
        if !hops.is_empty() {
            holders = run.call("arg_egress_hops", src.query_resource_graph(subs, &holders_kql(&hops))).await?;
            let mut cards = BTreeSet::new();
            for holder in holders.iter().filter(|h| s(h, "type") != "microsoft.network/azurefirewalls") {
                if s(holder, "type") == "microsoft.network/loadbalancers" {
                    appliances.insert(s(holder, "id"));
                }
                appliances.extend(Some(s(holder, "machine")).filter(|m| !m.is_empty()));
                let (more_cards, sets) = pool_members(holder);
                cards.extend(more_cards);
                appliances.extend(sets);
            }
            if !cards.is_empty() {
                let machines = run.call("arg_egress_hops", src.query_resource_graph(subs, &cards_kql(&cards))).await?;
                appliances.extend(machines.iter().map(|m| s(m, "machine")).filter(|m| !m.is_empty()));
            }
        }
        Some(EgressReading {
            subnets: map_subnets(&subnets, &routes, &holders),
            flow_targets: flow_logs.iter().map(|f| s(f, "target")).collect(),
            stored_logs: flow_logs.iter().filter_map(FlowLog::from_row).collect(),
            appliances,
        })
    }

    /// Reads the records of this cycle. Adds the let-through traffic to `flows`.
    pub(crate) async fn read_egress_evidence(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        (subs, workspaces): (&[String], &[String]),
        reading: Option<&EgressReading>,
        flows: &mut Vec<EgressFlowSample>,
        now_ms: i64,
    ) -> EgressEvidence {
        let subnets = reading.map(|r| r.subnets.as_slice()).unwrap_or_default();
        let mut evidence = EgressEvidence::default();
        let mut azure = Vec::new();
        let mut seen: BTreeSet<(&'static str, String)> = BTreeSet::new();
        if !workspaces.is_empty() {
            for row in self.la_window(run, src, workspaces, SOURCE_SEEN, LA_EGRESS_SEEN_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await.unwrap_or_default() {
                let kind = match s(&row, "Kind").as_str() {
                    "vnet_flow_log" => SEEN_FLOW,
                    "azure_firewall" => SEEN_AZURE_FIREWALL,
                    _ => continue,
                };
                if u(&row, "Allowed") > 0 {
                    seen.insert((kind, s(&row, "Key")));
                }
            }
            let rows = self.la_window(run, src, workspaces, SOURCE_FIREWALL_LOG, LA_FIREWALL_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await.unwrap_or_default();
            let (more, threats, places) = map_firewall_rows(&rows, subnets, now_ms);
            flows.extend(more);
            evidence.threats = threats;
            seen.extend(places);
            azure = self.la_window(run, src, workspaces, SOURCE_AZURE_EGRESS, LA_AZURE_EGRESS_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await.unwrap_or_default();
        }
        let stored = reading.map(|r| r.stored_logs.as_slice()).unwrap_or_default();
        if let Some(read) = self.read_flow_logs(src, run, (subs, stored), now_ms).await {
            flows.extend(map_egress_rows(&read.internet, now_ms));
            azure.extend(read.microsoft);
            seen.extend(read.networks.into_iter().map(|network| (SEEN_FLOW, network)));
        }
        run.advances.extend(seen.into_iter().map(|(kind, key)| (format!("{ROWS_SEEN}:{kind}"), key, now_ms)));

        let shared = flows.iter().any(|f| shared_host(&f.destination).is_some());
        if !subs.is_empty() && (shared || !azure.is_empty()) {
            let own = run.call("arg_own_services", src.query_resource_graph(subs, ARG_OWN_SERVICES_KQL)).await;
            let names: BTreeSet<(String, String)> = own.iter().flatten().map(|r| (s(r, "type"), s(r, "name"))).collect();
            flows.retain(|f| !is_own_host(&f.destination, &names));
            evidence.azure = self.judge_azure_egress(src, run, subs, &azure, own.as_deref(), now_ms).await;
        }

        let state = self.egress_state.read().await;
        if let Some(reading) = reading {
            let events = self.rolling_arm_events_snapshot().await;
            evidence.bypasses = state.bypasses(&reading.subnets, &events, now_ms);
        }
        evidence
    }

    /// Transfers to Azure that are not explained by the customer's own addresses or storage. An
    /// address alone does not tell whose storage it is, because all customers share them.
    async fn judge_azure_egress(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        subs: &[String],
        rows: &[Value],
        services: Option<&[Value]>,
        now_ms: i64,
    ) -> Vec<AzureEgressSample> {
        let policy = &self.config.policy;
        let Some(public) = run.call("arg_own_addresses", src.query_resource_graph(subs, ARG_PUBLIC_IPS_KQL)).await else {
            return Vec::new();
        };
        let own: BTreeSet<String> = public.iter().map(|r| s(r, "ipAddress")).filter(|ip| !ip.is_empty()).collect();
        let mut by_source: BTreeMap<(String, String), (AzureEgressSample, i64)> = BTreeMap::new();
        for row in rows {
            let ip = s(row, "Destination");
            if own.contains(&ip) || policy.allowed_egress_cidrs.iter().any(|c| ipv4_in_cidr(&ip, c)) {
                continue;
            }
            let (source, resource_id) = (s(row, "Source"), s(row, "ResourceId"));
            let at = ts(row, "LastTime", now_ms);
            let started = ts(row, "FirstTime", at);
            let (sample, first) = by_source.entry((source.clone(), resource_id.clone())).or_insert_with(|| {
                (AzureEgressSample { subscription_id: subscription_from_resource_id(&resource_id), source, resource_id, ..AzureEgressSample::default() }, started)
            });
            sample.timestamp_ms = sample.timestamp_ms.max(at);
            sample.bytes_sent = sample.bytes_sent.saturating_add(u(row, "Bytes"));
            if sample.destinations.len() < 5 {
                sample.destinations.push(ip);
            }
            *first = (*first).min(started);
        }
        let mut large: Vec<(AzureEgressSample, i64)> =
            by_source.into_values().filter(|(a, _)| a.bytes_sent >= policy.egress_high_volume_bytes).collect();
        let Some(start) = large.iter().map(|(_, first)| *first).min() else {
            return Vec::new();
        };
        let accounts: Vec<String> = services
            .unwrap_or_default()
            .iter()
            .filter(|r| s(r, "type") == "microsoft.storage/storageaccounts")
            .map(|r| s(r, "id"))
            .collect();
        let all_compared = services.is_some() && accounts.len() <= MAX_STORAGE_READS;
        let per_call = run.per_call;
        let (from, to) = (start - HOUR_MS / 4, now_ms);
        let answers: Vec<Option<Vec<(i64, u64)>>> = stream::iter(accounts.into_iter().take(MAX_STORAGE_READS))
            .map(|id| async move {
                let path = build_metrics_path(&id, "Ingress", from, to);
                let answer = bounded(per_call, src.arm_get(&path)).await.ok()?;
                let quarters = parse_metric_series(&answer, from);
                Some(quarters.into_iter().map(|(at, v)| (at, v.get("Ingress").copied().unwrap_or(0.0) as u64)).collect())
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .collect()
            .await;
        let complete = all_compared && answers.iter().all(Option::is_some);
        large.retain_mut(|(sample, first)| {
            sample.own_storage_ruled_out = complete;
            // One account that received about as much in that time explains the transfer.
            !answers.iter().flatten().any(|quarters| {
                let received: u64 = quarters.iter().filter(|(at, _)| *at >= *first - HOUR_MS / 4).map(|(_, bytes)| *bytes).sum();
                received >= sample.bytes_sent / 10 * 9
            })
        });
        large.into_iter().map(|(sample, _)| sample).collect()
    }

    /// Ways out with their state, from what arrived in this cycle and during the last day.
    pub(crate) async fn judge_ways_out(&self, run: &LaneRun, reading: &EgressReading, now_ms: i64) -> Vec<EgressPath> {
        let positions: SourcePositions = self.source_positions.read().await.clone();
        let seen = |kind: &str, key: &str| {
            let source = format!("{ROWS_SEEN}:{kind}");
            !key.is_empty()
                && (run.advances.iter().any(|(s, k, _)| *s == source && k == key)
                    || positions.read_through(&source, key).is_some_and(|at| now_ms.saturating_sub(at) <= DAY_MS))
        };
        build_paths(&reading.subnets, &reading.flow_targets, &seen)
    }

    /// Takes over what this cycle saw, once its alerts are saved.
    pub(crate) async fn commit_ways_out(&self, reading: &EgressReading, paths: Vec<EgressPath>, now_ms: i64) {
        self.flow_logs.commit();
        let snapshot = {
            let mut state = self.egress_state.write().await;
            state.remember(&reading.subnets, &reading.appliances, now_ms);
            state.paths = paths;
            state.clone()
        };
        if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&snapshot) {
            self.save_blob(EGRESS_PATHS_BLOB_KEY, &blob, now_ms).await;
        }
    }
}

#[cfg(test)]
#[path = "network_egress_tests.rs"]
mod tests;
