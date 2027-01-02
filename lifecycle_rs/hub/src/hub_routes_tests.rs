// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
                    json!({"component": "console-v1", "image_digest": dg_console}),
                    json!({"component": "core-control-plane", "image_digest": dg_core}),
                ],
                source_registry: None,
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
    assert_eq!(plan["target_images"]["console-v1"], dg_console);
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
            "observed_schema_revision": 2,
            "observed_health": "healthy",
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
            source_registry: None,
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

#[tokio::test]
async fn maintenance_windows_and_upgrade_policies_gate_plan_issuance_until_approved() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_lifecycle_hub_router_with_state(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    // Enroll installation at 0.5.1
    let (c1, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-gov/enrollment",
        Some(json!({
            "installation_key_id": "key-gov-01",
            "channel": "RELEASE",
            "entities": [{"entity_id": "inst-gov-core", "kind": "application", "managed": true, "release_id": "0.5.1", "health": "healthy"}]
        }).to_string()),
    ).await;
    assert_eq!(c1, StatusCode::ACCEPTED);
    let (c2, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-gov/enrollment/approve",
        Some(json!({"installation_key_id": "key-gov-01"}).to_string()),
    ).await;
    assert_eq!(c2, StatusCode::OK);

    // Seed 0.5.2 (patch) and 0.6.0 (minor) on RELEASE with source_registry
    {
        let mut g = st.data.write().expect("write");
        let mk = |id: &str| crate::hub_state::AcceptedCatalogRelease {
            release_id: String::from(id),
            digest: sha256_hex(id.as_bytes()),
            source_commit: "a".repeat(40),
            platform_tag: format!("v{id}"),
            channels: vec![String::from("RELEASE")],
            schema_target: Some(1),
            schema_range: None,
            images: vec![json!({"component": "console-v1", "image_digest": format!("sha256:{}", "1".repeat(64))})],
            source_registry: Some(String::from("crvendor.azurecr.io")),
            recall_notices: Vec::new(),
            recalled: false,
        };
        g.accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
            revision: 2,
            sha256: sha256_hex(b"cat-gov"),
            expires_at: String::from("2099-01-01T00:00:00Z"),
            releases: vec![mk("0.5.2")],
            channels: BTreeMap::from([(String::from("RELEASE"), vec![String::from("0.5.2")])]),
        });
    }

    // 1. Closed future maintenance window MUST block Plan issuance with outcome=waiting
    let (_, sb) = send_req(addr.port(), "GET", "/v1/installations/inst-gov/execution-settings", None).await;
    let sdoc: Value = serde_json::from_slice(&sb).expect("settings");
    let sd = sdoc["settings_digest"].as_str().expect("digest");
    let (sc, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-gov/execution-settings",
        Some(json!({
            "expected_settings_digest": sd,
            "confirmation": "inst-gov",
            "windows": [{"start": "2099-01-01T02:00:00Z", "duration_minutes": 60, "timezone": "UTC", "allows_downtime": false}],
            "upgrade_policy": "auto"
        }).to_string()),
    ).await;
    assert_eq!(sc, StatusCode::OK);
    let (pc_wait, _) = send_req(addr.port(), "GET", "/v1/installations/inst-gov/plan", None).await;
    assert_eq!(pc_wait, StatusCode::NO_CONTENT);
    {
        let g = st.data.read().expect("read");
        let ev = g.installations["inst-gov"].last_evaluation.as_ref().expect("eval");
        assert_eq!(ev.outcome, "waiting");
        assert!(ev.checks[0].blocks.iter().any(|b| b["reason_code"] == "outside_maintenance_window"));
    }

    // 2. Open window + manual policy MUST hold until operator approves 0.5.2
    let (_, sb2) = send_req(addr.port(), "GET", "/v1/installations/inst-gov/execution-settings", None).await;
    let sdoc2: Value = serde_json::from_slice(&sb2).expect("settings2");
    let sd2 = sdoc2["settings_digest"].as_str().expect("digest2");
    let (sc2, _) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-gov/execution-settings",
        Some(json!({
            "expected_settings_digest": sd2,
            "confirmation": "inst-gov",
            "windows": [],
            "upgrade_policy": "manual"
        }).to_string()),
    ).await;
    assert_eq!(sc2, StatusCode::OK);
    let (pc_manual, _) = send_req(addr.port(), "GET", "/v1/installations/inst-gov/plan", None).await;
    assert_eq!(pc_manual, StatusCode::NO_CONTENT);

    // Explicit operator approval issues signed Plan carrying target_source_registry
    let (ap_code, ap_body) = send_req(
        addr.port(),
        "POST",
        "/v1/installations/inst-gov/approve-upgrade",
        Some(json!({"target_release_id": "0.5.2", "confirmation": "0.5.2"}).to_string()),
    ).await;
    assert_eq!(ap_code, StatusCode::OK);
    let ap_doc: Value = serde_json::from_slice(&ap_body).expect("ap");
    assert_eq!(ap_doc["outcome"], "issued");

    let (pc_ok, pb_ok) = send_req(addr.port(), "GET", "/v1/installations/inst-gov/plan", None).await;
    assert_eq!(pc_ok, StatusCode::OK);
    let plan: Value = serde_json::from_slice(&pb_ok).expect("plan");
    assert_eq!(plan["target_release_id"], "0.5.2");
    assert_eq!(plan["target_source_registry"], "crvendor.azurecr.io");

    // 3. patch-only-auto policy blocks minor jump 0.5.1 -> 0.6.0
    {
        let mut g = st.data.write().expect("write");
        let inst = g.installations.get_mut("inst-gov").expect("inst");
        inst.upgrade_policy = String::from("patch-only-auto");
        inst.approved_target_release = None;
        if let Some(ref mut cat) = g.accepted_catalog {
            cat.releases = vec![crate::hub_state::AcceptedCatalogRelease {
                release_id: String::from("0.6.0"),
                digest: sha256_hex(b"0.6.0"),
                source_commit: "b".repeat(40),
                platform_tag: String::from("v0.6.0"),
                channels: vec![String::from("RELEASE")],
                schema_target: Some(2),
                schema_range: None,
                images: vec![json!({"component": "console-v1", "image_digest": format!("sha256:{}", "2".repeat(64))})],
                source_registry: Some(String::from("crvendor.azurecr.io")),
                recall_notices: Vec::new(),
                recalled: false,
            }];
            cat.channels.insert(String::from("RELEASE"), vec![String::from("0.6.0")]);
        }
        let ev = st.evaluate_and_plan_locked(&mut g, "inst-gov").expect("eval");
        assert_eq!(ev.outcome, "waiting");
        assert!(ev.checks[0].blocks.iter().any(|b| b["reason_code"] == "minor_or_major_approval_required"));
    }

    srv.abort();
}

