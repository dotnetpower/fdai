// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Changes that a conversation asked for and that were made. Ten minutes later their values are compared
//! once, and one record for each change (`chat:after-change:<run>`) says how that ended.

use super::*;
use serde::{Deserialize, Serialize};

const KEY: &str = "chat:after-change:";
/// Ten minutes of values, and the minutes that Azure needs to show them.
const AFTER_SECS: u32 = 13 * 60;
/// A comparison that could not be made for a day is not made any more.
const UNTIL_SECS: u32 = 86_400;
const MOST: usize = 20;

/// One change that was made and not compared yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MadeChange {
    pub(crate) run_id: String,
    pub(crate) resource_ref: String,
    pub(crate) action_type: String,
    pub(crate) made_at: i64,
    pub(crate) session_id: String,
    pub(crate) owner: String,
    pub(crate) question: String,
}

/// How a comparison ended. The words are kept for the inbox.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Compared {
    pub(crate) run_id: String,
    pub(crate) session_id: String,
    pub(crate) owner: String,
    pub(crate) resource: String,
    /// `better`, `worse`, `same`, or `not_measured` for a resource that has no such values.
    pub(crate) result: String,
    pub(crate) summary_ko: String,
    pub(crate) summary_en: String,
    pub(crate) at: i64,
}

/// A change that was taken back, or only rehearsed, has nothing to compare. A deleted conversation gets nothing.
pub(crate) async fn due(db: &DbHandle) -> Result<Vec<MadeChange>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the statement holds constants of this file only
    let sql = format!(
        "SELECT run.value->>'run_id', run.value->>'resource_ref', run.value->>'action_type', extract(epoch FROM made.at)::bigint, \
           q.value->>'session_id', COALESCE(s.value->>'owner', ''), left(q.value->>'question', 300) \
         FROM agent_state run \
         JOIN state_kv q ON q.key = 'chat:question:' || substr(run.value->>'correlation_id', 6) \
         JOIN state_kv s ON s.key = 'chat:session:' || (q.value->>'session_id') AND COALESCE(s.value->>'deleted', '') <> 'true' \
         CROSS JOIN LATERAL (SELECT min(emitted_at) AS at FROM agent_event WHERE topic = 'object.action-run' \
           AND payload->>'run_id' = run.value->>'run_id' AND payload->>'state' = 'executed') made \
         WHERE run.agent = 'Thor' AND starts_with(run.key, 'run:') AND run.value->>'correlation_id' LIKE 'chat-%' \
           AND run.value->>'state' IN ('executed', 'succeeded', 'unverified', 'effect_missing', 'stopped') \
           AND COALESCE(run.value->>'drill', '') <> 'true' AND run.updated_at > now() - interval '2 days' \
           AND made.at BETWEEN now() - interval '{UNTIL_SECS} seconds' AND now() - interval '{AFTER_SECS} seconds' \
           AND NOT EXISTS (SELECT 1 FROM state_kv told WHERE told.key = '{KEY}' || (run.value->>'run_id')) \
         ORDER BY made.at LIMIT {MOST}"
    );
    let table = db.query_single_readonly(&sql).await?;
    let text = |row: &_, at| cell_str(row, at);
    Ok(table
        .rows
        .iter()
        .map(|row| MadeChange {
            run_id: text(row, 0),
            resource_ref: text(row, 1),
            action_type: text(row, 2),
            made_at: cell_i64(row, 3).unwrap_or(0),
            session_id: text(row, 4),
            owner: text(row, 5),
            question: text(row, 6),
        })
        .collect())
}

pub(crate) async fn save(db: &DbHandle, compared: &Compared) -> Result<(), String> {
    let value = serde_json::to_string(compared).map_err(|e| e.to_string())?;
    db.execute_audited_kv_mutation(&format!("{KEY}{}", compared.run_id), &value, "console-chat", "chat_after_change", &compared.run_id).await.map(|_| ())
}

/// The comparisons of the last week that were written into the conversations of this person.
pub(crate) async fn told_to(db: &DbHandle, viewer: &crate::access_gate::PrivateDataViewer) -> Result<Vec<Compared>, String> {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE starts_with(key, '{KEY}') AND value->>'result' <> 'not_measured' \
           AND updated_at > now() - interval '7 days' AND {} ORDER BY updated_at DESC LIMIT 50",
        viewer.owner_condition("COALESCE(value->>'owner', '')")
    );
    Ok(db.query_single_readonly(&sql).await?.rows.iter().filter_map(|row| serde_json::from_str(&cell_str(row, 0)).ok()).collect())
}

#[cfg(test)]
#[path = "after_changes_tests.rs"]
mod tests;
