// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lifecycle Hub persistence: signing-key loading, fail-closed state loading, synchronous
//! PostgreSQL CAS writes, PG hydration with backoff, audit archival, retention, and the
//! out-of-blob pending candidate export.

use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::Ed25519KeyPair;
use fdai_http_runtime::{HubPgLedger, HubStorageMetrics, PgAuditArchiveRow, PgCasOutcome};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::hub_audit::{
    append_audit_archive_file, audit_archive_path, build_audit_checkpoint,
    seal_unsealed_audit_records, split_audit_archive_segment, write_audit_checkpoint_monotonic,
    AuditContext, AuditRecord,
};
use crate::hub_state::{
    command_window_state, now_unix_secs, parse_rfc3339_to_unix, sha256_hex, HubError,
    LifecycleHubState, PersistedLifecycleHubData,
};

pub const ENV_SIGNING_KEY_PKCS8_B64: &str = "FDAI_LIFECYCLE_HUB_SIGNING_KEY_PKCS8_B64";
/// The key name that the Terraform Hub roots set for both Hubs. Its value is a PKCS#8 PEM.
pub const ENV_DEVELOPMENT_SIGNING_KEY: &str = "FDAI_HUB_DEVELOPMENT_SIGNING_KEY";
pub const ENV_ALLOW_KEY_GENERATION: &str = "FDAI_LIFECYCLE_HUB_ALLOW_KEY_GENERATION";
pub const ENV_ALLOW_FRESH_STATE: &str = "FDAI_LIFECYCLE_HUB_ALLOW_FRESH_STATE";
const CANDIDATE_BLOB_KEY: &str = "pending_candidate_export";
const CANDIDATE_EXTERNAL_SHA_FIELD: &str = "raw_external_sha256";

#[must_use]
pub fn env_flag_enabled(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes" | "on"))
}

fn env_usize(name: &str, default: usize, min: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(default)
        .max(min)
}

/// Writer-side bookkeeping serialized by `LifecycleHubState::writer`.
#[derive(Debug, Default)]
pub struct WriterState {
    /// Revision stored in the PostgreSQL singleton row (the CAS token).
    pub pg_revision: u64,
    /// SHA-256 of the pending candidate export already written to its sidecar store.
    pub candidate_sha: Option<String>,
}

/// Bounded retention for operational (non-audit) collections. Audit records are never deleted.
#[derive(Clone, Debug)]
pub struct RetentionPolicy {
    pub audit_max_in_state: usize,
    pub closed_plans_per_installation: usize,
    pub reports_per_plan: usize,
    pub expired_retention_secs: u64,
    pub update_events_max: usize,
    pub bundle_imports_max: usize,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            audit_max_in_state: 5_000,
            closed_plans_per_installation: 20,
            reports_per_plan: 50,
            expired_retention_secs: 30 * 86_400,
            update_events_max: 200,
            bundle_imports_max: 50,
        }
    }
}

impl RetentionPolicy {
    #[must_use]
    pub fn from_env() -> Self {
        let d = Self::default();
        Self {
            audit_max_in_state: env_usize("FDAI_LIFECYCLE_HUB_AUDIT_MAX_IN_STATE", d.audit_max_in_state, 16),
            closed_plans_per_installation: env_usize("FDAI_LIFECYCLE_HUB_RETAIN_CLOSED_PLANS", d.closed_plans_per_installation, 1),
            reports_per_plan: env_usize("FDAI_LIFECYCLE_HUB_RETAIN_PLAN_REPORTS", d.reports_per_plan, 1),
            expired_retention_secs: env_usize("FDAI_LIFECYCLE_HUB_RETAIN_EXPIRED_DAYS", 30, 1) as u64 * 86_400,
            update_events_max: env_usize("FDAI_LIFECYCLE_HUB_RETAIN_UPDATE_EVENTS", d.update_events_max, 1),
            bundle_imports_max: env_usize("FDAI_LIFECYCLE_HUB_RETAIN_BUNDLE_IMPORTS", d.bundle_imports_max, 1),
        }
    }
}

