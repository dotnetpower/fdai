// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Log queries that people saved because they gave a good answer. The chat proposes them again when a
//! question needs the same. Each one is one record (`chat:query:<id>`) that the whole installation shares,
//! and every change of it is in the audit log.

use super::regular_checks::is_id;
use super::*;
use serde::{Deserialize, Serialize};

const KEY: &str = "chat:query:";
pub(crate) const MOST: usize = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavedQuery {
    pub(crate) id: String,
    pub(crate) name: String,
    /// What it answers, in the words of the person. Empty when the name says it.
    pub(crate) about: String,
    /// The name or the Azure id of the place whose logs it reads.
    pub(crate) target: String,
    /// KQL. A `{word}` stands for a value that the question gives.
    pub(crate) query: String,
    pub(crate) hours: u32,
    pub(crate) by_name: String,
    pub(crate) created_at: i64,
}

/// The newest first.
pub(crate) async fn listed(db: &DbHandle) -> Result<Vec<SavedQuery>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the statement holds constants of this file only
    let sql = format!("SELECT value::text FROM state_kv WHERE starts_with(key, '{KEY}') ORDER BY (value->>'created_at')::bigint DESC, key LIMIT {MOST}");
    Ok(db.query_single_readonly(&sql).await?.rows.iter().filter_map(|row| serde_json::from_str(&cell_str(row, 0)).ok()).collect())
}

pub(crate) async fn read(db: &DbHandle, id: &str) -> Result<Option<SavedQuery>, String> {
    if !is_id(id) {
        return Ok(None);
    }
    Ok(listed(db).await?.into_iter().find(|saved| saved.id == id))
}

pub(crate) async fn save(db: &DbHandle, saved: &SavedQuery, by: &str) -> Result<(), String> {
    write(db, &saved.id, &serde_json::to_string(saved).map_err(|e| e.to_string())?, by).await
}

async fn write(db: &DbHandle, id: &str, value: &str, by: &str) -> Result<(), String> {
    let moment = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let once = format!("{id}:{}", fdai_contracts::digest::sha256_hex_raw(format!("{value}{moment}").as_bytes()));
    db.execute_audited_kv_mutation(&format!("{KEY}{id}"), value, by, "chat_saved_query", &once).await.map(|_| ())
}

/// The end of a query is in the audit log too.
pub(crate) async fn delete(db: &DbHandle, saved: &SavedQuery, by: &str) -> Result<(), String> {
    let mut last = serde_json::to_value(saved).map_err(|e| e.to_string())?;
    last["deleted"] = json!(true);
    write(db, &saved.id, &last.to_string(), by).await?;
    db.change_shared_chat_state(&format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(&format!("{KEY}{}", saved.id)))).await.map(|_| ())
}

#[cfg(test)]
#[path = "saved_queries_tests.rs"]
mod tests;
