// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Other installations of FDAI in the watched subscriptions, and which of them an Owner confirmed.
//!
//! Core finds them and writes who installs where. The browser names one of them only by its ID, so nobody
//! can confirm an account or a resource group that Core did not see. Core reads the confirmation again before
//! each alert and holds it against the account and the group.

use super::alert_mutes::{now, refused, Person};
use super::*;
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::other_installation::{is_confirmed, is_installation_id, CONFIRMED_KEY_PREFIX, CONFIRMED_SECS, INSTALLATION_KEY_PREFIX};

const KIND: &str = "fdai_other_installation";
const LISTED: usize = 100;

fn writable(db: &DbHandle, id: &str) -> Result<(), (u16, &'static str)> {
    if !is_installation_id(id) {
        return Err((400, "invalid_installation_id"));
    }
    if !db.is_configured() {
        return Err((503, "postgres_unconfigured"));
    }
    if db.mutations_allowed() { Ok(()) } else { Err((403, "db_writes_disabled")) }
}

/// The alerts of this installation. Core writes the ID behind the account, whose text it cleans first.
fn alerts_of(id: &str) -> String {
    format!(
        "key LIKE 'runtime:operational-alert:%' AND value->>'category' = '{KIND}' AND position({} in value->>'observation') > 0",
        pg_quote_literal(&format!("; installation={id};"))
    )
}

fn audit_sql(action: &str, id: &str, actor: &str, at: i64) -> String {
    let key = format!("console-audit:{action}:{id}:{at}");
    let audit = json!({
        "schema_version": "1.0.0", "key": format!("{CONFIRMED_KEY_PREFIX}{id}"), "actor": actor, "action_kind": action,
        "idempotency_key": format!("{id}:{at}"), "recorded_epoch_s": at,
    });
    format!(
        "INSERT INTO state_kv (key, value, updated_at) SELECT {}, {}::jsonb, now() FROM changed ON CONFLICT (key) DO NOTHING",
        pg_quote_literal(&key),
        pg_quote_literal(&audit.to_string())
    )
}

async fn save(db: &DbHandle, sql: &str, over: &'static str) -> (u16, Value) {
    match db.save_change_record(sql).await {
        Ok(true) => (200, json!({ "saved": true })),
        Ok(false) => refused((409, over)),
        Err(_) => refused((503, "not_saved")),
    }
}

/// The organization installs FDAI with this account in this group. Its open alert is done.
pub(crate) async fn confirm_other_installation(db: &DbHandle, id: &str, (actor, name): Person<'_>) -> (u16, Value) {
    if let Err(refusal) = writable(db, id) {
        return refused(refusal);
    }
    let at = now();
    let what = json!({
        "id": id, "from": at, "until": at + CONFIRMED_SECS, "confirmed_by": actor, "confirmed_by_name": name, "ended_at": null,
    });
    let done = json!({ "state": "acknowledged", "acknowledged_by": actor });
    let sql = format!(
        "WITH seen AS (SELECT value FROM state_kv WHERE key LIKE '{INSTALLATION_KEY_PREFIX}%' AND value->>'id' = {} \
             AND value->'is_fdai' = 'true'::jsonb AND value->'acts' <> '{{}}'::jsonb LIMIT 1), \
         changed AS (INSERT INTO state_kv (key, value, updated_at) \
             SELECT {}, {}::jsonb || jsonb_build_object('by', value->'by', 'caller', value->'caller', 'group', value->'group'), now() FROM seen \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now() RETURNING 1), \
         audit AS ({}), \
         told AS (UPDATE state_kv SET value = value || {}::jsonb || jsonb_build_object('acknowledged_at', now()::text), updated_at = now() \
             WHERE EXISTS (SELECT 1 FROM changed) AND {} AND COALESCE(value->>'state', 'open') = 'open') \
         SELECT count(*) FROM changed",
        pg_quote_literal(id),
        pg_quote_literal(&format!("{CONFIRMED_KEY_PREFIX}{id}")),
        pg_quote_literal(&what.to_string()),
        audit_sql("alert.other_installation.confirm", id, actor, at),
        pg_quote_literal(&done.to_string()),
        alerts_of(id),
    );
    save(db, &sql, "installation_not_seen").await
}