#[tokio::test]
async fn catalog_diff_tracks_recalls_and_schema_widening_and_provision_rejects_bad_signature() {
    // 1. compute_catalog_diff accurately flags new_recalls and schema_widened
    let cur = crate::hub_state::AcceptedCatalogState {
        revision: 1,
        sha256: sha256_hex(b"rev1"),
        expires_at: String::from("2099-01-01T00:00:00Z"),
        releases: vec![crate::hub_state::AcceptedCatalogRelease {
            release_id: String::from("0.5.1"),
            digest: sha256_hex(b"0.5.1"),
            source_commit: "a".repeat(40),
            platform_tag: String::from("v0.5.1"),
            channels: vec![String::from("RELEASE")],
            schema_target: Some(1),
            schema_range: None,
            images: Vec::new(),
            source_registry: None,
            recall_notices: Vec::new(),
            recalled: false,
        }],
        channels: BTreeMap::from([(String::from("RELEASE"), vec![String::from("0.5.1")])]),
    };
    let next_rels = vec![
        crate::hub_state::AcceptedCatalogRelease {
            release_id: String::from("0.5.1"),
            digest: sha256_hex(b"0.5.1"),
            source_commit: "a".repeat(40),
            platform_tag: String::from("v0.5.1"),
            channels: vec![String::from("RELEASE")],
            schema_target: Some(1),
            schema_range: None,
            images: Vec::new(),
            source_registry: None,
            recall_notices: Vec::new(),
            recalled: true,
        },
        crate::hub_state::AcceptedCatalogRelease {
            release_id: String::from("0.5.2"),
            digest: sha256_hex(b"0.5.2"),
            source_commit: "b".repeat(40),
            platform_tag: String::from("v0.5.2"),
            channels: vec![String::from("RELEASE")],
            schema_target: Some(3),
            schema_range: None,
            images: Vec::new(),
            source_registry: None,
            recall_notices: Vec::new(),
            recalled: false,
        },
    ];
    let diff = crate::hub_catalog::compute_catalog_diff(
        Some(&cur),
        &next_rels,
        &BTreeMap::from([(String::from("RELEASE"), vec![String::from("0.5.1"), String::from("0.5.2")])]),
    );
    assert_eq!(diff["new_recalls"], json!(["0.5.1"]));
    assert_eq!(diff["schema_widened"], json!(true));

    // 2. /v1/release-hub/provision MUST reject a tampered signature when trust is pinned
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("keygen");
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("kp");
    let pub_b64 = B64.encode(kp.public_key().as_ref());

    let fake_rh = Router::new().route(
        "/v1/catalog/export",
        get(move || async move {
            Response::builder()
                .status(StatusCode::OK)
                .header("content-type", "application/json")
                .header("x-fdai-export-signature", B64.encode(b"tampered-signature-bytes-000000000000000000000000000000000000"))
                .header("x-fdai-export-key-id", "vendor-k1")
                .body(Body::from(json!({
                    "revision": 5,
                    "expires_at": "2099-01-01T00:00:00Z",
                    "releases": [{"id": "0.5.2", "channels": ["RELEASE"], "published_at": "2026-12-20T00:00:00Z", "recalled_at": null, "manifest": "{}"}],
                    "channels": {"RELEASE": ["0.5.2"]}
                }).to_string()))
                .unwrap()
        }),
    );
    let rh_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind rh");
    let rh_addr = rh_listener.local_addr().expect("rh addr");
    let rh_srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(rh_listener, fake_rh).await;
    });

    let st = LifecycleHubState::open_ephemeral(&format!("http://127.0.0.1:{}", rh_addr.port()));
    {
        let mut g = st.data.write().expect("write");
        g.catalog_trust.trusted_key_id = Some(String::from("vendor-k1"));
        g.catalog_trust.trusted_public_key_b64 = Some(pub_b64);
    }
    let app = build_lifecycle_hub_router_with_state(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind hub");
    let addr = listener.local_addr().expect("hub addr");
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let (code, body) = send_req(
        addr.port(),
        "POST",
        "/v1/release-hub/provision",
        Some(json!({"installation_id": "inst-tamper", "release_id": "0.5.2", "channel": "RELEASE"}).to_string()),
    ).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert!(String::from_utf8_lossy(&body).contains("catalog_signature_invalid"));

    srv.abort();
    rh_srv.abort();
}

