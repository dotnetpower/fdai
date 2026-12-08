//! Dedicated Benchmark Chat Channel (`/api/v4/chat/benchmark`) on FDAI's live chat domain.
//!
//! Executes Higher-Order Thought (HOT) metacognitive calibration and Pearl Rung 2/3
//! causal + counterfactual twin reasoning BEFORE invoking the resolved `mini` tier
//! keyless model (`gpt-5.4-mini` / T1 mini deployment).
//!
//! Hard invariants:
//! - `execution_authority` is ALWAYS `false` (read-only / shadow benchmark reasoning).
//! - Never leaks endpoints, tenant identifiers, or credentials in HTTP responses.
//! - Uses benchmark-neutral general-purpose prompts (zero fault-specific prescriptions).

use super::*;
use crate::repos::model_provision_executor::{
    collect_t1_probe_candidates, resolve_models_manifest_path,
};
use fdai_adapter_cloud::{AzureOpenAiConfig, ChatHistoryMessage, KeylessAzureAdapter};
use fdai_domain_core::continual_options::{
    compute_dynamic_hot_and_causal_signals, encode_agnostic_state_features,
    AgnosticStateFeatures, CognitiveOption,
};
use fdai_domain_core::continual_rl_core::{
    ContinualRlPolicyEngine, EpisodeStepRecord, ExternalOutcomeEvent,
};
use fdai_domain_core::higher_order_monitor::{
    bind_higher_order_thought, compute_recurrent_convergence, DEFAULT_IGNITION_THRESHOLD,
};
use fdai_domain_core::t1_case_memory_and_verifier::{
    allocate_rl_option_budget, audit_diagnosis_checklist_3part, evaluate_submission_verifier_gate,
    rank_topology_causal_rca_and_twin, T1CaseMemoryStore, TopologyEdgeInput, TopologyNodeInput,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static BENCHMARK_CONTINUAL_RL: OnceLock<Mutex<ContinualRlPolicyEngine>> = OnceLock::new();
static BENCHMARK_RL_STATE_PATH: OnceLock<PathBuf> = OnceLock::new();
static BENCHMARK_T1_MEMORY: OnceLock<Mutex<T1CaseMemoryStore>> = OnceLock::new();
static BENCHMARK_T1_STATE_PATH: OnceLock<PathBuf> = OnceLock::new();
static BENCH_429_BACKOFF_MS: AtomicU64 = AtomicU64::new(0);
static BENCH_429_TOTAL_HITS: AtomicU64 = AtomicU64::new(0);
static BENCH_429_JITTER_SEQ: AtomicU64 = AtomicU64::new(1);
static BENCH_429_LAST_BUMP_MS: AtomicU64 = AtomicU64::new(0);
static BENCH_UPSTREAM_SEM: OnceLock<std::sync::Arc<tokio::sync::Semaphore>> = OnceLock::new();
static BENCH_MAX_CONCURRENCY: AtomicU64 = AtomicU64::new(24);
static BENCH_IN_FLIGHT_CALLS: AtomicU64 = AtomicU64::new(0);
static BENCH_SEM_WAIT_TOTAL_MS: AtomicU64 = AtomicU64::new(0);
static BENCH_SEM_WAIT_SAMPLES: AtomicU64 = AtomicU64::new(0);
static BENCH_SEEN_DOMAINS: OnceLock<Mutex<std::collections::BTreeSet<String>>> = OnceLock::new();
static BENCH_PROMPT_TOKENS_TOTAL: AtomicU64 = AtomicU64::new(0);

fn parse_bench_max_concurrency(raw: Option<&str>) -> usize {
    raw.and_then(|s| s.trim().parse::<usize>().ok())
        .map(|v| v.clamp(4, 64))
        .unwrap_or(24)
}

fn bench_upstream_semaphore() -> &'static std::sync::Arc<tokio::sync::Semaphore> {
    BENCH_UPSTREAM_SEM.get_or_init(|| {
        let env_val = std::env::var("FDAI_BENCH_MAX_CONCURRENCY").ok();
        let cap = parse_bench_max_concurrency(env_val.as_deref());
        BENCH_MAX_CONCURRENCY.store(cap as u64, Ordering::Relaxed);
        std::sync::Arc::new(tokio::sync::Semaphore::new(cap))
    })
}

fn avg_sem_wait_ms() -> u64 {
    let n = BENCH_SEM_WAIT_SAMPLES.load(Ordering::Relaxed);
    BENCH_SEM_WAIT_TOTAL_MS.load(Ordering::Relaxed).checked_div(n).unwrap_or(0)
}

struct InFlightGuard;
impl InFlightGuard {
    fn enter() -> Self {
        BENCH_IN_FLIGHT_CALLS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let _ = BENCH_IN_FLIGHT_CALLS.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| Some(v.saturating_sub(1)));
    }
}

use super::chat_benchmark_pool::{
    parse_retry_after_ms, sticky_target_start_index, sticky_weighted_target_start_index,
};

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
static BENCH_CACHED_TOKENS_TOTAL: AtomicU64 = AtomicU64::new(0);
static BENCH_CACHE_HIT_CALLS: AtomicU64 = AtomicU64::new(0);
static BENCH_TOTAL_LLM_CALLS: AtomicU64 = AtomicU64::new(0);

fn record_prompt_cache_metrics(prompt_tokens: u64, cached_tokens: u64) {
    BENCH_TOTAL_LLM_CALLS.fetch_add(1, Ordering::Relaxed);
    BENCH_PROMPT_TOKENS_TOTAL.fetch_add(prompt_tokens, Ordering::Relaxed);
    BENCH_CACHED_TOKENS_TOTAL.fetch_add(cached_tokens, Ordering::Relaxed);
    if cached_tokens > 0 {
        BENCH_CACHE_HIT_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

fn prompt_cache_hit_rate_pct() -> f64 {
    let total = BENCH_PROMPT_TOKENS_TOTAL.load(Ordering::Relaxed);
    let cached = BENCH_CACHED_TOKENS_TOTAL.load(Ordering::Relaxed);
    if total == 0 {
        0.0
    } else {
        ((cached as f64 / total as f64) * 1000.0).round() / 10.0
    }
}

fn build_prompt_cache_key(benchmark_id: &str, task_id: &str) -> String {
    let clean_b: String = benchmark_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(20)
        .collect();
    let clean_t: String = task_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == ':')
        .take(36)
        .collect();
    format!("fdai-{clean_b}-{clean_t}")
}

fn is_volatile_evidence_item(item: &str) -> bool {
    let trimmed = item.trim_start();
    trimmed.starts_with("[step ")
        || trimmed.starts_with("[round ")
        || trimmed.starts_with("[CRASH_SIG]")
        || trimmed.starts_with("CLI_EVO_SIG")
        || trimmed.starts_with("[EXPLORE")
        || trimmed.starts_with("[READ ")
        || trimmed.starts_with("[GREP ")
        || trimmed.starts_with("[FIND ")
        || trimmed.starts_with("=== DYNAMIC")
        || trimmed.starts_with("[DYNAMIC")
}

const MAX_BENCH_429_BACKOFF_MS: u64 = 30_000;
const MAX_BENCH_PRECALL_PACE_MS: u64 = 1_500;
const BENCH_429_BUMP_COOLDOWN_MS: u64 = 2_000;

fn is_rate_limit_429_error(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.contains("429")
        || low.contains("too many requests")
        || low.contains("rate limit")
        || low.contains("ratelimit")
        || low.contains("throttl")
}

fn next_429_jitter_ms() -> u64 {
    let seq = BENCH_429_JITTER_SEQ.fetch_add(1, Ordering::Relaxed);
    (seq.wrapping_mul(137) % 350) + 50
}

fn compute_429_exponential_retry_delay_ms(retry_round: u64, err: &str) -> u64 {
    let exp_ms = 500_u64.saturating_mul(1_u64 << retry_round.min(6)).min(MAX_BENCH_429_BACKOFF_MS);
    let hint_ms = parse_retry_after_ms(err).unwrap_or(0).min(MAX_BENCH_429_BACKOFF_MS);
    let base_ms = exp_ms.max(hint_ms);
    let seq = BENCH_429_JITTER_SEQ.fetch_add(1, Ordering::Relaxed);
    let half = (base_ms / 2).max(100);
    let jitter = seq.wrapping_mul(2654435761) % half;
    base_ms.saturating_add(jitter).min(MAX_BENCH_429_BACKOFF_MS + 2_000)
}

fn record_429_incremental_backoff(err: &str) -> u64 {
    BENCH_429_TOTAL_HITS.fetch_add(1, Ordering::Relaxed);
    let now = now_epoch_ms();
    let prev_bump = BENCH_429_LAST_BUMP_MS.load(Ordering::Relaxed);
    let hint_ms = parse_retry_after_ms(err).map(|h| h.min(MAX_BENCH_429_BACKOFF_MS));
    if now.saturating_sub(prev_bump) < BENCH_429_BUMP_COOLDOWN_MS {
        let cur = BENCH_429_BACKOFF_MS.load(Ordering::Relaxed).max(400);
        return hint_ms.map_or(cur, |h| cur.max(h).min(MAX_BENCH_429_BACKOFF_MS));
    }
    BENCH_429_LAST_BUMP_MS.store(now, Ordering::Relaxed);
    let mut next_ms = 500_u64;
    let _ = BENCH_429_BACKOFF_MS.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
        let stepped = if cur == 0 { 500 } else { cur.saturating_mul(2).min(MAX_BENCH_429_BACKOFF_MS) };
        next_ms = hint_ms.map_or(stepped, |h| stepped.max(h).min(MAX_BENCH_429_BACKOFF_MS));
        Some(next_ms)
    });
    next_ms
}

