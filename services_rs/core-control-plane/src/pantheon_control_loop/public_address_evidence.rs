// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Joins collected public IP addresses onto the virtual networks that the DDoS rule judges. The rule
//! asks for a protection plan only where the internet can reach a workload, and the record of a
//! network does not tell which of its resources have a public address.

use super::*;

pub(super) const DDOS_RULE: &str = "network.vnet.ddos-plan.required";
const DDOS_INPUT: &str = "ddos_protection_plan_id";

/// Rows read per type. Beyond it the evidence is incomplete, and a network without a known address
/// abstains.
const MAX_ROWS: usize = 20_000;

/// One Azure resource as `subscription/group/namespace/type/name`. The provider writes the same id
/// with a different case in different records.
fn place(id: &str) -> Option<String> {
    let id = id.to_ascii_lowercase();
    let mut parts = id.trim_start_matches('/').split('/');
    let (Some("subscriptions"), Some(subscription), Some("resourcegroups"), Some(group), Some("providers")) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let (namespace, kind, name) = (parts.next()?, parts.next()?, parts.next()?);
    Some(format!("{subscription}/{group}/{namespace}/{kind}/{name}"))
}

/// The same name for a row of the inventory, which keeps the subscription apart from its own id.
fn place_of_row(id: &str, inner: &Value) -> Option<String> {
    let subscription = inner["subscriptionId"].as_str().filter(|s| !s.is_empty())?;
    let id = id.to_ascii_lowercase();
    let (_, rest) = id.split_once("/resource-group/")?;
    place(&format!("/subscriptions/{subscription}/resourcegroups/{rest}"))
}

