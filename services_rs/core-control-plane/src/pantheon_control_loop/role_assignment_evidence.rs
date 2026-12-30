// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Joins collected Azure role assignments onto the managed identities and resource groups that
//! the role rules judge. The inventory stores an assignment as a resource of its own, so the
//! record of an identity or a group never carries the roles it holds.
//!
//! Subscription rules stay out: they ask whether a principal is a guest and whether an assignment
//! is permanent, and an Azure role assignment states neither. The inventory reads both apart from
//! the assignment, in `azure_inventory_observer::setting_reads`.

use super::*;
use crate::azure_inventory_observer::setting_reads::OBSERVED_SETTINGS_KEY;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::activity_log_rules::{
    CONTRIBUTOR_ROLE_DEF_GUID, OWNER_ROLE_DEF_GUID, RBAC_ADMIN_ROLE_DEF_GUID,
    USER_ACCESS_ADMIN_ROLE_DEF_GUID,
};

/// Rows read per query. Beyond it the evidence is incomplete and every role rule abstains.
const MAX_ROLE_ROWS: usize = 20_000;

/// The resource whose roles a rule judges.
pub(super) struct RoleSubject {
    subscription_id: String,
    holder: RoleHolder,
}

enum RoleHolder {
    Principal(String),
    ResourceGroup(String),
}

impl RoleSubject {
    pub(super) fn from_envelope(envelope: &Value) -> Option<Self> {
        let inner = envelope.get("properties")?;
        let text = |value: Option<&Value>| {
            value
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
        };
        let holder = match envelope.get("type")?.as_str()? {
            "managed-identity" => {
                RoleHolder::Principal(text(inner.pointer("/properties/principalId"))?)
            }
            "resource-group" => RoleHolder::ResourceGroup(text(inner.get("resourceGroup"))?),
            _ => return None,
        };
        Some(Self {
            subscription_id: text(inner.get("subscriptionId"))?,
            holder,
        })
    }
}

/// Where an assignment applies, from its ARM scope.
enum Reach {
    /// The subscription, or a management group or the tenant above it.
    Subscription(Option<String>),
    ResourceGroup {
        subscription_id: String,
        name: String,
    },
    Resource,
}

fn reach(scope: &str) -> Reach {
    let scope = scope.to_ascii_lowercase();
    let parts: Vec<&str> = scope.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        ["subscriptions", id] => Reach::Subscription(Some((*id).to_string())),
        ["subscriptions", id, "resourcegroups", name] => Reach::ResourceGroup {
            subscription_id: (*id).to_string(),
            name: (*name).to_string(),
        },
        ["subscriptions", ..] => Reach::Resource,
        _ => Reach::Subscription(None),
    }
}

struct RoleDefinition {
    name: String,
    /// `None` when the collected definition lacks its permission list.
    actions: Option<(Vec<Value>, Vec<Value>)>,
}

fn role_definition(guid: &str, collected: &BTreeMap<String, RoleDefinition>) -> RoleDefinition {
    if let Some(found) = collected.get(guid) {
        return RoleDefinition {
            name: found.name.clone(),
            actions: found.actions.clone(),
        };
    }
    // The privileged built-in roles have fixed ids in every tenant.
    let all = || Some((vec![json!("*")], Vec::new()));
    let (name, actions) = match guid {
        OWNER_ROLE_DEF_GUID => ("Owner", all()),
        CONTRIBUTOR_ROLE_DEF_GUID => ("Contributor", all()),
        USER_ACCESS_ADMIN_ROLE_DEF_GUID => ("User Access Administrator", None),
        RBAC_ADMIN_ROLE_DEF_GUID => ("Role Based Access Control Administrator", None),
        other => (other, None),
    };
    RoleDefinition {
        name: name.to_string(),
        actions,
    }
}

#[derive(Default)]
pub(super) struct RoleAssignmentEvidence {
    by_principal: BTreeMap<String, Vec<Value>>,
    by_resource_group: BTreeMap<(String, String), Vec<Value>>,
    /// Subscriptions whose own assignments were collected. Azure trims what the reader may not
    /// see, and a scan can be limited to some resource groups, so without one of these a missing
    /// assignment proves nothing.
    covered: BTreeSet<String>,
}

