// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Governed AI Model Provisioning Executor & T1 Periodic Latency/TTFT Auto-Router.
//!
//! Enforces FDAI Constitution safeguards:
//! - Dual keyless identity modes: Signed-In User (`az`/delegated) or FDAI Managed Identity.
//! - Single-flight logical-target lock per Cognitive Services account during provisioning.
//! - The signed-in Owner who confirms the plan is the approver. The Console then creates the
//!   deployments itself, outside Thor and the isolated executor.
//! - The emergency stop, and a stored record before each deployment (`direct_change`).
//! - Independent post-deploy verification (`provisioningState == "Succeeded"` + synthetic `"OK"` probe).
//! - Atomic mode-0600 `resolved-models-local.json` updates & durable PostgreSQL `state_kv` audit receipts.
//! - Opt-in periodic T1 latency/TTFT probing (default OFF unless enabled; 30-3600s) that steers
//!   `"auto"` narrator chat directly to the fastest healthy T1 (`nano` or `mini`) deployment.

use fdai_http_runtime::model_provisioning::{
    classify_arm_provision_error, compute_t1_routing_snapshot_with_t1_policy, ArmDeploymentSpec,
    AzureAuthMode, CognitiveAccountInfo, LatencyProbeSample, T1RoutingSnapshot, PROBE_WINDOW_SIZE,
};
use fdai_http_runtime::model_routing_policy::{
    is_deep_reasoning_family, snapshot_passive_circuits, ModelRoutingTransitionAudit,
    DEFAULT_T1_MAX_TOTAL_P50_MS, MAX_T1_MAX_TOTAL_P50_MS, MAX_TRANSITION_HISTORY,
    MIN_T1_MAX_TOTAL_P50_MS,
};
use fdai_http_runtime::{AzureOpenAiConfig, KeylessAzureAdapter};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{RwLock, Semaphore};

use super::direct_change::{allowed, StartedChange};
use crate::db::{cell_str, DbHandle};
use crate::running_jobs::{ask_to_stop, saved_jobs, RunningJob, Which};
use fdai_adapter_postgres::pg_quote_literal;

