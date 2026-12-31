// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A person asks to check a rule again, and Core answers after it read the resources from Azure.

use super::*;

/// Read by Core: the newest request of each rule. Core never writes it.
const REQUEST_KEY_PREFIX: &str = "operator-state:governance:rule-verify-request:";
/// Written by Core: the newest answer of each rule.
const ANSWER_KEY_PREFIX: &str = "operator-state:governance:rule-verify-answer:";
/// A request that has no answer after this long counts as lost, and a person can ask again.
const WAIT_SECS: i64 = 600;

fn now_secs() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// What the screen shows for one request: `waiting`, `no_answer`, or the state that Core answered.
fn recheck_of(request: &Value, answer: &Value, now: i64) -> Value {
    let mut shown = json!({ "requested_at": request["requested_at"], "state": "waiting" });
    if answer["requested_at"].is_string() && answer["requested_at"] == request["requested_at"] {
        for key in ["state", "reason", "answered_at", "violated", "compliant", "undecided", "settings_not_read"] {
            if let Some(value) = answer.get(key) {
                shown[key] = value.clone();
            }
        }
    } else if now - request["requested_unix"].as_i64().unwrap_or(0) > WAIT_SECS {
        shown["state"] = json!("no_answer");
    }
    shown
}

/// The newest request of every rule, or of one rule, with its answer.
pub(super) async fn load_rechecks(db: &DbHandle, rule_id: Option<&str>) -> Result<Map<String, Value>, String> {
    let which = match rule_id {
        Some(id) => format!("r.key = {}", pg_quote_literal(&format!("{REQUEST_KEY_PREFIX}{id}"))),
        None => format!("r.key LIKE {}", pg_quote_literal(&format!("{REQUEST_KEY_PREFIX}%"))),
    };
    let sql = format!(
        "SELECT r.value->>'rule_id', r.value::text, COALESCE(a.value::text, 'null') FROM state_kv r \
         LEFT JOIN state_kv a ON a.key = {} || (r.value->>'rule_id') WHERE {which}",
        pg_quote_literal(ANSWER_KEY_PREFIX)
    );
    let rows = db.query_single_readonly(&sql).await?.rows;
    let now = now_secs();
    let parsed = |row: &[Option<String>], i: usize| serde_json::from_str(&cell_str(row, i)).unwrap_or(Value::Null);
    Ok(rows.iter().map(|row| (cell_str(row, 0), recheck_of(&parsed(row, 1), &parsed(row, 2), now))).collect())
}

fn not_read() -> (u16, Value) {
    (503, json!({ "code": "recheck_not_read", "message": "The request could not be read." }))
}

/// The newest request of one rule, or null.
pub async fn fetch_rule_recheck(db: &DbHandle, rule_id: &str) -> Result<Value, (u16, Value)> {
    let found = load_rechecks(db, Some(rule_id)).await.map_err(|_| not_read())?;
    Ok(json!({ "rule_id": rule_id, "recheck": found.get(rule_id) }))
}

