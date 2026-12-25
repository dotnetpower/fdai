//! Isolated Execution Boundary (Thor, Constitution Principles 7 & 8).
//!
//! Enforces all seven constitutional safeguards fail-closed before recording any
//! execution dispatch, and never declares operational success without external
//! independent effect verification.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::execution_entitlement::{self, ProjectionDecision, TYPED_MUTATION_CAPABILITY};
use crate::executor_persistence::is_bounded_readback;

const MAX_RECORDS: usize = 2048;
const DRY_RUN_TTL_SECS: u64 = 1800;
const RECORDED_WITHOUT_EFFECT: &str = "recorded_without_provider_effect";

/// Governed security containment ActionTypes eligible for isolated Direct-API dispatch
/// once Shadow-First promotion, seven safeguards, and A3-E / A3-H authorization pass.
pub const DIRECT_API_SECURITY_ACTIONS: &[&str] = &[
    "remediate.revoke-entra-sessions",
    "remediate.remove-rogue-app-credential",
    "remediate.revoke-oauth-consent",
    "remediate.block-ca-named-location",
    "remediate.restrict-network-access",
    "remediate.kubernetes-network-policy",
    "remediate.rotate-secret",
    "remediate.enable-backup-protection",
    "remediate.deploy-security-sensor",
    "remediate.enforce-ca-mfa-policy",
    "remediate.emergency-patch-workload",
    "remediate.enforce-edr-hardening-policy",
    "remediate.enforce-ai-mcp-guardrail",
];

/// Governed `tool_call` security orchestration actions registered at the isolated executor boundary.
pub const GOVERNED_SECURITY_TOOL_ACTIONS: &[&str] = &[
    "tool.sync-siem-incident",
    "tool.mde-isolate-machine",
    "tool.purview-dlp-alert",
    "tool.block-cicd-deployment-and-rotate-token",
    "tool.revoke-developer-deploy-token",
];

/// Server-side allowlist of reversible containment actions eligible for `autonomy.a3_e` standing
/// emergency authorization. Any action outside this list requires explicit `autonomy.a3_h` approval
/// even if a caller passes `irreversible: false`.
pub const A3_E_ELIGIBLE_SECURITY_ACTIONS: &[&str] = &[
    "remediate.revoke-entra-sessions",
    "remediate.remove-rogue-app-credential",
    "remediate.revoke-oauth-consent",
    "remediate.block-ca-named-location",
    "remediate.restrict-network-access",
    "remediate.kubernetes-network-policy",
    "remediate.rotate-secret",
    "remediate.deploy-security-sensor",
    "remediate.enforce-ca-mfa-policy",
    "remediate.enforce-edr-hardening-policy",
    "tool.mde-isolate-machine",
];

#[derive(Clone, Debug)]
struct DryRunRecord {
    logical_target: String,
    action_type: String,
    affected_resources: u64,
    blast_radius_limit: u64,
    digest: String,
    passed: bool,
    created_at_s: u64,
}

#[derive(Clone, Debug)]
struct AuditPhaseRecord {
    phase: &'static str,
    execution_id: String,
    logical_target: String,
    action_type: String,
    actor: String,
    outcome: String,
    recorded_at_s: u64,
}

#[derive(Clone, Debug)]
struct ExecutionRecord {
    execution_id: String,
    idempotency_key: String,
    request_digest: String,
    approval_id: String,
    approver_id: String,
    executor_id: String,
    logical_target: String,
    action_type: String,
    stop_condition: String,
    rollback_plan: String,
    blast_radius_limit: u64,
    affected_resources: u64,
    dry_run_id: String,
    status: String,
    /// True only after a provider adapter changed the target. No adapter is connected yet.
    provider_effect_applied: bool,
    effect_verified: bool,
    created_at_s: u64,
    rolled_back_at_s: Option<u64>,
    audit_phases: Vec<AuditPhaseRecord>,
}

#[derive(Default)]
struct ExecutorStore {
    seq: u64,
    active_locks: BTreeSet<String>,
    dry_runs: BTreeMap<String, DryRunRecord>,
    executions: BTreeMap<String, ExecutionRecord>,
    idempotency_index: BTreeMap<String, (String, String)>,
    denied_audit_count: u64,
}

#[derive(Clone, Default)]
pub struct IsolatedExecutorState {
    store: Arc<Mutex<ExecutorStore>>,
    pg_cfg: Option<fdai_http_runtime::pg_adapter::PgConnectionConfig>,
    dispatch_effect_observations: bool,
    #[cfg(test)]
    entitlement_fixture: Option<ProjectionDecision>,
}

impl IsolatedExecutorState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn from_env() -> Self {
        Self {
            pg_cfg: crate::executor_persistence::pg_config_from_env(),
            dispatch_effect_observations: true,
            ..Self::default()
        }
    }

    async fn typed_mutation_entitlement(&self) -> ProjectionDecision {
        #[cfg(test)]
        if let Some(decision) = self.entitlement_fixture {
            return decision;
        }
        execution_entitlement::read(self.pg_cfg.as_ref()).await
    }
}

