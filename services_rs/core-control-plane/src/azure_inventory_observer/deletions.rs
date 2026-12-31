// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the inventory must remember to delete resources correctly.
//!
//! Resource Graph answers minutes late. A resource that the ARM listing already showed as deleted
//! would come back from it, be deleted again, and come back again. So deletions found by the ARM
//! listing are remembered until Resource Graph has caught up. The memory also keeps since when the
//! mass deletion guard holds a scope, because a held deletion is released once the identity can
//! still read the whole scope and the resources stayed away for long enough.
#![deny(clippy::all)]

use super::{pg_quote_literal, ExistingRowMeta, PgWireClient, SyncLane};
use super::NON_TOP_LEVEL_RESOURCE_TYPES;
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MEMORY_KEY: &str = "inventory-observer:deletion-memory";
/// How long Resource Graph may still return a resource that ARM no longer lists.
const GRAPH_LAG_MS: i64 = 30 * 60 * 1_000;
/// How long a suspicious drop must last before a verified identity may confirm it.
const HOLD_MS: i64 = 10 * 60 * 1_000;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(super) struct DeletionMemory {
    /// Resources that the ARM listing showed as deleted, with the time of the deletion.
    deleted: BTreeMap<String, i64>,
    /// `lane|scope` with the time since when the guard holds its deletions.
    holds: BTreeMap<String, i64>,
}

impl DeletionMemory {
    pub(super) async fn load(client: &mut PgWireClient, now_ms: i64) -> Result<Self, String> {
        let result = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {}",
                pg_quote_literal(MEMORY_KEY)
            ))
            .await?;
        let mut memory: Self = result
            .rows
            .first()
            .and_then(|row| serde_json::from_str(row.first()?.as_deref()?).ok())
            .unwrap_or_default();
        memory.deleted.retain(|_, at| now_ms - *at < GRAPH_LAG_MS);
        Ok(memory)
    }

    pub(super) async fn save(&self, client: &mut PgWireClient) -> Result<(), String> {
        let value = serde_json::to_string(self).map_err(|err| err.to_string())?;
        client
            .simple_query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                pg_quote_literal(MEMORY_KEY),
                pg_quote_literal(&value)
            ))
            .await
            .map(|_| ())
    }

    /// Whether ARM showed this resource, or one that it is a part of, as deleted.
    pub(super) fn is_deleted(&self, id: &str) -> bool {
        !self.deleted.is_empty() && lineage(id).any(|part| self.deleted.contains_key(part))
    }

    /// Record what the ARM listing deleted and what it shows again.
    pub(super) fn note_arm_listing<'a>(
        &mut self,
        deleted: impl IntoIterator<Item = &'a String>,
        listed: impl Fn(&str) -> bool,
        now_ms: i64,
    ) {
        self.deleted.retain(|id, _| !listed(id));
        self.deleted.extend(deleted.into_iter().map(|id| (id.clone(), now_ms)));
    }

    /// Update the holds of one lane. Returns the scopes held long enough to be released.
    pub(super) fn hold(
        &mut self,
        lane: SyncLane,
        observed: &BTreeSet<String>,
        frozen: &BTreeSet<String>,
        now_ms: i64,
    ) -> BTreeSet<String> {
        let key = |scope: &String| format!("{}|{scope}", lane.as_str());
        for scope in observed.difference(frozen) {
            self.holds.remove(&key(scope));
        }
        frozen
            .iter()
            .filter(|scope| now_ms - *self.holds.entry(key(scope)).or_insert(now_ms) >= HOLD_MS)
            .cloned()
            .collect()
    }
}

/// The id itself and every id that contains it, from the longest to the shortest.
fn lineage(id: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(id), |id| id.rfind('/').map(|end| &id[..end]))
}

/// The resource that a nested resource is a part of, when its id names one.
///
/// `scope/resource-group/rg/providers/ns/type/name/subtype/subname` is a part of `.../type/name`.
pub(super) fn parent_of_nested(id: &str) -> Option<&str> {
    let (group, path) = id.split_once("/providers/")?;
    // An extension resource, such as a role assignment, repeats `/providers/`.
    if path.contains("/providers/") || path.split('/').count() < 5 {
        return None;
    }
    let parent = lineage(id).nth(2)?;
    (parent.len() > group.len()).then_some(parent)
}

