// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The exception of an incident: which alerts it keeps back, and until when.
//!
//! A person records an exception for a number of days. From then on the messages about the same problems of
//! the same resources stay away. Core decides that before each message, with the rules of `alert_mute`.
//! Only this step makes such a record, so exceptions from before it exist keep nothing back.

use super::alert_mutes::{now, Person, Refusal};
use super::*;
use fdai_adapter_postgres::pg_quote_literal;
use fdai_contracts::digest::sha256_hex_raw;
use fdai_domain_core::alert_mute::{
    group_path, neutral_path, recorded_account, Problem, ALERT_MUTE_KEY_PREFIX, PRODUCTION_GROUPS_SQL,
};
use std::collections::BTreeSet;

const DAY: i64 = 86_400;
/// Alerts of one incident.
const ALERTS_LIMIT: usize = 50;
/// Core reads all exceptions before each message.
const ACTIVE_LIMIT: i64 = 500;

/// The record of the exception that was stored with this key, so a repeated request finds it.
pub(super) fn exception_id(idempotency_key: &str) -> String {
    sha256_hex_raw(format!("incident-exception\n{idempotency_key}").as_bytes())[..24].to_string()
}

/// The incident as the exception needs it: `(its IDs, resource, rule, alerts that opened it)`.
async fn read_incident(db: &DbHandle, id: &str) -> Result<(Vec<String>, String, String, Vec<String>), Refusal> {
    let id = pg_quote_literal(id);
    let sql = format!(
        "SELECT correlation_id, COALESCE(canonical_incident_id, ''), COALESCE(canonical_incident_number, ''), \
           COALESCE(history->0->'entry'->>'target_ref', history->0->'entry'->>'resource_id', ''), \
           COALESCE(history->0->'entry'->>'rule_id', ''), COALESCE(history->0->'entry'->'source_alert_ids', '[]')::text \
         FROM operator_incident_projection WHERE {id} IN (correlation_id, canonical_incident_id, canonical_incident_number) \
         ORDER BY last_seq DESC LIMIT 1"
    );
    let read = db.query_single_readonly(&sql).await.map_err(|_| (503, "postgres_unreachable"))?;
    let row = read.rows.first().ok_or((404, "no_alert"))?;
    let ids = (0..3).map(|at| cell_str(row, at)).filter(|id| !id.is_empty()).collect();
    let alerts = parse_json_cell(row, 5);
    let alerts = alerts.as_array().into_iter().flatten().filter_map(Value::as_str).map(ToString::to_string).collect();
    Ok((ids, neutral_path(&cell_str(row, 3)), cell_str(row, 4), alerts))
}

/// The alerts about the same problem: those that opened the incident, or those of its rule and resource.
async fn read_problems(db: &DbHandle, resource: &str, rule: &str, alerts: &[String]) -> Result<Vec<Problem>, Refusal> {
    let mut same: Vec<String> = Vec::new();
    if !alerts.is_empty() {
        let keys: Vec<String> =
            alerts.iter().take(ALERTS_LIMIT).map(|id| pg_quote_literal(&format!("runtime:operational-alert:{id}"))).collect();
        same.push(format!("key IN ({})", keys.join(", ")));
    }
    let is_rule = !rule.is_empty() && !rule.starts_with("fdai.alert.") && !resource.is_empty();
    if is_rule {
        // The details of a finding start with its rule.
        same.push(format!("starts_with(value->>'observation', {})", pg_quote_literal(&format!("{rule} "))));
    }
    if same.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT COALESCE(value->>'alert_id', ''), COALESCE(value->>'category', ''), \
           COALESCE(NULLIF(value->>'resource', ''), value->>'resource_ref', ''), COALESCE(value->>'vector', ''), \
           COALESCE(value->>'severity', ''), COALESCE(value->>'observation', '') \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND ({}) ORDER BY updated_at DESC LIMIT 2000",
        same.join(" OR ")
    );
    let read = db.query_single_readonly(&sql).await.map_err(|_| (503, "postgres_unreachable"))?;
    let mut problems: Vec<Problem> = Vec::new();
    for row in &read.rows {
        let problem = Problem {
            alert_id: cell_str(row, 0),
            kind: cell_str(row, 1),
            path: neutral_path(&cell_str(row, 2)),
            title: cell_str(row, 3),
            severity: cell_str(row, 4).to_ascii_lowercase(),
            account: recorded_account(&cell_str(row, 5)).to_ascii_lowercase(),
        };
        let is_of_incident = alerts.contains(&problem.alert_id) || (is_rule && problem.path == resource);
        let is_known = problems.iter().any(|one| {
            (&one.kind, &one.path, &one.title, &one.account) == (&problem.kind, &problem.path, &problem.title, &problem.account)
        });
        // The newest alert says how bad the problem is now.
        if is_of_incident && !is_known && !problem.path.is_empty() && !problem.title.is_empty() && problems.len() < ALERTS_LIMIT {
            problems.push(problem);
        }
    }
    Ok(problems)
}

