// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hash-chained, HMAC-sealed Lifecycle Hub audit trail with append-only archival.
//!
//! * Legacy records (`hash_version == 0`) keep being verified with their original
//!   `seq|recorded_at|action|installation_id|subject|previous_hash` SHA-256 recipe.
//! * New records (`hash_version == 2`) hash the canonical JSON of every field, including the
//!   authenticated `actor`, `principal_kind`, `correlation_id`, and structured `detail`, and carry an
//!   HMAC-SHA256 seal keyed by a domain-separated key derived from the Hub signing key.
//! * Once a keyed record appears in the chain, a later legacy record is a downgrade and fails.
//! * Audit records are never deleted: oversized in-state segments move to an append-only archive
//!   (sidecar JSONL or a PostgreSQL table) and the state keeps a chain anchor.

use fdai_http_runtime::ring::hmac;
use fdai_http_runtime::{format_utc_rfc3339_now, VerifiedHubPrincipal};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::hub_state::{canonical_json_bytes, sha256_hex, HubError, LifecycleHubState, PersistedLifecycleHubData};

pub const AUDIT_HASH_LEGACY: u32 = 0;
pub const AUDIT_HASH_V2: u32 = 2;
pub const AUDIT_CHECKPOINT_SCHEMA: &str = "fdai.lifecycle.audit-checkpoint.v1";
const AUDIT_MAC_KEY_DOMAIN: &[u8] = b"fdai-lifecycle-hub/audit-mac-key/v1";
const AUDIT_MAC_RECORD_DOMAIN: &str = "fdai-lifecycle-hub/audit-record/v2|";
const AUDIT_MAC_CHECKPOINT_DOMAIN: &str = "fdai-lifecycle-hub/audit-checkpoint/v1|";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AuditRecord {
    pub sequence: u64,
    pub recorded_at: String,
    pub action: String,
    pub installation_id: String,
    pub subject: String,
    pub previous_hash: String,
    pub record_hash: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub principal_kind: String,
    #[serde(default)]
    pub correlation_id: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub detail: Value,
    #[serde(default)]
    pub hash_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
}

/// Chain anchor for records moved out of the in-state list into the append-only archive.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditChainAnchor {
    pub archived_count: u64,
    pub last_archived_sequence: u64,
    pub last_archived_hash: String,
    #[serde(default)]
    pub segments: u64,
    #[serde(default)]
    pub keyed_seen: bool,
}

/// Externally persisted, HMAC-sealed head of the audit MAC chain (C-4).
/// Defeats full-chain legacy downgrade, truncation, and history-fork attacks by an adversary
/// who can rewrite the state file/database without possessing the Hub signing/MAC key.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditChainCheckpoint {
    pub schema_version: String,
    pub hub_key_id: String,
    pub sequence: u64,
    pub record_hash: String,
    pub keyed_seen: bool,
    pub recorded_at: String,
    pub mac: String,
}

/// Domain-separated HMAC key derived from the Hub signing key. `Debug` never prints key bytes.
#[derive(Clone)]
pub struct AuditMacKey(Arc<hmac::Key>);

impl std::fmt::Debug for AuditMacKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuditMacKey(<redacted>)")
    }
}

impl AuditMacKey {
    #[must_use]
    pub fn derive_from_signing_key(pkcs8: &[u8]) -> Self {
        let root = hmac::Key::new(hmac::HMAC_SHA256, pkcs8);
        let derived = hmac::sign(&root, AUDIT_MAC_KEY_DOMAIN);
        Self(Arc::new(hmac::Key::new(hmac::HMAC_SHA256, derived.as_ref())))
    }

    #[must_use]
    pub fn seal(&self, record_hash: &str) -> String {
        let tag = hmac::sign(&self.0, format!("{AUDIT_MAC_RECORD_DOMAIN}{record_hash}").as_bytes());
        hex_lower(tag.as_ref())
    }

