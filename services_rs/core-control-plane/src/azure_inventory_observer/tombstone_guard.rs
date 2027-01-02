// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mass-Tombstone Protection Guard for Azure Inventory Observer.
//!
//! Azure Resource Graph silently RBAC-trims results and returns HTTP `200 OK` with `0` or fewer
//! rows when a Managed Identity's PIM activation expires or RBAC permissions shrink. Without a
//! protective guard, `persist_observed_rows` would delete all existing `ontology_resource`,
//! `ontology_finding`, and `ontology_link` rows as tombstones.
//!
//! This module implements a deterministic per-scope drop-ratio guard (fail-toward-safety) and
//! optional ARM permission re-verification to freeze tombstones and emit operational alerts.
#![deny(clippy::all)]

use super::{send_arm_json, ExistingRowMeta, ProjectedResource};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Minimum existing non-container resources in a scope before percentage-based drop guarding kicks in.
pub(super) const TOMBSTONE_GUARD_MIN_EXISTING: usize = 5;
/// Maximum fraction of existing resources allowed to be deleted in one cycle before freezing tombstones.
pub(super) const TOMBSTONE_GUARD_MAX_DROP_RATIO: f64 = 0.50;

/// Outcome of the deterministic mass-tombstone protection evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TombstoneGuardDecision {
    pub(super) frozen_scopes: BTreeSet<String>,
    pub(super) filtered_to_delete: Vec<(String, String, String)>,
    pub(super) frozen_count: usize,
    pub(super) reason_codes: Vec<String>,
    pub(super) summary_lines: Vec<String>,
}

/// Result of re-verifying what the identity may read after a suspicious drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SubscriptionAccessCheck {
    /// Everything in the scanned scope is readable, so a missing resource does not exist.
    FullRead,
    /// Some permission is present, but it does not cover every resource type.
    PartialRead,
    EmptyPermissions,
    AccessDenied(String),
    Unverified(String),
}

/// Whether one entry of the ARM permissions answer lets the identity read every resource type.
fn grants_full_read(entry: &Value) -> bool {
    let list = |field: &str| entry[field].as_array().map(Vec::as_slice).unwrap_or_default();
    let covers = |action: &Value| {
        action.as_str().is_some_and(|name| name == "*" || name.eq_ignore_ascii_case("*/read"))
    };
    let hides = |action: &Value| {
        let name = action.as_str().unwrap_or("*").to_ascii_lowercase();
        name == "*" || name.ends_with("/*") || name.ends_with("/read")
    };
    list("actions").iter().any(covers) && !list("notActions").iter().any(hides)
}

fn is_guard_countable_resource_type(neutral_type: &str) -> bool {
    // Not in the listing of a subscription, so their absence from it says nothing.
    !matches!(
        neutral_type,
        "subscription"
            | "resource-group"
            | "authorization.role-assignment"
            | "network.subnet"
            | "kubernetes-node-pool"
    )
}

