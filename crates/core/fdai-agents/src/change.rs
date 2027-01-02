// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an approved action changes on an Azure resource, and how anyone can see that it did.
//!
//! The isolated executor applies and undoes a [`Change`]. Heimdall looks for the same value in the
//! inventory, which another identity reads, so the executor never confirms its own work.

use crate::waf_gateway::{self, DEPLOY, NETWORK, SERVERS};
use crate::waf_rules::{self, Effect, Mitigation, POLICY as WAF_POLICY};
use crate::workload::{self, Workload, MOST_REPLICAS, PAUSED};
use crate::app_version;
use crate::revision::{self, REVISION, ROLLBACK};
use crate::network_rule::{self, DELETE as DELETE_RULE, UPSERT as UPSERT_RULE};
use crate::redundancy::Copies as Redundancy;
use crate::role_grant::{self, ACTION as NARROW_ROLE, IDENTITY as MANAGED_IDENTITY};
use crate::spare_disk::{self, DISK, REMOVE};
use crate::{app_size, diagnostics, open_port, python_task};
use serde_json::{json, Value};

/// Only a resource with this tag may take part in a drill.
pub const DRILL_TAG: &str = "fdai-drill";
pub const DRILL_ALLOWED: &str = "allowed";
/// The undo rehearsal writes this harmless tag and removes it again.
pub const REHEARSAL_TAG: &str = "fdai-undo-rehearsal";

/// A change that could not start within this time after its approval needs a new decision. The
/// executor checks the same limit, so both always agree.
pub const APPROVAL_LASTS_S: i64 = 24 * 3600;

pub const TASK_SUCCEEDED: &str = "succeeded";
pub const TASK_FAILED: &str = "failed";

const STORAGE: &str = "microsoft.storage/storageaccounts";
const VAULT: &str = "microsoft.keyvault/vaults";
const POSTGRES: &str = "microsoft.dbforpostgresql/flexibleservers";
const VM: &str = "microsoft.compute/virtualmachines";
const SCALE_SET: &str = "microsoft.compute/virtualmachinescalesets";
const APP_PLAN: &str = "microsoft.web/serverfarms";
const SQL_SERVER: &str = "microsoft.sql/servers";
const SQL_DATABASE: &str = "microsoft.sql/servers/databases";
const REDIS: &str = "microsoft.cache/redis";
const COSMOS: &str = "microsoft.documentdb/databaseaccounts";
const REGISTRY: &str = "microsoft.containerregistry/registries";
const NSG: &str = "microsoft.network/networksecuritygroups";
const CONTAINER_APP: &str = "microsoft.app/containerapps";
const WEB_APP: &str = "microsoft.web/sites";
const CLUSTER: &str = "microsoft.containerservice/managedclusters";

const ZONES: &str = "remediate.enable-zone-redundancy";

/// Nobody can undo a restart, but it keeps the data and the settings.
pub const RESTART: &str = "ops.restart-service";
/// When the person asked for the restart, in Unix seconds. Agents fill it in, never the person.
const REQUESTED_AT: &str = "requested_at_s";
/// What a machine or an app shows after its restart.
pub const RESTARTED: &str = "restarted";
const RUNNING: &str = "running";
/// How many copies of an app in a cluster a person asked for. Without it, one more or one fewer.
pub const REPLICA_COUNT: &str = "replica_count";

const BLOBS: &str = "/blobServices/default";
const TLS_ONLY: &str = "/configurations/require_secure_transport";
const ENCRYPTION: &str = "/transparentDataEncryption/current";
/// Nobody can turn this off again, not even Microsoft.
const PURGE_PROTECTION: &str = "/properties/enablePurgeProtection";
/// Azure Storage refuses `TLS1_0` and `TLS1_1` since 2026-02-03, so nobody can lower the version again.
const STORAGE_TLS: &str = "/properties/minimumTlsVersion";
pub const RETENTION: &str = "remediate.set-retention-policy";
/// How many days a workspace keeps its logs. Azure waits 30 days before it deletes what a shorter time
/// no longer covers, so an undo within that time loses nothing.
const KEPT_DAYS: &str = "/properties/retentionInDays";
/// Where Core puts the role assignments of the subscription beside the row of an identity, because Azure
/// keeps them as resources of their own.
pub const ROLES_OF_THE_SUBSCRIPTION: &str = "fdaiRoleAssignments";
/// The inventory keeps this value beside the properties of the machine.
const IDENTITY: &str = "/identity/type";

