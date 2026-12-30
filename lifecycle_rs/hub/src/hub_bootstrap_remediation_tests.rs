// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Regression tests for the Wave-4 bootstrap remediation (W4-2..W4-17).

#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;
use crate::hub_bootstrap_exec::{
    detect_deploy_completion, parse_deploy_complete_marker, redact_log_secrets, ChildProcessInfo,
};
use std::os::unix::process::CommandExt as _;
use std::sync::Mutex;

fn make_ctx(checkpoint_path: Option<std::path::PathBuf>) -> Arc<BootstrapContext> {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    Arc::new(BootstrapContext {
        hub,
        session: RwLock::new(new_bootstrap_session(BootstrapDefaults::from_env())),
        active_task_seq: std::sync::atomic::AtomicU64::new(0),
        active_task: Mutex::new(None),
        checkpoint_path,
        checkpoint_io_lock: Arc::new(Mutex::new(())),
        test_script_override: Some((std::path::PathBuf::from("/bin/true"), false)),
    })
}

pub(super) fn sample_exec(status: &str, completed: &[&str]) -> BootstrapExecutionRecord {
    let done: Vec<String> = completed.iter().map(|s| (*s).to_string()).collect();
    BootstrapExecutionRecord {
        job_id: String::from("job-test"),
        request_id: String::from("req-test"),
        review_id: String::from("rev-test"),
        status: status.to_string(),
        dry_run: false,
        install_target: String::from("console"),
        runtime_platform: String::from("container-apps"),
        database_placement: String::from("postgres-aca"),
        region: String::from("koreacentral"),
        resource_group: Some(String::from("rg-fdai-test")),
        started_at: String::from("2026-12-24T00:00:00Z"),
        finished_at: None,
        exit_code: None,
        command_preview: String::new(),
        console_url: None,
        error_code: None,
        log_tail: String::new(),
        current_stage: Some(String::from("db_migrations")),
        completed_stages: done.clone(),
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: Some(String::from("db_migrations")),
        resume_from_stage: None,
        stage_timings: init_stage_timings("console", &done),
        job_kind: String::from("deploy"),
        child_process: None,
        notes: Vec::new(),
    }
}

async fn body_json(resp: Response) -> (StatusCode, Value) {
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    crate::hub_security_helpers::create_secure_temp_dir(tag).unwrap()
}

#[test]
fn completion_marker_ready_prefix_transient_classification_and_redaction() {
    // W4-7: explicit marker with/without url; AKS legacy READY line counts as complete.
    let with_url = parse_deploy_complete_marker("x\nFDAI_DEPLOY_COMPLETE url=https://console.contoso.com runtime=aca\n").unwrap();
    assert_eq!(with_url.url.as_deref(), Some("https://console.contoso.com"));
    assert_eq!(with_url.runtime.as_deref(), Some("aca"));
    let no_url = parse_deploy_complete_marker("FDAI_DEPLOY_COMPLETE url= runtime=aks").unwrap();
    assert!(no_url.url.is_none());
    assert_eq!(no_url.runtime.as_deref(), Some("aks"));
    assert!(parse_deploy_complete_marker("FDAI_DEPLOY_COMPLETED=1").is_none());
    let aks = detect_deploy_completion(
        "[deploy-console-azure] READY (AKS, db=managed, network=public, service_type=ClusterIP): cluster=aks-x namespace=fdai region=koreacentral",
    )
    .unwrap();
    assert!(aks.url.is_none());
    assert_eq!(aks.runtime.as_deref(), Some("aks"));
    // W4-17: generic READY text from other tools never counts.
    assert!(extract_verified_console_url("kubectl: pod READY https://evil.example.com").is_none());
    assert!(detect_deploy_completion("Pods READY 3/3").is_none());
    assert_eq!(
        extract_verified_console_url("LIFECYCLE_HUB_READY https://hub.contoso.com").as_deref(),
        Some("https://hub.contoso.com")
    );

    // W4-10: ARM in-progress / throttling conflicts are retryable transient_in_progress.
    for raw in [
        "ERROR: (AnotherOperationInProgress) Another operation on this or dependent resource is in progress. Retry-After: 120",
        "ERROR: (DeploymentActive) The deployment 'x' is already active",
        "ERROR: (ServerBusy) The server is busy",
        "ERROR: (SubscriptionRequestsThrottled) Number of requests exceeded",
        "ERROR: (OperationNotAllowed) Operation is not allowed while another update is in progress",
    ] {
        let diag = classify_bootstrap_failure(raw);
        assert_eq!(diag.category, "transient_in_progress", "{raw}");
        assert!(diag.retryable);
        assert!(diag.remediation_ko.contains("재개"));
    }
    assert!(classify_bootstrap_failure("ERROR: (AnotherOperationInProgress) x Retry-After: 120")
        .remediation
        .contains("120 seconds"));

    // W4-14: LA workspace key / registry password / shared keys never reach logs.
    let red = redact_log_secrets(
        "az containerapp env create --logs-workspace-key c2VjcmV0LWtleS0x== --registry-password Pa55w0rd!\n{\"primarySharedKey\": \"AAAAprimary==\", \"secondarySharedKey\": \"BBBBsecondary==\", \"sharedKey\": \"CCCCshared\"}",
    );
    for leaked in ["c2VjcmV0LWtleS0x", "Pa55w0rd!", "AAAAprimary", "BBBBsecondary", "CCCCshared"] {
        assert!(!red.contains(leaked), "{leaked} leaked: {red}");
    }
}

