// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The history of resource changes: which time is known for each subscription, what is missing, and the
//! work that fills it from Azure.
//!
//! The Core reads Azure. This side shows its records, and writes what a person asked for.

use std::collections::BTreeMap;

use fdai_contracts::digest::sha256_hex_raw;
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use serde_json::{json, Map, Value};

use super::change_registration::Refusal;
use crate::db::{cell_i64, cell_str, DbHandle};
use crate::mutation_auth::MutationActor;

pub(crate) const DAY_MS: i64 = 86_400_000;
/// Azure keeps the Activity Log for this long.
pub(crate) const KEEPS_DAYS: i64 = 90;
const PERIODS: [i64; 3] = [7, 30, 90];
/// A shorter time without a read is not shown as missing.
const SMALLEST_GAP_MS: i64 = 10 * 60_000;
const PAGE_ROWS: usize = 400;

const READ_KEY: &str = "runtime:change-history:read:v1";
const FILLED_KEY: &str = "runtime:change-history:filled:v1";
const REQUEST_KEY: &str = "runtime:change-history:request:v1";
const CHECK_REQUEST_KEY: &str = "runtime:change-history:check-request:v1";
const STATUS_KEY: &str = "runtime:change-history:status:v1";
const CHECK_KEY: &str = "runtime:change-history:check:v1";
/// Who asked for what. Nothing is asked without it.
const RECORD_KEY_PREFIX: &str = "change-history-record:";
const NOT_SAVED: Refusal = (503, "change_not_saved");

/// Completed changes and the health reports of Azure. The Core stores every event that it reads live, so
/// this follows its rule for a change (`is_config_change_activity`).
const IS_CHANGE_SQL: &str = "source_identity = 'fdai.delivery.azure_log_observer' AND subject_kind = 'object' \
     AND ((lower(COALESCE(operation_status, '')) IN ('succeeded', 'success') \
           AND lower(operation) ~ '(/(write|delete)|/(start|stop|restart|reboot|poweroff|deallocate|redeploy|reimage|reset|regenerate|rotate|failover|upgrade|update|apply|swap|slotsswap|scale|move|enable|disable|approve|reject|add|remove|attach|detach|restore|import|runcommand|convert|rollback|revoke|suspend|resume|pause|purge|cancel)[^/]*/action)$' \
           AND lower(operation) !~ '^microsoft[.](resourcehealth/|servicehealth/|authorization/policies/|insights/autoscalesettings/scale)') \
          OR lower(operation) ~ '^microsoft[.](resourcehealth|servicehealth)/')";

/// From, to, and how the time got known. Of two records of the same time the first one here wins.
const KINDS: [&str; 3] = ["live", "late", "filled"];
type Known = (i64, i64, usize);

fn spans_of(value: &Value) -> impl Iterator<Item = Known> + '_ {
    value.as_array().into_iter().flatten().filter_map(|span| {
        let kind = KINDS.iter().position(|kind| Some(*kind) == span[2].as_str())?;
        Some((span[0].as_i64()?, span[1].as_i64()?, kind))
    })
}

/// The known parts of `from..to` without an overlap, oldest first.
fn known_time(read: &Value, filled: &Value, (from, to): (i64, i64)) -> Vec<Known> {
    let all: Vec<Known> = spans_of(read)
        .chain(spans_of(filled))
        .map(|(start, end, kind)| (start.max(from), end.min(to), kind))
        .filter(|(start, end, _)| start < end)
        .collect();
    let mut edges: Vec<i64> = all.iter().flat_map(|span| [span.0, span.1]).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut known: Vec<Known> = Vec::new();
    for pair in edges.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let Some(kind) = all.iter().filter(|span| span.0 <= start && end <= span.1).map(|span| span.2).min() else { continue };
        match known.last_mut() {
            Some(last) if last.1 == start && last.2 == kind => last.1 = end,
            _ => known.push((start, end, kind)),
        }
    }
    known
}

