// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The operating notes that people saved, as the notes screen and the AI chat read them.
//!
//! Three stores hold them: `operator_memory`, `user_memory_fact` and the notes written in the Console.
//! A deleted note is left out and an extended one lives longer, in both places the same.

use super::*;

/// The most notes read from one store.
const NOTES_PER_STORE: usize = 500;

pub struct SavedNotes {
    /// `memory_id`, `scope`, `scope_ref`, `category`, `body`, `expires_days`, `created_at`, `source_table`.
    /// An expired note is still in the list, with 0 days left.
    pub items: Vec<Value>,
    /// Deletions and extensions: key, record, time.
    pub(super) actions: Vec<(String, Value, String)>,
    pub(super) team_notes: usize,
    pub(super) personal_notes: usize,
}

/// Days left of a period that started at `created_at`. An expired note stays visible with 0 days.
fn days_left(total: Option<i64>, created_at: &str, now_epoch_secs: i64) -> Option<i64> {
    let elapsed = crate::repos::operations::parse_utc_iso_epoch_secs(created_at)
        .map_or(0, |start| (now_epoch_secs - start).max(0) / 86400);
    total.map(|days| (days - elapsed).max(0))
}

/// `None` when a store could not be read. `fact_owner` limits the personal notes to that person, and
/// `None` there is a local console, where one person owns everything.
pub async fn saved_notes(db: &DbHandle, fact_owner: Option<&str>) -> Option<SavedNotes> {
    let team_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the value is a constant number
        "SELECT id::text, scope_kind, scope_ref, category, body, coalesce(ttl_seconds, 0), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM operator_memory WHERE superseded_by IS NULL \
         ORDER BY created_at DESC LIMIT {NOTES_PER_STORE}"
    );
    let owner = owner_quote_literal(fact_owner);
    let personal_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the owner is a quoted literal
        "SELECT memory_id, category, body, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         coalesce(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
         CASE WHEN expires_at IS NOT NULL THEN GREATEST(0, CEIL(EXTRACT(EPOCH FROM (expires_at - now())) / 86400.0))::bigint ELSE NULL END \
         FROM user_memory_fact WHERE superseded_by IS NULL \
         AND principal_id = COALESCE({owner}, principal_id) \
         ORDER BY created_at DESC LIMIT {NOTES_PER_STORE}"
    );
    let (Ok(team), Ok(personal), Ok(actions), Ok(written)) = tokio::join!(
        db.query_single_readonly(&team_sql),
        db.query_single_readonly(&personal_sql),
        fetch_kv_prefix_list(db, "settings:memory:action:", 500),
        fetch_kv_prefix_list(db, "settings:memory:item:", 500),
    ) else {
        return None;
    };

    let mut deleted: HashSet<&str> = HashSet::new();
    let mut extended: HashMap<&str, i64> = HashMap::new();
    for (_, action, _) in &actions {
        let Some(id) = action["memory_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        match action["action"].as_str() {
            Some("delete") if action["confirmed"].as_bool() == Some(true) => {
                deleted.insert(id);
            }
            Some("extend") => {
                if let Some(days) = action["extend_days"].as_i64().filter(|days| *days > 0) {
                    extended.entry(id).or_insert(days);
                }
            }
            _ => {}
        }
    }
    let with_extension = |id: &str, days: Option<i64>| match (days, extended.get(id)) {
        (Some(days), Some(extra)) => Some(days + extra),
        (None, Some(extra)) => Some(*extra),
        (days, None) => days,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));

    let mut items: Vec<Value> = Vec::new();
    for r in &team.rows {
        let id = cell_str(r, 0);
        let ttl = cell_i64(r, 5).filter(|ttl| *ttl > 0).map(|ttl| (ttl / 86400).max(1));
        items.push(json!({
            "memory_id": id,
            "scope": cell_str(r, 1),
            "scope_ref": cell_str(r, 2),
            "category": cell_str(r, 3),
            "body": cell_str(r, 4),
            "expires_days": days_left(with_extension(&id, ttl), &cell_str(r, 6), now),
            "created_at": cell_str(r, 6),
            "source_table": "operator_memory"
        }));
    }
    for r in &personal.rows {
        let id = cell_str(r, 0);
        items.push(json!({
            "memory_id": id,
            "scope": "resource",
            "scope_ref": cell_str(r, 1),
            "category": cell_str(r, 1),
            "body": cell_str(r, 2),
            "expires_days": with_extension(&id, cell_i64(r, 5)),
            "created_at": cell_str(r, 3),
            "expires_at": cell_str(r, 4),
            "source_table": "user_memory_fact"
        }));
    }
    for (key, note, at) in &written {
        let id = note["memory_id"].as_str().unwrap_or(key.strip_prefix("settings:memory:item:").unwrap_or(key));
        let days = note["expires_days"].as_i64().or(Some(30));
        items.push(json!({
            "memory_id": id,
            "scope": note["scope"].as_str().unwrap_or("subscription"),
            "scope_ref": note["scope_ref"].as_str().unwrap_or("subscription"),
            "category": note["category"].as_str().unwrap_or("operator_note"),
            "body": note["body"].as_str().unwrap_or(""),
            "expires_days": days_left(with_extension(id, days), at, now),
            "created_at": at,
            "source_table": "state_kv"
        }));
    }
    items.retain(|item| !item["memory_id"].as_str().is_some_and(|id| deleted.contains(id)));
    Some(SavedNotes { items, team_notes: team.rows.len(), personal_notes: personal.rows.len(), actions })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::repos::{chat::operating_notes, test_graph::TestGraph};
    use fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup;

    #[test]
    fn a_note_counts_its_days_down_and_never_below_zero() {
        let start = "2026-12-01T00:00:00Z";
        let at = |days: i64| {
            crate::repos::operations::parse_utc_iso_epoch_secs(start).expect("time") + days * 86400
        };
        assert_eq!(days_left(Some(30), start, at(0)), Some(30));
        assert_eq!(days_left(Some(30), start, at(12)), Some(18));
        assert_eq!(days_left(Some(30), start, at(45)), Some(0));
        assert_eq!(days_left(None, start, at(45)), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_chat_reads_live_notes_and_only_the_personal_notes_of_the_person_who_asks() {
        let graph = TestGraph::create("saved_notes", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE operator_memory (id uuid, scope_kind text, scope_ref text, category text, body text, \
                   created_at timestamptz, superseded_by uuid, ttl_seconds int); \
                 CREATE TABLE user_memory_fact (principal_id text, memory_id text, category text, body text, \
                   created_at timestamptz, expires_at timestamptz, superseded_by text); \
                 CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now()); \
                 INSERT INTO operator_memory VALUES \
                   ('00000000-0000-0000-0000-000000000001', 'resource-group', 'rg-shop', 'forbidden-action', 'team: no restart', now(), NULL, NULL), \
                   ('00000000-0000-0000-0000-000000000002', 'resource-group', 'rg-shop', 'runbook-hint', 'team: expired', now() - interval '9 days', NULL, 86400), \
                   ('00000000-0000-0000-0000-000000000003', 'resource-group', 'rg-shop', 'runbook-hint', 'team: deleted', now(), NULL, NULL), \
                   ('00000000-0000-0000-0000-000000000004', 'resource-group', 'rg-shop', 'runbook-hint', 'team: extended', now() - interval '9 days', NULL, 86400); \
                 INSERT INTO user_memory_fact VALUES \
                   ('oid-kim', 'm1', 'context', 'kim: rg-shop is mine', now(), NULL, NULL), \
                   ('oid-lee', 'm2', 'context', 'lee: rg-shop is a secret', now(), NULL, NULL); \
                 INSERT INTO state_kv (key, value) VALUES \
                   ('settings:memory:item:c1', '{\"memory_id\":\"c1\",\"scope\":\"resource-group\",\"scope_ref\":\"rg-shop\",\"body\":\"console: Tuesdays only\"}'), \
                   ('settings:memory:action:1', '{\"memory_id\":\"00000000-0000-0000-0000-000000000003\",\"action\":\"delete\",\"confirmed\":true}'), \
                   ('settings:memory:action:2', '{\"memory_id\":\"00000000-0000-0000-0000-000000000004\",\"action\":\"extend\",\"extend_days\":30}')",
            )
            .await;
        let db = graph.writable();
        let lookup = EvidenceLookup {
            source: String::from("resource"),
            resource_groups: vec![String::from("rg-shop")],
            ..EvidenceLookup::default()
        };
        let read = operating_notes(&db, &[lookup], &[], Some("oid-kim")).await.expect("notes");
        let unrelated = operating_notes(&db, &[EvidenceLookup::default()], &[], Some("oid-kim")).await;
        drop(db);
        drop(graph);

        let text = read.lines.join("\n");
        for body in ["team: no restart", "team: extended", "kim: rg-shop is mine", "console: Tuesdays only"] {
            assert!(text.contains(body), "{body} is missing in {text}");
        }
        for body in ["team: expired", "team: deleted", "lee:"] {
            assert!(!text.contains(body), "{body} is in {text}");
        }
        assert_eq!((read.total, read.listed), (Some(4), 4));
        assert!(unrelated.is_none());
    }
}
