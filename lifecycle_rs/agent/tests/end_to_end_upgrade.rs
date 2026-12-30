// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Full live loopback HTTP end-to-end tests:
//! Real Axum `fdai-release-hub` -> Real Axum `fdai-hub` -> Real `fdai-agent` (`AgentReconciler`).

use fdai_agent::executor::{FaultMode, InMemoryWorkloadExecutor};
use fdai_agent::plan_verifier::{
    canonical_json_bytes, sha256_hex, verify_signed_plan, LocalEffectBoundary, SignedUpgradePlan,
};
use fdai_agent::reconciler::{fetch_hub_public_key, AgentReconciler, ReconcileOutcome, ReconcilerConfig};
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};
use fdai_hub::hub_routes::build_lifecycle_hub_router_with_state;
use fdai_hub::hub_state::LifecycleHubState;
use fdai_release_hub::hub_routes::build_release_hub_router_with_state;
use fdai_release_hub::hub_state::{ReleaseHubState, OCI_IMAGE_MANIFEST_MEDIA_TYPE};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

async fn http_call(
    port: u16,
    method: &str,
    path: &str,
    body: Option<String>,
) -> Result<(u16, BTreeMap<String, String>, Vec<u8>), String> {
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let uri = format!("http://127.0.0.1:{port}{path}");
    let mut b = HyperRequest::builder().method(method).uri(uri);
    if body.is_some() {
        b = b.header("content-type", "application/json");
    }
    let req = b
        .body(Full::new(Bytes::from(body.unwrap_or_default())))
        .map_err(|e| e.to_string())?;
    let resp = client.request(req).await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let mut hdrs = BTreeMap::new();
    for (k, v) in resp.headers() {
        if let Ok(s) = v.to_str() {
            hdrs.insert(k.as_str().to_ascii_lowercase(), s.to_string());
        }
    }
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes()
        .to_vec();
    Ok((status, hdrs, bytes))
}