/// Prunes operational collections; returns a non-null summary when anything was removed.
pub fn apply_retention(data: &mut PersistedLifecycleHubData, policy: &RetentionPolicy, now_u: u64) -> Value {
    let cutoff = now_u.saturating_sub(policy.expired_retention_secs);
    let mut pruned_plans = 0_usize;
    let mut pruned_reports = 0_usize;
    let mut closed_by_inst: std::collections::BTreeMap<String, Vec<(u64, String)>> = std::collections::BTreeMap::new();
    for p in data.plans.values_mut() {
        if p.reports.len() > policy.reports_per_plan {
            let drop_n = p.reports.len() - policy.reports_per_plan;
            p.reports.drain(..drop_n);
            pruned_reports += drop_n;
        }
        if !p.is_open() {
            closed_by_inst.entry(p.installation_id.clone()).or_default().push((p.sequence, p.plan_id.clone()));
        }
    }
    for (_, mut closed) in closed_by_inst {
        if closed.len() > policy.closed_plans_per_installation {
            closed.sort_unstable();
            let drop_n = closed.len() - policy.closed_plans_per_installation;
            for (_, id) in closed.into_iter().take(drop_n) {
                data.plans.remove(&id);
                pruned_plans += 1;
            }
        }
    }
    let before_cmd = data.commands.len();
    data.commands.retain(|c| {
        let (_, expired) = command_window_state(c, now_u);
        !expired || parse_rfc3339_to_unix(&c.expires_at).is_some_and(|e| e > cutoff)
    });
    let pruned_commands = before_cmd - data.commands.len();
    let mut pruned_suppressions = 0_usize;
    for inst in data.installations.values_mut() {
        let before = inst.suppressions.len();
        inst.suppressions.retain(|s| {
            let end = parse_rfc3339_to_unix(&s.ends_at).unwrap_or(0);
            end > cutoff || (!s.lifted && end > now_u)
        });
        pruned_suppressions += before - inst.suppressions.len();
    }
    let before_conf = data.confirmations.len();
    data.confirmations.retain(|c| {
        if c.status == "pending" {
            return true;
        }
        let ts = c.decided_at.as_deref().unwrap_or(c.created_at.as_str());
        parse_rfc3339_to_unix(ts).is_none_or(|t| t > cutoff)
    });
    let pruned_confirmations = before_conf - data.confirmations.len();
    let pruned_events = data.update_events.len().saturating_sub(policy.update_events_max);
    data.update_events.drain(..pruned_events);
    let pruned_bundles = data.bundle_imports.len().saturating_sub(policy.bundle_imports_max);
    data.bundle_imports.drain(..pruned_bundles);
    let total = pruned_plans + pruned_reports + pruned_commands + pruned_suppressions + pruned_confirmations + pruned_events + pruned_bundles;
    if total == 0 {
        return Value::Null;
    }
    json!({
        "plans": pruned_plans,
        "plan_reports": pruned_reports,
        "commands": pruned_commands,
        "suppressions": pruned_suppressions,
        "confirmations": pruned_confirmations,
        "update_events": pruned_events,
        "bundle_imports": pruned_bundles,
    })
}

/// Runs blocking work without stalling a multi-thread Tokio worker (`block_in_place`).
pub fn run_blocking_section<T>(f: impl FnOnce() -> T) -> T {
    match fdai_http_runtime::tokio::runtime::Handle::try_current() {
        Ok(h) if h.runtime_flavor() == fdai_http_runtime::tokio::runtime::RuntimeFlavor::MultiThread => {
            fdai_http_runtime::tokio::task::block_in_place(f)
        }
        _ => f(),
    }
}

