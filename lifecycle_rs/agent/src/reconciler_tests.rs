// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reconciler tests against a mock Lifecycle Hub: report outbox delivery/retry, crash-recovery
//! snapshot reuse, orphaned transition rollback, and observed health derivation.

use super::*;
use crate::executor::{FaultMode, InMemoryWorkloadExecutor};
use crate::plan_verifier::{canonical_unsigned_plan_bytes, sha256_hex};
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::{IntoResponse, Response};
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::KeyPair as _;
use std::sync::Mutex;

const INST: &str = "inst-t";

#[test]
fn report_responses_classify_idempotently() {
    assert_eq!(classify_report_response(200, b""), ReportDelivery::Acked);
    assert_eq!(classify_report_response(202, b""), ReportDelivery::Acked);
    assert_eq!(classify_report_response(409, br#"{"error":"report_conflict"}"#), ReportDelivery::Acked);
    assert_eq!(classify_report_response(409, br#"{"error":"report_progression_invalid"}"#), ReportDelivery::Acked);
    assert!(matches!(classify_report_response(409, br#"{"error":"report_attempt_gap"}"#), ReportDelivery::Retry(_)));
    assert!(matches!(classify_report_response(503, b""), ReportDelivery::Retry(_)));
    assert!(matches!(classify_report_response(403, b""), ReportDelivery::Retry(_)));
    assert!(matches!(classify_report_response(404, b""), ReportDelivery::Dropped(_)));
    assert!(matches!(classify_report_response(422, b""), ReportDelivery::Dropped(_)));
}

#[derive(Default)]
struct MockHub {
    plan: Option<Value>,
    report_status: u16,
    reports: Vec<Value>,
    states: Vec<Value>,
    /// `commands/active` response (status, body); `None` => 404 like an older Hub.
    commands: Option<(u16, String)>,
}

async fn hub_handler(State(hub): State<Arc<Mutex<MockHub>>>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().to_string();
    let bytes = fdai_http_runtime::axum::body::to_bytes(req.into_body(), 1 << 20).await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let Ok(mut h) = hub.lock() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if method == "GET" && path.ends_with("/plan") {
        return match h.plan.clone() {
            Some(p) => (StatusCode::OK, p.to_string()).into_response(),
            None => StatusCode::NO_CONTENT.into_response(),
        };
    }
    if method == "POST" && path.ends_with("/reports") {
        let status = if h.report_status == 0 { 202 } else { h.report_status };
        if status < 300 {
            h.reports.push(body);
        }
        return StatusCode::from_u16(status).unwrap_or(StatusCode::OK).into_response();
    }
    if method == "GET" && path.ends_with("/commands/active") {
        return match h.commands.clone() {
            Some((code, body)) => (StatusCode::from_u16(code).unwrap_or(StatusCode::OK), body).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    if method == "POST" && path.ends_with("/state") {
        h.states.push(body);
        return StatusCode::ACCEPTED.into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

struct Fixture {
    hub: Arc<Mutex<MockHub>>,
    reconciler: AgentReconciler,
    journal_path: PathBuf,
    dir: PathBuf,
    srv: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.srv.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn digest(c: char) -> String {
    format!("sha256:{}", c.to_string().repeat(64))
}

fn image(comp: &str, c: char) -> String {
    format!("acr.io/fdai-{comp}@{}", digest(c))
}

fn signed_plan(hub_kp: &Ed25519KeyPair, target: char) -> SignedUpgradePlan {
    let mut plan = SignedUpgradePlan {
        plan_id: String::from("plan-t-1"),
        installation_id: String::from(INST),
        sequence: 1,
        plan_type: String::from("upgrade"),
        target_release_id: String::from("0.6.0"),
        target_release_digest: "e".repeat(64),
        target_images: BTreeMap::from([
            (String::from("console-v1"), digest(target)),
            (String::from("operator-service"), digest(target)),
        ]),
        target_source_registry: None,
        target_schema_revision: Some(1),
        target_edition: None,
        target_stencil_env: BTreeMap::new(),
        entitlement_carrier_handoff: None,
        source_state_digest: "f".repeat(64),
        configuration_digest: "a".repeat(64),
        hub_key_id: String::from("hub-k1"),
        entity_ids: vec![format!("{INST}-core")],
        not_before: None,
        expires_at: String::from("2099-01-01T00:00:00Z"),
        signature_domain: None,
        exact_plan_digest: String::new(),
        signature: String::new(),
    };
    let canon = canonical_unsigned_plan_bytes(&plan);
    plan.exact_plan_digest = sha256_hex(&canon);
    plan.signature = B64.encode(hub_kp.sign(&canon).as_ref());
    plan
}

async fn fixture(tag: &str, plan: Option<&SignedUpgradePlan>, hub_kp: &Ed25519KeyPair) -> Result<Fixture, String> {
    let dir = std::env::temp_dir().join(format!(
        "fdai-reconciler-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let hub = Arc::new(Mutex::new(MockHub {
        plan: plan.map(|p| serde_json::to_value(p).unwrap_or(Value::Null)),
        ..MockHub::default()
    }));
    let app = Router::new().fallback(hub_handler).with_state(Arc::clone(&hub));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let journal_path = dir.join("journal.json");
    let cfg = ReconcilerConfig {
        hub_url: format!("http://127.0.0.1:{port}"),
        installation_id: String::from(INST),
        registry_prefix: String::from("acr.io"),
        pinned_hub_key_id: String::from("hub-k1"),
        pinned_hub_public_key_b64: B64.encode(hub_kp.public_key().as_ref()),
        allowed_entities: BTreeSet::from([format!("{INST}-core")]),
        journal_path: journal_path.clone(),
        key_file: dir.join("agent.pkcs8"),
        poll_interval_secs: 1,
        rollout_timeout_secs: 5,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    };
    let opts = KeySourceOptions { allow_rekey: true, ..KeySourceOptions::default() };
    let reconciler = AgentReconciler::new_with_key_options(cfg, &opts)?;
    Ok(Fixture { hub, reconciler, journal_path, dir, srv })
}

fn hub_keypair() -> Result<Ed25519KeyPair, String> {
    let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "gen")?;
    Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| String::from("kp"))
}

fn original_images() -> BTreeMap<String, String> {
    BTreeMap::from([
        (String::from("console-v1"), image("console-v1", 'a')),
        (String::from("operator-service"), image("operator-service", 'a')),
    ])
}

/// Writes a journal claiming the agent crashed mid-transition with the original snapshot.
fn seed_in_flight(path: &std::path::Path, plan: &SignedUpgradePlan, phase: TransitionPhase) -> Result<(), String> {
    let mut j = AgentTransitionJournal::fresh(INST, Some(String::from("0.5.0")), 1);
    j.fencing_generation = 1;
    j.transitions.insert(
        plan.plan_id.clone(),
        TransitionRecord {
            plan_id: plan.plan_id.clone(),
            plan_type: plan.plan_type.clone(),
            sequence: plan.sequence,
            exact_plan_digest: plan.exact_plan_digest.clone(),
            idempotency_key: AgentTransitionJournal::stable_idempotency_key(INST, &plan.plan_id, &plan.exact_plan_digest),
            target_release_id: plan.target_release_id.clone(),
            previous_images: original_images(),
            target_images: plan.target_images.clone(),
            target_edition: None,
            previous_stencil_env: BTreeMap::new(),
            target_stencil_env: BTreeMap::new(),
            phase,
            fencing_generation: 1,
            attempts: 1,
            updated_at: format_utc_rfc3339_now(),
            reason_code: String::from("apply_started"),
        },
    );
    j.save_atomic(path)
}

fn partially_upgraded() -> BTreeMap<String, String> {
    BTreeMap::from([
        (String::from("console-v1"), image("console-v1", 'b')),
        (String::from("operator-service"), image("operator-service", 'a')),
    ])
}

#[tokio::test]
async fn crash_recovery_rolls_back_to_stored_snapshot_never_resnapshotting() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("resume-rb", Some(&plan), &hub_kp).await?;
    seed_in_flight(&fx.journal_path, &plan, TransitionPhase::Applying)?;
    let exec = InMemoryWorkloadExecutor::new(partially_upgraded(), FaultMode::FailHealthObservation);
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::RolledBack { .. }), "{outcome:?}");
    assert_eq!(exec.live_images(), original_images(), "restored the pre-crash snapshot, not the partial state");
    assert!(!exec.history().iter().any(|h| h.starts_with("snapshot:")), "{:?}", exec.history());
    let j = AgentTransitionJournal::load_or_fresh(&fx.journal_path, INST, None, 1)?;
    assert_eq!(j.transitions[&plan.plan_id].previous_images, original_images());
    Ok(())
}

#[tokio::test]
async fn crash_recovery_resumes_apply_and_interrupted_rollback() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("resume-apply", Some(&plan), &hub_kp).await?;
    seed_in_flight(&fx.journal_path, &plan, TransitionPhase::Applying)?;
    let exec = InMemoryWorkloadExecutor::new(partially_upgraded(), FaultMode::None);
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "{outcome:?}");
    assert!(!exec.history().iter().any(|h| h.starts_with("snapshot:")));

    let fx2 = fixture("resume-rollingback", Some(&plan), &hub_kp).await?;
    seed_in_flight(&fx2.journal_path, &plan, TransitionPhase::RollingBack)?;
    let exec2 = InMemoryWorkloadExecutor::new(partially_upgraded(), FaultMode::None);
    let outcome = fx2.reconciler.reconcile_once(&exec2).await?;
    assert!(matches!(outcome, ReconcileOutcome::RolledBack { .. }), "{outcome:?}");
    assert_eq!(exec2.live_images(), original_images());
    assert!(!exec2.history().iter().any(|h| h.starts_with("apply:")), "interrupted rollback must not re-apply");
    Ok(())
}

#[tokio::test]
async fn orphaned_in_flight_transition_is_rolled_back_when_plan_is_gone() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("orphan", None, &hub_kp).await?;
    seed_in_flight(&fx.journal_path, &plan, TransitionPhase::Observing)?;
    let exec = InMemoryWorkloadExecutor::new(partially_upgraded(), FaultMode::None);
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::RolledBack { .. }), "{outcome:?}");
    assert_eq!(exec.live_images(), original_images());
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, ReconcileOutcome::Idle);
    Ok(())
}