#[tokio::test]
async fn resume_immutability_guard_uses_all_completed_stages_not_stages_before_resume() {
    let ctx = make_ctx(None);
    {
        let mut s = ctx.session.write().unwrap();
        s.phase = String::from("failed");
        s.retained_plan = Some(resume::RetainedExecutionPlan {
            network_access_mode: String::from("private-backends"),
            region: String::from("koreacentral"),
            resource_group: String::from("rg-fdai-test"),
            ..Default::default()
        });
        s.execution = Some(sample_exec(
            "failed",
            &["providers_rg", "acr_images", "identities_rbac", "database", "entra_app", "runtime_infra"],
        ));
    }
    for (payload, expected) in [
        (json!({"resume_from_stage": "providers_rg", "network_access_mode": "public"}), "network_mode_immutable_after_infra"),
        (json!({"resume_from_stage": "providers_rg", "region": "eastus"}), "region_immutable_after_rg_creation"),
    ] {
        let guard = ctx.session.write().unwrap();
        let (resp, _) = resume::handle_resume_action(&ctx, guard, payload.as_object().unwrap());
        let (status, body) = body_json(resp).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"], expected);
    }
}

#[tokio::test]
async fn restart_with_live_orphan_blocks_resume_until_kill_and_foreign_lease_is_untouched() {
    let dir = tmp_dir("fdai-orphan-test");
    let path = dir.join("bootstrap-checkpoint.json");
    let mut orphan = std::process::Command::new("sh")
        .args(["-c", "sleep 30"])
        .process_group(0)
        .spawn()
        .unwrap();
    let pid = orphan.id();
    let mut exec = sample_exec("running", &["providers_rg"]);
    exec.child_process = Some(ChildProcessInfo {
        pid,
        pgid: pid,
        start_token: crate::hub_bootstrap_exec::process_start_token(pid),
        hub_pid: 4_000_001,
        started_at: None,
    });
    let ckpt = json!({
        "phase": "working",
        "retained_plan": {"install_target": "console", "resource_group": "rg-fdai-test"},
        "execution": exec,
    });
    std::fs::write(&path, serde_json::to_vec(&ckpt).unwrap()).unwrap();

    let ctx = make_ctx(Some(path.clone()));
    {
        let mut s = ctx.session.write().unwrap();
        checkpoint::hydrate_from_disk_if_present(&mut s, Some(&path));
        assert_eq!(s.execution.as_ref().unwrap().status, "still_running");
        assert_eq!(s.error_code.as_deref(), Some("deployment_process_still_running"));
        assert!(s.is_busy());
        assert!(s.execution.as_ref().unwrap().stage_timings.iter().all(|t| t.status != "active"));
    }
    let guard = ctx.session.write().unwrap();
    let (resp, _) = resume::handle_resume_action(&ctx, guard, &Map::new());
    let (status, body) = body_json(resp).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "deployment_process_still_running");
    assert_eq!(body["actions"][0], "kill_orphan");
    let guard = ctx.session.write().unwrap();
    let (resp, _) = resume::handle_reset_or_cancel_action(&ctx, guard, "reset");
    assert_eq!(resp.status(), StatusCode::CONFLICT, "reset must not silently abandon a live orphan");

    let guard = ctx.session.write().unwrap();
    let (resp, _) = stop::handle_kill_orphan_action(&ctx, guard);
    let (status, body) = body_json(resp).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["stop_summary"]["termination"]["signal"], "SIGTERM");
    assert_eq!(body["execution"]["status"], "interrupted");
    let _ = orphan.wait();
    // `wait` reaps only the shell. The `sleep` it forked stays in the group until init reaps it,
    // so the group disappears shortly after. The limit stays below the SIGKILL grace period and
    // the 30s sleep, so only SIGTERM reaching the whole group can satisfy it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while crate::hub_bootstrap_exec::process_group_alive(pid) {
        assert!(std::time::Instant::now() < deadline, "orphan process group survived SIGTERM");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    // W4-8: a checkpoint owned by another live Hub is neither promoted nor rewritten.
    let mut working = sample_exec("running", &[]);
    working.child_process = None;
    let raw = serde_json::to_vec(&json!({"phase": "working", "retained_plan": {}, "execution": working})).unwrap();
    std::fs::write(&path, &raw).unwrap();
    let holder = json!({
        "hub_pid": std::os::unix::process::parent_id(),
        "start_token": crate::hub_bootstrap_exec::process_start_token(std::os::unix::process::parent_id()),
        "host": std::env::var("HOSTNAME").ok().or_else(|| std::fs::read_to_string("/etc/hostname").ok()).map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).unwrap_or_else(|| String::from("localhost")),
        "job_id": "job-other",
        "acquired_at": "2026-12-24T00:00:00Z",
        "acquired_at_unix": now_unix_secs(),
    });
    std::fs::write(lease::lease_path_for(&path), serde_json::to_vec(&holder).unwrap()).unwrap();
    let ctx2 = make_ctx(Some(path.clone()));
    {
        let mut s = ctx2.session.write().unwrap();
        checkpoint::hydrate_from_disk_if_present(&mut s, Some(&path));
        assert_eq!(s.error_code.as_deref(), Some("bootstrap_checkpoint_locked"));
    }
    assert_eq!(std::fs::read(&path).unwrap(), raw, "foreign-owned checkpoint must not be rewritten");
    let guard = ctx2.session.write().unwrap();
    let (resp, _) = resume::handle_resume_action(&ctx2, guard, &Map::new());
    let (status, body) = body_json(resp).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "bootstrap_checkpoint_locked");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_quarantine_is_capped_and_stale_active_timings_reset_on_hydrate() {
    let dir = tmp_dir("fdai-quarantine-test");
    let path = dir.join("bootstrap-checkpoint.json");
    for ts in 1..=7u64 {
        std::fs::write(dir.join(format!("bootstrap-checkpoint.json.corrupt.{ts}")), b"x").unwrap();
    }
    std::fs::write(&path, b"{not json").unwrap();
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    checkpoint::hydrate_from_disk_if_present(&mut s, Some(&path));
    let remaining: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".corrupt."))
        .collect();
    assert_eq!(remaining.len(), 5, "{remaining:?}");
    assert!(!remaining.iter().any(|n| n.ends_with(".corrupt.1")), "oldest quarantine pruned");

    let mut failed = sample_exec("failed", &["providers_rg"]);
    for t in &mut failed.stage_timings {
        if t.id == "acr_images" {
            t.status = String::from("active");
        }
    }
    let ckpt = json!({"phase": "failed", "retained_plan": {}, "execution": failed});
    std::fs::write(&path, serde_json::to_vec(&ckpt).unwrap()).unwrap();
    let mut s2 = new_bootstrap_session(BootstrapDefaults::from_env());
    checkpoint::hydrate_from_disk_if_present(&mut s2, Some(&path));
    assert_eq!(s2.phase, "failed");
    assert!(s2.execution.as_ref().unwrap().stage_timings.iter().all(|t| t.status != "active"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn final_result_merge_preserves_concurrent_session_changes() {
    let mut live = new_bootstrap_session(BootstrapDefaults::from_env());
    live.execution = Some(sample_exec("running", &[]));
    let mut next = live.clone();
    let base = live.log_seq;
    // Concurrent change while the deploy ran: account refresh + a new log line.
    live.accounts = vec![json!({"id": "22222222-2222-2222-2222-222222222222"})];
    live.push_log("info", "accounts", "Refreshed active read-only Azure CLI subscription.");
    // Finalization result.
    next.phase = String::from("failed");
    next.execution.as_mut().unwrap().status = String::from("failed");
    next.push_log("error", "execute", "Failure classified as deployment_error");
    finalize::merge_result_fields(&mut live, next, base);
    assert_eq!(live.phase, "failed");
    assert_eq!(live.execution.as_ref().unwrap().status, "failed");
    assert_eq!(live.accounts.len(), 1, "concurrent accounts refresh must survive");
    let msgs: Vec<&str> = live.logs.iter().map(|e| e.message.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("Refreshed active")));
    assert!(msgs.iter().any(|m| m.contains("deployment_error")));
    let seqs: Vec<u64> = live.logs.iter().map(|e| e.seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "log sequence stays strictly increasing");
}

#[tokio::test]
async fn review_freezes_policy_argv_overrides_into_digest_payload_and_plan() {
    use crate::hub_bootstrap_policy_inspector as pi;
    let mut pol = pi::ReadOnlyPolicyInspection::not_measured("x");
    pol.status = String::from("measured");
    pol.error = None;
    pol.https_only_storage_mandated = true;
    assert_eq!(
        pi::policy_inspection_argv_overrides("container-apps", "postgres-aca", Some(&pol)),
        vec![String::from("--storage-type"), String::from("AzureFile")]
    );
    assert_eq!(
        pi::sanitize_policy_argv_overrides(&[String::from("--evil"), String::from("--aks-disable-local-accounts")]),
        vec![String::from("--aks-disable-local-accounts")]
    );
    let mut argv = vec![String::from("--storage-type"), String::from("NfsAzureFile")];
    pi::append_policy_argv_overrides(&mut argv, &[String::from("--storage-type"), String::from("AzureFile")]);
    assert_eq!(argv.len(), 2, "explicit operator flag wins");

    let ctx = make_ctx(None);
    let install = |probe: bool| {
        let ctx = Arc::clone(&ctx);
        let pol = pol.clone();
        async move {
            let csrf = {
                let mut s = ctx.session.write().unwrap();
                s.review = None;
                s.review_expires_at_unix = None;
                s.phase = String::from("idle");
                s.permissions_probe = probe.then(|| crate::hub_bootstrap_permissions::AzurePermissionsProbe {
                    checked_at: String::new(),
                    subscription_id: String::new(),
                    account_user: None,
                    probed_matrix_key: Some(String::from("container-apps|postgres-aca|public")),
                    probed_resource_group: None,
                    writable_resource_groups: Vec::new(),
                    can_register_providers: true,
                    permission_scope: Some(String::from("subscription")),
                    subscription_role: String::from("verified"),
                    rbac_delegation: String::from("verified"),
                    entra_directory: String::from("verified"),
                    policy_and_providers: String::from("verified"),
                    split_privilege_mode: false,
                    registered_providers: 0,
                    total_providers: 0,
                    missing_providers: Vec::new(),
                    rp_register_commands: Vec::new(),
                    runtime_discovery_registered_providers: 0,
                    runtime_discovery_total_providers: 0,
                    runtime_discovery_missing_providers: Vec::new(),
                    runtime_discovery_rp_commands: Vec::new(),
                    policy_inspection: Some(pol),
                    detail: String::new(),
                    detail_ko: String::new(),
                });
                s.csrf_token.clone()
            };
            let req = fdai_http_runtime::axum::http::Request::builder()
                .method("POST")
                .uri("/setup/api/actions")
                .header("host", "127.0.0.1")
                .header("origin", "http://127.0.0.1")
                .header("x-fdai-csrf", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"action": "install", "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "region": "koreacentral",
                        "network_access_mode": "public"
                    }})
                    .to_string(),
                ))
                .unwrap();
            body_json(handle_setup_api_actions(State(ctx), req).await).await
        }
    };
    let (status, with_probe) = install(true).await;
    assert_eq!(status, StatusCode::OK, "{with_probe}");
    assert_eq!(with_probe["review"]["policy_argv_overrides"], json!(["--storage-type", "AzureFile"]));
    assert!(with_probe["review"]["details"].as_array().unwrap().iter().any(|d| d
        .as_str()
        .is_some_and(|t| t.contains("Azure Policy-derived deploy options"))));
    let (_, without) = install(false).await;
    assert_eq!(without["review"]["policy_argv_overrides"], json!([]));
    assert_ne!(with_probe["review"]["digest"], without["review"]["digest"]);
}

