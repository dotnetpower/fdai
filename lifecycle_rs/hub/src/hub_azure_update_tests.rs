// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn parse_aca_discovery_json_extracts_workloads_console_url_and_digest_version() {
    let digest_console = format!("sha256:{}", "a".repeat(64));
    let digest_op = format!("sha256:{}", "b".repeat(64));
    let mut digest_map = BTreeMap::new();
    digest_map.insert(digest_console.clone(), String::from("0.5.6"));
    digest_map.insert(digest_op.clone(), String::from("0.5.6"));

    let raw = json!([
        {
            "name": "contoso2-fdai-ca-web-poc",
            "resourceGroup": "contoso2-fdai-rg-poc",
            "location": "Korea Central",
            "properties": {
                "latestReadyRevisionName": "contoso2-fdai-ca-web-poc--0000002",
                "configuration": {
                    "ingress": { "fqdn": "contoso2-fdai-ca-web-poc.example.koreacentral.azurecontainerapps.io" }
                },
                "template": {
                    "containers": [{ "image": format!("crtest.azurecr.io/fdai-console-v1@{digest_console}") }]
                }
            }
        },
        {
            "name": "contoso2-fdai-ca-ops-poc",
            "resourceGroup": "contoso2-fdai-rg-poc",
            "location": "Korea Central",
            "properties": {
                "latestReadyRevisionName": "contoso2-fdai-ca-ops-poc--0000002",
                "template": {
                    "containers": [{ "image": format!("crtest.azurecr.io/fdai-operator-service@{digest_op}") }]
                }
            }
        },
        {
            "name": "unrelated-app",
            "resourceGroup": "other-rg",
            "location": "eastus",
            "properties": {
                "template": {
                    "containers": [{ "image": "mcr.microsoft.com/hello-world:latest" }]
                }
            }
        }
    ])
    .to_string();

    let items = parse_aca_discovery_json(&raw, "11111111-2222-3333-4444-555555555555", &digest_map);
    assert_eq!(items.len(), 1);
    let rec = &items[0];
    assert_eq!(rec.resource_group, "contoso2-fdai-rg-poc");
    assert_eq!(rec.region, "koreacentral");
    assert_eq!(rec.runtime, "aca");
    assert_eq!(rec.current_release.as_deref(), Some("0.5.6"));
    assert_eq!(
        rec.console_url.as_deref(),
        Some("https://contoso2-fdai-ca-web-poc.example.koreacentral.azurecontainerapps.io")
    );
    assert_eq!(rec.workloads.len(), 2);
    assert_eq!(rec.workloads[0].component, "operator-service");
    assert_eq!(rec.workloads[1].component, "console-v1");
}

