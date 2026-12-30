// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only search for hub VNets and next hops, so the operator picks them instead of pasting IDs.
//!
//! One Azure Resource Graph query reads the VNets, load balancers and Azure Firewalls of the
//! subscriptions that the session already lists. A next hop is offered only when the hub check in
//! `scripts/deployment/azure/lib/network-egress.sh` accepts it. The existing peerings of each VNet are
//! listed too, so an operator can install into a VNet that is already connected.

use super::*;
use crate::hub_bootstrap_egress::{is_peering_name, is_private_ipv4, parse_hub_vnet_id, HubVnetRef};
use std::collections::{BTreeSet, HashMap};

const RESOURCE_GRAPH_URL: &str = "/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01";
pub(super) const SEARCH_TIMEOUT_SECS: u64 = 45;
/// Azure returns at most 1,000 rows for each page.
const PAGE_ROWS: usize = 1000;
const MAX_PAGES: usize = 5;
const MAX_SUBSCRIPTIONS: usize = 1000;
/// Paging needs `id` in the result and a stable order.
const QUERY: &str = r#"resources
| where type in~ ('microsoft.network/virtualnetworks', 'microsoft.network/loadbalancers', 'microsoft.network/azurefirewalls')
| project id, name, type, location, sku = tostring(sku.name), hasGateway = tostring(properties.subnets) matches regex @'(?i)/subnets/GatewaySubnet"', frontends = properties.frontendIPConfigurations, rules = properties.loadBalancingRules, firewallIps = properties.ipConfigurations, prefixes = properties.addressSpace.addressPrefixes, peerings = properties.virtualNetworkPeerings
| order by id asc"#;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct NextHop {
    pub ip: String,
    /// `firewall` or `load_balancer`.
    pub kind: &'static str,
    pub name: String,
}

/// An address range that a new spoke of the hub cannot use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct UsedRange {
    pub cidr: String,
    /// Name of the VNet that uses the range: the hub itself or one of its peers.
    pub vnet: String,
    pub vnet_id: String,
}

/// A connection between this VNet and another one that the search read too. Azure allows one for
/// each pair of VNets, with one resource on each side, and one side can be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct Peering {
    /// The VNet on the other side.
    pub vnet_id: String,
    pub vnet: String,
    pub resource_group: String,
    pub subscription_id: String,
    pub region: String,
    pub cidr: String,
    /// Peering name on this VNet, and on the other one.
    pub hub_name: Option<String>,
    pub fdai_name: Option<String>,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct HubVnet {
    pub id: String,
    pub name: String,
    pub resource_group: String,
    pub subscription_id: String,
    pub subscription_name: String,
    pub region: String,
    pub has_gateway: bool,
    pub next_hops: Vec<NextHop>,
    pub used_ranges: Vec<UsedRange>,
    pub peerings: Vec<Peering>,
}

pub(super) fn text<'a>(row: &'a Value, pointer: &str) -> &'a str {
    row.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim()
}

fn items<'a>(row: &'a Value, key: &str) -> &'a [Value] {
    row.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Resource Graph may change the case of the fixed ID segments. The deploy script needs them exact.
fn canonical_vnet_id(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split('/').collect();
    let ["", subs, sub, groups, rg, providers, namespace, kind, name] = parts.as_slice() else {
        return None;
    };
    let fixed = [
        (subs, "subscriptions"),
        (groups, "resourceGroups"),
        (providers, "providers"),
        (namespace, "Microsoft.Network"),
        (kind, "virtualNetworks"),
    ];
    if !fixed.iter().all(|(found, expected)| found.eq_ignore_ascii_case(expected)) {
        return None;
    }
    let id = format!("/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.Network/virtualNetworks/{name}");
    parse_hub_vnet_id(&id).is_some().then_some(id)
}

fn subscription_of(id: &str) -> &str {
    id.split('/').nth(2).unwrap_or("")
}

/// The private address of `config` when its subnet belongs to the VNet. The script looks for the
/// next hop only in the subscription of the hub, so `resource_id` must be in the same one.
fn address_in_vnet<'a>(config: &'a Value, resource_id: &str, vnet_id: &str) -> Option<&'a str> {
    let ip = text(config, "/properties/privateIPAddress");
    let subnet = text(config, "/properties/subnet/id").to_ascii_lowercase();
    let inside = subnet.starts_with(&format!("{}/subnets/", vnet_id.to_ascii_lowercase()));
    (inside && is_private_ipv4(ip) && subscription_of(resource_id).eq_ignore_ascii_case(subscription_of(vnet_id)))
        .then_some(ip)
}

