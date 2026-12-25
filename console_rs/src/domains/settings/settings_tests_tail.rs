// Included by tests.rs to keep the parent source below the 2,000-line SRP ceiling.
#[tokio::test]
async fn settings_models_arm_provision_and_t1_probe_enforce_governance_bounds() {
    let app = build_router(offline_state());

    // 1. Provision plan rejects invalid tier_scope
    let bad_scope = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/settings/models/provision/plan")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "tier_scope": "invalid_tier" }).to_string(),
        ));
    assert!(bad_scope.is_ok());
    if let Ok(req) = bad_scope {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 2. Provision apply requires explicit confirmed=true
    let unconfirmed = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/settings/models/provision/apply")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "tier_scope": "t1_all", "confirmed": false }).to_string(),
        ));
    assert!(unconfirmed.is_ok());
    if let Ok(req) = unconfirmed {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // 3. T1 probe config enforces 30..=3600s interval bounds
    let bad_iv = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v1/settings/models/t1-probe")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "enabled": true, "interval_seconds": 5 }).to_string(),
        ));
    assert!(bad_iv.is_ok());
    if let Ok(req) = bad_iv {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    let good_iv = HttpRequest::builder()
        .method("PATCH")
        .uri("/api/v1/settings/models/t1-probe")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "enabled": true, "interval_seconds": 180 }).to_string(),
        ));
    assert!(good_iv.is_ok());
    if let Ok(req) = good_iv {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await;
        assert_eq!(
            body.as_ref()
                .and_then(|v| v.pointer("/config/interval_seconds"))
                .and_then(Value::as_u64),
            Some(180)
        );
    }

    // 4. Provision jobs endpoint returns 200
    let jobs_req = HttpRequest::builder()
        .method("GET")
        .uri("/api/v1/settings/models/provision/jobs")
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
        Some("https://console.example.com/api/v1/settings/integrations/slack/oauth/callback"),
    );
    assert!(yaml.contains("incoming-webhook"));
    assert!(yaml
        .contains("https://console.example.com/api/v1/settings/integrations/slack/oauth/callback"));
    assert!(!yaml.contains("chat:write"));
    let create_url = build_slack_manifest_create_url(&yaml);
    assert!(create_url.starts_with("https://api.slack.com/apps?new_app=1&manifest_yaml="));

    // 2. HTTPS redirect URI guard rejects plain HTTP, wildcards, userinfo, and metadata IPs
    assert!(is_safe_https_oauth_redirect_uri(
        "https://console.example.com/api/v1/settings/integrations/slack/oauth/callback"
    ));
    assert!(!is_safe_https_oauth_redirect_uri(
        "http://127.0.0.1:5290/api/v1/settings/integrations/slack/oauth/callback"
    ));
    assert!(!is_safe_https_oauth_redirect_uri(
        "https://console.example.com/*"
    ));
    assert!(!is_safe_https_oauth_redirect_uri(
        "https://user:pass@console.example.com/cb"
    ));
    assert!(!is_safe_https_oauth_redirect_uri(
        "https://169.254.169.254/cb"
    ));

    // 3. Client ID validation rejects secret token patterns
    assert!(is_valid_slack_client_id("1234567890.9876543210"));
    assert!(!is_valid_slack_client_id("xoxb-1234567890-abcdef"));

    let app = build_router(offline_state());

    // 4. GET slack oauth config returns non-secret summary + manifest URL
    let cfg_req = HttpRequest::builder()
        .uri("/api/v1/settings/integrations/slack/oauth/config")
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
        .uri("/api/v1/settings/integrations/slack/oauth/config")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "client_id": "1234567890.9876543210",
                "redirect_uri": "http://127.0.0.1:5290/api/v1/settings/integrations/slack/oauth/callback"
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
        .uri("/api/v1/settings/integrations/slack/oauth/config")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "client_id": "1234567890.9876543210",
                "redirect_uri": "https://console.example.com/api/v1/settings/integrations/slack/oauth/callback",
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
        .uri("/api/v1/settings/integrations/slack/oauth/callback?code=validcode12345&state=forged_state")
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
        .uri("/api/v1/settings/integrations/webhooks")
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
        .uri("/api/v1/settings/integrations/webhooks")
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
        .uri("/api/v1/settings/integrations/a1-channel")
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
        .uri("/api/v1/settings/integrations/a1-channel")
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
        .uri("/api/v1/settings/integrations/a1-channel")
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
    assert_eq!(
        no_team_gen,
        "https://api.slack.com/apps/A0C04JEUAMB/general"
    );
    assert_eq!(
        no_team_oauth,
        "https://api.slack.com/apps/A0C04JEUAMB/oauth"
    );
    let (fb_sm, fb_gen, fb_oauth) = build_slack_app_settings_urls(None, None);
    assert_eq!(fb_sm, "https://api.slack.com/apps");
    assert_eq!(fb_gen, "https://api.slack.com/apps");
    assert_eq!(fb_oauth, "https://api.slack.com/apps");

    assert_eq!(
        build_slack_channel_url(Some("T0BU4LNMM6C"), Some("C0C02MQB9J7")).as_deref(),
        Some("https://app.slack.com/client/T0BU4LNMM6C/C0C02MQB9J7")
    );
    assert_eq!(build_slack_channel_url(None, Some("C0C02MQB9J7")), None);
    assert_eq!(build_slack_channel_url(Some("T0BU4LNMM6C"), Some("bad-ch")), None);

    let normalized_bot = normalize_test_webhook_url(
        "https://slack.com/api/chat.postMessage (channel: C0C02MQB9J7 · token masked)",
    );
    assert_eq!(normalized_bot, "https://slack.com/api/chat.postMessage");
    assert!(is_safe_webhook_url(normalized_bot));
    assert!(!is_safe_webhook_url(normalize_test_webhook_url(
        "http://127.0.0.1/hook"
    )));
    assert!(!is_safe_webhook_url(normalize_test_webhook_url(
        "https://slack.com/api/chat.postMessage (channel: http://127.0.0.1)"
    )));

    assert_eq!(
        extract_app_id_from_xapp_token("xapp-1-A0CQ95HTM7S-1234567890-abcdef").as_deref(),
        Some("A0CQ95HTM7S")
    );
    assert_eq!(extract_app_id_from_xapp_token("xoxb-12345"), None);
    let (miss_req, miss_opt) = compute_missing_slack_scopes(&[
        String::from("chat:write"),
        String::from("channels:history"),
    ]);
    assert!(miss_req.iter().any(|s| s == "app_mentions:read"));
    assert!(miss_opt.iter().any(|s| s == "channels:read"));
    let manifest = build_slack_bidirectional_manifest_yaml("FDAI Operations", "socket_mode", None);
    for needed in [
        "app_mentions:read",
        "channels:read",
        "groups:read",
        "channels:join",
        "users:read.email",
    ] {
        assert!(manifest.contains(needed), "manifest missing scope {needed}");
    }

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
    // The file is sourced by a shell, so a value must not be able to end its quotes and run text.
    for unsafe_value in ["a\nB=1", "$(id)", "`id`", r#"{"U1":"a;id"}"#, r#"{"U1":"a b"}"#, "a\\"] {
        assert!(
            upsert_local_channel_edge_env_vars(
                &tmp_root,
                &[("FDAI_SLACK_PRINCIPAL_MAP_JSON", unsafe_value)]
            )
            .is_err(),
            "{unsafe_value}"
        );
    }
    let map = r#"{"U1":"alice@example.invalid","U2":"oid-2"}"#;
    assert!(upsert_local_channel_edge_env_vars(
        &tmp_root,
        &[("FDAI_SLACK_PRINCIPAL_MAP_JSON", map)]
    )
    .is_ok());
    let written = std::fs::read_to_string(&env_file).unwrap_or_default();
    assert!(written.contains(map) && !written.contains("$(id)"));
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
        .uri("/api/v1/settings/integrations/a1-channel/slack-tokens")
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
            body.as_ref()
                .and_then(|v| v.get("secrets_exposed"))
                .and_then(Value::as_bool),
            Some(false)
        );
        let body_str = body.map(|v| v.to_string()).unwrap_or_default();
        assert!(!body_str.contains("secretvalue9876"));
    }
}

