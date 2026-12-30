// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented records of several firewall makers. No real customer, network, or log is used.
use fdai_http_runtime::serde_json::json;

use super::*;

const NOW: i64 = 1_780_272_000_000;

fn network(name: &str) -> String {
    format!("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.network/virtualnetworks/{name}")
}

fn subnet(net: &str, name: &str, prefix: &str, table: &str) -> Value {
    json!({"network": network(net), "subnet": name, "prefix": prefix, "routeTable": table, "delegation": ""})
}

fn table(id: &str, routes: &[(&str, &str, &str)]) -> Value {
    let routes: Vec<Value> = routes
        .iter()
        .map(|(prefix, kind, hop)| json!({"properties": {"addressPrefix": prefix, "nextHopType": kind, "nextHopIpAddress": hop}}))
        .collect();
    json!({"id": id, "routes": routes})
}

fn map(subnets: &[Value], routes: &[Value], holders: &[Value]) -> Vec<Subnet> {
    map_subnets(subnets, routes, holders, &LearnedRoutes::default())
}

fn ways(subnets: &[Value], routes: &[Value], holders: &[Value]) -> Vec<WayOut> {
    map(subnets, routes, holders).into_iter().map(|n| n.way_out).collect()
}

#[test]
fn the_next_hop_tells_who_guards_a_subnet() {
    let nic = json!({"id": "/nic-a", "type": "microsoft.network/networkinterfaces", "address": "10.0.0.4", "machine": "/vm-fw"});
    let azfw = json!({"id": "/fw", "type": "microsoft.network/azurefirewalls", "address": "10.0.1.4", "machine": ""});
    let one = |routes: &[(&str, &str, &str)]| ways(&[subnet("v", "s", "10.1.0.0/24", "/rt")], &[table("/rt", routes)], &[nic.clone(), azfw.clone()]);
    let default = "0.0.0.0/0";
    assert_eq!(one(&[(default, "VirtualAppliance", "10.0.0.4")]), [WayOut::Appliance]);
    assert_eq!(one(&[(default, "VirtualAppliance", "10.0.1.4")]), [WayOut::AzureFirewall]);
    assert_eq!(one(&[(default, "VirtualAppliance", "10.0.9.9")]), [WayOut::UnknownHop]);
    assert_eq!(one(&[(default, "VirtualNetworkGateway", "")]), [WayOut::Gateway]);
    assert_eq!(one(&[(default, "Internet", "")]), [WayOut::Direct]);
    assert_eq!(one(&[]), [WayOut::Direct]);
    assert_eq!(one(&[(default, "None", "")]), [], "nothing leaves");
    let halves = [(default, "VirtualAppliance", "10.0.0.4"), ("0.0.0.0/1", "Internet", ""), ("128.0.0.0/1", "Internet", "")];
    assert_eq!(one(&halves), [WayOut::Direct], "the halves win over the default route");
    let one_service = [(default, "VirtualAppliance", "10.0.0.4"), ("203.0.113.0/24", "Internet", "")];
    assert_eq!(one(&one_service), [WayOut::Appliance], "one narrow exception is no bypass");
    assert_eq!(ways(&[subnet("v", "s", "10.1.0.0/24", "/hidden")], &[], &[]), [WayOut::UnknownHop], "an unreadable table is not an open way");
    assert_eq!(ways(&[subnet("v", "AzureFirewallSubnet", "10.1.0.0/24", "")], &[], &[]), []);
}

fn watch_of(subnets: &[Subnet], flow_logs: &[&str], seen: &[(&str, &str)]) -> Vec<(EgressWatch, Vec<String>)> {
    let targets = flow_logs.iter().map(|f| (*f).to_string()).collect();
    build_paths(subnets, &targets, &|kind, key| seen.contains(&(kind, key))).into_iter().map(|p| (p.watch, p.watched_by)).collect()
}

