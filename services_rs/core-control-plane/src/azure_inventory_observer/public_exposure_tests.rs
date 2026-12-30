// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

const NET: &str = "/subscriptions/s-1/resourceGroups/rg/providers/Microsoft.Network";

fn rule(name: &str, priority: u32, access: &str, source: &str, port: &str) -> Value {
    json!({ "name": name, "properties": { "direction": "Inbound", "access": access, "priority": priority, "protocol": "Tcp",
        "sourceAddressPrefix": source, "sourcePortRange": "*", "destinationAddressPrefix": "*", "destinationPortRange": port } })
}

fn with(mut rule: Value, field: &str, value: Value) -> Value {
    rule["properties"][field] = value;
    rule
}

fn row(kind: &str, name: &str, properties: Value) -> Value {
    json!({ "id": format!("/subscriptions/s-1/resourceGroups/rg/providers/{kind}/{name}"), "type": kind, "name": name, "properties": properties })
}

fn group(rules: &[Value]) -> Value {
    row("Microsoft.Network/networkSecurityGroups", "nsg", json!({ "securityRules": rules }))
}

/// The ways in, or `unknown`.
fn judge(first: &Value, others: &[Value]) -> Vec<String> {
    let rows: Rows<'_> = std::iter::once(first).chain(others).map(|row| (id_at(row, "/id"), row)).collect();
    match openings(first, &rows) {
        None => vec![String::from("unknown")],
        Some(open) => open.into_iter().map(|way| way.key).collect(),
    }
}

#[test]
fn a_network_group_is_open_only_by_an_inbound_rule_for_the_internet() {
    let open = |rules: &[Value]| judge(&group(rules), &[]);
    let none = [""; 0];
    assert_eq!(open(&[]), none, "a new group without rules is shut");
    assert_eq!(open(&[rule("ssh", 100, "Allow", "*", "22")]), ["rule ssh|TCP 22"]);
    assert_eq!(open(&[rule("half", 100, "Allow", "0.0.0.0/1", "3389")]), ["rule half|TCP 3389"]);
    assert_eq!(open(&[rule("office", 100, "Allow", "10.0.0.0/8", "22"), rule("one", 110, "Allow", "203.0.113.7", "22")]), none);
    assert_eq!(open(&[rule("lb", 100, "Allow", "AzureLoadBalancer", "*")]), none);
    assert_eq!(open(&[with(rule("out", 100, "Allow", "*", "*"), "direction", json!("Outbound"))]), none);
    assert_eq!(open(&[with(rule("ping", 100, "Allow", "*", "*"), "protocol", json!("Icmp"))]), none);
    // Only the ports of the rule count, and digits inside another number are not a port.
    assert_eq!(open(&[rule("app", 100, "Allow", "Internet", "22443")]), ["rule app|TCP 22443"]);
    let many = with(rule("many", 100, "Allow", "Internet", ""), "destinationPortRanges", json!(["8000-8100", "443"]));
    assert_eq!(open(&[many]), ["rule many|TCP 443, 8000-8100"]);
    let all = with(rule("all", 100, "Allow", "Internet", "*"), "protocol", json!("*"));
    assert_eq!(open(&[all]), ["rule all|TCP every port / UDP every port"]);
}

#[test]
fn a_rule_before_another_one_shuts_only_what_it_covers() {
    let open = |rules: &[Value]| judge(&group(rules), &[]);
    let ssh = || rule("ssh", 200, "Allow", "*", "22");
    assert_eq!(open(&[rule("no", 100, "Deny", "*", "*"), ssh()]), [""; 0]);
    assert_eq!(open(&[rule("no", 300, "Deny", "*", "*"), ssh()]), ["rule ssh|TCP 22"], "the later rule comes too late");
    assert_eq!(open(&[rule("no", 100, "Deny", "*", "3389"), ssh()]), ["rule ssh|TCP 22"], "another rule hides nothing");
    assert_eq!(open(&[rule("no", 100, "Deny", "10.0.0.0/8", "*"), ssh()]), ["rule ssh|TCP 22"]);
    assert_eq!(open(&[rule("no", 100, "Deny", "*", "22"), rule("some", 200, "Allow", "*", "20-25")]), ["rule some|TCP 20-21, 23-25"]);
}

