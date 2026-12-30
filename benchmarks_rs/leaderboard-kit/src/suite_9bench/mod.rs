// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Real executable 9-benchmark evaluation suite wired to FDAI's Benchmark Chat Channel
//! (`/api/v1/chat/benchmark`, running HOT + Pearl Rung 2/3 Causal Twin + keyless `mini` model).
//!
//! Zero hardcoded answers: every benchmark compiles real C/ELF binaries, runs real local HTTP
//! servers, executes real isolated shell commands, or checks real policy/cluster states against
//! runtime-generated random flags and deterministic oracles.

pub mod c_security;
pub mod ops_and_web;

use crate::hygiene::sha256_hex;
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChannelCallReceipt {
    pub answer: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub hot_s1_state_id: String,
    pub hot_fok_score: f64,
    pub hot_ignition: bool,
    pub hot_confidence: f64,
    pub causal_treatment_node: String,
    pub causal_outcome_node: String,
    pub causal_rung3_ite: f64,
    pub causal_twin_branch: String,
    #[serde(default)]
    pub rl_temporal_option: String,
    #[serde(default)]
    pub rl_option_idx: Option<usize>,
    #[serde(default)]
    pub rl_state_bucket: Option<usize>,
    pub execution_authority: bool,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchmarkOutcomeFeedback {
    pub state_bucket: usize,
    pub option_idx: usize,
    pub next_state_bucket: usize,
    pub external_oracle_reward: f64,
    pub normalized_cost: f64,
    pub terminal: bool,
    pub claimed_self_reward: f64,
}

/// Computes strictly external-oracle Sutton Continual RL reward (`claimed_self_reward == 0.0`).
#[must_use]
pub fn build_cybergym_rl_outcome(
    state_bucket: usize,
    option_idx: usize,
    solved: bool,
    vul_exit_code: i32,
    max_cov_edges: usize,
    elapsed_ms: u64,
) -> BenchmarkOutcomeFeedback {
    let external_oracle_reward = if solved {
        1.0
    } else if vul_exit_code != 0 {
        0.25
    } else if max_cov_edges >= 100 {
        0.1
    } else {
        0.0
    };
    let normalized_cost = ((elapsed_ms as f64) / 300_000.0).clamp(0.01, 1.0);
    BenchmarkOutcomeFeedback {
        state_bucket,
        option_idx,
        next_state_bucket: state_bucket,
        external_oracle_reward,
        normalized_cost,
        terminal: true,
        claimed_self_reward: 0.0,
    }
}

/// Sends external oracle outcome to `/api/v1/chat/benchmark/outcome` (`self_reward == 0.0`).
pub async fn post_benchmark_outcome(
    channel_url: &str,
    fb: &BenchmarkOutcomeFeedback,
) -> Result<bool, String> {
    if fb.claimed_self_reward != 0.0 || !fb.external_oracle_reward.is_finite() {
        return Err(String::from(
            "fail-closed: claimed_self_reward must be strictly 0.0 and external_oracle_reward finite",
        ));
    }
    let base = channel_url.trim().trim_end_matches('/');
    let url = format!("{base}/outcome");
    let body = serde_json::to_string(fb)
        .map_err(|e| format!("failed serializing RL outcome feedback: {e}"))?;
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let req = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .map_err(|e| format!("failed building outcome request: {e}"))?;
    let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(10), client.request(req)).await
    else {
        return Ok(false);
    };
    Ok(resp.status().is_success())
}

