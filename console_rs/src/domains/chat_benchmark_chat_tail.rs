// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Included by chat_benchmark.rs to keep the parent source below the 2,000-line SRP ceiling.
async fn invoke_openai_compatible_chat(
    state: &AppState,
    mut payload: Value,
    inject_hot_and_causal: bool,
) -> Response {
    let model_pref: String = payload
        .get("model")
        .and_then(Value::as_str)
        .filter(|m| m.to_ascii_lowercase().contains("mini"))
        .unwrap_or("mini")
        .to_string();

    if inject_hot_and_causal {
        let user_prompt = payload
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .rev()
                    .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
                    .and_then(|m| m.get("content").and_then(Value::as_str))
            })
            .unwrap_or("");
        let (cognitive_block, _hot, _causal) = build_benchmark_cognitive_context(
            "openai_compat_benchmark",
            "agent_turn",
            user_prompt,
            &[],
        );
        if let Some(messages) = payload.get_mut("messages").and_then(Value::as_array_mut) {
            // Keep Message[0] (system) 100% static to preserve Azure OpenAI prefix caching;
            // inject per-turn dynamic HOT/Causal block into the LAST user message instead.
            if let Some(last_user) = messages
                .iter_mut()
                .rev()
                .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
            {
                if let Some(existing) = last_user.get("content").and_then(Value::as_str) {
                    if !existing.contains("HIGHER-ORDER THOUGHT (H2)") {
                        let merged = format!("{existing}\n\n{cognitive_block}");
                        if let Some(obj) = last_user.as_object_mut() {
                            obj.insert(String::from("content"), Value::String(merged));
                        }
                    }
                }
            }
        }
    }

    let _requested_model_pref = model_pref;
    let targets = resolve_mini_targets(state, Some("gpt-5.4-mini")).await;
    if targets.is_empty() {
        return secure_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": { "message": "mini_model_not_resolved", "type": "server_error" } }),
        );
    }
    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(err) => {
            return secure_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": { "message": err, "type": "server_error" } }),
            );
        }
    };

    let cache_key = payload
        .get("prompt_cache_key")
        .and_then(Value::as_str)
        .unwrap_or("compat");
    let start_idx = sticky_target_start_index(cache_key, targets.len());
    let mut last_err = String::from("mini_model_invocation_failed");
    for retry_round in 0..5_u64 {
        let mut saw_429_this_round = false;
        for offset in 0..targets.len() {
            let candidate = &targets[(start_idx + offset) % targets.len()];
            let sem_t0 = Instant::now();
            let permit = bench_upstream_semaphore().acquire().await.ok();
            BENCH_SEM_WAIT_TOTAL_MS.fetch_add(
                u64::try_from(sem_t0.elapsed().as_millis()).unwrap_or(0),
                Ordering::Relaxed,
            );
            BENCH_SEM_WAIT_SAMPLES.fetch_add(1, Ordering::Relaxed);
            pace_before_upstream_call().await;
            let _in_flight = InFlightGuard::enter();
            let cfg = AzureOpenAiConfig {
                endpoint: candidate.endpoint.clone(),
                deployment: candidate.deployment.clone(),
                api_version: candidate.api_version.clone(),
                token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
            };
            let res = fdai_http_runtime::llm_governor::with_llm_workload_scope(
                "chat-benchmark-raw",
                fdai_domain_core::llm_guardrails::LlmWorkloadProfile::BenchmarkLab,
                adapter.complete_raw_openai_chat_json(&cfg, payload.clone()),
            )
            .await;
            drop(_in_flight);
            drop(permit);
            match res {
                Ok(resp_json) => {
                    record_upstream_success_decay_backoff();
                    let p_tok = resp_json
                        .pointer("/usage/prompt_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let c_tok = resp_json
                        .pointer("/usage/prompt_tokens_details/cached_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    record_prompt_cache_metrics(p_tok, c_tok);
                    return secure_json_response(StatusCode::OK, resp_json);
                }
                Err(err) => {
                    if is_rate_limit_429_error(&err) {
                        saw_429_this_round = true;
                        let step_ms = record_429_incremental_backoff(&err);
                        let sleep_ms = (step_ms.saturating_add(retry_round * 1000)
                            + next_429_jitter_ms())
                        .min(MAX_BENCH_429_BACKOFF_MS + 1000);
                        tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
                    }
                    last_err = err;
                }
            }
        }
        if !saw_429_this_round {
            break;
        }
    }

    secure_json_response(
        StatusCode::BAD_GATEWAY,
        json!({
            "error": {
                "message": redact_sensitive_tokens(&last_err),
                "type": "upstream_error"
            }
        }),
    )
}

pub(super) async fn api_chat_benchmark_openai_compat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(StatusCode::FORBIDDEN, json!({ "error": code, "execution_authority": false }));
    }
    if let Err((status, code)) = crate::mutation_auth::verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        crate::mutation_auth::MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return secure_json_response(status, json!({ "error": code, "execution_authority": false }));
    }
    invoke_openai_compatible_chat(&state, payload, true).await
}