pub const EXECUTOR_IDENTITY: &str = "fdai-model-provision-executor";
pub const T1_ROUTING_STATE_KEY: &str = "conversation:t1-mini-routing:v1";
pub const MODEL_ROUTING_TRANSITIONS_KEY: &str = "conversation:model-routing-transitions:v1";
pub const T1_PROBE_CONFIG_KEY: &str = "settings:models:t1_probe_config";
pub const T1_PROBE_HISTORY_KEY: &str = "settings:models:t1_probe_history";

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn shared_cloud_adapter() -> Result<&'static KeylessAzureAdapter, String> {
    static ADAPTER: OnceLock<Result<KeylessAzureAdapter, String>> = OnceLock::new();
    match ADAPTER.get_or_init(|| KeylessAzureAdapter::try_new(None).map_err(String::from)) {
        Ok(a) => Ok(a),
        Err(e) => Err(e.clone()),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelProvisionItemResult {
    pub deployment_name: String,
    pub publisher: String,
    pub family: String,
    pub version: String,
    pub tier: String,
    pub sku_name: String,
    pub capacity_tpm: u64,
    pub is_partner: bool,
    pub status: String,
    pub provisioning_state: Option<String>,
    pub probe_ok: Option<bool>,
    pub probe_total_ms: Option<u64>,
    pub probe_ttft_ms: Option<u64>,
    /// A stable code of [`classify_arm_provision_error`] that the screen explains.
    #[serde(default)]
    pub reason_code: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelProvisionJobRecord {
    pub job_id: String,
    pub account_name: String,
    pub account_kind: String,
    pub resource_group: String,
    pub location: String,
    pub auth_mode: String,
    pub approved_by: String,
    pub executor_identity: String,
    pub status: String,
    pub started_at_epoch_secs: u64,
    pub finished_at_epoch_secs: Option<u64>,
    pub total_count: usize,
    pub succeeded_count: usize,
    #[serde(default)]
    pub skipped_count: usize,
    pub failed_count: usize,
    pub items: Vec<ModelProvisionItemResult>,
    /// The new deployment that chat uses from now on, because no model was connected before.
    #[serde(default)]
    pub chat_model: Option<String>,
    /// Command for an Azure administrator when the identity may not create models.
    #[serde(default)]
    pub grant_command: Option<String>,
    pub summary: String,
}

/// Saves a new deployment (endpoint, name) as the chat model. The caller owns the settings.
pub type ConnectChat = Box<
    dyn FnOnce(String, String) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send>>
        + Send,
>;

/// The roles that let an identity call models, and create them. The installer grants the second one on
/// the account that it created.
pub const MODEL_USER_ROLE: &str = "Cognitive Services OpenAI User";
pub const MODEL_MANAGER_ROLE: &str = "Cognitive Services OpenAI Contributor";

/// The command that gives this service a role on an account. Outside Azure the service runs as the
/// person who is signed in, so the role is for that person.
#[must_use]
pub fn grant_command(role: &str, account_id: &str) -> Option<String> {
    if !fdai_contracts::runtime_settings::is_deployed_venue() {
        return Some(format!(
            "az role assignment create --assignee \"$(az ad signed-in-user show --query id -o tsv)\" --role \"{role}\" --scope \"{account_id}\""
        ));
    }
    let client = std::env::var("AZURE_CLIENT_ID").ok()?;
    let client = client.trim();
    (!client.is_empty() && client.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| {
        format!("az role assignment create --assignee \"{client}\" --role \"{role}\" --scope \"{account_id}\"")
    })
}

/// Creates a model. When the quota is smaller than the approved size, it tries once with the smallest
/// useful size.
async fn create_within_quota(
    adapter: &KeylessAzureAdapter,
    subscription_id: &str,
    account: &CognitiveAccountInfo,
    spec: &mut ArmDeploymentSpec,
    mode: AzureAuthMode,
    bearer: Option<&str>,
) -> Result<Value, String> {
    const SMALLEST_TPM: u64 = 10_000;
    let first = adapter.create_and_wait_deployment(subscription_id, account, spec, mode, bearer).await;
    match first {
        Err(err)
            if spec.capacity_tpm > SMALLEST_TPM
                && classify_arm_provision_error(&err).0 == "skipped_quota_exceeded" =>
        {
            spec.capacity_tpm = SMALLEST_TPM;
            adapter.create_and_wait_deployment(subscription_id, account, spec, mode, bearer).await
        }
        other => other,
    }
}

#[derive(Clone, Default)]
pub struct ModelProvisionJobRegistry {
    jobs: Arc<Mutex<BTreeMap<String, ModelProvisionJobRecord>>>,
    cancel_flags: Arc<Mutex<BTreeMap<String, Arc<AtomicBool>>>>,
    active_accounts: Arc<Mutex<BTreeMap<String, String>>>,
}

impl ModelProvisionJobRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn list_all(&self) -> Vec<ModelProvisionJobRecord> {
        let Ok(guard) = self.jobs.lock() else {
            return Vec::new();
        };
        let mut out: Vec<ModelProvisionJobRecord> = guard.values().cloned().collect();
        out.sort_by(|a, b| b.started_at_epoch_secs.cmp(&a.started_at_epoch_secs));
        out.truncate(20);
        out
    }

    pub fn get(&self, job_id: &str) -> Option<ModelProvisionJobRecord> {
        let Ok(guard) = self.jobs.lock() else {
            return None;
        };
        guard.get(job_id).cloned()
    }

    pub fn cancel(&self, job_id: &str) -> bool {
        let Ok(guard) = self.cancel_flags.lock() else {
            return false;
        };
        if let Some(flag) = guard.get(job_id) {
            flag.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    pub fn try_acquire_account(&self, account_key: &str, job_id: &str) -> Result<(), String> {
        let mut guard = self
            .active_accounts
            .lock()
            .map_err(|_| String::from("lock poisoned"))?;
        if let Some(existing) = guard.get(account_key) {
            eprintln!("models: {existing} already works on this account");
            return Err(String::from(ALREADY_RUNNING));
        }
        guard.insert(account_key.to_string(), job_id.to_string());
        Ok(())
    }

    pub fn release_account(&self, account_key: &str) {
        if let Ok(mut guard) = self.active_accounts.lock() {
            guard.remove(account_key);
        }
    }

    pub fn upsert_job(&self, rec: ModelProvisionJobRecord) {
        if let Ok(mut guard) = self.jobs.lock() {
            guard.insert(rec.job_id.clone(), rec);
        }
    }

    fn keep_cancel_flag(&self, job_id: &str, flag: &Arc<AtomicBool>) {
        if let Ok(mut guard) = self.cancel_flags.lock() {
            guard.insert(job_id.to_string(), Arc::clone(flag));
        }
    }
}

/// Two jobs never work on one account at the same time, also not from two Consoles.
pub const ALREADY_RUNNING: &str = "another job creates models in this account";
const JOB_KEYS: &str = "settings:models:provision:job:";

/// The latest jobs of all Consoles. The one that works here is shown from memory.
pub async fn list_jobs(db: &DbHandle, registry: &ModelProvisionJobRegistry) -> Vec<ModelProvisionJobRecord> {
    let mut jobs = registry.list_all();
    for saved in saved_jobs(db, JOB_KEYS, 20).await.unwrap_or_default() {
        let Ok(mut job) = serde_json::from_value::<ModelProvisionJobRecord>(saved.job) else { continue };
        if job.status == "interrupted" {
            job.summary = String::from("작업하던 콘솔이 멈춰 결과를 알 수 없습니다. Azure에서 확인하세요.");
        }
        if jobs.iter().all(|here| here.job_id != job.job_id) {
            jobs.push(job);
        }
    }
    jobs.sort_by(|a, b| b.started_at_epoch_secs.cmp(&a.started_at_epoch_secs));
    jobs.truncate(20);
    jobs
}

/// Asks the Console that works on this job to stop.
pub async fn cancel_job(db: &DbHandle, registry: &ModelProvisionJobRegistry, job_id: &str) -> bool {
    let here = registry.cancel(job_id);
    here || ask_to_stop(db, Which::Job(job_id)).await.unwrap_or(false)
}

fn default_max_total_p50_ms() -> u64 {
    DEFAULT_T1_MAX_TOTAL_P50_MS
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T1ProbeConfig {
    pub enabled: bool,
    pub interval_seconds: u64,
    pub auth_mode: String,
    #[serde(default = "default_max_total_p50_ms")]
    pub max_total_p50_ms: u64,
    #[serde(default)]
    pub priority_order: Vec<String>,
    pub updated_at_epoch_secs: u64,
}

impl Default for T1ProbeConfig {
    fn default() -> Self {
        let env_enabled = std::env::var("FDAI_T1_MINI_PROBE_ENABLED")
            .ok()
            .is_some_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            });
        let env_interval = std::env::var("FDAI_NARRATOR_PROBE_INTERVAL_SECONDS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|s| s.clamp(30, 3600))
            .unwrap_or(300);
        Self {
            enabled: env_enabled,
            interval_seconds: env_interval,
            auth_mode: String::from("auto"),
            max_total_p50_ms: DEFAULT_T1_MAX_TOTAL_P50_MS,
            priority_order: Vec::new(),
            updated_at_epoch_secs: 0,
        }
    }
}

static T1_ROUTING_MEM_CACHE: OnceLock<RwLock<Option<T1RoutingSnapshot>>> = OnceLock::new();
static T1_PROBE_IN_FLIGHT: OnceLock<AtomicBool> = OnceLock::new();

fn routing_cache() -> &'static RwLock<Option<T1RoutingSnapshot>> {
    T1_ROUTING_MEM_CACHE.get_or_init(|| RwLock::new(None))
}

fn probe_in_flight() -> &'static AtomicBool {
    T1_PROBE_IN_FLIGHT.get_or_init(|| AtomicBool::new(false))
}

/// Locates `resolved-models-local.json` (or `LLM_RESOLVED_MODELS_PATH`) in the workspace.
#[must_use]
pub fn resolve_models_manifest_path(workspace_root: &Path) -> PathBuf {
    if let Ok(p) = std::env::var("LLM_RESOLVED_MODELS_PATH") {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let local = workspace_root.join("resolved-models-local.json");
    if local.is_file() {
        return local;
    }
    let prod = workspace_root.join("resolved-models.json");
    if prod.is_file() {
        return prod;
    }
    local
}

/// Atomically writes JSON to `path` with mode 0600 on Unix.
pub fn atomic_write_json_0600(path: &Path, val: &Value) -> Result<(), String> {
    let serialized = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serialized.as_bytes()).map_err(|e| format!("write tmp failed: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("atomic rename failed: {e}"))?;
    Ok(())
}

async fn read_state_kv_json(db: &DbHandle, key: &str) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    let sql = format!(
        "SELECT value FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(key)
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    let raw = res.rows.first().map(|r| cell_str(r, 0))?;
    serde_json::from_str::<Value>(&raw).ok()
}

pub async fn load_t1_probe_config(db: &DbHandle) -> T1ProbeConfig {
    let mut cfg = T1ProbeConfig::default();
    if let Some(v) = read_state_kv_json(db, T1_PROBE_CONFIG_KEY).await {
        if let Some(en) = v.get("enabled").and_then(Value::as_bool) {
            cfg.enabled = en;
        }
        if let Some(iv) = v.get("interval_seconds").and_then(Value::as_u64) {
            cfg.interval_seconds = iv.clamp(30, 3600);
        }
        if let Some(am) = v.get("auth_mode").and_then(Value::as_str) {
            cfg.auth_mode = AzureAuthMode::parse(am).as_str().to_string();
        }
        if let Some(ms) = v.get("max_total_p50_ms").and_then(Value::as_u64) {
            cfg.max_total_p50_ms = ms.clamp(MIN_T1_MAX_TOTAL_P50_MS, MAX_T1_MAX_TOTAL_P50_MS);
        }
        if let Some(arr) = v.get("priority_order").and_then(Value::as_array) {
            cfg.priority_order = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(32)
                .collect();
        }
        if let Some(ts) = v.get("updated_at_epoch_secs").and_then(Value::as_u64) {
            cfg.updated_at_epoch_secs = ts;
        }
    }
    cfg
}

async fn upsert_kv_audited(
    db: &DbHandle,
    key: &str,
    val: &Value,
    action: &str,
) -> Result<(), String> {
    let idem = format!("{action}-{}", now_epoch_secs());
    db.execute_audited_kv_mutation(key, &val.to_string(), EXECUTOR_IDENTITY, action, &idem)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub async fn save_t1_probe_config(db: &DbHandle, cfg: &T1ProbeConfig) -> Result<bool, String> {
    if !db.is_configured() || !db.settings_mutations_allowed() {
        return Ok(false);
    }
    let payload = serde_json::to_value(cfg).map_err(|e| e.to_string())?;
    upsert_kv_audited(
        db,
        T1_PROBE_CONFIG_KEY,
        &payload,
        "settings.models.t1_probe_config",
    )
    .await?;
    Ok(true)
}

pub async fn load_latest_t1_routing_snapshot(db: &DbHandle) -> Option<T1RoutingSnapshot> {
    if let Some(cached) = routing_cache().read().await.clone() {
        return Some(cached);
    }
    let v = read_state_kv_json(db, T1_ROUTING_STATE_KEY).await?;
    let snap = serde_json::from_value::<T1RoutingSnapshot>(v).ok()?;
    *routing_cache().write().await = Some(snap.clone());
    Some(snap)
}

pub async fn load_recent_routing_transitions(db: &DbHandle) -> Vec<ModelRoutingTransitionAudit> {
    read_state_kv_json(db, MODEL_ROUTING_TRANSITIONS_KEY)
        .await
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// Recomputes the T1 routing snapshot from currently deployed candidates, persisted probe history,
/// live passive circuits, and operator priority/threshold settings without firing live probes.
pub async fn recompute_t1_routing_snapshot(
    workspace_root: &Path,
    db: &DbHandle,
    cfg: &T1ProbeConfig,
    persist_and_sync: bool,
    reset_hysteresis: bool,
) -> T1RoutingSnapshot {
    let candidates = collect_t1_probe_candidates(workspace_root, db).await;
    let history: BTreeMap<String, Vec<LatencyProbeSample>> =
        read_state_kv_json(db, T1_PROBE_HISTORY_KEY)
            .await
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
    let prev_dec = if reset_hysteresis {
        None
    } else {
        load_latest_t1_routing_snapshot(db)
            .await
            .and_then(|s| s.profile_selections.get("t1.standard").cloned())
    };
    let passive_circuits = snapshot_passive_circuits();
    let now = now_epoch_secs();
    let snap = compute_t1_routing_snapshot_with_t1_policy(
        cfg.enabled,
        cfg.interval_seconds,
        now,
        &candidates,
        &history,
        &passive_circuits,
        prev_dec.as_ref(),
        &cfg.priority_order,
        cfg.max_total_p50_ms,
    );
    *routing_cache().write().await = Some(snap.clone());
    if persist_and_sync {
        if db.is_configured() && db.settings_mutations_allowed() {
            if let Ok(snap_val) = serde_json::to_value(&snap) {
                let _ = upsert_kv_audited(
                    db,
                    T1_ROUTING_STATE_KEY,
                    &snap_val,
                    "settings.models.t1_routing",
                )
                .await;
            }
        }
        if is_narrator_auto_mode() {
            sync_auto_selected_narrator_to_manifest(workspace_root, &snap);
        }
    }
    snap
}

/// Adds the models that this process can already answer with. An installation in Azure has no model
/// manifest, so its only model is known from the settings alone.
fn add_connected_models(
    out: &mut Vec<(String, String, String, String, String)>,
    connected: impl IntoIterator<Item = (String, String)>,
) {
    for (deployment, endpoint) in connected {
        let (deployment, endpoint) = (deployment.trim(), endpoint.trim().trim_end_matches('/'));
        if deployment.is_empty()
            || endpoint.is_empty()
            || out.iter().any(|known| known.0.eq_ignore_ascii_case(deployment))
        {
            continue;
        }
        let sub_class = if deployment.to_ascii_lowercase().contains("nano") { "nano" } else { "mini" };
        out.push((
            deployment.to_string(),
            deployment.to_string(),
            String::from("OpenAI"),
            endpoint.to_string(),
            sub_class.to_string(),
        ));
    }
}

/// Collects all verifiable T1 (`nano` + `mini`) candidate deployments from `resolved-models-local.json`,
/// PostgreSQL custom deployments, and the model that this process is connected to.
pub async fn collect_t1_probe_candidates(
    workspace_root: &Path,
    db: &DbHandle,
) -> Vec<(String, String, String, String, String)> {
    let mut out: Vec<(String, String, String, String, String)> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    let default_ep = fdai_contracts::runtime_settings::var("AZURE_OPENAI_ENDPOINT")
        .ok()
        .or_else(|| fdai_contracts::runtime_settings::var("FDAI_LLM_ENDPOINT").ok())
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty());

    let manifest_path = resolve_models_manifest_path(workspace_root);
    let mut manifest_ep = default_ep.clone();
    if let Ok(raw) = std::fs::read_to_string(&manifest_path) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
            if manifest_ep.is_none() {
                manifest_ep = parsed
                    .pointer("/narrator/endpoint")
                    .or_else(|| parsed.pointer("/narrator_candidates/0/endpoint"))
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_end_matches('/').to_string())
                    .filter(|s| !s.is_empty());
            }
            if let Some(arr) = parsed.get("narrator_candidates").and_then(Value::as_array) {
                for item in arr {
                    let dep = item
                        .get("deployment")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .unwrap_or("");
                    let ep = item
                        .get("endpoint")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().trim_end_matches('/'))
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .or_else(|| manifest_ep.clone())
                        .unwrap_or_default();
                    if dep.is_empty() || ep.is_empty() || !seen.insert(dep.to_ascii_lowercase()) {
                        continue;
                    }
                    let fam = item
                        .get("family")
                        .and_then(Value::as_str)
                        .unwrap_or(dep)
                        .to_string();
                    if is_deep_reasoning_family(&fam) {
                        continue;
                    }
                    let pub_name = item
                        .get("publisher")
                        .and_then(Value::as_str)
                        .unwrap_or("OpenAI")
                        .to_string();
                    let sub_class = if fam.to_ascii_lowercase().contains("nano") {
                        String::from("nano")
                    } else {
                        String::from("mini")
                    };
                    out.push((dep.to_string(), fam, pub_name, ep, sub_class));
                }
            }
            if let Some(nar) = parsed.get("narrator").filter(|v| v.is_object()) {
                let dep = nar
                    .get("deployment")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                let ep = nar
                    .get("endpoint")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_end_matches('/'))
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .or_else(|| manifest_ep.clone())
                    .unwrap_or_default();
                if !dep.is_empty() && !ep.is_empty() && seen.insert(dep.to_ascii_lowercase()) {
                    let fam = nar
                        .get("family")
                        .and_then(Value::as_str)
                        .unwrap_or(dep)
                        .to_string();
                    if !is_deep_reasoning_family(&fam) {
                        let sub_class = if fam.to_ascii_lowercase().contains("nano") {
                            String::from("nano")
                        } else {
                            String::from("mini")
                        };
                        out.push((dep.to_string(), fam, String::from("OpenAI"), ep, sub_class));
                    }
                }
            }
        }
    }

    // Also include T1 deployments registered/provisioned in state_kv
    if db.is_configured() {
        let sql = "SELECT value FROM state_kv WHERE key LIKE 'settings:models:deployment:%' ORDER BY updated_at DESC LIMIT 50";
        if let Ok(res) = db.query_single_readonly(sql).await {
            for row in &res.rows {
                let raw = cell_str(row, 0);
                let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                if v.get("deleted").and_then(Value::as_bool).unwrap_or(false) {
                    continue;
                }
                let tier = v.get("tier").and_then(Value::as_str).unwrap_or("");
                let fam = v.get("family").and_then(Value::as_str).unwrap_or("");
                if tier != "T1"
                    || fam.to_ascii_lowercase().contains("embedding")
                    || is_deep_reasoning_family(fam)
                {
                    continue;
                }
                let dep = v
                    .get("deployment_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                let ep = v
                    .get("endpoint")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_end_matches('/'))
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .or_else(|| manifest_ep.clone())
                    .unwrap_or_default();
                if dep.is_empty() || ep.is_empty() || !seen.insert(dep.to_ascii_lowercase()) {
                    continue;
                }
                let pub_name = v
                    .get("publisher")
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI")
                    .to_string();
                let sub_class = if fam.to_ascii_lowercase().contains("nano") {
                    String::from("nano")
                } else {
                    String::from("mini")
                };
                out.push((dep.to_string(), fam.to_string(), pub_name, ep, sub_class));
            }
        }
    }

    let installed = |name: &str| fdai_contracts::runtime_settings::installed_value(name);
    add_connected_models(
        &mut out,
        AzureOpenAiConfig::from_env().map(|cfg| (cfg.deployment, cfg.endpoint)).into_iter().chain(
            installed("AZURE_OPENAI_DEPLOYMENT_NAME")
                .zip(installed("AZURE_OPENAI_ENDPOINT").or_else(|| installed("FDAI_LLM_ENDPOINT"))),
        ),
    );
    out
}

