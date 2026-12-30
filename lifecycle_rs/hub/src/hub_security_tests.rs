// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_catalog::{adopt_export_into_state, apply_catalog_trust_approval};
use crate::hub_route_policy::enforce_route_rbac;
use crate::hub_security_helpers::{
    check_mutation_origin_with_policy, is_ip_public_routable,
    parse_rfc3339_strict, should_attach_release_hub_bearer, validate_carrier_b64,
    validate_console_url, validate_https_host_not_private_literal,
};
use fdai_http_runtime::axum::http::{HeaderValue, Method};
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};
use fdai_http_runtime::{
    HubRemotePolicy, OperatorPrincipalKind, OperatorRole, ServerRuntimeConfig, VerifiedHubPrincipal,
};
use std::collections::BTreeSet;
use std::net::IpAddr;

async fn send_custom(
    port: u16,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: Option<String>,
) -> (StatusCode, Vec<u8>) {
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let uri = format!("http://127.0.0.1:{port}{path}");
    let mut b = HyperRequest::builder().method(method).uri(uri);
    for (k, v) in extra_headers {
        b = b.header(*k, *v);
    }
    let Ok(req) = b.body(Full::new(Bytes::from(body.unwrap_or_default()))) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Vec::new());
    };
    let Ok(resp) = client.request(req).await else {
        return (StatusCode::BAD_GATEWAY, Vec::new());
    };
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map(|c| c.to_bytes().to_vec())
        .unwrap_or_default();
    (status, bytes)
}

fn gen_ed25519() -> Result<(Ed25519KeyPair, String, String), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| String::from("keygen"))?;
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| String::from("kp"))?;
    let pub_b64 = B64.encode(kp.public_key().as_ref());
    let key_id = sha256_hex(kp.public_key().as_ref())[..16].to_string();
    Ok((kp, pub_b64, key_id))
}

#[tokio::test]
async fn p0_01_azure_update_routes_enforce_csrf_origin_content_type_and_remote_mode() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_lifecycle_hub_router_with_state(st);
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { return; };
    let Ok(addr) = listener.local_addr() else { return; };
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    // Missing Content-Type -> 415 on discover, update/dry-run, update, abort
    for path in [
        "/v1/azure-installations/discover",
        "/v1/azure-installations/update/dry-run",
        "/v1/azure-installations/update",
        "/v1/azure-installations/update/abort",
        "/v1/azure-installations/vulnerability-data/review",
        "/v1/azure-installations/vulnerability-data/apply",
    ] {
        let (code, _) = send_custom(addr.port(), "POST", path, &[], Some(String::from("{}"))).await;
        assert_eq!(code, StatusCode::UNSUPPORTED_MEDIA_TYPE, "path={path}");

        // Cross-origin -> 403 untrusted_origin
        let (oc, ob) = send_custom(
            addr.port(),
            "POST",
            path,
            &[
                ("content-type", "application/json"),
                ("origin", "https://evil.example"),
            ],
            Some(String::from("{}")),
        )
        .await;
        assert_eq!(oc, StatusCode::FORBIDDEN, "path={path} body={}", String::from_utf8_lossy(&ob));
        assert!(String::from_utf8_lossy(&ob).contains("untrusted_origin"));
    }

    // Valid same-origin JSON abort succeeds locally
    let origin = format!("http://127.0.0.1:{}", addr.port());
    let (ok_c, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/azure-installations/update/abort",
        &[("content-type", "application/json"), ("origin", &origin)],
        Some(String::from("{}")),
    )
    .await;
    assert_eq!(ok_c, StatusCode::OK);
    srv.abort();
}