    #[must_use]
    pub fn verify(&self, record_hash: &str, mac_hex: &str) -> bool {
        let Some(tag) = hex_decode(mac_hex) else { return false };
        hmac::verify(&self.0, format!("{AUDIT_MAC_RECORD_DOMAIN}{record_hash}").as_bytes(), &tag).is_ok()
    }

    #[must_use]
    pub fn seal_checkpoint(
        &self,
        hub_key_id: &str,
        sequence: u64,
        record_hash: &str,
        keyed_seen: bool,
        recorded_at: &str,
    ) -> String {
        let material = format!(
            "{AUDIT_MAC_CHECKPOINT_DOMAIN}{AUDIT_CHECKPOINT_SCHEMA}|{hub_key_id}|{sequence}|{record_hash}|{keyed_seen}|{recorded_at}"
        );
        hex_lower(hmac::sign(&self.0, material.as_bytes()).as_ref())
    }

    #[must_use]
    pub fn verify_checkpoint(&self, cp: &AuditChainCheckpoint) -> bool {
        if cp.schema_version != AUDIT_CHECKPOINT_SCHEMA || cp.sequence == 0 || cp.record_hash.len() != 64 {
            return false;
        }
        let Some(tag) = hex_decode(&cp.mac) else { return false };
        let material = format!(
            "{AUDIT_MAC_CHECKPOINT_DOMAIN}{}|{}|{}|{}|{}|{}",
            cp.schema_version, cp.hub_key_id, cp.sequence, cp.record_hash, cp.keyed_seen, cp.recorded_at
        );
        hmac::verify(&self.0, material.as_bytes(), &tag).is_ok()
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect()
}

/// Request-scoped audit attribution (authenticated principal + correlation id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditContext {
    pub actor: String,
    pub principal_kind: String,
    pub correlation_id: String,
}

fdai_http_runtime::tokio::task_local! {
    pub static AUDIT_CONTEXT: AuditContext;
}

impl AuditContext {
    #[must_use]
    pub fn system() -> Self {
        Self {
            actor: String::from("system"),
            principal_kind: String::from("system"),
            correlation_id: String::new(),
        }
    }

    /// The context installed by the request middleware, or the `system` context in background work.
    #[must_use]
    pub fn current() -> Self {
        AUDIT_CONTEXT.try_with(Clone::clone).unwrap_or_else(|_| Self::system())
    }

    #[must_use]
    pub fn from_request(
        st: &LifecycleHubState,
        principal: Option<&VerifiedHubPrincipal>,
        correlation_id: &str,
    ) -> Self {
        let actor = crate::hub_security_helpers::resolve_request_actor(st, principal);
        let principal_kind = match principal.map(|p| p.principal_kind) {
            Some(fdai_http_runtime::OperatorPrincipalKind::Human) => "human",
            Some(fdai_http_runtime::OperatorPrincipalKind::Workload) => "workload",
            None if st.remote_policy.is_remote_mode() => "unauthenticated",
            None => "local-operator",
        };
        Self {
            actor,
            principal_kind: String::from(principal_kind),
            correlation_id: correlation_id.chars().filter(|c| !c.is_control()).take(128).collect(),
        }
    }
}

#[must_use]
pub fn legacy_audit_hash(r: &AuditRecord) -> String {
    let mat = format!(
        "{}|{}|{}|{}|{}|{}",
        r.sequence, r.recorded_at, r.action, r.installation_id, r.subject, r.previous_hash
    );
    sha256_hex(mat.as_bytes())
}

#[must_use]
pub fn v2_audit_hash(r: &AuditRecord) -> String {
    let material = json!({
        "v": AUDIT_HASH_V2,
        "sequence": r.sequence,
        "recorded_at": r.recorded_at,
        "action": r.action,
        "installation_id": r.installation_id,
        "subject": r.subject,
        "actor": r.actor,
        "principal_kind": r.principal_kind,
        "correlation_id": r.correlation_id,
        "detail": r.detail,
        "previous_hash": r.previous_hash,
    });
    sha256_hex(&canonical_json_bytes(&material))
}

fn genesis_hash() -> String {
    "0".repeat(64)
}

