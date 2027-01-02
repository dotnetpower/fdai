// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether Azure would let FDAI make a change, judged before anybody asks for the change.
//!
//! The executor reads what its own identity may do. Core reads the locks and asks Azure Policy. This
//! module holds the rules that join them. Something that nobody could read is never "allowed".

use crate::change::{azure_type, Change};
use crate::workload::is_data_operation;
use serde_json::Value;

/// What a new gateway needs. The last ones are for the deployment stack, whose removal is the undo.
const GATEWAY: &[&str] = &[
    "microsoft.compute/virtualmachines/read",
    "microsoft.network/networkinterfaces/read",
    "microsoft.network/virtualnetworks/read",
    "microsoft.network/virtualnetworks/subnets/write",
    "microsoft.network/virtualnetworks/subnets/join/action",
    "microsoft.network/virtualnetworks/subnets/delete",
    "microsoft.network/networksecuritygroups/write",
    "microsoft.network/networksecuritygroups/join/action",
    "microsoft.network/networksecuritygroups/delete",
    "microsoft.network/publicipaddresses/write",
    "microsoft.network/publicipaddresses/join/action",
    "microsoft.network/publicipaddresses/delete",
    "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/write",
    "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/join/action",
    "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/delete",
    "microsoft.network/applicationgateways/write",
    "microsoft.network/applicationgateways/delete",
    "microsoft.resources/deployments/write",
    "microsoft.resources/deploymentstacks/read",
    "microsoft.resources/deploymentstacks/delete",
    "microsoft.resources/deploymentstacks/write",
];

const VAULT_ROLES: &str = "/properties/enableRbacAuthorization";

/// The Azure operations that a change needs.
#[must_use]
pub fn operations(change: &Change, resource: &str) -> Vec<String> {
    let kind = azure_type(resource);
    let own = |name: &str| vec![format!("{kind}/read"), format!("{kind}/{name}")];
    match change {
        Change::Tag { .. } => vec![String::from("microsoft.resources/tags/write")],
        // Whoever decides how a vault checks its callers could give itself every secret. Azure asks for
        // the right to give roles, without a condition.
        Change::Setting { pointer: VAULT_ROLES, .. } => {
            let mut all = own("write");
            all.push(String::from("microsoft.authorization/roleassignments/write"));
            all
        }
        Change::Setting { part, .. } => {
            // A part is written as `/kind/name` below the resource.
            match part.split('/').nth(1) {
                Some(below) => vec![format!("{kind}/{below}/write").to_ascii_lowercase()],
                None => own("write"),
            }
        }
        Change::PublicNetwork { .. } | Change::OpenPort { .. } | Change::Capacity { .. }
        | Change::Replicas { .. } | Change::AppSize | Change::Redundancy(_) | Change::NetworkRule { .. }
        | Change::WafRules { .. } => own("write"),
        // The snapshot comes first, and an undo makes the disk again.
        Change::SpareDisk => ["disks/read", "disks/write", "disks/delete", "disks/begingetaccess/action", "snapshots/read", "snapshots/write"]
            .iter()
            .map(|operation| format!("microsoft.compute/{operation}"))
            .collect(),
        Change::RoleGrant { .. } => ["read", "write", "delete"]
            .iter()
            .map(|verb| format!("microsoft.authorization/roleassignments/{verb}"))
            .chain([format!("{kind}/read")])
            .collect(),
        Change::WafGateway { .. } => GATEWAY.iter().map(|operation| (*operation).to_string()).collect(),
        // The right to the key of the workspace is needed there, and not on this resource.
        Change::Diagnostics { audited, .. } => {
            let setting = "microsoft.insights/diagnosticsettings";
            let mut all: Vec<String> = ["read", "write", "delete"].iter().map(|verb| format!("{setting}/{verb}")).collect();
            if *audited {
                all.push(format!("{kind}/auditingsettings/read"));
                all.push(format!("{kind}/auditingsettings/write"));
            }
            all
        }
        Change::Revision { .. } => vec![
            format!("{kind}/read"),
            format!("{kind}/revisions/read"),
            format!("{kind}/write"),
        ],
        Change::Restart { .. } => vec![
            format!("{kind}/revisions/read"),
            format!("{kind}/revisions/replicas/read"),
            format!("{kind}/revisions/restart/action"),
        ],
        // The address of the cluster is a right of its own, and what happens inside is another.
        Change::Rollout { .. } | Change::Copies { .. } | Change::AppVersion { .. } => {
            let cluster = "microsoft.containerservice/managedclusters";
            let mut all = vec![
                format!("{cluster}/read"),
                format!("{cluster}/listclusterusercredential/action"),
                format!("{cluster}/apps/deployments/read"),
            ];
            if matches!(change, Change::Copies { .. }) {
                all.push(format!("{cluster}/autoscaling/horizontalpodautoscalers/read"));
            }
            if matches!(change, Change::AppVersion { .. }) {
                all.push(format!("{cluster}/apps/replicasets/read"));
            }
            all.push(format!("{cluster}/apps/deployments/write"));
            all
        }
        Change::Power { on: true } => own("start/action"),
        Change::Power { on: false } => own("deallocate/action"),
        Change::Failover | Change::Reboot { .. } => own("restart/action"),
        Change::Task { .. } => own("runcommands/write"),
    }
}