#[tokio::test]
async fn outbox_persists_and_redelivers_reports_including_after_already_applied() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("outbox", Some(&plan), &hub_kp).await?;
    let exec = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    let set_status = |code: u16| {
        if let Ok(mut h) = fx.hub.lock() {
            h.report_status = code;
        }
    };
    // Hub down for reports: apply-started is persisted but not acked => no mutation yet.
    set_status(503);
    assert!(fx.reconciler.reconcile_once(&exec).await.is_err());
    assert_eq!(exec.live_images(), original_images(), "must not mutate before apply-started is acked");
    let j = AgentTransitionJournal::load_or_fresh(&fx.journal_path, INST, None, 1)?;
    assert_eq!(j.pending_reports.len(), 1);
    assert_eq!(j.pending_reports[0].outcome, "apply-started");
    assert!(j.pending_reports[0].send_attempts >= 1);
    let snapshots_before = exec.history().iter().filter(|h| h.starts_with("snapshot:")).count();

    // Hub recovers: the same signed apply-started is re-sent, then the transition resumes from
    // the stored snapshot (no second snapshot) and completes; terminal report is acked.
    set_status(0);
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "{outcome:?}");
    assert_eq!(exec.history().iter().filter(|h| h.starts_with("snapshot:")).count(), snapshots_before);
    let first_sig = j.pending_reports[0].signature.clone();
    {
        let h = fx.hub.lock().map_err(|_| "lock")?;
        let outcomes: Vec<&str> = h.reports.iter().filter_map(|r| r["outcome"].as_str()).collect();
        assert_eq!(outcomes, vec!["apply-started", "applied"]);
        assert_eq!(h.reports[0]["signature"].as_str(), Some(first_sig.as_str()), "byte-identical resend");
        assert!(h.reports[1]["idempotency_key"].as_str().is_some_and(|k| k.starts_with(INST)));
    }

    // A terminal report that fails is still delivered on a later AlreadyApplied cycle.
    let fx2 = fixture("outbox-already", Some(&plan), &hub_kp).await?;
    let exec2 = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    let mut j2 = AgentTransitionJournal::load_or_fresh(&fx2.journal_path, INST, None, 1)?;
    let mut rec = fx2.reconciler.new_record(&plan, &j2, TransitionPhase::Applied, "verified");
    rec.previous_images = original_images();
    let ctx = TransitionCtx::from_record(&rec);
    j2.transitions.insert(plan.plan_id.clone(), rec);
    if let Ok(mut h) = fx2.hub.lock() {
        h.report_status = 500;
    }
    let acked = fx2
        .reconciler
        .report(&mut j2, ctx.report(2, "applied", "verified", "ok"), &ctx.idem_key, None, None)
        .await?;
    assert!(!acked);
    if let Ok(mut h) = fx2.hub.lock() {
        h.report_status = 0;
    }
    let outcome = fx2.reconciler.reconcile_once(&exec2).await?;
    assert!(matches!(outcome, ReconcileOutcome::AlreadyApplied { .. }), "{outcome:?}");
    let j2 = AgentTransitionJournal::load_or_fresh(&fx2.journal_path, INST, None, 1)?;
    assert!(j2.pending_reports.is_empty());
    assert_eq!(fx2.hub.lock().map_err(|_| "lock")?.reports.len(), 1);
    Ok(())
}

