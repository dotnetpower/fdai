
use super::*;
use crate::build_router;
use axum::body::Body;
use axum::http::Request as HttpRequest;
use std::path::PathBuf;
use tower::ServiceExt;

fn offline_state() -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    // Reserved unreachable loopback port for deterministic offline fallback tests.
    AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string())
}

async fn read_json(resp: Response) -> Option<Value> {
    let bytes = resp.into_body().collect().await.ok()?.to_bytes();
    serde_json::from_slice::<Value>(&bytes).ok()
}

#[tokio::test]
async fn settings_persistence_failure_is_retryable_and_redacts_database_details() {
    for (error, reason) in [
        ("runtime_5432_write_guard", "runtime_5432_write_guard"),
        ("database transport detail fixture", "database_write_failed"),
    ] {
        let response = settings_persistence_failure("settings-general", error);
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = read_json(response).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("persisted")),
            Some(&json!(false))
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("error")),
            Some(&json!("settings_persistence_failed"))
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("reason")),
            Some(&json!(reason))
        );
    }
}

#[test]
fn settings_iana_timezone_validation_rejects_invalid_and_traversal() {
    assert!(is_valid_iana_timezone("Asia/Seoul"));
    assert!(is_valid_iana_timezone("UTC"));
    assert!(is_valid_iana_timezone("Etc/UTC"));
    assert!(is_valid_iana_timezone("America/New_York"));
    assert!(!is_valid_iana_timezone(""));
    assert!(!is_valid_iana_timezone("KST"));
    assert!(!is_valid_iana_timezone("Foo/Bar"));
    assert!(!is_valid_iana_timezone("../etc/passwd"));
    assert!(!is_valid_iana_timezone("Asia/NotARealCity_XYZ"));
}

#[test]
fn settings_webhook_masking_and_t2_publisher_separation() {
    let masked = mask_webhook_url(
        "https://hooks.slack.com/services/T00SECRET/B00SECRET/supersecret4c10?token=abc",
    );
    assert!(masked.starts_with("https://hooks.slack.com/services/****"));
    assert!(!masked.contains("supersecret"));
    assert!(!masked.contains("token=abc"));

    assert!(has_distinct_t2_publishers(
        "openai:gpt-5-reasoning",
        "anthropic:claude-sonnet-4.5"
    ));
    assert!(!has_distinct_t2_publishers(
        "openai:gpt-5-reasoning",
        "openai:o3-mini-verifier"
    ));
}

#[tokio::test]
async fn settings_all_get_endpoints_return_200_with_safe_fallback() {
    let app = build_router(offline_state());
    for uri in [
        "/settings",
        "/api/v4/settings/summary",
        "/api/v4/settings/overlay",
        "/api/v4/settings/general",
        "/api/v4/settings/environment",
        "/api/v4/settings/models",
        "/api/v4/settings/runtime",
        "/api/v4/settings/iam",
        "/api/v4/settings/integrations",
        "/api/v4/settings/diagnostics",
        "/api/v4/settings/memory?scope=all&q=prod",
    ] {
        let req = HttpRequest::builder().uri(uri).body(Body::empty());
        assert!(req.is_ok(), "failed to build request for {uri}");
        if let Ok(req) = req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {uri}");
        }
    }
}

#[tokio::test]
async fn settings_general_patch_validates_iana_timezone_and_briefing_hour() {
    let app = build_router(offline_state());

    let bad_tz = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/general")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "timezone": "Invalid/Not_A_Zone", "briefing_hour": 9 }).to_string(),
        ));
    assert!(bad_tz.is_ok());
    if let Ok(req) = bad_tz {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("error")).and_then(Value::as_str),
            Some("invalid_timezone")
        );
    }

    let good = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/general")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "locale": "ko",
                "answer_detail": "standard",
                "answer_format": "mixed",
                "timezone": "Asia/Seoul",
                "briefing_hour": 9
            })
            .to_string(),
        ));
    assert!(good.is_ok());
    if let Ok(req) = good {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
            Some(true)
        );
    }
}

#[tokio::test]
async fn settings_runtime_patch_enforces_invariants_and_risk_ack() {
    let app = build_router(offline_state());

    // Attempting to disable Shadow invariant must fail with 400.
    let disable_shadow = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/runtime")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "shadow_default": false }).to_string()));
    assert!(disable_shadow.is_ok());
    if let Ok(req) = disable_shadow {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // High-impact change without risk_acknowledged=true must fail with 422.
    let no_ack = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/runtime")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "autonomy_profile": "single-operator-prod",
                "risk_acknowledged": false
            })
            .to_string(),
        ));
    assert!(no_ack.is_ok());
    if let Ok(req) = no_ack {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    // High-impact change with explicit risk_acknowledged=true passes validation.
    let with_ack = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/runtime")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "autonomy_profile": "single-operator-prod",
                "approval_expiry_min": 30,
                "turn_budget_sec": 60,
                "batch_concurrency": 2,
                "availability_policy": { "enabled": true, "window_sec": 120 },
                "risk_acknowledged": true
            })
            .to_string(),
        ));
    assert!(with_ack.is_ok());
    if let Ok(req) = with_ack {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn settings_iam_decision_blocks_self_approval_and_short_reason() {
    let app = build_router(offline_state());

    let self_approve = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/decisions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "request_id": "req-iam-105",
                "decision": "approve",
                "reason": "Self approval must always be blocked by policy.",
                "actor_subject_id": "ops.owner@org",
                "requester_subject_id": "ops.owner@org"
            })
            .to_string(),
        ));
    assert!(self_approve.is_ok());
    if let Ok(req) = self_approve {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    let short_reason = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/decisions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "request_id": "req-iam-104",
                "decision": "approve",
                "reason": "too short",
                "actor_subject_id": "kim.lead@org",
                "requester_subject_id": "park.sre@org"
            })
            .to_string(),
        ));
    assert!(short_reason.is_ok());
    if let Ok(req) = short_reason {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn settings_integrations_test_masks_url_and_blocks_ssrf() {
    let app = build_router(offline_state());

    let ssrf = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/integrations/test")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "channel": "Teams Operations Webhook",
                "webhook_url": "http://169.254.169.254/latest/meta-data/"
            })
            .to_string(),
        ));
    assert!(ssrf.is_ok());
    if let Ok(req) = ssrf {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let ok_test = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/integrations/test")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "channel": "Slack Incident Webhook",
                "webhook_url": "https://hooks.slack.com/services/T00DEMO/B00DEMO/secret9999"
            })
            .to_string(),
        ));
    assert!(ok_test.is_ok());
    if let Ok(req) = ok_test {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        let masked = body
            .as_ref()
            .and_then(|v| v.get("url_masked"))
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(masked.contains("****"));
        assert!(!masked.contains("secret"));
    }
}

