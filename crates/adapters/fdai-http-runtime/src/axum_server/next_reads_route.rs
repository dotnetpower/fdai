// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `POST /chat/next-reads`: which reads of the live Azure bring one question closer to its answer,
//! proposed by the model after it saw the results so far. The route reads nothing itself. Core checks
//! every proposed read again before it asks Azure.

use super::evidence_plan_route::model_for;
use fdai_adapter_cloud::model_routing_policy::untimed_choice;
use super::patient_model::{with_patience, PLAN_PATIENCE};
use super::*;
use fdai_domain_core::conversation_grounding::azure_reads::{
    build_about_file_prompts, build_first_words_prompts, build_judgement_prompts, build_next_reads_prompts, build_records_gate_prompts, parse_about_file, parse_first_words, parse_records_gate, judgement_prompt_version, next_reads_prompt_version, parse_next_reads_with_code, ReadScope,
    MAX_STEPS,
};
use fdai_domain_core::conversation_grounding::calculation_program::{build_program_prompts, parse_program_reply};
use fdai_domain_core::conversation_grounding::code_reads::{code_prompt, CodeRepository};
use fdai_domain_core::conversation_grounding::outside_reads::{build_outside_prompts, outside_prompt_version, parse_outside_calls, OutsideTool};
use fdai_domain_core::conversation_grounding::table_math::{build_table_prompts, parse_table_reply};

/// An investigation holds one of these for each of its steps, not for its whole time.
const MAX_AT_ONCE: usize = 12;
const MAX_BODY_BYTES: usize = 512 * 1024;
/// The thinking counts too.
const MAX_OUTPUT_TOKENS: u32 = 6000;
/// The same wait as before an answer. A step is worth more than the time.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(8);
static ACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_AT_ONCE);

