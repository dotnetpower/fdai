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
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AzureNetworkFacts {
    /// `private`, `public`, or `unknown` when Azure did not say.
    pub access: String,
    pub virtual_network: Option<AzureVirtualNetwork>,
    /// Where the default route sends outbound traffic, when a route table does that.
    pub next_hop: Option<String>,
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

/// The virtual network `wanted`, or the only one when nothing says which one the installation uses.
#[must_use]
pub fn parse_virtual_network(raw: &str, wanted: &str) -> Option<AzureVirtualNetwork> {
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
    })
}

/// Address of the firewall that the default route names.
#[must_use]
pub fn parse_next_hop(raw: &str) -> Option<String> {
    rows(raw)
        .iter()
        .flat_map(|table| table.pointer("/routes").and_then(Value::as_array).cloned().unwrap_or_default())
        .find(|r| text(r, "/addressPrefix") == "0.0.0.0/0" && text(r, "/nextHopType").eq_ignore_ascii_case("virtualappliance"))
        .map(|r| text(&r, "/nextHopIpAddress"))
        .filter(|ip| !ip.is_empty())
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

/// Next hop of a subnet outside the resource group, for an installation in a network that already existed.
async fn next_hop_of_subnet(subnet: &str) -> Result<Option<String>, String> {
    let raw = run_az_stdout(&["network", "vnet", "subnet", "show", "--ids", subnet, "-o", "json"], AZ_TIMEOUT_SECS).await?;
    let table = rows(&raw).first().map(|r| text(r, "/routeTable/id")).unwrap_or_default();
    if !is_resource_id(&table) {
        return Ok(None);
    }
    let raw = run_az_stdout(&["network", "route-table", "show", "--ids", &table, "-o", "json"], AZ_TIMEOUT_SECS).await?;
    Ok(parse_next_hop(&raw))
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
    let (networks, tables) = (take("network", networks), take("routes", tables));
    let private_endpoints = parse_private_endpoints(&take("private_endpoints", endpoints));

    let subnet_network = subnet.split("/subnets/").next().map(last_part).unwrap_or_default();
    let mut virtual_network = parse_virtual_network(&networks, &subnet_network);
    let mut next_hop = parse_next_hop(&tables);
    if virtual_network.is_none() && !subnet_network.is_empty() {
        virtual_network = Some(AzureVirtualNetwork { name: subnet_network, ..Default::default() });
        if next_hop.is_none() && is_resource_id(&subnet) {
            match next_hop_of_subnet(&subnet).await {
                Ok(found) => next_hop = found,
                Err(detail) => warnings.push(json!({"part": "routes", "detail": detail})),
            }
        }
    }
    let network = AzureNetworkFacts { access, virtual_network, next_hop, private_endpoints };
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
