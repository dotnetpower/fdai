// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Compares every number of an answer with its record: what it counts, whose record it is, and whether it
//! is the whole. It runs after the answer was sent and only observes: no answer changes because of it.
//! What it finds is kept with the question, so that its mistakes are known before it may stop an answer.

use super::planned_evidence::{post_to_operator, record_texts, PlannedEvidence};
use super::*;
use fdai_domain_core::conversation_grounding::number_claims::{judge_numbers, stated_numbers, NumberFinding, RecordBlock};

const SETTING: &str = "FDAI_CHAT_NUMBER_REVIEW";
const REVIEW_KEY: &str = "chat:number-review:";
const READING_DEADLINE: Duration = Duration::from_secs(30);
/// The Operator service reads two at once and refuses more. Nobody waits for a review, so the next answers
/// stand in line here for a while.
static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
const LINE_DEADLINE: Duration = Duration::from_secs(60);

fn is_on() -> bool {
    fdai_contracts::runtime_settings::var(SETTING).is_ok_and(|v| v.trim() == "observe")
}

/// The records as the answer model saw them, one block for each lookup.
fn blocks_of(planned: &PlannedEvidence, open_item: &str) -> Vec<RecordBlock> {
    let mut blocks: Vec<RecordBlock> = record_texts(planned)
        .into_iter()
        .zip(&planned.results)
        .map(|(text, r)| RecordBlock {
            owner: r.agent.to_string(),
            complete: r.is_complete() && !text.contains("are left out here"),
            text,
        })
        .collect();
    if !open_item.is_empty() {
        let text = format!("[screen] the item that is open on the screen\n{open_item}");
        blocks.push(RecordBlock { owner: String::new(), complete: true, text });
    }
    blocks
}

/// What the operator, the earlier answers and the saved notes said.
fn said_before(req: &ParsedStreamRequest, planned: &PlannedEvidence, history: &[Value]) -> String {
    let earlier = history.iter().filter_map(|h| h.get("content").and_then(Value::as_str));
    let notes = planned.notes.iter().map(|(_, note)| note.as_str());
    std::iter::once(req.raw_prompt.as_str()).chain(earlier).chain(notes).collect::<Vec<_>>().join("\n")
}

/// Reads and judges the numbers of an answer that a model wrote from records, and keeps the result.
pub(super) async fn observe_numbers(
    state: &AppState,
    auth: &SafeAuthHeaders,
    req: &ParsedStreamRequest,
    planned: &PlannedEvidence,
    history: &[Value],
    open_item: &str,
    answer: &UpstreamStreamResult,
) {
    let by_model = answer.verification.as_ref().and_then(|v| v.get("status")).and_then(Value::as_str).is_some_and(|s| s.starts_with("v_claim"));
    let Some(text) = answer.answer.as_deref().filter(|_| by_model && is_on() && state.db.is_configured()) else {
        return;
    };
    // An attached document must not be stored, and a finding can repeat a number of it.
    let numbers = stated_numbers(text).len();
    if numbers == 0 || planned.has_document() || !planned.has_basis() {
        return;
    }
    let blocks = blocks_of(planned, open_item);
    let payload = json!({
        "question": req.raw_prompt,
        "answer": text,
        "records": blocks.iter().map(RecordBlock::to_json).collect::<Vec<_>>(),
    });
    let ask = |payload: Value| async move {
        match tokio::time::timeout(LINE_DEADLINE, READERS.acquire()).await {
            Ok(Ok(_place)) => post_to_operator(&state.upstream, auth, "/chat/number-reading", &payload, READING_DEADLINE).await.unwrap_or(Value::Null),
            _ => json!({"reason": "too_many_waiting"}),
        }
    };
    let reply = ask(payload.clone()).await;
    let reading = reply.get("reading").and_then(Value::as_str).unwrap_or("");
    let mut review = judge_numbers(text, &blocks, reading, &said_before(req, planned, history));
    // Most doubts of the first reading are wrong, so only those that a second look confirms count.
    let doubted = review.as_ref().map_or(0, |r| r.findings.len());
    let mut second = Value::Null;
    if let Some(first) = review.take_if(|r| !r.findings.is_empty()) {
        let mut payload = payload;
        payload["doubts"] = first.findings.iter().map(NumberFinding::to_json).collect();
        second = ask(payload).await;
        review = Some(first.settled(second.get("reading").and_then(Value::as_str).unwrap_or("")));
    }
    let record = json!({
        "schema_version": "1.0.0",
        "request_id": req.request_id,
        "mode": "observe",
        "numbers": numbers,
        // Without a reading nothing is known about the answer. That is not "nothing found".
        "read": review.is_some(),
        "reason": if review.is_some() { Value::Null } else { reply.get("reason").cloned().unwrap_or_else(|| json!("no_reading")) },
        "doubted_at_first": doubted,
        "result": review.map(|r| r.to_json()),
        "model": reply.get("model"),
        "usage": reply.get("usage"),
        "second_usage": second.get("usage"),
        "duration_ms": reply.get("duration_ms"),
        "prompt_version": reply.get("prompt_version"),
    });
    let key = format!("{REVIEW_KEY}{}", req.request_id);
    if let Err(reason) = state.db.execute_audited_kv_mutation(&key, &record.to_string(), "console-chat", "chat_number_review", &req.request_id).await {
        eprintln!("[fdai-console] the number review of {} was not kept: {reason}", req.request_id);
    }
    let used = |reply: &Value| {
        let tokens = |key: &str| reply.pointer(&format!("/usage/{key}")).and_then(Value::as_u64);
        Some((String::from("chat.number_review"), reply.get("model")?.as_str()?.to_string(), tokens("input_tokens")?, tokens("output_tokens")?))
    };
    let calls: Vec<_> = [&reply, &second].into_iter().filter_map(used).collect();
    if !calls.is_empty() {
        if let Err(reason) = state.db.insert_chat_llm_usage(&req.request_id, &req.tier, &calls).await {
            eprintln!("[fdai-console] model usage of {} was not recorded: {reason}", req.request_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::chat::LookupResult;

    #[test]
    fn a_block_knows_its_owner_and_whether_it_is_complete() {
        let result = |total: Option<i64>, listed: usize, agent: &'static str| LookupResult {
            source: String::from("agent"),
            what: String::from("records"),
            total,
            listed,
            agent,
            lines: vec![String::from("1. a")],
            ..LookupResult::default()
        };
        let mut planned = PlannedEvidence::unread();
        planned.results = vec![result(Some(1), 1, "Vidar"), result(Some(9), 1, ""), result(None, 0, "")];
        let blocks = blocks_of(&planned, "INC-1");
        let seen: Vec<(&str, bool)> = blocks.iter().map(|b| (b.owner.as_str(), b.complete)).collect();
        assert_eq!(seen, [("Vidar", true), ("", false), ("", false), ("", true)]);
        assert!(blocks[0].text.starts_with("[agent] records | total=1 (complete)"), "{}", blocks[0].text);
    }

    #[test]
    fn only_the_word_observe_turns_it_on() {
        assert!(!is_on(), "off without a setting");
    }
}
