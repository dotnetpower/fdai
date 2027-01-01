// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What was seen to work on real Azure resources. The executor can carry out more than this list
//! holds, so a person who approves a change can read whether anybody saw it work.
//!
//! The entries come from `executor_gateway::tests::live_proof`, where the Azure CLI reads every value
//! before the change, after it, and after the undo.

use crate::change::{azure_type, path_for_rule, targets};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

const LIST: &str = include_str!("azure_proofs.json");

/// One action on one Azure type.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub action: String,
    pub kind: String,
    /// `undone` when the old value came back, and `done` for a change that has no undo.
    #[serde(default)]
    pub seen: String,
    /// The day of the test.
    #[serde(default)]
    pub on: String,
    /// Why nobody could see it, for an entry without a day.
    #[serde(default)]
    pub open: String,
}

/// Every action and type of this release, seen or not.
#[must_use]
pub fn list() -> &'static [Proof] {
    static KNOWN: OnceLock<Vec<Proof>> = OnceLock::new();
    KNOWN.get_or_init(|| serde_json::from_str(LIST).unwrap_or_default())
}

/// What was seen for this action on a resource, as `{"seen": "undone", "on": "2027-01-01"}`, or null.
/// Azure keeps the tags of every resource in the same way, so one proof holds for all types.
#[must_use]
pub fn of(action: &str, resource: &str) -> Value {
    let kind = if resource.contains("/deployments/") && resource.contains("/namespaces/") {
        String::from(crate::workload::DEPLOYMENT)
    } else {
        azure_type(resource)
    };
    let fits = |known: &&Proof| {
        known.action == action && !known.on.is_empty() && (known.kind == kind || known.kind == "*")
    };
    let found = list().iter().find(fits);
    found.map_or(Value::Null, |known| json!({"seen": known.seen, "on": known.on}))
}

/// The same for the resource type that a rule names, such as `object-storage`.
#[must_use]
pub fn of_rule(action: &str, rule_type: &str) -> Value {
    of(action, &path_for_rule(rule_type))
}

/// The types of this action that were seen to work.
#[must_use]
pub fn proven_types(action: &str) -> Vec<&'static str> {
    let known = |kind: &str| list().iter().any(|one| {
        one.action == action && !one.on.is_empty() && (one.kind == kind || one.kind == "*")
    });
    targets(action).into_iter().filter(|kind| known(kind)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::EXECUTABLE_ACTIONS;

    #[test]
    fn the_list_names_every_change_of_the_executor_once_and_nothing_else() {
        let mut named: Vec<(&str, &str)> = list().iter().map(|one| (one.action.as_str(), one.kind.as_str())).collect();
        named.sort_unstable();
        let mut able: Vec<(&str, &str)> = EXECUTABLE_ACTIONS.iter().copied()
            .flat_map(|action| {
                let kinds = if action == "remediate.tag-add" { vec!["*"] } else { targets(action) };
                kinds.into_iter().map(move |kind| (action, kind))
            })
            .collect();
        able.sort_unstable();
        assert_eq!(named, able, "azure_proofs.json must name each change, with a day or with what is open");
        for one in list() {
            let seen = one.on.len() == 10 && matches!(one.seen.as_str(), "undone" | "done") && one.open.is_empty();
            let open = one.on.is_empty() && one.seen.is_empty() && !one.open.is_empty();
            assert!(seen || open, "{one:?}");
        }
    }

    #[test]
    fn a_proof_holds_for_its_type_only_and_a_tag_for_every_type() {
        let at = |kind: &str| format!("scope-0/resource-group/rg/providers/{kind}/x");
        assert_eq!(of("remediate.set-tls-policy", &at("microsoft.storage/storageaccounts"))["seen"], "undone");
        assert!(of("remediate.set-tls-policy", &at("microsoft.web/sites")).is_null());
        assert_eq!(of("remediate.tag-add", &at("microsoft.search/searchservices"))["seen"], "undone");
        let app = format!("{}/namespaces/shop/deployments/web", at("microsoft.containerservice/managedclusters"));
        assert_eq!(of("ops.restart-service", &app)["seen"], "done");
    }
}
