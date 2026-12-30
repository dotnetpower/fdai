// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Outbound Lifecycle Hub polling, cryptographic Plan verification, 7-safeguard rollout/rollback,
//! independent health observation, crash-safe resume, and a durable signed report outbox.

use crate::agent_runtime::{backoff_delay, jitter_unit, touch_heartbeat, AgentLiveness, DEFAULT_MAX_BACKOFF_SECS};
use crate::azure_auth::{AzureTokenProvider, NoopTokenProvider};
use crate::executor::{format_pinned_image_ref, WorkloadExecutor};
use crate::journal::{
    AgentTransitionJournal, PendingReport, TransitionPhase, TransitionRecord,
    DEFAULT_MAX_TERMINAL_TRANSITIONS,
};
use crate::key_store::{load_installation_keypair, KeySourceOptions};
use crate::lifecycle_commands::{verify_active_commands, CommandEnforcement, VerifiedCommandSet};
use crate::plan_verifier::{
    canonical_json_bytes, is_valid_k8s_namespace, is_valid_sha256_digest, verify_signed_plan,
    LocalEffectBoundary, SignedUpgradePlan, DEFAULT_CLOCK_SKEW_SECS,
};
use fdai_http_runtime::axum::body::Bytes;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::ring::signature::Ed25519KeyPair;
use fdai_http_runtime::ServiceHttpConnector;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_HTTP_BODY_BYTES: usize = 256 * 1024;
/// Reports that keep failing for this many deliveries are dropped (logged) to bound the outbox.
const MAX_REPORT_SEND_ATTEMPTS: u64 = 1000;
const HEALTH_OBSERVE_TIMEOUT_SECS: u64 = 30;
const STANDARD_COMPONENTS: [&str; 3] = ["console-v1", "core-control-plane", "operator-service"];

/// Images of a release that no running app uses: the first migrates the database, the second is this agent.
const MIGRATOR_COMPONENT: &str = "pg-migrator";
const AGENT_COMPONENT: &str = "lifecycle-agent";

/// The images of a release that belong to running apps.
fn app_images(images: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    images
        .iter()
        .filter(|(comp, _)| !matches!(comp.as_str(), MIGRATOR_COMPONENT | AGENT_COMPONENT))
        .map(|(comp, digest)| (comp.clone(), digest.clone()))
        .collect()
}

type HubHttpClient = Client<ServiceHttpConnector, Full<Bytes>>;

#[derive(Clone, Debug)]
pub struct ReconcilerConfig {
    pub hub_url: String,
    pub installation_id: String,
    pub namespace: String,
    pub registry_prefix: String,
    pub pinned_hub_key_id: String,
    pub pinned_hub_public_key_b64: String,
    pub allowed_entities: BTreeSet<String>,
    pub journal_path: PathBuf,
    pub key_file: PathBuf,
    pub poll_interval_secs: u64,
    pub rollout_timeout_secs: u64,
    pub dry_run_only: bool,
    pub max_cycles: Option<u64>,
    /// Additional trusted Hub keys (`kid` -> b64) for rotation (current + next).
    pub trusted_hub_keys: BTreeMap<String, String>,
    pub clock_skew_secs: u64,
    /// Touched after every successful daemon cycle (liveness for exec probes).
    pub heartbeat_file: Option<PathBuf>,
    pub max_terminal_transitions: usize,
    pub max_backoff_secs: u64,
    /// Pull Hub lifecycle commands (suppression / authority lowering / break-glass / kill
    /// switch) every cycle. On by default; `FDAI_AGENT_COMMAND_PULL=0` disables (CLI).
    pub command_pull_enabled: bool,
    /// Stage 3 switch (`FDAI_AGENT_REQUIRE_SIGNATURE_V2=1`): require v2 domain-tagged signatures
    /// on Plans and entitlement handoffs. Defaults to false for Stage 1 backward compatibility.
    pub require_domain_tagged_signatures: bool,
}