/// Drives an async PostgreSQL operation to completion from the synchronous mutation path.
pub fn run_pg_blocking<T, Fut>(fut: Fut) -> Result<T, String>
where
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, String>> + Send + 'static,
{
    use fdai_http_runtime::tokio;
    if let Ok(h) = tokio::runtime::Handle::try_current() {
        if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
            return tokio::task::block_in_place(|| h.block_on(fut));
        }
    }
    std::thread::Builder::new()
        .name(String::from("lifecycle-hub-pg-io"))
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("pg_io_runtime_unavailable: {e}"))?;
            rt.block_on(fut)
        })
        .map_err(|e| format!("pg_io_worker_unavailable: {e}"))?
        .join()
        .map_err(|_| String::from("pg_io_worker_failed"))?
}

/// Returns the first non-empty signing key setting. The Lifecycle Hub's own name wins.
#[must_use]
pub fn signing_key_from_env() -> Option<String> {
    [ENV_SIGNING_KEY_PKCS8_B64, ENV_DEVELOPMENT_SIGNING_KEY]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|raw| !raw.trim().is_empty())
}

/// Returns the base64 body of a PEM document, or of bare base64. Escaped line breaks are accepted.
fn pem_or_base64_body(raw: &str) -> String {
    raw.replace("\\n", "\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .flat_map(str::chars)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Loads the Hub Ed25519 signing key. Precedence: env PKCS#8 (Key Vault secretref) > key file >
/// generation. In remote/PG mode a missing persisted key fails closed unless generation is allowed.
pub fn load_signing_key(
    path: Option<&Path>,
    env_pkcs8: Option<&str>,
    remote_mode: bool,
    allow_generation: bool,
) -> Result<(Ed25519KeyPair, Vec<u8>), String> {
    if let Some(raw) = env_pkcs8.map(str::trim).filter(|s| !s.is_empty()) {
        let names = format!("{ENV_SIGNING_KEY_PKCS8_B64} or {ENV_DEVELOPMENT_SIGNING_KEY}");
        let bytes = B64
            .decode(pem_or_base64_body(raw).as_bytes())
            .map_err(|_| format!("the signing key in {names} is not valid base64 or PEM"))?;
        // OpenSSL writes PKCS#8 v1, which carries no public key and needs the second parser.
        let kp = Ed25519KeyPair::from_pkcs8(&bytes)
            .or_else(|_| Ed25519KeyPair::from_pkcs8_maybe_unchecked(&bytes))
            .map_err(|_| format!("the signing key in {names} is not a valid Ed25519 PKCS#8 document"))?;
        return Ok((kp, bytes));
    }
    if let Some(p) = path {
        if fs::symlink_metadata(p).is_ok() {
            let bytes = fs::read(p)
                .map_err(|e| format!("failed to read existing Ed25519 key '{}': {e}", p.display()))?;
            let kp = Ed25519KeyPair::from_pkcs8(&bytes)
                .map_err(|_| format!("corrupt Ed25519 PKCS8 key file '{}'", p.display()))?;
            return Ok((kp, bytes));
        }
        if remote_mode && !allow_generation {
            return Err(format!(
                "Hub signing key is missing in remote mode: none of {ENV_SIGNING_KEY_PKCS8_B64}, {ENV_DEVELOPMENT_SIGNING_KEY} and key file '{}' is present. \
                 Provide the Key Vault secret (or set {ENV_ALLOW_KEY_GENERATION}=1 to deliberately mint a new key; every Agent must then re-pin it).",
                p.display()
            ));
        }
    }
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| String::from("ed25519 key generation failed"))?;
    let kp = Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| String::from("ed25519 pkcs8 decode failed"))?;
    if let Some(p) = path {
        crate::hub_security_helpers::write_file_atomic_0600(p, doc.as_ref(), true)?;
    }
    Ok((kp, doc.as_ref().to_vec()))
}

#[must_use]
pub fn candidate_sidecar_path(state_path: &Path) -> PathBuf {
    let mut os = state_path.as_os_str().to_os_string();
    os.push(".candidate-export.json");
    PathBuf::from(os)
}

