// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Figures of the live monitoring screen, split by subscription.
//!
//! Every activity count on the screen comes from [`live_events_sql`], so the heatmap, the one-day
//! view and the live update cannot count the same record differently.

use super::{cell_i64, cell_str};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Subscription part of a resource reference: the neutral scope hash, the subscription id of an ARM
/// id, or an empty text when the reference names no subscription.
macro_rules! scope_of_ref_sql {
    ($reference:expr) => {
        concat!(
            "CASE WHEN ", $reference, " LIKE 'scope-%' THEN split_part(", $reference, ", '/', 1) \
             WHEN ", $reference, " ILIKE '/subscriptions/%' THEN LOWER(split_part(", $reference, ", '/', 3)) \
             ELSE '' END"
        )
    };
}

/// Activity since `$start`, one row per record. A change of a resource counts through the inventory journal:
/// its `Change` node is a second record of the same change. An approval counts once, when it is requested: the
/// parked request and the waiting action run are later records of the same request.
macro_rules! live_events_sql {
    ($start:literal) => {
        concat!(
            "SELECT created_at AS ts, mode = 'shadow' AS is_shadow, action_kind = 'hil.requested' AS is_hil, \
                    (action_kind LIKE '%deny%' OR action_kind LIKE '%block%') AS is_deny, false AS is_collected, \
                    COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', \
                             entry->>'target_resource_ref', entry->>'resource_ref', '') AS ref \
             FROM audit_log WHERE created_at >= ", $start, " \
             UNION ALL SELECT observed_at, false, false, false, true, COALESCE(resource_id, '') \
             FROM inventory_realtime_resource WHERE observed_at >= ", $start, " \
             UNION ALL SELECT recorded_at, false, false, false, true, COALESCE(subject_ref, '') \
             FROM inventory_observation_journal WHERE source_revision IS DISTINCT FROM 'filled' AND recorded_at >= ", $start, " \
             UNION ALL SELECT occurred_at, false, false, false, false, '' \
             FROM llm_invocation WHERE occurred_at >= ", $start, " \
             UNION ALL SELECT created_at, false, false, false, false, '' \
             FROM conversation_outbound_delivery WHERE created_at >= ", $start
        )
    };
}

macro_rules! live_buckets_sql {
    ($start:literal, $slot:expr) => {
        concat!(
            "SELECT ", $slot, " AS slot_utc, ", scope_of_ref_sql!("ref"), " AS scope, \
             count(*)::bigint, count(*) FILTER (WHERE is_shadow)::bigint, \
             count(*) FILTER (WHERE is_hil)::bigint, count(*) FILTER (WHERE is_deny)::bigint, \
             count(*) FILTER (WHERE is_collected)::bigint \
             FROM (", live_events_sql!($start), ") live_events \
             WHERE ts IS NOT NULL GROUP BY 1, 2 ORDER BY 1, 2"
        )
    };
}

macro_rules! slot_30m_sql {
    () => {
        "to_char(date_trunc('hour', ts AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:') || \
         CASE WHEN EXTRACT(MINUTE FROM ts AT TIME ZONE 'UTC') >= 30 THEN '30:00Z' ELSE '00:00Z' END"
    };
}

macro_rules! slot_5m_sql {
    () => {
        "to_char(date_trunc('hour', ts AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:') || \
         LPAD((FLOOR(EXTRACT(MINUTE FROM ts AT TIME ZONE 'UTC') / 5)::int * 5)::text, 2, '0') || ':00Z'"
    };
}

/// Half-hour slots of the seven-day heatmap.
pub(super) const WEEK_BUCKETS_SQL: &str =
    live_buckets_sql!("NOW() - INTERVAL '8 days'", slot_30m_sql!());

/// Five-minute slots of the one-day heatmap.
pub(super) const DAY_BUCKETS_SQL: &str =
    live_buckets_sql!("NOW() - INTERVAL '24 hours'", slot_5m_sql!());

/// Five-minute slots that a live update replaces on the screen. The window starts on a full hour:
/// a window that starts inside a slot sends a part of that slot, and the screen then shows the part
/// as the whole count.
pub(super) const RECENT_BUCKETS_SQL: &str = live_buckets_sql!(
    "date_trunc('hour', NOW()) - INTERVAL '2 hours'",
    slot_5m_sql!()
);

/// Resources, waiting approvals and open incidents of each subscription.
pub(super) const SCOPE_COUNTS_SQL: &str = concat!(
    "SELECT scope, SUM(res)::bigint, SUM(hil)::bigint, SUM(inc)::bigint FROM ( \
       SELECT ",
    scope_of_ref_sql!("id"),
    " AS scope, 1 AS res, 0 AS hil, 0 AS inc FROM ontology_resource WHERE ",
    crate::repos::resource_kinds::counted_resource_sql!(),
    " \
       UNION ALL SELECT ",
    scope_of_ref_sql!("COALESCE(kv.value->'action'->>'target_resource_ref', '')"),
    ", 0, 1, 0 FROM state_kv kv WHERE ",
    crate::repos::overview::hil_park_pending_predicate_sql!(),
    " UNION ALL SELECT ",
    scope_of_ref_sql!(
        "COALESCE(NULLIF(history->0->'entry'->>'target_ref', ''), \
         NULLIF(history->0->'entry'->>'resource_id', ''), history->0->'entry'->>'resource_ref', '')"
    ),
    ", 0, 0, 1 FROM operator_incident_projection WHERE ",
    crate::repos::overview::current_incident_sql!(),
    " AND ",
    crate::repos::overview::incident_state_sql!(),
    " NOT IN ('resolved', 'closed')) per_scope GROUP BY 1"
);

