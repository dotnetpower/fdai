
use super::*;

#[test]
fn arm_url_allowlist_blocks_non_arm_endpoints() {
    assert_eq!(
        validate_arm_base_url("https://management.azure.com/", false),
        Ok(String::from("https://management.azure.com"))
    );
    assert!(validate_arm_base_url("https://evil.example.com", false).is_err());
    assert!(validate_arm_base_url("http://127.0.0.1:18080", false).is_err());
    assert!(validate_arm_base_url("http://127.0.0.1:18080", true).is_ok());

    assert!(validate_arm_next_link(
        "https://management.azure.com/subscriptions/abc/resourcegroups?api-version=2021-04-01&$skiptoken=xyz",
        false
    ).is_ok());
    assert!(validate_arm_next_link("https://evil.example.com/next", false).is_err());
    assert!(validate_arm_next_link("http://127.0.0.1:18080/next", false).is_err());
    assert!(validate_arm_next_link("http://127.0.0.1:18080/next", true).is_ok());
}

#[test]
fn arm_urls_reject_local_lookalike_hosts_in_test_mode() {
    let url = "http://127.0.0.1:80@evil.example/next";
    assert!(validate_arm_base_url(url, true).is_err());
    assert!(validate_arm_next_link(url, true).is_err());
}

#[test]
fn neutral_id_and_parent_match_canonical_projection_contract() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let scope = scope_prefix_for_subscription(sub);
    assert!(scope.starts_with("scope-"));
    assert_eq!(scope.len(), "scope-".len() + 16);

    let rg_arm = format!("/subscriptions/{sub}/resourceGroups/My-Sample-RG");
    assert_eq!(to_neutral_id(&rg_arm), format!("{scope}/resource-group/my-sample-rg"));
    assert_eq!(parent_neutral_id(&rg_arm), Some(scope.clone()));

    let vm_arm = format!(
        "/subscriptions/{sub}/resourceGroups/My-Sample-RG/providers/Microsoft.Compute/virtualMachines/vm-01"
    );
    assert_eq!(
        to_neutral_id(&vm_arm),
        format!("{scope}/resource-group/my-sample-rg/providers/microsoft.compute/virtualmachines/vm-01")
    );
    assert_eq!(
        parent_neutral_id(&vm_arm),
        Some(format!("{scope}/resource-group/my-sample-rg"))
    );

    let sub_arm = format!("/subscriptions/{sub}");
    assert_eq!(to_neutral_id(&sub_arm), scope);
    assert_eq!(parent_neutral_id(&sub_arm), None);
}

#[test]
fn resource_type_catalog_maps_official_arm_types_and_kinds() {
    assert_eq!(
        resolve_neutral_resource_type("microsoft.resources/subscriptions/resourcegroups", ""),
        "resource-group"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Resources/subscriptions", ""),
        "subscription"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Compute/virtualMachines", ""),
        "compute.vm"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Network/virtualNetworks", ""),
        "network.vnet"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Web/sites", "functionapp,linux"),
        "compute.function"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Web/sites", "app,linux"),
        "compute.web-app"
    );
}

#[test]
fn project_arg_row_emits_resource_group_and_nested_vnet_subnets() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let rg_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
        "name": "rg-demo",
        "type": "microsoft.resources/subscriptions/resourcegroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "properties": { "provisioningState": "Succeeded" },
        "tags": { "env": "dev" }
    });
    let (rg_recs, rg_links) = project_arg_row(&rg_row);
    assert_eq!(rg_recs.len(), 1);
    assert_eq!(rg_recs[0].neutral_type, "resource-group");
    assert_eq!(rg_recs[0].envelope_json["type"], "resource-group");
    assert_eq!(
        rg_recs[0].envelope_json["properties"]["providerType"],
        "Microsoft.Resources/resourceGroups"
    );
    assert_eq!(rg_links.len(), 1);
    assert_eq!(rg_links[0].link_type, "contains");
    assert_eq!(rg_links[0].from_type, "subscription");

    let vnet_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main"),
        "name": "vnet-main",
        "type": "microsoft.network/virtualnetworks",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "subnets": [
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main/subnets/snet-app"),
                    "name": "snet-app",
                    "properties": { "provisioningState": "Succeeded" }
                }
            ]
        }
    });
    let (vnet_recs, vnet_links) = project_arg_row(&vnet_row);
    assert_eq!(vnet_recs.len(), 2);
    assert_eq!(vnet_recs[0].neutral_type, "network.vnet");
    assert_eq!(vnet_recs[1].neutral_type, "network.subnet");
    assert_eq!(vnet_links.len(), 2);
    assert_eq!(vnet_links[1].from_type, "network.vnet");
    assert_eq!(vnet_links[1].to_type, "network.subnet");
}