/// How Azure accepts a new value of a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// Send only the new value.
    Patch,
    /// Read the whole object, replace the value, and send everything back.
    Replace,
    /// Send only the new value as the whole object, because the object holds nothing else.
    Put,
    /// The same for a PostgreSQL server parameter, which also names who set it.
    Parameter,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Adds a missing tag. A tag that already has a value stays as it is.
    Tag { name: String, value: String },
    Setting {
        /// A part of the resource with its own address, or empty.
        part: &'static str,
        api: &'static str,
        pointer: &'static str,
        wanted: Value,
        /// The value that Azure uses when the answer does not name one.
        absent: Value,
        write: Write,
    },
    /// Closes the public endpoint of a service that callers can also reach privately.
    PublicNetwork { api: &'static str, pointer: &'static str },
    /// Closes a port that rules of a network security group open to the internet.
    OpenPort { port: u16 },
    /// Adds published rules against named vulnerabilities to a web application firewall policy.
    WafRules { against: Vec<&'static Mitigation>, effect: Effect },
    /// Deploys an application gateway with these rules in front of web servers of a virtual network.
    /// `servers` are their paths below the subscription.
    WafGateway { against: Vec<&'static Mitigation>, effect: Effect, servers: Vec<String> },
    /// Sends the logs of a resource to this workspace, and turns on the audit of a SQL database.
    Diagnostics { part: &'static str, workspace: String, audited: bool },
    /// Adds or removes instances.
    Capacity { api: &'static str, step: i64, write: Write },
    /// Raises or lowers the number of replicas that a container app always keeps.
    Replicas { step: i64 },
    /// Gives a container app half of its size.
    AppSize,
    /// Protects a database against the loss of a zone or a region.
    Redundancy(Redundancy),
    /// Deletes a disk that no machine uses, and keeps a snapshot of it.
    SpareDisk,
    /// Writes one rule of a network security group, or deletes it when there is no `wanted`.
    NetworkRule { name: String, wanted: Option<Value> },
    /// Takes one role on the subscription away from a managed identity.
    RoleGrant { assignment: String },
    /// Returns a container app to one of its earlier revisions.
    Revision { to: String },
    /// Returns an app in an AKS cluster to one of its earlier versions.
    AppVersion { to: String },
    /// Replaces every running replica of a container app that is older than the request.
    Restart { since: i64 },
    /// Restarts a virtual machine or a web app. The resource looks the same before and after, so only
    /// Azure's answer to this one request tells that it happened.
    Reboot { machine: bool },
    /// Replaces every copy of an app in an AKS cluster, when none has done so since the request.
    Rollout { since: i64 },
    /// Changes how many copies of an app in an AKS cluster run, by one or to the number that was asked.
    Copies { step: i64, count: Option<i64> },
    Power { on: bool },
    /// Moves the primary of a zone-redundant PostgreSQL server to its standby.
    Failover,
    /// Runs a stored Python task once. `run` names this one time.
    Task { artifact: String, run: String },
}

/// Every action type that [`plan`] knows for at least one resource type.
pub const EXECUTABLE_ACTIONS: &[&str] = &[
    "remediate.tag-add",
    "remediate.set-tls-policy",
    "remediate.disable-public-access",
    "remediate.enable-rbac",
    "remediate.enable-backup-protection",
    "remediate.restrict-network-access",
    "remediate.enable-encryption",
    "remediate.enable-tde",
    "remediate.assign-identity",
    diagnostics::ENABLE,
    ZONES,
    "remediate.enable-purge-protection",
    "remediate.right-size",
    REMOVE,
    NARROW_ROLE,
    UPSERT_RULE,
    DELETE_RULE,
    "ops.start-vm",
    "ops.deallocate-vm",
    "ops.scale-out",
    "ops.scale-in",
    "ops.failover-primary",
    RESTART,
    ROLLBACK,
    app_version::ROLLBACK,
    RETENTION,
    waf_rules::ADD,
    DEPLOY,
    "tool.run-chaos-experiment",
    python_task::ACTION,
];

/// The provider type in a resource path, such as `microsoft.compute/virtualmachines`.
#[must_use]
pub fn azure_type(resource: &str) -> String {
    let path = resource.to_ascii_lowercase();
    let Some((_, after)) = path.rsplit_once("/providers/") else {
        return String::new();
    };
    let mut parts = after.split('/');
    let mut name = parts.next().unwrap_or("").to_string();
    // A path continues with pairs of a type and a name.
    while let (Some(kind), Some(_)) = (parts.next(), parts.next()) {
        name.push('/');
        name.push_str(kind);
    }
    name
}

fn setting(
    (part, api, write): (&'static str, &'static str, Write),
    pointer: &'static str,
    wanted: Value,
    absent: Value,
) -> Change {
    Change::Setting { part, api, pointer, wanted, absent, write }
}

/// The change that this action means for this resource. `None` means that nobody can perform it.
///
/// # Errors
/// Returns a stable code when the parameters are missing or not allowed.
pub fn plan(action: &str, resource: &str, parameters: &Value) -> Result<Option<Change>, &'static str> {
    if let Some(app) = Workload::of(resource) {
        return in_cluster(action, resource, app, parameters);
    }
    if action == "remediate.tag-add" {
        return tag(parameters).map(Some);
    }
    let kind = azure_type(resource);
    let account = ("", "2023-05-01", Write::Patch);
    let blobs = (BLOBS, "2023-05-01", Write::Replace);
    let vault = ("", "2023-07-01", Write::Patch);
    let server = ("", "2024-08-01", Write::Patch);
    Ok(Some(match (action, kind.as_str()) {
        ("remediate.set-tls-policy", STORAGE) if parameters["https_only"] == true => {
            setting(account, "/properties/supportsHttpsTrafficOnly", json!(true), json!(false))
        }
        ("remediate.set-tls-policy", STORAGE) => {
            let version = parameters["min_tls_version"].as_str().unwrap_or("");
            if !matches!(version, "TLS1_2" | "TLS1_3") {
                return Err("min_tls_version_missing_or_invalid");
            }
            setting(account, STORAGE_TLS, json!(version), json!("TLS1_0"))
        }
        ("remediate.disable-public-access", STORAGE) => {
            setting(account, "/properties/allowBlobPublicAccess", json!(false), json!(true))
        }
        ("remediate.enable-rbac", STORAGE) => {
            setting(account, "/properties/allowSharedKeyAccess", json!(false), json!(true))
        }
        ("remediate.enable-rbac", VAULT) => {
            setting(vault, "/properties/enableRbacAuthorization", json!(true), json!(false))
        }
        ("remediate.enable-purge-protection", VAULT) => {
            setting(vault, PURGE_PROTECTION, json!(true), json!(false))
        }
        ("remediate.restrict-network-access", VAULT) => {
            setting(vault, "/properties/publicNetworkAccess", json!("Disabled"), json!("Enabled"))
        }
        ("remediate.restrict-network-access", NSG) => {
            let port = parameters["blocked_port"].as_u64().and_then(|port| u16::try_from(port).ok());
            Change::OpenPort {
                port: port.filter(|port| *port > 0).ok_or("blocked_port_missing_or_invalid")?,
            }
        }
        ("remediate.restrict-network-access", kind) => return Ok(public_network(kind)),
        // Encryption at rest is always on or fixed at creation, so only the transport can change.
        ("remediate.enable-encryption", POSTGRES) if parameters["in_transit"] == true => {
            let parameter = (TLS_ONLY, "2024-08-01", Write::Parameter);
            setting(parameter, "/properties/value", json!("on"), json!("off"))
        }
        ("remediate.enable-tde", SQL_DATABASE) => {
            let encryption = (ENCRYPTION, "2023-08-01", Write::Put);
            setting(encryption, "/properties/state", json!("Enabled"), json!("Disabled"))
        }
        // The new identity has no role yet, so the machine cannot do more than before.
        ("remediate.assign-identity", VM) => {
            let machine = ("", "2024-07-01", Write::Patch);
            setting(machine, IDENTITY, json!("SystemAssigned"), json!("None"))
        }
        ("remediate.enable-backup-protection", STORAGE) if parameters["versioning"] == true => {
            setting(blobs, "/properties/isVersioningEnabled", json!(true), json!(false))
        }
        ("remediate.enable-backup-protection", STORAGE) => {
            let days = days(parameters, "retention_days", 365)?;
            setting(
                blobs,
                "/properties/deleteRetentionPolicy",
                json!({"enabled": true, "days": days}),
                json!({"enabled": false}),
            )
        }
        ("remediate.enable-backup-protection", POSTGRES) => {
            let days = days(parameters, "min_retention_days", 35)?;
            setting(server, "/properties/backup/backupRetentionDays", json!(days), json!(7))
        }
        (diagnostics::ENABLE, kind) => {
            let Some((part, _)) = diagnostics::logs(kind) else {
                return Ok(None);
            };
            // Without a workspace there is no place for the logs, and a person has to make one first.
            if parameters[diagnostics::WORKSPACE].is_null() {
                return Ok(None);
            }
            let workspace = diagnostics::destination(parameters)?;
            Change::Diagnostics { part, workspace, audited: diagnostics::has_audit(kind) }
        }
        (RETENTION, diagnostics::WORKSPACES) => {
            // A rule names the most that it accepts, and a person the number itself.
            let (name, wanted): (_, fn(i64) -> Value) = if parameters["max_retention_days"].is_null() {
                ("retention_days", |days| json!(days))
            } else {
                ("max_retention_days", |days| json!({"most": days}))
            };
            let days = parameters[name].as_i64().filter(|days| (30..=730).contains(days));
            let days = days.ok_or("retention_days_missing_or_invalid")?;
            setting(("", "2023-09-01", Write::Patch), KEPT_DAYS, wanted(days), json!(30))
        }
        (ZONES, POSTGRES) => Change::Redundancy(Redundancy::Standby),
        (ZONES, SQL_DATABASE) => Change::Redundancy(Redundancy::Zones),
        ("remediate.enable-backup-protection", SQL_DATABASE) => Change::Redundancy(Redundancy::Backups),
        ("remediate.right-size", CONTAINER_APP) => Change::AppSize,
        ("remediate.right-size", _) => return Ok(capacity(&kind, -1)),
        (REMOVE, DISK) => Change::SpareDisk,
        // The rule cannot name the role. Core adds it when there is exactly one, and otherwise a person
        // has to choose.
        (NARROW_ROLE, MANAGED_IDENTITY) if parameters[role_grant::ASSIGNMENT].is_null() => return Ok(None),
        (NARROW_ROLE, MANAGED_IDENTITY) => Change::RoleGrant { assignment: role_grant::assignment(parameters)? },
        (UPSERT_RULE, NSG) => Change::NetworkRule {
            name: network_rule::name(parameters)?,
            wanted: Some(network_rule::wanted(parameters)?),
        },
        (DELETE_RULE, NSG) => Change::NetworkRule { name: network_rule::name(parameters)?, wanted: None },
        (waf_rules::ADD, WAF_POLICY) => {
            let (against, effect) = waf_rules::wanted(parameters)?;
            Change::WafRules { against, effect }
        }
        (DEPLOY, NETWORK) => {
            let (against, effect) = waf_rules::wanted(parameters)?;
            Change::WafGateway { against, effect, servers: web_servers(resource, parameters)? }
        }
        ("ops.start-vm", VM) => Change::Power { on: true },
        ("ops.deallocate-vm", VM) => Change::Power { on: false },
        (RESTART, CONTAINER_APP) => {
            let since = parameters[REQUESTED_AT].as_i64().filter(|at| *at > 0);
            Change::Restart { since: since.ok_or("requested_at_missing_or_invalid")? }
        }
        (ROLLBACK, CONTAINER_APP) => {
            let to = parameters[REVISION].as_str().filter(|name| revision::is_of(resource, name));
            Change::Revision { to: to.ok_or("revision_missing_or_invalid")?.to_string() }
        }
        // Only a request of a person carries a time, so no rule restarts a machine or an app.
        (RESTART, VM | WEB_APP) => {
            parameters[REQUESTED_AT].as_i64().ok_or("requested_at_missing_or_invalid")?;
            Change::Reboot { machine: kind == VM }
        }
        ("ops.scale-out", CONTAINER_APP) => Change::Replicas { step: 1 },
        ("ops.scale-in", CONTAINER_APP) => Change::Replicas { step: -1 },
        ("ops.scale-out", _) => return Ok(capacity(&kind, 1)),
        // The drill takes one instance away, or fails over, and Vidar restores it afterwards.
        ("ops.scale-in", _) | ("tool.run-chaos-experiment", SCALE_SET | APP_PLAN) => {
            return Ok(capacity(&kind, -1))
        }
        ("ops.failover-primary" | "tool.run-chaos-experiment", POSTGRES) => Change::Failover,
        (python_task::ACTION, VM) => task(resource, parameters)?,
        _ => return Ok(None),
    }))
}

/// The machines behind a new gateway. They are in the subscription of the network, so one identity and
/// one approval cover both.
fn web_servers(network: &str, parameters: &Value) -> Result<Vec<String>, &'static str> {
    const INVALID: &str = "servers_missing_or_invalid";
    let named = parameters[SERVERS].as_array().ok_or(INVALID)?;
    let scope = network.split('/').next().unwrap_or("");
    let mut servers = Vec::new();
    for server in named {
        let server = server.as_str().filter(|id| id.split('/').next() == Some(scope) && azure_type(id) == VM);
        let server = server.ok_or(INVALID)?.to_string();
        if !servers.contains(&server) {
            servers.push(server);
        }
    }
    if servers.is_empty() || servers.len() > waf_gateway::MAX_SERVERS {
        return Err(INVALID);
    }
    Ok(servers)
}

/// Values that fit this action on this resource, for a question about the right to make the change
/// before anybody chose the real ones.
#[must_use]
pub fn example_parameters(action: &str, resource: &str) -> Value {
    let cves: Vec<&str> = waf_rules::mitigations().iter().map(|known| known.cve.as_str()).collect();
    match action {
        waf_rules::ADD => json!({"cves": cves, "effect": "log"}),
        DEPLOY => {
            let scope = resource.split('/').next().unwrap_or("");
            json!({"cves": cves, "effect": "log", "servers": [format!("{scope}{}", any_path(VM))]})
        }
        diagnostics::ENABLE => example_workspace(resource.split('/').next().unwrap_or("")),
        NARROW_ROLE => example_role(),
        UPSERT_RULE => json!({network_rule::NAME: "x", network_rule::RULE: {
            "access": "Deny", "direction": "Inbound", "protocol": "*", "priority": 4096,
            "source_address_prefix": "*", "source_port_range": "*",
            "destination_address_prefix": "*", "destination_port_range": "*"}}),
        DELETE_RULE => json!({network_rule::NAME: "x"}),
        RETENTION => json!({"retention_days": 30}),
        app_version::ROLLBACK => json!({REVISION: format!("{}-x", resource.rsplit('/').next().unwrap_or(""))}),
        ROLLBACK => json!({REVISION: format!("{}--x", resource.rsplit('/').next().unwrap_or(""))}),
        _ => dated(action, &json!({}), 1),
    }
}

/// Some workspace, for a question that does not depend on which one it is.
fn example_workspace(scope: &str) -> Value {
    json!({diagnostics::WORKSPACE: format!("{scope}{}", any_path(diagnostics::WORKSPACES))})
}

/// Some role, for the same kind of question.
fn example_role() -> Value {
    json!({role_grant::ASSIGNMENT: "00000000-0000-0000-0000-000000000000"})
}

/// What can change on an app inside a cluster. Its other settings belong to the team that deploys it.
fn in_cluster(action: &str, resource: &str, app: Workload<'_>, parameters: &Value) -> Result<Option<Change>, &'static str> {
    if app.is_protected() {
        return Ok(None);
    }
    let step = match action {
        RESTART => {
            let since = parameters[REQUESTED_AT].as_i64().filter(|at| *at > 0);
            return Ok(Some(Change::Rollout { since: since.ok_or("requested_at_missing_or_invalid")? }));
        }
        app_version::ROLLBACK => {
            let to = parameters[REVISION].as_str().filter(|name| app_version::is_of(resource, name));
            return Ok(Some(Change::AppVersion { to: to.ok_or("revision_missing_or_invalid")?.to_string() }));
        }
        "ops.scale-out" => 1,
        "ops.scale-in" => -1,
        _ => return Ok(None),
    };
    let count = &parameters[REPLICA_COUNT];
    let count = match count.as_i64() {
        Some(count) if (1..=MOST_REPLICAS).contains(&count) => Some(count),
        None if count.is_null() => None,
        _ => return Err("replica_count_invalid"),
    };
    Ok(Some(Change::Copies { step, count }))
}

/// The parameters with the time of the request, for an action that needs it. A replica that started
/// after this time counts as restarted, so the same request never restarts anything twice.
#[must_use]
pub fn dated(action: &str, parameters: &Value, asked_at_s: i64) -> Value {
    let mut parameters = parameters.clone();
    if action == RESTART {
        if !parameters.is_object() {
            parameters = json!({});
        }
        parameters[REQUESTED_AT] = json!(asked_at_s);
    }
    parameters
}

/// Whether the person who asks chooses the values of this action. The approver sees them, and
/// `plan` accepts only values from a reviewed list, or the name of a revision of that app. Every other action takes its values from the
/// judgment of the agents.
#[must_use]
pub fn chosen_by_person(action: &str) -> bool {
    matches!(action, waf_rules::ADD | DEPLOY | ROLLBACK | app_version::ROLLBACK | RETENTION | UPSERT_RULE | DELETE_RULE
        | NARROW_ROLE)
}

/// The actions that a person can ask for on this resource without any further value. Experiments and
/// tasks have their own pages.
#[must_use]
pub fn requestable(resource: &str) -> Vec<&'static str> {
    // The executor finds a resource by its path below the hashed subscription.
    if !resource.starts_with("scope-") {
        return Vec::new();
    }
    let fits = |action: &str| {
        !action.starts_with("tool.")
            // For instances, a smaller size is the same as one instance fewer.
            && !(action == "remediate.right-size" && azure_type(resource) != CONTAINER_APP)
            && matches!(plan(action, resource, &dated(action, &json!({}), 1)), Ok(Some(_)))
    };
    EXECUTABLE_ACTIONS.iter().copied().filter(|action| fits(action)).collect()
}

/// Every action that the executor can carry out on this resource, also those that need a value first.
#[must_use]
pub fn possible(resource: &str) -> Vec<&'static str> {
    let given = &json!({"in_transit": true, role_grant::ASSIGNMENT: ""});
    let fits = |action: &str| !matches!(plan(action, resource, &given), Ok(None));
    EXECUTABLE_ACTIONS.iter().copied().filter(|action| fits(action)).collect()
}