#[test]
fn p0_02_route_rbac_separates_reader_contributor_and_approver_privileges() {
    let policy = HubRemotePolicy::default();
    let mk = |roles: &[OperatorRole]| VerifiedHubPrincipal {
        subject_id: String::from("user-1"),
        principal_kind: OperatorPrincipalKind::Human,
        username: Some(String::from("op@contoso.com")),
        authorized_party: Some(String::from("spa")),
        app_roles: BTreeSet::new(),
        scopes: [String::from("Hub.Access")].into_iter().collect(),
        groups: BTreeSet::new(),
        rbac_roles: roles.iter().copied().collect(),
        authenticated_via_credential: true,
    };

    let reader = mk(&[OperatorRole::Reader]);
    assert!(enforce_route_rbac(&Method::GET, "/v1/installations", &reader, &policy).is_ok());
    assert!(enforce_route_rbac(&Method::POST, "/v1/installations/i1/recompute", &reader, &policy).is_err());
    assert!(enforce_route_rbac(&Method::POST, "/v1/catalog/trust/approve", &reader, &policy).is_err());

    let contributor = mk(&[OperatorRole::Contributor]);
    assert!(enforce_route_rbac(&Method::POST, "/v1/installations/i1/recompute", &contributor, &policy).is_ok());
    assert!(enforce_route_rbac(&Method::POST, "/v1/catalog/trust/approve", &contributor, &policy).is_err());
    assert!(enforce_route_rbac(&Method::POST, "/v1/installations/i1/enrollment/approve", &contributor, &policy).is_err());

    let approver = mk(&[OperatorRole::Approver]);
    assert!(enforce_route_rbac(&Method::POST, "/v1/catalog/trust/approve", &approver, &policy).is_ok());
    assert!(enforce_route_rbac(&Method::POST, "/v1/installations/i1/edition-upgrade", &approver, &policy).is_ok());
}

#[test]
fn p0_03_hub_refuses_non_loopback_bind_without_remote_entra_auth() {
    if std::env::var("FDAI_ENTRA_TENANT_ID").is_ok()
        || std::env::var("FDAI_HUB_ALLOW_UNAUTHENTICATED_NON_LOOPBACK").is_ok()
    {
        return;
    }
    let bad = ServerRuntimeConfig {
        service_id: String::from("hub"),
        host: String::from("0.0.0.0"),
        port: 8021,
        static_dir: None,
        cors_allow_origins: Vec::new(),
        console_runtime_config_json: None,
    };
    assert!(bad.validate().is_err());

    let ok_loop = ServerRuntimeConfig {
        host: String::from("127.0.0.1"),
        ..bad
    };
    assert!(ok_loop.validate().is_ok());
}