impl RoleAssignmentEvidence {
    pub(super) async fn load(client: &mut PgWireClient) -> Result<Self, String> {
        let mut read = Vec::new();
        for (resource_type, columns) in [
            (
                "authorization.role-assignment",
                "'' , properties->'properties'->'properties'",
            ),
            (
                "authorization.role-definition",
                "properties->'properties'->>'providerRef', properties->'properties'->'properties'",
            ),
        ] {
            let rows = client
                .simple_query(&format!(
                    "SELECT {columns} FROM ontology_resource \
                     WHERE object_type = 'Resource' AND properties->>'type' = {} LIMIT {}",
                    pg_quote_literal(resource_type),
                    MAX_ROLE_ROWS + 1,
                ))
                .await
                .map_err(|_| String::from("role_assignments_read_failed"))?
                .rows;
            if rows.len() > MAX_ROLE_ROWS {
                return Ok(Self::default());
            }
            read.push(
                rows.iter()
                    .filter_map(|row| {
                        let id = row.first()?.clone().unwrap_or_default();
                        let arm = serde_json::from_str(row.get(1)?.as_deref()?).ok()?;
                        Some((id, arm))
                    })
                    .collect::<Vec<(String, Value)>>(),
            );
        }
        let definitions = read.pop().unwrap_or_default();
        let assignments: Vec<Value> = read
            .pop()
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.1)
            .collect();
        Ok(Self::from_arm(&assignments, &definitions))
    }

    /// Builds the evidence from the ARM `properties` of assignments, and of definitions by id.
    pub(super) fn from_arm(assignments: &[Value], definitions: &[(String, Value)]) -> Self {
        let last_segment = |id: &str| id.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
        let collected: BTreeMap<String, RoleDefinition> = definitions
            .iter()
            .filter_map(|(id, arm)| {
                let list = |permission: &Value, key: &str| {
                    permission[key].as_array().cloned().unwrap_or_default()
                };
                let actions = arm["permissions"].as_array().map(|permissions| {
                    (
                        permissions
                            .iter()
                            .flat_map(|p| list(p, "actions"))
                            .collect(),
                        permissions
                            .iter()
                            .flat_map(|p| list(p, "dataActions"))
                            .collect(),
                    )
                });
                let name = arm["roleName"].as_str()?.to_string();
                Some((last_segment(id), RoleDefinition { name, actions }))
            })
            .collect();

        let mut out = Self::default();
        for arm in assignments {
            let (Some(principal), Some(definition_id), Some(scope)) = (
                arm["principalId"].as_str(),
                arm["roleDefinitionId"].as_str(),
                arm["scope"].as_str(),
            ) else {
                continue;
            };
            let mut role = role_definition(&last_segment(definition_id), &collected);
            // Resource Graph lists custom roles only, so the inventory reads the other definitions
            // apart and keeps what they permit on the assignment.
            let read = &arm[OBSERVED_SETTINGS_KEY];
            if let (None, Some(name), Some(actions), Some(data_actions)) = (
                &role.actions,
                read["role_name"].as_str(),
                read["role_actions"].as_array(),
                read["role_data_actions"].as_array(),
            ) {
                role = RoleDefinition {
                    name: name.to_string(),
                    actions: Some((actions.clone(), data_actions.clone())),
                };
            }
            let reach = reach(scope);
            let mut assignment = json!({
                "role_name": role.name,
                "scope": match reach {
                    Reach::Subscription(_) => "subscription",
                    Reach::ResourceGroup { .. } => "resource-group",
                    Reach::Resource => "resource",
                },
            });
            if let Some((actions, data_actions)) = role.actions {
                assignment["actions"] = Value::Array(actions);
                assignment["data_actions"] = Value::Array(data_actions);
            }
            match reach {
                Reach::Subscription(Some(id)) => {
                    out.covered.insert(id);
                }
                Reach::ResourceGroup {
                    subscription_id,
                    name,
                } => out
                    .by_resource_group
                    .entry((subscription_id, name))
                    .or_default()
                    .push(assignment.clone()),
                Reach::Subscription(None) | Reach::Resource => {}
            }
            out.by_principal
                .entry(principal.to_ascii_lowercase())
                .or_default()
                .push(assignment);
        }
        out
    }

    /// Adds the roles of `subject` to its policy input, or leaves the input alone so the role
    /// rules abstain.
    pub(super) fn apply(&self, subject: &RoleSubject, input: &mut ProjectedRegoInput) {
        if !self.covered.contains(&subject.subscription_id) {
            return;
        }
        let held = match &subject.holder {
            RoleHolder::Principal(id) => self.by_principal.get(id),
            RoleHolder::ResourceGroup(name) => self
                .by_resource_group
                .get(&(subject.subscription_id.clone(), name.clone())),
        }
        .cloned()
        .unwrap_or_default();
        // One wildcard decides the rule. Otherwise every role must list its actions.
        let wildcard = |a: &Value| {
            ["actions", "data_actions"].iter().any(|key| {
                a[*key]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|v| v == "*"))
            })
        };
        if held.iter().any(wildcard) || held.iter().all(|a| a.get("actions").is_some()) {
            input
                .observed_props
                .insert(String::from("role_assignment_actions"));
        }
        input
            .observed_props
            .insert(String::from("role_assignments"));
        input.rego_input["resource"]["props"]["role_assignments"] = Value::Array(held);
    }
}