fn candidate_raw_sha(cand: &Value) -> Option<String> {
    cand.get("raw").and_then(Value::as_str).map(|raw| sha256_hex(raw.as_bytes()))
}

/// Replaces the large `raw` candidate payload with a digest stub (the payload lives in a sidecar).
fn candidate_stub(cand: &Value, sha: &str) -> Value {
    let mut stub = cand.clone();
    if let Some(obj) = stub.as_object_mut() {
        obj.remove("raw");
        obj.insert(String::from(CANDIDATE_EXTERNAL_SHA_FIELD), Value::String(sha.to_string()));
    }
    stub
}

fn gzip_b64(raw: &[u8]) -> Result<String, String> {
    let mut enc = fdai_http_runtime::flate2::write::GzEncoder::new(Vec::new(), fdai_http_runtime::flate2::Compression::default());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    Ok(B64.encode(enc.finish().map_err(|e| e.to_string())?))
}

fn gunzip_b64(body: &str) -> Result<Vec<u8>, String> {
    let bytes = B64.decode(body.trim().as_bytes()).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    fdai_http_runtime::flate2::read::GzDecoder::new(bytes.as_slice())
        .take(64 * 1024 * 1024)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Re-attaches an externalized candidate payload after its digest is verified; a missing or
/// mismatching sidecar drops the pending candidate (the operator simply re-runs the update check).
fn restore_candidate(data: &mut PersistedLifecycleHubData, full: Option<Value>) -> Option<String> {
    let expected = data
        .pending_candidate_export
        .as_ref()
        .and_then(|c| c.get(CANDIDATE_EXTERNAL_SHA_FIELD))
        .and_then(Value::as_str)
        .map(String::from)?;
    match full {
        Some(v) if candidate_raw_sha(&v).as_deref() == Some(expected.as_str()) => {
            data.pending_candidate_export = Some(v);
            Some(expected)
        }
        _ => {
            fdai_http_runtime::log_structured_hub_event("hub", "warn", "pending_candidate_dropped", "state-load", "candidate sidecar missing or digest mismatch");
            data.pending_candidate_export = None;
            None
        }
    }
}

/// Fail-closed state-file load: only `NotFound` yields fresh state unless explicitly overridden.
pub fn load_state_file(
    path: &Path,
    default_endpoint: String,
    source: String,
    allow_fresh: bool,
) -> Result<(PersistedLifecycleHubData, Option<String>), String> {
    let raw = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((PersistedLifecycleHubData::fresh(default_endpoint, source), None));
        }
        Err(e) if allow_fresh => {
            eprintln!("WARN: Lifecycle Hub state '{}' unreadable ({e}); starting fresh because {ENV_ALLOW_FRESH_STATE}=1.", path.display());
            return Ok((PersistedLifecycleHubData::fresh(default_endpoint, source), None));
        }
        Err(e) => {
            return Err(format!(
                "Lifecycle Hub state '{}' could not be read ({e}); refusing to start with empty state (set {ENV_ALLOW_FRESH_STATE}=1 for labs).",
                path.display()
            ))
        }
    };
    match PersistedLifecycleHubData::decode_and_migrate(&raw) {
        Ok(mut data) => {
            let sidecar = fs::read(candidate_sidecar_path(path))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            let sha = restore_candidate(&mut data, sidecar);
            Ok((data, sha))
        }
        Err(err) if allow_fresh => {
            let backup = path.with_extension(format!("json.corrupt.{}", now_unix_secs()));
            if fs::rename(path, &backup).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let _ = fs::set_permissions(&backup, fs::Permissions::from_mode(0o600));
                }
            }
            eprintln!("WARN: Lifecycle Hub state '{}' was invalid ({err}); quarantined to '{}' because {ENV_ALLOW_FRESH_STATE}=1.", path.display(), backup.display());
            Ok((PersistedLifecycleHubData::fresh(default_endpoint, source), None))
        }
        Err(err) => Err(format!(
            "Lifecycle Hub state '{}' is invalid ({err}); refusing to start and overwrite trust pins/enrollments (set {ENV_ALLOW_FRESH_STATE}=1 to quarantine and start fresh).",
            path.display()
        )),
    }
}

