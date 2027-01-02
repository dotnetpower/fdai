// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One record for every question: who asked what, which records were read, how long it took and how it
//! ended. It serves the audit of questions, the measured quality of chat and the model usage.

use super::planned_evidence::{record_rules_version, PlannedEvidence};
use super::*;

const QUESTION_KEY: &str = "chat:question:";

pub(super) struct TurnOutcome<'a> {
    pub(super) status: &'a str,
    pub(super) answered: bool,
    pub(super) elapsed_ms: u64,
    /// From the arrival of the question to the first text of the answer. `None` for an answer that
    /// was sent in one piece.
    pub(super) first_text_ms: Option<u64>,
    pub(super) answer: &'a UpstreamStreamResult,
    pub(super) model_calls: &'a [Value],
}

fn asked_by(viewer: &PrivateDataViewer) -> &str {
    match viewer.owner_id() {
        "" => "local-console",
        owner => owner,
    }
}

/// Where the time went, whether the answer had to be written again, and which model and which prompt
/// text produced it. Without them nobody can tell a slower day from a slower release.
fn measured(planned: Option<&PlannedEvidence>, outcome: &TurnOutcome<'_>) -> Value {
    let checked = |key: &str| outcome.answer.verification.as_ref().and_then(|v| v.get(key));
    let version = |prompt: Option<&Value>| prompt.and_then(|p| p.get("version")).cloned();
    // Without a model the plan holds only the names in the question, and no model time exists.
    let by_model = planned.filter(|p| p.model.is_some());
    json!({
        "planned_by": match planned {
            Some(p) if p.model.is_some() => "model",
            Some(_) => "names",
            None => "none",
        },
        "first_text_ms": outcome.first_text_ms,
        "plan_ms": by_model.map(|p| p.plan_ms),
        "read_ms": planned.map(|p| p.read_ms),
        "generation_ms": Some(outcome.answer.elapsed_ms).filter(|ms| *ms > 0),
        "rewrites": checked("retries_used").and_then(Value::as_u64).unwrap_or(0),
        "replaced_by_records": checked("status").and_then(Value::as_str) == Some("fail_closed_verified_evidence"),
        "models": {"plan": by_model.and_then(|p| p.model.clone()), "answer": outcome.answer.model},
        "prompt_versions": {
            "plan": by_model.and_then(|p| version(p.prompt.as_ref())),
            "answer": version(outcome.answer.prompt.as_ref()),
            "records": planned.map(|_| record_rules_version()),
        },
    })
}

fn question_record(req: &ParsedStreamRequest, planned: Option<&PlannedEvidence>, outcome: &TurnOutcome<'_>) -> Value {
    let read: Vec<Value> = planned
        .into_iter()
        .flat_map(|p| &p.results)
        .map(|r| json!({"source": r.source, "what": r.what, "total": r.total, "records": r.resource_ids.iter().take(20).collect::<Vec<_>>()}))
        .collect();
    json!({
        "schema_version": "1.1.0",
        "asked_at": now_utc_iso(),
        "asked_by": asked_by(&req.viewer),
        "session_id": req.session_id,
        "request_id": req.request_id,
        "question": req.raw_prompt.chars().take(1000).collect::<String>(),
        "intent": planned.map(|p| p.plan.intent.clone()),
        "read": read,
        // A saved answer is brought up to date with the same reads.
        "plan": planned.map(|p| super::turn_basis::TurnBasis::of(p).plan),
        "answered": outcome.answered,
        "verification": outcome.status,
        "elapsed_ms": outcome.elapsed_ms,
        "measured": measured(planned, outcome),
    })
}

/// `(stage, model, input tokens, output tokens)` of every call that reported its tokens. A call
/// without them is left out, because zero would be a made-up number.
fn measured_calls(calls: &[Value]) -> Vec<(String, String, u64, u64)> {
    calls
        .iter()
        .filter_map(|c| {
            let text = |key: &str| c.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
            Some((
                format!("chat.{}", text("stage").or_else(|| text("phase"))?),
                text("model")?.to_string(),
                c.get("input_tokens")?.as_u64()?,
                c.get("output_tokens")?.as_u64()?,
            ))
        })
        .collect()
}