/// True when `lb` forwards every port and protocol that arrives at `frontend_id`.
fn has_ha_ports_rule(lb: &Value, frontend_id: &str) -> bool {
    !frontend_id.is_empty()
        && items(lb, "rules").iter().any(|rule| {
            let port = |key: &str| rule.pointer(key).and_then(Value::as_u64);
            text(rule, "/properties/protocol") == "All"
                && port("/properties/frontendPort") == Some(0)
                && port("/properties/backendPort") == Some(0)
                && text(rule, "/properties/frontendIPConfiguration/id").eq_ignore_ascii_case(frontend_id)
        })
}

fn next_hops(rows: &[Value], vnet_id: &str) -> Vec<NextHop> {
    let mut found: Vec<NextHop> = Vec::new();
    for row in rows {
        let (id, name, kind) = (text(row, "/id"), text(row, "/name"), text(row, "/type"));
        let mut add = |ip: &str, kind: &'static str| {
            if !found.iter().any(|h| h.ip == ip) {
                found.push(NextHop { ip: ip.to_string(), kind, name: name.to_string() });
            }
        };
        if kind.eq_ignore_ascii_case("microsoft.network/azurefirewalls") {
            for config in items(row, "firewallIps") {
                if let Some(ip) = address_in_vnet(config, id, vnet_id) {
                    add(ip, "firewall");
                }
            }
        } else if kind.eq_ignore_ascii_case("microsoft.network/loadbalancers") && text(row, "/sku") == "Standard" {
            for frontend in items(row, "frontends") {
                if let Some(ip) = address_in_vnet(frontend, id, vnet_id) {
                    if has_ha_ports_rule(row, text(frontend, "/id")) {
                        add(ip, "load_balancer");
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| (a.kind, &a.name, &a.ip).cmp(&(b.kind, &b.name, &b.ip)));
    found
}

/// The ranges of the VNet and of its peers, which `fdai_net_static_checks` compares too.
fn used_ranges(row: &Value, id: &str) -> Vec<UsedRange> {
    let ranges = |prefixes: Option<&Value>, vnet_id: &str| -> Vec<UsedRange> {
        let vnet = vnet_id.rsplit('/').next().unwrap_or("");
        let cidrs = prefixes.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        cidrs
            .iter()
            .filter_map(Value::as_str)
            .map(|cidr| UsedRange { cidr: cidr.to_string(), vnet: vnet.to_string(), vnet_id: vnet_id.to_string() })
            .collect()
    };
    let mut found = ranges(row.get("prefixes"), id);
    for peering in items(row, "peerings") {
        let remote = text(peering, "/properties/remoteVirtualNetwork/id");
        found.extend(ranges(peering.pointer("/properties/remoteAddressSpace/addressPrefixes"), remote));
    }
    found
}

type PeeringSide = (String, bool);

/// Both sides of every peering, by the lowercase IDs of the VNet that lists it and of the other one.
fn peering_sides(rows: &[Value]) -> HashMap<(String, String), PeeringSide> {
    let mut sides = HashMap::new();
    for row in rows {
        for peering in items(row, "peerings") {
            let name = text(peering, "/name");
            // The deploy script takes a name back as an option, so it must follow the same rules.
            if name.is_empty() || !is_peering_name(name) {
                continue;
            }
            let remote = text(peering, "/properties/remoteVirtualNetwork/id");
            let connected = text(peering, "/properties/peeringState").eq_ignore_ascii_case("Connected");
            sides.insert((text(row, "/id").to_lowercase(), remote.to_lowercase()), (name.to_string(), connected));
        }
    }
    sides
}

fn add_peerings(found: &mut [HubVnet], sides: &HashMap<(String, String), PeeringSide>) {
    let index: HashMap<String, usize> = found.iter().enumerate().map(|(i, v)| (v.id.to_lowercase(), i)).collect();
    // A peering that only the other VNet still has counts too.
    let pairs: BTreeSet<(&str, &str)> =
        sides.keys().flat_map(|(a, b)| [(a.as_str(), b.as_str()), (b.as_str(), a.as_str())]).collect();
    for (own, other) in pairs {
        let (Some(&own_index), Some(&other_index)) = (index.get(own), index.get(other)) else { continue };
        let side = |a: &str, b: &str| sides.get(&(a.to_string(), b.to_string()));
        let (hub, fdai) = (side(own, other), side(other, own));
        let vnet = &found[other_index];
        let peering = Peering {
            vnet_id: vnet.id.clone(),
            vnet: vnet.name.clone(),
            resource_group: vnet.resource_group.clone(),
            subscription_id: vnet.subscription_id.clone(),
            region: vnet.region.clone(),
            cidr: vnet.used_ranges.first().filter(|r| r.vnet_id == vnet.id).map_or_else(String::new, |r| r.cidr.clone()),
            hub_name: hub.map(|s| s.0.clone()),
            fdai_name: fdai.map(|s| s.0.clone()),
            connected: hub.is_some_and(|s| s.1) && fdai.is_some_and(|s| s.1),
        };
        found[own_index].peerings.push(peering);
    }
}

/// Turns the query rows into hub candidates. VNets with a next hop and a gateway subnet come first.
pub(super) fn hub_candidates(rows: &[Value], subscriptions: &[Value]) -> Vec<HubVnet> {
    let mut found: Vec<HubVnet> = Vec::new();
    for row in rows {
        if !text(row, "/type").eq_ignore_ascii_case("microsoft.network/virtualnetworks") {
            continue;
        }
        let Some(id) = canonical_vnet_id(text(row, "/id")) else { continue };
        let Some(HubVnetRef { subscription_id, resource_group, name }) = parse_hub_vnet_id(&id) else { continue };
        let subscription_name = subscriptions
            .iter()
            .find(|s| text(s, "/id").eq_ignore_ascii_case(subscription_id))
            .map_or("", |s| text(s, "/name"));
        let gateway = row.get("hasGateway");
        found.push(HubVnet {
            name: name.to_string(),
            resource_group: resource_group.to_string(),
            subscription_id: subscription_id.to_string(),
            subscription_name: subscription_name.to_string(),
            region: text(row, "/location").to_string(),
            // Resource Graph returns a projected boolean as 0 or 1.
            has_gateway: gateway.is_some_and(|v| v.as_bool() == Some(true) || v.as_u64() == Some(1)),
            next_hops: next_hops(rows, &id),
            used_ranges: used_ranges(row, &id),
            peerings: Vec::new(),
            id,
        });
    }
    found.sort_by_cached_key(|v| {
        let (hop, gateway) = (!v.next_hops.is_empty(), v.has_gateway);
        (!(hop && gateway), !hop, !gateway, v.name.to_lowercase(), v.id.to_lowercase())
    });
    found.dedup_by(|a, b| a.id.eq_ignore_ascii_case(&b.id));
    add_peerings(&mut found, &peering_sides(rows));
    found
}

/// Resource ID of the VNet that this setup creates or updates, or `None` before a subscription is known.
pub(super) fn target_vnet_id(s: &BootstrapSessionState) -> Option<String> {
    let subscription = s.target_subscription().0?;
    let (group, name) = if s.install_target == "lifecycle-hub" {
        let (group, _, _) = s.effective_resource_group_for(&s.runtime_platform, &s.region, Some(&subscription));
        let name = s.vnet_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map_or_else(
            // The Hub deploy script names its VNet from the region.
            || super::target_names::hub_vnet_name(&crate::hub_bootstrap_naming::region_short_token(&s.region)),
            str::to_string,
        );
        (group, name)
    } else {
        let sel = BootstrapMatrixSelection {
            runtime_platform: s.runtime_platform.clone(),
            database_placement: s.database_placement.clone(),
            deployment_mode: s.deployment_mode.clone(),
            region: s.region.clone(),
        };
        // The operator may search before the private mode is saved, and a public plan lists no VNet.
        let planned = resolve_planned_resources_with_network(
            &sel,
            Some(&subscription),
            s.resource_group.as_deref(),
            s.vnet_name.as_deref(),
            s.vnet_cidr.as_deref(),
            "private-backends",
            &s.naming,
        );
        let named = |key: &str| planned.iter().find(|r| r.key == key).map(|r| r.name.clone());
        (named("resource_group")?, named("vnet")?)
    };
    Some(format!("/subscriptions/{subscription}/resourceGroups/{group}/providers/Microsoft.Network/virtualNetworks/{name}"))
}

/// True for the VNet that this setup creates or updates. A spoke cannot be its own hub.
fn is_target_vnet(s: &BootstrapSessionState, vnet: &HubVnet) -> bool {
    target_vnet_id(s).is_some_and(|id| id.eq_ignore_ascii_case(&vnet.id))
}

/// Maps an Azure CLI error to a state that the setup page explains.
fn failure_state(stderr: &str) -> &'static str {
    let lower = stderr.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["az login", "aadsts", "invalidauthenticationtoken", "expiredauthenticationtoken", "unauthorized("]) {
        "not_signed_in"
    } else if has(&["forbidden", "authorizationfailed", "accessdenied", "novalidsubscriptions"]) {
        "no_permission"
    } else {
        "failed"
    }
}

async fn query_page(query: &str, subscriptions: &[String], skip_token: Option<&str>) -> Result<Value, &'static str> {
    let mut options = json!({"resultFormat": "objectArray", "$top": PAGE_ROWS});
    if let Some(token) = skip_token {
        options["$skipToken"] = json!(token);
    }
    let body = json!({"subscriptions": subscriptions, "query": query, "options": options}).to_string();
    let out = tokio::process::Command::new("az")
        .args(["rest", "--method", "post", "--url", RESOURCE_GRAPH_URL, "--body", &body, "-o", "json"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| "failed")?;
    if !out.status.success() {
        return Err(failure_state(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|_| "failed")
}

/// Adds the rows of one page. Returns the token of the next page, and whether Azure cut the result.
fn take_page(page: &Value, rows: &mut Vec<Value>) -> Result<(Option<String>, bool), &'static str> {
    let data = page.get("data").and_then(Value::as_array).ok_or("failed")?;
    rows.extend(data.iter().cloned());
    let token = page.get("$skipToken").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string);
    let cut = token.is_none() && text(page, "/resultTruncated").eq_ignore_ascii_case("true");
    Ok((token, cut))
}

/// Reads every page up to the bound. The flag tells that some resources are missing.
pub(super) async fn search_rows(query: &str, subscriptions: &[String]) -> Result<(Vec<Value>, bool), &'static str> {
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return Err("failed");
    }
    let mut rows = Vec::new();
    let mut truncated = subscriptions.len() > MAX_SUBSCRIPTIONS;
    let subscriptions = &subscriptions[..subscriptions.len().min(MAX_SUBSCRIPTIONS)];
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let page = query_page(query, subscriptions, token.as_deref()).await?;
        let (next, cut) = take_page(&page, &mut rows)?;
        truncated |= cut;
        token = next;
        if token.is_none() {
            return Ok((rows, truncated));
        }
    }
    Ok((rows, true))
}

