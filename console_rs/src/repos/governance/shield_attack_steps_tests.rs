// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::super::document_causal_distiller::map_ontology_resource_to_security_node;
use super::*;
use fdai_contracts::subscription_security::{AttackPathSeverity, SecurityEdge, SubscriptionSecuritySnapshot};
use fdai_domain_core::subscription_security_shield::evaluate_subscription_defense;
use serde_json::json;

const RG: &str = "scope-1/resource-group/rg";
const READER: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";

fn full(id: &str) -> String {
    if id == "sub" { String::from("scope-1") } else if id == "rg" { RG.into() } else { format!("{RG}/{id}") }
}

fn short(id: &str) -> String {
    id.strip_prefix(&format!("{RG}/")).unwrap_or(id).to_string()
}

/// `(name, type, ARM properties)` resources and `from link to` links.
fn steps_of(resources: &[(&str, &str, Value)], links: &[&str]) -> (AttackSteps, SubscriptionSecuritySnapshot) {
    let mut facts = AttackFacts::default();
    let mut snapshot = SubscriptionSecuritySnapshot::new("scope-1", 1);
    for (id, kind, arm) in resources {
        let provider = match *kind {
            "postgresql-server" => "Microsoft.DBforPostgreSQL/flexibleServers",
            "llm-endpoint" => "Microsoft.CognitiveServices/accounts",
            _ => "",
        };
        let props = json!({ "properties": {
            "providerType": provider, "properties": arm, "sku": arm["sku"], "identity_principal_id": arm["own"],
        } });
        let mut node = map_ontology_resource_to_security_node(&full(id), id, kind, "rg", &props);
        facts.observe(&mut node, &props);
        snapshot.nodes.push(node);
    }
    let links: Vec<CrossSubEdge> = links
        .iter()
        .map(|link| {
            let [from, link_type, to] = link.split(' ').collect::<Vec<_>>()[..] else {
                panic!("three words expected: {link}");
            };
            CrossSubEdge { from_id: full(from), to_id: full(to), link_type: link_type.to_string() }
        })
        .collect();
    let out = facts.steps(&links);
    for node in snapshot.nodes.iter_mut().filter(|n| out.hidden_apps.contains(&n.node_id)) {
        node.public_network_access_enabled = false;
    }
    for step in &out.steps {
        snapshot.edges.push(SecurityEdge {
            from: step.from.clone(),
            to: step.to.clone(),
            relation: step.relation,
            detail: step.detail.clone(),
            port: None,
            privilege_level: String::new(),
        });
    }
    (out, snapshot)
}

/// The paths between resources that the evaluation reports.
fn paths(resources: &[(&str, &str, Value)], links: &[&str]) -> Vec<String> {
    let mut found: Vec<String> = evaluate_subscription_defense(&steps_of(resources, links).1)
        .attack_paths
        .iter()
        .filter(|f| matches!(f.signature_id.as_str(), "AP-01" | "AP-03") && f.hop_node_ids.len() > 1)
        .map(|f| f.hop_node_ids.iter().map(|id| short(id)).collect::<Vec<_>>().join(" "))
        .collect();
    found.sort();
    found
}

fn role(definition: &str, scope: &str, settings: Value) -> Value {
    let scope = match scope {
        "sub" => String::from("/subscriptions/s"),
        "rg" => String::from("/subscriptions/s/resourceGroups/RG"),
        name => format!("/subscriptions/s/resourceGroups/RG/{name}"),
    };
    json!({
        "roleDefinitionId": format!("/subscriptions/s/providers/Microsoft.Authorization/roleDefinitions/{definition}"),
        "scope": scope,
        "fdaiObservedSettings": settings,
    })
}

fn blob_reader(scope: &str) -> Value {
    role("blob", scope, json!({
        "role_name": "Storage Blob Data Reader",
        "role_actions": ["Microsoft.Storage/storageAccounts/blobServices/containers/read"],
        "role_not_actions": [],
        "role_data_actions": ["Microsoft.Storage/storageAccounts/blobServices/containers/blobs/read"],
        "role_not_data_actions": [],
    }))
}

/// A VM with a public address whose identity holds `role`, next to a store and a vault.
fn exposed_vm(role: Value, nsg_rules: Value) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("ip", "network.public-ip", json!({ "ipAddress": "x" })),
        ("nic", "network.interface", json!({ "a": 1 })),
        ("subnet", "network.subnet", json!({ "a": 1 })),
        ("nsg", "network.nsg", json!({ "securityRules": nsg_rules })),
        ("vm", "compute.vm", json!({ "a": 1 })),
        ("id", "managed-identity", json!({ "a": 1 })),
        ("role", "authorization.role-assignment", role),
        ("rg", "resource-group", json!({ "a": 1 })),
        ("sub", "subscription", json!({ "a": 1 })),
        ("store", "object-storage", json!({ "a": 1 })),
        ("vault", "secret-store", json!({ "enableRbacAuthorization": true })),
    ]
}