#[test]
fn settings_that_were_not_read_are_unknown_and_never_open() {
    for kind in ["Microsoft.Network/networkSecurityGroups", "Microsoft.Storage/storageAccounts", "Microsoft.Network/publicIPAddresses", "Microsoft.App/containerApps"] {
        assert_eq!(judge(&row(kind, "a", json!({})), &[]), ["unknown"], "{kind}");
        assert_eq!(judge(&json!({ "id": "/subscriptions/s-1/a", "type": kind }), &[]), ["unknown"], "{kind}");
    }
    let half = json!({ "provisioningState": "Creating" });
    assert_eq!(judge(&row("Microsoft.Network/networkSecurityGroups", "a", half.clone()), &[]), ["unknown"]);
    assert_eq!(judge(&row("Microsoft.Storage/storageAccounts", "a", half), &[]), ["unknown"]);
    for kind in ["Microsoft.ManagedIdentity/userAssignedIdentities", "Microsoft.Network/virtualNetworks", "Microsoft.Network/privateEndpoints", "Microsoft.Sql/servers"] {
        let settings = json!({ "publicNetworkAccess": "Enabled", "a": 1 });
        assert_eq!(judge(&row(kind, "a", settings), &[]), ["unknown"], "{kind} is not judged here");
    }
}

/// A network card in a subnet with these groups, and its address.
fn card(on_card: Option<&str>, on_subnet: Option<&str>) -> Vec<Value> {
    let group = |name: &str| json!({ "id": format!("{NET}/networkSecurityGroups/{name}") });
    let subnet = format!("{NET}/virtualNetworks/net/subnets/apps");
    vec![
        json!({ "id": format!("{NET}/publicIPAddresses/ip"), "type": "microsoft.network/publicipaddresses", "sku": { "name": "Standard" },
            "properties": { "ipAddress": "203.0.113.9", "ipConfiguration": { "id": format!("{NET}/networkInterfaces/nic/ipConfigurations/main") } } }),
        json!({ "id": format!("{NET}/networkInterfaces/nic"), "name": "nic", "properties": {
            "networkSecurityGroup": on_card.map(group),
            "ipConfigurations": [{ "id": format!("{NET}/networkInterfaces/nic/ipConfigurations/main"),
                "properties": { "privateIPAddress": "10.0.0.4", "subnet": { "id": subnet } } }] } }),
        json!({ "id": format!("{NET}/virtualNetworks/net"), "properties": { "subnets": [
            { "id": subnet, "properties": { "networkSecurityGroup": on_subnet.map(group) } }] } }),
    ]
}

fn named(name: &str, rules: &[Value]) -> Value {
    row("Microsoft.Network/networkSecurityGroups", name, json!({ "securityRules": rules }))
}

#[test]
fn a_public_address_counts_only_when_every_group_lets_the_internet_in() {
    let none = [""; 0];
    let address = |cards: Vec<Value>, groups: &[Value]| judge(&cards[0], &[&cards[1..], groups].concat());
    let free = json!({ "ipAddress": "203.0.113.9", "publicIPAllocationMethod": "Static" });
    assert_eq!(judge(&row("Microsoft.Network/publicIPAddresses", "ip", free), &[]), none, "nothing uses it");
    let bastion = json!({ "ipConfiguration": { "id": format!("{NET}/bastionHosts/b/bastionHostIpConfigurations/c") } });
    assert_eq!(judge(&row("Microsoft.Network/publicIPAddresses", "ip", bastion), &[]), none);

    assert_eq!(address(card(None, None), &[]), none, "a Standard address is shut without a group");
    let mut basic = card(None, None);
    basic[0]["sku"]["name"] = json!("Basic");
    assert_eq!(address(basic, &[]), ["card nic|TCP every port / UDP every port"]);

    let ssh = named("open", &[rule("ssh", 100, "Allow", "*", "20-25")]);
    assert_eq!(address(card(Some("open"), None), std::slice::from_ref(&ssh)), ["card nic|TCP 20-25"]);
    let shut = named("shut", &[]);
    assert_eq!(address(card(Some("open"), Some("shut")), &[ssh.clone(), shut]), none, "the subnet keeps it out");
    let one = named("one", &[rule("one", 100, "Allow", "*", "22"), rule("web", 110, "Allow", "*", "443")]);
    assert_eq!(address(card(Some("open"), Some("one")), &[ssh, one]), ["card nic|TCP 22"]);
    let other = named("open", &[with(rule("ssh", 100, "Allow", "*", "22"), "destinationAddressPrefix", json!("10.0.0.5"))]);
    assert_eq!(address(card(Some("open"), None), &[other]), none, "the rule is for another machine");
    let mine = named("open", &[with(rule("ssh", 100, "Allow", "*", "22"), "destinationAddressPrefix", json!("10.0.0.0/24"))]);
    assert_eq!(address(card(Some("open"), None), &[mine]), ["card nic|TCP 22"]);
    assert_eq!(address(card(Some("open"), None), &[]), ["unknown"], "the group was not read");
    assert_eq!(judge(&card(Some("open"), None)[0], &[]), ["unknown"], "the card was not read");
}

