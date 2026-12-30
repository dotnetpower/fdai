// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `POST /chat/number-reading`: a second model reads which record line each number of an answer comes
//! from. The Console compares that with the records and can send the numbers that don't fit back as
//! `doubts` for a second look. The route reads no record and changes nothing.

use super::evidence_plan_route::model_for;
use super::patient_model::with_patience;
use super::*;
use fdai_domain_core::conversation_grounding::number_claims::{
    build_doubt_prompts, build_number_reading_prompts, number_reading_prompt_version, NumberFinding, RecordBlock,
};

/// Answers come first, so only few readings run at once and none waits for a busy model.
const MAX_AT_ONCE: usize = 2;
const MAX_BLOCKS: usize = 24;
/// The thinking counts too.
const MAX_OUTPUT_TOKENS: u32 = 8000;
static ACTIVE_READINGS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_AT_ONCE);

pub(super) async fn handle_number_reading(body: Body) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        let err = serde_json::json!({"error": {"status": status.as_u16(), "message": message}});
        json_api_response(status, &err, &[], false)
    };
    let unavailable = |reason: &str| {
        let answer = serde_json::json!({"available": false, "reason": reason});
        json_api_response(StatusCode::OK, &answer, &[], false)
    };
    let Ok(raw) = to_bytes(body, MAX_CHAT_BODY_BYTES).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "number-reading body exceeds 128 KiB limit");
    };
    let Ok(request) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid number-reading JSON payload");
    };
    let text = |key: &str| request.get(key).and_then(serde_json::Value::as_str).unwrap_or("").trim();
    let blocks: Vec<RecordBlock> =
        request.get("records").and_then(serde_json::Value::as_array).into_iter().flatten().map(RecordBlock::from_json).collect();
    if blocks.len() > MAX_BLOCKS {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "too many records in one number-reading request");
    }
    let doubts: Vec<NumberFinding> =
        request.get("doubts").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(NumberFinding::from_json).collect();
    let prompts = if doubts.is_empty() {
        build_number_reading_prompts(text("question"), text("answer"), &blocks)
    } else {
        build_doubt_prompts(text("question"), text("answer"), &blocks, &doubts)
    };
    let Some((system, user)) = prompts else {
        return unavailable("the answer states no amount");
    };
    let Ok(_turn) = ACTIVE_READINGS.try_acquire() else {
        return unavailable("number_reading_busy");
    };
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("numbers", &config.deployment, &system);
    let started = std::time::Instant::now();
    let reading = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        // Without thinking, the model wrote two equal meanings and called them different. Nobody waits for it.
        Some("low"),
        with_patience(&config, std::time::Duration::ZERO, None, |_| {
            adapter.complete_chat_with_history_usage_capped_and_cache_key(
                &config,
                &system,
                &[],
                &user,
                true,
                Some(MAX_OUTPUT_TOKENS),
                Some(&cache_key),
            )
        }),
    );
    let answer = fdai_adapter_cloud::model_routing_policy::untimed(reading).await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let body = serde_json::json!({
        "available": true,
        "reading": answer.text,
        "model": answer.model,
        "duration_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        "usage": {
            "input_tokens": answer.prompt_tokens,
            "output_tokens": answer.completion_tokens,
            "cached_tokens": answer.cached_tokens,
            "reasoning_tokens": answer.reasoning_tokens,
            "total_tokens": answer.total_tokens
        },
        "prompt_version": number_reading_prompt_version()
    });
    json_api_response(StatusCode::OK, &body, &[], false)
}
