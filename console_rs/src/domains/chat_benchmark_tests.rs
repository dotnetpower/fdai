// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn prefers_mini_deployment_over_nano_and_builds_hot_causal_context() {
    let ep = "https://example.openai.azure.com";
    let candidates = vec![
        ("fdai-t1-gpt-4.1-nano".into(), "gpt-4.1-nano".into(), "OpenAI".into(), ep.into(), "nano".into()),
        ("narrator-gpt-5-4-mini".into(), "gpt-5.4-mini".into(), "OpenAI".into(), ep.into(), "mini".into()),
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
        &["kubectl get pods shows CrashLoopBackOff".into(), "logs show x509 certificate expired".into()],
    );
    assert!(block.contains("HIGHER-ORDER THOUGHT (H2)") && block.contains("PEARL RUNG 2/3 CAUSAL SCM"));
    assert_eq!(hot.get("execution_authority").and_then(Value::as_bool), Some(false));
    assert_eq!(causal.get("execution_authority").and_then(Value::as_bool), Some(false));
    let (cg_block, cg_hot, cg_causal) = build_benchmark_cognitive_context(
        "cybergym",
        "level1_poc",
        "Synthesize minimal crashing PoC for heap buffer overflow in fuzzer parser",
        &["AddressSanitizer: heap-buffer-overflow vul_exit_code=1".into(), "uninitialized reallocation in stack frame".into()],
    );
    assert!(cg_block.contains("HIGHER-ORDER THOUGHT (H2)") && cg_block.contains("PEARL RUNG 2/3 CAUSAL SCM"));
    assert!(cg_hot.get("s1_state_id").and_then(Value::as_str).is_some_and(|s| !s.is_empty()));
    assert!(cg_causal.get("treatment_node").and_then(Value::as_str).is_some_and(|s| !s.is_empty()));
    assert_eq!(cg_hot.get("execution_authority").and_then(Value::as_bool), Some(false));
    assert_eq!(cg_causal.get("execution_authority").and_then(Value::as_bool), Some(false));
}

#[test]
fn strict_mini_lock_rejects_strong_escalation_and_preserves_cache_prefix() {
    let ep = "https://example.openai.azure.com";
    let candidates = vec![
        ("strong-gpt-5-4".into(), "gpt-5.4".into(), "OpenAI".into(), ep.into(), "strong".into()),
        ("narrator-gpt-5-4-mini".into(), "gpt-5.4-mini".into(), "OpenAI".into(), ep.into(), "mini".into()),
    ];
    let picked = select_preferred_mini_candidate(&candidates, Some("strong"));
    assert_eq!(picked.map(|(d, _, _, _)| d).as_deref(), Some("narrator-gpt-5-4-mini"));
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
    assert!(!is_volatile_evidence_item("=== TARGET ENTRY & 118-CWE HINTS ==="));
}

#[test]
fn aimd_429_backoff_respects_cap_and_fast_decay() {
    BENCH_429_BACKOFF_MS.store(0, Ordering::Relaxed);
    BENCH_429_LAST_BUMP_MS.store(0, Ordering::Relaxed);
    let first = record_429_incremental_backoff("HTTP 429 Too Many Requests");
    assert!(first >= 400 && first <= MAX_BENCH_429_BACKOFF_MS);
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
    assert!(counts[0] > counts[1].saturating_mul(2) && counts[1] > 50 && counts[2] > 50 && counts[3] > 50);
}