#[test]
fn a_data_service_is_open_only_without_a_limit() {
    let none = [""; 0];
    let storage = |settings: Value| judge(&row("Microsoft.Storage/storageAccounts", "st", settings), &[]);
    let acl = |action: &str| json!({ "defaultAction": action, "ipRules": [] });
    assert_eq!(storage(json!({ "publicNetworkAccess": "Enabled", "networkAcls": acl("Allow"), "allowBlobPublicAccess": false })), ["network"]);
    assert_eq!(storage(json!({ "networkAcls": acl("Allow"), "allowBlobPublicAccess": true })), ["network", "anonymous"]);
    assert_eq!(storage(json!({ "publicNetworkAccess": "Enabled", "networkAcls": acl("Deny"), "allowBlobPublicAccess": true })), none);
    assert_eq!(storage(json!({ "publicNetworkAccess": "Disabled", "networkAcls": acl("Allow") })), none);
    assert_eq!(storage(json!({ "publicNetworkAccess": "SecuredByPerimeter", "networkAcls": acl("Allow") })), none);

    let is_open = |kind: &str, settings: Value| judge(&row(kind, "a", settings), &[]) == ["network"];
    assert!(is_open("Microsoft.KeyVault/vaults", json!({ "vaultUri": "x" })), "Azure leaves a new vault open");
    assert!(!is_open("Microsoft.KeyVault/vaults", json!({ "networkAcls": acl("Deny") })));
    assert!(is_open("Microsoft.DocumentDB/databaseAccounts", json!({ "publicNetworkAccess": "Enabled", "ipRules": [] })));
    assert!(!is_open("Microsoft.DocumentDB/databaseAccounts", json!({ "publicNetworkAccess": "Enabled", "isVirtualNetworkFilterEnabled": true })));
    assert!(is_open("Microsoft.Search/searchServices", json!({ "publicNetworkAccess": "enabled", "networkRuleSet": { "ipRules": [] } })));
    assert!(!is_open("Microsoft.Search/searchServices", json!({ "publicNetworkAccess": "enabled", "networkRuleSet": { "ipRules": [{ "value": "203.0.113.7" }] } })));
    assert!(is_open("Microsoft.ContainerRegistry/registries", json!({ "publicNetworkAccess": "Enabled" })));
    assert!(!is_open("Microsoft.ContainerRegistry/registries", json!({ "publicNetworkAccess": "Disabled" })));
}

#[test]
fn a_disk_is_open_only_while_its_export_link_is_active() {
    let disk = |state: &str, policy: &str| {
        judge(&row("Microsoft.Compute/disks", "d", json!({ "diskState": state, "networkAccessPolicy": policy, "publicNetworkAccess": "Enabled" })), &[])
    };
    assert_eq!(disk("Attached", "AllowAll"), [""; 0], "every new disk has these settings");
    assert_eq!(disk("ActiveSAS", "AllowAll"), ["export"]);
    assert_eq!(disk("ActiveSAS", "DenyAll"), [""; 0]);
}