/// Checks if the operator pinned a specific narrator deployment or left it in `"auto"` mode.
fn is_narrator_auto_mode() -> bool {
    !fdai_contracts::runtime_settings::var("FDAI_NARRATOR_AUTO_SELECT").is_ok_and(|raw| {
        matches!(raw.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no")
    })
}

/// Updates `resolved-models-local.json`'s `narrator_auto_selected` pointer so live chat
/// automatically selects the fastest healthy T1 (`nano` / `mini`) deployment on the next turn.
fn sync_auto_selected_narrator_to_manifest(workspace_root: &Path, snap: &T1RoutingSnapshot) {
    let manifest_path = resolve_models_manifest_path(workspace_root);
    let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
        return;
    };
    let Ok(mut parsed) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let Some(obj) = parsed.as_object_mut() else {
        return;
    };
    if let (Some(dep), Some(ep)) = (&snap.selected_deployment, &snap.selected_endpoint) {
        obj.insert(
            String::from("narrator_auto_selected"),
            json!({
                "deployment": dep,
                "family": snap.selected_family,
                "endpoint": ep,
                "selection_reason": snap.selection_reason,
                "p50_ms": snap.selected_p50_ms,
                "ttft_p50_ms": snap.selected_ttft_p50_ms,
                "updated_at_epoch_secs": snap.updated_at_epoch_secs
            }),
        );
    }
    if !snap.profile_selections.is_empty() {
        let mut profiles_map = serde_json::Map::new();
        for (prof, dec) in &snap.profile_selections {
            if let (Some(dep), Some(ep)) = (&dec.selected_deployment, &dec.selected_endpoint) {
                profiles_map.insert(
                    prof.clone(),
                    json!({
                        "deployment": dep,
                        "family": dec.selected_family,
                        "publisher": dec.selected_publisher,
                        "endpoint": ep,
                        "priority_rank": dec.priority_rank,
                        "selection_reason": dec.reason,
                        "p50_ms": dec.p50_ms,
                        "ttft_p50_ms": dec.ttft_p50_ms,
                        "last_switch_epoch_secs": dec.last_switch_epoch_secs,
                        "updated_at_epoch_secs": snap.updated_at_epoch_secs
                    }),
                );
            }
        }
        if !profiles_map.is_empty() {
            obj.insert(
                String::from("profile_auto_selected"),
                Value::Object(profiles_map),
            );
        }
    }
    if obj.contains_key("narrator_auto_selected") || obj.contains_key("profile_auto_selected") {
        let _ = atomic_write_json_0600(&manifest_path, &parsed);
    }
}

