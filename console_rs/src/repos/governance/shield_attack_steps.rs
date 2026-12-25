//! Turns stored links into the steps an attacker can take inside a subscription.
//!
//! A stored link runs from the resource that holds a reference to the resource it names. A network
//! interface names its public IP, and a role assignment names the identity that holds it, so an
//! attacker walks both of these links backwards. This module gives every link its attack direction,
//! leaves out links that give no access, and lets a role assignment reach only the resources whose
//! data or keys its permissions open.

use fdai_contracts::subscription_security::{SecurityNode, SecurityRelation};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::activity_log_rules::{
    CONTRIBUTOR_ROLE_DEF_GUID, OWNER_ROLE_DEF_GUID, RBAC_ADMIN_ROLE_DEF_GUID,
    USER_ACCESS_ADMIN_ROLE_DEF_GUID,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::cross_subscription_graph::CrossSubEdge;
use super::document_causal_distiller::map_ontology_link_to_security_relation;
use super::public_exposure::is_private_environment;
use super::shield_live_evaluator::is_identity_binding;

/// Resources named per role assignment. A broad role can open every store of a subscription; each
/// further one repeats the same cause and would use up the path search for other causes.
const MAX_OPENED_PER_ROLE: usize = 10;

const ROLE_ASSIGNMENT: &str = "authorization.role-assignment";
const GRANT_ROLES: &str = "microsoft.authorization/roleassignments/write";

/// Resource types that run code an attacker can take over, together with the identity they carry.
/// Other resources use an identity only for their own service, such as a gateway that reads its
/// certificate or a storage account that reads its encryption key.
const CODE_HOSTS: &[&str] = &[
    "compute.vm",
    "compute.vm-scale-set",
    "compute.container-app",
    "compute.container-app-job",
    "compute.function",
    "compute.web-app",
    "compute.app-slot",
    "compute.batch-account",
    "kubernetes-cluster",
    "kubernetes-node-pool",
    "workflow.logic-app",
    "automation-account",
    "ml-workspace",
    "analytics.workspace",
    "managed-sre-agent",
];

pub(super) fn runs_code(resource_type: &str) -> bool {
    CODE_HOSTS.contains(&resource_type)
}

/// The ARM `properties` of a stored resource, which sit two levels down.
fn arm_properties(props: &Value) -> Option<&Value> {
    props.pointer("/properties/properties").filter(|p| p.is_object())
}

fn lower(value: &Value) -> Option<String> {
    value.as_str().map(|s| s.trim().to_ascii_lowercase())
}

/// Whether a load balancer or gateway has only private addresses. `None` when it is not known.
pub(super) fn has_only_private_frontends(props: &Value) -> Option<bool> {
    let arm = arm_properties(props)?;
    // API Management has no frontend list. It is private inside a network or with access disabled.
    if let Some(network) = lower(&arm["virtualNetworkType"]) {
        return Some(network == "internal" || lower(&arm["publicNetworkAccess"]).as_deref() == Some("disabled"));
    }
    let frontends = arm
        .get("frontendIPConfigurations")?
        .as_array()
        .filter(|f| !f.is_empty())?;
    Some(!frontends.iter().any(|f| {
        ["publicIPAddress", "publicIPPrefix"]
            .iter()
            .any(|key| f["properties"][key].is_object() || f[key].is_object())
    }))
}

/// Whether a network security group lets any internet address in. `None` without its rules.
fn admits_internet(nsg: &Value) -> Option<bool> {
    let texts = |rule: &Value, one: &str, many: &str| -> Vec<String> {
        lower(&rule[one])
            .into_iter()
            .chain(rule[many].as_array().into_iter().flatten().filter_map(lower))
            .collect()
    };
    let mut rules: Vec<(i64, bool, &Value)> = nsg["securityRules"]
        .as_array()?
        .iter()
        .map(|rule| &rule["properties"])
        .filter(|rule| lower(&rule["direction"]).as_deref() == Some("inbound"))
        .map(|rule| {
            let allows = lower(&rule["access"]).as_deref() == Some("allow");
            (rule["priority"].as_i64().unwrap_or(i64::MAX), allows, rule)
        })
        .collect();
    rules.sort_by_key(|(priority, ..)| *priority);
    for (_, allows, rule) in rules {
        let sources = texts(rule, "sourceAddressPrefix", "sourceAddressPrefixes");
        let from_anywhere = sources
            .iter()
            .any(|s| matches!(s.as_str(), "*" | "any" | "internet" | "0.0.0.0/0" | "::/0"));
        // Anyone can rent an address in the cloud, but blocking those leaves the others.
        if allows && (from_anywhere || sources.iter().any(|s| s.starts_with("azurecloud"))) {
            return Some(true);
        }
        if allows || !from_anywhere {
            continue;
        }
        let every = |one: &str, many: &str, all: &[&str]| {
            texts(rule, one, many).iter().any(|s| all.contains(&s.as_str()))
        };
        if every("destinationPortRange", "destinationPortRanges", &["*", "0-65535"])
            && every("protocol", "", &["*"])
            && every("destinationAddressPrefix", "destinationAddressPrefixes", &["*", "0.0.0.0/0"])
        {
            return Some(false);
        }
    }
    // The default rules of Azure deny what no rule allows.
    Some(false)
}

/// Whether an operation matches a role action, in which `*` stands for any text.
fn action_matches(action: &str, operation: &str) -> bool {
    let mut parts = action.split('*');
    let Some(mut rest) = operation.strip_prefix(parts.next().unwrap_or("")) else {
        return false;
    };
    let Some(last) = parts.next_back() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// What a role permits, in lower case.
#[derive(Clone, Debug, Default)]
struct Permissions {
    actions: Vec<String>,
    not_actions: Vec<String>,
    data_actions: Vec<String>,
    not_data_actions: Vec<String>,
}

impl Permissions {
    /// The privileged built-in roles have fixed IDs in every tenant.
    fn of_builtin(definition: &str) -> Option<(&'static str, Self)> {
        let list = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect();
        let (name, actions, not_actions): (_, &[&str], &[&str]) = match definition {
            OWNER_ROLE_DEF_GUID => ("Owner", &["*"], &[]),
            CONTRIBUTOR_ROLE_DEF_GUID => (
                "Contributor",
                &["*"],
                &["microsoft.authorization/*/delete", "microsoft.authorization/*/write"],
            ),
            USER_ACCESS_ADMIN_ROLE_DEF_GUID => {
                ("User Access Administrator", &["*/read", "microsoft.authorization/*"], &[])
            }
            RBAC_ADMIN_ROLE_DEF_GUID => (
                "Role Based Access Control Administrator",
                &["*/read", GRANT_ROLES, "microsoft.authorization/roleassignments/delete"],
                &[],
            ),
            _ => return None,
        };
        let permissions =
            Self { actions: list(actions), not_actions: list(not_actions), ..Self::default() };
        Some((name, permissions))
    }

    /// Reads four lists of one or more permission records. `None` when none holds any actions.
    fn read(records: &[Value], keys: [&str; 4]) -> Option<Self> {
        let list = |key: &str| -> Vec<String> {
            let lists = records.iter().filter_map(|r| r[key].as_array());
            lists.flatten().filter_map(lower).collect()
        };
        let known = |key: &str| records.iter().any(|r| r[key].is_array());
        (known(keys[0]) || known(keys[2])).then(|| Self {
            actions: list(keys[0]),
            not_actions: list(keys[1]),
            data_actions: list(keys[2]),
            not_data_actions: list(keys[3]),
        })
    }

    fn allow(&self, operation: &str) -> bool {
        permitted(&self.actions, &self.not_actions, operation)
    }

    fn allow_data(&self, operation: &str) -> bool {
        permitted(&self.data_actions, &self.not_data_actions, operation)
    }
}

fn permitted(actions: &[String], except: &[String], operation: &str) -> bool {
    actions.iter().any(|a| action_matches(a, operation))
        && !except.iter().any(|a| action_matches(a, operation))
}

/// The operations that open a sensitive resource: on its data, or on its keys and settings.
struct Target {
    data: &'static [&'static str],
    control: Vec<String>,
    /// Principals that the resource itself lets read its data.
    readers: Vec<String>,
}

/// Principals that an access policy of a vault lets read secrets or use keys.
fn policy_readers(arm: &Value) -> Vec<String> {
    let opens = |policy: &Value| {
        [("secrets", &["get", "all"][..]), ("keys", &["decrypt", "sign", "unwrapkey", "all"][..])]
            .iter()
            .any(|(object, operations)| {
                let granted = policy["permissions"][object].as_array().into_iter().flatten();
                granted.filter_map(lower).any(|g| operations.contains(&g.as_str()))
            })
    };
    let policies = arm["accessPolicies"].as_array().into_iter().flatten();
    policies.filter(|p| opens(p)).filter_map(|p| lower(&p["objectId"])).collect()
}

impl Target {
    fn new(resource_type: &str, props: &Value) -> Self {
        let provider = lower(&props["properties"]["providerType"]).filter(|t| !t.is_empty());
        let on_provider = |operations: &[&str]| -> Vec<String> {
            let provider = provider.as_deref().into_iter();
            provider.flat_map(|p| operations.iter().map(move |o| format!("{p}/{o}"))).collect()
        };
        match resource_type {
            "secret-store" => {
                // With role-based access, changing the vault itself does not open its secrets.
                // Without it, only the access policies of the vault count.
                let arm = arm_properties(props);
                let by_role = arm.and_then(|arm| arm["enableRbacAuthorization"].as_bool());
                if by_role == Some(false) || (by_role.is_none() && arm.is_some()) {
                    let control = ["accesspolicies/write", "write"];
                    return Self {
                        data: &[],
                        control: control.map(|o| format!("microsoft.keyvault/vaults/{o}")).into(),
                        readers: arm.map(policy_readers).unwrap_or_default(),
                    };
                }
                Self {
                    data: &[
                        "microsoft.keyvault/vaults/secrets/getsecret/action",
                        "microsoft.keyvault/vaults/keys/decrypt/action",
                        "microsoft.keyvault/vaults/keys/sign/action",
                        "microsoft.keyvault/vaults/keys/unwrap/action",
                    ],
                    control: Vec::new(),
                    readers: Vec::new(),
                }
            }
            "object-storage" => Self {
                data: &[
                    "microsoft.storage/storageaccounts/blobservices/containers/blobs/read",
                    "microsoft.storage/storageaccounts/blobservices/containers/blobs/write",
                    "microsoft.storage/storageaccounts/fileservices/fileshares/files/read",
                    "microsoft.storage/storageaccounts/queueservices/queues/messages/read",
                    "microsoft.storage/storageaccounts/tableservices/tables/entities/read",
                ],
                control: ["listkeys/action", "write"]
                    .map(|o| format!("microsoft.storage/storageaccounts/{o}"))
                    .into(),
                readers: Vec::new(),
            },
            "llm-endpoint" => Self {
                data: &["microsoft.cognitiveservices/accounts/openai/deployments/chat/completions/action"],
                control: on_provider(&["listkeys/action", "write"]),
                readers: Vec::new(),
            },
            "kubernetes-cluster" => Self {
                data: &["microsoft.containerservice/managedclusters/pods/write"],
                control: on_provider(&["listclusteradmincredential/action", "runcommand/action", "write"]),
                readers: Vec::new(),
            },
            _ => Self {
                data: &[],
                control: on_provider(&["listkeys/action", "write"]),
                readers: Vec::new(),
            },
        }
    }

    fn opened_by(&self, role: &Permissions) -> bool {
        self.data.iter().any(|o| role.allow_data(o)) || self.control.iter().any(|o| role.allow(o))
    }
}

struct Role {
    definition: String,
    principal: Option<String>,
    /// The resource ID of the scope, or `None` when it is not known.
    scope: Option<String>,
    conditional: bool,
    read: Option<Permissions>,
}

/// The stored form of an ARM scope. The stored ID of an assignment starts with its subscription,
/// and an assignment on a management group or the tenant is stored once in each subscription that
/// inherits it, where it covers all of that subscription.
fn stored_scope(role_id: &str, arm_scope: &str) -> Option<String> {
    let subscription = role_id.split('/').next().filter(|s| s.starts_with("scope-"))?;
    let scope = arm_scope.trim().trim_end_matches('/').to_ascii_lowercase();
    if arm_scope.trim() == "/" || scope.starts_with("/providers/microsoft.management/managementgroups/") {
        return Some(subscription.to_string());
    }
    let inside = scope.strip_prefix("/subscriptions/")?;
    Some(match inside.split_once('/') {
        None => subscription.to_string(),
        Some((_, rest)) => match rest.strip_prefix("resourcegroups/") {
            Some(rest) => format!("{subscription}/resource-group/{rest}"),
            None => format!("{subscription}/{rest}"),
        },
    })
}

pub(super) struct AttackStep {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) relation: SecurityRelation,
    pub(super) detail: String,
}

