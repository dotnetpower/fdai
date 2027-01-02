// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Isolated Execution Boundary (Thor, Constitution Principles 7 & 8).
//!
//! The executor is the only service that may change a customer resource. It checks the seven
//! safeguards itself: approvals, effects, and rollback orders count only when the responsible
//! agent published them, not because the caller says so. An action without a provider adapter is
//! refused. One that does not fit the resource is recorded and never reported as done.
//!
//! When a change must stop and how much it may affect come from the action catalog that Core
//! stores. That an undo works must have been observed. A refused request is a part of the audit.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_agents::change::{self, Change, APPROVAL_LASTS_S, EXECUTABLE_ACTIONS, RESTARTED};
use fdai_agents::judge::can_roll_back;
use fdai_agents::python_task::PythonTask;
use fdai_agents::safeguard::{
    ImpactScope, StopCondition, DRILL_ACTION as DRILL, UNDO_NOT_TESTED, UNDO_PROOF_LASTS_S,
    VALUE_CHANGED,
};
use fdai_agents::workload::home;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use fdai_contracts::arm_scope::arm_scope;
use fdai_contracts::digest::{canonical_json_string, now_unix_secs, sha256_hex_raw};
use fdai_http_runtime::axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::execution_entitlement::{self, ProjectionDecision, TYPED_MUTATION_CAPABILITY};
use crate::provider::{Azure, ProviderError, Seen, Work};
use crate::store::{Reserved, Store};

const DRY_RUN_TTL_SECS: u64 = 1800;
/// After this time the independent observer decides whether Azure made the change.
const MAX_WORK_SECS: u64 = 1800;
/// Azure may accept a request and give up on it later, for example until a backup is done.
const SEND_AGAIN_SECS: u64 = 60;
const DISPATCHING: &str = "dispatching";
const RESTORING: &str = "restoring";
const RECORDED_WITHOUT_EFFECT: &str = "recorded_without_provider_effect";
const AWAITING_VERIFICATION: &str = "effect_awaiting_verification";
const REFUSED: &str = "refused_by_provider";
const TASK_FAILED: &str = "task_failed";
const RESTORE_FAILED: &str = "restore_failed";

const BOUNDED_READBACK_ACTIONS: &[&str] = &[
    "azure.vm.readback_check",
    "shadow.reconcile.probe",
    "policy.remediate.shadow",
    "inspect_security_posture_delta_and_reconcile_policy",
];

fn listed(actions: &[&str], action: &str) -> bool {
    actions.iter().any(|known| known.eq_ignore_ascii_case(action))
}

fn is_bounded_readback(action: &str) -> bool {
    listed(BOUNDED_READBACK_ACTIONS, action)
}

/// Whether this build can perform the action on some resource type. Any other name is refused, so
/// nobody takes a record without an effect for a change.
fn has_adapter(action: &str) -> bool {
    EXECUTABLE_ACTIONS.contains(&action)
}

fn is_reviewed(action: &str) -> bool {
    is_bounded_readback(action) || has_adapter(action)
}

fn execution_mode(action: &str) -> &'static str {
    if is_bounded_readback(action) {
        "shadow_bounded_readback"
    } else {
        "controlled_remediation_dispatch"
    }
}

#[derive(Clone)]
pub struct IsolatedExecutorState {
    store: Arc<Store>,
    azure: Arc<Azure>,
    denied: Arc<AtomicU64>,
    #[cfg(test)]
    entitlement_fixture: Option<ProjectionDecision>,
}

impl IsolatedExecutorState {
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            store: Arc::new(Store::from_env()),
            azure: Arc::new(Azure::new()),
            denied: Arc::default(),
            #[cfg(test)]
            entitlement_fixture: None,
        }
    }

    async fn typed_mutation_entitlement(&self) -> ProjectionDecision {
        #[cfg(test)]
        if let Some(decision) = self.entitlement_fixture {
            return decision;
        }
        execution_entitlement::read(self.store.database()).await
    }
}

type Answer = (StatusCode, Json<Value>);

/// A request that this service does not carry out.
struct Denied {
    status: StatusCode,
    body: Value,
}

fn deny(status: StatusCode, code: &str, message: &str) -> Denied {
    Denied { status, body: json!({"error": code, "message": message, "effect_verified": false}) }
}

fn bad_request(code: &str, message: &str) -> Denied {
    deny(StatusCode::BAD_REQUEST, code, message)
}

fn forbidden(code: &str, message: &str) -> Denied {
    deny(StatusCode::FORBIDDEN, code, message)
}

/// Without the store there is no lock, no audit, and no protection against a repeated change.
fn store_failed(error: String) -> Denied {
    eprintln!("[executor] store unavailable: {error:?}");
    deny(
        StatusCode::SERVICE_UNAVAILABLE,
        "execution_store_unavailable",
        "The execution could not be recorded. Send the same request again.",
    )
}

fn provider_failed(error: ProviderError) -> Denied {
    match error {
        ProviderError::Refused(reason) => forbidden("provider_refused", &reason),
        ProviderError::Unknown(reason) => {
            deny(StatusCode::BAD_GATEWAY, "provider_state_unknown", &reason)
        }
    }
}

/// Turns the outcome into an answer, and records a refusal before the caller sees it.
async fn conclude(
    state: &IsolatedExecutorState,
    operation: &str,
    body: &Value,
    outcome: Result<Value, Denied>,
) -> Answer {
    let outcome = match outcome {
        Err(denied) if denied.status.is_client_error() => {
            let cut = |value: &Value| {
                value.as_str().map(|text| text.chars().take(500).collect::<String>())
            };
            let mut record = json!({
                "kind": "refusal", "operation": operation, "status": "refused",
                "error": denied.body["error"], "message": cut(&denied.body["message"]),
                "provider_effect_applied": false,
            });
            for name in [
                "logical_target", "action_type", "execution_id", "approval_id", "approver_id",
                "executor_id", "idempotency_key",
            ] {
                record[name] = json!(cut(&body[name]));
            }
            for name in ["affected_resources", "blast_radius_limit"] {
                record[name] = json!(body[name].as_u64());
            }
            match state.store.save_refusal(&record, now_unix_secs() / 86_400).await {
                Ok(()) => Err(denied),
                // The change does not happen either way. The caller asks again later.
                Err(error) => Err(store_failed(error)),
            }
        }
        outcome => outcome,
    };
    answer(state, outcome)
}

