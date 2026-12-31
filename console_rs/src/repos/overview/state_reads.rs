// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! When the state of the resources was last read from Azure, for each subscription.
//!
//! A resource that did not change is not written again, so its own time says nothing about how old its
//! state is. The collector writes one time for each subscription instead. A state that was not read for
//! some minutes is shown as late, never as normal.

use crate::db::{cell_i64, cell_str, DbHandle};
use std::collections::HashMap;

/// Three minutes: the longest pause of the collector is two, and one read takes some seconds.
macro_rules! late_after_ms {
    () => {
        "180000"
    };
}

macro_rules! reads_sql {
    () => {
        "SELECT r.key AS scope, max(r.value::bigint) AS read_ms FROM state_kv k, \
         jsonb_each_text(COALESCE(k.value->(CASE k.key WHEN 'inventory-observer:state-read' THEN 'scopes_read' \
           ELSE 'scopes_read_in_depth' END), '{}'::jsonb)) r \
         WHERE k.key IN ('inventory-observer:state-read', 'inventory-observer:latest-status') GROUP BY r.key"
    };
}

const READS_SQL: &str = concat!(
    "SELECT scope, to_char(to_timestamp(read_ms / 1000) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ",
    "(read_ms < extract(epoch FROM now()) * 1000 - ", late_after_ms!(), ")::text, (read_ms / 1000)::text, ",
    "greatest(0, extract(epoch FROM now())::bigint - read_ms / 1000)::text ",
    "FROM (", reads_sql!(), ") reads ORDER BY scope"
);

/// Condition for a resource whose subscription was not read lately. One without any record is not late:
/// nothing is known about it.
pub(crate) const LATE_SQL: &str = concat!(
    "(split_part(id, '/', 1) IN (SELECT scope FROM (", reads_sql!(), ") reads ",
    "WHERE read_ms < extract(epoch FROM now()) * 1000 - ", late_after_ms!(), "))"
);

#[derive(Clone, Debug, Default)]
pub(crate) struct StateReads {
    /// Time, whether it is late, and its age in seconds, by scope.
    scopes: HashMap<String, (String, bool, i64)>,
    /// The scope that waits the longest decides what the whole screen can claim.
    oldest: Option<(i64, String)>,
}

impl StateReads {
    /// Empty when nothing is recorded.
    pub(crate) async fn load(db: &DbHandle) -> Self {
        let mut out = Self::default();
        for row in db.query_single_readonly(READS_SQL).await.map(|read| read.rows).unwrap_or_default() {
            let (scope, at, late) = (cell_str(&row, 0), cell_str(&row, 1), cell_str(&row, 2) == "true");
            let secs = cell_i64(&row, 3).unwrap_or(0);
            if out.oldest.as_ref().is_none_or(|(before, _)| secs < *before) {
                out.oldest = Some((secs, at.clone()));
            }
            out.scopes.insert(scope, (at, late, cell_i64(&row, 4).unwrap_or(0)));
        }
        out
    }

    fn of(&self, resource: &str) -> Option<&(String, bool, i64)> {
        self.scopes.get(resource.split('/').next().unwrap_or(""))
    }

    pub(crate) fn is_late(&self, resource: &str) -> bool {
        self.of(resource).is_some_and(|(_, late, _)| *late)
    }

    pub(crate) fn checked_at(&self, resource: &str) -> Option<&str> {
        self.of(resource).map(|(at, ..)| at.as_str())
    }

    pub(crate) fn age_secs(&self, resource: &str) -> Option<i64> {
        self.of(resource).map(|(_, _, age)| *age)
    }

    /// Each subscription that was not read lately, with the time of its last read.
    pub(crate) fn late(&self) -> Vec<(String, String)> {
        let mut late: Vec<_> = self.scopes.iter().filter(|(_, (_, late, _))| *late).map(|(scope, (at, ..))| (scope.clone(), at.clone())).collect();
        late.sort_unstable();
        late
    }

    /// `None` when no read is recorded, so a screen does not say that nothing is late.
    pub(crate) fn is_known(&self) -> bool {
        !self.scopes.is_empty()
    }

    pub(crate) fn oldest_read_epoch_ms(&self) -> Option<i64> {
        self.oldest.as_ref().map(|(secs, _)| secs * 1000)
    }

    pub(crate) fn oldest_read(&self) -> Option<&str> {
        self.oldest.as_ref().map(|(_, at)| at.as_str())
    }

    /// Changes exactly when a subscription becomes late or is read again.
    pub(crate) fn late_scopes(&self) -> String {
        self.late().into_iter().map(|(scope, _)| scope).collect::<Vec<_>>().join(",")
    }
}

/// The status that every screen shows for a resource, as SQL. It says the same as `resource_status_display`.
pub(crate) fn status_key_sql() -> String {
    let state = super::effective_resource_state_sql();
    let stateless = super::stateless_arm_collected_sql();
    let (stopped, moving) = (super::STOPPED_STATES_SQL, super::MOVING_STATES_SQL);
    format!(
        "(SELECT CASE \
           WHEN s.st IN ('failed', 'degraded', 'unhealthy') THEN 'sre' \
           WHEN s.st IN ('noncompliant', 'violated', 'exposed', 'quarantined', 'alert') THEN 'sec' \
           WHEN s.st = '' AND NOT {stateless} THEN 'neutral' \
           WHEN s.st = 'succeeded' AND properties->>'type' = 'compute.vm' THEN 'neutral' \
           WHEN {LATE_SQL} THEN 'delayed' \
           WHEN s.st IN {stopped} THEN 'stopped' \
           WHEN s.st = '' THEN 'stateless' \
           WHEN s.st IN {moving} THEN 'moving' \
           ELSE 'live' END FROM (SELECT {state} AS st OFFSET 0) s)"
    )
}
