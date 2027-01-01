// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `POST /chat/result-change`: whether the new answer to a repeated question says something else than the
//! earlier one. The route reads no record and changes nothing. Without an answer the Console tells the person.

use super::evidence_plan_route::model_for;
use super::patient_model::with_patience;
use super::*;
use fdai_domain_core::conversation_grounding::result_change::{build_result_change_prompts, parse_result_change};

const MAX_AT_ONCE: usize = 2;
const MAX_ANSWER_CHARS: usize = 16_000;
const MAX_OUTPUT_TOKENS: u32 = 4000;
static ACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_AT_ONCE);

pub(super) async fn handle_result_change(body: Body) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        json_api_response(status, &serde_json::json!({"error": {"status": status.as_u16(), "message": message}}), &[], false)
    };
    let unavailable = |reason: &str| json_api_response(StatusCode::OK, &serde_json::json!({"available": false, "reason": reason}), &[], false);
    let Ok(raw) = to_bytes(body, MAX_CHAT_BODY_BYTES).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "result-change body exceeds 128 KiB limit");
    };
    let Ok(request) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid result-change JSON payload");
    };
    let text = |key: &str| request.get(key).and_then(serde_json::Value::as_str).unwrap_or("").trim().chars().take(MAX_ANSWER_CHARS).collect::<String>();
    let (question, before, after) = (text("question"), text("before"), text("after"));
    if before.is_empty() || after.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "both answers are needed");
    }
    let Ok(_turn) = ACTIVE.acquire().await else {
        return unavailable("result_change_busy");
    };
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let (gone, new) = (text("gone"), text("new"));
    let records = request.get("new").is_some().then_some((gone.as_str(), new.as_str()));
    let (system, user) = build_result_change_prompts(&question, &before, &after, records, request["english"] == true);
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("result-change", &config.deployment, &system);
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
    let Some(found) = parse_result_change(&answer.text, &format!("{before}\n{gone}"), &format!("{after}\n{new}")) else {
        return unavailable("result_change_unreadable");
    };
    json_api_response(
        StatusCode::OK,
        &serde_json::json!({
            "available": true,
            "changed": found.changed,
            "what": found.what,
            "model": answer.model,
            "usage": {"input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "total_tokens": answer.total_tokens},
        }),
        &[],
        false,
    )
}
