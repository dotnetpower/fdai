// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Puts an application gateway with a web application firewall in front of web servers that have none.
//!
//! The gateway starts closed. It gets its own subnet, whose security group lets in only Azure itself and
//! the virtual network, and no server and no DNS name changes. So nothing that works now can break. A
//! person lets in one address to test the way through the gateway. A certificate, the opening to the
//! internet and the change of the DNS name are later decisions of a person.
//!
//! Azure keeps everything together as one deployment stack, so one request takes all of it away again.

use crate::waf_rules::{Effect, Mitigation};
use serde_json::{json, Value};
use core::net::Ipv4Addr;

pub const DEPLOY: &str = "ops.deploy-waf-gateway";
pub const NETWORK: &str = "microsoft.network/virtualnetworks";
/// The parameter with the inventory ids of the web servers.
pub const SERVERS: &str = "servers";
pub const MAX_SERVERS: usize = 10;
/// The subnet that the gateway needs for itself.
pub const SUBNET: &str = "snet-fdai-waf";
/// The newest rule set that every published rule names.
const RULE_SET: (&str, &str) = ("Microsoft_DefaultRuleSet", "2.1");
const API: &str = "2024-05-01";

/// The first address and the length of a block such as `10.0.0.0/16`.
fn block(prefix: &str) -> Option<(u32, u32)> {
    let (address, length) = prefix.trim().split_once('/')?;
    let length = length.parse::<u32>().ok().filter(|length| *length <= 32)?;
    Some((u32::from(address.parse::<Ipv4Addr>().ok()?), length))
}

fn last(first: u32, length: u32) -> u32 {
    first | u32::MAX.checked_shr(length).unwrap_or(0)
}

/// A free block for the subnet. Microsoft recommends `/24`, and a small gateway works with `/26`.
fn free_block(space: &[String], used: &[String]) -> Option<String> {
    let used: Vec<(u32, u32)> = used.iter().filter_map(|prefix| block(prefix)).map(|(first, length)| (first, last(first, length))).collect();
    for wanted in [24_u32, 25, 26] {
        let size = 1_u32 << (32 - wanted);
        for (start, length) in space.iter().filter_map(|prefix| block(prefix)).filter(|(_, length)| *length <= wanted) {
            let end = last(start, length);
            let mut first = start;
            loop {
                let until = last(first, wanted);
                match used.iter().filter(|(from, to)| *from <= until && first <= *to).map(|(_, to)| *to).max() {
                    None => return Some(format!("{}/{wanted}", Ipv4Addr::from(first))),
                    Some(to) => match (to | (size - 1)).checked_add(1).filter(|next| *next <= end && *next > first) {
                        Some(next) => first = next,
                        None => break,
                    },
                }
            }
        }
    }
    None
}

fn prefixes(fields: &Value, one: &str, many: &str) -> Vec<String> {
    let single = fields[one].as_str().into_iter();
    single.chain(fields[many].as_array().into_iter().flatten().filter_map(Value::as_str)).map(String::from).collect()
}

