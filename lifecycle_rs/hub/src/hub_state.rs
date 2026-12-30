// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lifecycle Hub transactional state handle, Ed25519 plan signing, and constructors.
//!
//! Split modules: [`crate::hub_state_util`] (pure helpers), [`crate::hub_state_model`] (persisted
//! records), [`crate::hub_audit`] (keyed hash-chained audit + archive), [`crate::hub_store`]
//! (persistence, PG CAS, hydration, retention), and [`crate::hub_planner`] (plan evaluation).

use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

pub use crate::hub_audit::{AuditChainAnchor, AuditContext, AuditMacKey, AuditRecord};
pub use crate::hub_state_model::*;
pub use crate::hub_state_util::*;

pub const DEFAULT_RELEASE_HUB_ENDPOINT: &str = "http://127.0.0.1:8022";
pub const MAX_REPORT_BYTES: usize = 16 * 1024;
pub const MAX_ENROLLMENT_BYTES: usize = 64 * 1024;
pub const MAX_STATE_BYTES: usize = 64 * 1024;
pub const MAX_APPROVAL_BYTES: usize = 4 * 1024;
pub const MAX_CATALOG_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HubError {
    pub status: u16,
    pub code: String,
}

impl HubError {
    #[must_use]
    pub fn new(status: u16, code: impl Into<String>) -> Self {
        Self { status, code: code.into() }
    }
    #[must_use] pub fn not_found(code: impl Into<String>) -> Self { Self::new(404, code) }
    #[must_use] pub fn conflict(code: impl Into<String>) -> Self { Self::new(409, code) }
    #[must_use] pub fn unprocessable(code: impl Into<String>) -> Self { Self::new(422, code) }
    #[must_use] pub fn unavailable(code: impl Into<String>) -> Self { Self::new(503, code) }
}

/// (in-state record count, last record hash, archive anchor hash).
pub(crate) type AuditVerifyCacheKey = (u64, String, String);

pub struct LifecycleHubState {
    pub state_path: Option<PathBuf>,
    pub pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
    pub pg_hydrated: AtomicBool,
    pub(crate) hydration_started: AtomicBool,
    pub(crate) writer: Mutex<crate::hub_store::WriterState>,
    pub(crate) retention: crate::hub_store::RetentionPolicy,
    pub(crate) audit_mac_key: AuditMacKey,
    pub(crate) audit_verify_cache: Mutex<Option<(AuditVerifyCacheKey, bool)>>,
    pub storage_metrics: Arc<fdai_http_runtime::HubStorageMetrics>,
    pub poller_started: AtomicBool,
    pub audit_chain_intact: AtomicBool,
    pub remote_policy: fdai_http_runtime::HubRemotePolicy,
    pub authenticator: fdai_http_runtime::OperatorAuthenticator,
    pub op_semaphore: Arc<tokio::sync::Semaphore>,
    pub update_check_lock: tokio::sync::Mutex<()>,
    pub dev_channel_enabled: bool,
    pub hub_key_id: String,
    pub hub_public_key_b64: String,
    pub hub_public_key_pem: String,
    pub hub_public_key_bytes: Vec<u8>,
    keypair: Ed25519KeyPair,
    pub data: RwLock<PersistedLifecycleHubData>,
    pub entra_session: RwLock<Option<ActiveEntraSession>>,
    pub azure_update_runtime: RwLock<crate::hub_azure_update::AzureDirectUpdateRuntime>,
}

fn env_path(name: &str, default: &str) -> PathBuf {
    std::env::var(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| PathBuf::from(default), PathBuf::from)
}

