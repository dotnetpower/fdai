// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! TUF-style catalog metadata verification for Lifecycle Hub (W2-9) and the shared catalog
//! export signature / pin verification helper used by every adoption path.
//!
//! * Anti-rollback floors ([`TufFloors`]) are separate from the catalog revision and only ratchet
//!   from *verified* TUF metadata at adoption time.
//! * Root rotation: every root `N+1` must be signed by a threshold of root `N`'s keys **and** a
//!   threshold of its own keys. Intermediate roots may be shipped in `root_chain`.
//! * Role signatures support `signature` (single) or `signatures: [{key_id, signature}]` with the
//!   root-declared `threshold`.

use crate::hub_state::{
    canonical_json_bytes, sha256_hex, CatalogTrustState, HubError, LifecycleHubState, MAX_CATALOG_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A trusted root key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufKey {
    pub key_id: String,
    pub public_key_b64: String,
}

/// Persisted anti-rollback floors derived exclusively from verified TUF metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufFloors {
    #[serde(default)]
    pub root: u64,
    #[serde(default)]
    pub targets: u64,
    #[serde(default)]
    pub snapshot: u64,
    #[serde(default)]
    pub timestamp: u64,
    #[serde(default)]
    pub max_recall: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub root_keys: Vec<TufKey>,
    #[serde(default)]
    pub root_threshold: u64,
}

/// Outcome of verifying a TUF metadata bundle against the current trust state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TufEvidence {
    pub verified: bool,
    pub reason: String,
    pub export_sha256: String,
    pub export_revision: u64,
    /// Floors to persist if this evidence is adopted (only meaningful when `verified`).
    pub floors: TufFloors,
    pub root_rotation: bool,
}

/// Root keys + threshold currently trusted: the verified root chain if one was adopted,
/// otherwise the operator-pinned catalog key (threshold 1).
#[must_use]
pub fn trusted_root_keys(trust: &CatalogTrustState) -> (Vec<TufKey>, u64) {
    if !trust.tuf_floors.root_keys.is_empty() {
        let t = trust.tuf_floors.root_threshold.clamp(1, trust.tuf_floors.root_keys.len() as u64);
        return (trust.tuf_floors.root_keys.clone(), t);
    }
    let Some(pk) = trust.trusted_public_key_b64.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return (Vec::new(), 1);
    };
    let kid = trust.trusted_key_id.clone().unwrap_or_else(|| derive_key_id(pk));
    (vec![TufKey { key_id: kid, public_key_b64: pk.to_string() }], 1)
}

fn derive_key_id(pk_b64: &str) -> String {
    use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
    use fdai_http_runtime::base64::Engine as _;
    B64.decode(pk_b64)
        .map(|b| sha256_hex(&b)[..16].to_string())
        .unwrap_or_default()
}

/// Shared export trust check (W2-3/W2-9 dedupe): pinned-key signature (with key-id binding) or,
/// when no key is pinned, an exact operator-approved SHA-256 pin.
pub fn verify_export_against_trust(
    trust: &CatalogTrustState,
    raw: &[u8],
    sig_b64: &str,
    key_id_hdr: Option<&str>,
) -> Result<(), HubError> {
    let (keys, _) = trusted_root_keys(trust);
    if keys.is_empty() {
        let export_sha = sha256_hex(raw);
        let pin_ok = trust
            .approved_sha256
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(&export_sha));
        return if pin_ok { Ok(()) } else { Err(HubError::conflict("catalog_trust_not_configured")) };
    }
    let candidates: Vec<&TufKey> = match key_id_hdr.map(str::trim).filter(|s| !s.is_empty()) {
        Some(hk) => {
            let matched: Vec<&TufKey> = keys.iter().filter(|k| k.key_id == hk).collect();
            if matched.is_empty() {
                return Err(HubError::conflict("untrusted_catalog_key_id"));
            }
            matched
        }
        None => keys.iter().collect(),
    };
    if candidates
        .iter()
        .any(|k| LifecycleHubState::verify_ed25519_b64(&k.public_key_b64, raw, sig_b64))
    {
        Ok(())
    } else {
        Err(HubError::conflict("catalog_signature_invalid"))
    }
}

