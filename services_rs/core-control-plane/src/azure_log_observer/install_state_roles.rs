// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Strong roles that an installation from Terraform gave.
//!
//! Terraform chooses the ID of each role assignment and keeps it in its state. So the installation hands Core
//! one proof for each of these assignments: a digest of the assignment, the account and the role. A record of
//! the Activity Log belongs to the installation only when its own request gives the same digest. Another
//! assignment has another ID, so no proof can cover it. A role that can give roles is never accepted.

use std::collections::{BTreeMap, BTreeSet};

use fdai_http_runtime::serde_json::{self, Map, Value};

use super::install_roles::{is_object_id, one_request, Done, InstallRecord, Own, ASSIGNMENT, DEFINITION};
use super::sha256_hex;

/// `<digest>,<digest>,...`, written by `infra/services/core-control-plane`.
const PROOFS_ENV: &str = "FDAI_INSTALLATION_ROLE_PROOFS";
const PROOF_LENGTH: usize = 32;
const MOST_PROOFS: usize = 100;

const ROLES: &[(&str, &str)] = &[
    ("b1ff04bb-8a4e-4dc4-8eb5-8693973ce19b", "Azure Kubernetes Service RBAC Cluster Admin"),
    ("25fbc0a9-bd7c-42a3-aa1a-3b75d497ee68", "Cognitive Services Contributor"),
    ("b86a8fe4-44ce-4948-aee5-eccb2c155cd7", "Key Vault Secrets Officer"),
    ("b7e6dc6d-f1e8-4753-8033-0f276bb0955b", "Storage Blob Data Owner"),
];

#[derive(Clone, Debug, Default)]
pub(super) struct Proofs(BTreeSet<String>);

impl Proofs {
    pub(super) fn load() -> Self {
        Self::read(&std::env::var(PROOFS_ENV).unwrap_or_default())
    }

    /// Nothing is accepted from a list that is not as the installation writes it.
    fn read(text: &str) -> Self {
        let all: BTreeSet<String> = text.split(',').map(|one| one.trim().to_ascii_lowercase()).filter(|one| !one.is_empty()).collect();
        let is_proof = |one: &String| one.len() == PROOF_LENGTH && one.bytes().all(|b| b.is_ascii_hexdigit());
        if all.len() > MOST_PROOFS || !all.iter().all(is_proof) {
            eprintln!("[azure-log-observer] {PROOFS_ENV} is not readable, so roles of the installation are reported one by one");
            return Self::default();
        }
        Self(all)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What the installation provably gave. `records` are in the order of time.
    pub(super) fn confirm(&self, records: &[&InstallRecord]) -> Vec<Done> {
        if self.is_empty() {
            return Vec::new();
        }
        let mut by_path: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (at, record) in records.iter().enumerate().filter(|(_, record)| record.path.contains(ASSIGNMENT)) {
            by_path.entry(&record.path).or_default().push(at);
        }
        by_path.into_values().filter_map(|of| self.role_done(records, &of)).collect()
    }

    fn role_done(&self, records: &[&InstallRecord], of: &[usize]) -> Option<Done> {
        let by = &records[*of.first()?].by;
        let (asked, _, last) = one_request(records, of, by).filter(|_| is_object_id(by))?;
        let (account, role) = account_and_role(asked.request.as_deref()?)?;
        let (_, name) = ROLES.iter().find(|(id, _)| *id == role)?;
        self.0.contains(&proof(&asked.path, &account, &role)).then(|| Done::new(Own::Role(name), records, of, last))
    }
}

/// The same as `installation_role_proofs` in `infra/outputs.tf`. All parts are in lower case.
fn proof(assignment: &str, account: &str, role: &str) -> String {
    sha256_hex(format!("{assignment}|{account}|{role}").as_bytes())[..PROOF_LENGTH].to_string()
}

/// Terraform writes more fields than the Azure CLI. They only narrow or describe the role. A key that is
/// there twice, in another spelling or escaped proves nothing.
fn account_and_role(request: &str) -> Option<(String, String)> {
    const KEYS: [&str; 6] = ["principalId", "principalType", "roleDefinitionId", "description", "condition", "conditionVersion"];
    let low = request.to_ascii_lowercase();
    let is_once = |key: &str| low.matches(&format!("\"{key}\"")).count() == 1;
    if request.contains('\\') || !["properties", "principalid", "roledefinitionid"].iter().all(|key| is_once(key)) {
        return None;
    }
    let body: Map<String, Value> = serde_json::from_str(request).ok()?;
    let properties = body.get("properties")?.as_object()?;
    if body.len() != 1 || !properties.keys().all(|key| KEYS.contains(&key.as_str())) {
        return None;
    }
    let text = |key: &str| properties.get(key).and_then(Value::as_str).map(str::to_ascii_lowercase);
    let definition = text("roleDefinitionId")?;
    let (_, role) = definition.split_once(DEFINITION)?;
    Some((text("principalId")?, role.to_string()))
}

#[cfg(test)]
#[path = "install_state_roles_tests.rs"]
mod tests;
