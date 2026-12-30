// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Decides which Activity Log events the inventory journal keeps.
//!
//! Azure keeps the whole log for 90 days. The journal keeps what somebody asks about later: what was
//! done, by whom, and how it ended. One operation is one row, although Azure logs its start, its
//! acceptance, and its result. Reading the same thing again and again is one row a day.
//!
//! Alerts, threat rules, the change series, and the mandatory controls get every event before this
//! choice, so nothing here can hide one from them.

use super::{sha256_hex, ActivityLogEventItem};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Every read overlaps the one before it by 30 minutes. An operation that shows no result shortly before it
/// leaves that window is recorded as still running, so that a long or stuck one is not missing.
pub(super) const RUNNING_IS_RECORDED_AFTER_S: i64 = 20 * 60;
/// Longer than two reads overlap, so an event is handled once.
const REMEMBERED_FOR: Duration = Duration::from_secs(45 * 60);
const MAX_REMEMBERED: usize = 200_000;

/// A start or an acceptance. The result follows in an event of its own.
fn is_in_progress(ev: &ActivityLogEventItem) -> bool {
    let is = |word: &str| ev.operation_status.eq_ignore_ascii_case(word);
    !reports_health(ev) && ["started", "accepted", "running", "inprogress", "in progress", "creating", "updating"].iter().any(|word| is(word))
}

/// Health events report how a problem develops, so each of their states counts.
fn reports_health(ev: &ActivityLogEventItem) -> bool {
    let operation = ev.operation.to_ascii_lowercase();
    operation.starts_with("microsoft.resourcehealth/") || operation.starts_with("microsoft.servicehealth/")
}

/// The outage judgment needs a request to stop or start a machine as soon as somebody makes it.
fn asks_for_power(ev: &ActivityLogEventItem) -> bool {
    let operation = ev.operation.to_ascii_lowercase();
    operation.starts_with("microsoft.compute/virtualmachines/")
        && ["deallocate", "poweroff", "restart", "start", "evictspotvm"]
            .iter()
            .any(|verb| operation.ends_with(&format!("/{verb}/action")))
}

/// Reads, checks, and notices that repeat without changing anything.
fn repeats(ev: &ActivityLogEventItem) -> bool {
    let operation = ev.operation.to_ascii_lowercase();
    let action = operation.strip_suffix("/action").and_then(|rest| rest.rsplit('/').next()).unwrap_or("");
    operation.ends_with("/read")
        || operation.starts_with("microsoft.advisor/")
        || operation.starts_with("microsoft.insights/activitylogalerts/")
        || ["audit", "auditifnotexists", "getauthtoken"].contains(&action)
        || action.starts_with("list")
}

/// Whether [`record_key`] can answer `None` now and a key in a later cycle.
pub(super) fn may_be_recorded_later(ev: &ActivityLogEventItem) -> bool {
    is_in_progress(ev) && !repeats(ev) && !asks_for_power(ev)
}

/// The same operation on the same resource. Older events name no correlation.
fn operation_of(ev: &ActivityLogEventItem) -> (String, String, String) {
    (ev.correlation_id.to_ascii_lowercase(), ev.operation.to_ascii_lowercase(), ev.resource_id.to_ascii_lowercase())
}

/// The operations whose result is among the events.
pub(super) fn finished_operations(events: &[ActivityLogEventItem]) -> HashSet<(String, String, String)> {
    events.iter().filter(|ev| !is_in_progress(ev)).map(operation_of).collect()
}

/// The key of the row that keeps this event, or `None` when the journal needs none. Events with one
/// key are the same fact, and only the first is stored. `running_since` is the newest time at which
/// an unfinished operation is recorded.
pub(super) fn record_key(
    ev: &ActivityLogEventItem,
    finished: &HashSet<(String, String, String)>,
    running_since: &str,
) -> Option<String> {
    let (correlation, operation, resource) = operation_of(ev);
    let status = ev.operation_status.to_ascii_lowercase();
    let caller = ev.caller.to_ascii_lowercase();
    let same = |kind: &str, parts: &[&str]| {
        Some(format!("azure-activity-log:{kind}:{}", sha256_hex(parts.join("\n").as_bytes())))
    };
    if repeats(ev) {
        if is_in_progress(ev) {
            return None;
        }
        let day = ev.timestamp.get(..10).unwrap_or("");
        return same("day", &[day, &operation, &resource, &caller, &status]);
    }
    if is_in_progress(ev) && !asks_for_power(ev) {
        // Both times are UTC in the same form, and 19 characters reach to the second.
        let is_old = ev.timestamp.get(..19).is_some_and(|at| running_since.get(..19).is_some_and(|limit| at <= limit));
        if !is_old || finished.contains(&operation_of(ev)) {
            return None;
        }
        let started = if correlation.is_empty() { ev.event_id.as_str() } else { "" };
        return same("running", &[&correlation, &operation, &resource, started]);
    }
    if correlation.is_empty() {
        return Some(format!("azure-activity-log:{}", ev.event_id));
    }
    // Azure logs some deletions twice, for the person and for the service that did it for them.
    same("done", &[&correlation, &operation, &resource, &status, &caller])
}

