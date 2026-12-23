//! Outbound Lifecycle Hub polling, cryptographic Plan verification, 7-safeguard rollout/rollback,
//! independent health observation, and signed report/state delivery for `fdai-agent`.

use crate::aca_executor::{parse_aca_app_spec, AcaTargetConfig, AcaWorkloadExecutor};
use crate::azure_auth::{
    default_arm_token_provider, default_hub_token_provider, AzureTokenProvider, NoopTokenProvider,
};
use crate::executor::{KubectlExecutor, WorkloadExecutor};
use crate::journal::{AgentTransitionJournal, TransitionPhase, TransitionRecord};
use crate::plan_verifier::{
    canonical_json_bytes, is_valid_k8s_namespace, verify_signed_plan, LocalEffectBoundary,
    SignedUpgradePlan,
};
use fdai_http_runtime::axum::body::Bytes;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::Ed25519KeyPair;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_HTTP_BODY_BYTES: usize = 256 * 1024;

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
}

pub struct AgentReconciler {
    config: ReconcilerConfig,
    keypair: Ed25519KeyPair,
    hub_token_provider: Arc<dyn AzureTokenProvider>,
    hub_api_resource: Option<String>,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_or_create_keypair(path: &Path) -> Result<Ed25519KeyPair, String> {
    if path.exists() {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read installation key {}: {e}", path.display()))?;
        return Ed25519KeyPair::from_pkcs8(&bytes)
            .map_err(|_| format!("invalid PKCS#8 Ed25519 key in {}", path.display()));
    }
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| String::from("failed to generate Ed25519 keypair"))?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create key dir {}: {e}", parent.display()))?;
        }
    }
    fs::write(path, doc.as_ref())
        .map_err(|e| format!("failed to write key {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ed25519KeyPair::from_pkcs8(doc.as_ref())
        .map_err(|_| String::from("failed to load newly generated Ed25519 keypair"))
}

fn validate_hub_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(String::from("--hub-url is required"));
    }
    let allowed = trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
        || trimmed.starts_with("http://[::1]");
    if !allowed {
        return Err(format!("non-loopback --hub-url must use https:// (got: {trimmed})"));
    }
    Ok(trimmed.to_string())
}