#[test]
fn build_update_console_argv_validates_inputs_and_supports_dry_run_and_only() -> Result<(), String> {
    let req = AzureDirectUpdateRequest {
        resource_group: String::from("contoso2-fdai-rg-poc"),
        subscription_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
        runtime: Some(String::from("aca")),
        channel: Some(String::from("RELEASE")),
        target_version: Some(String::from("v0.5.6")),
        components: Some(vec![String::from("console-v1"), String::from("core")]),
        dry_run: true,
        skip_migrations: true,
        allow_rollback: false,
        override_lifecycle_agent: false,
        accept_network_changes: false,
        check_database: false,
        check_pull: false,
        accept_database_changes: false,
        without_database_backup: false,
        grow_database_disk: None,
        edition: None,
        installation_report: None,
        go_back: None,
        restore_drill: None,
    };
    let test_pk = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    let (argv, comps, runtime, channel) =
        build_update_console_argv(&req, "https://hub.msfdai.com", false, Some(test_pk))
            .map_err(|e| e.code)?;
    assert_eq!(runtime, "aca");
    assert_eq!(channel, "RELEASE");
    assert_eq!(comps, vec!["core-control-plane", "console-v1"]);
    assert!(argv.contains(&String::from("--dry-run")));
    assert!(argv.contains(&String::from("--skip-migrations")));
    assert!(argv.contains(&String::from("core-control-plane,console-v1")));
    assert!(argv.contains(&String::from("0.5.6")));
    assert!(argv.contains(&String::from("--hub-public-key")));
    assert!(argv.contains(&String::from(test_pk)));
    assert!(!argv.contains(&String::from("--allow-dev")));

    // Dev mode passes --allow-dev. Without a registered key the public Release Hub uses the built-in
    // key, and any other Release Hub fails closed when the unsigned override is absent.
    let (dev_argv, _, _, _) =
        build_update_console_argv(&req, "https://hub.msfdai.com", true, Some(test_pk))
            .map_err(|e| e.code)?;
    assert!(dev_argv.contains(&String::from("--allow-dev")));
    if std::env::var("FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64").is_err()
        && std::env::var("FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG").is_err()
    {
        let (official, _, _, _) =
            build_update_console_argv(&req, "https://hub.msfdai.com", false, None).map_err(|e| e.code)?;
        assert!(official
            .windows(2)
            .any(|pair| pair == ["--hub-public-key", OFFICIAL_RELEASE_PUBLIC_KEY_B64]));
        for other in ["https://releases.example.com", "https://hub.msfdai.com.example.com"] {
            assert_eq!(
                build_update_console_argv(&req, other, false, None).err().map(|e| e.code),
                Some(String::from("catalog_trust_not_configured"))
            );
        }
    }

    // The trial in the database belongs to a check that includes the database change.
    let trial = AzureDirectUpdateRequest { check_database: true, skip_migrations: false, grow_database_disk: Some(128), ..req.clone() };
    let build = |r: &AzureDirectUpdateRequest| build_update_console_argv(r, "https://hub.msfdai.com", false, Some(test_pk));
    let (argv, _, _, _) = build(&trial).map_err(|e| e.code)?;
    assert!(argv.contains(&String::from("--check-database")));
    assert!(argv.windows(2).any(|w| w == ["--grow-database-disk", "128"]));
    assert!(!argv.contains(&String::from("--accept-database-changes")));
    assert!(!argv.contains(&String::from("--edition")), "without a choice the installed edition stays");
    let (argv, _, _, _) = build(&AzureDirectUpdateRequest { edition: Some(String::from("standard")), ..req.clone() }).map_err(|e| e.code)?;
    assert!(argv.windows(2).any(|w| w == ["--edition", "standard-sre"]));
    let live = AzureDirectUpdateRequest { check_database: false, accept_database_changes: true, without_database_backup: true, dry_run: false, ..trial.clone() };
    let (argv, _, _, _) = build(&live).map_err(|e| e.code)?;
    for flag in ["--accept-database-changes", "--without-database-backup"] {
        assert!(argv.iter().any(|arg| arg == flag), "{flag}");
    }
    for (wrong, code) in [
        (AzureDirectUpdateRequest { dry_run: false, ..trial.clone() }, "database_check_needs_a_check"),
        (AzureDirectUpdateRequest { skip_migrations: true, ..trial.clone() }, "database_check_needs_a_check"),
        (AzureDirectUpdateRequest { grow_database_disk: Some(100), ..trial.clone() }, "invalid_database_disk_size"),
        (AzureDirectUpdateRequest { edition: Some(String::from("premium")), ..trial.clone() }, "invalid_edition"),
    ] {
        assert_eq!(build(&wrong).err().map(|e| e.code).as_deref(), Some(code));
    }
    // The try of the network belongs to a dry run too, and an update always makes it by itself.
    let (argv, _, _, _) = build(&AzureDirectUpdateRequest { check_pull: true, ..req.clone() }).map_err(|e| e.code)?;
    assert!(argv.contains(&String::from("--check-pull")));
    let wrong = AzureDirectUpdateRequest { check_pull: true, dry_run: false, ..req.clone() };
    assert_eq!(build(&wrong).err().map(|e| e.code).as_deref(), Some("pull_check_needs_a_dry_run"));
    let sizes = DATABASE_DISK_SIZES_GB.map(|gb| gb.to_string()).join(" ");
    assert!(crate::hub_update_exec::EMBEDDED_DATABASE_UPDATE_LIB.contains(&format!("FDAI_DB_DISK_SIZES=\"{sizes}\"")));

    let bad_rg = AzureDirectUpdateRequest {
        resource_group: String::from("--bad-flag"),
        ..req.clone()
    };
    assert!(build_update_console_argv(&bad_rg, "https://hub.msfdai.com", false, Some(test_pk)).is_err());

    let dev_blocked = AzureDirectUpdateRequest {
        channel: Some(String::from("DEV")),
        ..req
    };
    assert!(build_update_console_argv(&dev_blocked, "https://hub.msfdai.com", false, Some(test_pk)).is_err());
    Ok(())
}