/// Verifies a contiguous chain segment starting after `anchor` (or genesis).
/// With a MAC key every keyed record must carry a valid seal; legacy records after a keyed one fail.
#[must_use]
pub fn verify_audit_segment(
    records: &[AuditRecord],
    anchor: Option<&AuditChainAnchor>,
    mac_key: Option<&AuditMacKey>,
) -> bool {
    let (mut expected_prev, mut expected_seq, mut keyed_seen) = match anchor {
        Some(a) if a.last_archived_sequence > 0 => (a.last_archived_hash.clone(), a.last_archived_sequence + 1, a.keyed_seen),
        _ => (genesis_hash(), 1, false),
    };
    for r in records {
        if r.sequence != expected_seq || r.previous_hash != expected_prev {
            return false;
        }
        match r.hash_version {
            AUDIT_HASH_LEGACY => {
                let has_v2_fields = !r.actor.is_empty()
                    || !r.principal_kind.is_empty()
                    || !r.correlation_id.is_empty()
                    || !r.detail.is_null()
                    || r.mac.is_some();
                if keyed_seen || has_v2_fields || legacy_audit_hash(r) != r.record_hash {
                    return false;
                }
            }
            AUDIT_HASH_V2 => {
                if v2_audit_hash(r) != r.record_hash {
                    return false;
                }
                if let Some(key) = mac_key {
                    if !r.mac.as_deref().is_some_and(|m| key.verify(&r.record_hash, m)) {
                        return false;
                    }
                }
                keyed_seen = true;
            }
            _ => return false,
        }
        expected_prev.clone_from(&r.record_hash);
        expected_seq += 1;
    }
    true
}

fn next_audit_position(data: &PersistedLifecycleHubData) -> (u64, String) {
    if let Some(last) = data.audit_records.last() {
        return (last.sequence + 1, last.record_hash.clone());
    }
    match data.audit_anchor.as_ref() {
        Some(a) if a.last_archived_sequence > 0 => (a.last_archived_sequence + 1, a.last_archived_hash.clone()),
        _ => (1, genesis_hash()),
    }
}

/// Seals any keyed records that were appended without a MAC (e.g. before the key was attached).
pub fn seal_unsealed_audit_records(data: &mut PersistedLifecycleHubData) {
    let Some(key) = data.audit_mac_key.clone() else { return };
    for r in data.audit_records.iter_mut().rev() {
        if r.hash_version != AUDIT_HASH_V2 || r.mac.is_some() {
            break;
        }
        r.mac = Some(key.seal(&r.record_hash));
    }
}

impl LifecycleHubState {
    /// Appends a keyed audit record attributed to the request-scoped [`AuditContext`].
    pub fn append_audit(
        data: &mut PersistedLifecycleHubData,
        action: &str,
        installation_id: &str,
        subject: &str,
    ) {
        Self::append_audit_with(data, &AuditContext::current(), action, installation_id, subject, Value::Null);
    }

    /// Appends a keyed audit record with a structured `detail` payload.
    pub fn append_audit_detail(
        data: &mut PersistedLifecycleHubData,
        action: &str,
        installation_id: &str,
        subject: &str,
        detail: Value,
    ) {
        Self::append_audit_with(data, &AuditContext::current(), action, installation_id, subject, detail);
    }

    pub fn append_audit_with(
        data: &mut PersistedLifecycleHubData,
        ctx: &AuditContext,
        action: &str,
        installation_id: &str,
        subject: &str,
        detail: Value,
    ) {
        let (seq, prev) = next_audit_position(data);
        let mut rec = AuditRecord {
            sequence: seq,
            recorded_at: format_utc_rfc3339_now(),
            action: action.to_string(),
            installation_id: installation_id.to_string(),
            subject: subject.to_string(),
            previous_hash: prev,
            record_hash: String::new(),
            actor: ctx.actor.clone(),
            principal_kind: ctx.principal_kind.clone(),
            correlation_id: ctx.correlation_id.clone(),
            detail,
            hash_version: AUDIT_HASH_V2,
            mac: None,
        };
        rec.record_hash = v2_audit_hash(&rec);
        rec.mac = data.audit_mac_key.as_ref().map(|k| k.seal(&rec.record_hash));
        data.audit_records.push(rec);
    }

