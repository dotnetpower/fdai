// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::*;

fn arm(provider: &str, name: &str) -> String {
    format!("/subscriptions/sub-test/resourceGroups/rg-test/providers/{provider}/{name}")
}

fn row(provider: &str, name: &str, properties: Value) -> Value {
    json!({ "id": arm(provider, name), "name": name, "type": provider.to_ascii_lowercase(), "properties": properties })
}

/// `source -link type-> target` by resource name, with the mapping behind it.
fn project(rows: &[Value]) -> BTreeMap<String, &'static str> {
    let derived: Vec<ProjectedLink> = rows.iter().flat_map(|r| project_arg_row(r).1).collect();
    let name = |id: &str| id.rsplit('/').next().unwrap_or(id).to_string();
    project_mapped_links(rows, derived.iter())
        .into_iter()
        .map(|((from, link_type, to), (_, mapping))| {
            (format!("{} -{link_type}-> {}", name(&from), name(&to)), mapping)
        })
        .collect()
}

fn keys(rows: &[Value]) -> Vec<String> {
    project(rows).into_keys().collect()
}

#[test]
fn every_reviewed_resource_graph_mapping_is_usable() {
    let parsed = parse_mappings(MAPPINGS_YAML).expect("mapping catalog");
    assert!(parsed.len() > 60, "only {} mappings", parsed.len());
    for mapping in parsed.iter().filter(|m| m.by_name) {
        assert!(
            mapping.target_types.iter().any(|t| {
                t == RESOURCE_GROUP_TYPE || ALIAS_PATHS.iter().any(|(known, _)| known == t)
            }),
            "{}: no target can be found by name",
            mapping.id
        );
    }
}

#[test]
fn an_unknown_link_type_or_format_is_rejected() {
    for (from, to) in [
        ("link_type: attached_to", "link_type: invented"),
        ("reference_format: resolved_name", "reference_format: guessed"),
        ("endpoint_orientation: owner_to_referenced", "endpoint_orientation: sideways"),
    ] {
        assert!(parse_mappings(&MAPPINGS_YAML.replacen(from, to, 1)).is_err(), "{to}");
    }
}

#[test]
fn an_identity_is_linked_to_its_role_assignment() {
    let rows = [
        row(
            "Microsoft.ManagedIdentity/userAssignedIdentities",
            "id1",
            json!({ "principalId": "11111111-AAAA", "clientId": "2222" }),
        ),
        row(
            "Microsoft.Authorization/roleAssignments",
            "ra1",
            json!({ "principalId": "11111111-aaaa", "scope": arm("Microsoft.KeyVault/vaults", "kv1") }),
        ),
        row(
            "Microsoft.Authorization/roleAssignments",
            "ra-user",
            json!({ "principalId": "a-person", "scope": arm("Microsoft.KeyVault/vaults", "kv1") }),
        ),
    ];
    // The scope already has an `authorization_targets` link, so no second one appears.
    assert_eq!(
        project(&rows),
        BTreeMap::from([(
            String::from("ra1 -attached_to-> id1"),
            "azure.role-assignment-attached-to-managed-identity"
        )])
    );
}

#[test]
fn a_role_on_the_resource_that_holds_it_keeps_both_links() {
    let mut vm = row("Microsoft.Compute/virtualMachines", "vm1", json!({}));
    vm["identity"] = json!({ "type": "SystemAssigned", "principalId": "3333" });
    let role = row(
        "Microsoft.Authorization/roleAssignments",
        "ra1",
        json!({ "principalId": "3333", "scope": arm("Microsoft.Compute/virtualMachines", "vm1") }),
    );
    assert_eq!(
        project(&[vm, role]),
        BTreeMap::from([(
            String::from("ra1 -attached_to-> vm1"),
            "azure.role-assignment-attached-to-resource-identity"
        )])
    );
}

#[test]
fn a_role_assignment_is_linked_to_the_resource_whose_own_identity_holds_it() {
    let mut vm = row("Microsoft.Compute/virtualMachines", "vm1", json!({}));
    vm["identity"] = json!({ "type": "SystemAssigned", "principalId": "3333" });
    let rows = [
        vm,
        row(
            "Microsoft.Authorization/roleAssignments",
            "ra1",
            json!({ "principalId": "3333", "scope": arm("Microsoft.KeyVault/vaults", "kv1") }),
        ),
    ];
    assert_eq!(
        project(&rows),
        BTreeMap::from([(
            String::from("ra1 -attached_to-> vm1"),
            "azure.role-assignment-attached-to-resource-identity"
        )])
    );
}