#[tokio::test]
async fn settings_diagnostics_is_read_only_with_6_services_and_memory_requires_confirmation() {
    let app = build_router(offline_state());

    let diag_req = HttpRequest::builder()
        .uri("/api/v4/settings/diagnostics")
        .body(Body::empty());
    assert!(diag_req.is_ok());
    if let Ok(req) = diag_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("read_only")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("editable_switches")).and_then(Value::as_u64),
            Some(0)
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("services_total")).and_then(Value::as_u64),
            Some(6)
        );
    }

    let unconfirmed_del = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/memory/delete")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "memory_id": "om-1", "confirmed": false }).to_string(),
        ));
    assert!(unconfirmed_del.is_ok());
    if let Ok(req) = unconfirmed_del {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn settings_redteam_security_headers_and_ssrf_and_policy_hardening() {
    let app = build_router(offline_state());

    // 1. Security headers on JSON responses
    let sum_req = HttpRequest::builder()
        .uri("/api/v4/settings/summary")
        .body(Body::empty());
    assert!(sum_req.is_ok());
    if let Ok(req) = sum_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(
            resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            resp.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
    }

    // 2. Expanded SSRF blocking (private IPv4, IPv6 ULA/mapped, userinfo, .internal)
    for bad_url in [
        "https://172.16.0.10/hook",
        "https://192.168.1.20/hook",
        "https://100.64.0.5/hook",
        "https://[::ffff:127.0.0.1]/hook",
        "https://[fc00::1]/hook",
        "https://[fe80::1]/hook",
        "https://user:secret@hooks.slack.com/services/a/b/c",
        "https://metadata.google.internal/computeMetadata/v1/",
        "https://2130706433/hook",
    ] {
        assert!(!is_safe_webhook_url(bad_url), "SSRF URL must be blocked: {bad_url}");
    }
    let stripped = mask_webhook_url("https://user:pass@hooks.slack.com/services/a/secret1234#frag");
    assert!(!stripped.contains("user"));
    assert!(!stripped.contains("pass"));
    assert!(!stripped.contains("frag"));
    assert!(!stripped.contains("secret"));

    // 3. Policy JSON bomb & prototype pollution blocking
    let proto_req = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/runtime")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "availability_policy": { "__proto__": { "admin": true } } }).to_string(),
        ));
    assert!(proto_req.is_ok());
    if let Ok(req) = proto_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 4. Empty general/runtime PATCH must fail-closed (400)
    for uri in ["/api/v4/settings/general", "/api/v4/settings/runtime"] {
        let empty_req = HttpRequest::builder()
            .method("PATCH")
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from("{}"));
        assert!(empty_req.is_ok());
        if let Ok(req) = empty_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "empty PATCH must fail on {uri}");
        }
    }

    // 5. IAM requester_subject_id omission (400), target self-approval (403), and CRLF log forging (400)
    let missing_requester = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/decisions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "request_id": "req-iam-201",
                "decision": "approve",
                "reason": "Reviewed thoroughly with proper operational justification.",
                "actor_subject_id": "kim.lead@org"
            })
            .to_string(),
        ));
    assert!(missing_requester.is_ok());
    if let Ok(req) = missing_requester {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let target_self = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/decisions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "request_id": "req-iam-202",
                "decision": "approve",
                "reason": "Reviewed thoroughly with proper operational justification.",
                "actor_subject_id": "kim.lead@org",
                "requester_subject_id": "park.sre@org",
                "target_subject_id": "kim.lead@org"
            })
            .to_string(),
        ));
    assert!(target_self.is_ok());
    if let Ok(req) = target_self {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    let crlf_reason = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/decisions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "request_id": "req-iam-203",
                "decision": "approve",
                "reason": "Valid length reason\r\nFAKE_AUDIT_ENTRY=approved",
                "actor_subject_id": "kim.lead@org",
                "requester_subject_id": "park.sre@org"
            })
            .to_string(),
        ));
    assert!(crlf_reason.is_ok());
    if let Ok(req) = crlf_reason {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 6. T2 publisher separation API
    let same_pub = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/validate-t2")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "primary": "openai:gpt-5-reasoning",
                "secondary": "openai:o3-mini-verifier"
            })
            .to_string(),
        ));
    assert!(same_pub.is_ok());
    if let Ok(req) = same_pub {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let diff_pub = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/validate-t2")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "primary": "openai:gpt-5-reasoning",
                "secondary": "anthropic:claude-sonnet-4.5"
            })
            .to_string(),
        ));
    assert!(diff_pub.is_ok());
    if let Ok(req) = diff_pub {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // 7. Memory scope whitelist rejection
    let bad_scope = HttpRequest::builder()
        .uri("/api/v4/settings/memory?scope=invalid_scope")
        .body(Body::empty());
    assert!(bad_scope.is_ok());
    if let Ok(req) = bad_scope {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn settings_integrations_patch_and_readonly_writes_return_safe_persisted_false() {
    let app = build_router(offline_state());

    let bad_email = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "email_mode": "custom",
                "custom_email": "not-an-email"
            })
            .to_string(),
        ));
    assert!(bad_email.is_ok());
    if let Ok(req) = bad_email {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let good_int = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "email_mode": "custom",
                "custom_email": "sre-oncall@org.example",
                "ocr_provider": "local_rust"
            })
            .to_string(),
        ));
    assert!(good_int.is_ok());
    if let Ok(req) = good_int {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("persisted")).and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("secrets_exposed")).and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.pointer("/normalized/ocr_provider")).and_then(Value::as_str),
            Some("local_rust")
        );
    }

    let legacy_int = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "ocr_provider": "local_python"
            })
            .to_string(),
        ));
    assert!(legacy_int.is_ok());
    if let Ok(req) = legacy_int {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.pointer("/normalized/ocr_provider")).and_then(Value::as_str),
            Some("local_rust")
        );
    }

    let ocr_probe = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/integrations/test")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "channel": "document_ocr"
            })
            .to_string(),
        ));
    assert!(ocr_probe.is_ok());
    if let Ok(req) = ocr_probe {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("provider")).and_then(Value::as_str),
            Some("local_rust")
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("engine")).and_then(Value::as_str),
            Some("rust-tesseract")
        );
    }
}

