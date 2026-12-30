// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust offline runner for IBM Research `ITBench-Lite` (SRE · FinOps · CISO).
//!
//! Enforces strict Zero-Leak isolation (`is_safe_itbench_agent_input_path`),
//! deterministic T0 causal decomposition before LLM calls, and the 60K
//! per-task input-token cutoff from `fdai_domain_core::closed_loop_assurance`.

pub mod ciso;
pub mod finops;
pub mod sre;

use fdai_domain_core::closed_loop_assurance::{
    evaluate_task_token_budget_cutoff, DEFAULT_MAX_TASK_INPUT_TOKENS,
};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Strict Fail-Closed Zero-Leak guard for ITBench-Lite agent inputs.
///
/// Blocks `ground_truth.yaml`, `ground-truth/`, and `static-resources-compliant/`
/// (or any parent-traversal path) so no oracle file can ever enter agent context.
#[must_use]
pub fn is_safe_itbench_agent_input_path(rel_path: &str) -> bool {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return false;
    }
    let norm = trimmed.replace('\\', "/").to_ascii_lowercase();
    for seg in norm.split('/') {
        if matches!(
            seg,
            "ground_truth.yaml"
                | "ground_truth.yml"
                | "ground_truth.json"
                | "ground-truth"
                | "ground_truth"
                | "static-resources-compliant"
                | ".git"
        ) {
            return false;
        }
    }
    !norm.contains("ground_truth") && !norm.contains("ground-truth")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItBenchLiteConfig {
    pub dataset_dir: PathBuf,
    pub output_dir: PathBuf,
    pub domain: String, // "all" | "finops" | "ciso" | "sre"
    pub fdai_base_url: String,
    pub model_hint: String,
    pub opa_bin: String,
    pub max_scenarios_per_domain: usize,
    pub max_input_tokens_per_task: u64,
    pub fetch_lfs: bool,
}