fn unix_now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn fnv1a64_hex(input: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn non_empty_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn execution_to_json(rec: &ExecutionRecord, replayed: bool) -> Value {
    let phases: Vec<Value> = rec
        .audit_phases
        .iter()
        .map(|p| {
            json!({
                "phase": p.phase,
                "execution_id": p.execution_id,
                "logical_target": p.logical_target,
                "action_type": p.action_type,
                "actor": p.actor,
                "outcome": p.outcome,
                "recorded_at_s": p.recorded_at_s,
            })
        })
        .collect();
    json!({
        "execution_id": rec.execution_id,
        "idempotency_key": rec.idempotency_key,
        "request_digest": rec.request_digest,
        "approval_id": rec.approval_id,
        "approver_id": rec.approver_id,
        "executor_id": rec.executor_id,
        "logical_target": rec.logical_target,
        "action_type": rec.action_type,
        "stop_condition": rec.stop_condition,
        "rollback_plan": rec.rollback_plan,
        "blast_radius_limit": rec.blast_radius_limit,
        "affected_resources": rec.affected_resources,
        "dry_run_id": rec.dry_run_id,
        "status": rec.status,
        "provider_effect_applied": rec.provider_effect_applied,
        "effect_verified": rec.effect_verified,
        "verification_required": rec.provider_effect_applied,
        "dispatch_is_not_effect_success": true,
        "expected_independent_observer": "Heimdall",
        "three_party_identity_separation_required": true,
        "replayed": replayed,
        "created_at_s": rec.created_at_s,
        "rolled_back_at_s": rec.rolled_back_at_s,
        "two_phase_audit": phases,
    })
}

async fn get_capabilities(State(state): State<IsolatedExecutorState>) -> (StatusCode, Json<Value>) {
    let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
    (
        StatusCode::OK,
        Json(json!({
            "service": "isolated-executor",
            "executor_authority": true,
            "safeguards": [
                "explicit_approval_and_identity_separation",
                "stop_condition",
                "tested_rollback",
                "blast_radius_limit",
                "successful_dry_run",
                "logical_target_lock",
                "stable_idempotency_key_and_two_phase_audit",
                "a3_e_standing_emergency_envelope_fail_closed"
            ],
            "direct_api_security_actions": DIRECT_API_SECURITY_ACTIONS,
            "governed_security_tool_actions": GOVERNED_SECURITY_TOOL_ACTIONS,
            "a3_e_eligible_security_actions": A3_E_ELIGIBLE_SECURITY_ACTIONS,
            "active_target_locks": guard.active_locks.len(),
            "dry_run_count": guard.dry_runs.len(),
            "execution_count": guard.executions.len(),
            "denied_audit_count": guard.denied_audit_count,
        })),
    )
}

async fn post_dry_run(
    State(state): State<IsolatedExecutorState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let Some(logical_target) = non_empty_str(&body, "logical_target") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_logical_target", "message": "logical_target is required"})),
        );
    };
    let Some(action_type) = non_empty_str(&body, "action_type") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_action_type", "message": "action_type is required"})),
        );
    };
    let Some(stop_condition) = non_empty_str(&body, "stop_condition") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_stop_condition", "message": "stop_condition is required"})),
        );
    };
    let Some(rollback_plan) = non_empty_str(&body, "rollback_plan") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_rollback_plan", "message": "rollback_plan is required"})),
        );
    };
    let affected = body
        .get("affected_resources")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let blast_limit = body
        .get("blast_radius_limit")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if blast_limit == 0 || affected > blast_limit {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "blast_radius_exceeded",
                "passed": false,
                "affected_resources": affected,
                "blast_radius_limit": blast_limit,
            })),
        );
    }

    let fence =
        crate::executor_persistence::evaluate_provider_commit_fence(action_type, logical_target);
    if !fence.eligible {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "provider_commit_fence_ineligible",
                "passed": false,
                "action_type": action_type,
                "reason": fence.reason,
            })),
        );
    }

    let now = unix_now_s();
    let digest = fnv1a64_hex(&format!(
        "{logical_target}|{action_type}|{affected}|{blast_limit}|{stop_condition}|{rollback_plan}"
    ));
    let dry_run_id = {
        let mut guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        guard.seq = guard.seq.saturating_add(1);
        let id = format!("dr-{now}-{}", guard.seq);
        if guard.dry_runs.len() >= MAX_RECORDS {
            if let Some(oldest) = guard.dry_runs.keys().next().cloned() {
                guard.dry_runs.remove(&oldest);
            }
        }
        let rec = DryRunRecord {
            logical_target: String::from(logical_target),
            action_type: String::from(action_type),
            affected_resources: affected,
            blast_radius_limit: blast_limit,
            digest: digest.clone(),
            passed: true,
            created_at_s: now,
        };
        guard.dry_runs.insert(id.clone(), rec);
        id
    };
    let mut final_payload = json!({
        "dry_run_id": dry_run_id,
        "dry_run_digest": digest,
        "logical_target": logical_target,
        "action_type": action_type,
        "affected_resources": affected,
        "blast_radius_limit": blast_limit,
        "provider_adapter": fence.adapter_id,
        "execution_mode": fence.execution_mode,
        "passed": true,
        "created_at_s": now,
    });
    let persisted_pg = crate::executor_persistence::persist_dry_run_pg(
        state.pg_cfg.as_ref(),
        &dry_run_id,
        &final_payload,
    )
    .await;
    if let Some(obj) = final_payload.as_object_mut() {
        obj.insert(String::from("persisted_pg"), Value::Bool(persisted_pg));
    }
    (StatusCode::OK, Json(final_payload))
}