#[tokio::test]
async fn settings_iam_revoke_endpoints_and_multi_panel_db_degraded_contract() {
    use axum::routing::get;
    use tokio::net::TcpListener;

    let app = build_router(offline_state());

    let short_user_revoke = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/settings/iam/users/revoke")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "subject_id": "dev@contoso.com",
                "reason": "too short"
            })
            .to_string(),
        ));
    assert!(short_user_revoke.is_ok());
    if let Ok(req) = short_user_revoke {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let ok_user_revoke = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/settings/iam/users/revoke")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "subject_id": "dev@contoso.com",
                "reason": "Offboarding completed after project handover."
            })
            .to_string(),
        ));
    assert!(ok_user_revoke.is_ok());
    if let Ok(req) = ok_user_revoke {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        if let Some(body) = read_json(resp).await {
            assert_eq!(body["revoked"], json!(true));
            assert_eq!(body["validated"], json!(true));
        }
    }

    let bad_agent_revoke = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/settings/iam/assignments/revoke")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "agent": "NotAnAgent",
                "duty": "primary",
                "reason": "Rotating on-call stewardship override cleanly."
            })
            .to_string(),
        ));
    assert!(bad_agent_revoke.is_ok());
    if let Ok(req) = bad_agent_revoke {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let ok_steward_revoke = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/settings/iam/assignments/revoke")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "agent": "Odin",
                "duty": "primary",
                "reason": "Rotating on-call stewardship override cleanly."
            })
            .to_string(),
        ));
    assert!(ok_steward_revoke.is_ok());
    if let Ok(req) = ok_steward_revoke {
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        if let Some(body) = read_json(resp).await {
            assert_eq!(body["revoked"], json!(true));
            assert_eq!(body["agent"], json!("Odin"));
            assert_eq!(body["duty"], json!("primary"));
        }
    }

    let mock_op = Router::new()
        .route("/iam/self", get(|| async { axum::Json(json!({ "principal": { "subject_id": "owner@org", "role": "Owner" } })) }))
        .route("/me/context", get(|| async { axum::Json(json!({ "locale": "ko", "timezone": "Asia/Seoul" })) }))
        .route("/runtime/settings", get(|| async { axum::Json(json!({ "autonomy_default": "shadow" })) }))
        .route("/system/data-sources", get(|| async { axum::Json(json!({ "sources": [] })) }))
        .route("/routes", get(|| async { axum::Json(json!({ "routes": [] })) }));
    if let Ok(listener) = TcpListener::bind("127.0.0.1:0").await {
        if let Ok(addr) = listener.local_addr() {
            let srv = tokio::spawn(async move {
                let _ = axum::serve(listener, mock_op).await;
            });
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let mut state = AppState::from_repo_root(root, format!("http://{addr}"));
            state.db = crate::db::DbHandle::from_dsn_opt(
                Some("postgres://127.0.0.1:59994/fdai"),
                false,
            );
            let degraded_app = build_router(state);
            for path in [
                "/api/v1/settings/summary",
                "/api/v1/settings/general",
                "/api/v1/settings/environment",
            ] {
                if let Ok(req) = HttpRequest::builder().method("GET").uri(path).body(Body::empty()) {
                    let Ok(resp) = degraded_app.clone().oneshot(req).await;
                    assert_eq!(resp.status(), StatusCode::OK, "path={path}");
                    if let Some(body) = read_json(resp).await {
                        assert_eq!(body["db_connected"], json!(false), "path={path}");
                        assert_eq!(body["db_degraded"], json!(true), "path={path}");
                    }
                }
            }
            srv.abort();
        }
    }

    for marker in [
        "id=\"slIamRevokeUserCard\"",
        "id=\"slIamRevokeStewardCard\"",
        "id=\"slIamReqSearch\"",
        "id=\"slIamReqRoleFilter\"",
        "data-iam-revoke-user",
        "data-iam-revoke-steward",
        "td.colSpan = 5;",
    ] {
        assert!(
            TEMPLATE.contains(marker),
            "settings.html missing IAM v2 lifecycle contract marker: {marker}"
        );
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "templates/settings/style.css",
        "templates/settings/style-responsive.css",
        "templates/settings/iam-requests.css",
        "templates/settings/scripts/00-settings-i18n.js",
        "templates/settings/scripts/00b-settings-i18n-rules.js",
        "templates/settings/scripts/00c-settings-i18n-behavior.js",
        "templates/settings/scripts/02-normalize-settings-item-id.js",
        "templates/settings/scripts/02a-settings-filters-and-iam-helpers.js",
        "templates/settings/scripts/04-hydrate-models-panel.js",
        "templates/settings/scripts/04b-hydrate-iam-panel.js",
        "src/domains/settings/part3_settings_iam_azure_groups_ge.rs",
        "src/domains/settings/part3b_iam_lifecycle.rs",
    ] {
        let p = manifest_dir.join(rel);
        if let Ok(content) = std::fs::read_to_string(&p) {
            let line_count = content.lines().count();
            assert!(
                line_count <= 2000,
                "SRP 2000-line ceiling exceeded for {rel}: {line_count} lines"
            );
        }
    }
}

