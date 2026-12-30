// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-permission scope of an FDAI Console installation for Lifecycle Hub `/setup`.
//!
//! The scope is the upper bound of what FDAI can read. It grants read roles only. Which part of it
//! FDAI observes is chosen later in Console Settings and never changes an Azure role. The rules
//! mirror `scripts/deployment/azure/deploy-console-azure.sh`; the script stays the authority at
//! deploy time, falls back to the installation subscription when a management group is not
//! writable, and prints the administrator commands for a missing permission.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::hub_bootstrap_validation::{validate_azure_resource_group, validate_optional_uuid};

pub const DEFAULT_OBSERVE_SCOPE: &str = "management-group";
/// A list longer than this belongs to the subscription scope.
pub const MAX_OBSERVE_RESOURCE_GROUPS: usize = 50;
/// Same bound as the installer. A longer selection belongs to a management group.
pub const MAX_OBSERVE_TARGETS: usize = 100;
const MAX_MANAGEMENT_GROUP_ID_LEN: usize = 90;

/// Scope that receives the read roles at installation.
///
/// `management-group` without an ID means the root management group. `rg` without names means the
/// FDAI resource group. `selected` needs targets. The default equals the installer default, so a checkpoint saved before
/// this field existed resumes with the same roles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObserveProfile {
    pub observe_scope: String,
    pub observe_management_group: Option<String>,
    pub observe_resource_groups: Vec<String>,
    /// `<subscription>` for a whole subscription, or `<subscription>/<resource group>`.
    pub observe_targets: Vec<String>,
    /// Role assignment of the reader identities: empty keeps what is installed (individual for a new
    /// installation), else `individual`, `create`, or the object ID of an Entra security group.
    pub observe_reader_group: String,
}

impl Default for ObserveProfile {
    fn default() -> Self {
        Self {
            observe_scope: String::from(DEFAULT_OBSERVE_SCOPE),
            observe_management_group: None,
            observe_resource_groups: Vec::new(),
            observe_targets: Vec::new(),
            observe_reader_group: String::new(),
        }
    }
}

fn validate_management_group_id(raw: &str) -> Result<String, &'static str> {
    let bytes = raw.as_bytes();
    let valid = (1..=MAX_MANAGEMENT_GROUP_ID_LEN).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1] != b'.'
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'(' | b')' | b'-'));
    if valid {
        Ok(raw.to_string())
    } else {
        Err("invalid_observe_management_group")
    }
}

/// Checks the selected subscriptions and resource groups, and brings them into one stable form: sorted,
/// without repeats, and without resource groups of a subscription that is selected as a whole.
fn normalize_targets(raw: &[String]) -> Result<Vec<String>, &'static str> {
    const INVALID: &str = "invalid_observe_targets";
    let mut found: Vec<(String, String)> = Vec::new();
    for entry in raw.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let (id, group) = entry.split_once('/').map_or((entry, None), |(id, group)| (id, Some(group)));
        let id = validate_optional_uuid(id, INVALID)?.to_ascii_lowercase();
        if id.is_empty() {
            return Err(INVALID);
        }
        let group = match group.map(str::trim) {
            None => String::new(),
            // An empty name must not turn into the whole subscription.
            Some("") => return Err(INVALID),
            Some(name) => validate_azure_resource_group(name).map_err(|_| INVALID)?,
        };
        found.push((id, group));
    }
    found.sort_by_cached_key(|(id, group)| (id.clone(), group.to_lowercase()));
    found.dedup_by(|a, b| a.0 == b.0 && (b.1.is_empty() || a.1.eq_ignore_ascii_case(&b.1)));
    if found.len() > MAX_OBSERVE_TARGETS {
        return Err("too_many_observe_targets");
    }
    Ok(found.into_iter().map(|(id, group)| if group.is_empty() { id } else { format!("{id}/{group}") }).collect())
}

