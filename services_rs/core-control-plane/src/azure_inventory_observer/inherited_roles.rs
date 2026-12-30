// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the role assignments a subscription inherits from its management groups and the tenant.
//!
//! The Resource Graph query of the inventory returns assignments in a subscription only. An
//! inherited assignment is stored once for each subscription it reaches, below that subscription,
//! so each subscription shows every role that opens its resources.

use super::*;
use futures_util::StreamExt as _;
use std::sync::{Mutex, PoisonError};

const MAX_CONCURRENT_READS: usize = 8;
const TIME_LIMIT: Duration = Duration::from_secs(45);
/// Sits between the subscription and the original ID in the ID of an inherited assignment.
const MARKER: &str = "inherited";

/// The scope of a stored inherited assignment. `None` for any other resource.
pub(super) fn scope_of_inherited(stored_id: &str) -> Option<&str> {
    let (scope, rest) = stored_id.split_once('/')?;
    rest.strip_prefix(MARKER)?.starts_with('/').then_some(scope)
}

/// The inherited assignments among the answer for one subscription, as inventory rows.
fn inherited_rows(subscription: &str, answer: Vec<Value>) -> Vec<Value> {
    let above = |row: &Value| {
        row["id"].as_str().is_some_and(|id| id.to_ascii_lowercase().starts_with("/providers/"))
    };
    answer
        .into_iter()
        .filter(above)
        .filter_map(|mut row| {
            let id = format!("/subscriptions/{subscription}/{MARKER}{}", row["id"].as_str()?);
            let fields = row.as_object_mut()?;
            fields.insert(String::from("id"), json!(id));
            fields.insert(String::from("subscriptionId"), json!(subscription));
            fields.insert(String::from("type"), json!("microsoft.authorization/roleassignments"));
            Some(row)
        })
        .collect()
}

/// The inherited assignments of the given subscriptions, and the scopes that were read in full.
/// A subscription that could not be read keeps the assignments stored before.
pub(super) async fn read_inherited_roles(
    arm_base: &str,
    token: &str,
    allow_loopback_test: bool,
    subscriptions: &[String],
) -> (Vec<Value>, BTreeSet<String>) {
    let found = Mutex::new((Vec::new(), BTreeSet::new()));
    let reads = futures_util::stream::iter(subscriptions.to_vec()).for_each_concurrent(
        MAX_CONCURRENT_READS,
        |subscription| {
            let found = &found;
            async move {
                // `atScope()` returns the assignments at the subscription and above it.
                let url = format!(
                    "{arm_base}/subscriptions/{subscription}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01&$filter=atScope()"
                );
                if let Ok(page) = list_arm_paginated(&url, token, allow_loopback_test).await {
                    if page.complete {
                        let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                        found.0.extend(inherited_rows(&subscription, page.rows));
                        found.1.insert(scope_prefix_for_subscription(&subscription));
                    }
                }
            }
        },
    );
    let _ = tokio::time::timeout(TIME_LIMIT, reads).await;
    found.into_inner().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inherited_assignment_is_stored_below_the_subscription_it_reaches() {
        let group = "/providers/Microsoft.Management/managementGroups/corp";
        let role = |scope: &str, name: &str| {
            json!({
                "id": format!("{scope}/providers/Microsoft.Authorization/roleAssignments/{name}"),
                "name": name,
                "type": "Microsoft.Authorization/roleAssignments",
                "properties": { "scope": if scope.is_empty() { "/" } else { scope }, "principalId": "p1" }
            })
        };
        let answer = vec![role(group, "a1"), role("", "a2"), role("/subscriptions/sub-1", "a3")];

        let rows = inherited_rows("sub-1", answer);

        assert_eq!(rows.len(), 2, "the inventory query returns the third one: {rows:?}");
        let subscription = scope_prefix_for_subscription("sub-1");
        for row in &rows {
            let (resources, links) = project_arg_row(row);
            let id = resources[0].neutral_id.as_str();
            assert_eq!(resources[0].neutral_type, "authorization.role-assignment");
            assert_eq!(resources[0].parent_id.as_deref(), Some(subscription.as_str()));
            assert_eq!(scope_of_inherited(id), Some(subscription.as_str()));
            assert!(
                links.iter().any(|l| l.from_id == id
                    && l.link_type == "authorization_targets"
                    && l.to_id == subscription),
                "{links:?}"
            );
        }
        let own = to_neutral_id("/subscriptions/sub-1/providers/Microsoft.Authorization/roleAssignments/a3");
        assert_eq!(scope_of_inherited(&own), None);
        assert_eq!(scope_of_inherited(&subscription), None);
    }
}