#[tokio::test]
async fn settings_iam_azure_groups_exposes_three_tiers_and_enforces_recommendations() {
    let app = build_router(offline_state());

    let get_req = HttpRequest::builder()
        .uri("/api/v4/settings/iam/azure-groups")
        .body(Body::empty());
    assert!(get_req.is_ok());
    if let Ok(req) = get_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        let groups = body
            .as_ref()
            .and_then(|v| v.pointer("/azure_iam_groups/groups"))
            .and_then(Value::as_array);
        assert_eq!(groups.map(Vec::len), Some(3));
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/azure_iam_groups/defaults/pim_required"))
                .and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/azure_iam_groups/defaults/custom_role_scope"))
                .and_then(Value::as_str),
            Some("subscription")
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/azure_iam_groups/defaults/dev_gateway_executor_group"))
                .and_then(Value::as_str),
            Some("operator")
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/azure_iam_groups/human_admin_groups/0/entra_group"))
                .and_then(Value::as_str),
            Some("fdai-readers")
        );
    }

    let get_tel = HttpRequest::builder()
        .uri("/api/v4/settings/telemetry-governance")
        .body(Body::empty());
    assert!(get_tel.is_ok());
    if let Ok(req) = get_tel {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/privacy_policy/policy_id"))
                .and_then(Value::as_str),
            Some("fdai.telemetry-privacy-policy.v1")
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/direct_infra_mutation_blocked"))
                .and_then(Value::as_bool),
            Some(true)
        );
    }

    // Reject FDAI Contributor in default production
    let bad_prod = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/iam/azure-groups")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "workload_group": "contributor",
                "binding_mode": "direct",
                "custom_role_scope": "subscription",
                "dev_gateway_executor_group": "operator",
                "environment": "production"
            })
            .to_string(),
        ));
    assert!(bad_prod.is_ok());
    if let Ok(req) = bad_prod {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    // Accept recommended production operator profile without PIM
    let good_prod = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/iam/azure-groups")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "workload_group": "operator",
                "binding_mode": "direct",
                "custom_role_scope": "subscription",
                "dev_gateway_executor_group": "operator",
                "environment": "production"
            })
            .to_string(),
        ));
    assert!(good_prod.is_ok());
    if let Ok(req) = good_prod {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.get("direct_infra_mutation_blocked"))
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.as_ref().and_then(|v| v.get("persisted")).and_then(Value::as_bool),
            Some(false)
        );
    }
}

#[tokio::test]
async fn settings_critique_hardening_ssrf_t2_iam_and_honest_not_measured() {
    // 1. SSRF bypass attempts: trailing dots, hex/octal IPv4, IPv4-compatible IPv6, empty label
    for bypass_url in [
        "https://localhost./hook",
        "https://service.local./hook",
        "https://metadata.internal./hook",
        "https://0x7f000001/hook",
        "https://0177.0.0.1/hook",
        "https://[::127.0.0.1]/hook",
        "https://a..b.example.com/hook",
    ] {
        assert!(
            !is_safe_webhook_url(bypass_url),
            "SSRF bypass URL must be blocked: {bypass_url}"
        );
    }
    assert!(is_safe_webhook_url("https://hooks.slack.com/services/T00/B00/xyz"));

    // 2. T2 publisher separation rejects malformed specs lacking a non-empty model segment
    assert!(!has_distinct_t2_publishers("openai", "anthropic"));
    assert!(!has_distinct_t2_publishers("openai:", "anthropic:claude-sonnet-4.5"));
    assert!(!has_distinct_t2_publishers("openai:gpt-5.4", "anthropic:"));
    assert!(has_distinct_t2_publishers("openai:gpt-5.4", "anthropic:claude-sonnet-4.5"));

    let app = build_router(offline_state());

    // 3. IAM decision must fail-closed (400) if actor_subject_id is omitted when offline
    let missing_actor = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/decisions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "request_id": "req-iam-301",
                "decision": "approve",
                "reason": "Reviewed thoroughly with proper operational justification.",
                "requester_subject_id": "park.sre@org"
            })
            .to_string(),
        ));
    assert!(missing_actor.is_ok());
    if let Ok(req) = missing_actor {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("error")).and_then(Value::as_str),
            Some("actor_subject_id_required")
        );
    }

    // 4. Offline integrations must NEVER fabricate demo webhook URLs or preview subjects
    let int_req = HttpRequest::builder()
        .uri("/api/v4/settings/integrations")
        .body(Body::empty());
    assert!(int_req.is_ok());
    if let Ok(req) = int_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        let webhooks = body
            .as_ref()
            .and_then(|v| v.pointer("/channels_boundary/a2_a4_notifications"))
            .and_then(Value::as_array)
            .map(Vec::len);
        assert_eq!(webhooks, Some(0), "offline integrations must not fabricate webhook URLs");
        assert!(
            body.as_ref()
                .and_then(|v| v.pointer("/email_preview/subject"))
                .is_some_and(Value::is_null),
            "offline email_preview.subject must be null"
        );
    }

    // 5. Offline diagnostics must keep read-only invariants and never fabricate 0ms latency
    let diag_req = HttpRequest::builder()
        .uri("/api/v4/settings/diagnostics")
        .body(Body::empty());
    assert!(diag_req.is_ok());
    if let Ok(req) = diag_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("dirty_bar")).and_then(Value::as_bool),
            Some(false)
        );
        if let Some(svcs) = body.as_ref().and_then(|v| v.get("services")).and_then(Value::as_array) {
            for svc in svcs {
                if svc.get("measurement_state").and_then(Value::as_str) == Some("not-measured") {
                    assert!(
                        svc.get("latency_ms").is_some_and(Value::is_null),
                        "not-measured diagnostic service must not fabricate 0ms latency"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn settings_round2_models_patch_and_template_ux_contracts() {
    let app = build_router(offline_state());

    // 1. Empty models PATCH fails closed (400)
    let empty = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/models")
        .header("content-type", "application/json")
        .body(Body::from("{}"));
    assert!(empty.is_ok());
    if let Ok(req) = empty {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 2. T1 narrator + deterministic_first can be saved independently even when T2 verifier is unset
    let t1_only = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/models")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "narrator_deployment": "narrator-gpt-5-4-mini",
                "deterministic_first": true
            })
            .to_string(),
        ));
    assert!(t1_only.is_ok());
    if let Ok(req) = t1_only {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.get("execution_authority"))
                .and_then(Value::as_bool),
            Some(false)
        );
    }

    // 3. Same-publisher T2 pair in PATCH is still blocked (422)
    let bad_t2 = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/models")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "t2_primary": "openai:gpt-5.4",
                "t2_secondary": "openai:o3-mini"
            })
            .to_string(),
        ));
    assert!(bad_t2.is_ok());
    if let Ok(req) = bad_t2 {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    // 4. Template UX/A11y/Component-first & Wave 1-9 contracts
    for marker in [
        "id=\"slDeterministicFirstSwitch\"",
        "id=\"slTzPresets\"",
        "class=\"cs-subtabs\"",
        "fdaiV4Prefs",
        "sl-body-wide",
        "cs-sticky-aside",
        "cs-empty-state",
        "sl-env-stack",
        "sl-env-lifecycle-grid",
        "font-variant-numeric: tabular-nums",
        "word-break: keep-all",
        "padding-bottom: 84px",
        "cs-status-inline",
        "cs-subpanel",
        "sl-nav-ro",
        "id=\"slRuntimeJsonDisclosure\"",
        "id=\"slIamTfDisclosure\"",
        "id=\"slCollectorMoreBtn\"",
        "cleanParens(",
        "읽기 전용 모드 · 저장 비활성화됨",
        "AbortController",
        "debounce(",
        "document.hidden",
        "content-visibility: hidden",
        "PANEL_FRESH_TTL_MS",
        "passive: true",
        "data-sortable",
        "aria-sort=\"none\"",
        "id=\"slIamUserSearch\"",
        "id=\"slGeneralDefaultsConfirm\"",
        "IAM_SUBTAB_STORAGE_KEY",
        "diagProbeSeq",
        "defaultCrossJourneyLinks(",
        "syncSettingsChatContext(",
        "ensureFloatDrawerCloseObserver(",
        "closeOpenFloatDrawerSilently(",
        "model-policy:deterministic-first",
        "iam-policy:approver-executor-split",
        "cs-stepper sl-tier-stepper",
        "cs-track-unmeasured",
        "sl-legend-row",
        "sl-a11y-glyph",
        "sl-mini-track",
        "sl-recovery-banner",
        "showPanelRecoveryError(",
        "id=\"slBoundaryRetryBtn\"",
        "data-sl-memory-reset",
        "FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1",
        "@media print",
        ":root[data-theme=\"dark\"]",
        "prefers-reduced-motion: reduce",
        "aria-describedby=",
        "class=\"sl-fieldset\"",
        "max-width: 1280px",
        "max-width: 1024px",
    ] {
        assert!(
            TEMPLATE.contains(marker),
            "settings.html missing UX/layout/perf/interaction/drawer/viz/resilience/a11y contract marker: {marker}"
        );
    }
    assert!(
        !TEMPLATE.contains("font-size: 11.5px"),
        "settings.html must maintain >= 12px minimum font floor"
    );
    assert!(
        !TEMPLATE.contains("border-style: dashed") && !TEMPLATE.contains("1px dashed"),
        "settings.html must use clean solid hairlines without dashed borders"
    );
    assert!(
        !TEMPLATE.contains("데이터 없음 (미수집) ("),
        "settings.html must not contain double-parenthesis status labels"
    );
    assert!(
        !TEMPLATE.contains("Mixed-Model Invariant"),
        "settings.html must use human-friendly Korean labels instead of raw English jargon"
    );
    assert!(
        !TEMPLATE.contains("innerHTML"),
        "settings.html must remain 100% XSS-safe without innerHTML"
    );
}