/// The name that rules use for each provider type that [`plan`] knows.
const RULE_TYPES: &[(&str, &str)] = &[
    ("object-storage", STORAGE),
    ("secret-store", VAULT),
    ("postgresql-server", POSTGRES),
    ("compute.vm", VM),
    ("compute.vm-scale-set", SCALE_SET),
    ("app-service-plan", APP_PLAN),
    ("sql-server", SQL_SERVER),
    ("sql-database", SQL_DATABASE),
    ("cache", REDIS),
    ("nosql-database", COSMOS),
    ("container-registry", REGISTRY),
    ("network.nsg", NSG),
    ("compute.container-app", CONTAINER_APP),
    ("compute.web-app", WEB_APP),
    ("compute.function", WEB_APP),
    ("kubernetes-cluster", CLUSTER),
    ("disk", DISK),
    ("managed-identity", MANAGED_IDENTITY),
    ("log-workspace", diagnostics::WORKSPACES),
];

/// The Azure types on which the executor can carry out this action. A tag fits every type, so the
/// list names the types that rules use.
#[must_use]
pub fn targets(action: &str) -> Vec<&'static str> {
    let kinds = RULE_TYPES.iter().map(|(_, kind)| *kind).chain([NETWORK, WAF_POLICY, crate::workload::DEPLOYMENT]);
    let given = json!({"in_transit": true, role_grant::ASSIGNMENT: "", diagnostics::WORKSPACE: any_path(diagnostics::WORKSPACES)});
    let able = kinds.filter(|kind| !matches!(plan(action, &any_path(kind), &given), Ok(None)));
    let mut able: Vec<&str> = able.collect();
    able.sort_unstable();
    able.dedup();
    able
}

/// Identifies what [`plan`] can do. It changes when a release learns or loses a change, so waiting
/// proposals are sorted again.
#[must_use]
pub fn abilities() -> String {
    let able = EXECUTABLE_ACTIONS.iter().flat_map(|action| targets(action).into_iter().map(move |kind| (*action, kind)));
    // FNV-1a: the value only has to differ between releases.
    let hash = able.flat_map(|(action, kind)| [action, "@", kind, ";"]).flat_map(str::bytes);
    format!("{:016x}", hash.fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)))
}

/// Whether the executor can carry out what a rule proposes for its resource type. When it cannot,
/// the rule only detects and a person makes the change.
#[must_use]
pub fn carries_out(action: &str, rule_type: &str, parameters: &Value) -> bool {
    // A rule cannot know the workspace of an installation or the name of a role, so Core adds them.
    let example = match action {
        diagnostics::ENABLE => example_workspace(""),
        NARROW_ROLE => example_role(),
        _ => Value::Null,
    };
    let parameters = if example.is_null() { parameters } else { &example };
    matches!(plan(action, &path_for_rule(rule_type), parameters), Ok(Some(_)))
}

/// A path of some resource of the type that a rule names.
pub(crate) fn path_for_rule(rule_type: &str) -> String {
    any_path(RULE_TYPES.iter().find(|(name, _)| *name == rule_type).map_or("", |(_, kind)| kind))
}

/// A path of some resource of this provider type.
fn any_path(kind: &str) -> String {
    let mut parts = kind.split('/');
    let mut path = format!("/providers/{}", parts.next().unwrap_or(""));
    for part in parts {
        path.push_str(&format!("/{part}/x"));
    }
    path
}

fn public_network(kind: &str) -> Option<Change> {
    let (api, pointer) = match kind {
        STORAGE => ("2023-05-01", "/properties/publicNetworkAccess"),
        SQL_SERVER => ("2023-08-01", "/properties/publicNetworkAccess"),
        POSTGRES => ("2024-08-01", "/properties/network/publicNetworkAccess"),
        REDIS => ("2024-11-01", "/properties/publicNetworkAccess"),
        COSMOS => ("2024-11-15", "/properties/publicNetworkAccess"),
        REGISTRY => ("2023-07-01", "/properties/publicNetworkAccess"),
        _ => return None,
    };
    Some(Change::PublicNetwork { api, pointer })
}

/// Whether the public endpoint is open, and whether callers have an approved private one.
#[must_use]
pub fn network_access(resource: &Value, pointer: &str) -> Value {
    // Each of these services opens the endpoint when nobody says otherwise.
    let access = resource.pointer(pointer).and_then(Value::as_str).unwrap_or("Enabled");
    let approved = |connection: &Value| {
        connection.pointer("/properties/privateLinkServiceConnectionState/status")
            == Some(&json!("Approved"))
    };
    let connections = resource["properties"]["privateEndpointConnections"].as_array();
    json!({
        "publicNetworkAccess": access,
        "privateEndpointApproved": connections.is_some_and(|known| known.iter().any(approved)),
    })
}

fn task(resource: &str, parameters: &Value) -> Result<Change, &'static str> {
    let field = |name: &str| parameters[name].as_str().unwrap_or("");
    let (artifact, run) = (field("artifact_ref"), field("run_id"));
    if python_task::name_of(artifact).is_none() {
        return Err("artifact_ref_missing_or_invalid");
    }
    if field("target_resource_ref") != resource {
        return Err("the_task_names_another_resource");
    }
    if !(8..=64).contains(&run.len()) || !run.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("run_id_missing_or_invalid");
    }
    Ok(Change::Task { artifact: artifact.to_string(), run: run.to_string() })
}

fn capacity(kind: &str, step: i64) -> Option<Change> {
    match kind {
        SCALE_SET => Some(Change::Capacity { api: "2024-07-01", step, write: Write::Patch }),
        APP_PLAN => Some(Change::Capacity { api: "2023-12-01", step, write: Write::Replace }),
        _ => None,
    }
}

fn days(parameters: &Value, name: &str, max: i64) -> Result<i64, &'static str> {
    parameters[name]
        .as_i64()
        .filter(|days| (7..=max).contains(days))
        .ok_or("retention_days_missing_or_invalid")
}

/// Accepts the tag names and values that Azure and the action type both allow.
fn tag(parameters: &Value) -> Result<Change, &'static str> {
    let allowed = |text: &str, max: usize, extra: &str| {
        !text.is_empty()
            && text.len() <= max
            && text.starts_with(|c: char| c.is_ascii_alphanumeric())
            && text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    let name = parameters["tag_name"].as_str().unwrap_or("").trim();
    let value = parameters["tag_value"].as_str().unwrap_or("").trim();
    if !allowed(name, 128, "_.:-") {
        return Err("tag_name_missing_or_invalid");
    }
    if !allowed(value, 256, "_.:@ -") {
        return Err("tag_value_missing_or_invalid");
    }
    // A change must not open the door for the drills that need this permission.
    if name.eq_ignore_ascii_case(DRILL_TAG) {
        return Err("tag_name_is_reserved");
    }
    Ok(Change::Tag { name: name.to_string(), value: value.to_string() })
}