/// Records that `actor` wants the rule checked again. While a request waits for its answer, asking
/// again returns that request, so impatient clicks do not start more reads of Azure.
pub async fn request_rule_recheck(
    db: &DbHandle,
    rule_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let refuse = |status: u16, code: &str, message: &str| Err((status, json!({ "code": code, "message": message })));
    if !db.is_configured() {
        return refuse(503, "postgres_unconfigured", "PostgreSQL is not configured.");
    }
    if !db.mutations_allowed() {
        return refuse(403, "db_writes_disabled", "This Console does not save changes.");
    }
    if fetch_rule_detail(db, rule_id).await.get("rule").is_none_or(Value::is_null) {
        return refuse(404, "rule_not_found", "The rule was not found.");
    }
    let open = load_rechecks(db, Some(rule_id)).await.map_err(|_| not_read())?;
    if let Some(waiting) = open.get(rule_id).filter(|r| r["state"] == "waiting") {
        return Ok(json!({ "persisted": true, "rule_id": rule_id, "recheck": waiting }));
    }
    let now = now_secs();
    let request = json!({
        "rule_id": rule_id,
        "requested_by": utf8_truncate(actor.trim(), 96),
        "requested_at": format_unix_secs_iso(u64::try_from(now).unwrap_or(0)),
        "requested_unix": now,
    });
    let key = format!("{REQUEST_KEY_PREFIX}{rule_id}");
    let saved = db
        .execute_audited_kv_mutation(&key, &request.to_string(), actor, "governance.rule.verify.requested", idempotency_key)
        .await;
    if saved.is_err() {
        return refuse(500, "rule_verify_persist_failed", "The request was not saved.");
    }
    Ok(json!({ "persisted": true, "rule_id": rule_id, "recheck": recheck_of(&request, &Value::Null, now) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_waits_until_its_own_answer_arrives() {
        let request = json!({ "requested_at": "t2", "requested_unix": 1_000 });
        let state = |answer: Value, now: i64| recheck_of(&request, &answer, now)["state"].clone();
        assert_eq!(state(Value::Null, 1_010), "waiting");
        // The answer to an earlier request is not the answer to this one.
        assert_eq!(state(json!({ "requested_at": "t1", "state": "checked" }), 1_010), "waiting");
        assert_eq!(state(Value::Null, 2_000), "no_answer");
        let answer = json!({ "requested_at": "t2", "state": "checked", "violated": 2, "answered_by": "x" });
        let shown = recheck_of(&request, &answer, 2_000);
        assert_eq!([&shown["state"], &shown["violated"], &shown["answered_by"]], [&json!("checked"), &json!(2), &Value::Null]);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_request_is_kept_once_and_shows_the_answer_of_core() {
        let graph = crate::repos::test_graph::TestGraph::create("rule_rechecks", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 CREATE TABLE audit_log (seq bigserial PRIMARY KEY, event_id text, correlation_id text, actor text, \
                   action_kind text, mode text, entry jsonb, previous_hash text, entry_hash text, \
                   created_at timestamptz DEFAULT now())",
            )
            .await;
        let (writer, rule) = (graph.writable(), "sub-shield.ap-01");
        let ask = |key: &'static str| request_rule_recheck(&writer, rule, "operator", key);
        let first = ask("k1").await;
        let second = ask("k2").await;
        let refused = request_rule_recheck(&graph.db, rule, "operator", "k3").await;
        let unknown = request_rule_recheck(&writer, "no.such.rule", "operator", "k4").await;
        graph
            .run(&format!(
                "INSERT INTO state_kv (key, value) SELECT '{ANSWER_KEY_PREFIX}{rule}', jsonb_build_object( \
                   'requested_at', value->>'requested_at', 'answered_at', '2026-01-01T00:00:00Z', 'state', 'read_again') \
                 FROM state_kv WHERE key = '{REQUEST_KEY_PREFIX}{rule}'"
            ))
            .await;
        let answered = fetch_rule_recheck(&writer, rule).await;
        let never_asked = fetch_rule_recheck(&writer, "sub-shield.ap-02").await;
        let all = load_rechecks(&writer, None).await;
        graph.remove().await;

        let first = first.expect("saved");
        assert_eq!((&first["persisted"], &first["recheck"]["state"]), (&json!(true), &json!("waiting")));
        assert_eq!(second.expect("the same request")["recheck"], first["recheck"]);
        assert_eq!(refused.map_err(|(status, _)| status), Err(403));
        assert_eq!(unknown.map_err(|(status, _)| status), Err(404));
        assert_eq!(answered.expect("read")["recheck"]["state"], "read_again");
        assert_eq!(never_asked.expect("read")["recheck"], Value::Null);
        assert_eq!(all.expect("read").len(), 1);
    }
}
