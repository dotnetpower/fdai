// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an Entra application record really changed. Entra writes "Certificates and secrets management"
//! for every new application and for every removed key too, and "Add app role assignment" for every
//! person who may open an application.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use serde_json::Value;

use super::account_creation_burst::normalize_entra_operation_name;
use super::m365_audit_detector::is_suspicious_temp_secret_name;

/// How the key list of an application differs before and after a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyListChange {
    /// The record has no readable key list, so it has to count as a possible new key.
    Unknown,
    /// The new key. Of several, the one with a suspicious name.
    Added(String),
    /// Every key was there before.
    NoneAdded,
}

fn text<'a>(prop: &'a Value, names: [&str; 2]) -> &'a str {
    names.iter().find_map(|n| prop.get(*n).and_then(Value::as_str)).unwrap_or("").trim()
}

fn key_id(key: &str) -> Option<&str> {
    let id = key.split("KeyIdentifier=").nth(1)?.split([',', ']']).next()?.trim();
    (!id.is_empty()).then_some(id)
}

/// Compares the key lists in the `modifiedProperties` of a record.
pub fn key_list_change<'a>(properties: impl IntoIterator<Item = &'a Value>) -> KeyListChange {
    let mut listed = false;
    for prop in properties {
        let name = text(prop, ["displayName", "Name"]).to_ascii_lowercase();
        let (old, new) = (text(prop, ["oldValue", "OldValue"]), text(prop, ["newValue", "NewValue"]));
        if name == "keydescription" {
            let lists = (serde_json::from_str::<Vec<String>>(old), serde_json::from_str::<Vec<String>>(new));
            let (Ok(old), Ok(new)) = lists else { return KeyListChange::Unknown };
            let known: BTreeSet<&str> = old.iter().filter_map(|k| key_id(k)).collect();
            let is_new = |k: &&String| key_id(k).is_none_or(|id| !known.contains(id));
            let added: Vec<&String> = new.iter().filter(is_new).collect();
            if let Some(key) = added.iter().find(|k| is_suspicious_temp_secret_name(k)).or(added.first()) {
                return KeyListChange::Added((*key).clone());
            }
            listed = true;
        } else if ["passwordcredential", "keycredential", "federatedidentitycredential"].iter().any(|n| name.contains(n))
            && !matches!(new, "" | "[]")
            && new != old
        {
            // Another credential changed in the same record.
            return KeyListChange::Unknown;
        }
    }
    if listed { KeyListChange::NoneAdded } else { KeyListChange::Unknown }
}

/// Whether a record of this name is written for a changed key list, whatever changed in it.
#[must_use]
pub fn is_key_list_operation(operation: &str) -> bool {
    operation.to_ascii_lowercase().contains("certificates and secrets")
}

/// A person or a group may open an application. Only a role for a service principal gives the
/// application itself access to data.
#[must_use]
pub fn is_app_role_for_people(operation: &str) -> bool {
    let op = normalize_entra_operation_name(operation);
    op.contains("add app role assignment") && (op.contains("to user") || op.contains("to group"))
}

#[cfg(test)]
#[path = "entra_app_changes_tests.rs"]
mod tests;