/// Whether `current` already is at least as good as `wanted`.
fn satisfies(current: &Value, wanted: &Value) -> bool {
    match (current, wanted) {
        (_, Value::Object(wanted)) => {
            wanted.iter().all(|(name, value)| satisfies(&current[name], value))
        }
        (Value::Number(current), Value::Number(wanted)) => current.as_f64() >= wanted.as_f64(),
        (Value::String(current), Value::String(wanted)) if wanted.starts_with("TLS") => {
            current >= wanted
        }
        // A machine with another identity already needs no stored secret, and keeps that identity.
        (Value::String(current), Value::String(wanted)) if wanted == "SystemAssigned" => {
            current != "None"
        }
        _ => current == wanted,
    }
}

impl Change {
    /// The value to write, given the value that the resource has now. `None` means that the
    /// resource needs no change.
    ///
    /// # Errors
    /// Returns a stable code when the resource cannot take this change in its current state.
    pub fn goal(&self, current: &Value) -> Result<Option<Value>, &'static str> {
        Ok(match self {
            Self::Tag { value, .. } => current.is_null().then(|| json!(value)),
            Self::Setting { pointer: KEPT_DAYS, wanted, .. } => {
                let now = current.as_i64().ok_or("the_resource_shows_no_retention")?;
                match wanted["most"].as_i64() {
                    Some(most) => (now > most).then(|| json!(most)),
                    None => (current != wanted).then(|| wanted.clone()),
                }
            }
            Self::Setting { wanted, .. } => (!satisfies(current, wanted)).then(|| wanted.clone()),
            // A network security perimeter decides about public callers itself.
            Self::PublicNetwork { .. } if current["publicNetworkAccess"] != "Enabled" => None,
            Self::PublicNetwork { .. } => {
                if current["privateEndpointApproved"] != true {
                    return Err("no_approved_private_endpoint");
                }
                Some(json!({"publicNetworkAccess": "Disabled"}))
            }
            Self::OpenPort { port } => open_port::closed(current, *port)?,
            Self::WafRules { against, effect } => waf_rules::goal(current, against, *effect)?,
            Self::WafGateway { .. } => waf_gateway::goal(current)?,
            Self::Diagnostics { .. } => diagnostics::goal(current),
            Self::AppSize => app_size::goal(current)?,
            Self::Redundancy(copies) => copies.goal(current)?,
            Self::SpareDisk => spare_disk::goal(current)?,
            Self::NetworkRule { wanted, .. } => network_rule::goal(current, wanted.as_ref())?,
            Self::RoleGrant { .. } => role_grant::goal(current)?,
            Self::Capacity { step, .. } => {
                let now = current.as_i64().ok_or("the_resource_shows_no_instance_count")?;
                let next = now + step;
                if next < 1 {
                    return Err("the_last_instance_must_stay");
                }
                Some(json!(next))
            }
            Self::Replicas { step } => {
                let least = current["min"].as_i64().ok_or("the_resource_shows_no_replica_count")?;
                let most = current["max"].as_i64().unwrap_or(DEFAULT_MAX_REPLICAS);
                let next = least + step;
                if next < 1 {
                    return Err("the_last_instance_must_stay");
                }
                Some(json!({"min": next, "max": most.max(next)}))
            }
            Self::Revision { to } => revision::goal(current, to)?,
            Self::AppVersion { .. } => app_version::goal(current)?,
            Self::Restart { .. } if current.is_null() => return Err("no_replica_is_running"),
            Self::Restart { .. } => (current != RESTARTED).then(|| json!(RESTARTED)),
            Self::Rollout { .. } if current.is_null() => return Err("no_replica_is_running"),
            Self::Rollout { .. } if current == PAUSED => return Err("the_rollout_is_paused"),
            Self::Rollout { .. } => (current != RESTARTED).then(|| json!(RESTARTED)),
            // It would take the change back within a minute.
            Self::Copies { .. } if !current["autoscaler"].is_null() => {
                return Err("an_autoscaler_decides_the_replica_count")
            }
            Self::Copies { step, count } => {
                let now = current["replicas"].as_i64().ok_or("the_resource_shows_no_replica_count")?;
                let next = count.unwrap_or(now + step);
                if next < 1 {
                    return Err("the_last_instance_must_stay");
                }
                if next > MOST_REPLICAS {
                    return Err("too_many_replicas");
                }
                // Somebody changed the count since the request, so this is no longer what was asked.
                if (next - now).signum() == -step.signum() {
                    return Err("the_replica_count_is_already_past_the_goal");
                }
                (next != now).then(|| json!({"replicas": next}))
            }
            Self::Reboot { .. } if current != RUNNING => return Err("only_something_that_runs_can_restart"),
            Self::Reboot { .. } => Some(json!(RESTARTED)),
            Self::Power { on: true } => (current != "running").then(|| json!("running")),
            Self::Power { on: false } => (current != "deallocated").then(|| json!("deallocated")),
            Self::Failover => {
                let (primary, standby) = (&current["primary"], &current["standby"]);
                if primary.is_null() || standby.is_null() || primary == standby {
                    return Err("no_healthy_standby_in_another_zone");
                }
                Some(json!({"primary": standby, "standby": primary}))
            }
            Self::Task { .. } => current.is_null().then(|| json!(TASK_SUCCEEDED)),
        })
    }

    /// The value that a rollback writes to restore `before`.
    #[must_use]
    pub fn restored(&self, before: &Value) -> Value {
        match self {
            // Azure can only stop a machine by releasing it.
            Self::Power { .. } => {
                let on = before == "running" || before == "starting";
                json!(if on { "running" } else { "deallocated" })
            }
            Self::PublicNetwork { .. } => {
                json!({"publicNetworkAccess": before["publicNetworkAccess"]})
            }
            // The other rules are none of our business, even when somebody changed them since.
            Self::OpenPort { port } => {
                let changed = open_port::closed(before, *port).ok().flatten().unwrap_or(Value::Null);
                let names = changed.as_object().into_iter().flat_map(|rules| rules.keys());
                names.map(|name| (name.clone(), before[name].clone())).collect()
            }
            Self::WafRules { against, .. } => {
                let names = against.iter().map(|one| one.rule_name());
                names.map(|name| (name.to_string(), before[name].clone())).collect()
            }
            // The other subnets of the network are none of our business.
            Self::WafGateway { .. } => json!({"gateway": before["gateway"]}),
            Self::Diagnostics { .. } => diagnostics::restored(before),
            Self::AppSize => app_size::restored(before),
            Self::Redundancy(copies) => copies.restored(before),
            Self::SpareDisk => spare_disk::restored(before),
            Self::NetworkRule { .. } => network_rule::restored(before),
            Self::RoleGrant { .. } => role_grant::restored(before),
            Self::Copies { .. } => json!({"replicas": before["replicas"]}),
            Self::Revision { .. } => revision::restored(before),
            Self::AppVersion { .. } => app_version::restored(before),
            _ => before.clone(),
        }
    }

    /// What the inventory shows when the earlier value is back. Azure also returns fields that the
    /// inventory does not keep, and waiting for those would leave every undo unproven.
    #[must_use]
    pub fn shown_when_restored(&self, before: &Value) -> Value {
        let mut value = self.restored(before);
        if let (Self::Setting { wanted: Value::Object(ours), .. }, Some(fields)) = (self, value.as_object_mut()) {
            // The number of days means nothing while the protection is off.
            let off = fields.get("enabled") == Some(&Value::Bool(false));
            fields.retain(|name, _| ours.contains_key(name) && (!off || name == "enabled"));
        }
        value
    }

    /// Whether a part of the change exists that only an undo removes.
    #[must_use]
    pub fn is_partly_done(&self, value: &Value) -> bool {
        match self {
            Self::WafGateway { .. } => !value["gateway"].is_null(),
            Self::Revision { to } => revision::is_own_failure(value, to),
            Self::Diagnostics { .. } => value["fdai"] == true && value["audit"] == false,
            _ => false,
        }
    }

    /// How long Azure may take until the second part of a change shows. Before that, half a result is
    /// no failure: the audit of a SQL database reads as off for some seconds after it was turned on.
    #[must_use]
    pub fn second_part_within_s(&self) -> u64 {
        if matches!(self, Self::Diagnostics { .. }) { 120 } else { 0 }
    }

    /// Whether the change would do something, for an observer that only has the inventory. Only the
    /// executor can read the earlier versions of an app, so a missing one is no answer here.
    ///
    /// # Errors
    /// Returns the code with which the executor would refuse the change.
    pub fn outlook(&self, now: &Value) -> Result<bool, &'static str> {
        match self.goal(now) {
            Err("the_revision_is_gone_or_never_worked" | "the_revision_does_not_run") if now.get("target_ready").is_none() => Ok(true),
            Err("the_version_is_gone") if now.get("target").is_none() => Ok(true),
            goal => goal.map(|goal| goal.is_some()),
        }
    }

    /// Whether a second request could do harm after the first one was accepted.
    #[must_use]
    pub fn must_not_repeat(&self) -> bool {
        // An app notes the time of the request, so asking twice restarts it once.
        // Turning a protection on twice turns it on once.
        !matches!(self, Self::Rollout { .. } | Self::Setting { .. }) && (matches!(self, Self::Failover) || self.is_forward_only())
    }

    /// Whether nothing can bring the state before the change back.
    #[must_use]
    pub fn is_forward_only(&self) -> bool {
        matches!(
            self,
            Self::Task { .. } | Self::Restart { .. } | Self::Reboot { .. } | Self::Rollout { .. }
                | Self::Setting { pointer: PURGE_PROTECTION | STORAGE_TLS, .. }
        )
    }

    /// Whether another identity can see the result, in the inventory or in the cluster of an app.
    #[must_use]
    pub fn leaves_a_trace(&self) -> bool {
        !self.is_forward_only() || matches!(self, Self::Rollout { .. } | Self::Setting { .. })
    }

    /// Whether Azure finished the work without reaching the goal.
    #[must_use]
    pub fn has_failed(&self, current: &Value) -> bool {
        matches!(self, Self::Task { .. }) && current == TASK_FAILED
    }

    /// Whether the resource goes from one value to the next without a state in between.
    /// Another value then comes from somebody else.
    #[must_use]
    pub fn changes_at_once(&self) -> bool {
        !matches!(self, Self::Power { .. } | Self::Failover | Self::WafGateway { .. } | Self::Diagnostics { .. }
            | Self::Redundancy(_) | Self::SpareDisk)
            && !self.is_forward_only()
    }

    /// The value that remains when the inventory no longer has the resource.
    #[must_use]
    pub fn when_gone(&self) -> Option<Value> {
        matches!(self, Self::SpareDisk).then(spare_disk::gone)
    }

    /// Whether the resource shows exactly this value. A field that starts with `_` is only a note for
    /// the executor.
    #[must_use]
    pub fn shows(current: &Value, value: &Value) -> bool {
        match value {
            Value::Object(wanted) => {
                wanted.iter().all(|(name, value)| name.starts_with('_') || &current[name] == value)
            }
            _ => current == value,
        }
    }

    /// Names the kind of undo step. One observed undo proves it for every change of the same kind.
    ///
    /// The type of the resource and the direction are a part of it: taking an instance away again
    /// says nothing about adding one. `None` means that nothing can undo the change.
    #[must_use]
    pub fn undo_kind(&self, resource: &str) -> Option<String> {
        let what = match self {
            // Azure keeps the tags of every resource in the same way.
            Self::Tag { .. } => return Some(String::from("tag")),
            Self::Setting { pointer: PURGE_PROTECTION | STORAGE_TLS, .. } => return None,
            Self::Setting { part, pointer, .. } => format!("setting{part}{pointer}"),
            Self::PublicNetwork { .. } => String::from("public-network"),
            Self::OpenPort { .. } => String::from("open-port"),
            Self::WafRules { .. } => String::from("waf-rules"),
            Self::WafGateway { .. } => String::from("waf-gateway"),
            Self::Diagnostics { .. } => String::from("diagnostics"),
            Self::AppSize => String::from("size"),
            Self::Redundancy(copies) => String::from(copies.name()),
            Self::SpareDisk => String::from("delete-disk"),
            Self::NetworkRule { wanted, .. } => {
                String::from(if wanted.is_some() { "write-rule" } else { "delete-rule" })
            }
            Self::RoleGrant { .. } => String::from("role"),
            Self::Capacity { step, .. } => {
                String::from(if *step > 0 { "capacity-up" } else { "capacity-down" })
            }
            Self::Replicas { step } => {
                String::from(if *step > 0 { "replicas-up" } else { "replicas-down" })
            }
            Self::Power { on } => String::from(if *on { "power-on" } else { "power-off" }),
            Self::Failover => String::from("failover"),
            Self::Revision { .. } => String::from("revision"),
            Self::AppVersion { .. } => String::from("version"),
            Self::Copies { step, .. } => {
                String::from(if *step > 0 { "replicas-up" } else { "replicas-down" })
            }
            Self::Task { .. } | Self::Restart { .. } | Self::Reboot { .. } | Self::Rollout { .. } => {
                return None
            }
        };
        Some(format!("{}|{what}", azure_type(resource)))
    }

    /// Whether the change can disturb a running resource. A tag cannot.
    #[must_use]
    pub fn can_disturb(&self) -> bool {
        !matches!(self, Self::Tag { .. })
    }

    /// A short name of what changes, for people.
    #[must_use]
    pub fn subject(&self) -> String {
        match self {
            Self::Tag { name, .. } => format!("tag {name}"),
            Self::Setting { pointer, .. } => {
                pointer.rsplit('/').next().unwrap_or("setting").to_string()
            }
            Self::PublicNetwork { .. } => String::from("publicNetworkAccess"),
            Self::OpenPort { port } => {
                format!("the rules that let the internet reach port {port}")
            }
            Self::WafRules { .. } => String::from("the firewall rules"),
            Self::WafGateway { .. } => String::from("the application gateway in front of the web servers"),
            Self::Diagnostics { .. } => String::from("the logs"),
            Self::AppSize => String::from("the size of the app"),
            Self::Redundancy(copies) => String::from(copies.subject()),
            Self::SpareDisk => String::from("the disk"),
            Self::NetworkRule { name, .. } => format!("the security rule {name}"),
            Self::RoleGrant { .. } => String::from("the role of the identity"),
            Self::Capacity { .. } => String::from("instance count"),
            Self::Replicas { .. } | Self::Copies { .. } => String::from("replica count"),
            Self::Restart { .. } | Self::Rollout { .. } => String::from("running replicas"),
            Self::Revision { .. } => String::from("the revision that serves the requests"),
            Self::AppVersion { .. } => String::from("the version of the app"),
            Self::Reboot { machine } => String::from(if *machine { "virtual machine" } else { "web app" }),
            Self::Power { .. } => String::from("power state"),
            Self::Failover => String::from("zones"),
            Self::Task { artifact, .. } => {
                format!("Python task {}", python_task::name_of(artifact).unwrap_or(""))
            }
        }
    }

    /// The same value in an inventory row, or `None` when the inventory does not hold it. For an app
    /// in a cluster, the row is the app as its cluster shows it.
    #[must_use]
    pub fn observed(&self, row: &Value) -> Option<Value> {
        let raw = &row["properties"];
        match self {
            Self::Tag { name, .. } => Some(find_tag(&row["tags"], name)),
            Self::Setting { pointer: IDENTITY, absent, .. } => {
                Some(row.as_object()?.get("identity_type").unwrap_or(absent).clone())
            }
            Self::Setting { part: "", pointer, absent, .. } => {
                raw.as_object()?;
                let known = row.pointer(pointer).filter(|value| !value.is_null());
                Some(known.unwrap_or(absent).clone())
            }
            Self::Setting { part, pointer, .. } => part_setting(raw, part, pointer),
            Self::PublicNetwork { pointer, .. } => {
                raw.as_object()?;
                Some(network_access(row, pointer))
            }
            Self::OpenPort { port } => open_port::rules(&raw["securityRules"], *port),
            Self::WafRules { against, .. } => waf_rules::state(raw, against),
            Self::AppSize => app_size::state(raw),
            Self::Redundancy(copies) => copies.state(row),
            Self::SpareDisk => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
                spare_disk::state(row, i64::try_from(now.as_secs()).ok()?)
            }
            Self::NetworkRule { name, wanted } => network_rule::state(&raw["securityRules"], name, wanted.as_ref()),
            Self::RoleGrant { assignment } => {
                let all = row[ROLES_OF_THE_SUBSCRIPTION].as_array()?;
                Some(role_grant::state(all, assignment, raw["principalId"].as_str()?))
            }
            Self::WafGateway { .. } => waf_gateway::state(raw),
            Self::Diagnostics { audited, .. } => {
                let seen = &raw["fdaiObservedSettings"];
                let names = seen["diagnostic_settings"].as_array()?.iter().filter_map(|one| one["name"].as_str());
                let audit = if *audited { Some(seen["audit_enabled"].as_bool()?) } else { None };
                Some(diagnostics::state(names, audit))
            }
            Self::Capacity { .. } => {
                // Azure shows the new count at once, even when it could not add the instance.
                let failed = raw["provisioningState"] == "Failed";
                Some(if failed { Value::Null } else { row.pointer("/sku/capacity")?.clone() })
            }
            Self::Replicas { .. } => replicas(raw),
            Self::Revision { .. } => revision::state(raw),
            Self::Power { .. } => {
                let code = raw.pointer("/extended/instanceView/powerState/code")?.as_str()?;
                Some(json!(code.trim_start_matches("PowerState/")))
            }
            Self::Failover => zones(raw),
            Self::Rollout { .. } | Self::Copies { .. } | Self::AppVersion { .. } if !row["spec"].is_object() => None,
            Self::AppVersion { .. } => Some(app_version::seen(row)),
            Self::Rollout { since } => Some(if workload::has_rolled_out(row) {
                workload::restart_state(row, *since)
            } else {
                Value::Null
            }),
            Self::Copies { .. } => Some(workload::running_copies(row)),
            Self::Task { .. } | Self::Restart { .. } | Self::Reboot { .. } => None,
        }
    }

    /// A value as a person reads it. The value of most changes is already short.
    #[must_use]
    pub fn in_words(&self, value: &Value) -> Value {
        match self {
            Self::WafRules { against, .. } => json!(waf_rules::in_words(value, against)),
            Self::WafGateway { .. } => match value["gateway"]["subnet"].as_str() {
                Some(subnet) => json!(format!("one in the new subnet {subnet}, closed to the internet")),
                None => json!("none"),
            },
            Self::Revision { to } => json!(revision::in_words(value, to)),
            Self::AppVersion { .. } => json!(app_version::in_words(value)),
            Self::AppSize => json!(app_size::in_words(value)),
            Self::Redundancy(copies) => copies.in_words(value),
            Self::SpareDisk => json!(spare_disk::in_words(value)),
            Self::NetworkRule { .. } => json!(network_rule::in_words(value)),
            Self::RoleGrant { .. } => json!(role_grant::in_words(value)),
            Self::Diagnostics { workspace, .. } => json!(diagnostics::in_words(value, workspace)),
            _ => value.clone(),
        }
    }

    /// Whether the inventory has the setting that the rule judges. A setting of a part of a
    /// resource is read separately, and that read can fail. A long list of rules can be cut.
    #[must_use]
    pub fn is_in(&self, row: &Value) -> bool {
        match self {
            Self::Setting { part, .. } if !part.is_empty() => {
                let seen = &row["properties"]["fdaiObservedSettings"];
                match *part {
                    TLS_ONLY => seen["ssl_enforcement"].is_string(),
                    ENCRYPTION => seen["tde_enabled"].is_boolean(),
                    _ => seen["blob_soft_delete_enabled"].is_boolean(),
                }
            }
            Self::OpenPort { .. } | Self::NetworkRule { .. } => row["properties"]["securityRules"].is_array(),
            Self::Diagnostics { audited, .. } => {
                let seen = &row["properties"]["fdaiObservedSettings"];
                seen["diagnostic_settings"].is_array() && (!audited || seen["audit_enabled"].is_boolean())
            }
            _ => true,
        }
    }
}

