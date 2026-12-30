// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use tokio::io::AsyncReadExt;

#[tokio::test]
async fn manual_incident_lost_upstream_reply_does_not_fall_back_to_db() -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let db_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let db_addr = db_listener.local_addr().map_err(|e| e.to_string())?;
    let mut state = state_for_url(format!("http://{addr}"));
    let dsn = format!("postgres://test@{db_addr}/test");
    state.db = crate::db::DbHandle::from_dsn_opt(Some(&dsn), true);
    assert!(state.db.mutations_allowed());
    let lost_reply = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await?;
        let mut received = Vec::new();
        let mut chunk = [0; 1024];
        loop {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                return Ok(false);
            }
            received.extend_from_slice(&chunk[..n]);
            if received
                .windows(b"incident-replay-fixture".len())
                .any(|bytes| bytes == b"incident-replay-fixture")
            {
                return Ok::<_, std::io::Error>(true);
            }
        }
    });
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/operations/incidents")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer fixture")
        .body(Body::from(
            json!({
                "title": "Synthetic incident",
                "severity": "high",
                "subscription": "test-subscription",
                "resource": "test-resource",
                "vertical": "sre",
                "summary": "Synthetic incident for replay verification.",
                "idempotency_key": "incident-replay-fixture"
            })
            .to_string(),
        ))
        .map_err(|e| e.to_string())?;
    let response = send_oneshot(build_router(state), request).await;
    let received = tokio::time::timeout(std::time::Duration::from_secs(2), lost_reply)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    assert!(received, "Operator did not receive the keyed request");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = read_json(response).await?;
    assert_eq!(body["reason"], "incident_creation_outcome_unknown");
    assert_eq!(body["recorded"], false);
    assert_eq!(body["db_writes_enabled"], true);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), db_listener.accept())
            .await
            .is_err(),
        "the fallback attempted to reach PostgreSQL"
    );
    Ok(())
}
