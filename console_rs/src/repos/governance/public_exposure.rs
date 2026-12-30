// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether a resource accepts connections from any internet address, from its stored settings.

use crate::db::{cell_str, DbHandle};
use crate::repos::overview::stored_resource_id;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The type under which the inventory stores a container apps environment.
pub(crate) const APP_ENVIRONMENT: &str = "compute.container-app-environment";

/// Types whose settings say whether they are open, and the environment that can hide an app.
const JUDGED_TYPES: &[&str] = &[
    "secret-store", "object-storage", "llm-endpoint", "container-registry", "nosql-database",
    "kubernetes-cluster", "compute.container-app", "compute.web-app", "compute.function",
    "compute.app-slot", APP_ENVIRONMENT,
];

/// The stored IDs of the resources that accept connections from any internet address, or whose
/// settings turn public network access on.
pub(crate) async fn load_public_resources(db: &DbHandle) -> Result<BTreeSet<String>, String> {
    let exposure = load_exposure(db).await?;
    Ok(exposure.into_iter().filter(|(_, open)| *open).map(|(id, _)| id).collect())
}

/// Whether each resource is open, by stored ID. One whose settings do not tell is left out.
pub(crate) async fn load_exposure(db: &DbHandle) -> Result<BTreeMap<String, bool>, String> {
    let sql = format!(
        "SELECT id, lower(properties->>'type'), (properties #> '{{properties,properties}}')::text \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND (lower(properties->>'type') IN ('{}') \
           OR COALESCE(properties #>> '{{properties,properties,publicNetworkAccess}}', \
                       properties #>> '{{properties,properties,network,publicNetworkAccess}}') IS NOT NULL)",
        JUDGED_TYPES.join("', '")
    );
    let rows = db.query_single_readonly(&sql).await?.rows;
    Ok(exposure(rows.iter().map(|row| {
        let arm = serde_json::from_str(&cell_str(row, 2)).unwrap_or(Value::Null);
        (cell_str(row, 0), cell_str(row, 1), arm)
    })))
}

fn exposure(resources: impl Iterator<Item = (String, String, Value)>) -> BTreeMap<String, bool> {
    let mut hidden_in: BTreeSet<String> = BTreeSet::new();
    let mut judged: Vec<(String, bool, Option<String>)> = Vec::new();
    for (id, kind, arm) in resources {
        if is_private_environment(&kind, &arm) {
            hidden_in.insert(id);
            continue;
        }
        let turned_on = ["/publicNetworkAccess", "/network/publicNetworkAccess"].iter().any(|path| {
            arm.pointer(path).and_then(Value::as_str).is_some_and(|v| v.eq_ignore_ascii_case("Enabled"))
        });
        if kind == APP_ENVIRONMENT {
            continue;
        }
        if let Some(open) = open_to_internet(&kind, &arm).or(turned_on.then_some(true)) {
            let environment = arm["managedEnvironmentId"].as_str().or(arm["environmentId"].as_str());
            judged.push((id, open, environment.and_then(stored_resource_id)));
        }
    }
    judged
        .into_iter()
        .map(|(id, open, environment)| (id, open && environment.is_none_or(|e| !hidden_in.contains(&e))))
        .collect()
}

