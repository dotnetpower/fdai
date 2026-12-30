// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_contracts::subscription_security::{
    SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
};
use fdai_domain_core::subscription_security_shield::evaluate_subscription_defense;

#[tokio::test]
async fn threat_intel_projection_returns_not_measured_before_sync_and_measured_after_auth_sync(
) -> Result<(), String> {
    use fdai_http_runtime::http_body_util::{BodyExt, Full};
    use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
    use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

    let state = SubscriptionShieldProjectionState::new(Some(String::from("op-ti-secret")));
    let app = build_subscription_shield_projection_routes(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

    // 1. Unauthenticated read fails closed (401)
    let unauth = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules"
        ))
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let unauth_resp = client.request(unauth).await.map_err(|e| e.to_string())?;
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

    // 2. Authenticated read before sync returns honest not-measured
    let pre = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules"
        ))
        .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let pre_resp = client.request(pre).await.map_err(|e| e.to_string())?;
    assert_eq!(pre_resp.status(), StatusCode::OK);
    let pre_bytes = pre_resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let pre_json: Value =
        fdai_http_runtime::serde_json::from_slice(&pre_bytes).map_err(|e| e.to_string())?;
    assert_eq!(pre_json["measurement_status"], "not-measured");

    // 3. Authenticated sync + read returns measured payload
    let sync_req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/sync"
        ))
        .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "rules": [{ "pattern_id": "ti-cve-2026-77101", "status": "active" }],
                "active_hot_cves": { "CVE-2026-77101": 1_900_000_000_000_i64 }
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    let sync_resp = client.request(sync_req).await.map_err(|e| e.to_string())?;
    assert_eq!(sync_resp.status(), StatusCode::OK);

    let post = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules"
        ))
        .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let post_resp = client.request(post).await.map_err(|e| e.to_string())?;
    assert_eq!(post_resp.status(), StatusCode::OK);
    let post_bytes = post_resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let post_json: Value =
        fdai_http_runtime::serde_json::from_slice(&post_bytes).map_err(|e| e.to_string())?;
    assert_eq!(post_json["measurement_status"], "measured");
    assert_eq!(post_json["count"], 1);
    assert_eq!(post_json["rules"][0]["pattern_id"], "ti-cve-2026-77101");

    // 4. Reject malformed rules without pattern_id (400)
    let bad_sync = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/sync"
        ))
        .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({ "rules": [{ "status": "active" }] }).to_string(),
        )))
        .map_err(|e| e.to_string())?;
    let bad_resp = client.request(bad_sync).await.map_err(|e| e.to_string())?;
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn projection_store_fails_closed_on_sync_auth_and_tracks_choke_points() -> Result<(), String> {
    let state = SubscriptionShieldProjectionState::new(Some(String::from("sync-secret")));
    let empty_headers = HeaderMap::new();
    assert!(matches!(
        state.verify_sync_token(&empty_headers),
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    assert!(matches!(
        state.verify_read_or_sync_auth(&empty_headers).await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    let mut forged_bearer = HeaderMap::new();
    forged_bearer.insert(
        header::AUTHORIZATION,
        "Bearer aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".parse().expect("header"),
    );
    assert!(
        state.verify_read_or_sync_auth(&forged_bearer).await.is_err(),
        "arbitrary unverified 16+ char Bearer string MUST be rejected fail-closed"
    );

    let mut snap = SubscriptionSecuritySnapshot::new("sub-op-01", 1_750_000_200_000);
    let mut kv = SecurityNode::hardened_default(
        "kv-1",
        SecurityNodeKind::KeyVault,
        "Microsoft.KeyVault/vaults",
        "rg-1",
        "kv-prod-1",
    );
    kv.is_crown_jewel = true;
    kv.public_network_access_enabled = true;
    kv.purge_protection_enabled = false;
    snap.nodes.push(kv);

    let assessment = evaluate_subscription_defense(&snap);
    state
        .upsert_projection(assessment)
        .map_err(String::from)?;

    let guard = state
        .store
        .read()
        .map_err(|_| String::from("lock failed"))?;
    let stored = guard
        .assessments
        .get("sub-op-01")
        .ok_or_else(|| String::from("missing projection"))?;
    assert!(!stored.choke_points.is_empty());
    assert!(!stored.notifications.is_empty());
    Ok(())
}

#[test]
fn hot_causal_projection_rejects_tampered_invariants_and_stores_valid_report(
) -> Result<(), String> {
    let state = SubscriptionShieldProjectionState::new(Some(String::from("sync-secret")));
    let mut bad = AzureResourceHotCausalReportContract {
        schema_version: String::from("1.0.0"),
        subscription_id: String::from("sub-hot-01"),
        epistemic_empty_status: String::from("verified_empty"),
        execution_authority: true,
        ..Default::default()
    };
    assert!(state.upsert_hot_causal_report(bad.clone()).is_err());

    bad.execution_authority = false;
    bad.self_reward = 0.25;
    assert!(state.upsert_hot_causal_report(bad.clone()).is_err());

    bad.self_reward = 0.0;
    state
        .upsert_hot_causal_report(bad)
        .map_err(String::from)?;
    let guard = state
        .store
        .read()
        .map_err(|_| String::from("lock failed"))?;
    assert!(guard.hot_causal_reports.contains_key("sub-hot-01"));

    let resp = json_no_store(StatusCode::OK, json!({ "ok": true }));
    assert_eq!(
        resp.headers().get(header::X_FRAME_OPTIONS).and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("default-src 'none'; frame-ancestors 'none'")
    );
    Ok(())
}

#[tokio::test]
async fn multi_surface_coverage_sync_projects_to_overview_and_subscription_detail_with_fail_closed_auth(
) -> Result<(), String> {
    use fdai_http_runtime::http_body_util::{BodyExt, Full};
    use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
    use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

    let state = SubscriptionShieldProjectionState::new(Some(String::from("op-ms-secret")));
    let snap = SubscriptionSecuritySnapshot::new("sub-ms-01", 1_760_000_000_000);
    state
        .upsert_projection(evaluate_subscription_defense(&snap))
        .map_err(String::from)?;

    let app = build_subscription_shield_projection_routes(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

    let unauth_req = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/multi-surface/sync"))
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(json!({"subscription_id": "sub-ms-01", "multi_surface_coverage": {}}).to_string())))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(unauth_req).await.map_err(|e| e.to_string())?.status(), StatusCode::UNAUTHORIZED);

    let sync_req = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/multi-surface/sync"))
        .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "subscription_id": "sub-ms-01",
                "multi_surface_coverage": {
                    "complete_coverage": false,
                    "blind_spots": ["defender_xdr_edr_identity:SkippedUnconfigured"],
                    "discovered_workspaces": ["00000000-0000-0000-0000-000000000777"]
                }
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(sync_req).await.map_err(|e| e.to_string())?.status(), StatusCode::OK);

    let ov_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/overview"))
        .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let ov_resp = client.request(ov_req).await.map_err(|e| e.to_string())?;
    assert_eq!(ov_resp.status(), StatusCode::OK);
    let ov_bytes = ov_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
    let ov_json: Value = fdai_http_runtime::serde_json::from_slice(&ov_bytes).map_err(|e| e.to_string())?;
    assert_eq!(ov_json["multi_surface_observed_subscriptions"], json!(1));
    assert_eq!(ov_json["subscriptions_with_blind_spots"], json!(1));
    assert_eq!(ov_json["blind_spot_count"], json!(1));
    assert_eq!(ov_json["subscriptions"][0]["multi_surface_coverage"]["complete_coverage"], json!(false));

    let det_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/subscriptions/sub-ms-01"))
        .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let det_resp = client.request(det_req).await.map_err(|e| e.to_string())?;
    assert_eq!(det_resp.status(), StatusCode::OK);
    let det_bytes = det_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
    let det_json: Value = fdai_http_runtime::serde_json::from_slice(&det_bytes).map_err(|e| e.to_string())?;
    assert_eq!(det_json["multi_surface_coverage"]["discovered_workspaces"][0], json!("00000000-0000-0000-0000-000000000777"));

    let bad_ont = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/ontology-hot/sync"))
        .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "subscription_id": "sub-ms-01",
                "ontology_causal_hot": {
                    "entities_count": 3,
                    "hot_awareness_ignited": true,
                    "execution_authority": true,
                    "phenomenal_consciousness_proven": false
                }
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(bad_ont).await.map_err(|e| e.to_string())?.status(), StatusCode::BAD_REQUEST);

    let good_ont = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/ontology-hot/sync"))
        .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "subscription_id": "sub-ms-01",
                "ontology_causal_hot": {
                    "subscription_id": "sub-ms-01",
                    "entities_count": 3,
                    "entity_kinds": ["AgenticKillchainEvent", "CloudZeroDayAnomaly"],
                    "hot_awareness_ignited": true,
                    "hot_adjusted_verdict": "hil",
                    "execution_authority": false,
                    "phenomenal_consciousness_proven": false
                }
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(good_ont).await.map_err(|e| e.to_string())?.status(), StatusCode::OK);

    let det2_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/subscriptions/sub-ms-01"))
        .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let det2_resp = client.request(det2_req).await.map_err(|e| e.to_string())?;
    let det2_bytes = det2_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
    let det2_json: Value = fdai_http_runtime::serde_json::from_slice(&det2_bytes).map_err(|e| e.to_string())?;
    assert_eq!(det2_json["ontology_causal_hot"]["hot_awareness_ignited"], json!(true));
    assert_eq!(det2_json["ontology_causal_hot"]["entities_count"], json!(3));

    srv.abort();
    Ok(())
}

