pub mod migrated;
pub mod model_provisioning;
// Pure-Rust 100% Keyless Azure Managed Identity (AKS Workload Identity OIDC / IMDS / Azure CLI) & Azure OpenAI SSE Adapter.
// Prohibits static `api-key` credentials and hardcoded model names; enforces bounded HTTP response body caps & Single-Flight token refresh.
use fdai_ports::KeylessCloudPort;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{body::Bytes, Method, Request};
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
        let env_endpoint = std::env::var("AZURE_OPENAI_ENDPOINT")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let env_deployment = std::env::var("AZURE_OPENAI_DEPLOYMENT_NAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let env_api_version = std::env::var("AZURE_OPENAI_API_VERSION")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        // When T1 latency auto-selection is enabled (default on unless FDAI_NARRATOR_AUTO_SELECT=0),
        // prefer the fastest healthy T1 deployment persisted in resolved-models*.json.
        let auto_select_enabled = std::env::var("FDAI_NARRATOR_AUTO_SELECT")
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
                        if let Some(auto_sel) = parsed
                            .get("narrator_auto_selected")
                            .filter(|v| v.is_object())
                        {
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
                let has_fdai_ep = std::env::var("FDAI_LLM_ENDPOINT")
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
                std::env::var("FDAI_LLM_ENDPOINT")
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
        let https = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .build();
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
                    let imds_url = imds_override.map(String::from).unwrap_or_else(|| {
                        format!(
                            "http://169.254.169.254/metadata/identity/oauth2/token?api-version=2018-02-01&resource={resource}"
                        )
                    });
                    let tok = fetch_imds_token(&imds_url).await.map_err(|e| {
                        format!("FDAI Managed Identity / Workload Identity를 사용할 수 없습니다 ({e}). 로컬 개발 환경에서는 '로그인 사용자 권한'을 선택하세요.")
                    })?;
                    (tok, String::from("azure-imds-managed-identity"))
                }
            }
            AzureAuthMode::Auto => {
                if let Some(wl) = try_workload_identity_token(resource).await? {
                    (wl, String::from("aks-workload-identity"))
                } else if let Some(aca) = try_aca_identity_endpoint_token(resource).await? {
                    (aca, String::from("azure-aca-managed-identity"))
                } else {
                    let imds_url = imds_override.map(String::from).unwrap_or_else(|| {
                        format!(
                            "http://169.254.169.254/metadata/identity/oauth2/token?api-version=2018-02-01&resource={resource}"
                        )
                    });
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
        )
        .await
    }

    async fn complete_chat_with_history_and_usage_capped(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        history: &[ChatHistoryMessage],
        user_prompt: &str,
        json_mode: bool,
        max_tokens_override: Option<u32>,
    ) -> Result<ChatCompletionResult, String> {
        let ep = cfg.endpoint.trim_end_matches('/');
        let ep_safe = ep.starts_with("https://")
            || ep.starts_with("http://127.0.0.1")
            || ep.starts_with("http://[::1]");
        if !ep_safe {
            return Err(String::from(
                "Azure OpenAI endpoint must use HTTPS (loopback HTTP allowed for tests only)",
            ));
        }
        let bearer = self
            .acquire_bearer_token(
                "https://cognitiveservices.azure.com",
                cfg.token_endpoint_override.as_deref(),
            )
            .await?;
        let url = format!(
            "{ep}/openai/deployments/{}/chat/completions?api-version={}",
            cfg.deployment, cfg.api_version
        );
        let dep_lc = cfg.deployment.to_ascii_lowercase();
        let omit_temp = dep_lc.contains("gpt-5")
            || dep_lc.contains("o1")
            || dep_lc.contains("o3")
            || dep_lc.contains("o4");
        const MAX_ADAPTER_HISTORY_CHARS: usize = 10_000;
        let default_cap: u32 = if json_mode { 512 } else { 2048 };
        let token_cap: u32 = max_tokens_override
            .map(|v| v.clamp(128, 2048))
            .unwrap_or(default_cap);
        let mut messages: Vec<serde_json::Value> = Vec::with_capacity(history.len().min(12) + 2);
        messages.push(serde_json::json!({"role": "system", "content": system_prompt}));
        // Keep newest turns first within MAX_ADAPTER_HISTORY_CHARS budget
        let mut selected_hist: Vec<(&'static str, String)> = Vec::new();
        let mut hist_chars: usize = 0;
        for msg in history.iter().rev().take(12) {
            let role = match msg.role.trim().to_ascii_lowercase().as_str() {
                "assistant" => "assistant",
                "user" => "user",
                _ => continue,
            };
            let content: String = msg.content.trim().chars().take(1800).collect();
            if content.is_empty() {
                continue;
            }
            let clen = content.chars().count();
            if hist_chars.saturating_add(clen) > MAX_ADAPTER_HISTORY_CHARS {
                break;
            }
            hist_chars = hist_chars.saturating_add(clen);
            selected_hist.push((role, content));
        }
        selected_hist.reverse();
        for (role, content) in selected_hist {
            messages.push(serde_json::json!({"role": role, "content": content}));
        }
        messages.push(serde_json::json!({"role": "user", "content": user_prompt}));
        let mut payload = serde_json::json!({
            "messages": messages,
            "stream": false
        });
        if let Some(obj) = payload.as_object_mut() {
            if omit_temp {
                obj.insert(String::from("max_completion_tokens"), serde_json::json!(token_cap));
            } else {
                obj.insert(
                    String::from("temperature"),
                    serde_json::json!(if json_mode { 0.0 } else { 0.15 }),
                );
                obj.insert(String::from("max_tokens"), serde_json::json!(token_cap));
            }
            if json_mode {
                obj.insert(
                    String::from("response_format"),
                    serde_json::json!({ "type": "json_object" }),
                );
            }
        }
        let req = Request::builder()
            .method(Method::POST)
            .uri(&url)
            .header("Authorization", format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(payload.to_string())))
            .map_err(|e| e.to_string())?;
        let resp = tokio::time::timeout(Duration::from_secs(30), self.http_client.request(req))
            .await
            .map_err(|_| String::from("Azure OpenAI request timed out"))?
            .map_err(|e| format!("Azure OpenAI HTTP error: {e}"))?;
        let status = resp.status();
        let body = Limited::new(resp.into_body(), MAX_HTTP_RESPONSE_BYTES)
            .collect()
            .await
            .map_err(|_| String::from("Azure OpenAI response body exceeded 4 MiB cap"))?
            .to_bytes();
        let text = String::from_utf8_lossy(&body);
        if !status.is_success() {
            let preview: String = text
                .chars()
                .take(220)
                .collect::<String>()
                .replace("Bearer ", "Bearer [REDACTED] ");
            return Err(format!(
                "Azure OpenAI returned HTTP {}: {preview}",
                status.as_u16()
            ));
        }
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("Azure OpenAI invalid JSON response: {e}"))?;
        let content = v
            .pointer("/choices/0/message/content")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string();
        if content.trim().is_empty() {
            return Err(String::from("Azure OpenAI returned empty completion"));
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
        let cached_tokens = v
            .pointer("/usage/prompt_tokens_details/cached_tokens")
            .and_then(serde_json::Value::as_u64);
        let reasoning_tokens = v
            .pointer("/usage/completion_tokens_details/reasoning_tokens")
            .and_then(serde_json::Value::as_u64);
        let total_tokens = v
            .pointer("/usage/total_tokens")
            .and_then(serde_json::Value::as_u64)
            .or_else(|| match (prompt_tokens, completion_tokens) {
                (Some(p), Some(c)) => Some(p.saturating_add(c)),
                _ => None,
            });
        Ok(ChatCompletionResult {
            text: content,
            model,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            reasoning_tokens,
            total_tokens,
        })
    }

    pub async fn stream_chat_completions_with_system(
        &self,
        cfg: &AzureOpenAiConfig,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<Vec<String>, String> {
        let ep = cfg.endpoint.trim_end_matches('/');
        let ep_safe = ep.starts_with("https://")
            || ep.starts_with("http://127.0.0.1")
            || ep.starts_with("http://[::1]");
        if !ep_safe {
            return Err(String::from("Azure OpenAI endpoint must use HTTPS (loopback HTTP allowed for tests only)"));
        }
        let bearer = self
            .acquire_bearer_token(
                "https://cognitiveservices.azure.com",
                cfg.token_endpoint_override.as_deref(),
            )
            .await?;
        let url = format!(
            "{ep}/openai/deployments/{}/chat/completions?api-version={}",
            cfg.deployment, cfg.api_version
        );
        let dep_lc = cfg.deployment.to_ascii_lowercase();
        let omit_temp = dep_lc.contains("gpt-5")
            || dep_lc.contains("o1")
            || dep_lc.contains("o3")
            || dep_lc.contains("o4");
        let payload = if omit_temp {
            serde_json::json!({
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_prompt}
                ],
                "stream": true
            })
        } else {
            serde_json::json!({
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_prompt}
                ],
                "stream": true,
                "temperature": 0.2
            })
        };
        let req = Request::builder()
            .method(Method::POST)
            .uri(&url)
            .header("Authorization", format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(payload.to_string())))
            .map_err(|e| e.to_string())?;
        let resp = tokio::time::timeout(Duration::from_secs(30), self.http_client.request(req))
            .await
            .map_err(|_| String::from("Azure OpenAI request timed out"))?
            .map_err(|e| format!("Azure OpenAI HTTP error: {e}"))?;
        let status = resp.status();
        let body = Limited::new(resp.into_body(), MAX_HTTP_RESPONSE_BYTES)
            .collect()
            .await
            .map_err(|_| String::from("Azure OpenAI response body exceeded 4 MiB cap"))?
            .to_bytes();
        let text = String::from_utf8_lossy(&body);
        if !status.is_success() {
            let preview: String = text.chars().take(220).collect();
            return Err(format!("Azure OpenAI returned HTTP {}: {preview}", status.as_u16()));
        }
        let mut chunks = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(data) = trimmed.strip_prefix("data:") {
                let d = data.trim();
                if d.is_empty() || d == "[DONE]" {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(d) {
                    if let Some(delta) = v
                        .pointer("/choices/0/delta/content")
                        .and_then(serde_json::Value::as_str)
                    {
                        if !delta.is_empty() {
                            chunks.push(delta.to_string());
                        }
                    }
                }
            }
        }
        if chunks.is_empty() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(msg) = v
                    .pointer("/choices/0/message/content")
                    .and_then(serde_json::Value::as_str)
                {
                    chunks.push(msg.to_string());
                }
            }
        }
        Ok(chunks)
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