fn answer(state: &IsolatedExecutorState, outcome: Result<Value, Denied>) -> Answer {
    match outcome {
        // Azure still works on it. The same request asks again.
        Ok(body) if body["status"] == DISPATCHING || body["status"] == RESTORING => {
            (StatusCode::ACCEPTED, Json(body))
        }
        Ok(body) => (StatusCode::OK, Json(body)),
        Err(denied) => {
            if denied.status.is_client_error() {
                state.denied.fetch_add(1, Ordering::Relaxed);
            }
            (denied.status, Json(denied.body))
        }
    }
}

fn field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body[key].as_str().map(str::trim).filter(|text| !text.is_empty())
}

/// The parts of a request that the dry run and the execution must agree on.
struct Plan<'a> {
    target: &'a str,
    action: &'a str,
    affected: u64,
    limit: u64,
    stop: StopCondition,
    digest: String,
}

/// Names what a request asks for. A request of an older version has the same digest as before, so
/// its execution is found again.
fn digest_of(body: &Value) -> String {
    let affected = body["affected_resources"].as_u64().unwrap_or(1);
    let limit = body["blast_radius_limit"].as_u64().unwrap_or(0);
    let text = |key: &str| field(body, key).unwrap_or("");
    let stop = match &body["stop_condition"] {
        Value::String(stop) => json!(stop.trim()),
        stop => stop.clone(),
    };
    let parts = json!([
        text("logical_target"), text("action_type"), affected, limit, stop, text("rollback_plan"),
        body["parameters"],
    ]);
    sha256_hex_raw(parts.to_string().as_bytes())
}

/// Names what the dry run found out. Var publishes it with the approval, so an approval counts
/// only for the change and the current value that the person saw.
fn evidence_digest(plan: &Plan<'_>, expected: &Value) -> String {
    sha256_hex_raw(canonical_json_string(&json!([plan.digest, expected])).as_bytes())
}

impl<'a> Plan<'a> {
    fn read(body: &'a Value) -> Result<Self, Denied> {
        let need = |key: &str, code: &str| {
            field(body, key).ok_or_else(|| bad_request(code, &format!("{key} is required")))
        };
        let target = need("logical_target", "missing_logical_target")?;
        let action = need("action_type", "missing_action_type")?;
        if body["stop_condition"].is_null() {
            return Err(bad_request("missing_stop_condition", "stop_condition is required"));
        }
        let stop = StopCondition::parse(&body["stop_condition"])
            .map_err(|code| forbidden(code, "This service cannot evaluate this stop condition."))?;
        need("rollback_plan", "missing_rollback_plan")?;
        let count = |key: &str, code: &str| {
            body[key].as_u64().ok_or_else(|| bad_request(code, &format!("{key} is required")))
        };
        let affected = count("affected_resources", "missing_affected_resources")?;
        let limit = count("blast_radius_limit", "missing_blast_radius_limit")?;
        if limit == 0 || affected == 0 || affected > limit {
            return Err(forbidden(
                "blast_radius_exceeded",
                "affected_resources exceeds blast_radius_limit",
            ));
        }
        if !is_reviewed(action) {
            return Err(forbidden(
                "provider_commit_fence_ineligible",
                "action_type is not in the reviewed provider commit-fence registry",
            ));
        }
        Ok(Self { target, action, affected, limit, stop, digest: digest_of(body) })
    }

    /// The caller can neither weaken nor invent a limit: the catalog must declare the same ones.
    async fn check_catalog(&self, state: &IsolatedExecutorState) -> Result<(), Denied> {
        if !has_adapter(self.action) {
            return Ok(());
        }
        let entry = state.store.action_type(self.action).await.map_err(store_failed)?;
        let entry = entry.ok_or_else(|| {
            forbidden("action_type_not_in_the_catalog", "Core stored no such action type.")
        })?;
        let cannot = |code: &str| forbidden(code, "The catalog sets no usable limit for this action.");
        let declared = StopCondition::from_catalog(&entry).map_err(cannot)?;
        if self.stop != declared {
            return Err(forbidden(
                "stop_condition_differs_from_the_catalog",
                "The stop condition is not the one that the catalog declares.",
            ));
        }
        if !ImpactScope::from_catalog(&entry).map_err(cannot)?.allows_limit(self.limit) {
            return Err(forbidden(
                "blast_radius_limit_differs_from_the_catalog",
                "blast_radius_limit is larger than the catalog allows.",
            ));
        }
        Ok(())
    }

    /// Finds the real resource behind the neutral id in the inventory, never in the request.
    async fn change(&self, state: &IsolatedExecutorState, body: &Value) -> Result<Option<Target>, Denied> {
        let change = change::plan(self.action, self.target, &body["parameters"])
            .map_err(|code| bad_request(code, "The parameters do not fit this action."))?;
        let Some(change) = change else {
            return Ok(None);
        };
        let subscription = state.store.subscription_of(self.target).await.map_err(store_failed)?;
        let scope = subscription
            .and_then(|subscription| arm_scope(self.target, &subscription))
            .ok_or_else(|| forbidden("target_not_in_inventory", "The inventory has no such resource."))?;
        // A rehearsal and a drill may disturb only what its owner released for that.
        let on_purpose = self.action == DRILL || body["rehearsal"] == true;
        if on_purpose && !state.azure.allows_drills(home(&scope)).await.map_err(provider_failed)? {
            return Err(forbidden(
                "drill_not_allowed_on_this_resource",
                "Set the tag fdai-drill to allowed on a resource that may take part in drills.",
            ));
        }
        if let Change::Task { artifact, .. } = &change {
            stored_task(state, artifact).await?;
            state.azure.task_machine(&scope).await.map_err(provider_failed)?;
        }
        Ok(Some(Target { scope, change }))
    }
}

