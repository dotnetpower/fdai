// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Adaptive per-deployment model capability detection, payload normalization, and HTTP 400
//! auto-negotiation for Azure OpenAI / OpenAI-compatible chat deployments.
//!
//! When an operator switches models (e.g. `gpt-6-luna` -> `gpt-4.1-mini`, `gpt-4o`, `gpt-5.4`,
//! `o1`/`o3`/`o4`, `gpt-chat-latest`, `deepseek-r1`, or arbitrary custom Azure deployment names),
//! static name heuristics alone can misclassify parameter support. This module combines safe
//! initial heuristics with an in-process per-deployment capability cache that learns from HTTP 400
//! rejections once and avoids repeated 400 round-trips on every subsequent request.

use std::collections::BTreeMap;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentCapabilities {
    pub uses_max_completion_tokens: bool,
    pub omit_temperature: bool,
    pub supports_reasoning_effort: bool,
    pub supports_minimal_effort: bool,
    pub prefers_none_over_minimal: bool,
    pub supports_prompt_cache_key: bool,
    pub supports_stream_options: bool,
    pub supports_streaming: bool,
    pub supports_system_role: bool,
    pub supports_json_mode: bool,
}

impl DeploymentCapabilities {
    #[must_use]
    pub fn initial_for_deployment(deployment: &str) -> Self {
        let reasoning = is_reasoning_model_name(deployment);
        let prefers_none = prefers_none_reasoning_effort(deployment);
        Self {
            uses_max_completion_tokens: reasoning,
            omit_temperature: reasoning,
            supports_reasoning_effort: reasoning,
            supports_minimal_effort: !prefers_none,
            prefers_none_over_minimal: prefers_none,
            supports_prompt_cache_key: true,
            supports_stream_options: true,
            supports_streaming: true,
            supports_system_role: true,
            supports_json_mode: true,
        }
    }
}

static DEPLOYMENT_CAP_CACHE: OnceLock<RwLock<BTreeMap<String, DeploymentCapabilities>>> =
    OnceLock::new();

fn cap_store() -> &'static RwLock<BTreeMap<String, DeploymentCapabilities>> {
    DEPLOYMENT_CAP_CACHE.get_or_init(|| RwLock::new(BTreeMap::new()))
}

fn norm_dep_key(deployment: &str) -> String {
    deployment.trim().to_ascii_lowercase()
}

