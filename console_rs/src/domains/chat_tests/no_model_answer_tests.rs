// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A turn that no AI model answered must say so and must not look measured or verified.

use super::*;

const CANNED: &str = "Verified Rust Axum runtime (operator) observed 0 audit events and 78 registered route bindings at 2026-12-24T00:00:00Z (UTC).";

fn canned_done() -> Value {
    json!({
        "status": "answered",
        "answer": CANNED,
        "model": "rust-axum-runtime",
        "source": "server-clock",
        "verification": { "status": "verified", "checks_completed": 6, "checks_total": 6 }
    })
}

fn request(message: &str, tier: &str) -> ParsedStreamRequest {
    parse_stream_request(&json!({ "request_id": "req-1", "message": message, "tier": tier }))
}

#[test]
fn canned_runtime_reply_is_not_an_answer() {
    let direct = extract_done_fields(&canned_done(), 200, None);
    assert!(direct.answer.is_none() && direct.verification.is_none());
    let sse = format!("event: done\ndata: {}\n\n", canned_done());
    assert!(parse_upstream_sse_payload(&sse, 200).answer.is_none());

    let mut real = canned_done();
    real["model"] = json!("gpt-stub");
    assert!(extract_done_fields(&real, 200, None).answer.is_some());
}

#[test]
fn ledger_records_without_a_model_answer_are_not_marked_measured() {
    let db_ev = crate::repos::chat::ChatDbEvidence::default();
    let silent = no_model_answer_result(200);
    for (message, notice) in [
        ("감사 기록 몇 건이야?", "AI 모델 답변 없음"),
        ("How many audit records are there?", "No AI model answer"),
    ] {
        let req = request(message, "auto");
        let bundle = build_chat_turn_bundle(&req, &silent, Some(&db_ev), 0);
        assert_eq!(bundle.measurement_state, "not-measured");
        assert!(
            bundle.answer_text.contains(notice),
            "{}",
            bundle.answer_text
        );
        assert!(!bundle.answer_text.contains("Verified Rust Axum"));
    }

    // Tier t1 asks for a ledger summary without a model, so nothing is missing.
    let summary = build_chat_turn_bundle(
        &request("감사 기록 몇 건이야?", "t1"),
        &silent,
        Some(&db_ev),
        0,
    );
    assert_eq!(summary.measurement_state, "measured");
    assert!(!summary.answer_text.contains("AI 모델 답변 없음"));
}

#[test]
fn chat_model_is_connected_only_with_a_real_binding() {
    let unbound = json!({
        "available": true, "mode": "rust-axum-native", "model": "deterministic-runtime"
    });
    let bound = json!({
        "available": true, "mode": "azure-openai-keyless", "model": "gpt-stub"
    });
    assert!(!chat_model_connected(&unbound));
    assert!(!chat_model_connected(&json!({ "available": true })));
    assert!(chat_model_connected(&bound));
}

#[test]
fn saved_canned_answers_are_shown_as_unanswered() {
    let mut session = json!({ "turns": [
        {
            "user_message": "감사 기록 몇 건이야?", "assistant_answer": CANNED,
            "model": "rust-axum-runtime", "measurement_status": "measured",
            "source": "operator-service", "trajectory": [{ "phase": "generation" }]
        },
        {
            "user_message": "질문", "assistant_answer": "실제 답변",
            "model": "gpt-stub", "measurement_status": "measured"
        }
    ]});
    mark_turns_without_model_answer(&mut session);
    let turns = &session["turns"];
    assert_eq!(turns[0]["measurement_status"], "not-measured");
    assert_eq!(turns[0]["trajectory"], json!([]));
    assert!(turns[0]["assistant_answer"]
        .as_str()
        .is_some_and(|a| a.contains("AI 모델 답변 없음")));
    assert_eq!(turns[1]["assistant_answer"], "실제 답변");
    assert_eq!(turns[1]["measurement_status"], "measured");
}

#[test]
fn every_unresolved_incident_state_counts_as_open() {
    use crate::repos::chat::is_open_incident_state;
    for open in ["open", "in_progress", "triaged", "mitigated"] {
        assert!(is_open_incident_state(open), "{open}");
    }
    assert!(!is_open_incident_state("resolved"));
    assert!(!is_open_incident_state(" Closed "));
}

#[tokio::test]
async fn stream_says_no_model_answered_when_the_service_sends_its_canned_reply(
) -> Result<(), String> {
    let mock_app = Router::new().route(
        "/chat/stream",
        post(|| async {
            let ev = Event::default()
                .event("done")
                .data(canned_done().to_string());
            Sse::new(stream::iter(vec![Ok::<Event, Infallible>(ev)]))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let state = AppState::from_repo_root(root, format!("http://{addr}"));
    let req = HttpRequest::builder()
        .method(Method::POST)
        .uri("/api/v1/chat/stream")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "request_id": "req-1", "message": "감사 기록 몇 건이야?" }).to_string(),
        ))
        .map_err(|e| e.to_string())?;
    let body = read_body_text(oneshot_ok(build_router(state), req).await).await?;
    server.abort();
    assert!(!body.contains("Verified Rust Axum"));
    assert!(body.contains("AI 모델 답변 없음"));
    assert!(body.contains("\"reason_code\":\"no_model_answer\""));
    assert!(!body.contains("\"measurement_state\":\"measured\""));
    assert!(!body.contains("\"status\":\"verified\""));
    Ok(())
}

#[test]
fn a_rewrite_replaces_the_streamed_draft() {
    let sse = "event: delta\ndata: {\"text\":\"draft\"}\n\nevent: restart\ndata: {}\n\nevent: delta\ndata: {\"text\":\"rewrite\"}\n\nevent: done\ndata: {\"model\":\"gpt-stub\"}\n\n";
    assert_eq!(parse_upstream_sse_payload(sse, 200).answer.as_deref(), Some("rewrite"));
}

#[test]
fn text_that_breaks_off_is_not_an_answer() {
    let part = "event: delta\ndata: {\"text\":\"There are no failed\"}\n\n";
    assert!(parse_upstream_sse_payload(part, 200).answer.is_none());
    let refused = format!("{part}event: error\ndata: {{\"error\":{{\"status\":429,\"code\":\"model_rate_limited\"}}}}\n\n");
    let result = parse_upstream_sse_payload(&refused, 200);
    assert!(result.answer.is_none());
    assert_eq!(result.status, MODEL_BUSY);
}

#[test]
fn a_reached_limit_is_named() {
    let error = "event: error\ndata: {\"error\":{\"status\":503,\"code\":\"model_budget_reached\"}}\n\n";
    let status = parse_upstream_sse_payload(error, 200).status;
    assert_eq!(status, MODEL_LIMIT);
    assert!(no_model_answer_notice(false, true, status).contains("사용량 한도"));
    assert!(no_model_answer_notice(true, true, status).contains("limit"));
}