#[test]
fn the_update_script_holds_the_same_built_in_key() {
    let line = format!("OFFICIAL_HUB_PUBLIC_KEY_B64=\"{OFFICIAL_RELEASE_PUBLIC_KEY_B64}\"");
    assert!(crate::hub_update_exec::EMBEDDED_UPDATE_SCRIPT.contains(&line));
}

#[test]
fn trust_state_offers_the_built_in_key_only_for_the_public_release_hub() {
    let state = |url: &str| {
        crate::hub_catalog::build_catalog_trust_json(&PersistedLifecycleHubData::fresh(
            String::from(url),
            String::from("test"),
        ))
    };
    let official = state("https://hub.msfdai.com");
    assert_eq!(official["builtin_public_key_b64"], OFFICIAL_RELEASE_PUBLIC_KEY_B64);
    assert_eq!(official["builtin_key_id"].as_str().map(str::len), Some(16));
    assert_eq!(official["signing_key_ready"], true);
    // The offline catalog import keeps its own approval.
    assert_eq!(official["configured"], false);
    assert!(state("https://releases.example.com")["builtin_public_key_b64"].is_null());
}

#[test]
fn only_a_preview_without_a_subscription_takes_the_signed_in_one() -> Result<(), String> {
    let sub = "11111111-2222-3333-4444-555555555555";
    let mut req = AzureDirectUpdateRequest {
        resource_group: String::from("sample-fdai-rg-prd"),
        subscription_id: None,
        runtime: None,
        channel: None,
        target_version: None,
        components: None,
        dry_run: true,
        skip_migrations: false,
        allow_rollback: false,
        override_lifecycle_agent: false,
        accept_network_changes: false,
        check_database: false,
        check_pull: false,
        accept_database_changes: false,
        without_database_backup: false,
        grow_database_disk: None,
        edition: None,
        installation_report: None,
        go_back: None,
        restore_drill: None,
    };
    assert!(needs_dry_run_subscription(&req));
    req.subscription_id = Some(String::from("  "));
    assert!(needs_dry_run_subscription(&req));
    req.dry_run = false;
    assert!(!needs_dry_run_subscription(&req), "a live request must name its subscription itself");

    assert_eq!(signed_in_subscription(Err(String::from("az_command_timeout"))), None);
    assert_eq!(signed_in_subscription(Ok(String::from("\n"))), None);
    assert_eq!(signed_in_subscription(Ok(String::from("Please run az login\n"))), None);

    // The preview then runs in exactly the subscription that the live update will repeat.
    req.dry_run = true;
    req.subscription_id = signed_in_subscription(Ok(format!("{sub}\n")));
    assert_eq!(req.subscription_id.as_deref(), Some(sub));
    assert!(!needs_dry_run_subscription(&req));
    let (argv, _, _, _) =
        build_update_console_argv(&req, "https://hub.example.com", false, Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="))
            .map_err(|e| e.code)?;
    assert!(argv.windows(2).any(|w| w == ["--subscription", sub]));
    Ok(())
}

#[test]
fn apply_update_output_line_tracks_stages_plan_items_and_rollback() {
    let mut job = AzureDirectUpdateJob {
        job_id: String::from("azupd-1"),
        phase: String::from("running"),
        stage: String::from("discover"),
        stage_index: 1,
        stage_total: 7,
        dry_run: true,
        resource_group: String::from("rg-test"),
        subscription_id: None,
        runtime: String::from("auto"),
        channel: String::from("RELEASE"),
        requested_version: None,
        resolved_version: None,
        components: vec![String::from("console-v1")],
        delivery_mode: None,
        signature_verified: false,
        already_current: false,
        rollback_triggered: false,
        console_url: None,
        auth_status: None,
        auth_warnings: Vec::new(),
        plan_items: Vec::new(),
        stage_log: Vec::new(),
        rollouts: Vec::new(),
        manual_changes: Vec::new(),
        planned_services: Vec::new(),
        check_database: false,
        database: None,
        pull: None,
        go_back: None,
        drill: None,
        return_point: None,
        returned: None,
        database_progress: None,
        edition: None,
        log_file: None,
        started_at: String::from("2026-12-23T00:00:00Z"),
        finished_at: None,
        exit_code: None,
        message: String::new(),
        error_code: None,
        cli_command: String::new(),
        logs: Vec::new(),
        next_log_seq: 0,
        first_error: None,
    };

    for line in [
        " FDAI Console Update Plan",
        "  Resource Group   : rg-test (ACA)",
        "  Target Release   : 0.5.7 (signature_verified=true)",
        "  Delivery Mode    : digest import -> crtest (crtest.azurecr.io)",
        "  console-v1           [UPDATE]",
        "    workload : ca-fdai-web",
        "    current  : crtest.azurecr.io/fdai-console-v1@sha256:old",
        "    target   : crtest.azurecr.io/fdai-console-v1@sha256:new",
        "[update-console-azure] Rolling out console-v1 (ca-fdai-web) -> crtest.azurecr.io/fdai-console-v1@sha256:new...",
        "[update-console-azure] Console URL: https://ca-fdai-web.example.azurecontainerapps.io",
    ] {
        apply_update_output_line(&mut job, "stdout", line);
    }

    assert_eq!(job.runtime, "aca");
    assert_eq!(job.resolved_version.as_deref(), Some("0.5.7"));
    assert!(job.signature_verified);
    assert_eq!(job.stage, "rollout");
    assert_eq!(job.stage_index, 6);
    assert_eq!(job.plan_items.len(), 1);
    assert_eq!(job.plan_items[0].status, "UPDATE");
    assert_eq!(job.plan_items[0].workload, "ca-fdai-web");
    assert_eq!(
        job.console_url.as_deref(),
        Some("https://ca-fdai-web.example.azurecontainerapps.io")
    );
}

#[test]
fn record_bootstrap_completion_persists_direct_installation_without_faking_agent_enrollment() -> Result<(), &'static str> {
    let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
    record_bootstrap_completion(
        &hub,
        "contoso2-fdai-rg-poc",
        "11111111-2222-3333-4444-555555555555",
        "koreacentral",
        "container-apps",
        "self-hosted-pg",
        "lite-observe-alert",
        Some("v0.5.6"),
        Some("RELEASE"),
        Some("https://contoso2-fdai-ca-web-poc.example.azurecontainerapps.io/"),
    );

    let guard = hub.data.read().map_err(|_| "state_lock_poisoned")?;
    assert!(
        guard.installations.is_empty(),
        "bootstrap must never forge an Ed25519 agent enrollment"
    );
    let rec = guard
        .azure_direct_installations
        .get("11111111-2222-3333-4444-555555555555/contoso2-fdai-rg-poc")
        .ok_or("direct_installation_not_recorded")?;
    assert_eq!(rec.runtime, "aca");
    assert_eq!(rec.current_release.as_deref(), Some("0.5.6"));
    assert_eq!(rec.edition.as_deref(), Some("lite-observe-alert"));
    assert_eq!(
        rec.console_url.as_deref(),
        Some("https://contoso2-fdai-ca-web-poc.example.azurecontainerapps.io")
    );
    Ok(())
}

