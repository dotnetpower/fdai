// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resource links from the reviewed `provider-relationship-mappings` catalog.
//!
//! The mappings name the Azure property that holds a reference, the target types it may have, and
//! the stored direction. They add what `part3_topology_links` does not read, such as the identity
//! behind a role assignment or the registry of a container app. That extractor stays the owner of
//! every pair it links, because rule evaluation reads its link types and directions.
//!
//! Names such as a login server are resolved only inside one complete generation, and only when
//! exactly one resource carries them. Values are compared in memory and never stored.

use super::*;
use std::collections::HashSet;

const MAPPINGS_YAML: &str = include_str!(
    "../../../../rule-catalog/vocabulary/provider-relationship-mappings/azure-arg-v1.yaml"
);

/// Marks a stored link that came from a mapping.
pub(super) const MAPPING_ID_KEY: &str = "mapping_id";

/// Link types that the observer derives from Azure properties, so it may also remove them.
pub(super) const DERIVED_LINK_TYPES: &[&str] = &[
    "attached_to",
    "authorization_targets",
    "depends_on",
    "emits_to",
    "peered_with",
    "routes_to",
];

const RESOURCE_GROUP_TYPE: &str = "microsoft.resources/resourcegroups";

/// Properties by which other resources refer to a resource of the given ARM type.
const ALIAS_PATHS: &[(&str, &[&str])] = &[
    // Any resource can carry an identity of its own.
    ("*", &["identity.principalId"]),
    ("microsoft.apimanagement/service", &["properties.gatewayUrl"]),
    (
        "microsoft.app/containerapps",
        &["properties.configuration.ingress.fqdn", "properties.latestRevisionFqdn"],
    ),
    ("microsoft.cache/redisenterprise", &["properties.hostName"]),
    ("microsoft.cognitiveservices/accounts", &["properties.endpoint"]),
    ("microsoft.communication/communicationservices", &["properties.hostName"]),
    ("microsoft.containerregistry/registries", &["properties.loginServer"]),
    ("microsoft.dbformysql/flexibleservers", &["properties.fullyQualifiedDomainName"]),
    ("microsoft.dbforpostgresql/flexibleservers", &["properties.fullyQualifiedDomainName"]),
    ("microsoft.eventhub/namespaces", &["properties.serviceBusEndpoint"]),
    ("microsoft.keyvault/vaults", &["properties.vaultUri"]),
    ("microsoft.managedidentity/userassignedidentities", &["properties.principalId"]),
    ("microsoft.operationalinsights/workspaces", &["properties.customerId"]),
    ("microsoft.storage/storageaccounts", &["properties.primaryEndpoints{values}"]),
    ("microsoft.web/sites", &["properties.defaultHostName"]),
    ("microsoft.web/staticsites", &["properties.defaultHostname"]),
];

/// Where a container app or job names other resources in its environment variables.
const ENV_VALUE_PATH: &str = "properties.template.containers[].env[].value";
const ENV_NAME_PATH: &str = "properties.template.containers[].env[].name";
const CONTAINER_APP_TYPE: &str = "microsoft.app/containerapps";
/// Last words of a variable name that announce an address.
const ADDRESS_WORDS: &[&str] = &["addr", "address", "endpoint", "host", "hostname", "server", "uri", "url"];

/// Where a role assignment names what it applies to.
const ROLE_SCOPE_PATH: &str = "properties.scope";

#[derive(Debug)]
struct Mapping {
    id: String,
    source_types: Vec<String>,
    path: String,
    target_types: Vec<String>,
    link_type: String,
    by_name: bool,
    owner_first: bool,
    predicate: Option<(String, String)>,
}

fn mappings() -> &'static [Mapping] {
    static MAPPINGS: OnceLock<Vec<Mapping>> = OnceLock::new();
    MAPPINGS.get_or_init(|| {
        parse_mappings(MAPPINGS_YAML).unwrap_or_else(|err| {
            eprintln!("[azure-inventory-observer] relationship mappings ignored: {err}");
            Vec::new()
        })
    })
}