impl Default for ReconcilerConfig {
    fn default() -> Self {
        Self {
            hub_url: String::new(),
            installation_id: String::new(),
            namespace: String::from("fdai"),
            registry_prefix: String::new(),
            pinned_hub_key_id: String::new(),
            pinned_hub_public_key_b64: String::new(),
            allowed_entities: BTreeSet::new(),
            journal_path: PathBuf::from(".fdai/agent-journal.json"),
            key_file: PathBuf::from(".fdai/agent.pkcs8"),
            poll_interval_secs: 30,
            rollout_timeout_secs: 300,
            dry_run_only: false,
            max_cycles: None,
            trusted_hub_keys: BTreeMap::new(),
            clock_skew_secs: DEFAULT_CLOCK_SKEW_SECS,
            heartbeat_file: None,
            max_terminal_transitions: DEFAULT_MAX_TERMINAL_TRANSITIONS,
            max_backoff_secs: DEFAULT_MAX_BACKOFF_SECS,
            command_pull_enabled: true,
            require_domain_tagged_signatures: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReconcileOutcome {
    Idle,
    AlreadyApplied {
        plan_id: String,
        target_release_id: String,
    },
    Rejected {
        plan_id: String,
        reason_code: String,
    },
    DryRunVerified {
        plan_id: String,
        target_release_id: String,
    },
    Applied {
        plan_id: String,
        target_release_id: String,
    },
    RolledBack {
        plan_id: String,
        reason_code: String,
    },
    Failed {
        plan_id: String,
        reason_code: String,
    },
    /// A verified Hub lifecycle command (kill switch / suppression window) blocks new plan
    /// applications; `reason_code` is `suppressed_by_command:<command_id>`.
    Suppressed {
        plan_id: String,
        reason_code: String,
    },
}

/// Result of one `commands/active` pull.
#[derive(Debug)]
enum CommandFetch {
    Verified(VerifiedCommandSet),
    /// Older Hub without the command channel (HTTP 404).
    Unsupported,
}

pub struct AgentReconciler {
    config: ReconcilerConfig,
    keypair: Ed25519KeyPair,
    hub_token_provider: Arc<dyn AzureTokenProvider>,
    hub_api_resource: Option<String>,
    /// Pooled Hub HTTP client shared by every request of this reconciler.
    http: HubHttpClient,
    liveness: Arc<AgentLiveness>,
    /// Logged once when an older Hub answers 404 on the command channel.
    command_unsupported_logged: AtomicBool,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn build_hub_http_client() -> HubHttpClient {
    fdai_http_runtime::build_service_http_client(Duration::from_secs(10), 2, Duration::from_secs(90))
}

/// Checks the images of a plan at the registry that they come from, and returns the digest of each image's
/// signature by image digest. The plan already pins every image by digest under the Hub's own signature.
/// Therefore a registry that this network can't reach doesn't stop the update, but a missing or wrong
/// signature does.
async fn checked_signatures(
    release_id: &str,
    source_registry: Option<&str>,
    images: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, String> {
    use fdai_http_runtime::image_signature::{
        expected_signer, release_must_be_signed, unsigned_images_allowed, verify_images, SignatureError,
    };
    let Some(registry) = source_registry.map(|host| host.trim().to_ascii_lowercase()).filter(|host| !host.is_empty())
    else {
        return Ok(BTreeMap::new());
    };
    if !release_must_be_signed(release_id) {
        return Ok(BTreeMap::new());
    }
    let images: Vec<_> = images.iter().map(|(comp, digest)| (format!("fdai-{comp}"), digest.clone())).collect();
    match verify_images(&registry, &images, &expected_signer()).await {
        Ok(signatures) => Ok(signatures),
        Err((image, error)) if unsigned_images_allowed() || matches!(error, SignatureError::Unreachable(..)) => {
            eprintln!("[fdai-agent] WARNING: the image signature was not checked for {image}: {error}");
            Ok(BTreeMap::new())
        }
        Err((image, error)) => Err(format!("{image}: {error}")),
    }
}

fn validate_hub_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(String::from("--hub-url is required"));
    }
    if !fdai_contracts::loopback::is_https_or_loopback_http_url(trimmed) {
        return Err(format!("non-loopback --hub-url must use https:// (got: {trimmed})"));
    }
    Ok(trimmed.to_string())
}

async fn http_request(
    client: &HubHttpClient,
    method: &str,
    url: &str,
    body: Option<Vec<u8>>,
    extra_headers: &[(&str, &str)],
    bearer_token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let mut builder = HyperRequest::builder()
        .method(method)
        .uri(url)
        .header("accept", "application/json");
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    if let Some(tok) = bearer_token {
        let trimmed = tok.trim();
        if !trimmed.is_empty() && !trimmed.bytes().any(|b| b < 32 || b == 127) {
            builder = builder.header("authorization", format!("Bearer {trimmed}"));
        }
    }
    let req = builder
        .body(Full::new(Bytes::from(body.unwrap_or_default())))
        .map_err(|e| format!("failed to build HTTP request: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(15), client.request(req))
        .await
        .map_err(|_| format!("HTTP request to {url} timed out"))?
        .map_err(|e| format!("HTTP request to {url} failed: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = Limited::new(resp.into_body(), MAX_HTTP_BODY_BYTES)
        .collect()
        .await
        .map_err(|e| format!("failed to read HTTP response body: {e}"))?
        .to_bytes()
        .to_vec();
    Ok((status, bytes))
}

/// Delivery classification of one outbox report against Lifecycle Hub's response.
#[derive(Debug, PartialEq, Eq)]
enum ReportDelivery {
    Acked,
    Dropped(String),
    Retry(String),
}

fn classify_report_response(status: u16, body: &[u8]) -> ReportDelivery {
    let text = String::from_utf8_lossy(body);
    match status {
        200..=299 => ReportDelivery::Acked,
        // An earlier attempt is still missing at the Hub: keep order and retry.
        409 if text.contains("report_attempt_gap") => ReportDelivery::Retry(format!("HTTP 409: {text}")),
        // Same attempt already recorded / plan already terminal: idempotent duplicate.
        409 => ReportDelivery::Acked,
        401 | 403 | 408 | 425 | 429 => ReportDelivery::Retry(format!("HTTP {status}: {text}")),
        400..=499 => ReportDelivery::Dropped(format!("HTTP {status}: {text}")),
        _ => ReportDelivery::Retry(format!("HTTP {status}: {text}")),
    }
}

struct SignedReportInput<'a> {
    plan_id: &'a str,
    exact_plan_digest: &'a str,
    attempt: u64,
    outcome: &'a str,
    reason_code: &'a str,
    summary: &'a str,
    observed_schema_revision: Option<u64>,
    observed_health: Option<&'a str>,
    observed_edition: Option<&'a str>,
}

/// Everything needed to finish or roll back one transition, sourced from the verified plan or
/// (on crash recovery) from the persisted journal record — never from a fresh re-snapshot.
#[derive(Clone, Debug)]
struct TransitionCtx {
    plan_id: String,
    exact_plan_digest: String,
    idem_key: String,
    target_release_id: String,
    is_edition: bool,
    previous_images: BTreeMap<String, String>,
    previous_stencil_env: BTreeMap<String, String>,
}

impl TransitionCtx {
    fn from_record(rec: &TransitionRecord) -> Self {
        let is_edition = rec.plan_type == "edition-upgrade"
            || (rec.plan_type.is_empty() && rec.target_images.is_empty() && rec.target_edition.is_some());
        Self {
            plan_id: rec.plan_id.clone(),
            exact_plan_digest: rec.exact_plan_digest.clone(),
            idem_key: rec.idempotency_key.clone(),
            target_release_id: rec.target_release_id.clone(),
            is_edition,
            previous_images: rec.previous_images.clone(),
            previous_stencil_env: rec.previous_stencil_env.clone(),
        }
    }

    fn report<'a>(&'a self, attempt: u64, outcome: &'a str, reason_code: &'a str, summary: &'a str) -> SignedReportInput<'a> {
        SignedReportInput {
            plan_id: &self.plan_id,
            exact_plan_digest: &self.exact_plan_digest,
            attempt,
            outcome,
            reason_code,
            summary,
            observed_schema_revision: None,
            observed_health: None,
            observed_edition: None,
        }
    }
}

fn set_phase(journal: &mut AgentTransitionJournal, plan_id: &str, phase: TransitionPhase, reason: Option<&str>) {
    if let Some(slot) = journal.transitions.get_mut(plan_id) {
        slot.phase = phase;
        if let Some(r) = reason {
            slot.reason_code = r.to_string();
            slot.attempts = 2;
        }
        slot.updated_at = format_utc_rfc3339_now();
    }
}

impl AgentReconciler {
    pub fn new(config: ReconcilerConfig) -> Result<Self, String> {
        let opts = KeySourceOptions::from_env(Some(config.journal_path.clone()));
        Self::new_with_key_options(config, &opts)
    }

    pub fn new_with_key_options(config: ReconcilerConfig, key_opts: &KeySourceOptions) -> Result<Self, String> {
        if !is_valid_k8s_namespace(&config.namespace) {
            return Err(format!("invalid Kubernetes namespace '{}'", config.namespace));
        }
        let hub_url = validate_hub_url(&config.hub_url)?;
        let keypair = load_installation_keypair(&config.key_file, key_opts)?;
        let mut normalized = config;
        normalized.hub_url = hub_url;
        let stale = AgentLiveness::default_stale_after(normalized.poll_interval_secs, normalized.rollout_timeout_secs);
        Ok(Self {
            config: normalized,
            keypair,
            hub_token_provider: Arc::new(NoopTokenProvider),
            hub_api_resource: None,
            http: build_hub_http_client(),
            liveness: AgentLiveness::new(stale),
            command_unsupported_logged: AtomicBool::new(false),
        })
    }

    #[must_use]
    pub fn with_hub_auth(
        mut self,
        provider: Arc<dyn AzureTokenProvider>,
        hub_api_resource: Option<String>,
    ) -> Self {
        self.hub_token_provider = provider;
        self.hub_api_resource = hub_api_resource
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }

    #[must_use]
    pub fn with_liveness(mut self, liveness: Arc<AgentLiveness>) -> Self {
        self.liveness = liveness;
        self
    }

    #[must_use]
    pub fn liveness(&self) -> Arc<AgentLiveness> {
        Arc::clone(&self.liveness)
    }

    async fn resolve_hub_bearer(&self) -> Result<Option<String>, String> {
        let Some(ref res) = self.hub_api_resource else {
            return Ok(None);
        };
        self.hub_token_provider.acquire_token(res).await
    }

    #[must_use]
    pub fn installation_public_key_b64(&self) -> String {
        use fdai_http_runtime::ring::signature::KeyPair as _;
        B64.encode(self.keypair.public_key().as_ref())
    }

    fn load_journal(&self) -> Result<AgentTransitionJournal, String> {
        AgentTransitionJournal::load_or_fresh(&self.config.journal_path, &self.config.installation_id, None, 1)
    }

    fn persist(&self, journal: &mut AgentTransitionJournal) -> Result<(), String> {
        journal.prune_terminal_transitions(self.config.max_terminal_transitions);
        journal.save_atomic(&self.config.journal_path)
    }

    pub async fn fetch_open_plan(&self) -> Result<Option<SignedUpgradePlan>, String> {
        let url = format!(
            "{}/v1/installations/{}/plan",
            self.config.hub_url, self.config.installation_id
        );
        let bearer = self.resolve_hub_bearer().await?;
        let (status, bytes) = http_request(&self.http, "GET", &url, None, &[], bearer.as_deref()).await?;
        if status == 204 {
            return Ok(None);
        }
        if status != 200 {
            let msg = String::from_utf8_lossy(&bytes);
            return Err(format!("GET {url} returned HTTP {status}: {msg}"));
        }
        let plan: SignedUpgradePlan = serde_json::from_slice(&bytes)
            .map_err(|e| format!("failed to decode signed upgrade plan: {e}"))?;
        Ok(Some(plan))
    }

    async fn fetch_active_commands(&self, previous: Option<&VerifiedCommandSet>, boundary: &LocalEffectBoundary) -> Result<CommandFetch, String> {
        let url = format!("{}/v1/installations/{}/commands/active", self.config.hub_url, self.config.installation_id);
        let bearer = self.resolve_hub_bearer().await?;
        let (status, bytes) = http_request(&self.http, "GET", &url, None, &[], bearer.as_deref()).await?;
        if status == 404 {
            return Ok(CommandFetch::Unsupported);
        }
        if status != 200 {
            return Err(format!("GET {url} returned HTTP {status}"));
        }
        verify_active_commands(&bytes, boundary, previous, now_unix_secs(), format_utc_rfc3339_now()).map(CommandFetch::Verified)
    }

    /// Pulls and verifies Hub lifecycle commands, persisting the last verified set (fail-safe:
    /// any failure keeps the previous set, whose commands stay in force until their own expiry),
    /// and returns the enforcement in force now.
    async fn refresh_lifecycle_commands(&self, journal: &mut AgentTransitionJournal) -> Result<CommandEnforcement, String> {
        if !self.config.command_pull_enabled {
            return Ok(CommandEnforcement::default());
        }
        let before = (journal.lifecycle_commands.clone(), journal.command_enforcement.clone());
        let boundary = self.boundary(journal);
        match self.fetch_active_commands(journal.lifecycle_commands.as_ref(), &boundary).await {
            Ok(CommandFetch::Verified(set)) => {
                // Only rewrite the journal when the verified content changed (avoids an fsync
                // every cycle); an unchanged bundle carries no new enforcement.
                let unchanged = journal
                    .lifecycle_commands
                    .as_ref()
                    .is_some_and(|prev| prev.hub_key_id == set.hub_key_id && prev.commands == set.commands);
                if !unchanged {
                    journal.lifecycle_commands = Some(set);
                }
            }
            Ok(CommandFetch::Unsupported) => {
                if !self.command_unsupported_logged.swap(true, Ordering::Relaxed) {
                    eprintln!("[fdai-agent] Hub does not expose lifecycle commands (HTTP 404); command pull unsupported");
                }
            }
            Err(err) => {
                eprintln!("[fdai-agent] lifecycle command pull failed; keeping last verified set: {err}");
            }
        }
        let now = now_unix_secs();
        let skew = boundary.clock_skew_secs.min(crate::plan_verifier::MAX_CLOCK_SKEW_SECS);
        if let Some(set) = journal.lifecycle_commands.as_mut() {
            set.commands.retain(|c| c.is_in_force(now, skew));
        }
        let enforcement = CommandEnforcement::from_set(journal.lifecycle_commands.as_ref(), now, skew);
        if before.1.as_ref().and_then(|e| e.block_reason.as_ref()) != enforcement.block_reason.as_ref() {
            match enforcement.block_reason {
                Some(ref why) => eprintln!("[fdai-agent] new plan applications blocked: {why}"),
                None => eprintln!("[fdai-agent] lifecycle command block lifted"),
            }
        }
        journal.command_enforcement = (enforcement != CommandEnforcement::default()).then(|| enforcement.clone());
        if (journal.lifecycle_commands.clone(), journal.command_enforcement.clone()) != before {
            self.persist(journal)?;
        }
        Ok(enforcement)
    }

    /// Signs a plan report exactly once; the persisted bytes are what every retry re-sends.
    fn build_signed_report(
        &self,
        input: &SignedReportInput<'_>,
        idem_key: &str,
        rollback: Option<(&str, &str)>,
        stencil_rollback: Option<(&str, &BTreeMap<String, String>)>,
    ) -> Result<PendingReport, String> {
        let reported_at = format_utc_rfc3339_now();
        let mut signed_obj = json!({
            "installation_id": self.config.installation_id,
            "plan_id": input.plan_id,
            "attempt": input.attempt,
            "outcome": input.outcome,
            "reason_code": input.reason_code,
            "exact_plan_digest": input.exact_plan_digest,
            "reported_at": reported_at,
        });
        if let Some(obj) = signed_obj.as_object_mut() {
            if let Some(ed) = input.observed_edition {
                obj.insert(String::from("observed_edition"), json!(ed));
            }
            if let Some(sr) = input.observed_schema_revision {
                obj.insert(String::from("observed_schema_revision"), json!(sr));
            }
            if let Some(h) = input.observed_health {
                obj.insert(String::from("observed_health"), json!(h));
            }
        }
        let signed_body = canonical_json_bytes(&signed_obj);
        let sig = B64.encode(self.keypair.sign(&signed_body).as_ref());
        let mut payload = json!({
            "attempt": input.attempt,
            "outcome": input.outcome,
            "reason_code": input.reason_code,
            "exact_plan_digest": input.exact_plan_digest,
            "summary": input.summary,
            "reported_at": reported_at,
            "signature": sig,
            "idempotency_key": idem_key,
        });
        if let Some(sr) = input.observed_schema_revision {
            payload["observed_schema_revision"] = json!(sr);
        }
        if let Some(h) = input.observed_health {
            payload["observed_health"] = json!(h);
        }
        if let Some(ed) = input.observed_edition {
            payload["observed_edition"] = json!(ed);
        }
        if let Some((release_id, image_digest)) = rollback {
            let proof = canonical_json_bytes(&json!({
                "schema": "fdai.lifecycle.rollback-readback.v1",
                "installation_id": self.config.installation_id,
                "plan_id": input.plan_id,
                "exact_plan_digest": input.exact_plan_digest,
                "attempt": input.attempt,
                "reported_at": reported_at,
                "release_id": release_id,
                "image_digest": image_digest,
            }));
            payload["rollback_readback"] = json!({
                "release_id": release_id, "image_digest": image_digest,
                "signature": B64.encode(self.keypair.sign(&proof).as_ref()),
            });
        }
        if let Some((restored_edition, restored_env)) = stencil_rollback {
            let proof = canonical_json_bytes(&json!({
                "schema": "fdai.lifecycle.stencil-rollback-readback.v1",
                "installation_id": self.config.installation_id,
                "plan_id": input.plan_id,
                "exact_plan_digest": input.exact_plan_digest,
                "attempt": input.attempt,
                "reported_at": reported_at,
                "restored_edition": restored_edition,
                "restored_stencil_env": restored_env,
            }));
            payload["stencil_rollback_readback"] = json!({
                "restored_edition": restored_edition,
                "restored_stencil_env": restored_env,
                "signature": B64.encode(self.keypair.sign(&proof).as_ref()),
            });
        }
        let body_json = serde_json::to_string(&payload)
            .map_err(|e| format!("failed to serialize plan report: {e}"))?;
        Ok(PendingReport {
            report_key: format!("{idem_key}:{}:{}", input.attempt, input.outcome),
            plan_id: input.plan_id.to_string(),
            attempt: input.attempt,
            outcome: input.outcome.to_string(),
            url_path: format!(
                "/v1/installations/{}/plans/{}/reports",
                self.config.installation_id, input.plan_id
            ),
            body_json,
            signature: sig,
            enqueued_at: reported_at,
            send_attempts: 0,
            last_error: None,
        })
    }

    /// Persists the signed report into the journal outbox, then attempts delivery. Returns
    /// whether this specific report has been acknowledged (or idempotently settled).
    async fn report(
        &self,
        journal: &mut AgentTransitionJournal,
        input: SignedReportInput<'_>,
        idem_key: &str,
        rollback: Option<(&str, &str)>,
        stencil_rollback: Option<(&str, &BTreeMap<String, String>)>,
    ) -> Result<bool, String> {
        let pending = self.build_signed_report(&input, idem_key, rollback, stencil_rollback)?;
        let key = pending.report_key.clone();
        journal.enqueue_report(pending);
        self.persist(journal)?;
        self.flush_outbox(journal).await?;
        Ok(!journal.pending_reports.iter().any(|p| p.report_key == key))
    }

    /// Re-sends every undelivered report in FIFO order (per-plan ordering preserved) until Hub
    /// acknowledges it. Transport failures stop the flush; the outbox is retried next cycle.
    pub async fn flush_outbox(&self, journal: &mut AgentTransitionJournal) -> Result<usize, String> {
        if journal.pending_reports.is_empty() {
            return Ok(0);
        }
        let bearer = match self.resolve_hub_bearer().await {
            Ok(b) => b,
            Err(err) => {
                eprintln!("[fdai-agent] report outbox deferred: hub token unavailable: {err}");
                return Ok(0);
            }
        };
        let mut delivered = 0_usize;
        let mut blocked: BTreeSet<String> = BTreeSet::new();
        let mut keep = Vec::new();
        let mut transport_down = false;
        for mut item in std::mem::take(&mut journal.pending_reports) {
            if transport_down || blocked.contains(&item.plan_id) {
                keep.push(item);
                continue;
            }
            let url = format!("{}{}", self.config.hub_url, item.url_path);
            let headers = [
                ("x-fdai-agent-signature", item.signature.as_str()),
                ("x-fdai-idempotency-key", item.report_key.as_str()),
            ];
            let result = http_request(
                &self.http,
                "POST",
                &url,
                Some(item.body_json.clone().into_bytes()),
                &headers,
                bearer.as_deref(),
            )
            .await;
            let delivery = match result {
                Ok((status, body)) => classify_report_response(status, &body),
                Err(err) => {
                    transport_down = true;
                    ReportDelivery::Retry(err)
                }
            };
            match delivery {
                ReportDelivery::Acked => delivered += 1,
                ReportDelivery::Dropped(why) => {
                    eprintln!("[fdai-agent] dropping undeliverable report {}: {why}", item.report_key);
                }
                ReportDelivery::Retry(why) => {
                    item.send_attempts += 1;
                    item.last_error = Some(why.chars().take(512).collect());
                    if item.send_attempts >= MAX_REPORT_SEND_ATTEMPTS {
                        eprintln!("[fdai-agent] dropping report {} after {} attempts: {why}", item.report_key, item.send_attempts);
                    } else {
                        blocked.insert(item.plan_id.clone());
                        keep.push(item);
                    }
                }
            }
        }
        journal.pending_reports = keep;
        self.persist(journal)?;
        Ok(delivered)
    }

    pub async fn post_signed_state(
        &self,
        current_release: Option<&str>,
        health: &str,
        schema_revision: u64,
    ) -> Result<(), String> {
        self.post_signed_state_with_edition(current_release, None, health, schema_revision)
            .await
    }

    pub async fn post_signed_state_with_edition(
        &self,
        current_release: Option<&str>,
        current_edition: Option<&str>,
        health: &str,
        schema_revision: u64,
    ) -> Result<(), String> {
        self.post_signed_state_full(
            current_release,
            current_edition,
            None,
            None,
            &[],
            health,
            schema_revision,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn post_signed_state_full(
        &self,
        current_release: Option<&str>,
        current_edition: Option<&str>,
        database_mode: Option<&str>,
        entitlement_status: Option<&str>,
        observed_workloads: &[String],
        health: &str,
        schema_revision: u64,
    ) -> Result<(), String> {
        self.post_signed_state_with_commands(
            current_release,
            current_edition,
            database_mode,
            entitlement_status,
            observed_workloads,
            &[],
            None,
            health,
            schema_revision,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn post_signed_state_with_commands(
        &self,
        current_release: Option<&str>,
        current_edition: Option<&str>,
        database_mode: Option<&str>,
        entitlement_status: Option<&str>,
        observed_workloads: &[String],
        active_command_ids: &[String],
        command_block_reason: Option<&str>,
        health: &str,
        schema_revision: u64,
    ) -> Result<(), String> {
        let reported_at = format_utc_rfc3339_now();
        let mut signed_obj = json!({
            "installation_id": self.config.installation_id,
            "reported_at": reported_at,
            "current_release": current_release,
            "health": health,
            "schema_revision": schema_revision,
        });
        let mut payload = json!({
            "reported_at": reported_at,
            "current_release": current_release,
            "health": health,
            "schema_revision": schema_revision,
        });
        if let Some(ed) = current_edition {
            signed_obj["current_edition"] = json!(ed);
            payload["current_edition"] = json!(ed);
        }
        if let Some(dm) = database_mode {
            signed_obj["database_mode"] = json!(dm);
            payload["database_mode"] = json!(dm);
        }
        if let Some(es) = entitlement_status {
            signed_obj["entitlement_status"] = json!(es);
            payload["entitlement_status"] = json!(es);
        }
        if !observed_workloads.is_empty() {
            signed_obj["observed_workloads"] = json!(observed_workloads);
            payload["observed_workloads"] = json!(observed_workloads);
        }
        if !active_command_ids.is_empty() {
            signed_obj["active_command_ids"] = json!(active_command_ids);
            payload["active_command_ids"] = json!(active_command_ids);
        }
        if let Some(reason) = command_block_reason.map(str::trim).filter(|s| !s.is_empty()) {
            signed_obj["command_block_reason"] = json!(reason);
            payload["command_block_reason"] = json!(reason);
        }
        let signed_body = canonical_json_bytes(&signed_obj);
        let sig = B64.encode(self.keypair.sign(&signed_body).as_ref());
        payload["signature"] = json!(sig);
        let url = format!(
            "{}/v1/installations/{}/state",
            self.config.hub_url, self.config.installation_id
        );
        let body = serde_json::to_vec(&payload)
            .map_err(|e| format!("failed to serialize state update: {e}"))?;
        let bearer = self.resolve_hub_bearer().await?;
        let (status, resp_bytes) = http_request(
            &self.http,
            "POST",
            &url,
            Some(body),
            &[("x-fdai-agent-signature", sig.as_str())],
            bearer.as_deref(),
        )
        .await?;
        if status != 200 && status != 202 {
            let msg = String::from_utf8_lossy(&resp_bytes);
            return Err(format!("POST {url} returned HTTP {status}: {msg}"));
        }
        Ok(())
    }

    fn boundary(&self, journal: &AgentTransitionJournal) -> LocalEffectBoundary {
        LocalEffectBoundary {
            installation_id: self.config.installation_id.clone(),
            pinned_hub_key_id: self.config.pinned_hub_key_id.clone(),
            pinned_hub_public_key_b64: self.config.pinned_hub_public_key_b64.clone(),
            allowed_entities: self.config.allowed_entities.clone(),
            allowed_namespace: self.config.namespace.clone(),
            current_schema_revision: journal.current_schema_revision,
            last_applied_sequence: journal.last_applied_sequence,
            require_target_images: true,
            additional_trusted_hub_keys: self.config.trusted_hub_keys.clone(),
            clock_skew_secs: self.config.clock_skew_secs,
            require_domain_tagged_signatures: self.config.require_domain_tagged_signatures,
        }
    }

    fn new_record(&self, plan: &SignedUpgradePlan, journal: &AgentTransitionJournal, phase: TransitionPhase, reason: &str) -> TransitionRecord {
        TransitionRecord {
            plan_id: plan.plan_id.clone(),
            plan_type: plan.plan_type.clone(),
            sequence: plan.sequence,
            exact_plan_digest: plan.exact_plan_digest.clone(),
            idempotency_key: AgentTransitionJournal::stable_idempotency_key(
                &self.config.installation_id,
                &plan.plan_id,
                &plan.exact_plan_digest,
            ),
            target_release_id: plan.target_release_id.clone(),
            previous_images: BTreeMap::new(),
            target_images: plan.target_images.clone(),
            target_edition: plan.target_edition.clone(),
            previous_stencil_env: BTreeMap::new(),
            target_stencil_env: plan.target_stencil_env.clone(),
            phase,
            fencing_generation: journal.fencing_generation,
            attempts: 1,
            updated_at: format_utc_rfc3339_now(),
            reason_code: reason.to_string(),
        }
    }

    /// Executes one full bounded reconcile pass: flush outbox -> recover in-flight -> poll ->
    /// verify -> snapshot -> dry-run -> schema-expand -> apply -> independent health observation
    /// -> report (or rollback + report).
    pub async fn reconcile_once(
        &self,
        executor: &dyn WorkloadExecutor,
    ) -> Result<ReconcileOutcome, String> {
        let mut journal = self.load_journal()?;
        self.flush_outbox(&mut journal).await?;
        let enforcement = self.refresh_lifecycle_commands(&mut journal).await?;
        let offered = self.fetch_open_plan().await?;

        // Crash recovery for a transition the Hub no longer offers (expired/superseded): restore
        // the persisted pre-mutation snapshot before anything else touches the workloads.
        let orphan = journal
            .transitions
            .values()
            .filter(|r| r.phase.is_in_flight())
            .find(|r| {
                offered.as_ref().is_none_or(|p| {
                    p.plan_id != r.plan_id || p.exact_plan_digest != r.exact_plan_digest
                })
            })
            .cloned();
        if let Some(rec) = orphan {
            if self.config.dry_run_only {
                return Err(format!(
                    "in-flight transition {} ({:?}) requires crash recovery; refusing under --dry-run",
                    rec.plan_id, rec.phase
                ));
            }
            let ctx = TransitionCtx::from_record(&rec);
            let why = format!("recovered orphaned {:?} transition after restart (plan no longer offered)", rec.phase);
            return self.rollback_transition(&mut journal, executor, &ctx, why).await;
        }

        let Some(plan) = offered else {
            return Ok(ReconcileOutcome::Idle);
        };
        if journal.is_plan_completed(&plan.plan_id, &plan.exact_plan_digest) {
            return Ok(ReconcileOutcome::AlreadyApplied {
                plan_id: plan.plan_id,
                target_release_id: plan.target_release_id,
            });
        }
        let in_flight = journal
            .in_flight_transition(&plan.plan_id, &plan.exact_plan_digest)
            .cloned();

        if let Err(rej) = verify_signed_plan(&plan, &self.boundary(&journal), now_unix_secs()) {
            if let Some(rec) = in_flight {
                if self.config.dry_run_only {
                    return Err(format!("in-flight transition {} requires crash recovery", rec.plan_id));
                }
                let ctx = TransitionCtx::from_record(&rec);
                let why = format!("in-flight plan no longer verifiable ({}): {}", rej.reason_code, rej.detail);
                return self.rollback_transition(&mut journal, executor, &ctx, why).await;
            }
            let rec = self.new_record(&plan, &journal, TransitionPhase::Rejected, rej.reason_code);
            let ctx = TransitionCtx::from_record(&rec);
            journal.transitions.insert(plan.plan_id.clone(), rec);
            self.persist(&mut journal)?;
            let _ = self
                .report(&mut journal, ctx.report(1, "rejected", rej.reason_code, &rej.detail), &ctx.idem_key, None, None)
                .await;
            return Ok(ReconcileOutcome::Rejected {
                plan_id: plan.plan_id,
                reason_code: String::from(rej.reason_code),
            });
        }

        // Crash recovery for the offered plan: reuse the stored snapshot (never re-snapshot over
        // partially upgraded workloads) and resume or finish the rollback.
        if let Some(rec) = in_flight {
            if self.config.dry_run_only {
                return Ok(ReconcileOutcome::DryRunVerified {
                    plan_id: plan.plan_id,
                    target_release_id: plan.target_release_id,
                });
            }
            let ctx = TransitionCtx::from_record(&rec);
            if rec.phase == TransitionPhase::RollingBack {
                let why = String::from("resumed interrupted rollback after restart");
                return self.rollback_transition(&mut journal, executor, &ctx, why).await;
            }
            if journal.pending_reports.iter().any(|p| p.plan_id == plan.plan_id) {
                return Err(format!(
                    "apply-started report for plan {} not yet acknowledged by Hub; resume deferred",
                    plan.plan_id
                ));
            }
            let observe_only = rec.phase == TransitionPhase::Observing;
            return self.apply_and_observe(&plan, &mut journal, executor, &ctx, observe_only).await;
        }

        // Kill switch / suppression window: never *start* a new application. In-flight
        // transitions above still finish or roll back per the existing crash-safe logic.
        if let Some(reason_code) = enforcement.block_reason {
            return Ok(ReconcileOutcome::Suppressed { plan_id: plan.plan_id, reason_code });
        }

        let is_edition_upgrade = plan.plan_type == "edition-upgrade";
        // 1. Snapshot previous images and/or stencil env for tested rollback before any mutation.
        let components: Vec<String> = app_images(&plan.target_images).into_keys().collect();
        let previous_images = if components.is_empty() {
            BTreeMap::new()
        } else {
            executor
                .snapshot_current_images(&self.config.namespace, &components)
                .await?
        };
        let previous_stencil_env = if is_edition_upgrade || !plan.target_stencil_env.is_empty() {
            executor
                .snapshot_current_stencil_env(&self.config.namespace)
                .await?
        } else {
            BTreeMap::new()
        };
        let mut rec = self.new_record(&plan, &journal, TransitionPhase::Verified, "verified");
        rec.previous_images = previous_images;
        rec.previous_stencil_env = previous_stencil_env;

        // 2. Mandatory dry-run safeguard before mutating live workloads.
        if let Err(dry_err) = executor
            .dry_run_upgrade(
                &self.config.namespace,
                &self.config.registry_prefix,
                &app_images(&plan.target_images),
            )
            .await
        {
            rec.phase = TransitionPhase::Failed;
            rec.reason_code = String::from("dry_run_failed");
            let ctx = TransitionCtx::from_record(&rec);
            journal.transitions.insert(plan.plan_id.clone(), rec);
            self.persist(&mut journal)?;
            self.report(&mut journal, ctx.report(1, "failed", "dry_run_failed", &dry_err), &ctx.idem_key, None, None)
                .await?;
            return Ok(ReconcileOutcome::Failed {
                plan_id: plan.plan_id,
                reason_code: String::from("dry_run_failed"),
            });
        }

        if self.config.dry_run_only {
            return Ok(ReconcileOutcome::DryRunVerified {
                plan_id: plan.plan_id,
                target_release_id: plan.target_release_id,
            });
        }

        // 3. Advance fencing generation, persist Applying state (with the snapshot) BEFORE any
        //    mutation, and report apply-started through the durable outbox.
        journal.fencing_generation += 1;
        let gen = journal.fencing_generation;
        rec.phase = TransitionPhase::Applying;
        rec.reason_code = String::from("apply_started");
        rec.fencing_generation = gen;
        let ctx = TransitionCtx::from_record(&rec);
        journal.transitions.insert(plan.plan_id.clone(), rec);
        self.persist(&mut journal)?;
        let start_summary = if let Some(ref ed) = plan.target_edition {
            format!("applying edition-upgrade to {ed} (generation {gen}, key {})", ctx.idem_key)
        } else {
            format!(
                "applying digest-pinned release {} (generation {gen}, key {})",
                plan.target_release_id, ctx.idem_key
            )
        };
        let acked = self
            .report(&mut journal, ctx.report(1, "apply-started", "apply_started", &start_summary), &ctx.idem_key, None, None)
            .await?;
        if !acked {
            return Err(format!(
                "apply-started report for plan {} not acknowledged by Hub; will resume from stored snapshot",
                plan.plan_id
            ));
        }
        self.apply_and_observe(&plan, &mut journal, executor, &ctx, false).await
    }

    /// Steps 4-6: cross-registry sync, schema expand, rollout, independent observation, and
    /// the applied report — or tested rollback on any rollout/health failure.
    async fn apply_and_observe(
        &self,
        plan: &SignedUpgradePlan,
        journal: &mut AgentTransitionJournal,
        executor: &dyn WorkloadExecutor,
        ctx: &TransitionCtx,
        observe_only: bool,
    ) -> Result<ReconcileOutcome, String> {
        let ns = self.config.namespace.as_str();
        let timeout = self.config.rollout_timeout_secs;
        let apps = app_images(&plan.target_images);
        let pinned = |comp: &str| {
            let digest = plan.target_images.get(comp)?;
            Some(format_pinned_image_ref(&self.config.registry_prefix, comp, digest))
        };
        let skip_schema = ctx.is_edition && plan.target_images.is_empty();
        let mut new_schema = if skip_schema {
            journal.current_schema_revision
        } else {
            plan.target_schema_revision.unwrap_or(journal.current_schema_revision)
        };
        if !observe_only {
            if !plan.target_images.is_empty() {
                let source = plan.target_source_registry.as_deref();
                let signatures = match checked_signatures(&plan.target_release_id, source, &plan.target_images).await {
                    Ok(signatures) => signatures,
                    Err(refusal) => {
                        return self.fail_without_mutation(journal, ctx, "image_signature_refused", &refusal, "healthy").await;
                    }
                };
                if let Err(sync_err) = executor
                    .sync_target_images(
                        &self.config.registry_prefix,
                        source,
                        &plan.target_release_id,
                        &plan.target_images,
                        &signatures,
                    )
                    .await
                {
                    return self.fail_without_mutation(journal, ctx, "image_sync_failed", &sync_err, "healthy").await;
                }
            }
            if !skip_schema {
                match executor.apply_schema_expand(plan, pinned(MIGRATOR_COMPONENT).as_deref()).await {
                    Ok(sr) => new_schema = sr.unwrap_or(journal.current_schema_revision),
                    Err(err) => {
                        return self.fail_without_mutation(journal, ctx, "schema_expand_failed", &err, "degraded").await;
                    }
                }
            }
            let apply_res = if ctx.is_edition {
                executor
                    .apply_stencil_env(ns, &plan.target_stencil_env, plan.entitlement_carrier_handoff.as_ref(), timeout)
                    .await
            } else {
                executor
                    .apply_upgrade(ns, &self.config.registry_prefix, &apps, timeout)
                    .await
            };
            if let Err(err) = apply_res {
                return self.rollback_transition(journal, executor, ctx, format!("rollout_error: {err}")).await;
            }
            set_phase(journal, &ctx.plan_id, TransitionPhase::Observing, None);
            self.persist(journal)?;
        }

        let observation = if ctx.is_edition {
            let target_ed = plan.target_edition.as_deref().unwrap_or("");
            executor.observe_stencil_env(ns, target_ed, &plan.target_stencil_env, timeout).await
        } else {
            executor.observe_health(ns, &apps, timeout).await
        };
        let obs = match observation {
            Ok(obs) if obs.healthy => obs,
            Ok(obs) => {
                let why = format!("post_rollout_unhealthy: {}", obs.summary);
                return self.rollback_transition(journal, executor, ctx, why).await;
            }
            Err(err) => {
                return self.rollback_transition(journal, executor, ctx, format!("rollout_error: {err}")).await;
            }
        };

        journal.last_applied_sequence = plan.sequence;
        if ctx.is_edition {
            journal.current_edition = plan.target_edition.clone();
        } else {
            journal.current_release = Some(plan.target_release_id.clone());
        }
        if new_schema >= journal.current_schema_revision {
            journal.current_schema_revision = new_schema;
        }
        set_phase(journal, &ctx.plan_id, TransitionPhase::Applied, Some("verified"));
        self.persist(journal)?;
        let schema = journal.current_schema_revision;
        let edition = journal.current_edition.clone();
        let mut input = ctx.report(2, "applied", "verified", &obs.summary);
        input.observed_schema_revision = Some(schema);
        input.observed_health = Some("healthy");
        input.observed_edition = edition.as_deref();
        self.report(journal, input, &ctx.idem_key, None, None).await?;
        let _ = self
            .post_signed_state_with_edition(
                journal.current_release.as_deref(),
                journal.current_edition.as_deref(),
                "healthy",
                schema,
            )
            .await;
        // Last, because the new agent replaces this process. The result is already stored and reported.
        if let Some(image) = pinned(AGENT_COMPONENT) {
            match executor.update_agent(&image).await {
                Ok(Some(done)) => eprintln!("[fdai-agent] {done}"),
                Ok(None) => eprintln!("[fdai-agent] this agent keeps its version; it can't replace itself here"),
                Err(error) => eprintln!("[fdai-agent] the release is applied, but this agent keeps its version: {error}"),
            }
        }
        Ok(ReconcileOutcome::Applied {
            plan_id: ctx.plan_id.clone(),
            target_release_id: ctx.target_release_id.clone(),
        })
    }

    async fn fail_without_mutation(
        &self,
        journal: &mut AgentTransitionJournal,
        ctx: &TransitionCtx,
        reason: &'static str,
        detail: &str,
        health: &'static str,
    ) -> Result<ReconcileOutcome, String> {
        set_phase(journal, &ctx.plan_id, TransitionPhase::Failed, Some(reason));
        self.persist(journal)?;
        let schema = journal.current_schema_revision;
        let edition = journal.current_edition.clone();
        let mut input = ctx.report(2, "failed", reason, detail);
        input.observed_schema_revision = Some(schema);
        input.observed_health = Some(health);
        input.observed_edition = edition.as_deref();
        self.report(journal, input, &ctx.idem_key, None, None).await?;
        Ok(ReconcileOutcome::Failed {
            plan_id: ctx.plan_id.clone(),
            reason_code: String::from(reason),
        })
    }

    /// Restores the persisted pre-mutation snapshot and reports the verified outcome.
    async fn rollback_transition(
        &self,
        journal: &mut AgentTransitionJournal,
        executor: &dyn WorkloadExecutor,
        ctx: &TransitionCtx,
        fail_reason: String,
    ) -> Result<ReconcileOutcome, String> {
        set_phase(journal, &ctx.plan_id, TransitionPhase::RollingBack, None);
        self.persist(journal)?;
        let ns = self.config.namespace.as_str();
        let timeout = self.config.rollout_timeout_secs;
        let rb = if ctx.is_edition {
            executor.rollback_stencil_env(ns, &ctx.previous_stencil_env, timeout).await
        } else {
            executor.rollback(ns, &ctx.previous_images, timeout).await
        };
        let schema = journal.current_schema_revision;
        let edition = journal.current_edition.clone();
        match rb {
            Ok(rb_obs) if rb_obs.healthy => {
                let reason = "health_check_failed_rolled_back";
                set_phase(journal, &ctx.plan_id, TransitionPhase::RolledBack, Some(reason));
                self.persist(journal)?;
                let rb_summary = format!("{fail_reason}; rollback verified: {}", rb_obs.summary);
                let console_digest = rb_obs.observed_images.get("console-v1").and_then(|image| {
                    let (_, digest) = image.rsplit_once('@')?;
                    is_valid_sha256_digest(digest).then(|| digest.to_string())
                });
                let release = journal.current_release.clone();
                let console_readback = release.as_deref().zip(console_digest.as_deref());
                let restored_edition_name = ctx
                    .previous_stencil_env
                    .get("FDAI_STENCIL_EDITION")
                    .map(String::as_str)
                    .or(edition.as_deref())
                    .unwrap_or("lite-observe-alert")
                    .to_string();
                let stencil_rb = ctx
                    .is_edition
                    .then_some((restored_edition_name.as_str(), &ctx.previous_stencil_env));
                let mut input = ctx.report(2, "rolled-back", reason, &rb_summary);
                input.observed_schema_revision = Some(schema);
                input.observed_health = Some("healthy");
                input.observed_edition = edition.as_deref();
                self.report(journal, input, &ctx.idem_key, console_readback, stencil_rb).await?;
                Ok(ReconcileOutcome::RolledBack {
                    plan_id: ctx.plan_id.clone(),
                    reason_code: String::from(reason),
                })
            }
            rb_err => {
                let rb_msg = match rb_err {
                    Ok(o) => o.summary,
                    Err(e) => e,
                };
                let reason = "rollback_verification_failed";
                set_phase(journal, &ctx.plan_id, TransitionPhase::Failed, Some(reason));
                self.persist(journal)?;
                let fail_summary = format!("{fail_reason}; rollback failed: {rb_msg}");
                let mut input = ctx.report(2, "failed", reason, &fail_summary);
                input.observed_schema_revision = Some(schema);
                input.observed_health = Some("unhealthy");
                input.observed_edition = edition.as_deref();
                self.report(journal, input, &ctx.idem_key, None, None).await?;
                Ok(ReconcileOutcome::Failed {
                    plan_id: ctx.plan_id.clone(),
                    reason_code: String::from(reason),
                })
            }
        }
    }

    /// Derives installation health from an independent observation of the *current* images:
    /// `healthy` when every observed workload is converged on its live digest, `degraded` when
    /// any is not, `unknown` when nothing could be observed.
    pub async fn observe_current_health(
        &self,
        executor: &dyn WorkloadExecutor,
        journal: Option<&AgentTransitionJournal>,
        observed_workloads: &[String],
    ) -> &'static str {
        let mut components: Vec<String> = journal
            .and_then(AgentTransitionJournal::latest_applied)
            .map(|r| app_images(&r.target_images).into_keys().collect())
            .unwrap_or_default();
        if components.is_empty() {
            components = STANDARD_COMPONENTS
                .iter()
                .filter(|c| observed_workloads.iter().any(|w| w == *c))
                .map(|c| (*c).to_string())
                .collect();
        }
        if components.is_empty() {
            return "unknown";
        }
        let Ok(current) = executor
            .snapshot_current_images(&self.config.namespace, &components)
            .await
        else {
            return "unknown";
        };
        let digests: BTreeMap<String, String> = current
            .iter()
            .filter_map(|(comp, image)| {
                let (_, digest) = image.rsplit_once('@')?;
                is_valid_sha256_digest(digest).then(|| (comp.clone(), digest.to_string()))
            })
            .collect();
        if digests.is_empty() {
            return "unknown";
        }
        match executor
            .observe_health(&self.config.namespace, &digests, HEALTH_OBSERVE_TIMEOUT_SECS)
            .await
        {
            Ok(obs) if obs.healthy => "healthy",
            Ok(_) => "degraded",
            Err(_) => "unknown",
        }
    }

    async fn post_topology_heartbeat(&self, executor: &dyn WorkloadExecutor) {
        let Ok(topo) = executor.observe_runtime_topology(&self.config.namespace).await else {
            return;
        };
        let journal = self.load_journal().ok();
        let rel = journal.as_ref().and_then(|j| j.current_release.as_deref());
        let schema = journal.as_ref().map_or(1, |j| j.current_schema_revision);
        let ed = topo
            .current_edition
            .as_deref()
            .or_else(|| journal.as_ref().and_then(|j| j.current_edition.as_deref()));
        let enforcement = journal.as_ref().and_then(|j| j.command_enforcement.as_ref());
        let active_command_ids: Vec<String> =
            enforcement.map(|e| e.active_command_ids.clone()).unwrap_or_default();
        let command_block_reason = enforcement.and_then(|e| e.block_reason.as_deref());
        if ed.is_none()
            && topo.database_mode.is_none()
            && topo.entitlement_status.is_none()
            && topo.observed_workloads.is_empty()
            && active_command_ids.is_empty()
        {
            return;
        }
        let health = self
            .observe_current_health(executor, journal.as_ref(), &topo.observed_workloads)
            .await;
        let _ = self
            .post_signed_state_with_commands(
                rel,
                ed,
                topo.database_mode.as_deref(),
                topo.entitlement_status.as_deref(),
                &topo.observed_workloads,
                &active_command_ids,
                command_block_reason,
                health,
                schema,
            )
            .await;
    }

    pub async fn run_poll_loop(&self, executor: &dyn WorkloadExecutor) -> Result<u64, String> {
        let mut cycles: u64 = 0;
        let mut consecutive_failures: u32 = 0;
        let interval = Duration::from_secs(self.config.poll_interval_secs.max(1));
        let cap = Duration::from_secs(self.config.max_backoff_secs.max(self.config.poll_interval_secs.max(1)));
        loop {
            cycles += 1;
            if cycles == 1 || cycles.is_multiple_of(10) {
                self.post_topology_heartbeat(executor).await;
            }
            let ok = match self.reconcile_once(executor).await {
                Ok(outcome) => {
                    eprintln!("[fdai-agent] cycle={cycles} outcome={outcome:?}");
                    true
                }
                Err(err) => {
                    eprintln!("[fdai-agent] cycle={cycles} error={err}");
                    false
                }
            };
            if ok {
                consecutive_failures = 0;
                self.liveness.record_success();
                if let Some(ref hb) = self.config.heartbeat_file {
                    if let Err(err) = touch_heartbeat(hb) {
                        eprintln!("[fdai-agent] heartbeat write failed: {err}");
                    }
                }
            } else {
                consecutive_failures = consecutive_failures.saturating_add(1);
            }
            if let Some(max) = self.config.max_cycles {
                if cycles >= max {
                    return Ok(cycles);
                }
            }
            let delay = if ok {
                backoff_delay(interval, 0, cap, jitter_unit() * 0.4)
            } else {
                backoff_delay(interval, consecutive_failures, cap, jitter_unit())
            };
            if !ok {
                eprintln!("[fdai-agent] backing off {}s after {consecutive_failures} consecutive failure(s)", delay.as_secs());
            }
            tokio::time::sleep(delay).await;
        }
    }
}

pub async fn fetch_hub_public_key(hub_url: &str) -> Result<(String, String), String> {
    let base = validate_hub_url(hub_url)?;
    let url = format!("{base}/v1/hub/public-key");
    let client = build_hub_http_client();
    // fdai-ignore: fdai-ql/rust-ssrf reason=the operator who runs the agent sets the hub address
    let (status, bytes) = http_request(&client, "GET", &url, None, &[], None).await?;
    if status != 200 {
        return Err(format!("GET {url} returned HTTP {status}"));
    }
    let doc: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid hub public-key JSON: {e}"))?;
    let key_id = doc
        .get("hub_key_id")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing hub_key_id in response"))?;
    let pk = doc
        .get("public_key_b64")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing public_key_b64 in response"))?;
    Ok((key_id.to_string(), pk.to_string()))
}

pub use crate::reconcile_cli::run_reconcile_cli;

#[cfg(test)]
#[path = "reconciler_tests.rs"]
mod tests;

