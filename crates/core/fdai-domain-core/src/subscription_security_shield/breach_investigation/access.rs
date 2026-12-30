// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Explains why Azure allowed an act, from the role assignments that are known.
//!
//! Azure adds up every role an identity holds, itself or through a group, at the resource or above it.
//! `NotActions` only shortens the role that contains it: another role can still allow the same act.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub use super::{AccessExplanation, AccessState, AccessWay};

/// One role assignment with what its role allows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleGrant {
    pub assignment_id: String,
    pub principal_id: String,
    pub role_name: String,
    pub role_definition_id: String,
    pub scope: String,
    pub actions: Vec<String>,
    pub not_actions: Vec<String>,
}

/// Whether an action pattern of a role covers an operation. `*` stands for any text.
#[must_use]
pub fn action_covers(pattern: &str, operation: &str) -> bool {
    let (pattern, operation) = (pattern.trim().to_ascii_lowercase(), operation.trim().to_ascii_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = operation.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else { return rest.is_empty() };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// Whether a role given at `scope` reaches `resource`.
#[must_use]
pub fn scope_reaches(scope: &str, resource: &str) -> bool {
    let (scope, resource) = (scope.trim().trim_end_matches('/').to_ascii_lowercase(), resource.trim().to_ascii_lowercase());
    // Which management group holds the subscription is not in the ID, but Azure lists only assignments
    // that apply to the subscription that was asked for.
    scope.is_empty() || scope.starts_with("/providers/microsoft.management/managementgroups/")
        || resource == scope || resource.strip_prefix(scope.as_str()).is_some_and(|rest| rest.starts_with('/'))
}

/// `groups` are the groups that the token of the caller named; `None` when they are not known.
/// `subscription_grants` must be the assignments that apply to the subscription of the resource.
#[must_use]
pub fn explain_access(
    subscription_grants: &[RoleGrant],
    identity: &str,
    groups: Option<&BTreeSet<String>>,
    operation: &str,
    resource: &str,
    now_ms: i64,
) -> AccessExplanation {
    let mut ways = Vec::new();
    let mut notes = BTreeSet::new();
    let mut excluded = false;
    let mut unknown_role = false;
    for g in subscription_grants {
        let through_group = groups.is_some_and(|all| all.iter().any(|id| id.eq_ignore_ascii_case(g.principal_id.trim())));
        if !(through_group || g.principal_id.trim().eq_ignore_ascii_case(identity.trim())) || !scope_reaches(&g.scope, resource) {
            continue;
        }
        if g.actions.is_empty() {
            unknown_role = true;
            continue;
        }
        if !g.actions.iter().any(|a| action_covers(a, operation)) {
            continue;
        }
        if g.not_actions.iter().any(|a| action_covers(a, operation)) {
            excluded = true;
            continue;
        }
        ways.push(AccessWay {
            role: if g.role_name.is_empty() { g.role_definition_id.clone() } else { g.role_name.clone() },
            assignment_id: g.assignment_id.clone(),
            scope: if g.scope.is_empty() { String::from("/") } else { g.scope.clone() },
            through_group,
            inherited: !g.scope.trim_end_matches('/').eq_ignore_ascii_case(resource.trim_end_matches('/')),
            activated: None,
            granted_at_ms: None,
            role_changed_at_ms: None,
        });
    }
    if excluded {
        notes.insert(if ways.is_empty() { "excluded_by_not_actions" } else { "not_actions_do_not_deny" });
    }
    if groups.is_none() {
        notes.insert("groups_not_known");
    }
    if unknown_role {
        notes.insert("role_content_not_known");
    }
    if ways.is_empty() {
        notes.insert("no_known_role_allows_it");
    }
    // The narrowest scope is the most telling, and a direct role before one of a group.
    ways.sort_by_key(|w| (w.through_group, core::cmp::Reverse(w.scope.len())));
    ways.truncate(5);
    AccessExplanation {
        state: if ways.is_empty() { AccessState::Unknown } else { AccessState::Explained },
        checked_at_ms: now_ms,
        ways,
        notes: notes.into_iter().map(String::from).collect(),
    }
}

/// The name of the role promises that it only looks.
#[must_use]
pub fn promises_only_reading(role: &str) -> bool {
    let role = role.to_ascii_lowercase();
    ["reader", "read only", "readonly", "read-only", "viewer", "monitor", "auditor", "읽기", "조회", "모니터"].iter().any(|w| role.contains(w))
}