#[tokio::test]
async fn p0_04_tuf_and_catalog_reject_self_signed_missing_tuf_tampered_binding_and_bad_digests() -> Result<(), String> {
    let (kp, pub_b64, key_id) = gen_ed25519()?;
    let dg = format!("sha256:{}", "a".repeat(64));
    let export_val = json!({
        "revision": 4,
        "expires_at": "2099-01-01T00:00:00Z",
        "public_key_b64": pub_b64,
        "channels": {"RELEASE": ["0.7.0"]},
        "releases": [{
            "id": "0.7.0",
            "digest": "b".repeat(64),
            "channels": ["RELEASE"],
            "published_at": "2026-12-20T00:00:00Z",
            "recalled_at": null,
            "manifest": json!({"images": {"console-v1": dg}}).to_string()
        }]
    });
    let export_raw = canonical_json_bytes(&export_val);
    let export_sha = sha256_hex(&export_raw);
    let export_sig = B64.encode(kp.sign(&export_raw).as_ref());

    // 1. Self-signed export MUST fail closed when trust is unconfigured (no pinned key or sha pin)
    let st_untrusted = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    {
        let mut g = st_untrusted.data.write().map_err(|_| String::from("lock"))?;
        let err = adopt_export_into_state(
            &st_untrusted,
            &mut g,
            &export_raw,
            &export_sig,
            Some(&key_id),
            "op",
            "test",
            None,
        )
        .err();
        assert_eq!(err.map(|e| e.code), Some(String::from("catalog_trust_not_configured")));
    }

    // 2. Invalid image digest MUST be rejected even with valid pinned key signature
    let bad_export_val = json!({
        "revision": 5,
        "expires_at": "2099-01-01T00:00:00Z",
        "channels": {"RELEASE": ["0.7.1"]},
        "releases": [{
            "id": "0.7.1",
            "digest": "c".repeat(64),
            "channels": ["RELEASE"],
            "published_at": "2026-12-20T00:00:00Z",
            "recalled_at": null,
            "manifest": json!({"images": {"console-v1": "not-a-sha256-digest"}}).to_string()
        }]
    });
    let bad_raw = canonical_json_bytes(&bad_export_val);
    let bad_sig = B64.encode(kp.sign(&bad_raw).as_ref());
    {
        let mut g = st_untrusted.data.write().map_err(|_| String::from("lock"))?;
        g.catalog_trust.trusted_key_id = Some(key_id.clone());
        g.catalog_trust.trusted_public_key_b64 = Some(pub_b64.clone());
        let err = adopt_export_into_state(
            &st_untrusted,
            &mut g,
            &bad_raw,
            &bad_sig,
            Some(&key_id),
            "op",
            "test",
            None,
        )
        .err();
        assert_eq!(err.map(|e| e.code), Some(String::from("invalid_image_digest")));
    }

    // 3. Valid full TUF chain passes execute_live_update_check; missing/mismatched TUF fails closed
    let targets_body = json!({
        "role": "targets",
        "version": 4,
        "expires_at": "2099-01-01T00:00:00Z",
        "export_sha256": export_sha,
        "export_signature": export_sig,
        "release_count": 1,
        "max_recall_sequence": 0,
    });
    let snapshot_body = json!({
        "role": "snapshot",
        "version": 4,
        "expires_at": "2099-01-01T00:00:00Z",
        "targets_version": 4,
        "targets_sha256": sha256_hex(&canonical_json_bytes(&targets_body)),
    });
    let timestamp_body = json!({
        "role": "timestamp",
        "version": 4,
        "expires_at": "2099-01-01T00:00:00Z",
        "snapshot_version": 4,
        "snapshot_sha256": sha256_hex(&canonical_json_bytes(&snapshot_body)),
    });
    let root_body = json!({
        "role": "root",
        "version": 1,
        "expires_at": "2099-01-01T00:00:00Z",
        "key_id": key_id,
        "public_key_b64": pub_b64,
        "threshold": 1,
    });
    let tuf_bundle = json!({
        "root": {"signed": root_body, "signature": B64.encode(kp.sign(&canonical_json_bytes(&root_body)).as_ref())},
        "targets": {"signed": targets_body, "signature": B64.encode(kp.sign(&canonical_json_bytes(&targets_body)).as_ref())},
        "snapshot": {"signed": snapshot_body, "signature": B64.encode(kp.sign(&canonical_json_bytes(&snapshot_body)).as_ref())},
        "timestamp": {"signed": timestamp_body, "signature": B64.encode(kp.sign(&canonical_json_bytes(&timestamp_body)).as_ref())},
    });

    let exp_clone = export_raw.clone();
    let sig_clone = export_sig.clone();
    let kid_clone = key_id.clone();
    let tuf_clone = tuf_bundle.to_string();
    let rh_ok = Router::new()
        .route("/v1/catalog/export", get(move || async move {
            Response::builder()
                .status(StatusCode::OK)
                .header("content-type", "application/json")
                .header("x-fdai-export-signature", sig_clone)
                .header("x-fdai-export-key-id", kid_clone)
                .body(Body::from(exp_clone))
                .unwrap_or_else(|_| Response::new(Body::empty()))
        }))
        .route("/v1/catalog/metadata", get(move || async move {
            json_resp(StatusCode::OK, &serde_json::from_str::<Value>(&tuf_clone).unwrap_or_else(|_| json!({})))
        }));
    let rh_l = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let rh_addr = rh_l.local_addr().map_err(|e| e.to_string())?;
    let rh_srv = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(rh_l, rh_ok).await; });

    let st_ok = LifecycleHubState::open_ephemeral(&format!("http://127.0.0.1:{}", rh_addr.port()));
    {
        let mut g = st_ok.data.write().map_err(|_| String::from("lock"))?;
        g.catalog_trust.trusted_key_id = Some(key_id.clone());
        g.catalog_trust.trusted_public_key_b64 = Some(pub_b64.clone());
    }
    let check_ok = execute_live_update_check(&st_ok).await.map_err(|e| e.code)?;
    assert_eq!(check_ok["outcome"], "review_required");
    assert_eq!(check_ok["integrity"]["verified"], true);
    rh_srv.abort();

    // Missing /v1/catalog/metadata (404) MUST fail closed (NOT treat None as verified!)
    let exp_clone2 = export_raw.clone();
    let sig_clone2 = export_sig.clone();
    let kid_clone2 = key_id.clone();
    let rh_no_tuf = Router::new().route("/v1/catalog/export", get(move || async move {
        Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "application/json")
            .header("x-fdai-export-signature", sig_clone2)
            .header("x-fdai-export-key-id", kid_clone2)
            .body(Body::from(exp_clone2))
            .unwrap_or_else(|_| Response::new(Body::empty()))
    }));
    let rh_l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let rh_addr2 = rh_l2.local_addr().map_err(|e| e.to_string())?;
    let rh_srv2 = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(rh_l2, rh_no_tuf).await; });

    let st_fail = LifecycleHubState::open_ephemeral(&format!("http://127.0.0.1:{}", rh_addr2.port()));
    {
        let mut g = st_fail.data.write().map_err(|_| String::from("lock"))?;
        g.catalog_trust.trusted_key_id = Some(key_id);
        g.catalog_trust.trusted_public_key_b64 = Some(pub_b64);
    }
    let check_fail = execute_live_update_check(&st_fail).await.map_err(|e| e.code)?;
    assert_eq!(check_fail["outcome"], "failed");
    rh_srv2.abort();
    Ok(())
}

