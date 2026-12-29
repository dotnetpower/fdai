use super::*;

const NET: &str = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network";

#[test]
fn resources_are_sorted_by_type_and_rows_without_a_name_are_left_out() {
    let raw = json!([
        {"name": "kv", "type": "Microsoft.KeyVault/vaults"},
        {"name": "app-b", "type": "Microsoft.App/containerApps"},
        {"name": "app-a", "type": "Microsoft.App/containerApps"},
        {"type": "Microsoft.App/containerApps"},
    ]);
    let names: Vec<_> = parse_resources(&raw.to_string()).into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["app-a", "app-b", "kv"]);
    assert!(parse_resources("not json").is_empty());
}

#[test]
fn apps_name_their_component_version_and_state() {
    let app = |name: &str, image: &str, state: &str| json!({"name": name, "properties": {"runningStatus": state, "template": {"containers": [{"image": image}]}}});
    let raw = json!([
        app("x-ca-web-prd", "reg.azurecr.io/fdai-console-v1:0.7.0", "Running"),
        app("x-ca-core-prd", "reg.azurecr.io/fdai-core-control-plane@sha256:ab", "Stopped"),
        app("x-ca-pg-prd", "reg.azurecr.io/fdai-pgvector:pg16", "Running"),
    ]);
    let apps = parse_apps(&raw.to_string());
    let rows: Vec<_> = apps.iter().map(|a| (a.component.as_str(), a.version.as_deref(), a.state.as_str())).collect();
    assert_eq!(rows, [("console-v1", Some("0.7.0"), "Running"), ("core-control-plane", None, "Stopped"), ("", None, "Running")]);
}

#[test]
fn a_private_network_with_a_firewall_is_read_from_azure() {
    let env = json!([{"name": "cae", "properties": {"vnetConfiguration": {"internal": true, "infrastructureSubnetId": format!("{NET}/virtualNetworks/vnet-a/subnets/app")}}}]);
    let (access, subnet) = parse_access(&env.to_string(), "[]");
    assert_eq!(access, "private");
    assert!(is_resource_id(&subnet));
    let vnets = json!([
        {"name": "vnet-b"},
        {"name": "vnet-a", "addressSpace": {"addressPrefixes": ["10.0.0.0/24"]}, "virtualNetworkPeerings": [
            {"peeringState": "Connected", "remoteVirtualNetwork": {"id": format!("{NET}/virtualNetworks/hub")}},
            {"peeringState": "Disconnected", "remoteVirtualNetwork": {"id": format!("{NET}/virtualNetworks/old")}},
        ]},
    ]);
    let vnet = parse_virtual_network(&vnets.to_string(), "vnet-a").unwrap();
    assert_eq!((vnet.address_space, vnet.peerings), (vec![String::from("10.0.0.0/24")], vec![String::from("hub")]));
    // A network of another resource group must not be replaced by the one that happens to be here.
    assert!(parse_virtual_network(&vnets.to_string(), "vnet-elsewhere").is_none());

    let table = |kind: &str, prefix: &str| json!([{"routes": [{"addressPrefix": prefix, "nextHopType": kind, "nextHopIpAddress": "10.9.0.4"}]}]).to_string();
    assert_eq!(parse_next_hop(&table("VirtualAppliance", "0.0.0.0/0")).as_deref(), Some("10.9.0.4"));
    assert_eq!(parse_next_hop(&table("VirtualAppliance", "10.1.0.0/16")), None);
    assert_eq!(parse_next_hop(&table("Internet", "0.0.0.0/0")), None);

    let endpoints = json!([{"name": "pe-kv", "privateLinkServiceConnections": [{"privateLinkServiceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.KeyVault/vaults/kv"}]}]);
    assert_eq!(parse_private_endpoints(&endpoints.to_string()), [AzurePrivateEndpoint {
        name: String::from("pe-kv"),
        target_type: String::from("microsoft.keyvault/vaults"),
        target_name: String::from("kv"),
    }]);
}

#[test]
fn a_cluster_and_an_unreadable_environment_are_told_apart() {
    let aks = json!([{"apiServerAccessProfile": {"enablePrivateCluster": true}, "agentPoolProfiles": [{"vnetSubnetId": "/subscriptions/s/x"}]}]);
    assert_eq!(parse_access("[]", &aks.to_string()), (String::from("private"), String::from("/subscriptions/s/x")));
    assert_eq!(parse_access("[{}]", "[]").0, "public");
    assert_eq!(parse_access("[]", "[]").0, "unknown");
    assert!(!is_resource_id("--help") && !is_resource_id("/subscriptions/a b"));
}