async fn stored_task(state: &IsolatedExecutorState, artifact: &str) -> Result<PythonTask, Denied> {
    state.store.python_task(artifact).await.map_err(store_failed)?.ok_or_else(|| {
        forbidden("task_not_stored_or_changed", "No stored task has this content.")
    })
}

/// One change on one Azure resource.
struct Target {
    scope: String,
    change: Change,
}

impl Target {
    fn from_record(record: &Value) -> Option<Self> {
        let scope = record["change"]["scope"].as_str()?.to_string();
        let field = |name: &str| record[name].as_str().unwrap_or("");
        let parameters = &record["change"]["parameters"];
        let change = change::plan(field("action_type"), field("logical_target"), parameters).ok()??;
        Some(Self { scope, change })
    }
}

async fn get_capabilities(State(state): State<IsolatedExecutorState>) -> Answer {
    let body = json!({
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
            "a3_e_standing_emergency_envelope_fail_closed",
            "limits_from_the_catalog",
            "approval_bound_to_the_dry_run",
            "durable_refusal_audit"
        ],
        "provider_adapters": EXECUTABLE_ACTIONS,
        "store": if state.store.database().is_some() { "postgres" } else { "unavailable" },
        "denied_audit_count": state.denied.load(Ordering::Relaxed),
    });
    (StatusCode::OK, Json(body))
}

/// What Azure allows this service on one resource or resource group. It changes nothing, so it needs no
/// safeguard and leaves no audit record. The place comes from the inventory, never from the request.
async fn post_permissions(State(state): State<IsolatedExecutorState>, Json(body): Json<Value>) -> Answer {
    let read = async {
        let target = field(&body, "logical_target")
            .ok_or_else(|| bad_request("missing_logical_target", "logical_target is required"))?;
        let subscription = state.store.subscription_of(target).await.map_err(store_failed)?;
        let scope = subscription
            .and_then(|subscription| arm_scope(target, &subscription))
            .ok_or_else(|| forbidden("target_not_in_inventory", "The inventory has no such resource."))?;
        // A role can hold for one namespace of a cluster, and no role is smaller than that.
        let scope = scope.split_once("/deployments/").map_or(scope.as_str(), |(namespace, _)| namespace);
        state.azure.own_permissions(scope).await.map_err(provider_failed)
    };
    let outcome = read.await;
    answer(&state, outcome)
}

async fn post_dry_run(State(state): State<IsolatedExecutorState>, Json(body): Json<Value>) -> Answer {
    let outcome = dry_run(&state, &body).await;
    conclude(&state, "dry-run", &body, outcome).await
}

async fn dry_run(state: &IsolatedExecutorState, body: &Value) -> Result<Value, Denied> {
    let plan = Plan::read(body)?;
    plan.check_catalog(state).await?;
    // An action with an adapter reads the real resource and says what it would change.
    let mut problem = None;
    let expected = match plan.change(state, body).await? {
        Some(target) => {
            let seen = state.azure.read(&target.scope, &target.change).await.map_err(provider_failed)?;
            let goal = target.change.goal(&seen.value).unwrap_or_else(|code| {
                problem = Some(code);
                None
            });
            if goal.is_some() {
                problem = state.azure.harm(&target.scope, &target.change).await.map_err(provider_failed)?;
            }
            json!({
                "would_change": goal.is_some(), "subject": target.change.subject(),
                "value_before": seen.value, "value_after": goal,
            })
        }
        None => Value::Null,
    };
    let now = now_unix_secs();
    let seed = format!("{}|{now}|{expected}", plan.digest);
    let id = format!("dr-{now}-{}", &sha256_hex_raw(seed.as_bytes())[..16]);
    let record = json!({
        "dry_run_id": id,
        "dry_run_digest": plan.digest,
        "logical_target": plan.target,
        "action_type": plan.action,
        "affected_resources": plan.affected,
        "blast_radius_limit": plan.limit,
        "simulated": !expected.is_null(),
        "evidence_digest": evidence_digest(&plan, &expected),
        "expected_change": expected,
        "execution_mode": execution_mode(plan.action),
        "passed": problem.is_none(),
        "error": problem,
        "created_at_s": now,
    });
    state.store.save_dry_run(&id, &record).await.map_err(store_failed)?;
    Ok(record)
}

async fn post_execute(State(state): State<IsolatedExecutorState>, Json(body): Json<Value>) -> Answer {
    let outcome = execute(&state, &body).await;
    conclude(&state, "execute", &body, outcome).await
}