/// Stored parts of deleted resources, which no listing names on its own.
///
/// `gone` tells whether a container is neither stored nor observed after this cycle.
pub(super) fn orphans(
    existing: &HashMap<String, ExistingRowMeta>,
    eligible: impl Fn(&str, &ExistingRowMeta) -> bool,
    gone: impl Fn(&str) -> bool,
    resources_complete: bool,
) -> Vec<(String, String, String)> {
    existing
        .iter()
        .filter(|(id, meta)| {
            let kind = meta.neutral_type.as_str();
            NON_TOP_LEVEL_RESOURCE_TYPES.contains(&kind)
                && !matches!(kind, "subscription" | "resource-group")
                && eligible(id, meta)
        })
        .filter(|(id, _)| {
            let mut parts = id.match_indices('/').map(|(at, _)| at);
            let group = match (id.split('/').nth(1), parts.nth(2)) {
                (Some("resource-group"), Some(end)) => &id[..end],
                _ => return false,
            };
            gone(group) || (resources_complete && parent_of_nested(id).is_some_and(&gone))
        })
        .map(|(id, meta)| {
            let scope = id.split('/').next().unwrap_or("").to_string();
            (id.clone(), meta.neutral_type.clone(), scope)
        })
        .collect()
}

#[cfg(test)]
#[path = "deletions_pg_tests.rs"]
mod pg_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60_000;

    #[test]
    fn a_deleted_resource_hides_its_parts_until_arm_lists_it_again() {
        let mut memory = DeletionMemory::default();
        let vm = String::from("s/resource-group/rg/providers/c/virtualmachines/vm");
        memory.note_arm_listing([&vm], |_| false, 0);
        assert!(memory.is_deleted(&vm));
        assert!(memory.is_deleted(&format!("{vm}/extensions/e")));
        assert!(!memory.is_deleted(&format!("{vm}2")));
        assert!(!memory.is_deleted("s/resource-group/rg"));
        memory.note_arm_listing([], |id| id == vm, 1);
        assert!(!memory.is_deleted(&vm));
    }

    #[test]
    fn a_hold_ends_only_after_an_uninterrupted_drop_in_the_same_lane() {
        let mut memory = DeletionMemory::default();
        let scope = BTreeSet::from([String::from("s")]);
        let none = BTreeSet::new();
        let mut at = |lane, frozen, minute: i64| memory.hold(lane, &scope, frozen, minute * MINUTE);
        assert_eq!(at(SyncLane::ArmFast, &scope, 0), none);
        assert_eq!(at(SyncLane::ArgDeep, &none, 5), none);
        assert_eq!(at(SyncLane::ArmFast, &scope, 9), none);
        assert_eq!(at(SyncLane::ArmFast, &scope, 10), scope);
        assert_eq!(at(SyncLane::ArmFast, &none, 11), none);
        assert_eq!(at(SyncLane::ArmFast, &scope, 12), none);
    }

    #[test]
    fn only_parts_of_missing_resources_are_orphans() {
        let row = |kind: &str| ExistingRowMeta {
            neutral_type: String::from(kind),
            fingerprint: String::new(),
            updated_recently: false,
            has_properties: true,
            being_deleted: false,
            state: String::new(),
            revision: None,
        };
        let vm = |rg: &str, name: &str| format!("s/resource-group/{rg}/providers/c/virtualmachines/{name}");
        let command = |rg: &str, name: &str| format!("{}/runcommands/r", vm(rg, name));
        let role = format!("{}/providers/a/roleassignments/x", vm("rg", "gone"));
        let inherited = String::from("s/providers/a/roleassignments/y");
        let existing = HashMap::from([
            (command("rg", "here"), row("compute.vm-run-command")),
            (command("rg", "gone"), row("compute.vm-run-command")),
            (command("old", "here"), row("compute.vm-run-command")),
            (vm("old", "vm"), row("compute.vm")),
            (role, row("authorization.role-assignment")),
            (inherited, row("authorization.role-assignment")),
        ]);
        let present = [String::from("s/resource-group/rg"), vm("rg", "here")];
        let found = |complete| {
            let gone = |id: &str| !present.iter().any(|p| p == id);
            let mut ids: Vec<String> =
                orphans(&existing, |_, _| true, gone, complete).into_iter().map(|o| o.0).collect();
            ids.sort();
            ids
        };
        assert_eq!(found(false), [command("old", "here")]);
        assert_eq!(found(true), [command("old", "here"), command("rg", "gone")]);
    }
}