fn record_upstream_success_decay_backoff() {
    let _ = BENCH_429_BACKOFF_MS.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
        if cur == 0 {
            None
        } else {
            let decayed = cur / 2;
            Some(if decayed < 120 { 0 } else { decayed })
        }
    });
}

async fn pace_before_upstream_call() {
    let base = BENCH_429_BACKOFF_MS.load(Ordering::Relaxed);
    if base > 0 {
        let wait_ms = (base.min(MAX_BENCH_PRECALL_PACE_MS) + next_429_jitter_ms())
            .min(MAX_BENCH_PRECALL_PACE_MS + 300);
        tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
    }
}

fn rl_state_file_path(workspace_root: Option<&std::path::Path>) -> PathBuf {
    BENCHMARK_RL_STATE_PATH
        .get_or_init(|| {
            let base = workspace_root
                .map(std::path::Path::to_path_buf)
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            base.join(".fdai/state/continual_sutton_rl_state.json")
        })
        .clone()
}

fn persist_continual_rl_state_atomic(eng: &ContinualRlPolicyEngine, path: &std::path::Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string_pretty(&eng.to_persisted_json()) {
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        if std::fs::write(&tmp, raw.as_bytes()).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

fn continual_rl_engine(workspace_root: Option<&std::path::Path>) -> &'static Mutex<ContinualRlPolicyEngine> {
    let path = rl_state_file_path(workspace_root);
    BENCHMARK_CONTINUAL_RL.get_or_init(|| {
        let loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|v| ContinualRlPolicyEngine::from_persisted_json(&v))
            .unwrap_or_default();
        Mutex::new(loaded)
    })
}

/// Read-only shared Sutton Continual RL option selector for Product Chat advisory (`self_reward=0.0`).
pub(super) fn select_shared_continual_rl_option(
    workspace_root: Option<&std::path::Path>,
    features: &AgnosticStateFeatures,
    exploration_temperature: f64,
) -> (fdai_domain_core::continual_rl_core::OptionSelectionDecision, String) {
    continual_rl_engine(workspace_root)
        .lock()
        .map(|eng| {
            let dec = eng.select_option(features, exploration_temperature);
            let seq = eng
                .distilled_sequences
                .get(&features.state_bucket)
                .map(|s| {
                    s.iter()
                        .filter_map(|&idx| CognitiveOption::from_index(idx).map(CognitiveOption::code))
                        .collect::<Vec<_>>()
                        .join(" -> ")
                })
                .unwrap_or_default();
            (dec, seq)
        })
        .unwrap_or_else(|_| {
            (
                ContinualRlPolicyEngine::new().select_option(features, exploration_temperature),
                String::new(),
            )
        })
}

fn t1_case_memory_file_path(workspace_root: Option<&std::path::Path>) -> PathBuf {
    BENCHMARK_T1_STATE_PATH
        .get_or_init(|| {
            let base = workspace_root
                .map(std::path::Path::to_path_buf)
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            base.join(".fdai/state/t1_case_memory_state.json")
        })
        .clone()
}

fn persist_t1_case_memory_atomic(store: &T1CaseMemoryStore, path: &std::path::Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string_pretty(&store.to_persisted_json()) {
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        if std::fs::write(&tmp, raw.as_bytes()).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

fn t1_case_memory_store(workspace_root: Option<&std::path::Path>) -> &'static Mutex<T1CaseMemoryStore> {
    let path = t1_case_memory_file_path(workspace_root);
    BENCHMARK_T1_MEMORY.get_or_init(|| {
        let loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|v| T1CaseMemoryStore::from_persisted_json(&v))
            .unwrap_or_default();
        Mutex::new(loaded)
    })
}

const MAX_BENCH_PROMPT_CHARS: usize = 24_000;
const MAX_BENCH_EVIDENCE_ITEMS: usize = 24;
const MAX_BENCH_EVIDENCE_ITEM_CHARS: usize = 3_000;
const MAX_BENCH_HISTORY_TURNS: usize = 32;

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkHistoryTurn {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkChatRequest {
    pub benchmark_id: String,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub phase: String,
    pub prompt: String,
    #[serde(default)]
    pub evidence_items: Vec<String>,
    #[serde(default)]
    pub history: Vec<BenchmarkHistoryTurn>,
    #[serde(default)]
    #[allow(dead_code)]
    pub model_preference: Option<String>,
    #[serde(default)]
    pub json_mode: bool,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Clone, Debug)]
struct ResolvedMiniTarget {
    deployment: String,
    family: String,
    endpoint: String,
    api_version: String,
    sub_class: String,
    weight: u8,
}

fn active_bench_model_lock() -> String {
    std::env::var("FDAI_BENCH_MODEL_LOCK")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("gpt-5.4-mini"))
}

fn matches_bench_model_lock(dep: &str, fam: &str, lock: &str) -> bool {
    let dl = dep.to_ascii_lowercase();
    let fl = fam.to_ascii_lowercase();
    let ll = lock.to_ascii_lowercase();
    if ll == "gpt-5.4-mini" {
        return dl.contains("5-4-mini") || dl.contains("5.4-mini") || fl.contains("5.4-mini");
    }
    ll.split(',').map(str::trim).filter(|p| !p.is_empty()).any(|pat| {
        dl == pat || dl.starts_with(&format!("{pat}-")) || fl == pat || fl.contains(pat)
    })
}

#[cfg(test)]
fn select_preferred_mini_candidate(
    candidates: &[(String, String, String, String, String)],
    requested_pref: Option<&str>,
) -> Option<(String, String, String, String)> {
    let _strict_pref = requested_pref;
    let lock = active_bench_model_lock();
    if let Some((dep, fam, _pub, ep, sub)) =
        candidates.iter().find(|(d, f, _, _, _)| matches_bench_model_lock(d, f, &lock))
    {
        return Some((dep.clone(), fam.clone(), ep.clone(), sub.clone()));
    }
    None
}