#[tokio::test]
async fn edition_upgrade_readiness_and_approval_flow_enforces_entitlement_and_confirmation() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let app = build_lifecycle_hub_router_with_state(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind hub");
    let addr = listener.local_addr().expect("hub addr");
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let inst_id = "site-lite-hub-test";
    let (c, _) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment"),
        Some(json!({
            "installation_key_id": "k-lite",
            "channel": "RELEASE",
            "current_edition": "lite-observe-alert",
            "database_mode": "self-hosted"
        }).to_string()),
    ).await;
    assert_eq!(c, StatusCode::ACCEPTED);
    let (c, _) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment/approve"),
        Some(json!({"installation_key_id": "k-lite"}).to_string()),
    ).await;
    assert_eq!(c, StatusCode::OK);

    // Readiness shows current Lite, self-hosted DB warning, and Enterprise panel expansion diff
    let (c, body) = send_req(
        addr.port(),
        "GET",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        None,
    ).await;
    assert_eq!(c, StatusCode::OK);
    let ready: Value = serde_json::from_slice(&body).expect("readiness json");
    assert_eq!(ready["effective_current_edition"], "lite-observe-alert");
    assert_eq!(ready["managed_db_warning"], true);
    let ent = ready["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .find(|x| x["to_edition"] == "full-enterprise")
        .expect("enterprise candidate");
    assert_eq!(ent["requires_entitlement"], true);
    assert_eq!(ent["ready_for_direct_upgrade"], false);
    assert_eq!(ent["requires_executor_identity"], true);
    assert_eq!(ent["topology_ready"], false);
    assert!(ent["missing_workloads"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == "isolated-executor") && a.iter().any(|v| v == "document-ingestion-api")));
    assert!(ent["to_panel_count"].as_u64().unwrap_or(0) > ent["from_panel_count"].as_u64().unwrap_or(0));

    // Wrong confirmation MUST fail closed
    let (c, body) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(json!({
            "target_edition": "full-enterprise",
            "confirmation": "wrong-id",
            "allow_trial_watermark": true
        }).to_string()),
    ).await;
    assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(String::from_utf8_lossy(&body).contains("confirmation_mismatch"));

    // Valid confirmation + inline carrier stages entitlement and issues signed edition-upgrade plan
    let (c, body) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(json!({
            "target_edition": "full-enterprise",
            "confirmation": inst_id,
            "carrier_b64": B64.encode(b"signed-enterprise-carrier"),
            "tier": "enterprise",
            "reason": "upgrade approved"
        }).to_string()),
    ).await;
    assert_eq!(c, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let up: Value = serde_json::from_slice(&body).expect("upgrade json");
    assert_eq!(up["open_plan"]["plan_type"], "edition-upgrade");
    assert_eq!(up["open_plan"]["target_edition"], "full-enterprise");
    assert_eq!(up["open_plan"]["target_stencil_env"]["FDAI_STENCIL_EDITION"], "full-enterprise");

    // GET /plan returns the signed edition-upgrade plan with entitlement_carrier_handoff
    let (c, plan_body) = send_req(
        addr.port(),
        "GET",
        &format!("/v1/installations/{inst_id}/plan"),
        None,
    ).await;
    assert_eq!(c, StatusCode::OK);
    let plan: Value = serde_json::from_slice(&plan_body).expect("plan json");
    assert_eq!(plan["plan_type"], "edition-upgrade");
    assert_eq!(plan["target_edition"], "full-enterprise");
    assert!(plan["entitlement_carrier_handoff"]["signature"].is_string());

    srv.abort();
}