/// Evaluates whether the candidate tombstone set `to_delete` exhibits a suspicious mass-drop
/// (PIM expiration, RBAC revocation, or partial ARG trimming) for any observed scope.
///
/// Rules (fail-toward-safety):
/// 1. If a scope had `existing_count > 0` countable resources and `observed_count == 0` with
///    `delete_count > 0`, freeze ALL tombstones in that scope immediately.
/// 2. If a scope had `existing_count >= TOMBSTONE_GUARD_MIN_EXISTING` and
///    `delete_count / existing_count >= TOMBSTONE_GUARD_MAX_DROP_RATIO`, freeze ALL tombstones
///    in that scope.
///
/// `released` names scopes whose drop is already confirmed, so nothing is frozen in them.
pub(super) fn evaluate_tombstone_guard(
    observed_scopes: &BTreeSet<String>,
    existing: &HashMap<String, ExistingRowMeta>,
    projected_by_id: &BTreeMap<String, ProjectedResource>,
    to_delete: Vec<(String, String, String)>,
    released: &BTreeSet<String>,
) -> TombstoneGuardDecision {
    if to_delete.is_empty() {
        return TombstoneGuardDecision {
            frozen_scopes: BTreeSet::new(),
            filtered_to_delete: to_delete,
            frozen_count: 0,
            reason_codes: Vec::new(),
            summary_lines: Vec::new(),
        };
    }

    let mut existing_counts: HashMap<String, usize> = HashMap::new();
    for (id, meta) in existing {
        if is_guard_countable_resource_type(&meta.neutral_type) {
            let scope = id.split('/').next().unwrap_or("").to_string();
            *existing_counts.entry(scope).or_insert(0) += 1;
        }
    }

    let mut observed_counts: HashMap<String, usize> = HashMap::new();
    for (id, rec) in projected_by_id {
        if is_guard_countable_resource_type(&rec.neutral_type) {
            let scope = id.split('/').next().unwrap_or("").to_string();
            *observed_counts.entry(scope).or_insert(0) += 1;
        }
    }

    let mut delete_counts: HashMap<String, usize> = HashMap::new();
    for (_, del_type, del_scope) in &to_delete {
        if is_guard_countable_resource_type(del_type) {
            *delete_counts.entry(del_scope.clone()).or_insert(0) += 1;
        }
    }

    let mut frozen_scopes: BTreeSet<String> = BTreeSet::new();
    let mut summary_lines: Vec<String> = Vec::new();

    for scope in observed_scopes {
        let ex_cnt = *existing_counts.get(scope).unwrap_or(&0);
        let obs_cnt = *observed_counts.get(scope).unwrap_or(&0);
        let del_cnt = *delete_counts.get(scope).unwrap_or(&0);
        if del_cnt == 0 || released.contains(scope) {
            continue;
        }
        let dropped_to_zero = ex_cnt > 0 && obs_cnt == 0;
        let ratio = if ex_cnt > 0 {
            (del_cnt as f64) / (ex_cnt as f64)
        } else {
            0.0
        };
        let exceeded_ratio =
            ex_cnt >= TOMBSTONE_GUARD_MIN_EXISTING && ratio >= TOMBSTONE_GUARD_MAX_DROP_RATIO;
        if dropped_to_zero || exceeded_ratio {
            frozen_scopes.insert(scope.clone());
            summary_lines.push(format!(
                "{scope}: existing={ex_cnt}, observed={obs_cnt}, candidate_delete={del_cnt} ({:.0}%)",
                ratio * 100.0
            ));
        }
    }

    if frozen_scopes.is_empty() {
        return TombstoneGuardDecision {
            frozen_scopes,
            filtered_to_delete: to_delete,
            frozen_count: 0,
            reason_codes: Vec::new(),
            summary_lines,
        };
    }

    let mut filtered_to_delete = Vec::with_capacity(to_delete.len());
    let mut frozen_count = 0_usize;
    for item in to_delete {
        if frozen_scopes.contains(&item.2) {
            frozen_count += 1;
        } else {
            filtered_to_delete.push(item);
        }
    }

    TombstoneGuardDecision {
        frozen_scopes,
        filtered_to_delete,
        frozen_count,
        reason_codes: vec![String::from("scope_access_lost_tombstone_frozen")],
        summary_lines,
    }
}

/// Whether ARM says that a resource group does not exist. ARM checks the permission first, so an
/// identity without access gets 403 instead.
pub(super) fn group_is_gone(error: &str) -> bool {
    error.contains("ARM HTTP 404") && error.contains("ResourceGroupNotFound")
}

/// Re-verifies what the identity may read in a subscription, or in each scanned `groups` of it. A
/// group that no longer exists hides nothing.
pub(super) async fn verify_scan_access_via_arm(
    arm_base: &str,
    token: &str,
    subscription_id: &str,
    groups: &[String],
) -> SubscriptionAccessCheck {
    let whole = format!("/subscriptions/{subscription_id}");
    let paths = if groups.is_empty() {
        vec![whole]
    } else {
        groups.iter().map(|group| format!("{whole}/resourceGroups/{group}")).collect()
    };
    for path in paths {
        let check = verify_access(arm_base, token, &path).await;
        if check == SubscriptionAccessCheck::FullRead {
            continue;
        }
        let url = format!("{}{path}?api-version=2021-04-01", arm_base.trim_end_matches('/'));
        let gone = !groups.is_empty()
            && send_arm_json(Method::GET, &url, token, None).await.is_err_and(|err| group_is_gone(&err));
        if !gone {
            return check;
        }
    }
    SubscriptionAccessCheck::FullRead
}