fn evaluate_and_record_execute_sync(
    state: &IsolatedExecutorState,
    body: &Value,
    entitlement: ProjectionDecision,
) -> Result<(String, String, String, String, String, String, Value, Value, &'static str, &'static str), (StatusCode, Json<Value>)> {
    let deny = |guard: &mut ExecutorStore, status: StatusCode, code: &str, msg: &str| {
        guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
        Err((status, Json(json!({"error": code, "message": msg, "effect_verified": false}))))
    };

    let mut guard = state.store.lock().unwrap_or_else(|e| e.into_inner());

    let Some(approval_id) = non_empty_str(&body, "approval_id") else {
        return deny(&mut guard, StatusCode::FORBIDDEN, "missing_approval_id", "explicit human approval_id is required");
    };
    let Some(approver_id) = non_empty_str(&body, "approver_id") else {
        return deny(&mut guard, StatusCode::FORBIDDEN, "missing_approver_id", "approver_id is required");
    };
    let Some(executor_id) = non_empty_str(&body, "executor_id") else {
        return deny(&mut guard, StatusCode::FORBIDDEN, "missing_executor_id", "executor_id is required");
    };
    if approver_id.eq_ignore_ascii_case(executor_id) {
        return deny(
            &mut guard,
            StatusCode::FORBIDDEN,
            "identity_separation_violated",
            "human approver_id and executor_id MUST be distinct identities",
        );
    }
    let Some(logical_target) = non_empty_str(&body, "logical_target") else {
        return deny(&mut guard, StatusCode::BAD_REQUEST, "missing_logical_target", "logical_target is required");
    };
    let Some(action_type) = non_empty_str(&body, "action_type") else {
        return deny(&mut guard, StatusCode::BAD_REQUEST, "missing_action_type", "action_type is required");
    };
    if body
        .get("autonomy_class")
        .and_then(Value::as_str)
        .is_some_and(|c| c.eq_ignore_ascii_case("autonomy.a3_e"))
    {
        let irreversible = body
            .get("irreversible")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if irreversible {
            return deny(
                &mut guard,
                StatusCode::FORBIDDEN,
                "irreversible_requires_a3_h",
                "irreversible actions never qualify for A3-E standing authorization",
            );
        }
        if !A3_E_ELIGIBLE_SECURITY_ACTIONS
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(action_type))
        {
            return deny(
                &mut guard,
                StatusCode::FORBIDDEN,
                "action_not_a3_e_eligible",
                "action_type is not in the server-side reversible A3-E allowlist and requires A3-H approval",
            );
        }
        let now_s = unix_now_s();
        let expires_at_s = body
            .get("standing_envelope_expires_at_s")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if expires_at_s <= now_s {
            return deny(
                &mut guard,
                StatusCode::FORBIDDEN,
                "standing_envelope_expired",
                "A3-E standing authorization envelope is missing or expired",
            );
        }
        let single_op = body
            .get("single_operator_prod")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let distinct_approvers = body
            .get("distinct_approvers")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let required_quorum = if single_op { 1 } else { 2 };
        if distinct_approvers < required_quorum {
            return deny(
                &mut guard,
                StatusCode::FORBIDDEN,
                "standing_quorum_insufficient",
                "A3-E standing authorization requires distinct human quorum",
            );
        }
        let precedent_ok = body
            .get("precedent_or_drill_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !precedent_ok {
            return deny(
                &mut guard,
                StatusCode::FORBIDDEN,
                "missing_precedent_or_drill_evidence",
                "A3-E requires reviewed incident precedent or verified DR/Chaos drill evidence",
            );
        }
    }
    let Some(stop_condition) = non_empty_str(&body, "stop_condition") else {
        return deny(&mut guard, StatusCode::BAD_REQUEST, "missing_stop_condition", "stop_condition is required");
    };
    let Some(rollback_plan) = non_empty_str(&body, "rollback_plan") else {
        return deny(&mut guard, StatusCode::BAD_REQUEST, "missing_rollback_plan", "rollback_plan is required");
    };
    let rollback_tested = body
        .get("rollback_tested")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !rollback_tested {
        return deny(&mut guard, StatusCode::FORBIDDEN, "untested_rollback_plan", "rollback_tested MUST be true");
    }
    let affected = body
        .get("affected_resources")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let blast_limit = body
        .get("blast_radius_limit")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if blast_limit == 0 || affected > blast_limit {
        return deny(
            &mut guard,
            StatusCode::FORBIDDEN,
            "blast_radius_exceeded",
            "affected_resources exceeds blast_radius_limit",
        );
    }
    let Some(dry_run_id) = non_empty_str(&body, "dry_run_id") else {
        return deny(&mut guard, StatusCode::FORBIDDEN, "missing_dry_run_id", "successful dry_run_id is required");
    };
    let Some(dry_run_digest) = non_empty_str(&body, "dry_run_digest") else {
        return deny(&mut guard, StatusCode::FORBIDDEN, "missing_dry_run_digest", "dry_run_digest is required");
    };
    let Some(idempotency_key) = non_empty_str(&body, "idempotency_key") else {
        return deny(&mut guard, StatusCode::BAD_REQUEST, "missing_idempotency_key", "stable idempotency_key is required");
    };

    let req_digest = fnv1a64_hex(&format!(
        "{approval_id}|{approver_id}|{executor_id}|{logical_target}|{action_type}|{affected}|{blast_limit}|{dry_run_digest}"
    ));
    if let Some((existing_digest, existing_exec_id)) = guard.idempotency_index.get(idempotency_key).cloned() {
        if existing_digest != req_digest {
            return deny(
                &mut guard,
                StatusCode::CONFLICT,
                "idempotency_conflict",
                "idempotency_key was already used with a different execution payload",
            );
        }
        if let Some(existing) = guard.executions.get(&existing_exec_id) {
            return Err((StatusCode::OK, Json(execution_to_json(existing, true))));
        }
    }

    let Some(dr) = guard.dry_runs.get(dry_run_id).cloned() else {
        return deny(&mut guard, StatusCode::FORBIDDEN, "dry_run_not_found", "dry_run_id not found");
    };
    let now_check = unix_now_s();
    if now_check.saturating_sub(dr.created_at_s) > DRY_RUN_TTL_SECS {
        return deny(
            &mut guard,
            StatusCode::FORBIDDEN,
            "dry_run_expired",
            "dry_run_id exceeded maximum validity window (1800s)",
        );
    }
    if !dr.passed
        || dr.digest != dry_run_digest
        || dr.logical_target != logical_target
        || dr.action_type != action_type
        || dr.affected_resources != affected
        || dr.blast_radius_limit != blast_limit
    {
        return deny(
            &mut guard,
            StatusCode::FORBIDDEN,
            "dry_run_mismatch",
            "execution payload does not match verified dry-run record",
        );
    }

    let fence =
        crate::executor_persistence::evaluate_provider_commit_fence(action_type, logical_target);
    if !fence.eligible {
        return deny(
            &mut guard,
            StatusCode::FORBIDDEN,
            "provider_commit_fence_ineligible",
            &fence.reason,
        );
    }

    if let Some(error) = entitlement.denial().filter(|_| !is_bounded_readback(action_type)) {
        guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
        eprintln!(
            "executor dispatch denied: reason={error} required_capability={TYPED_MUTATION_CAPABILITY}"
        );
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": error,
                "required_capability": TYPED_MUTATION_CAPABILITY,
                "effect_verified": false,
                "audit_persisted": false,
            })),
        ));
    }

    if !guard.active_locks.insert(String::from(logical_target)) {
        return deny(
            &mut guard,
            StatusCode::CONFLICT,
            "logical_target_locked",
            "logical_target already has an active execution lock",
        );
    }

    let now = unix_now_s();
    guard.seq = guard.seq.saturating_add(1);
    let execution_id = format!("exec-{now}-{}", guard.seq);
    let phase1 = AuditPhaseRecord {
        phase: "phase1_intent_recorded",
        execution_id: execution_id.clone(),
        logical_target: String::from(logical_target),
        action_type: String::from(action_type),
        actor: String::from(executor_id),
        outcome: String::from("safeguards_verified_lock_acquired"),
        recorded_at_s: now,
    };
    let phase2 = AuditPhaseRecord {
        phase: "phase2_dispatch_recorded",
        execution_id: execution_id.clone(),
        logical_target: String::from(logical_target),
        action_type: String::from(action_type),
        actor: String::from(executor_id),
        outcome: String::from(RECORDED_WITHOUT_EFFECT),
        recorded_at_s: now,
    };
    let rec = ExecutionRecord {
        execution_id: execution_id.clone(),
        idempotency_key: String::from(idempotency_key),
        request_digest: req_digest.clone(),
        approval_id: String::from(approval_id),
        approver_id: String::from(approver_id),
        executor_id: String::from(executor_id),
        logical_target: String::from(logical_target),
        action_type: String::from(action_type),
        stop_condition: String::from(stop_condition),
        rollback_plan: String::from(rollback_plan),
        blast_radius_limit: blast_limit,
        affected_resources: affected,
        dry_run_id: String::from(dry_run_id),
        status: String::from(RECORDED_WITHOUT_EFFECT),
        provider_effect_applied: false,
        effect_verified: false,
        created_at_s: now,
        rolled_back_at_s: None,
        audit_phases: vec![phase1, phase2],
    };

    // The lock stays until the effect is verified or the execution is closed.
    if guard.executions.len() >= MAX_RECORDS {
        if let Some(oldest) = guard.executions.keys().next().cloned() {
            guard.executions.remove(&oldest);
        }
    }
    let payload = execution_to_json(&rec, false);
    let intent_json = json!({
        "phase": "phase1_intent_recorded",
        "execution_id": execution_id,
        "idempotency_key": idempotency_key,
        "approval_id": approval_id,
        "approver_id": approver_id,
        "executor_id": executor_id,
        "logical_target": logical_target,
        "action_type": action_type,
        "dry_run_id": dry_run_id,
        "provider_adapter": fence.adapter_id,
        "execution_mode": fence.execution_mode,
        "recorded_at_s": now,
    });
    guard.executions.insert(execution_id.clone(), rec);
    guard
        .idempotency_index
        .insert(String::from(idempotency_key), (req_digest.clone(), execution_id.clone()));
    Ok((
        execution_id,
        String::from(idempotency_key),
        String::from(executor_id),
        String::from(logical_target),
        String::from(action_type),
        req_digest,
        intent_json,
        payload,
        fence.adapter_id,
        fence.execution_mode,
    ))
}