    /// Hash-only verification of a genesis-rooted record list (legacy API; no anchor, no MAC).
    #[must_use]
    pub fn verify_audit_chain(records: &[AuditRecord]) -> bool {
        verify_audit_segment(records, None, None)
    }

    /// Resolves the external audit checkpoint file path (`FDAI_LIFECYCLE_HUB_AUDIT_CHECKPOINT_FILE`
    /// or `<state_path>.audit-checkpoint.json`). Returns `None` for ephemeral in-memory states.
    #[must_use]
    pub fn audit_checkpoint_path(&self) -> Option<PathBuf> {
        resolve_audit_checkpoint_path(self.state_path.as_deref())
    }

    /// Builds an HMAC-sealed checkpoint of the current audit chain head.
    #[must_use]
    pub fn current_audit_checkpoint(&self, data: &PersistedLifecycleHubData) -> Option<AuditChainCheckpoint> {
        build_audit_checkpoint(data, &self.hub_key_id, &self.audit_mac_key)
    }

    /// Full keyed verification of the in-state segment against its archive anchor and external
    /// checkpoint (if configured and present).
    #[must_use]
    pub fn verify_state_audit_chain(&self, data: &PersistedLifecycleHubData) -> bool {
        if !verify_audit_segment(&data.audit_records, data.audit_anchor.as_ref(), Some(&self.audit_mac_key)) {
            return false;
        }
        if let Some(cp_path) = self.audit_checkpoint_path() {
            match read_audit_checkpoint_file(&cp_path) {
                Ok(Some(cp)) => {
                    if !verify_audit_against_checkpoint(
                        &data.audit_records,
                        data.audit_anchor.as_ref(),
                        &cp,
                        &self.audit_mac_key,
                    ) {
                        return false;
                    }
                }
                Ok(None) => {}
                Err(_) => return false,
            }
        }
        true
    }

    /// Cached keyed verification keyed by (record count, last hash, anchor hash).
    #[must_use]
    pub fn audit_chain_ok_cached(&self, data: &PersistedLifecycleHubData) -> bool {
        let key = (
            data.audit_records.len() as u64,
            data.audit_records.last().map(|r| r.record_hash.clone()).unwrap_or_default(),
            data.audit_anchor.as_ref().map(|a| a.last_archived_hash.clone()).unwrap_or_default(),
        );
        if let Ok(guard) = self.audit_verify_cache.lock() {
            if let Some((ref k, ok)) = *guard {
                if *k == key {
                    return ok;
                }
            }
        }
        let ok = self.verify_state_audit_chain(data);
        if let Ok(mut guard) = self.audit_verify_cache.lock() {
            *guard = Some((key, ok));
        }
        ok
    }

    /// Pages audit records newest-first across the in-state segment and the append-only archive.
    pub async fn list_audit_page(
        &self,
        installation_id: Option<&str>,
        action: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<AuditRecord>, bool), HubError> {
        let (mut page, in_state_matches, intact) = {
            let guard = self.data.read().map_err(|_| HubError::unavailable("storage_unavailable"))?;
            let intact = self.audit_chain_ok_cached(&guard);
            let matching: Vec<&AuditRecord> = guard
                .audit_records
                .iter()
                .rev()
                .filter(|r| installation_id.is_none_or(|f| r.installation_id == f))
                .filter(|r| action.is_none_or(|a| r.action == a))
                .collect();
            let page: Vec<AuditRecord> = matching.iter().skip(offset).take(limit).map(|r| (*r).clone()).collect();
            (page, matching.len(), intact)
        };
        if page.len() < limit {
            let archive_offset = offset.saturating_sub(in_state_matches);
            let archive_limit = limit - page.len();
            let mut older = self
                .load_archive_page(installation_id, action, archive_offset, archive_limit)
                .await
                .map_err(|_| HubError::unavailable("audit_archive_unavailable"))?;
            page.append(&mut older);
        }
        Ok((page, intact))
    }

