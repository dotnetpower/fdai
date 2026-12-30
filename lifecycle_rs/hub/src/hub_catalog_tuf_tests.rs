// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

struct Key {
    kp: Ed25519KeyPair,
    pk: String,
    kid: String,
}

fn key() -> Key {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("pkcs8");
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("kp");
    let pk = B64.encode(kp.public_key().as_ref());
    let kid = sha256_hex(kp.public_key().as_ref())[..16].to_string();
    Key { kp, pk, kid }
}

fn sign_role(signed: &Value, signers: &[&Key]) -> Value {
    let msg = canonical_json_bytes(signed);
    let sigs: Vec<Value> = signers
        .iter()
        .map(|k| json!({"key_id": k.kid, "signature": B64.encode(k.kp.sign(&msg).as_ref())}))
        .collect();
    json!({"signed": signed, "signatures": sigs})
}

fn root(version: u64, keys: &[&Key], threshold: u64, signers: &[&Key]) -> Value {
    let body = json!({
        "role": "root",
        "version": version,
        "expires_at": "2099-01-01T00:00:00Z",
        "keys": keys.iter().map(|k| json!({"key_id": k.kid, "public_key_b64": k.pk})).collect::<Vec<_>>(),
        "threshold": threshold,
    });
    sign_role(&body, signers)
}

fn bundle(root_doc: Value, chain: Vec<Value>, role_signers: &[&Key], export_sha: &str, rev: u64, ver: u64) -> Value {
    let targets = json!({"role": "targets", "version": rev, "expires_at": "2099-01-01T00:00:00Z",
        "export_sha256": export_sha, "max_recall_sequence": 2});
    let snapshot = json!({"role": "snapshot", "version": ver, "expires_at": "2099-01-01T00:00:00Z",
        "targets_version": rev, "targets_sha256": sha256_hex(&canonical_json_bytes(&targets))});
    let timestamp = json!({"role": "timestamp", "version": ver, "expires_at": "2099-01-01T00:00:00Z",
        "snapshot_version": ver, "snapshot_sha256": sha256_hex(&canonical_json_bytes(&snapshot))});
    let mut doc = json!({
        "root": root_doc,
        "targets": sign_role(&targets, role_signers),
        "snapshot": sign_role(&snapshot, role_signers),
        "timestamp": sign_role(&timestamp, role_signers),
    });
    if !chain.is_empty() {
        doc["root_chain"] = json!(chain);
    }
    doc
}

fn pinned_trust(k: &Key) -> CatalogTrustState {
    CatalogTrustState {
        trusted_key_id: Some(k.kid.clone()),
        trusted_public_key_b64: Some(k.pk.clone()),
        ..CatalogTrustState::default()
    }
}

const NOW: u64 = 1_900_000_000;

#[test]
fn verified_metadata_yields_floors_independent_of_catalog_revision() {
    let a = key();
    let sha = "a".repeat(64);
    let doc = bundle(root(1, &[&a], 1, &[&a]), Vec::new(), &[&a], &sha, 7, 3);
    let trust = pinned_trust(&a);
    let (ev, report) = verify_tuf_bundle(&doc, &trust, &sha, 7, NOW);
    assert!(ev.verified, "{report}");
    assert_eq!(ev.floors.snapshot, 3);
    assert_eq!(ev.floors.timestamp, 3);
    assert_eq!(ev.floors.targets, 7);
    assert_eq!(ev.floors.root, 1);
    assert_eq!(ev.floors.max_recall, 2);
    assert!(!ev.root_rotation);
    // Export binding to a different SHA fails.
    let (bad, _) = verify_tuf_bundle(&doc, &trust, &"b".repeat(64), 7, NOW);
    assert_eq!(bad.reason, "tuf_export_binding_mismatch");
}

