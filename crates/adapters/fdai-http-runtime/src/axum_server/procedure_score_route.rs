// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `POST /chat/procedure-score`: how far two answers show the steps of a team procedure. The route reads no
//! record and changes nothing. Without a score the Console shows both answers side by side.

use super::evidence_plan_route::model_for;
use super::patient_model::with_patience;
use super::*;
use fdai_domain_core::conversation_grounding::procedure_score::{build_procedure_score_prompts, parse_procedure_score, score, steps_of, ALWAYS};

const MAX_ANSWER_CHARS: usize = 12_000;
const MAX_OUTPUT_TOKENS: u32 = 6000;
static ACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub(super) async fn handle_procedure_score(body: Body) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        json_api_response(status, &serde_json::json!({"error": {"status": status.as_u16(), "message": message}}), &[], false)
    };
    let unavailable = |reason: &str| json_api_response(StatusCode::OK, &serde_json::json!({"available": false, "reason": reason}), &[], false);
    let Ok(raw) = to_bytes(body, MAX_CHAT_BODY_BYTES).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "procedure-score body exceeds 128 KiB limit");
    };
    let Ok(request) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid procedure-score JSON payload");
    };
    let text = |key: &str| request.get(key).and_then(serde_json::Value::as_str).unwrap_or("").trim().chars().take(MAX_ANSWER_CHARS).collect::<String>();
    let (question, steps, first, second) = (text("question"), steps_of(&text("steps")), text("first"), text("second"));
    if steps.is_empty() || first.is_empty() || second.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "the steps and both answers are needed");
    }
    let Ok(_turn) = ACTIVE.acquire().await else {
        return unavailable("procedure_score_busy");
    };
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let (system, user) = build_procedure_score_prompts(&question, &steps, &first, &second);
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("procedure-score", &config.deployment, &system);
    let reading = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        Some("low"),
        with_patience(&config, std::time::Duration::ZERO, None, |_| {
            adapter.complete_chat_with_history_usage_capped_and_cache_key(&config, &system, &[], &user, true, Some(MAX_OUTPUT_TOKENS), Some(&cache_key))
        }),
    );
    let answer = match fdai_adapter_cloud::model_routing_policy::untimed(reading).await {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let Some(points) = parse_procedure_score(&answer.text, steps.len() + ALWAYS.len(), &first, &second) else {
        return unavailable("procedure_score_unreadable");
    };
    json_api_response(
        StatusCode::OK,
        &serde_json::json!({
            "available": true,
            "first": score(points.iter().map(|point| point.first)),
            "second": score(points.iter().map(|point| point.second)),
            "steps": steps,
            "points": points.iter().map(|point| [point.first.word(), point.second.word()]).collect::<Vec<_>>(),
            "model": answer.model,
            "usage": {"input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "total_tokens": answer.total_tokens},
        }),
        &[],
        false,
    )
}