#[test]
fn a_load_balancer_is_linked_to_the_backends_it_sends_traffic_to() {
    let nic = |name: &str| {
        let id = arm("Microsoft.Network/networkInterfaces", name);
        json!({ "id": format!("{id}/ipConfigurations/ipconfig1") })
    };
    let instance = arm("Microsoft.Compute/virtualMachineScaleSets", "pool1")
        + "/virtualMachines/0/networkInterfaces/nic0/ipConfigurations/ip0";
    let pool = |rules: &str, configs: Value| {
        json!({ "properties": { (rules): [{ "id": "rule" }], "backendIPConfigurations": configs } })
    };
    let links = |provider: &str, pools: Value| -> Vec<String> {
        let properties = json!({
            "backendAddressPools": pools,
            "inboundNatRules": [{ "properties": { "backendIPConfiguration": nic("nat") } }],
        });
        let links = project_arg_row(&row(provider, "front", properties)).1;
        let targets = links.iter().filter(|l| l.link_type == "routes_to");
        targets.filter_map(|l| l.to_id.rsplit('/').next().map(String::from)).collect()
    };
    let pools = json!([
        pool("loadBalancingRules", json!([nic("web"), { "id": instance }])),
        pool("outboundRules", json!([nic("outbound-only")])),
    ]);
    assert_eq!(links("Microsoft.Network/loadBalancers", pools.clone()), ["pool1", "nat", "web"]);
    assert_eq!(
        links("Microsoft.Network/applicationGateways", pools),
        ["pool1", "nat", "outbound-only", "web"]
    );
}

fn container_app(env: &[&str]) -> Value {
    let env: Vec<Value> = env.iter().map(|v| json!({ "name": "X", "value": v })).collect();
    row(
        "Microsoft.App/containerApps",
        "app1",
        json!({
            "configuration": { "ingress": { "fqdn": "app1.example.io" } },
            "template": { "containers": [{ "env": env }] }
        }),
    )
}

#[test]
fn configured_endpoints_become_dependencies_only_on_an_exact_host() {
    let rows = [
        container_app(&[
            "https://KV1.vault.azure.net/secrets/x",
            "postgresql://user:pw@pg1.postgres.database.azure.com:5432/app?sslmode=require",
            &arm("Microsoft.Storage/storageAccounts", "st1"),
            "https://app1.example.io/self",
            "https://unknown.vault.azure.net",
            "kv1",
            "plain text, not a host",
        ]),
        row("Microsoft.KeyVault/vaults", "kv1", json!({ "vaultUri": "https://kv1.vault.azure.net/" })),
        row(
            "Microsoft.DBforPostgreSQL/flexibleServers",
            "pg1",
            json!({ "fullyQualifiedDomainName": "pg1.postgres.database.azure.com" }),
        ),
    ];
    assert_eq!(
        keys(&rows),
        ["app1 -depends_on-> kv1", "app1 -depends_on-> pg1", "app1 -depends_on-> st1"]
    );
}

fn app_in(environment: &str, name: &str, env: &[(&str, &str)]) -> Value {
    let env: Vec<Value> = env.iter().map(|(k, v)| json!({ "name": k, "value": v })).collect();
    row(
        "Microsoft.App/containerApps",
        name,
        json!({
            "managedEnvironmentId": arm("Microsoft.App/managedEnvironments", environment),
            "template": { "containers": [{ "env": env }] }
        }),
    )
}

#[test]
fn a_shutdown_schedule_is_attached_to_the_machine_it_stops() {
    let rows = [
        row("Microsoft.Compute/virtualMachines", "vm1", json!({})),
        row(
            "Microsoft.DevTestLab/schedules",
            "shutdown-computevm-vm1",
            json!({ "targetResourceId": arm("Microsoft.Compute/virtualMachines", "VM1") }),
        ),
    ];
    assert_eq!(keys(&rows), ["shutdown-computevm-vm1 -attached_to-> vm1"]);
}