const VM_LINKS: &[&str] = &[
    "nic attached_to ip",
    "nic attached_to subnet",
    "subnet attached_to nsg",
    "vm attached_to nic",
    "vm depends_on id",
    "role attached_to id",
    "role authorization_targets rg",
    "rg contains store",
    "rg contains vault",
];

fn nsg_rule(priority: i64, access: &str, source: &str) -> Value {
    json!({ "properties": {
        "priority": priority, "access": access, "direction": "Inbound", "protocol": "*",
        "sourceAddressPrefix": source, "destinationAddressPrefix": "*", "destinationPortRange": "*",
    } })
}

fn open_nsg() -> Value {
    json!([nsg_rule(100, "Allow", "Internet")])
}

#[test]
fn a_public_vm_reaches_what_its_identity_may_open() {
    let found = paths(&exposed_vm(blob_reader("rg"), open_nsg()), VM_LINKS);
    assert_eq!(found, ["ip nic vm id role store"]);
}

#[test]
fn an_identity_of_the_vm_itself_works_the_same_way() {
    let links: Vec<&str> = VM_LINKS
        .iter()
        .copied()
        .filter(|l| !l.contains(" id"))
        .chain(["role attached_to vm"])
        .collect();
    assert_eq!(paths(&exposed_vm(blob_reader("store"), open_nsg()), &links), ["ip nic vm role store"]);
}

#[test]
fn only_permissions_on_data_or_keys_open_a_resource() {
    let with = |role: Value| paths(&exposed_vm(role, open_nsg()), VM_LINKS);
    let settings = |actions: Value, not_actions: Value| {
        json!({ "role_name": "r", "role_actions": actions, "role_not_actions": not_actions, "role_data_actions": [] })
    };
    assert!(with(role(READER, "rg", settings(json!(["*/read"]), json!([])))).is_empty());
    assert!(with(blob_reader("vault")).is_empty());
    assert!(with(blob_reader("elsewhere")).is_empty());
    // One container of the store is enough.
    assert_eq!(with(blob_reader("store/blobServices/default/containers/c")).len(), 1);

    // The vault gives its secrets by role only, so changing its settings does not open it.
    assert_eq!(with(role(CONTRIBUTOR_ROLE_DEF_GUID, "sub", Value::Null)), ["ip nic vm id role store"]);
    let keys = json!(["Microsoft.Storage/storageAccounts/*"]);
    assert_eq!(with(role("x", "rg", settings(keys.clone(), json!([])))).len(), 1);
    let no_keys = json!(["Microsoft.Storage/storageAccounts/listKeys/action", "Microsoft.Storage/*/write"]);
    assert!(with(role("x", "rg", settings(keys, no_keys))).is_empty());
}

#[test]
fn the_right_to_assign_roles_is_reported_once_for_its_scope() {
    let owner = role(OWNER_ROLE_DEF_GUID, "rg", Value::Null);
    let rg = format!("ip nic vm id role {RG}");
    assert_eq!(paths(&exposed_vm(owner.clone(), open_nsg()), VM_LINKS), [rg]);

    // With a condition, only what the role opens directly is certain.
    let mut limited = owner;
    limited["condition"] = json!("@Resource[...]");
    assert_eq!(paths(&exposed_vm(limited, open_nsg()), VM_LINKS), ["ip nic vm id role store"]);
}

#[test]
fn a_role_that_was_not_read_is_counted_and_opens_nothing() {
    let (steps, _) = steps_of(&exposed_vm(role("new", "rg", Value::Null), open_nsg()), VM_LINKS);
    assert_eq!(steps.unread_roles, 1);
    assert!(steps.steps.iter().all(|s| short(&s.from) != "role"));

    // A custom role comes with its definition instead.
    let mut resources = exposed_vm(role("new", "rg", Value::Null), open_nsg());
    resources.push(("new", "authorization.role-definition", json!({ "permissions": [
        { "actions": ["*"], "notActions": ["Microsoft.Authorization/*"], "dataActions": [], "notDataActions": [] }
    ] })));
    assert_eq!(paths(&resources, VM_LINKS), ["ip nic vm id role store"]);
}

#[test]
fn a_build_task_is_not_reached_through_its_registry() {
    let resources = [("registry", "container-registry", Value::Null), ("task", "container-registry-task", Value::Null)];
    let (steps, _) = steps_of(&resources, &["registry contains task"]);
    assert!(steps.steps.is_empty());
}

