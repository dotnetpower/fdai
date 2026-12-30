// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `POST /chat/evidence-plan`: which records one question needs, proposed by the model and bound
//! to the lists that the caller sends. It reads nothing and changes nothing.

use super::patient_model::{with_patience, PLAN_PATIENCE};
use super::*;
use fdai_domain_core::conversation_grounding::evidence_plan::{
    build_evidence_plan_prompts, evidence_plan_prompt_version, parse_evidence_plan, EvidencePlanCatalog,
};

static ACTIVE_REQUESTS: AtomicUsize = AtomicUsize::new(0);

struct Lease;

impl Drop for Lease {
    fn drop(&mut self) {
        ACTIVE_REQUESTS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The model for a kind of work, with the adapter that every request shares.
pub(super) fn model_for(profile: &str) -> Result<(crate::AzureOpenAiConfig, &'static crate::KeylessAzureAdapter), String> {
    let config = crate::AzureOpenAiConfig::from_env_for_profile(profile)
        .or_else(crate::AzureOpenAiConfig::from_env)
        .ok_or("azure_openai_not_configured")?;
    static ADAPTER: std::sync::OnceLock<crate::KeylessAzureAdapter> = std::sync::OnceLock::new();
    let adapter = match ADAPTER.get() {
        Some(adapter) => adapter,
        None => {
            let adapter = crate::KeylessAzureAdapter::try_new(None)?;
            ADAPTER.get_or_init(|| adapter)
        }
    };
    Ok((config, adapter))
}

pub(super) async fn handle_evidence_plan(body: Body) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        let err = serde_json::json!({"error": {"status": status.as_u16(), "message": message}});
        json_api_response(status, &err, &[], false)
    };
    let unavailable = |reason: &str| {
        let answer = serde_json::json!({"available": false, "reason": reason});
        json_api_response(StatusCode::OK, &answer, &[], false)
    };
    let active = ACTIVE_REQUESTS.fetch_add(1, Ordering::SeqCst);
    let _lease = Lease;
    if active >= MAX_QUESTION_FORM_CONCURRENCY {
        return refuse(StatusCode::TOO_MANY_REQUESTS, "evidence-plan concurrency limit exceeded");
    }
    let Ok(raw) = to_bytes(body, MAX_CHAT_BODY_BYTES).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "evidence-plan body exceeds 128 KiB limit");
    };
    let Ok(request) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid evidence-plan JSON payload");
    };
    let text = |key: &str| request.get(key).and_then(serde_json::Value::as_str).unwrap_or("").trim();
    if text("question").is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "question is required");
    }
    // Everything after it rests on the plan. When its model is slow, the smallest one would take the place in
    // the fast profile, and it leaves out half of the records.
    let (config, adapter) = match model_for("t1.standard") {
        Ok(model) => model,
        Err(reason) => return unavailable(&reason),
    };
    let catalog = EvidencePlanCatalog::from_json(
        request.get("catalog").unwrap_or(&serde_json::Value::Null),
    );
    let (system, user) = build_evidence_plan_prompts(text("question"), text("history"), text("screen"), &catalog);
    let cache_key =
        fdai_adapter_cloud::derive_prompt_cache_key("evplan", &config.deployment, &system);
    let started = std::time::Instant::now();
    let answer = fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
        Some("minimal"),
        with_patience(&config, PLAN_PATIENCE, None, |_| {
            adapter.complete_chat_with_history_usage_capped_and_cache_key(
                &config,
                &system,
                &[],
                &user,
                true,
                Some(900),
                Some(&cache_key),
            )
        }),
    )
    .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => return unavailable(&e.message),
    };
    let plan = parse_evidence_plan(&answer.text, &catalog);
    let body = serde_json::json!({
        "available": plan.is_some(),
        "reason": if plan.is_some() { "" } else { "evidence_plan_schema_validation_failed" },
        "plan": plan.map(|p| p.to_json()),
        "model": answer.model,
        "duration_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        "usage": {
            "input_tokens": answer.prompt_tokens,
            "output_tokens": answer.completion_tokens,
            "cached_tokens": answer.cached_tokens,
            "reasoning_tokens": answer.reasoning_tokens,
            "total_tokens": answer.total_tokens
        },
        "prompt": {"version": evidence_plan_prompt_version(), "system_prompt": system, "user_prompt": user}
    });
    json_api_response(StatusCode::OK, &body, &[], false)
}