#[tokio::test]
async fn health_is_derived_from_observing_current_images() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let fx = fixture("health", None, &hub_kp).await?;
    let workloads = vec![String::from("console-v1"), String::from("operator-service")];
    let ok = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    assert_eq!(fx.reconciler.observe_current_health(&ok, None, &workloads).await, "healthy");
    let bad = InMemoryWorkloadExecutor::new(original_images(), FaultMode::FailHealthObservation);
    assert_eq!(fx.reconciler.observe_current_health(&bad, None, &workloads).await, "degraded");
    assert_eq!(fx.reconciler.observe_current_health(&ok, None, &[]).await, "unknown");
    let tagged = InMemoryWorkloadExecutor::new(
        BTreeMap::from([(String::from("console-v1"), String::from("acr.io/fdai-console-v1:latest"))]),
        FaultMode::None,
    );
    assert_eq!(fx.reconciler.observe_current_health(&tagged, None, &workloads[..1]).await, "unknown");

    fx.reconciler.post_topology_heartbeat(&ok).await;
    // InMemory topology is empty => no heartbeat is posted (nothing observed).
    assert!(fx.hub.lock().map_err(|_| "lock")?.states.is_empty());
    Ok(())
}

fn rfc3339(unix: u64) -> String {
    fdai_hub::hub_state_util::format_unix_rfc3339(unix)
}

