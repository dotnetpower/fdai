// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a freeze period means for the changes that FDAI makes itself.
//!
//! During a freeze such a change waits until an administrator approves it. One administrator is
//! enough. Undoing a change of FDAI never waits, because it brings the earlier state back.

use crate::change_management::scope_touches_pattern;
use serde_json::{json, Value};

/// The role that may let a change through a freeze, as the console writes it next to a decision.
pub const ADMINISTRATOR: &str = "owner";

/// Reads the periods that forbid changes now, in the order that [`touching`] expects.
pub const ACTIVE_FREEZES_SQL: &str = "SELECT window_id, title, scope_pattern, \
     (extract(epoch FROM end_utc) * 1000)::bigint::text FROM change_window \
     WHERE active AND window_kind IN ('freeze', 'blackout') \
       AND start_utc <= statement_timestamp() AND end_utc > statement_timestamp() \
     ORDER BY end_utc DESC, window_id";

/// The active freezes that name this resource, a group that holds it, or everything.
#[must_use]
pub fn touching(rows: &[Vec<Option<String>>], resource: &str) -> Vec<Value> {
    let text = |row: &[Option<String>], at: usize| row.get(at).cloned().flatten().unwrap_or_default();
    rows.iter()
        .filter(|row| scope_touches_pattern(resource, &text(row, 2)))
        .map(|row| {
            json!({"window_id": text(row, 0), "title": text(row, 1), "until_ms": text(row, 3).parse::<i64>().ok()})
        })
        .collect()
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
            vec![Some(id.to_string()), Some("t".into()), Some(scope.to_string()), Some("5".into())]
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
    fn only_a_recorded_owner_counts_as_administrator() {
        assert_eq!(administrator_of(&json!({"actor": "a", "actor_role": "owner"})), Some("a"));
        assert_eq!(administrator_of(&json!({"actor": "a", "actor_role": "approver"})), None);
        assert_eq!(administrator_of(&json!({"actor": "a"})), None, "an older console says nothing");
        assert_eq!(administrator_of(&json!({"actor": "", "actor_role": "owner"})), None);
    }
}