    async fn load_archive_page(
        &self,
        installation_id: Option<&str>,
        action: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<AuditRecord>, String> {
        if let Some(ref pg) = self.pg_ledger {
            let rows = pg.load_audit_archive_page(installation_id, action, offset, limit).await?;
            return rows
                .iter()
                .map(|s| serde_json::from_str::<AuditRecord>(s).map_err(|e| e.to_string()))
                .collect();
        }
        let Some(path) = self.state_path.as_deref().map(audit_archive_path) else {
            return Ok(Vec::new());
        };
        let inst = installation_id.map(String::from);
        let act = action.map(String::from);
        let all = crate::hub_store::run_blocking_section(move || read_audit_archive_file(&path))?;
        Ok(all
            .into_iter()
            .rev()
            .filter(|r| inst.as_deref().is_none_or(|f| r.installation_id == f))
            .filter(|r| act.as_deref().is_none_or(|a| r.action == a))
            .skip(offset)
            .take(limit)
            .collect())
    }

    /// Verifies the complete chain: archive (genesis..anchor) followed by the in-state segment.
    pub async fn verify_full_audit_chain(&self) -> Result<bool, String> {
        let (records, anchor) = {
            let guard = self.data.read().map_err(|_| String::from("storage_unavailable"))?;
            (guard.audit_records.clone(), guard.audit_anchor.clone())
        };
        let archived: Vec<AuditRecord> = match anchor.as_ref().filter(|a| a.last_archived_sequence > 0) {
            None => Vec::new(),
            Some(a) => {
                if let Some(ref pg) = self.pg_ledger {
                    pg.load_audit_archive_range(1, a.last_archived_sequence)
                        .await?
                        .iter()
                        .map(|s| serde_json::from_str::<AuditRecord>(s).map_err(|e| e.to_string()))
                        .collect::<Result<_, _>>()?
                } else if let Some(path) = self.state_path.as_deref().map(audit_archive_path) {
                    crate::hub_store::run_blocking_section(move || read_audit_archive_file(&path))?
                } else {
                    Vec::new()
                }
            }
        };
        if let Some(a) = anchor.as_ref().filter(|a| a.last_archived_sequence > 0) {
            let tail_ok = archived.len() as u64 == a.archived_count
                && archived.last().is_some_and(|r| r.sequence == a.last_archived_sequence && r.record_hash == a.last_archived_hash);
            if !tail_ok {
                return Ok(false);
            }
        }
        let mut full = archived;
        full.extend(records);
        if !verify_audit_segment(&full, None, Some(&self.audit_mac_key)) {
            return Ok(false);
        }
        if let Some(cp_path) = self.audit_checkpoint_path() {
            match read_audit_checkpoint_file(&cp_path) {
                Ok(Some(cp)) => {
                    if !verify_audit_against_checkpoint(&full, None, &cp, &self.audit_mac_key) {
                        return Ok(false);
                    }
                }
                Ok(None) => {}
                Err(_) => return Ok(false),
            }
        }
        Ok(true)
    }
}

/// Builds an HMAC-sealed checkpoint of the latest persisted audit head (in-state or archived).
#[must_use]
pub fn build_audit_checkpoint(
    data: &PersistedLifecycleHubData,
    hub_key_id: &str,
    mac_key: &AuditMacKey,
) -> Option<AuditChainCheckpoint> {
    let keyed_seen = data.audit_anchor.as_ref().is_some_and(|a| a.keyed_seen)
        || data.audit_records.iter().any(|r| r.hash_version == AUDIT_HASH_V2);
    let (sequence, record_hash, recorded_at) = if let Some(last) = data.audit_records.last() {
        (last.sequence, last.record_hash.clone(), last.recorded_at.clone())
    } else {
        let a = data.audit_anchor.as_ref().filter(|a| a.last_archived_sequence > 0)?;
        (a.last_archived_sequence, a.last_archived_hash.clone(), format_utc_rfc3339_now())
    };
    let mac = mac_key.seal_checkpoint(hub_key_id, sequence, &record_hash, keyed_seen, &recorded_at);
    Some(AuditChainCheckpoint {
        schema_version: String::from(AUDIT_CHECKPOINT_SCHEMA),
        hub_key_id: hub_key_id.to_string(),
        sequence,
        record_hash,
        keyed_seen,
        recorded_at,
        mac,
    })
}

/// Verifies an audit chain segment (and optional archive anchor) against an externally persisted
/// MAC-sealed checkpoint, defeating full-chain legacy downgrade, truncation, and history forks.
#[must_use]
pub fn verify_audit_against_checkpoint(
    records: &[AuditRecord],
    anchor: Option<&AuditChainAnchor>,
    cp: &AuditChainCheckpoint,
    mac_key: &AuditMacKey,
) -> bool {
    if !mac_key.verify_checkpoint(cp) {
        return false;
    }
    let head_seq = records
        .last()
        .map(|r| r.sequence)
        .or_else(|| anchor.filter(|a| a.last_archived_sequence > 0).map(|a| a.last_archived_sequence))
        .unwrap_or(0);
    // Reject truncation / rewind below the last external checkpoint.
    if head_seq < cp.sequence {
        return false;
    }
    // Reject full-chain downgrade to legacy unsigned hash_version == 0 once keyed records existed.
    let chain_keyed = anchor.is_some_and(|a| a.keyed_seen)
        || records.iter().any(|r| r.hash_version == AUDIT_HASH_V2);
    if cp.keyed_seen && !chain_keyed {
        return false;
    }
    // Bind exact sequence -> record_hash when within the visible segment or at the archive boundary.
    if let Some(found) = records.iter().find(|r| r.sequence == cp.sequence) {
        return found.record_hash == cp.record_hash;
    }
    if let Some(a) = anchor.filter(|a| a.last_archived_sequence > 0) {
        if a.last_archived_sequence == cp.sequence {
            return a.last_archived_hash == cp.record_hash;
        }
        if a.last_archived_sequence > cp.sequence {
            // Checkpoint predates the archive cut; full archive verification checks it directly.
            return !cp.keyed_seen || a.keyed_seen;
        }
    }
    false
}

#[must_use]
pub fn resolve_audit_checkpoint_path(state_path: Option<&Path>) -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("FDAI_LIFECYCLE_HUB_AUDIT_CHECKPOINT_FILE") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    state_path.map(|p| {
        let mut os = p.as_os_str().to_os_string();
        os.push(".audit-checkpoint.json");
        PathBuf::from(os)
    })
}