#[tokio::test]
async fn p0_05_offline_bundle_import_requires_server_verified_ed25519_and_checksums() -> Result<(), String> {
    let (kp, pub_b64, key_id) = gen_ed25519()?;
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    {
        let mut g = st.data.write().map_err(|_| String::from("lock"))?;
        g.catalog_trust.trusted_key_id = Some(key_id);
        g.catalog_trust.trusted_public_key_b64 = Some(pub_b64);
    }
    let app = build_lifecycle_hub_router_with_state(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let srv = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(listener, app).await; });

    // 1. Self-attested booleans alone MUST be rejected
    let (c_bad, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/bundle-imports",
        &[("content-type", "application/json")],
        Some(json!({
            "bundle_id": "bundle-1",
            "confirmation": "bundle-1",
            "signature_verified": true,
            "checksums_verified": true,
        }).to_string()),
    ).await;
    assert_eq!(c_bad, StatusCode::UNPROCESSABLE_ENTITY);

    // 2. Cryptographically signed manifest + verified checksums MUST succeed
    let export_raw = r#"{"revision":1,"releases":[]}"#;
    let export_sha = sha256_hex(export_raw.as_bytes());
    let manifest = json!({
        "bundle_id": "bundle-1",
        "catalog_export_sha256": export_sha,
        "checksums": [{"path": "catalog/export.json", "sha256": export_sha}],
    });
    let manifest_bytes = canonical_json_bytes(&manifest);
    let sig = B64.encode(kp.sign(&manifest_bytes).as_ref());

    let (c_ok, b_ok) = send_custom(
        addr.port(),
        "POST",
        "/v1/bundle-imports",
        &[("content-type", "application/json")],
        Some(json!({
            "bundle_id": "bundle-1",
            "confirmation": "bundle-1",
            "manifest": manifest,
            "signature": sig,
            "catalog_export_raw": export_raw,
            "checksums": [{"path": "catalog/export.json", "sha256": export_sha, "content": export_raw}],
        }).to_string()),
    ).await;
    assert_eq!(c_ok, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b_ok));

    // 3. Tampered checksum content MUST fail even with valid signature
    let (c_tamper, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/bundle-imports",
        &[("content-type", "application/json")],
        Some(json!({
            "bundle_id": "bundle-2",
            "confirmation": "bundle-2",
            "extends_bundle_id": "bundle-1",
            "manifest": manifest,
            "signature": sig,
            "checksums": [{"path": "catalog/export.json", "sha256": export_sha, "content": "TAMPERED"}],
        }).to_string()),
    ).await;
    assert_eq!(c_tamper, StatusCode::UNPROCESSABLE_ENTITY);
    srv.abort();
    Ok(())
}