/// What Azure uses when a container app does not say how many replicas it may have.
const DEFAULT_MAX_REPLICAS: i64 = 10;

/// How many replicas a container app keeps at least and at most.
#[must_use]
pub fn replicas(properties: &Value) -> Option<Value> {
    let template = properties.get("template").filter(|template| template.is_object())?;
    let scale = &template["scale"];
    Some(json!({
        "min": scale["minReplicas"].as_i64().unwrap_or(0),
        "max": scale["maxReplicas"].as_i64().unwrap_or(DEFAULT_MAX_REPLICAS),
    }))
}

/// Whether every running replica started after `since`, from their start times. `Null` means that
/// none is running.
#[must_use]
pub fn restarted(started_s: &[i64], since: i64) -> Value {
    match started_s.iter().min() {
        None => Value::Null,
        Some(oldest) if *oldest > since => json!(RESTARTED),
        Some(_) => json!("running_since_before_the_request"),
    }
}

/// A setting of a part of a resource, which the inventory reads separately.
fn part_setting(raw: &Value, part: &str, pointer: &str) -> Option<Value> {
    let seen = &raw["fdaiObservedSettings"];
    if part == TLS_ONLY {
        let on = seen["ssl_enforcement"].as_str()? == "enabled";
        return Some(json!(if on { "on" } else { "off" }));
    }
    if part == ENCRYPTION {
        return Some(json!(if seen["tde_enabled"].as_bool()? { "Enabled" } else { "Disabled" }));
    }
    if pointer.ends_with("/isVersioningEnabled") {
        return seen["blob_versioning_enabled"].as_bool().map(Value::Bool);
    }
    if !seen["blob_soft_delete_enabled"].as_bool()? {
        return Some(json!({"enabled": false}));
    }
    Some(json!({"enabled": true, "days": seen["blob_soft_delete_days"].as_i64()?}))
}

