// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::collections::BTreeMap;
use super::*;

fn compute_test_sig(secret: &str, ts: &str, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(b"v0:");
    ctx.update(ts.as_bytes());
    ctx.update(b":");
    ctx.update(body);
    let tag = ctx.sign();
    let mut hex = String::from("v0=");
    for b in tag.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

#[test]
fn slack_signature_verifies_hmac_and_rejects_replay() {
    let secret = "test-signing-secret-32bytes-value";
    let body = br#"{"type":"url_verification","challenge":"abc123"}"#;
    let now = 1_796_365_000_i64;
    let ts = now.to_string();
    let sig = compute_test_sig(secret, &ts, body);

    assert!(verify_slack_signature(secret, &ts, &sig, body, now));
    assert!(!verify_slack_signature(secret, &ts, &sig, body, now + 600));
    assert!(!verify_slack_signature("wrong-secret", &ts, &sig, body, now));
    assert!(!verify_slack_signature(secret, &ts, "v0=deadbeef", body, now));

    // A timestamp half the i64 range away must not wrap into the replay window.
    for far in [now.wrapping_add(i64::MIN), i64::MIN, i64::MAX] {
        let ts = far.to_string();
        let sig = compute_test_sig(secret, &ts, body);
        assert!(!verify_slack_signature(secret, &ts, &sig, body, now));
    }
}

#[tokio::test]
async fn slack_a1_interaction_denies_unmapped_and_records_mapped_principal() {
    let mut pmap = BTreeMap::new();
    pmap.insert(String::from("U0MAPPED01"), String::from("entra-oid-owner-1"));
    let state = SlackBidirectionalState::new(SlackRuntimeConfig {
        bot_token: None,
        signing_secret: Some(String::from("test-secret")),
        app_token: None,
        oauth_client_secret: None,
        default_channel_id: Some(String::from("C0C02MQB9J7")),
        console_chat_url: String::from("http://127.0.0.1:59999/api/v1/chat/ask"),
        console_public_url: String::from("http://127.0.0.1:5290"),
        console_url_is_local: true,
        principal_map: pmap,
    });

    let unmapped_payload = json!({
        "user": { "id": "U0STRANGER" },
        "channel": { "id": "C0C02MQB9J7" },
        "actions": [{ "action_id": "fdai_approve", "value": "appr-101" }]
    });
    let (st1, body1) = process_slack_interaction_payload(&state, &unmapped_payload).await;
    assert_eq!(st1, StatusCode::FORBIDDEN);
    assert_eq!(
        body1.get("error").and_then(Value::as_str),
        Some("unmapped_slack_principal")
    );

    let mapped_payload = json!({
        "user": { "id": "U0MAPPED01" },
        "channel": { "id": "C0C02MQB9J7" },
        "actions": [{ "action_id": "fdai_approve", "value": "appr-101" }]
    });
    let (st2, body2) = process_slack_interaction_payload(&state, &mapped_payload).await;
    assert_eq!(st2, StatusCode::CONFLICT, "only the Console records an approval");
    assert_eq!(body2["error"], "decide_in_console");
    assert_eq!(body2["recorded"], false);
    let mut test_card = mapped_payload.clone();
    test_card["actions"][0]["value"] = json!("test-approval-1");
    let (status, body) = process_slack_interaction_payload(&state, &test_card).await;
    assert_eq!((status, &body["recorded"]), (StatusCode::OK, &json!(false)));

    // An edition without the approval queue refuses decisions but still accepts alert ack.
    let lite = state.with_approvals_enabled(false);
    let (st3, body3) = process_slack_interaction_payload(&lite, &mapped_payload).await;
    assert_eq!(st3, StatusCode::FORBIDDEN);
    assert_eq!(
        body3.get("error").and_then(Value::as_str),
        Some("stencil_panel_disabled")
    );
    let ack_payload = json!({
        "user": { "id": "U0MAPPED01" },
        "channel": { "id": "C0C02MQB9J7" },
        "actions": [{ "action_id": "fdai_alert_ack", "value": "alert-1" }]
    });
    let (st4, body4) = process_slack_interaction_payload(&lite, &ack_payload).await;
    assert_eq!(st4, StatusCode::OK, "{body4}");
}

#[tokio::test]
async fn slack_chat_answers_only_mapped_users() {
    let state = SlackBidirectionalState::new(SlackRuntimeConfig {
        signing_secret: Some(String::from("test-secret")),
        principal_map: BTreeMap::from([(String::from("U0MAPPED01"), String::from("oid-1"))]),
        ..SlackRuntimeConfig::default()
    });
    for (user, event_id, key) in [
        ("U0STRANGER", "Ev1", "denied"),
        ("", "Ev2", "denied"),
        ("U0MAPPED01", "Ev3", "accepted"),
    ] {
        let dm = json!({
            "type": "event_callback",
            "event_id": event_id,
            "event": {
                "type": "message", "channel_type": "im", "user": user,
                "channel": "D01", "ts": event_id, "text": "status"
            }
        });
        let out = process_slack_event_payload(&state, &dm).await;
        assert!(out.get(key).is_some(), "{user}: {out}");
    }

    let body = "text=status&channel_id=C1&user_id=U0STRANGER";
    let ts = now_unix_secs().to_string();
    let mut headers = HeaderMap::new();
    let sig = compute_test_sig("test-secret", &ts, body.as_bytes());
    headers.insert("x-slack-request-timestamp", ts.parse().unwrap());
    headers.insert("x-slack-signature", sig.parse().unwrap());
    let resp = handle_slack_commands(State(state), headers, Bytes::from(body)).await;
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let reply: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(reply["text"], Denied::Unmapped.reply());
}

#[tokio::test]
async fn slack_events_handles_url_verification_and_deduplicates_event_id() {
    let state = SlackBidirectionalState::new(SlackRuntimeConfig {
        principal_map: BTreeMap::from([(String::from("U01"), String::from("oid-1"))]),
        ..SlackRuntimeConfig::default()
    });
    let challenge = json!({ "type": "url_verification", "challenge": "chal_xyz" });
    let out = process_slack_event_payload(&state, &challenge).await;
    assert_eq!(out.get("challenge").and_then(Value::as_str), Some("chal_xyz"));

    let mention = json!({
        "type": "event_callback",
        "event_id": "Ev001",
        "event": {
            "type": "app_mention",
            "user": "U01",
            "channel": "C0C02MQB9J7",
            "ts": "1796365000.000100",
            "text": "<@U0BOT> status"
        }
    });
    let first = process_slack_event_payload(&state, &mention).await;
    assert_eq!(first.get("accepted").and_then(Value::as_bool), Some(true));
    let dup = process_slack_event_payload(&state, &mention).await;
    assert_eq!(dup.get("duplicate").and_then(Value::as_bool), Some(true));
}

#[tokio::test]
async fn slack_admin_routes_fail_closed_without_auth_and_internal_dispatch_works() {
    use fdai_http_runtime::axum::http::HeaderValue;
    let state = SlackBidirectionalState::new(SlackRuntimeConfig::default());

    let unauth_test = handle_slack_send_test(State(state.clone()), HeaderMap::new(), None).await;
    assert!(matches!(
        unauth_test.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
    ));

    let unauth_oauth = handle_slack_oauth_exchange(
        State(state.clone()),
        HeaderMap::new(),
        Json(json!({ "code": "c", "client_id": "id", "redirect_uri": "https://example.com" })),
    )
    .await;
    assert!(matches!(
        unauth_oauth.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
    ));

    let unauth_disp = handle_internal_alert_dispatch(
        State(state.clone()),
        HeaderMap::new(),
        Json(json!({ "alerts": [] })),
    )
    .await;
    assert!(matches!(
        unauth_disp.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
    ));

    std::env::set_var("FDAI_OPERATOR_CONTROL_TOKEN", "slack-admin-test-tok");
    let mut hdrs = HeaderMap::new();
    hdrs.insert(
        "x-fdai-operator-token",
        HeaderValue::from_static("slack-admin-test-tok"),
    );
    let disp = handle_internal_alert_dispatch(
        State(state.clone()),
        hdrs,
        Json(json!({
            "alerts": [
                { "dedup_key": "k1", "source": "shield", "severity": "low", "scope": "s1", "title": "t", "body": "b" },
                { "dedup_key": "k2", "source": "shield", "severity": "critical", "scope": "s1", "title": "t", "body": "b" },
                { "dedup_key": "k2", "source": "shield", "severity": "critical", "scope": "s1", "title": "t", "body": "b" }
            ]
        })),
    )
    .await;
    assert_eq!(disp.status(), StatusCode::OK);
    assert_eq!(
        disp.headers().get("cache-control").and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let skipped = state
        .ledger
        .read()
        .map(|g| g.security_alerts_skipped_unconfigured)
        .unwrap_or(0);
    assert_eq!(skipped, 1);
    // Unconfigured Slack MUST NOT poison alert_cooldowns.
    let tracked = state
        .ledger
        .read()
        .map(|g| g.alert_cooldowns.len())
        .unwrap_or(99);
    assert_eq!(tracked, 0);

    // Slack response validation must reject HTTP 200 ok:false and classify ratelimited as retryable.
    assert!(validate_slack_post_response(&json!({ "ok": true })).is_ok());
    assert_eq!(
        validate_slack_post_response(&json!({ "ok": false, "error": "channel_not_found" })),
        Err(String::from("slack_api_channel_not_found"))
    );
    assert!(is_retryable_slack_error("slack_api_ratelimited"));
    assert!(is_retryable_slack_error("slack_http_503"));
    assert!(!is_retryable_slack_error("slack_api_channel_not_found"));
    assert!(!is_retryable_slack_error("slack_http_400"));
}