#[test]
fn root_rotation_requires_old_and_new_key_thresholds_and_no_gaps() {
    let a = key();
    let b = key();
    let c = key();
    let sha = "a".repeat(64);
    let mut trust = pinned_trust(&a);
    trust.tuf_floors = TufFloors {
        root: 1,
        root_keys: vec![TufKey { key_id: a.kid.clone(), public_key_b64: a.pk.clone() }],
        root_threshold: 1,
        ..TufFloors::default()
    };
    // v2 signed by A (old) and B (new) -> verified rotation to B.
    let ok = bundle(root(2, &[&b], 1, &[&a, &b]), Vec::new(), &[&b], &sha, 5, 5);
    let (ev, report) = verify_tuf_bundle(&ok, &trust, &sha, 5, NOW);
    assert!(ev.verified, "{report}");
    assert!(ev.root_rotation);
    assert_eq!(ev.floors.root_keys, vec![TufKey { key_id: b.kid.clone(), public_key_b64: b.pk.clone() }]);
    // v2 signed only by the new key -> rejected.
    let only_new = bundle(root(2, &[&b], 1, &[&b]), Vec::new(), &[&b], &sha, 5, 5);
    assert_eq!(verify_tuf_bundle(&only_new, &trust, &sha, 5, NOW).0.reason, "tuf_signature_invalid");
    // v2 signed only by the old key (new key never proved possession) -> rejected.
    let only_old = bundle(root(2, &[&b], 1, &[&a]), Vec::new(), &[&b], &sha, 5, 5);
    assert_eq!(verify_tuf_bundle(&only_old, &trust, &sha, 5, NOW).0.reason, "tuf_signature_invalid");
    // Jump 1 -> 3 without the intermediate root -> gap.
    let gap = bundle(root(3, &[&c], 1, &[&b, &c]), Vec::new(), &[&c], &sha, 5, 5);
    assert_eq!(verify_tuf_bundle(&gap, &trust, &sha, 5, NOW).0.reason, "tuf_root_chain_gap");
    // Same jump with the v2 root supplied in root_chain -> verified.
    let chained = bundle(
        root(3, &[&c], 1, &[&b, &c]),
        vec![root(2, &[&b], 1, &[&a, &b])],
        &[&c],
        &sha,
        5,
        5,
    );
    let (ev3, report3) = verify_tuf_bundle(&chained, &trust, &sha, 5, NOW);
    assert!(ev3.verified, "{report3}");
    assert_eq!(ev3.floors.root, 3);
    // Root rollback below the floor.
    let mut floor3 = trust.clone();
    floor3.tuf_floors.root = 3;
    floor3.tuf_floors.root_keys = vec![TufKey { key_id: c.kid.clone(), public_key_b64: c.pk.clone() }];
    assert_eq!(verify_tuf_bundle(&ok, &floor3, &sha, 5, NOW).0.reason, "tuf_rollback_detected");
}

#[test]
fn role_threshold_is_enforced() {
    let a = key();
    let b = key();
    let c = key();
    let sha = "a".repeat(64);
    let mut trust = pinned_trust(&a);
    trust.tuf_floors.root = 1;
    trust.tuf_floors.root_keys = vec![TufKey { key_id: a.kid.clone(), public_key_b64: a.pk.clone() }];
    let r2 = || root(2, &[&b, &c], 2, &[&a, &b, &c]);
    let one_sig = bundle(r2(), Vec::new(), &[&b], &sha, 4, 4);
    assert_eq!(verify_tuf_bundle(&one_sig, &trust, &sha, 4, NOW).0.reason, "tuf_signature_invalid");
    let two_sigs = bundle(r2(), Vec::new(), &[&b, &c], &sha, 4, 4);
    let (ev, report) = verify_tuf_bundle(&two_sigs, &trust, &sha, 4, NOW);
    assert!(ev.verified, "{report}");
    assert_eq!(ev.floors.root_threshold, 2);
    // Root v2 must also meet its *own* threshold (2-of-2), not just one new key.
    let weak_root = root(2, &[&b, &c], 2, &[&a, &b]);
    let weak = bundle(weak_root, Vec::new(), &[&b, &c], &sha, 4, 4);
    assert_eq!(verify_tuf_bundle(&weak, &trust, &sha, 4, NOW).0.reason, "tuf_signature_invalid");
}