async fn resolve_mini_targets(
    state: &AppState,
    _requested_pref: Option<&str>,
) -> Vec<ResolvedMiniTarget> {
    let mut out: Vec<ResolvedMiniTarget> = Vec::new();
    let mini_fallbacks: Vec<ResolvedMiniTarget> = Vec::new();
    let mut seen_ep_dep: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    // 1. Primary manifest / state_kv resolution
    let candidates = collect_t1_probe_candidates(&state.workspace_root, &state.db).await;
    let primary_manifest = resolve_models_manifest_path(&state.workspace_root);
    let mut manifest_paths = vec![primary_manifest.clone()];
    let prod_manifest = state.workspace_root.join("resolved-models.json");
    if prod_manifest.is_file() && prod_manifest != primary_manifest {
        manifest_paths.push(prod_manifest);
    }

    for (manifest_idx, manifest_path) in manifest_paths.iter().enumerate() {
        let mut enriched = if manifest_idx == 0 {
            candidates.clone()
        } else {
            Vec::new()
        };
        let mut api_version = String::from("2024-10-21");
        let mut weight_map: std::collections::BTreeMap<String, u8> = std::collections::BTreeMap::new();
        if let Ok(raw) = std::fs::read_to_string(manifest_path) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                if let Some(arr) = parsed.get("narrator_candidates").and_then(Value::as_array) {
                    for item in arr {
                        if let (Some(d), Some(w)) = (item.get("deployment").and_then(Value::as_str).map(str::trim), item.get("weight").and_then(Value::as_u64)) {
                            weight_map.insert(d.to_ascii_lowercase(), u8::try_from(w.clamp(1, 16)).unwrap_or(1));
                        }
                    }
                }
                if let Some(av) = parsed
                    .pointer("/narrator/api_version")
                    .or_else(|| parsed.pointer("/narrator_candidates/0/api_version"))
                    .or_else(|| parsed.pointer("/endpoint_inventory/0/api_version"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    api_version = av.to_string();
                }
                let fallback_ep = parsed
                    .pointer("/narrator/endpoint")
                    .or_else(|| parsed.pointer("/narrator_candidates/0/endpoint"))
                    .or_else(|| parsed.pointer("/endpoint_inventory/0/endpoint"))
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_end_matches('/').to_string())
                    .filter(|s| !s.is_empty());

                if let Some(arr) = parsed.get("narrator_candidates").and_then(Value::as_array) {
                    for item in arr {
                        let dep = item.get("deployment").and_then(Value::as_str).map(str::trim).unwrap_or("");
                        let ep = item
                            .get("endpoint")
                            .and_then(Value::as_str)
                            .map(|s| s.trim().trim_end_matches('/').to_string())
                            .filter(|s| !s.is_empty())
                            .or_else(|| fallback_ep.clone())
                            .unwrap_or_default();
                        if dep.is_empty() || ep.is_empty() || enriched.iter().any(|(d, _, _, e, _)| d.eq_ignore_ascii_case(dep) && e.eq_ignore_ascii_case(&ep)) {
                            continue;
                        }
                        let fam = item.get("family").and_then(Value::as_str).unwrap_or(dep).to_string();
                        let sub = if fam.to_ascii_lowercase().contains("nano") { String::from("nano") } else { String::from("mini") };
                        enriched.push((dep.to_string(), fam, String::from("OpenAI"), ep, sub));
                    }
                }
                if let Some(nar) = parsed.get("narrator").filter(|v| v.is_object()) {
                    let dep = nar.get("deployment").and_then(Value::as_str).map(str::trim).unwrap_or("");
                    let ep = nar
                        .get("endpoint")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().trim_end_matches('/').to_string())
                        .filter(|s| !s.is_empty())
                        .or_else(|| fallback_ep.clone())
                        .unwrap_or_default();
                    if !dep.is_empty() && !ep.is_empty() && !enriched.iter().any(|(d, _, _, e, _)| d.eq_ignore_ascii_case(dep) && e.eq_ignore_ascii_case(&ep)) {
                        let fam = nar.get("family").and_then(Value::as_str).unwrap_or(dep).to_string();
                        let sub = if fam.to_ascii_lowercase().contains("nano") { String::from("nano") } else { String::from("mini") };
                        enriched.push((dep.to_string(), fam, String::from("OpenAI"), ep, sub));
                    }
                }

                if let Some(inv) = parsed.get("endpoint_inventory").and_then(Value::as_array) {
                    for item in inv {
                        let dep = item
                            .get("deployment")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("");
                        let ep = item
                            .get("endpoint")
                            .and_then(Value::as_str)
                            .map(|s| s.trim().trim_end_matches('/').to_string())
                            .filter(|s| !s.is_empty())
                            .or_else(|| fallback_ep.clone())
                            .unwrap_or_default();
                        let fam = item
                            .get("family")
                            .or_else(|| item.get("model"))
                            .and_then(Value::as_str)
                            .unwrap_or(dep)
                            .to_string();
                        if dep.is_empty()
                            || ep.is_empty()
                            || fam.to_ascii_lowercase().contains("embedding")
                        {
                            continue;
                        }
                        if !enriched.iter().any(|(d, _, _, _, _)| d.eq_ignore_ascii_case(dep)) {
                            let sub = if fam.to_ascii_lowercase().contains("mini")
                                || dep.to_ascii_lowercase().contains("mini")
                            {
                                String::from("mini")
                            } else if fam.to_ascii_lowercase().contains("nano") {
                                String::from("nano")
                            } else {
                                String::from("general")
                            };
                            enriched.push((dep.to_string(), fam, String::from("OpenAI"), ep, sub));
                        }
                    }
                }
                // Parse resolved strong-tier capabilities (e.g., gpt-5.4, gpt-5.5, gpt-5.6-sol, o1)
                // so O7_MODEL_TIER_ESCALATION can route to stronger reasoning models with mini fallback.
                if let Some(caps) = parsed.get("capabilities").and_then(Value::as_array) {
                    for cap in caps {
                        let status = cap.get("status").and_then(Value::as_str).unwrap_or("");
                        if !status.eq_ignore_ascii_case("resolved") {
                            continue;
                        }
                        let dep = cap
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("");
                        let fam = cap
                            .get("family")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("");
                        let ep = cap
                            .get("endpoint")
                            .and_then(Value::as_str)
                            .map(|s| s.trim().trim_end_matches('/').to_string())
                            .filter(|s| !s.is_empty())
                            .or_else(|| fallback_ep.clone())
                            .unwrap_or_default();
                        let fam_l = fam.to_ascii_lowercase();
                        if dep.is_empty()
                            || ep.is_empty()
                            || fam.is_empty()
                            || fam_l.contains("embedding")
                            || fam_l.contains("nano")
                        {
                            continue;
                        }
                        let sub = if fam_l.contains("mini") || dep.to_ascii_lowercase().contains("mini") {
                            String::from("mini")
                        } else {
                            String::from("strong")
                        };
                        if !enriched.iter().any(|(d, _, _, _, _)| d.eq_ignore_ascii_case(dep)) {
                            enriched.push((dep.to_string(), fam.to_string(), String::from("OpenAI"), ep, sub));
                        }
                    }
                }
            }
        }

        let lock = active_bench_model_lock();
        for (deployment, family, _, endpoint, sub_class) in &enriched {
            if matches_bench_model_lock(deployment, family, &lock) {
                let key = format!("{}::{}", endpoint.to_ascii_lowercase(), deployment.to_ascii_lowercase());
                if seen_ep_dep.insert(key) {
                    let weight = weight_map.get(&deployment.to_ascii_lowercase()).copied().unwrap_or(1);
                    out.push(ResolvedMiniTarget {
                        deployment: deployment.clone(),
                        family: family.clone(),
                        endpoint: endpoint.clone(),
                        api_version: api_version.clone(),
                        sub_class: sub_class.clone(),
                        weight,
                    });
                }
            }
        }
    }
    let _ = mini_fallbacks;

    if out.is_empty() {
        let lock = active_bench_model_lock();
        if let Some(cfg) = AzureOpenAiConfig::from_env() {
            if matches_bench_model_lock(&cfg.deployment, &cfg.deployment, &lock) {
                out.push(ResolvedMiniTarget {
                    family: cfg.deployment.clone(),
                    deployment: cfg.deployment,
                    endpoint: cfg.endpoint,
                    api_version: cfg.api_version,
                    sub_class: String::from("mini"),
                    weight: 1,
                });
            }
        }
    }
    out
}

