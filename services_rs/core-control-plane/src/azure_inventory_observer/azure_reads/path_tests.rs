// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

const SPOKE: &str = "/s/providers/microsoft.network/virtualnetworks/spoke";
const DATA: &str = "/s/providers/microsoft.network/virtualnetworks/data";
const HUB: &str = "/s/providers/microsoft.network/virtualnetworks/hub";

fn rule(name: &str, direction: &str, priority: i64, access: &str, from: &str, to: &str, port: &str) -> Value {
    json!({"name": name, "properties": {"direction": direction, "priority": priority, "access": access, "protocol": "*",
        "sourceAddressPrefix": from, "destinationAddressPrefix": to, "sourcePortRange": "*", "destinationPortRange": port}})
}

fn nsg(id: &str, rules: Value) -> Value {
    json!({"id": id, "properties": {"securityRules": rules, "defaultSecurityRules": [
        rule("AllowVnetInBound", "Inbound", 65_000, "Allow", "VirtualNetwork", "VirtualNetwork", "*"),
        rule("DenyAllInBound", "Inbound", 65_500, "Deny", "*", "*", "*"),
        rule("AllowVnetOutBound", "Outbound", 65_000, "Allow", "VirtualNetwork", "VirtualNetwork", "*"),
        rule("AllowInternetOutBound", "Outbound", 65_001, "Allow", "*", "Internet", "*"),
        rule("DenyAllOutBound", "Outbound", 65_500, "Deny", "*", "*", "*"),
    ]}})
}

fn network(id: &str, range: &str, subnet: Value, peers: &[(&str, &str, &str)]) -> Value {
    let peerings: Vec<Value> = peers.iter().map(|(to, range, state)| json!({"properties": {"peeringState": state, "remoteVirtualNetwork": {"id": to}, "remoteAddressSpace": {"addressPrefixes": [range]}}})).collect();
    json!({"id": id, "spaces": [range], "subnets": [{"id": format!("{id}/subnets/a"), "name": "a", "properties": subnet}], "peerings": peerings})
}

fn net(peered: &str, data_rules: Value, routes: Value) -> Net {
    Net {
        networks: vec![
            network(SPOKE, "10.1.0.0/16", json!({"routeTable": {"id": "/rt"}, "networkSecurityGroup": {"id": "/nsg-app"}}), &[(DATA, "10.2.0.0/16", peered), (HUB, "10.0.0.0/16", "Connected")]),
            network(DATA, "10.2.0.0/16", json!({"networkSecurityGroup": {"id": "/nsg-data"}}), &[(SPOKE, "10.1.0.0/16", peered)]),
        ],
        groups: vec![nsg("/nsg-app", json!([])), nsg("/nsg-data", data_rules)],
        tables: vec![json!({"id": "/rt", "properties": {"routes": routes}})],
    }
}

fn vm(name: &str, network: &str, ip: &str) -> End {
    End { label: name.into(), address: Some(Addr::Ip(ip.parse().unwrap())), subnet: format!("{network}/subnets/a"), vm: format!("/vm/{name}"), power: "PowerState/running".into(), ..End::default() }
}

fn told(net: &Net, from: &End, to: &End, hop: Option<&Hop>) -> String {
    step_lines(&steps_of(net, from, to, 5432, "tcp", hop), from, to, 5432, "tcp").join("\n")
}

#[test]
fn an_open_way_says_so_and_a_block_names_its_rule() {
    let (app, data) = (vm("app", SPOKE, "10.1.0.4"), vm("data", DATA, "10.2.0.4"));
    let open = told(&net("Connected", json!([]), json!([])), &app, &data, None);
    assert!(open.contains("app (10.1.0.4) to data (10.2.0.4), tcp port 5432: NOT BLOCKED"), "{open}");
    assert!(open.contains("rule AllowVnetOutBound (65000, Allow)") && open.contains("the way back is Connected"), "{open}");
    // The first rule that fits decides, and another port does not.
    let rules = json!([rule("other-port", "Inbound", 100, "Deny", "*", "*", "22"), rule("no-database", "Inbound", 200, "Deny", "10.1.0.0/16", "*", "5000-6000"), rule("late", "Inbound", 300, "Allow", "*", "*", "*")]);
    let blocked = told(&net("Connected", rules, json!([])), &app, &data, None);
    assert!(blocked.contains("BLOCKED by rules on the way in: NSG nsg-data on subnet data/a: rule no-database (200, Deny)"), "{blocked}");
}

