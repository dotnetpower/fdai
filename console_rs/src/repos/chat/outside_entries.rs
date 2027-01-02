// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a person posted to another service (`chat:outside-entry:<id>`), so that its state can be looked up
//! again: where it stands, its key, and the state that the service named last. The text of the entry stays
//! there and is not kept here. The posting itself is in the audit log. A row goes after half a year.

use super::*;
use serde::{Deserialize, Serialize};

const KEY: &str = "chat:outside-entry:";
pub(crate) const MOST: usize = 50;
const KEPT_DAYS: u32 = 180;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct OutsideEntry {
    pub(crate) id: String,
    /// The person who posted it. Nobody else sees it here.
    pub(crate) owner: String,
    pub(crate) at: String,
    /// The number of a connected server, or the id of a connected repository.
    pub(crate) connection: String,
    /// The address behind it on that day. Another server can take the same number later.
    pub(crate) address: String,
    pub(crate) name: String,
    /// The tool that made it.
    pub(crate) tool: String,
    pub(crate) title: String,
    pub(crate) link: Option<String>,
    /// How the service calls it, such as `OPS-12` or `7`.
    pub(crate) key: String,
    /// Where it stands there, such as the site or the repository.
    pub(crate) place: Value,
    /// The state in the word of the service. Empty until it was read.
    pub(crate) state: String,
    pub(crate) done: bool,
    pub(crate) checked_at: i64,
    /// Why the last look brought nothing.
    pub(crate) problem: String,
}

pub(crate) async fn save(db: &DbHandle, one: &OutsideEntry) -> Result<(), String> {
    let value = serde_json::to_string(one).map_err(|e| e.to_string())?;
    let (key, value) = (pg_quote_literal(&format!("{KEY}{}", one.id)), pg_quote_literal(&value));
    db.change_shared_chat_state(&format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {value}::jsonb, now()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()"
    )).await.map(|_| ())
}

/// A new entry, and the end of the ones that nobody asks about any more.
pub(crate) async fn add(db: &DbHandle, one: &OutsideEntry) -> Result<(), String> {
    save(db, one).await?;
    db.change_shared_chat_state(&format!("DELETE FROM state_kv WHERE starts_with(key, '{KEY}') AND (value->>'at')::timestamptz < now() - interval '{KEPT_DAYS} days'")).await.map(|_| ())
}

/// The entries of one person, the newest first.
pub(crate) async fn of_person(db: &DbHandle, owner: &str) -> Result<Vec<OutsideEntry>, String> {
    let owner = pg_quote_literal(owner);
    let sql = format!("SELECT value::text FROM state_kv WHERE starts_with(key, '{KEY}') AND COALESCE(value->>'owner', '') = {owner} ORDER BY value->>'at' DESC, key LIMIT {MOST}");
    Ok(db.query_single_readonly(&sql).await?.rows.iter().filter_map(|row| serde_json::from_str(&cell_str(row, 0)).ok()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_person_sees_only_their_own_entries_and_old_ones_go() {
        let graph = crate::repos::test_graph::TestGraph::create("outside_entries", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())").await;
        let db = graph.writable();
        let one = |id: &str, owner: &str, at: &str| OutsideEntry { id: id.into(), owner: owner.into(), at: at.into(), key: "OPS-1".into(), ..OutsideEntry::default() };
        let now = crate::domains::chat::now_utc_iso();
        save(&db, &one("old", "ann", "2020-01-01T00:00:00Z")).await.expect("old");
        add(&db, &one("a", "ann", &now)).await.expect("a");
        add(&db, &one("b", "bo", &now)).await.expect("b");
        let mut changed = one("a", "ann", &now);
        changed.state = "It's done".into();
        save(&db, &changed).await.expect("change");
        assert_eq!(of_person(&db, "ann").await.expect("list"), [changed]);
        assert_eq!(of_person(&db, "bo' OR '1'='1").await.expect("list"), []);
    }
}
