// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Muting alert messages for a while: what a mute would keep back, starting one, and ending it.
//!
//! The browser names one alert, places and kinds. Everything else comes from the records: whose alerts
//! they are, which kinds nobody may mute, and which places are production. Core decides again before each
//! message, with the same rules.

use super::alert_accounts::Accounts;
use super::observability_closed_loop::is_alert_id;
use super::*;
use crate::directory_search::Asked;
use fdai_adapter_postgres::pg_quote_literal;
use fdai_contracts::digest::sha256_hex_raw;
use fdai_domain_core::{
    alert_mute::{
        can_be_muted, group_name, group_path, is_test_name_start, neutral_path, recorded_account, ALERT_MUTE_KEY_PREFIX,
        LONGEST_MUTE_SECS, NAME_START_MIN_GROUPS, PRODUCTION_GROUPS_SQL,
    },
    anti_hallucination::parse_rfc3339_epoch_secs,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

/// The preview counts what came in this time.
pub(super) const LOOK_BACK_SECS: i64 = 7 * 86_400;
const READ_LIMIT: usize = 20_000;
const ACTIVE_LIMIT: usize = 50;
const PLACES_LIMIT: usize = 500;
const LISTED: usize = 200;
/// More than all mutes and exceptions that may be on together.
const LISTED_NOW: usize = 1_000;
/// The browser counts the end from its own clock.
const CLOCK_DIFFERENCE_SECS: i64 = 300;
const SHORTEST_SECS: i64 = 60;

pub(super) type Refusal = (u16, &'static str);

pub(super) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub(super) fn refused((code, error): Refusal) -> (u16, Value) {
    (code, json!({ "saved": false, "fail_closed": true, "error": error }))
}

/// Alerts of one kind, severity, and place in the last seven days.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Row {
    pub(super) kind: String,
    pub(super) severity: String,
    /// Path of the resource group, or of the resource outside a group.
    pub(super) place: String,
}

pub(super) struct Past {
    /// In lower case. Empty for findings without an account.
    pub(super) account: String,
    /// The one kind of a finding without an account.
    pub(super) only_kind: String,
    pub(super) rows: BTreeMap<Row, usize>,
    pub(super) production: BTreeSet<String>,
}

impl Past {
    fn can_mute(&self, row: &Row) -> bool {
        can_be_muted(&row.kind) && !row.place.is_empty() && !self.production.contains(&row.place)
    }

    /// Starts of names that cover enough groups for tests, the largest first.
    pub(super) fn name_starts(&self) -> Vec<(String, usize)> {
        let groups: BTreeSet<&str> =
            self.rows.keys().filter(|row| self.can_mute(row)).filter_map(|row| group_name(&row.place)).collect();
        let mut starts: BTreeMap<&str, usize> = BTreeMap::new();
        for group in &groups {
            for (at, _) in group.match_indices('-') {
                *starts.entry(&group[..=at]).or_default() += 1;
            }
        }
        let mut good: Vec<(String, usize)> = starts
            .into_iter()
            .filter(|(start, n)| *n >= NAME_START_MIN_GROUPS && is_test_name_start(start))
            .map(|(start, n)| (start.to_string(), n))
            .collect();
        good.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.len().cmp(&a.0.len())).then(a.0.cmp(&b.0)));
        good
    }
}