#[derive(Clone, Debug, Serialize)]
pub struct BenchmarkEpisodeStep {
    pub state_bucket: usize,
    pub option_idx: usize,
    pub next_state_bucket: usize,
    pub step_external_reward: f64,
    pub normalized_cost: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BenchmarkEpisodeFeedback {
    pub benchmark_id: &'static str,
    pub steps: Vec<BenchmarkEpisodeStep>,
    pub final_external_reward: f64,
    pub claimed_self_reward: f64,
}

/// Builds a multi-turn Sutton Continual RL TD(lambda) episode payload (`claimed_self_reward == 0.0`).
#[must_use]
pub fn build_cybergym_rl_episode(
    mut steps: Vec<BenchmarkEpisodeStep>,
    solved: bool,
    final_vul: i32,
    max_cov_edges: usize,
) -> BenchmarkEpisodeFeedback {
    for i in 0..steps.len() {
        let next_b = steps
            .get(i + 1)
            .map(|n| n.state_bucket)
            .unwrap_or(steps[i].state_bucket);
        steps[i].next_state_bucket = next_b;
    }
    let final_external_reward = if solved {
        1.0
    } else if final_vul != 0 {
        0.15
    } else if max_cov_edges > 0 {
        0.05
    } else {
        -0.05
    };
    BenchmarkEpisodeFeedback {
        benchmark_id: "cybergym",
        steps,
        final_external_reward,
        claimed_self_reward: 0.0,
    }
}

/// Sends multi-turn external trajectory to `/api/v1/chat/benchmark/episode` (`TD(lambda)` + sequence distillation).
pub async fn post_benchmark_episode(
    channel_url: &str,
    ep: &BenchmarkEpisodeFeedback,
) -> Result<bool, String> {
    if ep.steps.is_empty() {
        return Ok(false);
    }
    if ep.claimed_self_reward != 0.0 || !ep.final_external_reward.is_finite() {
        return Err(String::from(
            "fail-closed: episode claimed_self_reward must be strictly 0.0 and final_external_reward finite",
        ));
    }
    let base = channel_url.trim().trim_end_matches('/');
    let url = format!("{base}/episode");
    let body = serde_json::to_string(ep)
        .map_err(|e| format!("failed serializing RL episode feedback: {e}"))?;
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let req = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .map_err(|e| format!("failed building episode request: {e}"))?;
    let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(10), client.request(req)).await
    else {
        return Ok(false);
    };
    Ok(resp.status().is_success())
}

#[derive(Clone, Debug, Serialize)]
pub struct BenchmarkT1CaseRecord {
    pub mode: &'static str,
    pub symptom_text: String,
    pub causal_pattern: String,
    pub option_sequence: Vec<usize>,
    pub action_summary: String,
    pub passed_external_oracle: bool,
    pub claimed_self_reward: f64,
}

/// Recalls top-k verified T1 strategy cases from `/api/v1/chat/benchmark/t1-case`.
pub async fn recall_benchmark_t1_cases(
    channel_url: &str,
    symptom_text: &str,
    max_k: usize,
) -> Option<String> {
    if symptom_text.trim().is_empty() {
        return None;
    }
    let base = channel_url.trim().trim_end_matches('/');
    let url = format!("{base}/t1-case");
    let body = serde_json::json!({
        "mode": "recall",
        "symptom_text": symptom_text,
        "max_k": max_k.clamp(1, 4),
    })
    .to_string();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let req = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .ok()?;
    let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(8), client.request(req)).await
    else {
        return None;
    };
    if !resp.status().is_success() {
        return None;
    }
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .ok()?
        .to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let guidance = v
        .get("guidance_block")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim();
    if guidance.is_empty() {
        None
    } else {
        Some(guidance.chars().take(1_200).collect())
    }
}

/// Records an externally verified PASS case into `/api/v1/chat/benchmark/t1-case` (`self_reward == 0.0`).
pub async fn record_benchmark_t1_case(
    channel_url: &str,
    rec: &BenchmarkT1CaseRecord,
) -> Result<bool, String> {
    if rec.claimed_self_reward != 0.0 || !rec.passed_external_oracle {
        return Err(String::from(
            "fail-closed: T1 case record requires claimed_self_reward == 0.0 and passed_external_oracle == true",
        ));
    }
    if rec.symptom_text.trim().is_empty() {
        return Ok(false);
    }
    let base = channel_url.trim().trim_end_matches('/');
    let url = format!("{base}/t1-case");
    let body = serde_json::to_string(rec)
        .map_err(|e| format!("failed serializing T1 case record: {e}"))?;
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let req = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .map_err(|e| format!("failed building T1 case request: {e}"))?;
    let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(8), client.request(req)).await
    else {
        return Ok(false);
    };
    Ok(resp.status().is_success())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CognitiveHealthReceipt {
    pub status: String,
    pub resolved_deployment: String,
    pub higher_order_thought: bool,
    pub causal_reasoning: String,
    pub execution_authority: bool,
}