fn command(id: &str, kind: &str, start: u64, end: u64, kill: bool) -> Value {
    json!({
        "command_id": id, "kind": kind, "scope": "installation", "reason": "incident", "actor": "op",
        "starts_at": rfc3339(start), "expires_at": rfc3339(end), "target_action_type": null,
        "target_mode": if kind == "authority-lowering" { json!("shadow") } else { Value::Null },
        "target_autonomy": if kind == "authority-lowering" { json!("hil") } else { Value::Null },
        "engage_kill_switch": kill,
        "bypass_scopes": if kind == "break-glass" { json!(["maintenance-window"]) } else { json!([]) },
        "reconciles_to_git_on_expiry": true,
    })
}

/// Builds a `commands/active` body exactly like the Hub (domain-separated canonical signature).
fn signed_commands(hub_kp: &Ed25519KeyPair, commands: Vec<Value>, generated_at: u64) -> String {
    let mut payload = json!({
        "schema": "fdai.lifecycle.active-commands.v1", "delivery": "agent-pull", "installation_id": INST,
        "generated_at": rfc3339(generated_at), "hub_key_id": "hub-k1", "commands": commands,
    });
    let mut msg = crate::lifecycle_commands::LIFECYCLE_COMMANDS_SIGNING_DOMAIN.as_bytes().to_vec();
    msg.extend_from_slice(&fdai_contracts::digest::canonical_json_bytes(&payload));
    payload["signature"] = json!(B64.encode(hub_kp.sign(&msg).as_ref()));
    payload.to_string()
}