#[test]
fn a_way_out_counts_as_watched_only_by_records_of_its_own_allowed_traffic() {
    let net = network("v");
    let id = format!("{net}/subnets/s");
    let subnets = map(&[subnet("v", "s", "10.1.0.0/24", "")], &[], &[]);
    let first = |flow_logs: &[&str], seen: &[(&str, &str)]| watch_of(&subnets, flow_logs, seen).remove(0).0;
    assert_eq!(first(&[], &[]), EgressWatch::Unwatched);
    assert_eq!(first(&[net.as_str()], &[]), EgressWatch::Waiting);
    assert_eq!(first(&[], &[(SEEN_FLOW, net.as_str())]), EgressWatch::Watched);
    assert_eq!(first(&[], &[(SEEN_FLOW, "/another")]), EgressWatch::Unwatched);
    assert_eq!(first(&[], &[(SEEN_FIREWALL_BLOCKED, id.as_str())]), EgressWatch::BlockedOnly);
    assert_eq!(first(&[], &[(SEEN_FIREWALL_BLOCKED, id.as_str()), (SEEN_FIREWALL_ALLOWED, id.as_str())]), EgressWatch::Watched);
}

#[test]
fn flow_logs_do_not_cover_apps() {
    let mut row = subnet("v", "s", "10.1.0.0/24", "");
    row["delegation"] = json!("microsoft.app/environments");
    let subnets = map(&[row], &[], &[]);
    let net = network("v");
    assert_eq!(watch_of(&subnets, &[net.as_str()], &[(SEEN_FLOW, net.as_str())])[0].0, EgressWatch::Unwatched);
}

#[test]
fn a_firewall_whose_words_are_unknown_does_not_watch() {
    let id = format!("{}/subnets/s", network("v"));
    let subnets = map(&[subnet("v", "s", "10.1.0.0/24", "")], &[], &[]);
    let seen = [(SEEN_FIREWALL_UNREAD, id.as_str()), (SEEN_FIREWALL_BLOCKED, id.as_str())];
    assert_eq!(watch_of(&subnets, &[], &seen)[0].0, EgressWatch::Unreadable);
}

#[test]
fn a_learned_route_is_neither_open_nor_guarded() {
    let hub_fw = "/subscriptions/s/providers/microsoft.network/azurefirewalls/hub";
    let row = |table: &str| [subnet("v", "s", "10.1.0.0/24", table)];
    let closed = json!({"id": "/rt", "routes": [], "noLearned": true});
    let to = |learned: &LearnedRoutes, table: &str, routes: &[Value]| {
        let n = map_subnets(&row(table), routes, &[], learned).remove(0);
        (n.way_out, n.guard_id, n.unread)
    };
    let mut learned = LearnedRoutes { networks: BTreeSet::from([network("v")]), ..LearnedRoutes::default() };
    assert_eq!(to(&learned, "", &[]), (WayOut::Learned, String::new(), false));
    assert_eq!(to(&learned, "/rt", &[closed.clone()]), (WayOut::Direct, String::new(), false), "the table refuses learned routes");
    learned.hubs_unread = true;
    assert!(to(&learned, "", &[]).2, "a hub that did not answer proves nothing");
    learned.hubs.insert(network("v"), (WayOut::AzureFirewall, hub_fw.to_string()));
    assert_eq!(to(&learned, "", &[]), (WayOut::AzureFirewall, hub_fw.to_string(), false));
    assert_eq!(to(&learned, "/rt", &[table("/rt", &[("0.0.0.0/0", "Internet", "")])]).0, WayOut::Direct, "its own route wins");
    let with_gateway = [subnet("v", "GatewaySubnet", "10.1.9.0/24", ""), subnet("v", "s", "10.1.0.0/24", "")];
    assert_eq!(map(&with_gateway, &[], &[])[0].way_out, WayOut::Learned);
}

#[test]
fn a_hub_that_did_not_answer_is_not_a_removed_firewall() {
    let row = [subnet("v", "s", "10.1.0.0/24", "")];
    let mut learned = LearnedRoutes { networks: BTreeSet::from([network("v")]), ..LearnedRoutes::default() };
    learned.hubs.insert(network("v"), (WayOut::Appliance, String::from("/hub/nva")));
    let mut state = EgressPathState::default();
    state.remember(&map_subnets(&row, &[], &[], &learned), &BTreeSet::new(), NOW);
    learned.hubs.clear();
    learned.hubs_unread = true;
    let unread = map_subnets(&row, &[], &[], &learned);
    assert!(state.bypasses(&unread, &[], NOW).is_empty());
    state.remember(&unread, &BTreeSet::new(), NOW);
    learned.hubs_unread = false;
    learned.hubs.insert(network("v"), (WayOut::Direct, String::new()));
    assert_eq!(state.bypasses(&map_subnets(&row, &[], &[], &learned), &[], NOW).len(), 1);
}