fn contains_model_token(haystack: &str, token: &str) -> bool {
    let bytes = haystack.as_bytes();
    let tbytes = token.as_bytes();
    if tbytes.is_empty() || tbytes.len() > bytes.len() {
        return false;
    }
    for start in 0..=(bytes.len() - tbytes.len()) {
        if &bytes[start..start + tbytes.len()] != tbytes {
            continue;
        }
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let end = start + tbytes.len();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

/// Models in the GPT-5.4+, GPT-5.6+, and GPT-6+ families natively support `reasoning_effort: "none"`
/// and reject `"minimal"` with HTTP 400. Defaulting them directly to `"none"` avoids a cold-start
/// HTTP 400 round-trip while guaranteeing zero hidden reasoning latency on interactive chat.
#[must_use]
pub fn prefers_none_reasoning_effort(deployment: &str) -> bool {
    let dep = deployment.trim().to_ascii_lowercase();
    dep.contains("gpt-6")
        || dep.contains("gpt-5.6")
        || dep.contains("gpt-5-6")
        || dep.contains("gpt-5.4")
        || dep.contains("gpt-5-4")
}

/// Conservative initial heuristic for whether a deployment name refers to a reasoning / GPT-5+
/// model family (which uses `max_completion_tokens`, omits `temperature`, and accepts
/// `reasoning_effort`). Unknown or custom deployment names start as standard chat models and
/// automatically promote on first HTTP 400 feedback via [`adapt_payload_on_400`].
#[must_use]
pub fn is_reasoning_model_name(deployment: &str) -> bool {
    let dep = deployment.trim().to_ascii_lowercase();
    dep.contains("gpt-5")
        || dep.contains("gpt-6")
        || dep.contains("gpt-7")
        || dep.contains("gpt-oss")
        || contains_model_token(&dep, "o1")
        || contains_model_token(&dep, "o3")
        || contains_model_token(&dep, "o4")
        || contains_model_token(&dep, "o5")
        || dep.starts_with("t2.")
        || dep.contains("reasoner")
        || dep.contains("reasoning")
        || dep.contains("council")
        || dep.contains("deepseek-r1")
        || dep.contains("mai-thinking")
}

#[must_use]
pub fn capabilities_for(deployment: &str) -> DeploymentCapabilities {
    let key = norm_dep_key(deployment);
    if let Ok(guard) = cap_store().read() {
        if let Some(existing) = guard.get(&key) {
            return existing.clone();
        }
    }
    DeploymentCapabilities::initial_for_deployment(deployment)
}

pub fn update_capabilities<F>(deployment: &str, f: F)
where
    F: FnOnce(&mut DeploymentCapabilities),
{
    let key = norm_dep_key(deployment);
    if let Ok(mut guard) = cap_store().write() {
        let entry = guard
            .entry(key)
            .or_insert_with(|| DeploymentCapabilities::initial_for_deployment(deployment));
        f(entry);
    }
}

#[cfg(test)]
pub fn reset_capabilities_for_test(deployment: &str) {
    let key = norm_dep_key(deployment);
    if let Ok(mut guard) = cap_store().write() {
        guard.remove(&key);
    }
}

/// Effective parameters actually applied to an outgoing chat completions JSON payload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppliedPayloadMeta {
    pub sent_cache_key: bool,
    pub effective_reasoning_effort: Option<String>,
    pub uses_streaming: bool,
}

/// Folds any leading `role: "system"` message into the first `user` message (for deployments such
/// as `o1-mini`/`o1-preview` that reject `role: "system"`).
pub fn fold_system_messages_into_user(payload: &mut serde_json::Value) -> bool {
    let Some(msgs) = payload
        .get_mut("messages")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return false;
    };
    let mut sys_parts: Vec<String> = Vec::new();
    let mut rest: Vec<serde_json::Value> = Vec::with_capacity(msgs.len());
    for m in msgs.drain(..) {
        let is_sys = m
            .get("role")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|r| r.eq_ignore_ascii_case("system") || r.eq_ignore_ascii_case("developer"));
        if is_sys {
            if let Some(c) = m.get("content").and_then(serde_json::Value::as_str) {
                let t = c.trim();
                if !t.is_empty() {
                    sys_parts.push(t.to_string());
                }
            }
        } else {
            rest.push(m);
        }
    }
    if sys_parts.is_empty() {
        *msgs = rest;
        return false;
    }
    let prefix = format!("[SYSTEM INSTRUCTIONS]\n{}\n\n", sys_parts.join("\n\n"));
    if let Some(first_user) = rest.iter_mut().find(|m| {
        m.get("role")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|r| r.eq_ignore_ascii_case("user"))
    }) {
        if let Some(orig) = first_user.get("content").and_then(serde_json::Value::as_str) {
            let merged = format!("{prefix}{orig}");
            if let Some(obj) = first_user.as_object_mut() {
                obj.insert(String::from("content"), serde_json::Value::String(merged));
            }
        }
    } else {
        rest.insert(0, serde_json::json!({"role": "user", "content": prefix}));
    }
    *msgs = rest;
    true
}

#[derive(Clone, Copy, Debug)]
pub struct PayloadCapOptions<'a> {
    pub token_cap: u32,
    pub temperature: f64,
    pub json_mode: bool,
    pub want_stream: bool,
    pub requested_effort: Option<&'a str>,
    pub prompt_cache_key: Option<&'a str>,
}