#[test]
fn a_security_group_that_keeps_the_internet_out_ends_the_path() {
    let with = |rules: Value| paths(&exposed_vm(blob_reader("rg"), rules), VM_LINKS).len();
    assert_eq!(with(json!([])), 0);
    assert_eq!(with(json!([nsg_rule(100, "Allow", "10.0.0.0/8")])), 0);
    assert_eq!(with(json!([nsg_rule(200, "Allow", "*"), nsg_rule(100, "Deny", "Internet")])), 0);
    assert_eq!(with(json!([nsg_rule(100, "Allow", "*"), nsg_rule(200, "Deny", "Internet")])), 1);
    // Blocking one port leaves the others open.
    let mut one_port = nsg_rule(100, "Deny", "*");
    one_port["properties"]["destinationPortRange"] = json!("22");
    assert_eq!(with(json!([one_port.clone(), nsg_rule(200, "Allow", "*")])), 1);
    let mut same_port = nsg_rule(200, "Allow", "*");
    same_port["properties"]["destinationPortRange"] = json!("22");
    assert_eq!(with(json!([one_port.clone(), same_port])), 0, "the port that is blocked is the only one");
    // Keeping the cloud out leaves the rest of the internet.
    let cloud = nsg_rule(100, "Deny", "AzureCloud");
    assert_eq!(with(json!([cloud, nsg_rule(200, "Allow", "Internet")])), 1);
    assert_eq!(with(json!([nsg_rule(100, "Allow", "AzureCloud.example")])), 1);
    // Rules that were not collected prove nothing.
    assert_eq!(with(Value::Null), 1);
}

#[test]
fn a_public_load_balancer_leads_to_its_backend_and_a_private_one_is_no_entry() {
    let front = |address: &str| {
        json!({ "frontendIPConfigurations": [{ "properties": { (address): { "id": "x" } } }] })
    };
    let with = |address: &str| {
        let mut resources = exposed_vm(blob_reader("rg"), open_nsg());
        resources.push(("lb", "network.load-balancer", front(address)));
        let mut links: Vec<&str> = VM_LINKS.iter().copied().filter(|l| *l != "nic attached_to ip").collect();
        links.extend(["lb attached_to ip", "lb routes_to nic"]);
        paths(&resources, &links)
    };
    assert_eq!(with("publicIPAddress"), ["lb nic vm id role store"]);
    assert!(with("subnet").is_empty());
}

#[test]
fn shared_or_outbound_links_do_not_make_a_path() {
    let resources = [
        ("ip", "network.public-ip", json!({})),
        ("nat", "network.nat-gateway", json!({})),
        ("aks", "compute.container-app", json!({})),
        ("subnet", "network.subnet", json!({})),
        ("gw", "network.application-gateway", json!({})),
        ("id", "managed-identity", json!({})),
        ("role", "authorization.role-assignment", role(CONTRIBUTOR_ROLE_DEF_GUID, "rg", Value::Null)),
        ("store", "object-storage", json!({})),
        ("ci-runner-rg", "resource-group", json!({})),
        ("db", "postgresql-server", json!({})),
    ];
    let links = [
        "nat attached_to ip",
        "subnet attached_to nat",
        "aks depends_on subnet",
        "aks routes_to ip",
        "aks depends_on store",
        // A gateway uses its identity only to read its certificate.
        "gw attached_to id",
        "gw attached_to subnet",
        "role attached_to id",
        // The name of a group does not make it a build machine.
        "ci-runner-rg contains db",
    ];
    assert_eq!(paths(&resources, &links), [""; 0]);
}

#[test]
fn a_broad_role_names_a_few_resources_and_says_so() {
    let names: Vec<String> = (0..50).map(|i| format!("st{i:02}")).collect();
    let mut resources = exposed_vm(role(CONTRIBUTOR_ROLE_DEF_GUID, "sub", Value::Null), open_nsg());
    resources.extend(names.iter().map(|n| (n.as_str(), "object-storage", json!({}))));
    assert_eq!(paths(&resources, VM_LINKS).len(), MAX_OPENED_PER_ROLE);
    assert_eq!(steps_of(&resources, VM_LINKS).0.shortened_roles, 1);
}

#[test]
fn a_database_is_named_by_its_server() {
    let mut resources = exposed_vm(role(CONTRIBUTOR_ROLE_DEF_GUID, "rg", Value::Null), open_nsg());
    resources.retain(|(id, ..)| *id != "store");
    resources.push(("pg", "postgresql-server", json!({})));
    resources.push(("pg/databases/app", "sql-database", json!({})));
    assert_eq!(paths(&resources, VM_LINKS), ["ip nic vm id role pg"]);
}