async fn post_execute(
    State(state): State<IsolatedExecutorState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let entitlement = if non_empty_str(&body, "action_type")
        .is_some_and(|action| !is_bounded_readback(action))
    {
        state.typed_mutation_entitlement().await
    } else {
        ProjectionDecision::Unavailable
    };
    let (
        execution_id,
        idempotency_key,
        executor_id,
        logical_target,
        action_type,
        req_digest,
        intent_json,
        mut payload,
        adapter_id,
        execution_mode,
    ) = match evaluate_and_record_execute_sync(&state, &body, entitlement) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let persisted_pg = crate::executor_persistence::persist_execution_2phase_pg(
        state.pg_cfg.as_ref(),
        &execution_id,
        &idempotency_key,
        &intent_json,
        &payload,
    )
    .await;
    let effect_dispatch = if state.dispatch_effect_observations {
        crate::executor_persistence::dispatch_effect_observation_request(
            &execution_id,
            &executor_id,
            &logical_target,
            &action_type,
            &req_digest,
        )
        .await
    } else {
        json!({"dispatched": false, "reason": "test_mode_disabled"})
    };
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(String::from("persisted_pg"), Value::Bool(persisted_pg));
        obj.insert(String::from("provider_adapter"), Value::String(String::from(adapter_id)));
        obj.insert(String::from("execution_mode"), Value::String(String::from(execution_mode)));
        obj.insert(String::from("effect_observation_dispatch"), effect_dispatch);
    }
    (StatusCode::OK, Json(payload))
}

async fn post_rollback(
    State(state): State<IsolatedExecutorState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let Some(execution_id) = non_empty_str(&body, "execution_id") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_execution_id", "message": "execution_id is required"})),
        );
    };
    let requester_id = non_empty_str(&body, "requester_id").unwrap_or("operator");
    let reason = non_empty_str(&body, "reason").unwrap_or("rollback_requested");
    let now = unix_now_s();
    let payload = {
        let mut guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        let Some(target) = guard.executions.get(execution_id).map(|r| r.logical_target.clone()) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error": "execution_not_found", "execution_id": execution_id})),
            );
        };
        let Some(rec) = guard.executions.get_mut(execution_id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error": "execution_not_found", "execution_id": execution_id})),
            );
        };
        if rec.provider_effect_applied {
            return (
                StatusCode::NOT_IMPLEMENTED,
                Json(json!({
                    "error": "rollback_adapter_unavailable",
                    "message": "No provider adapter can restore this target. Restore it manually.",
                    "execution_id": execution_id,
                })),
            );
        }
        rec.status = String::from("closed_without_provider_effect");
        rec.audit_phases.push(AuditPhaseRecord {
            phase: "phase2_closed_without_effect",
            execution_id: rec.execution_id.clone(),
            logical_target: rec.logical_target.clone(),
            action_type: rec.action_type.clone(),
            actor: String::from(requester_id),
            outcome: format!("nothing_to_roll_back:{reason}"),
            recorded_at_s: now,
        });
        let closed = execution_to_json(rec, false);
        guard.active_locks.remove(&target);
        closed
    };
    let _ = crate::executor_persistence::persist_closure_revision_pg(
        state.pg_cfg.as_ref(),
        execution_id,
        2,
        &payload,
    )
    .await;
    (StatusCode::OK, Json(payload))
}