/// What the account of this alert caused lately, or all findings of its kind when it has no account.
async fn read_past(db: &DbHandle, alert_id: &str) -> Result<Past, Refusal> {
    if !is_alert_id(alert_id) {
        return Err((400, "invalid_alert_id"));
    }
    if !db.is_configured() {
        return Err((503, "postgres_unconfigured"));
    }
    let unread = |_| (503, "postgres_unreachable");
    let sql = format!(
        "SELECT value->>'category', COALESCE(value->>'observation', '') FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(&format!("runtime:operational-alert:{alert_id}"))
    );
    let alert = db.query_single_readonly(&sql).await.map_err(unread)?;
    let alert = alert.rows.first().ok_or((404, "alert_not_found"))?;
    let (kind, text) = (cell_str(alert, 0), cell_str(alert, 1));
    let account = recorded_account(&text).to_ascii_lowercase();
    if account.is_empty() && !fdai_domain_core::alert_mute::account_of(&text).is_empty() {
        return Err((409, "account_not_certain"));
    }
    let same = if account.is_empty() {
        format!("value->>'category' = {}", pg_quote_literal(&kind))
    } else {
        format!("position({} in lower(value->>'observation')) > 0", pg_quote_literal(&format!("[actor={account}")))
    };
    let sql = format!(
        "SELECT value->>'category', lower(COALESCE(value->>'severity', '')), \
           COALESCE(NULLIF(value->>'resource', ''), value->>'resource_ref', ''), COALESCE(value->>'observation', ''), \
           COALESCE(NULLIF(value->>'first_detected_at', ''), NULLIF(value->>'detected_at', ''), \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND updated_at >= now() - interval '7 days' AND {same} LIMIT {READ_LIMIT}"
    );
    let (read, production) = tokio::join!(db.query_single_readonly(&sql), db.query_single_readonly(PRODUCTION_GROUPS_SQL));
    let (read, production) = (read.map_err(unread)?, production.map_err(unread)?);
    let since = now() - LOOK_BACK_SECS;
    let mut rows = BTreeMap::new();
    for row in &read.rows {
        let is_recent = parse_rfc3339_epoch_secs(&cell_str(row, 4)).is_some_and(|at| at >= since);
        if !is_recent || recorded_account(&cell_str(row, 3)).to_ascii_lowercase() != account {
            continue;
        }
        let path = neutral_path(&cell_str(row, 2));
        let place = group_path(&path).unwrap_or(&path).to_string();
        *rows.entry(Row { kind: cell_str(row, 0), severity: cell_str(row, 1), place }).or_default() += 1;
    }
    Ok(Past {
        only_kind: if account.is_empty() { kind } else { String::new() },
        account,
        rows,
        production: production.rows.iter().map(|row| cell_str(row, 0)).collect(),
    })
}

/// What a mute of this alert's account would have kept back in the last seven days.
pub(crate) async fn preview_alert_mute<F, R>(db: &DbHandle, alert_id: &str, names_of: F) -> (u16, Value)
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    let past = match read_past(db, alert_id).await {
        Ok(past) => past,
        Err(refusal) => return refused(refusal),
    };
    let accounts = Accounts::read(db, std::iter::once(past.account.as_str()), names_of).await;
    let mut answer = accounts.describe(&past.account);
    let rows: Vec<Value> = past
        .rows
        .iter()
        .map(|(row, n)| {
            json!({
                "kind": row.kind, "severity": row.severity, "place": row.place, "n": n,
                "group": group_name(&row.place).unwrap_or_default(),
                "production": past.production.contains(&row.place),
                "can_mute": past.can_mute(row),
            })
        })
        .collect();
    answer["category"] = json!(past.only_kind);
    answer["rows"] = json!(rows);
    answer["name_starts"] =
        json!(past.name_starts().iter().map(|(start, n)| json!({ "start": start, "groups": n })).collect::<Vec<_>>());
    (200, answer)
}

/// What the browser asks for.
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub(crate) struct MuteRequest {
    alert_id: String,
    kinds: Vec<String>,
    #[serde(default)]
    places: Vec<String>,
    #[serde(default)]
    name_start: String,
    /// Seconds since 1970.
    until: i64,
}

impl MuteRequest {
    /// Checks what needs no records.
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        if !is_alert_id(&self.alert_id) {
            return Err("invalid_alert_id");
        }
        if self.kinds.is_empty() || !self.kinds.iter().all(|kind| can_be_muted(kind)) {
            return Err("kind_must_be_told");
        }
        if self.places.is_empty() == self.name_start.is_empty() || self.places.len() > PLACES_LIMIT {
            return Err("invalid_places");
        }
        if !self.name_start.is_empty() && !is_test_name_start(&self.name_start) {
            return Err("invalid_name_start");
        }
        let left = self.until - now();
        if !(SHORTEST_SECS..=LONGEST_MUTE_SECS + CLOCK_DIFFERENCE_SECS).contains(&left) {
            return Err("invalid_until");
        }
        Ok(())
    }

    fn fits(&self, past: &Past) -> Result<(), Refusal> {
        let open: Vec<&Row> = past.rows.keys().filter(|row| past.can_mute(row)).collect();
        if !self.kinds.iter().all(|kind| open.iter().any(|row| row.kind == *kind)) {
            return Err((409, "kind_not_seen"));
        }
        if !self.places.iter().all(|place| open.iter().any(|row| row.place == *place)) {
            return Err((409, "place_not_seen"));
        }
        if !self.name_start.is_empty() && !past.name_starts().iter().any(|(start, _)| *start == self.name_start) {
            return Err((409, "name_start_not_seen"));
        }
        Ok(())
    }
}