async fn execute(state: &IsolatedExecutorState, body: &Value) -> Result<Value, Denied> {
    let need = |key: &str| {
        field(body, key)
            .ok_or_else(|| forbidden(&format!("missing_{key}"), &format!("{key} is required")))
    };
    let approval_id = need("approval_id")?;
    let approver_id = need("approver_id")?;
    let executor_id = need("executor_id")?;
    if approver_id.eq_ignore_ascii_case(executor_id) {
        return Err(forbidden(
            "identity_separation_violated",
            "human approver_id and executor_id MUST be distinct identities",
        ));
    }
    let action = need("action_type")?;
    let given_key = need("idempotency_key")?;
    // One approval allows one change, whatever key the caller sends.
    let idempotency_key = if has_adapter(action) {
        format!("approval:{approval_id}")
    } else {
        given_key.chars().take(500).collect()
    };
    let execution_id = format!("exec-{}", &sha256_hex_raw(idempotency_key.as_bytes())[..32]);
    let request_digest = sha256_hex_raw(
        json!([approval_id, approver_id, executor_id, digest_of(body)]).to_string().as_bytes(),
    );
    let entitlement = if is_bounded_readback(action) {
        None
    } else {
        state.typed_mutation_entitlement().await.denial()
    };
    let withheld = if has_adapter(action) {
        state.store.withheld(action).await.map_err(store_failed)?
    } else {
        None
    };
    if let Some(known) = state.store.execution(&execution_id).await.map_err(store_failed)? {
        return repeat(state, known, &request_digest, entitlement.is_none(), withheld).await;
    }

    let plan = Plan::read(body)?;
    if field(body, "autonomy_class").is_some_and(|class| class.eq_ignore_ascii_case("autonomy.a3_e")) {
        return Err(forbidden(
            "standing_authorization_not_supported",
            "nothing verifies a standing authorization, so a person must approve this change",
        ));
    }
    // Nobody can undo a program that ran, or a restart. The catalog entry says so, and a person
    // approves each of them.
    let planned = change::plan(plan.action, plan.target, &body["parameters"]);
    let forward_only = matches!(planned, Ok(Some(change)) if change.is_forward_only())
        && body["rollback_plan"] == "state_forward_only";
    // A rehearsal is how an undo gets its first test. The owner released the resource for it, and
    // the approver confirmed that nobody has seen this undo work.
    let rehearsal = body["rehearsal"] == true && has_adapter(plan.action);
    if body["rollback_tested"] != true && !forward_only && !rehearsal {
        return Err(forbidden("untested_rollback_plan", "rollback_tested MUST be true"));
    }
    plan.check_catalog(state).await?;
    let dry_run_id = need("dry_run_id")?;
    let dry_run_digest = need("dry_run_digest")?;
    let dry_run = state
        .store
        .dry_run(dry_run_id)
        .await
        .map_err(store_failed)?
        .ok_or_else(|| forbidden("dry_run_not_found", "dry_run_id not found"))?;
    let now = now_unix_secs();
    if now.saturating_sub(dry_run["created_at_s"].as_u64().unwrap_or(0)) > DRY_RUN_TTL_SECS {
        return Err(forbidden("dry_run_expired", "dry_run_id exceeded maximum validity window (1800s)"));
    }
    if dry_run["passed"] != true
        || dry_run["dry_run_digest"] != dry_run_digest
        || dry_run["dry_run_digest"] != plan.digest
    {
        return Err(forbidden(
            "dry_run_mismatch",
            "execution payload does not match verified dry-run record",
        ));
    }
    if let Some(error) = entitlement {
        eprintln!(
            "executor dispatch denied: reason={error} required_capability={TYPED_MUTATION_CAPABILITY}"
        );
        return Err(Denied {
            status: StatusCode::FORBIDDEN,
            body: json!({
                "error": error, "required_capability": TYPED_MUTATION_CAPABILITY,
                "effect_verified": false,
            }),
        });
    }
    if let Some(reason) = withheld {
        return Err(forbidden(reason, "An operator does not allow this change now."));
    }
    let target = plan.change(state, body).await?;
    if let Some(target) = &target {
        // Without the evidence of the dry run, the person did not see what this changes.
        let mut facts = json!({
            "approval_id": approval_id, "approver": approver_id, "decision": "approved",
            "resource_ref": plan.target, "action_type": plan.action, "parameters": body["parameters"],
            "dry_run_evidence": evidence_digest(&plan, &dry_run["expected_change"]),
        });
        let untested = rehearsal && body["rollback_tested"] != true;
        if untested {
            facts["accepts_untested_undo"] = json!(true);
        }
        let age = Some(APPROVAL_LASTS_S);
        let approved = state.store.agent_published("Var", "object.approval", &facts, age).await;
        if !approved.map_err(store_failed)? {
            return Err(forbidden(
                "approval_not_recorded",
                "No recent recorded approval matches this change and its dry run.",
            ));
        }
        if !untested && !forward_only {
            check_undo(state, &target.change, plan.target).await?;
        }
    }

    let mut record = json!({
        "execution_id": execution_id,
        "revision": 0,
        "idempotency_key": idempotency_key,
        "request_digest": request_digest,
        "approval_id": approval_id,
        "approver_id": approver_id,
        "executor_id": executor_id,
        "logical_target": plan.target,
        "action_type": plan.action,
        "stop_condition": body["stop_condition"],
        "rollback_plan": body["rollback_plan"],
        "blast_radius_limit": plan.limit,
        "affected_resources": plan.affected,
        "dry_run_id": dry_run_id,
        "approved_value": dry_run["expected_change"]["value_before"],
        "provider_errors": 0,
        "execution_mode": execution_mode(plan.action),
        "change": target.map(|target| json!({"scope": target.scope, "parameters": body["parameters"]})),
        "status": DISPATCHING,
        "provider_effect_applied": false,
        "effect_verified": false,
        "dispatch_is_not_effect_success": true,
        "expected_independent_observer": "Heimdall",
        "created_at_s": now,
        "steps": [],
    });
    step(&mut record, DISPATCHING, executor_id, "safeguards_verified_target_locked");
    match state.store.reserve(&record).await.map_err(store_failed)? {
        Reserved::New => dispatch(state, record, true).await,
        Reserved::Known(known) => repeat(state, known, &request_digest, true, None).await,
        Reserved::Locked => Err(deny(
            StatusCode::CONFLICT,
            "logical_target_locked",
            "logical_target already has an active execution lock",
        )),
    }
}

/// The last time that a change of the same kind was undone, Heimdall must have seen the earlier value
/// come back.
async fn check_undo(
    state: &IsolatedExecutorState,
    change: &Change,
    target: &str,
) -> Result<(), Denied> {
    let tested = match change.undo_kind(target) {
        Some(kind) => {
            state.store.undo_was_seen(&kind, UNDO_PROOF_LASTS_S).await.map_err(store_failed)?
        }
        None => false,
    };
    if tested {
        return Ok(());
    }
    Err(forbidden(UNDO_NOT_TESTED, "No recent observed undo proves that this change can be undone."))
}

fn step(record: &mut Value, status: &str, actor: &str, outcome: &str) {
    record["status"] = json!(status);
    let entry = json!({
        "phase": status, "actor": actor, "outcome": outcome, "recorded_at_s": now_unix_secs(),
    });
    if let Some(steps) = record["steps"].as_array_mut() {
        steps.push(entry);
    }
}

