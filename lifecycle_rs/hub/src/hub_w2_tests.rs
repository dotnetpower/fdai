// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! HTTP-level regression tests for the Wave 2 authorization / trust hardening.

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

async fn send(port: u16, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let mut b = HyperRequest::builder().method(method).uri(format!("http://127.0.0.1:{port}{path}"));
    if body.is_some() {
        b = b.header("content-type", "application/json");
    }
    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    let Ok(req) = b.body(Full::new(Bytes::from(payload))) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Value::Null);
    };
    let Ok(resp) = client.request(req).await else {
        return (StatusCode::BAD_GATEWAY, Value::Null);
    };
    let status = resp.status();
    let bytes = resp.into_body().collect().await.map(|c| c.to_bytes().to_vec()).unwrap_or_default();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn spawn_hub(st: Arc<LifecycleHubState>) -> (u16, tokio::task::JoinHandle<()>) {
    let app = build_lifecycle_hub_router_with_state(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    (port, srv)
}

fn keypair() -> (Ed25519KeyPair, String, String) {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("pkcs8");
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("kp");
    let pk = B64.encode(kp.public_key().as_ref());
    let kid = sha256_hex(kp.public_key().as_ref())[..16].to_string();
    (kp, pk, kid)
}

async fn enroll(port: u16, inst: &str, pk: Option<&str>, kid: &str) {
    let mut body = json!({"installation_key_id": kid, "channel": "RELEASE"});
    if let Some(pk) = pk {
        body["public_key_b64"] = json!(pk);
    }
    let (c, b) = send(port, "POST", &format!("/v1/installations/{inst}/enrollment"), Some(body)).await;
    assert_eq!(c, StatusCode::ACCEPTED, "{b}");
    let (c, b) = send(
        port,
        "POST",
        &format!("/v1/installations/{inst}/enrollment/approve"),
        Some(json!({"installation_key_id": kid})),
    )
    .await;
    assert_eq!(c, StatusCode::OK, "{b}");
}

#[tokio::test]
async fn lifecycle_commands_are_validated_idempotent_and_delivered_signed_to_agents() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let (port, srv) = spawn_hub(Arc::clone(&st)).await;
    enroll(port, "inst-cmd", None, "k-cmd").await;
    let now = crate::hub_state::now_unix_secs();
    let fmt = crate::hub_state::format_unix_rfc3339;

    let (c, b) = send(port, "POST", "/v1/installations/inst-cmd/commands", Some(json!({
        "kind": "break-glass", "confirmation": "inst-cmd", "expires_at": fmt(now + 30 * 3600),
    }))).await;
    assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    assert_eq!(b["error"], "break_glass_window_too_long");

    let (c, b) = send(port, "POST", "/v1/installations/inst-cmd/commands", Some(json!({
        "kind": "authority-lowering", "confirmation": "inst-cmd", "target_mode": "enforce",
    }))).await;
    assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    let cmd = json!({
        "command_id": "cmd-fixed-001", "kind": "break-glass", "confirmation": "inst-cmd",
        "bypass_scopes": ["maintenance-window"], "reason": "incident 42",
        "starts_at": fmt(now.saturating_sub(5)), "expires_at": fmt(now + 3600),
    });
    let (c, created) = send(port, "POST", "/v1/installations/inst-cmd/commands", Some(cmd.clone())).await;
    assert_eq!(c, StatusCode::CREATED, "{created}");
    let (c, replay) = send(port, "POST", "/v1/installations/inst-cmd/commands", Some(cmd.clone())).await;
    assert_eq!(c, StatusCode::OK, "{replay}");
    assert_eq!(replay["command_id"], "cmd-fixed-001");
    let mut changed = cmd.clone();
    changed["reason"] = json!("different body");
    let (c, b) = send(port, "POST", "/v1/installations/inst-cmd/commands", Some(changed)).await;
    assert_eq!(c, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"], "command_id_conflict");
    let issued = st
        .data
        .read()
        .map(|g| g.audit_records.iter().filter(|r| r.action == "lifecycle_command_issued").count())
        .unwrap_or(0);
    assert_eq!(issued, 1, "replays must not append audit records");

    let (c, active) = send(port, "GET", "/v1/installations/inst-cmd/commands/active", None).await;
    assert_eq!(c, StatusCode::OK, "{active}");
    assert_eq!(active["delivery"], "agent-pull");
    assert_eq!(active["commands"][0]["command_id"], "cmd-fixed-001");
    let sig = active["signature"].as_str().unwrap_or("").to_string();
    let mut unsigned = active.clone();
    if let Some(obj) = unsigned.as_object_mut() {
        obj.remove("signature");
    }
    let mut msg = crate::hub_lifecycle_commands::LIFECYCLE_COMMANDS_SIGNING_DOMAIN.as_bytes().to_vec();
    msg.extend_from_slice(&canonical_json_bytes(&unsigned));
    assert!(LifecycleHubState::verify_ed25519_b64(&st.hub_public_key_b64, &msg, &sig));
    let (c, _) = send(port, "GET", "/v1/installations/unknown-inst/commands/active", None).await;
    assert_eq!(c, StatusCode::NOT_FOUND);
    srv.abort();
}

#[tokio::test]
async fn agent_state_rejects_future_and_replayed_reported_at() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let (port, srv) = spawn_hub(Arc::clone(&st)).await;
    enroll(port, "inst-state", None, "k-state").await;
    let now = crate::hub_state::now_unix_secs();
    let fmt = crate::hub_state::format_unix_rfc3339;
    let (c, b) = send(port, "POST", "/v1/installations/inst-state/state", Some(json!({
        "reported_at": fmt(now + 3600), "health": "healthy",
    }))).await;
    assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    assert_eq!(b["error"], "reported_at_in_future");

    let t1 = fmt(now + 2);
    let (c, b) = send(port, "POST", "/v1/installations/inst-state/state", Some(json!({"reported_at": t1, "health": "healthy"}))).await;
    assert_eq!(c, StatusCode::ACCEPTED, "{b}");
    let audits_before = st.data.read().map(|g| g.audit_records.len()).unwrap_or(0);
    let (c, b) = send(port, "POST", "/v1/installations/inst-state/state", Some(json!({"reported_at": t1, "health": "healthy"}))).await;
    assert_eq!(c, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"], "stale_state");
    let audits_after = st.data.read().map(|g| g.audit_records.len()).unwrap_or(0);
    assert_eq!(audits_before, audits_after, "a replayed state must not append audit records");
    srv.abort();
}

#[tokio::test]
async fn key_rotation_and_decommission_are_gated_and_audited() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let (port, srv) = spawn_hub(Arc::clone(&st)).await;
    let (old_kp, old_pk, old_kid) = keypair();
    enroll(port, "inst-rot", Some(&old_pk), &old_kid).await;
    let (new_kp, new_pk, new_kid) = keypair();
    let msg = crate::hub_installation_admin::key_rotation_message("inst-rot", &old_kid, &new_kid, &new_pk);
    let new_sig = B64.encode(new_kp.sign(&msg).as_ref());
    let old_sig = B64.encode(old_kp.sign(&msg).as_ref());

    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/rotate-key", Some(json!({
        "confirmation": "inst-rot", "reason": "routine", "new_public_key_b64": new_pk, "new_key_signature": new_sig,
    }))).await;
    assert_eq!(c, StatusCode::FORBIDDEN, "{b}");
    assert_eq!(b["error"], "old_key_signature_required");

    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/rotate-key", Some(json!({
        "confirmation": "inst-rot", "reason": "routine", "new_public_key_b64": new_pk,
        "new_key_signature": new_sig, "old_key_signature": B64.encode(new_kp.sign(&msg).as_ref()),
    }))).await;
    assert_eq!(c, StatusCode::FORBIDDEN, "{b}");

    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/rotate-key", Some(json!({
        "confirmation": "inst-rot", "reason": "routine", "new_public_key_b64": new_pk,
        "new_key_signature": new_sig, "old_key_signature": old_sig,
    }))).await;
    assert_eq!(c, StatusCode::OK, "{b}");
    assert_eq!(b["installation_key_id"], new_kid);
    assert_eq!(b["authorization"], "old-key-signed");
    {
        let g = st.data.read().expect("read");
        let inst = g.installations.get("inst-rot").expect("inst");
        assert_eq!(inst.installation_public_key_b64.as_deref(), Some(new_pk.as_str()));
        assert!(g.audit_records.iter().any(|r| r.action == "installation_key_rotated"));
    }

    // Break-glass rotation (lost key) requires an explicit flag and a substantive reason.
    let (bg_kp, bg_pk, bg_kid) = keypair();
    let bg_msg = crate::hub_installation_admin::key_rotation_message("inst-rot", &new_kid, &bg_kid, &bg_pk);
    let bg_sig = B64.encode(bg_kp.sign(&bg_msg).as_ref());
    let (c, _) = send(port, "POST", "/v1/installations/inst-rot/rotate-key", Some(json!({
        "confirmation": "inst-rot", "reason": "lost", "break_glass": true, "new_public_key_b64": bg_pk, "new_key_signature": bg_sig,
    }))).await;
    assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY);
    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/rotate-key", Some(json!({
        "confirmation": "inst-rot", "reason": "agent host disk lost", "break_glass": true,
        "new_public_key_b64": bg_pk, "new_key_signature": bg_sig,
    }))).await;
    assert_eq!(c, StatusCode::OK, "{b}");
    assert_eq!(b["authorization"], "break-glass");

    // Decommission.
    let (c, _) = send(port, "POST", "/v1/installations/inst-rot/decommission", Some(json!({
        "confirmation": "inst-rot", "reason": "retired",
    }))).await;
    assert_eq!(c, StatusCode::UNPROCESSABLE_ENTITY);
    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/decommission", Some(json!({
        "confirmation": "decommission inst-rot", "reason": "retired",
    }))).await;
    assert_eq!(c, StatusCode::OK, "{b}");
    let now = crate::hub_state::now_unix_secs();
    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/state", Some(json!({
        "reported_at": crate::hub_state::format_unix_rfc3339(now + 1),
    }))).await;
    assert_eq!(c, StatusCode::GONE, "{b}");
    let (c, _) = send(port, "GET", "/v1/installations/inst-rot/plan", None).await;
    assert_eq!(c, StatusCode::GONE);
    let (c, _) = send(port, "POST", "/v1/installations/inst-rot/decommission", Some(json!({
        "confirmation": "decommission inst-rot", "reason": "retired",
    }))).await;
    assert_eq!(c, StatusCode::CONFLICT);
    // A decommissioned installation may enroll again.
    let (c, b) = send(port, "POST", "/v1/installations/inst-rot/enrollment", Some(json!({
        "installation_key_id": "k-reenroll", "channel": "RELEASE",
    }))).await;
    assert_eq!(c, StatusCode::ACCEPTED, "{b}");
    assert!(st
        .data
        .read()
        .map(|g| g.audit_records.iter().any(|r| r.action == "installation_decommissioned"))
        .unwrap_or(false));
    srv.abort();
}

