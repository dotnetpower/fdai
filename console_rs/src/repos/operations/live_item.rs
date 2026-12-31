// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Recorded facts behind one item of the live monitoring screen: the resource it is about, what
//! happened to that resource, and the steps that FDAI recorded for the same flow.

use super::{cell_i64, cell_str, parse_json_cell};
use crate::db::DbHandle;
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};

const MAX_REFERENCE_LEN: usize = 600;
const MAX_CHANGES: usize = 6;

/// A resource or flow reference as FDAI records it. Anything else cannot match a record.
pub fn is_live_reference(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REFERENCE_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/' | b'(' | b')'))
}

/// Finished operations of people and applications. Reads, policy evaluations and the readings of
/// FDAI itself change nothing, so they are left out.
fn changes_sql(resource: &str) -> String {
    let resource = pg_quote_literal(resource);
    format!(
        "SELECT to_char(effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), operation, \
                COALESCE(operation_status, ''), COALESCE(properties->>'caller', '') \
         FROM inventory_observation_journal \
         WHERE subject_kind = 'object' AND subject_ref = {resource} AND COALESCE(operation, '') <> '' \
           AND effective_at >= NOW() - INTERVAL '7 days' \
           AND COALESCE(operation_status, '') NOT IN ('Started', 'Accepted', '') \
           AND lower(operation) !~ '(^azure\\.|/read$|^microsoft\\.advisor/|^microsoft\\.resourcehealth/|/audit(ifnotexists)?/action$|/deny/action$|/listsecrets/action$|/getauthtoken/action$)' \
         ORDER BY effective_at DESC LIMIT 60"
    )
}

fn resource_sql(resource: &str) -> String {
    let resource = pg_quote_literal(resource);
    format!(
        "SELECT COALESCE(properties->>'type', ''), COALESCE(properties->>'location', ''), \
                COALESCE(properties->'properties'->>'status', properties->>'status', ''), \
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource WHERE id = {resource} LIMIT 1"
    )
}

fn findings_sql(resource: &str) -> String {
    let resource = pg_quote_literal(resource);
    format!(
        "SELECT rule_id, severity, COALESCE(details->>'observation', ''), count(*) OVER () \
         FROM ontology_finding WHERE resource_ref = {resource} AND state = 'open' \
         ORDER BY CASE severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, \
                  detected_at DESC LIMIT 3"
    )
}

fn signals_sql(resource: &str) -> String {
    let resource = pg_quote_literal(resource);
    format!(
        "SELECT count(*) FROM audit_log WHERE created_at >= NOW() - INTERVAL '24 hours' \
         AND action_kind IN ('agent.anomaly', 'agent.drift') AND entry->>'resource_ref' = {resource}"
    )
}

fn flow_sql(flow: &str) -> String {
    let flow = pg_quote_literal(flow);
    format!(
        "SELECT seq, action_kind, actor, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                COALESCE(entry->>'reason', ''), COALESCE(entry->>'route', ''), \
                COALESCE(entry->'route_reasons', '[]'::jsonb)::text, COALESCE(entry->>'action_type', ''), \
                count(*) OVER (), COALESCE(entry->>'previous_state', ''), COALESCE(entry->>'state', '') \
         FROM audit_log WHERE correlation_id = {flow} ORDER BY seq DESC LIMIT 30"
    )
}

/// Kind of the caller. The address of a person stays on the server.
pub(in crate::repos) fn caller_kind(caller: &str) -> &'static str {
    match caller {
        "" => "unknown",
        person if person.contains('@') || person.contains("REDACTED") => "person",
        app if app.len() == 36 && app.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') => "app",
        _ => "unknown",
    }
}