/// Answers a request that was seen before, and finishes it when an earlier attempt broke off.
async fn repeat(
    state: &IsolatedExecutorState,
    known: Value,
    request_digest: &str,
    entitled: bool,
    withheld: Option<&str>,
) -> Result<Value, Denied> {
    if known["request_digest"] != request_digest {
        return Err(deny(
            StatusCode::CONFLICT,
            "idempotency_conflict",
            "idempotency_key was already used with a different execution payload",
        ));
    }
    // Azure was not called yet. The change can still start when the operator allows it again.
    let not_started = known["status"] == DISPATCHING && known["dispatched_at_s"].is_null();
    if let (true, Some(reason)) = (not_started, withheld) {
        return Err(forbidden(reason, "An operator does not allow this change now."));
    }
    // An older version checked less than this one before it reserved the change.
    let has_change = !known["change"].is_null();
    if not_started && has_change && StopCondition::parse(&known["stop_condition"]).is_err() {
        return refuse(state, known, "unknown_stop_condition").await;
    }
    let entitled = entitled && withheld.is_none();
    let mut finished = if known["status"] == DISPATCHING {
        dispatch(state, known, entitled).await?
    } else {
        known
    };
    if finished["status"] == REFUSED {
        let last = finished["steps"].as_array().and_then(|steps| steps.last());
        let reason = last.and_then(|step| step["outcome"].as_str()).unwrap_or("");
        return Err(forbidden("provider_refused", reason));
    }
    finished["replayed"] = json!(true);
    Ok(finished)
}

/// The seconds since the change was sent to Azure, or `None` before that.
fn worked_s(record: &Value) -> Option<u64> {
    record["dispatched_at_s"].as_u64().map(|started| now_unix_secs().saturating_sub(started))
}

fn time_box_met(limit: u64) -> String {
    format!("time_box_exceeded_seconds: no result after {limit} seconds")
}

/// The time that Azure has for a change before the change counts as over.
fn limit_s(record: &Value) -> u64 {
    let stop = StopCondition::parse(&record["stop_condition"]).ok();
    stop.and_then(|stop| stop.time_box_s()).unwrap_or(MAX_WORK_SECS).min(MAX_WORK_SECS)
}

/// Remembers where Azure tells how the work goes on that it accepted a moment ago.
async fn sent(
    state: &IsolatedExecutorState,
    record: &mut Value,
    work: Option<String>,
) -> Result<(), Denied> {
    if work.is_some() || !record["work"].is_null() {
        record["work"] = json!(work);
        record["sent_at_s"] = json!(now_unix_secs());
        state.store.save(record, false).await.map_err(store_failed)?;
    }
    Ok(())
}

/// What is known about the last request while the resource still shows the old value.
#[derive(PartialEq, Eq)]
enum LastRequest {
    Running,
    /// It ended a moment ago, so the next one waits.
    JustEnded,
    /// The same request may go out again.
    Ended,
    /// Azure accepted it, and gave up on it a while ago. It may go out again, also when the same change
    /// must not happen twice.
    Failed,
}

/// Azure accepts some changes and then says that this subscription cannot have them in this region. The same
/// request an hour later ends the same way.
fn is_final(reason: &str) -> bool {
    const CODES: &[&str] = &["ProvisioningDisabled", "45122", "SkuNotAvailable", "QuotaExceeded", "RequestDisallowedByPolicy"];
    reason.strip_prefix("azure_work_failed:").and_then(|rest| rest.split(':').next()).is_some_and(|code| CODES.contains(&code))
}

/// Asks Azure what became of the last request, and keeps the reason when Azure gave up on it.
async fn last_request(state: &IsolatedExecutorState, record: &mut Value) -> LastRequest {
    let Some(path) = record["work"].as_str() else {
        return LastRequest::Ended;
    };
    let mut over = LastRequest::Ended;
    match state.azure.work(path).await {
        Ok(Work::Running) => return LastRequest::Running,
        Ok(Work::Failed(reason)) => {
            record["provider_error"] = json!(reason);
            over = LastRequest::Failed;
        }
        // The role of the executor may change the resource without a right to read this answer.
        Err(ProviderError::Refused(code)) => {
            record["provider_error"] = json!(format!("no_effect_and_reason_not_readable:{code}"));
        }
        Ok(Work::Ended) | Err(ProviderError::Unknown(_)) => {}
    }
    let sent = record["sent_at_s"].as_u64().unwrap_or(0);
    if now_unix_secs().saturating_sub(sent) >= SEND_AGAIN_SECS {
        over
    } else {
        LastRequest::JustEnded
    }
}

/// What a machine or an app shows after the restart that was asked for. It looks the same as before, so
/// the answer comes from what Azure says about this one request. Without such an answer, the restart
/// is never taken for done, and the time box ends it.
async fn restart_seen(state: &IsolatedExecutorState, record: &mut Value, mut seen: Seen) -> Seen {
    let runs = seen.value == record["value_before"];
    let ended = record["accepted"] == true
        && match record["work"].as_str() {
            None => true,
            Some(path) => match state.azure.work(path).await {
                Ok(Work::Ended) => true,
                Ok(Work::Failed(reason)) => {
                    record["provider_error"] = json!(reason);
                    false
                }
                Err(ProviderError::Refused(code)) => {
                    record["provider_error"] = json!(format!("result_not_readable:{code}"));
                    false
                }
                Ok(Work::Running) | Err(ProviderError::Unknown(_)) => false,
            },
        };
    seen.settled = runs && ended;
    if seen.settled {
        seen.value = json!(RESTARTED);
    }
    seen
}