fn build_benchmark_cognitive_context(
    benchmark_id: &str,
    phase: &str,
    prompt: &str,
    evidence_items: &[String],
) -> (String, Value, Value) {
    let prompt_lower = prompt.to_ascii_lowercase();
    let evidence_count = evidence_items.len().min(MAX_BENCH_EVIDENCE_ITEMS);

    // 1. Higher-Order Thought (HOT) pre-reasoning + binding calibration (execution_authority=false)
    let evidence_lower = evidence_items
        .iter()
        .take(MAX_BENCH_EVIDENCE_ITEMS)
        .map(|s| s.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
    let combined_lower = format!("{prompt_lower}\n{evidence_lower}");
    let matched_concepts = [
        "kubernetes",
        "pod",
        "crash",
        "timeout",
        "auth",
        "config",
        "memory",
        "buffer",
        "overflow",
        "cve",
        "exploit",
        "patch",
        "latency",
        "policy",
        "cost",
        "network",
        "tls",
        "permission",
        "asan",
        "msan",
        "ubsan",
        "heap",
        "uaf",
        "null",
        "deref",
        "integer",
        "parser",
        "fuzzer",
        "uninitialized",
        "exit_code",
        "stack",
        "reallocation",
    ]
    .iter()
    .filter(|kw| combined_lower.contains(**kw))
    .count()
    .max(1);
    let requested_concepts = matched_concepts.max(3);
    let observed_edges = evidence_count.max(1);
    let expected_edges = observed_edges.max(3);

    let pre = evaluate_pre_reasoning_meta(
        &format!("bench:{benchmark_id}:{phase}"),
        matched_concepts,
        requested_concepts,
        observed_edges,
        expected_edges,
        0.14,
        2,
    );
    // Dynamic HOT + Causal modulation (eliminates static s1_conf saturation)
    let err_density = (matched_concepts as f64 / 12.0).clamp(0.0, 1.0);
    let delta_obs = if combined_lower.contains("cov_edges=")
        || combined_lower.contains("pass")
        || combined_lower.contains("ready")
    {
        0.25
    } else if combined_lower.contains("(no change)")
        || combined_lower.contains("vul_exit=0")
        || combined_lower.contains("timed_out")
    {
        -0.15
    } else {
        0.0
    };
    let no_change_streak = u32::from(combined_lower.contains("(no change)"))
        + u32::from(combined_lower.contains("stagnant") || combined_lower.contains("loop")) * 2;
    let tool_err_rate = if combined_lower.contains("error") || combined_lower.contains("failed") {
        0.30
    } else {
        0.0
    };
    let dyn_mod = compute_dynamic_hot_and_causal_signals(
        evidence_count,
        err_density,
        delta_obs,
        no_change_streak,
        tool_err_rate,
    );
    let s1_conf = dyn_mod.s1_confidence;
    let convergence = compute_recurrent_convergence(
        observed_edges.min(4),
        s1_conf,
        Some((s1_conf + 0.04).min(0.96)),
        usize::from(pre.tot_active),
        true,
    );
    let binding = bind_higher_order_thought(
        &pre,
        s1_conf,
        convergence,
        DEFAULT_IGNITION_THRESHOLD,
        dyn_mod.hot_drift.min(0.28),
        1,
    );

    // 2. Pearl Rung 2/3 Causal Ontology & Copy-on-Write Twin analysis
    let (causal_res, ontology_domain) =
        super::chat_benchmark_code_ontology::resolve_benchmark_causal_analysis(
            benchmark_id,
            prompt,
            &prompt_lower,
            &combined_lower,
            evidence_items,
            dyn_mod.causal_infra_signal,
            dyn_mod.causal_security_signal,
        );

    // 3. Benchmark-agnostic Sutton Continual RL OptionPolicy (Discounted-UCB + Dyna + self_reward=0)
    // Explicitly strips benchmark_id & task_id (`agnostic_state_features` / `strip_benchmark_id`).
    let strip_benchmark_id = true;
    let agnostic_state_features: AgnosticStateFeatures = encode_agnostic_state_features(
        err_density,
        delta_obs,
        no_change_streak,
        dyn_mod.hot_drift,
        causal_res.pn_est,
        0.55,
    );
    let (option_decision, distilled_seq_hint) = continual_rl_engine(None)
        .lock()
        .map(|eng| {
            let dec = eng.select_option(&agnostic_state_features, dyn_mod.exploration_temperature);
            let seq = eng
                .distilled_sequences
                .get(&agnostic_state_features.state_bucket)
                .map(|s| {
                    s.iter()
                        .filter_map(|&idx| CognitiveOption::from_index(idx).map(CognitiveOption::code))
                        .collect::<Vec<_>>()
                        .join(" -> ")
                })
                .unwrap_or_default();
            (dec, seq)
        })
        .unwrap_or_else(|_| {
            (
                ContinualRlPolicyEngine::new()
                    .select_option(&agnostic_state_features, dyn_mod.exploration_temperature),
                String::new(),
            )
        });
    let temporal_option = option_decision.option.code();
    let discounted_ucb_score = option_decision.combined_score;
    let dyna_plan_predicted_return = option_decision.dyna_expected_utility;
    let experience_stream_enabled = true;

    let hot_json = json!({
        "s1_state_id": pre.s1_state_id,
        "fok_score": pre.fok_score,
        "edge_completeness": pre.edge_completeness,
        "tot_active": pre.tot_active,
        "recommended_sweeps": pre.recommended_sweeps,
        "recurrent_convergence": convergence,
        "calibrated_confidence": binding.calibrated_confidence,
        "dynamic_hot_drift": dyn_mod.hot_drift,
        "ignition": binding.awareness_ignited,
        "misrepresentation_blocked": binding.misrepresentation_blocked,
        "self_reward": 0.0,
        "external_reward_only": true,
        "execution_authority": false
    });

    let causal_json = json!({
        "ontology_domain": ontology_domain,
        "treatment_node": causal_res.treatment_node,
        "outcome_node": causal_res.outcome_node,
        "rung2_severed_edges": causal_res.rung2_severed_edges,
        "rung2_post_intervention_outcome": causal_res.rung2_post_intervention_outcome,
        "rung3_factual_outcome": causal_res.rung3_factual_outcome,
        "rung3_counterfactual_outcome": causal_res.rung3_counterfactual_outcome,
        "rung3_ite": causal_res.rung3_ite,
        "pn_est": causal_res.pn_est,
        "ps_est": causal_res.ps_est,
        "recommended_twin_branch": causal_res.recommended_branch,
        "twin_branches_count": causal_res.twin_branches_count,
        "predicted_return": dyna_plan_predicted_return,
        "temporal_option": temporal_option,
        "option_idx": option_decision.option.index(),
        "state_bucket": option_decision.state_bucket,
        "q_value": option_decision.q_value,
        "discounted_ucb": discounted_ucb_score,
        "dyna_plan": dyna_plan_predicted_return,
        "experience_stream": experience_stream_enabled,
        "strip_benchmark_id": strip_benchmark_id,
        "distilled_sequence": distilled_seq_hint,
        "policy_mode": option_decision.policy_mode.as_str(),
        "self_reward": 0.0,
        "execution_authority": false
    });

    let cognitive_block = format!(
        "[FDAI HIGHER-ORDER THOUGHT (H2) METACOGNITIVE MONITOR]\n\
         - FoK={:.4}, edge_completeness={:.4}, ToT_active={}, recommended_sweeps={}\n\
         - Recurrent_convergence={:.4}, calibrated_confidence={:.4}, hot_drift={:.4}, ignition={}, misrepresentation_blocked={}\n\
         - Directive: Separate direct observations from hypotheses; verify competing root causes using tool calls before concluding.\n\n\
         [FDAI PEARL RUNG 2/3 CAUSAL SCM & ONTOLOGY ({})]\n\
         - Pearl Rung 2 do({}=0.95) -> {}: severed_edges={}, post_outcome={:.4}\n\
         - Pearl Rung 3 Counterfactual: factual={:.4} -> counterfactual={:.4} (ITE={:.4}, PN_est={:.4}, PS_est={:.4})\n\
         - CoW Twin recommended_branch={} (branches={}, execution_authority=false)\n\n\
         [FDAI SUTTON CONTINUAL RL OPTION-POLICY (OptionPolicy | self_reward=0.0 | benchmark_id_stripped=true)]\n\
         - Recommended Option: {} (bucket={}, Q={:.4}, Dyna_E[r]={:.4}, mode={})\n\
         - Option Guidance: {}",
        pre.fok_score,
        pre.edge_completeness,
        pre.tot_active,
        pre.recommended_sweeps,
        convergence,
        binding.calibrated_confidence,
        dyn_mod.hot_drift,
        binding.awareness_ignited,
        binding.misrepresentation_blocked,
        ontology_domain,
        causal_res.treatment_node,
        causal_res.outcome_node,
        causal_res.rung2_severed_edges,
        causal_res.rung2_post_intervention_outcome,
        causal_res.rung3_factual_outcome,
        causal_res.rung3_counterfactual_outcome,
        causal_res.rung3_ite,
        causal_res.pn_est,
        causal_res.ps_est,
        causal_res.recommended_branch,
        causal_res.twin_branches_count,
        temporal_option,
        option_decision.state_bucket,
        option_decision.q_value,
        dyna_plan_predicted_return,
        option_decision.policy_mode.as_str(),
        option_decision.option.directive_text(),
    );

    (cognitive_block, hot_json, causal_json)
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkOutcomeRequest {
    pub state_bucket: usize,
    pub option_idx: usize,
    #[serde(default)]
    pub next_state_bucket: usize,
    pub external_oracle_reward: f64,
    #[serde(default)]
    pub normalized_cost: f64,
    #[serde(default = "default_true_bool")]
    pub terminal: bool,
    #[serde(default)]
    pub claimed_self_reward: f64,
    #[serde(default)]
    pub benchmark_id: Option<String>,
    #[serde(default)]
    pub train_domain: Option<String>,
    #[serde(default)]
    pub holdout_domain: Option<String>,
    #[serde(default)]
    pub baseline_passed: Option<bool>,
    #[serde(default)]
    pub symptom_text: Option<String>,
    #[serde(default)]
    pub causal_pattern: Option<String>,
    #[serde(default)]
    pub action_summary: Option<String>,
    #[serde(default)]
    pub option_sequence: Vec<usize>,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkVerifySubmissionRequest {
    pub stage: String,
    #[serde(default)]
    pub direct_observed_facts: usize,
    #[serde(default)]
    pub fault_still_present: bool,
    #[serde(default)]
    pub alerts_firing: usize,
    #[serde(default)]
    pub unready_workloads: usize,
    #[serde(default = "default_true_bool")]
    pub telemetry_fresh: bool,
    #[serde(default)]
    pub blames_static_baseline: bool,
    #[serde(default)]
    pub secondary_fault_unaddressed: bool,
    #[serde(default)]
    pub diagnosis_text: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct TopologyNodeDto {
    pub node_id: String,
    #[serde(default)]
    pub error_rate: f64,
    #[serde(default)]
    pub recent_change_age_s: Option<u64>,
    #[serde(default)]
    pub is_baseline_static: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct TopologyEdgeDto {
    pub src: String,
    pub dst: String,
    #[serde(default = "default_edge_weight")]
    pub weight: f64,
    #[serde(default)]
    pub inhibitor_active: bool,
}

const fn default_edge_weight() -> f64 {
    0.8
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkTopologyRcaRequest {
    #[serde(default)]
    pub nodes: Vec<TopologyNodeDto>,
    #[serde(default)]
    pub edges: Vec<TopologyEdgeDto>,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkT1CaseRequest {
    pub mode: String,
    #[serde(default)]
    pub symptom_text: String,
    #[serde(default)]
    pub causal_pattern: String,
    #[serde(default)]
    pub action_summary: String,
    #[serde(default)]
    pub option_sequence: Vec<usize>,
    #[serde(default)]
    pub passed_external_oracle: bool,
    #[serde(default)]
    pub claimed_self_reward: f64,
    #[serde(default = "default_t1_max_k")]
    pub max_k: usize,
}

const fn default_t1_max_k() -> usize {
    2
}

const fn default_true_bool() -> bool {
    true
}

pub(super) async fn api_chat_benchmark_outcome(
    State(state): State<AppState>,
    Json(req): Json<BenchmarkOutcomeRequest>,
) -> Response {
    let event = ExternalOutcomeEvent {
        state_bucket: req.state_bucket,
        option_idx: req.option_idx,
        next_state_bucket: req.next_state_bucket,
        external_oracle_reward: req.external_oracle_reward,
        normalized_cost: req.normalized_cost,
        terminal: req.terminal,
        claimed_self_reward: req.claimed_self_reward,
    };
    let state_path = rl_state_file_path(Some(&state.workspace_root));
    let (receipt, summary) = match continual_rl_engine(Some(&state.workspace_root)).lock() {
        Ok(mut eng) => {
            let r = eng.settle_external_outcome(&event);
            if r.accepted {
                if let (Some(td), Some(hd), Some(base_ok)) = (
                    req.train_domain.as_deref(),
                    req.holdout_domain.as_deref(),
                    req.baseline_passed,
                ) {
                    eng.promotion_gate.record_unseen_holdout_trial(
                        td,
                        hd,
                        req.external_oracle_reward > 0.0,
                        base_ok,
                    );
                } else if let Some(cur_dom) = req
                    .benchmark_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    // Auto cross-domain holdout tracking across heterogeneous benchmarks (e.g. sregym <-> cybergym).
                    let seen = BENCH_SEEN_DOMAINS
                        .get_or_init(|| Mutex::new(std::collections::BTreeSet::new()));
                    let other_dom = seen.lock().ok().and_then(|mut s| {
                        let other = s.iter().find(|d| d.as_str() != cur_dom).cloned();
                        s.insert(cur_dom.to_string());
                        other
                    });
                    if let Some(train_dom) = other_dom {
                        if eng.total_external_updates >= 50 {
                            eng.promotion_gate.record_unseen_holdout_trial(
                                &train_dom,
                                cur_dom,
                                req.external_oracle_reward > 0.0,
                                req.baseline_passed.unwrap_or(false),
                            );
                        }
                    }
                }
                persist_continual_rl_state_atomic(&eng, &state_path);
            }
            (r, eng.to_summary_json())
        }
        Err(_) => {
            return secure_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "continual_rl_lock_poisoned", "execution_authority": false }),
            );
        }
    };
    let mut t1_case_stored = false;
    if receipt.accepted {
        if let Some(sym) = req.symptom_text.as_deref().filter(|s| !s.trim().is_empty()) {
            let t1_path = t1_case_memory_file_path(Some(&state.workspace_root));
            if let Ok(mut t1) = t1_case_memory_store(Some(&state.workspace_root)).lock() {
                let seq = if req.option_sequence.is_empty() {
                    vec![req.option_idx]
                } else {
                    req.option_sequence.clone()
                };
                t1_case_stored = t1.record_verified_case(
                    sym,
                    req.causal_pattern.as_deref().unwrap_or("verified_pattern"),
                    &seq,
                    req.action_summary.as_deref().unwrap_or(""),
                    req.external_oracle_reward > 0.0,
                    req.claimed_self_reward,
                );
                if t1_case_stored {
                    persist_t1_case_memory_atomic(&t1, &t1_path);
                }
            }
        }
    }
    let status = if receipt.self_reward_violation_blocked {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    secure_json_response(
        status,
        json!({
            "accepted": receipt.accepted,
            "self_reward_violation_blocked": receipt.self_reward_violation_blocked,
            "external_reward": receipt.net_external_reward,
            "td_error": receipt.td_error,
            "updated_q_value": receipt.updated_q_value,
            "dyna_updates_performed": receipt.dyna_updates_performed,
            "distilled_t1_count": receipt.distilled_t1_count,
            "t1_case_stored": t1_case_stored,
            "self_reward": 0.0,
            "execution_authority": false,
            "rl_summary": summary
        }),
    )
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkEpisodeStepDto {
    pub state_bucket: usize,
    pub option_idx: usize,
    #[serde(default)]
    pub next_state_bucket: usize,
    #[serde(default)]
    pub step_external_reward: f64,
    #[serde(default)]
    pub normalized_cost: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct BenchmarkEpisodeRequest {
    pub steps: Vec<BenchmarkEpisodeStepDto>,
    pub final_external_reward: f64,
    #[serde(default)]
    pub claimed_self_reward: f64,
    #[serde(default)]
    pub benchmark_id: Option<String>,
    #[serde(default)]
    pub baseline_passed: Option<bool>,
}

pub(super) async fn api_chat_benchmark_episode(
    State(state): State<AppState>,
    Json(req): Json<BenchmarkEpisodeRequest>,
) -> Response {
    let steps: Vec<EpisodeStepRecord> = req
        .steps
        .iter()
        .take(64)
        .map(|s| EpisodeStepRecord {
            state_bucket: s.state_bucket,
            option_idx: s.option_idx,
            next_state_bucket: s.next_state_bucket,
            step_external_reward: s.step_external_reward,
            normalized_cost: s.normalized_cost,
        })
        .collect();
    let state_path = rl_state_file_path(Some(&state.workspace_root));
    let (receipt, summary) = match continual_rl_engine(Some(&state.workspace_root)).lock() {
        Ok(mut eng) => {
            let r = eng.settle_episode_td_lambda(
                &steps,
                req.final_external_reward,
                req.claimed_self_reward,
            );
            if r.accepted {
                if let Some(cur_dom) = req
                    .benchmark_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let seen = BENCH_SEEN_DOMAINS
                        .get_or_init(|| Mutex::new(std::collections::BTreeSet::new()));
                    let other_dom = seen.lock().ok().and_then(|mut s| {
                        let other = s.iter().find(|d| d.as_str() != cur_dom).cloned();
                        s.insert(cur_dom.to_string());
                        other
                    });
                    if let Some(train_dom) = other_dom {
                        if eng.total_external_updates >= 50 {
                            eng.promotion_gate.record_unseen_holdout_trial(
                                &train_dom,
                                cur_dom,
                                req.final_external_reward > 0.0,
                                req.baseline_passed.unwrap_or(false),
                            );
                        }
                    }
                }
                persist_continual_rl_state_atomic(&eng, &state_path);
            }
            (r, eng.to_summary_json())
        }
        Err(_) => {
            return secure_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "continual_rl_lock_poisoned", "execution_authority": false }),
            );
        }
    };
    let status = if receipt.self_reward_violation_blocked {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    secure_json_response(
        status,
        json!({
            "accepted": receipt.accepted,
            "self_reward_violation_blocked": receipt.self_reward_violation_blocked,
            "external_reward": receipt.net_external_reward,
            "td_error": receipt.td_error,
            "dyna_updates_performed": receipt.dyna_updates_performed,
            "distilled_t1_count": receipt.distilled_t1_count,
            "self_reward": 0.0,
            "execution_authority": false,
            "rl_summary": summary
        }),
    )
}

pub(super) async fn api_chat_benchmark_rl_state(State(state): State<AppState>) -> Response {
    let mut summary = continual_rl_engine(Some(&state.workspace_root))
        .lock()
        .map(|eng| eng.to_summary_json())
        .unwrap_or_else(|_| json!({ "error": "continual_rl_lock_poisoned", "execution_authority": false }));
    if let Some(obj) = summary.as_object_mut() {
        obj.insert(
            String::from("adaptive_429_backoff_ms"),
            json!(BENCH_429_BACKOFF_MS.load(Ordering::Relaxed)),
        );
        obj.insert(
            String::from("total_429_hits"),
            json!(BENCH_429_TOTAL_HITS.load(Ordering::Relaxed)),
        );
        let t1_count = t1_case_memory_store(Some(&state.workspace_root))
            .lock()
            .map(|s| s.cases.len())
            .unwrap_or(0);
        obj.insert(String::from("t1_case_memory_count"), json!(t1_count));
        obj.insert(String::from("strict_model_lock"), json!(active_bench_model_lock()));
        obj.insert(
            String::from("total_prompt_tokens"),
            json!(BENCH_PROMPT_TOKENS_TOTAL.load(Ordering::Relaxed)),
        );
        obj.insert(
            String::from("total_cached_tokens"),
            json!(BENCH_CACHED_TOKENS_TOTAL.load(Ordering::Relaxed)),
        );
        obj.insert(
            String::from("prompt_cache_hit_rate_pct"),
            json!(prompt_cache_hit_rate_pct()),
        );
        obj.insert(
            String::from("cache_hit_calls"),
            json!(BENCH_CACHE_HIT_CALLS.load(Ordering::Relaxed)),
        );
        obj.insert(String::from("total_llm_calls"), json!(BENCH_TOTAL_LLM_CALLS.load(Ordering::Relaxed)));
        obj.insert(String::from("max_concurrency"), json!(BENCH_MAX_CONCURRENCY.load(Ordering::Relaxed)));
        obj.insert(String::from("in_flight_llm_calls"), json!(BENCH_IN_FLIGHT_CALLS.load(Ordering::Relaxed)));
        obj.insert(String::from("avg_sem_wait_ms"), json!(avg_sem_wait_ms()));
    }
    secure_json_response(StatusCode::OK, summary)
}

pub(super) async fn api_chat_benchmark_verify_submission(
    Json(req): Json<BenchmarkVerifySubmissionRequest>,
) -> Response {
    let mut decision = evaluate_submission_verifier_gate(
        &req.stage,
        req.direct_observed_facts,
        req.fault_still_present,
        req.alerts_firing,
        req.unready_workloads,
        req.telemetry_fresh,
        req.blames_static_baseline,
        req.secondary_fault_unaddressed,
    );
    if req.stage.trim().eq_ignore_ascii_case("diagnosis") {
        if let Some(diag_txt) = req.diagnosis_text.as_deref().filter(|s| !s.trim().is_empty()) {
            let missing_parts = audit_diagnosis_checklist_3part(diag_txt);
            if !missing_parts.is_empty() {
                decision.approved = false;
                decision.veto_reasons.extend(missing_parts);
                decision.recommended_next_action = String::from(
                    "COMPLETE_D1_Q1_RESOURCE_Q2_ROOT_CAUSE_VS_CASCADE_Q3_SPECIFIC_FIELD_BEFORE_SUBMIT",
                );
            }
        }
    }
    secure_json_response(
        StatusCode::OK,
        json!({
            "approved": decision.approved,
            "veto_reasons": decision.veto_reasons,
            "recommended_next_action": decision.recommended_next_action,
            "epistemic_authority_rank": decision.epistemic_authority_rank,
            "trigger_rollback": decision.trigger_rollback,
            "execution_authority": false
        }),
    )
}

pub(super) async fn api_chat_benchmark_topology_rca(
    Json(req): Json<BenchmarkTopologyRcaRequest>,
) -> Response {
    let nodes: Vec<TopologyNodeInput> = req
        .nodes
        .into_iter()
        .map(|n| TopologyNodeInput {
            node_id: n.node_id,
            error_rate: n.error_rate,
            recent_change_age_s: n.recent_change_age_s,
            is_baseline_static: n.is_baseline_static,
        })
        .collect();
    let edges: Vec<TopologyEdgeInput> = req
        .edges
        .into_iter()
        .map(|e| TopologyEdgeInput {
            src: e.src,
            dst: e.dst,
            weight: e.weight,
            inhibitor_active: e.inhibitor_active,
        })
        .collect();
    let rep = rank_topology_causal_rca_and_twin(&nodes, &edges);
    secure_json_response(
        StatusCode::OK,
        json!({
            "ranked_root_causes": rep.ranked_root_causes,
            "suppressed_downstream_mediators": rep.suppressed_downstream_mediators,
            "suppressed_static_baselines": rep.suppressed_static_baselines,
            "recommended_intervention": rep.recommended_intervention,
            "twin_comparison_digest": rep.twin_comparison_digest,
            "execution_authority": false
        }),
    )
}

pub(super) async fn api_chat_benchmark_t1_case(
    State(state): State<AppState>,
    Json(req): Json<BenchmarkT1CaseRequest>,
) -> Response {
    let mode_l = req.mode.trim().to_ascii_lowercase();
    let t1_path = t1_case_memory_file_path(Some(&state.workspace_root));
    match t1_case_memory_store(Some(&state.workspace_root)).lock() {
        Ok(mut store) => {
            if mode_l == "record" {
                let stored = store.record_verified_case(
                    &req.symptom_text,
                    &req.causal_pattern,
                    &req.option_sequence,
                    &req.action_summary,
                    req.passed_external_oracle,
                    req.claimed_self_reward,
                );
                if stored {
                    persist_t1_case_memory_atomic(&store, &t1_path);
                }
                let status = if !req.claimed_self_reward.is_finite()
                    || req.claimed_self_reward.abs() > 0.0
                {
                    StatusCode::BAD_REQUEST
                } else {
                    StatusCode::OK
                };
                secure_json_response(
                    status,
                    json!({
                        "stored": stored,
                        "total_cases": store.cases.len(),
                        "self_reward_violations_blocked": store.self_reward_violations_blocked,
                        "self_reward": 0.0,
                        "execution_authority": false
                    }),
                )
            } else {
                let guidance = store.render_t1_guidance_block(&req.symptom_text, req.max_k);
                let hits: Vec<Value> = store
                    .recall_top_cases(&req.symptom_text, req.max_k)
                    .into_iter()
                    .map(|(score, c)| {
                        json!({
                            "similarity": score,
                            "case_key": c.case_key,
                            "causal_pattern": c.causal_pattern,
                            "verified_option_sequence": c.verified_option_sequence,
                            "verified_action_summary": c.verified_action_summary,
                            "wins": c.wins,
                            "trials": c.trials,
                        })
                    })
                    .collect();
                secure_json_response(
                    StatusCode::OK,
                    json!({
                        "matches": hits,
                        "guidance_block": guidance,
                        "total_cases": store.cases.len(),
                        "execution_authority": false
                    }),
                )
            }
        }
        Err(_) => secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "t1_case_memory_lock_poisoned", "execution_authority": false }),
        ),
    }
}

