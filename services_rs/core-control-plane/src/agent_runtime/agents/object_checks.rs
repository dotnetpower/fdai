// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Compares the stored objects and links with their declared types once a day.
//!
//! It only records what does not fit. Nothing is refused, changed or deleted because of it, since an
//! older release may have written the object.

use super::*;
use fdai_http_runtime::serde_json::{self, json};

const MARK: &str = "object_checks";
/// The Console and the chat read the result here.
pub(crate) const RESULT_KEY: &str = "ontology:object-check";
/// A new release can store other objects, so its first check does not wait for the next day.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// Per type: objects that lack a required property or hold a value of another kind. `newest` tells
/// whether somebody still writes such objects or whether they only are left over.
const OBJECTS_SQL: &str = "\
    WITH declared AS (SELECT t.name, p.key, p.value->>'type' AS kind, p.value->>'required' = 'true' AS required \
        FROM ontology_object_type t, jsonb_each(t.properties) p), \
      wrong AS (SELECT r.object_type, r.id, r.created_at, d.key, r.properties ? d.key AS stored \
        FROM ontology_resource r JOIN declared d ON d.name = r.object_type \
        WHERE (d.required AND COALESCE(jsonb_typeof(r.properties->d.key), 'null') = 'null') \
          OR jsonb_typeof(r.properties->d.key) NOT IN ('null', CASE d.kind WHEN 'datetime' THEN 'string' \
            WHEN 'integer' THEN 'number' ELSE d.kind END)) \
    SELECT COALESCE(jsonb_agg(found ORDER BY found->>'type'), '[]')::text FROM ( \
      SELECT jsonb_build_object('type', object_type, 'objects', count(DISTINCT id), 'newest', max(created_at), \
        'missing', COALESCE(jsonb_agg(DISTINCT key) FILTER (WHERE NOT stored), '[]'), \
        'wrong_kind', COALESCE(jsonb_agg(DISTINCT key) FILTER (WHERE stored), '[]')) AS found \
      FROM wrong GROUP BY object_type) types";

const LINKS_SQL: &str = "\
    SELECT COALESCE(jsonb_agg(found ORDER BY found->>'type'), '[]')::text FROM ( \
      SELECT jsonb_build_object('type', l.link_type, 'links', count(*), 'from', a.object_type, 'to', b.object_type) AS found \
      FROM ontology_link l JOIN ontology_link_type t ON t.name = l.link_type \
        JOIN ontology_resource a ON a.id = l.from_id JOIN ontology_resource b ON b.id = l.to_id \
      WHERE a.object_type <> t.from_type OR b.object_type <> t.to_type \
      GROUP BY l.link_type, a.object_type, b.object_type) types";

/// Checks everything once a day and after an update.
pub(super) async fn daily(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let now = json!({"day": tx.now_s / 86_400, "release": RELEASE});
    if tx.state(MARK).await?.as_ref() == Some(&now) {
        return Ok(());
    }
    // A check that fails is tried again tomorrow, so a very large graph cannot keep Muninn busy.
    tx.set_state(MARK, &now).await?;
    tx.begin_part().await?;
    let checked = check(tx).await;
    if let Some(error) = tx.end_part(checked).await? {
        eprintln!("[agents] The stored objects were not compared with their types: {error}");
    }
    Ok(())
}

async fn check(tx: &mut AgentTx<'_>) -> Result<(), String> {
    tx.sql("SET LOCAL statement_timeout = '120s'").await?;
    let mut found = Vec::new();
    for sql in [OBJECTS_SQL, LINKS_SQL] {
        let rows = tx.sql(sql).await?;
        let text = rows.first().map_or("[]", |row| cell(row, 0));
        let list: Value = serde_json::from_str(text).map_err(|_| String::from("object_check_invalid"))?;
        found.push(list);
    }
    let links = found.pop().unwrap_or(Value::Null);
    let result = json!({"checked_at_s": tx.now_s, "objects": found.pop(), "links": links});
    tx.sql(&format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{RESULT_KEY}', {}, clock_timestamp()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at; \
         SET LOCAL statement_timeout = DEFAULT",
        super::super::store::json_literal(&result)
    ))
    .await
    .map(|_| ())
}