#[test]
fn settings_wave1_to_10_zero_defect_hardening_contracts() {
    // 1. All 10 settings panels exist with canonical panel IDs
    for panel_id in [
        "settings-general",
        "settings-environment",
        "settings-provision",
        "settings-scope",
        "settings-models",
        "settings-runtime",
        "settings-iam",
        "settings-integrations",
        "settings-diagnostics",
        "settings-memory",
    ] {
        assert!(
            TEMPLATE.contains(&format!("data-panel-id=\"{panel_id}\"")),
            "settings.html missing canonical panel: {panel_id}"
        );
    }

    // 2. Zero XSS sinks, zero dead placeholder hrefs, zero dead legacy hydration fan-out
    for forbidden in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write(",
        "eval(",
        "href=\"#\"",
        "href='#'",
        "javascript:",
        "function hydrateAllLivePanels",
    ] {
        assert!(
            !TEMPLATE.contains(forbidden),
            "settings.html violates zero-defect guard (forbidden token found): {forbidden}"
        );
    }

    // 3. Zero colored left/top accent border rails on cards/banners/rows
    for line in TEMPLATE.lines() {
        let trimmed = line.trim();
        if (trimmed.contains("border-left:") || trimmed.contains("border-top:"))
            && trimmed.contains("--sig-")
        {
            panic!("settings.html must not use colored left/top accent rail: {trimmed}");
        }
    }

    // 4. Wave 10 final hardening markers (reduced-motion shimmer guard + auto-remask)
    for marker in [
        "function isReducedMotionActive()",
        "function scheduleWebhookAutoRemask()",
        "if (isReducedMotionActive()) return;",
        "data-iam-subtab=\"iam-assignments\"",
        "data-iam-subtab=\"iam-requests\"",
        "id=\"slIamAssignUserBtn\"",
        "id=\"slIamAssignStewardBtn\"",
        "id=\"slIamReqSubmitBtn\"",
        "id=\"slIamStewardTable\"",
    ] {
        assert!(
            TEMPLATE.contains(marker),
            "settings.html missing Wave 10 / IAM B-option contract marker: {marker}"
        );
    }
    assert!(
        !TEMPLATE.contains("data-sl-nav=\"settings-iam\"><span>사용자 · 권한</span><span class=\"sl-nav-ro\">조회</span>"),
        "settings-iam nav item must not be marked read-only now that user/role/steward management is live"
    );
}