fn set_commands(fx: &Fixture, resp: Option<(u16, String)>) {
    if let Ok(mut h) = fx.hub.lock() {
        h.commands = resp;
    }
}

#[tokio::test]
async fn verified_kill_switch_blocks_new_apply_and_survives_bad_or_failed_pulls() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("cmd-kill", Some(&plan), &hub_kp).await?;
    let exec = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    let now = now_unix_secs();
    let kill = command("cmd-kill-1", "authority-lowering", now - 60, now + 3600, true);
    set_commands(&fx, Some((200, signed_commands(&hub_kp, vec![kill], now))));
    let suppressed = ReconcileOutcome::Suppressed {
        plan_id: plan.plan_id.clone(),
        reason_code: String::from("suppressed_by_command:cmd-kill-1"),
    };
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, suppressed);
    assert!(exec.history().is_empty(), "no snapshot/dry-run/apply under kill switch: {:?}", exec.history());
    let j = AgentTransitionJournal::load_or_fresh(&fx.journal_path, INST, None, 1)?;
    let enf = j.command_enforcement.clone().ok_or("enforcement recorded")?;
    assert_eq!(enf.active_command_ids, vec!["cmd-kill-1"]);
    assert_eq!(enf.target_mode.as_deref(), Some("shadow"));
    assert_eq!(enf.target_autonomy.as_deref(), Some("hil"));
    assert!(fx.hub.lock().map_err(|_| "lock")?.reports.is_empty(), "suppression sends no plan report");

    // Tampered signature (empty set) is ignored: the last verified kill switch stays in force.
    let mut forged: Value = serde_json::from_str(&signed_commands(&hub_kp, vec![], now + 1)).map_err(|e| e.to_string())?;
    forged["signature"] = json!(B64.encode([7_u8; 64]));
    set_commands(&fx, Some((200, forged.to_string())));
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, suppressed);
    // Signed by an untrusted key, a transport error, and a 404 are all "keep last known".
    let rogue = hub_keypair()?;
    set_commands(&fx, Some((200, signed_commands(&rogue, vec![], now + 1))));
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, suppressed);
    set_commands(&fx, Some((503, String::from("down"))));
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, suppressed);
    set_commands(&fx, None);
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, suppressed);
    // A replayed older (validly signed) empty bundle cannot clear the kill switch.
    set_commands(&fx, Some((200, signed_commands(&hub_kp, vec![], now - 30))));
    assert_eq!(fx.reconciler.reconcile_once(&exec).await?, suppressed);
    assert!(exec.history().is_empty());

    // A newer verified bundle without the command lifts the block and the plan applies.
    set_commands(&fx, Some((200, signed_commands(&hub_kp, vec![], now + 2))));
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "{outcome:?}");
    let j = AgentTransitionJournal::load_or_fresh(&fx.journal_path, INST, None, 1)?;
    assert!(j.command_enforcement.is_none());
    Ok(())
}