/// Applies learned + heuristic deployment capabilities to a chat completions payload.
pub fn apply_capabilities_to_payload(
    deployment: &str,
    payload: &mut serde_json::Value,
    opts: &PayloadCapOptions<'_>,
) -> AppliedPayloadMeta {
    let caps = capabilities_for(deployment);
    let mut meta = AppliedPayloadMeta::default();

    if !caps.supports_system_role {
        fold_system_messages_into_user(payload);
    }

    if let Some(obj) = payload.as_object_mut() {
        let do_stream = opts.want_stream && caps.supports_streaming;
        obj.insert(String::from("stream"), serde_json::json!(do_stream));
        meta.uses_streaming = do_stream;
        if do_stream && caps.supports_stream_options {
            obj.insert(
                String::from("stream_options"),
                serde_json::json!({ "include_usage": true }),
            );
        } else {
            obj.remove("stream_options");
        }

        if let Some(ck) = opts.prompt_cache_key.filter(|s| !s.trim().is_empty()) {
            if caps.supports_prompt_cache_key {
                obj.insert(String::from("prompt_cache_key"), serde_json::json!(ck));
                meta.sent_cache_key = true;
            } else {
                obj.remove("prompt_cache_key");
            }
        }

        if caps.uses_max_completion_tokens {
            obj.remove("max_tokens");
            obj.insert(
                String::from("max_completion_tokens"),
                serde_json::json!(opts.token_cap),
            );
        } else {
            obj.remove("max_completion_tokens");
            obj.insert(String::from("max_tokens"), serde_json::json!(opts.token_cap));
        }

        if caps.omit_temperature {
            obj.remove("temperature");
            obj.remove("top_p");
        } else {
            obj.insert(String::from("temperature"), serde_json::json!(opts.temperature));
        }

        if caps.supports_reasoning_effort {
            if let Some(raw_eff) = opts.requested_effort {
                let eff = if raw_eff.eq_ignore_ascii_case("minimal") {
                    if caps.prefers_none_over_minimal {
                        "none"
                    } else if !caps.supports_minimal_effort {
                        "low"
                    } else {
                        "minimal"
                    }
                } else if raw_eff.eq_ignore_ascii_case("none") && !caps.supports_minimal_effort && !caps.prefers_none_over_minimal {
                    "low"
                } else {
                    raw_eff
                };
                obj.insert(String::from("reasoning_effort"), serde_json::json!(eff));
                meta.effective_reasoning_effort = Some(eff.to_string());
            } else {
                obj.remove("reasoning_effort");
            }
        } else {
            obj.remove("reasoning_effort");
        }

        if opts.json_mode && caps.supports_json_mode {
            obj.insert(
                String::from("response_format"),
                serde_json::json!({ "type": "json_object" }),
            );
        } else {
            obj.remove("response_format");
        }
    }

    meta
}

