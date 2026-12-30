// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! End-to-end integration tests for live Tier 1/2/P2 EASM HTTP polling, SSRF redirect blocking,
//! `settings/integrations` zero-secret BYOK exposure, and Typst vector PDF generation with
//! embedded Stage 2 PNG `VirtualAsset` thumbnails and before/after containment receipts.

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::response::Redirect;
use axum::routing::get;
use axum::{Json, Router};
use fdai_console_v1::domains::chat::chat_attachment_easm::{
    build_easm_typst_report_with_visual_assets, EasmVisualCaptureAttachment,
};
use fdai_console_v1::pdf_engine::compile_typst_to_pdf;
use std::sync::{Arc, Mutex};

use axum::http::HeaderMap;
use fdai_console_v1::repos::operations::easm_live_poller::{
    build_easm_integrations_summary, cached_live_easm_observations, fetch_easm_feed_json_bounded,
    format_byok_auth_header_value, is_public_ipv4_for_eoc, poll_byok_easm_endpoint_async,
    poll_ct_log_endpoint_async, poll_ip_reputation_eoc_endpoint_async,
    run_easm_scheduled_poll_cycle, validate_easm_feed_url, EasmScheduledPollOverrides,
};
use fdai_console_v1::{build_router, AppState};
use fdai_contracts::external_attack_surface::AuthorizationScopePolicy;
use fdai_domain_core::subscription_security_shield::external_attack_surface::{
    evaluate_external_surface_observations, parse_easm_inventory_csv, AzureInsideOutInventory,
    ByokConnectorConfig, ByokEasmProvider,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Minimal valid 1x1 RGBA PNG image (67 bytes) for deterministic Typst VirtualAsset embedding tests.
const VALID_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

fn test_app() -> Router {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let state = AppState::from_repo_root(repo_root, String::from("http://127.0.0.1:9"));
    build_router(state)
}

#[tokio::test]
async fn easm_live_http_pollers_ssrf_guard_and_settings_integrations_contract() -> TestResult {
    // 1. Validate URL allowlist & SSRF hardening rules
    assert!(validate_easm_feed_url("https://crt.sh?q=%25.contoso.example&output=json", false).is_ok());
    assert!(validate_easm_feed_url("https://api.shodan.io:443/shodan/host/search", false).is_ok());
    assert!(validate_easm_feed_url("https://api.shodan.io:8443/shodan/host/search", false).is_err());
    assert!(validate_easm_feed_url("http://169.254.169.254/metadata/instance", false).is_err());
    assert!(validate_easm_feed_url("https://169.254.169.254/metadata/instance", false).is_err());
    assert!(validate_easm_feed_url("https://evil.example/assets", false).is_err());
    assert!(validate_easm_feed_url("http://127.0.0.1:80/admin", true).is_err());

    // 2. Spin up a real local loopback HTTP server serving Tier 1 CT-log, Tier 2 BYOK, P2 EoC, and 302 trap
    let mock_feeds = Router::new()
        .route(
            "/ct",
            get(|| async {
                Json(json!([
                    {
                        "name_value": "*.vpn.contoso.example\nportal.contoso.example",
                        "issuer_name": "Let's Encrypt R11",
                        "not_after": "2027-01-01T00:00:00"
                    }
                ]))
            }),
        )
        .route(
            "/byok",
            get(|| async {
                Json(json!({
                    "value": [
                        {
                            "host": "admin.contoso.example",
                            "ip": "203.0.113.55",
                            "port": 443,
                            "protocol": "https",
                            "url": "https://admin.contoso.example/login",
                            "http_status": 200,
                            "title": "Admin Portal",
                            "cve": ["CVE-2024-21762"],
                            "kev": true
                        }
                    ]
                }))
            }),
        )
        .route(
            "/eoc",
            get(|| async {
                Json(json!({
                    "indicators": [
                        {
                            "ip": "198.51.100.77",
                            "indicator_type": "c2_beacon",
                            "confidence": 95,
                            "feed": "threat-eoc"
                        }
                    ]
                }))
            }),
        )
        .route("/redirect-trap", get(|| async { Redirect::temporary("/byok") }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_feeds).await;
    });

    // Redirect must be blocked by SSRF guard
    let redirect_err = fetch_easm_feed_json_bounded(
        &format!("http://{addr}/redirect-trap"),
        None,
        None,
        true,
    )
    .await
    .expect_err("302 redirect must be blocked");
    assert!(redirect_err.contains("redirect_blocked"));

    // Poll Tier 1 CT-log
    let (ct_receipt, ct_obs) =
        poll_ct_log_endpoint_async(&format!("http://{addr}/ct"), true).await;
    assert_eq!(ct_receipt.status, "ok");
    assert_eq!(ct_obs.len(), 2);
    assert!(!ct_receipt.secrets_exposed);

    // Poll Tier 2 BYOK
    let mut policy = AuthorizationScopePolicy::default();
    policy.verified_domains.push(String::from("contoso.example"));
    let cfg = ByokConnectorConfig {
        provider: ByokEasmProvider::DefenderEasm,
        credential_env_var: String::from("FDAI_BYOK_DEFENDER_EASM_KEY"),
        read_only_enforced: true,
        max_requests_per_minute: 30,
        timeout_secs: 8,
    };
    let (byok_receipt, byok_obs) = poll_byok_easm_endpoint_async(
        &cfg,
        &policy,
        "admin.contoso.example",
        Some(&format!("http://{addr}/byok")),
        Some("authorization"),
        Some("Bearer synthetic-test-token-never-returned"),
        true,
    )
    .await;
    assert_eq!(byok_receipt.status, "ok");
    assert_eq!(byok_obs.len(), 1);
    assert!(!byok_receipt.secrets_exposed);

    // Poll P2 EoC feed
    let (eoc_receipt, eoc_obs) = poll_ip_reputation_eoc_endpoint_async(
        ByokEasmProvider::CriminalIp,
        &format!("http://{addr}/eoc"),
        Some("x-api-key"),
        Some("synthetic-eoc-token"),
        true,
    )
    .await;
    assert_eq!(eoc_receipt.status, "ok");
    assert_eq!(eoc_obs.len(), 1);

    // Live cache & settings/integrations summary must surface counts with zero secret leak
    assert!(cached_live_easm_observations().len() >= 4);
    let summary = build_easm_integrations_summary();
    let summary_text = serde_json::to_string(&summary)?;
    assert!(!summary_text.contains("synthetic-test-token-never-returned"));
    assert!(!summary_text.contains("synthetic-eoc-token"));
    assert_eq!(summary["secrets_exposed"], json!(false));
    assert_eq!(summary["read_only_enforced"], json!(true));

    // Real Axum routes `/api/v1/settings/integrations` and `/api/v1/operations/easm/status`
    let app = test_app();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/settings/integrations")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await?.to_bytes();
    let payload: Value = serde_json::from_slice(&body)?;
    assert_eq!(payload["easm_connectors"]["secrets_exposed"], json!(false));
    assert_eq!(payload["easm_connectors"]["read_only_enforced"], json!(true));
    assert_eq!(
        payload["easm_connectors"]["providers"].as_array().map(Vec::len),
        Some(5)
    );

    let easm_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/operations/easm/status")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(easm_resp.status(), StatusCode::OK);
    let easm_body = easm_resp.into_body().collect().await?.to_bytes();
    let easm_payload: Value = serde_json::from_slice(&easm_body)?;
    assert_eq!(easm_payload["schema_version"], json!("fdai.settings.easm_connectors.v1"));
    assert_eq!(easm_payload["secrets_exposed"], json!(false));
    assert!(easm_payload["cached_live_observations"].as_u64().unwrap_or(0) >= 4);

    server.abort();
    Ok(())
}