#[test]
fn only_an_owner_receives_iam_records_about_other_people() {
    let full = json!({
        "pending_requests": [{"requester": "alice"}],
        "access_requests": [{"requester": "alice"}],
        "recorded_decisions": [{"requester": "bob"}],
        "managed_users": [{"name": "carol"}],
        "managed_users_count": 1,
        "revoked_users": ["dave"],
        "revoked_assignments": [{"user": "dave"}],
        "roles": ["Reader"],
    });
    let mut owner = full.clone();
    super::part3_settings_iam_azure_groups_ge::restrict_iam_data(&mut owner, true);
    assert_eq!(owner, full);
    let mut reader = full;
    super::part3_settings_iam_azure_groups_ge::restrict_iam_data(&mut reader, false);
    assert_eq!(
        reader,
        json!({ "roles": ["Reader"], "owner_only_hidden": true })
    );
}

#[test]
fn an_app_name_cannot_become_an_azure_cli_file_or_option() {
    use super::part5_slack_oauth_and_webhooks::sanitize_manifest_app_name;
    assert_eq!(sanitize_manifest_app_name(Some("@/etc/passwd")), "/etc/passwd");
    assert_eq!(sanitize_manifest_app_name(Some(" - @--debug")), "debug");
    assert_eq!(sanitize_manifest_app_name(Some("@")), "FDAI Alerts");
    assert_eq!(sanitize_manifest_app_name(Some("FDAI-Bot @ops")), "FDAI-Bot @ops");
}

