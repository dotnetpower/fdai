// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The on-call schedule: who takes care of alerts at which time. Core reads the same row.
//!
//! A schedule that is turned off stays as a row without people, so that a page that was opened before
//! cannot bring the old one back.

use super::alert_mutes::{now, refused, Person};
use super::*;
use fdai_adapter_cloud::graph_mail::is_mail_address;
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::on_call::{OnCall, ON_CALL_KEY};

/// Turns that the page lists, the current one included.
const LISTED: usize = 5;

pub(crate) async fn fetch_on_call(db: &DbHandle) -> Value {
    let unread = |reason: &str| json!({ "measurement_status": "not-measured", "reason": reason });
    if !db.is_configured() {
        return unread("postgres_unconfigured");
    }
    let sql = format!("SELECT value::text FROM state_kv WHERE key = '{ON_CALL_KEY}'");
    let Ok(read) = db.query_single_readonly(&sql).await else { return unread("postgres_unreachable") };
    let saved = read.rows.first().map(|row| parse_json_cell(row, 0)).unwrap_or(Value::Null);
    shown(&saved, now())
}

fn shown(saved: &Value, now: i64) -> Value {
    let schedule = serde_json::from_value::<OnCall>(saved.clone()).ok().filter(|schedule| schedule.check().is_ok());
    let turns = schedule.as_ref().map(|schedule| schedule.from_now(now, LISTED)).unwrap_or_default();
    let current = schedule.as_ref().and_then(|schedule| schedule.at(now));
    json!({
        "measurement_status": "measured", "schedule": schedule, "revision": saved["revision"].as_i64().unwrap_or(0),
        "saved_at": saved["saved_at"], "saved_by_name": saved["saved_by_name"], "now": current, "turns": turns,
    })
}

/// Replaces the schedule when nobody changed it since `revision`. `None` turns it off.
pub(crate) async fn save_on_call(db: &DbHandle, schedule: Option<OnCall>, revision: i64, (actor, name): Person<'_>) -> (u16, Value) {
    let at = now();
    let mut value = match schedule {
        None => json!({ "people": [], "every_days": 7, "start": 0, "stand_ins": [] }),
        Some(mut schedule) => {
            schedule.stand_ins.retain(|one| one.until > at);
            if let Err(error) = schedule.check() {
                return refused((400, error));
            }
            if !schedule.persons().all(|one| is_mail_address(&one.mail)) {
                return refused((400, "invalid_mail"));
            }
            json!(schedule)
        }
    };
    if !db.is_configured() {
        return refused((503, "postgres_unconfigured"));
    }
    if !db.mutations_allowed() {
        return refused((403, "db_writes_disabled"));
    }
    let people = value["people"].as_array().map_or(0, Vec::len);
    let next = revision.saturating_add(1);
    value["revision"] = json!(next);
    value["saved_at"] = json!(at);
    value["saved_by"] = json!(actor);
    value["saved_by_name"] = json!(name);
    let audit = json!({
        "schema_version": "1.0.0", "key": ON_CALL_KEY, "actor": actor, "people": people,
        "action_kind": if people == 0 { "alert.on_call.end" } else { "alert.on_call.save" },
        "idempotency_key": format!("on-call:{next}:{at}"), "recorded_epoch_s": at,
    });
    let sql = format!(
        "WITH changed AS (INSERT INTO state_kv (key, value, updated_at) SELECT '{ON_CALL_KEY}', {}::jsonb, now() \
             WHERE {revision} = 0 OR EXISTS (SELECT 1 FROM state_kv WHERE key = '{ON_CALL_KEY}') \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now() \
             WHERE COALESCE((state_kv.value->>'revision')::bigint, 0) = {revision} RETURNING 1), \
         audit AS (INSERT INTO state_kv (key, value, updated_at) SELECT {}, {}::jsonb, now() FROM changed ON CONFLICT (key) DO NOTHING) \
         SELECT count(*) FROM changed",
        pg_quote_literal(&value.to_string()),
        pg_quote_literal(&format!("console-audit:alert.on_call:{next}:{at}")),
        pg_quote_literal(&audit.to_string()),
    );
    match db.save_change_record(&sql).await {
        Ok(true) => (200, json!({ "saved": true, "on_call": shown(&value, at) })),
        Ok(false) => refused((409, "changed_meanwhile")),
        Err(_) => refused((503, "not_saved")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(mails: &[&str]) -> OnCall {
        let person = |mail: &&str| json!({ "name": mail.split('@').next(), "mail": mail });
        serde_json::from_value(json!({ "people": mails.iter().map(person).collect::<Vec<_>>(), "every_days": 7, "start": 1_800_000_000 })).expect("schedule")
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_schedule_is_saved_once_for_each_state_that_was_seen_and_can_be_turned_off() {
        let graph = crate::repos::test_graph::TestGraph::create("on_call", &[], &[]).await;
        graph.run("DROP TABLE IF EXISTS state_kv; CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now());").await;
        let writable = graph.writable();
        let (db, person) = (&writable, ("oid-1", "Lee"));
        let empty = fetch_on_call(db).await;
        assert_eq!((&empty["schedule"], &empty["revision"], &empty["now"]), (&Value::Null, &json!(0), &Value::Null));
        assert_eq!(save_on_call(db, Some(schedule(&["not an address"])), 0, person).await.1["error"], json!("invalid_mail"));
        assert_eq!(save_on_call(db, Some(schedule(&["a@example.com"])), 3, person).await.0, 409, "a state that nobody saved");
        assert_eq!(save_on_call(db, Some(schedule(&["a@example.com", "b@example.com"])), 0, person).await.0, 200);
        assert_eq!(save_on_call(db, Some(schedule(&["c@example.com"])), 0, person).await.0, 409, "seen before the first save");
        let read = fetch_on_call(db).await;
        assert_eq!((&read["revision"], &read["saved_by_name"], &read["schedule"]["people"][1]["mail"]), (&json!(1), &json!("Lee"), &json!("b@example.com")));
        assert_eq!(save_on_call(db, None, 1, person).await.0, 200);
        assert_eq!(fetch_on_call(db).await["schedule"], Value::Null);
        assert_eq!(save_on_call(db, Some(schedule(&["a@example.com"])), 1, person).await.0, 409);
        assert_eq!(save_on_call(db, Some(schedule(&["a@example.com"])), 2, person).await.0, 200);
        let audited = db.query_single_readonly("SELECT string_agg(value->>'action_kind', ',' ORDER BY key) FROM state_kv WHERE key LIKE 'console-audit:%'").await;
        assert_eq!(audited.map(|read| cell_str(&read.rows[0], 0)), Ok("alert.on_call.save,alert.on_call.end,alert.on_call.save".to_string()));
    }

    #[test]
    fn the_page_gets_who_is_on_call_and_who_comes_next() {
        let shown = shown(&json!(schedule(&["a@example.com", "b@example.com"])), 1_800_000_000 + 60);
        assert_eq!(shown["now"]["person"]["name"], json!("a"));
        let names: Vec<_> = shown["turns"].as_array().expect("turns").iter().map(|turn| turn["person"]["name"].clone()).collect();
        assert_eq!(names, ["a", "b", "a", "b", "a"]);
    }
}