pub(super) async fn handle_next_reads(body: Body) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        let err = serde_json::json!({"error": {"status": status.as_u16(), "message": message}});
        json_api_response(status, &err, &[], false)
    };
    let unavailable = |reason: &str| {
        let answer = serde_json::json!({"available": false, "reason": reason});
        json_api_response(StatusCode::OK, &answer, &[], false)
    };
    let Ok(raw) = to_bytes(body, MAX_BODY_BYTES).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "next-reads body exceeds 512 KiB limit");
    };
    let Ok(request) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid next-reads JSON payload");
    };
    let text = |key: &str| request.get(key).and_then(serde_json::Value::as_str).unwrap_or("").trim();
    let about_file = !text("about_file").is_empty();
    if (request["gate"] == true || about_file) && !text("question").is_empty() {
        let (system, user) = if about_file {
            build_about_file_prompts(text("question"), text("history"), text("about_file"))
        } else {
            build_records_gate_prompts(text("question"), text("history"), text("records"), text("now"))
        };
        let (config, adapter) = match model_for("t1.fast") {
            Ok(model) => model,
            Err(reason) => return unavailable(&reason),
        };
        let cache_key = fdai_adapter_cloud::derive_prompt_cache_key(if about_file { "aboutfile" } else { "recordsgate" }, &config.deployment, &system);
        let answer = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
            Some("minimal"),
            with_patience(&config, PLAN_PATIENCE, None, |_| {
                adapter.complete_chat_with_history_usage_capped_and_cache_key(&config, &system, &[], &user, true, Some(300), Some(&cache_key))
            }),
        )
        .await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => return unavailable(&e.message),
        };
        if about_file {
            let Some(about) = parse_about_file(&answer.text) else { return unavailable("about_file_schema_validation_failed") };
            return json_api_response(StatusCode::OK, &serde_json::json!({"available": true, "about_file": about, "model": answer.model}), &[], false);
        }
        let missing = parse_records_gate(&answer.text);
        let body = serde_json::json!({
            "available": true, "holds": missing.is_none(), "missing": missing, "model": answer.model,
            "usage": {
                "input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "cached_tokens": answer.cached_tokens,
                "reasoning_tokens": answer.reasoning_tokens, "total_tokens": answer.total_tokens
            }
        });
        return json_api_response(StatusCode::OK, &body, &[], false);
    }
    if request["first_words"] == true && !text("question").is_empty() {
        let (system, user) = build_first_words_prompts(text("question"), text("history"), text("records"), text("now"));
        let (config, adapter) = match model_for("t1.standard") {
            Ok(model) => model,
            Err(reason) => return unavailable(&reason),
        };
        let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("firstwords", &config.deployment, &system);
        let words = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
            Some("low"),
            with_patience(&config, PLAN_PATIENCE, None, |_| {
                adapter.complete_chat_with_history_usage_capped_and_cache_key(&config, &system, &[], &user, false, Some(1500), Some(&cache_key))
            }),
        );
        // They come beside the look into Azure. One slow sentence moved the whole look to a weaker model.
        let answer = fdai_adapter_cloud::model_routing_policy::untimed(words).await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => return unavailable(&e.message),
        };
        let body = serde_json::json!({
            "available": true, "text": parse_first_words(&answer.text), "model": answer.model,
            "usage": {
                "input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "cached_tokens": answer.cached_tokens,
                "reasoning_tokens": answer.reasoning_tokens, "total_tokens": answer.total_tokens
            }
        });
        return json_api_response(StatusCode::OK, &body, &[], false);
    }
    if request["calculation"] == true && !text("question").is_empty() {
        return write_program(&request).await;
    }
    if !text("table_columns").is_empty() && !text("question").is_empty() {
        return choose_calculations(&request).await;
    }
    if request["outside"].is_array() && !text("question").is_empty() {
        return choose_outside_calls(&request).await;
    }
    let scope = ReadScope::list_from_json(&request["scope"]);
    if text("question").is_empty() || scope.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "question and scope are required");
    }
    let repositories = CodeRepository::list_from_json(&request["repositories"]);
    let Ok(_turn) = ACTIVE.try_acquire() else {
        return unavailable("next_reads_busy");
    };
    let started = std::time::Instant::now();
    let judged = request["judge"] == true;
    let (system, user) = if judged {
        build_judgement_prompts(text("question"), text("history"), text("records"), text("results"), text("unfinished"), text("now"), &scope)
    } else {
        let steps_left = request["steps_left"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0).min(MAX_STEPS);
        build_next_reads_prompts(text("question"), text("history"), text("records"), text("results"), text("now"), &scope, steps_left)
    };
    // The list of repositories differs between installations, so it stands with the question and not with the rules.
    let user = if judged { user } else { code_prompt(&repositories) + &user };
    let (config, adapter) = match untimed_choice(|| model_for("t1.standard")) {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("nextreads", &config.deployment, &system);
    let proposal = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        Some(thinking_of_step(&request)),
        with_patience(&config, PATIENCE, None, |_| {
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
    // It thinks longer than an answer may. That must not move the answers to another model.
    let answer = match fdai_adapter_cloud::model_routing_policy::untimed(proposal).await {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let next = parse_next_reads_with_code(&answer.text, &scope, &repositories);
    let refused = |next: &fdai_domain_core::conversation_grounding::azure_reads::NextReads| {
        next.refused.iter().map(|(read, why)| serde_json::json!({"read": read, "why": why})).collect::<Vec<_>>()
    };
    let body = serde_json::json!({
        "available": next.is_some(),
        "reason": if next.is_some() { "" } else { "next_reads_schema_validation_failed" },
        "reads": next.as_ref().map(|n| n.reads.clone()),
        "refused": next.as_ref().map(refused),
        "settled": next.as_ref().map(|n| n.settled.clone()),
        "gaps": next.as_ref().map(|n| n.gaps.clone()),
        "missing": next.as_ref().map(|n| n.missing.clone()),
        "points": next.as_ref().map(|n| n.points.clone()),
        "causes": next.as_ref().map(|n| n.causes.clone()),
        "lesson": next.as_ref().map(|n| n.lesson.clone()),
        "fact": next.as_ref().is_some_and(|n| n.fact),
        "why": next.as_ref().is_some_and(|n| n.why),
        "model": answer.model,
        "duration_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        "usage": {
            "input_tokens": answer.prompt_tokens,
            "output_tokens": answer.completion_tokens,
            "cached_tokens": answer.cached_tokens,
            "reasoning_tokens": answer.reasoning_tokens,
            "total_tokens": answer.total_tokens
        },
        "prompt_version": if judged { judgement_prompt_version() } else { next_reads_prompt_version() }
    });
    json_api_response(StatusCode::OK, &body, &[], false)
}

/// The next read is a small choice. Causes that compete are the hard part. A Console that does not say
/// whether the question asks for a cause gets the long thinking.
fn thinking_of_step(request: &serde_json::Value) -> &'static str {
    if request["judge"] == true && request["why"] != false { "medium" } else { "low" }
}

/// After a look into Azure the verdict is mostly worked out before the answer is written, and thinking it out a
/// second time took most of a minute. Without a verdict, the answer has to find it.
pub(super) fn thinking_of_answer(request: &serde_json::Value, asked_for_depth: bool, precise: bool) -> &'static str {
    let after_a_look = request["long_answer"] == true;
    if asked_for_depth || after_a_look && request["verdict_known"] != true {
        "medium"
    } else if after_a_look || precise {
        "low"
    } else {
        "minimal"
    }
}