async fn post_verify_effect(
    State(state): State<IsolatedExecutorState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let Some(execution_id) = non_empty_str(&body, "execution_id") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_execution_id", "message": "execution_id is required"})),
        );
    };
    let Some(observer_id) = non_empty_str(&body, "observer_instance_id") else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "missing_observer_instance_id", "message": "independent observer_instance_id is required"})),
        );
    };
    let outcome = non_empty_str(&body, "outcome").unwrap_or("missing");
    let now = unix_now_s();

    let (rev, payload) = {
        let mut guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        let Some((exec_actor, approver_actor)) = guard
            .executions
            .get(execution_id)
            .map(|r| (r.executor_id.clone(), r.approver_id.clone()))
        else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error": "execution_not_found", "execution_id": execution_id})),
            );
        };
        if observer_id.eq_ignore_ascii_case(&exec_actor) {
            guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "self_verification_forbidden",
                    "message": "observer_instance_id MUST be distinct from executor_id (Constitution Principle 8)",
                    "effect_verified": false,
                })),
            );
        }
        if observer_id.eq_ignore_ascii_case(&approver_actor) {
            guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "approver_observer_separation_violation",
                    "message": "observer_instance_id MUST be distinct from approver_id for 3-party identity separation (Constitution Principle 8)",
                    "effect_verified": false,
                })),
            );
        }
        let effect_applied = guard
            .executions
            .get(execution_id)
            .is_some_and(|rec| rec.provider_effect_applied);
        if !effect_applied {
            guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "no_provider_effect_to_verify",
                    "message": "This execution was recorded but did not change the target.",
                    "effect_verified": false,
                })),
            );
        }
        if outcome == "verified" {
            let slo_regressed = body
                .get("slo_regressed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if slo_regressed {
                guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": "effect_verification_slo_regressed",
                        "message": "verified outcome denied when post-action SLO regression is observed",
                        "effect_verified": false,
                    })),
                );
            }
            let max_lag = body
                .get("max_freshness_secs")
                .and_then(Value::as_u64)
                .unwrap_or(300);
            if let Some(lag) = body.get("freshness_lag_secs").and_then(Value::as_u64) {
                if max_lag == 0 || lag > max_lag {
                    guard.denied_audit_count = guard.denied_audit_count.saturating_add(1);
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({
                            "error": "effect_verification_stale_evidence",
                            "message": "verified outcome denied when observation freshness exceeds SLA",
                            "effect_verified": false,
                        })),
                    );
                }
            }
        }
        let target = guard
            .executions
            .get(execution_id)
            .map(|r| r.logical_target.clone())
            .unwrap_or_default();
        let Some(rec) = guard.executions.get_mut(execution_id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error": "execution_not_found", "execution_id": execution_id})),
            );
        };
        let rev = match outcome {
            "verified" => {
                rec.effect_verified = true;
                rec.status = String::from("effect_verified");
                rec.audit_phases.push(AuditPhaseRecord {
                    phase: "phase2_effect_verified",
                    execution_id: rec.execution_id.clone(),
                    logical_target: rec.logical_target.clone(),
                    action_type: rec.action_type.clone(),
                    actor: String::from(observer_id),
                    outcome: String::from("independent_effect_verified"),
                    recorded_at_s: now,
                });
                2_i32
            }
            "failed" => {
                rec.effect_verified = false;
                rec.status = String::from("effect_failed_rollback_required");
                rec.audit_phases.push(AuditPhaseRecord {
                    phase: "phase2_effect_failed",
                    execution_id: rec.execution_id.clone(),
                    logical_target: rec.logical_target.clone(),
                    action_type: rec.action_type.clone(),
                    actor: String::from(observer_id),
                    outcome: String::from("effect_failed_rollback_required"),
                    recorded_at_s: now,
                });
                3_i32
            }
            other => {
                rec.effect_verified = false;
                rec.status = format!("unknown_hold:{other}");
                rec.audit_phases.push(AuditPhaseRecord {
                    phase: "phase2_effect_hold",
                    execution_id: rec.execution_id.clone(),
                    logical_target: rec.logical_target.clone(),
                    action_type: rec.action_type.clone(),
                    actor: String::from(observer_id),
                    outcome: format!("effect_unverified:{other}"),
                    recorded_at_s: now,
                });
                2_i32
            }
        };
        let payload = execution_to_json(rec, false);
        // A failed effect keeps the lock, because the target still needs a rollback.
        if outcome == "verified" {
            guard.active_locks.remove(&target);
        }
        (rev, payload)
    };
    let _ = crate::executor_persistence::persist_closure_revision_pg(
        state.pg_cfg.as_ref(),
        execution_id,
        rev,
        &payload,
    )
    .await;
    (StatusCode::OK, Json(payload))
}

async fn get_execution(
    State(state): State<IsolatedExecutorState>,
    Path(execution_id): Path<String>,
) -> (StatusCode, Json<Value>) {
    {
        let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rec) = guard.executions.get(&execution_id) {
            return (StatusCode::OK, Json(execution_to_json(rec, false)));
        }
    }
    if let Some(persisted) =
        crate::executor_persistence::load_persisted_execution_pg(state.pg_cfg.as_ref(), &execution_id)
            .await
    {
        return (StatusCode::OK, Json(persisted));
    }
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": "execution_not_found", "execution_id": execution_id})),
    )
}