pub(super) fn subscription_ids(s: &BootstrapSessionState) -> Vec<String> {
    accounts::known_subscriptions(s).iter().map(|r| text(r, "/id").to_string()).filter(|id| !id.is_empty()).collect()
}

/// Keeps the found names for the support log and builds the response without the target VNet.
pub(super) fn finish_search(
    s: &mut BootstrapSessionState,
    result: Result<(Vec<Value>, bool), &'static str>,
) -> Value {
    let (rows, truncated) = match result {
        Ok(found) => found,
        Err(state) => return json!({"state": state, "truncated": false, "hub_vnets": []}),
    };
    s.found_hub_vnets = hub_candidates(&rows, accounts::known_subscriptions(s));
    let offered: Vec<&HubVnet> = s.found_hub_vnets.iter().filter(|v| !is_target_vnet(s, v)).collect();
    let state = if offered.is_empty() { "empty" } else { "ready" };
    json!({"state": state, "truncated": truncated, "hub_vnets": offered})
}

/// Registers the found names, so a log line that repeats one is masked in the support log.
pub(super) fn register_found_names(s: &BootstrapSessionState, masker: &mut support_log::SupportLogMasker) {
    for vnet in &s.found_hub_vnets {
        masker.register_identifier("sub", &vnet.subscription_id, "uuids");
        masker.register_identifier("rg", &vnet.resource_group, "identifiers");
        masker.register_identifier("vnet", &vnet.name, "identifiers");
        for hop in &vnet.next_hops {
            masker.register_identifier("next-hop", &hop.name, "identifiers");
        }
        for range in &vnet.used_ranges {
            masker.register_identifier("vnet", &range.vnet, "identifiers");
        }
        for name in vnet.peerings.iter().flat_map(|p| [&p.hub_name, &p.fdai_name]).flatten() {
            masker.register_identifier("peering", name, "identifiers");
        }
    }
}