#[test]
fn p0_06_and_p2_02_corrupt_ed25519_key_fails_closed_without_overwrite_and_new_key_is_0600() -> Result<(), String> {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-key-test")
        .map_err(String::from)?;
    let corrupt_path = dir.join("corrupt.pkcs8");
    std::fs::write(&corrupt_path, b"not-a-valid-pkcs8-key").map_err(|e| e.to_string())?;
    let res = LifecycleHubState::try_open_with_config_and_dev_channel(
        None,
        Some(corrupt_path.clone()),
        String::from("http://127.0.0.1:8022"),
        String::from("test"),
        None,
        HubRemotePolicy::default(),
        false,
    );
    assert!(res.is_err());
    let preserved = std::fs::read(&corrupt_path).map_err(|e| e.to_string())?;
    assert_eq!(preserved, b"not-a-valid-pkcs8-key");

    let fresh_path = dir.join("fresh.pkcs8");
    let st = LifecycleHubState::try_open_with_config_and_dev_channel(
        None,
        Some(fresh_path.clone()),
        String::from("http://127.0.0.1:8022"),
        String::from("test"),
        None,
        HubRemotePolicy::default(),
        false,
    )?;
    assert!(!st.sign_b64(b"hello").is_empty());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&fresh_path)
            .map_err(|e| e.to_string())?
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn p1_19_enrollment_prevents_key_mismatch_and_pending_overwrite() -> Result<(), String> {
    let (kp, pub_b64, key_id) = gen_ed25519()?;
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let app = build_lifecycle_hub_router_with_state(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let srv = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(listener, app).await; });

    // Mismatched key_id rejected
    let (c_bad_kid, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/installations/inst-enroll-sec/enrollment",
        &[("content-type", "application/json")],
        Some(json!({
            "installation_key_id": "forged-key-id",
            "public_key_b64": pub_b64,
            "channel": "RELEASE",
        }).to_string()),
    ).await;
    assert_eq!(c_bad_kid, StatusCode::UNPROCESSABLE_ENTITY);

    // Mismatched signed installation_id rejected
    let wrong_inner = canonical_json_bytes(&json!({
        "installation_id": "other-inst",
        "installation_key_id": key_id,
        "public_key_b64": pub_b64,
        "channel": "RELEASE",
    }));
    let wrong_proof = B64.encode(kp.sign(&wrong_inner).as_ref());
    let (c_bad_id, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/installations/inst-enroll-sec/enrollment",
        &[("content-type", "application/json")],
        Some(json!({"signed_payload": B64.encode(&wrong_inner), "proof": wrong_proof}).to_string()),
    ).await;
    assert_eq!(c_bad_id, StatusCode::UNPROCESSABLE_ENTITY);

    // Valid enrollment accepted once; second attempt returns 409 Conflict (no overwrite!)
    let good_inner = canonical_json_bytes(&json!({
        "installation_id": "inst-enroll-sec",
        "installation_key_id": key_id,
        "public_key_b64": pub_b64,
        "channel": "RELEASE",
        "console_url": "http://localhost.evil.com",
    }));
    let good_proof = B64.encode(kp.sign(&good_inner).as_ref());
    // Also verifies P2-04 console_url prefix bypass is blocked!
    let (c_bad_url, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/installations/inst-enroll-sec/enrollment",
        &[("content-type", "application/json")],
        Some(json!({"signed_payload": B64.encode(&good_inner), "proof": good_proof}).to_string()),
    ).await;
    assert_eq!(c_bad_url, StatusCode::UNPROCESSABLE_ENTITY);

    let ok_inner = canonical_json_bytes(&json!({
        "installation_id": "inst-enroll-sec",
        "installation_key_id": key_id,
        "public_key_b64": pub_b64,
        "channel": "RELEASE",
        "console_url": "https://console.example.com",
    }));
    let ok_proof = B64.encode(kp.sign(&ok_inner).as_ref());
    let (c_ok, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/installations/inst-enroll-sec/enrollment",
        &[("content-type", "application/json")],
        Some(json!({"signed_payload": B64.encode(&ok_inner), "proof": ok_proof}).to_string()),
    ).await;
    assert_eq!(c_ok, StatusCode::ACCEPTED);

    let (c_dup, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/installations/inst-enroll-sec/enrollment",
        &[("content-type", "application/json")],
        Some(json!({"signed_payload": B64.encode(&ok_inner), "proof": ok_proof}).to_string()),
    ).await;
    assert_eq!(c_dup, StatusCode::CONFLICT);
    srv.abort();
    Ok(())
}