impl Default for ItBenchLiteConfig {
    fn default() -> Self {
        let default_dataset_dir = std::env::var("HOME")
            .map(|h| PathBuf::from(h).join(".local/state/fdai-itbench-lite"))
            .unwrap_or_else(|_| PathBuf::from("/tmp/fdai-itbench-lite"));
        Self {
            dataset_dir: default_dataset_dir,
            output_dir: PathBuf::from("/tmp/fdai-itbench-lite-run"),
            domain: String::from("all"),
            fdai_base_url: String::from("http://127.0.0.1:5297"),
            model_hint: String::from("mini"),
            opa_bin: String::from("opa"),
            max_scenarios_per_domain: 0, // 0 = all
            max_input_tokens_per_task: DEFAULT_MAX_TASK_INPUT_TOKENS as u64,
            fetch_lfs: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItBenchScenarioOutcome {
    pub domain: String,
    pub scenario_id: String,
    pub passed: bool,
    pub score: f64,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
    pub predicted: Vec<String>,
    pub expected: Vec<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub rounds_used: usize,
    pub elapsed_secs: f64,
    pub model: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItBenchDomainSummary {
    pub domain: String,
    pub total: usize,
    pub passed: usize,
    pub pass_rate_pct: f64,
    pub avg_f1: f64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItBenchLiteSummary {
    pub domains: Vec<ItBenchDomainSummary>,
    pub total_scenarios: usize,
    pub total_passed: usize,
    pub overall_pass_rate_pct: f64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub outcomes: Vec<ItBenchScenarioOutcome>,
}

#[derive(Clone, Debug)]
pub struct BenchmarkLlmReply {
    pub answer: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub model: String,
}

#[derive(Clone, Copy, Debug)]
pub struct BenchmarkCallParams<'a> {
    pub fdai_base_url: &'a str,
    pub model_hint: &'a str,
    pub benchmark_tag: &'a str,
    pub task_id: &'a str,
    pub round: usize,
    pub prompt: &'a str,
    pub cumulative_input_tokens: u64,
    pub max_input_tokens: u64,
}

/// Calls FDAI's `/api/v1/chat/benchmark` endpoint with strict per-task token budget enforcement.
pub async fn call_benchmark_channel(
    p: &BenchmarkCallParams<'_>,
) -> Result<BenchmarkLlmReply, String> {
    let gate = evaluate_task_token_budget_cutoff(
        usize::try_from(p.cumulative_input_tokens).unwrap_or(usize::MAX),
        usize::try_from(p.max_input_tokens).unwrap_or(DEFAULT_MAX_TASK_INPUT_TOKENS),
        p.round,
        0,
        false,
    );
    if gate.stop_llm {
        return Err(format!("token budget cutoff: {}", gate.reason));
    }

    let endpoint = format!(
        "{}/api/v1/chat/benchmark",
        p.fdai_base_url.trim_end_matches('/')
    );
    let payload = serde_json::json!({
        "benchmark_id": p.benchmark_tag,
        "task_id": p.task_id,
        "phase": format!("round_{}", p.round),
        "prompt": p.prompt,
        "evidence_items": [],
        "history": [],
        "model_preference": p.model_hint,
        "json_mode": true,
    });
    let body = serde_json::to_vec(&payload)
        .map_err(|e| format!("failed serializing benchmark payload: {e}"))?;
    let client = Client::builder(TokioExecutor::new()).build_http();
    let mut last_err = String::new();
    let mut resp_bytes = None;
    for attempt in 1..=2 {
        let req = Request::builder()
            .method(Method::POST)
            .uri(&endpoint)
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(body.clone())))
            .map_err(|e| format!("failed building HTTP request: {e}"))?;
        let resp = match tokio::time::timeout(std::time::Duration::from_secs(120), client.request(req)).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                last_err = format!("benchmark channel request failed ({endpoint}): {e}");
                if attempt == 1 {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    continue;
                }
                return Err(last_err);
            }
            Err(_) => {
                last_err = format!("benchmark channel request timed out after 120s ({endpoint})");
                if attempt == 1 {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    continue;
                }
                return Err(last_err);
            }
        };
        let status = resp.status().as_u16();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map(|c| c.to_bytes())
            .map_err(|e| format!("failed reading benchmark response body: {e}"))?;
        if status >= 500 && attempt == 1 {
            last_err = format!(
                "benchmark channel returned HTTP {status}: {}",
                String::from_utf8_lossy(&bytes)
            );
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            continue;
        }
        if status >= 400 {
            return Err(format!(
                "benchmark channel returned HTTP {status}: {}",
                String::from_utf8_lossy(&bytes)
            ));
        }
        resp_bytes = Some(bytes);
        break;
    }
    let bytes = resp_bytes.ok_or_else(|| {
        if last_err.is_empty() {
            String::from("benchmark channel returned no response")
        } else {
            last_err
        }
    })?;
    let v: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid benchmark JSON response: {e}"))?;
    let answer = v
        .get("answer")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    let input_tokens = v
        .pointer("/usage/input_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let output_tokens = v
        .pointer("/usage/output_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let model = v
        .get("model")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(p.model_hint)
        .to_string();
    Ok(BenchmarkLlmReply {
        answer,
        input_tokens,
        output_tokens,
        model,
    })
}

/// Extracts the first JSON object from an LLM answer (handling markdown code fences).
#[must_use]
pub fn extract_json_object(raw: &str) -> Option<serde_json::Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if v.is_object() {
            return Some(v);
        }
    }
    if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if e > s {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&trimmed[s..=e]) {
                if v.is_object() {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// Lists sorted subdirectories under a snapshot root.
pub fn sorted_subdirs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("failed reading directory {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let p = entry.path();
        if p.is_dir() {
            dirs.push(p);
        }
    }
    dirs.sort();
    Ok(dirs)
}

fn summarize_domain(domain: &str, outcomes: &[ItBenchScenarioOutcome]) -> ItBenchDomainSummary {
    let items: Vec<&ItBenchScenarioOutcome> = outcomes
        .iter()
        .filter(|o| o.domain == domain)
        .collect();
    let total = items.len();
    let passed = items.iter().filter(|o| o.passed).count();
    let avg_f1 = if total == 0 {
        0.0
    } else {
        items.iter().map(|o| o.f1).sum::<f64>() / (total as f64)
    };
    let total_input_tokens = items.iter().map(|o| o.input_tokens).sum();
    let total_output_tokens = items.iter().map(|o| o.output_tokens).sum();
    let pass_rate_pct = if total == 0 {
        0.0
    } else {
        (passed as f64) * 100.0 / (total as f64)
    };
    ItBenchDomainSummary {
        domain: domain.to_string(),
        total,
        passed,
        pass_rate_pct,
        avg_f1,
        total_input_tokens,
        total_output_tokens,
    }
}

/// Runs the requested ITBench-Lite domains (`finops`, `ciso`, `sre`, or `all`).
pub async fn run_itbench_lite(cfg: &ItBenchLiteConfig) -> Result<ItBenchLiteSummary, String> {
    fs::create_dir_all(&cfg.output_dir)
        .map_err(|e| format!("failed creating output dir {}: {e}", cfg.output_dir.display()))?;

    let mut outcomes = Vec::new();
    let dom = cfg.domain.trim().to_ascii_lowercase();
    let run_finops = dom == "all" || dom == "finops";
    let run_ciso = dom == "all" || dom == "ciso";
    let run_sre = dom == "all" || dom == "sre";
    if !run_finops && !run_ciso && !run_sre {
        return Err(format!(
            "unsupported ITBench-Lite domain '{}'; expected all|finops|ciso|sre",
            cfg.domain
        ));
    }

    if run_finops {
        let mut r = finops::run_finops_suite(cfg)?;
        outcomes.append(&mut r);
    }
    if run_ciso {
        let mut r = ciso::run_ciso_suite(cfg).await?;
        outcomes.append(&mut r);
    }
    if run_sre {
        let mut r = sre::run_sre_suite(cfg).await?;
        outcomes.append(&mut r);
    }

    let mut domains = Vec::new();
    for name in ["finops", "ciso", "sre"] {
        if outcomes.iter().any(|o| o.domain == name) {
            domains.push(summarize_domain(name, &outcomes));
        }
    }
    let total_scenarios = outcomes.len();
    let total_passed = outcomes.iter().filter(|o| o.passed).count();
    let overall_pass_rate_pct = if total_scenarios == 0 {
        0.0
    } else {
        (total_passed as f64) * 100.0 / (total_scenarios as f64)
    };
    let total_input_tokens = outcomes.iter().map(|o| o.input_tokens).sum();
    let total_output_tokens = outcomes.iter().map(|o| o.output_tokens).sum();

    let summary = ItBenchLiteSummary {
        domains,
        total_scenarios,
        total_passed,
        overall_pass_rate_pct,
        total_input_tokens,
        total_output_tokens,
        outcomes,
    };

    // Report external-oracle outcomes to `:5297/api/v1/chat/benchmark/outcome` (`self_reward == 0.0`)
    let outcome_endpoint = format!(
        "{}/api/v1/chat/benchmark/outcome",
        cfg.fdai_base_url.trim_end_matches('/')
    );
    let client = Client::builder(TokioExecutor::new()).build_http();
    for o in &summary.outcomes {
        if o.input_tokens == 0 {
            continue;
        }
        let rl_body = serde_json::json!({
            "benchmark_id": format!("itbench-lite-{}", o.domain),
            "task_id": o.scenario_id,
            "state_bucket": if o.domain == "ciso" { 4 } else { 2 },
            "option_idx": if o.domain == "ciso" { 4 } else { 1 },
            "external_passed": o.passed,
            "external_score": o.f1.clamp(0.0, 1.0),
            "claimed_self_reward": 0.0,
        });
        if let Ok(req) = Request::builder()
            .method(Method::POST)
            .uri(&outcome_endpoint)
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(rl_body.to_string())))
        {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                client.request(req),
            )
            .await;
        }
    }

    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| format!("failed serializing ITBench-Lite summary: {e}"))?;
    fs::write(cfg.output_dir.join("summary.json"), summary_json)
        .map_err(|e| format!("failed writing summary.json: {e}"))?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_leak_guard_blocks_all_oracle_and_traversal_paths() {
        assert!(!is_safe_itbench_agent_input_path(
            "Scenario-1/ground_truth.yaml"
        ));
        assert!(!is_safe_itbench_agent_input_path(
            "k8s-opa-static-cis-5.1.1/ground-truth/policy.rego"
        ));
        assert!(!is_safe_itbench_agent_input_path(
            "k8s-opa-static-cis-5.1.1/static-resources-compliant/pods/a.yaml"
        ));
        assert!(!is_safe_itbench_agent_input_path("../ground_truth.yaml"));
        assert!(!is_safe_itbench_agent_input_path(""));
        assert!(is_safe_itbench_agent_input_path("Scenario-1/data.csv"));
        assert!(is_safe_itbench_agent_input_path(
            "k8s-opa-static-cis-5.1.1/static-resources/pods/a.yaml"
        ));
    }
}