#[test]
fn easm_typst_pdf_embeds_png_virtual_assets_and_recapture_receipts_without_ellipses() -> TestResult {
    let csv = concat!(
        "host,ip,port,protocol,url,http_status,title,banner,cve,kev,tags\n",
        "vpn.contoso.example,203.0.113.10,443,https,https://vpn.contoso.example/remote/login,200,VPN Gateway,FortiOS,CVE-2024-21762,true,vpn\n"
    );
    let observations = parse_easm_inventory_csv(csv, 1_760_000_000_000);
    let report = evaluate_external_surface_observations(
        &observations,
        &AzureInsideOutInventory::default(),
        &AuthorizationScopePolicy::default(),
    );
    let captures = vec![
        EasmVisualCaptureAttachment {
            capture_id: String::from("cap-before"),
            target_url: String::from("https://vpn.contoso.example/remote/login"),
            phase_label: String::from("Before Remediation"),
            http_status: Some(200),
            dhash64_hex: String::from("0x1122334455667788"),
            containment_verified: None,
            t2_visual_precheck_note: Some(String::from(
                "Pre-check signal: public VPN login form detected without SSO redirect",
            )),
            png_bytes: VALID_1X1_PNG.to_vec(),
        },
        EasmVisualCaptureAttachment {
            capture_id: String::from("cap-after"),
            target_url: String::from("https://vpn.contoso.example/remote/login"),
            phase_label: String::from("After Remediation Re-Capture"),
            http_status: Some(403),
            dhash64_hex: String::from("0x8877665544332211"),
            containment_verified: Some(true),
            t2_visual_precheck_note: Some(String::from(
                "Pre-check signal: HTTP 403 restriction page verified...",
            )),
            png_bytes: VALID_1X1_PNG.to_vec(),
        },
    ];

    for english in [false, true] {
        let (typst_src, assets) =
            build_easm_typst_report_with_visual_assets(&report, &captures, english);
        assert_eq!(assets.len(), 2);
        assert!(!typst_src.contains('\u{2026}'));
        assert!(!typst_src.contains("..."));
        assert!(typst_src.contains("captures/thumb-0.png"));
        assert!(typst_src.contains("captures/thumb-1.png"));

        let pdf_bytes = compile_typst_to_pdf(&typst_src, &assets)
            .map_err(|e| format!("typst compile failed (english={english}): {e}"))?;
        assert!(pdf_bytes.starts_with(b"%PDF-"), "missing PDF header");
        assert!(pdf_bytes.len() > 2_000, "unexpectedly small PDF: {}", pdf_bytes.len());
    }
    let _ = header::CONTENT_TYPE;
    Ok(())
}