#[test]
fn redact_bootstrap_log_line_scrubs_secrets_tokens_and_private_keys() {
    assert_eq!(
        redact_bootstrap_log_line("Authorization: Bearer eyJhbGciOiJSUzI1NiJ9.secret.sig done"),
        "Authorization: Bearer [REDACTED] done"
    );
    assert_eq!(
        redact_bootstrap_log_line("url=https://x.blob.core.windows.net/c?sig=abc123&sv=2023"),
        "url=https://x.blob.core.windows.net/c?sig=[REDACTED]&sv=2023"
    );
    assert_eq!(
        redact_bootstrap_log_line("-----BEGIN PRIVATE KEY-----"),
        "[REDACTED_PRIVATE_KEY_MATERIAL]"
    );
}

#[test]
fn the_sign_in_handoff_survives_log_masking() {
    let lib = include_str!("../../../scripts/deployment/azure/lib/entra-app.sh");
    let filters: String = lib.split('\'').filter(|part| part.contains("$app.api")).collect();
    assert!(filters.contains("requestedAccessTokenVersion: 2") && filters.contains("preAuthorizedApplications"));
    let access = "for id in \"00000000-0000-0000-0000-000000000001\"; do for scope in \"/subscriptions/s\"; do\n  az role assignment create --role \"Reader\" --scope \"$scope\" -o none\ndone; done";
    let line = format!(
        "FDAI_NETWORK_ACTUALS_JSON={}",
        json!({"owner_role_handoff": {"assigned": false, "app_setup_required": true, "grant_cli": filters}, "hub_dns_link_cli": "az network private-dns link vnet create", "pending_access_cli": access})
    );
    let masked = crate::hub_bootstrap_exec::redact_log_secrets(&line);
    let actuals = crate::hub_bootstrap_whitelist::extract_network_actuals(&masked).expect("actuals");
    let handoff = actuals.owner_role_handoff.expect("handoff");
    assert!(handoff.app_setup_required);
    assert_eq!(handoff.grant_cli.as_deref(), Some(filters.as_str()));
    assert_eq!(actuals.hub_dns_link_cli.as_deref(), Some("az network private-dns link vnet create"));
    assert_eq!(actuals.pending_access_cli.as_deref(), Some(access));
}