#[tokio::test]
async fn projection_checkpoint_and_internal_inbox_alerts_survive_restart_and_surface_without_slack()
-> Result<(), String> {
    use fdai_http_runtime::http_body_util::{BodyExt, Full};
    use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
    use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

    let cp_path = std::env::temp_dir().join(format!(
        "fdai-op-proj-cp-{}-{}.json",
        std::process::id(),
        fdai_contracts::digest::now_unix_secs()
    ));
    let _ = std::fs::remove_file(&cp_path);

    let state1 = SubscriptionShieldProjectionState::new(Some(String::from("cp-tok")))
        .with_checkpoint_path(cp_path.clone());
    let slack1 = crate::slack_bidirectional_gateway::SlackBidirectionalState::new(
        crate::slack_bidirectional_gateway::SlackRuntimeConfig::default(),
    )
    .with_projection_sink(state1.clone());

    let app1 = build_subscription_shield_projection_routes(state1.clone())
        .merge(crate::slack_bidirectional_gateway::build_slack_bidirectional_routes(slack1));
    let listener1 = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr1 = listener1.local_addr().map_err(|e| e.to_string())?;
    let srv1 = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener1, app1).await;
    });

    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    std::env::set_var("FDAI_OPERATOR_CONTROL_TOKEN", "cp-tok");
    let dispatch_req = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr1}/internal/integrations/slack/alerts/dispatch"))
        .header(HEADER_OPERATOR_TOKEN, "cp-tok")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "alerts": [
                    {
                        "dedup_key": "forseti:rule-1:res-1",
                        "source": "pantheon_forseti_opa",
                        "severity": "critical",
                        "scope": "sub-prod-01",
                        "title": "Public storage container exposed",
                        "body": "OPA T0 rule denied anonymous blob access",
                        "recommended_action": "disable_public_blob_access",
                        "requires_hil_approval": true
                    }
                ]
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    let disp_resp = client.request(dispatch_req).await.map_err(|e| e.to_string())?;
    assert_eq!(disp_resp.status(), StatusCode::OK);
    srv1.abort();

    let state2 = SubscriptionShieldProjectionState::new(Some(String::from("cp-tok")))
        .with_checkpoint_path(cp_path.clone());
    let app2 = build_subscription_shield_projection_routes(state2);
    let listener2 = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr2 = listener2.local_addr().map_err(|e| e.to_string())?;
    let srv2 = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener2, app2).await;
    });

    let inbox_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://{addr2}/api/v1/operator/security/subscription-shield/inbox-alerts"))
        .header(HEADER_OPERATOR_TOKEN, "cp-tok")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let inbox_resp = client.request(inbox_req).await.map_err(|e| e.to_string())?;
    assert_eq!(inbox_resp.status(), StatusCode::OK);
    let bytes = inbox_resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let body: Value =
        fdai_http_runtime::serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(body["measurement_status"], json!("measured"));
    assert_eq!(body["count"], json!(1));
    assert_eq!(body["alerts"][0]["subscription_id"], json!("sub-prod-01"));
    assert_eq!(
        body["alerts"][0]["alert"]["dedup_key"],
        json!("forseti:rule-1:res-1")
    );

    srv2.abort();
    let _ = std::fs::remove_file(&cp_path);
    Ok(())
}