fn sample_record(sub: &str, rg: &str) -> AzureDirectInstallationRecord {
    AzureDirectInstallationRecord {
        resource_group: rg.to_string(),
        subscription_id: sub.to_string(),
        region: String::from("koreacentral"),
        runtime: String::from("aca"),
        edition: None,
        database_mode: None,
        console_url: None,
        current_release: Some(String::from("0.5.6")),
        channel: String::from("RELEASE"),
        workloads: Vec::new(),
        lifecycle_agent_detected: false,
        source: String::from("discovered"),
        last_seen_at: String::new(),
        last_updated_at: None,
    }
}

#[test]
fn a_subscription_search_keeps_only_the_clusters_that_fdai_installed() {
    let raw = json!([
        {"name": "aks-1", "resourceGroup": "rg-fdai", "location": "Korea Central", "tags": {"fdai:component": "aks-runtime"}},
        {"name": "aks-2", "resourceGroup": "RG-FDAI", "location": "koreacentral", "tags": {"fdai:component": "aks-runtime"}},
        {"name": "shop", "resourceGroup": "rg-shop", "location": "koreacentral", "tags": null},
    ])
    .to_string();
    let whole = parse_aks_discovery_json(&raw, "sub-1", true);
    assert_eq!(whole.iter().map(|r| r.resource_group.as_str()).collect::<Vec<_>>(), vec!["rg-fdai"]);
    assert_eq!((whole[0].runtime.as_str(), whole[0].region.as_str()), ("aks", "koreacentral"));
    // The operator named the resource group, so an untagged cluster counts too.
    assert_eq!(parse_aks_discovery_json(&raw, "sub-1", false).len(), 2);
    assert!(parse_aks_discovery_json("not json", "sub-1", false).is_empty());
}