/// What a virtual network shows about our gateway, and its address ranges. `None` means that the answer
/// does not hold the subnets.
#[must_use]
pub fn state(properties: &Value) -> Option<Value> {
    let subnets = properties["subnets"].as_array()?;
    let space = prefixes(&properties["addressSpace"], "", "addressPrefixes");
    let ours = subnets.iter().find(|subnet| subnet["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(SUBNET)));
    let gateway = ours.map(|subnet| {
        let fields = &subnet["properties"];
        let has = |list: &str| fields[list].as_array().is_some_and(|all| !all.is_empty());
        json!({
            "subnet": prefixes(fields, "addressPrefix", "addressPrefixes").first(),
            "attached": has("applicationGatewayIPConfigurations"),
        })
    });
    let mut used: Vec<String> = subnets.iter()
        .filter(|subnet| !subnet["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(SUBNET)))
        .flat_map(|subnet| prefixes(&subnet["properties"], "addressPrefix", "addressPrefixes"))
        .collect();
    used.sort();
    Some(json!({"gateway": gateway, "_space": space, "_used": used}))
}

/// The resource of our gateway beside a virtual network, when the network shows its subnet.
#[must_use]
pub fn gateway_of(network: &str, properties: &Value) -> Option<String> {
    let (group, name) = network.split_once("/microsoft.network/virtualnetworks/").filter(|(_, name)| !name.contains('/'))?;
    let subnets = properties["subnets"].as_array()?;
    let ours = subnets.iter().any(|subnet| subnet["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(SUBNET)));
    ours.then(|| format!("{group}/microsoft.network/applicationgateways/{}", part_name("agw", name)))
}

/// Adds the gateway to what the inventory shows of its network. Azure's list learns of the subnet at
/// once, but can keep a network without the gateway in it for more than an hour.
pub fn add_gateway(properties: &mut Value, gateway: &Value) {
    let here = |one: &&Value| one["properties"]["subnet"]["id"].as_str().and_then(|id| id.rsplit('/').next())
        .is_some_and(|name| name.eq_ignore_ascii_case(SUBNET));
    let Some(found) = gateway["gatewayIPConfigurations"].as_array().into_iter().flatten().find(here) else {
        return;
    };
    if gateway["provisioningState"] != "Succeeded" {
        return;
    }
    for subnet in properties["subnets"].as_array_mut().into_iter().flatten() {
        if subnet["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(SUBNET)) {
            subnet["properties"]["applicationGatewayIPConfigurations"] = json!([{"id": found["id"]}]);
        }
    }
}

/// The gateway to deploy, or `None` when it is there.
///
/// # Errors
/// Returns a stable code when the network cannot take the gateway.
pub fn goal(current: &Value) -> Result<Option<Value>, &'static str> {
    let gateway = &current["gateway"];
    if gateway["attached"] == true {
        return Ok(None);
    }
    if !gateway.is_null() {
        return Err("an_unfinished_gateway_is_in_this_network");
    }
    if current.get("_backends").is_some_and(|servers| servers.as_array().is_none_or(Vec::is_empty)) {
        return Err("no_private_address_of_the_servers");
    }
    let list = |name: &str| -> Vec<String> {
        current[name].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
    };
    let subnet = free_block(&list("_space"), &list("_used")).ok_or("no_free_address_range_for_the_gateway")?;
    Ok(Some(json!({"gateway": {"subnet": subnet, "attached": true}})))
}

/// The name of the deployment stack for a virtual network.
#[must_use]
pub fn stack_name(network: &str) -> String {
    let name = network.rsplit('/').next().unwrap_or("");
    format!("fdai-waf-{}", name.chars().take(70).collect::<String>())
}

/// The name of a part of the gateway, such as `agw`, `nsg`, `pip` or `waf`.
#[must_use]
pub fn part_name(kind: &str, network: &str) -> String {
    let name = network.rsplit('/').next().unwrap_or("");
    format!("{kind}-fdai-waf-{}", name.chars().take(60).collect::<String>())
}

/// The list price names one hour of the gateway without traffic.
pub const PRICE_METER: &str = "Standard Fixed Cost";

/// The body of the deployment stack. `network` is the Azure path of the virtual network.
#[must_use]
pub fn stack(network: &str, location: &Value, subnet: &Value, servers: &Value, rules: &[&Mitigation], effect: Effect) -> Value {
    let name = network.rsplit('/').next().unwrap_or("");
    let group = network.split("/providers/").next().unwrap_or("");
    let named = |kind: &str| part_name(kind, network);
    let (nsg, address, policy, gateway) = (named("nsg"), named("pip"), named("waf"), named("agw"));
    let id = |kind: &str, name: &str| format!("{group}/providers/Microsoft.Network/{kind}/{name}");
    let gateway_id = id("applicationGateways", &gateway);
    let part = |kind: &str, name: &str| json!({"id": format!("{gateway_id}/{kind}/{name}")});
    let subnet_id = format!("{network}/subnets/{SUBNET}");
    let tags = json!({"fdai:managed-by": "fdai", "fdai:purpose": "waf-mitigation"});
    let open = |name: &str, priority: u64, source: &str, ports: &str| {
        json!({"name": name, "properties": {
            "priority": priority, "direction": "Inbound", "access": "Allow", "protocol": if ports == "*" { "*" } else { "Tcp" },
            "sourceAddressPrefix": source, "sourcePortRange": "*",
            "destinationAddressPrefix": "*", "destinationPortRange": ports,
        }})
    };
    let documents: Vec<Value> = rules.iter().filter_map(|mitigation| {
        let mut document = mitigation.rule_for(&format!("{} {}", RULE_SET.0, RULE_SET.1))?.document.clone();
        document["action"] = json!(effect.azure());
        Some(document)
    }).collect();
    let addresses: Vec<Value> = servers.as_array().into_iter().flatten().map(|address| json!({"ipAddress": address})).collect();
    let resources = json!([
        {
            "type": "Microsoft.Network/networkSecurityGroups", "apiVersion": API, "name": nsg,
            "location": location, "tags": tags,
            // The rules that Azure adds itself let in the virtual network and nobody from the internet.
            "properties": {"securityRules": [
                open("allow-azure-gateway-manager", 100, "GatewayManager", "65200-65535"),
                open("allow-azure-load-balancer", 110, "AzureLoadBalancer", "*"),
            ]},
        },
        {
            "type": "Microsoft.Network/publicIPAddresses", "apiVersion": API, "name": address,
            "location": location, "tags": tags, "sku": {"name": "Standard"},
            "properties": {"publicIPAllocationMethod": "Static"},
        },
        {
            "type": "Microsoft.Network/ApplicationGatewayWebApplicationFirewallPolicies", "apiVersion": API,
            "name": policy, "location": location, "tags": tags,
            "properties": {
                "policySettings": {
                    // A policy that only detects would also not block with a rule that says so. Nobody
                    // visits the gateway yet, so the managed rules can be tested before that.
                    "state": "Enabled", "mode": "Prevention",
                    "requestBodyCheck": true,
                },
                "customRules": documents,
                "managedRules": {"managedRuleSets": [{"ruleSetType": RULE_SET.0, "ruleSetVersion": RULE_SET.1}]},
            },
        },
        {
            "type": "Microsoft.Network/virtualNetworks/subnets", "apiVersion": API,
            "name": format!("{name}/{SUBNET}"), "dependsOn": [id("networkSecurityGroups", &nsg)],
            "properties": {"addressPrefix": subnet, "networkSecurityGroup": {"id": id("networkSecurityGroups", &nsg)}},
        },
        {
            "type": "Microsoft.Network/applicationGateways", "apiVersion": API, "name": gateway,
            "location": location, "tags": tags,
            "dependsOn": [subnet_id, id("publicIPAddresses", &address), id("ApplicationGatewayWebApplicationFirewallPolicies", &policy)],
            "properties": {
                "sku": {"name": "WAF_v2", "tier": "WAF_v2"},
                "autoscaleConfiguration": {"minCapacity": 0, "maxCapacity": 10},
                "firewallPolicy": {"id": id("ApplicationGatewayWebApplicationFirewallPolicies", &policy)},
                "gatewayIPConfigurations": [{"name": "gateway", "properties": {"subnet": {"id": subnet_id}}}],
                "frontendIPConfigurations": [{"name": "public", "properties": {"publicIPAddress": {"id": id("publicIPAddresses", &address)}}}],
                "frontendPorts": [{"name": "http", "properties": {"port": 80}}],
                "backendAddressPools": [{"name": "servers", "properties": {"backendAddresses": addresses}}],
                "backendHttpSettingsCollection": [{"name": "http", "properties": {
                    "port": 80, "protocol": "Http", "cookieBasedAffinity": "Disabled", "requestTimeout": 30,
                }}],
                "httpListeners": [{"name": "http", "properties": {
                    "frontendIPConfiguration": part("frontendIPConfigurations", "public"),
                    "frontendPort": part("frontendPorts", "http"), "protocol": "Http",
                }}],
                "requestRoutingRules": [{"name": "servers", "properties": {
                    "ruleType": "Basic", "priority": 100, "httpListener": part("httpListeners", "http"),
                    "backendAddressPool": part("backendAddressPools", "servers"),
                    "backendHttpSettings": part("backendHttpSettingsCollection", "http"),
                }}],
            },
        },
    ]);
    json!({"tags": tags, "properties": {
        "description": "Application gateway with a web application firewall, deployed by FDAI after an approval.",
        "actionOnUnmanage": {"resources": "delete", "resourceGroups": "detach", "managementGroups": "detach"},
        "denySettings": {"mode": "none"},
        "template": {
            "$schema": "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#",
            "contentVersion": "1.0.0.0",
            "resources": resources,
        },
    }})
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::waf_rules::mitigations;

    fn free(space: &[&str], used: &[&str]) -> Option<String> {
        let own = |list: &[&str]| list.iter().map(|text| (*text).to_string()).collect::<Vec<_>>();
        free_block(&own(space), &own(used))
    }

    fn network(subnets: Value) -> Value {
        json!({"addressSpace": {"addressPrefixes": ["10.0.0.0/16"]}, "subnets": subnets})
    }

    #[test]
    fn the_subnet_takes_a_block_that_nobody_uses() {
        assert_eq!(free(&["10.0.0.0/16"], &[]).as_deref(), Some("10.0.0.0/24"));
        assert_eq!(free(&["10.0.0.0/16"], &["10.0.0.0/24", "10.0.1.16/28"]).as_deref(), Some("10.0.2.0/24"));
        assert_eq!(free(&["10.0.0.0/16"], &["10.0.0.0/17"]).as_deref(), Some("10.0.128.0/24"));
        assert_eq!(free(&["10.0.0.0/24"], &["10.0.0.0/25"]).as_deref(), Some("10.0.0.128/25"));
        assert_eq!(free(&["10.0.0.0/24"], &["10.0.0.0/25", "10.0.0.128/26"]).as_deref(), Some("10.0.0.192/26"));
        assert_eq!(free(&["10.0.0.0/24"], &["10.0.0.0/24"]), None);
        assert_eq!(free(&["10.0.0.0/24", "10.9.0.0/22"], &["10.0.0.0/24"]).as_deref(), Some("10.9.0.0/24"));
        assert_eq!(free(&["255.255.255.0/24"], &["255.255.255.0/24"]), None);
        assert_eq!(free(&["fd00::/48", "0.0.0.0/33"], &[]), None);
    }

    #[test]
    fn the_network_shows_whether_the_gateway_is_there() {
        let subnet = json!({"name": "web", "properties": {"addressPrefix": "10.0.0.0/24"}});
        let before = state(&network(json!([subnet]))).expect("state");
        let next = goal(&before).expect("fits").expect("changes");
        assert_eq!(next, json!({"gateway": {"subnet": "10.0.1.0/24", "attached": true}}));
        let ours = |attached: Value| json!({"name": SUBNET, "properties": {
            "addressPrefix": "10.0.1.0/24", "applicationGatewayIPConfigurations": attached}});
        let done = state(&network(json!([subnet, ours(json!([{"id": "x"}]))]))).expect("state");
        assert_eq!(done["gateway"], next["gateway"]);
        assert_eq!(done["_used"], before["_used"]);
        assert_eq!(goal(&done), Ok(None));
        let half = state(&network(json!([subnet, ours(json!([]))]))).expect("state");
        assert_eq!(goal(&half), Err("an_unfinished_gateway_is_in_this_network"));
        // The gateway itself is in the inventory before its network shows it.
        let vnet = "scope-1/resource-group/rg/providers/microsoft.network/virtualnetworks/vnet-1";
        let mut early = network(json!([subnet, ours(Value::Null)]));
        assert_eq!(gateway_of(vnet, &early).as_deref(),
            Some("scope-1/resource-group/rg/providers/microsoft.network/applicationgateways/agw-fdai-waf-vnet-1"));
        assert_eq!(gateway_of(vnet, &network(json!([subnet]))), None);
        let gateway = |state: &str| json!({"provisioningState": state, "gatewayIPConfigurations": [
            {"id": "x", "properties": {"subnet": {"id": format!("{vnet}/subnets/{SUBNET}")}}}]});
        add_gateway(&mut early, &gateway("Updating"));
        assert_eq!(state(&early).expect("state")["gateway"]["attached"], false);
        add_gateway(&mut early, &gateway("Succeeded"));
        assert_eq!(state(&early).expect("state")["gateway"], next["gateway"]);
        let mut unknown = before.clone();
        unknown["_backends"] = json!([]);
        assert_eq!(goal(&unknown), Err("no_private_address_of_the_servers"));
        assert_eq!(state(&json!({})), None);
    }

    #[test]
    fn the_gateway_starts_closed_to_the_internet_and_in_one_piece() {
        let network = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/net";
        let known: Vec<&Mitigation> = mitigations().iter().collect();
        let body = stack(network, &json!("koreacentral"), &json!("10.0.1.0/24"), &json!(["10.0.0.4"]), &known, Effect::Log);
        let fields = &body["properties"];
        assert_eq!(fields["actionOnUnmanage"]["resources"], "delete");
        assert_eq!(fields["actionOnUnmanage"]["resourceGroups"], "detach");
        let resources = fields["template"]["resources"].as_array().expect("resources");
        let of = |kind: &str| resources.iter().find(|one| one["type"].as_str().is_some_and(|known| known.ends_with(kind))).expect(kind);
        let sources: Vec<&Value> = of("/networkSecurityGroups")["properties"]["securityRules"].as_array().expect("rules")
            .iter().map(|rule| &rule["properties"]["sourceAddressPrefix"]).collect();
        assert_eq!(sources, ["GatewayManager", "AzureLoadBalancer"]);
        let policy = &of("FirewallPolicies")["properties"];
        assert_eq!(policy["policySettings"]["mode"], "Prevention");
        let rules = policy["customRules"].as_array().expect("rules");
        assert!(rules.len() == known.len() && rules.iter().all(|rule| rule["action"] == "Log"));
        let gateway = of("/applicationGateways");
        assert_eq!(gateway["properties"]["sku"]["name"], "WAF_v2");
        assert_eq!(gateway["properties"]["backendAddressPools"][0]["properties"]["backendAddresses"], json!([{"ipAddress": "10.0.0.4"}]));
        // Each thing that the gateway refers to is in the same template.
        let made: Vec<String> = resources.iter().map(|one| one["name"].as_str().expect("name").rsplit('/').next().unwrap_or("").to_string()).collect();
        for needed in gateway["dependsOn"].as_array().expect("needs").iter().filter_map(Value::as_str) {
            assert!(made.iter().any(|name| needed.ends_with(&format!("/{name}"))), "{needed}");
        }
    }
}