/// `None` when the collected settings do not tell. A server firewall, for example, is a separate
/// resource that the inventory does not collect, and an app can be limited by access rules that
/// Azure Resource Graph leaves out.
///
/// `arm` holds the ARM `properties`. Azure opens the services below to all networks until someone
/// closes them, so a missing setting means open.
pub(crate) fn open_to_internet(resource_type: &str, arm: &Value) -> Option<bool> {
    if arm.as_object().is_none_or(serde_json::Map::is_empty) {
        return None;
    }
    let is = |path: &str, values: &[&str]| {
        arm.pointer(path)
            .and_then(Value::as_str)
            .is_some_and(|v| values.iter().any(|known| v.eq_ignore_ascii_case(known)))
    };
    let list = |path: &str| arm.pointer(path).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let closed = ["/publicNetworkAccess", "/network/publicNetworkAccess"]
        .iter()
        .any(|path| is(path, &["Disabled", "SecuredByPerimeter"]))
        || ["/networkAcls", "/networkRuleSet"].iter().any(|rules| {
            is(&format!("{rules}/defaultAction"), &["Deny"])
                && !list(&format!("{rules}/ipRules")).iter().any(|r| admits_everyone(&r["value"]))
        });
    if closed {
        return Some(false);
    }
    match resource_type {
        "secret-store" | "object-storage" | "llm-endpoint" | "container-registry" => Some(true),
        "nosql-database" => Some(
            (list("/ipRules").is_empty()
                || list("/ipRules").iter().any(|r| admits_everyone(&r["ipAddressOrRange"])))
                && arm["isVirtualNetworkFilterEnabled"].as_bool() != Some(true),
        ),
        "kubernetes-cluster" => {
            // Azure takes the API server of a stopped cluster down.
            if is("/powerState/code", &["Stopped"]) {
                return Some(false);
            }
            let private = arm.pointer("/apiServerAccessProfile/enablePrivateCluster");
            let ranges = list("/apiServerAccessProfile/authorizedIPRanges");
            Some(
                private.and_then(Value::as_bool) != Some(true)
                    && (ranges.is_empty() || ranges.iter().any(admits_everyone)),
            )
        }
        "compute.container-app" => {
            let ingress = arm.pointer("/configuration/ingress").filter(|i| i.is_object());
            // Rules that allow some addresses keep every other address out.
            let allowed: Vec<&Value> = list("/configuration/ingress/ipSecurityRestrictions")
                .iter()
                .filter(|r| r["action"].as_str().is_some_and(|a| a.eq_ignore_ascii_case("Allow")))
                .map(|r| &r["ipAddressRange"])
                .collect();
            let limited = !allowed.is_empty() && !allowed.into_iter().any(admits_everyone);
            Some(!limited && ingress.is_some_and(|i| i["external"].as_bool() == Some(true)))
        }
        "compute.web-app" | "compute.function" | "compute.app-slot" => {
            let isolated = arm["hostingEnvironmentProfile"].is_object();
            let stopped = is("/state", &["Stopped"]) || arm["enabled"].as_bool() == Some(false);
            // Azure closes the public address of an app with a private endpoint, unless the app
            // turns public access on itself.
            let behind_endpoint = !is("/publicNetworkAccess", &["Enabled"])
                && list("/privateEndpointConnections").iter().any(|c| {
                    c.pointer("/properties/privateLinkServiceConnectionState/status")
                        .and_then(Value::as_str)
                        .is_none_or(|s| s.eq_ignore_ascii_case("Approved"))
                });
            if stopped || behind_endpoint {
                Some(false)
            } else {
                (!isolated).then_some(true)
            }
        }
        _ => None,
    }
}

/// Whether an allowed range is all of the internet, or a half of it as in `0.0.0.0/1`.
fn admits_everyone(range: &Value) -> bool {
    let prefix = range.as_str().and_then(|r| r.rsplit_once('/')).map(|(_, p)| p.trim().parse::<u8>());
    matches!(prefix, Some(Ok(0 | 1)))
}

