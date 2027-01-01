// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The stored records behind the data lineage: how one violation went, what was read, and the
//! original of a record. Texts that look like a secret are masked.

use super::document_upload_parser::mask_sensitive_text;
use super::*;

const MAX_TRACE_ROWS: usize = 500;
const UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";

/// Field names whose value is never shown.
pub(super) fn names_a_secret(key: &str) -> bool {
    let key: String = key.to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    ["password", "secret", "accountkey", "accesskey", "sharedkey", "primarykey", "secondarykey",
        "privatekey", "connectionstring", "sastoken", "accesstoken", "refreshtoken", "apikey"]
        .iter()
        .any(|word| key.ends_with(word))
}

pub(super) fn masked(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(mask_sensitive_text(&text).0),
        Value::Array(list) => Value::Array(list.into_iter().map(masked).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    let hide = names_a_secret(&key) && value.as_str().is_some_and(|v| !v.is_empty());
                    let value = if hide { json!("[REDACTED]") } else { masked(value) };
                    (key, value)
                })
                .collect(),
        ),
        other => other,
    }
}

fn original(text: &str) -> Value {
    serde_json::from_str(text).map_or(Value::Null, masked)
}

fn read_sql(which: &str, tail: &str) -> String {
    format!(
        "SELECT watermark, source_identity, to_char(observed_at AT TIME ZONE 'UTC', {UTC}), subject_ref, \
           subject_type, mutation_kind, to_jsonb(j) - 'content_digest' - 'idempotency_key' \
         FROM inventory_observation_journal j WHERE {which} {tail}"
    )
}

fn read_row(row: &[Option<String>]) -> Value {
    json!({
        "number": cell_i64(row, 0),
        "source": cell_str(row, 1),
        "read_at": cell_str(row, 2),
        "resource_id": cell_str(row, 3),
        "type": cell_str(row, 4),
        "change": cell_str(row, 5),
        "original": original(&cell_str(row, 6)),
    })
}

/// The reads of one resource or of one source, the newest first. `before` continues a page.
pub(crate) async fn fetch_reads(
    db: &DbHandle,
    resource: &str,
    source: &str,
    before: Option<i64>,
    limit: usize,
) -> Result<Value, String> {
    let mut which: Vec<String> = Vec::new();
    if !resource.is_empty() {
        which.push(format!("subject_kind = 'object' AND subject_ref = {}", pg_quote_literal(resource)));
    }
    if !source.is_empty() {
        which.push(format!("source_identity = {}", pg_quote_literal(source)));
    }
    if which.is_empty() {
        return Err(String::from("resource_or_source_required"));
    }
    // The number of all reads of a resource is quick; the one of a source is in the picture already.
    let total = if resource.is_empty() {
        None
    } else {
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the conditions hold only constant text and quoted literals
        let sql = format!("SELECT count(*) FROM inventory_observation_journal WHERE {}", which.join(" AND "));
        cell_i64(db.query_single_readonly(&sql).await?.rows.first().map_or(&[][..], Vec::as_slice), 0)
    };
    if let Some(before) = before {
        which.push(format!("watermark < {before}"));
    }
    let known = if resource.is_empty() {
        let want = i64::try_from(limit).unwrap_or(i64::MAX).saturating_add(1);
        super::lineage_flow::where_source_reads(db, source, before.unwrap_or(i64::MAX), want).await
    } else {
        None
    };
    if let Some(ranges) = &known {
        let ranges: Vec<String> =
            ranges.iter().map(|(a, b)| format!("watermark BETWEEN {a} AND {b}")).collect();
        which.push(format!("({})", ranges.join(" OR ")));
    }
    // One resource has its own index and one source its known ranges, so the planner must not walk
    // the whole table.
    let walk = resource.is_empty() && known.is_none();
    let order = if walk { "watermark" } else { "watermark + 0" };
    let sql = read_sql(&which.join(" AND "), &format!("ORDER BY {order} DESC LIMIT {}", limit + 1));
    let rows = db.query_single_readonly(&sql).await?.rows;
    let items: Vec<Value> = rows.iter().take(limit).map(|r| read_row(r)).collect();
    let next = (rows.len() > limit).then(|| items.last().map(|i| i["number"].clone())).flatten();
    Ok(json!({ "measurement_status": "measured", "total": total, "items": items, "next_before": next }))
}