#[tokio::test]
async fn suppression_window_blocks_but_lowering_and_break_glass_are_recorded_only() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("cmd-supp", Some(&plan), &hub_kp).await?;
    let exec = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    let now = now_unix_secs();
    let supp = command("cmd-supp-1", "suppression-window", now - 60, now + 600, false);
    set_commands(&fx, Some((200, signed_commands(&hub_kp, vec![supp], now))));
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(
        matches!(outcome, ReconcileOutcome::Suppressed { ref reason_code, .. } if reason_code == "suppressed_by_command:cmd-supp-1"),
        "{outcome:?}"
    );

    let lower = command("cmd-low-1", "authority-lowering", now - 60, now + 600, false);
    let bg = command("cmd-bg-1", "break-glass", now - 60, now + 600, false);
    set_commands(&fx, Some((200, signed_commands(&hub_kp, vec![lower, bg], now + 1))));
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "{outcome:?}");
    let j = AgentTransitionJournal::load_or_fresh(&fx.journal_path, INST, None, 1)?;
    let enf = j.command_enforcement.ok_or("enforcement recorded")?;
    assert_eq!(enf.active_command_ids, vec!["cmd-bg-1", "cmd-low-1"]);
    assert_eq!(enf.block_reason, None);
    assert_eq!(enf.target_autonomy.as_deref(), Some("hil"));
    assert_eq!(enf.break_glass_bypass_scopes, vec!["maintenance-window"]);
    Ok(())
}

#[tokio::test]
async fn persisted_command_expiry_is_respected_when_hub_is_unreachable_or_old() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let fx = fixture("cmd-expiry", Some(&plan), &hub_kp).await?;
    let exec = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    let now = now_unix_secs();
    let mut j = AgentTransitionJournal::fresh(INST, None, 1);
    let stale_kill: crate::lifecycle_commands::ActiveLifecycleCommand =
        serde_json::from_value(command("cmd-old", "suppression-window", now - 7200, now - 3600, true))
            .map_err(|e| e.to_string())?;
    j.lifecycle_commands = Some(VerifiedCommandSet {
        hub_key_id: String::from("hub-k1"),
        generated_at: rfc3339(now - 7200),
        verified_at: rfc3339(now - 7200),
        commands: vec![stale_kill],
    });
    j.save_atomic(&fx.journal_path)?;
    // Older Hub (404): the expired command no longer blocks; the plan applies.
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "{outcome:?}");
    let j = AgentTransitionJournal::load_or_fresh(&fx.journal_path, INST, None, 1)?;
    assert!(j.lifecycle_commands.as_ref().is_some_and(|s| s.commands.is_empty()), "expired command pruned");
    assert!(fx.reconciler.command_unsupported_logged.load(Ordering::Relaxed));
    Ok(())
}

#[tokio::test]
async fn command_pull_can_be_disabled() -> Result<(), String> {
    let hub_kp = hub_keypair()?;
    let plan = signed_plan(&hub_kp, 'b');
    let mut fx = fixture("cmd-off", Some(&plan), &hub_kp).await?;
    fx.reconciler.config.command_pull_enabled = false;
    let now = now_unix_secs();
    let kill = command("cmd-kill-2", "authority-lowering", now - 60, now + 600, true);
    set_commands(&fx, Some((200, signed_commands(&hub_kp, vec![kill], now))));
    let exec = InMemoryWorkloadExecutor::new(original_images(), FaultMode::None);
    let outcome = fx.reconciler.reconcile_once(&exec).await?;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "{outcome:?}");
    Ok(())
}

#[test]
fn hub_url_rejects_local_lookalike_hosts() {
    assert!(validate_hub_url("http://127.0.0.1:8021/").is_ok());
    assert!(validate_hub_url("https://hub.example.com").is_ok());
    for url in ["http://127.0.0.1.evil.example", "http://localhost@evil.example", "http://[::1].evil.example"] {
        assert!(validate_hub_url(url).is_err(), "{url}");
    }
}

#[tokio::test]
async fn kubernetes_refuses_a_migration_that_it_cannot_run_and_claims_no_schema() -> Result<(), String> {
    let plan = signed_plan(&hub_keypair()?, 'b');
    let refused = crate::executor::run_schema_expand(None, &plan, Some("acr.io/fdai-pg-migrator@sha256:1")).await;
    assert!(refused.is_err_and(|error| error.contains("update-console-azure.sh")));
    assert_eq!(crate::executor::run_schema_expand(None, &plan, None).await?, None);
    Ok(())
}