#[test]
fn the_region_token_tag_stays_readable_in_printed_commands() {
    let command = r#"az group create --name "rg" --tags "fdai:region-token=krc" "env=prd""#;
    assert_eq!(redact_bootstrap_log_line(command), command);
    let tags = r#"{"fdai:region-token": "krc"}"#;
    assert_eq!(redact_bootstrap_log_line(tags), tags);
    assert_eq!(
        redact_bootstrap_log_line("deploy-token=abc access_token=def"),
        "deploy-token=[REDACTED] access_token=[REDACTED]"
    );
}

#[test]
fn a_new_installation_keeps_the_network_mode_that_the_hub_was_started_with() {
    let mut defaults = BootstrapDefaults::from_env();
    defaults.network_access_mode = String::from("private-backends");
    defaults.egress.egress_mode = Some(String::from("udr"));
    defaults.console_allowed_cidrs = Some(String::from("10.0.0.0/8"));
    let mut s = new_bootstrap_session(defaults);
    s.phase = String::from("ready");
    s.network_access_mode = String::from("private");
    s.egress.egress_mode = Some(String::from("nat"));
    s.vnet_cidr = Some(String::from("10.1.0.0/24"));
    s.clear_completed_session_if_ready();
    assert_eq!((s.network_access_mode.as_str(), s.egress.egress_mode.as_deref()), ("private-backends", Some("udr")));
    assert_eq!(s.console_allowed_cidrs.as_deref(), Some("10.0.0.0/8"));
    assert!(s.vnet_cidr.is_none());
}