/// Loads `(revision, decoded state, candidate sha)` from PostgreSQL.
pub async fn load_pg_snapshot(pg: &HubPgLedger) -> Result<Option<(u64, PersistedLifecycleHubData, Option<String>)>, String> {
    let Some((rev, raw)) = pg.load_state_with_revision().await? else {
        return Ok(None);
    };
    let mut data = PersistedLifecycleHubData::decode_and_migrate(raw.as_bytes())?;
    let needs_candidate = data
        .pending_candidate_export
        .as_ref()
        .is_some_and(|c| c.get(CANDIDATE_EXTERNAL_SHA_FIELD).is_some());
    let full = if needs_candidate {
        match pg.load_blob(CANDIDATE_BLOB_KEY).await {
            Ok(Some((_, body))) => gunzip_b64(&body).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()),
            _ => None,
        }
    } else {
        None
    };
    let sha = restore_candidate(&mut data, full);
    Ok(Some((rev, data, sha)))
}

struct EncodedDraft {
    state_json: Vec<u8>,
    candidate: Option<(String, Value)>,
}

fn encode_draft(draft: &mut PersistedLifecycleHubData) -> Result<EncodedDraft, HubError> {
    let full = draft.pending_candidate_export.take();
    let candidate = full.as_ref().and_then(|c| candidate_raw_sha(c).map(|sha| (sha, c.clone())));
    draft.pending_candidate_export = match (&full, &candidate) {
        (Some(c), Some((sha, _))) => Some(candidate_stub(c, sha)),
        (other, _) => other.clone(),
    };
    let encoded = serde_json::to_vec(&*draft);
    draft.pending_candidate_export = full;
    Ok(EncodedDraft {
        state_json: encoded.map_err(|_| HubError::unavailable("storage_unavailable"))?,
        candidate,
    })
}

impl LifecycleHubState {
    /// Atomically apply a state transition on a cloned draft, persist it synchronously (PG CAS
    /// and/or atomic file write), and commit to memory only if both validation and persistence
    /// succeed. Readers are never blocked by persistence I/O.
    pub fn mutate_and_persist<T, F>(&self, f: F) -> Result<T, HubError>
    where
        F: FnOnce(&mut PersistedLifecycleHubData) -> Result<T, HubError>,
    {
        if !self.pg_hydrated.load(Ordering::Acquire) {
            return Err(HubError::unavailable("state_not_hydrated"));
        }
        let mut writer = self.writer.lock().map_err(|_| HubError::unavailable("storage_unavailable"))?;
        let mut draft = self.data.read().map_err(|_| HubError::unavailable("storage_unavailable"))?.clone();
        let base_len = draft.audit_records.len();
        let base_last = draft.audit_records.last().map(|r| r.record_hash.clone());
        let out = f(&mut draft)?;
        self.persist_draft(&mut writer, &mut draft)?;
        let mut guard = self.data.write().map_err(|_| HubError::unavailable("storage_unavailable"))?;
        Self::carry_over_direct_audit_appends(&guard, base_len, base_last.as_deref(), &mut draft);
        *guard = draft;
        let chain_ok = self.audit_chain_ok_cached(&guard);
        drop(guard);
        self.audit_chain_intact.store(chain_ok, Ordering::Release);
        Ok(out)
    }