#[test]
fn a_cut_peering_and_a_machine_that_is_off_block() {
    let (app, mut data) = (vm("app", SPOKE, "10.1.0.4"), vm("data", DATA, "10.2.0.4"));
    let cut = told(&net("Disconnected", json!([]), json!([])), &app, &data, None);
    assert!(cut.contains("BLOCKED by") && cut.contains("the peering from spoke to data is Disconnected"), "{cut}");
    let far = told(&net("Connected", json!([]), json!([])), &app, &vm("far", "/s/providers/microsoft.network/virtualnetworks/none", "10.9.0.4"), None);
    assert!(far.contains("no peering with none and no route"), "{far}");
    data.power = "PowerState/deallocated".into();
    assert!(told(&net("Connected", json!([]), json!([])), &app, &data, None).contains("VM data is PowerState/deallocated"));
}

#[test]
fn an_own_route_wins_and_its_appliance_has_to_run() {
    let routes = json!([{"name": "to-firewall", "properties": {"addressPrefix": "10.2.0.0/16", "nextHopType": "VirtualAppliance", "nextHopIpAddress": "10.0.0.4"}}]);
    let net = net("Connected", json!([]), routes);
    let (app, data) = (vm("app", SPOKE, "10.1.0.4"), vm("data", DATA, "10.2.0.4"));
    assert_eq!(net.route(&app.subnet, data.address.unwrap(), false).1, "10.0.0.4");
    let hop = |power: &str| Hop { name: "load balancer lb".into(), machines: vec![("fw".into(), power.into())], network: HUB.into() };
    let off = told(&net, &app, &data, Some(&hop("PowerState/deallocated")));
    assert!(off.contains("BLOCKED by route: route to-firewall (10.2.0.0/16) of the route table sends it to 10.0.0.4, which is load balancer lb, VM fw is PowerState/deallocated"), "{off}");
    let runs = told(&net, &app, &data, Some(&hop("PowerState/running")));
    assert!(runs.contains("NO BLOCK FOUND, but not known: rules of the appliance"), "{runs}");
    assert!(told(&net, &app, &data, None).contains("nothing in the observed subscriptions holds this address"));
}

#[test]
fn what_the_configuration_does_not_tell_is_not_guessed() {
    let (app, data) = (vm("app", SPOKE, "10.1.0.4"), vm("data", DATA, "10.2.0.4"));
    let tagged = |access: &str| rule("by-tag", "Outbound", 100, access, "*", "Storage", "*");
    let mut net = net("Connected", json!([]), json!([]));
    let to_internet = End { label: "x".into(), address: Some(Addr::Public), ..End::default() };
    net.groups[0]["properties"]["securityRules"] = json!([tagged("Deny")]);
    assert!(told(&net, &app, &to_internet, None).contains("rule by-tag (100, Deny) may apply before"));
    // A tag of a service never means a private address, and a rule that agrees changes nothing.
    assert!(told(&net, &app, &data, None).contains("NOT BLOCKED"));
    net.groups[0]["properties"]["securityRules"] = json!([tagged("Allow")]);
    assert!(told(&net, &app, &to_internet, None).contains("NOT BLOCKED"));
    let nowhere = End { label: "y".into(), ..End::default() };
    assert!(told(&net, &app, &nowhere, None).contains("the address of y is not known"));
}

#[test]
fn groups_of_interfaces_are_told_apart() {
    let mut own = rule("web-only", "Inbound", 100, "Deny", "", "*", "*");
    own["properties"]["sourceApplicationSecurityGroups"] = json!([{"id": "/asg/WEB"}]);
    let net = net("Connected", json!([own]), json!([]));
    let (mut app, data) = (vm("app", SPOKE, "10.1.0.4"), vm("data", DATA, "10.2.0.4"));
    assert!(told(&net, &app, &data, None).contains("NOT BLOCKED"));
    app.card = json!({"ipConfigurations": [{"properties": {"applicationSecurityGroups": [{"id": "/asg/web"}]}}]});
    assert!(told(&net, &app, &data, None).contains("rule web-only (100, Deny)"));
}

