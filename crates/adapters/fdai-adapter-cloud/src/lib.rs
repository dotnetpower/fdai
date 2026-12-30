// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

pub mod alert_mail;
pub mod billed_model;
pub mod cross_tenant_auth;
pub mod deployed_models;
mod error_preview;
pub mod graph_mail;
pub mod mail_logic_app;
pub mod key_vault;
pub mod image_input;
pub mod llm_governor;
pub mod model_compat;
mod scopes;
pub mod model_provisioning;
pub mod model_routing_policy;
mod uami_pool_auth;
// Pure-Rust 100% Keyless Azure Managed Identity (AKS Workload Identity OIDC / IMDS / Azure CLI) & Azure OpenAI SSE Adapter.
// Prohibits static `api-key` credentials and hardcoded model names; enforces bounded HTTP response body caps & Single-Flight token refresh.
use error_preview::error_preview;
use fdai_ports::KeylessCloudPort;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{body::Bytes, Method, Request, StatusCode};
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use model_provisioning::AzureAuthMode;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{Mutex, RwLock};

const MAX_HTTP_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOKEN_RESPONSE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
struct CachedToken {
    access_token: String,
    expires_at_epoch: u64,
}

#[derive(Clone, Debug)]
pub struct AzureOpenAiConfig {
    pub endpoint: String,
    pub deployment: String,
    pub api_version: String,
    pub token_endpoint_override: Option<String>,
}

impl AzureOpenAiConfig {
    /// Fail-Closed: requires BOTH an endpoint and a deployment name from env or
    /// `LLM_RESOLVED_MODELS_PATH` / `resolved-models-local.json` (zero hardcoded model fallback).
    #[must_use]
    pub fn from_env() -> Option<Self> {
        Self::from_env_for_profile("t1.standard")
    }