/// Time of the last `days` that nobody read.
fn missing_ms(known: &[Known], days: i64, now_ms: i64) -> i64 {
    let (from, to) = (now_ms - days * DAY_MS, now_ms);
    let (mut at, mut missing) = (from, 0);
    let end = std::iter::once((to, to, 0));
    for (start, stop, _) in known.iter().copied().chain(end) {
        let gap = start.min(to) - at;
        // The end of the time is still being read.
        if gap >= SMALLEST_GAP_MS {
            missing += gap;
        }
        at = at.max(stop);
    }
    missing
}

/// The subscriptions, as their `scope-` name, whose last 90 days are known. Azure drops the oldest day while it is
/// read, so up to one day can be missing.
pub(crate) async fn subscriptions_known_for(db: &DbHandle, now_ms: i64) -> std::collections::BTreeSet<String> {
    let keys = [READ_KEY, FILLED_KEY].map(pg_quote_literal).join(", ");
    let found = db.query_readonly(&format!("SELECT key, value::text FROM state_kv WHERE key IN ({keys})")).await;
    let records: BTreeMap<String, Value> = found
        .map(|found| found.rows.iter().filter_map(|row| Some((cell_str(row, 0), serde_json::from_str(&cell_str(row, 1)).ok()?))).collect())
        .unwrap_or_default();
    let of = |key: &str| records.get(key).unwrap_or(&Value::Null);
    let (read, filled) = (of(READ_KEY), of(FILLED_KEY));
    let scopes = [read, filled].into_iter().filter_map(Value::as_object).flat_map(Map::keys);
    scopes
        .filter(|scope| missing_ms(&known_time(&read[scope.as_str()], &filled[scope.as_str()], (now_ms - KEEPS_DAYS * DAY_MS, now_ms)), KEEPS_DAYS, now_ms) <= DAY_MS)
        .cloned()
        .collect()
}

fn state_sql() -> String {
    let keys = [READ_KEY, FILLED_KEY, REQUEST_KEY, CHECK_REQUEST_KEY, STATUS_KEY, CHECK_KEY].map(pg_quote_literal);
    format!("SELECT key, value::text FROM state_kv WHERE key IN ({})", keys.join(", "))
}

/// One line for each subscription that the Core reads or that has a record.
fn subscriptions(
    records: &BTreeMap<String, Value>,
    names: &BTreeMap<String, String>,
    scopes: &BTreeMap<String, String>,
    now_ms: i64,
) -> Vec<Value> {
    let of = |key: &str| records.get(key).unwrap_or(&Value::Null);
    let (read, filled, checks, status) = (of(READ_KEY), of(FILLED_KEY), &of(CHECK_KEY)["subscriptions"], &of(STATUS_KEY)["subscriptions"]);
    let mut by_scope: BTreeMap<String, Option<String>> = BTreeMap::new();
    for id in [checks, status].into_iter().filter_map(Value::as_object).flat_map(Map::keys) {
        by_scope.insert(super::overview::subscription_scope_hash(id), Some(id.clone()));
    }
    for scope in [read, filled].into_iter().filter_map(Value::as_object).flat_map(Map::keys) {
        by_scope.entry(scope.clone()).or_insert_with(|| scopes.get(scope).map(|id| id.to_ascii_lowercase()));
    }
    let name_of = |id: &str| names.iter().find(|(known, _)| known.eq_ignore_ascii_case(id)).map(|(_, name)| name.clone());
    let mut all: Vec<Value> = by_scope
        .into_iter()
        .map(|(scope, id)| {
            let known = known_time(&read[&scope], &filled[&scope], (now_ms - KEEPS_DAYS * DAY_MS, now_ms));
            let missing: Map<String, Value> =
                PERIODS.iter().map(|days| (days.to_string(), json!(missing_ms(&known, *days, now_ms)))).collect();
            let known: Vec<Value> = known.iter().map(|(from, to, kind)| json!([from, to, KINDS[*kind]])).collect();
            let of_id = |list: &Value| id.as_deref().map_or(Value::Null, |id| list[id].clone());
            json!({
                "scope": scope, "name": id.as_deref().and_then(name_of), "id": id, "known": known,
                "missing_ms": missing, "check": of_id(checks), "progress": of_id(status),
            })
        })
        .collect();
    all.sort_by_key(|of| of["name"].as_str().map_or_else(|| format!("~{}", of["scope"]), str::to_lowercase));
    all
}