#[test]
fn p1_21_p1_25_p2_01_p2_03_p2_04_p3_06_security_invariants() -> Result<(), String> {
    // P1-21 SSRF & bearer guard & key-mode trust approval
    for private in ["127.0.0.1", "169.254.169.254", "10.0.0.1", "172.16.5.1", "192.168.1.1", "::1", "fc00::1", "fe80::1", "::ffff:169.254.169.254"] {
        let ip: IpAddr = private.parse().map_err(|e: std::net::AddrParseError| e.to_string())?;
        assert!(!is_ip_public_routable(ip), "must block {private}");
    }
    let pub_ip: IpAddr = "20.42.65.88".parse().map_err(|e: std::net::AddrParseError| e.to_string())?;
    assert!(is_ip_public_routable(pub_ip));
    assert!(validate_https_host_not_private_literal("169.254.169.254").is_err());
    assert!(validate_https_host_not_private_literal("localhost").is_err());
    assert!(!should_attach_release_hub_bearer("https://attacker.invalid/v1/catalog/export"));
    assert!(!should_attach_release_hub_bearer("http://127.0.0.1:8022/v1/catalog/export"));

    let (_, pk1, kid1) = gen_ed25519()?;
    let (_, pk2, kid2) = gen_ed25519()?;
    let mut data = crate::hub_state::PersistedLifecycleHubData::fresh(String::from("http://127.0.0.1:8022"), String::from("test"));
    let mut bad_key_body = Map::new();
    bad_key_body.insert(String::from("key_id"), json!("wrong-kid"));
    bad_key_body.insert(String::from("public_key_b64"), json!(pk1));
    bad_key_body.insert(String::from("reason"), json!("initial pin"));
    bad_key_body.insert(String::from("confirmation"), json!("approve wrong-kid"));
    assert!(apply_catalog_trust_approval(&mut data, &bad_key_body, "op").is_err());

    let mut good_key_body = Map::new();
    good_key_body.insert(String::from("key_id"), json!(kid1));
    good_key_body.insert(String::from("public_key_b64"), json!(pk1));
    good_key_body.insert(String::from("reason"), json!("initial pin"));
    good_key_body.insert(String::from("confirmation"), json!(format!("approve-key {kid1}")));
    assert!(apply_catalog_trust_approval(&mut data, &good_key_body, "op").is_ok());

    // Replacing pinned key without replace_existing + previous_key_id MUST return 409
    let mut swap_body = Map::new();
    swap_body.insert(String::from("key_id"), json!(kid2));
    swap_body.insert(String::from("public_key_b64"), json!(pk2));
    swap_body.insert(String::from("reason"), json!("rotate key"));
    swap_body.insert(String::from("confirmation"), json!(format!("approve-key {kid2}")));
    assert_eq!(apply_catalog_trust_approval(&mut data, &swap_body, "op").err().map(|e| e.status), Some(409));

    // P1-25 check_mutation_origin blocks http downgrade in remote mode
    let remote_pol = HubRemotePolicy {
        service_id: String::from("hub"),
        remote_origin: Some(String::from("https://hub.example.com")),
        tenant_id: Some(String::from("t-1")),
        audience: Some(String::from("a-1")),
        allowed_hosts: [String::from("hub.example.com")].into_iter().collect(),
        ..HubRemotePolicy::default()
    };
    let mut hdr_http = HeaderMap::new();
    hdr_http.insert(header::ORIGIN, HeaderValue::from_static("http://hub.example.com"));
    hdr_http.insert(header::HOST, HeaderValue::from_static("hub.example.com"));
    assert!(check_mutation_origin_with_policy(&hdr_http, &remote_pol).is_err());
    let mut hdr_https = HeaderMap::new();
    hdr_https.insert(header::ORIGIN, HeaderValue::from_static("https://hub.example.com"));
    hdr_https.insert(header::HOST, HeaderValue::from_static("hub.example.com"));
    assert!(check_mutation_origin_with_policy(&hdr_https, &remote_pol).is_ok());

    // P2-01 strict RFC3339 parsing (no panics, leap years, offsets)
    assert!(parse_rfc3339_strict("0000-00-00T00:00:00Z").is_none());
    assert!(parse_rfc3339_strict("2026-02-29T00:00:00Z").is_none());
    assert!(parse_rfc3339_strict("2026-13-01T00:00:00Z").is_none());
    assert!(parse_rfc3339_strict("2026-01-01T25:00:00Z").is_none());
    assert!(parse_rfc3339_strict("1969-12-31T23:59:59Z").is_none());
    assert!(parse_rfc3339_strict("999999999999-01-01T00:00:00Z").is_none());
    assert!(parse_rfc3339_strict("2024-02-29T23:59:59Z").is_some());
    assert_eq!(
        parse_rfc3339_strict("2026-12-23T09:00:00+09:00"),
        parse_rfc3339_strict("2026-12-23T00:00:00Z")
    );

    // P2-03 carrier_b64 & P2-04 console_url
    assert!(validate_carrier_b64("not!!valid!!base64").is_err());
    assert!(validate_carrier_b64(&B64.encode(b"valid-carrier")).is_ok());
    assert!(validate_console_url("http://localhost.evil.com").is_err());
    assert!(validate_console_url("http://127.0.0.1:3000").is_ok());
    assert!(validate_console_url("https://console.example.com").is_ok());

    // P3-06 migrated stubs removed (C-8); `/migrated/routes` 404 is verified in hub_w2_tests.rs.
    Ok(())
}