#[test]
fn an_error_that_names_its_cause_gets_the_matching_advice() {
    for (log, category) in [
        ("ERROR: FDAI_ENTRA_CLIENT_SECRET_FILE contains a stale/mismatched secret for Entra app a (AADSTS7000215) and automatic credential reset failed: Insufficient privileges", "entra_client_secret_invalid"),
        ("ERROR: AADSTS50011: The redirect URI specified in the request does not match", "entra_redirect_not_ready"),
        ("ERROR: (AuthorizationFailed) no authorization to perform action 'Microsoft.Authorization/policyDefinitions/read'", "policy_read_denied"),
        ("ERROR: Release '0.6.58' on https://hub.example.com has no prebuilt OCI container registry (distributions.oci.registry)", "release_not_installable"),
        ("ERROR: no published, non-recalled release matched version='9.9.9' channel='any'", "release_not_installable"),
        ("ERROR: Source build requires a full FDAI repository checkout (Cargo.toml) and the Rust 'cargo' toolchain.", "release_not_installable"),
        ("ERROR: the resource group 'rg' already runs FDAI 0.6.37. An installation cannot go back to 0.6.15. Choose 0.6.37 or a newer version.", "older_release_version"),
        ("ERROR: the resource group 'rg' already runs FDAI in the private ACA environment 'e'. It cannot be converted to --network-mode public.", "network_mode_differs"),
        ("psql:0001.sql:4: ERROR:  relation \"incident\" does not exist", "database_schema_mismatch"),
        ("ERROR:  relation \"incident\" already exists", "database_schema_mismatch"),
        ("ERROR: the following arguments are required: --resource-group/-g", "azure_cli_argument_error"),
        ("ERROR: 'identity' is misspelled or not recognized by the system.", "azure_cli_argument_error"),
        ("ERROR: AKS Private PostgreSQL migration job failed; printing job logs:", "database_readiness_or_migration"),
        ("ERROR: job mig never started, because Azure could not get its image from the private registry. Resume to try again.\nERROR: ACA PostgreSQL migration job did not succeed (execution=e, status=Failed)", "acr_pull_rbac_propagation"),
        ("ERROR: FATAL: the database system is starting up", "database_readiness_or_migration"),
        ("ERROR: AADSTS700082: The refresh token has expired due to inactivity.", "azure_auth_expired"),
    ] {
        assert_eq!(crate::hub_bootstrap_exec::classify_bootstrap_failure(log).category, category, "{log}");
    }
    let secret = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "ERROR: FDAI_ENTRA_CLIENT_SECRET_FILE contains a stale/mismatched secret for Entra app a (AADSTS7000215)\n\
         --- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---\naz ad app credential reset --id a --append\n--- FDAI_PRIVILEGED_HANDOFF_END ---",
    );
    assert!(secret.is_handoff && secret.handoff_commands.is_some() && secret.remediation.contains("client secret"), "{secret:?}");
    let tag = "ERROR: (RequestDisallowedByPolicy) Resource 'rg' was disallowed by policy. Policy: 'Resource group tag rule'.";
    assert!(crate::hub_bootstrap_exec::classify_bootstrap_failure(tag).retryable);
}