/// Read the Resource Graph mappings, except `contains`, which follows from the resource ID.
fn parse_mappings(yaml: &str) -> Result<Vec<Mapping>, String> {
    let doc = crate::catalog_yaml::parse(yaml)?;
    let entries = doc
        .get("mappings")
        .and_then(Value::as_array)
        .ok_or("no mappings list")?;
    let mut out = Vec::new();
    for entry in entries {
        let id = text(entry, "mapping_id")?;
        let link_type = text(entry, "link_type")?;
        if text(entry, "provider")? != "azure"
            || !text(entry, "source_identity")?.starts_with("azure-resource-graph")
            || link_type == "contains"
        {
            continue;
        }
        if !DERIVED_LINK_TYPES.contains(&link_type.as_str()) {
            return Err(format!("{id}: link type {link_type} is not derived here"));
        }
        out.push(Mapping {
            source_types: types(entry, "source_provider_types")?,
            path: text(entry, "source_property_path")?,
            target_types: types(entry, "target_provider_types")?,
            by_name: match entry.get("reference_format").and_then(Value::as_str) {
                None | Some("provider_identity") => false,
                Some("resolved_name") => true,
                Some(other) => return Err(format!("{id}: reference format {other}")),
            },
            owner_first: match text(entry, "endpoint_orientation")?.as_str() {
                "owner_to_referenced" => true,
                "referenced_to_owner" => false,
                other => return Err(format!("{id}: orientation {other}")),
            },
            predicate: match entry.get("predicate") {
                Some(p) => Some((text(p, "property_path")?, text(p, "equals")?)),
                None => None,
            },
            id,
            link_type,
        });
    }
    Ok(out)
}

fn text(entry: &Value, key: &str) -> Result<String, String> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| format!("{key} is missing"))
}

fn types(entry: &Value, key: &str) -> Result<Vec<String>, String> {
    let list = entry
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is missing"))?;
    Ok(list
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_ascii_lowercase)
        .collect())
}

fn allows(types: &[String], arm_type: &str) -> bool {
    types.iter().any(|t| t == "*" || t == arm_type)
}