/// Merges newly provisioned deployments into `resolved-models-local.json` atomically.
fn merge_provisioned_deployments_into_manifest(
    workspace_root: &Path,
    account: &CognitiveAccountInfo,
    succeeded_items: &[ModelProvisionItemResult],
) {
    if succeeded_items.is_empty() {
        return;
    }
    let manifest_path = resolve_models_manifest_path(workspace_root);
    let mut parsed: Value = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| {
            json!({
                "schema_version": "1.0.0",
                "region": account.location,
                "capabilities": {},
                "narrator_candidates": [],
                "reasoner_primary_candidates": []
            })
        });
    let Some(obj) = parsed.as_object_mut() else {
        return;
    };

    let nar_arr = obj
        .entry(String::from("narrator_candidates"))
        .or_insert_with(|| json!([]));
    if let Some(arr) = nar_arr.as_array_mut() {
        for item in succeeded_items.iter().filter(|i| i.tier == "T1") {
            let exists = arr.iter().any(|c| {
                c.get("deployment")
                    .and_then(Value::as_str)
                    .is_some_and(|d| d.eq_ignore_ascii_case(&item.deployment_name))
            });
            if !exists {
                arr.push(json!({
                    "deployment": item.deployment_name,
                    "family": item.family,
                    "version": item.version,
                    "publisher": item.publisher,
                    "sku": item.sku_name,
                    "capacity_tpm": item.capacity_tpm,
                    "endpoint": account.endpoint,
                    "api_version": "2024-10-21"
                }));
            }
        }
    }

    let t2_arr = obj
        .entry(String::from("reasoner_primary_candidates"))
        .or_insert_with(|| json!([]));
    if let Some(arr) = t2_arr.as_array_mut() {
        for item in succeeded_items
            .iter()
            .filter(|i| i.tier == "T2" && !i.is_partner)
        {
            let exists = arr.iter().any(|c| {
                c.get("deployment")
                    .and_then(Value::as_str)
                    .is_some_and(|d| d.eq_ignore_ascii_case(&item.deployment_name))
            });
            if !exists {
                arr.push(json!({
                    "deployment": item.deployment_name,
                    "family": item.family,
                    "version": item.version,
                    "publisher": item.publisher,
                    "sku": item.sku_name,
                    "capacity_tpm": item.capacity_tpm,
                    "endpoint": account.endpoint
                }));
            }
        }
    }

    let caps_obj = obj
        .entry(String::from("capabilities"))
        .or_insert_with(|| json!({}));
    if let Some(caps) = caps_obj.as_object_mut() {
        for item in succeeded_items
            .iter()
            .filter(|i| i.tier == "T2" && i.is_partner)
        {
            caps.entry(String::from("t2.reasoner.secondary"))
                .or_insert_with(|| {
                    json!({
                        "deployment": item.deployment_name,
                        "family": item.family,
                        "version": item.version,
                        "publisher": item.publisher,
                        "sku": item.sku_name,
                        "capacity_tpm": item.capacity_tpm,
                        "endpoint": account.endpoint,
                        "status": "resolved"
                    })
                });
        }
    }

    let _ = atomic_write_json_0600(&manifest_path, &parsed);
}

