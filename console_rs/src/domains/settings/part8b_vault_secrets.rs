// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which secrets in Key Vault the apps of an installation read. It decides whether a managed identity of
//! FDAI needs a role there. Only names are read, never a value.

use super::part8_deployment_identities::{installation_of, role_satisfies_expected, ObservedManagedIdentity, ObservedRoleAssignment};
use super::*;
use fdai_contracts::azure_identity_manifest::AzureIdentityEntry;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// The kind of scope in the design that this file judges.
pub(super) const VAULT_SCOPE_KIND: &str = "key_vault_secret";

/// A secret in Key Vault that an app or a job reads with a managed identity.
#[derive(Debug, Clone, Default)]
pub(super) struct SecretReference {
    /// The installation of the app, as in `installation_of`.
    pub place: String,
    /// Azure ID of the identity.
    pub identity: String,
    pub vault: String,
    pub secret: String,
}

/// The Key Vaults and the secrets that apps read. `None` in the snapshot when they were not read.
#[derive(Debug, Clone, Default)]
pub(super) struct ObservedSecrets {
    /// Stored ID in lower case, and whether role assignments decide who may read it.
    pub vaults: BTreeMap<String, bool>,
    pub references: Vec<SecretReference>,
}

pub(super) async fn read_secrets(state: &AppState) -> Option<ObservedSecrets> {
    let vault_sql = "SELECT lower(id), \
        COALESCE(properties->'properties'->'properties'->>'enableRbacAuthorization', 'false') \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND lower(id) LIKE '%/providers/microsoft.keyvault/vaults/%' \
          AND split_part(lower(id), '/vaults/', 2) NOT LIKE '%/%' \
        LIMIT 5000";

    // Only the address of a secret is read here. Azure never lists the value.
    let secret_sql = "SELECT split_part(lower(a.id), '/providers/', 1), s->>'identity', s->>'keyVaultUrl' \
        FROM ontology_resource a, jsonb_array_elements(CASE \
          WHEN jsonb_typeof(a.properties->'properties'->'properties'->'configuration'->'secrets') = 'array' \
          THEN a.properties->'properties'->'properties'->'configuration'->'secrets' ELSE '[]'::jsonb END) s \
        WHERE a.object_type = 'Resource' \
          AND (lower(a.id) LIKE '%/providers/microsoft.app/containerapps/%' OR lower(a.id) LIKE '%/providers/microsoft.app/jobs/%') \
          AND s->>'keyVaultUrl' <> '' AND s->>'identity' LIKE '/subscriptions/%' \
        LIMIT 5000";
    let (vaults, references) = tokio::join!(state.db.query_single_readonly(vault_sql), state.db.query_single_readonly(secret_sql));
    let cell = |row: &[Option<String>], i: usize| row.get(i).cloned().flatten().unwrap_or_default().trim().to_string();
    let (vaults, references) = (vaults.ok()?, references.ok()?);
    let references = references.rows.iter().filter_map(|row| {
        // https://<vault>.<host>/secrets/<name>[/<version>]
        let url = cell(row, 2);
        let (host, path) = url.strip_prefix("https://")?.split_once("/secrets/")?;
        let secret = path.split('/').next().filter(|name| !name.is_empty())?;
        Some(SecretReference { place: cell(row, 0), identity: cell(row, 1), vault: host.split('.').next()?.to_string(), secret: secret.to_string() })
    });
    Some(ObservedSecrets { references: references.collect(), vaults: vaults.rows.iter().map(|row| (cell(row, 0), cell(row, 1) == "true")).collect() })
}

/// Whether a permission on `held` also holds on `wanted`.
pub(super) fn covers(held: &str, wanted: &str) -> bool {
    let (held, wanted) = (held.trim_end_matches('/').to_ascii_lowercase(), wanted.to_ascii_lowercase());
    wanted == held || wanted.strip_prefix(&held).is_some_and(|rest| rest.starts_with('/')) || held.is_empty()
}

