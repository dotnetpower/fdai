// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented hubs in the shape of the Azure REST answers.
use fdai_http_runtime::serde_json::json;

use super::*;

const HUB: &str = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualHubs/h";

fn connection(net: &str, secured: bool, table: &str) -> Value {
    json!({"properties": {"remoteVirtualNetwork": {"id": net}, "enableInternetSecurity": secured,
        "routingConfiguration": {"associatedRouteTable": {"id": table}}}})
}

fn intent(destination: &str, hop: &str) -> Value {
    json!({"properties": {"routingPolicies": [{"destinations": [destination], "nextHop": hop}]}})
}

#[test]
fn a_hub_tells_where_its_networks_go() {
    let firewall = "/subscriptions/s/providers/Microsoft.Network/azureFirewalls/fw";
    let nva = "/subscriptions/s/providers/Microsoft.Network/networkVirtualAppliances/nva";
    let table = format!("{HUB}/hubRouteTables/custom");
    let default = format!("{HUB}/hubRouteTables/defaultRouteTable");
    let nets = [connection("/Net/A", true, ""), connection("/net/b", false, ""), connection("/net/c", true, &table)];
    let way = |ways: &BTreeMap<String, (WayOut, String)>, net: &str| ways[net].0;

    let ways = hub_ways(HUB, &nets, &[intent("Internet", firewall)], &[]);
    assert_eq!((way(&ways, "/net/a"), way(&ways, "/net/b")), (WayOut::AzureFirewall, WayOut::Direct));
    assert_eq!(ways["/net/a"].1, firewall.to_ascii_lowercase());
    assert_eq!(way(&hub_ways(HUB, &nets, &[intent("PrivateTraffic", firewall)], &[]), "/net/a"), WayOut::Learned);

    let route = |id: &str, hop: &str| json!({"id": id, "properties": {"routes": [{"destinations": ["0.0.0.0/0"], "nextHop": hop}]}});
    let ways = hub_ways(HUB, &nets, &[], &[route(&default, firewall), route(&table, nva)]);
    assert_eq!((way(&ways, "/net/a"), way(&ways, "/net/c")), (WayOut::AzureFirewall, WayOut::Appliance));
    let cloud = "/subscriptions/s/providers/PaloAltoNetworks.Cloudngfw/firewalls/x";
    assert_eq!(next_hop(cloud).0, WayOut::Appliance);
    assert_eq!(next_hop("/something/else").0, WayOut::UnknownHop);
}