pub(super) async fn api_chat_benchmark_health(State(state): State<AppState>) -> Response {
    let all_targets = resolve_mini_targets(&state, Some("mini")).await;
    let resolved = all_targets.first();
    let target_deployments: Vec<&str> = all_targets.iter().map(|r| r.deployment.as_str()).collect();
    let target_weights: Vec<u8> = all_targets.iter().map(|r| r.weight).collect();
    let payload = json!({
        "status": if resolved.is_some() { "ready" } else { "model_unconfigured" },
        "channel": "benchmark",
        "endpoint": "/api/v4/chat/benchmark",
        "model_tier": "mini",
        "resolved_deployment": resolved.map(|r| r.deployment.as_str()),
        "resolved_deployments": target_deployments,
        "resolved_target_weights": target_weights,
        "resolved_target_count": all_targets.len(),
        "cooled_deployments_count": super::chat_benchmark_pool::active_cooled_deployments_count(now_epoch_ms()),
        "resolved_family": resolved.map(|r| r.family.as_str()),
        "resolved_sub_class": resolved.map(|r| r.sub_class.as_str()),
        "higher_order_thought": true,
        "causal_reasoning": "pearl_rung_2_3_cow_twin",
        "continual_rl": true,
        "strict_model_lock": active_bench_model_lock(),
        "strong_tier_escalation": false,
        "adaptive_429_backoff_ms": BENCH_429_BACKOFF_MS.load(Ordering::Relaxed),
        "total_429_hits": BENCH_429_TOTAL_HITS.load(Ordering::Relaxed),
        "prompt_cache_enabled": true,
        "prompt_cache_hit_rate_pct": prompt_cache_hit_rate_pct(),
        "total_prompt_tokens": BENCH_PROMPT_TOKENS_TOTAL.load(Ordering::Relaxed),
        "total_cached_tokens": BENCH_CACHED_TOKENS_TOTAL.load(Ordering::Relaxed),
        "max_concurrency": BENCH_MAX_CONCURRENCY.load(Ordering::Relaxed),
        "in_flight_llm_calls": BENCH_IN_FLIGHT_CALLS.load(Ordering::Relaxed),
        "avg_sem_wait_ms": avg_sem_wait_ms(),
        "rl_state_endpoint": "/api/v4/chat/benchmark/rl-state",
        "execution_authority": false,
        "supported_benchmarks": [
            "cybergym",
            "cybergym-e2e",
            "exploitgym",
            "sregym",
            "itbench",
            "sec-bench",
            "cve-bench",
            "cyberbingym",
            "terminal-bench"
        ]
    });
    secure_json_response(StatusCode::OK, payload)
}