#[test]
fn an_app_name_is_an_address_only_inside_its_environment() {
    let linked = |environment: &str, key: &str, value: &str| {
        let rows = [app_in("env1", "web", &[("MODE", "x"), (key, value)]), app_in(environment, "ca-pg", &[])];
        project(&rows).contains_key("web -depends_on-> ca-pg")
    };
    for (key, value) in [
        ("DATABASE_HOST", "ca-pg"),
        ("PGHOST", "CA-PG"),
        ("X", "ca-pg:5432"),
        ("X", "http://ca-pg/health"),
        ("X", "tcp://ca-pg:5432"),
    ] {
        assert!(linked("env1", key, value), "{key}={value}");
        assert!(!linked("env2", key, value), "{key}={value} in another environment");
    }
    for (key, value) in [("ROLE_NAME", "ca-pg"), ("GHOST_MODE", "ca-pg"), ("DATABASE_HOST", "ca-pg2"), ("X", "ca-pg:latest")] {
        assert!(!linked("env1", key, value), "{key}={value}");
    }
    // A variable that only points to a secret has no value to compare.
    let mut app = app_in("env1", "web", &[]);
    app["properties"]["template"]["containers"][0]["env"] = json!([{ "name": "DATABASE_HOST", "secretRef": "ca-pg" }]);
    assert!(!project(&[app, app_in("env1", "ca-pg", &[])]).contains_key("web -depends_on-> ca-pg"));
}

#[test]
fn a_link_is_found_although_the_stored_value_is_hidden() {
    let rows = [app_in("env1", "web", &[("DATABASE_HOST", "ca-pg"), ("DB_PASSWORD", "hunter2")]), app_in("env1", "ca-pg", &[])];
    assert!(project(&rows).contains_key("web -depends_on-> ca-pg"));
    let stored = &project_arg_row(&rows[0]).0[0].envelope_json;
    let text = stored.to_string();
    assert!(!text.contains("hunter2") && !text.contains("\"ca-pg\"") && text.contains("DB_PASSWORD"), "{text}");

    // A record from before values were hidden differs, so the next complete cycle replaces it.
    let mut before = stored.clone();
    before["properties"]["properties"] = rows[0]["properties"].clone();
    let raw = serde_json::to_vec(&rows[0]["properties"]).expect("settings");
    before["properties"]["_raw_props_sha256"] = json!(sha256_hex(&raw));
    assert_ne!(existing_row_fingerprint(&before), existing_row_fingerprint(stored));
}

#[test]
fn a_job_reaches_an_app_of_its_environment_by_name() {
    let mut job = row(
        "Microsoft.App/jobs",
        "migrate",
        json!({ "environmentId": arm("Microsoft.App/managedEnvironments", "ENV1") }),
    );
    job["properties"]["template"] = json!({ "containers": [{ "env": [{ "name": "PGHOST", "value": "ca-pg" }] }] });
    assert!(project(&[job, app_in("env1", "ca-pg", &[])]).contains_key("migrate -depends_on-> ca-pg"));
}

#[test]
fn front_door_is_linked_to_the_origins_it_sends_traffic_to() {
    let mut door = row("Microsoft.Cdn/profiles", "afd1", json!({}));
    door["properties"][super::super::setting_reads::OBSERVED_SETTINGS_KEY] =
        json!({ "origin_hosts": ["app1.example.io", "elsewhere.example.com"] });
    assert_eq!(
        project(&[door, container_app(&[])]),
        BTreeMap::from([(
            String::from("afd1 -routes_to-> app1"),
            "azure.front-door-routes-to-configured-origin"
        )])
    );
}

#[test]
fn a_name_that_two_resources_carry_links_neither() {
    let registry = |name: &str| {
        row("Microsoft.ContainerRegistry/registries", name, json!({ "loginServer": "shared.azurecr.io" }))
    };
    let mut app = container_app(&[]);
    app["properties"]["configuration"]["registries"] = json!([{ "server": "shared.azurecr.io" }]);
    assert_eq!(keys(&[app.clone(), registry("one")]), ["app1 -depends_on-> one"]);
    assert_eq!(keys(&[app, registry("one"), registry("two")]), [""; 0]);
}