/// `GET /setup/api/hub-networks`: searches Azure on every call. The page decides when to call it.
pub(super) async fn handle_setup_api_hub_networks(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) {
        return json_resp(status, &json!({"error": code}));
    }
    let unavailable = || json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    let subscriptions = {
        let Ok(mut guard) = ctx.session.write() else { return unavailable() };
        sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
        subscription_ids(&guard)
    };
    let result = if subscriptions.is_empty() {
        Err("not_signed_in")
    } else {
        tokio::time::timeout(std::time::Duration::from_secs(SEARCH_TIMEOUT_SECS), search_rows(QUERY, &subscriptions))
            .await
            .unwrap_or(Err("failed"))
    };
    let Ok(mut guard) = ctx.session.write() else { return unavailable() };
    if subscription_ids(&guard) != subscriptions {
        // Another account signed in meanwhile. Its operator must not see these names.
        return json_resp(StatusCode::CONFLICT, &json!({"error": "subscriptions_changed"}));
    }
    let body = finish_search(&mut guard, result);
    json_resp(StatusCode::OK, &body)
}

/// The subnets of a VNet, with what decides whether FDAI can use each of them.
fn subnet_choices(vnet: &Value) -> Vec<Value> {
    let last = |id: &str| id.rsplit('/').next().unwrap_or("").to_string();
    items(vnet, "subnets")
        .iter()
        .filter(|subnet| !text(subnet, "/name").is_empty())
        .map(|subnet| {
            let cidr = Some(text(subnet, "/addressPrefix")).filter(|c| !c.is_empty()).unwrap_or(text(subnet, "/addressPrefixes/0"));
            json!({
                "name": text(subnet, "/name"),
                "cidr": cidr,
                "used": !items(subnet, "ipConfigurations").is_empty() || !items(subnet, "privateEndpoints").is_empty(),
                "service": text(subnet, "/delegations/0/serviceName"),
                "route_table": last(text(subnet, "/routeTable/id")),
            })
        })
        .collect()
}