/// Everything recorded for one violation or incident, the oldest first, with the last read of the
/// resource before the verdict. That read is an estimate: no record names the read a verdict used.
pub(crate) async fn fetch_trace(db: &DbHandle, id: &str) -> Result<Value, String> {
    let q_id = pg_quote_literal(id);
    let finding = id.strip_prefix("finding:").filter(|rest| is_uuid_like(rest));
    let log_sql = format!(
        "SELECT * FROM (SELECT seq, to_char(created_at AT TIME ZONE 'UTC', {UTC}), actor, action_kind, entry, \
           count(*) OVER () FROM audit_log WHERE correlation_id = {q_id} ORDER BY seq DESC LIMIT {MAX_TRACE_ROWS}) x \
         ORDER BY 1"
    );
    let subject_sql = match finding {
        Some(uuid) => format!(
            "SELECT resource_ref, rule_id, severity, state, to_char(detected_at AT TIME ZONE 'UTC', {UTC}), \
               to_char(resolved_at AT TIME ZONE 'UTC', {UTC}), details \
             FROM ontology_finding WHERE id = '{uuid}'"
        ),
        None => String::from("SELECT NULL WHERE false"),
    };
    let (log, subject) =
        tokio::try_join!(db.query_single_readonly(&log_sql), db.query_single_readonly(&subject_sql))?;
    let entries: Vec<Value> = log.rows.iter().map(|r| original(&cell_str(r, 4))).collect();
    let told = |key: &str| {
        entries.iter().filter_map(|e| e[key].as_str()).find(|v| !v.is_empty()).unwrap_or("").to_string()
    };
    let subject = subject.rows.first();
    if subject.is_none() && entries.is_empty() {
        return Ok(json!({ "measurement_status": "measured", "found": false, "id": id }));
    }
    let resource = subject.map_or_else(
        || Some(told("resource_id")).filter(|r| !r.is_empty()).unwrap_or_else(|| told("resource_ref")),
        |s| cell_str(s, 0),
    );
    let rule = subject.map_or_else(|| told("rule_id"), |s| cell_str(s, 1));
    let judged_at = log
        .rows
        .iter()
        .find(|r| matches!(cell_str(r, 3).as_str(), "control_loop.t0_evaluate" | "incident.open"))
        .map(|r| cell_str(r, 1))
        .or_else(|| subject.map(|s| cell_str(s, 4)))
        .unwrap_or_default();
    let q_resource = pg_quote_literal(&resource);
    // The verdict time is cut to a second, so the read may be as late as the end of that second.
    let read_sql = read_sql(
        &format!(
            "subject_kind = 'object' AND subject_ref = {q_resource} \
             AND observed_at < {}::timestamptz + interval '1 second'",
            pg_quote_literal(&judged_at)
        ),
        "ORDER BY observed_at DESC, watermark DESC LIMIT 1",
    );
    let count_sql = format!(
        "SELECT count(*) FROM inventory_observation_journal WHERE subject_kind = 'object' AND subject_ref = {q_resource}"
    );
    let rule_sql = format!(
        "SELECT link_type, to_id FROM ontology_link WHERE from_id IN ({0}, 'rule:' || {0}) ORDER BY 1, 2 LIMIT 50",
        pg_quote_literal(&rule)
    );
    let known = !resource.is_empty() && !judged_at.is_empty();
    let (read, reads, links) = tokio::try_join!(
        async { if known { db.query_single_readonly(&read_sql).await.map(Some) } else { Ok(None) } },
        db.query_single_readonly(&count_sql),
        db.query_single_readonly(&rule_sql),
    )?;
    let steps: Vec<Value> = log
        .rows
        .iter()
        .zip(entries)
        .map(|(r, entry)| {
            json!({
                "number": cell_i64(r, 0), "at": cell_str(r, 1), "actor": cell_str(r, 2),
                "kind": cell_str(r, 3), "entry": entry
            })
        })
        .collect();
    Ok(json!({
        "measurement_status": "measured",
        "found": true,
        "id": id,
        "resource_id": resource,
        "rule_id": rule,
        "violation": subject.map(|s| json!({
            "severity": cell_str(s, 2), "state": cell_str(s, 3), "detected_at": cell_str(s, 4),
            "resolved_at": Some(cell_str(s, 5)).filter(|t| !t.is_empty()), "details": original(&cell_str(s, 6))
        })),
        "steps": steps,
        "step_count": log.rows.first().and_then(|r| cell_i64(r, 5)).unwrap_or(0),
        "last_read": read.and_then(|r| r.rows.first().map(|row| read_row(row))),
        "last_read_is_estimate": true,
        "read_count": reads.rows.first().and_then(|r| cell_i64(r, 0)),
        "rule_links": links.rows.iter()
            .map(|r| json!({ "link_type": cell_str(r, 0), "to": cell_str(r, 1) }))
            .collect::<Vec<_>>(),
    }))
}

/// One stored entry of the ontology as it is in the database.
pub(crate) async fn fetch_original(db: &DbHandle, id: &str) -> Result<Value, String> {
    let sql = format!("SELECT to_jsonb(r) FROM ontology_resource r WHERE id = {}", pg_quote_literal(id));
    let rows = db.query_single_readonly(&sql).await?.rows;
    let found = rows.first().map(|r| original(&cell_str(r, 0)));
    Ok(json!({ "measurement_status": "measured", "found": found.is_some(), "id": id, "original": found }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_in_an_original_record_is_masked_and_the_rest_stays() {
        let shown = masked(json!({
            "name": "app1",
            "adminPassword": "hunter2",
            "secretUri": "https://kv.example/secrets/one",
            "list": [{ "connection_string": "Server=a" }, "AccountKey=abc123==;x=1"]
        }));
        assert_eq!(shown["name"], "app1");
        assert_eq!(shown["adminPassword"], "[REDACTED]");
        assert_eq!(shown["secretUri"], "https://kv.example/secrets/one");
        assert_eq!(shown["list"][0]["connection_string"], "[REDACTED]");
        assert!(!shown["list"][1].as_str().unwrap_or("").contains("abc123"));
    }
}