fn list<'a>(value: &'a Value, path: &str) -> &'a [Value] {
    value.pointer(path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn placed(value: &Value, path: &str) -> Option<String> {
    value.pointer(path).and_then(Value::as_str).and_then(place)
}

#[derive(Default)]
pub(super) struct PublicAddressEvidence {
    /// Networks with a public address that no plan and no protection of its own covers.
    exposed: BTreeSet<String>,
    /// Subscriptions with a public address whose network is not known.
    unplaced: BTreeSet<String>,
    incomplete: bool,
}

impl PublicAddressEvidence {
    pub(super) async fn load(client: &mut PgWireClient) -> Result<Self, String> {
        let mut read = Vec::new();
        for kind in ["network.vnet", "network.public-ip", "network.load-balancer"] {
            let rows = client
                .simple_query(&format!(
                    "SELECT id, properties->'properties' FROM ontology_resource \
                     WHERE object_type = 'Resource' AND properties->>'type' = {} LIMIT {}",
                    pg_quote_literal(kind),
                    MAX_ROWS + 1,
                ))
                .await
                .map_err(|_| String::from("public_addresses_read_failed"))?
                .rows;
            if rows.len() > MAX_ROWS {
                return Ok(Self { incomplete: true, ..Self::default() });
            }
            read.push(
                rows.iter()
                    .filter_map(|row| {
                        let id = row.first()?.clone()?;
                        Some((id, serde_json::from_str(row.get(1)?.as_deref()?).ok()?))
                    })
                    .collect::<Vec<(String, Value)>>(),
            );
        }
        Ok(Self::from_rows(&read[0], &read[1], &read[2]))
    }

    /// Builds the evidence from inventory rows: the id and the collected record of each resource.
    pub(super) fn from_rows(
        networks: &[(String, Value)],
        addresses: &[(String, Value)],
        balancers: &[(String, Value)],
    ) -> Self {
        // The network of each resource that has an address in one of its subnets.
        let mut network_of: BTreeMap<String, String> = BTreeMap::new();
        for (id, row) in networks {
            let Some(network) = place_of_row(id, row) else { continue };
            for subnet in list(row, "/properties/subnets") {
                for path in ["/properties/ipConfigurations", "/properties/applicationGatewayIPConfigurations"] {
                    for owner in list(subnet, path).iter().filter_map(|config| placed(config, "/id")) {
                        network_of.insert(owner, network.clone());
                    }
                }
            }
        }
        let balancers: BTreeMap<String, &Value> =
            balancers.iter().filter_map(|(id, row)| Some((place_of_row(id, row)?, row))).collect();

        let mut out = Self::default();
        for (id, row) in addresses {
            // An address of a NAT gateway, or one that nothing uses, lets nobody in. It has no
            // IP configuration.
            let Some(config) = row.pointer("/properties/ipConfiguration/id").and_then(Value::as_str) else {
                if row.pointer("/properties").is_none() {
                    out.unplaced.extend(subscription(&place_of_row(id, row)));
                }
                continue;
            };
            let own = row.pointer("/properties/ddosSettings/protectionMode").and_then(Value::as_str);
            if own.is_some_and(|mode| mode.eq_ignore_ascii_case("Enabled")) {
                continue;
            }
            let owner = place(config);
            let behind = match &owner {
                Some(owner) if owner.contains("/microsoft.network/loadbalancers/") => {
                    balancers.get(owner).and_then(|row| networks_behind(row, &network_of))
                }
                Some(owner) => network_of.get(owner).map(|network| BTreeSet::from([network.clone()])),
                None => None,
            };
            match behind {
                Some(found) => out.exposed.extend(found),
                None => out.unplaced.extend(subscription(&owner)),
            }
        }
        out
    }

    /// Lets the DDoS rule judge a network only where it applies. A network that already has a plan
    /// passes as before.
    pub(super) fn apply(&self, envelope: &Value, input: &mut ProjectedRegoInput) {
        let plan = &input.rego_input["resource"]["props"][DDOS_INPUT];
        if !input.observed_props.contains(DDOS_INPUT) || plan != "" {
            return;
        }
        let network = place_of_row(&input.resource_ref, &envelope["properties"]);
        if network.as_ref().is_some_and(|network| self.exposed.contains(network)) {
            return;
        }
        let known = !self.incomplete
            && subscription(&network).is_some_and(|subscription| !self.unplaced.contains(&subscription));
        if known {
            input.not_applicable.insert(DDOS_RULE);
        } else {
            input.observed_props.remove(DDOS_INPUT);
        }
    }
}

fn subscription(place: &Option<String>) -> Option<String> {
    place.as_ref()?.split('/').next().map(String::from)
}

/// The networks that a load balancer sends traffic of its public address to. `None` when a server
/// behind it cannot be placed.
fn networks_behind(row: &Value, network_of: &BTreeMap<String, String>) -> Option<BTreeSet<String>> {
    row.pointer("/properties")?;
    // Outbound rules alone let nobody in.
    let lets_in = ["/properties/loadBalancingRules", "/properties/inboundNatRules", "/properties/inboundNatPools"];
    if lets_in.iter().all(|path| list(row, path).is_empty()) {
        return Some(BTreeSet::new());
    }
    let mut found = BTreeSet::new();
    let machines = list(row, "/properties/inboundNatRules")
        .iter()
        .filter_map(|rule| rule.pointer("/properties/backendIPConfiguration"));
    let mut servers: Vec<&Value> = machines.collect();
    for pool in list(row, "/properties/backendAddressPools") {
        servers.extend(list(pool, "/properties/backendIPConfigurations"));
        for address in list(pool, "/properties/loadBalancerBackendAddresses") {
            // The network can belong to Azure itself, as with a container environment.
            let named = ["/properties/virtualNetwork/id", "/properties/subnet/id"];
            if let Some(network) = named.iter().find_map(|path| placed(address, path)) {
                found.insert(network);
            } else {
                servers.push(address.pointer("/properties/networkInterfaceIPConfiguration")?);
            }
        }
    }
    for server in servers {
        found.insert(network_of.get(&placed(server, "/id")?)?.clone());
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: &str = "/subscriptions/S1/resourceGroups/Rg/providers";

    fn row(kind: &str, name: &str, arm: Value) -> (String, Value) {
        let id = format!("scope-x/resource-group/rg/providers/microsoft.network/{kind}/{name}");
        (id, json!({"subscriptionId": "s1", "properties": arm}))
    }

    /// A network whose subnet holds `owners`, written in capitals as Azure does.
    fn network(name: &str, owners: &[&str]) -> (String, Value) {
        let configs: Vec<Value> = owners
            .iter()
            .map(|owner| json!({"id": format!("{GROUP}/Microsoft.Network/{}/ipConfigurations/A", owner.to_uppercase())}))
            .collect();
        row("virtualnetworks", name, json!({"subnets": [{"properties": {"ipConfigurations": configs}}]}))
    }

    fn address(owner: &str, mode: &str) -> (String, Value) {
        let config = format!("{GROUP}/Microsoft.Network/{owner}/ipConfigurations/a");
        row("publicipaddresses", "pip", json!({"ipConfiguration": {"id": config}, "ddosSettings": {"protectionMode": mode}}))
    }

    /// `Some(true)` when the rule judges the network, `Some(false)` when it does not apply.
    fn judged(evidence: &PublicAddressEvidence, (id, record): &(String, Value)) -> Option<bool> {
        let envelope = json!({"type": "network.vnet", "name": "n", "properties": record});
        let mut input = project_resource_for_rego(id, &envelope).expect("projected");
        evidence.apply(&envelope, &mut input);
        let applies = !input.not_applicable.contains(DDOS_RULE);
        input.observed_props.contains(DDOS_INPUT).then_some(applies)
    }

    #[test]
    fn only_a_network_with_an_unprotected_public_address_needs_a_plan() {
        let networks = [network("open", &["networkInterfaces/web"]), network("inner", &["networkInterfaces/db"])];
        let evidence = |mode| {
            PublicAddressEvidence::from_rows(&networks, &[address("networkInterfaces/web", mode)], &[])
        };
        let open = evidence("VirtualNetworkInherited");
        assert_eq!(judged(&open, &networks[0]), Some(true));
        assert_eq!(judged(&open, &networks[1]), Some(false));
        // The address can carry its own protection.
        assert_eq!(judged(&evidence("Enabled"), &networks[0]), Some(false));
        // An outbound address has no IP configuration.
        let nat = row("publicipaddresses", "pip", json!({"natGateway": {"id": "x"}}));
        assert_eq!(judged(&PublicAddressEvidence::from_rows(&networks, &[nat], &[]), &networks[0]), Some(false));
    }

    #[test]
    fn an_address_without_a_known_network_proves_nothing() {
        let networks = [network("open", &["networkInterfaces/web"]), network("inner", &[])];
        let addresses = [address("networkInterfaces/web", ""), address("azureFirewalls/unseen", "")];
        let evidence = PublicAddressEvidence::from_rows(&networks, &addresses, &[]);
        assert_eq!(judged(&evidence, &networks[0]), Some(true));
        assert_eq!(judged(&evidence, &networks[1]), None);
        let cut = PublicAddressEvidence { incomplete: true, ..Default::default() };
        assert_eq!(judged(&cut, &networks[1]), None);
    }

    #[test]
    fn a_load_balancer_opens_the_networks_of_its_servers() {
        let networks = [network("web", &["networkInterfaces/web"]), network("inner", &[])];
        let addresses = [address("loadBalancers/lb", "")];
        let judge = |arm: Value| {
            let evidence = PublicAddressEvidence::from_rows(&networks, &addresses, &[row("loadbalancers", "lb", arm)]);
            (judged(&evidence, &networks[0]), judged(&evidence, &networks[1]))
        };
        let pool = |part: Value| json!([{"properties": part}]);
        let card = json!({"backendIPConfigurations": [{"id": format!("{GROUP}/Microsoft.Network/networkInterfaces/WEB/ipConfigurations/a")}]});
        let rules = json!([{"name": "http"}]);
        assert_eq!(judge(json!({"loadBalancingRules": rules, "backendAddressPools": pool(card.clone())})), (Some(true), Some(false)));
        // Outbound rules only.
        assert_eq!(judge(json!({"outboundRules": rules, "backendAddressPools": pool(card)})), (Some(false), Some(false)));
        // A network that Azure manages is known, although the inventory cannot hold it.
        let managed = json!({"loadBalancerBackendAddresses": [{"properties": {"subnet": {
            "id": "/subscriptions/azure/resourceGroups/r/providers/Microsoft.Network/virtualNetworks/v/subnets/s"}}}]});
        assert_eq!(judge(json!({"loadBalancingRules": rules, "backendAddressPools": pool(managed)})), (Some(false), Some(false)));
        let unseen = json!({"loadBalancerBackendAddresses": [{"properties": {"ipAddress": "10.0.0.4"}}]});
        assert_eq!(judge(json!({"loadBalancingRules": rules, "backendAddressPools": pool(unseen)})), (None, None));
    }

    #[test]
    fn a_network_with_a_plan_passes_without_a_look_at_its_addresses() {
        let protected = row("virtualnetworks", "v", json!({"ddosProtectionPlan": {"id": "/plans/p"}}));
        assert_eq!(judged(&PublicAddressEvidence::default(), &protected), Some(true));
    }
}