/// The detail of a step to a scope in which the role may assign roles.
pub(super) const ROLE_GRANTS: &str = "role_grants";

#[derive(Default)]
pub(super) struct AttackSteps {
    pub(super) steps: Vec<AttackStep>,
    /// Role assignments of a workload whose permissions the inventory has not read yet.
    pub(super) unread_roles: usize,
    /// Role assignments that open more resources than are named.
    pub(super) shortened_roles: usize,
    /// Apps with public ingress in an environment that has no public address.
    pub(super) hidden_apps: HashSet<String>,
}

/// What the stored resources say about access, collected in one pass.
#[derive(Default)]
pub(super) struct AttackFacts {
    types: HashMap<String, String>,
    closed_nsgs: HashSet<String>,
    /// Interfaces, subnets, and scale sets whose own settings name no security group.
    without_nsg: HashSet<String>,
    /// Public addresses and load balancers that admit only what a security group allows.
    closed_by_default: HashSet<String>,
    private_environments: HashSet<String>,
    /// Managed identities, and workloads with an identity of their own, by the ID of the principal.
    principals: HashMap<String, String>,
    roles: BTreeMap<String, Role>,
    definitions: HashMap<String, Permissions>,
    targets: BTreeMap<String, Target>,
}

impl AttackFacts {
    /// Keeps the facts of one resource. A role assignment has only an ID for a name, so its node
    /// takes the name of the role.
    pub(super) fn observe(&mut self, node: &mut SecurityNode, props: &Value) {
        let id = node.node_id.clone();
        let kind = node.resource_type.to_ascii_lowercase();
        // A workload's own identity can be named in an access policy without holding any role.
        if runs_code(&kind) {
            if let Some(principal) = lower(&props["properties"]["identity_principal_id"]) {
                self.principals.insert(principal, id.clone());
            }
        }
        if let Some(arm) = arm_properties(props) {
            if matches!(kind.as_str(), "network.interface" | "network.subnet")
                && !arm["networkSecurityGroup"].is_object()
            {
                self.without_nsg.insert(id.clone());
            }
            if is_private_environment(&kind, arm) {
                self.private_environments.insert(id.clone());
            }
            match kind.as_str() {
                "managed-identity" => {
                    if let Some(principal) = lower(&arm["principalId"]) {
                        self.principals.insert(principal, id.clone());
                    }
                }
                "network.nsg" if admits_internet(arm) == Some(false) => {
                    self.closed_nsgs.insert(id.clone());
                }
                "authorization.role-definition" => {
                    let last = props["properties"]["providerRef"].as_str().unwrap_or(&id);
                    let last = last.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
                    let records = arm["permissions"].as_array().map_or(&[][..], Vec::as_slice);
                    let keys = ["actions", "notActions", "dataActions", "notDataActions"];
                    if let Some(permissions) = Permissions::read(records, keys) {
                        self.definitions.insert(last, permissions);
                    }
                }
                ROLE_ASSIGNMENT => {
                    let definition = lower(&arm["roleDefinitionId"]).unwrap_or_default();
                    let definition = definition.rsplit('/').next().unwrap_or("").to_string();
                    let settings = &arm["fdaiObservedSettings"];
                    let name = Permissions::of_builtin(&definition).map(|(name, _)| name);
                    if let Some(name) = name.or_else(|| settings["role_name"].as_str()) {
                        node.name = name.to_string();
                    }
                    let keys = ["role_actions", "role_not_actions", "role_data_actions", "role_not_data_actions"];
                    let role = Role {
                        definition,
                        principal: lower(&arm["principalId"]),
                        scope: stored_scope(&id, arm["scope"].as_str().unwrap_or("")),
                        conditional: arm["condition"].as_str().is_some_and(|c| !c.trim().is_empty()),
                        read: Permissions::read(std::slice::from_ref(settings), keys),
                    };
                    self.roles.insert(id.clone(), role);
                }
                _ => {}
            }
        }
        // A Basic address or load balancer lets in what no security group blocks.
        if matches!(kind.as_str(), "network.public-ip" | "network.load-balancer")
            && lower(&props["properties"]["sku"]["name"]).is_some_and(|sku| sku.starts_with("standard"))
        {
            self.closed_by_default.insert(id.clone());
        }
        if node.is_crown_jewel {
            self.targets.insert(id.clone(), Target::new(&kind, props));
        }
        self.types.insert(id, kind);
    }