pub(super) async fn record_turn(
    db: &crate::db::DbHandle,
    req: &ParsedStreamRequest,
    planned: Option<&PlannedEvidence>,
    outcome: &TurnOutcome<'_>,
) {
    if req.prompt.trim().is_empty() || !db.is_configured() {
        return;
    }
    let record = question_record(req, planned, outcome).to_string();
    let key = format!("{QUESTION_KEY}{}", req.request_id);
    let actor = asked_by(&req.viewer);
    let stored = db
        .execute_audited_kv_mutation(&key, &record, actor, "chat_question", &req.request_id)
        .await;
    if let Err(reason) = stored {
        eprintln!("[fdai-console] chat question {} has no audit record: {reason}", req.request_id);
    }
    let calls = measured_calls(outcome.model_calls);
    if let Err(reason) = db.insert_chat_llm_usage(&req.request_id, &req.tier, &calls).await {
        eprintln!("[fdai-console] model usage of {} was not recorded: {reason}", req.request_id);
    }
}

/// What the questions of the last 24 hours show. `None` when nothing could be read.
pub(super) async fn chat_quality(db: &crate::db::DbHandle) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    let sql = format!(
        "WITH q AS (SELECT value v, updated_at FROM state_kv WHERE key LIKE '{QUESTION_KEY}%' \
         AND updated_at > now() - interval '24 hours') \
         SELECT count(*), count(*) FILTER (WHERE v->>'answered' = 'true'), \
         count(*) FILTER (WHERE v->>'verification' IN ('v_claim_passed', 'v_claim_retried_passed')), \
         COALESCE(percentile_cont(0.5) WITHIN GROUP (ORDER BY (v->>'elapsed_ms')::bigint)::bigint::text, ''), \
         COALESCE(percentile_cont(0.95) WITHIN GROUP (ORDER BY (v->>'elapsed_ms')::bigint)::bigint::text, ''), \
         COALESCE(max(v->>'asked_at') FILTER (WHERE v->>'answered' = 'true'), ''), \
         COALESCE(max(v->>'asked_at') FILTER (WHERE v->>'answered' = 'false'), ''), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'chat:feedback:%' AND value->>'vote' = 'up' AND updated_at > now() - interval '24 hours'), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'chat:feedback:%' AND value->>'vote' = 'down' AND updated_at > now() - interval '24 hours'), \
         COALESCE(percentile_cont(0.5) WITHIN GROUP (ORDER BY (v->'measured'->>'first_text_ms')::bigint)::bigint::text, ''), \
         COALESCE(percentile_cont(0.95) WITHIN GROUP (ORDER BY (v->'measured'->>'first_text_ms')::bigint)::bigint::text, ''), \
         COALESCE(percentile_cont(0.5) WITHIN GROUP (ORDER BY (v->'measured'->>'plan_ms')::bigint)::bigint::text, ''), \
         CASE WHEN count(v->'measured') > 0 THEN count(*) FILTER (WHERE (v->'measured'->>'rewrites')::bigint > 0) END, \
         CASE WHEN count(v->'measured') > 0 THEN count(*) FILTER (WHERE v->'measured'->>'replaced_by_records' = 'true') END \
         FROM q"
    );
    let table = db.query_single_readonly(&sql).await.ok()?;
    let row = table.rows.first()?;
    let text = |i: usize| crate::db::cell_str(row, i);
    let number = |i: usize| text(i).parse::<i64>().ok();
    Some(json!({
        "window_hours": 24,
        "questions": number(0),
        "answered": number(1),
        "passed_the_check": number(2),
        "elapsed_ms_p50": number(3),
        "elapsed_ms_p95": number(4),
        "first_text_ms_p50": number(9),
        "first_text_ms_p95": number(10),
        "plan_ms_p50": number(11),
        "written_again": number(12),
        "replaced_by_records": number(13),
        "last_answer_at": Some(text(5)).filter(|s| !s.is_empty()),
        "last_failure_at": Some(text(6)).filter(|s| !s.is_empty()),
        "helpful": number(7),
        "needs_improvement": number(8),
    }))
}