#[test]
fn a_complete_search_drops_only_the_discovered_records_it_no_longer_sees() {
    let mut draft = PersistedLifecycleHubData::fresh(String::from("https://hub.msfdai.com"), String::from("test"));
    let aks = |rg: &str| AzureDirectInstallationRecord { runtime: String::from("aks"), ..sample_record("sub-1", rg) };
    let from_setup = AzureDirectInstallationRecord { source: String::from("setup"), ..sample_record("sub-1", "rg-setup") };
    for record in [
        sample_record("sub-1", "rg-kept"),
        sample_record("sub-1", "rg-deleted"),
        sample_record("sub-2", "rg-elsewhere"),
        aks("rg-aks"),
        from_setup,
    ] {
        upsert_direct_record_in(&mut draft, record, None);
    }
    // The AKS list could not be read, so nothing is concluded about AKS.
    let dropped = drop_missing_discovered_in(&mut draft, "SUB-1", &["aca"], &[sample_record("sub-1", "RG-KEPT")]);
    assert_eq!(dropped, 1);
    let keys: Vec<&str> = draft.azure_direct_installations.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["sub-1/rg-aks", "sub-1/rg-kept", "sub-1/rg-setup", "sub-2/rg-elsewhere"]);
}

#[test]
fn direct_installations_are_keyed_by_subscription_and_rg_and_adopt_legacy_keys() -> Result<(), String> {
    let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
    hub.mutate_and_persist(|d| {
        d.azure_direct_installations.insert(String::from("rg-a"), sample_record("", "rg-a"));
        Ok(())
    })
    .map_err(|e| e.code)?;
    upsert_azure_direct_installation(&hub, sample_record("SUB-1", "RG-A"), Some("azure_direct_installation_recorded"))
        .map_err(|e| e.code)?;
    upsert_azure_direct_installation(&hub, sample_record("sub-2", "rg-a"), None).map_err(|e| e.code)?;
    let g = hub.data.read().map_err(|_| String::from("lock"))?;
    let keys: Vec<&String> = g.azure_direct_installations.keys().collect();
    assert_eq!(keys, vec!["sub-1/rg-a", "sub-2/rg-a"], "legacy RG-only key must be adopted, same RG in two subs kept apart");
    assert_eq!(g.audit_records.last().map(|r| r.action.as_str()), Some("azure_direct_installation_recorded"));
    assert!(upsert_azure_direct_installation(&hub, sample_record("s", "  "), None).is_err());
    Ok(())
}

#[test]
fn persisted_update_lock_rejects_concurrent_runs_until_released_or_expired() -> Result<(), String> {
    let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
    let lock = |job: &str, exp: u64| AzureUpdateLockRecord {
        job_id: job.to_string(),
        resource_group: String::from("rg-a"),
        subscription_id: String::from("sub-1"),
        actor: String::from("tester"),
        dry_run: false,
        started_at: format_utc_rfc3339_now(),
        expires_at_unix: exp,
    };
    let far = now_unix_secs() + 3600;
    let key = acquire_update_lock(&hub, lock("job-1", far), json!({"dry_run": false})).map_err(|e| e.code)?;
    assert_eq!(key, "sub-1/rg-a");
    let second = acquire_update_lock(&hub, lock("job-2", far), Value::Null);
    assert_eq!(second.err().map(|e| e.status), Some(409));
    {
        let g = hub.data.read().map_err(|_| String::from("lock"))?;
        let started = g.audit_records.iter().filter(|r| r.action == "azure_direct_update_started").count();
        assert_eq!(started, 1);
        let rec = g.audit_records.last().ok_or("no audit")?;
        assert_eq!(rec.detail.get("dry_run"), Some(&Value::Bool(false)));
    }
    finish_update_lock(&hub, &key, "job-1", "azure_direct_update_succeeded", Some(sample_record("sub-1", "rg-a")), json!({"exit_code": 0}))
        .map_err(|e| e.code)?;
    acquire_update_lock(&hub, lock("job-3", 1), Value::Null).map_err(|e| e.code)?;
    // job-3's lock is already expired, so a new run reclaims it.
    acquire_update_lock(&hub, lock("job-4", far), Value::Null).map_err(|e| e.code)?;
    let g = hub.data.read().map_err(|_| String::from("lock"))?;
    assert_eq!(g.azure_update_locks.get("sub-1/rg-a").map(|l| l.job_id.as_str()), Some("job-4"));
    assert!(g.azure_direct_installations.contains_key("sub-1/rg-a"));
    Ok(())
}