pub async fn state(db: &DbHandle, now_ms: i64) -> Value {
    let sql = state_sql();
    let (found, (names, scopes), risky, size) = tokio::join!(
        db.query_readonly(&sql),
        crate::operations_report::subscription_names(db),
        risky_of(db),
        db.query_readonly("SELECT (pg_database_size(current_database()) / 1048576)::bigint")
    );
    let Ok(found) = found else {
        return json!({ "measurement_status": "not-measured", "execution_authority": false });
    };
    let records: BTreeMap<String, Value> = found
        .rows
        .iter()
        .filter_map(|row| Some((cell_str(row, 0), serde_json::from_str(&cell_str(row, 1)).ok()?)))
        .collect();
    let of = |key: &str| records.get(key).cloned().unwrap_or_default();
    let (request, status, check) = (of(REQUEST_KEY), of(STATUS_KEY), of(CHECK_KEY));
    let is_other = !request["id"].is_null() && request["id"] != status["request_id"];
    let is_new = is_other && request["action"] == "start";
    let is_stopping = is_other && request["action"] == "stop" && status["state"] == "running";
    let asked_ms = of(CHECK_REQUEST_KEY)["at_ms"].as_i64().unwrap_or_default();
    json!({
        "measurement_status": "measured",
        "now_ms": now_ms,
        "keeps_days": KEEPS_DAYS,
        "database_mb": size.ok().and_then(|found| cell_str(found.rows.first()?, 0).parse::<i64>().ok()),
        "subscriptions": subscriptions(&records, &names, &scopes, now_ms),
        "run": {
            // The Core takes a request within seconds. Until then nothing of it is known.
            "state": if is_new { json!("asked") } else if is_stopping { json!("stopping") } else { status["state"].clone() },
            "days": if is_new { request["days"].clone() } else { status["days"].clone() },
            "asked_ms": request["at_ms"], "by": request["by"], "action": request["action"],
            "started_ms": if is_new { Value::Null } else { status["started_ms"].clone() },
            "updated_ms": if is_new { Value::Null } else { status["updated_ms"].clone() },
            "finished_ms": if is_new { Value::Null } else { status["finished_ms"].clone() },
        },
        "check": {
            "is_running": check["is_running"] == true || asked_ms > check["asked_ms"].as_i64().unwrap_or_default(),
            "asked_ms": asked_ms, "checked_ms": check["checked_ms"],
        },
        "risky": risky.unwrap_or(Value::Null),
        "execution_authority": false,
    })
}

/// Which changes of the list a person wants to see.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct ChangeFilter {
    pub days: Option<i64>,
    /// The stored scope of one subscription.
    pub scope: String,
    /// `filled` or `risky`; anything else is every change.
    pub only: String,
    /// One Azure operation, or empty for all.
    pub operation: String,
    /// Changes before this time, from the end of the page before.
    pub before_ms: Option<i64>,
}

const COLUMNS: &str = "(extract(epoch FROM effective_at) * 1000)::bigint, subject_ref, subject_type, operation, operation_status, \
     COALESCE(properties->>'caller', ''), source_revision = 'filled', COALESCE(properties->>'risk', ''), \
     COALESCE((properties->'changed')::text, ''), observation_id, COALESCE(scope_ref, '')";