pub(super) async fn stored(db: &DbHandle, condition: &str, limit: usize) -> Result<Vec<Value>, Refusal> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every condition is constant text of this module with at most a number, and no request value reaches it
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key LIKE '{ALERT_MUTE_KEY_PREFIX}%' AND {condition} \
         ORDER BY (value->>'from')::bigint DESC, key LIMIT {limit}"
    );
    let read = db.query_single_readonly(&sql).await.map_err(|_| (503, "postgres_unreachable"))?;
    Ok(read.rows.iter().map(|row| parse_json_cell(row, 0)).collect())
}

/// Who acts: the account of the record, and the name that people know. The name may be empty.
pub(crate) type Person<'a> = (&'a str, &'a str);

pub(crate) async fn start_alert_mute<F, R>(db: &DbHandle, request: &MuteRequest, actor: Person<'_>, names_of: F) -> (u16, Value)
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    match start(db, request, actor, names_of).await {
        Ok(mute) => (200, json!({ "saved": true, "mute": mute })),
        Err(refusal) => refused(refusal),
    }
}

async fn start<F, R>(db: &DbHandle, request: &MuteRequest, (actor, actor_name): Person<'_>, names_of: F) -> Result<Value, Refusal>
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    request.check().map_err(|error| (400, error))?;
    if !db.is_configured() {
        return Err((503, "postgres_unconfigured"));
    }
    if !db.mutations_allowed() {
        return Err((403, "db_writes_disabled"));
    }
    let past = read_past(db, &request.alert_id).await?;
    request.fits(&past)?;
    let sorted = |list: &[String]| list.iter().cloned().collect::<BTreeSet<String>>();
    let (kinds, places) = (sorted(&request.kinds), sorted(&request.places));
    let from = now();
    let until = request.until.min(from + LONGEST_MUTE_SECS);
    let active = stored(db, &format!("NOT value ? 'exception' AND value->>'ended_at' IS NULL AND (value->>'until')::bigint > {from}"), ACTIVE_LIMIT).await?;
    let what = json!({ "account": past.account, "kinds": kinds, "places": places, "name_start": request.name_start });
    // Pressed twice, or sent again after a lost answer.
    let is_same = |mute: &&Value| {
        what.as_object().is_some_and(|what| what.iter().all(|(key, value)| mute[key] == *value))
            && mute["until"].as_i64().is_some_and(|end| (end - until).abs() < SHORTEST_SECS)
    };
    if let Some(same) = active.iter().find(is_same) {
        return Ok(same.clone());
    }
    if active.len() >= ACTIVE_LIMIT {
        return Err((409, "too_many_mutes"));
    }
    let accounts = Accounts::read(db, std::iter::once(past.account.as_str()), names_of).await;
    let id = sha256_hex_raw(format!("{actor}\n{from}\n{until}\n{what}").as_bytes())[..24].to_string();
    let mut mute = what;
    for (key, value) in [
        ("id", json!(id)),
        ("account_label", json!(accounts.label(&past.account))),
        ("by", accounts.describe(&past.account)["by"].clone()),
        ("from", json!(from)),
        ("until", json!(until)),
        ("muted_by", json!(actor)),
        ("muted_by_name", json!(actor_name)),
        ("ended_at", Value::Null),
    ] {
        mute[key] = value;
    }
    db.execute_audited_kv_mutation(&format!("{ALERT_MUTE_KEY_PREFIX}{id}"), &mute.to_string(), actor, "alert.mute", &id)
        .await
        .map_err(|_| (503, "not_saved"))?;
    Ok(mute)
}

/// Ends a mute now. Core notices it before the next message.
pub(crate) async fn end_alert_mute(db: &DbHandle, id: &str, (actor, actor_name): Person<'_>) -> (u16, Value) {
    if !is_mute_id(id) {
        return refused((400, "invalid_mute_id"));
    }
    if !db.is_configured() {
        return refused((503, "postgres_unconfigured"));
    }
    if !db.mutations_allowed() {
        return refused((403, "db_writes_disabled"));
    }
    let at = now();
    let key = format!("{ALERT_MUTE_KEY_PREFIX}{id}");
    let audit = json!({
        "schema_version": "1.0.0", "key": key, "actor": actor, "action_kind": "alert.unmute",
        "idempotency_key": id, "recorded_epoch_s": at,
    });
    // Only these fields change, because Core notes in the same record what it told.
    let sql = format!(
        "WITH ended AS (UPDATE state_kv SET value = value || {}::jsonb, updated_at = now() \
           WHERE key = {} AND value->>'ended_at' IS NULL AND (value->>'until')::bigint > {at} RETURNING 1), \
         audit AS (INSERT INTO state_kv (key, value, updated_at) SELECT {}, {}::jsonb, now() FROM ended \
           ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()) \
         SELECT count(*) FROM ended",
        pg_quote_literal(&json!({ "ended_at": at, "ended_by": actor, "ended_by_name": actor_name }).to_string()),
        pg_quote_literal(&key),
        pg_quote_literal(&format!("console-audit:alert.unmute:{id}")),
        pg_quote_literal(&audit.to_string()),
    );
    match db.save_change_record(&sql).await {
        Ok(true) => (200, json!({ "saved": true })),
        Ok(false) => refused((409, "mute_already_over")),
        Err(_) => refused((503, "not_saved")),
    }
}