pub fn read_audit_checkpoint_file(path: &Path) -> Result<Option<AuditChainCheckpoint>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("audit_checkpoint_read: {e}")),
    };
    let cp: AuditChainCheckpoint =
        serde_json::from_str(&raw).map_err(|e| format!("audit_checkpoint_decode: {e}"))?;
    Ok(Some(cp))
}

/// Atomically persists a monotonic MAC-sealed audit checkpoint (0600). Refuses to overwrite a
/// verified checkpoint with an older sequence or a downgrade from `keyed_seen=true` to `false`.
pub fn write_audit_checkpoint_monotonic(
    path: &Path,
    cp: &AuditChainCheckpoint,
    mac_key: &AuditMacKey,
) -> Result<(), String> {
    if !mac_key.verify_checkpoint(cp) {
        return Err(String::from("audit_checkpoint_invalid_mac"));
    }
    if let Some(existing) = read_audit_checkpoint_file(path)? {
        if mac_key.verify_checkpoint(&existing) {
            if cp.sequence < existing.sequence {
                return Err(format!(
                    "audit_checkpoint_regression: {} < {}",
                    cp.sequence, existing.sequence
                ));
            }
            if existing.keyed_seen && !cp.keyed_seen {
                return Err(String::from("audit_checkpoint_downgrade_blocked"));
            }
            if cp.sequence == existing.sequence && cp.record_hash == existing.record_hash {
                return Ok(());
            }
            if cp.sequence == existing.sequence && cp.record_hash != existing.record_hash {
                return Err(String::from("audit_checkpoint_fork_detected"));
            }
        }
    }
    let bytes = serde_json::to_vec_pretty(cp).map_err(|e| format!("audit_checkpoint_encode: {e}"))?;
    crate::hub_security_helpers::write_file_atomic_0600(path, &bytes, false)
}