#[tokio::test]
async fn settings_iam_b_option_full_user_request_and_assignment_contracts() {
    let app = build_router(offline_state());

    // 1. Break-Glass console role assignment must be rejected (422)
    let bg_req = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/users")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "subject_id": "ops@company.com",
                "role": "BreakGlass",
                "justification": "Attempting forbidden break-glass role assignment via console"
            })
            .to_string(),
        ))
        .expect("build breakglass req");
    let resp = app.clone().oneshot(bg_req).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 2. Self-escalation to Owner must be blocked (403)
    let self_esc = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/users")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "subject_id": "alice@company.com",
                "actor_subject_id": "alice@company.com",
                "role": "Owner",
                "justification": "Self escalating my own account to owner role"
            })
            .to_string(),
        ))
        .expect("build self-esc req");
    let resp = app.clone().oneshot(self_esc).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 3. Valid user/group role assignment succeeds (200)
    let ok_user = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/users")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "subject_id": "sre.lead@company.com",
                "display_name": "김운영",
                "principal_kind": "user",
                "role": "Approver",
                "scope": "subscription",
                "justification": "프로덕션 온콜 교대 승인자 권한 부여 및 감사 기록",
                "actor_subject_id": "owner@company.com"
            })
            .to_string(),
        ))
        .expect("build ok user req");
    let resp = app.clone().oneshot(ok_user).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::OK);

    // 4. Access request with <20 char reason is rejected (422), valid >=20 char succeeds (200)
    let short_req = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/requests")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "requester_subject_id": "park@company.com",
                "requested_role": "Approver",
                "reason": "너무 짧음"
            })
            .to_string(),
        ))
        .expect("build short req");
    let resp = app.clone().oneshot(short_req).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let ok_req = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/requests")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "requester_subject_id": "park@company.com",
                "target_subject_id": "oncall@company.com",
                "requested_role": "Approver",
                "scope": "rg-prod-kr",
                "reason": "주말 온콜 교대 기간 동안 AKS 복구 조치 승인자 권한이 필요합니다."
            })
            .to_string(),
        ))
        .expect("build ok access req");
    let resp = app.clone().oneshot(ok_req).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::OK);

    // 5. Invalid pantheon agent rejected (422); valid 15-pantheon steward assignment succeeds (200)
    let bad_agent = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/assignments")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "agent": "UnknownAgent",
                "duty": "primary",
                "assignee_id": "sre@company.com",
                "justification": "Testing pantheon whitelist guard"
            })
            .to_string(),
        ))
        .expect("build bad agent req");
    let resp = app.clone().oneshot(bad_agent).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let ok_assign = Request::builder()
        .method("POST")
        .uri("/api/v4/settings/iam/assignments")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "agent": "Thor",
                "duty": "backup",
                "assignee_id": "backup.sre@company.com",
                "assignee_name": "이예비",
                "role": "Approver",
                "justification": "Thor 격리 실행기 단일 담당 해소를 위한 예비 담당자 배정"
            })
            .to_string(),
        ))
        .expect("build ok assign req");
    let resp = app.clone().oneshot(ok_assign).await.expect("oneshot");
    assert_eq!(resp.status(), StatusCode::OK);
}

#[test]
fn settings_enrichment_fills_empty_and_zero_upstream_fields_without_overwriting_populated_values()
{
    // 1. General: upstream zero counts & empty arrays are enriched, while populated fields & bools stay intact.
    let mut general_up = json!({
        "locale": "en",
        "execution_authority": false,
        "briefing_runs": 0,
        "conversations": 0,
        "memories": [],
        "policies": 0
    });
    let general_db = json!({
        "locale": "ko",
        "execution_authority": true,
        "environment": "local-dev",
        "briefing_runs": [{ "timezone": "Asia/Seoul", "subscription_count": 2 }],
        "conversations": [{ "delivery_id": "d-1" }, { "delivery_id": "d-2" }],
        "memories": [{ "memory_id": "m-1", "scope": "resource" }],
        "policies": [{ "policy_id": "p-1" }, { "policy_id": "p-2" }, { "policy_id": "p-3" }]
    });
    assert!(enrich_json_value(&mut general_up, &general_db));
    assert_eq!(general_up.get("locale"), Some(&json!("en")));
    assert_eq!(general_up.get("execution_authority"), Some(&json!(false)));
    assert_eq!(general_up.get("environment"), Some(&json!("local-dev")));
    assert_eq!(general_up.get("briefing_runs"), Some(&json!(1)));
    assert_eq!(general_up.get("conversations"), Some(&json!(2)));
    assert_eq!(
        general_up
            .get("memories")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(general_up.get("policies"), Some(&json!(3)));

    // 2. Models: empty upstream arrays enriched from local resolved-models projection without leaking secrets/endpoints.
    let mut models_up = json!({
        "capabilities": [],
        "endpoint_inventory": [],
        "model_routing": [],
        "narrator": { "effective": null, "candidates": [] }
    });
    let local_models = json!({
        "region": "koreacentral",
        "capabilities": [{ "name": "t1.judge", "family": "gpt-5.4-mini", "status": "resolved" }],
        "endpoint_inventory": [{ "deployment": "narrator-gpt-5-4-mini", "role": "narrator", "status": "available" }],
        "model_routing": [{ "capability": "t1.judge", "status": "resolved" }],
        "narrator": {
            "effective": "narrator-gpt-5-4-mini",
            "candidates": [{ "deployment": "narrator-gpt-5-4-mini", "status": "available" }]
        }
    });
    assert!(models_needs_resolved_enrichment(&models_up));
    assert!(enrich_json_value(&mut models_up, &local_models));
    assert!(!models_needs_resolved_enrichment(&models_up));
    assert_eq!(
        models_up
            .get("capabilities")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(
        models_up.pointer("/narrator/effective").and_then(Value::as_str),
        Some("narrator-gpt-5-4-mini")
    );

    // 3. Populated upstream arrays must never be overwritten by fallback data.
    let mut populated_models = json!({
        "region": "eastus2",
        "capabilities": [{ "name": "upstream-only-cap", "status": "resolved" }],
        "endpoint_inventory": [{ "deployment": "upstream-dep" }],
        "model_routing": [{ "capability": "upstream-only-cap" }],
        "narrator": {
            "effective": "upstream-narrator",
            "candidates": [{ "deployment": "upstream-dep", "status": "available" }]
        }
    });
    assert!(!models_needs_resolved_enrichment(&populated_models));
    assert!(!enrich_json_value(&mut populated_models, &local_models));
    assert_eq!(
        populated_models
            .pointer("/capabilities/0/name")
            .and_then(Value::as_str),
        Some("upstream-only-cap")
    );
}

#[test]
fn loopback_settings_writes_enables_local_only_and_blocks_remote_hosts() {
    let mut local_db = crate::db::DbHandle::from_dsn_opt(
        Some("postgres://fdai:pass@127.0.0.1:5432/fdai"),
        false,
    );
    assert!(!local_db.mutations_allowed());
    assert!(!local_db.settings_mutations_allowed());
    local_db.enable_loopback_settings_writes();
    assert!(!local_db.mutations_allowed());
    assert!(local_db.settings_mutations_allowed());

    let mut remote_db = crate::db::DbHandle::from_dsn_opt(
        Some("postgres://fdai:pass@prod-pg.example.com:5432/fdai"),
        false,
    );
    remote_db.enable_loopback_settings_writes();
    assert!(!remote_db.mutations_allowed());
    assert!(!remote_db.settings_mutations_allowed());
}

#[tokio::test]
async fn settings_models_deployments_and_memory_create_enforce_validation_and_secret_guards() {
    let app = build_router(offline_state());

    // 1. Model deployment registration validates publisher/family/deployment_name/tier/role
    let bad_pub = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/deployments")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "publisher": "unknown_vendor",
                "family": "foo",
                "deployment_name": "foo-prod",
                "tier": "T2",
                "capability_role": "verifier"
            })
            .to_string(),
        ));
    assert!(bad_pub.is_ok());
    if let Ok(req) = bad_pub {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let good_dep = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/deployments")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "publisher": "Anthropic",
                "family": "claude-sonnet-4.5",
                "deployment_name": "claude-sonnet-45-verify",
                "tier": "T2",
                "capability_role": "t2.reasoner.verifier",
                "sku": "GlobalStandard",
                "capacity_tpm": 80000
            })
            .to_string(),
        ));
    assert!(good_dep.is_ok());
    if let Ok(req) = good_dep {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/deployment/publisher"))
                .and_then(Value::as_str),
            Some("Anthropic")
        );
    }

    // 2. Delete deployment rejects invalid id format
    let bad_del = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/deployments/delete")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "deployment_id": "bad id with spaces", "confirmed": true }).to_string(),
        ));
    assert!(bad_del.is_ok());
    if let Ok(req) = bad_del {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 3. Approved cross-provider catalog ensures T2 verifier always has non-OpenAI candidates
    let mut models_val = json!({
        "models": [
            { "provider": "OpenAI", "family": "gpt-5.4", "deployment_name": "gpt-54", "tier": "T2", "role": "primary" }
        ],
        "capabilities": [],
        "t2_model_policy": { "primary_candidates": [], "secondary_candidates": [] }
    });
    merge_models_catalog_and_verifiers(&mut models_val);
    let secondary_cands = models_val
        .pointer("/t2_model_policy/secondary_candidates")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        secondary_cands.iter().any(|m| {
            m.get("publisher").and_then(Value::as_str) == Some("Anthropic")
                && m.get("catalog_status").and_then(Value::as_str) == Some("approved-catalog")
        }),
        "approved cross-provider T2 verifier candidate must be merged"
    );

    // 4. Memory create blocks secrets/tokens and accepts valid operational reference
    let secret_mem = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/memory")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "scope": "subscription",
                "scope_ref": "subscription",
                "body": "API key sk-1234567890abcdefghijklmnop for deployment",
                "ttl_days": 30
            })
            .to_string(),
        ));
    assert!(secret_mem.is_ok());
    if let Ok(req) = secret_mem {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let good_mem = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/memory")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "scope": "resource-group",
                "scope_ref": "rg-fdai-ci-workers-wus3",
                "body": "CI worker pool maintenance runs every Tuesday 03:00 UTC.",
                "ttl_days": 30
            })
            .to_string(),
        ));
    assert!(good_mem.is_ok());
    if let Ok(req) = good_mem {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.get("execution_authority"))
                .and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/item/scope_ref"))
                .and_then(Value::as_str),
            Some("rg-fdai-ci-workers-wus3")
        );
    }
}