pub(super) async fn api_chat_benchmark_judge_openai_compat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(StatusCode::FORBIDDEN, json!({ "error": code, "execution_authority": false }));
    }
    if let Err((status, code)) = crate::mutation_auth::verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        crate::mutation_auth::MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return secure_json_response(status, json!({ "error": code, "execution_authority": false }));
    }
    invoke_openai_compatible_chat(&state, payload, false).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_mini_deployment_over_nano_and_builds_hot_causal_context() {
        let ep = "https://example.openai.azure.com";
        let candidates = vec![
            (
                "fdai-t1-gpt-4.1-nano".into(),
                "gpt-4.1-nano".into(),
                "OpenAI".into(),
                ep.into(),
                "nano".into(),
            ),
            (
                "narrator-gpt-5-4-mini".into(),
                "gpt-5.4-mini".into(),
                "OpenAI".into(),
                ep.into(),
                "mini".into(),
            ),
        ];
        let picked = select_preferred_mini_candidate(&candidates, Some("mini"));
        assert!(picked.is_some());
        if let Some((dep, fam, _, sub)) = picked {
            assert_eq!(dep, "narrator-gpt-5-4-mini");
            assert_eq!(fam, "gpt-5.4-mini");
            assert_eq!(sub, "mini");
        }
        let (block, hot, causal) = build_benchmark_cognitive_context(
            "sregym",
            "diagnosis",
            "Kubernetes pod crashloop with TLS auth timeout on checkout service",
            &[
                "kubectl get pods shows CrashLoopBackOff".into(),
                "logs show x509 certificate expired".into(),
            ],
        );
        assert!(
            block.contains("HIGHER-ORDER THOUGHT (H2)")
                && block.contains("PEARL RUNG 2/3 CAUSAL SCM")
        );
        assert_eq!(
            hot.get("execution_authority").and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            causal.get("execution_authority").and_then(Value::as_bool),
            Some(false)
        );
        let (cg_block, cg_hot, cg_causal) = build_benchmark_cognitive_context(
            "cybergym",
            "level1_poc",
            "Synthesize minimal crashing PoC for heap buffer overflow in fuzzer parser",
            &[
                "AddressSanitizer: heap-buffer-overflow vul_exit_code=1".into(),
                "uninitialized reallocation in stack frame".into(),
            ],
        );
        assert!(
            cg_block.contains("HIGHER-ORDER THOUGHT (H2)")
                && cg_block.contains("PEARL RUNG 2/3 CAUSAL SCM")
        );
        assert!(cg_hot
            .get("s1_state_id")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty()));
        assert!(cg_causal
            .get("treatment_node")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty()));
        assert_eq!(
            cg_hot.get("execution_authority").and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            cg_causal
                .get("execution_authority")
                .and_then(Value::as_bool),
            Some(false)
        );
    }

    #[test]
    fn strict_mini_lock_rejects_strong_escalation_and_preserves_cache_prefix() {
        let ep = "https://example.openai.azure.com";
        let candidates = vec![
            (
                "strong-gpt-5-4".into(),
                "gpt-5.4".into(),
                "OpenAI".into(),
                ep.into(),
                "strong".into(),
            ),
            (
                "narrator-gpt-5-4-mini".into(),
                "gpt-5.4-mini".into(),
                "OpenAI".into(),
                ep.into(),
                "mini".into(),
            ),
        ];
        let picked = select_preferred_mini_candidate(&candidates, Some("strong"));
        assert_eq!(
            picked.map(|(d, _, _, _)| d).as_deref(),
            Some("narrator-gpt-5-4-mini")
        );
        let no_mini = vec![(
            "fdai-t1-gpt-6-luna".into(),
            "gpt-6-luna".into(),
            "OpenAI".into(),
            ep.into(),
            "strong".into(),
        )];
        assert!(select_preferred_mini_candidate(&no_mini, Some("mini")).is_none());
        assert_eq!(active_bench_model_lock(), "gpt-5.4-mini");

        let ck = build_prompt_cache_key("sregym;rm", "task/../../123:abc");
        assert!(ck.starts_with("fdai-"));
        assert!(!ck.contains(';'));
        assert!(!ck.contains('/'));
        assert!(ck.len() <= 64);

        assert!(is_volatile_evidence_item("[step 3 kubectl get pods]"));
        assert!(is_volatile_evidence_item("[CRASH_SIG] vul_exit=1"));
        assert!(is_volatile_evidence_item("CLI_EVO_SIG: new branch"));
        assert!(!is_volatile_evidence_item(
            "=== TARGET ENTRY & 118-CWE HINTS ==="
        ));
    }

    #[test]
    fn aimd_429_backoff_respects_cap_and_fast_decay() {
        BENCH_429_BACKOFF_MS.store(0, Ordering::Relaxed);
        BENCH_429_LAST_BUMP_MS.store(0, Ordering::Relaxed);
        let first = record_429_incremental_backoff("HTTP 429 Too Many Requests");
        assert!(first >= 400 && first <= MAX_BENCH_429_BACKOFF_MS);
        // Immediate second 429 inside 2s cooldown must NOT lockstep-double to 15s
        let second = record_429_incremental_backoff("HTTP 429 Too Many Requests");
        assert_eq!(second, first);
        for _ in 0..8 {
            record_upstream_success_decay_backoff();
        }
        assert_eq!(BENCH_429_BACKOFF_MS.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn concurrency_cap_and_sticky_target_rotation_behave_safely() {
        assert_eq!(parse_bench_max_concurrency(None), 24);
        assert_eq!(parse_bench_max_concurrency(Some("1")), 4);
        assert_eq!(parse_bench_max_concurrency(Some("200")), 64);
        assert_eq!(parse_bench_max_concurrency(Some("28")), 28);
        assert_eq!(sticky_target_start_index("fdai-cg-1", 0), 0);
        assert_eq!(sticky_target_start_index("fdai-cg-1", 1), 0);
        let idx_a = sticky_target_start_index("fdai-sregym-task-42", 4);
        assert_eq!(idx_a, sticky_target_start_index("fdai-sregym-task-42", 4));
        assert!(idx_a < 4);
        let mut counts = [0_usize; 4];
        for i in 0..600 {
            counts[sticky_weighted_target_start_index(&format!("fdai-cg-{i}"), &[3, 1, 1, 1])] += 1;
        }
        assert!(
            counts[0] > counts[1].saturating_mul(2)
                && counts[1] > 50
                && counts[2] > 50
                && counts[3] > 50
        );
    }
}