/// Moves the oldest in-state audit records into an archive segment once the list exceeds
/// `max_in_state`, updating the chain anchor. Returns the records that must be archived
/// durably before the new state is committed.
pub fn split_audit_archive_segment(data: &mut PersistedLifecycleHubData, max_in_state: usize) -> Vec<AuditRecord> {
    if max_in_state == 0 || data.audit_records.len() <= max_in_state {
        return Vec::new();
    }
    let keep = (max_in_state * 3 / 4).max(1);
    let move_n = data.audit_records.len() - keep;
    let moved: Vec<AuditRecord> = data.audit_records.drain(..move_n).collect();
    if let Some(last) = moved.last() {
        let anchor = data.audit_anchor.get_or_insert_with(AuditChainAnchor::default);
        anchor.archived_count += moved.len() as u64;
        anchor.last_archived_sequence = last.sequence;
        anchor.last_archived_hash.clone_from(&last.record_hash);
        anchor.segments += 1;
        anchor.keyed_seen = anchor.keyed_seen || moved.iter().any(|r| r.hash_version == AUDIT_HASH_V2);
    }
    moved
}

#[must_use]
pub fn audit_archive_path(state_path: &Path) -> PathBuf {
    let mut os = state_path.as_os_str().to_os_string();
    os.push(".audit-archive.jsonl");
    PathBuf::from(os)
}

/// Durably appends records (one JSON object per line) to the 0600 append-only archive file.
pub fn append_audit_archive_file(path: &Path, records: &[AuditRecord]) -> Result<(), String> {
    if records.is_empty() {
        return Ok(());
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("audit_archive_dir: {e}"))?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts.open(path).map_err(|e| format!("audit_archive_open: {e}"))?;
    let mut buf = Vec::new();
    for r in records {
        serde_json::to_writer(&mut buf, r).map_err(|e| format!("audit_archive_encode: {e}"))?;
        buf.push(b'\n');
    }
    file.write_all(&buf).map_err(|e| format!("audit_archive_write: {e}"))?;
    file.sync_all().map_err(|e| format!("audit_archive_sync: {e}"))
}