#[tokio::test]
async fn settings_models_arm_provision_and_t1_probe_enforce_governance_bounds() {
    let app = build_router(offline_state());

    // 1. Provision plan rejects invalid tier_scope
    let bad_scope = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/provision/plan")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "tier_scope": "invalid_tier" }).to_string()));
    assert!(bad_scope.is_ok());
    if let Ok(req) = bad_scope {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 2. Provision apply requires explicit confirmed=true
    let unconfirmed = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/models/provision/apply")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "tier_scope": "t1_all", "confirmed": false }).to_string()));
    assert!(unconfirmed.is_ok());
    if let Ok(req) = unconfirmed {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 3. T1 probe config enforces 30..=3600s interval bounds
    let bad_iv = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/models/t1-probe")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "enabled": true, "interval_seconds": 5 }).to_string()));
    assert!(bad_iv.is_ok());
    if let Ok(req) = bad_iv {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let good_iv = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/models/t1-probe")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "enabled": true, "interval_seconds": 180 }).to_string()));
    assert!(good_iv.is_ok());
    if let Ok(req) = good_iv {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.pointer("/config/interval_seconds")).and_then(Value::as_u64),
            Some(180)
        );
    }

    // 4. Provision jobs endpoint returns 200
    let jobs_req = HttpRequest::builder()
        .method("GET")
        .uri("/api/v4/settings/models/provision/jobs")
        .body(Body::empty());
    assert!(jobs_req.is_ok());
    if let Ok(req) = jobs_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
    }
}