#[tokio::test]
async fn inbox_alert_lifecycle_ack_snooze_resolve_reopen_and_constitutional_floor_snooze_block(
) -> Result<(), String> {
    use fdai_http_runtime::http_body_util::{BodyExt, Full};
    use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
    use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

    let cp_path = std::env::temp_dir().join(format!(
        "fdai-op-disp-cp-{}-{}.json",
        std::process::id(),
        fdai_contracts::digest::now_unix_secs()
    ));
    let _ = std::fs::remove_file(&cp_path);

    let state = SubscriptionShieldProjectionState::new(Some(String::from("disp-tok")))
        .with_checkpoint_path(cp_path.clone());
    state.record_internal_alerts(vec![
        SubscriptionShieldProjectionState::build_internal_inbox_alert(
            "pantheon_forseti_opa",
            "sub-disp-01",
            "forseti:storage-pub-01",
            fdai_contracts::subscription_security::AttackPathSeverity::Critical,
            "Public storage exposed",
            "Blob container allows anonymous read",
            "disable_public_access",
            true,
        ),
        SubscriptionShieldProjectionState::build_internal_inbox_alert(
            "subscription_shield_watchdog",
            "sub-disp-01",
            "inv:SILENT:sub-disp-01:arg-delta-collector:sub-disp-01",
            fdai_contracts::subscription_security::AttackPathSeverity::Critical,
            "Sensor heartbeat lost",
            "Mandatory collector silent",
            "verify_uami_rbac",
            true,
        ),
    ]);

    let mut slack_cfg = crate::slack_bidirectional_gateway::SlackRuntimeConfig::default();
    slack_cfg
        .principal_map
        .insert(String::from("U_ADMIN_1"), String::from("admin@contoso.test"));
    let slack = crate::slack_bidirectional_gateway::SlackBidirectionalState::new(slack_cfg)
        .with_projection_sink(state.clone());

    let app = build_subscription_shield_projection_routes(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();

    // 1. Unauthenticated action fails closed (401)
    let unauth = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/inbox-alerts/action"))
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({"subscription_id": "sub-disp-01", "dedup_key": "forseti:storage-pub-01", "action": "ack"}).to_string(),
        )))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(unauth).await.map_err(|e| e.to_string())?.status(), StatusCode::UNAUTHORIZED);

    // 2. Snoozing locked constitutional floor (inv:SILENT:) MUST fail closed with 409
    let bad_snooze = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/inbox-alerts/action"))
        .header(HEADER_OPERATOR_TOKEN, "disp-tok")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "subscription_id": "sub-disp-01",
                "dedup_key": "inv:SILENT:sub-disp-01:arg-delta-collector:sub-disp-01",
                "action": "snooze",
                "snooze_secs": 3600
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(bad_snooze).await.map_err(|e| e.to_string())?.status(), StatusCode::CONFLICT);

    // 3. Slack interactive `fdai_alert_ack` acknowledges the alert and preserves visibility with disposition metadata
    let (st_ack, val_ack) = crate::slack_bidirectional_gateway::process_slack_interaction_payload(
        &slack,
        &json!({
            "user": { "id": "U_ADMIN_1" },
            "actions": [{ "action_id": "fdai_alert_ack", "value": "sub-disp-01::forseti:storage-pub-01" }]
        }),
    )
    .await;
    assert_eq!(st_ack, StatusCode::OK);
    assert_eq!(val_ack["decision"], json!("acknowledged"));

    // 4. Snoozing non-constitutional alert hides it from active inbox and reports suppressed count
    let ok_snooze = Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/inbox-alerts/action"))
        .header(HEADER_OPERATOR_TOKEN, "disp-tok")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            json!({
                "subscription_id": "sub-disp-01",
                "dedup_key": "forseti:storage-pub-01",
                "action": "snooze",
                "snooze_secs": 1800,
                "reason": "maintenance window"
            })
            .to_string(),
        )))
        .map_err(|e| e.to_string())?;
    assert_eq!(client.request(ok_snooze).await.map_err(|e| e.to_string())?.status(), StatusCode::OK);

    let inbox_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/inbox-alerts"))
        .header(HEADER_OPERATOR_TOKEN, "disp-tok")
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let inbox_resp = client.request(inbox_req).await.map_err(|e| e.to_string())?;
    let bytes = inbox_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
    let inbox_json: Value = fdai_http_runtime::serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(inbox_json["count"], json!(1));
    assert_eq!(inbox_json["suppressed_by_disposition_count"], json!(1));

    // 5. Auto-resolve removes stale internal alert completely
    let cleared = state.auto_resolve_internal_alert("sub-disp-01", "sub-disp-01:forseti:storage-pub-01:resolved");
    assert_eq!(cleared, 1);

    // 6. Restart restores persisted dispositions cleanly
    let reloaded = SubscriptionShieldProjectionState::new(Some(String::from("disp-tok")))
        .with_checkpoint_path(cp_path.clone());
    assert!(reloaded.store.read().map(|g| g.internal_alerts.len()).unwrap_or(99) == 1);

    srv.abort();
    let _ = std::fs::remove_file(&cp_path);
    Ok(())
}

