// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads which ways to the internet exist, which of them are recorded, and what the records show.
//!
//! Original traffic stays in Azure. FDAI keeps one small row per way out, the time at which each
//! network was last recorded, and the alerts.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    ipv4_in_cidr, AzureEgressSample, EgressBypass, EgressEvidence, EgressFlowSample, EgressPath, EgressWatch,
    MandatoryArmEvent, UnreadLog, WayOut,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::Value;
use futures_util::stream::{self, StreamExt as _};

use super::arg_and_kudu::ARG_PUBLIC_IPS_KQL;
use super::firewall_logs::{
    map_firewall_rows, LA_CLOUD_NGFW_15M_KQL, LA_FIREWALL_15M_KQL, LA_FIREWALL_SYSLOG_15M_KQL, SEEN_FIREWALL_ALLOWED,
    SEEN_FIREWALL_BLOCKED, SEEN_FIREWALL_PRODUCT, SEEN_FIREWALL_UNREAD,
};
use super::virtual_hubs::{read_learned_routes, LearnedRoutes};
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
pub(crate) const SOURCE_CLOUD_NGFW: &str = "la_cloud_ngfw_15m";
pub(crate) const SOURCE_FIREWALL_SYSLOG: &str = "la_firewall_syslog_15m";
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
| project id = tolower(id), routes = properties.routes, noLearned = coalesce(tobool(properties.disableBgpRoutePropagation), false)";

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Subnet {
    pub id: String,
    network: String,
    pub subscription: String,
    prefix: String,
    route_table: String,
    apps: bool,
    way_out: WayOut,
    hop: String,
    guard_id: String,
    /// The way could not be read this time, so nothing is concluded from it.
    unread: bool,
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
    /// Firewalls whose logs arrive but cannot be judged.
    pub unread: Vec<UnreadLog>,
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
fn map_subnets(subnets: &[Value], routes: &[Value], holders: &[Value], learned: &LearnedRoutes) -> Vec<Subnet> {
    let closed: BTreeSet<String> = routes.iter().filter(|t| t["noLearned"].as_bool() == Some(true)).map(|t| s(t, "id")).collect();
    // A network with a gateway or a Route Server of its own learns routes from it.
    let with_gateway: BTreeSet<String> = subnets
        .iter()
        .filter(|r| ["gatewaysubnet", "routeserversubnet"].contains(&s(r, "subnet").to_ascii_lowercase().as_str()))
        .map(|r| s(r, "network"))
        .collect();
    let by_table: BTreeMap<String, Vec<Route>> = routes.iter().map(|table| (s(table, "id"), routes_of(table))).collect();
    let platform = ["azurefirewallsubnet", "azurefirewallmanagementsubnet", "gatewaysubnet", "azurebastionsubnet", "routeserversubnet"];
    let mut out = Vec::new();
    for row in subnets {
        let (network, name) = (s(row, "network"), s(row, "subnet"));
        let delegation = s(row, "delegation");
        if network.is_empty() || platform.contains(&name.to_ascii_lowercase().as_str()) || delegation.starts_with("paloaltonetworks.cloudngfw/") {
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
        let machine = holder.map(|h| s(h, "machine")).filter(|m| !m.is_empty());
        let mut guard_id = machine.or_else(|| holder.map(|h| s(h, "id"))).unwrap_or_default();
        let mut unread = unreadable;
        let way_out = if default.is_some() || around || unreadable || closed.contains(&route_table) {
            way_out
        } else if let Some((way, guard)) = learned.hubs.get(&network) {
            guard_id = guard.clone();
            *way
        } else if learned.networks.contains(&network) || with_gateway.contains(&network) {
            unread = learned.hubs_unread;
            WayOut::Learned
        } else {
            WayOut::Direct
        };
        let guarded = way_out.is_guarded();
        out.push(Subnet {
            id: format!("{network}/subnets/{}", name.to_ascii_lowercase()),
            subscription: subscription_from_resource_id(&network),
            network,
            prefix: s(row, "prefix"),
            route_table,
            apps: ["microsoft.web/", "microsoft.app/", "microsoft.containerinstance/", "microsoft.logic/"]
                .iter()
                .any(|p| delegation.starts_with(p)),
            way_out,
            hop: if guarded { hop } else { String::new() },
            guard_id: if guarded { guard_id } else { String::new() },
            unread,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The only subnet that holds `ip`. Networks may use the same addresses; then nothing is claimed.
pub(crate) fn subnet_of<'a>(subnets: &'a [Subnet], ip: &str) -> Option<&'a Subnet> {
    let mut hits = subnets.iter().filter(|n| !n.prefix.is_empty() && ipv4_in_cidr(ip, &n.prefix));
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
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

/// Keeps a notice for a day. A product that was readable within the day only has a quiet moment,
/// and plain syslog next to readable records of the same vendor hides nothing.
fn unread_logs(before: &[UnreadLog], now: &[UnreadLog], readable: &dyn Fn(&str) -> bool, now_ms: i64) -> Vec<UnreadLog> {
    let old = before.iter().filter(|old| now_ms - old.seen_ms <= DAY_MS && !now.iter().any(|new| new.source == old.source));
    let mut out: Vec<UnreadLog> = now
        .iter()
        .chain(old)
        .filter(|log| (log.reason == "unknown_action" && log.seen_ms == now_ms) || !readable(&log.source.to_ascii_lowercase()))
        .cloned()
        .collect();
    out.sort_by(|a, b| a.source.cmp(&b.source));
    out.truncate(20);
    out
}

/// Groups subnets that leave a network the same way, and says which of these ways are recorded.
fn build_paths(subnets: &[Subnet], flow_targets: &BTreeSet<String>, seen: &dyn Fn(&str, &str) -> bool) -> Vec<EgressPath> {
    let mut groups: BTreeMap<(String, bool, WayOut, String, String), Vec<&Subnet>> = BTreeMap::new();
    for n in subnets {
        groups.entry((n.network.clone(), n.apps, n.way_out, n.hop.clone(), n.guard_id.clone())).or_default().push(n);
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
            } else if members.iter().any(|m| seen(SEEN_FIREWALL_UNREAD, &m.id)) {
                EgressWatch::Unreadable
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
            .filter(|n| !n.way_out.is_guarded() && !n.unread)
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
        for n in subnets.iter().filter(|n| !n.unread) {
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
        "Resources | where type in~ ('microsoft.network/networkinterfaces', 'microsoft.network/loadbalancers', 'microsoft.network/azurefirewalls', 'paloaltonetworks.cloudngfw/firewalls') \
| extend parts = case(type =~ 'microsoft.network/loadbalancers', properties.frontendIPConfigurations, \
    type =~ 'paloaltonetworks.cloudngfw/firewalls', pack_array(pack('properties', pack('privateIPAddress', properties.networkProfile.vnetConfiguration.ipOfTrustSubnetForUdr.address))), \
    properties.ipConfigurations) \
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
    unread: Vec<UnreadLog>,
}

impl EgressReading {
    pub(crate) fn has_unread_logs(&self) -> bool {
        !self.unread.is_empty()
    }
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
            return Some(EgressReading { subnets: Vec::new(), flow_targets: BTreeSet::new(), stored_logs: Vec::new(), appliances: BTreeSet::new(), unread: Vec::new() });
        }
        let routes = run.call("arg_egress_routes", src.query_resource_graph(subs, ARG_EGRESS_ROUTES_KQL)).await?;
        let learned = read_learned_routes(src, run, subs).await?;
        let flow_logs = run.call("arg_flow_logs", src.query_resource_graph(subs, ARG_FLOW_LOGS_KQL)).await?;
        let hops: BTreeSet<String> = routes.iter().flat_map(routes_of).map(|r| r.hop).filter(|h| h.parse::<std::net::Ipv4Addr>().is_ok()).collect();
        let (mut holders, mut appliances) = (Vec::new(), BTreeSet::new());
        if !hops.is_empty() {
            holders = run.call("arg_egress_hops", src.query_resource_graph(subs, &holders_kql(&hops))).await?;
            let mut cards = BTreeSet::new();
            for holder in holders.iter().filter(|h| s(h, "type") != "microsoft.network/azurefirewalls") {
                if ["microsoft.network/loadbalancers", "paloaltonetworks.cloudngfw/firewalls"].contains(&s(holder, "type").as_str()) {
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
        appliances.extend(learned.hubs.values().filter(|(way, _)| *way == WayOut::Appliance).map(|(_, id)| id.clone()));
        Some(EgressReading {
            unread: Vec::new(),
            subnets: map_subnets(&subnets, &routes, &holders, &learned),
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
        mut reading: Option<&mut EgressReading>,
        flows: &mut Vec<EgressFlowSample>,
        now_ms: i64,
    ) -> EgressEvidence {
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
            let mut rows = rows;
            // Each table is read on its own, so that one that cannot be read does not hide the others.
            for (source, query) in [(SOURCE_CLOUD_NGFW, LA_CLOUD_NGFW_15M_KQL), (SOURCE_FIREWALL_SYSLOG, LA_FIREWALL_SYSLOG_15M_KQL)] {
                rows.extend(self.la_window(run, src, workspaces, source, query, INGESTION_OVERLAP_MS, now_ms).await.unwrap_or_default());
            }
            let subnets = reading.as_ref().map(|r| r.subnets.as_slice()).unwrap_or_default();
            let read = map_firewall_rows(&rows, subnets, now_ms);
            flows.extend(read.flows);
            evidence.threats = read.threats;
            seen.extend(read.seen);
            if let Some(reading) = reading.as_mut() {
                reading.unread = read.unread;
            }
            azure = self.la_window(run, src, workspaces, SOURCE_AZURE_EGRESS, LA_AZURE_EGRESS_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await.unwrap_or_default();
        }
        let stored = reading.as_ref().map(|r| r.stored_logs.as_slice()).unwrap_or_default();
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
        let policy = &self.policy();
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
    pub(crate) async fn judge_ways_out(&self, run: &LaneRun, reading: &mut EgressReading, now_ms: i64) -> Vec<EgressPath> {
        let positions: SourcePositions = self.source_positions.read().await.clone();
        let seen = |kind: &str, key: &str| {
            let source = format!("{ROWS_SEEN}:{kind}");
            !key.is_empty()
                && (run.advances.iter().any(|(s, k, _)| *s == source && k == key)
                    || positions.read_through(&source, key).is_some_and(|at| now_ms.saturating_sub(at) <= DAY_MS))
        };
        let before = self.egress_state.read().await.unread.clone();
        reading.unread = unread_logs(&before, &reading.unread, &|name| seen(SEEN_FIREWALL_PRODUCT, name), now_ms);
        build_paths(&reading.subnets, &reading.flow_targets, &seen)
    }

    /// Takes over what this cycle saw, once its alerts are saved.
    pub(crate) async fn commit_ways_out(&self, reading: &EgressReading, paths: Vec<EgressPath>, now_ms: i64) {
        self.flow_logs.commit();
        let snapshot = {
            let mut state = self.egress_state.write().await;
            state.remember(&reading.subnets, &reading.appliances, now_ms);
            state.unread = reading.unread.clone();
            state.paths = paths;
            state.clone()
        };
        if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&snapshot) {
            self.save_blob(EGRESS_PATHS_BLOB_KEY, &blob, now_ms).await;
        }
    }
}

/// Networks of the subscription `sub-1`, one for each address range.
#[cfg(test)]
pub(crate) fn subnets_for_tests(prefixes: &[&str]) -> Vec<Subnet> {
    let subnet = |(n, prefix): (usize, &&str)| Subnet {
        id: format!("/net{n}/subnets/s"),
        subscription: String::from("sub-1"),
        prefix: (*prefix).to_string(),
        ..Subnet::default()
    };
    prefixes.iter().enumerate().map(subnet).collect()
}

#[cfg(test)]
#[path = "network_egress_tests.rs"]
mod tests;
