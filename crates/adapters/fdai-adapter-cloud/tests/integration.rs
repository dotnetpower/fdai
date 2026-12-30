// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_adapter_cloud::{
    canonicalize_tools_for_cache, derive_prompt_cache_key, extract_cached_tokens_from_usage,
    llm_governor, to_canonical_sorted_json, verify_startup_standing_roles, AzureOpenAiConfig,
    KeylessAzureAdapter,
};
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

#[test]
fn prompt_cache_helpers_and_canonical_json_are_deterministic() -> Result<(), String> {
    let k1 = derive_prompt_cache_key("bragi", "gpt-5-mini", "static charter");
    let k2 = derive_prompt_cache_key("bragi", "gpt-5-mini", "static charter");
    let k3 = derive_prompt_cache_key("bragi", "gpt-5-mini", "different charter");
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
    assert!(k1.len() <= 64 && k1.starts_with("fdai:bragi:"));

    assert_eq!(
        extract_cached_tokens_from_usage(&serde_json::json!({
            "usage": { "prompt_tokens_details": { "cached_tokens": 1280 } }
        })),
        Some(1280)
    );
    assert_eq!(
        extract_cached_tokens_from_usage(&serde_json::json!({
            "usage": { "input_tokens_details": { "cached_tokens": 2048 } }
        })),
        Some(2048)
    );
    assert_eq!(
        extract_cached_tokens_from_usage(&serde_json::json!({
            "usage": { "cache_read_input_tokens": 3072 }
        })),
        Some(3072)
    );

    let mut p = serde_json::json!({
        "tools": [
            {"type": "function", "function": {"name": "z_tool"}},
            {"type": "function", "function": {"name": "a_tool"}},
            {"type": "function", "function": {"name": "m_tool"}}
        ]
    });
    canonicalize_tools_for_cache(&mut p);
    let names: Vec<&str> = p["tools"]
        .as_array()
        .ok_or("tools must be an array")?
        .iter()
        .filter_map(|t| t.pointer("/function/name").and_then(serde_json::Value::as_str))
        .collect();
    assert_eq!(names, vec!["a_tool", "m_tool", "z_tool"]);

    let v1 = serde_json::json!({"z": 1, "a": {"y": 2, "b": 3}});
    let v2 = serde_json::json!({"a": {"b": 3, "y": 2}, "z": 1});
    assert_eq!(to_canonical_sorted_json(&v1), to_canonical_sorted_json(&v2));
    Ok(())
}

#[tokio::test]
async fn reasoning_empty_completion_retries_with_expanded_cap_and_low_effort() -> Result<(), String> {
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
                    let body = r#"{"access_token":"tok-reason-test","expires_on":"9999999999"}"#;
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                } else {
                    chat_calls += 1;
                    if chat_calls == 1 {
                        let body = r#"{"model":"fdai-t1-gpt-6-luna","choices":[{"finish_reason":"length","message":{"content":""}}],"usage":{"prompt_tokens":2000,"completion_tokens":4096,"completion_tokens_details":{"reasoning_tokens":4096}}}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else if req_s.contains("\"max_completion_tokens\":8192") && req_s.contains("\"reasoning_effort\":\"low\"") {
                        let body = r#"{"model":"fdai-t1-gpt-6-luna","choices":[{"finish_reason":"stop","message":{"content":"{\"patch\":\"ok\"}"}}],"usage":{"prompt_tokens":2000,"completion_tokens":256,"completion_tokens_details":{"reasoning_tokens":128}}}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else {
                        let body = r#"{"error":{"message":"expected expanded cap and low effort"}}"#;
                        format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    }
                };
                let _ = s.write_all(resp.as_bytes()).await;
            }
        }
    });
    let cfg = AzureOpenAiConfig {
        endpoint: format!("http://127.0.0.1:{port}"),
        deployment: String::from("fdai-t1-gpt-6-luna"),
        api_version: String::from("2024-10-21"),
        token_endpoint_override: Some(format!("http://127.0.0.1:{port}/token")),
    };
    let res = adapter
        .complete_chat_with_usage(&cfg, "system prompt", "fix crash", true)
        .await?;
    assert_eq!(res.text, "{\"patch\":\"ok\"}");
    let _ = srv.await;
    Ok(())
}

#[tokio::test]
async fn task_local_reasoning_effort_override_is_sent_in_payload() -> Result<(), String> {
    let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let srv = tokio::spawn(async move {
        for _ in 0..2 {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0_u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req_s = String::from_utf8_lossy(&buf[..n]);
                let resp = if req_s.starts_with("GET /token") {
                    let body = r#"{"access_token":"tok-effort-test","expires_on":"9999999999"}"#;
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                } else if req_s.contains("\"reasoning_effort\":\"medium\"") {
                    let body = r#"{"model":"fdai-t1-gpt-6-luna","choices":[{"finish_reason":"stop","message":{"content":"{\"ok\":true}"}}],"usage":{"prompt_tokens":100,"completion_tokens":32}}"#;
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                } else {
                    let body = r#"{"error":{"message":"missing medium reasoning_effort"}}"#;
                    format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                };
                let _ = s.write_all(resp.as_bytes()).await;
            }
        }
    });
    let cfg = AzureOpenAiConfig {
        endpoint: format!("http://127.0.0.1:{port}"),
        deployment: String::from("fdai-t1-gpt-6-luna"),
        api_version: String::from("2024-10-21"),
        token_endpoint_override: Some(format!("http://127.0.0.1:{port}/token")),
    };
    let res = llm_governor::with_reasoning_effort_override(
        Some("medium"),
        adapter.complete_chat_with_usage(&cfg, "sys", "probe", true),
    )
    .await?;
    assert_eq!(res.text, "{\"ok\":true}");
    let _ = srv.await;
    Ok(())
}

#[tokio::test]
async fn rejects_malformed_or_injection_uami_client_id_fail_closed() -> Result<(), String> {
    let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
    assert!(adapter
        .acquire_bearer_token_for_uami("https://management.azure.com/", "", None)
        .await
        .is_err());
    assert!(adapter
        .acquire_bearer_token_for_uami("https://management.azure.com/", "abc&evil=1", None)
        .await
        .is_err());
    Ok(())
}