/// Which calculations over the rows of an attached table answer the question. The Console carries them
/// out, so no figure comes from a model.
async fn choose_calculations(request: &serde_json::Value) -> Response {
    let text = |key: &str| request[key].as_str().unwrap_or("").trim();
    let reply = |body: serde_json::Value| json_api_response(StatusCode::OK, &body, &[], false);
    let unavailable = |reason: &str| reply(serde_json::json!({"available": false, "reason": reason}));
    let (system, user) = build_table_prompts(text("question"), text("history"), text("table_columns"), text("table_rows"), text("problem"));
    // The smallest model finds no calculation in most questions that need one.
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("tablemath", &config.deployment, &system);
    let answer = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        Some("low"),
        with_patience(&config, PLAN_PATIENCE, None, |_| {
            adapter.complete_chat_with_history_usage_capped_and_cache_key(&config, &system, &[], &user, true, Some(3000), Some(&cache_key))
        }),
    )
    .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let Some(calculations) = parse_table_reply(&answer.text) else { return unavailable("calculations_schema_validation_failed") };
    reply(serde_json::json!({
        "available": true, "calculations": calculations, "model": answer.model,
        "usage": {
            "input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "cached_tokens": answer.cached_tokens,
            "reasoning_tokens": answer.reasoning_tokens, "total_tokens": answer.total_tokens
        }
    }))
}

/// The program of a calculation that the fixed ones cannot do. The Console runs it in a closed process.
async fn write_program(request: &serde_json::Value) -> Response {
    let text = |key: &str| request[key].as_str().unwrap_or("").trim();
    let reply = |body: serde_json::Value| json_api_response(StatusCode::OK, &body, &[], false);
    let unavailable = |reason: &str| reply(serde_json::json!({"available": false, "reason": reason}));
    let (system, user) = build_program_prompts(text("question"), text("history"), text("inputs"), text("problem"));
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("calculation", &config.deployment, &system);
    let answer = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        Some("medium"),
        with_patience(&config, PLAN_PATIENCE, None, |_| {
            adapter.complete_chat_with_history_usage_capped_and_cache_key(&config, &system, &[], &user, true, Some(MAX_OUTPUT_TOKENS), Some(&cache_key))
        }),
    )
    .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let Some(program) = parse_program_reply(&answer.text) else { return unavailable("calculation_schema_validation_failed") };
    reply(serde_json::json!({
        "available": true, "program": program, "model": answer.model,
        "usage": {
            "input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "cached_tokens": answer.cached_tokens,
            "reasoning_tokens": answer.reasoning_tokens, "total_tokens": answer.total_tokens
        }
    }))
}

