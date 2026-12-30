// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What stands in front of web servers: the application gateway, its firewall policy and the reviewed
//! rules in it. Everything comes from the inventory. Whether IIS runs on a server is in no record, so
//! that is always said and never assumed.

use super::estate::{NAME_SQL, OBSERVED_SQL};
use super::*;
use fdai_agents::waf_rules::{self, Mitigation};
use std::collections::BTreeMap;

pub const SOURCE: &str = "mitigation";
/// Shows on the server itself whether IIS and the update are there.
pub const CHECK: &str = "Get-WindowsFeature Web-Server; Get-HotFix | Sort-Object InstalledOn -Descending | Select-Object -First 10";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub addresses: Vec<String>,
    /// The inventory id of its virtual network. Empty when no record shows it.
    pub network: String,
    pub has_public_address: bool,
    pub ip_configurations: Vec<String>,
}

/// A firewall policy that judges the requests to these servers.
#[derive(Clone, Debug, Default)]
pub struct Firewall {
    pub id: String,
    pub gateways: Vec<String>,
    pub servers: Vec<String>,
    pub properties: Value,
}

/// A gateway in front of servers whose requests no known policy judges.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unguarded {
    pub gateway: String,
    pub tier: String,
    pub servers: Vec<String>,
    /// The gateway names a policy, but the inventory does not hold it.
    pub policy_not_recorded: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Network {
    pub id: String,
    /// The servers without a gateway in front of them.
    pub servers: Vec<Server>,
    pub properties: Value,
}

#[derive(Clone, Debug, Default)]
pub struct Protection {
    /// The vulnerabilities with a reviewed rule that the question means, or all when it names none.
    pub against: Vec<&'static Mitigation>,
    /// Named vulnerabilities without a reviewed rule.
    pub unknown: Vec<String>,
    pub servers: Vec<Server>,
    /// Named machines that do not run Windows.
    pub not_windows: Vec<String>,
    /// Names that are in no record.
    pub not_found: Vec<String>,
    pub firewalls: Vec<Firewall>,
    pub unguarded: Vec<Unguarded>,
    pub networks: Vec<Network>,
    /// Servers whose virtual network no record shows.
    pub without_network: Vec<String>,
    /// Gateways that send to a name instead of an address. No record says which server that is.
    pub gateways_by_name: Vec<String>,
    pub windows_scale_sets: usize,
    pub observed_at: String,
    pub is_read: bool,
}

struct Row {
    id: String,
    kind: String,
    name: String,
    subscription: String,
    fields: Value,
}

fn items<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value[name].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn push_new(list: &mut Vec<String>, item: &str) {
    if !item.is_empty() && !list.iter().any(|known| known == item) {
        list.push(item.to_string());
    }
}