/// Takes the confirmation back. What it kept low since then is critical and open again.
pub(crate) async fn end_other_installation(db: &DbHandle, id: &str, (actor, name): Person<'_>) -> (u16, Value) {
    if let Err(refusal) = writable(db, id) {
        return refused(refusal);
    }
    let at = now();
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let sql = format!(
        "WITH held AS (SELECT key, to_timestamp((value->>'from')::bigint) AS since FROM state_kv \
             WHERE key = {} AND value->>'ended_at' IS NULL AND (value->>'until')::bigint > {at} FOR UPDATE), \
         changed AS (UPDATE state_kv SET value = state_kv.value || {}::jsonb, updated_at = now() FROM held WHERE state_kv.key = held.key RETURNING 1), \
         audit AS ({}), \
         told AS (UPDATE state_kv SET value = (value - ARRAY['acknowledged_by', 'acknowledged_at', 'disposition', 'disposition_reason', 'disposition_class']) \
                 || jsonb_build_object('state', 'open', 'severity', 'critical', 'news_key', {at}, \
                     'observation', replace(value->>'observation', 'confirmed=yes', 'confirmed=no')), updated_at = now() \
             WHERE state_kv.updated_at >= (SELECT since FROM held) AND {}) \
         SELECT count(*) FROM changed",
        pg_quote_literal(&format!("{CONFIRMED_KEY_PREFIX}{id}")),
        pg_quote_literal(&json!({ "ended_at": at, "ended_by": actor, "ended_by_name": name }).to_string()),
        audit_sql("alert.other_installation.end", id, actor, at),
        alerts_of(id),
    );
    save(db, &sql, "confirmation_already_over").await
}