#[test]
fn fingerprint_stays_stable_when_unchanged_and_changes_on_tag_or_location_edit() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let rg_a = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
        "name": "rg-demo",
        "type": "microsoft.resources/subscriptions/resourcegroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "properties": { "provisioningState": "Succeeded" }
    });
    let (recs_a, _) = project_arg_row(&rg_a);
    let fp_from_existing = existing_row_fingerprint(&recs_a[0].envelope_json);
    assert_eq!(recs_a[0].compare_fingerprint, fp_from_existing);

    let rg_b = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
        "name": "rg-demo",
        "type": "microsoft.resources/subscriptions/resourcegroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "properties": { "provisioningState": "Succeeded" },
        "tags": { "owner": "ops" }
    });
    let (recs_b, _) = project_arg_row(&rg_b);
    assert_ne!(recs_a[0].compare_fingerprint, recs_b[0].compare_fingerprint);

    // HOLE-02: internal ARM properties mutation MUST change fingerprint even if tags & state stay identical
    let nsg_a = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/networkSecurityGroups/nsg-app"),
        "name": "nsg-app",
        "type": "microsoft.network/networksecuritygroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "securityRules": [{"name": "deny-ssh", "properties": {"access": "Deny", "destinationPortRange": "22"}}]
        }
    });
    let nsg_b = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/networkSecurityGroups/nsg-app"),
        "name": "nsg-app",
        "type": "microsoft.network/networksecuritygroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "securityRules": [{"name": "allow-ssh", "properties": {"access": "Allow", "destinationPortRange": "22"}}]
        }
    });
    let (na, _) = project_arg_row(&nsg_a);
    let (nb, _) = project_arg_row(&nsg_b);
    assert_eq!(na[0].compare_fingerprint, existing_row_fingerprint(&na[0].envelope_json));
    assert_ne!(na[0].compare_fingerprint, nb[0].compare_fingerprint);
}

#[test]
fn project_arg_row_distills_cross_resource_topology_links_beyond_contains() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let nsg_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/networkSecurityGroups/nsg-aks");
    let rt_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/routeTables/rt-aks");
    let peer_vnet = format!("/subscriptions/{sub}/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub");
    let snet_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main/subnets/snet-aks");

    let vnet_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main"),
        "name": "vnet-main",
        "type": "microsoft.network/virtualnetworks",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "virtualNetworkPeerings": [
                { "name": "to-hub", "properties": { "remoteVirtualNetwork": { "id": peer_vnet } } }
            ],
            "subnets": [
                {
                    "id": snet_id,
                    "name": "snet-aks",
                    "properties": {
                        "provisioningState": "Succeeded",
                        "networkSecurityGroup": { "id": nsg_id },
                        "routeTable": { "id": rt_id }
                    }
                }
            ]
        }
    });
    let (_recs, links) = project_arg_row(&vnet_row);
    assert!(links.iter().any(|l| l.link_type == "peered_with" && l.to_id == to_neutral_id(&peer_vnet)));
    assert!(links.iter().any(|l| l.link_type == "attached_to" && l.from_id == to_neutral_id(&snet_id) && l.to_id == to_neutral_id(&nsg_id)));
    assert!(links.iter().any(|l| l.link_type == "routes_to" && l.from_id == to_neutral_id(&snet_id) && l.to_id == to_neutral_id(&rt_id)));

    let pe_target = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.DBforPostgreSQL/flexibleServers/pg-orders");
    let pe_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/privateEndpoints/pe-pg"),
        "name": "pe-pg",
        "type": "microsoft.network/privateendpoints",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "subnet": { "id": snet_id },
            "privateLinkServiceConnections": [
                { "name": "conn1", "properties": { "privateLinkServiceId": pe_target } }
            ]
        }
    });
    let (_pe_recs, pe_links) = project_arg_row(&pe_row);
    assert!(pe_links.iter().any(|l| l.link_type == "attached_to" && l.to_id == to_neutral_id(&snet_id)));
    assert!(pe_links.iter().any(|l| l.link_type == "attached_to" && l.to_id == to_neutral_id(&pe_target)));

    // OPT-03: PaaS VNet Service Endpoint, Firewall/AppGw/LB, Log Analytics, and Subnet -> NAT Gateway
    let nat_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/natGateways/nat-egress");
    let law_id = format!("/subscriptions/{sub}/resourceGroups/rg-ops/providers/Microsoft.OperationalInsights/workspaces/law-central");
    let stg_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Storage/storageAccounts/stgprod01"),
        "name": "stgprod01",
        "type": "microsoft.storage/storageaccounts",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "networkAcls": {
                "virtualNetworkRules": [{ "id": snet_id }]
            }
        }
    });
    let (_, stg_links) = project_arg_row(&stg_row);
    assert!(stg_links.iter().any(|l| l.link_type == "depends_on" && l.to_id == to_neutral_id(&snet_id)));

    let appi_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Insights/components/appi-web"),
        "name": "appi-web",
        "type": "microsoft.insights/components",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "WorkspaceResourceId": law_id
        }
    });
    let (_, appi_links) = project_arg_row(&appi_row);
    assert!(appi_links.iter().any(|l| l.link_type == "emits_to" && l.to_id == to_neutral_id(&law_id)));

    let nat_subnet_links = extract_subnet_topology_links(&json!({ "natGateway": { "id": nat_id } }), &to_neutral_id(&snet_id));
    assert!(nat_subnet_links.iter().any(|l| l.link_type == "depends_on" && l.to_id == to_neutral_id(&nat_id)));
}

