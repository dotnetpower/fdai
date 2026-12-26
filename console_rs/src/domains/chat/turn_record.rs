//! One record for every question: who asked what, which records were read, how long it took and how it
//! ended. It serves the audit of questions, the measured quality of chat and the model usage.

use super::planned_evidence::PlannedEvidence;
use super::*;

const QUESTION_KEY: &str = "chat:question:";

pub(super) struct TurnOutcome<'a> {
    pub(super) status: &'a str,
    pub(super) answered: bool,
    pub(super) elapsed_ms: u64,
    pub(super) model_calls: &'a [Value],
}

fn asked_by(viewer: &PrivateDataViewer) -> &str {
    match viewer.owner_id() {
        "" => "local-console",
        owner => owner,
    }
}

fn question_record(req: &ParsedStreamRequest, planned: Option<&PlannedEvidence>, outcome: &TurnOutcome<'_>) -> Value {
    let read: Vec<Value> = planned
        .into_iter()
        .flat_map(|p| &p.results)
        .map(|r| json!({"source": r.source, "what": r.what, "total": r.total, "records": r.resource_ids.iter().take(20).collect::<Vec<_>>()}))
        .collect();
    json!({
        "schema_version": "1.0.0",
        "asked_at": now_utc_iso(),
        "asked_by": asked_by(&req.viewer),
        "session_id": req.session_id,
        "request_id": req.request_id,
        "question": req.raw_prompt.chars().take(1000).collect::<String>(),
        "intent": planned.map(|p| p.plan.intent.clone()),
        "read": read,
        "answered": outcome.answered,
        "verification": outcome.status,
        "elapsed_ms": outcome.elapsed_ms,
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
         (SELECT count(*) FROM state_kv WHERE key LIKE 'chat:feedback:%' AND value->>'vote' = 'down' AND updated_at > now() - interval '24 hours') \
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

    #[test]
    fn a_question_record_names_the_person_and_only_measured_calls_count() {
        let req = parse_stream_request(&json!({"message": "VM 몇 대야?", "request_id": "req-1", "session_id": "conv-1"}));
        let calls = [
            json!({"phase": "intent", "model": "m", "input_tokens": 10, "output_tokens": 2}),
            json!({"stage": "generation", "model": "m"}),
        ];
        let outcome = TurnOutcome { status: "v_claim_passed", answered: true, elapsed_ms: 12, model_calls: &calls };
        let record = question_record(&req, None, &outcome);
        assert_eq!(record["asked_by"], "local-console");
        assert_eq!(record["question"], "VM 몇 대야?");
        assert_eq!(measured_calls(&calls), vec![(String::from("chat.intent"), String::from("m"), 10, 2)]);
    }
}
