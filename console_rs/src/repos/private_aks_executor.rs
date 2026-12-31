// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Autonomous Private AKS Outbound Observer Executor (`fdai-aks-observer-provision-executor`).
//!
//! Runs the approved 5-step Private AKS provisioning and deployment pipeline inside FDAI using
//! the host's authenticated Azure CLI (`az`) and Terraform tooling without ever shelling out via
//! `sh -c`. This path does not go through Thor and the isolated executor: the Console changes Azure
//! with its own sign-in after one Owner approved the plan. It enforces:
//! - Single-flight logical-target lock per `cluster_ref`
//! - The emergency stop, and a stored record before each change (`private_aks_commands`)
//! - Strict CLI token validation, per-step timeouts, cooperative cancellation, and output redaction
//! - Independent post-deploy effect verification (`kubectl get deployment,pods` `readyReplicas >= 1`)
//! - Durable PostgreSQL `state_kv` progress & audit persistence at every step transition.
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use fdai_contracts::aks_outbound_connector::ConfiguredDeploymentPlan;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use super::private_aks_commands::{run_change, run_cmd};
use crate::db::DbHandle;
use crate::running_jobs::RunningJob;

pub const EXECUTOR_IDENTITY: &str = "fdai-aks-observer-provision-executor";

const MAX_LOG_TAIL_CHARS: usize = 1800;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    Completed,
    Skipped,
    NeedsAttention,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExecutionStepState {
    pub id: String,
    pub order: u8,
    pub title: String,
    pub status: StepStatus,
    pub summary: String,
    pub detail_log: String,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrivateAksJobRecord {
    pub job_id: String,
    pub cluster_ref: String,
    pub cluster_name: String,
    pub resource_group: String,
    pub subscription_id: String,
    pub approval_id: String,
    pub approved_by: String,
    pub executor_id: String,
    pub approver_executor_separated: bool,
    pub approval_mode: String,
    pub approval_reason: String,
    pub bundle_dir: String,
    pub files_written: Vec<String>,
    pub plan_digest: String,
    pub manifest_digest: String,
    pub status: String,
    pub progress_pct: u8,
    pub current_step: u8,
    pub total_steps: u8,
    pub auto_start_stopped_cluster: bool,
    pub apply_changes: bool,
    pub started_unix_s: u64,
    pub updated_unix_s: u64,
    pub finished_unix_s: Option<u64>,
    #[serde(default)]
    pub live_power_state: Option<String>,
    #[serde(default)]
    pub resolved_observer_image: Option<String>,
    pub verification_summary: String,
    pub preflight_notes: Vec<String>,
    pub next_commands: Vec<String>,
    pub steps: Vec<ExecutionStepState>,
}

#[derive(Clone, Debug)]
pub struct PrivateAksJobSpec {
    pub approval_id: String,
    pub approved_by: String,
    pub approval_reason: String,
    pub cluster_ref: String,
    pub cluster_name: String,
    pub resource_group: String,
    pub subscription_id: String,
    pub observer_namespace: String,
    pub observer_name: String,
    pub bundle_dir: PathBuf,
    pub files_written: Vec<String>,
    pub plan: ConfiguredDeploymentPlan,
    pub auto_start_stopped_cluster: bool,
    pub apply_changes: bool,
}

#[derive(Clone, Default)]
pub struct PrivateAksJobRegistry {
    jobs: Arc<Mutex<BTreeMap<String, PrivateAksJobRecord>>>,
    cancel_flags: Arc<Mutex<BTreeMap<String, Arc<AtomicBool>>>>,
}

impl PrivateAksJobRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, cluster_ref: &str) -> Option<PrivateAksJobRecord> {
        let guard = self.jobs.lock().ok()?;
        guard.get(cluster_ref).cloned().map(|job| self.as_asked(job))
    }

    pub fn list_all(&self) -> Vec<PrivateAksJobRecord> {
        let Ok(guard) = self.jobs.lock() else {
            return Vec::new();
        };
        guard.values().cloned().map(|job| self.as_asked(job)).collect()
    }

    /// The request to stop may have come to another Console.
    fn as_asked(&self, mut job: PrivateAksJobRecord) -> PrivateAksJobRecord {
        let asked = self.cancel_flags.lock().ok().and_then(|all| all.get(&job.cluster_ref).map(|flag| flag.load(Ordering::SeqCst)));
        if job.status == "running" && asked == Some(true) {
            job.status = String::from("cancelling");
        }
        job
    }

    pub fn cancel(&self, cluster_ref: &str) -> bool {
        let flag = self
            .cancel_flags
            .lock()
            .ok()
            .and_then(|map| map.get(cluster_ref).cloned());
        if let Some(f) = flag {
            f.store(true, Ordering::SeqCst);
            if let Ok(mut guard) = self.jobs.lock() {
                if let Some(job) = guard.get_mut(cluster_ref) {
                    if job.status == "running" {
                        job.status = String::from("cancelling");
                        job.updated_unix_s = now_unix_s();
                    }
                }
            }
            true
        } else {
            false
        }
    }

    /// Acquire the single-flight logical-target lock and register a new running job.
    pub fn try_register_job(
        &self,
        spec: &PrivateAksJobSpec,
    ) -> Result<(PrivateAksJobRecord, Arc<AtomicBool>), String> {
        validate_job_spec(spec)?;
        let mut guard = self
            .jobs
            .lock()
            .map_err(|_| String::from("job registry lock poisoned"))?;
        if let Some(existing) = guard.get(&spec.cluster_ref) {
            if existing.status == "running" || existing.status == "cancelling" {
                return Err(format!(
                    "A job for cluster '{}' is already running ({}). Wait for completion or stop it before retrying.",
                    spec.cluster_name, existing.job_id
                ));
            }
        }
        let now = now_unix_s();
        let job_id = new_job_id(&spec.plan, &spec.cluster_ref);

        let steps = vec![
            ExecutionStepState {
                id: String::from("azure_preflight"),
                order: 1,
                title: String::from(
                    "Step 1 · Verify Azure Login, Subscription & Live Cluster Status",
                ),
                status: StepStatus::Pending,
                summary: String::from("Pending"),
                detail_log: String::new(),
                duration_ms: None,
            },
            ExecutionStepState {
                id: String::from("cluster_start"),
                order: 2,
                title: String::from("Step 2 · Ensure AKS Cluster Running State"),
                status: StepStatus::Pending,
                summary: String::from("Pending"),
                detail_log: String::new(),
                duration_ms: None,
            },
            ExecutionStepState {
                id: String::from("supporting_infra"),
                order: 3,
                title: String::from(
                    "Step 3 · Validate & Prepare Supporting Azure Resources (Terraform)",
                ),
                status: StepStatus::Pending,
                summary: String::from("Pending"),
                detail_log: String::new(),
                duration_ms: None,
            },
            ExecutionStepState {
                id: String::from("observer_deploy"),
                order: 4,
                title: String::from("Step 4 · Deploy Observer to Private AKS Cluster"),
                status: StepStatus::Pending,
                summary: String::from("Pending"),
                detail_log: String::new(),
                duration_ms: None,
            },
            ExecutionStepState {
                id: String::from("effect_verification"),
                order: 5,
                title: String::from(
                    "Step 5 · Independent Effect Verification (Observer Pod Readiness)",
                ),
                status: StepStatus::Pending,
                summary: String::from("Pending"),
                detail_log: String::new(),
                duration_ms: None,
            },
        ];

        let record = PrivateAksJobRecord {
            job_id,
            cluster_ref: spec.cluster_ref.clone(),
            cluster_name: spec.cluster_name.clone(),
            resource_group: spec.resource_group.clone(),
            subscription_id: spec.subscription_id.clone(),
            approval_id: spec.approval_id.clone(),
            approved_by: spec.approved_by.clone(),
            executor_id: String::from(EXECUTOR_IDENTITY),
            approver_executor_separated: spec.approved_by != EXECUTOR_IDENTITY,
            approval_mode: String::from("single_operator_owner_immediate"),
            approval_reason: spec.approval_reason.clone(),
            bundle_dir: spec.bundle_dir.to_string_lossy().to_string(),
            files_written: spec.files_written.clone(),
            plan_digest: spec.plan.plan_digest.clone(),
            manifest_digest: spec.plan.observer_bundle.manifest_digest.clone(),
            status: String::from("running"),
            progress_pct: 5,
            current_step: 1,
            total_steps: 5,
            auto_start_stopped_cluster: spec.auto_start_stopped_cluster,
            apply_changes: spec.apply_changes,
            started_unix_s: now,
            updated_unix_s: now,
            finished_unix_s: None,
            live_power_state: None,
            resolved_observer_image: Some(spec.plan.final_spec.image.clone()),
            verification_summary: String::from("FDAI executor started the job."),
            preflight_notes: Vec::new(),
            next_commands: Vec::new(),
            steps,
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        guard.insert(spec.cluster_ref.clone(), record.clone());
        if let Ok(mut flags) = self.cancel_flags.lock() {
            flags.insert(spec.cluster_ref.clone(), Arc::clone(&cancel_flag));
        }
        Ok((record, cancel_flag))
    }

    /// Spawn the autonomous 5-step execution pipeline in the background. Returns the initial job record and
    /// whether it is stored. The job keeps `running`, so no other Console works on the cluster meanwhile.
    pub(super) async fn spawn_execution(
        &self,
        db: DbHandle,
        spec: PrivateAksJobSpec,
        (job_id, running): (String, RunningJob),
        (preflight_notes, next_commands): (Vec<String>, Vec<String>),
    ) -> Result<(PrivateAksJobRecord, bool), String> {
        let (registered, _) = self.try_register_job(&spec)?;
        let cancel_flag = running.stop_flag();
        if let Ok(mut flags) = self.cancel_flags.lock() {
            flags.insert(spec.cluster_ref.clone(), Arc::clone(&cancel_flag));
        }
        let initial = self
            .update(&spec.cluster_ref, |job| {
                job.job_id = job_id;
                job.preflight_notes = preflight_notes;
                job.next_commands = next_commands;
            })
            .unwrap_or(registered);
        let stored = persist_job(&db, &initial).await;
        let registry = self.clone();
        tokio::spawn(async move {
            run_pipeline(registry, db, spec, cancel_flag).await;
            drop(running);
        });
        Ok((initial, stored))
    }

    fn update<F>(&self, cluster_ref: &str, f: F) -> Option<PrivateAksJobRecord>
    where
        F: FnOnce(&mut PrivateAksJobRecord),
    {
        let mut guard = self.jobs.lock().ok()?;
        let job = guard.get_mut(cluster_ref)?;
        f(job);
        job.updated_unix_s = now_unix_s();
        Some(job.clone())
    }
}