fn role_keys(root_signed: &Value) -> (Vec<TufKey>, u64) {
    let mut keys = Vec::new();
    if let Some(arr) = root_signed.get("keys").and_then(Value::as_array) {
        for k in arr {
            if let (Some(kid), Some(pk)) = (
                k.get("key_id").and_then(Value::as_str),
                k.get("public_key_b64").and_then(Value::as_str),
            ) {
                keys.push(TufKey { key_id: kid.to_string(), public_key_b64: pk.to_string() });
            }
        }
    } else if let (Some(kid), Some(pk)) = (
        root_signed.get("key_id").and_then(Value::as_str),
        root_signed.get("public_key_b64").and_then(Value::as_str),
    ) {
        keys.push(TufKey { key_id: kid.to_string(), public_key_b64: pk.to_string() });
    }
    keys.sort_by(|a, b| a.key_id.cmp(&b.key_id));
    keys.dedup_by(|a, b| a.public_key_b64 == b.public_key_b64);
    let threshold = root_signed
        .get("threshold")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .clamp(1, (keys.len() as u64).max(1));
    (keys, threshold)
}

fn signatures_of(role: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(s) = role.get("signature").and_then(Value::as_str) {
        out.push(s.to_string());
    }
    if let Some(arr) = role.get("signatures").and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                out.push(s.to_string());
            } else if let Some(s) = item.get("signature").or_else(|| item.get("sig")).and_then(Value::as_str) {
                out.push(s.to_string());
            }
        }
    }
    out
}

/// Count distinct trusted keys with a valid signature over the role's canonical `signed` body.
fn threshold_met(role: &Value, keys: &[TufKey], threshold: u64) -> bool {
    let Some(signed) = role.get("signed") else { return false };
    let msg = canonical_json_bytes(signed);
    let sigs = signatures_of(role);
    let verified = keys
        .iter()
        .filter(|k| sigs.iter().any(|s| LifecycleHubState::verify_ed25519_b64(&k.public_key_b64, &msg, s)))
        .count() as u64;
    !keys.is_empty() && verified >= threshold.max(1)
}

fn same_key_set(a: &[TufKey], b: &[TufKey]) -> bool {
    let mut x: Vec<&str> = a.iter().map(|k| k.public_key_b64.as_str()).collect();
    let mut y: Vec<&str> = b.iter().map(|k| k.public_key_b64.as_str()).collect();
    x.sort_unstable();
    y.sort_unstable();
    x == y
}

/// Verify the root chain; returns `(final_keys, final_threshold, final_version)` or a reason.
fn verify_root_chain(
    doc: &Value,
    trust: &CatalogTrustState,
) -> Result<(Vec<TufKey>, u64, u64), &'static str> {
    let (mut keys, mut threshold) = trusted_root_keys(trust);
    if keys.is_empty() {
        return Err("tuf_trust_not_configured");
    }
    let floor = trust.tuf_floors.root;
    let mut roots: Vec<&Value> = doc
        .get("root_chain")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let Some(final_root) = doc.get("root") else { return Err("tuf_signature_invalid") };
    roots.push(final_root);
    roots.sort_by_key(|r| r.get("signed").and_then(|s| s.get("version")).and_then(Value::as_u64).unwrap_or(0));
    let mut cur_v = floor;
    for root in roots {
        let Some(signed) = root.get("signed") else { return Err("tuf_signature_invalid") };
        let v = signed.get("version").and_then(Value::as_u64).unwrap_or(0);
        if v == 0 || v < floor {
            return Err("tuf_rollback_detected");
        }
        let (own_keys, own_t) = role_keys(signed);
        if own_keys.is_empty() {
            return Err("tuf_signature_invalid");
        }
        if v <= cur_v {
            // Re-presented current root: must be signed by and declare the trusted key set.
            if v < cur_v {
                continue;
            }
            if !threshold_met(root, &keys, threshold) || !same_key_set(&own_keys, &keys) {
                return Err("tuf_signature_invalid");
            }
            continue;
        }
        if cur_v > 0 && v != cur_v + 1 {
            return Err("tuf_root_chain_gap");
        }
        // Root N+1 must satisfy both N's threshold and its own threshold.
        if !threshold_met(root, &keys, threshold) || !threshold_met(root, &own_keys, own_t) {
            return Err("tuf_signature_invalid");
        }
        keys = own_keys;
        threshold = own_t;
        cur_v = v;
    }
    Ok((keys, threshold, cur_v.max(1)))
}