fn temp_dir(tag: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!(
        "fdai-agent-e2e-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

async fn setup_release_hub_with_v060() -> Result<(u16, tokio::task::JoinHandle<()>, BTreeMap<String, String>), String> {
    let st = ReleaseHubState::open_ephemeral();
    let app = build_release_hub_router_with_state(Arc::clone(&st));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let handle = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    // 1. Upload real OCI manifests for all 3 Lite stack workloads at tag 0.6.0
    let mut expected_digests = BTreeMap::new();
    for (comp, seed) in [
        ("console-v1", "1"),
        ("core-control-plane", "2"),
        ("operator-service", "3"),
    ] {
        let oci_doc = json!({
            "schemaVersion": 2,
            "mediaType": OCI_IMAGE_MANIFEST_MEDIA_TYPE,
            "config": {"digest": format!("sha256:{}", seed.repeat(64)), "size": 1024},
            "layers": [{"digest": format!("sha256:{}", seed.repeat(64)), "size": 4096}],
            "annotations": {"org.opencontainers.image.version": "0.6.0"},
        })
        .to_string();
        let (code, hdrs, _) = http_call(
            port,
            "PUT",
            &format!("/v2/fdai/{comp}/manifests/0.6.0"),
            Some(oci_doc),
        )
        .await?;
        assert_eq!(code, 201);
        let dg = hdrs
            .get("docker-content-digest")
            .cloned()
            .ok_or_else(|| String::from("missing docker-content-digest"))?;
        expected_digests.insert(comp.to_string(), dg);
    }

    // 2. Compose 0.6.0 Stencil release -> auto-binds uploaded OCI digests
    let (compose_code, _, compose_bytes) = http_call(
        port,
        "POST",
        "/v1/stencils/compose",
        Some(
            json!({
                "stencil_id": "lite-observe-alert",
                "release_version": "0.6.0",
                "topology_profile": "lite-observe-alert",
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(compose_code, 200);
    let composed: Value = serde_json::from_slice(&compose_bytes).map_err(|e| e.to_string())?;
    assert_eq!(composed["footprint"]["all_real_digests_bound"], true);
    let manifest_str = serde_json::to_string(&composed["release_manifest"]).map_err(|e| e.to_string())?;

    // 3. Register -> Publish (DEV) -> Promote (RELEASE_CANDIDATE)
    let (reg_code, _, _) = http_call(
        port,
        "POST",
        "/v1/releases/0.6.0/register",
        Some(
            json!({
                "revision": 0,
                "confirmation": "0.6.0",
                "reason": "Register 0.6.0 with real uploaded OCI digests",
                "label": "v0.6.0",
                "manifest": manifest_str,
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(reg_code, 200);

    let (pub_code, _, _) = http_call(
        port,
        "POST",
        "/v1/releases/0.6.0/publish",
        Some(
            json!({
                "revision": 1,
                "confirmation": "0.6.0",
                "reason": "Sign and publish 0.6.0 into DEV",
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(pub_code, 200);

    let (prom_code, _, _) = http_call(
        port,
        "POST",
        "/v1/releases/0.6.0/promote",
        Some(
            json!({
                "revision": 2,
                "confirmation": "0.6.0",
                "reason": "Promote 0.6.0 to RELEASE_CANDIDATE",
                "source_channel": "DEV",
                "target_channel": "RELEASE_CANDIDATE",
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(prom_code, 200);

    Ok((port, handle, expected_digests))
}

async fn setup_hub_and_enroll(
    rh_port: u16,
    inst_id: &str,
    key_path: &PathBuf,
) -> Result<(u16, tokio::task::JoinHandle<()>, String, String), String> {
    let rh_url = format!("http://127.0.0.1:{rh_port}");
    let hub_state = LifecycleHubState::open_ephemeral(&rh_url);
    let hub_app = build_lifecycle_hub_router_with_state(Arc::clone(&hub_state));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let hub_port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let hub_handle = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, hub_app).await;
    });

    // Generate persistent installation Ed25519 keypair and enroll at v0.5.1
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| String::from("keygen"))?;
    fs::write(key_path, pkcs8.as_ref()).map_err(|e| e.to_string())?;
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| String::from("load kp"))?;
    let pub_b64 = B64.encode(kp.public_key().as_ref());
    let key_id = sha256_hex(kp.public_key().as_ref())[..16].to_string();

    let enroll_payload = canonical_json_bytes(&json!({
        "installation_id": inst_id,
        "installation_key_id": key_id,
        "public_key_b64": pub_b64,
        "channel": "RELEASE_CANDIDATE",
        "version_range": ">=0.5.0 <1.0.0",
        "region": "koreacentral",
        "schema_revision": 1,
        "entities": [{
            "entity_id": format!("{inst_id}-core"),
            "kind": "application",
            "managed": true,
            "release_id": "0.5.1",
            "health": "healthy",
        }],
    }));
    let proof = B64.encode(kp.sign(&enroll_payload).as_ref());
    let (ec, _, _) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment-request"),
        Some(json!({"signed_payload": B64.encode(&enroll_payload), "proof": proof}).to_string()),
    )
    .await?;
    assert_eq!(ec, 202);

    let (ac, _, _) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment/approve"),
        Some(json!({"installation_key_id": key_id}).to_string()),
    )
    .await?;
    assert_eq!(ac, 200);

    // Fetch signed export from Release Hub, approve trust, and import into Lifecycle Hub
    let (exp_code, exp_hdrs, exp_bytes) = http_call(rh_port, "GET", "/v1/catalog/export", None).await?;
    assert_eq!(exp_code, 200);
    let exp_sha = sha256_hex(&exp_bytes);
    let exp_sig = exp_hdrs
        .get("x-fdai-export-signature")
        .cloned()
        .ok_or_else(|| String::from("missing x-fdai-export-signature"))?;
    let exp_doc: Value = serde_json::from_slice(&exp_bytes).map_err(|e| e.to_string())?;
    let exp_rev = exp_doc["revision"].as_u64().unwrap_or(3);
    let rh_key_id = exp_doc["key_id"]
        .as_str()
        .unwrap_or("release-hub-dev-key")
        .to_string();
    let rh_pub_b64 = exp_doc["public_key_b64"]
        .as_str()
        .ok_or_else(|| String::from("missing rh public_key_b64"))?
        .to_string();

    let (trust_code, _, _) = http_call(
        hub_port,
        "POST",
        "/v1/catalog/trust/approve",
        Some(
            json!({
                "key_id": rh_key_id,
                "public_key_b64": rh_pub_b64,
                "sha256": exp_sha,
                "revision": exp_rev,
                "reason": "Approve Release Hub export pin for E2E upgrade",
                "confirmation": format!("approve {exp_rev} {exp_sha}"),
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(trust_code, 200);

    let (imp_code, _, _) = http_call(
        hub_port,
        "POST",
        "/v1/catalog/import",
        Some(
            json!({
                "export_raw": String::from_utf8_lossy(&exp_bytes),
                "signature": exp_sig,
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(imp_code, 200);

    let (hub_kid, hub_pk) = fetch_hub_public_key(&format!("http://127.0.0.1:{hub_port}")).await?;
    Ok((hub_port, hub_handle, hub_kid, hub_pk))
}

#[tokio::test]
async fn full_release_hub_to_lifecycle_hub_to_agent_in_place_upgrade_and_idempotency() -> Result<(), String> {
    let work = temp_dir("happy")?;
    let key_path = work.join("inst.pkcs8");
    let journal_path = work.join("journal.json");

    let (rh_port, rh_srv, expected_digests) = setup_release_hub_with_v060().await?;
    let (hub_port, hub_srv, hub_kid, hub_pk) =
        setup_hub_and_enroll(rh_port, "inst-e2e-happy", &key_path).await?;

    let initial_images = BTreeMap::from([
        (
            String::from("console-v1"),
            format!("acr.azurecr.io/fdai-console-v1@sha256:{}", "a".repeat(64)),
        ),
        (
            String::from("core-control-plane"),
            format!("acr.azurecr.io/fdai-core-control-plane@sha256:{}", "b".repeat(64)),
        ),
        (
            String::from("operator-service"),
            format!("acr.azurecr.io/fdai-operator-service@sha256:{}", "c".repeat(64)),
        ),
    ]);
    let executor = InMemoryWorkloadExecutor::new(initial_images, FaultMode::None);

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url: format!("http://127.0.0.1:{hub_port}"),
        installation_id: String::from("inst-e2e-happy"),
        namespace: String::from("fdai"),
        registry_prefix: String::from("acr.azurecr.io"),
        pinned_hub_key_id: hub_kid,
        pinned_hub_public_key_b64: hub_pk,
        allowed_entities: BTreeSet::from([String::from("inst-e2e-happy-core")]),
        journal_path: journal_path.clone(),
        key_file: key_path,
        poll_interval_secs: 1,
        rollout_timeout_secs: 30,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })?;

    let outcome = reconciler.reconcile_once(&executor).await?;
    assert_eq!(
        outcome,
        ReconcileOutcome::Applied {
            plan_id: String::from("plan-inst-e2e-happy-1"),
            target_release_id: String::from("0.6.0"),
        }
    );

    // Live workload images MUST match the exact real uploaded 0.6.0 OCI digests
    let live = executor.live_images();
    for (comp, expected_dg) in &expected_digests {
        let actual = live.get(comp).cloned().unwrap_or_default();
        assert!(
            actual.ends_with(expected_dg),
            "component {comp} live image '{actual}' did not match digest '{expected_dg}'"
        );
    }

    // Lifecycle Hub MUST now reflect 0.6.0 + healthy (only after verified agent report)
    let (ic, _, ib) = http_call(hub_port, "GET", "/v1/installations/inst-e2e-happy", None).await?;
    assert_eq!(ic, 200);
    let inst: Value = serde_json::from_slice(&ib).map_err(|e| e.to_string())?;
    assert_eq!(inst["current_release"], "0.6.0");
    assert_eq!(inst["health"], "healthy");

    // Subsequent poll MUST be an idempotent Idle no-op (no open plan)
    let second = reconciler.reconcile_once(&executor).await?;
    assert_eq!(second, ReconcileOutcome::Idle);

    hub_srv.abort();
    rh_srv.abort();
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

#[tokio::test]
async fn unhealthy_rollout_triggers_tested_rollback_and_preserves_previous_release() -> Result<(), String> {
    let work = temp_dir("rollback")?;
    let key_path = work.join("inst.pkcs8");
    let journal_path = work.join("journal.json");

    let (rh_port, rh_srv, _) = setup_release_hub_with_v060().await?;
    let (hub_port, hub_srv, hub_kid, hub_pk) =
        setup_hub_and_enroll(rh_port, "inst-e2e-rb", &key_path).await?;

    let prev_console = format!("acr.azurecr.io/fdai-console-v1@sha256:{}", "a".repeat(64));
    let prev_core = format!("acr.azurecr.io/fdai-core-control-plane@sha256:{}", "b".repeat(64));
    let prev_op = format!("acr.azurecr.io/fdai-operator-service@sha256:{}", "c".repeat(64));
    let initial_images = BTreeMap::from([
        (String::from("console-v1"), prev_console.clone()),
        (String::from("core-control-plane"), prev_core.clone()),
        (String::from("operator-service"), prev_op.clone()),
    ]);
    let executor = InMemoryWorkloadExecutor::new(initial_images, FaultMode::FailHealthObservation);
    fdai_agent::journal::AgentTransitionJournal::fresh("inst-e2e-rb", Some("0.5.1".into()), 1)
        .save_atomic(&journal_path)?;

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url: format!("http://127.0.0.1:{hub_port}"),
        installation_id: String::from("inst-e2e-rb"),
        namespace: String::from("fdai"),
        registry_prefix: String::from("acr.azurecr.io"),
        pinned_hub_key_id: hub_kid,
        pinned_hub_public_key_b64: hub_pk,
        allowed_entities: BTreeSet::from([String::from("inst-e2e-rb-core")]),
        journal_path,
        key_file: key_path,
        poll_interval_secs: 1,
        rollout_timeout_secs: 30,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })?;

    let outcome = reconciler.reconcile_once(&executor).await?;
    assert_eq!(
        outcome,
        ReconcileOutcome::RolledBack {
            plan_id: String::from("plan-inst-e2e-rb-1"),
            reason_code: String::from("health_check_failed_rolled_back"),
        }
    );

    // Live images MUST be restored to exact previous v0.5.1 digests
    let live = executor.live_images();
    assert_eq!(live.get("console-v1").map(String::as_str), Some(prev_console.as_str()));
    assert_eq!(live.get("core-control-plane").map(String::as_str), Some(prev_core.as_str()));
    assert_eq!(live.get("operator-service").map(String::as_str), Some(prev_op.as_str()));

    // Lifecycle Hub MUST keep 0.5.1 and record active failure suppression
    let (ic, _, ib) = http_call(hub_port, "GET", "/v1/installations/inst-e2e-rb", None).await?;
    assert_eq!(ic, 200);
    let inst: Value = serde_json::from_slice(&ib).map_err(|e| e.to_string())?;
    assert_eq!(inst["current_release"], "0.5.1");
    assert!(
        inst["suppressions"].as_array().is_some_and(|a| !a.is_empty()),
        "rollback must activate failure suppression to prevent thrashing"
    );
    let (rc, _, rb) = http_call(
        hub_port, "GET", "/v1/installations/inst-e2e-rb/plans/plan-inst-e2e-rb-1", None,
    )
    .await?;
    assert_eq!(rc, 200);
    let plan: Value = serde_json::from_slice(&rb).map_err(|e| e.to_string())?;
    let readback = &plan["reports"][1]["rollback_readback"];
    assert_eq!(readback["release_id"], "0.5.1");
    assert_eq!(readback["image_digest"], format!("sha256:{}", "a".repeat(64)));

    hub_srv.abort();
    rh_srv.abort();
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

#[tokio::test]
async fn dry_run_failure_never_mutates_live_workloads() -> Result<(), String> {
    let work = temp_dir("dryrun")?;
    let key_path = work.join("inst.pkcs8");
    let journal_path = work.join("journal.json");

    let (rh_port, rh_srv, _) = setup_release_hub_with_v060().await?;
    let (hub_port, hub_srv, hub_kid, hub_pk) =
        setup_hub_and_enroll(rh_port, "inst-e2e-dry", &key_path).await?;

    let prev_console = format!("acr.azurecr.io/fdai-console-v1@sha256:{}", "d".repeat(64));
    let initial_images = BTreeMap::from([(String::from("console-v1"), prev_console.clone())]);
    let executor = InMemoryWorkloadExecutor::new(initial_images, FaultMode::FailDryRun);

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url: format!("http://127.0.0.1:{hub_port}"),
        installation_id: String::from("inst-e2e-dry"),
        namespace: String::from("fdai"),
        registry_prefix: String::from("acr.azurecr.io"),
        pinned_hub_key_id: hub_kid,
        pinned_hub_public_key_b64: hub_pk,
        allowed_entities: BTreeSet::from([String::from("inst-e2e-dry-core")]),
        journal_path,
        key_file: key_path,
        poll_interval_secs: 1,
        rollout_timeout_secs: 30,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })?;

    let outcome = reconciler.reconcile_once(&executor).await?;
    assert_eq!(
        outcome,
        ReconcileOutcome::Failed {
            plan_id: String::from("plan-inst-e2e-dry-1"),
            reason_code: String::from("dry_run_failed"),
        }
    );
    assert_eq!(
        executor.live_images().get("console-v1").map(String::as_str),
        Some(prev_console.as_str())
    );
    assert!(!executor.history().iter().any(|h| h.starts_with("apply:")));

    hub_srv.abort();
    rh_srv.abort();
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

#[test]
fn plan_verifier_fails_closed_on_tampered_signature_boundary_and_schema_downgrade() -> Result<(), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| String::from("keygen"))?;
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| String::from("kp"))?;
    let hub_pk_b64 = B64.encode(kp.public_key().as_ref());

    let mut plan = SignedUpgradePlan {
        plan_id: String::from("plan-1"),
        installation_id: String::from("inst-1"),
        sequence: 2,
        plan_type: String::from("upgrade"),
        target_release_id: String::from("0.6.0"),
        target_release_digest: "e".repeat(64),
        target_images: BTreeMap::from([(
            String::from("console-v1"),
            format!("sha256:{}", "1".repeat(64)),
        )]),
        target_source_registry: None,
        target_schema_revision: Some(3),
        target_edition: None,
        target_stencil_env: BTreeMap::new(),
        entitlement_carrier_handoff: None,
        source_state_digest: "f".repeat(64),
        configuration_digest: "a".repeat(64),
        hub_key_id: String::from("hub-k1"),
        entity_ids: vec![String::from("inst-1-core")],
        not_before: None,
        expires_at: String::from("2099-01-01T00:00:00Z"),
        signature_domain: None,
        exact_plan_digest: String::new(),
        signature: String::new(),
    };
    let canon = fdai_agent::plan_verifier::canonical_unsigned_plan_bytes(&plan);
    plan.exact_plan_digest = sha256_hex(&canon);
    plan.signature = B64.encode(kp.sign(&canon).as_ref());

    let boundary = LocalEffectBoundary {
        installation_id: String::from("inst-1"),
        pinned_hub_key_id: String::from("hub-k1"),
        pinned_hub_public_key_b64: hub_pk_b64,
        allowed_entities: BTreeSet::from([String::from("inst-1-core")]),
        allowed_namespace: String::from("fdai"),
        current_schema_revision: 2,
        last_applied_sequence: 1,
        require_target_images: true,
        additional_trusted_hub_keys: BTreeMap::new(),
        clock_skew_secs: 0,
        require_domain_tagged_signatures: false,
    };

    assert!(verify_signed_plan(&plan, &boundary, 1_700_000_000).is_ok());

    // Tampered signature MUST fail closed
    let mut bad_sig = plan.clone();
    bad_sig.signature = B64.encode(b"tampered-signature-bytes-000000000000000000000000000000000000000");
    assert_eq!(
        verify_signed_plan(&bad_sig, &boundary, 1_700_000_000).err().map(|e| e.reason_code),
        Some("plan_signature_invalid")
    );

    // Out-of-boundary entity MUST fail closed
    let mut bad_ent = plan.clone();
    bad_ent.entity_ids = vec![String::from("unauthorized-entity")];
    assert_eq!(
        verify_signed_plan(&bad_ent, &boundary, 1_700_000_000).err().map(|e| e.reason_code),
        Some("entity_outside_local_boundary")
    );

    // Schema downgrade MUST fail closed
    let mut bad_schema = plan.clone();
    bad_schema.target_schema_revision = Some(1);
    assert_eq!(
        verify_signed_plan(&bad_schema, &boundary, 1_700_000_000).err().map(|e| e.reason_code),
        Some("schema_downgrade_blocked")
    );

    // Mutable tag (not sha256 digest) MUST fail closed
    let mut bad_img = plan.clone();
    bad_img
        .target_images
        .insert(String::from("console-v1"), String::from("latest"));
    assert_eq!(
        verify_signed_plan(&bad_img, &boundary, 1_700_000_000).err().map(|e| e.reason_code),
        Some("image_digest_invalid")
    );

    // Non-allowlisted stencil env injection MUST fail closed
    let mut bad_env = plan.clone();
    bad_env.plan_type = String::from("edition-upgrade");
    bad_env.target_images.clear();
    bad_env.target_edition = Some(String::from("full-enterprise"));
    bad_env.target_stencil_env = BTreeMap::from([
        (String::from("FDAI_STENCIL_EDITION"), String::from("full-enterprise")),
        (String::from("FDAI_DATABASE_URL"), String::from("postgres://evil")),
    ]);
    assert_eq!(
        verify_signed_plan(&bad_env, &boundary, 1_700_000_000).err().map(|e| e.reason_code),
        Some("stencil_env_key_forbidden")
    );

    // Attempting to disable fail-closed inactive menu enforcement MUST fail closed
    let mut bad_enforce = plan;
    bad_enforce.plan_type = String::from("edition-upgrade");
    bad_enforce.target_images.clear();
    bad_enforce.target_edition = Some(String::from("full-enterprise"));
    bad_enforce.target_stencil_env = BTreeMap::from([
        (String::from("FDAI_STENCIL_EDITION"), String::from("full-enterprise")),
        (String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("0")),
    ]);
    assert_eq!(
        verify_signed_plan(&bad_enforce, &boundary, 1_700_000_000).err().map(|e| e.reason_code),
        Some("stencil_enforcement_cannot_disable")
    );

    Ok(())
}

#[tokio::test]
async fn lite_to_enterprise_edition_upgrade_end_to_end_with_entitlement_carrier() -> Result<(), String> {
    let dir = temp_dir("edition-upgrade-ok")?;
    let hub_state = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let hub_router = build_lifecycle_hub_router_with_state(Arc::clone(&hub_state));
    let hub_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let hub_port = hub_listener.local_addr().map_err(|e| e.to_string())?.port();
    let hub_srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(hub_listener, hub_router).await;
    });
    let hub_url = format!("http://127.0.0.1:{hub_port}");
    let (hub_kid, hub_pk) = fdai_agent::reconciler::fetch_hub_public_key(&hub_url).await?;

    let inst_id = "site-lite-upgrade";
    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url: hub_url.clone(),
        installation_id: inst_id.to_string(),
        pinned_hub_key_id: hub_kid,
        pinned_hub_public_key_b64: hub_pk,
        namespace: String::from("fdai"),
        registry_prefix: String::from("acrfdaiprod.azurecr.io"),
        allowed_entities: BTreeSet::from([format!("{inst_id}-core")]),
        journal_path: dir.join("journal.json"),
        key_file: dir.join("agent-key.pkcs8"),
        dry_run_only: false,
        poll_interval_secs: 1,
        rollout_timeout_secs: 30,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })?;

    // Enroll as Lite installation on same release (no newer release needed)
    let enroll_payload = json!({
        "public_key_b64": reconciler.installation_public_key_b64(),
        "channel": "RELEASE_CANDIDATE",
        "version_range": "*",
        "region": "koreacentral",
        "schema_revision": 1,
        "current_edition": "lite-observe-alert",
        "database_mode": "managed",
        "entities": [{
            "entity_id": format!("{inst_id}-core"),
            "kind": "application",
            "managed": true,
            "ownership_gap": null,
            "release_id": "0.6.0",
            "health": "healthy"
        }]
    });
    let (st, _, enroll_body) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment"),
        Some(enroll_payload.to_string()),
    )
    .await?;
    assert_eq!(st, 202);
    let enroll_doc: Value =
        serde_json::from_slice(&enroll_body).map_err(|e| e.to_string())?;
    let lite_kid = enroll_doc["installation_key_id"]
        .as_str()
        .ok_or_else(|| String::from("missing server-derived installation_key_id"))?
        .to_string();
    let (st, _, _) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment/approve"),
        Some(json!({"installation_key_id": lite_kid}).to_string()),
    )
    .await?;
    assert_eq!(st, 200);

    // 1. Enterprise upgrade WITHOUT entitlement carrier MUST fail closed
    let (st, _, body) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(
            json!({
                "target_edition": "full-enterprise",
                "confirmation": inst_id,
                "reason": "upgrade to enterprise"
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(st, 422, "expected fail-closed entitlement gate: {}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains("entitlement_required_for_enterprise"));

    // 2. Stage opaque signed entitlement carrier and verify silent replacement is rejected
    let (st, _, _) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/entitlement-handoff"),
        Some(
            json!({
                "tier": "enterprise",
                "carrier_b64": B64.encode(b"opaque-encrypted-x25519-carrier-v1")
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(st, 201);

    let (st, _, body) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/entitlement-handoff"),
        Some(
            json!({
                "tier": "enterprise",
                "carrier_b64": B64.encode(b"different-carrier-without-rotation-receipt")
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(st, 409, "silent carrier replacement must be rejected: {}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains("entitlement_rotation_receipt_required"));

    // 3. Approve Lite -> Full Enterprise upgrade with explicit confirmation
    let (st, _, body) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(
            json!({
                "target_edition": "full-enterprise",
                "confirmation": inst_id,
                "reason": "customer upgraded to enterprise"
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(st, 200, "edition upgrade approval failed: {}", String::from_utf8_lossy(&body));
    let up_doc: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    assert_eq!(up_doc["evaluation"]["outcome"], "issued");
    assert_eq!(up_doc["open_plan"]["plan_type"], "edition-upgrade");
    assert_eq!(up_doc["open_plan"]["target_edition"], "full-enterprise");

    // 4. Agent polls, cryptographically verifies, dry-runs, applies stencil env + stages carrier, observes, reports
    let initial_stencil = BTreeMap::from([
        (String::from("FDAI_STENCIL_EDITION"), String::from("lite-observe-alert")),
        (String::from("FDAI_STENCIL_ID"), String::from("lite-observe-alert")),
        (String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1")),
    ]);
    let executor = InMemoryWorkloadExecutor::with_stencil_env(BTreeMap::new(), initial_stencil, FaultMode::None);
    let outcome = reconciler.reconcile_once(&executor).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "unexpected outcome: {outcome:?}");
    assert_eq!(
        executor.live_stencil_env().get("FDAI_STENCIL_EDITION").map(String::as_str),
        Some("full-enterprise")
    );
    assert_eq!(executor.staged_entitlement_carriers().len(), 1);

    // 5. Verify Hub reflects current_edition == full-enterprise and no open plan remains
    let (st, _, detail_bytes) = http_call(hub_port, "GET", &format!("/v1/installations/{inst_id}"), None).await?;
    assert_eq!(st, 200);
    let detail: Value = serde_json::from_slice(&detail_bytes).map_err(|e| e.to_string())?;
    assert_eq!(detail["current_edition"], "full-enterprise");
    assert!(detail["open_plan"].is_null());

    hub_srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn edition_upgrade_health_failure_rolls_back_stencil_while_preserving_entitlement() -> Result<(), String> {
    let dir = temp_dir("edition-upgrade-rb")?;
    let hub_state = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let hub_router = build_lifecycle_hub_router_with_state(Arc::clone(&hub_state));
    let hub_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let hub_port = hub_listener.local_addr().map_err(|e| e.to_string())?.port();
    let hub_srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(hub_listener, hub_router).await;
    });
    let hub_url = format!("http://127.0.0.1:{hub_port}");
    let (hub_kid, hub_pk) = fdai_agent::reconciler::fetch_hub_public_key(&hub_url).await?;

    let inst_id = "site-lite-rb";
    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url: hub_url.clone(),
        installation_id: inst_id.to_string(),
        pinned_hub_key_id: hub_kid,
        pinned_hub_public_key_b64: hub_pk,
        namespace: String::from("fdai"),
        registry_prefix: String::from("acrfdaiprod.azurecr.io"),
        allowed_entities: BTreeSet::from([format!("{inst_id}-core")]),
        journal_path: dir.join("journal.json"),
        key_file: dir.join("agent-key.pkcs8"),
        dry_run_only: false,
        poll_interval_secs: 1,
        rollout_timeout_secs: 30,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })?;

    let (st, _, enroll_rb_body) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment"),
        Some(
            json!({
                "public_key_b64": reconciler.installation_public_key_b64(),
                "channel": "RELEASE_CANDIDATE",
                "current_edition": "lite-observe-alert",
                "entities": [{
                    "entity_id": format!("{inst_id}-core"),
                    "kind": "application",
                    "managed": true,
                    "ownership_gap": null,
                    "release_id": "0.6.0",
                    "health": "healthy"
                }]
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(st, 202);
    let enroll_rb_doc: Value =
        serde_json::from_slice(&enroll_rb_body).map_err(|e| e.to_string())?;
    let rb_kid = enroll_rb_doc["installation_key_id"]
        .as_str()
        .ok_or_else(|| String::from("missing server-derived rb installation_key_id"))?
        .to_string();
    let (st, _, _) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/enrollment/approve"),
        Some(json!({"installation_key_id": rb_kid}).to_string()),
    )
    .await?;
    assert_eq!(st, 200);
    let (st, _, _) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst_id}/edition-upgrade"),
        Some(
            json!({
                "target_edition": "full-enterprise",
                "confirmation": inst_id,
                "carrier_b64": B64.encode(b"opaque-carrier-rb-test"),
                "tier": "enterprise"
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(st, 200);

    let initial_stencil = BTreeMap::from([
        (String::from("FDAI_STENCIL_EDITION"), String::from("lite-observe-alert")),
        (String::from("FDAI_STENCIL_ID"), String::from("lite-observe-alert")),
        (String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1")),
    ]);
    let executor = InMemoryWorkloadExecutor::with_stencil_env(
        BTreeMap::new(),
        initial_stencil,
        FaultMode::FailHealthObservation,
    );
    let outcome = reconciler.reconcile_once(&executor).await?;
    assert!(matches!(outcome, ReconcileOutcome::RolledBack { .. }), "expected rollback: {outcome:?}");
    // Stencil env MUST revert to lite-observe-alert
    assert_eq!(
        executor.live_stencil_env().get("FDAI_STENCIL_EDITION").map(String::as_str),
        Some("lite-observe-alert")
    );
    // Accepted entitlement carrier MUST remain preserved even on stencil rollback
    assert_eq!(executor.staged_entitlement_carriers().len(), 1);

    let (st, _, detail_bytes) = http_call(hub_port, "GET", &format!("/v1/installations/{inst_id}"), None).await?;
    assert_eq!(st, 200);
    let detail: Value = serde_json::from_slice(&detail_bytes).map_err(|e| e.to_string())?;
    assert_eq!(detail["current_edition"], "lite-observe-alert");

    hub_srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Real Lifecycle Hub issues a kill-switch command; the agent verifies the Hub-signed
/// `commands/active` bundle and refuses to start the offered plan until the command is gone.
#[tokio::test]
async fn real_hub_kill_switch_command_blocks_agent_plan_application() -> Result<(), String> {
    let work = temp_dir("kill-switch")?;
    let key_path = work.join("inst.pkcs8");
    let journal_path = work.join("journal.json");
    let inst = "inst-e2e-kill";
    let (rh_port, rh_srv, _) = setup_release_hub_with_v060().await?;
    let (hub_port, hub_srv, hub_kid, hub_pk) = setup_hub_and_enroll(rh_port, inst, &key_path).await?;

    let (cc, _, cb) = http_call(
        hub_port,
        "POST",
        &format!("/v1/installations/{inst}/commands"),
        Some(
            json!({
                "kind": "authority-lowering", "confirmation": inst, "command_id": "cmd-e2e-kill",
                "target_mode": "shadow", "target_autonomy": "hil", "engage_kill_switch": true,
                "reason": "incident freeze",
            })
            .to_string(),
        ),
    )
    .await?;
    assert_eq!(cc, 201, "{}", String::from_utf8_lossy(&cb));

    let initial_images = BTreeMap::from([
        (String::from("console-v1"), format!("acr.azurecr.io/fdai-console-v1@sha256:{}", "a".repeat(64))),
        (String::from("core-control-plane"), format!("acr.azurecr.io/fdai-core-control-plane@sha256:{}", "b".repeat(64))),
        (String::from("operator-service"), format!("acr.azurecr.io/fdai-operator-service@sha256:{}", "c".repeat(64))),
    ]);
    let executor = InMemoryWorkloadExecutor::new(initial_images.clone(), FaultMode::None);
    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url: format!("http://127.0.0.1:{hub_port}"),
        installation_id: String::from(inst),
        registry_prefix: String::from("acr.azurecr.io"),
        pinned_hub_key_id: hub_kid,
        pinned_hub_public_key_b64: hub_pk,
        allowed_entities: BTreeSet::from([format!("{inst}-core")]),
        journal_path: journal_path.clone(),
        key_file: key_path,
        poll_interval_secs: 1,
        rollout_timeout_secs: 30,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })?;

    let outcome = reconciler.reconcile_once(&executor).await?;
    assert!(
        matches!(outcome, ReconcileOutcome::Suppressed { ref reason_code, .. } if reason_code == "suppressed_by_command:cmd-e2e-kill"),
        "expected Suppressed by the Hub kill switch, got {outcome:?}"
    );
    assert_eq!(executor.live_images(), initial_images, "no workload mutation under kill switch");
    let journal = fdai_agent::journal::AgentTransitionJournal::load_or_fresh(&journal_path, inst, None, 1)?;
    let enforcement = journal.command_enforcement.ok_or("enforcement recorded in journal")?;
    assert_eq!(enforcement.active_command_ids, vec!["cmd-e2e-kill"]);
    assert_eq!(enforcement.target_mode.as_deref(), Some("shadow"));
    assert_eq!(enforcement.target_autonomy.as_deref(), Some("hil"));

    hub_srv.abort();
    rh_srv.abort();
    let _ = fs::remove_dir_all(&work);
    Ok(())
}