#[tokio::test]
async fn edition_upgrade_enforces_maintenance_window_override_and_revokes_approval_on_rollback() {
    use fdai_http_runtime::ring::rand::SystemRandom;
    use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

    let st = LifecycleHubState::open_ephemeral("https://releases.example.invalid");
    let app = build_lifecycle_hub_router_with_state(Arc::clone(&st));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("keygen");
    let agent_kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("kp");
    let agent_pub_b64 = B64.encode(agent_kp.public_key().as_ref());
    let agent_key_id = sha256_hex(agent_kp.public_key().as_ref())[..16].to_string();

    let inst_id = "site-window-test";
    let (ec_win, eb_win) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment"),
        Some(json!({
            "installation_key_id": agent_key_id,
            "installation_public_key_b64": agent_pub_b64,
            "channel": "RELEASE",
            "current_edition": "lite-observe-alert",
            "database_mode": "managed"
        }).to_string()),
    ).await;
    assert_eq!(ec_win, StatusCode::ACCEPTED, "{}", String::from_utf8_lossy(&eb_win));
    let (ac_win, ab_win) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment/approve"),
        Some(json!({"installation_key_id": agent_key_id}).to_string()),
    ).await;
    assert_eq!(ac_win, StatusCode::OK, "{}", String::from_utf8_lossy(&ab_win));

    // Configure closed future maintenance window and pin agent public key
    {
        let mut g = st.data.write().expect("w");
        let inst = g.installations.get_mut(inst_id).expect("inst");
        inst.installation_public_key_b64 = Some(agent_pub_b64);
        inst.windows.push(
            crate::hub_state::MaintenanceWindow {
                start: String::from("2099-01-01T02:00:00Z"),
                duration_minutes: 60,
                timezone: String::from("UTC"),
                allows_downtime: false,
            },
        );
    }

    // Without override_maintenance_window, edition upgrade MUST wait outside window
    let (c, body) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(json!({
            "target_edition": "full-enterprise",
            "confirmation": inst_id,
            "carrier_b64": B64.encode(b"carrier-win"),
            "tier": "enterprise",
            "override_maintenance_window": false
        }).to_string()),
    ).await;
    assert_eq!(c, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let doc: Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(doc["evaluation"]["outcome"], "waiting");
    assert!(doc["open_plan"].is_null());

    // With explicit override_maintenance_window=true, Plan issues immediately
    let (c, body) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(json!({
            "target_edition": "full-enterprise",
            "confirmation": inst_id,
            "override_maintenance_window": true
        }).to_string()),
    ).await;
    assert_eq!(c, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let doc: Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(doc["evaluation"]["outcome"], "issued");
    let plan_id = doc["open_plan"]["plan_id"].as_str().expect("plan_id").to_string();
    let digest = doc["open_plan"]["exact_plan_digest"].as_str().expect("digest").to_string();

    // Report rolled-back with signed stencil_rollback_readback -> accepted AND revokes approved_target_edition
    let reported_at = String::from("2026-12-22T12:00:00Z");
    let signed_report = canonical_json_bytes(&json!({
        "installation_id": inst_id,
        "plan_id": plan_id,
        "attempt": 1,
        "outcome": "rolled-back",
        "reason_code": "health_check_failed_rolled_back",
        "exact_plan_digest": digest,
        "reported_at": reported_at,
        "observed_edition": "lite-observe-alert",
    }));
    let rep_sig = B64.encode(agent_kp.sign(&signed_report).as_ref());
    let restored_env = json!({"FDAI_STENCIL_EDITION": "lite-observe-alert"});
    let rb_proof = canonical_json_bytes(&json!({
        "schema": "fdai.lifecycle.stencil-rollback-readback.v1",
        "installation_id": inst_id,
        "plan_id": plan_id,
        "exact_plan_digest": digest,
        "attempt": 1,
        "reported_at": reported_at,
        "restored_edition": "lite-observe-alert",
        "restored_stencil_env": restored_env,
    }));
    let rb_sig = B64.encode(agent_kp.sign(&rb_proof).as_ref());

    // Tampered observed_edition with same signature MUST be rejected 403
    let (bad_c, _) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/plans/{plan_id}/reports"),
        Some(json!({
            "attempt": 1,
            "outcome": "rolled-back",
            "reason_code": "health_check_failed_rolled_back",
            "exact_plan_digest": digest,
            "reported_at": reported_at,
            "observed_edition": "full-enterprise",
            "signature": rep_sig,
        }).to_string()),
    ).await;
    assert_eq!(bad_c, StatusCode::FORBIDDEN);

    // Authentic signed rollback report succeeds and revokes approved_target_edition
    let (ok_c, ok_b) = send_req(
        addr.port(),
        "POST",
        &format!("/v1/installations/{inst_id}/plans/{plan_id}/reports"),
        Some(json!({
            "attempt": 1,
            "outcome": "rolled-back",
            "reason_code": "health_check_failed_rolled_back",
            "exact_plan_digest": digest,
            "reported_at": reported_at,
            "observed_edition": "lite-observe-alert",
            "signature": rep_sig,
            "stencil_rollback_readback": {
                "restored_edition": "lite-observe-alert",
                "restored_stencil_env": restored_env,
                "signature": rb_sig,
            }
        }).to_string()),
    ).await;
    assert_eq!(ok_c, StatusCode::ACCEPTED, "{}", String::from_utf8_lossy(&ok_b));

    let g = st.data.read().expect("r");
    let inst = g.installations.get(inst_id).expect("inst");
    assert_eq!(inst.approved_target_edition, None);
    assert!(!inst.override_maintenance_window);
    assert!(g.plans[&plan_id].reports[0].stencil_rollback_readback.is_some());

    srv.abort();
}