#[tokio::test]
async fn the_mail_approval_forwards_only_what_the_card_reads(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let tenant = "11111111-2222-3333-4444-555555555555";
    let card = "/settings/integrations";
    for (query, expected) in [
        (
            // Microsoft adds `scope`, which would replace the scope of a Console sign-in.
            format!("admin_consent=True&tenant={tenant}&state=s-1&scope=https%3A%2F%2Fgraph.microsoft.com%2FUser.Read"),
            format!("{card}?mail_approval=done&mail_state=s-1&mail_tenant={tenant}"),
        ),
        (
            "error=access_denied&error_description=x&admin_consent=True&state=s-1".to_string(),
            format!("{card}?mail_approval=refused&mail_state=s-1"),
        ),
        ("admin_consent=True&state=s%26scope%3Dx".to_string(), card.to_string()),
        (
            "admin_consent=True&state=s-1&tenant=%2F%2Fevil.example".to_string(),
            format!("{card}?mail_approval=done&mail_state=s-1"),
        ),
        (String::new(), card.to_string()),
    ] {
        let req = HttpRequest::builder()
            .uri(format!("/setup/mail-approval?{query}"))
            .body(Body::empty())?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::SEE_OTHER, "{query}");
        assert_eq!(resp.headers()["location"].to_str()?, expected, "{query}");
        assert_eq!(resp.headers()["cache-control"], "no-store");
    }
    Ok(())
}

