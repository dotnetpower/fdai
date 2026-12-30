// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_audit::{legacy_audit_hash, read_audit_archive_file, verify_audit_segment, AuditMacKey, AUDIT_HASH_V2};
use crate::hub_state::{
    command_window_state, format_unix_rfc3339, suppression_is_active, LifecycleCommandRecord, SuppressionRecord,
    CURRENT_STATE_SCHEMA_VERSION,
};
use fdai_http_runtime::HubRemotePolicy;

fn temp_dir(tag: &str) -> Result<PathBuf, String> {
    crate::hub_security_helpers::create_secure_temp_dir(tag).map_err(String::from)
}

fn open_file_hub(dir: &Path) -> Result<Arc<LifecycleHubState>, String> {
    LifecycleHubState::try_open_with_config_and_dev_channel(
        Some(dir.join("state.json")),
        Some(dir.join("hub.pkcs8")),
        String::from("http://127.0.0.1:8022"),
        String::from("test"),
        None,
        HubRemotePolicy::default(),
        false,
    )
}

fn generated_pkcs8_b64() -> Result<String, String> {
    let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| String::from("gen"))?;
    Ok(B64.encode(doc.as_ref()))
}

#[test]
fn signing_key_env_takes_precedence_and_remote_mode_fails_closed_without_key() -> Result<(), String> {
    use fdai_http_runtime::ring::signature::KeyPair as _;
    let dir = temp_dir("fdai-key-env")?;
    let key_file = dir.join("hub.pkcs8");
    let (file_kp, _) = load_signing_key(Some(&key_file), None, false, false)?;
    assert!(key_file.is_file(), "local mode may mint and persist a key");

    let env_b64 = generated_pkcs8_b64()?;
    let (env_kp, env_bytes) = load_signing_key(Some(&key_file), Some(&env_b64), true, false)?;
    assert_ne!(env_kp.public_key().as_ref(), file_kp.public_key().as_ref(), "env key must win over the file");
    assert_eq!(B64.encode(&env_bytes), env_b64);

    assert!(load_signing_key(Some(&key_file), Some("not base64 !!"), true, false).is_err());
    assert!(load_signing_key(Some(&key_file), Some(&B64.encode(b"not pkcs8")), true, false).is_err());

    let missing = dir.join("absent.pkcs8");
    let err = load_signing_key(Some(&missing), None, true, false).err().unwrap_or_default();
    assert!(err.contains(ENV_SIGNING_KEY_PKCS8_B64), "remote mode must fail closed: {err}");
    assert!(!missing.exists(), "no key may be silently generated in remote mode");
    load_signing_key(Some(&missing), None, true, true)?;
    assert!(missing.is_file(), "explicit generation override mints and persists");
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn signing_key_accepts_the_openssl_pem_that_terraform_passes() -> Result<(), String> {
    use fdai_http_runtime::ring::signature::KeyPair as _;
    // PKCS#8 v1 prefix of an Ed25519 private key, followed by a fixed test-only seed.
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
    ];
    let seed = [9_u8; 32];
    der.extend_from_slice(&seed);
    let expected = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| String::from("seed"))?;
    let label = "PRIVATE KEY";
    let pem = format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", B64.encode(&der));

    for raw in [pem.clone(), pem.replace('\n', "\r\n"), pem.replace('\n', "\\n"), B64.encode(&der)] {
        let (kp, bytes) = load_signing_key(None, Some(&raw), true, false)?;
        assert_eq!(kp.public_key().as_ref(), expected.public_key().as_ref());
        assert_eq!(bytes, der, "every form must give the same audit key input");
    }
    let broken = format!("-----BEGIN {label}-----\nAAAA\n-----END {label}-----\n");
    let err = load_signing_key(None, Some(&broken), false, true).err().unwrap_or_default();
    assert!(err.contains(ENV_DEVELOPMENT_SIGNING_KEY), "a broken key must never be replaced: {err}");
    Ok(())
}