/// Keep, change or take back the vote of one person on one answer.
pub(super) async fn api_chat_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let refuse = |status: StatusCode, code: &str| {
        secure_json_response(status, json!({ "saved": false, "error": code }))
    };
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return refuse(StatusCode::FORBIDDEN, code);
    }
    let Some(_lease) = try_acquire_chat_write_lease() else {
        return refuse(StatusCode::TOO_MANY_REQUESTS, "write_concurrency_limit");
    };
    let parsed: Value = match to_bytes(body, 8 * 1024).await.map(|raw| serde_json::from_slice(&raw)) {
        Ok(Ok(v)) => v,
        _ => return refuse(StatusCode::BAD_REQUEST, "invalid_json"),
    };
    let request_id = parsed.get("request_id").and_then(Value::as_str).unwrap_or("").trim();
    let vote = parsed.get("vote").and_then(Value::as_str).unwrap_or("");
    if !crate::repos::chat::is_safe_chat_session_key(request_id) || !matches!(vote, "up" | "down" | "none") {
        return refuse(StatusCode::BAD_REQUEST, "invalid_feedback");
    }
    let viewer = private_data_viewer(&state, &headers).await;
    let actor = asked_by(&viewer);
    let record = json!({
        "request_id": request_id,
        "session_id": sanitize_session_id(parsed.get("session_id").and_then(Value::as_str), ""),
        "vote": vote,
        "voted_by": actor,
        "voted_at": now_utc_iso(),
    });
    let key = format!("chat:feedback:{request_id}:{actor}");
    match state
        .db
        .execute_audited_kv_mutation(&key, &record.to_string(), actor, "chat_feedback", &key)
        .await
    {
        Ok(_) => secure_json_response(StatusCode::OK, json!({ "saved": true, "vote": vote })),
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, "feedback_not_saved"),
    }
}

