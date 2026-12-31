// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The maintenance periods and the registered work that were in progress when an incident began.
//!
//! Work on a resource explains many incidents and proves none of them, so a case shows it as a
//! candidate and keeps its verdict.

use super::{cell_i64, DbHandle, Value};
use fdai_domain_core::{anti_hallucination::parse_rfc3339_epoch_secs, change_freeze::covering};
use serde_json::json;

/// Work that somebody started counts for one more day, because it can take longer than planned.
const WORK_SQL: &str = "SELECT window_id, title, scope_pattern, \
      floor(extract(epoch FROM end_utc) * 1000)::bigint::text, 'maintenance', \
      floor(extract(epoch FROM start_utc))::bigint, floor(extract(epoch FROM end_utc))::bigint \
    FROM change_window WHERE window_kind = 'maintenance' AND active AND end_utc > NOW() - INTERVAL '90 days' \
    UNION ALL SELECT change_id, summary, place, \
      floor(extract(epoch FROM planned_end_utc) * 1000)::bigint::text, 'work', \
      floor(extract(epoch FROM planned_start_utc))::bigint, \
      floor(extract(epoch FROM planned_end_utc + CASE WHEN state IN ('implementing', 'verifying') \
        THEN INTERVAL '1 day' ELSE INTERVAL '0' END))::bigint \
    FROM change_request, LATERAL (SELECT target_scope AS place \
      UNION SELECT jsonb_array_elements_text(CASE jsonb_typeof(affected_resources) \
        WHEN 'array' THEN affected_resources ELSE '[]' END)) places \
    WHERE state IN ('approved', 'implementing', 'verifying', 'closed', 'rolled_back') \
      AND planned_start_utc IS NOT NULL AND planned_end_utc > NOW() - INTERVAL '90 days' \
    ORDER BY 5 DESC, 6 DESC LIMIT 2000";

/// What was planned in the last 90 days.
pub(super) struct PlannedWork(Vec<Vec<Option<String>>>);

impl PlannedWork {
    /// A failed lookup shows no candidates.
    pub(super) async fn load(db: &DbHandle) -> Self {
        Self(db.query_single_readonly(WORK_SQL).await.map(|found| found.rows).unwrap_or_default())
    }

    /// The work that this resource was part of at this time.
    pub(super) fn at(&self, resource: &str, opened_at: &str) -> Value {
        let Some(opened) = parse_rfc3339_epoch_secs(opened_at) else { return json!([]) };
        let then: Vec<Vec<Option<String>>> = self
            .0
            .iter()
            .filter(|row| cell_i64(row, 5).is_some_and(|from| from <= opened))
            .filter(|row| cell_i64(row, 6).is_some_and(|until| opened < until))
            .cloned()
            .collect();
        json!(covering(&then, resource))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_incident_names_the_work_on_its_resource_at_that_time() {
        let graph = crate::repos::test_graph::TestGraph::create("rca_work", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE change_window (window_id text, window_kind text, title text, scope_pattern text, \
                   start_utc timestamptz, end_utc timestamptz, active boolean); \
                 INSERT INTO change_window VALUES \
                   ('win-1', 'maintenance', 'Patch day', 's/rg-a/*', now() - interval '5 h', now() - interval '3 h', true), \
                   ('win-2', 'freeze', 'Year end', '*', now() - interval '5 h', now() + interval '3 h', true); \
                 CREATE TABLE change_request (change_id text, summary text, state text, target_scope text, \
                   affected_resources jsonb, planned_start_utc timestamptz, planned_end_utc timestamptz); \
                 INSERT INTO change_request VALUES \
                   ('chg-1', 'New disk', 'closed', 's/rg-b/vm-1', '[\"s/rg-a/vm-1\"]', now() - interval '5 h', now() - interval '3 h'), \
                   ('chg-2', 'Late', 'implementing', 's/rg-a/vm-1', '[]', now() - interval '9 h', now() - interval '7 h'), \
                   ('chg-3', 'Refused', 'rejected', 's/rg-a/vm-1', '[]', now() - interval '5 h', now() - interval '3 h')",
            )
            .await;
        let work = PlannedWork::load(&graph.db).await;
        graph.remove().await;
        let ago = |hours: u64| {
            fdai_http_runtime::format_utc_rfc3339(fdai_contracts::digest::now_unix_secs() - hours * 3600)
        };
        let ids = |resource: &str, hours: u64| -> Vec<String> {
            let found = work.at(resource, &ago(hours));
            found.as_array().unwrap().iter().map(|w| w["window_id"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(ids("s/rg-a/vm-1", 4), ["chg-1", "chg-2", "win-1"]);
        assert_eq!(ids("s/rg-a/vm-1", 1), ["chg-2"], "work that nobody closed yet");
        assert_eq!(ids("s/rg-c/vm-1", 4), Vec::<String>::new());
        assert_eq!(work.at("s/rg-a/vm-1", "no time"), json!([]));
    }
}