async fn http_request(
    method: &str,
    url: &str,
    body: Option<Vec<u8>>,
    extra_header: Option<(&str, &str)>,
    bearer_token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let mut builder = HyperRequest::builder()
        .method(method)
        .uri(url)
        .header("accept", "application/json");
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    if let Some((k, v)) = extra_header {
        builder = builder.header(k, v);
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

struct SignedReportInput<'a> {
    plan: &'a SignedUpgradePlan,
    attempt: u64,
    outcome: &'a str,
    reason_code: &'a str,
    summary: &'a str,
    observed_schema_revision: Option<u64>,
    observed_health: Option<&'a str>,
    observed_edition: Option<&'a str>,
}

impl AgentReconciler {
    pub fn new(config: ReconcilerConfig) -> Result<Self, String> {
        if !is_valid_k8s_namespace(&config.namespace) {
            return Err(format!("invalid Kubernetes namespace '{}'", config.namespace));
        }
        let hub_url = validate_hub_url(&config.hub_url)?;
        let keypair = load_or_create_keypair(&config.key_file)?;
        let mut normalized = config;
        normalized.hub_url = hub_url;
        Ok(Self {
            config: normalized,
            keypair,
            hub_token_provider: Arc::new(NoopTokenProvider),
            hub_api_resource: None,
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

    pub async fn fetch_open_plan(&self) -> Result<Option<SignedUpgradePlan>, String> {
        let url = format!(
            "{}/v1/installations/{}/plan",
            self.config.hub_url, self.config.installation_id
        );
        let bearer = self.resolve_hub_bearer().await?;
        let (status, bytes) = http_request("GET", &url, None, None, bearer.as_deref()).await?;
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

    async fn post_signed_report(&self, input: SignedReportInput<'_>) -> Result<(), String> {
        self.post_signed_report_with_rollback(input, None, None).await
    }

    async fn post_signed_report_with_rollback(
        &self,
        input: SignedReportInput<'_>,
        rollback: Option<(&str, &str)>,
        stencil_rollback: Option<(&str, &std::collections::BTreeMap<String, String>)>,
    ) -> Result<(), String> {
        let reported_at = format_utc_rfc3339_now();
        let mut signed_obj = json!({
            "installation_id": self.config.installation_id,
            "plan_id": input.plan.plan_id,
            "attempt": input.attempt,
            "outcome": input.outcome,
            "reason_code": input.reason_code,
            "exact_plan_digest": input.plan.exact_plan_digest,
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
            "exact_plan_digest": input.plan.exact_plan_digest,
            "summary": input.summary,
            "reported_at": reported_at,
            "signature": sig,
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
                "plan_id": input.plan.plan_id,
                "exact_plan_digest": input.plan.exact_plan_digest,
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
                "plan_id": input.plan.plan_id,
                "exact_plan_digest": input.plan.exact_plan_digest,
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
        let url = format!(
            "{}/v1/installations/{}/plans/{}/reports",
            self.config.hub_url, self.config.installation_id, input.plan.plan_id
        );
        let body = serde_json::to_vec(&payload)
            .map_err(|e| format!("failed to serialize plan report: {e}"))?;
        let bearer = self.resolve_hub_bearer().await?;
        let (status, resp_bytes) = http_request(
            "POST",
            &url,
            Some(body),
            Some(("x-fdai-agent-signature", sig.as_str())),
            bearer.as_deref(),
        )
        .await?;
        if status != 200 && status != 202 {
            let msg = String::from_utf8_lossy(&resp_bytes);
            return Err(format!("POST {url} returned HTTP {status}: {msg}"));
        }
        Ok(())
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
            "POST",
            &url,
            Some(body),
            Some(("x-fdai-agent-signature", sig.as_str())),
            bearer.as_deref(),
        )
        .await?;
        if status != 200 && status != 202 {
            let msg = String::from_utf8_lossy(&resp_bytes);
            return Err(format!("POST {url} returned HTTP {status}: {msg}"));
        }
        Ok(())
    }

    /// Executes one full bounded reconcile pass: poll -> verify -> snapshot -> dry-run ->
    /// schema-expand -> apply -> independent health observation -> report (or rollback + report).
    pub async fn reconcile_once(
        &self,
        executor: &dyn WorkloadExecutor,
    ) -> Result<ReconcileOutcome, String> {
        let Some(plan) = self.fetch_open_plan().await? else {
            return Ok(ReconcileOutcome::Idle);
        };
        let mut journal = AgentTransitionJournal::load_or_fresh(
            &self.config.journal_path,
            &self.config.installation_id,
            None,
            1,
        )?;
        if journal.is_plan_completed(&plan.plan_id, &plan.exact_plan_digest) {
            return Ok(ReconcileOutcome::AlreadyApplied {
                plan_id: plan.plan_id,
                target_release_id: plan.target_release_id,
            });
        }

        let boundary = LocalEffectBoundary {
            installation_id: self.config.installation_id.clone(),
            pinned_hub_key_id: self.config.pinned_hub_key_id.clone(),
            pinned_hub_public_key_b64: self.config.pinned_hub_public_key_b64.clone(),
            allowed_entities: self.config.allowed_entities.clone(),
            allowed_namespace: self.config.namespace.clone(),
            current_schema_revision: journal.current_schema_revision,
            last_applied_sequence: journal.last_applied_sequence,
            require_target_images: true,
        };
        if let Err(rej) = verify_signed_plan(&plan, &boundary, now_unix_secs()) {
            let rec = TransitionRecord {
                plan_id: plan.plan_id.clone(),
                sequence: plan.sequence,
                exact_plan_digest: plan.exact_plan_digest.clone(),
                idempotency_key: AgentTransitionJournal::stable_idempotency_key(
                    &self.config.installation_id,
                    &plan.plan_id,
                    &plan.exact_plan_digest,
                ),
                target_release_id: plan.target_release_id.clone(),
                previous_images: Default::default(),
                target_images: plan.target_images.clone(),
                target_edition: plan.target_edition.clone(),
                previous_stencil_env: Default::default(),
                target_stencil_env: plan.target_stencil_env.clone(),
                phase: TransitionPhase::Rejected,
                fencing_generation: journal.fencing_generation,
                attempts: 1,
                updated_at: format_utc_rfc3339_now(),
                reason_code: String::from(rej.reason_code),
            };
            journal.transitions.insert(plan.plan_id.clone(), rec);
            journal.save_atomic(&self.config.journal_path)?;
            let _ = self
                .post_signed_report(SignedReportInput {
                    plan: &plan,
                    attempt: 1,
                    outcome: "rejected",
                    reason_code: rej.reason_code,
                    summary: &rej.detail,
                    observed_schema_revision: None,
                    observed_health: None,
                    observed_edition: None,
                })
                .await;
            return Ok(ReconcileOutcome::Rejected {
                plan_id: plan.plan_id,
                reason_code: String::from(rej.reason_code),
            });
        }

        let is_edition_upgrade = plan.plan_type == "edition-upgrade";
        // 1. Snapshot previous images and/or stencil env for tested rollback before any mutation.
        let components: Vec<String> = plan.target_images.keys().cloned().collect();
        let previous_images = if components.is_empty() {
            std::collections::BTreeMap::new()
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
            std::collections::BTreeMap::new()
        };

        // 2. Mandatory dry-run safeguard before mutating live workloads.
        if let Err(dry_err) = executor
            .dry_run_upgrade(
                &self.config.namespace,
                &self.config.registry_prefix,
                &plan.target_images,
            )
            .await
        {
            let rec = TransitionRecord {
                plan_id: plan.plan_id.clone(),
                sequence: plan.sequence,
                exact_plan_digest: plan.exact_plan_digest.clone(),
                idempotency_key: AgentTransitionJournal::stable_idempotency_key(
                    &self.config.installation_id,
                    &plan.plan_id,
                    &plan.exact_plan_digest,
                ),
                target_release_id: plan.target_release_id.clone(),
                previous_images,
                target_images: plan.target_images.clone(),
                target_edition: plan.target_edition.clone(),
                previous_stencil_env,
                target_stencil_env: plan.target_stencil_env.clone(),
                phase: TransitionPhase::Failed,
                fencing_generation: journal.fencing_generation,
                attempts: 1,
                updated_at: format_utc_rfc3339_now(),
                reason_code: String::from("dry_run_failed"),
            };
            journal.transitions.insert(plan.plan_id.clone(), rec);
            journal.save_atomic(&self.config.journal_path)?;
            self.post_signed_report(SignedReportInput {
                plan: &plan,
                attempt: 1,
                outcome: "failed",
                reason_code: "dry_run_failed",
                summary: &dry_err,
                observed_schema_revision: None,
                observed_health: None,
                observed_edition: None,
            })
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

        // 3. Advance fencing generation, persist Applying state, and report apply-started.
        journal.fencing_generation += 1;
        let gen = journal.fencing_generation;
        let idem_key = AgentTransitionJournal::stable_idempotency_key(
            &self.config.installation_id,
            &plan.plan_id,
            &plan.exact_plan_digest,
        );
        journal.transitions.insert(
            plan.plan_id.clone(),
            TransitionRecord {
                plan_id: plan.plan_id.clone(),
                sequence: plan.sequence,
                exact_plan_digest: plan.exact_plan_digest.clone(),
                idempotency_key: idem_key.clone(),
                target_release_id: plan.target_release_id.clone(),
                previous_images: previous_images.clone(),
                target_images: plan.target_images.clone(),
                target_edition: plan.target_edition.clone(),
                previous_stencil_env: previous_stencil_env.clone(),
                target_stencil_env: plan.target_stencil_env.clone(),
                phase: TransitionPhase::Applying,
                fencing_generation: gen,
                attempts: 1,
                updated_at: format_utc_rfc3339_now(),
                reason_code: String::from("apply_started"),
            },
        );
        journal.save_atomic(&self.config.journal_path)?;
        let start_summary = if let Some(ref ed) = plan.target_edition {
            format!("applying edition-upgrade to {ed} (generation {gen}, key {idem_key})")
        } else {
            format!(
                "applying digest-pinned release {} (generation {gen}, key {idem_key})",
                plan.target_release_id
            )
        };
        self.post_signed_report(SignedReportInput {
            plan: &plan,
            attempt: 1,
            outcome: "apply-started",
            reason_code: "apply_started",
            summary: &start_summary,
            observed_schema_revision: None,
            observed_health: None,
            observed_edition: None,
        })
        .await?;

        // 4. Cross-registry digest sync (when Release source registry differs from local ACR)
        //    before mutating database schema or live workloads.
        if !plan.target_images.is_empty() {
            if let Err(sync_err) = executor
                .sync_target_images(
                    &self.config.registry_prefix,
                    plan.target_source_registry.as_deref(),
                    &plan.target_images,
                )
                .await
            {
                if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                    slot.phase = TransitionPhase::Failed;
                    slot.attempts = 2;
                    slot.reason_code = String::from("image_sync_failed");
                    slot.updated_at = format_utc_rfc3339_now();
                }
                journal.save_atomic(&self.config.journal_path)?;
                self.post_signed_report(SignedReportInput {
                    plan: &plan,
                    attempt: 2,
                    outcome: "failed",
                    reason_code: "image_sync_failed",
                    summary: &sync_err,
                    observed_schema_revision: Some(journal.current_schema_revision),
                    observed_health: Some("healthy"),
                    observed_edition: journal.current_edition.as_deref(),
                })
                .await?;
                return Ok(ReconcileOutcome::Failed {
                    plan_id: plan.plan_id,
                    reason_code: String::from("image_sync_failed"),
                });
            }
        }

        // 5. Schema expand + workload/stencil rollout + independent health observation.
        let new_schema = if is_edition_upgrade && plan.target_images.is_empty() {
            journal.current_schema_revision
        } else {
            match executor.apply_schema_expand(&plan).await {
                Ok(sr) => sr.unwrap_or(journal.current_schema_revision),
                Err(err) => {
                    if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                        slot.phase = TransitionPhase::Failed;
                        slot.attempts = 2;
                        slot.reason_code = String::from("schema_expand_failed");
                        slot.updated_at = format_utc_rfc3339_now();
                    }
                    journal.save_atomic(&self.config.journal_path)?;
                    self.post_signed_report(SignedReportInput {
                        plan: &plan,
                        attempt: 2,
                        outcome: "failed",
                        reason_code: "schema_expand_failed",
                        summary: &err,
                        observed_schema_revision: Some(journal.current_schema_revision),
                        observed_health: Some("degraded"),
                        observed_edition: journal.current_edition.as_deref(),
                    })
                    .await?;
                    return Ok(ReconcileOutcome::Failed {
                        plan_id: plan.plan_id,
                        reason_code: String::from("schema_expand_failed"),
                    });
                }
            }
        };

        let apply_res = if is_edition_upgrade {
            executor
                .apply_stencil_env(
                    &self.config.namespace,
                    &plan.target_stencil_env,
                    plan.entitlement_carrier_handoff.as_ref(),
                    self.config.rollout_timeout_secs,
                )
                .await
        } else {
            executor
                .apply_upgrade(
                    &self.config.namespace,
                    &self.config.registry_prefix,
                    &plan.target_images,
                    self.config.rollout_timeout_secs,
                )
                .await
        };

        let observation = match apply_res {
            Ok(_) => {
                if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                    slot.phase = TransitionPhase::Observing;
                    slot.updated_at = format_utc_rfc3339_now();
                }
                journal.save_atomic(&self.config.journal_path)?;
                if is_edition_upgrade {
                    let target_ed = plan.target_edition.as_deref().unwrap_or("");
                    executor
                        .observe_stencil_env(
                            &self.config.namespace,
                            target_ed,
                            &plan.target_stencil_env,
                            self.config.rollout_timeout_secs,
                        )
                        .await
                } else {
                    executor
                        .observe_health(
                            &self.config.namespace,
                            &plan.target_images,
                            self.config.rollout_timeout_secs,
                        )
                        .await
                }
            }
            Err(err) => Err(err),
        };

        match observation {
            Ok(obs) if obs.healthy => {
                journal.last_applied_sequence = plan.sequence;
                if is_edition_upgrade {
                    journal.current_edition = plan.target_edition.clone();
                } else {
                    journal.current_release = Some(plan.target_release_id.clone());
                }
                if new_schema >= journal.current_schema_revision {
                    journal.current_schema_revision = new_schema;
                }
                if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                    slot.phase = TransitionPhase::Applied;
                    slot.attempts = 2;
                    slot.reason_code = String::from("verified");
                    slot.updated_at = format_utc_rfc3339_now();
                }
                journal.save_atomic(&self.config.journal_path)?;
                self.post_signed_report(SignedReportInput {
                    plan: &plan,
                    attempt: 2,
                    outcome: "applied",
                    reason_code: "verified",
                    summary: &obs.summary,
                    observed_schema_revision: Some(journal.current_schema_revision),
                    observed_health: Some("healthy"),
                    observed_edition: journal.current_edition.as_deref(),
                })
                .await?;
                let _ = self
                    .post_signed_state_with_edition(
                        journal.current_release.as_deref(),
                        journal.current_edition.as_deref(),
                        "healthy",
                        journal.current_schema_revision,
                    )
                    .await;
                Ok(ReconcileOutcome::Applied {
                    plan_id: plan.plan_id,
                    target_release_id: plan.target_release_id,
                })
            }
            other => {
                let fail_reason = match other {
                    Ok(obs) => format!("post_rollout_unhealthy: {}", obs.summary),
                    Err(err) => format!("rollout_error: {err}"),
                };
                if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                    slot.phase = TransitionPhase::RollingBack;
                    slot.updated_at = format_utc_rfc3339_now();
                }
                journal.save_atomic(&self.config.journal_path)?;
                let rb = if is_edition_upgrade {
                    executor
                        .rollback_stencil_env(
                            &self.config.namespace,
                            &previous_stencil_env,
                            self.config.rollout_timeout_secs,
                        )
                        .await
                } else {
                    executor
                        .rollback(
                            &self.config.namespace,
                            &previous_images,
                            self.config.rollout_timeout_secs,
                        )
                        .await
                };
                match rb {
                    Ok(rb_obs) if rb_obs.healthy => {
                        if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                            slot.phase = TransitionPhase::RolledBack;
                            slot.attempts = 2;
                            slot.reason_code = String::from("health_check_failed_rolled_back");
                            slot.updated_at = format_utc_rfc3339_now();
                        }
                        journal.save_atomic(&self.config.journal_path)?;
                        let rb_summary = format!("{fail_reason}; rollback verified: {}", rb_obs.summary);
                        let console_readback = journal.current_release.as_deref().zip(
                            rb_obs
                                .observed_images
                                .get("console-v1")
                                .and_then(|image| {
                                    let (_, digest) = image.rsplit_once('@')?;
                                    crate::plan_verifier::is_valid_sha256_digest(digest)
                                        .then_some(digest)
                                }),
                        );
                        let restored_edition_name = previous_stencil_env
                            .get("FDAI_STENCIL_EDITION")
                            .map(String::as_str)
                            .or(journal.current_edition.as_deref())
                            .unwrap_or("lite-observe-alert");
                        let stencil_rb = is_edition_upgrade
                            .then_some((restored_edition_name, &previous_stencil_env));
                        self.post_signed_report_with_rollback(SignedReportInput {
                            plan: &plan,
                            attempt: 2,
                            outcome: "rolled-back",
                            reason_code: "health_check_failed_rolled_back",
                            summary: &rb_summary,
                            observed_schema_revision: Some(journal.current_schema_revision),
                            observed_health: Some("healthy"),
                            observed_edition: journal.current_edition.as_deref(),
                        }, console_readback, stencil_rb)
                        .await?;
                        Ok(ReconcileOutcome::RolledBack {
                            plan_id: plan.plan_id,
                            reason_code: String::from("health_check_failed_rolled_back"),
                        })
                    }
                    rb_err => {
                        let rb_msg = match rb_err {
                            Ok(o) => o.summary,
                            Err(e) => e,
                        };
                        if let Some(slot) = journal.transitions.get_mut(&plan.plan_id) {
                            slot.phase = TransitionPhase::Failed;
                            slot.attempts = 2;
                            slot.reason_code = String::from("rollback_verification_failed");
                            slot.updated_at = format_utc_rfc3339_now();
                        }
                        journal.save_atomic(&self.config.journal_path)?;
                        let fail_summary = format!("{fail_reason}; rollback failed: {rb_msg}");
                        self.post_signed_report(SignedReportInput {
                            plan: &plan,
                            attempt: 2,
                            outcome: "failed",
                            reason_code: "rollback_verification_failed",
                            summary: &fail_summary,
                            observed_schema_revision: Some(journal.current_schema_revision),
                            observed_health: Some("unhealthy"),
                            observed_edition: journal.current_edition.as_deref(),
                        })
                        .await?;
                        Ok(ReconcileOutcome::Failed {
                            plan_id: plan.plan_id,
                            reason_code: String::from("rollback_verification_failed"),
                        })
                    }
                }
            }
        }
    }

    pub async fn run_poll_loop(&self, executor: &dyn WorkloadExecutor) -> Result<u64, String> {
        let mut cycles: u64 = 0;
        let interval = Duration::from_secs(self.config.poll_interval_secs.max(1));
        loop {
            cycles += 1;
            if cycles == 1 || cycles.is_multiple_of(10) {
                if let Ok(topo) = executor.observe_runtime_topology(&self.config.namespace).await {
                    let journal = AgentTransitionJournal::load_or_fresh(
                        &self.config.journal_path,
                        &self.config.installation_id,
                        None,
                        1,
                    )
                    .ok();
                    let rel = journal.as_ref().and_then(|j| j.current_release.as_deref());
                    let schema = journal.as_ref().map_or(1, |j| j.current_schema_revision);
                    let ed = topo
                        .current_edition
                        .as_deref()
                        .or_else(|| journal.as_ref().and_then(|j| j.current_edition.as_deref()));
                    if ed.is_some()
                        || topo.database_mode.is_some()
                        || topo.entitlement_status.is_some()
                        || !topo.observed_workloads.is_empty()
                    {
                        let _ = self
                            .post_signed_state_full(
                                rel,
                                ed,
                                topo.database_mode.as_deref(),
                                topo.entitlement_status.as_deref(),
                                &topo.observed_workloads,
                                "healthy",
                                schema,
                            )
                            .await;
                    }
                }
            }
            match self.reconcile_once(executor).await {
                Ok(outcome) => {
                    eprintln!("[fdai-agent] cycle={cycles} outcome={outcome:?}");
                }
                Err(err) => {
                    eprintln!("[fdai-agent] cycle={cycles} error={err}");
                }
            }
            if let Some(max) = self.config.max_cycles {
                if cycles >= max {
                    return Ok(cycles);
                }
            }
            tokio::time::sleep(interval).await;
        }
    }
}

pub async fn fetch_hub_public_key(hub_url: &str) -> Result<(String, String), String> {
    let base = validate_hub_url(hub_url)?;
    let url = format!("{base}/v1/hub/public-key");
    let (status, bytes) = http_request("GET", &url, None, None, None).await?;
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

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn run_reconcile_cli(args: &[String], daemon_mode: bool) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "fdai-agent {} {}\n\n\
             Usage:\n  \
             fdai-agent {} --hub-url <url> --installation-id <id> [--runtime k8s|aca] \\\n    \
             --hub-key-id <kid> --hub-public-key-b64 <b64> [--hub-api-resource <uri>] \\\n    \
             [--registry <prefix>] [--allowed-entity <id>]... [--key-file <path>] [--journal-file <path>] \\\n    \
             [--namespace <ns>] [--kubeconfig <path>] \\\n    \
             [--aca-subscription-id <uuid> --aca-resource-group <rg> [--aca-app <comp=app[:container]>]... --aca-console-url <https://...>] \\\n    \
             [--poll-interval-secs <n>] [--rollout-timeout-secs <n>] [--max-cycles <n>] [--dry-run]\n",
            if daemon_mode { "daemon" } else { "reconcile" },
            env!("CARGO_PKG_VERSION"),
            if daemon_mode { "daemon" } else { "reconcile" },
        );
        return 0;
    }

    let mut runtime = env_non_empty("FDAI_AGENT_RUNTIME").unwrap_or_else(|| String::from("k8s"));
    let mut hub_url = env_non_empty("FDAI_AGENT_HUB_URL").unwrap_or_default();
    let mut hub_api_resource = env_non_empty("FDAI_AGENT_HUB_API_RESOURCE");
    let mut installation_id = env_non_empty("FDAI_AGENT_INSTALLATION_ID").unwrap_or_default();
    let mut namespace = env_non_empty("FDAI_AGENT_NAMESPACE").unwrap_or_else(|| String::from("fdai"));
    let mut registry_prefix = env_non_empty("FDAI_AGENT_REGISTRY").unwrap_or_default();
    let mut hub_key_id = env_non_empty("FDAI_AGENT_HUB_KEY_ID").unwrap_or_default();
    let mut hub_public_key_b64 = env_non_empty("FDAI_AGENT_HUB_PUBLIC_KEY_B64").unwrap_or_default();
    let mut allowed_entities: BTreeSet<String> = env_non_empty("FDAI_AGENT_ALLOWED_ENTITIES")
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut key_file: Option<PathBuf> = env_non_empty("FDAI_AGENT_KEY_FILE").map(PathBuf::from);
    let mut journal_path: Option<PathBuf> =
        env_non_empty("FDAI_AGENT_JOURNAL_FILE").map(PathBuf::from);
    let mut kubeconfig: Option<String> = env_non_empty("FDAI_AGENT_KUBECONFIG");
    let mut schema_expand_bin: Option<String> = env_non_empty("FDAI_AGENT_SCHEMA_EXPAND_BIN");
    let mut aca_subscription_id = env_non_empty("FDAI_AGENT_ACA_SUBSCRIPTION_ID").unwrap_or_default();
    let mut aca_resource_group = env_non_empty("FDAI_AGENT_ACA_RESOURCE_GROUP").unwrap_or_default();
    let mut aca_console_url = env_non_empty("FDAI_AGENT_ACA_CONSOLE_URL");
    let mut aca_arm_base_url = env_non_empty("FDAI_AGENT_ACA_ARM_BASE_URL");
    let mut aca_app_specs: Vec<String> = env_non_empty("FDAI_AGENT_ACA_APPS")
        .map(|s| {
            s.split([';', ','])
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut poll_interval_secs: u64 = env_non_empty("FDAI_AGENT_POLL_INTERVAL_SECS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let mut rollout_timeout_secs: u64 = env_non_empty("FDAI_AGENT_ROLLOUT_TIMEOUT_SECS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let mut max_cycles: Option<u64> = if daemon_mode { None } else { Some(1) };
    let mut dry_run_only = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runtime" if i + 1 < args.len() => { runtime = args[i + 1].clone(); i += 2; }
            "--hub-url" if i + 1 < args.len() => { hub_url = args[i + 1].clone(); i += 2; }
            "--hub-api-resource" if i + 1 < args.len() => { hub_api_resource = Some(args[i + 1].clone()); i += 2; }
            "--installation-id" if i + 1 < args.len() => { installation_id = args[i + 1].clone(); i += 2; }
            "--namespace" if i + 1 < args.len() => { namespace = args[i + 1].clone(); i += 2; }
            "--registry" if i + 1 < args.len() => { registry_prefix = args[i + 1].clone(); i += 2; }
            "--hub-key-id" if i + 1 < args.len() => { hub_key_id = args[i + 1].clone(); i += 2; }
            "--hub-public-key-b64" if i + 1 < args.len() => { hub_public_key_b64 = args[i + 1].clone(); i += 2; }
            "--allowed-entity" if i + 1 < args.len() => { allowed_entities.insert(args[i + 1].clone()); i += 2; }
            "--key-file" if i + 1 < args.len() => { key_file = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--journal-file" if i + 1 < args.len() => { journal_path = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--kubeconfig" if i + 1 < args.len() => { kubeconfig = Some(args[i + 1].clone()); i += 2; }
            "--schema-expand-bin" if i + 1 < args.len() => { schema_expand_bin = Some(args[i + 1].clone()); i += 2; }
            "--aca-subscription-id" if i + 1 < args.len() => { aca_subscription_id = args[i + 1].clone(); i += 2; }
            "--aca-resource-group" if i + 1 < args.len() => { aca_resource_group = args[i + 1].clone(); i += 2; }
            "--aca-console-url" if i + 1 < args.len() => { aca_console_url = Some(args[i + 1].clone()); i += 2; }
            "--aca-app" if i + 1 < args.len() => { aca_app_specs.push(args[i + 1].clone()); i += 2; }
            "--aca-arm-base-url" if i + 1 < args.len() => { aca_arm_base_url = Some(args[i + 1].clone()); i += 2; }
            "--poll-interval-secs" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --poll-interval-secs"); return 2; };
                poll_interval_secs = v;
                i += 2;
            }
            "--rollout-timeout-secs" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --rollout-timeout-secs"); return 2; };
                rollout_timeout_secs = v;
                i += 2;
            }
            "--max-cycles" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --max-cycles"); return 2; };
                max_cycles = Some(v);
                i += 2;
            }
            "--dry-run" => { dry_run_only = true; i += 1; }
            other => {
                eprintln!("unknown argument: {other}");
                return 2;
            }
        }
    }

    if installation_id.trim().is_empty() {
        eprintln!("--installation-id is required");
        return 2;
    }
    if hub_key_id.trim().is_empty() || hub_public_key_b64.trim().is_empty() {
        eprintln!("--hub-key-id and --hub-public-key-b64 are required (fail-closed key pinning)");
        return 2;
    }
    if allowed_entities.is_empty() {
        allowed_entities.insert(format!("{installation_id}-core"));
    }
    let key_path = key_file.unwrap_or_else(|| PathBuf::from(format!(".fdai/agent-{installation_id}.pkcs8")));
    let journal_file = journal_path.unwrap_or_else(|| PathBuf::from(format!(".fdai/agent-{installation_id}-journal.json")));

    let cfg = ReconcilerConfig {
        hub_url,
        installation_id,
        namespace,
        registry_prefix,
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_public_key_b64,
        allowed_entities,
        journal_path: journal_file,
        key_file: key_path,
        poll_interval_secs,
        rollout_timeout_secs,
        dry_run_only,
        max_cycles,
    };

    let reconciler = match AgentReconciler::new(cfg) {
        Ok(r) => r.with_hub_auth(default_hub_token_provider(), hub_api_resource),
        Err(err) => {
            eprintln!("fdai-agent configuration error: {err}");
            return 2;
        }
    };

    let executor: Box<dyn WorkloadExecutor> = match runtime.trim().to_ascii_lowercase().as_str() {
        "aca" | "container-apps" => {
            let mut aca_cfg = AcaTargetConfig::default_console_stack(
                aca_subscription_id,
                aca_resource_group,
                aca_console_url.clone(),
            );
            if !aca_app_specs.is_empty() {
                aca_cfg.component_apps.clear();
                for spec in &aca_app_specs {
                    match parse_aca_app_spec(spec) {
                        Ok((comp, mut target)) => {
                            if comp == "console-v1" {
                                target.health_url = aca_console_url.clone();
                            }
                            aca_cfg.component_apps.insert(comp, target);
                        }
                        Err(e) => {
                            eprintln!("fdai-agent ACA config error: {e}");
                            return 2;
                        }
                    }
                }
            }
            if let Some(base) = aca_arm_base_url {
                aca_cfg.arm_base_url = base;
            }
            aca_cfg.schema_expand_bin = schema_expand_bin;
            match AcaWorkloadExecutor::new(aca_cfg, default_arm_token_provider()) {
                Ok(ex) => Box::new(ex),
                Err(e) => {
                    eprintln!("fdai-agent ACA executor error: {e}");
                    return 2;
                }
            }
        }
        "k8s" | "aks" => Box::new(KubectlExecutor {
            kubectl_bin: String::from("kubectl"),
            kubeconfig,
            schema_expand_bin,
        }),
        other => {
            eprintln!("unsupported --runtime '{other}' (expected k8s or aca)");
            return 2;
        }
    };

    if daemon_mode {
        match reconciler.run_poll_loop(executor.as_ref()).await {
            Ok(_) => 0,
            Err(err) => {
                eprintln!("fdai-agent daemon error: {err}");
                1
            }
        }
    } else {
        match reconciler.reconcile_once(executor.as_ref()).await {
            Ok(outcome) => {
                println!("{outcome:?}");
                match outcome {
                    ReconcileOutcome::Failed { .. } | ReconcileOutcome::Rejected { .. } => 1,
                    _ => 0,
                }
            }
            Err(err) => {
                eprintln!("fdai-agent reconcile error: {err}");
                1
            }
        }
    }
}