#[tokio::test]
async fn graph_mail_connection_refuses_unusable_input_and_never_claims_a_save(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let base = "/api/v1/settings/integrations/graph-mail";
    let tenant = "11111111-2222-3333-4444-555555555555";
    let good = json!({ "sender": "fdai@example.com", "tenant_id": tenant, "client_id": tenant });
    for (method, path, body, status, error) in [
        ("PATCH", "", json!({ "sender": "x" }), StatusCode::BAD_REQUEST, "invalid_sender"),
        (
            "PATCH",
            "",
            json!({ "sender": "fdai@example.com", "tenant_id": tenant }),
            StatusCode::BAD_REQUEST,
            "tenant_and_client_go_together",
        ),
        ("PATCH", "", good, StatusCode::CONFLICT, "settings_read_only"),
        ("POST", "/test-mail", json!({}), StatusCode::CONFLICT, "not_configured"),
    ] {
        let req = HttpRequest::builder()
            .method(method)
            .uri(format!("{base}{path}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), status, "{method} {path} {error}");
        let body = read_json(resp).await.ok_or("missing JSON body")?;
        assert_eq!(body["error"], error);
    }

    // A secret has no field to go into.
    let with_secret = HttpRequest::builder()
        .method("PATCH")
        .uri(base)
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "sender": "fdai@example.com", "client_secret": "s" }).to_string(),
        ))?;
    let Ok(resp) = app.clone().oneshot(with_secret).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let Ok(resp) = app
        .oneshot(HttpRequest::builder().uri(base).body(Body::empty())?)
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = read_json(resp).await.ok_or("missing JSON body")?;
    assert!(body["connection"].is_null() && body["last_test"].is_null());
    Ok(())
}

#[tokio::test]
async fn mail_sign_in_needs_a_prepared_logic_app_and_never_claims_a_save(
) -> Result<(), Box<dyn std::error::Error>> {
    let app = build_router(offline_state());
    let base = "/api/v1/settings/integrations/mail-sign-in";
    for (method, path, body, status, error) in [
        ("PATCH", "", json!({}), StatusCode::BAD_REQUEST, "invalid_sender"),
        (
            "PATCH",
            "",
            json!({ "account": "fdai@example.com" }),
            StatusCode::CONFLICT,
            "settings_read_only",
        ),
        (
            "POST",
            "/link",
            json!({}),
            StatusCode::CONFLICT,
            "mail_logic_app_not_prepared",
        ),
        (
            "POST",
            "/test-mail",
            json!({ "transport": "mail_sign_in" }),
            StatusCode::CONFLICT,
            "mail_connection_changed",
        ),
    ] {
        // The test mail is shared with the Microsoft Graph connection.
        let uri = if path == "/test-mail" {
            base.replace("mail-sign-in", "graph-mail/test-mail")
        } else {
            format!("{base}{path}")
        };
        let req = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("origin", "http://localhost:5290")
            .header("host", "localhost:5290")
            .body(Body::from(body.to_string()))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), status, "{method} {path} {error}");
        let body = read_json(resp).await.ok_or("missing JSON body")?;
        assert_eq!(body["error"], error);
    }
    let live = format!("{base}/live");
    for (uri, key, expected) in [
        (base, "prepared", json!(false)),
        (base, "in_use", json!(false)),
        (live.as_str(), "live_error", json!("mail_logic_app_not_prepared")),
    ] {
        let Ok(resp) = app
            .clone()
            .oneshot(HttpRequest::builder().uri(uri).body(Body::empty())?)
            .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = read_json(resp).await.ok_or("missing JSON body")?;
        assert_eq!(body[key], expected);
    }
    Ok(())
}