/// The past changes that would have raised an alert, one line for each kind. A busy week has more than a thousand of
/// them, and nobody reads those one by one.
fn risky_sql() -> String {
    format!(
        "SELECT min(operation), properties->>'risk', count(*), count(DISTINCT lower(subject_ref)), min(subject_type), \
                (extract(epoch FROM max(effective_at)) * 1000)::bigint \
           FROM inventory_observation_journal WHERE {IS_CHANGE_SQL} AND source_revision = 'filled' \
            AND properties ? 'risk' AND effective_at >= NOW() - INTERVAL '{KEEPS_DAYS} days' \
          GROUP BY lower(operation), 2 ORDER BY (properties->>'risk' = 'critical') DESC, 6 DESC"
    )
}

async fn risky_of(db: &DbHandle) -> Option<Value> {
    let found = db.query_readonly(&risky_sql()).await.ok()?;
    let count = |row: &Vec<Option<String>>, at| cell_i64(row, at).unwrap_or_default();
    let kinds: Vec<Value> = found
        .rows
        .iter()
        .map(|row| {
            json!({
                "operation": cell_str(row, 0), "risk": cell_str(row, 1), "count": count(row, 2),
                "resources": count(row, 3), "type": cell_str(row, 4), "at_ms": count(row, 5),
            })
        })
        .collect();
    Some(json!({ "total": found.rows.iter().map(|row| count(row, 2)).sum::<i64>(), "kinds": kinds }))
}

fn list_sql(filter: &ChangeFilter) -> String {
    let days = filter.days.unwrap_or(7).clamp(1, KEEPS_DAYS);
    let mut more = String::new();
    if !filter.scope.is_empty() {
        more.push_str(&format!(" AND scope_ref = {}", pg_quote_literal(&filter.scope)));
    }
    match filter.only.as_str() {
        "filled" => more.push_str(" AND source_revision = 'filled'"),
        "risky" => more.push_str(" AND source_revision = 'filled' AND properties ? 'risk'"),
        _ => {}
    }
    if !filter.operation.is_empty() {
        more.push_str(&format!(" AND lower(operation) = lower({})", pg_quote_literal(&filter.operation)));
    }
    if let Some(before) = filter.before_ms {
        more.push_str(&format!(" AND effective_at < to_timestamp({before} / 1000.0)"));
    }
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the values are numbers and quoted literals
    format!(
        "SELECT {COLUMNS} FROM inventory_observation_journal WHERE {IS_CHANGE_SQL} \
           AND effective_at >= NOW() - INTERVAL '{days} days'{more} ORDER BY effective_at DESC LIMIT {PAGE_ROWS}"
    )
}

/// The same change of the same resource on the same day is one line with a count.
fn lines(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    let mut lines: Vec<Value> = Vec::new();
    let mut at_line: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        let at_ms = cell_i64(row, 0).unwrap_or_default();
        let caller = super::operations::live_item::caller_kind(&cell_str(row, 5));
        let (resource, operation, status) = (cell_str(row, 1), cell_str(row, 3), cell_str(row, 4));
        let is_filled = cell_str(row, 6) == "t";
        let hour = at_ms.div_euclid(DAY_MS / 24);
        let key = format!("{hour}|{}|{}|{status}|{caller}|{is_filled}", resource.to_lowercase(), operation.to_lowercase());
        if let Some(line) = at_line.get(&key).and_then(|at| lines.get_mut(*at)) {
            line["count"] = json!(line["count"].as_u64().unwrap_or(1) + 1);
            line["first_ms"] = json!(at_ms);
            continue;
        }
        at_line.insert(key, lines.len());
        let changed: Value = serde_json::from_str(&cell_str(row, 8)).unwrap_or_default();
        let risk = Some(cell_str(row, 7)).filter(|risk| !risk.is_empty());
        lines.push(json!({
            "id": cell_str(row, 9).trim_start_matches("sha256:").get(..16), "at_ms": at_ms, "first_ms": at_ms, "count": 1,
            "resource": resource, "type": cell_str(row, 2), "operation": operation, "status": status,
            "caller": caller, "is_filled": is_filled, "risk": risk, "changed": changed, "scope": cell_str(row, 10),
        }));
    }
    lines
}