pub(crate) fn is_mute_id(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Mutes that are on, and those that ended lately, with what was recorded under each.
pub(crate) async fn fetch_alert_mutes(db: &DbHandle) -> Value {
    let unread = |reason: &str| json!({ "measurement_status": "not-measured", "reason": reason, "mutes": [] });
    if !db.is_configured() {
        return unread("postgres_unconfigured");
    }
    let count = "SELECT value->>'mute_id', count(*) FROM state_kv \
        WHERE key LIKE 'runtime:operational-alert:%' AND value ? 'mute_id' GROUP BY 1";
    let (mutes, counted) = tokio::join!(
        async {
            // What is muted now must never fall out of the list.
            let mut mutes = stored(db, "value->>'closed_at' IS NULL", LISTED_NOW).await?;
            mutes.extend(stored(db, "value->>'closed_at' IS NOT NULL", LISTED).await?);
            Ok::<_, Refusal>(mutes)
        },
        db.query_single_readonly(count)
    );
    let (Ok(mut mutes), Ok(counted)) = (mutes, counted) else { return unread("postgres_unreachable") };
    let counted: BTreeMap<String, i64> =
        counted.rows.iter().map(|row| (cell_str(row, 0), cell_i64(row, 1).unwrap_or(0))).collect();
    let now = now();
    for mute in &mut mutes {
        mute["is_on"] = json!(mute["ended_at"].is_null() && mute["until"].as_i64().is_some_and(|until| until > now));
        if mute["recorded"].is_null() {
            mute["recorded"] = json!(mute["id"].as_str().and_then(|id| counted.get(id)).unwrap_or(&0));
        }
    }
    json!({ "measurement_status": "measured", "mutes": mutes, "now": now })
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "11111111-2222-3333-4444-555555555555";
    const KEY_VAULT: &str = "fdai.mon.al-25";
    const PORT: &str = "fdai.mon.al-10";

    fn request(kinds: &[&str], places: &[&str], name_start: &str, hours: i64) -> MuteRequest {
        MuteRequest {
            alert_id: "a1".into(),
            kinds: kinds.iter().map(|kind| (*kind).to_string()).collect(),
            places: places.iter().map(|name| format!("scope-0000000000000001/resource-group/{name}")).collect(),
            name_start: name_start.into(),
            until: now() + hours * 3600,
        }
    }

    #[test]
    fn a_request_for_what_nobody_may_mute_is_refused_before_anything_is_read() {
        assert_eq!(request(&[KEY_VAULT], &["rg-a"], "", 24 * 7).check(), Ok(()));
        for (request, error) in [
            (request(&[KEY_VAULT, "fdai.mon.al-14"], &["rg-a"], "", 3), "kind_must_be_told"),
            (request(&[], &["rg-a"], "", 3), "kind_must_be_told"),
            (request(&[KEY_VAULT], &[], "", 3), "invalid_places"),
            (request(&[KEY_VAULT], &["rg-a"], "rg-test-", 3), "invalid_places"),
            (request(&[KEY_VAULT], &[], "rg-", 3), "invalid_name_start"),
            (request(&[KEY_VAULT], &["rg-a"], "", 0), "invalid_until"),
            (request(&[KEY_VAULT], &["rg-a"], "", 24 * 8), "invalid_until"),
        ] {
            assert_eq!(request.check(), Err(error));
        }
        assert!(!is_mute_id("x'; --") && is_mute_id("0123456789abcdef01234567"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_mute_is_previewed_saved_once_and_ended_and_production_stays_out() {
        let graph = crate::repos::test_graph::TestGraph::create("alert_mutes", &[], &[]).await;
        let mut sql = String::from(
            "DROP TABLE IF EXISTS ontology_resource, state_kv; \
             CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO ontology_resource VALUES ('scope-0000000000000001/resource-group/rg-shop', 'Resource', \
               '{\"type\": \"resource-group\", \"properties\": {\"tags\": {\"env\": \"prod\"}}}');",
        );
        let recent = "to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";
        for (key, kind, actor, group, at) in [
            ("a1", KEY_VAULT, APP, "rg-test-1", recent),
            ("a2", KEY_VAULT, APP, "rg-test-2", recent),
            ("a3", PORT, APP, "RG-test-3", recent),
            ("a4", "fdai.mon.al-14", APP, "rg-test-1", recent),
            ("a5", KEY_VAULT, APP, "rg-shop", recent),
            ("a6", KEY_VAULT, "eve@example.com", "rg-test-1", recent),
            ("a7", KEY_VAULT, APP, "rg-old", "'2026-01-01T00:00:00Z'"),
            ("a8", KEY_VAULT, "x; ua=[actor=y", "rg-test-1", recent),
        ] {
            sql.push_str(&format!(
                "INSERT INTO state_kv VALUES ('runtime:operational-alert:{key}', jsonb_build_object('state', 'open', 'category', '{kind}', \
                 'severity', 'High', 'resource', 'scope-0000000000000001/resource-group/{group}/providers/a/b/c', \
                 'observation', 'o [actor={actor}; x=1]', 'first_detected_at', {at}));"
            ));
        }
        sql.push_str("UPDATE state_kv SET value = value || '{\"observation\": \"o [ua=1; actor=ann@example.com]\"}' WHERE key LIKE '%:a8';");
        graph.run(&sql).await;
        let db = graph.writable();
        let nobody = |_| async { Asked::default() };

        let (code, seen) = preview_alert_mute(&db, "a1", nobody).await;
        let rows = seen["rows"].as_array().cloned().unwrap_or_default();
        let told: Vec<&str> = rows.iter().filter(|row| row["can_mute"] == false).filter_map(|row| row["kind"].as_str()).collect();
        assert_eq!((code, rows.len(), told), (200, 5, vec!["fdai.mon.al-14", KEY_VAULT]), "{seen}");
        assert_eq!(seen["name_starts"], json!([{ "start": "rg-test-", "groups": 3 }]));
        assert_eq!(preview_alert_mute(&db, "a8", nobody).await.0, 409);

        for (bad, error) in [
            (request(&[KEY_VAULT], &["rg-shop"], "", 3), "place_not_seen"),
            (request(&[KEY_VAULT], &["rg-elsewhere"], "", 3), "place_not_seen"),
            (request(&["cost_anomaly_spike"], &["rg-test-1"], "", 3), "kind_not_seen"),
            (request(&[KEY_VAULT], &[], "rg-dev-", 3), "name_start_not_seen"),
        ] {
            assert_eq!(start_alert_mute(&db, &bad, ("ann@example.com", "Ann"), nobody).await.1["error"], error);
        }
        assert_eq!(start_alert_mute(&graph.db, &request(&[KEY_VAULT], &["rg-test-1"], "", 3), ("ann", ""), nobody).await.0, 403);

        let good = request(&[KEY_VAULT, PORT], &[], "rg-test-", 3);
        let (code, first) = start_alert_mute(&db, &good, ("ann@example.com", "Ann"), nobody).await;
        let (_, second) = start_alert_mute(&db, &good, ("ann@example.com", "Ann"), nobody).await;
        assert_eq!((code, &first["mute"]["id"]), (200, &second["mute"]["id"]), "{first}");
        assert!(fdai_domain_core::alert_mute::AlertMute::read(&first["mute"]).is_some_and(|mute| mute.is_on(now()) && mute.account == APP));

        let id = first["mute"]["id"].as_str().unwrap_or_default().to_string();
        graph.run(&format!("UPDATE state_kv SET value = value || '{{\"mute_id\": \"{id}\"}}' WHERE key LIKE '%:a2'")).await;
        let list = fetch_alert_mutes(&db).await;
        assert_eq!((list["mutes"][0]["is_on"].as_bool(), list["mutes"][0]["recorded"].as_i64()), (Some(true), Some(1)), "{list}");
        assert_eq!(end_alert_mute(&db, &id, ("bob@example.com", "Bob")).await.0, 200);
        assert_eq!(end_alert_mute(&db, &id, ("bob@example.com", "Bob")).await.0, 409);
        let list = fetch_alert_mutes(&db).await;
        assert_eq!((list["mutes"][0]["is_on"].as_bool(), list["mutes"][0]["ended_by"].as_str()), (Some(false), Some("bob@example.com")));
        assert_eq!((&list["mutes"][0]["muted_by_name"], &list["mutes"][0]["ended_by_name"]), (&json!("Ann"), &json!("Bob")));
        let audits = graph.writable().query_single_readonly("SELECT count(*) FROM state_kv WHERE key LIKE 'console-audit:alert.%'").await;
        graph.remove().await;
        assert_eq!(audits.map(|read| cell_str(&read.rows[0], 0)), Ok("2".to_string()));
    }
}