/// Keeps back the messages about the problems of this incident for `days`.
///
/// The answer always says whether alerts still come: `{"muted": 1, "until": .., "mute_id": ..}`, or
/// `{"muted": 0, "why": ..}`.
pub(crate) async fn mute_excepted_incident(db: &DbHandle, incident: &str, days: u32, key: &str, by: Person<'_>) -> Value {
    match mute(db, incident, i64::from(days.clamp(1, 365)), key, by).await {
        Ok(answer) => answer,
        Err((_, why)) => json!({ "muted": 0, "why": why }),
    }
}

async fn mute(db: &DbHandle, incident: &str, days: i64, key: &str, (actor, actor_name): Person<'_>) -> Result<Value, Refusal> {
    if !db.mutations_allowed() {
        return Err((403, "db_writes_disabled"));
    }
    let (ids, resource, rule, alerts) = read_incident(db, incident).await?;
    let all = read_problems(db, &resource, &rule, &alerts).await?;
    if all.is_empty() {
        return Err((404, "no_alert"));
    }
    let production = db.query_single_readonly(PRODUCTION_GROUPS_SQL).await.map_err(|_| (503, "postgres_unreachable"))?;
    let production: BTreeSet<String> = production.rows.iter().map(|row| cell_str(row, 0)).collect();
    let (is_told, open): (Vec<Problem>, Vec<Problem>) = all.into_iter().partition(|one| !one.can_be_muted());
    let (live, open): (Vec<Problem>, Vec<Problem>) =
        open.into_iter().partition(|one| group_path(&one.path).is_some_and(|group| production.contains(group)));
    let told = is_told.len() + live.len();
    if open.is_empty() {
        return Err((409, if live.is_empty() { "must_be_told" } else { "production" }));
    }
    let id = exception_id(key);
    let from = now();
    let until = from + days * DAY;
    let problems: Vec<Value> = open
        .iter()
        .map(|one| {
            json!({
                "alert_id": one.alert_id, "kind": one.kind, "path": one.path, "title": one.title,
                "severity": one.severity, "account": one.account,
            })
        })
        .collect();
    // Places, kinds and account stay empty, so that a Core from before exceptions keeps nothing back.
    let record = json!({
        "id": id, "account": "", "account_label": "", "by": "exception", "kinds": [], "places": [], "name_start": "",
        "from": from, "until": until, "muted_by": actor, "muted_by_name": actor_name, "ended_at": null,
        "exception": { "incident": ids.first(), "incident_ids": ids, "days": days, "problems": problems },
    });
    let audit = json!({
        "schema_version": "1.0.0", "key": format!("{ALERT_MUTE_KEY_PREFIX}{id}"), "actor": actor,
        "action_kind": "alert.except", "idempotency_key": id, "recorded_epoch_s": from,
    });
    // A repeat stores nothing, so it cannot turn on again what a person ended. The newest exception of an
    // incident replaces the earlier one without a message about its end.
    let sql = format!(
        "WITH active AS (SELECT count(*) AS n FROM state_kv WHERE key LIKE '{ALERT_MUTE_KEY_PREFIX}%' AND value ? 'exception' \
             AND value->>'closed_at' IS NULL), \
         made AS (INSERT INTO state_kv (key, value, updated_at) SELECT {key}, {record}::jsonb, now() FROM active \
             WHERE n < {ACTIVE_LIMIT} ON CONFLICT (key) DO NOTHING RETURNING 1), \
         earlier AS (UPDATE state_kv SET updated_at = now(), value = value || {over}::jsonb \
             WHERE key LIKE '{ALERT_MUTE_KEY_PREFIX}%' AND key <> {key} AND value->'exception'->>'incident' = {incident} \
               AND value->>'closed_at' IS NULL AND value->>'ended_at' IS NULL AND EXISTS (SELECT 1 FROM made)), \
         audit AS (INSERT INTO state_kv (key, value, updated_at) SELECT {audit_key}, {audit}::jsonb, now() FROM made \
             ON CONFLICT (key) DO NOTHING) \
         SELECT count(*) FROM made",
        key = pg_quote_literal(&format!("{ALERT_MUTE_KEY_PREFIX}{id}")),
        record = pg_quote_literal(&record.to_string()),
        over = pg_quote_literal(&json!({ "ended_at": from, "closed_at": from, "ended_by": actor, "ended_by_name": actor_name, "replaced_by": id }).to_string()),
        incident = pg_quote_literal(ids.first().map_or("", String::as_str)),
        audit_key = pg_quote_literal(&format!("console-audit:alert.except:{id}")),
        audit = pg_quote_literal(&audit.to_string()),
    );
    if db.save_change_record(&sql).await.map_err(|_| (503, "not_saved"))? {
        return Ok(json!({ "muted": open.len(), "told": told, "until": until, "mute_id": id }));
    }
    let earlier = super::alert_mutes::stored(db, &format!("key = {}", pg_quote_literal(&format!("{ALERT_MUTE_KEY_PREFIX}{id}"))), 1).await?;
    let earlier = earlier.first().ok_or((409, "too_many_mutes"))?;
    Ok(json!({
        "muted": if earlier["ended_at"].is_null() { open.len() } else { 0 }, "told": told,
        "until": earlier["until"], "mute_id": id,
    }))
}