async fn changes_of(db: &DbHandle, sql: String, limit: usize) -> Option<Value> {
    let found = db.query_readonly(&sql).await.ok()?;
    let is_full = found.rows.len() >= limit;
    let next = found.rows.last().filter(|_| is_full).and_then(|row| cell_i64(row, 0));
    Some(json!({ "items": lines(&found.rows), "rows": found.rows.len(), "next_before_ms": next }))
}

pub async fn changes(db: &DbHandle, filter: &ChangeFilter) -> Value {
    match changes_of(db, list_sql(filter), PAGE_ROWS).await {
        Some(mut page) => {
            page["measurement_status"] = json!("measured");
            page["execution_authority"] = json!(false);
            page
        }
        None => json!({ "measurement_status": "not-measured", "items": [], "execution_authority": false }),
    }
}

/// Stores what a person asked for, and the record of the person with it.
async fn ask(db: &DbHandle, key: &str, value: &Value, action: &str, actor: &MutationActor, now_ms: i64) -> Result<Value, Refusal> {
    let record = json!({
        "action": action, "actor_id": actor.id, "actor_name": actor.name, "at_ms": now_ms, "days": value["days"],
    });
    let nonce = sha256_hex_raw(format!("{action}|{}|{now_ms}", actor.id).as_bytes());
    let record_key = pg_quote_literal(&format!("{RECORD_KEY_PREFIX}{now_ms:013}:{}", &nonce[..8]));
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every value is a quoted literal
    let sql = format!(
        "WITH changed AS (INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() RETURNING key), \
           noted AS (INSERT INTO state_kv (key, value, updated_at) SELECT {record_key}, {}::jsonb, NOW() FROM changed \
             ON CONFLICT (key) DO NOTHING) \
         SELECT count(*) FROM changed",
        pg_quote_literal(key),
        pg_quote_literal(&value.to_string()),
        pg_quote_literal(&record.to_string())
    );
    match db.save_change_record(&sql).await {
        Ok(true) => Ok(value.clone()),
        Ok(false) => Err(NOT_SAVED),
        Err(error) => {
            eprintln!("change history: {error}");
            let is_refused = matches!(error.as_str(), "db_writes_disabled" | "runtime_5432_write_guard");
            Err(if is_refused { (503, "console_may_not_write") } else { NOT_SAVED })
        }
    }
}

fn request_of(action: &str, days: i64, actor: &MutationActor, now_ms: i64) -> Value {
    let id = sha256_hex_raw(format!("{action}|{days}|{}|{now_ms}", actor.id).as_bytes());
    json!({
        "id": format!("fill-{}", &id[..12]), "days": days, "action": action,
        "by": actor.name.as_deref().unwrap_or(&actor.id), "at_ms": now_ms,
    })
}

pub async fn start(db: &DbHandle, days: i64, actor: &MutationActor, now_ms: i64) -> Result<Value, Refusal> {
    if !PERIODS.contains(&days) {
        return Err((400, "period_unknown"));
    }
    ask(db, REQUEST_KEY, &request_of("start", days, actor, now_ms), "start", actor, now_ms).await
}

pub async fn stop(db: &DbHandle, actor: &MutationActor, now_ms: i64) -> Result<Value, Refusal> {
    ask(db, REQUEST_KEY, &request_of("stop", 0, actor, now_ms), "stop", actor, now_ms).await
}