/// Calls the provider and records what happened. Safe to repeat until it returns an answer.
async fn dispatch(
    state: &IsolatedExecutorState,
    mut record: Value,
    may_change: bool,
) -> Result<Value, Denied> {
    let executor = record["executor_id"].as_str().unwrap_or("").to_string();
    let Some(Target { scope, change }) = Target::from_record(&record) else {
        step(&mut record, RECORDED_WITHOUT_EFFECT, &executor, "no_provider_adapter_for_this_action");
        state.store.save(&mut record, true).await.map_err(store_failed)?;
        return Ok(record);
    };
    let mut seen = match state.azure.read(&scope, &change).await {
        Ok(seen) => seen,
        Err(error) => return provider_error(state, record, error).await,
    };
    if record["value_before_read"] != true {
        let goal = match change.goal(&seen.value) {
            Ok(goal) => goal,
            Err(reason) => return refuse(state, record, reason).await,
        };
        // Stored before the change, so a later attempt can tell our change from somebody else's.
        record["value_before"] = seen.value.clone();
        record["value_before_read"] = json!(true);
        let Some(goal) = goal else {
            return keep(state, record).await;
        };
        if seen.value != record["approved_value"] {
            return refuse(state, record, VALUE_CHANGED).await;
        }
        record["value_after"] = goal;
        record["dispatched_at_s"] = json!(now_unix_secs());
        if !may_change {
            return refuse(state, record, "typed_mutation_entitlement_withdrawn").await;
        }
        state.store.save(&mut record, false).await.map_err(store_failed)?;
        match write(state, &scope, &change, &record["value_after"], &seen.value).await {
            Err(error) => {
                record["turned_away"] = json!(error.turned_away());
                return provider_error(state, record, error).await;
            }
            Ok(Err(reason)) => return refuse(state, record, &reason).await,
            Ok(Ok(work)) => {
                if let Change::Reboot { machine } = &change {
                    // Azure restarts a web app at once, and names the work for a machine.
                    record["accepted"] = json!(!machine || work.is_some());
                }
                sent(state, &mut record, work).await?;
            }
        }
        seen = match state.azure.read(&scope, &change).await {
            Ok(seen) => seen,
            Err(error) => return provider_error(state, record, error).await,
        };
    } else if seen.settled && !Change::shows(&seen.value, &record["value_after"]) {
        // The first request may never have reached Azure.
        let untouched = Change::shows(&seen.value, &record["value_before"]);
        let last = if untouched && may_change && !(change.must_not_repeat() && change.is_forward_only()) {
            last_request(state, &mut record).await
        } else {
            LastRequest::Running
        };
        // The unchanged value and the answer of Azure together say that the failed request did nothing.
        let may_send = last == LastRequest::Failed || record["turned_away"] == true || !change.must_not_repeat();
        if untouched && may_change && may_send {
            let reason = record["provider_error"].as_str().map(String::from);
            let over = worked_s(&record).unwrap_or(0) > limit_s(&record) || reason.as_deref().is_some_and(is_final);
            if let (true, Some(reason)) = (over, reason) {
                match last {
                    // Nothing changed, so there is nothing to observe or undo.
                    LastRequest::Ended | LastRequest::Failed => return refuse(state, record, &reason).await,
                    LastRequest::JustEnded => return Ok(record),
                    LastRequest::Running => {}
                }
            } else if matches!(last, LastRequest::Ended | LastRequest::Failed) {
                send_again(state, &mut record).await?;
                match write(state, &scope, &change, &record["value_after"], &seen.value).await {
                    Err(error) => {
                        record["turned_away"] = json!(error.turned_away());
                        return provider_error(state, record, error).await;
                    }
                    Ok(Err(reason)) => return refuse(state, record, &reason).await,
                    Ok(Ok(work)) => sent(state, &mut record, work).await?,
                }
                seen = match state.azure.read(&scope, &change).await {
                    Ok(seen) => seen,
                    Err(error) => return provider_error(state, record, error).await,
                };
            }
        } else if !untouched && change.changes_at_once() && !change.is_partly_done(&seen.value) {
            return keep(state, record).await;
        }
    }
    if matches!(change, Change::Reboot { .. }) && !record["dispatched_at_s"].is_null() {
        seen = restart_seen(state, &mut record, seen).await;
    }
    let had_errors = record["provider_errors"].as_u64().unwrap_or(0) > 0;
    record["provider_errors"] = json!(0);
    if let Change::Task { run, .. } = &change {
        if seen.settled && !seen.value.is_null() {
            record["report"] = seen.report.clone();
            if change.has_failed(&seen.value) {
                step(&mut record, TASK_FAILED, &executor, "the_task_failed");
                state.store.save(&mut record, true).await.map_err(store_failed)?;
                forget_task(state, &scope, run).await;
                return Ok(record);
            }
        }
    }
    let done = seen.settled && Change::shows(&seen.value, &record["value_after"]);
    // Nobody waits for a deployment that Azure already gave up on. What it left behind is undone.
    let worked = worked_s(&record).unwrap_or(0);
    let broke_off = !done && seen.settled && change.is_partly_done(&seen.value)
        && worked >= change.second_part_within_s();
    if done {
        record["provider_error"] = Value::Null;
    }
    let time_box = StopCondition::parse(&record["stop_condition"]).ok().and_then(|it| it.time_box_s());
    let outcome = if done {
        "provider_accepted_the_change"
    } else if broke_off {
        let reason = seen.report.as_str().unwrap_or("azure_ended_the_work_without_the_result");
        record["provider_error"] = json!(reason);
        record["stopped_by"] = json!(reason);
        "stopped_by_the_provider"
    } else if let Some(limit) = time_box.filter(|limit| worked > *limit) {
        // Thor hands the reason to Heimdall and Vidar, and they undo the change.
        record["stopped_by"] = json!(time_box_met(limit));
        "stopped_by_the_time_box"
    } else if worked > MAX_WORK_SECS {
        "provider_did_not_finish_in_time"
    } else {
        if had_errors {
            state.store.save(&mut record, false).await.map_err(store_failed)?;
        }
        return Ok(record);
    };
    record["provider_effect_applied"] = json!(true);
    step(&mut record, AWAITING_VERIFICATION, &executor, outcome);
    // The target stays locked until the effect is verified or undone.
    state.store.save(&mut record, false).await.map_err(store_failed)?;
    if let (true, Change::Task { run, .. }) = (done, &change) {
        forget_task(state, &scope, run).await;
    }
    Ok(record)
}

