// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the console sends to the Core, and what it says about the answer.

use super::*;
use std::sync::{Arc, Mutex};

type Sent = Arc<Mutex<Vec<(String, Option<String>, Value)>>>;

/// A Core that stores every request that has the key in the header, like the real one.
async fn fake_core(answer: Value) -> (String, Sent) {
    let sent = Sent::default();
    let seen = Arc::clone(&sent);
    let app = Router::new().fallback(move |request: Request<Body>| {
        let (seen, answer) = (Arc::clone(&seen), answer.clone());
        async move {
            // The console also asks who is signed in.
            if request.method() != axum::http::Method::POST {
                return (StatusCode::NOT_FOUND, Json(Value::Null));
            }
            let path = request.uri().path().to_string();
            let key = request.headers().get("idempotency-key");
            let key = key.and_then(|key| key.to_str().ok()).map(ToString::to_string);
            let body = axum::body::to_bytes(request.into_body(), 65_536).await.expect("body");
            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let status = if key.is_some() { StatusCode::ACCEPTED } else { StatusCode::BAD_REQUEST };
            seen.lock().expect("sent").push((path, key, body));
            (status, Json(answer))
        }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, sent)
}

async fn post(url: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let mut state = state_for_url(url.to_string());
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = send_oneshot(build_router(state), request).await;
    (response.status(), read_json(response).await.expect("JSON"))
}

#[tokio::test]
async fn every_write_to_the_core_has_its_key_in_the_header() {
    let receipt = json!({"recorded": true, "dispatch_status": "applied", "approval_id": "HIL-INC-1"});
    let (url, sent) = fake_core(receipt).await;
    let note = |action: &str| {
        json!({"correlation_id": "corr-1", "action": action, "reason": "handled by hand",
            "target_status": if action == "triage_status" { Some("resolved") } else { None },
            "idempotency_key": format!("key-{action}")})
    };
    let interventions = "/api/v1/operations/incidents/intervention";
    for action in ["guidance", "close", "triage_status"] {
        let (status, body) = post(&url, interventions, note(action)).await;
        assert_eq!((status, &body["dispatch_status"]), (StatusCode::OK, &json!("applied")), "{body}");
        let (path, key, sent_body) = sent.lock().expect("sent").pop().expect("request");
        assert_eq!(path, "/incidents/corr-1/interventions");
        assert_eq!(key, Some(format!("key-{action}")));
        assert_eq!(sent_body["target_status"], note(action)["target_status"]);
    }

    // Without a key from the page the console makes one, and sends the same in both places.
    let mut unnamed = note("guidance");
    unnamed["idempotency_key"] = Value::Null;
    assert_eq!(post(&url, interventions, unnamed).await.0, StatusCode::OK);
    let (_, key, body) = sent.lock().expect("sent").pop().expect("request");
    assert_eq!(key.as_deref(), body["idempotency_key"].as_str());
    assert!(key.is_some());

    let request = json!({"correlation_id": "corr-1", "action_type": "ops.start-vm",
        "target_resource_ref": "vm-1", "reason": "The VM is down", "idempotency_key": "key-ask"});
    let (status, body) = post(&url, "/api/v1/operations/incidents/hil-request", request).await;
    assert_eq!((status, &body["approval_id"]), (StatusCode::OK, &json!("HIL-INC-1")), "{body}");
    let (_, key, body) = sent.lock().expect("sent").pop().expect("request");
    assert_eq!((key.as_deref(), &body["action"]), (Some("key-ask"), &json!("hil_request")));

    // A person chooses the vulnerabilities of a firewall rule. The values of every other action
    // come from the judgment of the agents, whatever the page sends.
    let chosen = json!({"cves": ["CVE-2026-105519"], "effect": "log"});
    for (action, expected) in [("remediate.add-waf-rule", &chosen), ("ops.start-vm", &Value::Null)] {
        let request = json!({"correlation_id": "corr-1", "action_type": action, "parameters": chosen,
            "target_resource_ref": "waf-1", "reason": "Until the patch", "idempotency_key": "key-waf"});
        let (status, body) = post(&url, "/api/v1/operations/incidents/hil-request", request).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (_, _, body) = sent.lock().expect("sent").pop().expect("request");
        assert_eq!(&body["parameters"], expected, "{action}");
    }

    let decision = json!({"approval_id": "HIL-1", "decision": "approve", "reason": "checked it",
        "idempotency_key": "key-decision"});
    let _ = post(&url, "/api/v1/operations/hil-queue/decision", decision).await;
    let incident = json!({"title": "A new incident", "severity": "high", "vertical": "sre",
        "subscription": "sub-1", "resource": "vm-1", "summary": "The VM does not answer.",
        "idempotency_key": "key-incident"});
    let _ = post(&url, "/api/v1/operations/incidents", incident).await;
    let sent = sent.lock().expect("sent");
    let keys: Vec<_> = sent.iter().map(|(_, key, _)| key.as_deref().unwrap_or("none")).collect();
    assert_eq!(keys, ["key-decision", "key-incident"], "{sent:?}");
}

#[tokio::test]
async fn a_request_that_nothing_handles_is_not_shown_as_done() {
    let (url, _) = fake_core(json!({"recorded": true, "dispatch_status": "no_consumer"})).await;
    let request = json!({"correlation_id": "corr-1", "action": "dev_exception", "reason": "only a test"});
    let (_, body) = post(&url, "/api/v1/operations/incidents/intervention", request).await;
    assert_eq!(body["dispatch_status"], "no_consumer", "{body}");
    assert!(TEMPLATE.contains(r#"res.data.dispatch_status === "no_consumer""#));
}