/// Inspects an HTTP 400 error body from Azure OpenAI / OpenAI-compatible endpoints, mutates
/// `payload` to satisfy the deployment's actual parameter contract, and records the learned
/// capability in the process-wide cache so future calls succeed without 400 retries.
///
/// Returns `(mutated, stripped_prompt_cache_key)`.
pub fn adapt_payload_on_400(
    deployment: &str,
    payload: &mut serde_json::Value,
    status_code: u16,
    err_body: &str,
    fallback_token_cap: u32,
) -> (bool, bool) {
    if status_code != 400 {
        return (false, false);
    }
    let low = err_body.to_ascii_lowercase();
    let mut mutated = false;
    let mut stripped_cache_key = false;

    let Some(obj) = payload.as_object_mut() else {
        return (false, false);
    };

    // 1. prompt_cache_key rejection
    if obj.contains_key("prompt_cache_key")
        && (low.contains("prompt_cache_key")
            || (low.contains("unrecognized request argument") && low.contains("cache")))
    {
        obj.remove("prompt_cache_key");
        update_capabilities(deployment, |c| c.supports_prompt_cache_key = false);
        mutated = true;
        stripped_cache_key = true;
    }

    // 2. reasoning_effort rejection (prefer "none" when the deployment advertises it, else step down "minimal"/"none" -> "low")
    if obj.contains_key("reasoning_effort") && low.contains("reasoning_effort") {
        let cur = obj
            .get("reasoning_effort")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if cur.eq_ignore_ascii_case("minimal") {
            if low.contains("'none'") || low.contains("\"none\"") {
                obj.insert(String::from("reasoning_effort"), serde_json::json!("none"));
                update_capabilities(deployment, |c| {
                    c.supports_minimal_effort = false;
                    c.prefers_none_over_minimal = true;
                });
            } else {
                obj.insert(String::from("reasoning_effort"), serde_json::json!("low"));
                update_capabilities(deployment, |c| {
                    c.supports_minimal_effort = false;
                    c.prefers_none_over_minimal = false;
                });
            }
        } else if cur.eq_ignore_ascii_case("none") {
            obj.insert(String::from("reasoning_effort"), serde_json::json!("low"));
            update_capabilities(deployment, |c| {
                c.supports_minimal_effort = false;
                c.prefers_none_over_minimal = false;
            });
        } else {
            obj.remove("reasoning_effort");
            update_capabilities(deployment, |c| c.supports_reasoning_effort = false);
        }
        mutated = true;
    }

    // 3. max_tokens <-> max_completion_tokens mismatch
    if obj.contains_key("max_tokens")
        && (low.contains("max_completion_tokens")
            || (low.contains("max_tokens")
                && (low.contains("unsupported") || low.contains("not supported"))))
    {
        let cap = obj
            .remove("max_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(u64::from(fallback_token_cap));
        obj.insert(String::from("max_completion_tokens"), serde_json::json!(cap));
        update_capabilities(deployment, |c| c.uses_max_completion_tokens = true);
        mutated = true;
    } else if obj.contains_key("max_completion_tokens")
        && low.contains("max_completion_tokens")
        && (low.contains("unsupported")
            || low.contains("not supported")
            || low.contains("unrecognized")
            || low.contains("extra inputs"))
    {
        let cap = obj
            .remove("max_completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(u64::from(fallback_token_cap));
        obj.insert(String::from("max_tokens"), serde_json::json!(cap));
        update_capabilities(deployment, |c| c.uses_max_completion_tokens = false);
        mutated = true;
    }

    // 4. temperature / top_p rejection (reasoning models require default temperature)
    if (obj.contains_key("temperature") || obj.contains_key("top_p"))
        && (low.contains("temperature") || low.contains("top_p"))
        && (low.contains("unsupported")
            || low.contains("not supported")
            || low.contains("default (1)")
            || low.contains("does not support"))
    {
        obj.remove("temperature");
        obj.remove("top_p");
        update_capabilities(deployment, |c| c.omit_temperature = true);
        mutated = true;
    }

    // 5. stream_options rejection
    if obj.contains_key("stream_options") && low.contains("stream_options") {
        obj.remove("stream_options");
        update_capabilities(deployment, |c| c.supports_stream_options = false);
        mutated = true;
    }

    // 6. stream: true rejection (e.g. o1-preview deployments that disallow streaming)
    if obj.get("stream").and_then(serde_json::Value::as_bool) == Some(true)
        && !low.contains("stream_options")
        && low.contains("stream")
        && (low.contains("unsupported")
            || low.contains("not supported")
            || low.contains("does not support"))
    {
        obj.insert(String::from("stream"), serde_json::json!(false));
        obj.remove("stream_options");
        update_capabilities(deployment, |c| c.supports_streaming = false);
        mutated = true;
    }

    // 7. response_format / json_object rejection
    if obj.contains_key("response_format")
        && (low.contains("response_format") || low.contains("json_object"))
    {
        obj.remove("response_format");
        update_capabilities(deployment, |c| c.supports_json_mode = false);
        mutated = true;
    }

    // 8. role: "system" rejection (e.g. o1-mini / o1-preview)
    if (low.contains("'system'") || low.contains("\"system\"") || low.contains("messages[0].role"))
        && (low.contains("not supported")
            || low.contains("unsupported")
            || low.contains("invalid value"))
        && fold_system_messages_into_user(payload)
    {
        update_capabilities(deployment, |c| c.supports_system_role = false);
        mutated = true;
    }

    (mutated, stripped_cache_key)
}

#[must_use]
pub fn payload_effective_reasoning_effort(payload: &serde_json::Value) -> Option<String> {
    payload
        .get("reasoning_effort")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heuristic_distinguishes_reasoning_and_non_reasoning_families() {
        assert!(is_reasoning_model_name("fdai-t1-gpt-6-luna"));
        assert!(is_reasoning_model_name("narrator-gpt-5-4-mini"));
        assert!(is_reasoning_model_name("o3-mini"));
        assert!(is_reasoning_model_name("o1-preview"));
        assert!(is_reasoning_model_name("deepseek-r1-0528"));
        assert!(!is_reasoning_model_name("gpt-4o"));
        assert!(!is_reasoning_model_name("narrator-gpt-4-1-mini"));
        assert!(!is_reasoning_model_name("websearch-gpt-4-1-nano"));
        assert!(!is_reasoning_model_name("gpt-chat-latest"));
        assert!(!is_reasoning_model_name("custom-foo3-chat"));
    }

    #[test]
    fn custom_deployment_auto_adapts_on_400_and_caches_capabilities() {
        let dep = "test-custom-chat-alias-v1";
        reset_capabilities_for_test(dep);

        let mut payload = serde_json::json!({
            "messages": [
                {"role": "system", "content": "Be concise."},
                {"role": "user", "content": "Hello"}
            ]
        });
        let meta = apply_capabilities_to_payload(
            dep,
            &mut payload,
            &PayloadCapOptions {
                token_cap: 2048,
                temperature: 0.15,
                json_mode: false,
                want_stream: true,
                requested_effort: Some("low"),
                prompt_cache_key: Some("ck-1"),
            },
        );
        assert_eq!(payload["max_tokens"], 2048);
        assert_eq!(payload["temperature"], 0.15);
        assert!(payload.get("reasoning_effort").is_none());
        assert!(meta.effective_reasoning_effort.is_none());

        // Simulate custom alias actually backed by a reasoning model rejecting max_tokens + temperature
        let (mutated1, _) = adapt_payload_on_400(
            dep,
            &mut payload,
            400,
            "Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead.",
            2048,
        );
        assert!(mutated1);
        assert_eq!(payload["max_completion_tokens"], 2048);
        assert!(payload.get("max_tokens").is_none());

        let (mutated2, _) = adapt_payload_on_400(
            dep,
            &mut payload,
            400,
            "Unsupported value: 'temperature' does not support 0.15 with this model. Only the default (1) value is supported.",
            2048,
        );
        assert!(mutated2);
        assert!(payload.get("temperature").is_none());

        // Next call for the same custom deployment skips straight to max_completion_tokens & no temperature
        let mut next_payload = serde_json::json!({"messages": [{"role": "user", "content": "Hi"}]});
        apply_capabilities_to_payload(
            dep,
            &mut next_payload,
            &PayloadCapOptions {
                token_cap: 2048,
                temperature: 0.15,
                json_mode: false,
                want_stream: true,
                requested_effort: Some("low"),
                prompt_cache_key: None,
            },
        );
        assert_eq!(next_payload["max_completion_tokens"], 2048);
        assert!(next_payload.get("max_tokens").is_none());
        assert!(next_payload.get("temperature").is_none());
        reset_capabilities_for_test(dep);
    }

    #[test]
    fn minimal_effort_steps_down_to_low_and_caches_and_system_role_folds() {
        let dep = "test-o1-legacy-compat-v1";
        reset_capabilities_for_test(dep);

        let mut payload = serde_json::json!({
            "messages": [
                {"role": "system", "content": "System rules"},
                {"role": "user", "content": "Check status"}
            ]
        });
        let meta = apply_capabilities_to_payload(
            dep,
            &mut payload,
            &PayloadCapOptions {
                token_cap: 2048,
                temperature: 0.15,
                json_mode: true,
                want_stream: true,
                requested_effort: Some("minimal"),
                prompt_cache_key: Some("ck-o1"),
            },
        );
        assert_eq!(meta.effective_reasoning_effort.as_deref(), Some("minimal"));

        // Reject minimal -> steps down to low and remembers
        let (m1, _) = adapt_payload_on_400(dep, &mut payload, 400, "Invalid value for reasoning_effort: 'minimal'", 2048);
        assert!(m1);
        assert_eq!(payload["reasoning_effort"], "low");

        // Reject system role -> folds into user message and remembers
        let (m2, _) = adapt_payload_on_400(
            dep,
            &mut payload,
            400,
            "Unsupported value: 'messages[0].role' does not support 'system' with this model.",
            2048,
        );
        assert!(m2);
        assert_eq!(payload["messages"].as_array().map(Vec::len), Some(1));
        assert_eq!(payload["messages"][0]["role"], "user");
        assert!(payload["messages"][0]["content"]
            .as_str()
            .is_some_and(|content| content.contains("System rules")));

        // Subsequent request starts directly at "low" and folds system role up front
        let mut next = serde_json::json!({
            "messages": [
                {"role": "system", "content": "Rules 2"},
                {"role": "user", "content": "Ping"}
            ]
        });
        let meta2 = apply_capabilities_to_payload(
            dep,
            &mut next,
            &PayloadCapOptions {
                token_cap: 2048,
                temperature: 0.15,
                json_mode: true,
                want_stream: true,
                requested_effort: Some("minimal"),
                prompt_cache_key: None,
            },
        );
        assert_eq!(meta2.effective_reasoning_effort.as_deref(), Some("low"));
        assert_eq!(next["messages"].as_array().map(Vec::len), Some(1));
        reset_capabilities_for_test(dep);
    }

    #[test]
    fn minimal_effort_prefers_none_when_deployment_advertises_none_and_caches() {
        let dep = "test-gpt-5-mini-none-effort-v1";
        reset_capabilities_for_test(dep);

        let mut payload = serde_json::json!({
            "messages": [{"role": "user", "content": "list running VMs"}]
        });
        let meta = apply_capabilities_to_payload(
            dep,
            &mut payload,
            &PayloadCapOptions {
                token_cap: 2048,
                temperature: 0.15,
                json_mode: false,
                want_stream: true,
                requested_effort: Some("minimal"),
                prompt_cache_key: None,
            },
        );
        assert_eq!(meta.effective_reasoning_effort.as_deref(), Some("minimal"));

        // Deployment rejects 'minimal' and advertises 'none' -> step down to 'none' (0 reasoning tokens)
        let (m1, _) = adapt_payload_on_400(
            dep,
            &mut payload,
            400,
            "Invalid value: 'minimal'. Supported values are: 'none', 'low', 'medium', and 'high'. (param: reasoning_effort)",
            2048,
        );
        assert!(m1);
        assert_eq!(payload["reasoning_effort"], "none");

        // Subsequent requests go directly to "none" without another 400 round-trip
        let mut next = serde_json::json!({
            "messages": [{"role": "user", "content": "summarize incidents"}]
        });
        let meta2 = apply_capabilities_to_payload(
            dep,
            &mut next,
            &PayloadCapOptions {
                token_cap: 2048,
                temperature: 0.15,
                json_mode: false,
                want_stream: true,
                requested_effort: Some("minimal"),
                prompt_cache_key: None,
            },
        );
        assert_eq!(meta2.effective_reasoning_effort.as_deref(), Some("none"));
        assert_eq!(next["reasoning_effort"], "none");
        reset_capabilities_for_test(dep);
    }

    #[test]
    fn gpt6_and_gpt54_families_default_directly_to_none_without_400_roundtrip() {
        for dep in [
            "fdai-t1-gpt-6-luna",
            "fdai-t1-gpt-5.6-luna",
            "fdai-t1-gpt-5.4-nano",
        ] {
            reset_capabilities_for_test(dep);
            let mut payload = serde_json::json!({
                "messages": [{"role": "user", "content": "summarize coverage"}]
            });
            let meta = apply_capabilities_to_payload(
                dep,
                &mut payload,
                &PayloadCapOptions {
                    token_cap: 1536,
                    temperature: 0.15,
                    json_mode: false,
                    want_stream: true,
                    requested_effort: Some("minimal"),
                    prompt_cache_key: Some("sess:test-none"),
                },
            );
            assert_eq!(meta.effective_reasoning_effort.as_deref(), Some("none"));
            assert_eq!(payload["reasoning_effort"], "none");
            reset_capabilities_for_test(dep);
        }
    }
}