#[test]
fn role_actions_match_with_wildcards() {
    for (action, operation, expected) in [
        ("*", "a/b", true),
        ("*/read", "a/b/read", true),
        ("*/read", "a/b/write", false),
        ("a/*/write", "a/b/c/write", true),
        ("a/*/write", "a/write", false),
        ("a/b", "a/b", true),
        ("a/b", "a/b/c", false),
    ] {
        assert_eq!(action_matches(action, operation), expected, "{action} {operation}");
    }
}

#[test]
fn a_standard_address_is_closed_without_a_security_group() {
    let with = |sku: &str, subnet: Value| {
        let mut resources = exposed_vm(blob_reader("rg"), open_nsg());
        resources[0].2 = json!({ "sku": { "name": sku } });
        resources[2].2 = subnet;
        paths(&resources, VM_LINKS).len()
    };
    let guarded = json!({ "networkSecurityGroup": { "id": "nsg" } });
    assert_eq!(with("Standard", json!({ "a": 1 })), 0);
    assert_eq!(with("Standard", guarded), 1);
    assert_eq!(with("Basic", json!({ "a": 1 })), 1);
    // The settings of the subnet were not stored.
    assert_eq!(with("Standard", Value::Null), 1);
}

#[test]
fn an_access_policy_opens_a_vault_that_does_not_use_roles() {
    let with = |principal: &str, secrets: &str| {
        let mut resources = exposed_vm(blob_reader("elsewhere"), open_nsg());
        resources[5].2 = json!({ "principalId": "P1" });
        resources[10].2 = json!({ "accessPolicies": [
            { "objectId": principal, "permissions": { "secrets": [secrets], "keys": [] } }
        ] });
        paths(&resources, VM_LINKS)
    };
    assert_eq!(with("p1", "Get"), ["ip nic vm id vault"]);
    assert!(with("p1", "List").is_empty());
    assert!(with("p2", "Get").is_empty());

    // A role on the data of such a vault gives nothing, and an identity of the VM itself counts.
    let mut role = role("x", "rg", json!({
        "role_name": "r", "role_actions": [],
        "role_data_actions": ["Microsoft.KeyVault/vaults/secrets/*"],
    }));
    role["principalId"] = json!("p9");
    let mut resources = exposed_vm(role, open_nsg());
    resources[10].2 = json!({ "enableRbacAuthorization": false });
    assert!(paths(&resources, VM_LINKS).is_empty());
    resources[10].2["accessPolicies"] = json!([{ "objectId": "p9", "permissions": { "secrets": ["all"] } }]);
    let mut links: Vec<&str> =
        VM_LINKS.iter().copied().filter(|l| !l.contains(" id")).chain(["role attached_to vm"]).collect();
    assert_eq!(paths(&resources, &links), ["ip nic vm vault"]);

    // It counts without any role, too.
    resources[4].2 = json!({ "own": "P9" });
    links.retain(|l| !l.contains("role"));
    assert_eq!(paths(&resources, &links), ["ip nic vm vault"]);
}

#[test]
fn an_assignment_above_the_subscription_covers_all_of_it() {
    for scope in ["/", "/providers/Microsoft.Management/managementGroups/corp"] {
        let mut reader = blob_reader("rg");
        reader["scope"] = json!(scope);
        assert_eq!(paths(&exposed_vm(reader, open_nsg()), VM_LINKS), ["ip nic vm id role store"], "{scope}");
    }
}

#[test]
fn a_public_app_is_an_entry_and_an_open_store_leads_nowhere() {
    let app = json!({ "configuration": { "ingress": { "external": true } } });
    let resources = |env: Value| {
        vec![
            ("app", "compute.container-app", app.clone()),
            ("env", "compute.container-app-environment", env),
            ("store", "object-storage", json!({ "publicNetworkAccess": "Enabled" })),
            ("vault", "secret-store", json!({ "publicNetworkAccess": "Disabled" })),
        ]
    };
    // The store reads its encryption key from the vault.
    let links = ["app depends_on env", "app depends_on store", "store depends_on vault"];
    assert_eq!(paths(&resources(json!({ "a": 1 })), &links), ["app store"]);
    let private = json!({ "vnetConfiguration": { "internal": true } });
    assert!(paths(&resources(private), &links).is_empty());

    let (_, snapshot) = steps_of(&resources(json!({ "a": 1 })), &links);
    let direct: Vec<_> = evaluate_subscription_defense(&snapshot)
        .attack_paths
        .into_iter()
        .filter(|f| f.signature_id == "AP-01" && f.hop_node_ids.len() == 1)
        .map(|f| (short(&f.hop_node_ids[0]), f.severity))
        .collect();
    // The network is open, but a sign-in still protects the store.
    assert_eq!(direct, [(String::from("store"), AttackPathSeverity::High)]);
}