    /// Legacy direct writers (outside `mutate_and_persist`) may append audit records while a
    /// draft is persisting; re-chain them onto the committed draft instead of dropping them.
    fn carry_over_direct_audit_appends(
        live: &PersistedLifecycleHubData,
        base_len: usize,
        base_last: Option<&str>,
        draft: &mut PersistedLifecycleHubData,
    ) {
        if live.audit_records.len() <= base_len {
            return;
        }
        let prefix_ok = base_len == 0 || live.audit_records.get(base_len - 1).map(|r| r.record_hash.as_str()) == base_last;
        if !prefix_ok {
            return;
        }
        for r in &live.audit_records[base_len..] {
            let ctx = AuditContext {
                actor: r.actor.clone(),
                principal_kind: r.principal_kind.clone(),
                correlation_id: r.correlation_id.clone(),
            };
            Self::append_audit_with(draft, &ctx, &r.action, &r.installation_id, &r.subject, r.detail.clone());
        }
    }

    fn persist_draft(&self, writer: &mut WriterState, draft: &mut PersistedLifecycleHubData) -> Result<(), HubError> {
        draft.audit_mac_key = Some(self.audit_mac_key.clone());
        let summary = apply_retention(draft, &self.retention, now_unix_secs());
        if !summary.is_null() {
            Self::append_audit_with(draft, &AuditContext::system(), "retention_pruned", "hub", "operational-collections", summary);
        }
        let archived = split_audit_archive_segment(draft, self.retention.audit_max_in_state);
        seal_unsealed_audit_records(draft);
        let new_rev = if self.pg_ledger.is_some() {
            draft.state_version.saturating_add(1).max(writer.pg_revision.saturating_add(1))
        } else {
            draft.state_version.saturating_add(1)
        };
        draft.state_version = new_rev;
        let encoded = encode_draft(draft)?;
        let candidate_changed = encoded.candidate.as_ref().map(|(s, _)| s) != writer.candidate_sha.as_ref();
        if let Some(ref pg) = self.pg_ledger {
            self.persist_pg(writer, pg, new_rev, &encoded, &archived, candidate_changed)?;
            if let Some(ref path) = self.state_path {
                if let Err(e) = run_blocking_section(|| crate::hub_security_helpers::write_file_atomic_0600(path, &encoded.state_json, false)) {
                    HubStorageMetrics::incr(&self.storage_metrics.state_file_save_failed_total);
                    fdai_http_runtime::log_structured_hub_event("hub", "warn", "state_file_cache_save_failed", "state-writer", &e);
                }
            }
        } else if let Some(ref path) = self.state_path {
            let res = run_blocking_section(|| -> Result<(), String> {
                if !archived.is_empty() {
                    append_audit_archive_file(&audit_archive_path(path), &archived)?;
                }
                if let (true, Some((_, full))) = (candidate_changed, encoded.candidate.as_ref()) {
                    let bytes = serde_json::to_vec(full).map_err(|e| e.to_string())?;
                    crate::hub_security_helpers::write_file_atomic_0600(&candidate_sidecar_path(path), &bytes, false)?;
                }
                crate::hub_security_helpers::write_file_atomic_0600(path, &encoded.state_json, false)
            });
            if let Err(e) = res {
                HubStorageMetrics::incr(&self.storage_metrics.state_file_save_failed_total);
                fdai_http_runtime::log_structured_hub_event("hub", "error", "state_file_save_failed", "state-writer", &e);
                return Err(HubError::unavailable("storage_unavailable"));
            }
        }
        writer.candidate_sha = encoded.candidate.map(|(s, _)| s);
        if !archived.is_empty() {
            self.storage_metrics.audit_archive_records_total.fetch_add(archived.len() as u64, Ordering::Relaxed);
        }
        if let (Some(cp_path), Some(cp)) = (
            self.audit_checkpoint_path(),
            build_audit_checkpoint(draft, &self.hub_key_id, &self.audit_mac_key),
        ) {
            let mac_key = self.audit_mac_key.clone();
            if let Err(e) = run_blocking_section(move || write_audit_checkpoint_monotonic(&cp_path, &cp, &mac_key)) {
                fdai_http_runtime::log_structured_hub_event("hub", "warn", "audit_checkpoint_save_failed", "state-writer", &e);
            }
        }
        Ok(())
    }

