// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Proves that every catalog rule backed by a Rego policy can fail, pass, and abstain when it is
//! fed a collected inventory record, not a hand-written policy input.

use super::*;
use crate::azure_inventory_observer::setting_reads::OBSERVED_SETTINGS_KEY;

/// How a rule proves itself.
enum Proof {
    /// Collected records the policy must deny and must accept.
    Records {
        resource_type: &'static str,
        violating: Vec<Value>,
        compliant: Vec<Value>,
    },
    /// Sets of collected role assignments the policy must deny and must accept.
    Roles {
        resource_type: &'static str,
        violating: Vec<Vec<Value>>,
        compliant: Vec<Vec<Value>>,
    },
    /// The inventory holds no evidence for the rule, so it must abstain on every record.
    NotCollected { resource_type: &'static str },
}

/// The collected record around a set of ARM properties.
fn arm(properties: Value) -> Value {
    json!({ "tags": {}, "properties": properties })
}

fn records(resource_type: &'static str, violating: Vec<Value>, compliant: Vec<Value>) -> Proof {
    Proof::Records {
        resource_type,
        violating,
        compliant,
    }
}

/// An NSG holding the given rules. Each entry overrides fields of an open inbound allow rule.
fn nsg(rules: &[Value]) -> Value {
    let rules: Vec<Value> = rules
        .iter()
        .enumerate()
        .map(|(i, overrides)| {
            let mut rule = json!({
                "priority": 100 + i,
                "direction": "Inbound",
                "access": "Allow",
                "protocol": "Tcp",
                "sourceAddressPrefix": "*",
                "sourceAddressPrefixes": [],
                "sourcePortRange": "*",
                "sourcePortRanges": [],
                "destinationAddressPrefix": "*",
                "destinationAddressPrefixes": [],
                "destinationPortRanges": []
            });
            for (key, value) in overrides.as_object().expect("rule overrides") {
                rule[key] = value.clone();
            }
            json!({ "name": format!("rule-{i}"), "properties": rule })
        })
        .collect();
    arm(json!({ "securityRules": rules }))
}

fn any_source_port(port: &str) -> Proof {
    records(
        "network.nsg",
        vec![
            nsg(&[json!({ "destinationPortRange": port })]),
            // The deny rule comes later, or is for something else.
            nsg(&[
                json!({ "destinationPortRange": port }),
                json!({ "destinationPortRange": "*", "protocol": "*", "access": "Deny" }),
            ]),
            nsg(&[
                json!({ "destinationPortRange": "443", "access": "Deny" }),
                json!({ "destinationPortRange": port }),
            ]),
        ],
        vec![
            nsg(&[]),
            nsg(&[json!({ "destinationPortRange": "443" })]),
            nsg(&[json!({ "destinationPortRange": port, "sourceAddressPrefix": "10.0.0.0/8" })]),
            // An earlier rule keeps everybody out, so nothing is open and nobody is asked.
            nsg(&[
                json!({ "destinationPortRange": "*", "protocol": "*", "access": "Deny" }),
                json!({ "destinationPortRange": port }),
            ]),
        ],
    )
}

fn internet_port(port: &str, range: &str) -> Proof {
    records(
        "network.nsg",
        vec![
            nsg(&[json!({ "destinationPortRange": port })]),
            nsg(&[
                json!({ "destinationPortRange": "*", "protocol": "*", "sourceAddressPrefix": "Internet" }),
            ]),
            nsg(&[json!({ "destinationPortRange": range, "sourceAddressPrefix": "0.0.0.0/0" })]),
            nsg(&[json!({ "destinationPortRanges": ["443", port],
                "sourceAddressPrefix": null, "sourceAddressPrefixes": ["10.0.0.0/8", "Internet"] })]),
            // A deny rule behind the allow rule blocks nothing.
            nsg(&[
                json!({ "destinationPortRange": port }),
                json!({ "destinationPortRange": "*", "protocol": "*", "access": "Deny" }),
            ]),
            // A deny rule for one application group leaves the others open.
            nsg(&[
                json!({ "destinationPortRange": port, "access": "Deny",
                    "destinationApplicationSecurityGroups": [{ "id": "asg-1" }] }),
                json!({ "destinationPortRange": port }),
            ]),
        ],
        vec![
            nsg(&[]),
            nsg(&[json!({ "destinationPortRange": port, "sourceAddressPrefix": "10.0.0.0/8" })]),
            nsg(&[json!({ "destinationPortRange": port, "protocol": "Udp" })]),
            nsg(&[json!({ "destinationPortRange": port, "direction": "Outbound" })]),
            nsg(&[
                json!({ "destinationPortRange": port, "access": "Deny" }),
                json!({ "destinationPortRange": port }),
            ]),
        ],
    )
}

fn required_tag(resource_type: &'static str, tag: &str) -> Proof {
    records(
        resource_type,
        vec![
            arm(json!({ "a": 1 })),
            json!({ "tags": { "other": "x" }, "properties": {} }),
        ],
        vec![
            json!({ "tags": { tag: "value" }, "properties": {} }),
            json!({ "tags": { tag.to_ascii_uppercase(): "value" }, "properties": {} }),
        ],
    )
}

/// A record with settings the inventory read apart from the resource.
fn settings(settings: Value) -> Value {
    arm(json!({ OBSERVED_SETTINGS_KEY: settings }))
}

fn setting(resource_type: &'static str, key: &str) -> Proof {
    records(
        resource_type,
        vec![settings(json!({ key: false }))],
        vec![settings(json!({ key: true }))],
    )
}

fn diagnostic_settings(resource_type: &'static str) -> Proof {
    let with = |value: Value| settings(json!({ "diagnostic_settings": value }));
    records(
        resource_type,
        vec![with(json!([]))],
        vec![with(json!([{ "name": "to-law" }]))],
    )
}

/// `(role, holder, standing)` of each role held on the subscription.
fn grants(grants: &[(&str, &str, bool)]) -> Value {
    let grants: Vec<Value> = grants
        .iter()
        .map(|(role, holder, standing)| {
            json!({ "role_name": role, "principal_type": holder, "standing": standing })
        })
        .collect();
    settings(json!({ "role_assignments": grants }))
}

#[test]
fn guest_rule_abstains_when_a_privileged_holder_may_hide_a_guest() {
    for holder in ["Group", "UnknownUser"] {
        let input = project("subscription", &grants(&[("Owner", holder, true)]));
        assert!(input.observed_props.contains("role_assignments"));
        assert!(!input.observed_props.contains("guest_role_assignments"), "{holder}");
    }
}

const SUB: &str = "/subscriptions/Sub-1";
const RG: &str = "/subscriptions/sub-1/resourceGroups/Rg-1";
const OWNER: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
const CONTRIBUTOR: &str = "b24988ac-6180-42a0-ab88-20f7382dd24c";
const RBAC_ADMIN: &str = "f58310d9-a9f6-439a-9e8d-f62e7b41a168";
const READER: &str = "reader-id";

fn role(principal: &str, definition: &str, scope: &str) -> Value {
    json!({
        "principalId": principal,
        "roleDefinitionId": format!("/providers/Microsoft.Authorization/roleDefinitions/{definition}"),
        "scope": scope,
    })
}

/// The policy input of an identity or a group after its roles were joined.
fn with_roles(resource_type: &str, assignments: &[Value]) -> ProjectedRegoInput {
    let envelope = json!({ "name": "r", "type": resource_type, "properties": {
        "subscriptionId": "sub-1", "resourceGroup": "rg-1", "properties": { "principalId": "p-1" } } });
    let definitions = [(
        format!("/providers/Microsoft.Authorization/roleDefinitions/{READER}"),
        json!({ "roleName": "Reader", "permissions": [{ "actions": ["*/read"] }] }),
    )];
    let mut input = project_resource_for_rego("scope/r", &envelope).expect("projection");
    let subject = RoleSubject::from_envelope(&envelope).expect("role subject");
    RoleAssignmentEvidence::from_arm(assignments, &definitions).apply(&subject, &mut input);
    input
}

#[test]
fn role_rules_abstain_until_the_roles_are_known() {
    let observer = role("observer", READER, SUB);
    let observed = |assignments: &[Value], prop: &str| {
        with_roles("managed-identity", assignments)
            .observed_props
            .contains(prop)
    };
    // Nothing collected at the subscription itself: the scan may not have seen its assignments.
    assert!(!observed(&[], "role_assignments"));
    assert!(!observed(&[role("p-1", OWNER, RG)], "role_assignments"));
    assert!(observed(&[observer.clone()], "role_assignments"));
    // A role whose definition was not collected may hold a wildcard.
    let unknown = [observer, role("p-1", "unknown", RG)];
    assert!(observed(&unknown, "role_assignments"));
    assert!(!observed(&unknown, "role_assignment_actions"));
    // The inventory reads the definition of a built-in role apart and keeps it on the assignment.
    let mut built_in = role("p-1", "unknown", RG);
    built_in[OBSERVED_SETTINGS_KEY] =
        json!({ "role_name": "AcrPull", "role_actions": ["pull/read"], "role_data_actions": [] });
    let input = with_roles("managed-identity", &[unknown[0].clone(), built_in]);
    assert!(input.observed_props.contains("role_assignment_actions"));
    assert!(input.rego_input.to_string().contains("AcrPull"));
}

/// The proof for one catalog rule. A rule missing here fails the test below, so a new policy
/// cannot ship without one.
fn proof_for(rule_id: &str) -> Option<Proof> {
    let not_collected = |resource_type| Proof::NotCollected { resource_type };
    let flag = |resource_type, key: &str, bad: Value, good: Value| {
        records(
            resource_type,
            vec![arm(json!({ key: bad }))],
            vec![arm(json!({ key: good }))],
        )
    };
    Some(match rule_id {
        "cache.zone-redundant" | "compute.vm-scale-set.zone-redundancy" => {
            let zoned =
                |zones: Value| json!({ "tags": {}, "zones": zones, "properties": { "a": 1 } });
            records(
                if rule_id.starts_with("cache") {
                    "cache"
                } else {
                    "compute.vm-scale-set"
                },
                vec![zoned(json!([])), zoned(json!(["1"]))],
                vec![zoned(json!(["1", "2", "3"]))],
            )
        }
        "compute.vm.environment-tag.required" => required_tag("compute.vm", "environment"),
        "compute.vm.managed-identity.assigned" => records(
            "compute.vm",
            vec![arm(json!({ "a": 1 }))],
            vec![json!({ "tags": {}, "identity_type": "SystemAssigned", "properties": {} })],
        ),
        "kubernetes-cluster.diagnostic-settings-required" => {
            diagnostic_settings("kubernetes-cluster")
        }
        "kubernetes-cluster.network-policy" => records(
            "kubernetes-cluster",
            vec![
                arm(json!({ "networkProfile": { "networkPlugin": "azure" } })),
                arm(json!({ "networkProfile": { "networkPolicy": "None" } })),
            ],
            vec![arm(
                json!({ "networkProfile": { "networkPolicy": "cilium" } }),
            )],
        ),
        "kubernetes-cluster.private-cluster" => records(
            "kubernetes-cluster",
            vec![arm(json!({ "fqdn": "x" }))],
            vec![arm(
                json!({ "apiServerAccessProfile": { "enablePrivateCluster": true } }),
            )],
        ),
        "kubernetes-cluster.rbac-enabled" => records(
            "kubernetes-cluster",
            vec![
                // The RBAC of Kubernetes alone is not Azure RBAC.
                arm(json!({ "enableRBAC": true })),
                arm(json!({ "enableRBAC": true, "aadProfile": { "enableAzureRBAC": false } })),
            ],
            vec![arm(json!({ "aadProfile": { "enableAzureRBAC": true } }))],
        ),
        "kubernetes-node-pool.multi-zone" => records(
            "kubernetes-node-pool",
            vec![
                arm(json!({ "count": 3 })),
                arm(json!({ "availabilityZones": ["1"] })),
            ],
            vec![arm(json!({ "availabilityZones": ["1", "2"] }))],
        ),
        "network.nsg.no-inbound-any-rdp" => any_source_port("3389"),
        "network.nsg.no-inbound-any-ssh" => any_source_port("22"),
        "network.nsg.no-internet-inbound-rdp" => internet_port("3389", "3000-4000"),
        "network.nsg.no-internet-inbound-ssh" => internet_port("22", "20-30"),
        "network.vnet.ddos-plan.required" => records(
            "network.vnet",
            vec![arm(json!({ "enableDdosProtection": false }))],
            vec![arm(json!({ "ddosProtectionPlan": { "id": "/plans/p" } }))],
        ),
        "object-storage.cost-center-tag.required" => required_tag("object-storage", "cost_center"),
        "object-storage.owner-tag.required" => required_tag("object-storage", "owner"),
        "object-storage.diagnostic-settings-required" => diagnostic_settings("object-storage"),
        "object-storage.encryption-at-rest.required" => records(
            "object-storage",
            vec![arm(
                json!({ "encryption": { "keySource": "Microsoft.Storage" } }),
            )],
            vec![arm(
                json!({ "encryption": { "requireInfrastructureEncryption": true } }),
            )],
        ),
        "object-storage.https-only.required" => flag(
            "object-storage",
            "supportsHttpsTrafficOnly",
            json!(false),
            json!(true),
        ),
        "object-storage.min-tls-version" => flag(
            "object-storage",
            "minimumTlsVersion",
            json!("TLS1_0"),
            json!("TLS1_2"),
        ),
        "object-storage.private-endpoint.required" => records(
            "object-storage",
            vec![
                arm(json!({ "publicNetworkAccess": "Enabled" })),
                arm(json!({ "publicNetworkAccess": "Disabled", "privateEndpointConnections": [] })),
            ],
            vec![arm(json!({ "publicNetworkAccess": "Disabled",
                "privateEndpointConnections": [{ "id": "pe-1" }] }))],
        ),
        "object-storage.public-access.deny" => flag(
            "object-storage",
            "allowBlobPublicAccess",
            json!(true),
            json!(false),
        ),
        "object-storage.shared-key-access.disabled" => records(
            "object-storage",
            vec![
                arm(json!({ "allowSharedKeyAccess": true })),
                arm(json!({ "accessTier": "Hot" })),
            ],
            vec![arm(json!({ "allowSharedKeyAccess": false }))],
        ),
        "postgresql-server.diagnostic-settings-required" => {
            diagnostic_settings("postgresql-server")
        }
        "postgresql-server.high-availability" => records(
            "postgresql-server",
            vec![arm(json!({ "highAvailability": { "mode": "Disabled" } }))],
            vec![arm(
                json!({ "highAvailability": { "mode": "ZoneRedundant" } }),
            )],
        ),
        "postgresql-server.point-in-time-restore" => records(
            "postgresql-server",
            vec![arm(json!({ "backup": { "backupRetentionDays": 3 } }))],
            vec![arm(json!({ "backup": { "backupRetentionDays": 7 } }))],
        ),
        "postgresql-server.encryption-at-rest" => records(
            "postgresql-server",
            // Azure offers no server without encryption at rest, so no record can break this rule.
            vec![],
            vec![arm(
                json!({ "dataEncryption": { "type": "SystemManaged" } }),
            )],
        ),
        "postgresql-server.ssl-enforcement" => records(
            "postgresql-server",
            vec![settings(json!({ "ssl_enforcement": "disabled" }))],
            vec![settings(json!({ "ssl_enforcement": "enabled" }))],
        ),
        "resource-group.cost-center-tag.required" => required_tag("resource-group", "cost_center"),
        "resource-group.environment-tag.required" => required_tag("resource-group", "environment"),
        "resource-group.owner-tag.required" => required_tag("resource-group", "owner"),
        "secret-store.diagnostic-settings-required" => diagnostic_settings("secret-store"),
        "secret-store.public-network-access.disabled" => flag(
            "secret-store",
            "publicNetworkAccess",
            json!("Enabled"),
            json!("Disabled"),
        ),
        "secret-store.purge-protection.enabled" => records(
            "secret-store",
            vec![arm(json!({ "vaultUri": "https://x" }))],
            vec![arm(json!({ "enablePurgeProtection": true }))],
        ),
        "secret-store.rbac-authorization.enabled" => flag(
            "secret-store",
            "enableRbacAuthorization",
            json!(false),
            json!(true),
        ),
        "secret-store.soft-delete.enabled" => flag(
            "secret-store",
            "enableSoftDelete",
            json!(false),
            json!(true),
        ),
        "sql-database.geo-redundant-backup" => records(
            "sql-database",
            vec![arm(json!({ "currentBackupStorageRedundancy": "Local" }))],
            vec![
                arm(json!({ "currentBackupStorageRedundancy": "GeoZone" })),
                // Azure moves the backups within 48 hours after the change.
                arm(json!({ "currentBackupStorageRedundancy": "Local", "requestedBackupStorageRedundancy": "Geo" })),
            ],
        ),
        "sql-database.zone-redundant" => {
            flag("sql-database", "zoneRedundant", json!(false), json!(true))
        }
        "disk.snapshot-policy.required" => setting("disk", "snapshot_policy_present"),
        "object-storage.soft-delete-blob" => setting("object-storage", "blob_soft_delete_enabled"),
        "object-storage.versioning-enabled" => setting("object-storage", "blob_versioning_enabled"),
        "secret-store.rotation-overdue" => records(
            "secret-store",
            vec![settings(json!({ "age_days": 91 }))],
            vec![settings(json!({ "age_days": 90 })), settings(json!({ "age_days": 0 }))],
        ),
        "sql-database.audit-enabled" => setting("sql-database", "audit_enabled"),
        "sql-database.tde-required" => setting("sql-database", "tde_enabled"),
        "sql-database.diagnostic-settings-required" => diagnostic_settings("sql-database"),
        "managed-identity.role-assignment.no-privileged-subscription-scope" => Proof::Roles {
            resource_type: "managed-identity",
            violating: vec![
                vec![role("p-1", OWNER, SUB)],
                vec![role(
                    "P-1",
                    RBAC_ADMIN,
                    "/providers/Microsoft.Management/managementGroups/m",
                )],
            ],
            compliant: vec![
                vec![],
                vec![role("p-1", READER, SUB)],
                vec![role("p-1", OWNER, RG)],
                vec![role("p-2", OWNER, SUB)],
            ],
        },
        "managed-identity.role-assignment.no-wildcard-action" => Proof::Roles {
            resource_type: "managed-identity",
            violating: vec![
                vec![role("p-1", OWNER, RG)],
                // The wildcard decides even when another role is unknown.
                vec![role("p-1", "unknown", SUB), role("p-1", CONTRIBUTOR, RG)],
            ],
            compliant: vec![vec![], vec![role("p-1", READER, SUB)]],
        },
        "resource-group.role-assignment.owner-count-within-limit" => Proof::Roles {
            resource_type: "resource-group",
            violating: vec![["a", "b", "c", "d"].map(|p| role(p, OWNER, RG)).to_vec()],
            compliant: vec![
                ["a", "b", "c"].map(|p| role(p, OWNER, RG)).to_vec(),
                ["a", "b", "c", "d"].map(|p| role(p, READER, RG)).to_vec(),
            ],
        },
        "ops.change-summary" => not_collected("resource-group"),
        "subscription.role-assignment.no-guest-privileged" => records(
            "subscription",
            vec![
                grants(&[("Owner", "Guest", false)]),
                // One known guest decides even when a group hides its members.
                grants(&[("Owner", "Group", true), ("Contributor", "Guest", true)]),
            ],
            vec![
                grants(&[]),
                grants(&[("Owner", "User", true)]),
                grants(&[("Reader", "Guest", true), ("Reader", "Group", true)]),
            ],
        ),
        "subscription.role-assignment.no-standing-privileged-access" => records(
            "subscription",
            vec![
                grants(&[("Owner", "User", true)]),
                grants(&[("Contributor", "Group", true)]),
            ],
            vec![
                grants(&[]),
                grants(&[("Owner", "User", false), ("Reader", "User", true)]),
            ],
        ),
        "llm-endpoint.t2-proposer-unavailable" => not_collected("llm-endpoint"),
        "postgresql-server.direct-query-tool-access" => not_collected("postgresql-server"),
        _ => return None,
    })
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("repository root")
        .to_path_buf()
}

/// `(rule id, policy path)` of every catalog rule that names a Rego policy.
fn catalog_policy_rules() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> =
        std::fs::read_dir(repository_root().join("rule-catalog/catalog"))
            .expect("rule catalog")
            .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
            .filter_map(|text| {
                let field = |prefix: &str| {
                    text.lines()
                        .find_map(|l| l.trim_start().strip_prefix(prefix))
                        .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
                };
                let policy = field("reference: ").filter(|r| r.starts_with("policies/"))?;
                Some((field("id: ")?, policy))
            })
            .collect();
    out.sort();
    out
}