/// Every string at `path` with the array positions that lead to it.
///
/// `name[]` walks an array, `name{keys}` and `name{values}` walk an object.
fn values_at<'a>(row: &'a Value, path: &str) -> Vec<(Vec<usize>, &'a str)> {
    let mut found: Vec<(Vec<usize>, Item<'a>)> = vec![(Vec::new(), Item::Node(row))];
    for segment in path.split('.') {
        let (name, walk) = ["[]", "{keys}", "{values}"]
            .into_iter()
            .find_map(|w| segment.strip_suffix(w).map(|name| (name, w)))
            .unwrap_or((segment, ""));
        let mut next = Vec::new();
        for (trail, item) in found {
            let Item::Node(node) = item else { continue };
            let Some(child) = child(node, name) else { continue };
            match walk {
                "" => next.push((trail, Item::Node(child))),
                "[]" => {
                    for (position, value) in child.as_array().into_iter().flatten().enumerate() {
                        let mut trail = trail.clone();
                        trail.push(position);
                        next.push((trail, Item::Node(value)));
                    }
                }
                _ => {
                    for (key, value) in child.as_object().into_iter().flatten() {
                        let item = if walk == "{keys}" { Item::Key(key) } else { Item::Node(value) };
                        next.push((trail.clone(), item));
                    }
                }
            }
        }
        found = next;
    }
    found
        .into_iter()
        .filter_map(|(trail, item)| {
            let value = match item {
                Item::Key(key) => key,
                Item::Node(node) => node.as_str()?,
            };
            Some((trail, value.trim())).filter(|(_, v)| !v.is_empty())
        })
        .collect()
}

enum Item<'a> {
    Node(&'a Value),
    Key(&'a str),
}

/// Resource Graph keeps the letter case of the resource provider, which varies between versions.
fn child<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get(name).or_else(|| {
        node.as_object()?
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    })
}

fn predicate_holds(row: &Value, mapping: &Mapping, trail: &[usize]) -> bool {
    mapping.predicate.as_ref().is_none_or(|(path, expected)| {
        values_at(row, path)
            .iter()
            .any(|(at, value)| at == trail && value.eq_ignore_ascii_case(expected))
    })
}

/// The lowercase ARM type that a resource ID names, or `None` when it is no full resource ID.
fn arm_type_of(arm_id: &str) -> Option<String> {
    let low = arm_id.trim().trim_end_matches('/').to_ascii_lowercase();
    if !low.starts_with("/subscriptions/") {
        return None;
    }
    if let Some((_, tail)) = low.rsplit_once("/providers/") {
        let parts: Vec<&str> = tail.split('/').collect();
        if parts.len() < 3 || parts.len().is_multiple_of(2) {
            return None;
        }
        let names: Vec<&str> = parts.iter().skip(1).step_by(2).copied().collect();
        return Some(format!("{}/{}", parts[0], names.join("/")));
    }
    match low.split('/').count() {
        3 => Some(String::from("microsoft.resources/subscriptions")),
        5 => Some(String::from(RESOURCE_GROUP_TYPE)),
        _ => None,
    }
}

/// The forms under which a name or endpoint can be compared: the whole text and its host.
fn alias_keys(raw: &str) -> Vec<String> {
    let text = raw.trim().trim_end_matches(['/', '.']).to_ascii_lowercase();
    if text.is_empty() || text.len() > 2_048 {
        return Vec::new();
    }
    let authority = text
        .split_once("://")
        .map_or(text.as_str(), |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = host.split(':').next().unwrap_or("").trim_end_matches('.');
    let mut keys = vec![text.clone()];
    if !host.is_empty() && host != text {
        keys.push(String::from(host));
    }
    keys
}

fn row_type(row: &Value) -> String {
    row.get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn row_id(row: &Value) -> Option<&str> {
    row.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// Name to resource ID. `None` marks a name that more than one resource carries.
fn build_aliases(rows: &[Value]) -> HashMap<String, Option<&str>> {
    let mut aliases: HashMap<String, Option<&str>> = HashMap::new();
    for row in rows {
        let arm_type = row_type(row);
        let Some(id) = row_id(row) else { continue };
        let paths = ALIAS_PATHS.iter().filter(|(t, _)| *t == "*" || *t == arm_type);
        for path in paths.flat_map(|(_, paths)| *paths) {
            for (_, value) in values_at(row, path) {
                for key in alias_keys(value) {
                    aliases
                        .entry(key)
                        .and_modify(|known| {
                            if known.is_some_and(|other| !other.eq_ignore_ascii_case(id)) {
                                *known = None;
                            }
                        })
                        .or_insert(Some(id));
                }
            }
        }
    }
    aliases
}

/// The container apps of each environment by app name. Inside one environment the name is an address.
struct Neighbours<'a>(HashMap<(String, String), &'a str>);

impl<'a> Neighbours<'a> {
    fn new(rows: &'a [Value]) -> Self {
        Self(
            rows.iter()
                .filter(|row| row_type(row) == CONTAINER_APP_TYPE)
                .filter_map(|row| {
                    let id = row_id(row)?;
                    let name = id.rsplit('/').next()?.to_ascii_lowercase();
                    Some(((environment_of(row)?, name), id))
                })
                .collect(),
        )
    }

    /// The app that the environment variable at `trail` calls by its short name.
    ///
    /// An app name is an ordinary word, so it counts only where an address is expected: with a
    /// scheme or a port, or in a variable whose name ends in a word such as `HOST` or `URL`.
    fn called_by(&self, row: &Value, trail: &[usize], value: &str) -> Option<&'a str> {
        let host = alias_keys(value).pop()?;
        let has_port = value
            .rsplit_once(':')
            .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()));
        let announced = || {
            values_at(row, ENV_NAME_PATH).iter().any(|(at, name)| {
                let last = name.rsplit(['_', '-', '.']).next().unwrap_or("").to_ascii_lowercase();
                // `PGHOST` has no separator before its last word.
                at == trail && (ADDRESS_WORDS.contains(&last.as_str()) || last.ends_with("host"))
            })
        };
        if !(value.contains("://") || has_port || announced()) {
            return None;
        }
        self.0.get(&(environment_of(row)?, host)).copied()
    }
}