/// Which connected outside tools (MCP) are asked, and with what. The Console calls them, after it checked
/// the values once more.
async fn choose_outside_calls(request: &serde_json::Value) -> Response {
    let text = |key: &str| request[key].as_str().unwrap_or("").trim();
    let reply = |body: serde_json::Value| json_api_response(StatusCode::OK, &body, &[], false);
    let unavailable = |reason: &str| reply(serde_json::json!({"available": false, "reason": reason}));
    let tools = OutsideTool::list_from_json(&request["outside"]);
    if tools.is_empty() {
        return reply(serde_json::json!({"available": true, "calls": [], "refused": []}));
    }
    // A text from outside must not get to choose which of the stored records are sent next.
    if !text("records").is_empty() && !text("results").is_empty() {
        let err = serde_json::json!({"error": {"status": 400, "message": "records and results of outside tools never go together"}});
        return json_api_response(StatusCode::BAD_REQUEST, &err, &[], false);
    }
    let calls_left = request["calls_left"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    let (system, user) = build_outside_prompts(text("question"), text("history"), text("records"), text("results"), text("now"), &tools, calls_left);
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let cache_key = fdai_adapter_cloud::derive_prompt_cache_key("outsidecalls", &config.deployment, &system);
    let answer = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        Some("low"),
        with_patience(&config, PLAN_PATIENCE, None, |_| {
            adapter.complete_chat_with_history_usage_capped_and_cache_key(&config, &system, &[], &user, true, Some(3000), Some(&cache_key))
        }),
    )
    .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let Some(found) = parse_outside_calls(&answer.text, &tools) else { return unavailable("outside_calls_schema_validation_failed") };
    let refused: Vec<_> = found.refused.iter().map(|(tool, why)| serde_json::json!({"tool": tool, "why": why})).collect();
    reply(serde_json::json!({
        "available": true, "calls": found.calls, "refused": refused, "why": found.why, "model": answer.model, "prompt_version": outside_prompt_version(),
        "usage": {
            "input_tokens": answer.prompt_tokens, "output_tokens": answer.completion_tokens, "cached_tokens": answer.cached_tokens,
            "reasoning_tokens": answer.reasoning_tokens, "total_tokens": answer.total_tokens
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_request_without_a_question_or_an_observed_scope_is_refused() {
        let scope = r#"[{"subscription":"00000000-0000-0000-0000-000000000001","name":"a","groups":[]}]"#;
        for body in ["{".to_string(), format!(r#"{{"scope":{scope}}}"#), r#"{"question":"why?"}"#.to_string(), r#"{"question":"why?","scope":[]}"#.to_string()] {
            assert_eq!(handle_next_reads(Body::from(body.clone())).await.status(), StatusCode::BAD_REQUEST, "{body}");
        }
        let large = format!(r#"{{"question":"{}"}}"#, "x".repeat(MAX_BODY_BYTES));
        assert_eq!(handle_next_reads(Body::from(large)).await.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn only_causes_that_compete_take_the_long_thinking() {
        let of = |request: serde_json::Value| thinking_of_step(&request);
        assert_eq!(of(serde_json::json!({"steps_left": 3})), "low");
        assert_eq!(of(serde_json::json!({"judge": true, "why": false})), "low");
        assert_eq!(of(serde_json::json!({"judge": true, "why": true})), "medium");
        assert_eq!(of(serde_json::json!({"judge": true})), "medium");
    }

    #[test]
    fn a_known_verdict_is_not_thought_out_again() {
        let of = |request: serde_json::Value| thinking_of_answer(&request, false, false);
        assert_eq!(of(serde_json::json!({"long_answer": true, "verdict_known": true})), "low");
        assert_eq!(of(serde_json::json!({"long_answer": true, "verdict_known": false})), "medium");
        assert_eq!(of(serde_json::json!({"long_answer": true})), "medium");
        assert_eq!(of(serde_json::json!({"verdict_known": true})), "minimal");
        assert_eq!(thinking_of_answer(&serde_json::json!({"long_answer": true, "verdict_known": true}), true, false), "medium");
        assert_eq!(thinking_of_answer(&serde_json::json!({}), false, true), "low");
    }

    #[tokio::test]
    async fn outside_texts_and_stored_records_are_never_given_together() {
        let ask = |more: &str| Body::from(format!(r#"{{"question":"why?","outside":[{{"id":"1:find","input":{{}}}}]{more}}}"#));
        assert_eq!(handle_next_reads(ask(r#","records":"a","results":"b""#)).await.status(), StatusCode::BAD_REQUEST);
        let none = handle_next_reads(Body::from(r#"{"question":"why?","outside":[]}"#)).await;
        assert_eq!(none.status(), StatusCode::OK);
        assert!(String::from_utf8(to_bytes(none.into_body(), 4096).await.unwrap().to_vec()).unwrap().contains(r#""calls":[]"#));
    }
}