/// Counts a failed provider call. Too many in a row are a stop condition, and the time box also ends
/// while Azure does not answer: a change that may have reached Azure is undone, and one that did not
/// start is over.
async fn provider_error(
    state: &IsolatedExecutorState,
    mut record: Value,
    error: ProviderError,
) -> Result<Value, Denied> {
    let started = !record["dispatched_at_s"].is_null();
    let reason = match &error {
        ProviderError::Refused(reason) if !started => return refuse(state, record, reason).await,
        ProviderError::Refused(reason) | ProviderError::Unknown(reason) => reason.clone(),
    };
    let in_a_row = record["provider_errors"].as_u64().unwrap_or(0) + 1;
    record["provider_errors"] = json!(in_a_row);
    let stop = StopCondition::parse(&record["stop_condition"]);
    let streak = stop.as_ref().is_ok_and(|stop| stop.too_many_errors(in_a_row));
    let limit = stop.ok().and_then(|stop| stop.time_box_s()).unwrap_or(MAX_WORK_SECS);
    let met = if streak {
        format!("provider_api_error_streak: {in_a_row} failed calls in a row")
    } else if worked_s(&record).is_some_and(|worked| worked > limit) {
        time_box_met(limit)
    } else {
        state.store.save(&mut record, false).await.map_err(store_failed)?;
        return Err(deny(StatusCode::BAD_GATEWAY, "provider_state_unknown", &reason));
    };
    if !started {
        return refuse(state, record, &met).await;
    }
    let executor = record["executor_id"].as_str().unwrap_or("").to_string();
    record["stopped_by"] = json!(met);
    record["provider_effect_applied"] = json!(true);
    step(&mut record, AWAITING_VERIFICATION, &executor, "stopped_by_provider_errors");
    state.store.save(&mut record, false).await.map_err(store_failed)?;
    Ok(record)
}

/// Forgets that Azure turned the last request away, before the next one goes out. Should its answer
/// get lost, nobody takes it for a request that did nothing.
async fn send_again(state: &IsolatedExecutorState, record: &mut Value) -> Result<(), Denied> {
    if record["turned_away"] != true {
        return Ok(());
    }
    record["turned_away"] = Value::Null;
    state.store.save(record, false).await.map_err(store_failed)
}

/// The result is stored, so a command that stays behind does no harm.
async fn forget_task(state: &IsolatedExecutorState, scope: &str, run: &str) {
    if let Err(error) = state.azure.forget_task(scope, run).await {
        eprintln!("[executor] a finished command stays on its machine: {error:?}");
    }
}

/// Asks Azure for a value. The inner error is a final refusal.
async fn write(
    state: &IsolatedExecutorState,
    scope: &str,
    change: &Change,
    value: &Value,
    now: &Value,
) -> Result<Result<Option<String>, String>, ProviderError> {
    let sent = match change {
        Change::Task { artifact, run } => {
            let task = match state.store.python_task(artifact).await {
                Ok(Some(task)) => task,
                Ok(None) => return Ok(Err(String::from("task_not_stored_or_changed"))),
                Err(error) => return Err(ProviderError::Unknown(error)),
            };
            let script = task.script(|content| BASE64.encode(content));
            state.azure.start_task(scope, run, &script, task.timeout_seconds).await.map(|()| None)
        }
        _ => state.azure.write(scope, change, value, now).await,
    };
    match sent {
        Ok(work) => Ok(Ok(work)),
        Err(ProviderError::Refused(reason)) => Ok(Err(reason)),
        Err(unknown) => Err(unknown),
    }
}

async fn refuse(
    state: &IsolatedExecutorState,
    mut record: Value,
    reason: &str,
) -> Result<Value, Denied> {
    let executor = record["executor_id"].as_str().unwrap_or("").to_string();
    step(&mut record, REFUSED, &executor, reason);
    state.store.save(&mut record, true).await.map_err(store_failed)?;
    Err(forbidden("provider_refused", reason))
}

/// The resource already is as wanted, or somebody else changed it. Their value stays.
async fn keep(state: &IsolatedExecutorState, mut record: Value) -> Result<Value, Denied> {
    let executor = record["executor_id"].as_str().unwrap_or("").to_string();
    step(&mut record, "no_change_needed", &executor, "the_resource_already_has_a_value");
    state.store.save(&mut record, true).await.map_err(store_failed)?;
    Ok(record)
}

async fn load(state: &IsolatedExecutorState, body: &Value) -> Result<Value, Denied> {
    let id = field(body, "execution_id")
        .ok_or_else(|| bad_request("missing_execution_id", "execution_id is required"))?;
    state.store.execution(id).await.map_err(store_failed)?.ok_or_else(|| {
        deny(StatusCode::NOT_FOUND, "execution_not_found", "No execution has this id.")
    })
}

async fn post_rollback(State(state): State<IsolatedExecutorState>, Json(body): Json<Value>) -> Answer {
    let outcome = roll_back(&state, &body).await;
    conclude(&state, "rollback", &body, outcome).await
}

