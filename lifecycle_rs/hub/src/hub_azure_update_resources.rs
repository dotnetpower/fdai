// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The Azure resources of one installation, for the diagram on the update page.
//!
//! Reads with the Azure CLI of this computer and changes nothing. A part that Azure doesn't return
//! becomes a warning, because a diagram with a gap is better than no update page.

use crate::hub_azure_running_images::with_running_images;
use crate::hub_azure_update::run_az_stdout;
use crate::hub_azure_update_progress::{classify_component_from_app, extract_image_tag};
use crate::hub_bootstrap_validation::{validate_azure_resource_group, validate_azure_subscription_id};
use crate::hub_routes::{err_resp, json_resp};
use crate::hub_state::{HubError, LifecycleHubState};
use fdai_http_runtime::axum::extract::{Query, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const AZ_TIMEOUT_SECS: u64 = 45;
/// Reads that may run at the same time for all pages together. Each starts several Azure CLI processes.
static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzureResourceRow {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzureAppRow {
    pub name: String,
    /// Component of the release, or empty for another application such as the database.
    pub component: String,
    /// `Running`, `Stopped`, and so on, as Azure reports it.
    pub state: String,
    pub image: String,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzurePrivateEndpoint {
    pub name: String,
    pub target_type: String,
    pub target_name: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzureVirtualNetwork {
    pub name: String,
    pub address_space: Vec<String>,
    pub peerings: Vec<String>,
    /// Only the subnets that this installation uses.
    pub subnets: Vec<AzureSubnet>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzureSubnet {
    pub name: String,
    pub cidr: String,
    /// `apps`, or `endpoints` for the subnet of the private endpoints.
    pub role: &'static str,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzureNetworkFacts {
    /// `private`, `public`, or `unknown` when Azure did not say.
    pub access: String,
    pub virtual_network: Option<AzureVirtualNetwork>,
    /// Where the default route sends outbound traffic, when a route table does that.
    pub next_hop: Option<String>,
    /// Name of that route table.
    pub route_table: Option<String>,
    pub private_endpoints: Vec<AzurePrivateEndpoint>,
}

fn rows(raw: &str) -> Vec<Value> {
    match serde_json::from_str(raw) {
        Ok(Value::Array(rows)) => rows,
        Ok(row @ Value::Object(_)) => vec![row],
        _ => Vec::new(),
    }
}

fn text(row: &Value, path: &str) -> String {
    row.pointer(path).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Name after the last `/` of an Azure resource id.
fn last_part(id: &str) -> String {
    id.rsplit('/').next().unwrap_or_default().to_string()
}

/// Type of the resource that `id` names, such as `microsoft.keyvault/vaults`, in lower case.
fn type_of_id(id: &str) -> String {
    let mut parts = id.split("/providers/").last().unwrap_or_default().split('/');
    match (parts.next(), parts.next()) {
        (Some(provider), Some(kind)) => format!("{provider}/{kind}").to_ascii_lowercase(),
        _ => String::new(),
    }
}

#[must_use]
pub fn parse_resources(raw: &str) -> Vec<AzureResourceRow> {
    let mut out: Vec<AzureResourceRow> = rows(raw)
        .iter()
        .map(|r| AzureResourceRow { name: text(r, "/name"), kind: text(r, "/type").to_ascii_lowercase() })
        .filter(|r| !r.name.is_empty() && !r.kind.is_empty())
        .collect();
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
    out
}

#[must_use]
pub fn parse_apps(raw: &str) -> Vec<AzureAppRow> {
    rows(raw)
        .iter()
        .map(|app| {
            let (name, image) = (text(app, "/name"), text(app, "/properties/template/containers/0/image"));
            let component = classify_component_from_app(&name, &image).unwrap_or_default().to_string();
            AzureAppRow {
                state: text(app, "/properties/runningStatus"),
                version: extract_image_tag(&image).filter(|_| !component.is_empty()),
                name,
                component,
                image,
            }
        })
        .filter(|app| !app.name.is_empty())
        .collect()
}

#[must_use]
pub fn parse_private_endpoints(raw: &str) -> Vec<AzurePrivateEndpoint> {
    rows(raw)
        .iter()
        .filter_map(|r| {
            let id = ["/privateLinkServiceConnections/0/privateLinkServiceId", "/manualPrivateLinkServiceConnections/0/privateLinkServiceId"]
                .iter()
                .map(|path| text(r, path))
                .find(|id| !id.is_empty())?;
            Some(AzurePrivateEndpoint { name: text(r, "/name"), target_type: type_of_id(&id), target_name: last_part(&id) })
        })
        .collect()
}

/// Ids of the subnets that hold the private endpoints.
fn endpoint_subnets(raw: &str) -> Vec<String> {
    rows(raw).iter().map(|r| text(r, "/subnet/id")).filter(|id| !id.is_empty()).collect()
}

/// Id of the route table on the subnet `subnet`. `None` when the networks in `raw` do not hold that subnet.
fn table_of_subnet(raw: &str, subnet: &str) -> Option<String> {
    rows(raw)
        .iter()
        .flat_map(|r| r.pointer("/subnets").and_then(Value::as_array).cloned().unwrap_or_default())
        .find(|s| !subnet.is_empty() && text(s, "/id").eq_ignore_ascii_case(subnet))
        .map(|s| text(&s, "/routeTable/id"))
}

/// The virtual network `wanted`, or the only one when nothing says which one the installation uses.
/// `apps` is the id of the subnet that the apps run in, `endpoints` are those of the private endpoints.
#[must_use]
pub fn parse_virtual_network(raw: &str, wanted: &str, apps: &str, endpoints: &[String]) -> Option<AzureVirtualNetwork> {
    let all = rows(raw);
    let row = match all.iter().find(|r| !wanted.is_empty() && text(r, "/name").eq_ignore_ascii_case(wanted)) {
        Some(row) => row,
        None if wanted.is_empty() && all.len() == 1 => all.first()?,
        None => return None,
    };
    let list = |path: &str| row.pointer(path).and_then(Value::as_array).cloned().unwrap_or_default();
    Some(AzureVirtualNetwork {
        name: text(row, "/name"),
        address_space: list("/addressSpace/addressPrefixes").iter().filter_map(Value::as_str).map(String::from).collect(),
        peerings: list("/virtualNetworkPeerings")
            .iter()
            .filter(|p| text(p, "/peeringState").eq_ignore_ascii_case("connected"))
            .map(|p| last_part(&text(p, "/remoteVirtualNetwork/id")))
            .filter(|name| !name.is_empty())
            .collect(),
        subnets: list("/subnets")
            .iter()
            .filter_map(|s| {
                let id = text(s, "/id");
                let role = if !apps.is_empty() && id.eq_ignore_ascii_case(apps) {
                    "apps"
                } else if endpoints.iter().any(|e| e.eq_ignore_ascii_case(&id)) {
                    "endpoints"
                } else {
                    return None;
                };
                // Azure fills one of the two fields.
                let cidr = [text(s, "/addressPrefix"), text(s, "/addressPrefixes/0")].into_iter().find(|c| !c.is_empty());
                Some(AzureSubnet { name: text(s, "/name"), cidr: cidr.unwrap_or_default(), role })
            })
            .collect(),
    })
}

/// Name of the route table with a default route to a firewall, and the address of that firewall.
/// With `wanted`, the id of a table, no other table counts.
#[must_use]
pub fn parse_next_hop(raw: &str, wanted: &str) -> Option<(String, String)> {
    rows(raw).iter().filter(|table| wanted.is_empty() || text(table, "/id").eq_ignore_ascii_case(wanted)).find_map(|table| {
        table
            .pointer("/routes")
            .and_then(Value::as_array)?
            .iter()
            .find(|r| text(r, "/addressPrefix") == "0.0.0.0/0" && text(r, "/nextHopType").eq_ignore_ascii_case("virtualappliance"))
            .map(|r| (text(table, "/name"), text(r, "/nextHopIpAddress")))
            .filter(|(_, ip)| !ip.is_empty())
    })
}

/// Whether the installation answers only inside its network, and the id of the subnet it runs in.
#[must_use]
pub fn parse_access(environments: &str, clusters: &str) -> (String, String) {
    if let Some(env) = rows(environments).first() {
        let internal = env.pointer("/properties/vnetConfiguration/internal").and_then(Value::as_bool).unwrap_or(false);
        let subnet = text(env, "/properties/vnetConfiguration/infrastructureSubnetId");
        return (String::from(if internal { "private" } else { "public" }), subnet);
    }
    if let Some(cluster) = rows(clusters).first() {
        let private = cluster.pointer("/apiServerAccessProfile/enablePrivateCluster").and_then(Value::as_bool).unwrap_or(false);
        let subnet = text(cluster, "/agentPoolProfiles/0/vnetSubnetId");
        // A public API server says nothing about the address of the Console.
        return (String::from(if private { "private" } else { "unknown" }), subnet);
    }
    (String::from("unknown"), String::new())
}

fn is_resource_id(id: &str) -> bool {
    id.starts_with("/subscriptions/") && id.bytes().all(|b| b.is_ascii_graphic())
}

/// A network or route table outside the resource group, for an installation in a network that already existed.
async fn show(kind: &str, id: &str) -> Result<String, String> {
    run_az_stdout(&["network", kind, "show", "--ids", id, "-o", "json"], AZ_TIMEOUT_SECS).await
}

/// `GET /v1/azure-installations/resources?subscription_id=&resource_group=`
pub async fn handle_get_azure_installation_resources(
    State(st): State<Arc<LifecycleHubState>>,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_direct_update_disabled"));
    }
    let get = |key: &str| q.get(key).map(String::as_str).unwrap_or_default();
    let (group, subscription) = match (
        validate_azure_resource_group(get("resource_group")),
        validate_azure_subscription_id(get("subscription_id")),
    ) {
        (Ok(group), Ok(subscription)) if !group.is_empty() && !subscription.is_empty() => (group, subscription),
        (Err(code), _) | (_, Err(code)) => return err_resp(&HubError::unprocessable(code)),
        _ => return err_resp(&HubError::unprocessable("resource_group_and_subscription_required")),
    };
    let Ok(_permit) = READS.acquire().await else {
        return err_resp(&HubError::unavailable("hub_stopping"));
    };
    let resources = match run_az_stdout(&["resource", "list", "-g", &group, "--subscription", &subscription, "-o", "json"], AZ_TIMEOUT_SECS).await {
        Ok(raw) => parse_resources(&raw),
        Err(detail) => return json_resp(StatusCode::BAD_GATEWAY, &json!({"error": "azure_resources_unavailable", "detail": detail})),
    };

    let has = |kind: &str| resources.iter().any(|r| r.kind == kind);
    let list = |wanted: bool, command: &'static [&'static str]| {
        let (group, subscription) = (group.clone(), subscription.clone());
        async move {
            if !wanted {
                return Ok(String::from("[]"));
            }
            let mut args = command.to_vec();
            args.extend(["-g", &group, "--subscription", &subscription, "-o", "json"]);
            run_az_stdout(&args, AZ_TIMEOUT_SECS).await
        }
    };
    let account = ["account", "show", "--subscription", &subscription, "--query", "name", "-o", "tsv"];
    let (name, apps, environments, clusters, networks, tables, endpoints) = tokio::join!(
        run_az_stdout(&account, AZ_TIMEOUT_SECS),
        list(has("microsoft.app/containerapps"), &["containerapp", "list"]),
        list(has("microsoft.app/managedenvironments"), &["containerapp", "env", "list"]),
        list(has("microsoft.containerservice/managedclusters"), &["aks", "list"]),
        list(has("microsoft.network/virtualnetworks"), &["network", "vnet", "list"]),
        list(has("microsoft.network/routetables"), &["network", "route-table", "list"]),
        list(has("microsoft.network/privateendpoints"), &["network", "private-endpoint", "list"]),
    );
    let mut warnings: Vec<Value> = Vec::new();
    let mut take = |part: &str, answer: Result<String, String>| {
        answer.unwrap_or_else(|detail| {
            warnings.push(json!({"part": part, "detail": detail}));
            String::from("[]")
        })
    };
    let apps = take("apps", apps);
    let apps = parse_apps(&with_running_images(apps, &subscription).await);
    let (access, subnet) = parse_access(&take("environment", environments), &take("cluster", clusters));
    let (mut networks, tables) = (take("network", networks), take("routes", tables));
    let endpoints = take("private_endpoints", endpoints);
    let (private_endpoints, endpoint_subnets) = (parse_private_endpoints(&endpoints), endpoint_subnets(&endpoints));

    let network_id = subnet.split("/subnets/").next().unwrap_or_default();
    let subnet_network = last_part(network_id);
    let mut virtual_network = parse_virtual_network(&networks, &subnet_network, &subnet, &endpoint_subnets);
    if virtual_network.is_none() && is_resource_id(network_id) {
        match show("vnet", network_id).await {
            Ok(raw) => {
                virtual_network = parse_virtual_network(&raw, &subnet_network, &subnet, &endpoint_subnets);
                networks = raw;
            }
            Err(detail) => warnings.push(json!({"part": "network", "detail": detail})),
        }
        // Without the right to read it, the name is still known.
        virtual_network = virtual_network.or(Some(AzureVirtualNetwork { name: subnet_network, ..Default::default() }));
    }
    let route = match table_of_subnet(&networks, &subnet) {
        // Another table in the group says nothing about the way out of the apps.
        Some(table) if table.is_empty() => None,
        Some(table) if parse_next_hop(&tables, &table).is_none() && is_resource_id(&table) => match show("route-table", &table).await {
            Ok(raw) => parse_next_hop(&raw, ""),
            Err(detail) => {
                warnings.push(json!({"part": "routes", "detail": detail}));
                None
            }
        },
        Some(table) => parse_next_hop(&tables, &table),
        None => parse_next_hop(&tables, ""),
    };
    let (route_table, next_hop) = route.unzip();
    let network = AzureNetworkFacts { access, virtual_network, next_hop, route_table, private_endpoints };
    json_resp(
        StatusCode::OK,
        &json!({
            "subscription_id": subscription,
            // Empty when the name is unknown. The page then shows the ID.
            "subscription_name": name.unwrap_or_default().trim(),
            "resource_group": group,
            "resources": resources,
            "apps": apps,
            "network": network,
            "warnings": warnings,
        }),
    )
}

#[cfg(test)]
#[path = "hub_azure_update_resources_tests.rs"]
mod tests;