    fn persist_pg(
        &self,
        writer: &mut WriterState,
        pg: &HubPgLedger,
        new_rev: u64,
        encoded: &EncodedDraft,
        archived: &[AuditRecord],
        candidate_changed: bool,
    ) -> Result<(), HubError> {
        let state_json = String::from_utf8(encoded.state_json.clone()).map_err(|_| HubError::unavailable("storage_unavailable"))?;
        let rows: Vec<PgAuditArchiveRow> = archived
            .iter()
            .map(|r| PgAuditArchiveRow {
                sequence: r.sequence,
                record_hash: r.record_hash.clone(),
                installation_id: r.installation_id.clone(),
                action: r.action.clone(),
                record_json: serde_json::to_string(r).unwrap_or_default(),
            })
            .collect();
        let candidate_body = match (candidate_changed, encoded.candidate.as_ref()) {
            (true, Some((sha, full))) => {
                let bytes = serde_json::to_vec(full).map_err(|_| HubError::unavailable("storage_unavailable"))?;
                Some((sha.clone(), gzip_b64(&bytes).map_err(|_| HubError::unavailable("storage_unavailable"))?))
            }
            _ => None,
        };
        let expected = writer.pg_revision;
        let pg_task = pg.clone();
        let res = run_pg_blocking(async move {
            if let Some((sha, body)) = candidate_body {
                pg_task.save_blob(CANDIDATE_BLOB_KEY, &sha, &body).await?;
            }
            pg_task.save_state_json_cas(expected, new_rev, &state_json, &rows).await
        });
        match res {
            Ok(PgCasOutcome::Saved) => {
                writer.pg_revision = new_rev;
                Ok(())
            }
            Ok(PgCasOutcome::Conflict) => {
                HubStorageMetrics::incr(&self.storage_metrics.state_cas_conflict_total);
                fdai_http_runtime::log_structured_hub_event("hub", "warn", "state_cas_conflict", "state-writer", &format!("expected revision {expected}"));
                let pg_reload = pg.clone();
                match run_pg_blocking(async move { load_pg_snapshot(&pg_reload).await }) {
                    Ok(Some((rev, data, sha))) => self.install_snapshot(writer, rev, data, sha),
                    Ok(None) => writer.pg_revision = 0,
                    Err(e) => {
                        HubStorageMetrics::incr(&self.storage_metrics.hydration_failures_total);
                        fdai_http_runtime::log_structured_hub_event("hub", "error", "state_conflict_reload_failed", "state-writer", &e);
                    }
                }
                Err(HubError::conflict("state_conflict_retry"))
            }
            Err(e) => {
                HubStorageMetrics::incr(&self.storage_metrics.pg_state_save_failed_total);
                fdai_http_runtime::log_structured_hub_event("hub", "error", "pg_state_save_failed", "state-writer", &e);
                Err(HubError::unavailable("storage_unavailable"))
            }
        }
    }

    /// Replaces in-memory state with an authoritative snapshot (caller holds the writer lock).
    fn install_snapshot(&self, writer: &mut WriterState, rev: u64, mut data: PersistedLifecycleHubData, candidate_sha: Option<String>) {
        data.audit_mac_key = Some(self.audit_mac_key.clone());
        data.state_version = data.state_version.max(rev);
        let chain_ok = self.verify_state_audit_chain(&data);
        if let Ok(mut guard) = self.data.write() {
            *guard = data;
        }
        writer.pg_revision = rev;
        writer.candidate_sha = candidate_sha;
        self.audit_chain_intact.store(chain_ok, Ordering::Release);
    }

