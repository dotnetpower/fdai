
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
}