/// Runs one bounded synthetic `"OK"` latency/TTFT probe cycle across all configured T1 (`nano`+`mini`)
/// deployments, persists the updated `T1RoutingSnapshot`, and updates `narrator_auto_selected` when in auto mode.
pub async fn run_t1_probe_cycle_once(
    workspace_root: &Path,
    db: &DbHandle,
    override_auth_mode: Option<AzureAuthMode>,
) -> Result<T1RoutingSnapshot, String> {
    if probe_in_flight()
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        if let Some(existing) = load_latest_t1_routing_snapshot(db).await {
            return Ok(existing);
        }
        return Err(String::from("T1 latency probe is already running."));
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            probe_in_flight().store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard;

    let cfg = load_t1_probe_config(db).await;
    let mode = override_auth_mode.unwrap_or_else(|| AzureAuthMode::parse(&cfg.auth_mode));
    let candidates = collect_t1_probe_candidates(workspace_root, db).await;
    let adapter = shared_cloud_adapter()?;

    let mut history: BTreeMap<String, Vec<LatencyProbeSample>> =
        read_state_kv_json(db, T1_PROBE_HISTORY_KEY)
            .await
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();

    let sem = Arc::new(Semaphore::new(4));
    let mut handles = Vec::with_capacity(candidates.len());
    for (dep, _fam, _pub_name, ep, _sub_class) in &candidates {
        let sem_c = Arc::clone(&sem);
        let dep_c = dep.clone();
        let ep_c = ep.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem_c.acquire().await.ok();
            let az_cfg = AzureOpenAiConfig {
                endpoint: ep_c,
                deployment: dep_c.clone(),
                api_version: String::from("2024-10-21"),
                token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
            };
            let sample = adapter.probe_deployment_latency(&az_cfg, mode).await;
            (dep_c, sample)
        }));
    }

    for h in handles {
        if let Ok((dep_name, sample)) = h.await {
            let entry = history.entry(dep_name).or_default();
            entry.push(sample);
            if entry.len() > PROBE_WINDOW_SIZE {
                let drain_n = entry.len() - PROBE_WINDOW_SIZE;
                entry.drain(0..drain_n);
            }
        }
    }

    let now = now_epoch_secs();
    let prev_dec = load_latest_t1_routing_snapshot(db)
        .await
        .and_then(|s| s.profile_selections.get("t1.standard").cloned());
    let passive_circuits = snapshot_passive_circuits();
    let snap = compute_t1_routing_snapshot_with_t1_policy(
        true,
        cfg.interval_seconds,
        now,
        &candidates,
        &history,
        &passive_circuits,
        prev_dec.as_ref(),
        &cfg.priority_order,
        cfg.max_total_p50_ms,
    );

    *routing_cache().write().await = Some(snap.clone());

    if db.is_configured() && db.settings_mutations_allowed() {
        if let Ok(hist_val) = serde_json::to_value(&history) {
            let _ = upsert_kv_audited(
                db,
                T1_PROBE_HISTORY_KEY,
                &hist_val,
                "settings.models.t1_probe_history",
            )
            .await;
        }
        if let Ok(snap_val) = serde_json::to_value(&snap) {
            let _ = upsert_kv_audited(
                db,
                T1_ROUTING_STATE_KEY,
                &snap_val,
                "settings.models.t1_routing",
            )
            .await;
        }
        if !snap.recent_transitions.is_empty() {
            let mut log: Vec<ModelRoutingTransitionAudit> =
                read_state_kv_json(db, MODEL_ROUTING_TRANSITIONS_KEY)
                    .await
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
            log.extend(snap.recent_transitions.iter().cloned());
            if log.len() > MAX_TRANSITION_HISTORY {
                let drop_n = log.len() - MAX_TRANSITION_HISTORY;
                log.drain(0..drop_n);
            }
            if let Ok(log_val) = serde_json::to_value(&log) {
                let _ = upsert_kv_audited(
                    db,
                    MODEL_ROUTING_TRANSITIONS_KEY,
                    &log_val,
                    "settings.models.routing_transitions",
                )
                .await;
            }
        }
    }

    use_measured_models(workspace_root, &snap);
    Ok(snap)
}

/// Chat reads its model from a file of this container, so each Console writes the choice into its own.
fn use_measured_models(workspace_root: &Path, snap: &T1RoutingSnapshot) {
    let should_sync_manifest = snap.selection_reason == "latency"
        || snap.selection_reason.starts_with("policy:")
        || !snap.profile_selections.is_empty();
    if is_narrator_auto_mode() && should_sync_manifest {
        sync_auto_selected_narrator_to_manifest(workspace_root, snap);
    }
}

/// Takes over the choice of the Console that measures the models.
async fn follow_measured_models(workspace_root: &Path, db: &DbHandle) {
    let shared = read_state_kv_json(db, T1_ROUTING_STATE_KEY).await.and_then(|found| serde_json::from_value::<T1RoutingSnapshot>(found).ok());
    let Some(shared) = shared else { return };
    let mut held = routing_cache().write().await;
    if held.as_ref().is_none_or(|held| shared.updated_at_epoch_secs > held.updated_at_epoch_secs) {
        *held = Some(shared.clone());
        drop(held);
        use_measured_models(workspace_root, &shared);
    }
}

/// Spawns the opt-in background T1 latency/TTFT probe loop (default OFF until enabled in settings or env).
pub fn spawn_t1_latency_probe_worker(workspace_root: PathBuf, db: DbHandle) {
    tokio::spawn(async move {
        let mut last_run_epoch: u64 = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let cfg = load_t1_probe_config(&db).await;
            if !cfg.enabled {
                continue;
            }
            // Each measurement asks every model, so one Console does it for all.
            if !crate::shared_work::is_mine() {
                follow_measured_models(&workspace_root, &db).await;
                continue;
            }
            let now = now_epoch_secs();
            if now.saturating_sub(last_run_epoch) < cfg.interval_seconds {
                continue;
            }
            last_run_epoch = now;
            let _ = run_t1_probe_cycle_once(&workspace_root, &db, None).await;
        }
    });
}