#[test]
fn from_the_internet_a_public_address_is_needed() {
    let net = net("Connected", json!([rule("ssh", "Inbound", 100, "Allow", "Internet", "*", "5432")]), json!([]));
    let internet = End { label: "the Internet".into(), address: Some(Addr::Public), ..End::default() };
    let mut data = vm("data", DATA, "10.2.0.4");
    assert!(told(&net, &internet, &data, None).contains("BLOCKED by public address: data has no public address"));
    data.card = json!({"ipConfigurations": [{"properties": {"publicIPAddress": {"id": "/pip"}}}]});
    let open = told(&net, &internet, &data, None);
    assert!(open.contains("NOT BLOCKED") && open.contains("rule ssh (100, Allow)"), "{open}");
}

#[test]
fn a_private_endpoint_needs_its_name_too() {
    let net = net("Connected", json!([rule("none", "Inbound", 100, "Deny", "*", "*", "*")]), json!([]));
    let (app, mut store) = (vm("app", SPOKE, "10.1.0.4"), vm("store", DATA, "10.2.0.9"));
    (store.vm, store.endpoint) = (String::new(), "/pe/store".into());
    let way = told(&net, &app, &store, None);
    assert!(way.contains("next hop InterfaceEndpoint") && way.contains("does not apply its NSG to private endpoints") && way.contains("NOT BLOCKED"), "{way}");
    let config = |ip: &str| vec![json!({"properties": {"privateDnsZoneId": "/Zones/z.net", "recordSets": [{"fqdn": "store.z.net", "ipAddresses": [ip]}]}})];
    let is = |configs: &[Value], linked: &[String], dns: &[&str]| name_steps(configs, linked, dns, &app, &store).iter().map(|step| step.is).collect::<Vec<_>>();
    let linked = [format!("/zones/z.net|{SPOKE}")];
    assert_eq!(is(&config("10.2.0.9"), &linked, &[]), [Is::Open, Is::Open]);
    assert_eq!(is(&config("10.2.0.9"), &[], &[]), [Is::Open, Is::Blocked]);
    assert_eq!(is(&config("10.2.0.9"), &[], &["10.0.0.5"]), [Is::Open, Is::Unknown]);
    assert_eq!(is(&config("20.1.1.1"), &linked, &[]), [Is::Blocked, Is::Open]);
    assert_eq!(is(&[], &linked, &[]), [Is::Unknown]);
}

#[test]
fn azure_has_the_last_word() {
    let of = "rules on the way in";
    let asked = |is: Is, access: &str| {
        let mut steps = vec![Step { of, is, why: "rule deny-x (100) may apply".into() }, Step { of: "route", is: Is::Open, why: "direct".into() }];
        let line = settled(&mut steps, of, "into the target", &json!({"access": access, "ruleName": "securityRules/deny-x"}));
        (line, steps.iter().map(|step| step.is).collect::<Vec<_>>())
    };
    let (line, steps) = asked(Is::Blocked, "Deny");
    assert!(line.contains("into the target: Deny by rule deny-x, the same as worked out here") && steps == [Is::Blocked, Is::Open], "{line}");
    let (line, steps) = asked(Is::Blocked, "Allow");
    assert!(line.contains("NOT the same as worked out here, and Azure is right") && steps == [Is::Open, Is::Open, Is::Open], "{line}");
    let (line, steps) = asked(Is::Unknown, "Deny");
    assert!(line.contains("which settles what the configuration did not tell") && steps == [Is::Open, Is::Blocked, Is::Open], "{line}");
}

