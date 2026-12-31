// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A stand-in model server that refuses, breaks off or answers, to see what the operator service does.

use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ANSWER: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"three machines\"}}]}\n\ndata: [DONE]\n\n";

fn reply(status: &str, headers: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

/// Answers the model calls with `replies` in order. The handle counts the calls that came.
async fn model_server(deployment: &str, replies: Vec<String>) -> (AzureOpenAiConfig, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut part = [0_u8; 8192];
            loop {
                let n = socket.read(&mut part).await.unwrap_or(0);
                request.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&request);
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    head.lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|v| v.parse::<usize>().ok()))
                        .is_none_or(|length| body.len() >= length)
                });
                if n == 0 || whole {
                    break;
                }
            }
            // Tests run side by side. One that looks for a closed port can connect here, and that is no model call.
            if request.is_empty() {
                continue;
            }
            let answer = if request.starts_with(b"GET /token") {
                reply("200 OK", "Content-Type: application/json\r\n", r#"{"access_token":"t","expires_on":"9999999999"}"#)
            } else {
                replies[seen.fetch_add(1, Ordering::SeqCst).min(replies.len() - 1)].clone()
            };
            let _ = socket.write_all(answer.as_bytes()).await;
        }
    });
    let base = format!("http://127.0.0.1:{port}");
    let config = AzureOpenAiConfig {
        token_endpoint_override: Some(format!("{base}/token")),
        endpoint: base,
        deployment: deployment.to_string(),
        api_version: String::from("2024-10-21"),
    };
    (config, calls)
}

async fn ask(config: &AzureOpenAiConfig) -> (Result<String, ModelFailure>, String) {
    let adapter = KeylessAzureAdapter::try_new(None).expect("adapter");
    let model = ChatModel { adapter: &adapter, config, system: "s", history: &[], cache_key: &config.deployment, long: false };
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    let answer = model.answer("how many?", &tx, true).await.map(|a| a.text);
    drop(tx);
    let events = stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (Ok::<_, Infallible>(e), rx)) });
    let body = to_bytes(Sse::new(events).into_response().into_body(), 1 << 20).await.expect("events");
    (answer, String::from_utf8_lossy(&body).into_owned())
}

const BUSY_BODY: &str = r#"{"error":{"message":"rate limit: retry later"}}"#;

#[tokio::test]
async fn a_busy_model_is_asked_again_after_the_named_time() {
    let busy = reply("429 Too Many Requests", "retry-after-ms: 700\r\n", BUSY_BODY);
    let ok = reply("200 OK", "Content-Type: text/event-stream\r\n", ANSWER);
    let (config, calls) = model_server("patient-short", vec![busy, ok]).await;
    let started = Instant::now();
    let (answer, events) = ask(&config).await;
    assert_eq!(answer.as_deref(), Ok("three machines"));
    assert!(started.elapsed() >= Duration::from_millis(700), "asked again too early");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(events.contains("event: waiting") && events.contains("three machines"), "{events}");
}

#[tokio::test]
async fn a_long_wait_ends_the_turn_at_once_and_holds_back_the_next_question() {
    let busy = reply("429 Too Many Requests", "retry-after: 60\r\n", BUSY_BODY);
    let (config, calls) = model_server("patient-long", vec![busy]).await;
    let started = Instant::now();
    let failure = ask(&config).await.0.expect_err("busy");
    assert_eq!((failure.status, failure.code), (429, "model_rate_limited"));
    assert!(failure.wait.is_some_and(|w| w > Duration::from_secs(55)), "{:?}", failure.wait);
    // The next question must not add another request to a model that asked to wait.
    assert_eq!(ask(&config).await.0.expect_err("still busy").status, 429);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_broken_answer_is_fetched_once_more_in_one_piece() {
    // The second one closes the connection as if everything was sent. Only the end mark is missing.
    for (name, length) in [("patient-broken", "Content-Length: 900\r\n"), ("patient-no-end", "")] {
        let broken = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{length}Connection: close\r\n\r\ndata: {{\"choices\":[{{\"delta\":{{\"content\":\"thr\"}}}}]}}\n\n"
        );
        let whole = reply("200 OK", "Content-Type: application/json\r\n", r#"{"choices":[{"message":{"content":"three machines"}}]}"#);
        let (config, calls) = model_server(name, vec![broken, whole]).await;
        assert_eq!(ask(&config).await.0.as_deref(), Ok("three machines"), "{name}");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}

#[tokio::test]
async fn a_refused_request_is_not_repeated() {
    let refused = reply("401 Unauthorized", "", "{}");
    let (config, calls) = model_server("patient-refused", vec![refused]).await;
    assert_eq!(ask(&config).await.0.expect_err("refused").code, "model_refused");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failure_is_read_from_the_status_and_not_from_the_body() {
    let read = |text: &str| {
        let f = ModelFailure::read(text.to_string());
        (f.status, f.code, f.wait)
    };
    assert_eq!(
        read("Azure OpenAI returned HTTP 429 [retry-after-ms=1500]: x"),
        (429, "model_rate_limited", Some(Duration::from_millis(1500)))
    );
    assert_eq!(read("Azure OpenAI returned HTTP 429: x"), (429, "model_rate_limited", Some(UNNAMED_WAIT)));
    assert_eq!(read("Azure OpenAI returned HTTP 503: returned HTTP 429"), (502, "azure_openai_upstream_error", None));
    assert_eq!(read("Azure OpenAI stream timed out"), (504, "model_timeout", None));
}

#[tokio::test]
async fn a_silent_request_is_started_anew_once_and_a_writing_one_is_kept() {
    for (writes, expected) in [(false, 2), (true, 1)] {
        let (calls, wrote) = (AtomicUsize::new(0), AtomicBool::new(false));
        let answer = anew_when_silent(Duration::from_millis(20), &wrote, || async {
            let call = calls.fetch_add(1, Ordering::Relaxed) + 1;
            wrote.store(writes, Ordering::Relaxed);
            if call == 1 {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
            call
        })
        .await;
        assert_eq!((answer, calls.into_inner()), (expected, expected));
    }
}

#[test]
fn our_own_limit_is_not_asked_again() {
    let failure = ModelFailure::read(String::from("llm_governor_blocked: sliding_1h_budget_cap_reached"));
    assert_eq!((failure.code, failure.wait), ("model_budget_reached", None));
    assert!(!failure.is_worth_another_try());
}