    /// One hydration attempt from PostgreSQL. Writes are rejected (503) until this succeeds.
    pub async fn hydrate_from_pg_once(&self) -> Result<(), String> {
        let Some(pg) = self.pg_ledger.clone() else {
            self.pg_hydrated.store(true, Ordering::Release);
            return Ok(());
        };
        let snapshot = load_pg_snapshot(&pg).await?;
        let mut writer = self.writer.lock().map_err(|_| String::from("writer_lock_poisoned"))?;
        match snapshot {
            None => writer.pg_revision = 0,
            Some((rev, data, sha)) => {
                let local_newer = self.data.read().is_ok_and(|g| g.state_version > data.state_version.max(rev));
                if local_newer {
                    writer.pg_revision = rev;
                    fdai_http_runtime::log_structured_hub_event("hub", "warn", "pg_state_behind_local", "pg-hydrate", "keeping newer local snapshot; next write publishes it");
                } else {
                    self.install_snapshot(&mut writer, rev, data, sha);
                }
            }
        }
        drop(writer);
        self.pg_hydrated.store(true, Ordering::Release);
        Ok(())
    }

    /// Compatibility wrapper: a single hydration attempt that records failures.
    pub async fn hydrate_from_pg_if_configured(&self) {
        if let Err(e) = self.hydrate_from_pg_once().await {
            HubStorageMetrics::incr(&self.storage_metrics.hydration_failures_total);
            fdai_http_runtime::log_structured_hub_event("hub", "error", "pg_hydrate_failed", "pg-hydrate", &e);
        }
    }

    /// The single hydration path: retries with exponential backoff (1s..60s) until hydrated.
    pub fn spawn_pg_hydration(st: Arc<Self>) {
        if st.pg_ledger.is_none() || st.hydration_started.swap(true, Ordering::AcqRel) {
            return;
        }
        let Ok(handle) = fdai_http_runtime::tokio::runtime::Handle::try_current() else {
            st.hydration_started.store(false, Ordering::Release);
            return;
        };
        handle.spawn(async move {
            let mut backoff = std::time::Duration::from_secs(1);
            loop {
                match st.hydrate_from_pg_once().await {
                    Ok(()) => break,
                    Err(e) => {
                        HubStorageMetrics::incr(&st.storage_metrics.hydration_failures_total);
                        fdai_http_runtime::log_structured_hub_event("hub", "error", "pg_hydrate_failed", "pg-hydrate", &e);
                        fdai_http_runtime::tokio::time::sleep(backoff).await;
                        backoff = (backoff * 2).min(std::time::Duration::from_secs(60));
                    }
                }
            }
        });
    }

    /// Prometheus lines for storage health plus per-installation last-report age.
    #[must_use]
    pub fn render_storage_metrics(&self) -> String {
        let mut out = self.storage_metrics.render_prometheus("fdai_lifecycle_hub");
        out.push_str(&format!(
            "# TYPE fdai_lifecycle_hub_pg_hydrated gauge\nfdai_lifecycle_hub_pg_hydrated {}\n",
            u8::from(self.pg_hydrated.load(Ordering::Acquire))
        ));
        let now = now_unix_secs();
        if let Ok(g) = self.data.read() {
            out.push_str("# TYPE fdai_lifecycle_hub_installation_last_report_age_seconds gauge\n");
            for inst in g.installations.values() {
                if let Some(ts) = parse_rfc3339_to_unix(&inst.reported_at) {
                    let id: String = inst.installation_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
                    out.push_str(&format!(
                        "fdai_lifecycle_hub_installation_last_report_age_seconds{{installation_id=\"{id}\"}} {}\n",
                        now.saturating_sub(ts)
                    ));
                }
            }
            if let Some(a) = g.audit_anchor.as_ref() {
                out.push_str(&format!(
                    "# TYPE fdai_lifecycle_hub_audit_archived_records gauge\nfdai_lifecycle_hub_audit_archived_records {}\n",
                    a.archived_count
                ));
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "hub_store_tests.rs"]
mod tests;