#[test]
fn state_load_only_treats_not_found_as_fresh() -> Result<(), String> {
    let dir = temp_dir("fdai-state-load")?;
    let ep = || String::from("http://127.0.0.1:8022");
    let src = || String::from("test");
    let (fresh, _) = load_state_file(&dir.join("absent.json"), ep(), src(), false)?;
    assert_eq!(fresh.schema_version, CURRENT_STATE_SCHEMA_VERSION);

    let corrupt = dir.join("corrupt.json");
    fs::write(&corrupt, b"{ not json").map_err(|e| e.to_string())?;
    assert!(load_state_file(&corrupt, ep(), src(), false).is_err());
    assert!(corrupt.is_file(), "corrupt state must not be moved without the lab override");
    let (quarantined, _) = load_state_file(&corrupt, ep(), src(), true)?;
    assert!(quarantined.installations.is_empty());
    assert!(!corrupt.exists(), "lab override quarantines the corrupt file");

    let unreadable = dir.join("a-directory.json");
    fs::create_dir_all(&unreadable).map_err(|e| e.to_string())?;
    assert!(load_state_file(&unreadable, ep(), src(), false).is_err(), "EISDIR/EACCES/EIO must fail startup");

    let newer = dir.join("newer.json");
    let mut doc = serde_json::to_value(PersistedLifecycleHubData::fresh(ep(), src())).map_err(|e| e.to_string())?;
    doc["schema_version"] = json!(CURRENT_STATE_SCHEMA_VERSION + 1);
    fs::write(&newer, doc.to_string()).map_err(|e| e.to_string())?;
    assert!(load_state_file(&newer, ep(), src(), false).is_err(), "a newer schema must never be overwritten");
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// Builds a pre-versioning snapshot exactly as older binaries wrote it (no schema_version,
/// RG-only direct-installation keys, `+09:00` suppression, legacy SHA-256 audit records).
fn legacy_snapshot_fixture() -> Value {
    let mut records = Vec::new();
    let mut prev = "0".repeat(64);
    for (i, action) in ["enrollment_requested", "enrollment_approved", "state_recorded"].iter().enumerate() {
        let mut r = AuditRecord {
            sequence: i as u64 + 1,
            recorded_at: format!("2026-01-0{}T00:00:00Z", i + 1),
            action: (*action).to_string(),
            installation_id: String::from("inst-legacy"),
            subject: String::from("k1"),
            previous_hash: prev.clone(),
            record_hash: String::new(),
            actor: String::new(),
            principal_kind: String::new(),
            correlation_id: String::new(),
            detail: Value::Null,
            hash_version: 0,
            mac: None,
        };
        r.record_hash = legacy_audit_hash(&r);
        prev.clone_from(&r.record_hash);
        records.push(json!({
            "sequence": r.sequence, "recorded_at": r.recorded_at, "action": r.action,
            "installation_id": r.installation_id, "subject": r.subject,
            "previous_hash": r.previous_hash, "record_hash": r.record_hash,
        }));
    }
    json!({
        "installations": {},
        "pending_enrollments": {},
        "plans": {},
        "audit_records": records,
        "commands": [{
            "command_id": "cmd-1", "installation_id": "inst-legacy", "kind": "break-glass", "actor": "op",
            "reason": "r", "scope": "installation", "starts_at": "2026-01-01T09:00:00+09:00",
            "expires_at": "2026-01-01T10:00:00+09:00", "target_action_type": null, "target_mode": null,
            "target_autonomy": null, "engage_kill_switch": false, "bypass_scopes": [], "override_count": 1
        }],
        "confirmations": [],
        "bundle_imports": [],
        "release_connection": {
            "endpoint": "http://127.0.0.1:8022", "configured_endpoint": null, "revision": 0,
            "source": "local-default", "editable": true, "requires_migration": false
        },
        "catalog_trust": {"trusted_key_id": null, "trusted_public_key_b64": null, "approved_by": null,
            "approved_at": null, "root_version": 0, "snapshot_version": 0, "timestamp_version": 0, "max_recall_sequence": 0},
        "accepted_catalog": null,
        "pending_candidate_export": null,
        "last_update_check": null,
        "update_events": [],
        "local_channels": {},
        "configuration_keys": {},
        "configurations": {},
        "native_ownership": {},
        "stencil_states": {},
        "azure_direct_installations": {
            "rg-legacy": {"resource_group": "rg-legacy", "subscription_id": "SUB-1"}
        }
    })
}

#[test]
fn older_snapshot_fixture_loads_migrates_and_extends_chain_with_keyed_records() -> Result<(), String> {
    let dir = temp_dir("fdai-legacy-snapshot")?;
    fs::write(dir.join("state.json"), legacy_snapshot_fixture().to_string()).map_err(|e| e.to_string())?;
    let st = open_file_hub(&dir)?;
    {
        let g = st.data.read().map_err(|_| String::from("lock"))?;
        assert_eq!(g.schema_version, CURRENT_STATE_SCHEMA_VERSION);
        assert!(g.azure_direct_installations.contains_key("sub-1/rg-legacy"));
        assert_eq!(g.commands[0].starts_at, "2026-01-01T00:00:00Z", "offsets normalize to UTC");
        assert!(st.verify_state_audit_chain(&g), "legacy records verify with their original recipe");
    }
    assert!(st.audit_chain_intact.load(Ordering::Acquire));
    let ctx = AuditContext {
        actor: String::from("alice@example.com"),
        principal_kind: String::from("human"),
        correlation_id: String::from("corr-1"),
    };
    fdai_http_runtime::tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(crate::hub_audit::AUDIT_CONTEXT.scope(ctx, async {
            st.mutate_and_persist(|d| {
                LifecycleHubState::append_audit_detail(d, "suppression_added", "inst-legacy", "installation", json!({"k": 1}));
                Ok(())
            })
        }))
        .map_err(|e| e.code)?;
    let g = st.data.read().map_err(|_| String::from("lock"))?;
    let last = g.audit_records.iter().rev().find(|r| r.action == "suppression_added").ok_or("no record")?;
    assert_eq!(last.hash_version, AUDIT_HASH_V2);
    assert_eq!(last.actor, "alice@example.com");
    assert_eq!(last.principal_kind, "human");
    assert_eq!(last.correlation_id, "corr-1");
    assert!(last.mac.is_some());
    assert!(st.verify_state_audit_chain(&g));

    // Tampering with the attributed actor breaks the hash; re-hashing without the key breaks the MAC.
    let mut forged = g.audit_records.clone();
    let idx = forged.iter().position(|r| r.action == "suppression_added").ok_or("missing")?;
    forged.truncate(idx + 1);
    if let Some(r) = forged.last_mut() {
        r.actor = String::from("mallory");
    }
    assert!(!verify_audit_segment(&forged, None, Some(&st.audit_mac_key)));
    if let Some(r) = forged.last_mut() {
        r.record_hash = crate::hub_audit::v2_audit_hash(r);
    }
    assert!(!verify_audit_segment(&forged, None, Some(&st.audit_mac_key)));
    assert!(verify_audit_segment(&forged, None, None), "hash-only check cannot detect a keyless rewrite");
    let other_key = AuditMacKey::derive_from_signing_key(b"some-other-key");
    assert!(!verify_audit_segment(&g.audit_records, None, Some(&other_key)));

    // Downgrade: a legacy-format record after a keyed one is rejected.
    let mut downgraded = g.audit_records.clone();
    let mut tail = AuditRecord {
        sequence: downgraded.len() as u64 + 1,
        recorded_at: String::from("2026-02-01T00:00:00Z"),
        action: String::from("forged"),
        installation_id: String::from("x"),
        subject: String::from("y"),
        previous_hash: downgraded.last().map(|r| r.record_hash.clone()).unwrap_or_default(),
        record_hash: String::new(),
        actor: String::new(),
        principal_kind: String::new(),
        correlation_id: String::new(),
        detail: Value::Null,
        hash_version: 0,
        mac: None,
    };
    tail.record_hash = legacy_audit_hash(&tail);
    downgraded.push(tail);
    assert!(!verify_audit_segment(&downgraded, None, Some(&st.audit_mac_key)));
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn audit_archive_keeps_full_chain_verifiable_and_pages_into_archive() -> Result<(), String> {
    let dir = temp_dir("fdai-audit-archive")?;
    let mut st = open_file_hub(&dir)?;
    Arc::get_mut(&mut st).ok_or("arc shared")?.retention.audit_max_in_state = 16;
    for i in 0..40 {
        st.mutate_and_persist(|d| {
            LifecycleHubState::append_audit(d, "test_event", "inst-a", &format!("n-{i}"));
            Ok(())
        })
        .map_err(|e| e.code)?;
    }
    let (in_state, anchor) = {
        let g = st.data.read().map_err(|_| String::from("lock"))?;
        (g.audit_records.clone(), g.audit_anchor.clone().ok_or("anchor missing")?)
    };
    assert!(in_state.len() <= 16);
    assert_eq!(anchor.archived_count as usize + in_state.len(), 40, "no audit record is ever lost");
    let archived = read_audit_archive_file(&audit_archive_path(&dir.join("state.json")))?;
    assert_eq!(archived.len() as u64, anchor.archived_count);
    {
        let g = st.data.read().map_err(|_| String::from("lock"))?;
        assert!(st.verify_state_audit_chain(&g));
    }
    assert!(st.verify_full_audit_chain().await?);

    let (page, intact) = st.list_audit_page(Some("inst-a"), None, 10, 20).await.map_err(|e| e.code)?;
    assert!(intact);
    let subjects: Vec<u64> = page.iter().map(|r| r.sequence).collect();
    let expected: Vec<u64> = (11..=30).rev().collect();
    assert_eq!(subjects, expected, "newest-first paging continues seamlessly into the archive");

    drop(st);
    let reopened = open_file_hub(&dir)?;
    assert!(reopened.audit_chain_intact.load(Ordering::Acquire));
    assert!(reopened.verify_full_audit_chain().await?);

    // Tampering with an archived record is detected by full verification.
    let path = audit_archive_path(&dir.join("state.json"));
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    fs::write(&path, raw.replacen("n-0", "n-X", 1)).map_err(|e| e.to_string())?;
    assert!(!reopened.verify_full_audit_chain().await?);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn retention_prunes_operational_collections_but_never_audit() -> Result<(), String> {
    let st = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let old = format_unix_rfc3339(now_unix_secs().saturating_sub(90 * 86_400));
    st.mutate_and_persist(|d| {
        for i in 0..250 {
            d.update_events.push(json!({"i": i}));
        }
        d.commands.push(LifecycleCommandRecord {
            command_id: String::from("old"),
            installation_id: String::from("i"),
            kind: String::from("break-glass"),
            actor: String::from("a"),
            reason: String::from("r"),
            scope: String::from("installation"),
            starts_at: old.clone(),
            expires_at: old.clone(),
            target_action_type: None,
            target_mode: None,
            target_autonomy: None,
            engage_kill_switch: false,
            bypass_scopes: Vec::new(),
            override_count: 1,
            request_digest: None,
        });
        LifecycleHubState::append_audit(d, "seed", "hub", "x");
        Ok(())
    })
    .map_err(|e| e.code)?;
    let g = st.data.read().map_err(|_| String::from("lock"))?;
    assert_eq!(g.update_events.len(), 200);
    assert!(g.commands.is_empty());
    let pruned = g.audit_records.iter().find(|r| r.action == "retention_pruned").ok_or("missing retention audit")?;
    assert_eq!(pruned.detail.get("update_events"), Some(&json!(50)));
    assert_eq!(pruned.detail.get("commands"), Some(&json!(1)));
    assert!(g.audit_records.iter().any(|r| r.action == "seed"));
    Ok(())
}

#[test]
fn pending_candidate_export_lives_outside_the_state_blob() -> Result<(), String> {
    let dir = temp_dir("fdai-candidate")?;
    let st = open_file_hub(&dir)?;
    let raw = "x".repeat(200_000);
    st.mutate_and_persist(|d| {
        d.pending_candidate_export = Some(json!({"revision": 7, "sha256": "abc", "raw": raw, "signature": "s", "key_id": "k"}));
        Ok(())
    })
    .map_err(|e| e.code)?;
    let state_bytes = fs::read(dir.join("state.json")).map_err(|e| e.to_string())?;
    assert!(state_bytes.len() < 50_000, "large candidate payload must not be in the main blob");
    assert!(candidate_sidecar_path(&dir.join("state.json")).is_file());
    drop(st);
    let reopened = open_file_hub(&dir)?;
    let restored = reopened
        .data
        .read()
        .map_err(|_| String::from("lock"))?
        .pending_candidate_export
        .clone()
        .ok_or("candidate not restored")?;
    assert_eq!(restored.get("raw").and_then(Value::as_str).map(str::len), Some(200_000));
    drop(reopened);
    fs::write(candidate_sidecar_path(&dir.join("state.json")), br#"{"raw":"tampered"}"#).map_err(|e| e.to_string())?;
    let tampered = open_file_hub(&dir)?;
    assert!(tampered.data.read().map_err(|_| String::from("lock"))?.pending_candidate_export.is_none());
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn unhydrated_pg_state_rejects_writes_and_counts_hydration_failures() -> Result<(), String> {
    let ledger = HubPgLedger::from_dsn("hub", "postgres://u:p@127.0.0.1:1/db")?;
    let st = LifecycleHubState::try_open_with_config_and_dev_channel(
        None,
        None,
        String::from("http://127.0.0.1:8022"),
        String::from("test"),
        Some(ledger),
        HubRemotePolicy::default(),
        false,
    )?;
    let res = st.mutate_and_persist(|_| Ok(()));
    let err = res.err().ok_or("write accepted before hydration")?;
    assert_eq!((err.status, err.code.as_str()), (503, "state_not_hydrated"));
    st.hydrate_from_pg_if_configured().await;
    assert!(!st.pg_hydrated.load(Ordering::Acquire));
    assert_eq!(st.storage_metrics.hydration_failures_total.load(Ordering::Relaxed), 1);
    assert!(st.render_storage_metrics().contains("fdai_lifecycle_hub_hydration_failures_total 1"));
    Ok(())
}

#[test]
fn remote_mode_with_persisted_key_path_fails_closed_when_key_absent() -> Result<(), String> {
    let dir = temp_dir("fdai-remote-key")?;
    let ledger = HubPgLedger::from_dsn("hub", "postgres://u:p@127.0.0.1:1/db")?;
    let res = LifecycleHubState::try_open_with_config_and_dev_channel(
        None,
        Some(dir.join("absent.pkcs8")),
        String::from("http://127.0.0.1:8022"),
        String::from("test"),
        Some(ledger),
        HubRemotePolicy::default(),
        false,
    );
    assert!(res.is_err(), "PG mode must not silently mint a signing key");
    assert!(!dir.join("absent.pkcs8").exists());
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn suppression_and_command_windows_compare_unix_time_and_honour_starts_at() {
    let now = 1_800_000_000_u64;
    let mk = |start: &str, end: &str| SuppressionRecord {
        scope: String::from("installation"),
        starts_at: start.to_string(),
        ends_at: end.to_string(),
        origin: String::from("manual"),
        failed_plan_id: None,
        lifted: false,
    };
    let now_s = format_unix_rfc3339(now);
    let in_1h = format_unix_rfc3339(now + 3600);
    let ago_1h = format_unix_rfc3339(now - 3600);
    assert!(suppression_is_active(&mk(&ago_1h, &in_1h), now));
    assert!(!suppression_is_active(&mk(&in_1h, &format_unix_rfc3339(now + 7200)), now), "future starts_at is not active");
    // `+09:00` end that is lexically "later" but already passed in UTC.
    let local_end = {
        let utc = format_unix_rfc3339(now - 60);
        let hour: u32 = utc[11..13].parse().unwrap_or(0);
        format!("{}{:02}{}+09:00", &utc[..11], (hour + 9) % 24, &utc[13..19])
    };
    if local_end[..10] == now_s[..10] {
        assert!(local_end.as_str() > now_s.as_str());
        assert!(!suppression_is_active(&mk(&ago_1h, &local_end), now), "offsets must not extend suppressions");
    }
    let cmd = LifecycleCommandRecord {
        command_id: String::from("c"),
        installation_id: String::from("i"),
        kind: String::from("break-glass"),
        actor: String::from("a"),
        reason: String::from("r"),
        scope: String::from("installation"),
        starts_at: in_1h.clone(),
        expires_at: format_unix_rfc3339(now + 7200),
        target_action_type: None,
        target_mode: None,
        target_autonomy: None,
        engage_kill_switch: false,
        bypass_scopes: Vec::new(),
        override_count: 1,
        request_digest: None,
    };
    assert_eq!(command_window_state(&cmd, now), (false, false));
    assert_eq!(command_window_state(&cmd, now + 3601), (true, false));
    assert_eq!(command_window_state(&cmd, now + 7200), (false, true));
}

#[test]
fn heartbeat_without_material_change_is_not_a_state_change() -> Result<(), String> {
    let raw = json!({
        "installation_id": "i", "enrollment": "approved", "installation_key_id": "k", "channel": "RELEASE",
        "version_range": "*", "region": "koreacentral", "allowed_regions": [], "windows": [],
        "plan_duration_minutes": 60, "product": null, "settings_digest": "s", "configuration_digest": "c",
        "reported_at": "2026-01-01T00:00:00Z", "schema_revision": 1, "current_release": "1.0.0",
        "health": "healthy", "entities": [], "suppressions": [], "last_evaluation": null, "plan_sequence": 0
    });
    let before: crate::hub_state::InstallationRecord = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    let mut after = before.clone();
    after.reported_at = String::from("2026-01-01T00:05:00Z");
    assert!(!crate::hub_state::installation_report_changed(&before, &after));
    after.health = Some(String::from("degraded"));
    assert!(crate::hub_state::installation_report_changed(&before, &after));
    Ok(())
}
