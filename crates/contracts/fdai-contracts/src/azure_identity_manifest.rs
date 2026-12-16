//! Azure Deployment Identity Manifest contract (`config/azure-identity-manifest.json`).
//! Pure serde data contracts, canonical digest helper, and static safety invariants (zero runtime I/O).
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const EMBEDDED_AZURE_IDENTITY_MANIFEST_JSON: &str =
    include_str!("../../../../config/azure-identity-manifest.json");

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIdentityManifest {
    pub schema_version: String,
    pub manifest_id: String,
    pub azure_subscription_role_assignment_limit: u32,
    pub categories: Vec<AzureIdentityCategory>,
    pub identities: Vec<AzureIdentityEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIdentityCategory {
    pub id: String,
    pub label_ko: String,
    pub label_en: String,
    pub allows_target_write: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedRoleBinding {
    pub role_name: String,
    pub scope_kind: String,
    #[serde(default)]
    pub optional_flag: Option<String>,
    pub purpose_ko: String,
    pub purpose_en: String,
    #[serde(default)]
    pub abac_constrained: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIdentityEntry {
    pub id: String,
    pub name_pattern: String,
    #[serde(default)]
    pub match_suffix: String,
    #[serde(default)]
    pub match_tags: Vec<String>,
    pub category: String,
    pub identity_kind: String,
    pub display_name_ko: String,
    pub display_name_en: String,
    pub summary_ko: String,
    pub summary_en: String,
    pub terraform_module: String,
    pub enable_flag: String,
    pub default_enabled: bool,
    pub allows_target_write: bool,
    #[serde(default)]
    pub assigned_agents: Vec<String>,
    #[serde(default)]
    pub expected_roles: Vec<ExpectedRoleBinding>,
    #[serde(default)]
    pub forbidden_roles: Vec<String>,
    pub separation_rationale_ko: String,
    pub separation_rationale_en: String,
}

pub fn parse_azure_identity_manifest_json(raw_json: &str) -> Result<AzureIdentityManifest, String> {
    serde_json::from_str::<AzureIdentityManifest>(raw_json)
        .map_err(|err| format!("invalid azure identity manifest json: {err}"))
}

#[must_use]
pub fn azure_identity_manifest_digest_hex(raw_json: &str) -> String {
    format!("{:016x}", crate::canonical_digest_fnv1a64(raw_json.as_bytes()))
}

pub fn load_embedded_azure_identity_manifest() -> Result<AzureIdentityManifest, String> {
    parse_azure_identity_manifest_json(EMBEDDED_AZURE_IDENTITY_MANIFEST_JSON)
}

pub fn validate_azure_identity_manifest(manifest: &AzureIdentityManifest) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if manifest.schema_version.trim().is_empty() {
        errors.push("schema_version must be non-empty".to_string());
    }
    if manifest.manifest_id.trim().is_empty() {
        errors.push("manifest_id must be non-empty".to_string());
    }
    if manifest.azure_subscription_role_assignment_limit == 0 {
        errors.push("azure_subscription_role_assignment_limit must be > 0".to_string());
    }
    if manifest.categories.is_empty() {
        errors.push("categories must be non-empty".to_string());
    }
    if manifest.identities.is_empty() {
        errors.push("identities must be non-empty".to_string());
    }

    let mut category_ids = BTreeSet::new();
    for cat in &manifest.categories {
        if !category_ids.insert(cat.id.as_str()) {
            errors.push(format!("duplicate category id: {}", cat.id));
        }
    }

    let mut seen_ids = BTreeSet::new();
    let mut saw_console_swa = false;
    let mut saw_inventory = false;
    let mut saw_deploy_runner = false;

    for entry in &manifest.identities {
        if entry.id.trim().is_empty() {
            errors.push("identity entry has empty id".to_string());
            continue;
        }
        if !seen_ids.insert(entry.id.as_str()) {
            errors.push(format!("duplicate identity id: {}", entry.id));
        }
        if !category_ids.contains(entry.category.as_str()) {
            errors.push(format!(
                "identity '{}' references unknown category '{}'",
                entry.id, entry.category
            ));
        }
        if !matches!(
            entry.identity_kind.as_str(),
            "none" | "user_assigned_mi" | "deploy_runner_mi"
        ) {
            errors.push(format!(
                "identity '{}' has unsupported identity_kind '{}'",
                entry.id, entry.identity_kind
            ));
        }
        if entry.terraform_module.trim().is_empty() {
            errors.push(format!("identity '{}' must declare terraform_module", entry.id));
        }
        if matches!(
            entry.category.as_str(),
            "console_api" | "observation_log_read" | "platform_internal"
        ) && entry.allows_target_write
        {
            errors.push(format!(
                "identity '{}' in read-only/internal category '{}' must not allow target write",
                entry.id, entry.category
            ));
        }
        if entry.id == "console-static-web-app" {
            saw_console_swa = true;
            if entry.identity_kind != "none" || !entry.expected_roles.is_empty() {
                errors.push(
                    "console-static-web-app must have identity_kind='none' and zero expected_roles"
                        .to_string(),
                );
            }
        }
        if entry.id == "inventory-observer" {
            saw_inventory = true;
        }
        if entry.id == "deploy-runner" {
            saw_deploy_runner = true;
        }

        for role in &entry.expected_roles {
            if role.role_name.trim().is_empty() || role.scope_kind.trim().is_empty() {
                errors.push(format!(
                    "identity '{}' has empty role_name or scope_kind",
                    entry.id
                ));
            }
            if role.role_name.eq_ignore_ascii_case("Owner") {
                errors.push(format!(
                    "identity '{}' must never declare standing Owner role",
                    entry.id
                ));
            }
            if entry.category != "deploy_runner"
                && (role.role_name.eq_ignore_ascii_case("Contributor")
                    || role
                        .role_name
                        .eq_ignore_ascii_case("User Access Administrator"))
            {
                errors.push(format!(
                    "runtime workload identity '{}' must not declare broad built-in '{}'",
                    entry.id, role.role_name
                ));
            }
        }
    }

    if !saw_console_swa {
        errors.push("manifest must include console-static-web-app".to_string());
    }
    if !saw_inventory {
        errors.push("manifest must include inventory-observer".to_string());
    }
    if !saw_deploy_runner {
        errors.push("manifest must include deploy-runner".to_string());
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_identity_manifest_is_valid_and_enforces_least_privilege() {
        let Ok(manifest) = load_embedded_azure_identity_manifest() else {
            panic!("embedded manifest must parse");
        };
        assert!(validate_azure_identity_manifest(&manifest).is_ok());
        assert!(manifest.identities.len() >= 18);
        let Some(swa) = manifest
            .identities
            .iter()
            .find(|i| i.id == "console-static-web-app")
        else {
            panic!("swa entry missing");
        };
        assert_eq!(swa.identity_kind, "none");
        assert!(!swa.allows_target_write);
        assert!(swa.expected_roles.is_empty());
    }

    #[test]
    fn validator_rejects_standing_owner_or_readonly_write() {
        let Ok(mut manifest) = load_embedded_azure_identity_manifest() else {
            panic!("embedded manifest must parse");
        };
        let Some(inv) = manifest
            .identities
            .iter_mut()
            .find(|i| i.id == "inventory-observer")
        else {
            panic!("inventory entry missing");
        };
        inv.allows_target_write = true;
        inv.expected_roles.push(ExpectedRoleBinding {
            role_name: "Owner".to_string(),
            scope_kind: "subscription".to_string(),
            optional_flag: None,
            purpose_ko: "bad".to_string(),
            purpose_en: "bad".to_string(),
            abac_constrained: false,
        });
        let Err(errs) = validate_azure_identity_manifest(&manifest) else {
            panic!("validator must reject violations");
        };
        assert!(errs.iter().any(|e| e.contains("must not allow target write")));
        assert!(errs.iter().any(|e| e.contains("standing Owner")));
    }
}
