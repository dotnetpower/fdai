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

fn ways(subnets: &[Value], routes: &[Value], holders: &[Value]) -> Vec<WayOut> {
    map_subnets(subnets, routes, holders).into_iter().map(|n| n.way_out).collect()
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
    let subnets = map_subnets(&[subnet("v", "s", "10.1.0.0/24", "")], &[], &[]);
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
    let subnets = map_subnets(&[row], &[], &[]);
    let net = network("v");
    assert_eq!(watch_of(&subnets, &[net.as_str()], &[(SEEN_FLOW, net.as_str())])[0].0, EgressWatch::Unwatched);
}

fn threat(vendor: &str, class: &str, activity: &str, severity: &str, act: &str, inside: bool) -> Value {
    json!({"Kind": "threat", "Vendor": vendor, "Product": "P", "Class": class, "Activity": activity, "Severity": severity,
        "Act": act, "Inside": inside, "Source": "10.1.0.9", "Destination": "203.0.113.9", "Rows": 3})
}

#[test]
fn threats_of_different_makers_are_read_the_same_way() {
    let subnets = map_subnets(&[subnet("v", "s", "10.1.0.0/24", "")], &[], &[]);
    let read = |row: Value| map_firewall_rows(&[row], &subnets, NOW).1;
    for (row, blocked) in [
        (threat("Palo Alto Networks", "spyware", "THREAT", "4", "reset-both", true), true),
        (threat("Palo Alto Networks", "vulnerability", "THREAT", "5", "alert", true), false),
        (threat("Fortinet", "16384", "utm:ips signature", "7", "dropped", true), true),
        (threat("Check Point", "Anti-Bot", "Anti-Bot", "Very-High", "detect", true), false),
        (threat("Cisco", "430001", "Intrusion Event", "8", "", true), false),
    ] {
        let got = read(row.clone());
        assert_eq!((got.len(), got[0].blocked, got[0].subscription_id.as_str()), (1, blocked, "sub-1"), "{row}");
    }
    assert!(read(threat("Palo Alto Networks", "url", "THREAT", "4", "block-url", true)).is_empty(), "web filtering is no threat");
    assert!(read(threat("Palo Alto Networks", "spyware", "THREAT", "2", "alert", true)).is_empty());
    assert!(read(threat("Fortinet", "x", "utm:ips", "2", "detected", true)).is_empty());
}

#[test]
fn an_address_used_by_two_networks_is_not_assigned_to_either() {
    let rows = [subnet("a", "s", "10.1.0.0/24", ""), subnet("b", "s", "10.1.0.0/24", "")];
    let subnets = map_subnets(&rows, &[], &[]);
    let seen = json!({"Kind": "seen", "Source": "10.1.0.8", "Rows": 5, "Blocked": 0});
    assert!(map_firewall_rows(&[seen.clone()], &subnets, NOW).2.is_empty());
    assert_eq!(map_firewall_rows(&[seen], &subnets[..1], NOW).2, [(SEEN_FIREWALL_ALLOWED, subnets[0].id.clone())]);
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
    let before = map_subnets(&[row.clone()], &[table("/sub/rt", &[("0.0.0.0/0", "VirtualAppliance", "10.0.0.4")])], &[nic]);
    let after = map_subnets(&[row], &[table("/sub/rt", &[("0.0.0.0/0", "Internet", "")])], &[]);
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