#[test]
fn the_drawing_has_names_and_no_sentences() {
    let (app, data) = (vm("app", SPOKE, "10.1.0.4"), vm("data", DATA, "10.2.0.4"));
    let net = net("Connected", json!([rule("no-db", "Inbound", 100, "Deny", "*", "*", "*")]), json!([]));
    let way = drawn(&steps_of(&net, &app, &data, 5432, "tcp", None), &app, &data, 5432, "tcp");
    assert_eq!((&way["from"], &way["port"]), (&json!({"name": "app", "address": "10.1.0.4"}), &json!(5432)));
    let of = |of: &str| way["steps"].as_array().unwrap().iter().find(|step| step["of"] == of).unwrap().clone();
    assert_eq!(of("rules on the way in"), json!({"of": "rules on the way in", "is": "blocked", "names": "nsg-data · no-db"}));
    assert_eq!(of("power")["names"], "app");
}

#[test]
fn a_private_address_far_away_is_not_in_the_network() {
    let app = vm("app", SPOKE, "10.1.0.4");
    let far = vm("far", "/s/providers/microsoft.network/virtualnetworks/none", "10.9.0.4");
    let of = |net: &Net| steps_of(net, &app, &far, 443, "tcp", None).into_iter().find(|step| step.of == "rules on the way out").unwrap();
    let mut net = net("Connected", json!([]), json!([]));
    let step = of(&net);
    assert!(step.is == Is::Blocked && step.why.contains("DenyAllOutBound"), "{}", step.why);
    // Behind a gateway it may belong to the network, and only Azure knows that.
    net.networks[0]["subnets"].as_array_mut().unwrap().push(json!({"id": format!("{SPOKE}/subnets/gatewaysubnet"), "name": "GatewaySubnet", "properties": {"ipConfigurations": [{"id": "/gw"}]}}));
    assert!(of(&net).is == Is::Unknown);
}

#[test]
fn two_networks_with_the_same_range_say_so() {
    let mut net = net("Connected", json!([]), json!([]));
    let (app, twin) = (vm("app", SPOKE, "10.1.0.4"), vm("twin", DATA, "10.1.0.4"));
    assert!(shared_range(&net, &app, &vm("data", DATA, "10.2.0.4")).is_none());
    net.networks[1]["spaces"] = json!(["10.1.0.0/16"]);
    let step = shared_range(&net, &app, &twin).unwrap();
    assert!(step.is == Is::Blocked && step.why.contains("own network spoke (10.1.0.0/16)"), "{}", step.why);
}

#[test]
fn a_service_is_found_by_its_subnet_or_its_address() {
    let own = json!({"a": 1, "vnet": {"infrastructureSubnetId": "/x/virtualNetworks/V/subnets/S"}, "staticIp": "10.3.0.7"});
    assert_eq!(first_subnet(&own).as_deref(), Some("/x/virtualnetworks/v/subnets/s"));
    assert_eq!(first_private_address(&own), Some(Ipv4Addr::new(10, 3, 0, 7)));
}

/// Reads the real Azure: `FDAI_TEST_PATHS` is a file with `subscriptions`, `reads` and the sign-in `token`.
#[tokio::test]
#[ignore = "needs an Azure sign-in"]
async fn a_real_way_is_followed() {
    let Ok(file) = std::env::var("FDAI_TEST_PATHS") else {
        println!("not checked: FDAI_TEST_PATHS is not set");
        return;
    };
    let asked: Value = serde_json::from_slice(&std::fs::read(file).expect("file")).expect("json");
    let scope: Vec<ReadScope> = strings(&asked, "subscriptions").into_iter().map(|id| ReadScope { subscription: id.into(), ..ReadScope::default() }).collect();
    let reader = Reader { base: "https://management.azure.com", token: asked["token"].as_str().expect("token"), scope: &scope };
    let all = asked["reads"].as_array().expect("reads").iter().map(|read| async {
        let checked = checked_read(read, &scope).expect("checked");
        let found = reader.run(&checked).await;
        (checked, found)
    });
    for (read, found) in futures_util::future::join_all(all).await {
        println!("== {} {} ms {}\n{}\nnote: {}", read["title"], found["ms"], found["error"], strings(&found, "lines").join("\n"), found["note"]);
    }
}
