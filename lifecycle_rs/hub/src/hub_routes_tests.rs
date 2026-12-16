use super::*;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

async fn send_req(port: u16, method: &str, path: &str, body: Option<String>) -> (StatusCode, Vec<u8>) {
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let uri = format!("http://127.0.0.1:{port}{path}");
    let mut b = HyperRequest::builder().method(method).uri(uri);
    if body.is_some() {
        b = b.header("content-type", "application/json");
    }
    let Ok(req) = b.body(Full::new(Bytes::from(body.unwrap_or_default()))) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Vec::new());
    };
    let Ok(resp) = client.request(req).await else {
        return (StatusCode::BAD_GATEWAY, Vec::new());
    };
    let status = resp.status();
    let bytes = resp.into_body().collect().await.map(|c| c.to_bytes().to_vec()).unwrap_or_default();
    (status, bytes)
}

#[tokio::test]
async fn enrollment_plan_superseded_withdrawal_and_audit_chain_work() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_lifecycle_hub_router_with_state(st.clone());
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { return; };
    let Ok(addr) = listener.local_addr() else { return; };
    let srv = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(listener, app).await; });

    // Customer mode (default open_ephemeral) rejects DEV enrollment with 403
    let (dev_code, dev_body) = send_req(addr.port(), "POST", "/v1/installations/inst-alpha/enrollment", Some(json!({"installation_key_id": "key-alpha-001", "channel": "DEV"}).to_string())).await;
    assert_eq!(dev_code, StatusCode::FORBIDDEN);
    assert!(String::from_utf8_lossy(&dev_body).contains("dev_channel_requires_vendor_key"));

    let (c1, b1) = send_req(addr.port(), "POST", "/v1/installations/inst-alpha/enrollment", Some(json!({"installation_key_id": "key-alpha-001", "channel": "RELEASE_CANDIDATE"}).to_string())).await;
    assert_eq!(c1, StatusCode::ACCEPTED);
    assert!(String::from_utf8_lossy(&b1).contains("key-alpha-001"));

    let (c2, _) = send_req(addr.port(), "POST", "/v1/installations/inst-alpha/enrollment/approve", Some(json!({"installation_key_id": "key-alpha-001"}).to_string())).await;
    assert_eq!(c2, StatusCode::OK);

    // Customer mode also blocks switching an installation to DEV
    let (sw_code, _) = send_req(addr.port(), "POST", "/v1/installations/inst-alpha/channel", Some(json!({"channel": "DEV"}).to_string())).await;
    assert_eq!(sw_code, StatusCode::FORBIDDEN);

    let (c3, b3) = send_req(addr.port(), "GET", "/v1/audit", None).await;
    assert_eq!(c3, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b3).contains("\"chain_intact\":true"));

    // SemVer numeric ordering & range check (1.10.0 > 1.9.0)
    assert_eq!(
        crate::hub_state::compare_semver("1.10.0", "1.9.0"),
        std::cmp::Ordering::Greater
    );
    assert!(crate::hub_state::semver_matches_range("1.10.0", ">=1.9.0,<2.0.0"));
    assert!(!crate::hub_state::semver_matches_range("2.0.0", ">=1.9.0,<2.0.0"));

    // Duplicate JSON key smuggling MUST be rejected with 422
    let (dup_code, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-alpha/suppressions",
        Some(String::from("{\"scope\":\"installation\",\"scope\":\"other\",\"ends_at\":\"2099-01-01T00:00:00Z\",\"confirmation\":\"inst-alpha\"}")),
    ).await;
    assert_eq!(dup_code, StatusCode::UNPROCESSABLE_ENTITY);

    // Connection change without matching confirmation MUST fail with 422
    let (conn_code, _) = send_req(
        addr.port(),
        "POST",
        "/v1/release-hub/connection",
        Some(json!({"revision": 0, "endpoint": "http://127.0.0.1:8091", "reason": "change", "confirmation": "wrong"}).to_string()),
    ).await;
    assert_eq!(conn_code, StatusCode::UNPROCESSABLE_ENTITY);

    srv.abort();
}