    /// Resolves endpoint & deployment for a specific task profile (`t1.fast`, `t1.standard`,
    /// `t1.precise`, `t2.reasoning`), checking `profile_auto_selected[profile]` first before
    /// falling back to `narrator_auto_selected` and explicit env vars.
    #[must_use]
    pub fn from_env_for_profile(profile: &str) -> Option<Self> {
        let parsed_profile = model_routing_policy::ModelTaskProfile::parse(profile);
        let profile_key = parsed_profile.as_str();
        let env_endpoint = fdai_contracts::runtime_settings::var("AZURE_OPENAI_ENDPOINT")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let env_deployment = fdai_contracts::runtime_settings::var("AZURE_OPENAI_DEPLOYMENT_NAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let env_api_version = fdai_contracts::runtime_settings::var("AZURE_OPENAI_API_VERSION")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        // When T1 latency auto-selection is enabled (default on unless FDAI_NARRATOR_AUTO_SELECT=0),
        // prefer the fastest healthy T1 deployment persisted in resolved-models*.json, failing over
        // immediately when passive live telemetry shows a circuit trip or severe SLO breach.
        let auto_select_enabled = fdai_contracts::runtime_settings::var("FDAI_NARRATOR_AUTO_SELECT")
            .ok()
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"))
            .unwrap_or(true);
        if auto_select_enabled {
            let manifest_candidate = std::env::var("LLM_RESOLVED_MODELS_PATH")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    for cand in ["resolved-models-local.json", "resolved-models.json"] {
                        if std::path::Path::new(cand).is_file() {
                            return Some(cand.to_string());
                        }
                    }
                    None
                });
            if let Some(mpath) = manifest_candidate {
                if let Ok(raw) = std::fs::read_to_string(&mpath) {
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
                        let now_s = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let profile_sel = parsed
                            .get("profile_auto_selected")
                            .and_then(|m| m.get(profile_key))
                            .filter(|v| v.is_object());
                        if let Some(auto_sel) = profile_sel.or_else(|| {
                            parsed
                                .get("narrator_auto_selected")
                                .filter(|v| v.is_object())
                        }) {
                            let dep = auto_sel
                                .get("deployment")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty());
                            let ep = auto_sel
                                .get("endpoint")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(String::from)
                                .or_else(|| env_endpoint.clone());
                            if let (Some(deployment), Some(endpoint)) = (dep, ep) {
                                if parsed_profile.is_t1()
                                    && model_routing_policy::is_deployment_passive_unhealthy_for_profile(
                                        deployment,
                                        parsed_profile,
                                        now_s,
                                    )
                                {
                                    if let Some((f_dep, f_ep, f_ver)) =
                                        model_routing_policy::select_passive_healthy_t1_candidate(
                                            &parsed,
                                            parsed_profile,
                                            deployment,
                                            now_s,
                                            env_endpoint.as_deref(),
                                            env_api_version.as_deref(),
                                        )
                                    {
                                        return Some(Self {
                                            endpoint: f_ep,
                                            deployment: f_dep,
                                            api_version: f_ver,
                                            token_endpoint_override: std::env::var(
                                                "FDAI_AZURE_IMDS_ENDPOINT",
                                            )
                                            .ok(),
                                        });
                                    }
                                }
                                let api_ver = env_api_version
                                    .clone()
                                    .or_else(|| {
                                        auto_sel
                                            .get("api_version")
                                            .and_then(serde_json::Value::as_str)
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(String::from)
                                    })
                                    .unwrap_or_else(|| String::from("2024-10-21"));
                                return Some(Self {
                                    endpoint: endpoint.trim_end_matches('/').to_string(),
                                    deployment: deployment.to_string(),
                                    api_version: api_ver,
                                    token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
                                });
                            }
                        }
                    }
                }
            }
        }

        if let (Some(endpoint), Some(deployment)) = (env_endpoint.clone(), env_deployment) {
            return Some(Self {
                endpoint: endpoint.trim_end_matches('/').to_string(),
                deployment,
                api_version: env_api_version.unwrap_or_else(|| String::from("2024-10-21")),
                token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
            });
        }

        // Secondary discovery: resolved-models manifest (never hardcodes a model name).
        // Only activate when explicitly pointed to by `LLM_RESOLVED_MODELS_PATH` or `FDAI_LLM_ENDPOINT`.
        let manifest_path = std::env::var("LLM_RESOLVED_MODELS_PATH")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let has_fdai_ep = fdai_contracts::runtime_settings::var("FDAI_LLM_ENDPOINT")
                    .ok()
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_fdai_ep && env_endpoint.is_none() {
                    return None;
                }
                for cand in ["resolved-models-local.json", "resolved-models.json"] {
                    if std::path::Path::new(cand).is_file() {
                        return Some(cand.to_string());
                    }
                }
                None
            })?;

        let raw = std::fs::read_to_string(&manifest_path).ok()?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let narrator = parsed
            .get("narrator")
            .filter(|v| v.is_object())
            .or_else(|| parsed.pointer("/narrator_candidates/0"))?;

        let deployment = narrator
            .get("deployment")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .to_string();
        let endpoint = env_endpoint
            .or_else(|| {
                narrator
                    .get("endpoint")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
            .or_else(|| {
                fdai_contracts::runtime_settings::var("FDAI_LLM_ENDPOINT")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })?;
        let api_version = env_api_version
            .or_else(|| {
                narrator
                    .get("api_version")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
            .unwrap_or_else(|| String::from("2024-10-21"));

        Some(Self {
            endpoint: endpoint.trim_end_matches('/').to_string(),
            deployment,
            api_version,
            token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatHistoryMessage {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatCompletionResult {
    pub text: String,
    pub model: String,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub effective_reasoning_effort: Option<String>,
}

/// Process-wide prompt-cache telemetry counters across all `KeylessAzureAdapter` LLM calls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptCacheRuntimeStats {
    pub requests: u64,
    pub cache_hits: u64,
    pub prompt_tokens_total: u64,
    pub cached_tokens_total: u64,
    pub cache_key_fallback_strips: u64,
    pub hit_rate_pct: Option<f64>,
}

static CLOUD_PC_REQUESTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CLOUD_PC_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CLOUD_PC_PROMPT_TOKENS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CLOUD_PC_CACHED_TOKENS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CLOUD_PC_FALLBACK_STRIPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn deployment_supports_prompt_cache_key(deployment: &str) -> bool {
    model_compat::capabilities_for(deployment).supports_prompt_cache_key
}

fn record_cloud_prompt_cache_usage(prompt_tokens: Option<u64>, cached_tokens: Option<u64>) {
    use std::sync::atomic::Ordering::Relaxed;
    CLOUD_PC_REQUESTS.fetch_add(1, Relaxed);
    if let Some(p) = prompt_tokens {
        CLOUD_PC_PROMPT_TOKENS.fetch_add(p, Relaxed);
    }
    if let Some(c) = cached_tokens {
        CLOUD_PC_CACHED_TOKENS.fetch_add(c, Relaxed);
        if c > 0 {
            CLOUD_PC_HITS.fetch_add(1, Relaxed);
        }
    }
}

/// Returns live in-process prompt-cache telemetry across all `KeylessAzureAdapter` LLM invocations.
#[must_use]
pub fn prompt_cache_runtime_stats() -> PromptCacheRuntimeStats {
    use std::sync::atomic::Ordering::Relaxed;
    let requests = CLOUD_PC_REQUESTS.load(Relaxed);
    let cache_hits = CLOUD_PC_HITS.load(Relaxed);
    let prompt_tokens_total = CLOUD_PC_PROMPT_TOKENS.load(Relaxed);
    let cached_tokens_total = CLOUD_PC_CACHED_TOKENS.load(Relaxed);
    let cache_key_fallback_strips = CLOUD_PC_FALLBACK_STRIPS.load(Relaxed);
    let hit_rate_pct = if prompt_tokens_total > 0 {
        Some(((cached_tokens_total as f64 / prompt_tokens_total as f64) * 1000.0).round() / 10.0)
    } else {
        None
    };
    PromptCacheRuntimeStats {
        requests,
        cache_hits,
        prompt_tokens_total,
        cached_tokens_total,
        cache_key_fallback_strips,
        hit_rate_pct,
    }
}

/// Deterministic FNV-1a 64-bit `prompt_cache_key` (<= 64 ASCII chars) so all calls sharing
/// the same `(namespace, deployment, stable_prefix)` route to the same Azure OpenAI cache replica.
#[must_use]
pub fn derive_prompt_cache_key(namespace: &str, deployment: &str, stable_prefix: &str) -> String {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut h = FNV_OFFSET;
    for chunk in [namespace.trim(), "|", deployment.trim(), "|", stable_prefix] {
        for b in chunk.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    }
    let ns_clean: String = namespace
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    let ns_part = if ns_clean.is_empty() { "agent" } else { ns_clean.as_str() };
    format!("fdai:{ns_part}:{h:016x}")
}

/// Extract provider-reported cached input tokens across Azure OpenAI Chat Completions,
/// OpenAI Responses API, and Anthropic/Foundry usage envelopes.
#[must_use]
pub fn extract_cached_tokens_from_usage(v: &serde_json::Value) -> Option<u64> {
    v.pointer("/usage/prompt_tokens_details/cached_tokens")
        .and_then(serde_json::Value::as_u64)
        .or_else(|| {
            v.pointer("/usage/input_tokens_details/cached_tokens")
                .and_then(serde_json::Value::as_u64)
        })
        .or_else(|| {
            v.pointer("/usage/cache_read_input_tokens")
                .and_then(serde_json::Value::as_u64)
        })
}

/// Deterministically sort OpenAI `tools` definitions by tool name so tool order never busts
/// Azure OpenAI / OpenAI prefix caching.
pub fn canonicalize_tools_for_cache(payload: &mut serde_json::Value) {
    if let Some(tools) = payload.get_mut("tools").and_then(serde_json::Value::as_array_mut) {
        fn name_of(t: &serde_json::Value) -> &str {
            t.pointer("/function/name")
                .and_then(serde_json::Value::as_str)
                .or_else(|| t.get("name").and_then(serde_json::Value::as_str))
                .unwrap_or("")
        }
        tools.sort_by(|a, b| name_of(a).cmp(name_of(b)));
    }
}

/// Recursively canonicalize a `serde_json::Value` with sorted object keys (`BTreeMap`) so
/// serialized prompt evidence is 100% byte-identical regardless of upstream insertion order
/// or Cargo `serde_json/preserve_order` feature unification.
#[must_use]
pub fn to_canonical_sorted_json(v: &serde_json::Value) -> String {
    fn sort_val(val: &serde_json::Value) -> serde_json::Value {
        match val {
            serde_json::Value::Object(map) => {
                let mut entries: Vec<(&String, serde_json::Value)> = map
                    .iter()
                    .map(|(k, child)| (k, sort_val(child)))
                    .collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                let mut out = serde_json::Map::with_capacity(entries.len());
                for (k, child) in entries {
                    out.insert(k.clone(), child);
                }
                serde_json::Value::Object(out)
            }
            serde_json::Value::Array(arr) => {
                serde_json::Value::Array(arr.iter().map(sort_val).collect())
            }
            other => other.clone(),
        }
    }
    serde_json::to_string(&sort_val(v)).unwrap_or_else(|_| String::from("{}"))
}

type SharedHttpsClient =
    Client<hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>, Full<Bytes>>;

pub struct KeylessAzureAdapter {
    token_cache: Arc<RwLock<BTreeMap<(String, AzureAuthMode), CachedToken>>>,
    refresh_lock: Arc<Mutex<()>>,
    pub(crate) http_client: SharedHttpsClient,
}

impl KeylessAzureAdapter {
    pub fn try_new(api_key: Option<&str>) -> Result<Self, &'static str> {
        if api_key.is_some_and(|k| !k.trim().is_empty()) {
            return Err("api_key prohibited: Azure AD Keyless Managed Identity only");
        }
        let mut http = hyper_util::client::legacy::connect::HttpConnector::new();
        http.enforce_http(false);
        http.set_connect_timeout(Some(Duration::from_secs(10))); // A blocked network drops the request without a word.
        let https = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        let http_client = Client::builder(TokioExecutor::new()).build(https);
        Ok(Self {
            token_cache: Arc::new(RwLock::new(BTreeMap::new())),
            refresh_lock: Arc::new(Mutex::new(())),
            http_client,
        })
    }

    /// Acquires a keyless Entra bearer token for `resource` under an explicit `AzureAuthMode`.
    /// Returns `(access_token, resolved_via_label)`.
    pub async fn acquire_bearer_token_for_mode(
        &self,
        resource: &str,
        mode: AzureAuthMode,
        delegated_bearer: Option<&str>,
        imds_override: Option<&str>,
    ) -> Result<(String, String), String> {
        if mode == AzureAuthMode::SignedInUser {
            if let Some(raw) = delegated_bearer.map(str::trim).filter(|s| !s.is_empty()) {
                let tok = raw
                    .strip_prefix("Bearer ")
                    .or_else(|| raw.strip_prefix("bearer "))
                    .unwrap_or(raw)
                    .trim();
                if tok.len() >= 20 && !tok.chars().any(char::is_whitespace) {
                    return Ok((tok.to_string(), String::from("delegated-bearer")));
                }
            }
        }
        let resource = scopes::resource_of_scope(resource);
        let cache_key = (resource.trim_end_matches('/').to_string(), mode);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(tok) = self.token_cache.read().await.get(&cache_key) {
            if tok.expires_at_epoch > now + 300 {
                let via = match mode {
                    AzureAuthMode::SignedInUser => "az-cli-signed-in-user",
                    AzureAuthMode::FdaiExecutionIdentity => "fdai-managed-identity",
                    AzureAuthMode::Auto => "cached-keyless-entra",
                };
                return Ok((tok.access_token.clone(), String::from(via)));
            }
        }
        let _guard = self.refresh_lock.lock().await;
        if let Some(tok) = self.token_cache.read().await.get(&cache_key) {
            if tok.expires_at_epoch > now + 300 {
                let via = match mode {
                    AzureAuthMode::SignedInUser => "az-cli-signed-in-user",
                    AzureAuthMode::FdaiExecutionIdentity => "fdai-managed-identity",
                    AzureAuthMode::Auto => "cached-keyless-entra",
                };
                return Ok((tok.access_token.clone(), String::from(via)));
            }
        }

        let (fetched, via) = match mode {
            AzureAuthMode::SignedInUser => {
                let tok = fetch_az_cli_token(resource).await?;
                (tok, String::from("az-cli-signed-in-user"))
            }
            AzureAuthMode::FdaiExecutionIdentity => {
                if let Some(wl) = try_workload_identity_token(resource).await? {
                    (wl, String::from("aks-workload-identity"))
                } else if let Some(aca) = try_aca_identity_endpoint_token(resource).await? {
                    (aca, String::from("azure-aca-managed-identity"))
                } else {
                    let imds_url = imds_override
                        .map(String::from)
                        .unwrap_or_else(|| build_default_imds_token_url(resource));
                    let tok = fetch_imds_token(&imds_url).await.map_err(|e| {
                        format!("FDAI Managed Identity / Workload Identity를 사용할 수 없습니다 ({e}). 로컬 개발 환경에서는 '로그인 사용자 권한'을 선택하세요.")
                    })?;
                    (tok, String::from("azure-imds-managed-identity"))
                }
            }
            AzureAuthMode::Auto => {
                let prefer_local_az_cli = imds_override.is_none()
                    && std::env::var("FDAI_RUNTIME_LOCAL_AZURE_CLI")
                        .ok()
                        .is_some_and(|v| {
                            let low = v.trim().to_ascii_lowercase();
                            matches!(low.as_str(), "1" | "true" | "yes" | "on")
                        });
                if let Some(wl) = try_workload_identity_token(resource).await? {
                    (wl, String::from("aks-workload-identity"))
                } else if let Some(aca) = try_aca_identity_endpoint_token(resource).await? {
                    (aca, String::from("azure-aca-managed-identity"))
                } else if prefer_local_az_cli {
                    let tok = fetch_az_cli_token(resource).await?;
                    (tok, String::from("az-cli-signed-in-user"))
                } else {
                    let imds_url = imds_override
                        .map(String::from)
                        .unwrap_or_else(|| build_default_imds_token_url(resource));
                    if let Ok(tok) = fetch_imds_token(&imds_url).await {
                        (tok, String::from("azure-imds-managed-identity"))
                    } else {
                        let tok = fetch_az_cli_token(resource).await?;
                        (tok, String::from("az-cli-signed-in-user"))
                    }
                }
            }
        };
        let access = fetched.access_token.clone();
        self.token_cache.write().await.insert(cache_key, fetched);
        Ok((access, via))
    }

    pub async fn acquire_bearer_token(
        &self,
        resource: &str,
        imds_override: Option<&str>,
    ) -> Result<String, String> {
        let (tok, _via) = self
            .acquire_bearer_token_for_mode(resource, AzureAuthMode::Auto, None, imds_override)
            .await?;
        Ok(tok)
    }

    pub async fn stream_chat_completions(
        &self,
        cfg: &AzureOpenAiConfig,
        user_prompt: &str,
    ) -> Result<Vec<String>, String> {
        self.stream_chat_completions_with_system(
            cfg,
            "You are the operational intelligence assistant. Respond concisely and factually.",
            user_prompt,
        )
        .await
    }

    /// Complete a chat turn and return real model name + token usage statistics from Azure OpenAI.
    /// When `json_mode` is true, requests strict JSON object output (`response_format: json_object`).
    pub async fn complete_chat_with_usage(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        user_prompt: &str,
        json_mode: bool,
    ) -> Result<ChatCompletionResult, String> {
        self.complete_chat_with_history_and_usage_capped(
            cfg,
            system_prompt,
            &[],
            user_prompt,
            json_mode,
            None,
            None,
        )
        .await
    }

    /// Bounded variant allowing callers (such as Pantheon Deliberation v2.0) to request a
    /// caller-specific completion token cap (`128..=2048`) without widening default `json_mode`
    /// caps for other T1 callers.
    pub async fn complete_chat_with_usage_capped(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        user_prompt: &str,
        json_mode: bool,
        max_tokens_override: u32,
    ) -> Result<ChatCompletionResult, String> {
        self.complete_chat_with_history_and_usage_capped(
            cfg,
            system_prompt,
            &[],
            user_prompt,
            json_mode,
            Some(max_tokens_override.clamp(128, 2048)),
            None,
        )
        .await
    }

    /// Multi-turn variant that includes bounded prior `user`/`assistant` turns in the Azure OpenAI
    /// `messages` array so follow-up questions preserve full conversational context.
    pub async fn complete_chat_with_history_and_usage(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        history: &[ChatHistoryMessage],
        user_prompt: &str,
        json_mode: bool,
    ) -> Result<ChatCompletionResult, String> {
        self.complete_chat_with_history_and_usage_capped(
            cfg,
            system_prompt,
            history,
            user_prompt,
            json_mode,
            None,
            None,
        )
        .await
    }

    /// Cache-preserving multi-turn variant with optional `prompt_cache_key` for Azure OpenAI
    /// prefix-cache affinity across concurrent benchmark workers.
    pub async fn complete_chat_with_history_usage_and_cache_key(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        history: &[ChatHistoryMessage],
        user_prompt: &str,
        json_mode: bool,
        prompt_cache_key: Option<&str>,
    ) -> Result<ChatCompletionResult, String> {
        self.complete_chat_with_history_and_usage_capped(
            cfg,
            system_prompt,
            history,
            user_prompt,
            json_mode,
            None,
            prompt_cache_key,
        )
        .await
    }

    /// Cache-preserving multi-turn variant with optional `prompt_cache_key` and caller-bounded
    /// `max_tokens_override` for Azure OpenAI prefix-cache affinity across Pantheon deliberations
    /// and multi-turn agent workflows.
    #[allow(clippy::too_many_arguments)]
    pub async fn complete_chat_with_history_usage_capped_and_cache_key(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        history: &[ChatHistoryMessage],
        user_prompt: &str,
        json_mode: bool,
        max_tokens_override: Option<u32>,
        prompt_cache_key: Option<&str>,
    ) -> Result<ChatCompletionResult, String> {
        self.complete_chat_with_history_and_usage_capped(
            cfg,
            system_prompt,
            history,
            user_prompt,
            json_mode,
            max_tokens_override,
            prompt_cache_key,
        )
        .await
    }

    /// True live-streaming multi-turn variant with `stream: true`, `stream_options.include_usage`,
    /// `prompt_cache_key`, and per-token delta callback so interactive console chat renders tokens
    /// immediately instead of blocking until full completion.
    pub async fn stream_chat_with_history_usage_and_cache_key(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        history: &[ChatHistoryMessage],
        user_prompt: &str,
        prompt_cache_key: Option<&str>,
        delta_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    ) -> Result<ChatCompletionResult, String> {
        let ep = cfg.endpoint.trim_end_matches('/');
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(ep) {
            return Err(String::from(
                "Azure OpenAI endpoint must use HTTPS (loopback HTTP allowed for tests only)",
            ));
        }
        let corr_id = prompt_cache_key
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>())
            .unwrap_or_else(|| derive_prompt_cache_key("chat", &cfg.deployment, user_prompt));
        let mut gov_lease = llm_governor::admit_adapter_call(
            "fdai-cloud-stream-adapter",
            corr_id,
            fdai_domain_core::llm_guardrails::LlmWorkloadProfile::InteractiveChat,
            &self.billed_model(cfg).await,
            system_prompt.len().saturating_add(user_prompt.len()),
            2_048,
        )
        .await?;
        let bearer = match self
            .acquire_bearer_token(
                "https://cognitiveservices.azure.com",
                cfg.token_endpoint_override.as_deref(),
            )
            .await
        {
            Ok(b) => b,
            Err(e) => {
                gov_lease.cancel_before_dispatch();
                return Err(e);
            }
        };
        gov_lease.mark_dispatched();
        let url = format!(
            "{ep}/openai/deployments/{}/chat/completions?api-version={}",
            cfg.deployment, cfg.api_version
        );
        let caps = model_compat::capabilities_for(&cfg.deployment);
        if !caps.supports_streaming {
            let res = self
                .complete_chat_with_history_usage_and_cache_key(
                    cfg,
                    system_prompt,
                    history,
                    user_prompt,
                    false,
                    prompt_cache_key,
                )
                .await?;
            if let Some(tx) = delta_tx {
                let _ = tx.send(res.text.clone());
            }
            return Ok(res);
        }
        let omit_temp = caps.omit_temperature || caps.uses_max_completion_tokens;
        let effective_cache_key: Option<String> = prompt_cache_key
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect())
            .or_else(|| {
                if system_prompt.trim().is_empty() {
                    None
                } else {
                    Some(derive_prompt_cache_key("sys", &cfg.deployment, system_prompt))
                }
            });
        let (max_hist_chars, max_hist_turns) = if prompt_cache_key.is_some() {
            (64_000_usize, 34_usize)
        } else {
            (28_000_usize, 24_usize)
        };
        let configured_effort: Option<&'static str> = if caps.supports_reasoning_effort {
            llm_governor::current_reasoning_effort_override().or_else(|| {
                fdai_contracts::runtime_settings::var("FDAI_AZURE_REASONING_EFFORT")
                    .ok()
                    .and_then(|raw| llm_governor::normalize_reasoning_effort(&raw))
            })
        } else {
            None
        };
        let high_effort = matches!(configured_effort, Some("high" | "xhigh"));
        let low_latency_effort = matches!(configured_effort, Some("none" | "minimal"));
        let token_cap: u32 = if omit_temp {
            if high_effort {
                12_288
            } else if configured_effort == Some("medium") {
                // The thinking counts too: with 4,096 an answer was cut in the middle of its table.
                8_192
            } else if low_latency_effort {
                3_072
            } else {
                4096
            }
        } else {
            2048
        };
        let mut messages: Vec<serde_json::Value> =
            Vec::with_capacity(history.len().min(max_hist_turns) + 2);
        messages.push(serde_json::json!({"role": "system", "content": system_prompt}));
        let mut selected_hist: Vec<(&'static str, String)> = Vec::new();
        let mut hist_chars: usize = 0;
        for (idx, msg) in history.iter().take(max_hist_turns).enumerate() {
            let role = match msg.role.trim().to_ascii_lowercase().as_str() {
                "assistant" => "assistant",
                "user" => "user",
                _ => continue,
            };
            let per_msg_cap = if idx == 0 { 32_000 } else { 3_000 };
            let content: String = msg.content.trim().chars().take(per_msg_cap).collect();
            if content.is_empty() {
                continue;
            }
            let clen = content.chars().count();
            if hist_chars.saturating_add(clen) > max_hist_chars {
                break;
            }
            hist_chars = hist_chars.saturating_add(clen);
            selected_hist.push((role, content));
        }
        for (role, content) in selected_hist {
            messages.push(serde_json::json!({"role": role, "content": content}));
        }
        messages.push(serde_json::json!({"role": "user", "content": user_prompt}));
        let mut payload = serde_json::json!({ "messages": messages });
        let _applied = model_compat::apply_capabilities_to_payload(
            &cfg.deployment,
            &mut payload,
            &model_compat::PayloadCapOptions {
                token_cap,
                temperature: 0.15,
                json_mode: false,
                want_stream: true,
                requested_effort: configured_effort,
                prompt_cache_key: effective_cache_key.as_deref(),
            },
        );
        let req_timeout_s = if high_effort { 120 } else if omit_temp { 60 } else { 30 };
        let open_stream = |body_str: String| {
            let url = url.clone();
            let bearer = bearer.clone();
            let http = self.http_client.clone();
            async move {
                let req = Request::builder()
                    .method(Method::POST)
                    .uri(&url)
                    .header("Authorization", format!("Bearer {bearer}"))
                    .header("Content-Type", "application/json")
                    .header("Accept", "text/event-stream, application/json")
                    .body(Full::new(Bytes::from(body_str)))
                    .map_err(|e| e.to_string())?;
                let resp = tokio::time::timeout(
                    Duration::from_secs(req_timeout_s),
                    http.request(req),
                )
                .await
                .map_err(|_| String::from("Azure OpenAI stream request timed out"))?
                .map_err(|e| format!("Azure OpenAI HTTP error: {e}"))?;
                Ok::<hyper::Response<hyper::body::Incoming>, String>(resp)
            }
        };

        let req_started = std::time::Instant::now();
        let mut resp = match open_stream(payload.to_string()).await {
            Ok(r) => r,
            Err(e) => {
                let now_s = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                model_routing_policy::record_passive_outcome(&cfg.deployment, 0, None, now_s);
                return Err(e);
            }
        };

        // Handle 400 parameter rejections cleanly via per-deployment adaptive capability cache.
        for _ in 0..4 {
            let status = resp.status();
            if status.is_success() || status.as_u16() != 400 {
                break;
            }
            let err_bytes = resp
                .into_body()
                .collect()
                .await
                .map_err(|e| format!("Azure OpenAI error body read failed: {e}"))?
                .to_bytes();
            let err_text = String::from_utf8_lossy(&err_bytes).into_owned();
            let (mutated, stripped_ck) = model_compat::adapt_payload_on_400(
                &cfg.deployment,
                &mut payload,
                400,
                &err_text,
                token_cap,
            );
            if stripped_ck {
                CLOUD_PC_FALLBACK_STRIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if !mutated {
                let elapsed_ms = req_started.elapsed().as_millis() as u64;
                let now_s = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                model_routing_policy::record_passive_outcome(&cfg.deployment, 400, Some(elapsed_ms), now_s);
                let preview = error_preview(&err_text);
                return Err(format!("Azure OpenAI returned HTTP 400: {preview}"));
            }
            resp = open_stream(payload.to_string()).await?;
        }

        let status = resp.status();
        let retry_after_ms = resp
            .headers()
            .get("retry-after-ms")
            .or_else(|| resp.headers().get("x-ms-retry-after-ms"))
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .or_else(|| {
                resp.headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .map(|sec| sec.saturating_mul(1000))
            });
        if !status.is_success() {
            let err_bytes = resp
                .into_body()
                .collect()
                .await
                .map_err(|e| format!("Azure OpenAI error body read failed: {e}"))?
                .to_bytes();
            let err_text = String::from_utf8_lossy(&err_bytes).into_owned();
            let elapsed_ms = req_started.elapsed().as_millis() as u64;
            let now_s = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            model_routing_policy::record_passive_outcome(
                &cfg.deployment,
                status.as_u16(),
                Some(elapsed_ms),
                now_s,
            );
            let preview = error_preview(&err_text);
            let ra_tag = retry_after_ms
                .map(|ms| format!(" [retry-after-ms={ms}]"))
                .unwrap_or_default();
            return Err(format!(
                "Azure OpenAI returned HTTP {}{ra_tag}: {preview}",
                status.as_u16()
            ));
        }

        let mut acc = tokio::time::timeout(
            Duration::from_secs(req_timeout_s),
            llm_governor::read_sse_stream_live(
                resp.into_body(),
                MAX_HTTP_RESPONSE_BYTES,
                extract_cached_tokens_from_usage,
                delta_tx.as_ref(),
            ),
        )
        .await
        .map_err(|_| String::from("Azure OpenAI stream timed out"))??;

        let elapsed_ms = req_started.elapsed().as_millis() as u64;
        let ttft_ms = acc
            .first_delta_at
            .map(|t| t.saturating_duration_since(req_started).as_millis() as u64);
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let effective_total_ms = model_routing_policy::normalize_streaming_passive_total_ms(
            elapsed_ms,
            ttft_ms,
            acc.completion_tokens,
            acc.text.chars().count(),
        );
        model_routing_policy::record_passive_outcome_with_ttft(
            &cfg.deployment,
            status.as_u16(),
            Some(effective_total_ms),
            ttft_ms,
            now_s,
        );
        if acc.text.trim().is_empty() {
            return Err(String::from("Azure OpenAI stream returned empty completion"));
        }
        if acc.cut_short || acc.aborted_degenerate {
            let note = llm_governor::cut_short_note(&acc.text);
            acc.text.push_str(note);
            if let Some(tx) = &delta_tx {
                let _ = tx.send(note.to_string());
            }
        }
        record_cloud_prompt_cache_usage(acc.prompt_tokens, acc.cached_tokens);
        let total_tokens = acc
            .total_tokens
            .or_else(|| acc.prompt_tokens.zip(acc.completion_tokens).map(|(p, c)| p.saturating_add(c)));
        gov_lease.answered_by(acc.model.as_deref());
        gov_lease.finish_with_usage(acc.prompt_tokens, acc.completion_tokens, acc.reasoning_tokens, acc.text.len(), true);
        Ok(ChatCompletionResult {
            text: acc.text,
            model: acc.model.unwrap_or_else(|| cfg.deployment.clone()),
            prompt_tokens: acc.prompt_tokens,
            completion_tokens: acc.completion_tokens,
            cached_tokens: acc.cached_tokens,
            reasoning_tokens: acc.reasoning_tokens,
            total_tokens,
            effective_reasoning_effort: model_compat::payload_effective_reasoning_effort(&payload),
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_chat_with_history_and_usage_capped(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        history: &[ChatHistoryMessage],
        user_prompt: &str,
        json_mode: bool,
        max_tokens_override: Option<u32>,
        prompt_cache_key: Option<&str>,
    ) -> Result<ChatCompletionResult, String> {
        let ep = cfg.endpoint.trim_end_matches('/');
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(ep) {
            return Err(String::from(
                "Azure OpenAI endpoint must use HTTPS (loopback HTTP allowed for tests only)",
            ));
        }
        let corr_id = prompt_cache_key.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
            .unwrap_or_else(|| derive_prompt_cache_key("chat", &cfg.deployment, user_prompt));
        let mut gov_lease = llm_governor::admit_adapter_call(
            "fdai-cloud-adapter", corr_id, fdai_domain_core::llm_guardrails::LlmWorkloadProfile::InteractiveChat,
            &self.billed_model(cfg).await, system_prompt.len().saturating_add(user_prompt.len()), max_tokens_override.unwrap_or(2_048),
        ).await?;
        let bearer = match self.acquire_bearer_token("https://cognitiveservices.azure.com", cfg.token_endpoint_override.as_deref()).await {
            Ok(b) => b,
            Err(e) => { gov_lease.cancel_before_dispatch(); return Err(e); }
        };
        gov_lease.mark_dispatched();
        let url = format!("{ep}/openai/deployments/{}/chat/completions?api-version={}", cfg.deployment, cfg.api_version);
        let caps = model_compat::capabilities_for(&cfg.deployment);
        let omit_temp = caps.omit_temperature || caps.uses_max_completion_tokens;
        // Derive a deterministic prompt_cache_key automatically when caller omits one so every
        // FDAI agent & chat path benefits from Azure OpenAI prefix-cache replica affinity.
        let effective_cache_key: Option<String> = prompt_cache_key
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect())
            .or_else(|| {
                if system_prompt.trim().is_empty() {
                    None
                } else {
                    Some(derive_prompt_cache_key("sys", &cfg.deployment, system_prompt))
                }
            });
        // Always preserve front-prefix history order (append-only) so turn N+1 reuses 100% of
        // turns 0..N in Azure OpenAI prompt cache without sliding-window prefix shifts.
        let (max_hist_chars, max_hist_turns) = if prompt_cache_key.is_some() {
            (64_000_usize, 34_usize)
        } else {
            (28_000_usize, 24_usize)
        };
        let configured_effort: Option<&'static str> = if caps.supports_reasoning_effort {
            llm_governor::current_reasoning_effort_override().or_else(|| {
                fdai_contracts::runtime_settings::var("FDAI_AZURE_REASONING_EFFORT")
                    .ok()
                    .and_then(|raw| llm_governor::normalize_reasoning_effort(&raw))
            })
        } else {
            None
        };
        let high_effort = matches!(configured_effort, Some("high" | "xhigh"));
        let default_cap: u32 = if omit_temp {
            if high_effort { 12_288 } else if configured_effort == Some("medium") { 8_192 } else { 4096 }
        } else if json_mode {
            1024
        } else {
            2048
        };
        let max_cap_ceiling: u32 = if high_effort { 16_384 } else { 8192 };
        let token_cap: u32 = max_tokens_override
            .map(|v| {
                if high_effort {
                    v.max(12_288).clamp(128, max_cap_ceiling)
                } else {
                    v.clamp(128, max_cap_ceiling)
                }
            })
            .unwrap_or(default_cap);
        let mut messages: Vec<serde_json::Value> = Vec::with_capacity(history.len().min(max_hist_turns) + 2);
        messages.push(serde_json::json!({"role": "system", "content": system_prompt}));
        let mut selected_hist: Vec<(&'static str, String)> = Vec::new();
        let mut hist_chars: usize = 0;
        for (idx, msg) in history.iter().take(max_hist_turns).enumerate() {
            let role = match msg.role.trim().to_ascii_lowercase().as_str() {
                "assistant" => "assistant",
                "user" => "user",
                _ => continue,
            };
            let per_msg_cap = if idx == 0 { 32_000 } else { 3_000 };
            let content: String = msg.content.trim().chars().take(per_msg_cap).collect();
            if content.is_empty() {
                continue;
            }
            let clen = content.chars().count();
            if hist_chars.saturating_add(clen) > max_hist_chars {
                break;
            }
            hist_chars = hist_chars.saturating_add(clen);
            selected_hist.push((role, content));
        }
        for (role, content) in selected_hist {
            messages.push(serde_json::json!({"role": role, "content": content}));
        }
        messages.push(serde_json::json!({"role": "user", "content": image_input::user_content(user_prompt)}));
        let mut payload = serde_json::json!({ "messages": messages });
        let _applied = model_compat::apply_capabilities_to_payload(
            &cfg.deployment,
            &mut payload,
            &model_compat::PayloadCapOptions {
                token_cap,
                temperature: if json_mode { 0.0 } else { 0.15 },
                json_mode,
                want_stream: false,
                requested_effort: configured_effort,
                prompt_cache_key: effective_cache_key.as_deref(),
            },
        );
        let req_timeout_s = if high_effort {
            120
        } else if omit_temp {
            60
        } else {
            30
        };
        let send_once = |body_str: String| {
            let url = url.clone();
            let bearer = bearer.clone();
            let http = self.http_client.clone();
            async move {
                let req = Request::builder()
                    .method(Method::POST)
                    .uri(&url)
                    .header("Authorization", format!("Bearer {bearer}"))
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(body_str)))
                    .map_err(|e| e.to_string())?;
                let resp = tokio::time::timeout(Duration::from_secs(req_timeout_s), http.request(req))
                    .await
                    .map_err(|_| String::from("Azure OpenAI request timed out"))?
                    .map_err(|e| format!("Azure OpenAI HTTP error: {e}"))?;
                let status = resp.status();
                let retry_after_ms = resp
                    .headers()
                    .get("retry-after-ms")
                    .or_else(|| resp.headers().get("x-ms-retry-after-ms"))
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .or_else(|| {
                        resp.headers()
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.trim().parse::<u64>().ok())
                            .map(|sec| sec.saturating_mul(1000))
                    });
                let body = Limited::new(resp.into_body(), MAX_HTTP_RESPONSE_BYTES)
                    .collect()
                    .await
                    .map_err(|_| String::from("Azure OpenAI response body exceeded 4 MiB cap"))?
                    .to_bytes();
                Ok::<(StatusCode, String, Option<u64>), String>((
                    status,
                    String::from_utf8_lossy(&body).into_owned(),
                    retry_after_ms,
                ))
            }
        };
        let req_started = std::time::Instant::now();
        let (mut status, mut text, mut retry_after_ms) = match send_once(payload.to_string()).await {
            Ok(v) => v,
            Err(e) => {
                let now_s = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                model_routing_policy::record_passive_outcome(&cfg.deployment, 0, None, now_s);
                return Err(e);
            }
        };
        for _ in 0..4 {
            if status.is_success() || status.as_u16() != 400 {
                break;
            }
            let (mutated, stripped_ck) = model_compat::adapt_payload_on_400(
                &cfg.deployment,
                &mut payload,
                400,
                &text,
                token_cap,
            );
            if stripped_ck {
                CLOUD_PC_FALLBACK_STRIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if !mutated {
                break;
            }
            let retried = send_once(payload.to_string()).await?;
            status = retried.0;
            text = retried.1;
            retry_after_ms = retried.2;
        }
        let elapsed_ms = req_started.elapsed().as_millis() as u64;
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        model_routing_policy::record_passive_outcome(
            &cfg.deployment,
            status.as_u16(),
            Some(elapsed_ms),
            now_s,
        );
        if !status.is_success() {
            let preview = error_preview(&text);
            let ra_tag = retry_after_ms
                .map(|ms| format!(" [retry-after-ms={ms}]"))
                .unwrap_or_default();
            return Err(format!(
                "Azure OpenAI returned HTTP {}{ra_tag}: {preview}",
                status.as_u16()
            ));
        }
        let mut v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("Azure OpenAI invalid JSON response: {e}"))?;
        let mut content = v
            .pointer("/choices/0/message/content")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string();
        if content.trim().is_empty() && omit_temp {
            // Reasoning models can exhaust `max_completion_tokens` solely on hidden reasoning tokens
            // (`finish_reason == "length"`, `content == ""`). Retry once with 2x token cap and
            // `reasoning_effort = "low"` so visible JSON/patch output is emitted cleanly.
            let expanded_cap = token_cap.saturating_mul(2).clamp(4096, 16_384);
            let fallback_effort = if high_effort { "medium" } else { "low" };
            if let Some(obj) = payload.as_object_mut() {
                obj.insert(
                    String::from("max_completion_tokens"),
                    serde_json::json!(expanded_cap),
                );
                obj.insert(
                    String::from("reasoning_effort"),
                    serde_json::json!(fallback_effort),
                );
            }
            if let Ok((r_status, r_text, _)) = send_once(payload.to_string()).await {
                let (final_status, final_text) = if r_status.as_u16() == 400
                    && r_text.to_ascii_lowercase().contains("reasoning_effort")
                {
                    if let Some(obj) = payload.as_object_mut() {
                        obj.remove("reasoning_effort");
                    }
                    send_once(payload.to_string())
                        .await
                        .map(|(s, t, _)| (s, t))
                        .unwrap_or((r_status, r_text))
                } else {
                    (r_status, r_text)
                };
                if final_status.is_success() {
                    if let Ok(rv) = serde_json::from_str::<serde_json::Value>(&final_text) {
                        let rc = rv
                            .pointer("/choices/0/message/content")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !rc.trim().is_empty() {
                            v = rv;
                            content = rc;
                        }
                    }
                }
            }
        }
        if content.trim().is_empty() {
            let finish_reason = v
                .pointer("/choices/0/finish_reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            let rtok = v
                .pointer("/usage/completion_tokens_details/reasoning_tokens")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            return Err(format!(
                "Azure OpenAI returned empty completion (finish_reason={finish_reason}, reasoning_tokens={rtok})"
            ));
        }
        let model = v
            .get("model")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| cfg.deployment.clone());
        let prompt_tokens = v
            .pointer("/usage/prompt_tokens")
            .and_then(serde_json::Value::as_u64);
        let completion_tokens = v
            .pointer("/usage/completion_tokens")
            .and_then(serde_json::Value::as_u64);
        let cached_tokens = extract_cached_tokens_from_usage(&v);
        record_cloud_prompt_cache_usage(prompt_tokens, cached_tokens);
        let reasoning_tokens = v
            .pointer("/usage/completion_tokens_details/reasoning_tokens")
            .and_then(serde_json::Value::as_u64);
        let total_tokens = v.pointer("/usage/total_tokens").and_then(serde_json::Value::as_u64)
            .or_else(|| prompt_tokens.zip(completion_tokens).map(|(p, c)| p.saturating_add(c)));
        gov_lease.answered_by(v.get("model").and_then(serde_json::Value::as_str));
        gov_lease.finish_with_usage(prompt_tokens, completion_tokens, reasoning_tokens, content.len(), true);
        Ok(ChatCompletionResult {
            text: content,
            model,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            reasoning_tokens,
            total_tokens,
            effective_reasoning_effort: model_compat::payload_effective_reasoning_effort(&payload),
        })
    }

    /// Keyless OpenAI-compatible Chat Completions passthrough for benchmark harnesses
    /// (supports `tools`, `tool_choice`, `response_format`, and multi-turn messages while
    /// normalizing GPT-5 / o-series parameters like `temperature` and `max_completion_tokens`).
    pub async fn complete_raw_openai_chat_json(
        &self,
        cfg: &AzureOpenAiConfig,
        mut payload: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let ep = cfg.endpoint.trim_end_matches('/');
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(ep) {
            return Err(String::from(
                "Azure OpenAI endpoint must use HTTPS (loopback HTTP allowed for tests only)",
            ));
        }
        let dep_lc = cfg.deployment.to_ascii_lowercase();
        let clamped_cap = llm_governor::clamp_raw_openai_payload(&mut payload, fdai_domain_core::llm_guardrails::LlmTier::from_model_or_profile(&dep_lc));
        let raw_payload_str = payload.to_string();
        let mut raw_lease = llm_governor::admit_adapter_call(
            "fdai-raw-passthrough", derive_prompt_cache_key("raw", &cfg.deployment, &raw_payload_str),
            fdai_domain_core::llm_guardrails::LlmWorkloadProfile::BenchmarkLab, &self.billed_model(cfg).await, raw_payload_str.len(), clamped_cap,
        ).await?;
        let bearer = match self.acquire_bearer_token("https://cognitiveservices.azure.com", cfg.token_endpoint_override.as_deref()).await {
            Ok(b) => b,
            Err(e) => { raw_lease.cancel_before_dispatch(); return Err(e); }
        };
        raw_lease.mark_dispatched();
        let url = format!("{ep}/openai/deployments/{}/chat/completions?api-version={}", cfg.deployment, cfg.api_version);
        let caps = model_compat::capabilities_for(&cfg.deployment);
        let is_reasoning_or_gpt5 = caps.omit_temperature || caps.uses_max_completion_tokens;
        canonicalize_tools_for_cache(&mut payload);
        if !caps.supports_system_role {
            model_compat::fold_system_messages_into_user(&mut payload);
        }
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(String::from("stream"), serde_json::json!(false));
            if deployment_supports_prompt_cache_key(&cfg.deployment) {
                if !obj.contains_key("prompt_cache_key") {
                    let sys_seed = obj
                        .get("messages")
                        .and_then(serde_json::Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(|m| m.get("content"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    if !sys_seed.trim().is_empty() {
                        let ck = derive_prompt_cache_key("raw", &cfg.deployment, sys_seed);
                        obj.insert(String::from("prompt_cache_key"), serde_json::json!(ck));
                    }
                }
            } else {
                obj.remove("prompt_cache_key");
            }
            let raw_effort: Option<&'static str> = if caps.supports_reasoning_effort {
                llm_governor::current_reasoning_effort_override().or_else(|| {
                    fdai_contracts::runtime_settings::var("FDAI_AZURE_REASONING_EFFORT")
                        .ok()
                        .and_then(|raw| llm_governor::normalize_reasoning_effort(&raw))
                })
            } else {
                None
            };
            if is_reasoning_or_gpt5 {
                obj.remove("temperature");
                obj.remove("top_p");
                if let Some(mt) = obj.remove("max_tokens") {
                    if !obj.contains_key("max_completion_tokens") {
                        obj.insert(String::from("max_completion_tokens"), mt);
                    }
                }
                if let Some(effort) = raw_effort {
                    let eff = if effort == "minimal" {
                        if caps.prefers_none_over_minimal {
                            "none"
                        } else if !caps.supports_minimal_effort {
                            "low"
                        } else {
                            "minimal"
                        }
                    } else {
                        effort
                    };
                    if !obj.contains_key("reasoning_effort") {
                        obj.insert(String::from("reasoning_effort"), serde_json::json!(eff));
                    }
                    if matches!(eff, "high" | "xhigh") {
                        let cur = obj
                            .get("max_completion_tokens")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0);
                        if cur < 12_288 {
                            obj.insert(
                                String::from("max_completion_tokens"),
                                serde_json::json!(12_288_u64),
                            );
                        }
                    }
                }
            } else if !caps.supports_reasoning_effort {
                obj.remove("reasoning_effort");
            }
        }
        let raw_timeout_s = if matches!(
            payload.get("reasoning_effort").and_then(serde_json::Value::as_str),
            Some("high" | "xhigh")
        ) {
            120
        } else {
            90
        };
        let send_raw = |body_str: String| {
            let url = url.clone();
            let bearer = bearer.clone();
            let http = self.http_client.clone();
            async move {
                let req = Request::builder()
                    .method(Method::POST)
                    .uri(&url)
                    .header("Authorization", format!("Bearer {bearer}"))
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(body_str)))
                    .map_err(|e| e.to_string())?;
                let resp = tokio::time::timeout(Duration::from_secs(raw_timeout_s), http.request(req))
                    .await
                    .map_err(|_| String::from("Azure OpenAI request timed out"))?
                    .map_err(|e| format!("Azure OpenAI HTTP error: {e}"))?;
                let status = resp.status();
                let body = Limited::new(resp.into_body(), MAX_HTTP_RESPONSE_BYTES)
                    .collect()
                    .await
                    .map_err(|_| String::from("Azure OpenAI response body exceeded 4 MiB cap"))?
                    .to_bytes();
                Ok::<(StatusCode, String), String>((status, String::from_utf8_lossy(&body).into_owned()))
            }
        };
        let raw_started = std::time::Instant::now();
        let (mut status, mut text) = match send_raw(payload.to_string()).await {
            Ok(v) => v,
            Err(e) => {
                model_routing_policy::record_passive_outcome(&cfg.deployment, 0, None, SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
                raw_lease.finish_with_usage(None, None, None, 0, false);
                return Err(e);
            }
        };
        for _ in 0..4 {
            if status.is_success() || status.as_u16() != 400 {
                break;
            }
            let (mutated, stripped_ck) = model_compat::adapt_payload_on_400(
                &cfg.deployment,
                &mut payload,
                400,
                &text,
                clamped_cap,
            );
            if stripped_ck {
                CLOUD_PC_FALLBACK_STRIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if !mutated {
                break;
            }
            (status, text) = send_raw(payload.to_string()).await?;
        }
        model_routing_policy::record_passive_outcome(&cfg.deployment, status.as_u16(), Some(raw_started.elapsed().as_millis() as u64), SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
        if !status.is_success() {
            raw_lease.finish_with_usage(None, None, None, text.len(), false);
            let preview = error_preview(&text);
            return Err(format!("Azure OpenAI returned HTTP {}: {preview}", status.as_u16()));
        }
        let parsed: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Azure OpenAI invalid JSON response: {e}"))?;
        let pt = parsed.pointer("/usage/prompt_tokens").and_then(serde_json::Value::as_u64);
        let ct = extract_cached_tokens_from_usage(&parsed);
        record_cloud_prompt_cache_usage(pt, ct);
        raw_lease.answered_by(parsed.get("model").and_then(serde_json::Value::as_str));
        raw_lease.finish_with_usage(pt, parsed.pointer("/usage/completion_tokens").and_then(serde_json::Value::as_u64), parsed.pointer("/usage/completion_tokens_details/reasoning_tokens").and_then(serde_json::Value::as_u64), text.len(), true);
        Ok(parsed)
    }

    pub async fn stream_chat_completions_with_system(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<Vec<String>, String> {
        let ep = cfg.endpoint.trim_end_matches('/');
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(ep) {
            return Err(String::from("Azure OpenAI endpoint must use HTTPS (loopback HTTP allowed for tests only)"));
        }
        let dep_lc = cfg.deployment.to_ascii_lowercase();
        let stream_cap: u32 = if fdai_domain_core::llm_guardrails::LlmTier::from_model_or_profile(&dep_lc) == fdai_domain_core::llm_guardrails::LlmTier::T2Reasoning { 4_096 } else { 2_048 };
        let mut stream_lease = llm_governor::admit_adapter_call(
            "fdai-stream-adapter", derive_prompt_cache_key("stream", &cfg.deployment, user_prompt),
            fdai_domain_core::llm_guardrails::LlmWorkloadProfile::InteractiveChat, &self.billed_model(cfg).await,
            system_prompt.len().saturating_add(user_prompt.len()), stream_cap,
        ).await?;
        let bearer = match self.acquire_bearer_token("https://cognitiveservices.azure.com", cfg.token_endpoint_override.as_deref()).await {
            Ok(b) => b,
            Err(e) => { stream_lease.cancel_before_dispatch(); return Err(e); }
        };
        stream_lease.mark_dispatched();
        let url = format!("{ep}/openai/deployments/{}/chat/completions?api-version={}", cfg.deployment, cfg.api_version);
        let stream_ck = if !system_prompt.trim().is_empty() {
            Some(derive_prompt_cache_key("stream", &cfg.deployment, system_prompt))
        } else {
            None
        };
        let mut payload = serde_json::json!({
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt}
            ]
        });
        let _applied = model_compat::apply_capabilities_to_payload(
            &cfg.deployment,
            &mut payload,
            &model_compat::PayloadCapOptions {
                token_cap: stream_cap,
                temperature: 0.2,
                json_mode: false,
                want_stream: true,
                requested_effort: None,
                prompt_cache_key: stream_ck.as_deref(),
            },
        );
        let send_stream = |body_str: String| {
            let (url, bearer, http) = (url.clone(), bearer.clone(), self.http_client.clone());
            async move {
                let req = Request::builder().method(Method::POST).uri(&url).header("Authorization", format!("Bearer {bearer}")).header("Content-Type", "application/json").body(Full::new(Bytes::from(body_str))).map_err(|e| e.to_string())?;
                let resp = tokio::time::timeout(Duration::from_secs(30), http.request(req)).await.map_err(|_| String::from("Azure OpenAI request timed out"))?.map_err(|e| format!("Azure OpenAI HTTP error: {e}"))?;
                let status = resp.status();
                let (text, _aborted) = tokio::time::timeout(Duration::from_secs(30), llm_governor::read_sse_body_with_midstream_guard(resp.into_body(), MAX_HTTP_RESPONSE_BYTES)).await.map_err(|_| String::from("Azure OpenAI stream timed out"))??;
                Ok::<(StatusCode, String), String>((status, text))
            }
        };
        let stream_started = std::time::Instant::now();
        let (mut status, mut text) = match send_stream(payload.to_string()).await {
            Ok(v) => v,
            Err(e) => {
                let now_s = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                model_routing_policy::record_passive_outcome(&cfg.deployment, 0, None, now_s);
                return Err(e);
            }
        };
        for _ in 0..4 {
            if status.is_success() || status.as_u16() != 400 {
                break;
            }
            let (mutated, stripped_ck) = model_compat::adapt_payload_on_400(
                &cfg.deployment,
                &mut payload,
                400,
                &text,
                stream_cap,
            );
            if stripped_ck {
                CLOUD_PC_FALLBACK_STRIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if !mutated {
                break;
            }
            let retried = send_stream(payload.to_string()).await?;
            status = retried.0;
            text = retried.1;
        }
        let stream_elapsed_ms = stream_started.elapsed().as_millis() as u64;
        let stream_now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        model_routing_policy::record_passive_outcome(
            &cfg.deployment,
            status.as_u16(),
            Some(stream_elapsed_ms),
            stream_now_s,
        );
        if !status.is_success() {
            let preview = error_preview(&text);
            return Err(format!("Azure OpenAI returned HTTP {}: {preview}", status.as_u16()));
        }
        Ok(llm_governor::parse_sse_chunks_and_settle(&text, stream_lease, record_cloud_prompt_cache_usage, extract_cached_tokens_from_usage))
    }
}

fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Resolve the User-Assigned Managed Identity `client_id` from standard Azure/FDAI env vars.
/// Azure Container Apps Terraform (`infra/services/core-control-plane`) injects `FDAI_MI_CLIENT_ID`
/// alongside multiple UAMI bindings, so honoring it prevents HTTP 400 ambiguous-identity errors.
fn resolve_managed_identity_client_id_from(
    azure_client_id: Option<&str>,
    fdai_azure_client_id: Option<&str>,
    fdai_mi_client_id: Option<&str>,
) -> Option<String> {
    [azure_client_id, fdai_azure_client_id, fdai_mi_client_id]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(String::from)
}

fn resolve_managed_identity_client_id() -> Option<String> {
    let az = std::env::var("AZURE_CLIENT_ID").ok();
    let fdai_az = std::env::var("FDAI_AZURE_CLIENT_ID").ok();
    let fdai_mi = std::env::var("FDAI_MI_CLIENT_ID").ok();
    resolve_managed_identity_client_id_from(az.as_deref(), fdai_az.as_deref(), fdai_mi.as_deref())
}

fn build_default_imds_token_url(resource: &str) -> String {
    let mut url = format!(
        "http://169.254.169.254/metadata/identity/oauth2/token?api-version=2018-02-01&resource={}",
        form_encode(resource)
    );
    if let Some(cid) = resolve_managed_identity_client_id() {
        url.push_str("&client_id=");
        url.push_str(&form_encode(&cid));
    }
    url
}

async fn try_workload_identity_token(resource: &str) -> Result<Option<CachedToken>, String> {
    try_workload_identity_token_for_client_id(resource, None).await
}

pub(crate) async fn try_workload_identity_token_for_client_id(
    resource: &str,
    client_id_override: Option<&str>,
) -> Result<Option<CachedToken>, String> {
    let Ok(token_file) = std::env::var("AZURE_FEDERATED_TOKEN_FILE") else {
        return Ok(None);
    };
    let Some(client_id) = client_id_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(resolve_managed_identity_client_id)
    else {
        return Ok(None);
    };
    let Ok(tenant_id) = std::env::var("AZURE_TENANT_ID") else {
        return Ok(None);
    };
    if token_file.trim().is_empty() || client_id.trim().is_empty() || tenant_id.trim().is_empty() {
        return Ok(None);
    }
    let assertion = tokio::fs::read_to_string(token_file.trim())
        .await
        .map_err(|e| format!("failed to read AZURE_FEDERATED_TOKEN_FILE: {e}"))?;
    let authority = std::env::var("AZURE_AUTHORITY_HOST")
        .ok()
        .filter(|s| fdai_contracts::loopback::is_https_or_loopback_http_url(s))
        .unwrap_or_else(|| String::from("https://login.microsoftonline.com"));
    let url = format!("{}/{}/oauth2/v2.0/token", authority.trim_end_matches('/'), tenant_id.trim());
    let scope = format!("{}/.default", resource.trim_end_matches('/'));
    let form = format!(
        "client_id={}&scope={}&grant_type=client_credentials&client_assertion_type={}&client_assertion={}",
        form_encode(client_id.trim()),
        form_encode(&scope),
        form_encode("urn:ietf:params:oauth:client-assertion-type:jwt-bearer"),
        form_encode(assertion.trim()),
    );
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let req = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(Full::new(Bytes::from(form)))
        .map_err(|e| e.to_string())?;
    let resp = tokio::time::timeout(Duration::from_secs(10), client.request(req))
        .await
        .map_err(|_| String::from("Workload Identity OIDC timeout"))?
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Workload Identity OIDC returned HTTP {}", resp.status().as_u16()));
    }
    let bytes = Limited::new(resp.into_body(), MAX_TOKEN_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|_| String::from("Workload Identity response exceeded 64 KiB cap"))?
        .to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let access_token = json
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| String::from("Workload Identity missing access_token"))?
        .to_string();
    let expires_in = json.get("expires_in").and_then(serde_json::Value::as_u64).unwrap_or(1800);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Ok(Some(CachedToken { access_token, expires_at_epoch: now + expires_in }))
}

/// Azure Container Apps / Azure App Service Managed Identity (`IDENTITY_ENDPOINT` + `IDENTITY_HEADER`).
async fn try_aca_identity_endpoint_token(resource: &str) -> Result<Option<CachedToken>, String> {
    try_aca_identity_endpoint_token_for_client_id(resource, None).await
}

pub(crate) async fn try_aca_identity_endpoint_token_for_client_id(
    resource: &str,
    client_id_override: Option<&str>,
) -> Result<Option<CachedToken>, String> {
    let Ok(endpoint) = std::env::var("IDENTITY_ENDPOINT") else {
        return Ok(None);
    };
    let Ok(identity_header) = std::env::var("IDENTITY_HEADER") else {
        return Ok(None);
    };
    let ep = endpoint.trim();
    let hdr = identity_header.trim();
    if ep.is_empty() || hdr.is_empty() {
        return Ok(None);
    }
    let client_id = client_id_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(resolve_managed_identity_client_id);
    let sep = if ep.contains('?') { '&' } else { '?' };
    let mut url = format!(
        "{ep}{sep}api-version=2019-08-01&resource={}",
        form_encode(resource)
    );
    if let Some(cid) = client_id {
        url.push_str("&client_id=");
        url.push_str(&form_encode(&cid));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let req = Request::builder()
        .method(Method::GET)
        .uri(&url)
        .header("X-IDENTITY-HEADER", hdr)
        .header("Metadata", "true")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let resp = tokio::time::timeout(Duration::from_secs(5), client.request(req))
        .await
        .map_err(|_| String::from("ACA IDENTITY_ENDPOINT timeout"))?
        .map_err(|e| format!("ACA IDENTITY_ENDPOINT request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("ACA IDENTITY_ENDPOINT status {}", resp.status().as_u16()));
    }
    let bytes = Limited::new(resp.into_body(), MAX_TOKEN_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|_| String::from("ACA IDENTITY_ENDPOINT response exceeded 64 KiB cap"))?
        .to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let token = json
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| String::from("ACA IDENTITY_ENDPOINT missing access_token"))?
        .to_string();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let expires_at_epoch = json
        .get("expires_on")
        .and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()))
        .unwrap_or(now + 1800);
    Ok(Some(CachedToken { access_token: token, expires_at_epoch }))
}

async fn fetch_imds_token(url: &str) -> Result<CachedToken, String> {
    let url_safe = url.starts_with("http://169.254.169.254/")
        || fdai_contracts::loopback::is_https_or_loopback_http_url(url);
    if !url_safe {
        return Err(String::from("IMDS token URL must target 169.254.169.254, HTTPS, or loopback"));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let req = Request::builder()
        .method(Method::GET)
        .uri(url)
        .header("Metadata", "true")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let resp = tokio::time::timeout(Duration::from_secs(3), client.request(req))
        .await
        .map_err(|_| String::from("IMDS timeout"))?
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("IMDS status {}", resp.status().as_u16()));
    }
    let bytes = Limited::new(resp.into_body(), MAX_TOKEN_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|_| String::from("IMDS response exceeded 64 KiB cap"))?
        .to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let token = json
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| String::from("missing access_token"))?
        .to_string();
    let expires_at_epoch = json
        .get("expires_on")
        .and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()))
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() + 1800)
                .unwrap_or(1800)
        });
    Ok(CachedToken { access_token: token, expires_at_epoch })
}