#[test]
fn only_the_run_that_holds_the_lock_renews_it() -> Result<(), String> {
    let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
    let soon = now_unix_secs() + 60;
    let lock = AzureUpdateLockRecord {
        job_id: String::from("job-1"),
        resource_group: String::from("rg-a"),
        subscription_id: String::from("sub-1"),
        actor: String::from("tester"),
        dry_run: false,
        started_at: format_utc_rfc3339_now(),
        expires_at_unix: soon,
    };
    let key = acquire_update_lock(&hub, lock, Value::Null).map_err(|e| e.code)?;
    let until = |hub: &LifecycleHubState| hub.data.read().ok().and_then(|g| g.azure_update_locks.get("sub-1/rg-a").map(|l| l.expires_at_unix));
    renew_update_lock(&hub, &key, "job-2").map_err(|e| e.code)?;
    assert_eq!(until(&hub), Some(soon));
    renew_update_lock(&hub, &key, "job-1").map_err(|e| e.code)?;
    assert!(until(&hub).is_some_and(|at| at >= soon + 3_600));
    Ok(())
}

#[test]
fn direct_update_state_write_failure_is_surfaced() -> Result<(), String> {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-azupd-fail").map_err(String::from)?;
    let hub = LifecycleHubState::open_with_paths(
        Some(dir.join("missing-dir").join("blocked").join("state.json")),
        None,
        String::from("http://127.0.0.1:8022"),
        String::from("test"),
    );
    // Make the parent a file so the atomic state write fails.
    std::fs::write(dir.join("missing-dir"), b"x").map_err(|e| e.to_string())?;
    let res = upsert_azure_direct_installation(&hub, sample_record("sub-1", "rg-a"), None);
    assert_eq!(res.err().map(|e| e.status), Some(503));
    assert!(hub.data.read().map_err(|_| String::from("lock"))?.azure_direct_installations.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn direct_installation_record_always_serializes_workloads_array() -> Result<(), String> {
    let rec = sample_record("sub-1", "rg-setup");
    let serialized = serde_json::to_value(&rec).map_err(|e| e.to_string())?;
    assert_eq!(
        serialized.get("workloads"),
        Some(&json!([])),
        "empty workloads must serialize as [] so UI clients never read undefined.length"
    );

    // Deserializing legacy persisted records without `workloads` must still default to [].
    let legacy = json!({
        "resource_group": "rg-legacy",
        "subscription_id": "sub-1",
        "region": "koreacentral",
        "runtime": "aca",
        "channel": "RELEASE",
        "source": "setup"
    });
    let parsed: AzureDirectInstallationRecord =
        serde_json::from_value(legacy).map_err(|e| e.to_string())?;
    assert!(parsed.workloads.is_empty());
    Ok(())
}

#[test]
fn ingest_update_log_tracks_auth_preflight_repair_and_boundary_verification() {
    let mut job = AzureDirectUpdateJob {
        job_id: String::from("upd-auth-1"),
        phase: String::from("running"),
        stage: String::from("discover"),
        stage_index: 1,
        stage_total: 7,
        dry_run: false,
        resource_group: String::from("rg-cust"),
        subscription_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
        runtime: String::from("aca"),
        channel: String::from("RELEASE"),
        requested_version: None,
        resolved_version: None,
        components: vec![String::from("console-v1")],
        delivery_mode: None,
        signature_verified: false,
        already_current: false,
        rollback_triggered: false,
        console_url: None,
        auth_status: None,
        auth_warnings: Vec::new(),
        plan_items: Vec::new(),
        stage_log: Vec::new(),
        rollouts: Vec::new(),
        manual_changes: Vec::new(),
        planned_services: Vec::new(),
        check_database: false,
        database: None,
        pull: None,
        go_back: None,
        drill: None,
        return_point: None,
        returned: None,
        database_progress: None,
        edition: None,
        log_file: None,
        started_at: String::from("2026-12-24T00:00:00Z"),
        finished_at: None,
        exit_code: None,
        message: String::new(),
        error_code: None,
        cli_command: String::new(),
        logs: Vec::new(),
        next_log_seq: 0,
        first_error: None,
    };

    apply_update_output_line(&mut job, "stdout", "[update-console-azure] Running auth & configuration preflight...");
    assert_eq!(job.stage, "preflight");
    apply_update_output_line(&mut job, "stdout", "  Auth / Easy Auth : REPAIR REQUIRED (2 issue(s); app=app-1)");
    apply_update_output_line(&mut job, "stdout", "  Ingress IP Rules : 1.2.3.4/32 (clients outside these CIDRs receive HTTP 403)");
    assert_eq!(job.auth_status.as_deref(), Some("REPAIR REQUIRED (2 issue(s); app=app-1)"));
    assert_eq!(job.auth_warnings.len(), 1);
    assert!(job.auth_warnings[0].contains("1.2.3.4/32"));

    // The review step must show pending identity and role changes; a current state is not a warning.
    apply_update_output_line(&mut job, "stdout", "  Observer Access  : current");
    assert_eq!(job.auth_warnings.len(), 1);
    apply_update_output_line(&mut job, "stdout", "  Observer Access  : UPDATE REQUIRED (create 20 identities)");
    assert_eq!(job.auth_warnings[1], "Observer Access: UPDATE REQUIRED (create 20 identities)");
    apply_update_output_line(&mut job, "stdout", "[update-console-azure] Updating observer access...");
    assert_eq!(job.stage, "rollout");

    apply_update_output_line(&mut job, "stdout", "[update-console-azure] Repairing Easy Auth / Entra ID login configuration for 'ca-web' (app=app-1)...");
    assert_eq!(job.stage, "auth_repair");
    assert_eq!(job.stage_index, 6);

    apply_update_output_line(&mut job, "stdout", "[update-console-azure] Console live health & fail-closed Easy Auth verified (healthz=200, readyz=200, unauth_meta=401, unauth_mut=401, root_redirect=302->entra).");
    assert_eq!(job.stage, "verify");
    assert_eq!(job.stage_index, 7);
}

#[test]
fn a_restore_drill_runs_with_the_signed_images_and_is_never_called_an_update() -> Result<(), String> {
    let request = |mode: &str| -> Result<AzureDirectUpdateRequest, String> {
        let body = json!({"resource_group": "rg-a", "subscription_id": "11111111-2222-3333-4444-555555555555", "restore_drill": mode, "allow_rollback": true});
        let mut req = serde_json::from_value(body).map_err(|e| e.to_string())?;
        prepare_drill(&mut req, false).map_err(|e| e.code)?;
        Ok(req)
    };
    let argv = |mode: &str| -> Result<Vec<String>, String> {
        build_update_console_argv(&request(mode)?, "https://hub.msfdai.com", false, None).map(|v| v.0).map_err(|e| e.code)
    };
    let plan = argv("plan")?;
    assert_eq!(plan, ["--resource-group", "rg-a", "--subscription", "11111111-2222-3333-4444-555555555555", "--restore-drill", "plan"]);
    let run = argv("run")?;
    assert!(run.ends_with(&[String::from("--restore-drill"), String::from("run")]), "{run:?}");
    assert!(run.contains(&String::from("--hub-public-key")) && !run.contains(&String::from("--allow-rollback")), "{run:?}");

    let mut job: AzureDirectUpdateJob = serde_json::from_value(json!({
        "job_id": "azupd-1", "phase": "running", "stage": "discover", "stage_index": 1, "stage_total": 7, "dry_run": true,
        "resource_group": "rg-a", "runtime": "aca", "channel": "RELEASE", "components": [], "signature_verified": false,
        "already_current": false, "rollback_triggered": false, "plan_items": [], "started_at": "2026-01-02T03:04:05Z",
        "message": "", "cli_command": "", "logs": []
    }))
    .map_err(|e| e.to_string())?;
    job.drill = drill_of(&request("run")?);
    apply_update_output_line(&mut job, "stdout", "FDAI_STAGE_START=restore");
    apply_update_output_line(&mut job, "stdout", r#"FDAI_DRILL_JSON={"mode":"run","result":"failed","reason":"unreadable","deleted":false}"#);
    assert_eq!(job.stage_log.last().map(|s| s.id.as_str()), Some("restore"));
    assert!(job.logs.iter().all(|l| !l.message.contains("FDAI_DRILL_JSON")));
    job.phase = String::from("failed");
    finish_drill(&mut job);
    assert_eq!(job.error_code.as_deref(), Some("restore_drill_left"));
    Ok(())
}