async fn verify_access(arm_base: &str, token: &str, path: &str) -> SubscriptionAccessCheck {
    let url = format!(
        "{}{path}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01",
        arm_base.trim_end_matches('/')
    );
    match send_arm_json(Method::GET, &url, token, None).await {
        Ok(val) => match val["value"].as_array().map(Vec::as_slice) {
            None | Some([]) => SubscriptionAccessCheck::EmptyPermissions,
            Some(entries) if entries.iter().any(grants_full_read) => SubscriptionAccessCheck::FullRead,
            Some(_) => SubscriptionAccessCheck::PartialRead,
        },
        Err(err) if err.contains("401") || err.contains("403") => {
            SubscriptionAccessCheck::AccessDenied(err)
        }
        Err(err) => SubscriptionAccessCheck::Unverified(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    fn make_existing(scope: &str, count: usize) -> HashMap<String, ExistingRowMeta> {
        let mut map = HashMap::new();
        for i in 0..count {
            map.insert(
                format!("{scope}/resource-group/rg-app/compute.vm/vm-{i}"),
                ExistingRowMeta {
                    neutral_type: String::from("compute.vm"),
                    fingerprint: format!("fp-{i}"),
                    updated_recently: false,
                    has_properties: true,
                    settings: None,
                    being_deleted: false,
            state: String::new(),
            revision: None,
                },
            );
        }
        map
    }

    fn make_projected(scope: &str, count: usize) -> BTreeMap<String, ProjectedResource> {
        let mut map = BTreeMap::new();
        for i in 0..count {
            let id = format!("{scope}/resource-group/rg-app/compute.vm/vm-{i}");
            map.insert(
                id.clone(),
                ProjectedResource {
                    neutral_id: id,
                    neutral_type: String::from("compute.vm"),
                    scope_prefix: String::from(scope),
                    parent_id: None,
                    provider_ref: format!("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-app/providers/Microsoft.Compute/virtualMachines/vm-{i}"),
                    envelope_json: json!({}),
                    compare_fingerprint: format!("fp-{i}"),
                },
            );
        }
        map
    }

    #[test]
    fn freezes_tombstones_when_subscription_drops_to_zero_on_pim_expiry() {
        let scope = "scope-aaa1112223334445";
        let observed_scopes = BTreeSet::from([String::from(scope)]);
        let existing = make_existing(scope, 3);
        let projected = BTreeMap::new();
        let to_delete: Vec<(String, String, String)> = existing
            .keys()
            .map(|id| (id.clone(), String::from("compute.vm"), String::from(scope)))
            .collect();

        let decision = evaluate_tombstone_guard(&observed_scopes, &existing, &projected, to_delete, &BTreeSet::new());
        assert!(decision.frozen_scopes.contains(scope));
        assert_eq!(decision.frozen_count, 3);
        assert!(decision.filtered_to_delete.is_empty());
        assert_eq!(
            decision.reason_codes,
            vec![String::from("scope_access_lost_tombstone_frozen")]
        );
    }

    #[test]
    fn freezes_tombstones_when_drop_ratio_exceeds_fifty_percent() {
        let scope = "scope-bbb1112223334445";
        let observed_scopes = BTreeSet::from([String::from(scope)]);
        let existing = make_existing(scope, 10);
        // Only 4 remain observed -> 6 deleted (60% >= 50%)
        let projected = make_projected(scope, 4);
        let to_delete: Vec<(String, String, String)> = (4..10)
            .map(|i| {
                (
                    format!("{scope}/resource-group/rg-app/compute.vm/vm-{i}"),
                    String::from("compute.vm"),
                    String::from(scope),
                )
            })
            .collect();

        let decision = evaluate_tombstone_guard(&observed_scopes, &existing, &projected, to_delete, &BTreeSet::new());
        assert!(decision.frozen_scopes.contains(scope));
        assert_eq!(decision.frozen_count, 6);
        assert!(decision.filtered_to_delete.is_empty());
    }

    #[test]
    fn only_an_unrestricted_read_permission_covers_every_resource() {
        for (entry, full) in [
            (json!({ "actions": ["*/read"], "notActions": [] }), true),
            (json!({ "actions": ["*"], "notActions": ["Microsoft.Authorization/*/Write"] }), true),
            (json!({ "actions": ["*"], "notActions": ["Microsoft.KeyVault/*"] }), false),
            (json!({ "actions": ["*/read"], "notActions": ["Microsoft.Sql/servers/read"] }), false),
            (json!({ "actions": ["Microsoft.Compute/*/read"], "notActions": [] }), false),
            (json!({}), false),
        ] {
            assert_eq!(grants_full_read(&entry), full, "{entry}");
        }
    }

    #[test]
    fn allows_normal_small_churn_while_isolating_frozen_scope() {
        let healthy_scope = "scope-healthy00000001";
        let broken_scope = "scope-broken000000002";
        let observed_scopes = BTreeSet::from([
            String::from(healthy_scope),
            String::from(broken_scope),
        ]);
        let mut existing = make_existing(healthy_scope, 10);
        existing.extend(make_existing(broken_scope, 10));

        // healthy_scope loses 1 of 10 (10% -> allowed), broken_scope loses 8 of 10 (80% -> frozen)
        let mut projected = make_projected(healthy_scope, 9);
        projected.extend(make_projected(broken_scope, 2));

        let mut to_delete = vec![(
            format!("{healthy_scope}/resource-group/rg-app/compute.vm/vm-9"),
            String::from("compute.vm"),
            String::from(healthy_scope),
        )];
        for i in 2..10 {
            to_delete.push((
                format!("{broken_scope}/resource-group/rg-app/compute.vm/vm-{i}"),
                String::from("compute.vm"),
                String::from(broken_scope),
            ));
        }

        let decision = evaluate_tombstone_guard(&observed_scopes, &existing, &projected, to_delete, &BTreeSet::new());
        assert!(!decision.frozen_scopes.contains(healthy_scope));
        assert!(decision.frozen_scopes.contains(broken_scope));
        assert_eq!(decision.frozen_count, 8);
        assert_eq!(decision.filtered_to_delete.len(), 1);
        assert_eq!(decision.filtered_to_delete[0].2, healthy_scope);
    }
}