/// Whether a container apps environment has no public address, so none of its apps has one.
pub(crate) fn is_private_environment(resource_type: &str, arm: &Value) -> bool {
    resource_type == APP_ENVIRONMENT
        && (arm.pointer("/vnetConfiguration/internal").and_then(Value::as_bool) == Some(true)
            || arm["publicNetworkAccess"].as_str().is_some_and(|v| v.eq_ignore_ascii_case("Disabled")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_app_in_a_private_environment_is_not_public() {
        let sub = "00000000-0000-0000-0000-000000000001";
        let arm_id = |name: &str| {
            format!("/subscriptions/{sub}/resourceGroups/RG/providers/Microsoft.App/managedEnvironments/{name}")
        };
        let app = |environment: &str| {
            json!({ "managedEnvironmentId": arm_id(environment), "configuration": { "ingress": { "external": true } } })
        };
        let stored = |name: &str| stored_resource_id(&arm_id(name)).expect("ARM ID");
        let rows = [
            ("app1".to_string(), "compute.container-app".to_string(), app("Inner")),
            ("app2".to_string(), "compute.container-app".to_string(), app("outer")),
            (stored("inner"), APP_ENVIRONMENT.to_string(), json!({ "vnetConfiguration": { "internal": true } })),
            (stored("outer"), APP_ENVIRONMENT.to_string(), json!({ "publicNetworkAccess": "Enabled" })),
            ("db1".to_string(), "postgresql-server".to_string(), json!({ "network": { "publicNetworkAccess": "Enabled" } })),
            ("db2".to_string(), "postgresql-server".to_string(), json!({ "network": { "publicNetworkAccess": "Disabled" } })),
        ];
        let unknown = ("db3".to_string(), "postgresql-server".to_string(), json!({ "version": "16" }));
        let known = exposure(rows.into_iter().chain([unknown]));
        let expected = [("app1", false), ("app2", true), ("db1", true), ("db2", false)];
        assert_eq!(known, expected.map(|(id, open)| (id.to_string(), open)).into());
    }

    #[test]
    fn every_judged_type_is_a_type_the_inventory_stores() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../rule-catalog/vocabulary/resource-types.yaml");
        let vocabulary = std::fs::read_to_string(path).expect("resource type vocabulary");
        let known: BTreeSet<&str> =
            vocabulary.lines().filter_map(|line| line.trim().strip_prefix("- id: ")).map(str::trim).collect();
        let unknown: Vec<_> = JUDGED_TYPES.iter().filter(|kind| !known.contains(*kind)).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    #[test]
    fn a_resource_is_open_only_when_no_setting_limits_its_networks() {
        let ingress = |value: Value| json!({ "configuration": { "ingress": value } });
        for (kind, arm, expected) in [
            ("secret-store", json!({ "vaultUri": "x" }), Some(true)),
            ("secret-store", json!({ "publicNetworkAccess": "disabled" }), Some(false)),
            ("object-storage", json!({ "publicNetworkAccess": "Enabled", "networkAcls": { "defaultAction": "Deny" } }), Some(false)),
            ("object-storage", json!({ "publicNetworkAccess": "Enabled", "networkAcls": { "defaultAction": "Allow" } }), Some(true)),
            ("object-storage", json!({ "publicNetworkAccess": "SecuredByPerimeter" }), Some(false)),
            ("nosql-database", json!({ "publicNetworkAccess": "Enabled", "ipRules": [{ "ipAddressOrRange": "x" }] }), Some(false)),
            ("nosql-database", json!({ "publicNetworkAccess": "Enabled", "ipRules": [] }), Some(true)),
            ("postgresql-server", json!({ "network": { "publicNetworkAccess": "Disabled" } }), Some(false)),
            // The firewall rules of a server are not collected.
            ("postgresql-server", json!({ "network": { "publicNetworkAccess": "Enabled" } }), None),
            ("kubernetes-cluster", json!({ "kubernetesVersion": "x" }), Some(true)),
            ("kubernetes-cluster", json!({ "powerState": { "code": "Running" } }), Some(true)),
            ("kubernetes-cluster", json!({ "powerState": { "code": "Stopped" } }), Some(false)),
            ("kubernetes-cluster", json!({ "apiServerAccessProfile": { "enablePrivateCluster": true } }), Some(false)),
            ("kubernetes-cluster", json!({ "apiServerAccessProfile": { "authorizedIPRanges": ["x"] } }), Some(false)),
            ("compute.container-app", ingress(json!({ "external": true })), Some(true)),
            ("compute.container-app", ingress(json!({ "external": false })), Some(false)),
            ("compute.container-app", ingress(Value::Null), Some(false)),
            ("compute.container-app", ingress(json!({ "external": true, "ipSecurityRestrictions": [{ "action": "Allow" }] })), Some(false)),
            ("compute.container-app", ingress(json!({ "external": true, "ipSecurityRestrictions": [{ "action": "Deny" }] })), Some(true)),
            ("compute.container-app", ingress(json!({ "external": true, "ipSecurityRestrictions": [{ "action": "Allow", "ipAddressRange": "0.0.0.0/0" }] })), Some(true)),
            ("kubernetes-cluster", json!({ "apiServerAccessProfile": { "authorizedIPRanges": ["0.0.0.0/0"] } }), Some(true)),
            ("object-storage", json!({ "networkAcls": { "defaultAction": "Deny", "ipRules": [{ "value": "10.0.0.1" }] } }), Some(false)),
            ("compute.web-app", json!({ "publicNetworkAccess": null, "privateEndpointConnections": [{ "id": "x" }] }), Some(false)),
            ("compute.web-app", json!({ "publicNetworkAccess": "Enabled", "privateEndpointConnections": [{ "id": "x" }] }), Some(true)),
            ("compute.web-app", json!({ "state": "Running", "privateEndpointConnections": [] }), Some(true)),
            ("compute.web-app", json!({ "state": "Running" }), Some(true)),
            ("compute.web-app", json!({ "state": "Stopped" }), Some(false)),
            ("compute.web-app", json!({ "hostingEnvironmentProfile": { "id": "x" } }), None),
            ("compute.vm", json!({ "vmId": "x" }), None),
            // Settings that were not stored prove nothing.
            ("object-storage", json!({}), None),
            ("object-storage", Value::Null, None),
        ] {
            assert_eq!(open_to_internet(kind, &arm), expected, "{kind} {arm}");
        }
    }
}
