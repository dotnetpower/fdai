//! Read-permission scope of an FDAI Console installation for Lifecycle Hub `/setup`.
//!
//! The scope is the upper bound of what FDAI can read. It grants read roles only. Which part of it
//! FDAI observes is chosen later in Console Settings and never changes an Azure role. The rules
//! mirror `scripts/deployment/azure/deploy-console-azure.sh`; the script stays the authority at
//! deploy time, falls back to the installation subscription when a management group is not
//! writable, and prints the administrator commands for a missing permission.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::hub_bootstrap_validation::validate_azure_resource_group;

pub const DEFAULT_OBSERVE_SCOPE: &str = "management-group";
/// A list longer than this belongs to the subscription scope.
pub const MAX_OBSERVE_RESOURCE_GROUPS: usize = 50;
const MAX_MANAGEMENT_GROUP_ID_LEN: usize = 90;

/// Scope that receives the read roles at installation.
///
/// `management-group` without an ID means the root management group. `rg` without names means the
/// FDAI resource group. The default equals the installer default, so a checkpoint saved before
/// this field existed resumes with the same roles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObserveProfile {
    pub observe_scope: String,
    pub observe_management_group: Option<String>,
    pub observe_resource_groups: Vec<String>,
}

impl Default for ObserveProfile {
    fn default() -> Self {
        Self {
            observe_scope: String::from(DEFAULT_OBSERVE_SCOPE),
            observe_management_group: None,
            observe_resource_groups: Vec::new(),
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

impl ObserveProfile {
    /// Validates the option combination. A value that the selected scope does not use is refused,
    /// so the reviewed plan never shows a choice that has no effect.
    pub fn parse(
        scope: Option<&str>,
        management_group: Option<&str>,
        resource_groups: &[String],
    ) -> Result<Self, &'static str> {
        let scope = scope.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_OBSERVE_SCOPE);
        if !matches!(scope, "management-group" | "subscription" | "rg") {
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
        Ok(Self {
            observe_scope: scope.to_string(),
            observe_management_group: management_group,
            observe_resource_groups: names,
        })
    }

    /// Reads the three flat request fields. Returns `None` when the request names none of them.
    /// Resource groups arrive as an array or as comma-separated text.
    pub fn from_payload(payload: &Map<String, Value>) -> Result<Option<Self>, &'static str> {
        const KEYS: [&str; 3] = ["observe_scope", "observe_management_group", "observe_resource_groups"];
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
        let names: Vec<String> = match payload.get("observe_resource_groups") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(s)) => s.split(',').map(str::to_string).collect(),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| v.as_str().map(str::to_string).ok_or("invalid_observe_resource_groups"))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err("invalid_observe_resource_groups"),
        };
        Self::parse(scope, group, &names).map(Some)
    }

    /// Command-line options for `deploy-console-azure.sh`. The stored values are validated again,
    /// because a checkpoint file is input too.
    pub fn cli_args(&self) -> Result<Vec<String>, &'static str> {
        let valid = Self::parse(
            Some(&self.observe_scope),
            self.observe_management_group.as_deref(),
            &self.observe_resource_groups,
        )?;
        let mut args = vec![String::from("--observe-scope"), valid.observe_scope];
        if let Some(id) = valid.observe_management_group {
            args.extend([String::from("--observe-management-group"), id]);
        }
        if !valid.observe_resource_groups.is_empty() {
            args.extend([String::from("--observe-rgs"), valid.observe_resource_groups.join(",")]);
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
        group.chain(self.observe_resource_groups.iter().map(|name| ("rg", name.as_str())))
    }

    /// One-line plan summary.
    #[must_use]
    pub fn plan_summary(&self) -> String {
        let scope = match self.observe_scope.as_str() {
            "subscription" => String::from("installation subscription"),
            "rg" if self.observe_resource_groups.is_empty() => String::from("FDAI resource group"),
            "rg" => format!("resource groups {}", self.observe_resource_groups.join(", ")),
            _ => match &self.observe_management_group {
                Some(id) => format!("management group {id}"),
                None => String::from("root management group"),
            },
        };
        format!("Read access: {scope} (read roles only; the observed scope is chosen in Console Settings)")
    }

    /// The three flat fields shown in status, review and decision payloads.
    #[must_use]
    pub fn to_fields(&self) -> [(&'static str, Value); 3] {
        [
            ("observe_scope", json!(self.observe_scope)),
            ("observe_management_group", json!(self.observe_management_group)),
            ("observe_resource_groups", json!(self.observe_resource_groups)),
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