/// The value of a tag. Azure compares tag names without case.
#[must_use]
pub fn find_tag(tags: &Value, name: &str) -> Value {
    tags.as_object()
        .and_then(|tags| tags.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)))
        .map_or(Value::Null, |(_, value)| value.clone())
}

/// The zones of a PostgreSQL server whose standby is healthy.
#[must_use]
pub fn zones(properties: &Value) -> Option<Value> {
    let standby = &properties["highAvailability"];
    (standby["state"] == "Healthy").then(|| {
        json!({
            "primary": properties["availabilityZone"],
            "standby": standby["standbyAvailabilityZone"],
        })
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn path(kind: &str) -> String {
        let kind = kind.replace("servers/databases", "servers/main/databases");
        format!("scope-1/resource-group/rg/providers/{kind}/name-1")
    }

    fn planned(action: &str, kind: &str, parameters: Value) -> Change {
        plan(action, &path(kind), &parameters).expect("valid").expect("known")
    }

    #[test]
    fn a_person_can_ask_only_for_what_the_executor_can_do() {
        let at = |kind: &str| format!("scope-1/resource-group/rg/providers/{kind}/one");
        let vm = at("microsoft.compute/virtualmachines");
        assert_eq!(requestable(&vm), ["remediate.assign-identity", "ops.start-vm", "ops.deallocate-vm", RESTART]);
        let scale_set = at("microsoft.compute/virtualmachinescalesets");
        assert_eq!(requestable(&scale_set), ["ops.scale-out", "ops.scale-in"]);
        let app = at(CONTAINER_APP);
        assert_eq!(requestable(&app), ["remediate.right-size", "ops.scale-out", "ops.scale-in", RESTART]);
        for unknown in ["service-health:scope-1:x", "scope-1", "", &vm.replace("scope-1", "/subscriptions/1")] {
            assert!(requestable(unknown).is_empty(), "{unknown}");
        }
    }

    /// The rule catalog and the provider types meet only here, so both sides are compared.
    #[test]
    fn every_rule_type_that_the_executor_can_change_is_known_by_its_catalog_name() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let file = format!("{root}/rule-catalog/vocabulary/resource-types.yaml");
        let text = std::fs::read_to_string(file).expect("vocabulary");
        let (mut id, mut catalog) = ("", Vec::new());
        for line in text.lines().map(str::trim) {
            id = line.strip_prefix("- id: ").unwrap_or(id);
            if let Some(kind) = line.strip_prefix("azure_arm_type: ") {
                catalog.push((id, kind.to_ascii_lowercase()));
            }
        }
        assert!(catalog.len() > 50, "{}", catalog.len());
        for (name, kind) in RULE_TYPES {
            assert!(catalog.contains(&(*name, (*kind).to_string())), "{name}");
        }
        let given = json!({"min_tls_version": "TLS1_2", "blocked_port": 22, "in_transit": true,
            "retention_days": 7, "min_retention_days": 7, "workspace": path(diagnostics::WORKSPACES)});
        for (name, kind) in &catalog {
            for action in EXECUTABLE_ACTIONS {
                let mut given = given.clone();
                given[role_grant::ASSIGNMENT] = example_role()[role_grant::ASSIGNMENT].clone();
                let possible = matches!(plan(action, &any_path(kind), &given), Ok(Some(_)));
                assert_eq!(carries_out(action, name, &given), possible, "{action} {name}");
            }
        }
    }

    #[test]
    fn the_type_comes_from_the_last_provider_in_the_path() {
        assert_eq!(azure_type(&path("Microsoft.Compute/virtualMachines")), VM);
        let nested = "s/resource-group/rg/providers/microsoft.sql/servers/a/databases/b";
        assert_eq!(azure_type(nested), "microsoft.sql/servers/databases");
        assert_eq!(azure_type("scope-1/resource-group/rg"), "");
    }

    #[test]
    fn an_undo_proves_only_the_same_kind_of_change() {
        let kind = |action: &str, kind: &str| {
            planned(action, kind, json!({"tag_name": "owner", "tag_value": "team"}))
                .undo_kind(&path(kind))
        };
        assert_eq!(kind("remediate.tag-add", VM), kind("remediate.tag-add", STORAGE));
        assert_ne!(kind("ops.scale-out", SCALE_SET), kind("ops.scale-in", SCALE_SET));
        assert_ne!(kind("ops.scale-out", SCALE_SET), kind("ops.scale-out", APP_PLAN));
        // The drill takes one instance away, exactly like the action that saves cost.
        assert_eq!(kind("tool.run-chaos-experiment", SCALE_SET), kind("ops.scale-in", SCALE_SET));
        assert_ne!(kind("ops.start-vm", VM), kind("ops.deallocate-vm", VM));
        assert_ne!(kind("remediate.disable-public-access", STORAGE), kind("remediate.enable-rbac", STORAGE));
    }

    #[test]
    fn every_listed_action_has_a_change_and_others_have_none() {
        let parameters = json!({
            "tag_name": "owner", "tag_value": "team", "min_tls_version": "TLS1_2",
            "retention_days": 30, "min_retention_days": 7, "in_transit": true, "blocked_port": 22,
            "requested_at_s": 1, "cves": ["CVE-2026-142748"], "effect": "log",
            "servers": [path(VM)], "revision": "name-1--a", "workspace": path(diagnostics::WORKSPACES),
            "assignment": "00000000-0000-0000-0000-000000000001", "rule_name": "x",
            "rule": example_parameters(UPSERT_RULE, "")["rule"],
        });
        let artifact = format!("python-task:check@1#{}", "a".repeat(64));
        let task = json!({
            "artifact_ref": artifact, "run_id": "run-12345678", "target_resource_ref": path(VM),
        });
        let app = format!("{}/namespaces/shop/deployments/web", path("microsoft.containerservice/managedclusters"));
        assert!(matches!(plan(python_task::ACTION, &path(VM), &task), Ok(Some(Change::Task { .. }))));
        assert!(plan(python_task::ACTION, "another", &task).is_ok_and(|change| change.is_none()));
        assert!(plan(python_task::ACTION, &path(VM), &json!({})).is_err());
        for action in EXECUTABLE_ACTIONS.iter().filter(|action| **action != python_task::ACTION) {
            let known = [STORAGE, VAULT, POSTGRES, VM, SCALE_SET, APP_PLAN, SQL_DATABASE, NSG, CONTAINER_APP, WAF_POLICY, NETWORK, DISK, MANAGED_IDENTITY, diagnostics::WORKSPACES]
                .iter()
                .any(|kind| matches!(plan(action, &path(kind), &parameters), Ok(Some(_))))
                // The way back of a cluster is a change of an app in it.
                || plan(action, &app, &json!({"revision": "web-5d9c7"})).is_ok_and(|change| change.is_some());
            assert!(known, "{action}");
        }
        assert_eq!(plan("remediate.rotate-secret", &path(VAULT), &parameters), Ok(None));
        // Without a workspace the logs have no place to go.
        assert_eq!(plan(diagnostics::ENABLE, &path(VAULT), &Value::Null), Ok(None));
        assert_eq!(plan("ops.start-vm", &path(STORAGE), &parameters), Ok(None));
    }

    #[test]
    fn a_change_without_a_way_back_says_so_and_a_role_needs_a_name() {
        let purge = planned("remediate.enable-purge-protection", VAULT, Value::Null);
        assert!(purge.is_forward_only() && purge.undo_kind(&path(VAULT)).is_none());
        assert!(purge.leaves_a_trace() && !purge.must_not_repeat(), "the inventory shows it, and twice is once");
        assert_eq!(purge.goal(&json!(false)), Ok(Some(json!(true))));
        assert_eq!(purge.goal(&json!(true)), Ok(None));
        assert_eq!(plan(NARROW_ROLE, &path(MANAGED_IDENTITY), &Value::Null), Ok(None), "a person has to choose");
        let disk = planned(REMOVE, DISK, Value::Null);
        assert_eq!(disk.when_gone(), Some(json!({"exists": false})));
        assert!(purge.when_gone().is_none());
        assert!(Change::shows(&json!({"exists": true}), &json!({"exists": true, "_config": 1})), "a note is no state");
    }

    #[test]
    fn a_gateway_stands_only_before_machines_of_the_same_subscription() {
        let deploy = |servers: Value| {
            plan(DEPLOY, &path(NETWORK), &json!({"cves": ["CVE-2026-105519"], "effect": "block", "servers": servers}))
        };
        assert!(deploy(json!([path(VM), path(VM)])).is_ok_and(|change| {
            matches!(change, Some(Change::WafGateway { servers, .. }) if servers.len() == 1)
        }));
        for wrong in [json!([]), json!(["10.0.0.4"]), json!([path(STORAGE)]), json!([path(VM).replace("scope-1", "scope-2")])] {
            assert_eq!(deploy(wrong), Err("servers_missing_or_invalid"));
        }
        // Neither can be asked for without the values that chat works out.
        assert!(requestable(&path(NETWORK)).is_empty() && requestable(&path(WAF_POLICY)).is_empty());
        for (action, kind) in [(DEPLOY, NETWORK), (waf_rules::ADD, WAF_POLICY), (ROLLBACK, CONTAINER_APP)] {
            let example = example_parameters(action, &path(kind));
            assert!(matches!(plan(action, &path(kind), &example), Ok(Some(_))), "{action}");
        }
    }

    #[test]
    fn an_undo_takes_away_only_what_the_firewall_change_brought() {
        let rules = planned(waf_rules::ADD, WAF_POLICY, json!({"cves": ["CVE-2026-105519"], "effect": "log"}));
        let before = json!({"CVE2026105519": null, "_taken": [3]});
        assert_eq!(rules.restored(&before), json!({"CVE2026105519": null}));
        let gateway = planned(DEPLOY, NETWORK, example_parameters(DEPLOY, &path(NETWORK)));
        assert_eq!(gateway.restored(&json!({"gateway": null, "_used": []})), json!({"gateway": null}));
        assert!(gateway.is_partly_done(&json!({"gateway": {"subnet": null}})) && !gateway.changes_at_once());
        assert!(!gateway.is_partly_done(&json!({"gateway": null})) && !rules.is_partly_done(&before));
    }

    #[test]
    fn an_app_in_a_cluster_can_restart_and_change_its_copies_and_nothing_else() {
        let app = |space: &str| format!("scope-0/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks/namespaces/{space}/deployments/web");
        assert_eq!(requestable(&app("shop")), ["ops.scale-out", "ops.scale-in", RESTART]);
        assert!(requestable(&app("kube-system")).is_empty(), "the cluster itself stays as it is");
        assert_eq!(plan("remediate.tag-add", &app("shop"), &json!({"tag_name": "a", "tag_value": "b"})), Ok(None));

        let goal = |action: &str, count: Value, now: Value| {
            let change = plan(action, &app("shop"), &json!({"replica_count": count}))?.expect("change");
            change.goal(&now)
        };
        let now = json!({"replicas": 3, "autoscaler": null});
        assert_eq!(goal("ops.scale-out", Value::Null, now.clone()), Ok(Some(json!({"replicas": 4}))));
        assert_eq!(goal("ops.scale-out", json!(6), now.clone()), Ok(Some(json!({"replicas": 6}))));
        assert_eq!(goal("ops.scale-out", json!(3), now.clone()), Ok(None));
        assert_eq!(goal("ops.scale-out", json!(2), now.clone()), Err("the_replica_count_is_already_past_the_goal"));
        assert_eq!(goal("ops.scale-in", json!(1), now), Ok(Some(json!({"replicas": 1}))));
        assert_eq!(goal("ops.scale-in", Value::Null, json!({"replicas": 1})), Err("the_last_instance_must_stay"));
        assert_eq!(goal("ops.scale-out", Value::Null, json!({"replicas": 3, "autoscaler": "web"})), Err("an_autoscaler_decides_the_replica_count"));
        for bad in [json!(0), json!(101), json!("3"), json!(2.5)] {
            assert_eq!(goal("ops.scale-out", bad, json!({"replicas": 3})), Err("replica_count_invalid"));
        }

        let restart = plan(RESTART, &app("shop"), &json!({"requested_at_s": 100})).expect("plan").expect("change");
        assert!(restart.is_forward_only() && restart.leaves_a_trace() && restart.undo_kind(&app("shop")).is_none());
        let seen = |note: &str, run: i64| {
            let row = json!({"spec": {"replicas": 2, "template": {"metadata": {"annotations": {workload::RESTART_NOTE: note}}}},
                "status": {"replicas": 2, "updatedReplicas": 2, "availableReplicas": run}});
            restart.observed(&row)
        };
        assert_eq!((seen("100", 2), seen("100", 1), seen("99", 2)),
            (Some(json!(RESTARTED)), Some(Value::Null), Some(json!("running_since_before_the_request"))));
        assert_eq!(restart.observed(&Value::Null), None, "a cluster that nobody could read says nothing");
        assert_eq!(restart.goal(&json!(PAUSED)), Err("the_rollout_is_paused"));
    }

    #[test]
    fn an_observer_without_the_earlier_versions_does_not_rule_out_a_way_back() {
        let back = Change::Revision { to: String::from("web--0000001") };
        let serves = |name: &str| json!({"version": revision::version_of(name), "revision": name});
        assert_eq!(back.outlook(&serves("web--0000002")), Ok(true));
        assert_eq!(back.outlook(&serves("web--0000001")), Ok(false));
        let mut read = serves("web--0000002");
        read["target_ready"] = json!(false);
        assert_eq!(back.outlook(&read), Err("the_revision_is_gone_or_never_worked"));

        let app = Change::AppVersion { to: String::from("web-7c47b8c6d9") };
        assert_eq!(app.outlook(&json!({"version": "a", "images": []})), Ok(true));
        assert_eq!(app.outlook(&json!({"version": "a", "target": null})), Err("the_version_is_gone"));
    }

    #[test]
    fn a_tag_change_needs_a_valid_name_and_value() {
        let make = |name: &str, value: &str| {
            plan("remediate.tag-add", "x", &json!({"tag_name": name, "tag_value": value}))
        };
        assert!(make("environment", "unassigned").is_ok());
        for (name, value) in [("", "x"), ("environment", ""), ("bad<name", "x"), ("FDAI-drill", "allowed")] {
            assert!(make(name, value).is_err(), "{name}");
        }
    }

    #[test]
    fn a_better_value_stays_and_a_worse_one_changes() {
        let tls = planned("remediate.set-tls-policy", STORAGE, json!({"min_tls_version": "TLS1_2"}));
        assert_eq!(tls.goal(&json!("TLS1_0")), Ok(Some(json!("TLS1_2"))));
        assert_eq!(tls.goal(&json!("TLS1_3")), Ok(None));
        assert!(tls.is_forward_only() && tls.undo_kind(&path(STORAGE)).is_none(), "Azure refuses the old versions");
        let https = planned("remediate.set-tls-policy", STORAGE, json!({"https_only": true}));
        assert!(!https.is_forward_only() && https.undo_kind(&path(STORAGE)).is_some());
        let keep = planned("remediate.enable-backup-protection", STORAGE, json!({"retention_days": 14}));
        assert_eq!(keep.goal(&json!({"enabled": true, "days": 30})), Ok(None));
        let goal = keep.goal(&json!({"enabled": false, "days": 30})).expect("goal").expect("change");
        assert!(Change::shows(&json!({"enabled": true, "days": 14, "other": 1}), &goal));
        let tag = planned("remediate.tag-add", VM, json!({"tag_name": "a", "tag_value": "b"}));
        assert_eq!(tag.goal(&json!("someone else's value")), Ok(None));
    }

    #[test]
    fn a_public_endpoint_closes_only_when_callers_have_a_private_one() {
        for kind in [STORAGE, SQL_SERVER, POSTGRES, REDIS, COSMOS, REGISTRY] {
            let close = planned("remediate.restrict-network-access", kind, Value::Null);
            let pointer = match &close {
                Change::PublicNetwork { pointer, .. } => *pointer,
                _ => "",
            };
            assert!(!pointer.is_empty(), "{kind}");
            let row = |access: Value, status: &str| {
                let network = json!({"publicNetworkAccess": access.clone()});
                json!({"properties": {
                    "publicNetworkAccess": access, "network": network,
                    "privateEndpointConnections": [{"properties":
                        {"privateLinkServiceConnectionState": {"status": status}}}],
                }})
            };
            let seen = |access: Value, status: &str| {
                close.observed(&row(access, status)).expect("observed")
            };
            let open = seen(json!("Enabled"), "Approved");
            assert_eq!(open, network_access(&row(json!("Enabled"), "Approved"), pointer));
            let goal = close.goal(&open).expect("goal").expect("change");
            assert!(Change::shows(&seen(json!("Disabled"), "Approved"), &goal));
            assert_eq!(close.restored(&open), json!({"publicNetworkAccess": "Enabled"}));
            assert!(close.goal(&seen(Value::Null, "Approved")).expect("goal").is_some(), "default");
            assert!(close.goal(&seen(json!("Enabled"), "Pending")).is_err(), "nobody could connect");
            for done in ["Disabled", "SecuredByPerimeter"] {
                assert_eq!(close.goal(&seen(json!(done), "Pending")), Ok(None));
            }
            assert_eq!(close.observed(&json!({"tags": {}})), None, "a shortened row proves nothing");
        }
        assert_eq!(plan("remediate.restrict-network-access", &path(VM), &Value::Null), Ok(None));
    }

    #[test]
    fn an_open_port_closes_and_only_the_changed_rules_come_back() {
        let bad = [json!({}), json!({"blocked_port": 0}), json!({"blocked_port": 70000})];
        for parameters in bad {
            assert!(plan("remediate.restrict-network-access", &path(NSG), &parameters).is_err());
        }
        let close = planned("remediate.restrict-network-access", NSG, json!({"blocked_port": 3389}));
        let rule = |name: &str, port: &str| {
            json!({"name": name, "properties": {
                "direction": "Inbound", "access": "Allow", "protocol": "*",
                "sourceAddressPrefix": "*", "destinationPortRange": port,
            }})
        };
        let row = json!({"properties": {"securityRules": [rule("rdp", "3389"), rule("web", "443")]}});
        assert!(close.is_in(&row));
        let before = close.observed(&row).expect("rules");
        let goal = close.goal(&before).expect("goal").expect("change");
        assert_eq!(goal.as_object().map(|rules| rules.len()), Some(1));
        let back = json!({"rdp": {"sourceAddressPrefix": "*", "destinationPortRange": "3389"}});
        assert_eq!(close.restored(&before), back);
        let cut = json!({"properties": {}, "tags": {}});
        assert_eq!((close.observed(&cut), close.is_in(&cut)), (None, false));
    }

    #[test]
    fn a_machine_keeps_the_identity_that_it_has() {
        let assign = planned("remediate.assign-identity", VM, Value::Null);
        let goal = Ok(Some(json!("SystemAssigned")));
        assert_eq!(assign.goal(&assign.observed(&json!({"properties": {}})).expect("none")), goal);
        for known in ["UserAssigned", "SystemAssigned", "SystemAssigned, UserAssigned"] {
            let seen = assign.observed(&json!({"identity_type": known})).expect("identity");
            assert_eq!(assign.goal(&seen), Ok(None), "{known}");
        }
        assert_eq!(assign.observed(&Value::Null), None, "no row proves nothing");
    }

    #[test]
    fn encryption_turns_on_and_the_inventory_shows_it() {
        let seen = |settings: Value| json!({"properties": {"fdaiObservedSettings": settings}});
        let transport =
            planned("remediate.enable-encryption", POSTGRES, json!({"in_transit": true}));
        let database = planned("remediate.enable-tde", SQL_DATABASE, Value::Null);
        for (change, off, on) in [
            (&transport, json!({"ssl_enforcement": "disabled"}), json!({"ssl_enforcement": "enabled"})),
            (&database, json!({"tde_enabled": false}), json!({"tde_enabled": true})),
        ] {
            let before = change.observed(&seen(off)).expect("off");
            let goal = change.goal(&before).expect("goal").expect("change");
            let after = change.observed(&seen(on.clone())).expect("on");
            assert_eq!(after, goal);
            assert_eq!(change.goal(&after), Ok(None));
            assert_eq!(change.restored(&before), before);
            assert!(change.is_in(&seen(on)));
            // The separate read failed.
            assert_eq!(change.observed(&seen(json!({}))), None);
            assert!(!change.is_in(&seen(json!({"blob_soft_delete_enabled": true}))));
        }
        // The rule about encryption at rest has the same action and must not change the transport.
        assert_eq!(plan("remediate.enable-encryption", &path(POSTGRES), &Value::Null), Ok(None));
    }

    #[test]
    fn capacity_moves_one_step_and_never_to_zero() {
        let less = planned("ops.scale-in", SCALE_SET, Value::Null);
        assert_eq!(less.goal(&json!(3)), Ok(Some(json!(2))));
        assert!(less.goal(&json!(1)).is_err());
        assert!(less.goal(&Value::Null).is_err());
        let more = planned("ops.scale-out", APP_PLAN, Value::Null);
        assert_eq!(more.goal(&json!(1)), Ok(Some(json!(2))));
    }

    #[test]
    fn a_container_app_keeps_at_least_one_replica_and_its_limits() {
        let row = |scale: Value| json!({"properties": {"template": {"scale": scale}}});
        let more = planned("ops.scale-out", CONTAINER_APP, Value::Null);
        let less = planned("ops.scale-in", CONTAINER_APP, Value::Null);
        let known = more.observed(&row(json!({"minReplicas": 2, "maxReplicas": 2}))).expect("scale");
        assert_eq!(more.goal(&known), Ok(Some(json!({"min": 3, "max": 3}))), "the limit grows with it");
        assert_eq!(less.goal(&known), Ok(Some(json!({"min": 1, "max": 2}))));
        assert_eq!(less.goal(&json!({"min": 1, "max": 2})), Err("the_last_instance_must_stay"));
        assert_eq!(more.observed(&row(Value::Null)), Some(json!({"min": 0, "max": 10})), "Azure's own default");
        assert_eq!(more.observed(&json!({"properties": {}})), None, "a shortened row proves nothing");
        assert_eq!(more.restored(&known), known);
    }

    #[test]
    fn a_restart_ends_when_every_replica_is_newer_than_the_request() {
        let ask = dated(RESTART, &json!({"requested_at_s": 5}), 100);
        let restart = planned(RESTART, CONTAINER_APP, ask);
        assert_eq!(restart, Change::Restart { since: 100 }, "nobody can name an earlier time");
        assert!(plan(RESTART, &path(CONTAINER_APP), &json!({})).is_err());
        let goal = restart.goal(&restarted(&[90, 120], 100)).expect("goal").expect("change");
        assert!(Change::shows(&restarted(&[101, 120], 100), &goal));
        assert_eq!(restart.goal(&restarted(&[101], 100)), Ok(None), "somebody else restarted it since");
        assert_eq!(restart.goal(&restarted(&[], 100)), Err("no_replica_is_running"));
        assert!(restart.must_not_repeat() && restart.undo_kind("x").is_none() && !restart.leaves_a_trace());
        assert_eq!(dated("ops.scale-out", &Value::Null, 100), Value::Null);
    }

    #[test]
    fn a_machine_and_a_web_app_restart_only_while_they_run_and_only_for_a_person() {
        for kind in [VM, WEB_APP] {
            assert!(plan(RESTART, &path(kind), &json!({})).is_err(), "a rule gives no time");
            let restart = planned(RESTART, kind, dated(RESTART, &Value::Null, 100));
            assert_eq!(restart.goal(&json!("running")), Ok(Some(json!(RESTARTED))));
            for off in [json!("deallocated"), json!("Stopped"), Value::Null] {
                assert!(restart.goal(&off).is_err(), "{off}");
            }
            assert!(restart.must_not_repeat() && restart.undo_kind("x").is_none() && !restart.leaves_a_trace());
        }
    }

    #[test]
    fn a_failover_needs_a_healthy_standby_in_another_zone_and_undoes_itself() {
        let failover = planned("ops.failover-primary", POSTGRES, Value::Null);
        let server = |state: &str, zone: &str, standby: &str| {
            json!({"properties": {"availabilityZone": zone, "highAvailability":
                {"state": state, "standbyAvailabilityZone": standby}}})
        };
        let before = failover.observed(&server("Healthy", "1", "2")).expect("zones");
        let after = failover.goal(&before).expect("goal").expect("change");
        assert_eq!(after, json!({"primary": "2", "standby": "1"}));
        assert_eq!(failover.goal(&after), Ok(Some(before)));
        assert_eq!(failover.observed(&server("FailingOver", "1", "2")), None);
        let same = failover.observed(&server("Healthy", "1", "1")).expect("zones");
        assert!(failover.goal(&same).is_err());
    }

    #[test]
    fn the_inventory_shows_the_same_values() {
        let row = json!({
            "tags": {"Owner": "team"}, "sku": {"capacity": 2},
            "properties": {"minimumTlsVersion": "TLS1_2", "extended":
                {"instanceView": {"powerState": {"code": "PowerState/running"}}}},
        });
        let owner = planned("remediate.tag-add", VM, json!({"tag_name": "owner", "tag_value": "x"}));
        assert_eq!(owner.observed(&row), Some(json!("team")));
        assert_eq!(planned("ops.start-vm", VM, Value::Null).observed(&row), Some(json!("running")));
        assert_eq!(planned("ops.scale-out", SCALE_SET, Value::Null).observed(&row), Some(json!(2)));
        let public = planned("remediate.disable-public-access", STORAGE, Value::Null);
        assert_eq!(public.observed(&row), Some(json!(true)), "Azure's own default");
        assert_eq!(public.observed(&json!({"tags": {}})), None, "a shortened row proves nothing");
        let versions =
            planned("remediate.enable-backup-protection", STORAGE, json!({"versioning": true}));
        assert_eq!(versions.observed(&row), None);
        let keep = planned("remediate.enable-backup-protection", STORAGE, json!({"retention_days": 14}));
        let blobs = |settings: Value| json!({"properties": {"fdaiObservedSettings": settings}});
        let on = blobs(json!({"blob_versioning_enabled": true, "blob_soft_delete_enabled": true}));
        assert_eq!(versions.observed(&on), Some(json!(true)));
        assert_eq!(keep.observed(&on), None, "the number of days is not known");
        let days = blobs(json!({"blob_soft_delete_enabled": true, "blob_soft_delete_days": 14}));
        assert_eq!(keep.observed(&days), Some(json!({"enabled": true, "days": 14})));
        let off = blobs(json!({"blob_soft_delete_enabled": false}));
        assert_eq!(keep.observed(&off), Some(json!({"enabled": false})));
        for before in [json!({"enabled": false, "allowPermanentDelete": false}), json!({"enabled": false, "days": 7})] {
            assert_eq!(keep.restored(&before), before, "Azure gets everything back");
            assert!(Change::shows(&keep.observed(&off).expect("seen"), &keep.shown_when_restored(&before)));
        }
        let week = json!({"enabled": true, "days": 7, "allowPermanentDelete": true});
        assert_eq!(keep.shown_when_restored(&week), json!({"enabled": true, "days": 7}));
    }
}