fn last_name(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// The inventory ids of Azure paths. The inventory hides the number of a subscription behind a scope.
struct Scopes(BTreeMap<String, String>);

impl Scopes {
    fn of(rows: &[Row]) -> Self {
        Self(rows.iter().filter_map(|row| Some((row.subscription.clone(), row.id.split('/').next()?.to_string()))).collect())
    }

    /// Empty for a path of a subscription that is not in the inventory.
    fn id(&self, path: &Value) -> String {
        let path = path.as_str().unwrap_or("").to_ascii_lowercase();
        let mut parts = path.trim_start_matches('/').splitn(4, '/');
        let (Some("subscriptions"), Some(subscription), Some("resourcegroups"), Some(rest)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return String::new();
        };
        self.0.get(subscription).map_or_else(String::new, |scope| format!("{scope}/resource-group/{rest}"))
    }
}

/// `…/virtualnetworks/a/subnets/b` as `…/virtualnetworks/a`.
fn network_of(subnet: &str) -> String {
    subnet.split_once("/subnets/").map_or_else(String::new, |(network, _)| network.to_string())
}

fn servers_of(rows: &[Row], scopes: &Scopes) -> Vec<Server> {
    let mut servers: Vec<Server> = rows.iter()
        .filter(|row| row.kind == "compute.vm" && row.fields["os"].as_str().is_some_and(|os| os.eq_ignore_ascii_case("windows")))
        .map(|row| Server { id: row.id.clone(), name: row.name.clone(), ..Server::default() })
        .collect();
    for card in rows.iter().filter(|row| row.kind == "network.interface") {
        let machine = scopes.id(&card.fields["vm"]);
        let Some(server) = servers.iter_mut().find(|server| server.id.eq_ignore_ascii_case(&machine)) else { continue };
        for configuration in items(&card.fields, "ip") {
            let fields = &configuration["properties"];
            push_new(&mut server.addresses, fields["privateIPAddress"].as_str().unwrap_or(""));
            push_new(&mut server.ip_configurations, &scopes.id(&configuration["id"]));
            server.has_public_address |= fields["publicIPAddress"]["id"].is_string();
            if server.network.is_empty() {
                server.network = network_of(&scopes.id(&fields["subnet"]["id"]));
            }
        }
    }
    servers
}

fn same_id(a: &Value, b: &Value) -> bool {
    a.as_str().zip(b.as_str()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// The policies that judge requests to these pools. A policy of a path wins over that of its listener,
/// and this one wins over the policy of the gateway. `None` stands for a way that no policy judges.
fn policies_of(gateway: &Value, pools: &[&Value]) -> Vec<Option<Value>> {
    let own = |fields: &Value| fields["firewallPolicy"].get("id").filter(|id| id.is_string()).cloned();
    let sends_to_them = |target: &Value| pools.iter().any(|pool| same_id(&pool["id"], &target["id"]));
    let mut found: Vec<Option<Value>> = Vec::new();
    let mut add = |policy: Option<Value>| if !found.contains(&policy) { found.push(policy) };
    for rule in items(gateway, "requestRoutingRules") {
        let rule = &rule["properties"];
        let listener = items(gateway, "httpListeners").iter()
            .find(|listener| same_id(&listener["id"], &rule["httpListener"]["id"]))
            .and_then(|listener| own(&listener["properties"]))
            .or_else(|| own(gateway));
        if sends_to_them(&rule["backendAddressPool"]) {
            add(listener.clone());
        }
        let map = items(gateway, "urlPathMaps").iter().find(|map| same_id(&map["id"], &rule["urlPathMap"]["id"]));
        let Some(map) = map.map(|map| &map["properties"]) else { continue };
        if sends_to_them(&map["defaultBackendAddressPool"]) {
            add(listener.clone());
        }
        for path in items(map, "pathRules").iter().map(|path| &path["properties"]) {
            if sends_to_them(&path["backendAddressPool"]) {
                add(own(path).or_else(|| listener.clone()));
            }
        }
    }
    if found.is_empty() {
        found.push(own(gateway));
    }
    found
}

fn assess(lookup: &EvidenceLookup, rows: &[Row]) -> Protection {
    let scopes = Scopes::of(rows);
    let known: Vec<&'static Mitigation> = lookup.kinds.iter().filter_map(|cve| waf_rules::find(cve)).collect();
    let unknown: Vec<String> = lookup.unmatched.iter().filter(|name| name.to_ascii_uppercase().starts_with("CVE-")).cloned().collect();
    let mut found = Protection {
        against: if known.is_empty() && unknown.is_empty() { waf_rules::mitigations().iter().collect() } else { known },
        unknown,
        windows_scale_sets: rows.iter().filter(|row| row.kind == "compute.vm-scale-set").count(),
        is_read: true,
        ..Protection::default()
    };
    let is_named = |row: &Row| lookup.names.iter().any(|name| name.eq_ignore_ascii_case(&row.name) || name.eq_ignore_ascii_case(&row.id));
    let of_kind = |kind: &'static str| rows.iter().filter(move |row| row.kind == kind);
    for name in &lookup.names {
        let row = rows.iter().find(|row| name.eq_ignore_ascii_case(&row.name) || name.eq_ignore_ascii_case(&row.id));
        match row {
            None => found.not_found.push(name.clone()),
            Some(row) if row.kind == "compute.vm" && !row.fields["os"].as_str().is_some_and(|os| os.eq_ignore_ascii_case("windows")) => {
                found.not_windows.push(row.name.clone());
            }
            Some(_) => {}
        }
    }
    let names_a_front = of_kind("network.application-gateway").chain(of_kind("network.waf-policy")).any(is_named);
    let names_a_server = of_kind("compute.vm").any(is_named);
    let in_groups = |id: &str| lookup.resource_groups.is_empty()
        || id.split('/').nth(2).is_some_and(|group| lookup.resource_groups.iter().any(|one| one.eq_ignore_ascii_case(group)));
    let servers: Vec<Server> = servers_of(rows, &scopes).into_iter()
        .filter(|server| in_groups(&server.id))
        // Only a name that is no server leaves the choice of the servers open.
        .filter(|server| lookup.names.is_empty() || (names_a_front && !names_a_server)
            || lookup.names.iter().any(|name| name.eq_ignore_ascii_case(&server.name) || name.eq_ignore_ascii_case(&server.id)))
        .collect();
    let peers: BTreeMap<&str, Vec<String>> = of_kind("network.vnet")
        .map(|row| (row.id.as_str(), items(&row.fields, "peers").iter().map(|peer| scopes.id(peer)).collect()))
        .collect();
    let mut behind: Vec<String> = Vec::new();
    for gateway in of_kind("network.application-gateway") {
        let fields = &gateway.fields;
        let home = items(fields, "gatewayIPConfigurations").iter()
            .map(|part| network_of(&scopes.id(&part["properties"]["subnet"]["id"])))
            .find(|network| !network.is_empty())
            .unwrap_or_default();
        // The same private address exists in many networks, so only a network that is reached counts.
        let reaches = |server: &Server| !home.is_empty()
            && (home == server.network || peers.get(server.network.as_str()).is_some_and(|peers| peers.contains(&home)));
        let sends_to = |pool: &Value, server: &Server| {
            let pool = &pool["properties"];
            let by_card = items(pool, "backendIPConfigurations").iter().any(|card| server.ip_configurations.contains(&scopes.id(&card["id"])));
            by_card || reaches(server) && items(pool, "backendAddresses").iter()
                .any(|target| target["ipAddress"].as_str().is_some_and(|address| server.addresses.iter().any(|own| own == address)))
        };
        let pools: Vec<&Value> = items(fields, "backendAddressPools").iter().collect();
        let mine: Vec<&Server> = servers.iter().filter(|server| pools.iter().any(|pool| sends_to(pool, server))).collect();
        let names_it = is_named(gateway);
        if mine.is_empty() && !names_it {
            if pools.iter().any(|pool| items(&pool["properties"], "backendAddresses").iter().any(|target| target["fqdn"].is_string())) {
                found.gateways_by_name.push(gateway.name.clone());
            }
            continue;
        }
        let pools: Vec<&Value> = pools.into_iter().filter(|pool| mine.is_empty() || mine.iter().any(|server| sends_to(pool, server))).collect();
        let names: Vec<String> = mine.iter().map(|server| server.name.clone()).collect();
        mine.iter().for_each(|server| push_new(&mut behind, &server.id));
        for policy in policies_of(fields, &pools) {
            let id = policy.as_ref().map(|path| scopes.id(path)).unwrap_or_default();
            let Some(row) = of_kind("network.waf-policy").find(|row| !id.is_empty() && row.id.eq_ignore_ascii_case(&id)) else {
                found.unguarded.push(Unguarded {
                    gateway: gateway.name.clone(),
                    tier: fields["sku"]["tier"].as_str().unwrap_or("").to_string(),
                    servers: names.clone(),
                    policy_not_recorded: policy.is_some(),
                });
                continue;
            };
            let at = found.firewalls.iter().position(|firewall| firewall.id == row.id).unwrap_or_else(|| {
                found.firewalls.push(Firewall { id: row.id.clone(), properties: row.fields.clone(), ..Firewall::default() });
                found.firewalls.len() - 1
            });
            push_new(&mut found.firewalls[at].gateways, &gateway.name);
            names.iter().for_each(|name| push_new(&mut found.firewalls[at].servers, name));
        }
    }
    for policy in of_kind("network.waf-policy").filter(|row| is_named(row)) {
        if !found.firewalls.iter().any(|firewall| firewall.id == policy.id) {
            found.firewalls.push(Firewall { id: policy.id.clone(), properties: policy.fields.clone(), ..Firewall::default() });
        }
    }
    if names_a_front && !names_a_server {
        // The question is about this gateway or policy, so what stands elsewhere does not belong to it.
        found.firewalls.retain(|firewall| rows.iter().any(|row| is_named(row)
            && (row.id == firewall.id || firewall.gateways.contains(&row.name))));
        found.unguarded.retain(|one| rows.iter().any(|row| is_named(row) && row.name == one.gateway));
        found.servers = servers.into_iter().filter(|server| {
            found.firewalls.iter().flat_map(|one| &one.servers).chain(found.unguarded.iter().flat_map(|one| &one.servers)).any(|name| *name == server.name)
        }).collect();
        return found;
    }
    for server in servers.iter().filter(|server| !behind.contains(&server.id)) {
        if server.network.is_empty() {
            found.without_network.push(server.name.clone());
            continue;
        }
        match found.networks.iter_mut().find(|network| network.id == server.network) {
            Some(network) => network.servers.push(server.clone()),
            None => found.networks.push(Network { id: server.network.clone(), servers: vec![server.clone()], ..Network::default() }),
        }
    }
    found.servers = servers;
    found
}

/// Reads what protects the web servers of this lookup.
pub async fn protection(db: &DbHandle, lookup: &EvidenceLookup) -> Protection {
    // fdai-ignore: fdai.rust.sql-format-string reason=only constant expressions are inserted
    let sql = format!(
        "SELECT r.id, r.properties->>'type', {NAME_SQL}, lower(COALESCE(r.properties->'properties'->>'subscriptionId', '')), {OBSERVED_SQL}, \
           (CASE r.properties->>'type' \
             WHEN 'compute.vm' THEN jsonb_build_object('os', p.fields->'storageProfile'->'osDisk'->>'osType') \
             WHEN 'network.interface' THEN jsonb_build_object('vm', p.fields->'virtualMachine'->>'id', 'ip', p.fields->'ipConfigurations') \
             WHEN 'network.vnet' THEN jsonb_build_object('peers', \
               jsonb_path_query_array(p.fields, '$.virtualNetworkPeerings[*].properties ? (@.peeringState == \"Connected\").remoteVirtualNetwork.id')) \
             WHEN 'compute.vm-scale-set' THEN '{{}}'::jsonb \
             ELSE p.fields END)::text \
         FROM ontology_resource r CROSS JOIN LATERAL (SELECT r.properties->'properties'->'properties') p(fields) \
         WHERE r.object_type = 'Resource' AND r.properties->>'type' IN \
           ('compute.vm', 'network.interface', 'network.vnet', 'network.application-gateway', 'network.waf-policy', 'compute.vm-scale-set') \
           AND (r.properties->>'type' <> 'compute.vm-scale-set' \
             OR lower(p.fields->'virtualMachineProfile'->'storageProfile'->'osDisk'->>'osType') = 'windows') \
         ORDER BY r.id"
    );
    let Ok(read) = db.query_single_readonly(&sql).await else {
        return Protection::default();
    };
    let rows: Vec<Row> = read.rows.iter().map(|row| Row {
        id: cell_str(row, 0),
        kind: cell_str(row, 1),
        name: cell_str(row, 2),
        subscription: cell_str(row, 3),
        fields: serde_json::from_str(&cell_str(row, 5)).unwrap_or(Value::Null),
    }).collect();
    let mut found = assess(lookup, &rows);
    // The oldest record that decides something says how old the picture can be.
    let decisive = |id: &str| found.firewalls.iter().any(|one| one.id == id) || found.networks.iter().any(|one| one.id == id)
        || found.servers.iter().any(|one| one.id == id);
    found.observed_at = read.rows.iter().filter(|row| decisive(&cell_str(row, 0))).map(|row| cell_str(row, 4)).filter(|at| !at.is_empty()).min().unwrap_or_default();
    if !found.networks.is_empty() {
        let ids: Vec<String> = found.networks.iter().map(|network| network.id.clone()).collect();
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        let sql = format!(
            "SELECT lower(id), (properties->'properties'->'properties')::text FROM ontology_resource WHERE object_type = 'Resource' AND lower(id) IN ({})",
            sql_list(&ids)
        );
        let Ok(read) = db.query_single_readonly(&sql).await else {
            return Protection::default();
        };
        for network in &mut found.networks {
            let row = read.rows.iter().find(|row| cell_str(row, 0) == network.id.to_ascii_lowercase());
            network.properties = row.and_then(|row| serde_json::from_str(&cell_str(row, 1)).ok()).unwrap_or(Value::Null);
        }
    }
    found
}

impl Protection {
    /// The same as a record for the model that writes an answer.
    #[must_use]
    pub fn record(&self) -> LookupResult {
        let mut record = LookupResult {
            source: String::from(SOURCE),
            what: String::from("firewall rules of Microsoft against known vulnerabilities, and what stands in front of the Windows servers"),
            observed_at: self.observed_at.clone(),
            ..LookupResult::default()
        };
        if !self.is_read {
            return record.failed();
        }
        record.total = i64::try_from(self.servers.len()).ok();
        record.listed = self.servers.len();
        let mut lines = vec![String::from(
            "A firewall rule only makes an attack harder. The update removes the vulnerability, so always name it too. Rules come only from the reviewed list below, a copy of the named Microsoft pages: never write or change a rule yourself, and give the link, copied letter by letter.",
        )];
        for cve in &self.unknown {
            lines.push(format!("{cve}: FDAI has no reviewed firewall rule for it. Say so, and never offer the rule of another vulnerability for it."));
        }
        for one in &self.against {
            lines.push(format!(
                "{}: {}. Concerns {}. Update: {} Rule `{}` from {} (page of {}, copied {}).{}",
                one.cve, one.title, one.affects, one.fix, one.rule_name(), one.source, one.source_updated, one.copied,
                if one.managed_rules.is_empty() { String::new() } else { format!(" The managed rules {} must be on too.", one.managed_rules.join(", ")) }
            ));
            record.identifiers.extend([one.cve.clone(), one.rule_name().to_string(), one.source.clone()]);
        }
        lines.push(format!("Windows servers in question: {}. No record says whether IIS runs on them or which updates they have. Say so, and give the command that shows it on the server: `{CHECK}`", self.servers.len()));
        for server in &self.servers {
            lines.push(format!("- {}{}", short_target(&server.id), if server.has_public_address { ", has a public address of its own" } else { "" }));
            record.resource_ids.push(server.id.clone());
            record.identifiers.push(server.name.clone());
        }
        for (names, what) in [
            (&self.not_found, "in no record"), (&self.not_windows, "no Windows machine, so IIS does not run there"),
            (&self.without_network, "without a recorded network, so what stands in front is unknown"),
            (&self.gateways_by_name, "application gateways that send to a name. It is unknown whether these servers are behind them"),
        ] {
            if !names.is_empty() {
                lines.push(format!("{}: {what}.", names.join(", ")));
                record.identifiers.extend(names.iter().cloned());
            }
        }
        for one in &self.firewalls {
            let now = waf_rules::state(&one.properties, &self.against).unwrap_or(Value::Null);
            lines.push(format!(
                "Firewall policy {} on application gateway {} in front of {}: mode {}, rule set {}. Now: {}.{}",
                short_target(&one.id), words(&one.gateways), words(&one.servers),
                now["_mode"].as_str().unwrap_or("unknown"), now["_rule_set"].as_str().unwrap_or("unknown"),
                waf_rules::in_words(&now, &self.against),
                if now["_mode"] == "Detection" { " In detection mode it blocks nothing, also with a rule that says so." } else { "" }
            ));
            record.identifiers.extend(one.gateways.iter().cloned().chain([last_name(&one.id).to_string()]));
        }
        for one in &self.unguarded {
            lines.push(format!(
                "Application gateway {} ({}) in front of {}: {}.", one.gateway, one.tier, words(&one.servers),
                if one.policy_not_recorded { "its firewall policy is not in the inventory" } else { "no firewall policy, so no rule can be added before it gets one, which needs the tier WAF_v2" }
            ));
            record.identifiers.push(one.gateway.clone());
        }
        for one in &self.networks {
            let names: Vec<String> = one.servers.iter().map(|server| server.name.clone()).collect();
            lines.push(format!("No application gateway stands in front of {} in the network {}. FDAI can deploy one with the rules after an approval, closed to the internet at first.", names.join(", "), short_target(&one.id)));
            record.identifiers.push(last_name(&one.id).to_string());
        }
        lines.push(String::from(
            "FDAI holds the whole text of each rule. When the person says it as an order, such as \"add the rule\" or \"deploy a gateway with the rule\", this chat prepares it with the rule text and what it changes. Say so instead of telling them to look up or write the rule.",
        ));
        if self.windows_scale_sets > 0 {
            lines.push(format!("{} Windows scale sets exist. They were not judged here.", self.windows_scale_sets));
        }
        record.lines = lines;
        record
    }
}

fn words(names: &[String]) -> String {
    if names.is_empty() { String::from("no server of this question") } else { names.join(", ") }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const NETWORK: &str = "/subscriptions/sub/resourceGroups/rg/providers/Microsoft.Network";

    fn row(kind: &str, path: &str, fields: Value) -> Row {
        let id = path.to_ascii_lowercase().replace("/subscriptions/sub/resourcegroups/", "scope-1/resource-group/");
        Row { name: last_name(&id).to_string(), id, kind: kind.to_string(), subscription: String::from("sub"), fields }
    }

    fn machine(name: &str, os: &str, address: &str, network: &str) -> [Row; 2] {
        let vm = format!("/subscriptions/sub/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/{name}");
        let card = format!("{NETWORK}/networkInterfaces/{name}-nic");
        [
            row("compute.vm", &vm, json!({"os": os})),
            row("network.interface", &card, json!({"vm": vm, "ip": [{"id": format!("{card}/ipConfigurations/a"), "properties": {
                "privateIPAddress": address, "subnet": {"id": format!("{NETWORK}/virtualNetworks/{network}/subnets/web")}}}]})),
        ]
    }

    fn policy(name: &str) -> Row {
        row("network.waf-policy", &format!("{NETWORK}/ApplicationGatewayWebApplicationFirewallPolicies/{name}"), json!({
            "policySettings": {"state": "Enabled", "mode": "Prevention"}, "customRules": [],
            "managedRules": {"managedRuleSets": [{"ruleSetType": "OWASP", "ruleSetVersion": "3.2"}]},
        }))
    }

    fn policy_ref(name: &str) -> Value {
        json!({"id": format!("{NETWORK}/applicationGatewayWebApplicationFirewallPolicies/{name}")})
    }

    /// A gateway in `vnet-a` with one pool for each address.
    fn gateway(name: &str, addresses: &[&str], extra: Value) -> Row {
        let pools: Vec<Value> = addresses.iter().enumerate().map(|(at, address)| json!({
            "id": format!("pool-{at}"), "properties": {"backendAddresses": [{"ipAddress": address}]}})).collect();
        let mut fields = json!({"sku": {"tier": "WAF_v2"}, "backendAddressPools": pools,
            "gatewayIPConfigurations": [{"properties": {"subnet": {"id": format!("{NETWORK}/virtualNetworks/vnet-a/subnets/gw")}}}]});
        for (key, value) in extra.as_object().cloned().unwrap_or_default() {
            fields[key] = value;
        }
        row("network.application-gateway", &format!("{NETWORK}/applicationGateways/{name}"), fields)
    }

    fn vnet(name: &str, peers: &[&str]) -> Row {
        let peers: Vec<String> = peers.iter().map(|peer| format!("{NETWORK}/virtualNetworks/{peer}")).collect();
        row("network.vnet", &format!("{NETWORK}/virtualNetworks/{name}"), json!({"peers": peers}))
    }

    fn asked(names: &[&str]) -> EvidenceLookup {
        EvidenceLookup { source: String::from(SOURCE), names: names.iter().map(ToString::to_string).collect(), ..EvidenceLookup::default() }
    }

    fn names(servers: &[Server]) -> Vec<&str> {
        servers.iter().map(|server| server.name.as_str()).collect()
    }

    #[test]
    fn a_server_behind_a_gateway_leads_to_its_policy_and_one_without_leads_to_its_network() {
        let mut rows: Vec<Row> = [
            machine("web-1", "Windows", "10.0.0.4", "vnet-a"), machine("web-2", "Windows", "10.1.0.4", "vnet-b"), machine("lnx", "Linux", "10.0.0.5", "vnet-a"),
        ].into_iter().flatten().collect();
        rows.extend([policy("waf-a"), gateway("agw", &["10.0.0.4"], json!({"firewallPolicy": policy_ref("waf-a")})), vnet("vnet-a", &[]), vnet("vnet-b", &[])]);
        let found = assess(&asked(&[]), &rows);
        assert_eq!(names(&found.servers), ["web-1", "web-2"]);
        assert_eq!((last_name(&found.firewalls[0].id), &found.firewalls[0].servers[..]), ("waf-a", &[String::from("web-1")][..]));
        assert_eq!((found.networks.len(), last_name(&found.networks[0].id), names(&found.networks[0].servers)), (1, "vnet-b", vec!["web-2"]));
        assert_eq!(found.against.len(), waf_rules::mitigations().len(), "a question without a number means every known one");
        let one = assess(&asked(&["WEB-1", "lnx", "nope"]), &rows);
        assert_eq!((names(&one.servers), one.not_windows, one.not_found), (vec!["web-1"], vec![String::from("lnx")], vec![String::from("nope")]));
        assert!(one.networks.is_empty());
        let text = found.record().lines.join("\n");
        assert!(text.contains("No record says whether IIS runs") && text.contains("no rule") && text.contains("techcommunity.microsoft.com"), "{text}");
    }

    #[test]
    fn the_same_address_counts_only_in_a_network_that_the_gateway_reaches() {
        let rows = |peers: &[&str]| {
            let mut rows: Vec<Row> = machine("web-1", "Windows", "10.0.0.4", "vnet-b").into_iter().collect();
            rows.extend([gateway("agw", &["10.0.0.4"], json!({"firewallPolicy": policy_ref("waf-a")})), policy("waf-a"), vnet("vnet-b", peers)]);
            rows
        };
        assert!(assess(&asked(&[]), &rows(&[])).firewalls.is_empty());
        let peered = assess(&asked(&[]), &rows(&["vnet-a"]));
        assert!(peered.firewalls.len() == 1 && peered.networks.is_empty());
    }

    #[test]
    fn the_policy_of_the_listener_counts_and_that_of_another_site_does_not() {
        let mut rows: Vec<Row> = machine("web-1", "Windows", "10.0.0.4", "vnet-a").into_iter().collect();
        let listener = |id: &str, policy: &str| json!({"id": id, "properties": {"firewallPolicy": policy_ref(policy)}});
        let rule = |listener: &str, pool: &str| json!({"properties": {"httpListener": {"id": listener}, "backendAddressPool": {"id": pool}}});
        rows.extend([policy("waf-all"), policy("waf-site"), policy("waf-other"), vnet("vnet-a", &[]), gateway("agw", &["10.0.0.4", "10.0.0.9"], json!({
            "firewallPolicy": policy_ref("waf-all"), "httpListeners": [listener("l-0", "waf-site"), listener("l-1", "waf-other")],
            "requestRoutingRules": [rule("L-0", "pool-0"), rule("l-1", "pool-1")],
        }))]);
        let found = assess(&asked(&["web-1"]), &rows);
        assert_eq!(found.firewalls.iter().map(|one| last_name(&one.id)).collect::<Vec<_>>(), ["waf-site"]);
        // A question that names the gateway means everything on it.
        assert_eq!(assess(&asked(&["agw"]), &rows).firewalls.len(), 1, "its only Windows server is behind this policy");
    }

    #[test]
    fn a_gateway_without_a_policy_and_an_unknown_vulnerability_are_told() {
        let mut rows: Vec<Row> = machine("web-1", "Windows", "10.0.0.4", "vnet-a").into_iter().collect();
        rows.extend([gateway("agw", &["10.0.0.4"], json!({"sku": {"tier": "Standard_v2"}})), vnet("vnet-a", &[])]);
        let lookup = EvidenceLookup { unmatched: vec![String::from("CVE-2020-1"), String::from("period soon")], ..asked(&[]) };
        let found = assess(&lookup, &rows);
        assert!(found.firewalls.is_empty() && found.networks.is_empty() && found.against.is_empty());
        assert_eq!((found.unguarded[0].tier.as_str(), &found.unknown[..]), ("Standard_v2", &[String::from("CVE-2020-1")][..]));
        assert!(found.record().lines.join("\n").contains("CVE-2020-1: FDAI has no reviewed firewall rule"));
        assert_eq!(Protection::default().record().total, None, "a failed read is no empty result");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_records_of_the_inventory_are_read() {
        use crate::repos::test_graph::TestGraph;
        let graph = TestGraph::create("chat_waf", &[], &[]).await;
        let mut rows: Vec<Row> = machine("web-1", "Windows", "10.0.0.4", "vnet-a").into_iter().collect();
        rows.extend(machine("web-2", "Windows", "10.1.0.4", "vnet-b"));
        rows.extend([policy("waf-a"), gateway("agw", &["10.0.0.4"], json!({"firewallPolicy": policy_ref("waf-a")}))]);
        rows.extend(["vnet-a", "vnet-b"].map(|name| row("network.vnet", &format!("{NETWORK}/virtualNetworks/{name}"), json!({
            "addressSpace": {"addressPrefixes": ["10.1.0.0/16"]}, "subnets": [], "virtualNetworkPeerings": []}))));
        for row in &rows {
            let fields = match row.kind.as_str() {
                "compute.vm" => json!({"storageProfile": {"osDisk": {"osType": row.fields["os"]}}}),
                "network.interface" => json!({"virtualMachine": {"id": row.fields["vm"]}, "ipConfigurations": row.fields["ip"]}),
                _ => row.fields.clone(),
            };
            let all = json!({"name": row.name, "type": row.kind, "properties": {"subscriptionId": "SUB", "properties": fields}});
            graph.run(&format!("INSERT INTO ontology_resource VALUES ({}, 'Resource', {}::jsonb)", pg_quote_literal(&row.id), pg_quote_literal(&all.to_string()))).await;
        }
        let found = protection(&graph.db, &asked(&[])).await;
        graph.remove().await;
        assert!(found.is_read);
        assert_eq!((found.firewalls.len(), found.networks.len()), (1, 1));
        assert_eq!(found.networks[0].properties["addressSpace"]["addressPrefixes"][0], "10.1.0.0/16");
    }
}