async fn fetch_az_cli_token(resource: &str) -> Result<CachedToken, String> {
    let out = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::process::Command::new("az")
            .args(["account", "get-access-token", "--resource", resource, "--output", "json"])
            .output(),
    )
    .await
    .map_err(|_| String::from("az cli token timeout"))?
    .map_err(|e| format!("az cli exec failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from("az cli returned non-zero status"));
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let token = json
        .get("accessToken")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| String::from("missing accessToken"))?
        .to_string();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Azure CLI gives a stored token again until shortly before its end.
    let expires_at_epoch = json.get("expires_on").and_then(serde_json::Value::as_u64).unwrap_or(now + 1800);
    Ok(CachedToken { access_token: token, expires_at_epoch })
}

impl KeylessCloudPort for KeylessAzureAdapter {
    fn is_keyless_managed_identity(&self) -> bool {
        true
    }
}

/// Fail-closed startup role readback check against the canonical FDAI 3-tier Azure IAM catalog.
pub fn verify_startup_standing_roles(
    observed_role_names: &[&str],
) -> Result<fdai_domain_core::azure_iam_catalog::RoleReadbackDecision, String> {
    let catalog = fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog()?;
    fdai_domain_core::azure_iam_catalog::validate_azure_iam_catalog(&catalog)
        .map_err(|errs| format!("invalid embedded azure iam catalog: {}", errs.join("; ")))?;
    let decision = fdai_domain_core::azure_iam_catalog::evaluate_standing_role_readback(
        &catalog,
        observed_role_names,
    );
    if !decision.allowed {
        return Err(format!(
            "{}: {}",
            decision.reason,
            decision.overbroad_roles.join(", ")
        ));
    }
    Ok(decision)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn prompt_cache_key_400_rejection_auto_strips_and_retries_cleanly() -> Result<(), String> {
        let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let srv = tokio::spawn(async move {
            let mut chat_calls = 0usize;
            for _ in 0..3 {
                if let Ok((mut s, _)) = listener.accept().await {
                    let mut buf = [0_u8; 8192];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req_s = String::from_utf8_lossy(&buf[..n]);
                    let resp = if req_s.starts_with("GET /token") {
                        let body = r#"{"access_token":"tok-cache-test","expires_on":"9999999999"}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else {
                        chat_calls += 1;
                        if chat_calls == 1 && req_s.contains("prompt_cache_key") {
                            let body = r#"{"error":{"message":"Unrecognized request argument supplied: prompt_cache_key"}}"#;
                            format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                        } else {
                            let body = r#"{"model":"legacy-dep","choices":[{"message":{"content":"{\"ok\":true}"}}],"usage":{"prompt_tokens":1500,"completion_tokens":12,"prompt_tokens_details":{"cached_tokens":1024}}}"#;
                            format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                        }
                    };
                    let _ = s.write_all(resp.as_bytes()).await;
                }
            }
        });
        let cfg = AzureOpenAiConfig {
            endpoint: format!("http://127.0.0.1:{port}"),
            deployment: String::from("legacy-no-cache-key-test-dep"),
            api_version: String::from("2024-10-21"),
            token_endpoint_override: Some(format!("http://127.0.0.1:{port}/token")),
        };
        let res = adapter
            .complete_chat_with_usage(&cfg, "static system prompt", "hello", true)
            .await?;
        assert_eq!(res.cached_tokens, Some(1024));
        assert_eq!(res.prompt_tokens, Some(1500));
        assert!(!deployment_supports_prompt_cache_key("legacy-no-cache-key-test-dep"));
        let _ = srv.await;
        Ok(())
    }

    #[tokio::test]
    async fn model_and_token_calls_refuse_local_lookalike_hosts() -> Result<(), String> {
        let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
        let cfg = AzureOpenAiConfig {
            endpoint: String::from("http://127.0.0.1.evil.invalid"),
            deployment: String::from("lookalike-dep"),
            api_version: String::from("2024-10-21"),
            token_endpoint_override: Some(String::from("http://127.0.0.1:1/token")),
        };
        let err = adapter.complete_chat_with_usage(&cfg, "s", "u", false).await.err();
        assert!(err.is_some_and(|e| e.contains("must use HTTPS")));
        let err = fetch_imds_token("http://127.0.0.1:1@evil.invalid/token").await.err();
        assert!(err.is_some_and(|e| e.contains("must target")));
        Ok(())
    }

    #[test]
    fn managed_identity_client_id_honors_fdai_mi_client_id_for_azure_aca() {
        assert_eq!(
            resolve_managed_identity_client_id_from(None, None, Some("  mi-aca-1234  ")),
            Some(String::from("mi-aca-1234"))
        );
        assert_eq!(
            resolve_managed_identity_client_id_from(Some("az-1"), None, Some("mi-aca-1234")),
            Some(String::from("az-1"))
        );
        assert_eq!(
            resolve_managed_identity_client_id_from(Some("   "), Some("fdai-az-2"), Some("mi-3")),
            Some(String::from("fdai-az-2"))
        );
        assert_eq!(resolve_managed_identity_client_id_from(Some(""), None, Some("  ")), None);
    }
}