/// Installations that raised an alert, the newest first, with their confirmation.
pub(crate) async fn fetch_other_installations(db: &DbHandle) -> Value {
    let unread = |reason: &str| json!({ "measurement_status": "not-measured", "reason": reason, "installations": [] });
    if !db.is_configured() {
        return unread("postgres_unconfigured");
    }
    let seen = format!(
        "SELECT value::text FROM state_kv WHERE key LIKE '{INSTALLATION_KEY_PREFIX}%' AND value->'acts' <> '{{}}'::jsonb \
         ORDER BY (value->>'created_ms')::bigint DESC LIMIT {LISTED}"
    );
    let confirmed = format!("SELECT value::text FROM state_kv WHERE key LIKE '{CONFIRMED_KEY_PREFIX}%' ORDER BY updated_at DESC LIMIT {LISTED}");
    let (seen, confirmed) = tokio::join!(db.query_single_readonly(&seen), db.query_single_readonly(&confirmed));
    let (Ok(seen), Ok(confirmed)) = (seen, confirmed) else { return unread("postgres_unreachable") };
    let mut confirmed: BTreeMap<String, Value> = confirmed
        .rows
        .iter()
        .map(|row| parse_json_cell(row, 0))
        .filter_map(|one| Some((one["id"].as_str()?.to_string(), one)))
        .collect();
    let now = now();
    let mut show = |id: &str, by: &str, group: &str, one: &Value| {
        let mut confirmation = confirmed.remove(id).unwrap_or(Value::Null);
        if confirmation.is_object() {
            confirmation["is_on"] = json!(is_confirmed(&confirmation, by, group, now));
        }
        json!({ "id": id, "caller": one["caller"], "place": fdai_domain_core::alert_mute::neutral_path(group),
                "created_ms": one["created_ms"], "acts": one["acts"].as_object().map_or(0, Map::len), "confirmation": confirmation })
    };
    let text = |one: &Value, key: &str| one[key].as_str().unwrap_or_default().to_string();
    let mut installations: Vec<Value> = Vec::new();
    for one in seen.rows.iter().map(|row| parse_json_cell(row, 0)) {
        installations.push(show(&text(&one, "id"), &text(&one, "by"), &text(&one, "group"), &one));
    }
    // Core forgets an installation later than a confirmation ends, but somebody can have made the group again.
    let rest: Vec<Value> = {
        let known: Vec<String> = installations.iter().map(|one| text(one, "id")).collect();
        confirmed.values().filter(|one| !known.contains(&text(one, "id"))).cloned().collect()
    };
    for one in rest {
        let mut confirmation = one.clone();
        confirmation["is_on"] = json!(is_confirmed(&one, &text(&one, "by"), &text(&one, "group"), now));
        installations.push(json!({ "id": one["id"], "caller": one["caller"], "place": fdai_domain_core::alert_mute::neutral_path(&text(&one, "group")),
                                   "created_ms": null, "acts": 0, "confirmation": confirmation }));
    }
    json!({ "measurement_status": "measured", "installations": installations })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef01234567";

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_installation_is_confirmed_only_when_core_saw_it_and_its_alert_opens_again_when_that_ends() {
        let graph = crate::repos::test_graph::TestGraph::create("other_installations", &[], &[]).await;
        let group = "/subscriptions/00000000-0000-0000-0000-0000000000bb/resourcegroups/rg-two";
        let seen = |id: &str, acts: Value| json!({ "id": id, "by": "a1", "caller": "a@example.com", "group": group, "created_ms": 5, "is_fdai": true, "acts": acts });
        let alert = |id: &str, state: &str| json!({ "category": KIND, "state": state, "severity": "low", "observation": format!("x [actor=a@example.com; installation={id}; confirmed=yes; roles=]") });
        let other = "ffffffffffffffffffffffff";
        let mut sql = String::from(
            "DROP TABLE IF EXISTS state_kv; CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now());",
        );
        for (key, value) in [
            ("runtime:other-installation:1", seen(ID, json!({ "x": "role:AcrPull" }))),
            ("runtime:other-installation:2", seen(other, json!({}))),
            ("runtime:operational-alert:a1", alert(ID, "open")),
            ("runtime:operational-alert:a2", alert(other, "open")),
        ] {
            sql.push_str(&format!("INSERT INTO state_kv (key, value) VALUES ('{key}', '{value}'::jsonb);"));
        }
        graph.run(&sql).await;
        let writable = graph.writable();
        let db = &writable;
        let states = || async {
            let rows = db.query_single_readonly("SELECT string_agg(concat_ws(' ', right(key, 2), value->>'state', value->>'severity', substring(value->>'observation' from 'confirmed=[a-z]+')), ', ' ORDER BY key) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await;
            rows.map(|read| cell_str(&read.rows[0], 0)).unwrap_or_default()
        };
        let person = ("oid-1", "kim");
        assert_eq!(confirm_other_installation(db, "x'; --", person).await.0, 400);
        for id in [other, "00000000ffffffffffffffff"] {
            assert_eq!(confirm_other_installation(db, id, person).await.0, 409, "nothing to confirm");
        }
        assert_eq!(end_other_installation(db, ID, person).await.0, 409);
        assert_eq!(confirm_other_installation(db, ID, person).await.0, 200);
        assert_eq!(states().await, "a1 acknowledged low confirmed=yes, a2 open low confirmed=yes");
        let list = fetch_other_installations(db).await;
        let one = &list["installations"][0];
        assert_eq!(list["installations"].as_array().map(Vec::len), Some(1), "{list}");
        assert_eq!((&one["confirmation"]["is_on"], &one["confirmation"]["confirmed_by_name"], &one["acts"]), (&json!(true), &json!("kim"), &json!(1)));
        assert!(one["place"].as_str().is_some_and(|place| place.starts_with("scope-") && place.ends_with("/resource-group/rg-two")));

        assert_eq!(end_other_installation(db, ID, person).await.0, 200);
        assert_eq!(states().await, "a1 open critical confirmed=no, a2 open low confirmed=yes");
        assert_eq!(fetch_other_installations(db).await["installations"][0]["confirmation"]["is_on"], json!(false));
        assert_eq!(end_other_installation(db, ID, person).await.0, 409, "only once");
        let audited = db.query_single_readonly("SELECT count(*) FROM state_kv WHERE key LIKE 'console-audit:alert.other_installation.%' AND value->>'actor' = 'oid-1'").await;
        assert_eq!(audited.map(|read| cell_i64(&read.rows[0], 0)), Ok(Some(2)));
    }
}