async fn roll_back(state: &IsolatedExecutorState, body: &Value) -> Result<Value, Denied> {
    let mut record = load(state, body).await?;
    if record["provider_effect_applied"] != true || !record["rolled_back_at_s"].is_null() {
        return Ok(record);
    }
    if record["status"] == RESTORE_FAILED {
        let last = record["steps"].as_array().and_then(|steps| steps.last());
        let reason = last.and_then(|step| step["outcome"].as_str()).unwrap_or("").to_string();
        return Err(deny(StatusCode::CONFLICT, RESTORE_FAILED, &reason));
    }
    let order = json!({"execution_id": record["execution_id"], "state": "requested"});
    let ordered = state.store.agent_published("Vidar", "object.rollback", &order, None).await;
    if !ordered.map_err(store_failed)? {
        return Err(forbidden("rollback_not_recorded", "Vidar did not request this rollback."));
    }
    let Some(Target { scope, change }) = Target::from_record(&record) else {
        return Err(forbidden("rollback_change_missing", "The record does not say what changed."));
    };
    let goal = change.restored(&record["value_before"]);
    let mut seen = state.azure.read(&scope, &change).await.map_err(provider_failed)?;
    let restored = |seen: &Seen| seen.settled && Change::shows(&seen.value, &goal);
    // Azure still works on a change that took too long. The undo starts when that is over.
    if !restored(&seen) && !seen.settled && record["restoring_at_s"].is_null() {
        record["restoring_at_s"] = json!(now_unix_secs());
        record["undo_waits"] = json!(true);
        step(&mut record, RESTORING, "Vidar", "waiting_for_azure_to_finish");
        state.store.save(&mut record, false).await.map_err(store_failed)?;
    }
    if !restored(&seen) && seen.settled {
        let ours = Change::shows(&seen.value, &record["value_after"]);
        let first = record["restoring_at_s"].is_null() || record["undo_waits"] == true;
        if first && !ours && change.changes_at_once() && !change.is_partly_done(&seen.value) {
            record["rolled_back_at_s"] = json!(now_unix_secs());
            step(&mut record, "replaced_by_another_change", "Vidar", "a_newer_value_was_kept");
            state.store.save(&mut record, true).await.map_err(store_failed)?;
            return Ok(record);
        }
        if first {
            record["restoring_at_s"] = json!(now_unix_secs());
            record["undo_waits"] = json!(false);
            record["work"] = Value::Null;
            record["turned_away"] = Value::Null;
            record["provider_error"] = Value::Null;
            step(&mut record, RESTORING, "Vidar", "restoring_the_previous_state");
            state.store.save(&mut record, false).await.map_err(store_failed)?;
        }
        let ours = ours || change.is_partly_done(&seen.value);
        let last = if ours { last_request(state, &mut record).await } else { LastRequest::Running };
        let may_send = first || last == LastRequest::Failed || record["turned_away"] == true || !change.must_not_repeat();
        if may_send && matches!(last, LastRequest::Ended | LastRequest::Failed) {
            send_again(state, &mut record).await?;
            match state.azure.write(&scope, &change, &goal, &seen.value).await {
                Ok(work) => sent(state, &mut record, work).await?,
                Err(ProviderError::Refused(reason)) => return give_up(state, record, &reason).await,
                Err(unknown) => {
                    // A server is often still busy with the change itself when the undo arrives.
                    if unknown.turned_away() {
                        record["turned_away"] = json!(true);
                        state.store.save(&mut record, false).await.map_err(store_failed)?;
                    }
                    return Err(provider_failed(unknown));
                }
            }
            seen = state.azure.read(&scope, &change).await.map_err(provider_failed)?;
        }
    }
    if !restored(&seen) {
        let started = record["restoring_at_s"].as_u64().unwrap_or_else(now_unix_secs);
        if now_unix_secs().saturating_sub(started) > MAX_WORK_SECS {
            let known = record["provider_error"].as_str().unwrap_or("restore_not_finished_in_time");
            let reason = known.to_string();
            return give_up(state, record, &reason).await;
        }
        return Ok(record);
    }
    record["rolled_back_at_s"] = json!(now_unix_secs());
    // Azure was busy for a moment, and a later request restored the value.
    record["provider_error"] = Value::Null;
    step(&mut record, "rolled_back", "Vidar", "previous_state_restored");
    state.store.save(&mut record, true).await.map_err(store_failed)?;
    Ok(record)
}

/// Ends a rollback that Azure refused or did not finish, and frees the target. Otherwise nobody
/// could repair the resource through FDAI. A person approves the next change of it anyway.
async fn give_up(
    state: &IsolatedExecutorState,
    mut record: Value,
    reason: &str,
) -> Result<Value, Denied> {
    step(&mut record, RESTORE_FAILED, "Vidar", reason);
    state.store.save(&mut record, true).await.map_err(store_failed)?;
    Err(deny(StatusCode::CONFLICT, RESTORE_FAILED, reason))
}

async fn post_verify_effect(
    State(state): State<IsolatedExecutorState>,
    Json(body): Json<Value>,
) -> Answer {
    let outcome = close(&state, &body).await;
    conclude(&state, "verify-effect", &body, outcome).await
}

/// Closes an execution with the outcome that Heimdall observed.
async fn close(state: &IsolatedExecutorState, body: &Value) -> Result<Value, Denied> {
    let mut record = load(state, body).await?;
    if record["provider_effect_applied"] != true {
        return Err(deny(
            StatusCode::CONFLICT,
            "no_provider_effect_to_verify",
            "This execution was recorded but did not change the target.",
        ));
    }
    let outcome = field(body, "outcome").unwrap_or("");
    let status = match outcome {
        "verified" => "effect_verified",
        "not_measurable" => "effect_not_measurable",
        // Nothing can undo these changes. A person looks at the resource, and it must not stay locked.
        "not_observed" | "got_worse"
            if !can_roll_back(record["rollback_plan"].as_str().unwrap_or("")) =>
        {
            "ended_without_a_rollback"
        }
        _ => return Err(bad_request("unknown_outcome", "This outcome does not end the execution.")),
    };
    if record["status"] == status {
        return Ok(record);
    }
    let facts = json!({"execution_id": record["execution_id"], "outcome": outcome});
    let topic = "object.recovery-effect-observation";
    let observed = state.store.agent_published("Heimdall", topic, &facts, None).await;
    if !observed.map_err(store_failed)? {
        return Err(forbidden(
            "observation_not_recorded",
            "Heimdall did not observe this outcome. An executor cannot verify itself.",
        ));
    }
    record["effect_verified"] = json!(outcome == "verified");
    step(&mut record, status, "Heimdall", "independent_observation");
    state.store.save(&mut record, true).await.map_err(store_failed)?;
    Ok(record)
}

async fn get_execution(
    State(state): State<IsolatedExecutorState>,
    Path(execution_id): Path<String>,
) -> Answer {
    let outcome = load(&state, &json!({"execution_id": execution_id})).await;
    answer(&state, outcome)
}

pub fn build_isolated_executor_routes(state: IsolatedExecutorState) -> Router {
    Router::new()
        .route("/internal/executor/capabilities", get(get_capabilities))
        .route("/internal/executor/permissions", post(post_permissions))
        .route("/internal/executor/dry-run", post(post_dry_run))
        .route("/internal/executor/execute", post(post_execute))
        .route("/internal/executor/verify-effect", post(post_verify_effect))
        .route("/internal/executor/rollback", post(post_rollback))
        .route("/internal/executor/executions/{execution_id}", get(get_execution))
        .with_state(state)
}

#[cfg(test)]
mod tests;