/// Reads the archive file in sequence order. Identical duplicate lines (from a retried commit) are
/// collapsed; a conflicting duplicate sequence is an integrity error.
pub fn read_audit_archive_file(path: &Path) -> Result<Vec<AuditRecord>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("audit_archive_read: {e}")),
    };
    let mut out: Vec<AuditRecord> = Vec::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let rec: AuditRecord = serde_json::from_str(line).map_err(|e| format!("audit_archive_decode: {e}"))?;
        match out.last() {
            Some(last) if rec.sequence <= last.sequence => {
                let dup = out.iter().find(|r| r.sequence == rec.sequence);
                if dup != Some(&rec) {
                    return Err(format!("audit_archive_conflict at sequence {}", rec.sequence));
                }
            }
            _ => out.push(rec),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod checkpoint_tests {
    use super::*;
    use fdai_http_runtime::ring::rand::SystemRandom;
    use fdai_http_runtime::ring::signature::Ed25519KeyPair;

    fn test_mac_key() -> AuditMacKey {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("pkcs8");
        AuditMacKey::derive_from_signing_key(doc.as_ref())
    }

    fn build_keyed_data(mac_key: &AuditMacKey, count: usize) -> PersistedLifecycleHubData {
        let mut data = PersistedLifecycleHubData::fresh(String::from("http://127.0.0.1:8022"), String::from("test"));
        data.audit_mac_key = Some(mac_key.clone());
        for i in 1..=count {
            LifecycleHubState::append_audit(&mut data, "test_action", "inst-1", &format!("sub-{i}"));
        }
        data
    }

    #[test]
    fn c4_checkpoint_blocks_full_chain_legacy_downgrade_truncation_and_fork() -> Result<(), String> {
        let mac_key = test_mac_key();
        let data = build_keyed_data(&mac_key, 3);
        let cp = build_audit_checkpoint(&data, "hub-k1", &mac_key).ok_or("checkpoint missing")?;
        assert_eq!(cp.sequence, 3);
        assert!(cp.keyed_seen);
        assert!(verify_audit_against_checkpoint(&data.audit_records, None, &cp, &mac_key));

        // Appending record 4 continues to satisfy the seq-3 checkpoint.
        let mut extended = data.clone();
        LifecycleHubState::append_audit(&mut extended, "test_action", "inst-1", "sub-4");
        assert!(verify_audit_against_checkpoint(&extended.audit_records, None, &cp, &mac_key));

        // Attack 1: Full-chain rewrite as legacy unsigned hash_version == 0 (no MAC key needed).
        let mut legacy_chain = Vec::new();
        let mut prev = genesis_hash();
        for seq in 1..=3u64 {
            let mut rec = AuditRecord {
                sequence: seq,
                recorded_at: String::from("2026-12-24T00:00:00Z"),
                action: String::from("forged"),
                installation_id: String::from("inst-1"),
                subject: format!("forged-{seq}"),
                previous_hash: prev,
                record_hash: String::new(),
                actor: String::new(),
                principal_kind: String::new(),
                correlation_id: String::new(),
                detail: Value::Null,
                hash_version: AUDIT_HASH_LEGACY,
                mac: None,
            };
            rec.record_hash = legacy_audit_hash(&rec);
            prev = rec.record_hash.clone();
            legacy_chain.push(rec);
        }
        assert!(verify_audit_segment(&legacy_chain, None, Some(&mac_key)), "without checkpoint, legacy chain alone verifies");
        assert!(
            !verify_audit_against_checkpoint(&legacy_chain, None, &cp, &mac_key),
            "C-4 checkpoint MUST reject full-chain legacy downgrade"
        );

        // Attack 2: Truncation / rewind back to sequence 2.
        assert!(!verify_audit_against_checkpoint(&data.audit_records[..2], None, &cp, &mac_key));

        // Attack 3: History fork at sequence 3 (valid keyed chain with different hash).
        let mut forked = build_keyed_data(&mac_key, 2);
        LifecycleHubState::append_audit(&mut forked, "test_action", "inst-1", "forked-sub-3");
        assert!(!verify_audit_against_checkpoint(&forked.audit_records, None, &cp, &mac_key));

        // Attack 4: Tampered checkpoint (attacker tries clearing keyed_seen without MAC key).
        let mut forged_cp = cp.clone();
        forged_cp.keyed_seen = false;
        assert!(!verify_audit_against_checkpoint(&data.audit_records, None, &forged_cp, &mac_key));

        // Monotonic file persistence rejects rewind and fork.
        let tmp = std::env::temp_dir().join(format!("fdai-c4-cp-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        write_audit_checkpoint_monotonic(&tmp, &cp, &mac_key)?;
        let cp_older = build_audit_checkpoint(&build_keyed_data(&mac_key, 2), "hub-k1", &mac_key).ok_or("cp2")?;
        assert!(write_audit_checkpoint_monotonic(&tmp, &cp_older, &mac_key).is_err());
        let cp_fork = build_audit_checkpoint(&forked, "hub-k1", &mac_key).ok_or("cp_fork")?;
        assert!(write_audit_checkpoint_monotonic(&tmp, &cp_fork, &mac_key).is_err());
        let cp_next = build_audit_checkpoint(&extended, "hub-k1", &mac_key).ok_or("cp4")?;
        write_audit_checkpoint_monotonic(&tmp, &cp_next, &mac_key)?;
        assert_eq!(read_audit_checkpoint_file(&tmp)?, Some(cp_next));
        let _ = std::fs::remove_file(&tmp);
        Ok(())
    }
}