#[tokio::test]
async fn easm_scheduled_poll_cycle_executes_ct_byok_bearer_prefix_and_p2_eoc() -> TestResult {
    // 1. Unit assertions for Bearer scheme prefix formatting & public IPv4 EoC filtering
    assert_eq!(
        format_byok_auth_header_value("raw-jwt-123", "Bearer "),
        "Bearer raw-jwt-123"
    );
    assert_eq!(
        format_byok_auth_header_value("Bearer already-prefixed", "Bearer "),
        "Bearer already-prefixed"
    );
    assert_eq!(
        format_byok_auth_header_value("raw-api-key", ""),
        "raw-api-key"
    );
    assert!(is_public_ipv4_for_eoc("203.0.113.55"));
    assert!(!is_public_ipv4_for_eoc("169.254.169.254"));
    assert!(!is_public_ipv4_for_eoc("10.0.0.5"));
    assert!(!is_public_ipv4_for_eoc("100.64.0.1"));
    assert!(!is_public_ipv4_for_eoc("127.0.0.1"));

    // 2. Capture real HTTP auth headers delivered by run_easm_scheduled_poll_cycle
    let captured_headers: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let cap_defender = Arc::clone(&captured_headers);
    let cap_shodan = Arc::clone(&captured_headers);
    let cap_eoc = Arc::clone(&captured_headers);

    let mock_router = Router::new()
        .route(
            "/ct",
            get(|| async {
                Json(json!([
                    {
                        "name_value": "edge.contoso.example",
                        "issuer_name": "DigiCert",
                        "not_after": "2027-06-01T00:00:00"
                    }
                ]))
            }),
        )
        .route(
            "/defender",
            get(move |headers: HeaderMap| {
                let cap = Arc::clone(&cap_defender);
                async move {
                    if let Some(val) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
                        if let Ok(mut guard) = cap.lock() {
                            guard.push((String::from("authorization"), val.to_string()));
                        }
                    }
                    Json(json!({
                        "value": [
                            {
                                "host": "vpn-edge.contoso.example",
                                "ip": "198.51.100.42",
                                "port": 443,
                                "protocol": "https",
                                "url": "https://vpn-edge.contoso.example/login",
                                "http_status": 200,
                                "title": "Edge VPN"
                            }
                        ]
                    }))
                }
            }),
        )
        .route(
            "/shodan",
            get(move |headers: HeaderMap| {
                let cap = Arc::clone(&cap_shodan);
                async move {
                    if let Some(val) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
                        if let Ok(mut guard) = cap.lock() {
                            guard.push((String::from("x-api-key"), val.to_string()));
                        }
                    }
                    Json(json!({
                        "matches": [
                            {
                                "host": "ssh-edge.contoso.example",
                                "ip_str": "203.0.113.88",
                                "port": 22,
                                "protocol": "tcp"
                            }
                        ]
                    }))
                }
            }),
        )
        .route(
            "/eoc",
            get(move |headers: HeaderMap| {
                let cap = Arc::clone(&cap_eoc);
                async move {
                    if let Some(val) = headers.get("key").and_then(|v| v.to_str().ok()) {
                        if let Ok(mut guard) = cap.lock() {
                            guard.push((String::from("key"), val.to_string()));
                        }
                    }
                    Json(json!({
                        "indicators": [
                            {
                                "ip": "198.51.100.42",
                                "indicator_type": "blocklisted_ip",
                                "confidence": 88,
                                "feed": "abuseipdb-eoc"
                            }
                        ]
                    }))
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let overrides = EasmScheduledPollOverrides {
        ct_log_url: Some(format!("http://{addr}/ct")),
        byok_endpoints: vec![
            (
                ByokEasmProvider::DefenderEasm,
                format!("http://{addr}/defender"),
                String::from("raw-defender-jwt-secret"),
            ),
            (
                ByokEasmProvider::Shodan,
                format!("http://{addr}/shodan"),
                String::from("raw-shodan-key-secret"),
            ),
        ],
        eoc_endpoint: Some((
            format!("http://{addr}/eoc"),
            String::from("raw-abuseipdb-key-secret"),
        )),
        extra_eoc_ips: vec![String::from("10.0.0.1")],
    };

    let receipts = run_easm_scheduled_poll_cycle(
        &[String::from("contoso.example")],
        Some(&overrides),
        true,
    )
    .await;
    assert_eq!(receipts.len(), 4, "expected CT + Defender + Shodan + EoC receipts");
    assert!(receipts.iter().all(|r| r.status == "ok" && !r.secrets_exposed));

    // Verify exact auth header scheme formatting was delivered to mock endpoints
    let seen = captured_headers
        .lock()
        .map_err(|_| "mutex poisoned")?
        .clone();
    assert!(seen.contains(&(
        String::from("authorization"),
        String::from("Bearer raw-defender-jwt-secret"),
    )));
    assert!(seen.contains(&(
        String::from("x-api-key"),
        String::from("raw-shodan-key-secret"),
    )));
    assert!(seen.contains(&(
        String::from("key"),
        String::from("raw-abuseipdb-key-secret"),
    )));

    // Verify zero secret leakage in summary JSON
    let summary_text = serde_json::to_string(&build_easm_integrations_summary())?;
    assert!(!summary_text.contains("raw-defender-jwt-secret"));
    assert!(!summary_text.contains("raw-shodan-key-secret"));
    assert!(!summary_text.contains("raw-abuseipdb-key-secret"));

    server.abort();
    Ok(())
}

#[test]
fn easm_kata_manifest_and_egress_guard_enforce_zero_credential_isolation() -> TestResult {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let kata_yaml = std::fs::read_to_string(repo_root.join("deploy_rs/k8s-easm-visual-probe-kata.yaml"))?;
    for required in [
        "kind: NetworkPolicy",
        "runtimeClassName: kata-vm-isolation",
        "automountServiceAccountToken: false",
        "runAsUser: 65532",
        "readOnlyRootFilesystem: true",
        "allowPrivilegeEscalation: false",
        "169.254.0.0/16",
        "100.64.0.0/10",
        "pod-security.kubernetes.io/enforce: restricted",
    ] {
        assert!(kata_yaml.contains(required), "missing Kata isolation invariant: {required}");
    }

    let console_yaml = std::fs::read_to_string(repo_root.join("deploy_rs/k8s-console-v1-deployment.yaml"))?;
    for required in [
        "FDAI_EASM_MONITORED_DOMAINS",
        "FDAI_BYOK_DEFENDER_EASM_KEY",
        "FDAI_BYOK_SHODAN_API_KEY",
        "fdai-easm-byok-secrets",
        "optional: true",
    ] {
        assert!(console_yaml.contains(required), "missing Console K8s EASM secret wiring: {required}");
    }

    let egress_sh = std::fs::read_to_string(repo_root.join("deploy_rs/easm-visual-probe-egress-check.sh"))?;
    assert!(egress_sh.contains("== *@*"));
    assert!(egress_sh.contains("non-443 port rejected"));
    Ok(())
}

#[test]
fn easm_projection_honors_verified_monitored_domains_fail_closed() -> TestResult {
    use fdai_console_v1::repos::operations::{
        derive_live_easm_inputs_from_posture, merge_verified_monitored_domains,
        project_outside_in_easm_into_vulnerability_risk,
    };
    use fdai_contracts::external_attack_surface::{
        EasmProviderSource, ExternalSurfaceObservation,
    };
    use std::collections::BTreeSet;

    let (mut obs, inv, mut policy) =
        derive_live_easm_inputs_from_posture(&BTreeSet::new(), &[]);
    merge_verified_monitored_domains(
        &mut policy,
        &[String::from("Contoso.Example."), String::from("contoso.example")],
    );
    assert_eq!(policy.verified_domains.iter().filter(|d| d.as_str() == "contoso.example").count(), 1);

    obs.push(ExternalSurfaceObservation {
        observation_id: String::from("ct-in-scope"),
        source: EasmProviderSource::Tier1PassiveOsint,
        host: String::from("vpn.contoso.example"),
        port: 443,
        protocol: String::from("https"),
        url: String::from("https://vpn.contoso.example"),
        ..Default::default()
    });
    obs.push(ExternalSurfaceObservation {
        observation_id: String::from("ct-out-of-scope"),
        source: EasmProviderSource::Tier1PassiveOsint,
        host: String::from("rogue.unrelated.example"),
        port: 443,
        protocol: String::from("https"),
        url: String::from("https://rogue.unrelated.example"),
        ..Default::default()
    });

    let projected = project_outside_in_easm_into_vulnerability_risk(&obs, &inv, &policy);
    assert_eq!(projected["scope_counts"]["allowed_for_probe"].as_u64(), Some(1));
    assert_eq!(projected["scope_counts"]["denied_fail_closed"].as_u64(), Some(1));
    Ok(())
}