/// One entry per time slot, with the counts of each subscription under `by_scope` as
/// `[total, hil, deny, collected]`. Records without a subscription count only in the slot totals.
pub(super) fn activity_buckets(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    let mut slots: BTreeMap<String, ([i64; 5], Map<String, Value>)> = BTreeMap::new();
    for row in rows {
        let [total, shadow, hil, deny, collected] =
            [2, 3, 4, 5, 6].map(|column| cell_i64(row, column).unwrap_or(0));
        let (sums, by_scope) = slots.entry(cell_str(row, 0)).or_default();
        for (sum, value) in sums.iter_mut().zip([total, shadow, hil, deny, collected]) {
            *sum += value;
        }
        let scope = cell_str(row, 1);
        if !scope.is_empty() {
            by_scope.insert(scope, json!([total, hil, deny, collected]));
        }
    }
    slots
        .into_iter()
        .map(
            |(slot_utc, ([total, shadow, hil, deny, collected], by_scope))| {
                json!({
                    "slot_utc": slot_utc,
                    "total": total,
                    "shadow": shadow,
                    "hil": hil,
                    "deny": deny,
                    "collected": collected,
                    "by_scope": by_scope
                })
            },
        )
        .collect()
}

pub(super) fn total_events(buckets: &[Value]) -> i64 {
    buckets
        .iter()
        .filter_map(|bucket| bucket.get("total").and_then(Value::as_i64))
        .sum()
}

/// `{scope: {resources, hil_pending, open_incidents}}`; the empty key holds records without a
/// subscription.
pub(super) fn scope_counts(rows: &[Vec<Option<String>>]) -> Value {
    let counts: Map<String, Value> = rows
        .iter()
        .map(|row| {
            (
                cell_str(row, 0),
                json!({
                    "resources": cell_i64(row, 1).unwrap_or(0),
                    "hil_pending": cell_i64(row, 2).unwrap_or(0),
                    "open_incidents": cell_i64(row, 3).unwrap_or(0)
                }),
            )
        })
        .collect();
    Value::Object(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[&str]) -> Vec<Option<String>> {
        cells.iter().map(|cell| Some((*cell).to_string())).collect()
    }

    #[test]
    fn a_slot_adds_its_subscriptions_and_keeps_them_apart() {
        let buckets = activity_buckets(&[
            row(&["2026-12-28T10:45:00Z", "", "3", "3", "0", "0", "0"]),
            row(&["2026-12-28T10:45:00Z", "scope-a", "5", "1", "1", "0", "4"]),
            row(&["2026-12-28T10:45:00Z", "scope-b", "2", "0", "0", "0", "2"]),
            row(&["2026-12-28T10:50:00Z", "scope-a", "1", "0", "0", "0", "0"]),
        ]);
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0]["total"], 10);
        assert_eq!(buckets[0]["collected"], 6);
        assert_eq!(
            buckets[0]["by_scope"],
            json!({ "scope-a": [5, 1, 0, 4], "scope-b": [2, 0, 0, 2] })
        );
        assert_eq!(total_events(&buckets), 11);
    }

    #[test]
    fn a_live_update_sends_whole_slots_only() {
        assert!(RECENT_BUCKETS_SQL.contains("date_trunc('hour', NOW()) - INTERVAL '2 hours'"));
        assert!(!RECENT_BUCKETS_SQL.contains(">= NOW() - INTERVAL"));
    }

    #[test]
    fn an_approval_counts_once() {
        for sql in [WEEK_BUCKETS_SQL, DAY_BUCKETS_SQL, RECENT_BUCKETS_SQL] {
            assert!(sql.contains("action_kind = 'hil.requested' AS is_hil"));
            assert!(!sql.contains("hil_park"), "a parked request repeats hil.requested");
        }
    }

    #[test]
    fn a_change_counts_once() {
        for sql in [WEEK_BUCKETS_SQL, DAY_BUCKETS_SQL, RECENT_BUCKETS_SQL] {
            assert!(sql.contains("FROM inventory_observation_journal"));
            assert!(!sql.contains("operational_state_transition"), "the table has no writer");
            assert!(!sql.contains("ontology_resource"), "a Change node repeats a journal record");
        }
    }

    #[test]
    fn counts_of_records_without_a_subscription_stay_visible() {
        let counts = scope_counts(&[
            row(&["", "0", "0", "1"]),
            row(&["scope-a", "479", "17", "2"]),
        ]);
        assert_eq!(counts[""]["open_incidents"], 1);
        assert_eq!(counts["scope-a"]["resources"], 479);
    }
}