/// `GET /setup/api/vnet-subnets?vnet_id=`: the subnets of a VNet that the last search found.
pub(super) async fn handle_setup_api_vnet_subnets(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    fdai_http_runtime::axum::extract::Query(query): fdai_http_runtime::axum::extract::Query<HashMap<String, String>>,
) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) {
        return json_resp(status, &json!({"error": code}));
    }
    let wanted = query.get("vnet_id").map_or("", String::as_str);
    let known = match ctx.session.read() {
        Ok(s) => s.found_hub_vnets.iter().find(|v| v.id.eq_ignore_ascii_case(wanted)).map(|v| v.id.clone()),
        Err(_) => return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"})),
    };
    // Only names that the search found reach the command.
    let Some(id) = known else { return json_resp(StatusCode::OK, &json!({"state": "not_found", "subnets": []})) };
    let read = tokio::process::Command::new("az")
        .args(["network", "vnet", "show", "--ids", &id, "-o", "json", "--only-show-errors"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(SEARCH_TIMEOUT_SECS), read).await;
    let body = match out {
        Ok(Ok(out)) if out.status.success() => match serde_json::from_slice::<Value>(&out.stdout) {
            Ok(vnet) => json!({"state": "ready", "subnets": subnet_choices(&vnet)}),
            Err(_) => json!({"state": "failed", "subnets": []}),
        },
        Ok(Ok(out)) => json!({"state": failure_state(&String::from_utf8_lossy(&out.stderr)), "subnets": []}),
        _ => json!({"state": "failed", "subnets": []}),
    };
    json_resp(StatusCode::OK, &body)
}

#[cfg(test)]
#[path = "hub_bootstrap_hub_discovery_tests.rs"]
mod tests;