pub fn build_isolated_executor_routes(state: IsolatedExecutorState) -> Router {
    Router::new()
        .route("/internal/executor/capabilities", get(get_capabilities))
        .route("/internal/executor/dry-run", post(post_dry_run))
        .route("/internal/executor/execute", post(post_execute))
        .route("/internal/executor/verify-effect", post(post_verify_effect))
        .route("/internal/executor/rollback", post(post_rollback))
        .route("/internal/executor/executions/{execution_id}", get(get_execution))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn licensed_fixture() -> IsolatedExecutorState {
        IsolatedExecutorState {
            entitlement_fixture: Some(ProjectionDecision::AllowedUntil(
                Instant::now() + Duration::from_secs(60),
            )),
            ..IsolatedExecutorState::new()
        }
    }

    #[tokio::test]
    async fn dispatch_requires_current_core_entitlement_without_blocking_dry_run() {
        let state = IsolatedExecutorState::new();
        let mut action = json!({
            "logical_target": "example-group/example-pod",
            "action_type": "aks.pod.restart",
            "stop_condition": "latency regression",
            "rollback_plan": "restore previous revision",
            "affected_resources": 1,
            "blast_radius_limit": 1,
        });
        let (status, Json(dry_run)) = post_dry_run(State(state.clone()), Json(action.clone())).await;
        assert_eq!(status, StatusCode::OK);
        for (key, value) in [
            ("approval_id", json!("example-approval")),
            ("approver_id", json!("approver@example.com")),
            ("executor_id", json!("thor-example")),
            ("rollback_tested", json!(true)),
            ("dry_run_id", dry_run["dry_run_id"].clone()),
            ("dry_run_digest", dry_run["dry_run_digest"].clone()),
            ("idempotency_key", json!("example-mutation")),
            ("entitlement", json!("none")),
        ] {
            action[key] = value;
        }

        for (fixture, reason) in [
            (None, "typed_mutation_entitlement_unavailable"),
            (
                Some(ProjectionDecision::Withheld),
                "typed_mutation_entitlement_required",
            ),
            (
                Some(ProjectionDecision::AllowedUntil(Instant::now())),
                "typed_mutation_entitlement_required",
            ),
        ] {
            let blocked = IsolatedExecutorState {
                entitlement_fixture: fixture,
                ..state.clone()
            };
            let (status, Json(denial)) = post_execute(State(blocked), Json(action.clone())).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(denial["error"], reason);
            assert_eq!(denial["required_capability"], "operations.typed-mutation");
        }
        {
            let store = state.store.lock().unwrap_or_else(|e| e.into_inner());
            assert!(store.executions.is_empty());
            assert!(store.active_locks.is_empty());
            assert!(store.idempotency_index.is_empty());
            assert_eq!(store.denied_audit_count, 3);
        }

        let licensed = IsolatedExecutorState {
            store: state.store.clone(),
            ..licensed_fixture()
        };
        let mut unapproved = action.clone();
        unapproved["approval_id"] = Value::Null;
        let (status, Json(denial)) = post_execute(State(licensed.clone()), Json(unapproved)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(denial["error"], "missing_approval_id");

        let (status, Json(execution)) = post_execute(State(licensed), Json(action.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(execution["effect_verified"], false);
        let (status, Json(replay)) = post_execute(State(state.clone()), Json(action.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["execution_id"], execution["execution_id"]);

        action["action_type"] = json!("AZURE.VM.READBACK_CHECK");
        action["logical_target"] = json!("example-group/example-vm");
        action["idempotency_key"] = json!("example-readback");
        let (status, Json(dry_run)) = post_dry_run(State(state.clone()), Json(action.clone())).await;
        assert_eq!(status, StatusCode::OK);
        action["dry_run_id"] = dry_run["dry_run_id"].clone();
        action["dry_run_digest"] = dry_run["dry_run_digest"].clone();
        let (status, Json(readback)) = post_execute(State(state), Json(action)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(readback["execution_mode"], "shadow_bounded_readback");
    }

    #[tokio::test]
    async fn isolated_executor_enforces_all_seven_safeguards() {
        let state = licensed_fixture();

        // 1. Blast-radius exceeded dry-run fails closed.
        let (st_dr_bad, _) = post_dry_run(
            State(state.clone()),
            Json(json!({
                "logical_target": "rg-prod/app-01",
                "action_type": "aks.pod.restart",
                "stop_condition": "error_rate > 2%",
                "rollback_plan": "restore previous replicaset",
                "affected_resources": 5,
                "blast_radius_limit": 2
            })),
        )
        .await;
        assert_eq!(st_dr_bad, StatusCode::FORBIDDEN);

        // 2. Valid dry-run succeeds and issues deterministic digest.
        let (st_dr, Json(dr_body)) = post_dry_run(
            State(state.clone()),
            Json(json!({
                "logical_target": "rg-prod/app-01",
                "action_type": "aks.pod.restart",
                "stop_condition": "error_rate > 2%",
                "rollback_plan": "restore previous replicaset",
                "affected_resources": 1,
                "blast_radius_limit": 2
            })),
        )
        .await;
        assert_eq!(st_dr, StatusCode::OK);
        let dry_run_id = dr_body["dry_run_id"].as_str().expect("dry_run_id").to_string();
        let dry_run_digest = dr_body["dry_run_digest"].as_str().expect("digest").to_string();

        // 3. Same approver and executor violates identity separation.
        let (st_same_id, Json(same_body)) = post_execute(
            State(state.clone()),
            Json(json!({
                "approval_id": "appr-1",
                "approver_id": "alice@contoso.com",
                "executor_id": "alice@contoso.com",
                "logical_target": "rg-prod/app-01",
                "action_type": "aks.pod.restart",
                "stop_condition": "error_rate > 2%",
                "rollback_plan": "restore previous replicaset",
                "rollback_tested": true,
                "affected_resources": 1,
                "blast_radius_limit": 2,
                "dry_run_id": dry_run_id,
                "dry_run_digest": dry_run_digest,
                "idempotency_key": "idem-001"
            })),
        )
        .await;
        assert_eq!(st_same_id, StatusCode::FORBIDDEN);
        assert_eq!(same_body["error"], "identity_separation_violated");

        // 4. All 7 safeguards satisfied -> 200 awaiting independent verification + 2-phase audit.
        let valid_payload = json!({
            "approval_id": "appr-1",
            "approver_id": "alice@contoso.com",
            "executor_id": "thor-executor-sa",
            "logical_target": "rg-prod/app-01",
            "action_type": "aks.pod.restart",
            "stop_condition": "error_rate > 2%",
            "rollback_plan": "restore previous replicaset",
            "rollback_tested": true,
            "affected_resources": 1,
            "blast_radius_limit": 2,
            "dry_run_id": dry_run_id,
            "dry_run_digest": dry_run_digest,
            "idempotency_key": "idem-001"
        });
        let (st_ok, Json(exec_body)) = post_execute(State(state.clone()), Json(valid_payload.clone())).await;
        assert_eq!(st_ok, StatusCode::OK);
        assert_eq!(exec_body["effect_verified"], false);
        assert_eq!(exec_body["replayed"], false);
        assert_eq!(exec_body["two_phase_audit"].as_array().map(Vec::len), Some(2));
        let exec_id = exec_body["execution_id"].as_str().expect("exec_id").to_string();

        // 5. Idempotent replay returns same execution; conflicting payload returns 409.
        let (st_rep, Json(rep_body)) = post_execute(State(state.clone()), Json(valid_payload)).await;
        assert_eq!(st_rep, StatusCode::OK);
        assert_eq!(rep_body["replayed"], true);
        assert_eq!(rep_body["execution_id"], exec_id);

        // 6. Active logical_target lock blocks a concurrent distinct execution on same target.
        let (st_lock, Json(lock_body)) = post_execute(
            State(state.clone()),
            Json(json!({
                "approval_id": "appr-2",
                "approver_id": "alice@contoso.com",
                "executor_id": "thor-executor-sa",
                "logical_target": "rg-prod/app-01",
                "action_type": "aks.pod.restart",
                "stop_condition": "error_rate > 2%",
                "rollback_plan": "restore previous replicaset",
                "rollback_tested": true,
                "affected_resources": 1,
                "blast_radius_limit": 2,
                "dry_run_id": dry_run_id,
                "dry_run_digest": dry_run_digest,
                "idempotency_key": "idem-002"
            })),
        )
        .await;
        assert_eq!(st_lock, StatusCode::CONFLICT);
        assert_eq!(lock_body["error"], "logical_target_locked");

        // 7. Rollback releases target lock and appends rollback audit phase.
        let (st_rb, Json(rb_body)) = post_rollback(
            State(state.clone()),
            Json(json!({"execution_id": exec_id, "requester_id": "alice@contoso.com", "reason": "slo_guard_tripped"})),
        )
        .await;
        assert_eq!(st_rb, StatusCode::OK);
        assert_eq!(rb_body["status"], "closed_without_provider_effect");
        assert_eq!(rb_body["rolled_back_at_s"], Value::Null);
        assert_eq!(rb_body["two_phase_audit"].as_array().map(Vec::len), Some(3));
    }

    #[tokio::test]
    async fn isolated_executor_enforces_a3e_standing_envelope_and_advertises_security_actions() {
        let state = licensed_fixture();
        let (st_cap, Json(cap)) = get_capabilities(State(state.clone())).await;
        assert_eq!(st_cap, StatusCode::OK);
        let actions = cap["direct_api_security_actions"]
            .as_array()
            .expect("direct_api_security_actions array");
        assert_eq!(actions.len(), DIRECT_API_SECURITY_ACTIONS.len());

        let (st_dr, Json(dr)) = post_dry_run(
            State(state.clone()),
            Json(json!({
                "logical_target": "entra/user-compromised-01",
                "action_type": "remediate.revoke-entra-sessions",
                "stop_condition": "slo_burn > 2%",
                "rollback_plan": "reissue_session",
                "affected_resources": 1,
                "blast_radius_limit": 5
            })),
        )
        .await;
        assert_eq!(st_dr, StatusCode::OK);
        let dry_run_id = dr["dry_run_id"].as_str().expect("dry_run_id").to_string();
        let dry_run_digest = dr["dry_run_digest"].as_str().expect("dry_run_digest").to_string();
        let future_exp = unix_now_s().saturating_add(3600);

        let (st_irrev, Json(irrev_body)) = post_execute(
            State(state.clone()),
            Json(json!({
                "approval_id": "a3e-standing-01",
                "approver_id": "owner-human-01",
                "executor_id": "thor-sp-01",
                "logical_target": "entra/user-compromised-01",
                "action_type": "remediate.revoke-entra-sessions",
                "autonomy_class": "autonomy.a3_e",
                "irreversible": true,
                "standing_envelope_expires_at_s": future_exp,
                "distinct_approvers": 2,
                "precedent_or_drill_verified": true,
                "stop_condition": "slo_burn > 2%",
                "rollback_plan": "reissue_session",
                "rollback_tested": true,
                "affected_resources": 1,
                "blast_radius_limit": 5,
                "dry_run_id": dry_run_id,
                "dry_run_digest": dry_run_digest,
                "idempotency_key": "idem-a3e-irrev"
            })),
        )
        .await;
        assert_eq!(st_irrev, StatusCode::FORBIDDEN);
        assert_eq!(irrev_body["error"], "irreversible_requires_a3_h");

        let (st_ok, Json(ok_body)) = post_execute(
            State(state),
            Json(json!({
                "approval_id": "a3e-standing-01",
                "approver_id": "owner-human-01",
                "executor_id": "thor-sp-01",
                "logical_target": "entra/user-compromised-01",
                "action_type": "remediate.revoke-entra-sessions",
                "autonomy_class": "autonomy.a3_e",
                "irreversible": false,
                "standing_envelope_expires_at_s": future_exp,
                "distinct_approvers": 2,
                "precedent_or_drill_verified": true,
                "stop_condition": "slo_burn > 2%",
                "rollback_plan": "reissue_session",
                "rollback_tested": true,
                "affected_resources": 1,
                "blast_radius_limit": 5,
                "dry_run_id": dry_run_id,
                "dry_run_digest": dry_run_digest,
                "idempotency_key": "idem-a3e-ok"
            })),
        )
        .await;
        assert_eq!(st_ok, StatusCode::OK);
        assert_eq!(ok_body["effect_verified"], false);

        // Verify all 18 security actions pass the provider commit fence.
        for act in DIRECT_API_SECURITY_ACTIONS
            .iter()
            .chain(GOVERNED_SECURITY_TOOL_ACTIONS.iter())
        {
            let fence = crate::executor_persistence::evaluate_provider_commit_fence(
                act,
                "sub-01/rg-prod/target-01",
            );
            assert!(fence.eligible, "expected commit fence eligibility for {act}");
        }

        // Verify server-side A3-E allowlist blocks non-allowlisted actions even when caller sends irreversible=false.
        let state_block = licensed_fixture();
        let (st_dr2, Json(dr2)) = post_dry_run(
            State(state_block.clone()),
            Json(json!({
                "logical_target": "sub-01/rg-prod/ai-gateway-01",
                "action_type": "remediate.enforce-ai-mcp-guardrail",
                "stop_condition": "slo_burn > 2%",
                "rollback_plan": "restore_prior_gateway_policy",
                "affected_resources": 1,
                "blast_radius_limit": 5
            })),
        )
        .await;
        assert_eq!(st_dr2, StatusCode::OK);
        let (st_non_a3e, Json(non_a3e_body)) = post_execute(
            State(state_block),
            Json(json!({
                "approval_id": "a3e-standing-bypass-attempt",
                "approver_id": "owner-human-01",
                "executor_id": "thor-sp-01",
                "logical_target": "sub-01/rg-prod/ai-gateway-01",
                "action_type": "remediate.enforce-ai-mcp-guardrail",
                "autonomy_class": "autonomy.a3_e",
                "irreversible": false,
                "standing_envelope_expires_at_s": future_exp,
                "distinct_approvers": 2,
                "precedent_or_drill_verified": true,
                "stop_condition": "slo_burn > 2%",
                "rollback_plan": "restore_prior_gateway_policy",
                "rollback_tested": true,
                "affected_resources": 1,
                "blast_radius_limit": 5,
                "dry_run_id": dr2["dry_run_id"].as_str().expect("dr2 id"),
                "dry_run_digest": dr2["dry_run_digest"].as_str().expect("dr2 digest"),
                "idempotency_key": "idem-a3e-non-eligible"
            })),
        )
        .await;
        assert_eq!(st_non_a3e, StatusCode::FORBIDDEN);
        assert_eq!(non_a3e_body["error"], "action_not_a3_e_eligible");
    }

    #[tokio::test]
    async fn isolated_executor_enforces_three_party_effect_verification_and_freshness() {
        let state = licensed_fixture();
        let future_exp = unix_now_s() + 3600;
        let (st_dr, Json(dr)) = post_dry_run(
            State(state.clone()),
            Json(json!({
                "logical_target": "sub-01/rg-sec/oauth-app-99",
                "action_type": "remediate.revoke-oauth-consent",
                "stop_condition": "slo_burn > 1%",
                "rollback_plan": "restore_app_grant",
                "affected_resources": 1,
                "blast_radius_limit": 5
            })),
        )
        .await;
        assert_eq!(st_dr, StatusCode::OK);
        let (st_ex, Json(ex)) = post_execute(
            State(state.clone()),
            Json(json!({
                "approval_id": "appr-3party-01",
                "approver_id": "human-approver-01",
                "executor_id": "thor-sp-01",
                "logical_target": "sub-01/rg-sec/oauth-app-99",
                "action_type": "remediate.revoke-oauth-consent",
                "autonomy_class": "autonomy.a3_e",
                "irreversible": false,
                "standing_envelope_expires_at_s": future_exp,
                "distinct_approvers": 2,
                "precedent_or_drill_verified": true,
                "stop_condition": "slo_burn > 1%",
                "rollback_plan": "restore_app_grant",
                "rollback_tested": true,
                "affected_resources": 1,
                "blast_radius_limit": 5,
                "dry_run_id": dr["dry_run_id"].as_str().expect("dr id"),
                "dry_run_digest": dr["dry_run_digest"].as_str().expect("dr digest"),
                "idempotency_key": "idem-3party-01"
            })),
        )
        .await;
        assert_eq!(st_ex, StatusCode::OK);
        assert_eq!(ex["dispatch_is_not_effect_success"], true);
        assert_eq!(ex["expected_independent_observer"], "Heimdall");
        let exec_id = ex["execution_id"].as_str().expect("exec id");

        // An execution that changed nothing can never be reported as verified.
        assert_eq!(ex["provider_effect_applied"], false);
        let (st_none, Json(none_body)) = post_verify_effect(
            State(state.clone()),
            Json(json!({
                "execution_id": exec_id,
                "observer_instance_id": "heimdall-obs-01",
                "outcome": "verified"
            })),
        )
        .await;
        assert_eq!(st_none, StatusCode::CONFLICT);
        assert_eq!(none_body["error"], "no_provider_effect_to_verify");
        state
            .store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .executions
            .get_mut(exec_id)
            .expect("recorded execution")
            .provider_effect_applied = true;

        let (st_appr, Json(appr_body)) = post_verify_effect(
            State(state.clone()),
            Json(json!({
                "execution_id": exec_id,
                "observer_instance_id": "human-approver-01",
                "outcome": "verified"
            })),
        )
        .await;
        assert_eq!(st_appr, StatusCode::FORBIDDEN);
        assert_eq!(appr_body["error"], "approver_observer_separation_violation");

        let (st_stale, Json(stale_body)) = post_verify_effect(
            State(state.clone()),
            Json(json!({
                "execution_id": exec_id,
                "observer_instance_id": "heimdall-obs-01",
                "outcome": "verified",
                "freshness_lag_secs": 900,
                "max_freshness_secs": 300
            })),
        )
        .await;
        assert_eq!(st_stale, StatusCode::FORBIDDEN);
        assert_eq!(stale_body["error"], "effect_verification_stale_evidence");

        let (st_slo, Json(slo_body)) = post_verify_effect(
            State(state.clone()),
            Json(json!({
                "execution_id": exec_id,
                "observer_instance_id": "heimdall-obs-01",
                "outcome": "verified",
                "slo_regressed": true
            })),
        )
        .await;
        assert_eq!(st_slo, StatusCode::FORBIDDEN);
        assert_eq!(slo_body["error"], "effect_verification_slo_regressed");

        let (st_ok, Json(ok_body)) = post_verify_effect(
            State(state),
            Json(json!({
                "execution_id": exec_id,
                "observer_instance_id": "heimdall-obs-01",
                "outcome": "verified",
                "freshness_lag_secs": 15,
                "max_freshness_secs": 300,
                "slo_regressed": false
            })),
        )
        .await;
        assert_eq!(st_ok, StatusCode::OK);
        assert_eq!(ok_body["effect_verified"], true);
    }
}