/// Pure verification of a TUF metadata bundle (no I/O). Returns evidence + a UI report.
#[must_use]
pub fn verify_tuf_bundle(
    doc: &Value,
    trust: &CatalogTrustState,
    expected_export_sha256: &str,
    expected_export_revision: u64,
    now_u: u64,
) -> (TufEvidence, Value) {
    let floors = &trust.tuf_floors;
    let chain = verify_root_chain(doc, trust);
    let signed = |role: &str| doc.get(role).and_then(|r| r.get("signed")).cloned().unwrap_or(Value::Null);
    let (root_signed, tgt_signed, snap_signed, ts_signed) =
        (signed("root"), signed("targets"), signed("snapshot"), signed("timestamp"));
    let ver = |v: &Value| v.get("version").and_then(Value::as_u64).unwrap_or(0);
    let (tgt_ver, snap_ver, ts_ver) = (ver(&tgt_signed), ver(&snap_signed), ver(&ts_signed));
    let max_recall = tgt_signed.get("max_recall_sequence").and_then(Value::as_u64).unwrap_or(0);

    let (root_ok, final_keys, final_t, root_ver) = match chain {
        Ok((k, t, v)) => (Ok(()), k, t, v),
        Err(r) => (Err(r), Vec::new(), 1, ver(&root_signed)),
    };
    let sigs_ok = root_ok.is_ok()
        && ["targets", "snapshot", "timestamp"]
            .iter()
            .all(|r| doc.get(*r).is_some_and(|role| threshold_met(role, &final_keys, final_t)));
    let floor_ok = tgt_ver >= floors.targets
        && snap_ver >= floors.snapshot
        && ts_ver >= floors.timestamp
        && max_recall >= floors.max_recall;
    let is_fresh = |s: &Value| {
        s.get("expires_at")
            .and_then(Value::as_str)
            .and_then(crate::hub_state::parse_rfc3339_to_unix)
            .is_some_and(|exp_u| exp_u > now_u)
    };
    let expired = !(is_fresh(&root_signed) && is_fresh(&tgt_signed) && is_fresh(&snap_signed) && is_fresh(&ts_signed));
    let snap_sha = sha256_hex(&canonical_json_bytes(&snap_signed));
    let tgt_sha = sha256_hex(&canonical_json_bytes(&tgt_signed));
    let chain_ok = ts_signed.get("snapshot_version").and_then(Value::as_u64) == Some(snap_ver)
        && ts_signed.get("snapshot_sha256").and_then(Value::as_str).is_some_and(|h| h.eq_ignore_ascii_case(&snap_sha))
        && snap_signed.get("targets_version").and_then(Value::as_u64) == Some(tgt_ver)
        && snap_signed.get("targets_sha256").and_then(Value::as_str).is_some_and(|h| h.eq_ignore_ascii_case(&tgt_sha));
    let export_binding_ok = tgt_signed
        .get("export_sha256")
        .and_then(Value::as_str)
        .is_some_and(|h| h.eq_ignore_ascii_case(expected_export_sha256))
        && tgt_ver == expected_export_revision.max(1);
    let reason: &'static str = match root_ok {
        Err(r) if r == "tuf_rollback_detected" || r == "tuf_root_chain_gap" => r,
        Err(_) => "tuf_signature_invalid",
        Ok(()) if !sigs_ok => "tuf_signature_invalid",
        Ok(()) if expired => "tuf_metadata_expired",
        Ok(()) if !floor_ok => "tuf_rollback_detected",
        Ok(()) if !chain_ok => "tuf_chain_hash_mismatch",
        Ok(()) if !export_binding_ok => "tuf_export_binding_mismatch",
        Ok(()) => "verified",
    };
    let verified = reason == "verified";
    let root_rotation = verified && floors.root > 0 && root_ver > floors.root;
    let new_floors = TufFloors {
        root: floors.root.max(root_ver),
        targets: floors.targets.max(tgt_ver),
        snapshot: floors.snapshot.max(snap_ver),
        timestamp: floors.timestamp.max(ts_ver),
        max_recall: floors.max_recall.max(max_recall),
        root_keys: final_keys,
        root_threshold: final_t,
    };
    let report = json!({
        "mode": "tuf",
        "verified": verified,
        "reason": reason,
        "root": {"version": root_ver, "expires_at": root_signed.get("expires_at")},
        "targets": {"version": tgt_ver, "expires_at": tgt_signed.get("expires_at")},
        "snapshot": {"version": snap_ver, "expires_at": snap_signed.get("expires_at")},
        "timestamp": {"version": ts_ver, "expires_at": ts_signed.get("expires_at")},
        "expired": expired,
        "root_rotation": root_rotation,
        "previous_root_version": floors.root,
        "root_threshold": new_floors.root_threshold,
        "max_recall_sequence": max_recall,
        "allowed_plan_types": ["upgrade"],
        "demote_operator_overrides_to_shadow": false,
    });
    let evidence = TufEvidence {
        verified,
        reason: reason.to_string(),
        export_sha256: expected_export_sha256.to_ascii_lowercase(),
        export_revision: expected_export_revision,
        floors: new_floors,
        root_rotation,
    };
    (evidence, report)
}