pub(super) fn new_job_id(plan: &ConfiguredDeploymentPlan, cluster_ref: &str) -> String {
    let digest = plan.plan_digest.strip_prefix("sha256:").unwrap_or(&plan.plan_digest);
    format!("job-{cluster_ref}-{}-{}", digest.chars().take(8).collect::<String>(), now_unix_s())
}

fn now_unix_s() -> u64 {
    fdai_contracts::digest::now_unix_secs()
}

/// Detect synthetic placeholder SHA-256 digests so they are never deployed to a live cluster.
#[must_use]
pub fn is_placeholder_observer_image(image: &str) -> bool {
    let trimmed = image.trim();
    if !trimmed.contains("@sha256:") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("0123456789abcdef0123456789abcdef")
        || lower.contains("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        || lower.contains("00000000000000000000000000000000")
}

/// Extract `(acr_name, login_server)` from an image like `myacr.azurecr.io/fdai/aks-observer@sha256:...`.
#[must_use]
pub fn extract_acr_name(image: &str) -> Option<(String, String)> {
    let host = image.trim().split('/').next()?;
    let acr_name = host.strip_suffix(".azurecr.io")?;
    if !is_safe_cli_token(acr_name) {
        return None;
    }
    Some((acr_name.to_string(), host.to_string()))
}

/// Diagnose Kubernetes Pod failures in plain Korean from `kubectl get pods -o json` and `get events`.
#[must_use]
pub fn diagnose_pod_failure_ko(pods_json_text: &str, events_text: &str) -> Option<String> {
    let mut waiting_reasons: Vec<String> = Vec::new();
    let mut waiting_msgs: Vec<String> = Vec::new();
    let mut pod_phases: Vec<String> = Vec::new();

    if let Ok(val) = serde_json::from_str::<Value>(pods_json_text) {
        if let Some(items) = val.get("items").and_then(Value::as_array) {
            for pod in items {
                if let Some(phase) = pod.pointer("/status/phase").and_then(Value::as_str) {
                    pod_phases.push(phase.to_string());
                }
                if let Some(statuses) = pod
                    .pointer("/status/containerStatuses")
                    .and_then(Value::as_array)
                {
                    for cs in statuses {
                        if let Some(reason) =
                            cs.pointer("/state/waiting/reason").and_then(Value::as_str)
                        {
                            waiting_reasons.push(reason.to_string());
                        }
                        if let Some(msg) =
                            cs.pointer("/state/waiting/message").and_then(Value::as_str)
                        {
                            waiting_msgs.push(msg.to_string());
                        }
                        if let Some(term_reason) = cs
                            .pointer("/lastState/terminated/reason")
                            .and_then(Value::as_str)
                        {
                            waiting_reasons.push(term_reason.to_string());
                        }
                    }
                }
                if let Some(conds) = pod.pointer("/status/conditions").and_then(Value::as_array) {
                    for c in conds {
                        if c.get("reason").and_then(Value::as_str) == Some("Unschedulable") {
                            waiting_reasons.push(String::from("Unschedulable"));
                            if let Some(m) = c.get("message").and_then(Value::as_str) {
                                waiting_msgs.push(m.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    let combined = format!(
        "{}\n{}\n{}",
        waiting_reasons.join(" "),
        waiting_msgs.join("\n"),
        events_text
    )
    .to_ascii_lowercase();

    if combined.contains("imagepullbackoff") || combined.contains("errimagepull") {
        if combined.contains("401 unauthorized") || combined.contains("unauthorized") {
            return Some(String::from(
                "Image authentication failure (ImagePullBackOff · 401 Unauthorized): AKS cluster lacks AcrPull permission or image does not exist in ACR.",
            ));
        }
        if combined.contains("manifest unknown") || combined.contains("not found") {
            return Some(String::from(
                "Image not found (ImagePullBackOff): verify that the specified sha256 digest is pushed to ACR.",
            ));
        }
        return Some(String::from(
            "Container image pull failed (ImagePullBackOff): verify ACR network access policy and image URI.",
        ));
    }
    if combined.contains("crashloopbackoff") {
        return Some(String::from(
            "Observer container startup failure (CrashLoopBackOff): inspect container exit reason in execution logs below.",
        ));
    }
    if combined.contains("unschedulable")
        || combined.contains("insufficient cpu")
        || combined.contains("insufficient memory")
        || combined.contains("untolerated taint")
    {
        return Some(String::from(
            "Pod Unschedulable: check node pool capacity or taint/toleration settings.",
        ));
    }
    if pod_phases.iter().any(|p| p.eq_ignore_ascii_case("pending")) {
        return Some(String::from(
            "Pod is still Pending. Check again shortly or inspect pod events in the execution log.",
        ));
    }
    None
}

/// Strictly validate identifiers passed as argv tokens to `az` / `terraform` / `kubectl`.
#[must_use]
pub fn is_safe_cli_token(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.starts_with('-') {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn validate_job_spec(spec: &PrivateAksJobSpec) -> Result<(), String> {
    if !is_safe_cli_token(&spec.cluster_ref) {
        return Err(String::from("Invalid cluster_ref format."));
    }
    if !is_safe_cli_token(&spec.cluster_name) {
        return Err(String::from("Invalid AKS cluster name format."));
    }
    if !is_safe_cli_token(&spec.resource_group) {
        return Err(String::from("Invalid resource group name format."));
    }
    if !is_safe_cli_token(&spec.subscription_id) {
        return Err(String::from("Invalid subscription ID format."));
    }
    if !is_safe_cli_token(&spec.observer_namespace) || !is_safe_cli_token(&spec.observer_name) {
        return Err(String::from("Invalid observer namespace or name format."));
    }
    Ok(())
}

/// Mask potential tokens, secrets, or signatures from CLI output before persisting or returning.
#[must_use]
pub fn redact_sensitive_output(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("access_token")
            || lower.contains("refresh_token")
            || lower.contains("client_secret")
            || lower.contains("authorization:")
            || lower.contains("bearer ")
            || lower.contains("begin private key")
            || lower.contains("sig=")
        {
            lines.push(String::from("[redacted-sensitive-line]"));
        } else {
            lines.push(line.to_string());
        }
    }
    let joined = lines.join("\n");
    if joined.chars().count() > MAX_LOG_TAIL_CHARS {
        let skip = joined.chars().count().saturating_sub(MAX_LOG_TAIL_CHARS);
        let tail: String = joined.chars().skip(skip).collect();
        format!("...[truncated]...\n{tail}")
    } else {
        joined
    }
}

/// Parse `az aks command invoke -o json` response and verify BOTH outer CLI status and inner `exitCode`.
pub fn parse_aks_command_invoke_result(stdout: &str) -> Result<(i32, String), String> {
    let val: Value = serde_json::from_str(stdout)
        .map_err(|e| format!("Failed to parse az aks command invoke JSON: {e}"))?;
    let inner_code = val
        .get("exitCode")
        .and_then(Value::as_i64)
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| String::from("Missing exitCode in az aks command invoke response."))?;
    let logs = val
        .get("logs")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok((inner_code, logs))
}

/// Independently verify Deployment readiness from `kubectl get deployment -o json`.
pub fn evaluate_observer_deployment_readiness(
    deploy_json_text: &str,
) -> Result<(u64, u64, String), String> {
    let val: Value = serde_json::from_str(deploy_json_text)
        .map_err(|e| format!("Failed to parse Deployment status JSON: {e}"))?;
    let desired = val
        .pointer("/spec/replicas")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let ready = val
        .pointer("/status/readyReplicas")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let available = val
        .pointer("/status/availableReplicas")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let summary =
        format!("Deployment status: ready {ready}/{desired}, available {available}/{desired}");
    Ok((ready, desired, summary))
}

async fn persist_job(db: &DbHandle, record: &PrivateAksJobRecord) -> bool {
    let exec_key = format!("observer-deployment:execution:v1:{}", record.cluster_ref);
    let Ok(payload) = serde_json::to_string(record) else {
        return false;
    };
    let short_job: String = record.job_id.chars().take(48).collect();
    db
        .execute_audited_kv_mutation(
            &exec_key,
            &payload,
            EXECUTOR_IDENTITY,
            "aks_observer.job.progress",
            &short_job,
        )
        .await
        .is_ok()
}

fn step_set(
    registry: &PrivateAksJobRegistry,
    cluster_ref: &str,
    step_idx: usize,
    status: StepStatus,
    summary: impl Into<String>,
    detail_log: impl Into<String>,
    duration_ms: Option<u64>,
    progress_pct: u8,
) -> Option<PrivateAksJobRecord> {
    let sum = summary.into();
    let log = redact_sensitive_output(&detail_log.into());
    registry.update(cluster_ref, |job| {
        if let Some(step) = job.steps.get_mut(step_idx) {
            step.status = status;
            step.summary = sum;
            step.detail_log = log;
            step.duration_ms = duration_ms;
        }
        job.current_step = u8::try_from(step_idx + 1).unwrap_or(5);
        job.progress_pct = progress_pct;
    })
}

async fn finish_cancelled(
    registry: &PrivateAksJobRegistry,
    db: &DbHandle,
    cluster_ref: &str,
    from_idx: usize,
) {
    if let Some(rec) = registry.update(cluster_ref, |job| {
        for s in job.steps.iter_mut().skip(from_idx) {
            if matches!(s.status, StepStatus::Pending | StepStatus::Running) {
                s.status = StepStatus::Cancelled;
                s.summary = String::from("Stopped by operator request");
            }
        }
        job.status = String::from("cancelled");
        job.finished_unix_s = Some(now_unix_s());
        job.verification_summary = String::from("Execution stopped by operator request.");
    }) {
        persist_job(db, &rec).await;
    }
}

async fn run_pipeline(
    registry: PrivateAksJobRegistry,
    db: DbHandle,
    spec: PrivateAksJobSpec,
    cancel_flag: Arc<AtomicBool>,
) {
    let cref = spec.cluster_ref.clone();

    // -------------------------------------------------------------------------
    // STEP 1: Live Azure login + subscription + AKS cluster preflight
    // -------------------------------------------------------------------------
    if let Some(rec) = step_set(
        &registry,
        &cref,
        0,
        StepStatus::Running,
        "Checking signed-in Azure account and live target cluster status...",
        "",
        None,
        10,
    ) {
        persist_job(&db, &rec).await;
    }

    let acct_out = match run_cmd(
        "az",
        &["account", "show", "-o", "json"],
        None,
        Duration::from_secs(30),
    )
    .await
    {
        Ok(o) => o,
        Err(err) => {
            if let Some(rec) = registry.update(&cref, |job| {
                if let Some(s) = job.steps.get_mut(0) {
                    s.status = StepStatus::Failed;
                    s.summary = String::from("Unable to execute Azure CLI (az).");
                    s.detail_log = redact_sensitive_output(&err);
                }
                job.status = String::from("failed");
                job.finished_unix_s = Some(now_unix_s());
                job.verification_summary = err;
            }) {
                persist_job(&db, &rec).await;
            }
            return;
        }
    };
    if acct_out.exit_code != 0 || acct_out.timed_out {
        let msg = format!(
            "Azure CLI login required or expired (exit={}). Run `az login` in terminal and retry.",
            acct_out.exit_code
        );
        if let Some(rec) = registry.update(&cref, |job| {
            if let Some(s) = job.steps.get_mut(0) {
                s.status = StepStatus::Failed;
                s.summary = msg.clone();
                s.detail_log = redact_sensitive_output(&acct_out.stderr);
                s.duration_ms = Some(acct_out.duration_ms);
            }
            job.status = String::from("failed");
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = msg;
        }) {
            persist_job(&db, &rec).await;
        }
        return;
    }

    let acct_json: Value = serde_json::from_str(&acct_out.stdout).unwrap_or(Value::Null);
    let logged_user = acct_json
        .pointer("/user/name")
        .and_then(Value::as_str)
        .unwrap_or("authenticated-azure-user")
        .to_string();

    let aks_out = match run_cmd(
        "az",
        &[
            "aks",
            "show",
            "--subscription",
            &spec.subscription_id,
            "--resource-group",
            &spec.resource_group,
            "--name",
            &spec.cluster_name,
            "-o",
            "json",
        ],
        None,
        Duration::from_secs(45),
    )
    .await
    {
        Ok(o) => o,
        Err(err) => {
            if let Some(rec) = registry.update(&cref, |job| {
                if let Some(s) = job.steps.get_mut(0) {
                    s.status = StepStatus::Failed;
                    s.summary = String::from("Failed to query target AKS cluster");
                    s.detail_log = redact_sensitive_output(&err);
                }
                job.status = String::from("failed");
                job.finished_unix_s = Some(now_unix_s());
                job.verification_summary = err;
            }) {
                persist_job(&db, &rec).await;
            }
            return;
        }
    };

    if aks_out.exit_code != 0 || aks_out.timed_out {
        let msg = format!(
            "Failed to query cluster '{}' in Azure (exit={}). Verify permissions and subscription scope.",
            spec.cluster_name, aks_out.exit_code
        );
        if let Some(rec) = registry.update(&cref, |job| {
            if let Some(s) = job.steps.get_mut(0) {
                s.status = StepStatus::Failed;
                s.summary = msg.clone();
                s.detail_log = redact_sensitive_output(&aks_out.stderr);
                s.duration_ms = Some(aks_out.duration_ms);
            }
            job.status = String::from("failed");
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = msg;
        }) {
            persist_job(&db, &rec).await;
        }
        return;
    }

    let aks_json: Value = serde_json::from_str(&aks_out.stdout).unwrap_or(Value::Null);
    let live_power = aks_json
        .pointer("/powerState/code")
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .to_string();
    let live_prov = aks_json
        .pointer("/provisioningState")
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .to_string();
    let run_cmd_disabled = aks_json
        .pointer("/apiServerAccessProfile/disableRunCommand")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let kubelet_oid = aks_json
        .pointer("/identityProfile/kubeletidentity/objectId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    // Resolve live ACR immutable digest & ensure AcrPull permission before deploying
    let original_image = spec.plan.final_spec.image.clone();
    let mut resolved_image = original_image.clone();
    let mut acr_notes: Vec<String> = Vec::new();
    let mut preflight_extra_ms: u64 = 0;

    if let Some((acr_name, login_server)) = extract_acr_name(&original_image) {
        // An image from another repository, such as the installed Core image, stays as approved.
        if !original_image.contains("/fdai/aks-observer@") {
            acr_notes.push(format!("observer_image_pinned={original_image}"));
        } else if let Ok(mf_out) = run_cmd(
            "az",
            &[
                "acr",
                "manifest",
                "list-metadata",
                "--subscription",
                &spec.subscription_id,
                "--registry",
                &acr_name,
                "--name",
                "fdai/aks-observer",
                "--orderby",
                "time_desc",
                "--top",
                "1",
                "--query",
                "[0].digest",
                "-o",
                "tsv",
            ],
            None,
            Duration::from_secs(30),
        )
        .await
        {
            preflight_extra_ms = preflight_extra_ms.saturating_add(mf_out.duration_ms);
            let digest = mf_out.stdout.trim();
            if mf_out.exit_code == 0 && digest.starts_with("sha256:") && digest.len() == 71 {
                let live_ref = format!("{login_server}/fdai/aks-observer@{digest}");
                if live_ref != original_image {
                    let manifest_path = spec.bundle_dir.join("observer_manifests.yaml");
                    if let Ok(raw_yaml) = tokio::fs::read_to_string(&manifest_path).await {
                        let updated = raw_yaml.replace(&original_image, &live_ref);
                        let _ = tokio::fs::write(&manifest_path, updated).await;
                    }
                    let plan_path = spec.bundle_dir.join("plan.json");
                    if let Ok(raw_plan) = tokio::fs::read_to_string(&plan_path).await {
                        let updated = raw_plan.replace(&original_image, &live_ref);
                        let _ = tokio::fs::write(&plan_path, updated).await;
                    }
                }
                resolved_image = live_ref.clone();
                acr_notes.push(format!("acr_image_verified={live_ref}"));

                // Cache verified digest in PostgreSQL state_kv for future proposals
                let img_key = format!("observer-deployment:image-digest:v1:{login_server}");
                let img_val = json!({
                    "login_server": login_server,
                    "repository": "fdai/aks-observer",
                    "digest": digest,
                    "image": live_ref,
                    "verified_unix_s": now_unix_s(),
                });
                let _ = db
                    .execute_audited_kv_mutation(
                        &img_key,
                        &img_val.to_string(),
                        EXECUTOR_IDENTITY,
                        "aks_observer.image.verify",
                        &format!("img-{}", &digest[7..19]),
                    )
                    .await;
            }
        }

        // Check & auto-ensure AcrPull RBAC when applying live changes
        if spec.apply_changes && is_safe_cli_token(&kubelet_oid) {
            if let Ok(acr_show) = run_cmd(
                "az",
                &[
                    "acr",
                    "show",
                    "--subscription",
                    &spec.subscription_id,
                    "--name",
                    &acr_name,
                    "--query",
                    "id",
                    "-o",
                    "tsv",
                ],
                None,
                Duration::from_secs(30),
            )
            .await
            {
                let acr_id = acr_show.stdout.trim();
                if acr_show.exit_code == 0 && acr_id.starts_with("/subscriptions/") {
                    let role_check = run_cmd(
                        "az",
                        &[
                            "role",
                            "assignment",
                            "list",
                            "--assignee",
                            &kubelet_oid,
                            "--scope",
                            acr_id,
                            "--role",
                            "AcrPull",
                            "--query",
                            "length(@)",
                            "-o",
                            "tsv",
                        ],
                        None,
                        Duration::from_secs(30),
                    )
                    .await;
                    let has_pull = role_check.as_ref().ok().is_some_and(|r| {
                        r.exit_code == 0 && r.stdout.trim() != "0" && !r.stdout.trim().is_empty()
                    });
                    if has_pull {
                        acr_notes.push(String::from("acr_pull_rbac=present"));
                    } else if let Ok(grant) = run_change(
                        (&db, &spec, "grant_acr_pull"),
                        "az",
                        &[
                            "role",
                            "assignment",
                            "create",
                            "--assignee-object-id",
                            &kubelet_oid,
                            "--assignee-principal-type",
                            "ServicePrincipal",
                            "--role",
                            "AcrPull",
                            "--scope",
                            acr_id,
                            "-o",
                            "none",
                        ],
                        None,
                        Duration::from_secs(45),
                    )
                    .await
                    {
                        if grant.exit_code == 0 {
                            acr_notes.push(String::from("acr_pull_rbac=auto_assigned"));
                        } else {
                            acr_notes.push(format!(
                                "acr_pull_rbac=assign_failed(exit={})",
                                grant.exit_code
                            ));
                        }
                    }
                }
            }
        }
    }

    if spec.apply_changes && is_placeholder_observer_image(&resolved_image) {
        let msg = format!(
            "Safely aborted deployment: the plan has no real observer image ({resolved_image}). Update FDAI so that the Console knows the installed Core image, or push deploy_rs/Dockerfile.aks-observer to this registry, then retry."
        );
        if let Some(rec) = registry.update(&cref, |job| {
            job.live_power_state = Some(live_power.clone());
            job.resolved_observer_image = Some(resolved_image.clone());
            if let Some(s) = job.steps.get_mut(0) {
                s.status = StepStatus::Failed;
                s.summary = msg.clone();
                s.detail_log = redact_sensitive_output(&acr_notes.join("\n"));
                s.duration_ms = Some(
                    acct_out
                        .duration_ms
                        .saturating_add(aks_out.duration_ms)
                        .saturating_add(preflight_extra_ms),
                );
            }
            job.status = String::from("failed");
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = msg;
        }) {
            persist_job(&db, &rec).await;
        }
        return;
    }

    let _ = registry.update(&cref, |job| {
        job.live_power_state = Some(live_power.clone());
        job.resolved_observer_image = Some(resolved_image.clone());
    });

    if let Some(rec) = step_set(
        &registry,
        &cref,
        0,
        StepStatus::Completed,
        format!(
            "Verified Azure account ({logged_user}) · Live cluster status: {live_power} ({live_prov}){}",
            if !is_placeholder_observer_image(&resolved_image) {
                " · observer image pinned"
            } else {
                ""
            }
        ),
        format!(
            "account={logged_user}\nsubscription={}\ncluster={}\npowerState={live_power}\nprovisioningState={live_prov}\ndisableRunCommand={run_cmd_disabled}\n{}",
            spec.subscription_id,
            spec.cluster_name,
            acr_notes.join("\n")
        ),
        Some(
            acct_out
                .duration_ms
                .saturating_add(aks_out.duration_ms)
                .saturating_add(preflight_extra_ms),
        ),
        20,
    ) {
        persist_job(&db, &rec).await;
    }

    if cancel_flag.load(Ordering::SeqCst) {
        finish_cancelled(&registry, &db, &cref, 1).await;
        return;
    }

    // -------------------------------------------------------------------------
    // STEP 2: Start stopped AKS cluster (if needed and allowed)
    // -------------------------------------------------------------------------
    if live_power.eq_ignore_ascii_case("running") {
        if let Some(rec) = step_set(
            &registry,
            &cref,
            1,
            StepStatus::Completed,
            "Cluster is already Running.",
            "powerState=Running",
            Some(0),
            40,
        ) {
            persist_job(&db, &rec).await;
        }
    } else if live_power.eq_ignore_ascii_case("stopped") {
        if !spec.apply_changes {
            if let Some(rec) = step_set(
                &registry,
                &cref,
                1,
                StepStatus::Skipped,
                "Dry-Run mode: skipped starting stopped cluster.",
                "apply_changes=false; powerState=Stopped",
                Some(0),
                40,
            ) {
                persist_job(&db, &rec).await;
            }
        } else if !spec.auto_start_stopped_cluster {
            let msg = format!(
                "Cluster '{}' is Stopped. Enable 'Auto-start stopped cluster' and retry.",
                spec.cluster_name
            );
            if let Some(rec) = registry.update(&cref, |job| {
                if let Some(s) = job.steps.get_mut(1) {
                    s.status = StepStatus::NeedsAttention;
                    s.summary = msg.clone();
                }
                job.status = String::from("needs_attention");
                job.finished_unix_s = Some(now_unix_s());
                job.verification_summary = msg;
            }) {
                persist_job(&db, &rec).await;
            }
            return;
        } else {
            if let Some(rec) = step_set(
                &registry,
                &cref,
                1,
                StepStatus::Running,
                "Starting stopped AKS cluster (typically 2-5 minutes)...",
                "",
                None,
                28,
            ) {
                persist_job(&db, &rec).await;
            }
            let start_out = match run_change(
                (&db, &spec, "start_cluster"),
                "az",
                &[
                    "aks",
                    "start",
                    "--subscription",
                    &spec.subscription_id,
                    "--resource-group",
                    &spec.resource_group,
                    "--name",
                    &spec.cluster_name,
                    "-o",
                    "json",
                ],
                None,
                Duration::from_secs(720),
            )
            .await
            {
                Ok(o) => o,
                Err(err) => {
                    if let Some(rec) = registry.update(&cref, |job| {
                        if let Some(s) = job.steps.get_mut(1) {
                            s.status = StepStatus::Failed;
                            s.summary = String::from("Failed to run AKS cluster start command");
                            s.detail_log = redact_sensitive_output(&err);
                        }
                        job.status = String::from("failed");
                        job.finished_unix_s = Some(now_unix_s());
                        job.verification_summary = err;
                    }) {
                        persist_job(&db, &rec).await;
                    }
                    return;
                }
            };
            if start_out.exit_code != 0 || start_out.timed_out {
                let msg = format!(
                    "Failed to start AKS cluster '{}' (exit={}).",
                    spec.cluster_name, start_out.exit_code
                );
                if let Some(rec) = registry.update(&cref, |job| {
                    if let Some(s) = job.steps.get_mut(1) {
                        s.status = StepStatus::Failed;
                        s.summary = msg.clone();
                        s.detail_log = redact_sensitive_output(&start_out.stderr);
                        s.duration_ms = Some(start_out.duration_ms);
                    }
                    job.status = String::from("failed");
                    job.finished_unix_s = Some(now_unix_s());
                    job.verification_summary = msg;
                }) {
                    persist_job(&db, &rec).await;
                }
                return;
            }
            if let Some(rec) = step_set(
                &registry,
                &cref,
                1,
                StepStatus::Completed,
                "AKS cluster started successfully (Running).",
                format!("az aks start succeeded in {}ms", start_out.duration_ms),
                Some(start_out.duration_ms),
                40,
            ) {
                persist_job(&db, &rec).await;
            }
        }
    } else if let Some(rec) = step_set(
        &registry,
        &cref,
        1,
        StepStatus::NeedsAttention,
        format!("Cluster current state is '{live_power}'. Continuing verification."),
        format!("powerState={live_power}"),
        Some(0),
        40,
    ) {
        persist_job(&db, &rec).await;
    }

    if cancel_flag.load(Ordering::SeqCst) {
        finish_cancelled(&registry, &db, &cref, 2).await;
        return;
    }

    // -------------------------------------------------------------------------
    // STEP 3: Supporting Azure Infrastructure (Terraform validation & optional apply)
    // -------------------------------------------------------------------------
    let mut tf_needs_binding = false;
    if spec.plan.supporting_resources.is_empty() {
        if let Some(rec) = step_set(
            &registry,
            &cref,
            2,
            StepStatus::Skipped,
            "No additional supporting Azure resources required; skipped.",
            "",
            Some(0),
            60,
        ) {
            persist_job(&db, &rec).await;
        }
    } else {
        if let Some(rec) = step_set(
            &registry,
            &cref,
            2,
            StepStatus::Running,
            format!(
                "Validating Terraform configuration for {} supporting resource(s)...",
                spec.plan.supporting_resources.len()
            ),
            "",
            None,
            50,
        ) {
            persist_job(&db, &rec).await;
        }

        let tf_init = run_cmd(
            "terraform",
            &["init", "-backend=false", "-input=false", "-no-color"],
            Some(&spec.bundle_dir),
            Duration::from_secs(180),
        )
        .await;

        match tf_init {
            Err(err) => {
                tf_needs_binding = true;
                if let Some(rec) = step_set(
                    &registry,
                    &cref,
                    2,
                    StepStatus::NeedsAttention,
                    "Terraform CLI not found; skipped automated supporting-resource validation.",
                    err,
                    None,
                    60,
                ) {
                    persist_job(&db, &rec).await;
                }
            }
            Ok(init_res) if init_res.exit_code != 0 || init_res.timed_out => {
                tf_needs_binding = true;
                if let Some(rec) = step_set(
                    &registry,
                    &cref,
                    2,
                    StepStatus::NeedsAttention,
                    format!(
                        "Terraform init did not complete (exit={}). Check network and provider configuration in the bundle path.",
                        init_res.exit_code
                    ),
                    format!("{}\n{}", init_res.stdout, init_res.stderr),
                    Some(init_res.duration_ms),
                    60,
                ) {
                    persist_job(&db, &rec).await;
                }
            }
            Ok(init_res) => {
                let tf_val = run_cmd(
                    "terraform",
                    &["validate", "-no-color"],
                    Some(&spec.bundle_dir),
                    Duration::from_secs(60),
                )
                .await;
                match tf_val {
                    Ok(val_res) if val_res.exit_code == 0 => {
                        let tfvars_exists = spec.bundle_dir.join("terraform.tfvars").is_file();
                        if spec.apply_changes
                            && tfvars_exists
                            && spec.plan.pending_binding_fields.is_empty()
                        {
                            let plan_res = run_cmd(
                                "terraform",
                                &["plan", "-input=false", "-no-color", "-out=tfplan"],
                                Some(&spec.bundle_dir),
                                Duration::from_secs(300),
                            )
                            .await;
                            match plan_res {
                                Ok(pr) if pr.exit_code == 0 => {
                                    let apply_res = run_change(
                                        (&db, &spec, "apply_supporting_resources"),
                                        "terraform",
                                        &[
                                            "apply",
                                            "-input=false",
                                            "-auto-approve",
                                            "-no-color",
                                            "tfplan",
                                        ],
                                        Some(&spec.bundle_dir),
                                        Duration::from_secs(600),
                                    )
                                    .await;
                                    match apply_res {
                                        Ok(ar) if ar.exit_code == 0 => {
                                            if let Some(rec) = step_set(
                                                &registry,
                                                &cref,
                                                2,
                                                StepStatus::Completed,
                                                "Terraform apply for supporting Azure resources completed.",
                                                ar.stdout,
                                                Some(init_res.duration_ms + val_res.duration_ms + pr.duration_ms + ar.duration_ms),
                                                60,
                                            ) {
                                                persist_job(&db, &rec).await;
                                            }
                                        }
                                        Ok(ar) => {
                                            let msg = format!("Terraform apply failed (exit={})", ar.exit_code);
                                            if let Some(rec) = registry.update(&cref, |job| {
                                                if let Some(s) = job.steps.get_mut(2) {
                                                    s.status = StepStatus::Failed;
                                                    s.summary = msg.clone();
                                                    s.detail_log = redact_sensitive_output(&format!("{}\n{}", ar.stdout, ar.stderr));
                                                    s.duration_ms = Some(ar.duration_ms);
                                                }
                                                job.status = String::from("failed");
                                                job.finished_unix_s = Some(now_unix_s());
                                                job.verification_summary = msg;
                                            }) {
                                                persist_job(&db, &rec).await;
                                            }
                                            return;
                                        }
                                        Err(e) => {
                                            step_set(&registry, &cref, 2, StepStatus::Failed, e.clone(), e.clone(), None, 60);
                                            if let Some(rec) = registry.update(&cref, |job| {
                                                job.status = String::from("failed");
                                                job.finished_unix_s = Some(now_unix_s());
                                                job.verification_summary = e;
                                            }) {
                                                persist_job(&db, &rec).await;
                                            }
                                            return;
                                        }
                                    }
                                }
                                Ok(pr) => {
                                    tf_needs_binding = true;
                                    if let Some(rec) = step_set(
                                        &registry,
                                        &cref,
                                        2,
                                        StepStatus::NeedsAttention,
                                        "Terraform syntax validation passed, but plan requires additional environment variable bindings.",
                                        format!("{}\n{}", pr.stdout, pr.stderr),
                                        Some(init_res.duration_ms + val_res.duration_ms + pr.duration_ms),
                                        60,
                                    ) {
                                        persist_job(&db, &rec).await;
                                    }
                                }
                                Err(e) => {
                                    tf_needs_binding = true;
                                    if let Some(rec) = step_set(
                                        &registry,
                                        &cref,
                                        2,
                                        StepStatus::NeedsAttention,
                                        e.clone(),
                                        e,
                                        None,
                                        60,
                                    ) {
                                        persist_job(&db, &rec).await;
                                    }
                                }
                            }
                        } else {
                            tf_needs_binding =
                                !spec.plan.pending_binding_fields.is_empty() || !tfvars_exists;
                            let note = if !spec.plan.pending_binding_fields.is_empty() {
                                format!(
                                    "Terraform syntax valid · Awaiting environment variable bindings ({})",
                                    spec.plan.pending_binding_fields.join(", ")
                                )
                            } else if !spec.apply_changes {
                                String::from("Terraform syntax validation passed (Dry-Run mode)")
                            } else {
                                String::from("Terraform syntax valid · Check supporting-resource variables file (terraform.tfvars)")
                            };
                            if let Some(rec) = step_set(
                                &registry,
                                &cref,
                                2,
                                if tf_needs_binding && spec.apply_changes {
                                    StepStatus::NeedsAttention
                                } else {
                                    StepStatus::Completed
                                },
                                note,
                                val_res.stdout,
                                Some(init_res.duration_ms + val_res.duration_ms),
                                60,
                            ) {
                                persist_job(&db, &rec).await;
                            }
                        }
                    }
                    Ok(val_res) => {
                        tf_needs_binding = true;
                        if let Some(rec) = step_set(
                            &registry,
                            &cref,
                            2,
                            StepStatus::NeedsAttention,
                            format!("Terraform validate warning (exit={})", val_res.exit_code),
                            format!("{}\n{}", val_res.stdout, val_res.stderr),
                            Some(init_res.duration_ms + val_res.duration_ms),
                            60,
                        ) {
                            persist_job(&db, &rec).await;
                        }
                    }
                    Err(err) => {
                        tf_needs_binding = true;
                        if let Some(rec) = step_set(
                            &registry,
                            &cref,
                            2,
                            StepStatus::NeedsAttention,
                            err.clone(),
                            err,
                            None,
                            60,
                        ) {
                            persist_job(&db, &rec).await;
                        }
                    }
                }
            }
        }
    }

    if cancel_flag.load(Ordering::SeqCst) {
        finish_cancelled(&registry, &db, &cref, 3).await;
        return;
    }

    // -------------------------------------------------------------------------
    // STEP 4: Deploy Observer manifests to Private AKS via `az aks command invoke`
    // -------------------------------------------------------------------------
    if !spec.apply_changes {
        if let Some(rec) = step_set(
            &registry,
            &cref,
            3,
            StepStatus::Skipped,
            "Dry-Run mode: skipped live cluster manifest apply.",
            format!(
                "bundle={}/observer_manifests.yaml",
                spec.bundle_dir.display()
            ),
            Some(0),
            85,
        ) {
            persist_job(&db, &rec).await;
        }
        if let Some(rec) = step_set(
            &registry,
            &cref,
            4,
            StepStatus::Skipped,
            "Dry-Run complete · Enable 'Apply to live Azure/AKS' to deploy and verify observer Pod readiness automatically.",
            "",
            Some(0),
            100,
        ) {
            persist_job(&db, &rec).await;
        }
        if let Some(rec) = registry.update(&cref, |job| {
            job.status = String::from("completed_dry_run");
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary =
                String::from("Preflight and bundle validation completed (no live mutations).");
        }) {
            persist_job(&db, &rec).await;
        }
        return;
    }

    if run_cmd_disabled {
        let msg = String::from(
            "Azure Run Command is disabled (disableRunCommand=true) on the target cluster. Apply the bundle via internal VNet runner or GitOps.",
        );
        if let Some(rec) = registry.update(&cref, |job| {
            if let Some(s) = job.steps.get_mut(3) {
                s.status = StepStatus::NeedsAttention;
                s.summary = msg.clone();
            }
            if let Some(s) = job.steps.get_mut(4) {
                s.status = StepStatus::Skipped;
                s.summary = String::from("Verification available after observer deployment");
            }
            job.status = String::from("needs_attention");
            job.progress_pct = 100;
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = msg;
        }) {
            persist_job(&db, &rec).await;
        }
        return;
    }

    if let Some(rec) = step_set(
        &registry,
        &cref,
        3,
        StepStatus::Running,
        "Applying observer manifest inside private AKS cluster...",
        "",
        None,
        72,
    ) {
        persist_job(&db, &rec).await;
    }

    let manifest_file = spec.bundle_dir.join("observer_manifests.yaml");
    let manifest_arg = manifest_file.to_string_lossy().to_string();
    let deploy_out = match run_change(
        (&db, &spec, "apply_observer_manifests"),
        "az",
        &[
            "aks",
            "command",
            "invoke",
            "--subscription",
            &spec.subscription_id,
            "--resource-group",
            &spec.resource_group,
            "--name",
            &spec.cluster_name,
            "--command",
            "kubectl apply -f observer_manifests.yaml",
            "--file",
            &manifest_arg,
            "-o",
            "json",
        ],
        Some(&spec.bundle_dir),
        Duration::from_secs(300),
    )
    .await
    {
        Ok(o) => o,
        Err(err) => {
            if let Some(rec) = registry.update(&cref, |job| {
                if let Some(s) = job.steps.get_mut(3) {
                    s.status = StepStatus::Failed;
                    s.summary =
                        String::from("Failed to execute private cluster deployment command");
                    s.detail_log = redact_sensitive_output(&err);
                }
                job.status = String::from("failed");
                job.finished_unix_s = Some(now_unix_s());
                job.verification_summary = err;
            }) {
                persist_job(&db, &rec).await;
            }
            return;
        }
    };

    if deploy_out.exit_code != 0 || deploy_out.timed_out {
        let msg = format!(
            "Cluster observer deployment command failed (exit={}).",
            deploy_out.exit_code
        );
        if let Some(rec) = registry.update(&cref, |job| {
            if let Some(s) = job.steps.get_mut(3) {
                s.status = StepStatus::Failed;
                s.summary = msg.clone();
                s.detail_log = redact_sensitive_output(&format!(
                    "{}\n{}",
                    deploy_out.stdout, deploy_out.stderr
                ));
                s.duration_ms = Some(deploy_out.duration_ms);
            }
            job.status = String::from("failed");
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = msg;
        }) {
            persist_job(&db, &rec).await;
        }
        return;
    }

    match parse_aks_command_invoke_result(&deploy_out.stdout) {
        Ok((0, logs)) => {
            if let Some(rec) = step_set(
                &registry,
                &cref,
                3,
                StepStatus::Completed,
                "Observer manifest applied (kubectl apply completed).",
                logs,
                Some(deploy_out.duration_ms),
                82,
            ) {
                persist_job(&db, &rec).await;
            }
        }
        Ok((inner_code, logs)) => {
            let msg =
                format!("In-cluster kubectl apply exited with error (inner_exit={inner_code}).");
            if let Some(rec) = registry.update(&cref, |job| {
                if let Some(s) = job.steps.get_mut(3) {
                    s.status = StepStatus::Failed;
                    s.summary = msg.clone();
                    s.detail_log = redact_sensitive_output(&logs);
                    s.duration_ms = Some(deploy_out.duration_ms);
                }
                job.status = String::from("failed");
                job.finished_unix_s = Some(now_unix_s());
                job.verification_summary = msg;
            }) {
                persist_job(&db, &rec).await;
            }
            return;
        }
        Err(err) => {
            if let Some(rec) = registry.update(&cref, |job| {
                if let Some(s) = job.steps.get_mut(3) {
                    s.status = StepStatus::Failed;
                    s.summary = err.clone();
                    s.detail_log = redact_sensitive_output(&deploy_out.stdout);
                    s.duration_ms = Some(deploy_out.duration_ms);
                }
                job.status = String::from("failed");
                job.finished_unix_s = Some(now_unix_s());
                job.verification_summary = err;
            }) {
                persist_job(&db, &rec).await;
            }
            return;
        }
    }

    if cancel_flag.load(Ordering::SeqCst) {
        finish_cancelled(&registry, &db, &cref, 4).await;
        return;
    }

    // -------------------------------------------------------------------------
    // STEP 5: Independent Effect Verification (Constitution Principle #8)
    // -------------------------------------------------------------------------
    // STEP 5: Independent Effect Verification (Constitution Principle #8)
    // Polls up to 6 attempts (60s) for Pod pull + readinessProbe, then collects
    // container logs on success or Pod/Events root-cause diagnosis on failure.
    // -------------------------------------------------------------------------
    if let Some(rec) = step_set(
        &registry,
        &cref,
        4,
        StepStatus::Running,
        "Running independent verification of observer Deployment and Pod readiness...",
        "",
        None,
        88,
    ) {
        persist_job(&db, &rec).await;
    }

    let verify_start = Instant::now();
    let verify_cmd = format!(
        "kubectl -n {} get deployment {} -o json",
        spec.observer_namespace, spec.observer_name
    );

    let mut ready_replicas: u64 = 0;
    let mut desired_replicas: u64 = 1;
    let mut last_deploy_summary = String::from("Checking Deployment status...");
    let mut last_deploy_logs = String::new();
    let mut verify_error: Option<String> = None;

    for attempt in 1_u8..=6 {
        if cancel_flag.load(Ordering::SeqCst) {
            finish_cancelled(&registry, &db, &cref, 4).await;
            return;
        }
        let vo = match run_cmd(
            "az",
            &[
                "aks",
                "command",
                "invoke",
                "--subscription",
                &spec.subscription_id,
                "--resource-group",
                &spec.resource_group,
                "--name",
                &spec.cluster_name,
                "--command",
                &verify_cmd,
                "-o",
                "json",
            ],
            None,
            Duration::from_secs(90),
        )
        .await
        {
            Ok(o) => o,
            Err(err) => {
                verify_error = Some(err);
                break;
            }
        };

        if vo.exit_code != 0 || vo.timed_out {
            verify_error = Some(format!(
                "Independent effect verification command failed (exit={}): {}",
                vo.exit_code,
                vo.stderr.trim()
            ));
            break;
        }

        match parse_aks_command_invoke_result(&vo.stdout) {
            Ok((0, logs)) => {
                last_deploy_logs = logs.clone();
                match evaluate_observer_deployment_readiness(&logs) {
                    Ok((ready, desired, summary)) => {
                        ready_replicas = ready;
                        desired_replicas = desired;
                        last_deploy_summary = summary;
                        if ready >= 1 {
                            break;
                        }
                    }
                    Err(err) => {
                        verify_error = Some(err);
                        break;
                    }
                }
            }
            Ok((code, logs)) => {
                last_deploy_logs = logs;
                verify_error = Some(format!(
                    "Independent verification kubectl query failed (inner_exit={code})"
                ));
                break;
            }
            Err(err) => {
                verify_error = Some(err);
                break;
            }
        }

        if attempt < 6 {
            let pct = 88 + attempt.saturating_mul(2).min(10);
            if let Some(rec) = step_set(
                &registry,
                &cref,
                4,
                StepStatus::Running,
                format!(
                    "Waiting for observer Pod startup and Readiness Probe ({attempt}/6 checks · ready {ready_replicas}/{desired_replicas})..."
                ),
                "",
                None,
                pct,
            ) {
                persist_job(&db, &rec).await;
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    }

    let total_verify_ms = u64::try_from(verify_start.elapsed().as_millis()).unwrap_or(u64::MAX);

    if ready_replicas >= 1 {
        // Collect live pod summary + container logs as independent verification evidence
        let evidence_cmd = format!(
            "kubectl -n {} get pods -o wide && echo '---OBSERVER-LOGS---' && kubectl -n {} logs deployment/{} --tail=12",
            spec.observer_namespace, spec.observer_namespace, spec.observer_name
        );
        let evidence_logs = match run_cmd(
            "az",
            &[
                "aks",
                "command",
                "invoke",
                "--subscription",
                &spec.subscription_id,
                "--resource-group",
                &spec.resource_group,
                "--name",
                &spec.cluster_name,
                "--command",
                &evidence_cmd,
                "-o",
                "json",
            ],
            None,
            Duration::from_secs(60),
        )
        .await
        {
            Ok(ev) if ev.exit_code == 0 => parse_aks_command_invoke_result(&ev.stdout)
                .map(|(_, l)| l)
                .unwrap_or_else(|_| last_deploy_logs.clone()),
            _ => last_deploy_logs.clone(),
        };

        let final_status = if tf_needs_binding {
            "completed_needs_attention"
        } else {
            "completed_verified"
        };
        let final_summary = if tf_needs_binding {
            format!(
                "Observer Pod readiness verified (ready {ready_replicas}/{desired_replicas}) · Note: Step 3 supporting Azure network Terraform bindings remain optional."
            )
        } else {
            format!(
                "Deployment and independent effect verification complete (ready {ready_replicas}/{desired_replicas} · observer running)"
            )
        };
        if let Some(rec) = registry.update(&cref, |job| {
            if let Some(s) = job.steps.get_mut(4) {
                s.status = StepStatus::Completed;
                s.summary = format!("{last_deploy_summary} · Observer Pod verified healthy");
                s.detail_log = redact_sensitive_output(&evidence_logs);
                s.duration_ms = Some(total_verify_ms);
            }
            job.status = String::from(final_status);
            job.progress_pct = 100;
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = final_summary;
        }) {
            persist_job(&db, &rec).await;
        }
    } else {
        // Automatically inspect Pod statuses and Kubernetes events to surface root cause in plain Korean
        let diag_cmd = format!(
            "kubectl -n {} get pods -o json && echo '---FDAI-EVENTS-SPLIT---' && kubectl -n {} get events --sort-by=.lastTimestamp | tail -n 12",
            spec.observer_namespace, spec.observer_namespace
        );
        let mut diag_log = last_deploy_logs.clone();
        let mut diagnosed_ko: Option<String> = None;

        if let Ok(dg) = run_cmd(
            "az",
            &[
                "aks",
                "command",
                "invoke",
                "--subscription",
                &spec.subscription_id,
                "--resource-group",
                &spec.resource_group,
                "--name",
                &spec.cluster_name,
                "--command",
                &diag_cmd,
                "-o",
                "json",
            ],
            None,
            Duration::from_secs(60),
        )
        .await
        {
            if dg.exit_code == 0 {
                if let Ok((_, raw_diag)) = parse_aks_command_invoke_result(&dg.stdout) {
                    let (pods_part, events_part) = raw_diag
                        .split_once("---FDAI-EVENTS-SPLIT---")
                        .unwrap_or((raw_diag.as_str(), ""));
                    diagnosed_ko = diagnose_pod_failure_ko(pods_part.trim(), events_part.trim());
                    diag_log = if events_part.trim().is_empty() {
                        raw_diag
                    } else {
                        format!("=== Kubernetes Events ===\n{}", events_part.trim())
                    };
                }
            }
        }

        let final_msg = if let Some(cause) = diagnosed_ko {
            cause
        } else if let Some(err) = verify_error {
            err
        } else {
            format!(
                "Observer manifest applied, but Pod is not yet ready ({ready_replicas}/{desired_replicas}). Inspect events in the execution log."
            )
        };

        if let Some(rec) = registry.update(&cref, |job| {
            if let Some(s) = job.steps.get_mut(4) {
                s.status = StepStatus::NeedsAttention;
                s.summary = final_msg.clone();
                s.detail_log = redact_sensitive_output(&diag_log);
                s.duration_ms = Some(total_verify_ms);
            }
            job.status = String::from("completed_needs_attention");
            job.progress_pct = 100;
            job.finished_unix_s = Some(now_unix_s());
            job.verification_summary = final_msg;
        }) {
            persist_job(&db, &rec).await;
        }
    }
}

#[must_use]
pub fn job_to_value(job: &PrivateAksJobRecord) -> Value {
    serde_json::to_value(job).unwrap_or_else(|_| json!({ "status": "serialization_error" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_token_rejects_shell_metacharacters_and_leading_dash() {
        assert!(is_safe_cli_token("aks-fdai-obstest-wus3"));
        assert!(is_safe_cli_token("00000000-0000-0000-0000-00000000a060"));
        assert!(!is_safe_cli_token("--evil"));
        assert!(!is_safe_cli_token("rg;rm -rf /"));
        assert!(!is_safe_cli_token("name$(whoami)"));
        assert!(!is_safe_cli_token(""));
    }

    #[test]
    fn redacts_tokens_and_private_keys_from_logs() {
        let raw = "ok line\nAuthorization: Bearer secret-jwt-123\naccess_token=abc\n-----BEGIN PRIVATE KEY-----\nfinal ok";
        let masked = redact_sensitive_output(raw);
        assert!(masked.contains("ok line"));
        assert!(masked.contains("final ok"));
        assert!(!masked.contains("secret-jwt-123"));
        assert!(!masked.contains("access_token=abc"));
        assert!(!masked.contains("BEGIN PRIVATE KEY"));
    }

    #[test]
    fn parses_aks_command_invoke_inner_exit_code_and_deployment_readiness() -> Result<(), String> {
        let fail_json = r#"{"exitCode": 1, "logs": "Error from server (Forbidden)"}"#;
        let (code, logs) = parse_aks_command_invoke_result(fail_json)?;
        assert_eq!(code, 1);
        assert!(logs.contains("Forbidden"));

        let deploy_ready =
            r#"{"spec":{"replicas":1},"status":{"readyReplicas":1,"availableReplicas":1}}"#;
        let (ready, desired, summary) = evaluate_observer_deployment_readiness(deploy_ready)?;
        assert_eq!(ready, 1);
        assert_eq!(desired, 1);
        assert!(summary.contains("ready 1/1"));
        Ok(())
    }

    #[test]
    fn job_registry_enforces_single_flight_lock_and_cancellation() -> Result<(), String> {
        let reg = PrivateAksJobRegistry::new();
        let spec = PrivateAksJobSpec {
            approval_id: String::from("aks-observer-test-123"),
            approved_by: String::from("local-console-operator"),
            approval_reason: String::from("관리자 확인 후 테스트 실행"),
            cluster_ref: String::from("aks-lock-test"),
            cluster_name: String::from("aks-lock-test"),
            resource_group: String::from("rg-test"),
            subscription_id: String::from("00000000-0000-0000-0000-00000000a060"),
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-test"),
            bundle_dir: PathBuf::from("/tmp/fdai-lock-test"),
            files_written: vec![String::from("plan.json")],
            plan: ConfiguredDeploymentPlan::default(),
            auto_start_stopped_cluster: true,
            apply_changes: false,
        };
        let (job, flag) = reg.try_register_job(&spec)?;
        assert_eq!(job.status, "running");
        assert!(job.approver_executor_separated);
        assert!(reg.try_register_job(&spec).is_err());
        assert!(reg.cancel("aks-lock-test"));
        assert!(flag.load(Ordering::SeqCst));
        Ok(())
    }

    #[test]
    fn detects_placeholder_digests_extracts_acr_and_diagnoses_pod_failures() {
        assert!(is_placeholder_observer_image(
            "ca0000000000acr.azurecr.io/fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        assert!(!is_placeholder_observer_image(
            "ca0000000000acr.azurecr.io/fdai/aks-observer@sha256:111dc7285fd59e95286293e8507c72a8b5873dc55957a630e30e2c1ca1548071"
        ));
        assert_eq!(
            extract_acr_name("ca0000000000acr.azurecr.io/fdai/aks-observer@sha256:111dc7285fd59e95286293e8507c72a8b5873dc55957a630e30e2c1ca1548071"),
            Some((
                String::from("ca0000000000acr"),
                String::from("ca0000000000acr.azurecr.io")
            ))
        );

        let pod_401 = r#"{"items":[{"status":{"phase":"Pending","containerStatuses":[{"state":{"waiting":{"reason":"ImagePullBackOff","message":"Back-off pulling image"}}}]}}]}"#;
        let ev_401 = "Warning Failed ... unexpected status ... 401 Unauthorized";
        let d1 = diagnose_pod_failure_ko(pod_401, ev_401).unwrap_or_default();
        assert!(d1.contains("401 Unauthorized"));
        assert!(d1.contains("AcrPull"));

        let pod_crash = r#"{"items":[{"status":{"phase":"Running","containerStatuses":[{"state":{"waiting":{"reason":"CrashLoopBackOff"}}}]}}]}"#;
        let d2 = diagnose_pod_failure_ko(pod_crash, "").unwrap_or_default();
        assert!(d2.contains("CrashLoopBackOff"));

        let pod_unsched = r#"{"items":[{"status":{"phase":"Pending","conditions":[{"reason":"Unschedulable","message":"0/1 nodes are available: untolerated taint"}]}}]}"#;
        let d3 = diagnose_pod_failure_ko(pod_unsched, "").unwrap_or_default();
        assert!(d3.contains("Unschedulable"));
    }
}