/// The votes that this person gave on the answers of one conversation.
pub(super) async fn add_votes(db: &crate::db::DbHandle, viewer: &PrivateDataViewer, session: &mut Value) {
    let Some(turns) = session.get_mut("turns").and_then(Value::as_array_mut) else {
        return;
    };
    let actor = asked_by(viewer);
    let key_of = |turn: &Value| {
        let id = turn.get("request_id").and_then(Value::as_str).filter(|s| !s.is_empty())?;
        Some(format!("chat:feedback:{id}:{actor}"))
    };
    let keys: Vec<String> = turns.iter().filter_map(key_of).map(|k| fdai_adapter_postgres::pg_quote_literal(&k)).collect();
    if keys.is_empty() || !db.is_configured() {
        return;
    }
    let sql = format!("SELECT key, value->>'vote' FROM state_kv WHERE key IN ({})", keys.join(", "));
    let Ok(table) = db.query_single_readonly(&sql).await else {
        return;
    };
    let votes: std::collections::BTreeMap<String, String> = table
        .rows
        .iter()
        .map(|row| (crate::db::cell_str(row, 0), crate::db::cell_str(row, 1)))
        .collect();
    for turn in turns {
        if let Some(vote) = key_of(turn).and_then(|k| votes.get(&k)) {
            turn["vote"] = json!(vote);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_of(verification: Value) -> UpstreamStreamResult {
        UpstreamStreamResult {
            reachable: true,
            status: 200,
            answer: Some(String::from("14대입니다.")),
            model: Some(String::from("m")),
            source: None,
            usage: None,
            verification: Some(verification),
            prompt: Some(json!({"version": "0123456789ab", "system_prompt": "s"})),
            elapsed_ms: 900,
        }
    }

    #[test]
    fn a_question_record_says_where_the_time_went_and_that_the_answer_was_written_again() {
        let measured_of = |status: &str, retries: u64, first: Option<u64>| {
            let answer = answer_of(json!({"status": status, "retries_used": retries}));
            let outcome = TurnOutcome { status: "", answered: true, elapsed_ms: 1500, first_text_ms: first, answer: &answer, model_calls: &[] };
            measured(None, &outcome)
        };
        let rewritten = measured_of("v_claim_retried_passed", 1, Some(600));
        assert_eq!(rewritten["first_text_ms"], 600);
        assert_eq!(rewritten["generation_ms"], 900);
        assert_eq!(rewritten["rewrites"], 1);
        assert_eq!(rewritten["replaced_by_records"], false);
        assert_eq!(rewritten["models"]["answer"], "m");
        assert_eq!(rewritten["prompt_versions"]["answer"], "0123456789ab");
        // Nothing planned the question, so there is no plan time. That is not zero.
        assert_eq!(rewritten["planned_by"], "none");
        assert_eq!(rewritten["plan_ms"], Value::Null);
        let refused = measured_of("fail_closed_verified_evidence", 1, None);
        assert_eq!(refused["replaced_by_records"], true);
        assert_eq!(refused["first_text_ms"], Value::Null);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_quality_of_a_day_leaves_out_what_older_records_did_not_measure() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_quality", &[], &[]).await;
        let old = r#"{"answered": true, "verification": "v_claim_passed", "elapsed_ms": 9000}"#;
        let new = |first: &str, rewrites: u8| {
            format!(r#"{{"answered": true, "verification": "v_claim_passed", "elapsed_ms": 3000, "measured": {{"first_text_ms": {first}, "plan_ms": 1500, "rewrites": {rewrites}, "replaced_by_records": false}}}}"#)
        };
        graph
            .run(&format!(
                "CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv (key, value) VALUES ('chat:question:old', '{old}')"
            ))
            .await;
        let before = chat_quality(&graph.db).await.expect("read");
        graph
            .run(&format!(
                "INSERT INTO state_kv (key, value) VALUES ('chat:question:a', '{}'), ('chat:question:b', '{}'), ('chat:question:c', '{}')",
                new("2000", 1), new("2000", 0), new("null", 0)
            ))
            .await;
        let after = chat_quality(&graph.db).await.expect("read");
        graph.remove().await;
        assert_eq!(before["questions"], 1);
        for unknown in ["first_text_ms_p50", "plan_ms_p50", "written_again", "replaced_by_records"] {
            assert_eq!(before[unknown], Value::Null, "{unknown}");
        }
        assert_eq!((&after["questions"], &after["first_text_ms_p50"]), (&json!(4), &json!(2000)));
        assert_eq!((&after["plan_ms_p50"], &after["written_again"]), (&json!(1500), &json!(1)));
        assert_eq!(after["replaced_by_records"], 0);
    }

    #[test]
    fn a_question_record_names_the_person_and_only_measured_calls_count() {
        let req = parse_stream_request(&json!({"message": "VM 몇 대야?", "request_id": "req-1", "session_id": "conv-1"}));
        let calls = [
            json!({"phase": "intent", "model": "m", "input_tokens": 10, "output_tokens": 2}),
            json!({"stage": "generation", "model": "m"}),
        ];
        let answer = answer_of(json!({"status": "v_claim_passed", "retries_used": 0}));
        let outcome = TurnOutcome { status: "v_claim_passed", answered: true, elapsed_ms: 12, first_text_ms: None, answer: &answer, model_calls: &calls };
        let record = question_record(&req, None, &outcome);
        assert_eq!(record["asked_by"], "local-console");
        assert_eq!(record["question"], "VM 몇 대야?");
        assert_eq!(measured_calls(&calls), vec![(String::from("chat.intent"), String::from("m"), 10, 2)]);
    }
}
