// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Where the default route of a network comes from when no route table names it: Virtual WAN, or
//! routes that a VPN, ExpressRoute, or Route Server gateway learned.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::WayOut;
use fdai_http_runtime::serde_json::Value;

use super::collectors::s;
use super::lanes::LaneRun;
use super::telemetry_source::MandatoryTelemetrySource;

/// Hubs read per cycle, and pages per list.
const MAX_HUBS: usize = 30;
const MAX_PAGES: usize = 5;
const API: &str = "api-version=2024-05-01";

/// Networks that take routes from the gateway of another network or of a hub.
pub const ARG_REMOTE_GATEWAYS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/virtualnetworks' \
| mv-expand peering = properties.virtualNetworkPeerings limit 2000 \
| where tobool(peering.properties.useRemoteGateways) \
| project network = tolower(id) \
| distinct network";

/// A Route Server is stored as a hub too, but nothing is connected to it.
pub const ARG_VIRTUAL_HUBS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/virtualhubs' and isnotempty(properties.virtualWan.id) \
| project id";

/// Default routes that no route table shows.
#[derive(Debug, Default)]
pub(crate) struct LearnedRoutes {
    /// Networks connected to a gateway. What it learned is not readable with reading rights.
    pub networks: BTreeSet<String>,
    /// Networks of a hub: the way out and the firewall that the hub sends them to.
    pub hubs: BTreeMap<String, (WayOut, String)>,
    /// A hub could not be read, so a missing entry in `hubs` proves nothing.
    pub hubs_unread: bool,
}

fn next_hop(id: &str) -> (WayOut, String) {
    let id = id.trim().trim_end_matches('/').to_ascii_lowercase();
    let way = if id.contains("/azurefirewalls/") {
        WayOut::AzureFirewall
    } else if ["/networkvirtualappliances/", "/securitypartnerproviders/", "/paloaltonetworks.cloudngfw/"].iter().any(|k| id.contains(k)) {
        WayOut::Appliance
    } else {
        WayOut::UnknownHop
    };
    (way, id)
}

/// `list` holds the items of an ARM answer.
fn hub_ways(hub: &str, connections: &[Value], intents: &[Value], tables: &[Value]) -> BTreeMap<String, (WayOut, String)> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_ascii_lowercase();
    let items = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let intent = intents
        .iter()
        .flat_map(|i| items(&i["properties"]["routingPolicies"]))
        .find(|p| items(&p["destinations"]).iter().any(|d| text(d) == "internet"))
        .map(|p| next_hop(p["nextHop"].as_str().unwrap_or("")));
    let default_table = format!("{}/hubroutetables/defaultroutetable", hub.to_ascii_lowercase());
    connections
        .iter()
        .filter_map(|c| {
            let p = &c["properties"];
            let network = text(&p["remoteVirtualNetwork"]["id"]);
            if network.is_empty() {
                return None;
            }
            // Without this switch the hub keeps its default route to itself.
            if p["enableInternetSecurity"].as_bool() != Some(true) {
                return Some((network, (WayOut::Direct, String::new())));
            }
            let table = Some(text(&p["routingConfiguration"]["associatedRouteTable"]["id"])).filter(|t| !t.is_empty());
            let table = table.unwrap_or_else(|| default_table.clone());
            let route = || {
                tables
                    .iter()
                    .filter(|t| text(&t["id"]) == table)
                    .flat_map(|t| items(&t["properties"]["routes"]))
                    .find(|r| items(&r["destinations"]).iter().any(|d| text(d) == "0.0.0.0/0"))
                    .map(|r| next_hop(r["nextHop"].as_str().unwrap_or("")))
            };
            // A branch can still announce a default route, which only the hub itself knows.
            Some((network, intent.clone().or_else(route).unwrap_or((WayOut::Learned, String::new()))))
        })
        .collect()
}

async fn list(src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, hub: &str, kind: &str) -> Option<Vec<Value>> {
    let mut path = format!("{hub}/{kind}?{API}");
    let mut out = Vec::new();
    for _ in 0..MAX_PAGES {
        let answer = run.call("arm_virtual_hubs", src.arm_get(&path)).await?;
        out.extend(answer["value"].as_array().cloned().unwrap_or_default());
        match answer["nextLink"].as_str().and_then(|link| link.find("/subscriptions/").map(|at| link[at..].to_string())) {
            Some(next) => path = next,
            None => return Some(out),
        }
    }
    None
}

/// `None` when Azure Resource Graph did not answer.
pub(crate) async fn read_learned_routes(src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, subs: &[String]) -> Option<LearnedRoutes> {
    let remote = run.call("arg_egress_learned", src.query_resource_graph(subs, ARG_REMOTE_GATEWAYS_KQL)).await?;
    let hubs = run.call("arg_virtual_hubs", src.query_resource_graph(subs, ARG_VIRTUAL_HUBS_KQL)).await?;
    let mut out = LearnedRoutes { hubs_unread: hubs.len() > MAX_HUBS, ..LearnedRoutes::default() };
    out.networks.extend(remote.iter().map(|r| s(r, "network")));
    for hub in hubs.iter().take(MAX_HUBS).map(|h| s(h, "id")) {
        let connections = list(src, run, &hub, "hubVirtualNetworkConnections").await;
        let intents = list(src, run, &hub, "routingIntent").await;
        let tables = list(src, run, &hub, "hubRouteTables").await;
        match (connections, intents, tables) {
            (Some(c), Some(i), Some(t)) => out.hubs.extend(hub_ways(&hub, &c, &i, &t)),
            _ => out.hubs_unread = true,
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "virtual_hubs_tests.rs"]
mod tests;