    fn type_of(&self, id: &str) -> &str {
        self.types.get(id).map_or("", String::as_str)
    }

    fn permissions(&self, role: &Role) -> Option<Permissions> {
        Permissions::of_builtin(&role.definition)
            .map(|(_, permissions)| permissions)
            .or_else(|| self.definitions.get(&role.definition).cloned())
            .or_else(|| role.read.clone())
    }

    /// The attack steps that the given links and the observed role assignments allow.
    pub(super) fn steps(&self, links: &[CrossSubEdge]) -> AttackSteps {
        let shielded = self.shielded_from_internet(links);
        let unguarded = self.without_security_group(links);
        let mut out = AttackSteps {
            hidden_apps: links
                .iter()
                .filter(|l| self.private_environments.contains(&l.to_id))
                .map(|l| l.from_id.clone())
                .collect(),
            ..AttackSteps::default()
        };
        let mut held: HashSet<&str> = HashSet::new();
        // A resource with an identity of its own is known by the roles that identity holds.
        let mut holders: HashMap<&str, &str> =
            self.principals.iter().map(|(p, id)| (p.as_str(), id.as_str())).collect();
        for link in links {
            let Some((backwards, relation)) = self.direction(link, &shielded, &unguarded) else {
                continue;
            };
            let (mut from, mut to) = (&link.from_id, &link.to_id);
            if backwards {
                std::mem::swap(&mut from, &mut to);
            }
            if self.type_of(to) == ROLE_ASSIGNMENT {
                held.insert(to);
            }
            if let Some(principal) = self.roles.get(to).and_then(|role| role.principal.as_deref()) {
                holders.insert(principal, from);
            }
            out.steps.push(AttackStep {
                from: from.clone(),
                to: to.clone(),
                relation,
                detail: link.link_type.clone(),
            });
        }
        for (id, target) in &self.targets {
            for reader in &target.readers {
                if let Some(holder) = holders.get(reader.as_str()) {
                    out.steps.push(AttackStep {
                        from: (*holder).to_string(),
                        to: id.clone(),
                        relation: SecurityRelation::CanReadSecret,
                        detail: String::from("access_policy"),
                    });
                }
            }
        }
        for (id, role) in self.roles.iter().filter(|(id, _)| held.contains(id.as_str())) {
            let Some(permissions) = self.permissions(role) else {
                out.unread_roles += 1;
                continue;
            };
            let opened = self.opened_by_role(role, &permissions);
            out.shortened_roles += usize::from(opened.len() > MAX_OPENED_PER_ROLE);
            for (to, relation) in opened.into_iter().take(MAX_OPENED_PER_ROLE) {
                out.steps.push(AttackStep {
                    from: id.clone(),
                    to: to.to_string(),
                    relation,
                    detail: String::from(match relation {
                        SecurityRelation::CanMutateRbac => ROLE_GRANTS,
                        _ => "role_permits",
                    }),
                });
            }
        }
        out
    }