/// The same operation with the same result and caller kind is one line with a count, newest first.
fn change_rows(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    let mut lines: Vec<(String, String, String, &'static str, u64)> = Vec::new();
    for row in rows {
        let (operation, status) = (cell_str(row, 1), cell_str(row, 2));
        let caller = caller_kind(&cell_str(row, 3));
        let known = lines.iter_mut().find(|line| {
            line.1.eq_ignore_ascii_case(&operation) && line.2 == status && line.3 == caller
        });
        match known {
            Some(line) => line.4 += 1,
            None => lines.push((cell_str(row, 0), operation, status, caller, 1)),
        }
    }
    lines
        .into_iter()
        .take(MAX_CHANGES)
        .map(|(at, operation, status, caller, count)| {
            json!({ "at": at, "operation": operation, "status": status, "caller": caller, "count": count })
        })
        .collect()
}

fn flow_rows(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    rows.iter()
        .rev()
        .map(|row| {
            json!({
                "seq": cell_i64(row, 0), "kind": cell_str(row, 1), "actor": cell_str(row, 2),
                "at": cell_str(row, 3), "reason": cell_str(row, 4), "route": cell_str(row, 5),
                "route_reasons": parse_json_cell(row, 6), "action_type": cell_str(row, 7),
                "from_state": cell_str(row, 9), "to_state": cell_str(row, 10)
            })
        })
        .collect()
}

/// Reads what is recorded about `resource` and `flow`. An empty reference has no section in the
/// answer, and the caller must have checked both with [`is_live_reference`].
pub async fn fetch_live_item(db: &DbHandle, resource: &str, flow: &str) -> Value {
    let mut sqls = Vec::new();
    if !resource.is_empty() {
        sqls.extend([resource_sql(resource), changes_sql(resource), findings_sql(resource), signals_sql(resource)]);
    }
    if !flow.is_empty() {
        sqls.push(flow_sql(flow));
    }
    let texts: Vec<&str> = sqls.iter().map(String::as_str).collect();
    let Ok(results) = db.query_many_readonly(&texts).await else {
        return json!({ "measurement_status": "not-measured", "reason": "database_read_failed" });
    };
    if results.len() != sqls.len() {
        return json!({ "measurement_status": "not-measured", "reason": "database_read_failed" });
    }
    let mut answer = json!({ "measurement_status": "measured", "resource": Value::Null, "flow": Value::Null });
    let mut rest = results.as_slice();
    if let ([about, changes, findings, signals, tail @ ..], false) = (rest, resource.is_empty()) {
        let known = about.rows.first();
        let first = |index| known.map(|row| cell_str(row, index)).unwrap_or_default();
        answer["resource"] = json!({
            "known": known.is_some(),
            "type": first(0), "location": first(1), "status": first(2), "updated_at": first(3),
            "changes": change_rows(&changes.rows),
            "findings": findings.rows.iter().map(|row| json!({
                "rule_id": cell_str(row, 0), "severity": cell_str(row, 1), "observation": cell_str(row, 2)
            })).collect::<Vec<_>>(),
            "findings_total": findings.rows.first().and_then(|row| cell_i64(row, 3)).unwrap_or(0),
            "signals_24h": signals.rows.first().and_then(|row| cell_i64(row, 0)).unwrap_or(0),
        });
        rest = tail;
    }
    if let [flow_result, ..] = rest {
        answer["flow"] = json!({
            "total": flow_result.rows.first().and_then(|row| cell_i64(row, 8)).unwrap_or(0),
            "steps": flow_rows(&flow_result.rows),
        });
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[&str]) -> Vec<Option<String>> {
        cells.iter().map(|cell| Some((*cell).to_string())).collect()
    }

    #[test]
    fn a_reference_cannot_leave_its_literal() {
        assert!(is_live_reference("scope-0a1b/resource-group/rg-(app)/providers/microsoft.app/jobs/job_1"));
        assert!(is_live_reference("finding:00000000-0000-0000-0000-000000000000"));
        for bad in ["", "x' OR '1'='1", "a\\b", "a;b", "a b", "a\nb", "a%27"] {
            assert!(!is_live_reference(bad), "{bad:?}");
        }
        assert!(!is_live_reference(&"a".repeat(MAX_REFERENCE_LEN + 1)));
    }

    #[test]
    fn every_read_passes_the_readonly_guard() {
        let reference = "scope-0a1b/resource-group/rg-app";
        for sql in [resource_sql(reference), changes_sql(reference), findings_sql(reference), signals_sql(reference), flow_sql("finding:1")] {
            assert!(crate::db::reject_unsafe_readonly_sql(&sql).is_ok(), "{sql}");
        }
        assert!(resource_sql("x' OR '1'='1").contains("'x'' OR ''1''=''1'"), "a quote stays inside the literal");
    }

    #[test]
    fn repeated_operations_are_one_line_and_people_stay_unnamed() {
        let app = "00000000-0000-0000-0000-000000000000";
        let rows = change_rows(&[
            row(&["2026-12-28T10:05:00Z", "Microsoft.App/jobs/write", "Succeeded", "person@example.com"]),
            row(&["2026-12-28T10:04:00Z", "microsoft.app/jobs/write", "Succeeded", "[REDACTED:EMAIL]"]),
            row(&["2026-12-28T10:03:00Z", "Microsoft.App/jobs/write", "Failed", "person@example.com"]),
            row(&["2026-12-28T10:02:00Z", "Microsoft.App/jobs/delete", "Succeeded", app]),
            row(&["2026-12-28T10:01:00Z", "Microsoft.App/jobs/start/action", "Succeeded", ""]),
        ]);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0]["count"], 2);
        assert_eq!(rows[0]["at"], "2026-12-28T10:05:00Z");
        let callers: Vec<_> = rows.iter().map(|line| line["caller"].as_str().unwrap_or("")).collect();
        assert_eq!(callers, ["person", "person", "app", "unknown"]);
        assert!(!json!(rows).to_string().contains("example.com"));
    }

    #[test]
    fn steps_read_from_the_first_to_the_last() {
        let steps = flow_rows(&[
            row(&["9", "control_loop.t0_evaluate", "Forseti", "2026-12-28T10:05:00Z", "why", "abstain", "[\"no_known_action\"]", "", "2", "", ""]),
            row(&["7", "agent.event", "Huginn", "2026-12-28T10:04:00Z", "", "", "[]", "", "2", "active", "stopped"]),
        ]);
        assert_eq!(steps[0]["seq"], 7);
        assert_eq!(steps[1]["route_reasons"][0], "no_known_action");
        assert_eq!((&steps[0]["from_state"], &steps[0]["to_state"]), (&json!("active"), &json!("stopped")));
    }
}