/// Every read returns the events of the overlap again. This remembers the ones that were
/// stored, so a cycle works only on new ones. After a restart they are stored again without effect.
fn stored_events() -> &'static Mutex<HashMap<String, Instant>> {
    static STORED: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    STORED.get_or_init(Mutex::default)
}

pub(super) fn was_stored(event_id: &str) -> bool {
    let stored = stored_events().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    stored.get(event_id).is_some_and(|at| at.elapsed() < REMEMBERED_FOR)
}

pub(super) fn remember_stored(event_id: &str) {
    let mut stored = stored_events().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if stored.len() >= MAX_REMEMBERED {
        stored.retain(|_, at| at.elapsed() < REMEMBERED_FOR);
        if stored.len() >= MAX_REMEMBERED {
            return;
        }
    }
    stored.insert(event_id.to_string(), Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::parse_activity_log_events;
    use fdai_http_runtime::serde_json::{json, Value};

    const VM: &str = "Microsoft.Compute/virtualMachines";

    fn event(id: &str, correlation: &str, operation: &str, status: &str, minute: u32) -> Value {
        json!({
            "eventDataId": id, "correlationId": correlation, "operationName": { "value": operation },
            "status": { "value": status }, "eventTimestamp": format!("2026-12-26T00:{minute:02}:00Z"), "caller": "a@example.com",
            "resourceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm"
        })
    }

    /// The events that get a row of their own when the time is 00:30.
    fn kept(events: &[Value]) -> Vec<String> {
        let events = parse_activity_log_events(&json!({ "value": events }), "s", false);
        let finished = finished_operations(&events);
        let mut keys = HashSet::new();
        events
            .iter()
            .filter(|ev| record_key(ev, &finished, "2026-12-26T00:10:00Z").is_some_and(|key| keys.insert(key)))
            .map(|ev| ev.event_id.clone())
            .collect()
    }

    #[test]
    fn one_operation_is_one_row_with_its_result() {
        let write = format!("{VM}/write");
        let events = [
            event("result", "c1", &write, "Succeeded", 5),
            event("again", "c1", &write, "Succeeded", 4),
            event("accepted", "c1", &write, "Accepted", 3),
            event("started", "c1", &write, "Started", 2),
            event("next", "c2", &write, "Failed", 6),
        ];
        assert_eq!(kept(&events), ["result", "next"]);
        let mut service = event("service", "c1", &write, "Succeeded", 5);
        service["caller"] = json!("the-service");
        assert_eq!(kept(&[events[0].clone(), service]), ["result", "service"]);
    }

    #[test]
    fn an_operation_without_a_result_is_recorded_once_it_takes_long() {
        let write = format!("{VM}/write");
        let events = [
            event("new", "c1", &write, "Started", 25),
            event("long", "c2", &write, "Accepted", 6),
            event("long-start", "c2", &write, "Started", 5),
        ];
        assert_eq!(kept(&events), ["long"]);
    }

    #[test]
    fn power_requests_and_health_states_are_recorded_at_once() {
        let events = [
            event("stop", "c1", &format!("{VM}/deallocate/action"), "Started", 29),
            event("stopped", "c1", &format!("{VM}/deallocate/action"), "Succeeded", 29),
            event("health", "c2", "Microsoft.Resourcehealth/healthevent/InProgress/action", "In Progress", 29),
        ];
        assert_eq!(kept(&events), ["stop", "stopped", "health"]);
    }

    #[test]
    fn repeated_reads_are_one_row_a_day_and_a_refused_one_is_its_own() {
        let list = "Microsoft.Storage/storageAccounts/listKeys/action";
        let events = [
            event("first", "c1", list, "Succeeded", 1),
            event("second", "c2", list, "Succeeded", 2),
            event("began", "c2", list, "Started", 2),
            event("refused", "c3", list, "Failed", 3),
            event("policy", "c4", "Microsoft.Authorization/policies/audit/action", "Succeeded", 3),
        ];
        assert_eq!(kept(&events), ["first", "refused", "policy"]);
    }
}