/// The new deployment that can answer in chat: one that replied, else the first one.
fn first_chat_model(created: &[ModelProvisionItemResult]) -> Option<String> {
    let mut fast = created.iter().filter(|i| i.tier == "T1" && !i.is_partner);
    let first = fast.clone().next();
    fast.find(|i| i.probe_ok == Some(true)).or(first).map(|i| i.deployment_name.clone())
}

/// Starts a governed, asynchronous batch ARM model provisioning job with single-flight lock,
/// independent `provisioningState == "Succeeded"` verification, synthetic `"OK"` probe, and audit persistence.
#[allow(clippy::too_many_arguments)]
pub async fn start_governed_provision_job(
    registry: ModelProvisionJobRegistry,
    workspace_root: PathBuf,
    db: DbHandle,
    subscription_id: String,
    account: CognitiveAccountInfo,
    specs: Vec<ArmDeploymentSpec>,
    auth_mode: AzureAuthMode,
    delegated_arm_bearer: Option<String>,
    approved_by: String,
    connect_chat: Option<ConnectChat>,
) -> Result<ModelProvisionJobRecord, String> {
    if specs.is_empty() {
        return Err(String::from("No model deployment targets specified."));
    }
    let approver = approved_by.trim();
    if approver.is_empty() || approver.eq_ignore_ascii_case(EXECUTOR_IDENTITY) {
        return Err(String::from(
            "Approver (approved_by) must be a valid operator identity distinct from the executor (fdai-model-provision-executor).",
        ));
    }
    let refused = |why: String| format!("No model deployment was started: {why}.");
    allowed(&db).await.map_err(refused)?;
    let account_key = format!("{subscription_id}/{}/{}", account.resource_group, account.name).to_ascii_lowercase();
    // Two accounts can start in the same second.
    let short = &fdai_contracts::digest::sha256_hex_raw(account_key.as_bytes())[..6];
    let job_id = format!("model-prov-{}-{short}", now_epoch_secs());
    registry.try_acquire_account(&account_key, &job_id)?;
    let running = match RunningJob::start(&db, &format!("models:{account_key}"), &job_id).await {
        Ok(Some(running)) => running,
        other => {
            registry.release_account(&account_key);
            return Err(match other {
                Err(e) => refused(format!("it could not be checked whether another job runs ({e})")),
                Ok(_) => String::from(ALREADY_RUNNING),
            });
        }
    };

    let initial_items: Vec<ModelProvisionItemResult> = specs
        .iter()
        .map(|s| ModelProvisionItemResult {
            deployment_name: s.deployment_name.clone(),
            publisher: s.publisher.clone(),
            family: s.family.clone(),
            version: s.version.clone(),
            tier: s.tier.clone(),
            sku_name: s.sku_name.clone(),
            capacity_tpm: s.capacity_tpm,
            is_partner: s.is_partner,
            status: String::from("pending"),
            provisioning_state: None,
            probe_ok: None,
            probe_total_ms: None,
            probe_ttft_ms: None,
            reason_code: None,
            message: String::from("대기 중"),
        })
        .collect();

    let record = ModelProvisionJobRecord {
        job_id: job_id.clone(),
        account_name: account.name.clone(),
        account_kind: account.kind.clone(),
        resource_group: account.resource_group.clone(),
        location: account.location.clone(),
        auth_mode: auth_mode.as_str().to_string(),
        approved_by: approver.to_string(),
        executor_identity: EXECUTOR_IDENTITY.to_string(),
        status: String::from("running"),
        started_at_epoch_secs: now_epoch_secs(),
        finished_at_epoch_secs: None,
        total_count: specs.len(),
        succeeded_count: 0,
        skipped_count: 0,
        failed_count: 0,
        items: initial_items,
        chat_model: None,
        grant_command: None,
        summary: format!("{}개 모델 배포 프로비저닝 시작", specs.len()),
    };

    // Nothing starts before it is stored what will be created and who approved it.
    let job_key = format!("{JOB_KEYS}{job_id}");
    if let Err(e) =
        upsert_kv_audited(&db, &job_key, &json!(record), "settings.models.provision_job").await
    {
        registry.release_account(&account_key);
        return Err(refused(format!("the approval could not be stored ({e})")));
    }
    registry.upsert_job(record.clone());
    let cancel_flag = running.stop_flag();
    registry.keep_cancel_flag(&job_id, &cancel_flag);

    let reg_bg = registry.clone();
    let rec_bg = record.clone();
    tokio::spawn(async move {
        let mut current = rec_bg;
        let adapter_res = shared_cloud_adapter();
        let mut succeeded_list: Vec<ModelProvisionItemResult> = Vec::new();

        for (idx, planned) in specs.iter().enumerate() {
            let mut spec = planned.clone();
            if cancel_flag.load(Ordering::SeqCst) {
                if let Some(item) = current.items.get_mut(idx) {
                    item.status = String::from("cancelled");
                    item.message = String::from("운영자 요청으로 취소되었습니다.");
                }
                continue;
            }
            if let Some(item) = current.items.get_mut(idx) {
                item.status = String::from("provisioning");
                item.message = format!(
                    "ARM 배포 생성 중 ({}, {}K TPM)...",
                    spec.sku_name,
                    spec.capacity_tpm / 1000
                );
            }
            reg_bg.upsert_job(current.clone());
            running.show(json!(current));

            let adapter = match adapter_res {
                Ok(a) => a,
                Err(ref e) => {
                    if let Some(item) = current.items.get_mut(idx) {
                        item.status = String::from("failed");
                        item.message = e.clone();
                    }
                    current.failed_count += 1;
                    continue;
                }
            };

            let about = json!({
                "approved_by": current.approved_by,
                "subscription_id": subscription_id,
                "account_id": account.id,
                "target_arm_id": account.id,
                "deployment": spec,
            });
            let kind = ("model-deployment-change", EXECUTOR_IDENTITY);
            let reference = (current.job_id.as_str(), spec.deployment_name.as_str());
            let started = match StartedChange::start(&db, kind, reference, about).await {
                Ok(started) => started,
                Err(e) => {
                    if let Some(item) = current.items.get_mut(idx) {
                        item.status = String::from("failed");
                        item.message = e;
                    }
                    current.failed_count += 1;
                    continue;
                }
            };
            let bearer = delegated_arm_bearer.as_deref();
            let created =
                create_within_quota(adapter, &subscription_id, &account, &mut spec, auth_mode, bearer).await;
            // An error can also mean that the wait ended, so it does not prove that nothing changed.
            let state = if created.is_ok() { "succeeded" } else { "failed_or_unknown" };
            started.end(&db, state, json!({ "error": created.as_ref().err() })).await;
            match created {
                Ok(_arm_val) => {
                    // Independent post-deploy inference verification ("OK" probe) for OpenAI & T1 lightweight models
                    let probe_eligible = !account.endpoint.is_empty()
                        && (!spec.is_partner
                            || (spec.tier == "T1" && !is_deep_reasoning_family(&spec.family)));
                    let probe_sample = if probe_eligible {
                        let az_cfg = AzureOpenAiConfig {
                            endpoint: account.endpoint.clone(),
                            deployment: spec.deployment_name.clone(),
                            api_version: String::from("2024-10-21"),
                            token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
                        };
                        Some(adapter.probe_deployment_latency(&az_cfg, auth_mode).await)
                    } else {
                        None
                    };

                    let mut item_done = None;
                    if let Some(item) = current.items.get_mut(idx) {
                        item.status = String::from("succeeded");
                        item.capacity_tpm = spec.capacity_tpm;
                        item.provisioning_state = Some(String::from("Succeeded"));
                        if let Some(ref ps) = probe_sample {
                            item.probe_ok = Some(ps.ok);
                            item.probe_total_ms = ps.total_ms;
                            item.probe_ttft_ms = ps.ttft_ms;
                            item.message = if ps.ok {
                                format!(
                                    "ARM Succeeded · OK 프로브 통과 ({}ms / TTFT {}ms)",
                                    ps.total_ms.unwrap_or(0),
                                    ps.ttft_ms.unwrap_or(0)
                                )
                            } else {
                                format!(
                                    "ARM Succeeded · 초기 추론 프로브 대기 중 ({})",
                                    ps.error.as_deref().unwrap_or("warmup")
                                )
                            };
                        } else {
                            item.message = String::from("ARM Succeeded (Foundry 파트너 배포 완료)");
                        }
                        item_done = Some(item.clone());
                    }
                    current.succeeded_count += 1;

                    // Persist into settings:models:deployment:{id} so UI catalog immediately reflects it
                    if db.is_configured() && db.settings_mutations_allowed() {
                        let dep_record = json!({
                            "deployment_id": spec.deployment_name,
                            "publisher": spec.publisher,
                            "family": spec.family,
                            "version": spec.version,
                            "deployment_name": spec.deployment_name,
                            "tier": spec.tier,
                            "capability_role": if spec.tier == "T1" {
                                "t1.narrator"
                            } else if spec.is_partner {
                                "t2.reasoner.secondary"
                            } else {
                                "t2.reasoner.primary"
                            },
                            "sku": spec.sku_name,
                            "capacity_tpm": spec.capacity_tpm,
                            "endpoint": account.endpoint,
                            "account_name": account.name,
                            "resource_group": account.resource_group,
                            "provisioning_state": "Succeeded",
                            "provisioned_by_mode": auth_mode.as_str(),
                            "approved_by": current.approved_by,
                            "executor": EXECUTOR_IDENTITY,
                            "status": "active",
                            "source": "azure-arm-provisioned"
                        });
                        let _ = upsert_kv_audited(
                            &db,
                            &format!("settings:models:deployment:{}", spec.deployment_name),
                            &dep_record,
                            "settings.models.deployment_provisioned",
                        )
                        .await;
                    }
                    if let Some(done) = item_done {
                        succeeded_list.push(done);
                    }
                }
                Err(err) => {
                    let (reason_code, is_skip) = classify_arm_provision_error(&err);
                    if reason_code == "permission_denied" {
                        current.grant_command = grant_command(MODEL_MANAGER_ROLE, &account.id);
                    }
                    if let Some(item) = current.items.get_mut(idx) {
                        item.reason_code = Some(reason_code.to_string());
                    }
                    if is_skip {
                        if let Some(item) = current.items.get_mut(idx) {
                            item.status = String::from("skipped");
                            item.provisioning_state = Some(reason_code.to_string());
                            item.message = format!("예외 건너뜀({reason_code}): {err}");
                        }
                        current.skipped_count += 1;
                    } else {
                        if let Some(item) = current.items.get_mut(idx) {
                            item.status = String::from("failed");
                            item.provisioning_state = Some(String::from("Failed"));
                            item.message = err;
                        }
                        current.failed_count += 1;
                    }
                }
            }
            reg_bg.upsert_job(current.clone());
            running.show(json!(current));
        }

        if !succeeded_list.is_empty() {
            merge_provisioned_deployments_into_manifest(&workspace_root, &account, &succeeded_list);
        }
        // Without a model, chat returns a fixed text only. A connected model is never replaced here.
        if let (Some(connect), Some(name)) = (connect_chat, first_chat_model(&succeeded_list)) {
            if AzureOpenAiConfig::from_env().is_none() {
                match connect(account.endpoint.clone(), name.clone()).await {
                    // A console outside Azure keeps the model of its own environment.
                    Ok(()) => current.chat_model = AzureOpenAiConfig::from_env().map(|_| name),
                    Err(e) => eprintln!("the new model {name} was not connected to chat: {e}"),
                }
            }
        }

        current.finished_at_epoch_secs = Some(now_epoch_secs());
        current.status = if cancel_flag.load(Ordering::SeqCst) {
            String::from("cancelled")
        } else if current.failed_count == 0 && current.skipped_count == 0 {
            String::from("completed")
        } else if current.failed_count == 0 && current.succeeded_count > 0 {
            String::from("completed_with_skips")
        } else if current.succeeded_count > 0 {
            String::from("partial_success")
        } else if current.failed_count == 0 && current.skipped_count > 0 {
            String::from("skipped")
        } else {
            String::from("failed")
        };
        current.summary = format!(
            "완료: 성공 {}건 · 건너뜀 {}건 · 실패 {}건 (전체 {}건)",
            current.succeeded_count,
            current.skipped_count,
            current.failed_count,
            current.total_count
        );

        reg_bg.upsert_job(current.clone());
        if db.is_configured() && db.settings_mutations_allowed() {
            if let Ok(v) = serde_json::to_value(&current) {
                let _ = upsert_kv_audited(
                    &db,
                    &format!("{JOB_KEYS}{}", current.job_id),
                    &v,
                    "settings.models.provision_job_done",
                )
                .await;
            }
        }
        reg_bg.release_account(&account_key);
        drop(running);

        // If any T1 deployment succeeded, run an immediate probe cycle to refresh latency rankings
        if succeeded_list.iter().any(|i| i.tier == "T1") {
            let _ = run_t1_probe_cycle_once(&workspace_root, &db, Some(auth_mode)).await;
        }
    });

    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::model_routing_policy::PassiveCircuitState;

    #[test]
    fn the_only_connected_model_is_a_fast_model_once() {
        let mut out = Vec::new();
        add_connected_models(&mut out, []);
        assert!(out.is_empty(), "without a model the screen must still say that one is missing");
        let one = ("fdai-t1-a".to_string(), "https://one.openai.azure.com/".to_string());
        add_connected_models(&mut out, [one.clone(), one, ("b".into(), String::new())]);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].0.as_str(), out[0].3.as_str()), ("fdai-t1-a", "https://one.openai.azure.com"));
    }

    #[test]
    fn policy_routing_pins_primary_fails_over_on_429_and_syncs_profile_manifest() {
        let now = 50_000_u64;
        let meta = vec![
            (
                "fdai-t1-gpt-6-luna".to_string(),
                "gpt-6-luna".to_string(),
                "OpenAI".to_string(),
                "https://ep.openai.azure.com".to_string(),
                "mini".to_string(),
            ),
            (
                "fdai-t1-gpt-5.6-luna".to_string(),
                "gpt-5.6-luna".to_string(),
                "OpenAI".to_string(),
                "https://ep.openai.azure.com".to_string(),
                "mini".to_string(),
            ),
            (
                "fdai-t1-gpt-4.1-nano".to_string(),
                "gpt-4.1-nano".to_string(),
                "OpenAI".to_string(),
                "https://ep.openai.azure.com".to_string(),
                "nano".to_string(),
            ),
        ];
        let mut hist = BTreeMap::new();
        for (dep, tot, ttft) in [
            ("fdai-t1-gpt-6-luna", 1420_u64, 1100_u64),
            ("fdai-t1-gpt-5.6-luna", 1150_u64, 900_u64),
            ("fdai-t1-gpt-4.1-nano", 940_u64, 750_u64),
        ] {
            hist.insert(
                dep.to_string(),
                vec![LatencyProbeSample {
                    timestamp_epoch_secs: now - 10,
                    ok: true,
                    total_ms: Some(tot),
                    ttft_ms: Some(ttft),
                    status_code: Some(200),
                    error: None,
                }],
            );
        }

        // Healthy initial cycle: default T1 priority picks gpt-6-luna; custom order overrides to gpt-5.6-luna.
        let snap1 = compute_t1_routing_snapshot_with_t1_policy(
            true,
            300,
            now,
            &meta,
            &hist,
            &BTreeMap::new(),
            None,
            &[],
            2500,
        );
        assert_eq!(
            snap1.selected_deployment.as_deref(),
            Some("fdai-t1-gpt-6-luna")
        );
        assert_eq!(
            snap1.candidates.first().and_then(|c| c.priority_rank),
            Some(1)
        );

        // Passive 429 trips gpt-6-luna -> immediate failover to gpt-5.6-luna with transition audit.
        let mut passive = BTreeMap::new();
        passive.insert(
            "fdai-t1-gpt-6-luna".to_string(),
            PassiveCircuitState {
                circuit_open_until_epoch: now + 120,
                last_status_code: Some(429),
                consecutive_failures: 1,
                consecutive_successes: 0,
                last_updated_epoch: now,
                recent_total_ms: vec![],
                recent_ttft_ms: vec![],
            },
        );
        let prev_dec = snap1.profile_selections.get("t1.standard");
        let snap2 = compute_t1_routing_snapshot_with_t1_policy(
            true,
            300,
            now + 5,
            &meta,
            &hist,
            &passive,
            prev_dec,
            &[],
            2500,
        );
        assert_eq!(
            snap2.selected_deployment.as_deref(),
            Some("fdai-t1-gpt-5.6-luna")
        );
        assert_eq!(snap2.selection_reason, "policy:http_429");
        assert!(snap2
            .recent_transitions
            .iter()
            .any(|t| t.profile == "t1.standard" && t.reason == "http_429"));

        // Verify manifest sync persists narrator_auto_selected atomically.
        let tmp_dir =
            std::env::temp_dir().join(format!("fdai-routing-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let manifest = tmp_dir.join("resolved-models-local.json");
        let _ = std::fs::write(&manifest, "{}");
        sync_auto_selected_narrator_to_manifest(&tmp_dir, &snap2);
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(
            written
                .pointer("/narrator_auto_selected/deployment")
                .and_then(Value::as_str),
            Some("fdai-t1-gpt-5.6-luna")
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    /// Asks for one deployment. The account does not exist, so a test must never get past the guard.
    async fn ask(registry: &ModelProvisionJobRegistry, db: DbHandle) -> Result<ModelProvisionJobRecord, String> {
        let account: CognitiveAccountInfo = serde_json::from_value(json!({
            "id": "account-1", "name": "account-1", "resource_group": "rg", "location": "westus3",
            "kind": "AIServices", "endpoint": "", "supports_partner_models": false, "local_auth_enabled": false
        }))
        .map_err(|e| e.to_string())?;
        let spec: ArmDeploymentSpec = serde_json::from_value(json!({
            "deployment_name": "one", "publisher": "OpenAI", "model_format": "OpenAI", "family": "one",
            "version": "1", "sku_name": "Standard", "capacity_tpm": 1000, "tier": "T2", "is_partner": false
        }))
        .map_err(|e| e.to_string())?;
        let subscription = String::from("00000000-0000-0000-0000-000000000001");
        let (root, mode) = (std::env::temp_dir(), AzureAuthMode::parse("auto"));
        let approver = String::from("person-a");
        start_governed_provision_job(
            registry.clone(), root, db, subscription, account, vec![spec], mode, None, approver, None,
        )
        .await
    }

    #[test]
    fn chat_gets_a_new_fast_model_that_replied() {
        let item = |name: &str, tier: &str, partner: bool, ok: Option<bool>| ModelProvisionItemResult {
            deployment_name: name.into(), publisher: "OpenAI".into(), family: name.into(), version: "1".into(),
            tier: tier.into(), sku_name: "GlobalStandard".into(), capacity_tpm: 10_000, is_partner: partner,
            status: "succeeded".into(), provisioning_state: None, probe_ok: ok, probe_total_ms: None,
            probe_ttft_ms: None, reason_code: None, message: String::new(),
        };
        let deep = item("deep", "T2", false, Some(true));
        let other = item("other", "T1", true, Some(true));
        let slow = item("slow", "T1", false, Some(false));
        let good = item("good", "T1", false, Some(true));
        assert_eq!(first_chat_model(&[deep.clone(), other.clone()]), None);
        assert_eq!(first_chat_model(&[deep, other, slow.clone()]).as_deref(), Some("slow"));
        assert_eq!(first_chat_model(&[slow, good]).as_deref(), Some("good"));
    }

    #[tokio::test]
    async fn no_model_deployment_starts_without_a_database() {
        let registry = ModelProvisionJobRegistry::new();
        let refused = ask(&registry, DbHandle::from_dsn_opt(None, true)).await.unwrap_err();
        assert!(refused.contains("the emergency stop is not readable"), "{refused}");
        assert!(registry.list_all().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_model_deployment_obeys_the_emergency_stop_and_needs_a_stored_approval() {
        use fdai_agents::promotion::KILL_SWITCH_KEY;
        let graph = crate::repos::test_graph::TestGraph::create("model_jobs", &[], &[]).await;
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
                   updated_at timestamptz NOT NULL DEFAULT now()); \
                 INSERT INTO state_kv (key, value) VALUES ('{KILL_SWITCH_KEY}', '{{\"stopped\": true}}')"
            ))
            .await;
        let registry = ModelProvisionJobRegistry::new();
        let refused = ask(&registry, graph.writable()).await.unwrap_err();
        assert!(refused.contains("an operator stopped all changes"), "{refused}");

        graph.run("DELETE FROM state_kv").await;
        // This handle may only read. The second try shows that the account is free again.
        for _ in 0..2 {
            let refused = ask(&registry, graph.db.clone()).await.unwrap_err();
            assert!(refused.contains("it could not be checked whether another job runs"), "{refused}");
        }
        assert!(registry.list_all().is_empty());
        graph.remove().await;
    }
}