/// Whether an entry of a role, such as `Microsoft.Compute/*/read`, covers an operation.
#[must_use]
pub fn covers(entry: &str, operation: &str) -> bool {
    let (entry, operation) = (entry.to_ascii_lowercase(), operation.to_ascii_lowercase());
    // Azure lets `containerApps/*/write` also hold for `containerApps/write`.
    if entry.contains("/*/") && covers(&entry.replace("/*/", "/"), &operation) {
        return true;
    }
    let mut parts = entry.split('*');
    let Some(mut rest) = operation.strip_prefix(parts.next().unwrap_or("")) else {
        return false;
    };
    let after: Vec<&str> = parts.collect();
    let Some((last, middle)) = after.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

fn any_covers(entries: &Value, operation: &str) -> bool {
    entries.as_array().is_some_and(|all| all.iter().filter_map(Value::as_str).any(|entry| covers(entry, operation)))
}

/// Whether one `{"actions": [], "notActions": []}` entry of Azure holds for an operation. What a role
/// leaves out with `notActions` can still come from another role.
fn holds(entry: &Value, operation: &str) -> bool {
    let (yes, no) = if is_data_operation(operation) {
        ("dataActions", "notDataActions")
    } else {
        ("actions", "notActions")
    };
    any_covers(&entry[yes], operation) && !any_covers(&entry[no], operation)
}

/// The operations that none of the roles of an identity allows. `permissions` is the list that Azure
/// returns for the scope, which already holds inherited roles and those of its groups.
#[must_use]
pub fn missing(permissions: &[Value], operations: &[String]) -> Vec<String> {
    operations.iter().filter(|op| !permissions.iter().any(|role| holds(role, op))).cloned().collect()
}

/// Every principal of the tenant, in a deny assignment.
const EVERYONE: &str = "00000000-0000-0000-0000-000000000000";

/// Whether a deny assignment refuses one of the operations to this identity. `None` means that it
/// names groups, so only Azure knows whether it does.
#[must_use]
pub fn denied(assignment: &Value, principal: &str, operations: &[String]) -> Option<bool> {
    let properties = &assignment["properties"];
    let refuses = properties["permissions"]
        .as_array()
        .is_some_and(|all| operations.iter().any(|op| all.iter().any(|entry| holds(entry, op))));
    let listed = |list: &str, wanted: &str| {
        properties[list].as_array().is_some_and(|all| {
            all.iter().any(|one| one["id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(wanted)))
        })
    };
    if !refuses || (!principal.is_empty() && listed("excludePrincipals", principal)) {
        return Some(false);
    }
    let group = |list: &str| {
        properties[list].as_array().is_some_and(|all| all.iter().any(|one| one["type"] == "Group"))
    };
    if listed("principals", EVERYONE) || (!principal.is_empty() && listed("principals", principal)) {
        return if group("excludePrincipals") || principal.is_empty() { None } else { Some(true) };
    }
    if group("principals") || principal.is_empty() { None } else { Some(false) }
}

/// Whether a lock stops an operation. A read-only lock also stops actions such as starting a machine.
#[must_use]
pub fn lock_stops(level: &str, operation: &str) -> bool {
    let operation = operation.to_ascii_lowercase();
    match level.to_ascii_lowercase().as_str() {
        "readonly" => !operation.ends_with("/read"),
        "cannotdelete" => operation.ends_with("/delete"),
        _ => false,
    }
}

/// The place that a lock is on, from the id of the lock.
#[must_use]
pub fn lock_place(id: &str) -> Option<String> {
    let id = id.to_ascii_lowercase();
    id.rsplit_once("/providers/microsoft.authorization/locks/").map(|(place, _)| place.to_string())
}

/// Whether a lock on `place` holds for `target`: it is on the target or above it. Azure also refuses to
/// delete a target when something below it is locked.
#[must_use]
pub fn lock_reaches(place: &str, target: &str, deletes: bool) -> bool {
    let within = |outer: &str, inner: &str| {
        inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let (place, target) = (place.to_ascii_lowercase(), target.to_ascii_lowercase());
    within(&place, &target) || (deletes && within(&target, &place))
}

/// The smallest usual built-in role for an operation. A custom role can be smaller still.
#[must_use]
pub fn usual_role(operation: &str) -> &'static str {
    let operation = operation.to_ascii_lowercase();
    const ROLES: &[(&str, &str)] = &[
        ("microsoft.resources/tags/", "Tag Contributor"),
        ("microsoft.compute/snapshots/", "Disk Snapshot Contributor"),
        ("microsoft.compute/disks/begingetaccess/", "Disk Snapshot Contributor"),
        ("microsoft.compute/", "Virtual Machine Contributor"),
        ("microsoft.network/", "Network Contributor"),
        ("microsoft.storage/", "Storage Account Contributor"),
        ("microsoft.keyvault/", "Key Vault Contributor"),
        ("microsoft.web/serverfarms/", "Web Plan Contributor"),
        ("microsoft.web/", "Website Contributor"),
        // The role for databases leaves out their audit, and it says nothing about the server.
        ("microsoft.sql/servers/databases/auditingsettings/", "SQL Security Manager"),
        ("microsoft.sql/servers/databases/", "SQL DB Contributor"),
        ("microsoft.sql/servers/", "SQL Server Contributor"),
        ("microsoft.sql/", "SQL DB Contributor"),
        ("microsoft.containerservice/managedclusters/apps/", AKS_APP_ROLE),
        ("microsoft.app/containerapps/", "Container Apps Contributor"),
        ("microsoft.operationalinsights/", "Log Analytics Contributor"),
        ("microsoft.insights/diagnosticsettings/", "Log Analytics Contributor"),
        ("microsoft.authorization/roleassignments/", "User Access Administrator"),
    ];
    ROLES.iter().find(|(start, _)| operation.starts_with(start)).map_or("Contributor", |(_, role)| role)
}

/// The role of `infra/modules/aks-app-rbac`. It changes apps in a cluster and reads none of its secrets.
/// The built-in writer role of AKS also reads secrets.
pub const AKS_APP_ROLE: &str = "FDAI AKS App Operator";

/// The outcome of one check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Azure would let it pass, or the check does not matter for this change.
    Passes,
    Stops,
    /// Nobody could read it.
    Unread,
}

/// `can`, `cannot` or `unknown`. One check that stops the change is enough for `cannot`, and one that
/// nobody could read is enough against `can`.
#[must_use]
pub fn verdict(checks: &[Check]) -> &'static str {
    if checks.contains(&Check::Stops) {
        "cannot"
    } else if checks.is_empty() || checks.contains(&Check::Unread) {
        "unknown"
    } else {
        "can"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::plan;
    use serde_json::json;

    const VM: &str = "scope-0/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-a";

    fn ops(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    #[test]
    fn an_entry_of_a_role_covers_what_azure_lets_it_cover() {
        for (entry, operation, expected) in [
            ("*", "Microsoft.Network/applicationGateways/write", true),
            ("*/read", "Microsoft.Network/applicationGateways/write", false),
            ("Microsoft.Compute/*/read", "microsoft.compute/virtualMachines/read", true),
            ("Microsoft.Compute/virtualMachines/*", "Microsoft.Compute/virtualMachines/start/action", true),
            ("Microsoft.Compute/virtualMachines/*", "Microsoft.Compute/virtualMachineScaleSets/write", false),
            ("Microsoft.Compute/virtualMachines/start/action", "microsoft.compute/virtualmachines/start/action", true),
            ("Microsoft.Compute/virtualMachines/start", "Microsoft.Compute/virtualMachines/start/action", false),
            ("Microsoft.*/a/*/write", "Microsoft.X/a/b/write", true),
        ] {
            assert_eq!(covers(entry, operation), expected, "{entry} {operation}");
        }
    }

    #[test]
    fn what_one_role_leaves_out_can_come_from_another_role() {
        let contributor = json!({"actions": ["*"], "notActions": ["Microsoft.Authorization/*/Write"]});
        let grants = json!({"actions": ["Microsoft.Authorization/roleAssignments/write"], "notActions": []});
        let wanted = ops(&["microsoft.authorization/roleassignments/write", "microsoft.network/publicipaddresses/write"]);
        assert_eq!(missing(std::slice::from_ref(&contributor), &wanted), wanted[..1]);
        assert!(missing(&[contributor, grants], &wanted).is_empty());
        assert_eq!(missing(&[], &wanted), wanted, "an identity without a role can do nothing");
    }

    #[test]
    fn each_change_names_the_operations_that_it_calls() {
        let of = |action: &str, resource: &str, parameters: Value| {
            let change = plan(action, resource, &parameters).ok().flatten();
            change.map(|change| operations(&change, resource)).unwrap_or_default()
        };
        assert_eq!(of("ops.start-vm", VM, json!({}))[1], "microsoft.compute/virtualmachines/start/action");
        assert_eq!(of("ops.deallocate-vm", VM, json!({}))[1], "microsoft.compute/virtualmachines/deallocate/action");
        let storage = "scope-0/resource-group/rg/providers/microsoft.storage/storageaccounts/st";
        assert_eq!(
            of("remediate.enable-backup-protection", storage, json!({"versioning": true})),
            ["microsoft.storage/storageaccounts/blobservices/write"]
        );
        assert_eq!(
            of("remediate.disable-public-access", storage, json!({}))[1],
            "microsoft.storage/storageaccounts/write"
        );
    }

    #[test]
    fn a_role_of_container_apps_holds_for_the_app_itself() {
        let role = "Microsoft.App/containerApps/*/write";
        assert!(covers(role, "microsoft.app/containerapps/write") && covers(role, "microsoft.app/containerapps/auth/write"));
        assert!(!covers(role, "microsoft.app/containerapps/delete") && !covers(role, "microsoft.app/containerappswrite"));
    }

    /// Checked against the definitions of Azure on 2027-01-02.
    #[test]
    fn the_named_role_really_has_the_right() {
        for (operation, role) in [
            ("microsoft.sql/servers/databases/auditingSettings/write", "SQL Security Manager"),
            ("microsoft.sql/servers/databases/transparentDataEncryption/write", "SQL DB Contributor"),
            ("microsoft.sql/servers/write", "SQL Server Contributor"),
            ("microsoft.web/serverfarms/write", "Web Plan Contributor"),
            ("microsoft.web/sites/write", "Website Contributor"),
            ("microsoft.compute/disks/beginGetAccess/action", "Disk Snapshot Contributor"),
        ] {
            assert_eq!(usual_role(operation), role, "{operation}");
        }
    }

    #[test]
    fn the_way_a_vault_checks_its_callers_needs_the_right_to_give_roles() {
        let vault = "scope-0/resource-group/rg/providers/microsoft.keyvault/vaults/kv";
        let change = plan("remediate.enable-rbac", vault, &json!({})).expect("plan").expect("change");
        let needed = operations(&change, vault);
        let contributor = json!({"actions": ["Microsoft.KeyVault/*"], "notActions": []});
        assert_eq!(missing(&[contributor], &needed), ["microsoft.authorization/roleassignments/write"]);
        assert_eq!(usual_role(&needed[2]), "User Access Administrator");
    }

    #[test]
    fn a_lock_holds_on_its_place_and_below_it() {
        let start = "microsoft.compute/virtualmachines/start/action";
        assert!(lock_stops("ReadOnly", start) && !lock_stops("ReadOnly", "microsoft.compute/virtualmachines/read"));
        assert!(!lock_stops("CanNotDelete", start) && lock_stops("CanNotDelete", "microsoft.compute/virtualmachines/delete"));
        let group = "/subscriptions/s/resourceGroups/rg";
        let vm = "/subscriptions/s/resourcegroups/RG/providers/Microsoft.Compute/virtualMachines/vm-a";
        assert_eq!(
            lock_place(&format!("{group}/providers/Microsoft.Authorization/locks/keep")).as_deref(),
            Some("/subscriptions/s/resourcegroups/rg")
        );
        assert!(lock_reaches(group, vm, false) && lock_reaches("/subscriptions/s", vm, false));
        assert!(!lock_reaches("/subscriptions/s/resourceGroups/rg-2", vm, false));
        assert!(!lock_reaches(vm, group, false) && lock_reaches(vm, group, true));
    }

    #[test]
    fn a_deny_assignment_counts_only_when_it_names_this_identity() {
        let deny = |principals: Value, excluded: Value| {
            json!({"properties": {"permissions": [{"actions": ["*"], "notActions": ["*/read"]}],
                "principals": principals, "excludePrincipals": excluded}})
        };
        let everyone = json!([{"id": EVERYONE, "type": "SystemDefined"}]);
        let wanted = ops(&["microsoft.network/virtualnetworks/write"]);
        let asked = |assignment: &Value, who: &str| denied(assignment, who, &wanted);
        assert_eq!(asked(&deny(everyone.clone(), json!([])), "me"), Some(true));
        assert_eq!(asked(&deny(everyone.clone(), json!([{"id": "ME", "type": "ServicePrincipal"}])), "me"), Some(false));
        assert_eq!(asked(&deny(everyone, json!([{"id": "g", "type": "Group"}])), "me"), None);
        assert_eq!(asked(&deny(json!([{"id": "g", "type": "Group"}]), json!([])), "me"), None);
        assert_eq!(asked(&deny(json!([{"id": "other", "type": "User"}]), json!([])), "me"), Some(false));
        let read = ops(&["microsoft.network/virtualnetworks/read"]);
        let all = deny(json!([{"id": EVERYONE, "type": "SystemDefined"}]), json!([]));
        assert_eq!(denied(&all, "me", &read), Some(false));
    }

    #[test]
    fn what_nobody_read_is_never_allowed() {
        use Check::{Passes, Stops, Unread};
        assert_eq!(verdict(&[Passes, Passes]), "can");
        assert_eq!(verdict(&[Passes, Unread]), "unknown");
        assert_eq!(verdict(&[Unread, Stops]), "cannot");
        assert_eq!(verdict(&[]), "unknown");
    }
}