/// All records of exceptions by their ID. `None` when they cannot be read.
pub(super) async fn read_exceptions(db: &DbHandle) -> Option<BTreeMap<String, Value>> {
    let rows = super::alert_mutes::stored(db, "value ? 'exception'", 2_000).await.ok()?;
    Some(rows.into_iter().filter_map(|row| Some((row["id"].as_str()?.to_string(), row))).collect())
}

/// What an incident shows about its exception. An exception that is over is not shown.
pub(super) fn exception_shown(recorded: &Value, mutes: Option<&BTreeMap<String, Value>>) -> Value {
    let days = recorded["ttl_days"].as_i64().unwrap_or(30);
    let recorded_at = recorded["recorded_at"].as_str().and_then(fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs);
    let mute = mutes.and_then(|all| all.get(recorded["mute_id"].as_str()?));
    let until = mute.and_then(|mute| mute["until"].as_i64()).or(recorded_at.map(|at| at + days * DAY));
    let is_ended = mute.is_some_and(|mute| !mute["ended_at"].is_null());
    let alerts = match (mutes, mute) {
        (None, _) => "unknown",
        (_, Some(_)) => "muted",
        (_, None) => "told",
    };
    if is_ended || until.is_some_and(|until| until <= now()) {
        return Value::Null;
    }
    json!({
        "ttl_days": days, "until": until, "alerts": alerts, "mute_id": mute.map(|mute| mute["id"].clone()),
        "reason": recorded["reason"], "recorded_at": recorded["recorded_at"], "actor": recorded["actor"],
    })
}

#[cfg(test)]
#[path = "incident_exceptions_tests.rs"]
mod tests;