fn project(resource_type: &str, record: &Value) -> ProjectedRegoInput {
    let envelope = json!({ "name": "r", "type": resource_type, "properties": record });
    project_resource_for_rego("scope/r", &envelope).expect("projection")
}

#[tokio::test]
async fn every_policy_rule_denies_accepts_and_abstains_on_collected_records() {
    let rules = catalog_policy_rules();
    assert!(
        rules.len() >= 50,
        "catalog has {} policy rules",
        rules.len()
    );

    let mut cases: Vec<(String, (String, String), bool, ProjectedRegoInput)> = Vec::new();
    for (rule_id, policy) in &rules {
        let proof = proof_for(rule_id).unwrap_or_else(|| panic!("{rule_id} has no proof"));
        let required = required_observed_prop_for_rule(rule_id)
            .unwrap_or_else(|| panic!("{rule_id} would pass without evidence"));
        // The Console shows this list, so a rule leaves it as soon as its input is collected.
        assert_eq!(
            matches!(proof, Proof::NotCollected { .. }),
            fdai_agents::rule::uncollected_input(rule_id).is_some(),
            "{rule_id}"
        );
        let package = policy_ref_to_package_key(policy).expect("policy package");
        let resource_type = match &proof {
            Proof::Records { resource_type, .. }
            | Proof::Roles { resource_type, .. }
            | Proof::NotCollected { resource_type } => *resource_type,
        };
        // A record cut to its size limit must never decide a rule. The VM identity survives the cut.
        let cut = project(resource_type, &json!({ "_truncated": true }));
        assert!(
            required == "identity_type" || !cut.observed_props.contains(required),
            "{rule_id} is judged on a record without evidence"
        );
        match proof {
            Proof::NotCollected { .. } => {
                let full = project(
                    resource_type,
                    &arm(json!({ "provisioningState": "Succeeded" })),
                );
                assert!(
                    !full.observed_props.contains(required),
                    "{rule_id} is now collected: prove it with records"
                );
            }
            Proof::Roles {
                violating,
                compliant,
                ..
            } => {
                for (denied, roles) in violating
                    .into_iter()
                    .map(|r| (true, r))
                    .chain(compliant.into_iter().map(|r| (false, r)))
                {
                    let roles = [vec![role("observer", READER, SUB)], roles].concat();
                    let input = with_roles(resource_type, &roles);
                    assert!(
                        input.observed_props.contains(required),
                        "{rule_id} abstains"
                    );
                    cases.push((rule_id.clone(), package.clone(), denied, input));
                }
            }
            Proof::Records {
                violating,
                compliant,
                ..
            } => {
                for (denied, record) in violating
                    .iter()
                    .map(|r| (true, r))
                    .chain(compliant.iter().map(|r| (false, r)))
                {
                    let input = project(resource_type, record);
                    assert!(
                        input.observed_props.contains(required),
                        "{rule_id} abstains on {record}"
                    );
                    cases.push((rule_id.clone(), package.clone(), denied, input));
                }
            }
        }
    }

    let Some(opa) = resolve_opa_binary() else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI must provide OPA to prove the policies"
        );
        return;
    };
    let inputs: Vec<ProjectedRegoInput> = cases.iter().map(|c| c.3.clone()).collect();
    let results = run_opa_batch_eval(&opa, &repository_root().join("policies"), &inputs)
        .await
        .expect("opa evaluation");
    let wrong: Vec<String> = cases
        .iter()
        .zip(&results)
        .filter(|((_, package, denied, _), result)| {
            result[&package.0][&package.1]["deny"].as_bool() != Some(*denied)
        })
        .map(|((rule_id, _, denied, input), _)| {
            format!("{rule_id} should deny={denied} for {}", input.rego_input)
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_short_blob_retention_does_not_give_the_protection_that_the_rule_wants() {
    let rule = |days: Value| RuleMeta {
        rule_id: String::from("object-storage.soft-delete-blob"),
        pkg_key: (String::from("object_storage"), String::from("blob_soft_delete")),
        severity: String::new(),
        category: String::new(),
        title: String::new(),
        remediates: String::new(),
        parameters: days,
        action_parameters: Value::Null,
        enabled: true,
    };
    let judged = |days: Value, parameters: Value| {
        let kept = settings(json!({ "blob_soft_delete_enabled": true, "blob_soft_delete_days": days }));
        let mut input = project("object-storage", &kept);
        input.tune(&rule(parameters));
        let enabled = input.rego_input["resource"]["props"]["blob_soft_delete_enabled"].clone();
        (enabled, input.reasons.into_values().next())
    };
    let wanted = json!({ "retention_days": 14 });
    let short = Some("blob_soft_delete_retention_too_short");
    assert_eq!(judged(json!(13), wanted.clone()), (json!(false), short));
    assert_eq!(judged(json!(14), wanted.clone()), (json!(true), None));
    assert_eq!(judged(Value::Null, wanted), (json!(true), None));
    assert_eq!(judged(json!(1), json!({})), (json!(true), None));
}

#[test]
fn the_system_database_of_a_server_is_not_judged() {
    let database = |name: &str| format!("s/resource-group/rg/providers/microsoft.sql/servers/x/databases/{name}");
    assert!(!rules_apply(&database("master")));
    assert!(rules_apply(&database("orders")));
    assert!(rules_apply("s/resource-group/rg/providers/microsoft.dbforpostgresql/flexibleservers/x/databases/master"));
}

#[tokio::test]
async fn a_policy_uses_the_parameters_of_its_own_rule() {
    let Some(opa) = resolve_opa_binary() else {
        assert!(std::env::var_os("CI").is_none(), "CI must provide OPA to prove the policies");
        return;
    };
    let rules = |parameters: Value| {
        let rule = |policy: &str, parameters: &Value| {
            json!({ "id": policy, "resource_type": "object-storage", "parameters": parameters,
                "check_logic": { "kind": "rego", "reference": format!("policies/object_storage/{policy}.rego") } })
        };
        let other = json!({ "tag_name": "team" });
        let raw = json!([rule("owner_tag_required", &parameters), rule("cost_center_tag_required", &other)]);
        parse_rego_rules_from_rules_json(&raw.to_string())
    };
    let mut inputs = Vec::new();
    for parameters in [Value::Null, json!({ "tag_name": "contact" })] {
        let mut input = project("object-storage", &json!({ "tags": { "owner": "a", "team": "b" }, "properties": {} }));
        for row in rules(parameters) {
            input.tune(&RuleMeta {
                rule_id: row.id, pkg_key: row.pkg_key, severity: row.severity, category: row.category, title: row.title,
                remediates: row.remediates, parameters: row.parameters, action_parameters: row.action_parameters, enabled: true,
            });
        }
        inputs.push(input);
    }
    let results = run_opa_batch_eval(&opa, &repository_root().join("policies"), &inputs).await.expect("opa evaluation");
    let denied: Vec<_> = results
        .iter()
        .map(|r| (r["object_storage"]["owner_tag_required"]["deny"].clone(), r["object_storage"]["cost_center_tag_required"]["deny"].clone()))
        .collect();
    assert_eq!(denied, [(json!(false), json!(false)), (json!(true), json!(false))]);
}
