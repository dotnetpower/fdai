// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the inventory must remember to delete resources correctly.
//!
//! Resource Graph answers late, usually by minutes and sometimes by days. A resource that the ARM listing
//! already showed as deleted would come back from it, raise its alerts, be deleted again, and come back
//! again. So deletions found by the ARM listing are remembered until Resource Graph has caught up, for as
//! long as the ARM listing keeps leaving the resource out. The memory also keeps since when the
//! mass deletion guard holds a scope, because a held deletion is released once the identity can
//! still read the whole scope and the resources stayed away for long enough.
#![deny(clippy::all)]

use super::{pg_quote_literal, ExistingRowMeta, PgWireClient, SyncLane};
use super::NON_TOP_LEVEL_RESOURCE_TYPES;
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MEMORY_KEY: &str = "inventory-observer:deletion-memory";
/// How long a deletion counts after the ARM listing confirmed it. It ends by itself, so that a resource
/// that exists again is not hidden for longer when the ARM listing fails.
const GRAPH_LAG_MS: i64 = 30 * 60 * 1_000;
/// How often the times in the memory are renewed. Doing it in every cycle would only write more.
const RENEW_MS: i64 = 10 * 60 * 1_000;
const RUN_STEP_MS: i64 = 5 * 60 * 1_000;
/// How long a suspicious drop must last before a verified identity may confirm it.
const HOLD_MS: i64 = 10 * 60 * 1_000;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(super) struct DeletionMemory {
    /// Resources that the ARM listing showed as deleted, with the time of the deletion.
    deleted: BTreeMap<String, i64>,
    /// Those of them that Resource Graph still returned, with the last time.
    returned: BTreeMap<String, i64>,
    /// When a scan last used this memory, to within `RUN_STEP_MS`.
    last_run: i64,
    /// `lane|scope` with the time since when the guard holds its deletions.
    holds: BTreeMap<String, i64>,
}

impl DeletionMemory {
    pub(super) async fn load(client: &mut PgWireClient) -> Result<Self, String> {
        let result = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {}",
                pg_quote_literal(MEMORY_KEY)
            ))
            .await?;
        let memory = result
            .rows
            .first()
            .and_then(|row| serde_json::from_str(row.first()?.as_deref()?).ok())
            .unwrap_or_default();
        Ok(memory)
    }

    /// The time without any scan does not count: after a night without the Core, Resource Graph can still
    /// return what was deleted in the evening. The first scan of either kind has to know that.
    pub(super) fn skip_stop(&mut self, now_ms: i64) {
        let stop = now_ms - self.last_run;
        if self.last_run > 0 && stop >= RENEW_MS {
            for at in self.deleted.values_mut().chain(self.returned.values_mut()) {
                *at = (*at + stop).min(now_ms);
            }
        }
        if stop >= RUN_STEP_MS {
            self.last_run = now_ms;
        }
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
    pub(super) fn is_deleted(&self, id: &str, now_ms: i64) -> bool {
        self.deletion_of(id, now_ms).is_some()
    }

    fn deletion_of<'a>(&self, id: &'a str, now_ms: i64) -> Option<&'a str> {
        if self.deleted.is_empty() {
            return None;
        }
        lineage(id).find(|part| self.deleted.get(*part).is_some_and(|at| now_ms - at < GRAPH_LAG_MS))
    }

    /// Record which deleted resources Resource Graph still returns.
    pub(super) fn note_graph_rows<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>, now_ms: i64) {
        for id in ids {
            let Some(part) = self.deletion_of(id, now_ms) else { continue };
            if self.returned.get(part).is_none_or(|at| now_ms - at >= RENEW_MS) {
                self.returned.insert(part.to_string(), now_ms);
            }
        }
    }

    /// Record what the ARM listing deleted and what it shows again. `read` tells whether the listing
    /// covered the scope of a resource.
    pub(super) fn note_arm_listing<'a>(
        &mut self,
        deleted: impl IntoIterator<Item = &'a String>,
        listed: impl Fn(&str) -> bool,
        read: impl Fn(&str) -> bool,
        now_ms: i64,
    ) {
        let returned = &self.returned;
        self.deleted.retain(|id, at| {
            if listed(id) {
                return false;
            }
            // Resource Graph returned it lately, so it can return it again.
            let is_stale = returned.get(id).is_some_and(|seen| *seen + 2 * RENEW_MS > *at);
            if read(id) && is_stale && now_ms - *at >= RENEW_MS {
                *at = now_ms;
            }
            now_ms - *at < GRAPH_LAG_MS
        });
        self.deleted.extend(deleted.into_iter().map(|id| (id.clone(), now_ms)));
        let deleted = &self.deleted;
        self.returned.retain(|id, _| deleted.contains_key(id));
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
        memory.note_arm_listing([&vm], |_| false, |_| true, 0);
        assert!(memory.is_deleted(&vm, 0));
        assert!(memory.is_deleted(&format!("{vm}/extensions/e"), 0));
        assert!(!memory.is_deleted(&format!("{vm}2"), 0));
        assert!(!memory.is_deleted("s/resource-group/rg", 0));
        memory.note_arm_listing([], |id| id == vm, |_| true, 1);
        assert!(!memory.is_deleted(&vm, 1));
    }

    #[test]
    fn a_deletion_counts_while_resource_graph_returns_the_resource_and_arm_does_not() {
        let id = String::from("s/resource-group/rg/providers/d/flexibleservers/db");
        let deleted = || {
            let mut memory = DeletionMemory { last_run: 1, ..Default::default() };
            memory.note_arm_listing([&id], |_| false, |_| true, 0);
            memory
        };
        // Both are read every minute. Resource Graph returns the resource until `last`.
        let run = |memory: &mut DeletionMemory, minutes: std::ops::Range<i64>, last: i64, is_read: bool| {
            let mut hidden_until = minutes.start;
            for minute in minutes {
                memory.skip_stop(minute * MINUTE);
                if minute <= last {
                    memory.note_graph_rows([&id], minute * MINUTE);
                }
                memory.note_arm_listing([], |_| false, |_| is_read, minute * MINUTE);
                if memory.is_deleted(&id, minute * MINUTE) {
                    hidden_until = minute;
                }
            }
            hidden_until
        };
        assert_eq!(run(&mut deleted(), 1..3000, 3000, true), 2999, "two days");
        let mut ended = deleted();
        assert!((130..200).contains(&run(&mut ended, 1..400, 120, true)));
        assert!(ended.deleted.is_empty() && ended.returned.is_empty(), "nothing is kept for longer than needed");
        assert_eq!(run(&mut deleted(), 1..400, 0, true), 29, "it never came back");
        assert_eq!(run(&mut deleted(), 1..400, 400, false), 29, "a scope that ARM does not show hides nothing for longer");
        // The Core was off for a night, also right after the deletion. Resource Graph can answer first.
        for off in 2..75 {
            let mut memory = deleted();
            run(&mut memory, 1..off, off, true);
            let on = off + 600;
            memory.skip_stop(on * MINUTE);
            assert!(memory.is_deleted(&id, on * MINUTE), "{off}");
            assert_eq!(run(&mut memory, on..on + 300, on + 300, true), on + 299, "{off}");
        }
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
            settings: None,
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