async fn try_workload_identity_token(resource: &str) -> Result<Option<CachedToken>, String> {
    let Ok(token_file) = std::env::var("AZURE_FEDERATED_TOKEN_FILE") else {
        return Ok(None);
    };
    let Ok(client_id) = std::env::var("AZURE_CLIENT_ID") else {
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
        .filter(|s| s.starts_with("https://") || s.starts_with("http://127.0.0.1"))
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
    let client_id = std::env::var("AZURE_CLIENT_ID")
        .or_else(|_| std::env::var("FDAI_AZURE_CLIENT_ID"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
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
        || url.starts_with("http://127.0.0.1")
        || url.starts_with("http://[::1]")
        || url.starts_with("https://");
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
    Ok(CachedToken { access_token: token, expires_at_epoch: now + 1800 })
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
    async fn keyless_adapter_rejects_api_key_and_streams_azure_openai_sse() -> Result<(), String> {
        assert!(KeylessAzureAdapter::try_new(Some("sk-secret")).is_err());
        let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let srv = tokio::spawn(async move {
            for _ in 0..2 {
                if let Ok((mut s, _)) = listener.accept().await {
                    let mut buf = [0_u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req_s = String::from_utf8_lossy(&buf[..n]);
                    let resp = if req_s.starts_with("GET /token") {
                        let body = r#"{"access_token":"tok-keyless-123","expires_on":"9999999999"}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else {
                        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"hello \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"world\"}}]}\n\ndata: [DONE]\n\n";
                        format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    };
                    let _ = s.write_all(resp.as_bytes()).await;
                }
            }
        });
        let cfg = AzureOpenAiConfig {
            endpoint: format!("http://127.0.0.1:{port}"),
            deployment: String::from("configured-deployment"),
            api_version: String::from("2024-10-21"),
            token_endpoint_override: Some(format!("http://127.0.0.1:{port}/token")),
        };
        let chunks = adapter.stream_chat_completions(&cfg, "ping").await?;
        assert_eq!(chunks.concat(), "hello world");
        let _ = srv.await;
        Ok(())
    }

    #[test]
    fn startup_role_readback_accepts_fdai_groups_and_blocks_overbroad_standing_roles() {
        let ok = verify_startup_standing_roles(&["FDAI Reader v1", "FDAI Operator v1"]);
        assert!(ok.is_ok());

        let err = verify_startup_standing_roles(&["FDAI Operator v1", "Contributor"]);
        assert!(err.is_err());
    }
}