#[test]
fn an_app_and_a_cluster_are_open_only_without_a_private_network_or_an_address_limit() {
    let none = [""; 0];
    let environment = |is_internal: bool| row("Microsoft.App/managedEnvironments", "env", json!({ "vnetConfiguration": { "internal": is_internal } }));
    let app = |ingress: Value| row("Microsoft.App/containerApps", "app", json!({ "environmentId": environment(true)["id"], "configuration": { "ingress": ingress } }));
    let outside = || app(json!({ "external": true, "transport": "Http", "exposedPort": 0, "targetPort": 8080 }));
    assert_eq!(judge(&outside(), &[environment(false)]), ["ingress|TCP 443"]);
    assert_eq!(judge(&outside(), &[environment(true)]), none);
    assert_eq!(judge(&outside(), &[]), ["unknown"], "the environment was not read");
    assert_eq!(judge(&app(json!({ "external": false })), &[]), none);
    assert_eq!(judge(&app(Value::Null), &[]), none);
    let limited = json!({ "external": true, "ipSecurityRestrictions": [{ "action": "Allow", "ipAddressRange": "203.0.113.0/24" }] });
    assert_eq!(judge(&app(limited), &[environment(false)]), none);

    let cluster = |access: Value| judge(&row("Microsoft.ContainerService/managedClusters", "aks", json!({ "provisioningState": "Succeeded", "apiServerAccessProfile": access })), &[]);
    assert_eq!(cluster(Value::Null), ["api server|TCP 443"]);
    assert_eq!(cluster(json!({ "enablePrivateCluster": true })), none);
    assert_eq!(cluster(json!({ "authorizedIPRanges": ["203.0.113.0/24"] })), none);
}

#[test]
fn a_firewall_is_open_only_by_a_dnat_rule_for_the_internet() {
    let nat = |source: &str| json!({ "name": "web", "sourceAddresses": [source], "destinationPorts": ["8443"], "protocols": ["TCP"], "ipProtocols": ["TCP"] });
    let firewall = |settings: Value| judge(&row("Microsoft.Network/azureFirewalls", "fw", settings), &[]);
    assert_eq!(firewall(json!({ "natRuleCollections": [{ "properties": { "rules": [nat("*")] } }] })), ["nat web|TCP 8443"]);
    assert_eq!(firewall(json!({ "natRuleCollections": [{ "properties": { "rules": [nat("203.0.113.7")] } }] })), [""; 0]);
    let out = json!({ "name": "all", "sourceAddresses": ["*"], "destinationPorts": ["*"], "protocols": ["Any"] });
    assert_eq!(firewall(json!({ "networkRuleCollections": [{ "properties": { "rules": [out] } }] })), [""; 0], "that is the way out");
    let policy = json!({ "ruleCollections": [{ "ruleCollectionType": "FirewallPolicyNatRuleCollection", "rules": [nat("*")] }] });
    assert_eq!(judge(&row("Microsoft.Network/firewallPolicies/ruleCollectionGroups", "g", policy), &[]), ["nat web|TCP 8443"]);
}

#[test]
fn a_gateway_is_open_on_the_ports_of_its_public_listeners() {
    let gateway = |front: Value| {
        row("Microsoft.Network/applicationGateways", "gw", json!({
            "frontendIPConfigurations": [{ "id": "/f", "properties": front }],
            "frontendPorts": [{ "id": "/p443", "properties": { "port": 443 } }, { "id": "/p80", "properties": { "port": 80 } }],
            "httpListeners": [{ "properties": { "frontendIPConfiguration": { "id": "/f" }, "frontendPort": { "id": "/p443" } } }],
            "gatewayIPConfigurations": [{ "properties": { "subnet": { "id": format!("{NET}/virtualNetworks/net/subnets/apps") } } }],
        }))
    };
    let public = || gateway(json!({ "publicIPAddress": { "id": "/ip" } }));
    let network = |name| card(None, name).remove(2);
    assert_eq!(judge(&public(), &[network(None)]), ["listener|TCP 443"]);
    assert_eq!(judge(&public(), &[network(Some("shut")), named("shut", &[])]), [""; 0]);
    assert_eq!(judge(&public(), &[]), ["unknown"]);
    assert_eq!(judge(&gateway(json!({ "privateIPAddress": "10.0.0.9" })), &[]), [""; 0]);
}