#[tokio::test]
async fn an_approval_says_what_starts_and_manual_starts_nothing() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let release = crate::hub_state::AcceptedCatalogRelease {
        release_id: String::from("0.5.2"),
        digest: sha256_hex(b"0.5.2"),
        source_commit: "a".repeat(40),
        platform_tag: String::from("v0.5.2"),
        channels: vec![String::from("RELEASE")],
        schema_target: Some(1),
        schema_range: None,
        images: vec![json!({"component": "console-v1", "image_digest": format!("sha256:{}", "1".repeat(64))})],
        source_registry: Some(String::from("crvendor.azurecr.io")),
        recall_notices: Vec::new(),
        recalled: false,
    };
    st.data.write().expect("write").accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
        revision: 2,
        sha256: sha256_hex(b"cat"),
        expires_at: String::from("2099-01-01T00:00:00Z"),
        releases: vec![release],
        channels: BTreeMap::from([(String::from("RELEASE"), vec![String::from("0.5.2")])]),
    });
    let app = build_lifecycle_hub_router_with_state(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    for (id, runs, policy, starts, plan) in [
        ("inst-default", "0.5.1", None, Some("0.5.2"), StatusCode::OK),
        ("inst-manual", "0.5.1", Some("manual"), Some("0.5.2"), StatusCode::NO_CONTENT),
        ("inst-newest", "0.5.2", None, None, StatusCode::NO_CONTENT),
    ] {
        let path = format!("/v1/installations/{id}");
        let entity = json!({"entity_id": "core", "kind": "application", "managed": true, "release_id": runs, "health": "healthy"});
        let request = json!({"installation_key_id": "key-01", "channel": "RELEASE", "entities": [entity]});
        assert_eq!(send_req(port, "POST", &format!("{path}/enrollment"), Some(request.to_string())).await.0, StatusCode::ACCEPTED);
        let (_, shown) = send_req(port, "GET", &format!("/v1/enrollments/pending/{id}"), None).await;
        let shown: Value = serde_json::from_slice(&shown).expect("pending");
        assert_eq!(shown["starts_release_id"].as_str(), starts, "{id}");
        assert!(st.data.read().expect("read").plans.values().all(|one| one.installation_id != id), "a look stores nothing");

        let mut approval = json!({"installation_key_id": "key-01", "upgrade_policy": "never"});
        assert_eq!(send_req(port, "POST", &format!("{path}/enrollment/approve"), Some(approval.to_string())).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        approval.as_object_mut().expect("object").remove("upgrade_policy");
        if let Some(policy) = policy {
            approval["upgrade_policy"] = json!(policy);
        }
        assert_eq!(send_req(port, "POST", &format!("{path}/enrollment/approve"), Some(approval.to_string())).await.0, StatusCode::OK);
        assert_eq!(send_req(port, "GET", &format!("{path}/plan"), None).await.0, plan, "{id}");
    }

    // The sentence that the screen asks for is accepted, and only for the settings it was written about.
    let path = "/v1/installations/inst-manual/execution-settings";
    let (_, settings) = send_req(port, "GET", path, None).await;
    let settings: Value = serde_json::from_slice(&settings).expect("settings");
    let digest = settings["settings_digest"].as_str().expect("digest");
    for (said, code) in [("other", StatusCode::UNPROCESSABLE_ENTITY), (digest, StatusCode::OK)] {
        let body = json!({"expected_settings_digest": digest, "upgrade_policy": "manual",
            "confirmation": format!("update execution settings inst-manual {said}")});
        assert_eq!(send_req(port, "POST", path, Some(body.to_string())).await.0, code);
    }
    srv.abort();
}