/// What an installation needs from Key Vault, as far as the inventory shows it.
enum VaultNeed {
    /// The secrets that its apps read, as `(identity, Azure ID of the secret)`.
    Secrets(Vec<(String, String)>),
    /// Nothing is needed or it cannot be judged. The text goes to `optional_flag` of the role.
    Nothing(&'static str),
    /// There is a vault, but no app names its secrets (AKS). The role alone is compared.
    Unknown,
}

fn vault_need(secrets: &ObservedSecrets, matched: &[&ObservedManagedIdentity]) -> VaultNeed {
    let Some(place) = matched.first().map(|mi| installation_of(mi)) else { return VaultNeed::Unknown };
    let vault_id = |name: &str| format!("{place}/providers/microsoft.keyvault/vaults/{}", name.to_ascii_lowercase());
    let mut needed = Vec::new();
    let mut by_policy = false;
    for r in secrets.references.iter().filter(|r| r.place == place) {
        let Some((group, name)) = r.identity.split_once("/providers/").and_then(|(g, rest)| Some((g, rest.rsplit('/').next()?))) else { continue };
        if !matched.iter().any(|mi| mi.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        match secrets.vaults.get(&vault_id(&r.vault)) {
            Some(true) => needed.push((name.to_ascii_lowercase(), format!("{group}/providers/Microsoft.KeyVault/vaults/{}/secrets/{}", r.vault, r.secret))),
            Some(false) => by_policy = true,
            None => return VaultNeed::Unknown,
        }
    }
    needed.sort();
    needed.dedup();
    let mut own = secrets.vaults.iter().filter(|(id, _)| id.starts_with(&vault_id(""))).map(|(_, by_role)| *by_role).peekable();
    if !needed.is_empty() {
        VaultNeed::Secrets(needed)
    } else if own.peek().is_none() {
        VaultNeed::Nothing("no_key_vault")
    } else if by_policy || !own.any(|by_role| by_role) {
        VaultNeed::Nothing("key_vault_access_policy")
    } else {
        VaultNeed::Unknown
    }
}

/// Roles that can read a secret.
fn reads_secrets(role: &str) -> bool {
    ["Key Vault Secrets User", "Key Vault Secrets Officer", "Key Vault Administrator"].iter().any(|r| r.eq_ignore_ascii_case(role.trim()))
}

/// The secrets that an app reads and that its identity may not read, or `None` when only the role can be
/// compared. A role that this installation does not need becomes optional, and its flag says why.
pub(super) fn judge(
    secrets: &ObservedSecrets,
    entry: &mut Cow<'_, AzureIdentityEntry>,
    matched: &[&ObservedManagedIdentity],
    held: &BTreeMap<String, Vec<&ObservedRoleAssignment>>,
    held_roles: &BTreeSet<String>,
) -> Option<Vec<Value>> {
    let why = match vault_need(secrets, matched) {
        VaultNeed::Unknown => return None,
        VaultNeed::Nothing(why) => why,
        VaultNeed::Secrets(needed) => {
            let mut missing = Vec::new();
            for (name, scope) in needed {
                for mi in matched.iter().filter(|mi| mi.name.eq_ignore_ascii_case(&name)) {
                    let own = held.get(&mi.principal_id.to_ascii_lowercase()).map(Vec::as_slice).unwrap_or_default();
                    if !own.iter().any(|ra| reads_secrets(&ra.role_name) && covers(&ra.scope, &scope)) {
                        missing.push(json!({ "principal_id": mi.principal_id, "name": mi.name, "scope": scope }));
                    }
                }
            }
            return Some(missing);
        }
    };
    for role in entry.to_mut().expected_roles.iter_mut().filter(|r| r.scope_kind == VAULT_SCOPE_KIND && r.optional_flag.is_none()) {
        if !held_roles.iter().any(|name| role_satisfies_expected(name, &role.role_name)) {
            role.optional_flag = Some(why.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::super::part8_deployment_identities::{build_deployment_identities_payload, LiveRbacSnapshot};
    use super::*;
    use fdai_contracts::azure_identity_manifest::load_embedded_azure_identity_manifest;

    fn identity(place: &str, name: &str) -> ObservedManagedIdentity {
        ObservedManagedIdentity {
            resource_id: format!("{place}/providers/microsoft.managedidentity/userassignedidentities/{name}"),
            name: name.to_string(),
            principal_id: format!("pid-{name}"),
            ..Default::default()
        }
    }

    fn assignment(principal: &str, role: &str, scope: &str) -> ObservedRoleAssignment {
        ObservedRoleAssignment { principal_id: principal.to_string(), role_name: role.to_string(), scope: scope.to_string(), ..Default::default() }
    }

    #[test]
    fn a_vault_role_is_needed_only_for_the_secrets_that_an_app_reads() {
        let manifest = load_embedded_azure_identity_manifest().expect("manifest");
        let place = "scope-a/resource-group/rg-one";
        let group = "/subscriptions/00000000-0000-0000-0000-000000000001/resourcegroups/rg-one";
        let secret = |name: &str| format!("{group}/providers/Microsoft.KeyVault/vaults/kv-one/secrets/{name}");
        let read = |name: &str| SecretReference {
            place: place.into(),
            identity: format!("{group}/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-console-krc"),
            vault: "kv-one".into(),
            secret: name.into(),
        };
        let mut snapshot = LiveRbacSnapshot {
            db_measured: true,
            identities: vec![identity(place, "id-fdai-console-krc")],
            role_assignments: vec![
                assignment("pid-id-fdai-console-krc", "AcrPull", &format!("{group}/providers/Microsoft.ContainerRegistry/registries/acr")),
                assignment("pid-id-fdai-console-krc", "Log Analytics Reader", "/subscriptions/00000000-0000-0000-0000-000000000001"),
            ],
            ..Default::default()
        };
        let console = |snapshot: &LiveRbacSnapshot| {
            let payload = build_deployment_identities_payload(&manifest, snapshot, "live", None, None);
            let row = payload["identities"].as_array().expect("rows").iter().find(|r| r["entry_id"] == "installed-console").expect("console").clone();
            let vault = row["role_diff_rows"].as_array().expect("diff").iter().find(|r| r["role_name"] == "Key Vault Secrets User").expect("role").clone();
            (row["verification_status"].clone(), vault["status"].clone(), vault["optional_flag"].clone(), row["missing_secrets"].clone())
        };
        let vaults = |by_role: bool| BTreeMap::from([(format!("{place}/providers/microsoft.keyvault/vaults/kv-one"), by_role)]);
        assert_eq!(console(&snapshot).0, "missing_roles", "vaults were not read, so the design decides");

        // A vault of another installation does not count.
        let other = BTreeMap::from([(String::from("scope-a/resource-group/rg-one-more/providers/microsoft.keyvault/vaults/kv"), true)]);
        snapshot.secrets = Some(ObservedSecrets { vaults: other, ..Default::default() });
        assert_eq!(console(&snapshot), (json!("verified"), json!("optional_not_assigned"), json!("no_key_vault"), json!([])));
        snapshot.secrets = Some(ObservedSecrets { vaults: vaults(false), references: vec![read("db")] });
        assert_eq!(console(&snapshot).2, "key_vault_access_policy");
        snapshot.secrets = Some(ObservedSecrets { vaults: vaults(true), references: vec![] });
        assert_eq!(console(&snapshot).0, "missing_roles", "AKS names no secret of the vault");

        // One secret of two is not enough. Officer reads as well, and so does a role on the whole vault.
        snapshot.secrets = Some(ObservedSecrets { vaults: vaults(true), references: vec![read("db"), read("settings"), read("db")] });
        snapshot.role_assignments.push(assignment("pid-id-fdai-console-krc", "Key Vault Secrets User", &secret("db").replace("resourcegroups", "resourceGroups")));
        let one = console(&snapshot);
        assert_eq!((one.0, one.1), (json!("missing_roles"), json!("missing_required")));
        assert_eq!(one.3, json!([{ "principal_id": "pid-id-fdai-console-krc", "name": "id-fdai-console-krc", "scope": secret("settings") }]));
        snapshot.role_assignments.push(assignment("pid-id-fdai-console-krc", "Key Vault Secrets Officer", &secret("settings")));
        assert_eq!(console(&snapshot).0, "verified");
        snapshot.role_assignments.truncate(2);
        snapshot.role_assignments.push(assignment("pid-id-fdai-console-krc", "Key Vault Secrets User", &format!("{group}/providers/Microsoft.KeyVault/vaults/kv-one")));
        assert_eq!(console(&snapshot).3, json!([]));
    }
}