#[tokio::test]
async fn signed_plan_embeds_target_images_and_verifies_signed_agent_reports() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_lifecycle_hub_router_with_state(st.clone());
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { return; };
    let Ok(addr) = listener.local_addr() else { return; };
    let srv = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(listener, app).await; });

    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("pkcs8");
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("kp");
    let pub_b64 = B64.encode(kp.public_key().as_ref());
    let key_id = sha256_hex(kp.public_key().as_ref())[..16].to_string();
    let enroll_payload = canonical_json_bytes(&json!({
        "installation_id": "inst-signed-01",
        "installation_key_id": key_id,
        "public_key_b64": pub_b64,
        "channel": "RELEASE_CANDIDATE",
        "version_range": ">=0.5.0 <1.0.0",
        "region": "koreacentral",
        "schema_revision": 1,
    }));
    let enroll_proof = B64.encode(kp.sign(&enroll_payload).as_ref());
    let (ec, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-signed-01/enrollment-request",
        Some(json!({
            "signed_payload": B64.encode(&enroll_payload),
            "proof": enroll_proof,
        }).to_string()),
    ).await;
    assert_eq!(ec, StatusCode::ACCEPTED);

    let (ac, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-signed-01/enrollment/approve",
        Some(json!({"installation_key_id": key_id}).to_string()),
    ).await;
    assert_eq!(ac, StatusCode::OK);

    let dg_console = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
    let dg_core = "sha256:2222222222222222222222222222222222222222222222222222222222222222";
    {
        let mut g = st.data.write().expect("write");
        g.accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
            revision: 3,
            sha256: sha256_hex(b"cat-v3"),
            expires_at: String::from("2099-01-01T00:00:00Z"),
            releases: vec![crate::hub_state::AcceptedCatalogRelease {
                release_id: String::from("0.6.0"),
                digest: sha256_hex(b"manifest-0.6.0"),
                source_commit: String::from("abcdef0123456789abcdef0123456789abcdef01"),
                platform_tag: String::from("v0.6.0-lite-observe-alert"),
                channels: vec![String::from("RELEASE_CANDIDATE")],
                schema_target: Some(2),
                schema_range: None,
                images: vec![
                    json!({"component": "console-v4", "image_digest": dg_console}),
                    json!({"component": "core-control-plane", "image_digest": dg_core}),
                ],
                recall_notices: Vec::new(),
                recalled: false,
            }],
            channels: BTreeMap::from([(String::from("RELEASE_CANDIDATE"), vec![String::from("0.6.0")])]),
        });
        st.evaluate_and_plan_locked(&mut g, "inst-signed-01").expect("plan");
    }

    let (pc, pb) = send_req(addr.port(), "GET", "/v1/installations/inst-signed-01/plan", None).await;
    assert_eq!(pc, StatusCode::OK);
    let plan: Value = serde_json::from_slice(&pb).expect("plan json");
    assert_eq!(plan["target_release_id"], "0.6.0");
    assert_eq!(plan["target_schema_revision"], 2);
    assert_eq!(plan["target_images"]["console-v4"], dg_console);
    assert_eq!(plan["target_images"]["core-control-plane"], dg_core);
    let plan_id = plan["plan_id"].as_str().expect("plan_id");
    let exact_digest = plan["exact_plan_digest"].as_str().expect("digest");
    let hub_sig = plan["signature"].as_str().expect("sig");
    let unsigned = json!({
        "plan_id": plan["plan_id"],
        "installation_id": plan["installation_id"],
        "sequence": plan["sequence"],
        "plan_type": plan["plan_type"],
        "target_release_id": plan["target_release_id"],
        "target_release_digest": plan["target_release_digest"],
        "target_images": plan["target_images"],
        "target_schema_revision": plan["target_schema_revision"],
        "source_state_digest": plan["source_state_digest"],
        "configuration_digest": plan["configuration_digest"],
        "hub_key_id": plan["hub_key_id"],
        "entity_ids": plan["entity_ids"],
        "expires_at": plan["expires_at"],
    });
    assert!(LifecycleHubState::verify_ed25519_b64(
        &st.hub_public_key_b64,
        &canonical_json_bytes(&unsigned),
        hub_sig,
    ));

    // Forged agent signature MUST be rejected with 403
    let (bad_rc, _) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/inst-signed-01/plans/{plan_id}/reports"),
        Some(json!({
            "attempt": 1,
            "outcome": "apply-started",
            "reason_code": "starting",
            "exact_plan_digest": exact_digest,
            "reported_at": "2026-12-14T10:00:00Z",
            "signature": B64.encode(b"forged-signature-bytes-00000000000000000000000000000000000000000"),
        }).to_string()),
    ).await;
    assert_eq!(bad_rc, StatusCode::FORBIDDEN);

    // Valid signed apply-started + applied reports advance installation to 0.6.0
    for (attempt, outcome, reason, ts) in [
        (1_u64, "apply-started", "starting", "2026-12-14T10:00:01Z"),
        (2_u64, "applied", "verified", "2026-12-14T10:00:10Z"),
    ] {
        let signed_body = canonical_json_bytes(&json!({
            "installation_id": "inst-signed-01",
            "plan_id": plan_id,
            "attempt": attempt,
            "outcome": outcome,
            "reason_code": reason,
            "exact_plan_digest": exact_digest,
            "reported_at": ts,
        }));
        let sig = B64.encode(kp.sign(&signed_body).as_ref());
        let (rc, _) = send_req(
            addr.port(),
            "POST",
            &format!("/v1/installations/inst-signed-01/plans/{plan_id}/reports"),
            Some(json!({
                "attempt": attempt,
                "outcome": outcome,
                "reason_code": reason,
                "exact_plan_digest": exact_digest,
                "reported_at": ts,
                "observed_schema_revision": 2,
                "observed_health": "healthy",
                "signature": sig,
            }).to_string()),
        ).await;
        assert_eq!(rc, StatusCode::ACCEPTED);
    }

    let (ic, ib) = send_req(addr.port(), "GET", "/v1/installations/inst-signed-01", None).await;
    assert_eq!(ic, StatusCode::OK);
    let inst_doc: Value = serde_json::from_slice(&ib).expect("inst json");
    assert_eq!(inst_doc["current_release"], "0.6.0");
    assert_eq!(inst_doc["schema_revision"], 2);
    assert_eq!(inst_doc["health"], "healthy");

    srv.abort();
}