    /// Interfaces and scale sets whose own or subnet security group keeps the internet out.
    fn shielded_from_internet<'a>(&self, links: &'a [CrossSubEdge]) -> HashSet<&'a str> {
        let mut closed: HashSet<&str> = links
            .iter()
            .filter(|l| self.closed_nsgs.contains(&l.to_id))
            .map(|l| l.from_id.as_str())
            .collect();
        let in_closed_subnet: Vec<&str> = links
            .iter()
            .filter(|l| self.type_of(&l.to_id) == "network.subnet" && closed.contains(l.to_id.as_str()))
            .map(|l| l.from_id.as_str())
            .collect();
        closed.extend(in_closed_subnet);
        closed.retain(|id| matches!(self.type_of(id), "network.interface" | "compute.vm-scale-set"));
        closed
    }

    /// Interfaces that neither have a security group nor sit in a subnet with one.
    fn without_security_group<'a>(&self, links: &'a [CrossSubEdge]) -> HashSet<&'a str> {
        let mut unguarded: HashMap<&str, bool> = HashMap::new();
        for link in links.iter().filter(|l| self.type_of(&l.to_id) == "network.subnet") {
            if self.without_nsg.contains(&link.from_id) {
                *unguarded.entry(link.from_id.as_str()).or_insert(true) &=
                    self.without_nsg.contains(&link.to_id);
            }
        }
        unguarded.into_iter().filter(|(_, bare)| *bare).map(|(id, _)| id).collect()
    }

    /// Whether an attacker follows the link backwards, and what the step gives. `None` when the
    /// link gives no access.
    fn direction(
        &self,
        link: &CrossSubEdge,
        shielded: &HashSet<&str>,
        unguarded: &HashSet<&str>,
    ) -> Option<(bool, SecurityRelation)> {
        let link_type = link.link_type.as_str();
        let (from, to) = (self.type_of(&link.from_id), self.type_of(&link.to_id));
        let attached = link_type == "attached_to";
        let admits = |front: &str, host: &str| {
            !shielded.contains(host)
                && !(self.closed_by_default.contains(front) && unguarded.contains(host))
        };
        match (from, to) {
            // The holder of an assignment gets its permissions. What they open is judged apart.
            (ROLE_ASSIGNMENT, holder) => (attached && (holder == "managed-identity" || runs_code(holder)))
                .then_some((true, SecurityRelation::HasRoleOn)),
            // Traffic comes in through the address. A NAT gateway only sends, and a load balancer
            // or application gateway with a public address is an entry point itself.
            (holder, "network.public-ip") => (attached
                && !matches!(
                    holder,
                    "network.nat-gateway" | "network.load-balancer" | "network.application-gateway"
                )
                && admits(&link.to_id, &link.from_id))
            .then_some((true, SecurityRelation::ExposesToInternet)),
            ("compute.vm", "network.interface") => Some((true, SecurityRelation::CanRouteTo)),
            // A backend behind a load balancer still sees the address of the client.
            ("network.load-balancer", "network.interface" | "compute.vm-scale-set") => {
                admits(&link.from_id, &link.to_id)
                    .then_some((false, SecurityRelation::ExposesToInternet))
            }
            // A store uses what it refers to, such as its encryption key, but does not hand it out.
            (store, _) if self.targets.contains_key(&link.from_id) && !runs_code(store) => None,
            // Sharing a subnet or a group gives no access to its other members.
            (_, "network.subnet") => None,
            ("resource-group" | "subscription", _) if link_type == "contains" => None,
            (host, "managed-identity") if !runs_code(host) => None,
            _ if is_identity_binding(link_type, from, to) => Some((false, SecurityRelation::HasIdentity)),
            _ => Some((false, map_ontology_link_to_security_relation(link_type))),
        }
    }

    /// Whoever may assign roles in a scope can open all of it, so that says enough. Otherwise the
    /// role opens each sensitive resource in its scope that its permissions fit.
    fn opened_by_role(&self, role: &Role, permissions: &Permissions) -> Vec<(&str, SecurityRelation)> {
        let Some(scope) = role.scope.as_deref() else {
            return Vec::new();
        };
        if !role.conditional && permissions.allow(GRANT_ROLES) {
            if let Some((id, _)) = self.types.get_key_value(scope) {
                return vec![(id.as_str(), SecurityRelation::CanMutateRbac)];
            }
        }
        let inside = format!("{scope}/");
        let mut opened: Vec<&str> = self
            .targets
            .get_key_value(scope)
            .into_iter()
            .chain(self.targets.range(inside.clone()..).take_while(|(id, _)| id.starts_with(&inside)))
            .filter(|(_, target)| target.opened_by(permissions))
            .map(|(id, _)| id.as_str())
            .collect();
        if opened.is_empty() {
            // The scope can be a part of a resource, such as one blob container.
            let around = scope.match_indices('/').rev().map(|(at, _)| &scope[..at]);
            opened.extend(
                around
                    .filter_map(|id| self.targets.get_key_value(id))
                    .find(|(_, target)| target.data.iter().any(|o| permissions.allow_data(o)))
                    .map(|(id, _)| id.as_str()),
            );
        }
        // A database opens with its server, so the server alone is named.
        let all: HashSet<&str> = opened.iter().copied().collect();
        opened.retain(|id| !id.match_indices('/').any(|(at, _)| all.contains(&id[..at])));
        opened.into_iter().map(|id| (id, SecurityRelation::HasRoleOn)).collect()
    }
}

#[cfg(test)]
#[path = "shield_attack_steps_tests.rs"]
mod tests;