#[tokio::test]
async fn inbox_alert_mutation_denies_reader_role_and_binds_contributor_subject() -> Result<(), String> {
    use fdai_http_runtime::base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use std::collections::BTreeMap;

    let secret = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let mut env = BTreeMap::new();
    env.insert(String::from("FDAI_ENTRA_TENANT_ID"), String::from("tenant-1"));
    env.insert(String::from("FDAI_API_AUDIENCE"), String::from("api://app-1"));
    env.insert(String::from("FDAI_EASY_AUTH_ASSERTION_KEY"), String::from(secret));
    let auth = fdai_http_runtime::OperatorAuthenticator::from_env_map(&env, None)?;
    let state = SubscriptionShieldProjectionState::new(Some(String::from("disp-tok")));

    let mint_role = |oid: &str, role: &str| -> Result<HeaderMap, String> {
        let principal = json!({
            "auth_typ": "aad",
            "claims": [
                {"typ": "http://schemas.microsoft.com/identity/claims/objectidentifier", "val": oid},
                {"typ": "roles", "val": role}
            ]
        });
        let jwt = fdai_http_runtime::auth::mint_easy_auth_assertion_jwt(
            secret,
            &B64.encode(principal.to_string()),
            None,
            None,
            None,
        )
        .ok_or_else(|| String::from("failed to mint assertion"))?;
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {jwt}").parse().map_err(|e: fdai_http_runtime::axum::http::header::InvalidHeaderValue| e.to_string())?,
        );
        Ok(h)
    };

    // Reader MUST be denied with 403 insufficient_operator_role
    let reader_hdrs = mint_role("oid-reader-1", "Reader")?;
    assert_eq!(
        state.verify_mutation_or_sync_auth_with_authenticator(&reader_hdrs, Some(&auth)).await,
        Err((StatusCode::FORBIDDEN, "insufficient_operator_role"))
    );

    // Contributor MUST succeed and return verified subject_id
    let contrib_hdrs = mint_role("oid-contrib-1", "Contributor")?;
    assert_eq!(
        state.verify_mutation_or_sync_auth_with_authenticator(&contrib_hdrs, Some(&auth)).await,
        Ok(Some(String::from("oid-contrib-1")))
    );

    // Owner MUST succeed and return verified subject_id
    let owner_hdrs = mint_role("oid-owner-1", "Owner")?;
    assert_eq!(
        state.verify_mutation_or_sync_auth_with_authenticator(&owner_hdrs, Some(&auth)).await,
        Ok(Some(String::from("oid-owner-1")))
    );

    Ok(())
}