#[tokio::test]
async fn misc_fail_closed_defaults_handoff_clamp_native_op_domain_and_no_migrated_routes() {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let (port, srv) = spawn_hub(Arc::clone(&st)).await;
    enroll(port, "inst-misc", None, "k-misc").await;

    let (c, _) = send(port, "GET", "/migrated/routes", None).await;
    assert_eq!(c, StatusCode::NOT_FOUND);

    // Entitlement handoff expiry is clamped to <= 90 days.
    let (c, b) = send(port, "POST", "/v1/installations/inst-misc/entitlement-handoff", Some(json!({
        "carrier_b64": B64.encode(b"carrier-bytes"), "tier": "enterprise", "expires_at": "2099-01-01T00:00:00Z",
    }))).await;
    assert_eq!(c, StatusCode::CREATED, "{b}");
    let exp = crate::hub_state::parse_rfc3339_to_unix(b["expires_at"].as_str().unwrap_or("")).unwrap_or(u64::MAX);
    assert!(exp <= crate::hub_state::now_unix_secs() + 90 * 86_400 + 5, "{b}");

    // Native-op receipts are signed with a domain-separated input.
    let (c, rec) = send(port, "POST", "/v1/installations/inst-misc/native-proofs", Some(json!({"proof": "x"}))).await;
    assert_eq!(c, StatusCode::OK, "{rec}");
    let input = crate::hub_catalog_routes::native_op_signing_input(
        "inst-misc",
        "native-proofs",
        rec["digest"].as_str().unwrap_or(""),
        rec["recorded_at"].as_str().unwrap_or(""),
    );
    assert!(input.starts_with(b"fdai.hub.native-op.v1\n"));
    assert!(LifecycleHubState::verify_ed25519_b64(&st.hub_public_key_b64, &input, rec["signature"].as_str().unwrap_or("")));
    assert!(!LifecycleHubState::verify_ed25519_b64(
        &st.hub_public_key_b64,
        rec["digest"].as_str().unwrap_or("").as_bytes(),
        rec["signature"].as_str().unwrap_or("")
    ));

    // Confirmation proposal safety flags default to false (fail closed).
    let plan_id = {
        let mut g = st.data.write().expect("write");
        let plan: crate::hub_state::PlanRecord = serde_json::from_value(json!({
                "plan_id": "plan-misc-1", "installation_id": "inst-misc", "sequence": 1, "plan_type": "upgrade",
                "target_release_id": "0.1.0", "target_release_digest": "d", "target_images": {},
                "target_schema_revision": null, "source_state_digest": "s", "configuration_digest": "c",
                "hub_key_id": "h", "entity_ids": [], "expires_at": "2099-01-01T00:00:00Z",
                "exact_plan_digest": "e", "signature": "sig", "events": [], "evaluations": [], "reports": []
            }))
            .expect("plan json");
        g.plans.insert(String::from("plan-misc-1"), plan);
        String::from("plan-misc-1")
    };
    let (c, b) = send(port, "POST", &format!("/v1/installations/inst-misc/plans/{plan_id}/confirmations"), Some(json!({
        "title": "replace db",
    }))).await;
    assert_eq!(c, StatusCode::CREATED, "{b}");
    assert_eq!(b["dry_run_succeeded"], false);
    assert_eq!(b["foundation_ownership_verified"], false);
    assert_eq!(b["within_local_envelope"], false);

    // Configurations list never fabricates import timestamps.
    let (c, b) = send(port, "GET", "/v1/configurations", None).await;
    assert_eq!(c, StatusCode::OK);
    assert!(b["configurations"][0]["imported_at"].is_null(), "{b}");

    // Local Entra login refuses arbitrary principals.
    let (c, b) = send(port, "POST", "/auth/entra/login", Some(json!({"principal": "attacker@evil.example"}))).await;
    assert_eq!(c, StatusCode::FORBIDDEN, "{b}");
    assert_eq!(b["error"], "local_operator_identity_unverified");
    srv.abort();
}