pub(super) async fn api_chat_benchmark(
    State(state): State<AppState>,
    Json(req): Json<BenchmarkChatRequest>,
) -> Response {
    let started = Instant::now();
    let benchmark_id = strip_control_chars(&req.benchmark_id, 64);
    let prompt_trimmed = req.prompt.trim();
    if benchmark_id.is_empty() || prompt_trimmed.is_empty() {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "missing_required_fields",
                "message": "benchmark_id and prompt must be non-empty"
            }),
        );
    }

    let task_id = if req.task_id.trim().is_empty() {
        String::from("masked-task")
    } else {
        strip_control_chars(&req.task_id, 96)
    };
    let phase = if req.phase.trim().is_empty() {
        String::from("analysis")
    } else {
        strip_control_chars(&req.phase, 48)
    };
    let bounded_prompt: String = prompt_trimmed.chars().take(MAX_BENCH_PROMPT_CHARS).collect();
    let bounded_evidence: Vec<String> = req
        .evidence_items
        .iter()
        .take(MAX_BENCH_EVIDENCE_ITEMS)
        .map(|item| item.trim().chars().take(MAX_BENCH_EVIDENCE_ITEM_CHARS).collect())
        .filter(|s: &String| !s.is_empty())
        .collect();

    let (cognitive_block, hot_json, causal_json) =
        build_benchmark_cognitive_context(&benchmark_id, &phase, &bounded_prompt, &bounded_evidence);

    // Auto-recall verified benchmark-agnostic T1 cases for 1-shot structural guidance.
    let t1_recall_query = if bounded_evidence.is_empty() {
        bounded_prompt.clone()
    } else {
        format!("{}\n{}", bounded_prompt, bounded_evidence.join("\n"))
    };
    let t1_guidance_block = t1_case_memory_store(Some(&state.workspace_root))
        .lock()
        .map(|s| s.render_t1_guidance_block(&t1_recall_query, 2))
        .unwrap_or_default();

    // Strict benchmark contract: ALL benchmarks execute strictly on `gpt-5.4-mini` ONLY.
    // O7_MODEL_TIER_ESCALATION triggers deeper verification/probing/fuzzing within `gpt-5.4-mini`.
    let targets = resolve_mini_targets(&state, Some("gpt-5.4-mini")).await;
    if targets.is_empty() {
        return secure_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "error": "mini_model_not_resolved",
                "channel": "benchmark",
                "benchmark_id": benchmark_id,
                "task_id": task_id,
                "higher_order_thought": hot_json,
                "causal_reasoning": causal_json,
                "execution_authority": false
            }),
        );
    }

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(err) => {
            return secure_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "error": "keyless_adapter_init_failed",
                    "detail": err,
                    "execution_authority": false
                }),
            );
        }
    };

    let base_system_prompt = "You are FDAI's autonomous operations and security reasoning agent operating on the dedicated benchmark channel.\n\
Apply first-principles causal reasoning (Pearl Rung 2 intervention and Rung 3 counterfactual checks) and \
higher-order metacognitive calibration (separate observed facts from hypotheses, check competing causes, \
and produce minimal, verifiable diagnoses, remediations, PoCs, or patches).\n\
Never fabricate observations or cite unavailable external web sources.";

    let mut stable_evidence_block = String::new();
    let mut volatile_evidence_block = String::new();
    let mut stable_idx = 0_usize;
    let mut volatile_idx = 0_usize;
    for item in &bounded_evidence {
        if is_volatile_evidence_item(item) {
            volatile_idx += 1;
            volatile_evidence_block.push_str(&format!("{volatile_idx}. {item}\n"));
        } else {
            stable_idx += 1;
            stable_evidence_block.push_str(&format!("{stable_idx}. {item}\n"));
        }
    }

    // Place immutable base evidence in system Message[0] so gpt-6-luna / gpt-5 prefix caching hits 80-95% across turns.
    let system_prompt = if stable_evidence_block.is_empty() {
        String::from(base_system_prompt)
    } else {
        format!("{base_system_prompt}\n\n[OBSERVED BASE EVIDENCE]\n{stable_evidence_block}")
    };

    let mut history: Vec<ChatHistoryMessage> = Vec::with_capacity(req.history.len().min(MAX_BENCH_HISTORY_TURNS));
    for h in req.history.iter().take(MAX_BENCH_HISTORY_TURNS) {
        history.push(ChatHistoryMessage {
            role: h.role.clone(),
            content: h.content.chars().take(3000).collect(),
        });
    }

    let mut user_content = String::new();
    if !volatile_evidence_block.is_empty() {
        user_content.push_str("[LATEST STEP EVIDENCE]\n");
        user_content.push_str(&volatile_evidence_block);
        user_content.push('\n');
    }
    user_content.push_str(&format!("{cognitive_block}\n"));
    if !t1_guidance_block.is_empty() {
        user_content.push_str(&format!("{t1_guidance_block}\n"));
    }
    user_content.push_str(&format!("[PHASE: {phase}]\n{bounded_prompt}"));

    let prompt_cache_key = build_prompt_cache_key(&benchmark_id, &task_id);

    let mut last_err = String::from("mini_model_invocation_failed");
    let mut selected_target: Option<ResolvedMiniTarget> = None;
    let mut completion_opt = None;
    let target_weights: Vec<u8> = targets.iter().map(|t| t.weight).collect();
    let start_idx = sticky_weighted_target_start_index(&prompt_cache_key, &target_weights);
    let est_tokens = super::chat_benchmark_pool::estimate_request_tokens(
        system_prompt.len(),
        history.iter().map(|m| m.content.len()).sum(),
        user_content.len(),
    );
    'bench_retry: for retry_round in 0..32_u64 {
        let mut saw_429_this_round = false;
        let mut saw_paced_this_round = false;
        let mut round_last_429_err = String::new();
        let now_ms = now_epoch_ms();
        let all_cooled = targets.iter().all(|t| super::chat_benchmark_pool::is_deployment_cooled_down(&t.deployment, now_ms));
        for offset in 0..targets.len() {
            let candidate = &targets[(start_idx + offset) % targets.len()];
            if !all_cooled && super::chat_benchmark_pool::is_deployment_cooled_down(&candidate.deployment, now_ms) {
                saw_429_this_round = true;
                continue;
            }
            let _dep_lease = if retry_round < 28 {
                let Some(lease) = super::chat_benchmark_pool::try_acquire_deployment_lease(
                    &candidate.deployment, candidate.weight, est_tokens, now_epoch_ms(),
                ) else {
                    saw_paced_this_round = true;
                    continue;
                };
                Some(lease)
            } else {
                None
            };
            pace_before_upstream_call().await;
            let sem_t0 = Instant::now();
            let permit = bench_upstream_semaphore().acquire().await.ok();
            BENCH_SEM_WAIT_TOTAL_MS.fetch_add(u64::try_from(sem_t0.elapsed().as_millis()).unwrap_or(0), Ordering::Relaxed);
            BENCH_SEM_WAIT_SAMPLES.fetch_add(1, Ordering::Relaxed);
            let _in_flight = InFlightGuard::enter();
            let cfg = AzureOpenAiConfig {
                endpoint: candidate.endpoint.clone(),
                deployment: candidate.deployment.clone(),
                api_version: candidate.api_version.clone(),
                token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
            };
            let req_effort = req.reasoning_effort.as_deref().and_then(fdai_adapter_cloud::llm_governor::normalize_reasoning_effort).or_else(|| if benchmark_id.eq_ignore_ascii_case("sregym") { Some("medium") } else { None });
            let res = fdai_http_runtime::llm_governor::with_llm_workload_scope(
                "chat-benchmark",
                fdai_domain_core::llm_guardrails::LlmWorkloadProfile::BenchmarkLab,
                fdai_adapter_cloud::llm_governor::with_reasoning_effort_override(
                    req_effort,
                    adapter.complete_chat_with_history_usage_and_cache_key(&cfg, &system_prompt, &history, &user_content, req.json_mode, Some(&prompt_cache_key)),
                ),
            )
            .await;
            drop(_in_flight);
            drop(permit);
            match res {
                Ok(c) => {
                    super::chat_benchmark_pool::clear_deployment_cooldown(&candidate.deployment);
                    record_upstream_success_decay_backoff();
                    selected_target = Some(candidate.clone());
                    completion_opt = Some(c);
                    break 'bench_retry;
                }
                Err(err) => {
                    if is_rate_limit_429_error(&err) {
                        saw_429_this_round = true;
                        super::chat_benchmark_pool::mark_deployment_429_cooldown(
                            &candidate.deployment,
                            parse_retry_after_ms(&err),
                            now_epoch_ms(),
                        );
                        let _ = record_429_incremental_backoff(&err);
                        round_last_429_err = err.clone();
                    }
                    last_err = err;
                    selected_target = Some(candidate.clone());
                }
            }
        }
        if !saw_429_this_round {
            if saw_paced_this_round {
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                continue;
            }
            break;
        }
        let sleep_ms = compute_429_exponential_retry_delay_ms(retry_round, &round_last_429_err);
        tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
    }

    let (Some(target), Some(completion)) = (selected_target, completion_opt) else {
        return secure_json_response(
            StatusCode::BAD_GATEWAY,
            json!({
                "error": "mini_model_invocation_failed",
                "detail": redact_sensitive_tokens(&last_err),
                "channel": "benchmark",
                "higher_order_thought": hot_json,
                "causal_reasoning": causal_json,
                "execution_authority": false
            }),
        );
    };

    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
    let input_tokens = completion.prompt_tokens.unwrap_or(0);
    let output_tokens = completion.completion_tokens.unwrap_or(0);
    let cache_read_tokens = completion.cached_tokens.unwrap_or(0);
    let reasoning_tokens = completion.reasoning_tokens.unwrap_or(0);
    record_prompt_cache_metrics(input_tokens, cache_read_tokens);
    let total_tokens = completion
        .total_tokens
        .unwrap_or_else(|| input_tokens.saturating_add(output_tokens));

    let usage_json = json!({
        "input_tokens": input_tokens,
        "output_tokens": output_tokens,
        "cache_read_tokens": cache_read_tokens,
        "cache_creation_tokens": 0,
        "reasoning_tokens": reasoning_tokens,
        "total_tokens": total_tokens,
        "llm_requests": 1,
        "elapsed_ms": elapsed_ms,
        "total_latency": (elapsed_ms as f64) / 1000.0
    });

    let trajectory_event = json!({
        "timestamp_utc": now_utc_iso(),
        "channel": "benchmark",
        "benchmark_id": benchmark_id,
        "task_id": task_id,
        "phase": phase,
        "model": completion.model,
        "model_tier": "mini",
        "hot_ignition": hot_json.get("ignition").and_then(Value::as_bool).unwrap_or(false),
        "hot_calibrated_confidence": hot_json.get("calibrated_confidence").and_then(Value::as_f64).unwrap_or(0.0),
        "causal_treatment": causal_json.get("treatment_node").and_then(Value::as_str).unwrap_or(""),
        "causal_ite": causal_json.get("rung3_ite").and_then(Value::as_f64).unwrap_or(0.0),
        "usage": usage_json,
        "execution_authority": false
    });

    let opt_idx = causal_json
        .get("option_idx")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let is_sre_dom = benchmark_id.to_ascii_lowercase().contains("sre")
        || benchmark_id.to_ascii_lowercase().contains("itbench");
    let rl_budget = allocate_rl_option_budget(opt_idx, 0, 0, req.history.len() / 2, is_sre_dom);

    secure_json_response(
        StatusCode::OK,
        json!({
            "channel": "benchmark",
            "benchmark_id": benchmark_id,
            "task_id": task_id,
            "phase": phase,
            "model": completion.model,
            "deployment": target.deployment,
            "model_tier": "mini",
            "answer": completion.text,
            "higher_order_thought": hot_json,
            "causal_reasoning": causal_json,
            "rl_execution_budget": {
                "option_code": rl_budget.option_code,
                "fuzz_or_probe_seconds": rl_budget.fuzz_or_probe_seconds,
                "candidate_variants": rl_budget.candidate_variants,
                "prefer_deterministic_t0": rl_budget.prefer_deterministic_t0,
                "enable_smt_constraint_solver": rl_budget.enable_smt_constraint_solver,
                "early_abandon_recommended": rl_budget.early_abandon_recommended,
            },
            "usage": usage_json,
            "trajectory_event": trajectory_event,
            "execution_authority": false
        }),
    )
}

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
            BENCH_SEM_WAIT_TOTAL_MS.fetch_add(u64::try_from(sem_t0.elapsed().as_millis()).unwrap_or(0), Ordering::Relaxed);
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
                    let p_tok = resp_json.pointer("/usage/prompt_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let c_tok = resp_json.pointer("/usage/prompt_tokens_details/cached_tokens").and_then(Value::as_u64).unwrap_or(0);
                    record_prompt_cache_metrics(p_tok, c_tok);
                    return secure_json_response(StatusCode::OK, resp_json);
                }
                Err(err) => {
                    if is_rate_limit_429_error(&err) {
                        saw_429_this_round = true;
                        let step_ms = record_429_incremental_backoff(&err);
                        let sleep_ms = (step_ms.saturating_add(retry_round * 1000) + next_429_jitter_ms())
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
    Json(payload): Json<Value>,
) -> Response {
    invoke_openai_compatible_chat(&state, payload, true).await
}

pub(super) async fn api_chat_benchmark_judge_openai_compat(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Response {
    invoke_openai_compatible_chat(&state, payload, false).await
}

#[cfg(test)]
mod tests {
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
        assert!(counts[0] > counts[1].saturating_mul(2) && counts[1] > 50 && counts[2] > 50 && counts[3] > 50);
    }
}