/// Fetch `{endpoint}/v1/catalog/metadata` and verify it. `None` when unreachable/malformed.
pub async fn fetch_tuf_evidence(
    endpoint: &str,
    trust: &CatalogTrustState,
    expected_export_sha256: &str,
    expected_export_revision: u64,
) -> Option<(TufEvidence, Value)> {
    let (status, _, bytes) = crate::hub_outbound_http::fetch_http_get_bounded(
        &format!("{}/v1/catalog/metadata", endpoint.trim_end_matches('/')),
        MAX_CATALOG_BYTES,
    )
    .await
    .ok()?;
    if status != 200 {
        return None;
    }
    let doc: Value = serde_json::from_slice(&bytes).ok()?;
    Some(verify_tuf_bundle(
        &doc,
        trust,
        expected_export_sha256,
        expected_export_revision,
        crate::hub_state::now_unix_secs(),
    ))
}

/// Returns `true` when TUF verification is mandatory for adoption (a catalog key is pinned).
#[must_use]
pub fn tuf_required(trust: &CatalogTrustState) -> bool {
    !trusted_root_keys(trust).0.is_empty()
}

/// Enforce TUF evidence for an export about to be adopted and ratchet floors / root keys.
pub fn require_and_ratchet_tuf(
    trust: &mut CatalogTrustState,
    evidence: Option<&TufEvidence>,
    export_sha256: &str,
    export_revision: u64,
) -> Result<(), HubError> {
    if !tuf_required(trust) {
        return Ok(());
    }
    let Some(ev) = evidence else {
        return Err(HubError::conflict("tuf_verification_required"));
    };
    if !ev.verified
        || !ev.export_sha256.eq_ignore_ascii_case(export_sha256)
        || ev.export_revision != export_revision
    {
        return Err(HubError::conflict("tuf_verification_required"));
    }
    let f = &ev.floors;
    let cur = &trust.tuf_floors;
    if f.root < cur.root || f.targets < cur.targets || f.snapshot < cur.snapshot
        || f.timestamp < cur.timestamp || f.max_recall < cur.max_recall
    {
        return Err(HubError::conflict("tuf_rollback_detected"));
    }
    trust.tuf_floors = f.clone();
    // Mirror the verified floors into the legacy display fields (never the catalog revision).
    trust.root_version = trust.root_version.max(f.root);
    trust.snapshot_version = f.snapshot;
    trust.timestamp_version = f.timestamp;
    trust.max_recall_sequence = trust.max_recall_sequence.max(f.max_recall);
    if let Some(primary) = f.root_keys.first() {
        if f.root_keys.len() == 1 {
            trust.trusted_key_id = Some(primary.key_id.clone());
            trust.trusted_public_key_b64 = Some(primary.public_key_b64.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "hub_catalog_tuf_tests.rs"]
mod tests;