impl LifecycleHubState {
    #[must_use]
    pub fn allowed_channels(&self) -> Vec<&'static str> {
        if self.dev_channel_enabled {
            vec!["DEV", "RELEASE_CANDIDATE", "RELEASE"]
        } else {
            vec!["RELEASE_CANDIDATE", "RELEASE"]
        }
    }

    #[must_use]
    pub fn is_channel_allowed(&self, channel: &str) -> bool {
        self.dev_channel_enabled || !channel.eq_ignore_ascii_case("DEV")
    }

    /// Opens the Hub from the environment. Invalid DSNs, unreadable/corrupt state, and (in remote
    /// mode) a missing signing key are startup errors. PG hydration runs on the single retrying path.
    pub fn try_open_from_env() -> Result<Arc<Self>, String> {
        let state_path = Some(env_path("FDAI_LIFECYCLE_HUB_STATE_PATH", ".fdai/lifecycle-hub-state.json"));
        let key_path = Some(env_path("FDAI_LIFECYCLE_HUB_KEY_FILE", ".fdai/lifecycle-hub-ed25519.pkcs8"));
        let (ep, src) = match std::env::var("FDAI_RELEASE_HUB_ENDPOINT") {
            Ok(v) if !v.trim().is_empty() => (v.trim().trim_end_matches('/').to_string(), String::from("environment")),
            _ => (String::from(DEFAULT_RELEASE_HUB_ENDPOINT), String::from("local-default")),
        };
        let pg_ledger = fdai_http_runtime::HubPgLedger::try_from_env("hub")
            .map_err(|e| format!("FDAI_LIFECYCLE_HUB_DATABASE_URL is invalid: {e}"))?;
        let remote_policy = fdai_http_runtime::HubRemotePolicy::from_env("hub");
        let st = Self::try_open_with_config_and_dev_channel(
            state_path,
            key_path,
            ep,
            src,
            pg_ledger,
            remote_policy,
            detect_dev_channel_enabled(),
        )?;
        if tokio::runtime::Handle::try_current().is_ok() {
            Self::spawn_pg_hydration(Arc::clone(&st));
            let _ = crate::hub_routes::spawn_catalog_update_poller(Arc::clone(&st));
        }
        Ok(st)
    }

    #[must_use]
    #[allow(clippy::panic)]
    pub fn open_from_env() -> Arc<Self> {
        match Self::try_open_from_env() {
            Ok(st) => st,
            Err(err) => panic!("Lifecycle Hub failed closed during startup: {err}"),
        }
    }

    #[must_use]
    pub fn open_ephemeral(release_hub_endpoint: &str) -> Arc<Self> {
        Self::open_ephemeral_with_dev_channel(release_hub_endpoint, false)
    }

    #[must_use]
    pub fn open_ephemeral_with_dev_channel(
        release_hub_endpoint: &str,
        dev_channel_enabled: bool,
    ) -> Arc<Self> {
        Self::open_with_config_and_dev_channel(
            None,
            None,
            release_hub_endpoint.to_string(),
            String::from("local-default"),
            None,
            fdai_http_runtime::HubRemotePolicy::from_env("hub"),
            dev_channel_enabled,
        )
    }

    #[must_use]
    pub fn open_with_paths(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
    ) -> Arc<Self> {
        Self::open_with_config(
            state_path,
            key_path,
            default_endpoint,
            source,
            None,
            fdai_http_runtime::HubRemotePolicy::from_env("hub"),
        )
    }

    #[must_use]
    pub fn open_with_config(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
        pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
        remote_policy: fdai_http_runtime::HubRemotePolicy,
    ) -> Arc<Self> {
        Self::open_with_config_and_dev_channel(
            state_path,
            key_path,
            default_endpoint,
            source,
            pg_ledger,
            remote_policy,
            detect_dev_channel_enabled(),
        )
    }

    #[must_use]
    #[allow(clippy::panic)]
    pub fn open_with_config_and_dev_channel(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
        pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
        remote_policy: fdai_http_runtime::HubRemotePolicy,
        dev_channel_enabled: bool,
    ) -> Arc<Self> {
        match Self::try_open_with_config_and_dev_channel(
            state_path,
            key_path,
            default_endpoint,
            source,
            pg_ledger,
            remote_policy,
            dev_channel_enabled,
        ) {
            Ok(st) => st,
            Err(err) => panic!("Lifecycle Hub failed closed during Ed25519 key initialization: {err}"),
        }
    }

    pub fn try_open_with_config_and_dev_channel(
        state_path: Option<PathBuf>,
        key_path: Option<PathBuf>,
        default_endpoint: String,
        source: String,
        pg_ledger: Option<fdai_http_runtime::HubPgLedger>,
        remote_policy: fdai_http_runtime::HubRemotePolicy,
        dev_channel_enabled: bool,
    ) -> Result<Arc<Self>, String> {
        let remote_mode = remote_policy.is_remote_mode() || pg_ledger.is_some();
        let env_key = crate::hub_store::signing_key_from_env();
        let (keypair, pkcs8) = crate::hub_store::load_signing_key(
            key_path.as_deref(),
            env_key.as_deref(),
            remote_mode,
            crate::hub_store::env_flag_enabled(crate::hub_store::ENV_ALLOW_KEY_GENERATION),
        )?;
        let audit_mac_key = AuditMacKey::derive_from_signing_key(&pkcs8);
        drop(pkcs8);
        let pub_bytes = keypair.public_key().as_ref().to_vec();
        let hub_key_id = sha256_hex(&pub_bytes).chars().take(16).collect::<String>();
        let hub_public_key_b64 = B64.encode(&pub_bytes);
        let hub_public_key_pem = encode_ed25519_spki_pem(&pub_bytes);
        let allow_fresh = crate::hub_store::env_flag_enabled(crate::hub_store::ENV_ALLOW_FRESH_STATE);
        let (mut data, candidate_sha) = match state_path.as_deref() {
            Some(p) => crate::hub_store::load_state_file(p, default_endpoint, source, allow_fresh)?,
            None => (PersistedLifecycleHubData::fresh(default_endpoint, source), None),
        };
        data.audit_mac_key = Some(audit_mac_key.clone());
        let initial_chain_ok =
            crate::hub_audit::verify_audit_segment(&data.audit_records, data.audit_anchor.as_ref(), Some(&audit_mac_key));
        let pg_hydrated = pg_ledger.is_none();
        let authenticator = fdai_http_runtime::OperatorAuthenticator::from_env()
            .unwrap_or_else(|_| fdai_http_runtime::OperatorAuthenticator::new(fdai_http_runtime::AuthMode::FailClosedUnconfigured));
        Ok(Arc::new(Self {
            state_path,
            pg_ledger,
            pg_hydrated: AtomicBool::new(pg_hydrated),
            hydration_started: AtomicBool::new(false),
            writer: Mutex::new(crate::hub_store::WriterState { pg_revision: 0, candidate_sha }),
            retention: crate::hub_store::RetentionPolicy::from_env(),
            audit_mac_key,
            audit_verify_cache: Mutex::new(None),
            storage_metrics: Arc::new(fdai_http_runtime::HubStorageMetrics::default()),
            poller_started: AtomicBool::new(false),
            audit_chain_intact: AtomicBool::new(initial_chain_ok),
            remote_policy,
            authenticator,
            op_semaphore: Arc::new(tokio::sync::Semaphore::new(16)),
            update_check_lock: tokio::sync::Mutex::new(()),
            dev_channel_enabled,
            hub_key_id,
            hub_public_key_b64,
            hub_public_key_pem,
            hub_public_key_bytes: pub_bytes,
            keypair,
            data: RwLock::new(data),
            entra_session: RwLock::new(None),
            azure_update_runtime: RwLock::new(crate::hub_azure_update::AzureDirectUpdateRuntime::default()),
        }))
    }

    pub fn spawn_background_update_poller(st: Arc<Self>) {
        let _ = crate::hub_routes::spawn_catalog_update_poller(st);
    }

    #[must_use]
    pub fn sign_b64(&self, msg: &[u8]) -> String {
        B64.encode(self.keypair.sign(msg).as_ref())
    }

    pub fn verify_ed25519_b64(pub_b64: &str, msg: &[u8], sig_b64: &str) -> bool {
        let (Ok(pk), Ok(sig)) = (B64.decode(pub_b64), B64.decode(sig_b64)) else {
            return false;
        };
        UnparsedPublicKey::new(&ED25519, &pk).verify(msg, &sig).is_ok()
    }

    #[must_use]
    pub fn current_actor(&self) -> String {
        self.entra_session
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.principal.clone()))
            .unwrap_or_else(|| String::from("local-operator"))
    }

    /// Supersede any open plans for an installation by appending a `SUPERSEDED` event (never mutating status).
    pub fn supersede_open_plans(data: &mut PersistedLifecycleHubData, installation_id: &str, now_s: &str) -> usize {
        let mut count = 0_usize;
        for plan in data.plans.values_mut() {
            if plan.installation_id == installation_id && plan.is_open() {
                plan.events.push(PlanEventRecord {
                    kind: String::from("SUPERSEDED"),
                    recorded_at: now_s.to_string(),
                });
                count += 1;
            }
        }
        count
    }
}