#[test]
fn bitemporal_valid_from_and_observed_inhibitors_distill_real_arm_properties() {
    let env = json!({
        "properties": {
            "properties": {
                "changedTime": "2026-12-08T11:22:33Z",
                "networkSecurityGroup": { "id": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg-1" },
                "publicNetworkAccess": "Disabled",
                "enableSoftDelete": true,
                "privateEndpointConnections": [{ "id": "pe-1" }],
                "workspaceResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.OperationalInsights/workspaces/law-1"
            }
        }
    });
    assert_eq!(
        extract_effective_valid_from_iso(&env, "2026-12-09T00:00:00Z"),
        "2026-12-08T11:22:33Z"
    );
    let inh = extract_observed_unless_inhibitors(&env);
    assert!(inh.iter().any(|g| g == "zero_trust_nsg_guard"));
    assert!(inh.iter().any(|g| g == "private_endpoint_isolation"));
    assert!(inh.iter().any(|g| g == "public_network_disabled"));
    assert!(inh.iter().any(|g| g == "soft_delete_and_purge_guard"));
    assert!(inh.iter().any(|g| g == "azure_diagnostic_settings_and_telemetry_watchdog"));
}

#[test]
fn parse_saved_azure_scope_extracts_all_unique_subscriptions_and_honors_disconnect() {
    let payload = r#"{
        "version": 1,
        "scopes": [
            {"subscriptionId": "635f8861-9d50-4b05-b1f9-1ae35cf98389", "mode": "all"},
            {"subscriptionId": "DA48D69B-FE60-44B7-8B9C-19FFD5C6CC36", "mode": "all"},
            {"subscriptionId": "da48d69b-fe60-44b7-8b9c-19ffd5c6cc36", "mode": "all"},
            {"subscriptionId": "bad;injection", "mode": "all"}
        ]
    }"#;
    let subs = parse_saved_azure_scope_subscription_ids(payload);
    assert_eq!(subs.len(), 2);
    assert_eq!(subs[0], "635f8861-9d50-4b05-b1f9-1ae35cf98389");
    assert_eq!(subs[1], "DA48D69B-FE60-44B7-8B9C-19FFD5C6CC36");

    let disconnected = r#"{"version": 1, "disconnected": true, "scopes": [{"subscriptionId": "635f8861-9d50-4b05-b1f9-1ae35cf98389"}]}"#;
    assert!(parse_saved_azure_scope_subscription_ids(disconnected).is_empty());
}