#[test]
fn locked_constitutional_floor_protects_ap25_ap30_and_rule_outcomes_track_ap27_to_ap30() {
    use fdai_contracts::subscription_security::{
        AttackPathFinding, AttackPathSeverity, SubscriptionDefenseAssessment,
    };
    assert!(is_locked_constitutional_alert_key("sub-1:AP-25:la-ws-1:la-ws-1"));
    assert!(is_locked_constitutional_alert_key("sub-1:AP-30:pipeline:pipeline"));
    assert!(is_locked_constitutional_alert_key("sub-shield.ap-30"));
    assert!(!is_locked_constitutional_alert_key("sub-1:AP-04:aks-1:aks-1"));

    let mut assessments = BTreeMap::new();
    let mk_finding = |sig: &str, target: &str| AttackPathFinding {
        finding_id: format!("f-{sig}"),
        signature_id: sig.to_string(),
        severity: AttackPathSeverity::Critical,
        confidence_bps: 9600,
        is_active_attack_chain: true,
        is_canary_tripwire: false,
        hop_node_ids: vec!["actor".to_string(), target.to_string()],
        hop_relations: Vec::new(),
        mitre_techniques: vec!["T1562".to_string()],
        blast_radius_score: 95,
        choke_point_node_id: target.to_string(),
        target_crown_jewel_id: target.to_string(),
        entry_node_id: "actor".to_string(),
        recommended_action_type: "tool.file-security-followup".to_string(),
        requires_hil_approval: true,
        autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
        summary_en: String::new(),
        summary_ko: String::new(),
        evidence_digest_fnv1a: 0,
    };
    assessments.insert(
        "sub-1".to_string(),
        SubscriptionDefenseAssessment {
            schema_version: "1".to_string(),
            subscription_id: "sub-1".to_string(),
            observed_at_ms: 1_760_000_000_000,
            evaluated_resources: 10,
            evaluated_edges: 4,
            evaluated_signals: 4,
            attack_paths: vec![
                mk_finding("AP-27", "ex-1"),
                mk_finding("AP-28", "nsg-1"),
                mk_finding("AP-29", "st-1"),
                mk_finding("AP-30", "pipe-1"),
            ],
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 40,
            posture_grade: "ACTIVE_THREAT".to_string(),
            stale_evidence_abstained: false,
            abstention_reason: None,
        },
    );
    let payload = build_rule_outcomes_payload(&assessments);
    for sig in ["AP-27", "AP-28", "AP-29", "AP-30"] {
        assert_eq!(
            payload.pointer(&format!("/outcomes_by_signature/{sig}/violated")).and_then(Value::as_u64),
            Some(1),
            "expected violated=1 for {sig} in rule-outcomes payload"
        );
        // The nine other resources were never judged against this rule.
        assert_eq!(
            payload.pointer(&format!("/outcomes_by_signature/{sig}/compliant")).and_then(Value::as_u64),
            Some(0),
        );
    }
}