#[tokio::test]
async fn p1_23_atomic_edition_upgrade_does_not_leak_carrier_on_validation_failure_and_remote_setup_renders_notice() -> Result<(), String> {
    // 1. Atomic edition upgrade: inline carrier must NOT persist when target_edition == current_edition (409)
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    {
        let mut g = st.data.write().map_err(|_| String::from("lock"))?;
        g.installations.insert(String::from("inst-atomic"), InstallationRecord {
            installation_id: String::from("inst-atomic"),
            enrollment: String::from("enrolled"),
            installation_key_id: String::from("k1"),
            installation_public_key_b64: None,
            channel: String::from("RELEASE"),
            version_range: String::from("*"),
            region: String::from("koreacentral"),
            allowed_regions: vec![String::from("koreacentral")],
            windows: Vec::new(),
            plan_duration_minutes: 60,
            upgrade_policy: String::from("auto"),
            approved_target_release: None,
            product: None,
            settings_digest: String::from("d"),
            configuration_digest: String::from("c"),
            reported_at: String::from("2026-12-23T00:00:00Z"),
            schema_revision: 1,
            current_release: None,
            health: Some(String::from("healthy")),
            entities: Vec::new(),
            suppressions: Vec::new(),
            last_evaluation: None,
            plan_sequence: 0,
            console_url: None,
            entitlement_status: Some(String::from("active-full")),
            current_edition: Some(String::from("full-enterprise")),
            desired_edition: None,
            approved_target_edition: None,
            allow_trial_watermark_upgrade: false,
            override_maintenance_window: false,
            desired_stencil_panels: Vec::new(),
            database_mode: Some(String::from("managed")),
            observed_workloads: vec![String::from("console-v1")],
            applied_command_ids: Vec::new(),
            command_block_reason: None,
        });
    }
    let app = build_lifecycle_hub_router_with_state(Arc::clone(&st));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let addr = l.local_addr().map_err(|e| e.to_string())?;
    let srv = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(l, app).await; });

    let (code, _) = send_custom(
        addr.port(),
        "POST",
        "/v1/installations/inst-atomic/edition-upgrade",
        &[("content-type", "application/json")],
        Some(json!({
            "target_edition": "full-enterprise",
            "confirmation": "inst-atomic",
            "carrier_b64": B64.encode(b"should-not-leak"),
        }).to_string()),
    ).await;
    assert_eq!(code, StatusCode::CONFLICT);
    {
        let g = st.data.read().map_err(|_| String::from("lock"))?;
        assert!(!g.entitlement_handoffs.contains_key("inst-atomic"));
    }
    srv.abort();

    // 2. Remote mode GET /setup returns clean CLI notice HTML (not broken wizard)
    let remote_pol = HubRemotePolicy {
        service_id: String::from("hub"),
        remote_origin: Some(String::from("https://127.0.0.1")),
        tenant_id: Some(String::from("t-1")),
        audience: Some(String::from("a-1")),
        allowed_hosts: [String::from("127.0.0.1")].into_iter().collect(),
        ..HubRemotePolicy::default()
    };
    let st_rem = LifecycleHubState::open_with_config_and_dev_channel(
        None,
        None,
        String::from("http://127.0.0.1:1"),
        String::from("test"),
        None,
        remote_pol,
        false,
    );
    let app_rem = build_lifecycle_hub_router_with_state(st_rem);
    let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let addr2 = l2.local_addr().map_err(|e| e.to_string())?;
    let srv2 = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(l2, app_rem).await; });
    let (sc, sb) = send_custom(addr2.port(), "GET", "/setup", &[], None).await;
    assert_eq!(sc, StatusCode::OK);
    let html = String::from_utf8_lossy(&sb);
    assert!(html.contains("fdai-hub start"), "unexpected remote /setup html: {html}");
    assert!(html.contains("FDAI Setup Wizard Runs Locally"), "unexpected remote /setup branding: {html}");
    srv2.abort();
    Ok(())
}

