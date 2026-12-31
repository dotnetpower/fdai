// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a freeze period and the planned work of people mean for FDAI.
//!
//! During a freeze, and while somebody works on a resource, a change that FDAI makes itself waits
//! until an administrator approves it. One administrator is enough. Undoing a change of FDAI never
//! waits, because it brings the earlier state back.
//!
//! An alert about a resource that somebody works on, or that is in a maintenance period, says so. It
//! is never kept back, because planned work also fails.

use crate::change_management::{scope_matches_pattern, scope_touches_pattern};
use serde_json::{json, Value};

/// The role that may let a change through a freeze, as the console writes it next to a decision.
pub const ADMINISTRATOR: &str = "owner";

macro_rules! periods {
    ($kinds:literal, $kind:literal) => {
        concat!(
            "SELECT window_id, title, scope_pattern, (extract(epoch FROM end_utc) * 1000)::bigint::text, '", $kind, "' \
             FROM change_window WHERE active AND window_kind IN (", $kinds, ") \
               AND start_utc <= statement_timestamp() AND end_utc > statement_timestamp()"
        )
    };
}

/// Approved requests whose time is now, and the ones that somebody started. Work that nobody closed
/// counts for one more day after its planned end, and then it is taken for forgotten.
macro_rules! work_in_progress {
    () => {
        "SELECT change_id, summary, place, (extract(epoch FROM planned_end_utc) * 1000)::bigint::text, 'work' \
         FROM change_request, LATERAL (SELECT target_scope AS place \
           UNION SELECT jsonb_array_elements_text(CASE jsonb_typeof(affected_resources) \
             WHEN 'array' THEN affected_resources ELSE '[]' END)) places \
         WHERE (state = 'approved' AND planned_start_utc <= statement_timestamp() \
             AND planned_end_utc > statement_timestamp()) \
           OR (state IN ('implementing', 'verifying') \
             AND COALESCE(planned_end_utc, updated_at) > statement_timestamp() - INTERVAL '1 day')"
    };
}

/// Reads the periods that forbid changes now, in the order that [`touching`] expects.
pub const ACTIVE_FREEZES_SQL: &str = concat!(periods!("'freeze', 'blackout'", "freeze"), " ORDER BY 4 DESC, 1");

/// The freezes, and the work of people that is in progress. Both hold a change of FDAI.
pub const ACTIVE_HOLDS_SQL: &str = concat!(
    periods!("'freeze', 'blackout'", "freeze"), " UNION ALL ", work_in_progress!(), " ORDER BY 5, 4 DESC, 1"
);

/// The maintenance periods, and the work of people that is in progress. Both can cause an alert.
pub const PLANNED_WORK_SQL: &str = concat!(
    periods!("'maintenance'", "maintenance"), " UNION ALL ", work_in_progress!(), " ORDER BY 5 DESC, 4 DESC, 1"
);

/// The periods and the work that name this resource, a group that holds it, something in it, or everything.
#[must_use]
pub fn touching(rows: &[Vec<Option<String>>], resource: &str) -> Vec<Value> {
    chosen(rows, |pattern| scope_touches_pattern(resource, pattern))
}

/// The periods and the work that this resource is part of. Work on one server says nothing about an
/// alert of its whole subscription.
#[must_use]
pub fn covering(rows: &[Vec<Option<String>>], resource: &str) -> Vec<Value> {
    chosen(rows, |pattern| !resource.trim().is_empty() && scope_matches_pattern(resource, pattern))
}

fn chosen(rows: &[Vec<Option<String>>], fits: impl Fn(&str) -> bool) -> Vec<Value> {
    let text = |row: &[Option<String>], at: usize| row.get(at).cloned().flatten().unwrap_or_default();
    let mut found: Vec<Value> = Vec::new();
    for row in rows {
        let (id, kind, pattern) = (text(row, 0), text(row, 4), text(row, 2));
        // A request names a resource itself. What is in the resource belongs to it.
        let whole = format!("{}/*", pattern.trim_end_matches('/'));
        let is_named = fits(&pattern) || (kind == WORK && !pattern.contains('*') && fits(&whole));
        if is_named && !found.iter().any(|known| known["window_id"] == id.as_str() && known["kind"] == kind.as_str()) {
            found.push(json!({"window_id": id, "title": text(row, 1), "kind": kind,
                "until_ms": text(row, 3).parse::<i64>().ok()}));
        }
    }
    found
}

/// The kind of an entry that stands for the work of a person.
const WORK: &str = "work";

/// Whether the work of a person is the only thing that holds a change.
#[must_use]
pub fn is_only_work(holds: &[Value]) -> bool {
    !holds.is_empty() && holds.iter().all(|hold| hold["kind"] == WORK)
}

/// The person who may let a change through a freeze, when this decision comes from one.
#[must_use]
pub fn administrator_of(decision: &Value) -> Option<&str> {
    let actor = decision["actor"].as_str().filter(|actor| !actor.is_empty())?;
    (decision["actor_role"] == ADMINISTRATOR).then_some(actor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_freeze_holds_what_is_inside_its_scope() {
        let row = |id: &str, scope: &str| {
            vec![Some(id.to_string()), Some("t".into()), Some(scope.to_string()), Some("5".into()), Some("freeze".into())]
        };
        let rows = [row("all", "*"), row("rg-a", "s/rg-a/*"), row("rg-b", "s/rg-b/*")];
        let ids = |resource: &str| {
            touching(&rows, resource).iter().map(|f| f["window_id"].clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids("S/rg-a/vm-1"), ["all", "rg-a"]);
        assert_eq!(ids("s/rg-c/vm-1"), ["all"]);
        assert_eq!(touching(&rows, "s/rg-c")[0]["until_ms"], 5);
    }

    #[test]
    fn work_holds_its_resource_with_everything_in_it_and_is_named_once() {
        let row = |id: &str, scope: &str| {
            vec![Some(id.to_string()), Some("t".into()), Some(scope.to_string()), None, Some("work".into())]
        };
        let rows = [row("chg-1", "s/rg-a"), row("chg-1", "s/rg-a/vm-1"), row("chg-2", "s/rg-b/vm-1")];
        let found = touching(&rows, "S/rg-a/vm-1/disk");
        assert_eq!(found.len(), 1);
        assert!(is_only_work(&found) && found[0]["until_ms"].is_null());
        assert_eq!(touching(&rows, "s/rg-b").len(), 1, "a change of the group touches the server");
        assert!(covering(&rows, "s/rg-b").is_empty(), "an alert of the group is not about the server");
        assert_eq!(covering(&rows, "s/rg-b/vm-1").len(), 1);
        assert!(touching(&rows, "s/rg-a2").is_empty() && covering(&rows, " ").is_empty());
        assert!(!is_only_work(&[]) && !is_only_work(&[json!({"kind": "freeze"}), json!({"kind": "work"})]));
    }

    #[test]
    fn only_a_recorded_owner_counts_as_administrator() {
        assert_eq!(administrator_of(&json!({"actor": "a", "actor_role": "owner"})), Some("a"));
        assert_eq!(administrator_of(&json!({"actor": "a", "actor_role": "approver"})), None);
        assert_eq!(administrator_of(&json!({"actor": "a"})), None, "an older console says nothing");
        assert_eq!(administrator_of(&json!({"actor": "", "actor_role": "owner"})), None);
    }
}