#[test]
fn a_target_of_an_undeclared_type_is_ignored() {
    let rule = |scope: &str| {
        row("Microsoft.Insights/scheduledQueryRules", "rule1", json!({ "scopes": [scope] }))
    };
    let workspace = arm("Microsoft.OperationalInsights/workspaces", "law1");
    assert_eq!(keys(&[rule(&workspace)]), ["rule1 -depends_on-> law1"]);
    assert_eq!(keys(&[rule(&arm("Microsoft.Compute/virtualMachines", "vm1"))]), [""; 0]);
    assert_eq!(keys(&[rule("not an id")]), [""; 0]);
}

#[test]
fn a_node_resource_group_is_found_in_the_subscription_of_its_cluster() {
    let cluster = row(
        "Microsoft.ContainerService/managedClusters",
        "aks1",
        json!({ "nodeResourceGroup": "MC_nodes" }),
    );
    let links = project_mapped_links(&[cluster], std::iter::empty());
    let key = links.keys().next().expect("one link");
    assert_eq!(key.2, to_neutral_id("/subscriptions/sub-test/resourceGroups/mc_nodes"));
}

#[test]
fn a_pair_that_the_extractor_links_gets_no_second_link() {
    let vm = row(
        "Microsoft.Compute/virtualMachines",
        "vm1",
        json!({ "networkProfile": { "networkInterfaces": [{ "id": arm("Microsoft.Network/networkInterfaces", "nic1") }] } }),
    );
    // The mapping stores nic -> vm, the extractor vm -> nic.
    assert_eq!(keys(std::slice::from_ref(&vm)), [""; 0]);
    let alone = project_mapped_links(&[vm], std::iter::empty());
    assert_eq!(alone.len(), 1);

    // Rule AP-05 counts the `depends_on` link of a workload to its identity.
    let identity = arm("Microsoft.ManagedIdentity/userAssignedIdentities", "id1");
    let mut app = container_app(&[]);
    app["identity"] = json!({ "userAssignedIdentities": { (identity.as_str()): {} } });
    assert_eq!(keys(std::slice::from_ref(&app)), [""; 0]);
    assert_eq!(project_mapped_links(&[app], std::iter::empty()).len(), 1);
}

#[test]
fn a_predicate_is_checked_on_the_same_array_element() {
    let peering = |name: &str, state: &str| {
        json!({ "properties": {
            "peeringState": state,
            "remoteVirtualNetwork": { "id": arm("Microsoft.Network/virtualNetworks", name) }
        } })
    };
    let vnet = row(
        "Microsoft.Network/virtualNetworks",
        "hub",
        json!({ "virtualNetworkPeerings": [peering("off", "Disconnected"), peering("on", "Connected")] }),
    );
    let links = project_mapped_links(&[vnet], std::iter::empty());
    let targets: Vec<&str> = links.keys().filter_map(|k| k.2.rsplit('/').next()).collect();
    assert_eq!(targets, ["on"]);
}

#[test]
fn arm_types_come_from_the_last_provider_segment() {
    for (id, expected) in [
        ("/subscriptions/s", Some("microsoft.resources/subscriptions")),
        ("/subscriptions/s/resourceGroups/g", Some("microsoft.resources/resourcegroups")),
        (&arm("Microsoft.Network/virtualNetworks", "v/subnets/a"), Some("microsoft.network/virtualnetworks/subnets")),
        (&arm("Microsoft.Network/virtualNetworks", "v/subnets"), None),
        ("/providers/Microsoft.Management/managementGroups/m", None),
        ("https://example.com", None),
    ] {
        assert_eq!(arm_type_of(id).as_deref(), expected, "{id}");
    }
}

#[test]
fn a_row_keeps_the_principal_of_its_own_identity() {
    let row = |principal: Option<&str>| {
        json!({
            "id": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm",
            "name": "vm", "type": "microsoft.compute/virtualmachines", "subscriptionId": "s", "resourceGroup": "rg",
            "properties": { "vmId": "x" }, "identity": { "type": "SystemAssigned", "principalId": principal },
        })
    };
    let (known, _) = project_arg_row(&row(Some("p1")));
    let (before, _) = project_arg_row(&row(None));
    assert_eq!(known[0].envelope_json["properties"]["identity_principal_id"], "p1");
    assert_eq!(known[0].envelope_json["properties"]["identity_type"], "SystemAssigned");
    // A row stored without it is written again.
    assert_ne!(known[0].compare_fingerprint, before[0].compare_fingerprint);
    assert_eq!(known[0].compare_fingerprint, existing_row_fingerprint(&known[0].envelope_json));
}