#[test]
fn c1_state_signature_accepts_v1_and_v2_active_command_ids_and_rejects_tampering() -> Result<(), String> {
    use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
    use fdai_http_runtime::base64::Engine as _;
    use fdai_http_runtime::ring::rand::SystemRandom;
    use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

    let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "gen")?;
    let kp = Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "kp")?;
    let pk = B64.encode(kp.public_key().as_ref());
    let inst_id = "inst-c1";
    let reported_at = "2026-12-24T05:00:00Z";

    // v1 payload (no active_command_ids) remains valid
    let v1_signed = json!({
        "installation_id": inst_id,
        "reported_at": reported_at,
        "current_release": "0.6.0",
        "health": "healthy",
        "schema_revision": 2,
    });
    let v1_sig = B64.encode(kp.sign(&crate::hub_state::canonical_json_bytes(&v1_signed)).as_ref());
    let v1_body = v1_signed.as_object().cloned().ok_or("obj")?;
    assert!(crate::hub_edition_routes::verify_state_signature(
        inst_id, reported_at, &v1_body, &pk, &v1_sig
    ));

    // v2 payload (with signed active_command_ids + command_block_reason) verifies and rejects tampering
    let v2_signed = json!({
        "installation_id": inst_id,
        "reported_at": reported_at,
        "current_release": "0.6.0",
        "health": "healthy",
        "schema_revision": 2,
        "active_command_ids": ["cmd-1", "cmd-2"],
        "command_block_reason": "suppressed_by_command:cmd-1",
    });
    let v2_sig = B64.encode(kp.sign(&crate::hub_state::canonical_json_bytes(&v2_signed)).as_ref());
    let mut v2_body = v2_signed.as_object().cloned().ok_or("obj")?;
    assert!(crate::hub_edition_routes::verify_state_signature(
        inst_id, reported_at, &v2_body, &pk, &v2_sig
    ));
    v2_body.insert(String::from("active_command_ids"), json!(["cmd-1"]));
    assert!(
        !crate::hub_edition_routes::verify_state_signature(inst_id, reported_at, &v2_body, &pk, &v2_sig),
        "tampering with active_command_ids must invalidate signature"
    );
    Ok(())
}