impl ObserveProfile {
    /// Validates the option combination. A value that the selected scope does not use is refused,
    /// so the reviewed plan never shows a choice that has no effect.
    pub fn parse(
        scope: Option<&str>,
        management_group: Option<&str>,
        resource_groups: &[String],
        targets: &[String],
    ) -> Result<Self, &'static str> {
        let scope = scope.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_OBSERVE_SCOPE);
        if !matches!(scope, "management-group" | "subscription" | "rg" | "selected") {
            return Err("invalid_observe_scope");
        }
        let management_group = management_group
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(validate_management_group_id)
            .transpose()?;
        if management_group.is_some() && scope != "management-group" {
            return Err("observe_management_group_requires_scope");
        }
        let mut names: Vec<String> = Vec::new();
        for raw in resource_groups.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            let name =
                validate_azure_resource_group(raw).map_err(|_| "invalid_observe_resource_groups")?;
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
        if names.len() > MAX_OBSERVE_RESOURCE_GROUPS {
            return Err("too_many_observe_resource_groups");
        }
        if !names.is_empty() && scope != "rg" {
            return Err("observe_resource_groups_require_scope");
        }
        let targets = normalize_targets(targets)?;
        if targets.is_empty() && scope == "selected" {
            return Err("observe_targets_required");
        }
        if !targets.is_empty() && scope != "selected" {
            return Err("observe_targets_require_scope");
        }
        Ok(Self {
            observe_scope: scope.to_string(),
            observe_management_group: management_group,
            observe_resource_groups: names,
            observe_targets: targets,
            observe_reader_group: String::new(),
        })
    }

    /// Adds the reader group choice. It applies only to a management group, where the reader identities exist.
    pub fn with_reader_group(mut self, raw: Option<&str>) -> Result<Self, &'static str> {
        let value = raw.map(str::trim).unwrap_or_default().to_ascii_lowercase();
        if !matches!(value.as_str(), "" | "individual" | "create") {
            validate_optional_uuid(&value, "invalid_observe_reader_group")?;
        }
        if !value.is_empty() && self.observe_scope != "management-group" {
            return Err("observe_reader_group_requires_scope");
        }
        self.observe_reader_group = value;
        Ok(self)
    }

    /// Reads the flat request fields. Returns `None` when the request names none of them.
    /// Resource groups and targets arrive as an array or as comma-separated text.
    pub fn from_payload(payload: &Map<String, Value>) -> Result<Option<Self>, &'static str> {
        const KEYS: [&str; 5] = [
            "observe_scope",
            "observe_management_group",
            "observe_resource_groups",
            "observe_targets",
            "observe_reader_group",
        ];
        if !KEYS.iter().any(|k| payload.contains_key(*k)) {
            return Ok(None);
        }
        let text = |key: &str, code: &'static str| match payload.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(code),
        };
        let scope = text("observe_scope", "invalid_observe_scope")?;
        let group = text("observe_management_group", "invalid_observe_management_group")?;
        let list = |key: &str, code: &'static str| -> Result<Vec<String>, &'static str> {
            match payload.get(key) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::String(s)) => Ok(s.split(',').map(str::to_string).collect()),
                Some(Value::Array(items)) => items.iter().map(|v| v.as_str().map(str::to_string).ok_or(code)).collect(),
                Some(_) => Err(code),
            }
        };
        let names = list("observe_resource_groups", "invalid_observe_resource_groups")?;
        let targets = list("observe_targets", "invalid_observe_targets")?;
        let readers = text("observe_reader_group", "invalid_observe_reader_group")?;
        Self::parse(scope, group, &names, &targets)?.with_reader_group(readers).map(Some)
    }

    /// Command-line options for `deploy-console-azure.sh`. The stored values are validated again,
    /// because a checkpoint file is input too.
    pub fn cli_args(&self) -> Result<Vec<String>, &'static str> {
        let valid = Self::parse(
            Some(&self.observe_scope),
            self.observe_management_group.as_deref(),
            &self.observe_resource_groups,
            &self.observe_targets,
        )?
        .with_reader_group(Some(&self.observe_reader_group))?;
        let mut args = vec![String::from("--observe-scope"), valid.observe_scope];
        if let Some(id) = valid.observe_management_group {
            args.extend([String::from("--observe-management-group"), id]);
        }
        if !valid.observe_reader_group.is_empty() {
            args.extend([String::from("--reader-group"), valid.observe_reader_group]);
        }
        if !valid.observe_resource_groups.is_empty() {
            args.extend([String::from("--observe-rgs"), valid.observe_resource_groups.join(",")]);
        }
        if !valid.observe_targets.is_empty() {
            args.extend([String::from("--observe-targets"), valid.observe_targets.join(",")]);
        }
        Ok(args)
    }

    /// Text appended to the equivalent CLI command. Parentheses are the only validated characters
    /// that a shell interprets.
    #[must_use]
    pub fn cli_suffix(&self) -> String {
        self.cli_args()
            .unwrap_or_default()
            .iter()
            .map(|a| if a.contains(['(', ')']) { format!(" \"{a}\"") } else { format!(" {a}") })
            .collect()
    }

    /// Names that a support log must mask, with their mask kind.
    pub fn identifiers(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let group = self.observe_management_group.iter().map(|id| ("res", id.as_str()));
        let names = self.observe_resource_groups.iter().map(|name| ("rg", name.as_str()));
        let targets = self.observe_targets.iter().flat_map(|target| {
            let (id, name) = target.split_once('/').map_or((target.as_str(), None), |(id, name)| (id, Some(name)));
            std::iter::once(("sub", id)).chain(name.map(|name| ("rg", name)))
        });
        group.chain(names).chain(targets)
    }

    /// One-line plan summary.
    #[must_use]
    pub fn plan_summary(&self) -> String {
        let scope = match self.observe_scope.as_str() {
            "subscription" => String::from("installation subscription"),
            "rg" if self.observe_resource_groups.is_empty() => String::from("FDAI resource group"),
            "rg" => format!("resource groups {}", self.observe_resource_groups.join(", ")),
            "selected" => {
                let groups = self.observe_targets.iter().filter(|t| t.contains('/')).count();
                format!("{} selected subscription(s), {groups} selected resource group(s)", self.observe_targets.len() - groups)
            }
            _ => match &self.observe_management_group {
                Some(id) => format!("management group {id}"),
                None => String::from("root management group"),
            },
        };
        let readers = match self.observe_reader_group.as_str() {
            "" | "individual" => String::new(),
            "create" => String::from("; reader identities in a new Entra group"),
            id => format!("; reader identities in Entra group {id}"),
        };
        format!("Read access: {scope}{readers} (read roles only; the observed scope is chosen in Console Settings)")
    }

    /// The flat fields shown in status, review and decision payloads.
    #[must_use]
    pub fn to_fields(&self) -> [(&'static str, Value); 5] {
        [
            ("observe_scope", json!(self.observe_scope)),
            ("observe_management_group", json!(self.observe_management_group)),
            ("observe_resource_groups", json!(self.observe_resource_groups)),
            ("observe_targets", json!(self.observe_targets)),
            ("observe_reader_group", json!(self.observe_reader_group)),
        ]
    }

    /// Adds [`Self::to_fields`] to a JSON object.
    pub fn insert_into(&self, target: &mut Value) {
        if let Some(map) = target.as_object_mut() {
            for (key, value) in self.to_fields() {
                map.insert(key.to_string(), value);
            }
        }
    }

    /// Reads the flat fields back from a reviewed target. Missing keys keep `fallback`.
    #[must_use]
    pub fn from_review_target(target: Option<&Value>, fallback: &Self) -> Self {
        target
            .and_then(Value::as_object)
            .and_then(|map| Self::from_payload(map).ok().flatten())
            .unwrap_or_else(|| fallback.clone())
    }
}

#[cfg(test)]
#[path = "hub_bootstrap_observe_tests.rs"]
mod tests;