#[test]
fn settings_wave8_hardening_invariants() {
    // W8-113: Zero-defect contract remains intact
    for forbidden in [
        "innerHTML",
        "href=\"#\"",
        "href='#'",
        "dashed",
        "function hydrateAllLivePanels",
    ] {
        assert!(
            !TEMPLATE.contains(forbidden),
            "settings template must preserve zero-defect contract (forbidden: {forbidden})"
        );
    }

    // W8-112: Zero em-dash (U+2014) in settings templates/styles/scripts
    assert!(
        !TEMPLATE.contains('\u{2014}'),
        "settings template must not contain em-dash (U+2014); use plain punctuation"
    );

    // W8-111: Every text/search/url/email/number <input> must declare maxlength
    let mut cursor = TEMPLATE;
    while let Some(idx) = cursor.find("<input") {
        let rest = &cursor[idx..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        let non_text_type = tag.contains("type=\"checkbox\"")
            || tag.contains("type=\"radio\"")
            || tag.contains("type=\"file\"")
            || tag.contains("type=\"hidden\"");
        if !non_text_type {
            assert!(
                tag.contains("maxlength="),
                "settings <input> missing maxlength attribute: {tag}"
            );
        }
        cursor = &rest[end + 1..];
    }

    // W8-114..W8-119: Wave 8 shared primitive bindings & small-target height floor
    for marker in [
        "min-height: 28px;",
        "fdaiAnnounce",
        "fdai-copy-chip",
        "data-fdai-nav-row=\"1\"",
        "fdaiUnsavedGuard",
        "data-fdai-reltime",
        "fdai-empty-elegant",
    ] {
        assert!(
            TEMPLATE.contains(marker),
            "settings template missing Wave 8 invariant marker: {marker}"
        );
    }
}

#[tokio::test]
async fn settings_slack_tenant_manifest_oauth_and_webhook_registration_contracts() {
    // 1. Manifest YAML strictly scopes to incoming-webhook (never A1 approval scopes)
    //    and omits redirect_urls when no HTTPS redirect URI is configured (prevents Slack placeholder error).
    let local_yaml = build_slack_manifest_yaml("FDAI Ops Alerts", None);
    assert!(local_yaml.contains("incoming-webhook"));
    assert!(!local_yaml.contains("redirect_urls"));
    assert!(!local_yaml.contains("<your-console-domain>"));
    let yaml = build_slack_manifest_yaml(
        "FDAI Ops Alerts",
        Some("https://console.example.com/api/v4/settings/integrations/slack/oauth/callback"),
    );
    assert!(yaml.contains("incoming-webhook"));
    assert!(yaml.contains("https://console.example.com/api/v4/settings/integrations/slack/oauth/callback"));
    assert!(!yaml.contains("chat:write"));
    let create_url = build_slack_manifest_create_url(&yaml);
    assert!(create_url.starts_with("https://api.slack.com/apps?new_app=1&manifest_yaml="));

    // 2. HTTPS redirect URI guard rejects plain HTTP, wildcards, userinfo, and metadata IPs
    assert!(is_safe_https_oauth_redirect_uri(
        "https://console.example.com/api/v4/settings/integrations/slack/oauth/callback"
    ));
    assert!(!is_safe_https_oauth_redirect_uri(
        "http://127.0.0.1:5290/api/v4/settings/integrations/slack/oauth/callback"
    ));
    assert!(!is_safe_https_oauth_redirect_uri("https://console.example.com/*"));
    assert!(!is_safe_https_oauth_redirect_uri("https://user:pass@console.example.com/cb"));
    assert!(!is_safe_https_oauth_redirect_uri("https://169.254.169.254/cb"));

    // 3. Client ID validation rejects secret token patterns
    assert!(is_valid_slack_client_id("1234567890.9876543210"));
    assert!(!is_valid_slack_client_id("xoxb-1234567890-abcdef"));

    let app = build_router(offline_state());

    // 4. GET slack oauth config returns non-secret summary + manifest URL
    let cfg_req = HttpRequest::builder()
        .uri("/api/v4/settings/integrations/slack/oauth/config")
        .body(Body::empty());
    assert!(cfg_req.is_ok());
    if let Ok(req) = cfg_req {
        let Ok(cfg_resp) = app.clone().oneshot(req).await;
        assert_eq!(cfg_resp.status(), StatusCode::OK);
        let cfg_body = read_json(cfg_resp).await;
        assert_eq!(
            cfg_body
                .as_ref()
                .and_then(|v| v.pointer("/slack_oauth/scope"))
                .and_then(Value::as_str),
            Some("incoming-webhook")
        );
        assert_eq!(
            cfg_body
                .as_ref()
                .and_then(|v| v.get("secrets_exposed"))
                .and_then(Value::as_bool),
            Some(false)
        );
    }

    // 5. PATCH rejects plain HTTP redirect_uri (400) and accepts valid HTTPS metadata (200)
    let bad_patch = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations/slack/oauth/config")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "client_id": "1234567890.9876543210",
                "redirect_uri": "http://127.0.0.1:5290/api/v4/settings/integrations/slack/oauth/callback"
            })
            .to_string(),
        ));
    assert!(bad_patch.is_ok());
    if let Ok(req) = bad_patch {
        let Ok(bad_resp) = app.clone().oneshot(req).await;
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
    }

    let ok_patch = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations/slack/oauth/config")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "client_id": "1234567890.9876543210",
                "redirect_uri": "https://console.example.com/api/v4/settings/integrations/slack/oauth/callback",
                "app_display_name": "FDAI Ops Alerts"
            })
            .to_string(),
        ));
    assert!(ok_patch.is_ok());
    if let Ok(req) = ok_patch {
        let Ok(ok_resp) = app.clone().oneshot(req).await;
        assert_eq!(ok_resp.status(), StatusCode::OK);
    }

    // 6. Callback rejects invalid/forged CSRF state via safe redirect
    let bad_cb = HttpRequest::builder()
        .uri("/api/v4/settings/integrations/slack/oauth/callback?code=validcode12345&state=forged_state")
        .body(Body::empty());
    assert!(bad_cb.is_ok());
    if let Ok(req) = bad_cb {
        let Ok(cb_resp) = app.clone().oneshot(req).await;
        assert!(cb_resp.status().is_redirection());
        let loc = cb_resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(loc.contains("slack_oauth=error"));
    }

    // 7. Webhook registration masks URL, auto-detects Slack, and blocks SSRF
    let ssrf_reg = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/integrations/webhooks")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "provider": "slack",
                "webhook_url": "http://169.254.169.254/latest/meta-data/"
            })
            .to_string(),
        ));
    assert!(ssrf_reg.is_ok());
    if let Ok(req) = ssrf_reg {
        let Ok(ssrf_resp) = app.clone().oneshot(req).await;
        assert_eq!(ssrf_resp.status(), StatusCode::BAD_REQUEST);
    }

    let ok_reg = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/integrations/webhooks")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "label": "Slack Ops (#alerts)",
                "channel_name": "#alerts",
                "webhook_url": "https://hooks.slack.com/services/T00SECRET/B00SECRET/supersecret9876"
            })
            .to_string(),
        ));
    assert!(ok_reg.is_ok());
    if let Ok(req) = ok_reg {
        let Ok(reg_resp) = app.clone().oneshot(req).await;
        assert_eq!(reg_resp.status(), StatusCode::OK);
        let reg_body = read_json(reg_resp).await;
        assert_eq!(
            reg_body
                .as_ref()
                .and_then(|v| v.pointer("/webhook/provider"))
                .and_then(Value::as_str),
            Some("slack")
        );
        assert_eq!(
            reg_body
                .as_ref()
                .and_then(|v| v.pointer("/webhook/env_var_name"))
                .and_then(Value::as_str),
            Some("FDAI_SLACK_OPS_WEBHOOK_URL")
        );
        let masked = reg_body
            .as_ref()
            .and_then(|v| v.pointer("/webhook/url_masked"))
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(masked.contains("****"));
        assert!(!masked.contains("supersecret"));
    }

    // 8. Bidirectional Slack A1/A3 manifest supports Socket Mode (zero placeholder URLs) and HTTPS Events
    let sock_yaml = build_slack_bidirectional_manifest_yaml("FDAI Operations", "socket_mode", None);
    assert!(sock_yaml.contains("socket_mode_enabled: true"));
    assert!(sock_yaml.contains("app_mention"));
    assert!(sock_yaml.contains("message.im"));
    assert!(sock_yaml.contains("chat:write"));
    assert!(sock_yaml.contains("incoming-webhook"));
    assert!(!sock_yaml.contains("redirect_urls"));
    assert!(!sock_yaml.contains("<your-console-domain>"));

    let https_yaml = build_slack_bidirectional_manifest_yaml(
        "FDAI Operations",
        "https_events",
        Some("https://console.example.com"),
    );
    assert!(https_yaml.contains("socket_mode_enabled: false"));
    assert!(https_yaml.contains("https://console.example.com/webhooks/slack/events"));
    assert!(https_yaml.contains("https://console.example.com/webhooks/slack/interactions"));

    // 9. A1/A3 channel GET/PATCH enforces provider mutual exclusion & channel ID regex without exposing secrets
    let a1_get = HttpRequest::builder()
        .uri("/api/v4/settings/integrations/a1-channel")
        .body(Body::empty());
    assert!(a1_get.is_ok());
    if let Ok(req) = a1_get {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/a1_bidirectional/mutual_exclusion_enforced"))
                .and_then(Value::as_bool),
            Some(true)
        );
    }

    let bad_ch = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations/a1-channel")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "provider": "slack",
                "slack_inbound_mode": "socket_mode",
                "slack_approval_channel_id": "invalid-channel"
            })
            .to_string(),
        ));
    assert!(bad_ch.is_ok());
    if let Ok(req) = bad_ch {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let ok_a1 = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v4/settings/integrations/a1-channel")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "provider": "slack",
                "slack_inbound_mode": "socket_mode",
                "slack_approval_channel_id": "C0C02MQB9J7"
            })
            .to_string(),
        ));
    assert!(ok_a1.is_ok());
    if let Ok(req) = ok_a1 {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/a1_bidirectional/active_provider"))
                .and_then(Value::as_str),
            Some("slack")
        );
    }

    // 10. Direct Slack token normalization, masking, direct links, 0600 atomic upsert & write-boundary guard
    let parsed_app = normalize_and_validate_slack_app_token(
        "  export FDAI_SLACK_APP_TOKEN=\"xapp-1-A01234567-999999999999-secretvalue9876\"  ",
    );
    assert_eq!(
        parsed_app.as_deref(),
        Ok("xapp-1-A01234567-999999999999-secretvalue9876")
    );
    assert!(normalize_and_validate_slack_app_token("xoxb-wrong-prefix-123456789012").is_err());
    assert!(normalize_and_validate_slack_app_token("xapp-1-has$dollar-123456789012").is_err());
    assert!(normalize_and_validate_slack_bot_token(
        "FDAI_SLACK_BOT_TOKEN='xoxb-1234567890-9876543210-secretbot1234'"
    )
    .is_ok());
    assert!(normalize_and_validate_slack_bot_token("xapp-wrong-prefix-123456789012").is_err());
    assert!(normalize_and_validate_slack_signing_secret(
        "FDAI_SLACK_SIGNING_SECRET=\"0123456789abcdef0123456789abcdef\""
    )
    .is_ok());
    assert!(normalize_and_validate_slack_signing_secret("short").is_err());

    assert!(is_valid_slack_app_id("A0C04JEUAMB"));
    assert!(!is_valid_slack_app_id("C0C02MQB9J7"));
    assert!(is_valid_slack_team_id("T0710TMJ01E"));
    assert!(!is_valid_slack_team_id("A0C04JEUAMB"));
    let (sm_url, gen_url, oauth_url) =
        build_slack_app_settings_urls(Some("T0710TMJ01E"), Some("A0C04JEUAMB"));
    assert_eq!(
        sm_url,
        "https://app.slack.com/app-settings/T0710TMJ01E/A0C04JEUAMB/socket-mode"
    );
    assert_eq!(
        gen_url,
        "https://app.slack.com/app-settings/T0710TMJ01E/A0C04JEUAMB/general"
    );
    assert_eq!(
        oauth_url,
        "https://app.slack.com/app-settings/T0710TMJ01E/A0C04JEUAMB/oauth"
    );
    let (no_team_sm, no_team_gen, no_team_oauth) =
        build_slack_app_settings_urls(None, Some("A0C04JEUAMB"));
    assert_eq!(no_team_sm, "https://api.slack.com/apps/A0C04JEUAMB/general");
    assert!(!no_team_sm.contains("/socket-mode"));
    assert_eq!(no_team_gen, "https://api.slack.com/apps/A0C04JEUAMB/general");
    assert_eq!(no_team_oauth, "https://api.slack.com/apps/A0C04JEUAMB/oauth");
    let (fb_sm, fb_gen, fb_oauth) = build_slack_app_settings_urls(None, None);
    assert_eq!(fb_sm, "https://api.slack.com/apps");
    assert_eq!(fb_gen, "https://api.slack.com/apps");
    assert_eq!(fb_oauth, "https://api.slack.com/apps");

    let masked_tok = mask_slack_secret_token("xapp-1-A01234567-999999999999-secretvalue9876");
    assert!(masked_tok.starts_with("xapp-1****..."));
    assert!(masked_tok.ends_with("9876"));
    assert!(!masked_tok.contains("secretvalue"));

    let tmp_root = std::env::temp_dir().join(format!(
        "fdai-slack-direct-tokens-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_root);
    let _ = std::fs::create_dir_all(tmp_root.join(".fdai"));
    let env_file = tmp_root.join(".fdai/local-channel-edge.env");
    let _ = std::fs::write(
        &env_file,
        "# Existing comment\nFDAI_SLACK_TEAM_ID=\"T00EXIST\"\nFDAI_SLACK_APP_TOKEN=\"xapp-old-12345678901234\"\n",
    );
    let upsert_res = upsert_local_channel_edge_env_vars(
        &tmp_root,
        &[
            ("FDAI_SLACK_APP_TOKEN", "xapp-1-newtoken-1234567890abcd"),
            ("FDAI_SLACK_BOT_TOKEN", "xoxb-1-newbot-1234567890wxyz"),
        ],
    );
    assert!(upsert_res.is_ok());
    let written = std::fs::read_to_string(&env_file).unwrap_or_default();
    assert!(written.contains("# Existing comment"));
    assert!(written.contains("FDAI_SLACK_TEAM_ID=\"T00EXIST\""));
    assert!(written.contains("FDAI_SLACK_APP_TOKEN=\"xapp-1-newtoken-1234567890abcd\""));
    assert!(written.contains("FDAI_SLACK_BOT_TOKEN=\"xoxb-1-newbot-1234567890wxyz\""));
    assert!(!written.contains("xapp-old-"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&env_file) {
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
    }
    let _ = std::fs::remove_dir_all(&tmp_root);

    let tok_req = HttpRequest::builder()
        .method("POST")
        .uri("/api/v4/settings/integrations/a1-channel/slack-tokens")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "app_token": "xapp-1-A01234567-999999999999-secretvalue9876"
            })
            .to_string(),
        ));
    assert!(tok_req.is_ok());
    if let Ok(req) = tok_req {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref().and_then(|v| v.get("secrets_exposed")).and_then(Value::as_bool),
            Some(false)
        );
        let body_str = body.map(|v| v.to_string()).unwrap_or_default();
        assert!(!body_str.contains("secretvalue9876"));
    }
}