pub async fn check(db: &DbHandle, actor: &MutationActor, now_ms: i64) -> Result<Value, Refusal> {
    ask(db, CHECK_REQUEST_KEY, &json!({ "at_ms": now_ms }), "check", actor, now_ms).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const ID: &str = "00000000-0000-0000-0000-000000000001";

    #[test]
    fn a_time_that_was_read_twice_keeps_its_best_kind() {
        let read = json!([[100, 200, "live"], [200, 260, "late"]]);
        let filled = json!([[50, 150, "filled"], [240, 300, "filled"], [900, 950, "other"]]);
        assert_eq!(known_time(&read, &filled, (60, 290)), [(60, 100, 2), (100, 200, 0), (200, 260, 1), (260, 290, 2)]);
        assert!(known_time(&Value::Null, &Value::Null, (0, 10)).is_empty());
    }

    #[test]
    fn only_what_nobody_read_is_missing() {
        let day = |n: i64| NOW - n * DAY_MS;
        assert_eq!(missing_ms(&[], 7, NOW), 7 * DAY_MS);
        let known = [(day(6), day(4), 0), (day(2), NOW - 60_000, 0)];
        assert_eq!(missing_ms(&known, 7, NOW), 3 * DAY_MS, "the last minute is still being read");
        assert_eq!(missing_ms(&known, 30, NOW), 26 * DAY_MS);
        assert_eq!(missing_ms(&[(day(90), NOW, 1)], 90, NOW), 0);
    }

    #[test]
    fn every_subscription_is_one_line_with_its_name() {
        let scope = crate::repos::overview::subscription_scope_hash(ID);
        let records = BTreeMap::from([
            (String::from(READ_KEY), json!({ scope.as_str(): [[NOW - DAY_MS, NOW, "live"]], "scope-old": [] })),
            (String::from(CHECK_KEY), json!({ "subscriptions": { ID: { "state": "denied" } } })),
        ]);
        let names = BTreeMap::from([(ID.to_uppercase(), String::from("Example"))]);
        let all = subscriptions(&records, &names, &BTreeMap::new(), NOW);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0]["name"].as_str(), all[0]["check"]["state"].as_str()), (Some("Example"), Some("denied")));
        assert_eq!(all[0]["missing_ms"]["7"], 6 * DAY_MS);
        assert_eq!((&all[1]["id"], &all[1]["check"]), (&Value::Null, &Value::Null));
    }

    #[test]
    fn a_repeated_change_is_one_line_and_a_filled_one_stays_apart() {
        let row = |at: i64, filled: &str, risk: &str| -> Vec<Option<String>> {
            let at = at.to_string();
            [at.as_str(), "scope-1/vm", "vm", "Microsoft.Compute/virtualMachines/write", "Succeeded", "a@example.com", filled, risk, r#"{"names":["sku"]}"#, "sha256:0123456789abcdef0123", "scope-1"]
                .map(|cell| Some(String::from(cell)))
                .to_vec()
        };
        let hour = NOW - NOW.rem_euclid(3_600_000);
        let all = lines(&[row(hour + 9, "f", ""), row(hour + 5, "f", ""), row(hour + 4, "t", "high")]);
        assert_eq!(all.len(), 2);
        assert_eq!((&all[0]["count"], &all[0]["first_ms"], &all[0]["risk"]), (&json!(2), &json!(hour + 5), &Value::Null));
        assert_eq!((&all[1]["is_filled"], &all[1]["risk"]), (&json!(true), &json!("high")));
        assert_eq!((&all[1]["caller"], &all[1]["id"]), (&json!("person"), &json!("0123456789abcdef")));
        assert!(!all[0].to_string().contains("example.com"), "the address stays on the server");
    }

    #[test]
    fn values_from_the_address_are_quoted() {
        let filter = ChangeFilter { days: Some(5000), scope: String::from("x' OR 1=1 --"), only: String::from("filled"), operation: String::from("a'b"), before_ms: Some(NOW) };
        let sql = list_sql(&filter);
        assert!(sql.contains("'x'' OR 1=1 --'") && sql.contains("INTERVAL '90 days'"), "{sql}");
        assert!(sql.contains("lower(operation) = lower('a''b')"), "{sql}");
        assert!(sql.contains("source_revision = 'filled'") && sql.contains(&format!("to_timestamp({NOW} / 1000.0)")));
    }
}