#[tokio::test]
async fn catalog_releases_returns_newest_semver_first() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    {
        let mut g = st.data.write().expect("write");
        let mk = |id: &str| crate::hub_state::AcceptedCatalogRelease {
            release_id: String::from(id),
            digest: sha256_hex(id.as_bytes()),
            source_commit: String::from("abcdef0123456789abcdef0123456789abcdef01"),
            platform_tag: format!("v{id}"),
            channels: vec![String::from("RELEASE_CANDIDATE"), String::from("RELEASE")],
            schema_target: Some(1),
            schema_range: None,
            images: Vec::new(),
            recall_notices: Vec::new(),
            recalled: false,
        };
        g.accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
            revision: 10,
            sha256: sha256_hex(b"cat-v10"),
            expires_at: String::from("2099-01-01T00:00:00Z"),
            releases: vec![mk("0.5.0"), mk("0.5.2"), mk("0.5.10"), mk("0.5.4"), mk("0.5.5-rc.1"), mk("0.5.5")],
            channels: BTreeMap::from([(
                String::from("RELEASE"),
                vec![String::from("0.5.0"), String::from("0.5.10"), String::from("0.5.4"), String::from("0.5.5")],
            )]),
        });
    }
    let app = build_lifecycle_hub_router_with_state(st.clone());
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { return; };
    let Ok(addr) = listener.local_addr() else { return; };
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let (status, body) = send_req(addr.port(), "GET", "/v1/catalog/releases", None).await;
    assert_eq!(status, StatusCode::OK);
    let doc: Value = serde_json::from_slice(&body).expect("json");
    let ids: Vec<&str> = doc["releases"]
        .as_array()
        .expect("releases array")
        .iter()
        .filter_map(|r| r["release_id"].as_str())
        .collect();
    assert_eq!(ids, vec!["0.5.10", "0.5.5", "0.5.5-rc.1", "0.5.4", "0.5.2", "0.5.0"]);

    srv.abort();
}