/// The lowercase ID of the environment that a container app or job runs in.
fn environment_of(row: &Value) -> Option<String> {
    ["properties.managedEnvironmentId", "properties.environmentId"]
        .into_iter()
        .find_map(|path| values_at(row, path).first().map(|(_, id)| id.to_ascii_lowercase()))
}

/// Links of one complete generation, with the mapping that explains each of them.
///
/// A pair that `derived` already connects is skipped in both directions.
pub(super) fn project_mapped_links<'a>(
    rows: &[Value],
    derived: impl Iterator<Item = &'a ProjectedLink>,
) -> BTreeMap<link_reconcile::LinkKey, (ProjectedLink, &'static str)> {
    // What an assignment applies to says nothing about who holds it, even on the same resource.
    let (scopes, derived): (Vec<_>, Vec<_>) = derived
        .filter(|l| DERIVED_LINK_TYPES.contains(&l.link_type.as_str()))
        .partition(|l| l.link_type == "authorization_targets");
    let scopes: HashSet<(&str, &str)> =
        scopes.iter().map(|l| (l.from_id.as_str(), l.to_id.as_str())).collect();
    let connected: HashSet<(&str, &str)> = derived
        .into_iter()
        .flat_map(|l| {
            let ends = (l.from_id.as_str(), l.to_id.as_str());
            [ends, (ends.1, ends.0)]
        })
        .collect();
    let aliases = build_aliases(rows);
    let neighbours = Neighbours::new(rows);
    let mut out = BTreeMap::new();
    for row in rows {
        let Some(owner_arm_id) = row_id(row) else { continue };
        let owner_type = row_type(row);
        let owner_id = to_neutral_id(owner_arm_id);
        for mapping in mappings().iter().filter(|m| allows(&m.source_types, &owner_type)) {
            for (trail, value) in values_at(row, &mapping.path) {
                if !predicate_holds(row, mapping, &trail) {
                    continue;
                }
                let target = if !mapping.by_name {
                    Some(String::from(value))
                } else if mapping.target_types == [RESOURCE_GROUP_TYPE] {
                    // A name is unique only inside its subscription.
                    let subscription = extract_subscription_from_arm_id(owner_arm_id);
                    Some(format!("/subscriptions/{subscription}/resourceGroups/{value}"))
                } else {
                    let mut found = alias_keys(value)
                        .iter()
                        .filter_map(|key| aliases.get(key).copied())
                        .collect::<Vec<_>>();
                    found.dedup();
                    match found.as_slice() {
                        [Some(id)] => Some(String::from(*id)),
                        [] if mapping.path == ENV_VALUE_PATH => {
                            neighbours.called_by(row, &trail, value).map(String::from)
                        }
                        _ => None,
                    }
                };
                let Some(target) = target else { continue };
                let Some(target_type) = arm_type_of(&target) else { continue };
                if !allows(&mapping.target_types, &target_type) {
                    continue;
                }
                let target_id = to_neutral_id(&target);
                let pair = (owner_id.as_str(), target_id.as_str());
                if target_id == owner_id
                    || connected.contains(&pair)
                    || (mapping.path == ROLE_SCOPE_PATH && scopes.contains(&pair))
                {
                    continue;
                }
                let neutral = |arm: &str| resolve_neutral_resource_type(arm, "");
                let (from, to) = if mapping.owner_first {
                    ((owner_id.clone(), neutral(&owner_type)), (target_id, neutral(&target_type)))
                } else {
                    ((target_id, neutral(&target_type)), (owner_id.clone(), neutral(&owner_type)))
                };
                // The catalog lists the most specific mapping of an edge first.
                out.entry((from.0.clone(), mapping.link_type.clone(), to.0.clone()))
                    .or_insert_with(|| {
                        let link = ProjectedLink {
                            from_id: from.0,
                            from_type: from.1,
                            link_type: mapping.link_type.clone(),
                            to_id: to.0,
                            to_type: to.1,
                        };
                        (link, mapping.id.as_str())
                    });
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "mapped_links_tests.rs"]
mod tests;