#[test]
fn snapshot_floor_rollback_and_ratchet_only_from_evidence() {
    let a = key();
    let sha = "a".repeat(64);
    let mut trust = pinned_trust(&a);
    trust.tuf_floors.snapshot = 9;
    let doc = bundle(root(1, &[&a], 1, &[&a]), Vec::new(), &[&a], &sha, 10, 8);
    assert_eq!(verify_tuf_bundle(&doc, &trust, &sha, 10, NOW).0.reason, "tuf_rollback_detected");

    let mut fresh = pinned_trust(&a);
    assert_eq!(
        require_and_ratchet_tuf(&mut fresh, None, &sha, 10).err().map(|e| e.code).as_deref(),
        Some("tuf_verification_required")
    );
    let (ev, _) = verify_tuf_bundle(&doc, &fresh, &sha, 10, NOW);
    assert!(ev.verified);
    assert_eq!(
        require_and_ratchet_tuf(&mut fresh, Some(&ev), &"c".repeat(64), 10).err().map(|e| e.code).as_deref(),
        Some("tuf_verification_required")
    );
    require_and_ratchet_tuf(&mut fresh, Some(&ev), &sha, 10).expect("ratchet");
    assert_eq!(fresh.tuf_floors.snapshot, 8);
    assert_eq!(fresh.snapshot_version, 8, "display floor mirrors TUF, not catalog revision 10");
    // Pin-only trust (no key) does not require TUF.
    let mut pin_only = CatalogTrustState { approved_sha256: Some(sha.clone()), ..CatalogTrustState::default() };
    assert!(require_and_ratchet_tuf(&mut pin_only, None, &sha, 10).is_ok());
}

#[test]
fn legacy_trust_state_deserializes_with_default_floors() {
    let legacy = json!({
        "trusted_key_id": "k1", "trusted_public_key_b64": "AAAA", "approved_by": null, "approved_at": null,
        "root_version": 1, "snapshot_version": 42, "timestamp_version": 42, "max_recall_sequence": 0
    });
    let t: CatalogTrustState = serde_json::from_value(legacy).expect("legacy state");
    assert_eq!(t.tuf_floors, TufFloors::default());
    assert_eq!(t.snapshot_version, 42);
}

#[test]
fn export_trust_helper_binds_key_id_and_signature() {
    let a = key();
    let trust = pinned_trust(&a);
    let raw = br#"{"revision":1}"#;
    let sig = B64.encode(a.kp.sign(raw).as_ref());
    assert!(verify_export_against_trust(&trust, raw, &sig, Some(&a.kid)).is_ok());
    assert!(verify_export_against_trust(&trust, raw, &sig, None).is_ok());
    assert_eq!(
        verify_export_against_trust(&trust, raw, &sig, Some("other")).err().map(|e| e.code).as_deref(),
        Some("untrusted_catalog_key_id")
    );
    assert_eq!(
        verify_export_against_trust(&trust, b"tampered", &sig, None).err().map(|e| e.code).as_deref(),
        Some("catalog_signature_invalid")
    );
    let none = CatalogTrustState::default();
    assert_eq!(
        verify_export_against_trust(&none, raw, &sig, None).err().map(|e| e.code).as_deref(),
        Some("catalog_trust_not_configured")
    );
}

#[test]
fn same_revision_with_different_sha_is_rejected_on_adoption() {
    let a = key();
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:1");
    let mk_export = |marker: &str| {
        canonical_json_bytes(&json!({
            "revision": 4, "expires_at": "2099-01-01T00:00:00Z", "channels": {}, "releases": [], "marker": marker
        }))
    };
    let first = mk_export("one");
    let second = mk_export("two");
    let mut g = st.data.write().expect("lock");
    g.catalog_trust = pinned_trust(&a);
    let now = crate::hub_state::now_unix_secs();
    let ev_for = |raw: &[u8], trust: &CatalogTrustState| {
        let doc = bundle(root(1, &[&a], 1, &[&a]), Vec::new(), &[&a], &sha256_hex(raw), 4, 4);
        verify_tuf_bundle(&doc, trust, &sha256_hex(raw), 4, now).0
    };
    let ev1 = ev_for(&first, &g.catalog_trust);
    let sig1 = B64.encode(a.kp.sign(&first).as_ref());
    crate::hub_catalog::adopt_export_into_state(&st, &mut g, &first, &sig1, Some(&a.kid), "op", "t", Some(&ev1))
        .expect("first adoption");
    // Without TUF evidence adoption is refused when a key is pinned.
    let err = crate::hub_catalog::adopt_export_into_state(&st, &mut g, &first, &sig1, Some(&a.kid), "op", "t", None)
        .err();
    assert_eq!(err.map(|e| e.code).as_deref(), Some("tuf_verification_required"));
    let ev2 = ev_for(&second, &g.catalog_trust);
    let sig2 = B64.encode(a.kp.sign(&second).as_ref());
    let err = crate::hub_catalog::adopt_export_into_state(&st, &mut g, &second, &sig2, Some(&a.kid), "op", "t", Some(&ev2))
        .err();
    assert_eq!(err.map(|e| e.code).as_deref(), Some("catalog_revision_reused"));
}