#[test]
fn a_quiet_moment_is_no_unreadable_firewall() {
    let log = |source: &str, reason: &str, seen_ms| UnreadLog { source: source.into(), reason: reason.into(), sample: String::new(), seen_ms };
    let names = |before: &[UnreadLog], now: &[UnreadLog], readable: &[&str]| -> Vec<String> {
        unread_logs(before, now, &|name| readable.contains(&name), NOW).into_iter().map(|l| l.source).collect()
    };
    assert_eq!(names(&[], &[log("Cisco ASA", "no_traffic", NOW)], &[]), ["Cisco ASA"]);
    assert!(names(&[], &[log("Cisco ASA", "no_traffic", NOW), log("Cisco", "syslog", NOW)], &["cisco asa", "cisco"]).is_empty());
    assert_eq!(names(&[], &[log("Cisco ASA", "unknown_action", NOW)], &["cisco asa"]), ["Cisco ASA"]);
    assert_eq!(names(&[log("A", "syslog", NOW - 60_000)], &[], &[]), ["A"]);
    assert!(names(&[log("A", "syslog", NOW - DAY_MS - 1)], &[], &[]).is_empty());
}

#[test]
fn only_names_of_own_services_are_own() {
    let own = BTreeSet::from([(String::from("microsoft.storage/storageaccounts"), String::from("mine"))]);
    assert!(is_own_host("mine.blob.core.windows.net", &own));
    assert!(is_own_host("MINE.blob.core.windows.net:443", &own));
    assert!(!is_own_host("someoneelse.blob.core.windows.net", &own));
    assert!(!is_own_host("mine.vault.azure.net", &own));
    assert!(!is_own_host("mine.blob.core.windows.net.example.invalid", &own));
}

#[test]
fn a_subnet_that_left_its_firewall_is_reported_once_and_with_the_caller() {
    let row = subnet("v", "s", "10.1.0.0/24", "/sub/rt");
    let nic = json!({"id": "/nic", "type": "microsoft.network/networkinterfaces", "address": "10.0.0.4", "machine": "/vm-fw"});
    let before = map(&[row.clone()], &[table("/sub/rt", &[("0.0.0.0/0", "VirtualAppliance", "10.0.0.4")])], &[nic]);
    let after = map(&[row], &[table("/sub/rt", &[("0.0.0.0/0", "Internet", "")])], &[]);
    let event = MandatoryArmEvent {
        timestamp_ms: NOW - 1,
        caller: String::from("someone@example.invalid"),
        resource_id: String::from("/sub/RT/routes/default"),
        ..MandatoryArmEvent::default()
    };
    let mut state = EgressPathState::default();
    assert!(state.bypasses(&after, &[], NOW).is_empty(), "a network that never had a firewall");
    state.remember(&before, &BTreeSet::from([String::from("/vm-fw")]), NOW);
    assert!(state.bypasses(&before, &[], NOW).is_empty());
    let found = state.bypasses(&after, &[event], NOW);
    assert_eq!((found.len(), found[0].guard.as_str(), found[0].caller.as_str()), (1, "vm-fw", "someone@example.invalid"));
    state.remember(&after, &BTreeSet::new(), NOW);
    assert!(state.bypasses(&after, &[], NOW).is_empty());
    assert!(state.appliance_ids().contains("/vm-fw"));
    state.remember(&after, &BTreeSet::new(), NOW + FORGET_AFTER_MS + 1);
    assert!(state.appliance_ids().is_empty());
}

#[test]
fn machines_behind_a_load_balancer_are_found() {
    let set = "/subscriptions/s/providers/microsoft.compute/virtualmachinescalesets/fw";
    let pools = json!([{"properties": {"backendIPConfigurations": [
        {"id": "/x/providers/microsoft.network/networkinterfaces/nic1/ipconfigurations/a"},
        {"id": format!("{set}/virtualmachines/0/networkinterfaces/n/ipconfigurations/a")}]}}]);
    let (cards, sets) = pool_members(&json!({"pools": pools.to_string()}));
    assert_eq!(cards, BTreeSet::from([String::from("/x/providers/microsoft.network/networkinterfaces/nic1")]));
    assert_eq!(sets, BTreeSet::from([String::from(set)]));
}