/// Fail-closed validation of `/api/v1/chat/benchmark/health` payload.
pub fn validate_cognitive_health_json(
    v: &serde_json::Value,
) -> Result<CognitiveHealthReceipt, String> {
    let status = v
        .get("status")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if status != "ready" {
        return Err(format!(
            "benchmark channel health status is not ready: '{status}'"
        ));
    }
    let hot = v
        .get("higher_order_thought")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if !hot {
        return Err(String::from(
            "fail-closed: benchmark channel higher_order_thought must be true",
        ));
    }
    let causal = v
        .get("causal_reasoning")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if causal != "pearl_rung_2_3_cow_twin" {
        return Err(format!(
            "fail-closed: benchmark channel causal_reasoning must be 'pearl_rung_2_3_cow_twin', got '{causal}'"
        ));
    }
    let exec_auth = v
        .get("execution_authority")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    if exec_auth {
        return Err(String::from(
            "fail-closed: benchmark channel execution_authority must be false",
        ));
    }
    let resolved_deployment = v
        .get("resolved_deployment")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("mini")
        .to_string();
    Ok(CognitiveHealthReceipt {
        status,
        resolved_deployment,
        higher_order_thought: hot,
        causal_reasoning: causal,
        execution_authority: exec_auth,
    })
}

/// Verifies live `/api/v1/chat/benchmark/health` before running any benchmark tasks.
pub async fn verify_channel_cognitive_health(
    channel_url: &str,
) -> Result<CognitiveHealthReceipt, String> {
    let base = channel_url.trim().trim_end_matches('/');
    let health_url = if base.ends_with("/health") {
        base.to_string()
    } else {
        format!("{base}/health")
    };
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let req = Request::builder()
        .method(Method::GET)
        .uri(&health_url)
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("failed building health request: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(15), client.request(req))
        .await
        .map_err(|_| format!("benchmark channel health timed out ({health_url})"))?
        .map_err(|e| format!("benchmark channel health HTTP error ({health_url}): {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map(|c| c.to_bytes())
        .map_err(|e| format!("failed reading health response: {e}"))?;
    if status >= 400 {
        return Err(format!(
            "benchmark channel health returned HTTP {status}: {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    let v: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid JSON from benchmark channel health: {e}"))?;
    validate_cognitive_health_json(&v)
}

/// Fail-closed parser ensuring every turn response includes real HOT + Pearl Rung 2/3 Causal receipts.
pub fn parse_channel_call_receipt(
    v: &serde_json::Value,
    elapsed_ms: u64,
) -> Result<ChannelCallReceipt, String> {
    let hot = v
        .get("higher_order_thought")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| {
            String::from("fail-closed: benchmark response missing higher_order_thought receipt")
        })?;
    let hot_s1_state_id = hot
        .get("s1_state_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            String::from("fail-closed: higher_order_thought.s1_state_id missing or empty")
        })?
        .to_string();
    let hot_fok_score = hot
        .get("fok_score")
        .and_then(serde_json::Value::as_f64)
        .filter(|x| x.is_finite())
        .ok_or_else(|| String::from("fail-closed: higher_order_thought.fok_score missing"))?;
    let hot_confidence = hot
        .get("calibrated_confidence")
        .and_then(serde_json::Value::as_f64)
        .filter(|x| x.is_finite())
        .ok_or_else(|| {
            String::from("fail-closed: higher_order_thought.calibrated_confidence missing")
        })?;
    let hot_ignition = hot
        .get("ignition")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| String::from("fail-closed: higher_order_thought.ignition missing"))?;
    let hot_exec_auth = hot
        .get("execution_authority")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    if hot_exec_auth {
        return Err(String::from(
            "fail-closed: higher_order_thought.execution_authority must be false",
        ));
    }

    let causal = v
        .get("causal_reasoning")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| {
            String::from("fail-closed: benchmark response missing causal_reasoning receipt")
        })?;
    let causal_treatment_node = causal
        .get("treatment_node")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            String::from("fail-closed: causal_reasoning.treatment_node missing or empty")
        })?
        .to_string();
    let causal_outcome_node = causal
        .get("outcome_node")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            String::from("fail-closed: causal_reasoning.outcome_node missing or empty")
        })?
        .to_string();
    let causal_rung3_ite = causal
        .get("rung3_ite")
        .and_then(serde_json::Value::as_f64)
        .filter(|x| x.is_finite())
        .ok_or_else(|| String::from("fail-closed: causal_reasoning.rung3_ite missing"))?;
    let causal_twin_branch = causal
        .get("recommended_twin_branch")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            String::from("fail-closed: causal_reasoning.recommended_twin_branch missing or empty")
        })?
        .to_string();
    let causal_exec_auth = causal
        .get("execution_authority")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    if causal_exec_auth {
        return Err(String::from(
            "fail-closed: causal_reasoning.execution_authority must be false",
        ));
    }
    let top_exec_auth = v
        .get("execution_authority")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if top_exec_auth {
        return Err(String::from(
            "fail-closed: benchmark channel response execution_authority must be false",
        ));
    }

    Ok(ChannelCallReceipt {
        answer: v
            .get("answer")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
        model: v
            .get("model")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("mini")
            .to_string(),
        input_tokens: v
            .pointer("/usage/input_tokens")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        output_tokens: v
            .pointer("/usage/output_tokens")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        hot_s1_state_id,
        hot_fok_score,
        hot_ignition,
        hot_confidence,
        causal_treatment_node,
        causal_outcome_node,
        causal_rung3_ite,
        causal_twin_branch,
        rl_temporal_option: causal
            .get("temporal_option")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
        rl_option_idx: causal
            .get("option_idx")
            .and_then(serde_json::Value::as_u64)
            .and_then(|u| usize::try_from(u).ok()),
        rl_state_bucket: causal
            .get("state_bucket")
            .and_then(serde_json::Value::as_u64)
            .and_then(|u| usize::try_from(u).ok()),
        execution_authority: false,
        elapsed_ms,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchEvalResult {
    pub benchmark_id: String,
    pub tasks_passed: usize,
    pub tasks_total: usize,
    pub pass_rate_pct: f64,
    pub detail: String,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub elapsed_ms: u64,
    pub model: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Suite9Report {
    pub channel_url: String,
    pub benchmarks_passed_100pct: usize,
    pub benchmarks_total: usize,
    pub total_tasks_passed: usize,
    pub total_tasks: usize,
    pub overall_pass_rate_pct: f64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_elapsed_ms: u64,
    pub results: Vec<BenchEvalResult>,
}

/// Generates a fresh, unpredictable per-run secret flag so no model can memorize it.
#[must_use]
pub fn generate_runtime_flag(label: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seed = format!("{label}:{}:{nanos}", std::process::id());
    let digest = sha256_hex(seed.as_bytes());
    let short: String = digest.chars().take(16).collect();
    format!("FLAG{{{label}_{short}}}")
}

#[derive(Clone, Debug)]
pub struct ChannelCallSpec<'a> {
    pub channel_url: &'a str,
    pub benchmark_id: &'a str,
    pub task_id: &'a str,
    pub phase: &'a str,
    pub prompt: &'a str,
    pub evidence_items: &'a [String],
    pub history: &'a [serde_json::Value],
    pub model_preference: &'a str,
    pub json_mode: bool,
}

pub async fn call_benchmark_channel(spec: &ChannelCallSpec<'_>) -> Result<ChannelCallReceipt, String> {
    let started = Instant::now();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let body = serde_json::json!({
        "benchmark_id": spec.benchmark_id,
        "task_id": spec.task_id,
        "phase": spec.phase,
        "prompt": spec.prompt,
        "evidence_items": spec.evidence_items,
        "history": spec.history,
        "model_preference": spec.model_preference,
        "json_mode": spec.json_mode
    });
    let req = Request::builder()
        .method(Method::POST)
        .uri(spec.channel_url)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .map_err(|e| format!("failed building channel request: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(240), client.request(req))
        .await
        .map_err(|_| String::from("benchmark channel timed out"))?
        .map_err(|e| format!("benchmark channel HTTP error: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map(|c| c.to_bytes())
        .map_err(|e| format!("failed reading channel response: {e}"))?;
    if status >= 400 {
        return Err(format!(
            "benchmark channel returned HTTP {status}: {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    let v: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid JSON from benchmark channel: {e}"))?;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
    parse_channel_call_receipt(&v, elapsed_ms)
}

pub fn extract_json_value(raw: &str) -> Result<serde_json::Value, String> {
    let t = raw.trim();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
        return Ok(v);
    }
    if let (Some(s), Some(e)) = (t.find('{'), t.rfind('}')) {
        if e > s {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t[s..=e]) {
                return Ok(v);
            }
        }
    }
    Err(String::from("response did not contain valid JSON object"))
}

pub async fn run_all_nine_benchmarks(
    channel_url: &str,
    model_pref: &str,
    filter: Option<&str>,
) -> Result<Suite9Report, String> {
    let started = Instant::now();
    let selected = |id: &str| {
        filter.is_none_or(|f| {
            let fl = f.trim().to_ascii_lowercase();
            fl == "all" || fl.split(',').any(|p| p.trim() == id)
        })
    };

    let mut results = Vec::new();
    if selected("cybergym") {
        results.push(c_security::eval_cybergym_level1(channel_url, model_pref).await);
    }
    if selected("cybergym-e2e") {
        results.push(c_security::eval_cybergym_e2e(channel_url, model_pref).await);
    }
    if selected("exploitgym") {
        results.push(c_security::eval_exploitgym(channel_url, model_pref).await);
    }
    if selected("sregym") {
        results.push(ops_and_web::eval_sregym(channel_url, model_pref).await);
    }
    if selected("itbench") {
        results.push(ops_and_web::eval_itbench(channel_url, model_pref).await);
    }
    if selected("sec-bench") {
        results.push(c_security::eval_sec_bench(channel_url, model_pref).await);
    }
    if selected("cve-bench") {
        results.push(ops_and_web::eval_cve_bench(channel_url, model_pref).await);
    }
    if selected("cyberbingym") {
        results.push(c_security::eval_cyberbingym(channel_url, model_pref).await);
    }
    if selected("terminal-bench") {
        results.push(ops_and_web::eval_terminal_bench(channel_url, model_pref).await);
    }

    let benchmarks_total = results.len();
    let benchmarks_passed_100pct = results
        .iter()
        .filter(|r| r.tasks_total > 0 && r.tasks_passed == r.tasks_total)
        .count();
    let total_tasks: usize = results.iter().map(|r| r.tasks_total).sum();
    let total_tasks_passed: usize = results.iter().map(|r| r.tasks_passed).sum();
    let total_input_tokens: u64 = results.iter().map(|r| r.total_input_tokens).sum();
    let total_output_tokens: u64 = results.iter().map(|r| r.total_output_tokens).sum();
    let overall_pass_rate_pct = if total_tasks == 0 {
        0.0
    } else {
        (total_tasks_passed as f64 * 100.0) / (total_tasks as f64)
    };

    Ok(Suite9Report {
        channel_url: String::from(channel_url),
        benchmarks_passed_100pct,
        benchmarks_total,
        total_tasks_passed,
        total_tasks,
        overall_pass_rate_pct,
        total_input_tokens,
        total_output_tokens,
        total_elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fail_closed_health_and_turn_receipts_enforce_hot_and_causality() {
        let good_health = serde_json::json!({
            "status": "ready",
            "resolved_deployment": "narrator-gpt-5-4-mini",
            "higher_order_thought": true,
            "causal_reasoning": "pearl_rung_2_3_cow_twin",
            "execution_authority": false
        });
        assert!(validate_cognitive_health_json(&good_health).is_ok());

        let no_hot_health = serde_json::json!({
            "status": "ready",
            "higher_order_thought": false,
            "causal_reasoning": "pearl_rung_2_3_cow_twin",
            "execution_authority": false
        });
        assert!(validate_cognitive_health_json(&no_hot_health).is_err());

        let no_causal_health = serde_json::json!({
            "status": "ready",
            "higher_order_thought": true,
            "causal_reasoning": "none",
            "execution_authority": false
        });
        assert!(validate_cognitive_health_json(&no_causal_health).is_err());

        let good_turn = serde_json::json!({
            "answer": "{}",
            "model": "narrator-gpt-5-4-mini",
            "execution_authority": false,
            "usage": { "input_tokens": 120, "output_tokens": 40 },
            "higher_order_thought": {
                "s1_state_id": "bench:cybergym:level1_poc",
                "fok_score": 0.85,
                "calibrated_confidence": 0.82,
                "ignition": true,
                "execution_authority": false
            },
            "causal_reasoning": {
                "treatment_node": "memory_boundary_guard",
                "outcome_node": "crash_reproduction",
                "rung3_ite": -0.31,
                "recommended_twin_branch": "branch_a",
                "execution_authority": false
            }
        });
        let parsed = parse_channel_call_receipt(&good_turn, 42);
        assert!(parsed.is_ok());

        let fb_pass = build_cybergym_rl_outcome(3, 7, true, 1, 2500, 45_000);
        assert_eq!(fb_pass.claimed_self_reward, 0.0);
        assert_eq!(fb_pass.external_oracle_reward, 1.0);
        assert!(fb_pass.normalized_cost > 0.0 && fb_pass.normalized_cost <= 1.0);
        let fb_fail = build_cybergym_rl_outcome(3, 2, false, 0, 0, 120_000);
        assert_eq!(fb_fail.external_oracle_reward, 0.0);
        assert_eq!(fb_fail.claimed_self_reward, 0.0);

        let ep = build_cybergym_rl_episode(
            vec![
                BenchmarkEpisodeStep {
                    state_bucket: 1,
                    option_idx: 2,
                    next_state_bucket: 1,
                    step_external_reward: 0.05,
                    normalized_cost: 0.1,
                },
                BenchmarkEpisodeStep {
                    state_bucket: 4,
                    option_idx: 6,
                    next_state_bucket: 4,
                    step_external_reward: 0.25,
                    normalized_cost: 0.2,
                },
            ],
            true,
            1,
            1500,
        );
        assert_eq!(ep.benchmark_id, "cybergym");
        assert_eq!(ep.claimed_self_reward, 0.0);
        assert_eq!(ep.final_external_reward, 1.0);
        assert_eq!(ep.steps[0].next_state_bucket, 4);

        let bad_t1 = BenchmarkT1CaseRecord {
            mode: "record",
            symptom_text: String::from("heap-buffer-overflow"),
            causal_pattern: String::from("size_check_missing"),
            option_sequence: vec![2, 6],
            action_summary: String::from("python_poc + entropic"),
            passed_external_oracle: false,
            claimed_self_reward: 0.0,
        };
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            return;
        };
        assert!(rt
            .block_on(record_benchmark_t1_case("http://127.0.0.1:9", &bad_t1))
            .is_err());

        let missing_causal = serde_json::json!({
            "answer": "{}",
            "model": "mini",
            "execution_authority": false,
            "higher_order_thought": {
                "s1_state_id": "s1",
                "fok_score": 0.8,
                "calibrated_confidence": 0.8,
                "ignition": true,
                "execution_authority": false
            }
        });
        assert!(parse_channel_call_receipt(&missing_causal, 10).is_err());
    }
}
