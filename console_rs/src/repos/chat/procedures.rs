// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How the team works a kind of fault (`chat:procedure:<id>`), written down by its people. The look for a
//! cause follows a procedure that fits the question or the incident. A procedure gives no right: what
//! changes something still needs its own request and approval. Every change of one is in the audit log.

use super::regular_checks::is_id;
use super::*;
use serde::{Deserialize, Serialize};

const KEY: &str = "chat:procedure:";
pub(crate) const MOST: usize = 30;
pub(crate) const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];
/// The incidents of this time show whether a procedure fits.
pub(crate) const PAST_DAYS: u32 = 30;
const MOST_PAST: usize = 1000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Procedure {
    pub(crate) id: String,
    pub(crate) name: String,
    /// One of them stands in the question or in the title of the incident.
    pub(crate) words: Vec<String>,
    /// Names of resources, `*` for any letters.
    pub(crate) resources: Vec<String>,
    pub(crate) steps: String,
    pub(crate) on: bool,
    /// FDAI begins with it by itself when an incident of these severities fits.
    pub(crate) incidents: bool,
    pub(crate) severities: Vec<String>,
    pub(crate) by_name: String,
    pub(crate) created_at: i64,
}

/// `web-*` and the name of one resource, without regard to upper and lower case.
fn is_like(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    let parts: Vec<&str> = pattern.split('*').collect();
    let [first, middle @ .., last] = parts.as_slice() else { return pattern == name };
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    for part in middle {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

impl Procedure {
    /// Whether it is about this text and these resources. What it does not name is open.
    fn fits(&self, text: &str, resources: &[String]) -> bool {
        let text = text.to_lowercase();
        let has_word = self.words.iter().any(|word| text.contains(&word.to_lowercase()));
        let has_resource = self.resources.iter().any(|pattern| resources.iter().any(|name| is_like(pattern, name)));
        // Without either it would fit everything, so only its name calls it.
        (has_word || self.words.is_empty()) && (has_resource || self.resources.is_empty()) && (has_word || has_resource)
    }

    pub(crate) fn fits_question(&self, question: &str, resources: &[String]) -> bool {
        self.on && self.fits(question, resources)
    }

    /// Whether the incident is one of its kind, also while it is switched off.
    pub(crate) fn fits_incident(&self, title: &str, resource: &str, severity: &str) -> bool {
        self.severities.iter().any(|known| known.eq_ignore_ascii_case(severity)) && self.fits(title, &[resource.to_string()])
    }

    pub(crate) fn begins_for(&self, title: &str, resource: &str, severity: &str) -> bool {
        self.on && self.incidents && self.fits_incident(title, resource, severity)
    }
}

/// The newest first.
pub(crate) async fn listed(db: &DbHandle) -> Result<Vec<Procedure>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the statement holds constants of this file only
    let sql = format!("SELECT value::text FROM state_kv WHERE starts_with(key, '{KEY}') ORDER BY (value->>'created_at')::bigint DESC, key LIMIT {MOST}");
    Ok(db.query_single_readonly(&sql).await?.rows.iter().filter_map(|row| serde_json::from_str(&cell_str(row, 0)).ok()).collect())
}

pub(crate) async fn read(db: &DbHandle, id: &str) -> Result<Option<Procedure>, String> {
    if !is_id(id) {
        return Ok(None);
    }
    Ok(listed(db).await?.into_iter().find(|one| one.id == id))
}

pub(crate) async fn save(db: &DbHandle, one: &Procedure, by: &str) -> Result<(), String> {
    write(db, &one.id, &serde_json::to_string(one).map_err(|e| e.to_string())?, by).await
}

async fn write(db: &DbHandle, id: &str, value: &str, by: &str) -> Result<(), String> {
    let once = format!("{id}:{}", crate::repos::operations::investigations::new_id());
    db.execute_audited_kv_mutation(&format!("{KEY}{id}"), value, by, "chat_team_procedure", &once).await.map(|_| ())
}

/// The end of a procedure is in the audit log too.
pub(crate) async fn delete(db: &DbHandle, one: &Procedure, by: &str) -> Result<(), String> {
    let mut last = serde_json::to_value(one).map_err(|e| e.to_string())?;
    last["deleted"] = json!(true);
    write(db, &one.id, &last.to_string(), by).await?;
    db.change_shared_chat_state(&format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(&format!("{KEY}{}", one.id)))).await.map(|_| ())
}

/// An incident of the last days, as far as a procedure looks at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Past {
    pub(crate) incident: String,
    pub(crate) number: String,
    pub(crate) title: String,
    pub(crate) resource: String,
    pub(crate) severity: String,
    pub(crate) opened_at: String,
}

/// The newest first.
pub(crate) async fn past_incidents(db: &DbHandle) -> Result<Vec<Past>, String> {
    let rows = db.query_single_readonly(&crate::repos::operations::incident_studies::past_sql(PAST_DAYS, MOST_PAST)).await?.rows;
    Ok(rows
        .iter()
        .map(|row| {
            let text = |at| cell_str(row, at);
            Past { incident: text(0), number: text(1), title: text(2), resource: text(3), opened_at: text(4), severity: text(5) }
        })
        .collect())
}

#[cfg(test)]
#[path = "procedures_tests.rs"]
mod tests;
