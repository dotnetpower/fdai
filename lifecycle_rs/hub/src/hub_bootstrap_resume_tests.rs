// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::resume::{exec_spec_for_plan, RetainedExecutionPlan};
use super::{apply_stage_progress_event, init_stage_timings, new_bootstrap_session, BootstrapExecutionRecord};
use crate::hub_bootstrap::{build_bootstrap_routes_with_test_executor, BootstrapDefaults};
use crate::hub_bootstrap_exec::{
    parse_stage_marker, resolve_failed_stage, stages_before, validate_resume_stage,
    StageProgressEvent,
};
use crate::hub_state::LifecycleHubState;
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::Arc;

/// Status reads, 50 ms apart, before a test gives up: at least 30 s, because a CI machine can be busy.
/// Each loop ends as soon as the state that it waits for is there.
const STATUS_POLLS: usize = 600;

#[tokio::test]
async fn failed_install_records_stage_checkpoint_and_resumes_from_failed_stage() {
    assert_eq!(
        parse_stage_marker("FDAI_STAGE_START=identities_rbac\n"),
        Some(StageProgressEvent::Started(String::from("identities_rbac")))
    );
    assert_eq!(
        parse_stage_marker("FDAI_STAGE_DONE=acr_images"),
        Some(StageProgressEvent::Completed(String::from("acr_images")))
    );
    assert_eq!(
        parse_stage_marker("FDAI_STAGE_SKIPPED=providers_rg"),
        Some(StageProgressEvent::Skipped(String::from("providers_rg")))
    );
    assert_eq!(parse_stage_marker("FDAI_STAGE_START=bad;rm -rf"), None);
    assert!(validate_resume_stage("console", "identities_rbac").is_ok());
    assert!(validate_resume_stage("console", "nonexistent").is_err());
    assert!(validate_resume_stage("lifecycle-hub", "verify").is_ok());
    assert_eq!(
        stages_before(
            "console",
            "identities_rbac",
            &[
                String::from("providers_rg"),
                String::from("acr_images"),
                String::from("database"),
            ]
        ),
        vec![String::from("providers_rg"), String::from("acr_images")]
    );
    assert_eq!(
        resolve_failed_stage(
            "console",
            Some("identities_rbac"),
            &[String::from("providers_rg"), String::from("acr_images")],
            &[],
            None,
            "",
        ),
        Some(String::from("identities_rbac"))
    );

    let tmp_dir = std::env::temp_dir().join(format!(
        "fdai-resume-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let argv_log = tmp_dir.join("argv.log");
    let mock_script = tmp_dir.join("mock-deploy.sh");
    let script_body = format!(
        r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "{argv_log}"
RESUME=""
while [[ $# -gt 0 ]]; do
  if [[ "$1" == "--resume-from" ]]; then
RESUME="$2"
shift 2
  else
shift
  fi
done
if [[ -z "$RESUME" ]]; then
  echo "FDAI_STAGE_START=providers_rg"
  echo "FDAI_STAGE_DONE=providers_rg"
  echo "FDAI_STAGE_START=acr_images"
  echo "FDAI_STAGE_DONE=acr_images"
  echo "FDAI_STAGE_START=identities_rbac"
  echo "ERROR: Current Azure identity lacks Microsoft.Authorization/roleAssignments/write" >&2
  echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---" >&2
  echo "az role assignment create --assignee-object-id \"00000000-0000-0000-0000-00000000a0e0\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"/subscriptions/s/acr\"" >&2
  echo "--- FDAI_PRIVILEGED_HANDOFF_END ---" >&2
  exit 1
fi
if [[ "$RESUME" != "identities_rbac" ]]; then
  echo "ERROR: expected --resume-from identities_rbac, got '$RESUME'" >&2
  exit 9
fi
echo "FDAI_STAGE_SKIPPED=providers_rg"
echo "FDAI_STAGE_SKIPPED=acr_images"
for st in identities_rbac database entra_app runtime_infra db_migrations workloads_verify; do
  echo "FDAI_STAGE_START=$st"
  echo "FDAI_STAGE_DONE=$st"
done
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=public): https://console-resumed.example.invalid"
exit 0
"#,
        argv_log = argv_log.display()
    );
    std::fs::write(&mock_script, script_body).unwrap();
    std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700)).unwrap();

    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_bootstrap_routes_with_test_executor(
        Arc::clone(&hub),
        BootstrapDefaults::public_network(),
        mock_script.clone(),
        true,
    )
    .with_state(hub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let origin = format!("http://127.0.0.1:{port}");
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
        let c = client.clone();
        async move {
            let mut b = HyperRequest::builder()
                .method(method)
                .uri(format!("http://127.0.0.1:{port}{path}"));
            if body.is_some() {
                b = b.header("content-type", "application/json");
            }
            for (k, v) in extra {
                b = b.header(k, v);
            }
            let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
            let resp = c.request(req).await.unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
        }
    };

    let (_, st0) = send("GET", "/setup/api/status", vec![], None).await;
    let csrf = st0["csrf_token"].as_str().unwrap().to_string();
    assert_eq!(st0["telemetry"]["deploy_stages"].as_array().unwrap().len(), 8);

    let (inst_code, inst_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-aca",
                    "region": "koreacentral"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(inst_code, StatusCode::OK);
    let req_id = inst_json["request_id"].as_str().unwrap().to_string();
    let rev_id = inst_json["review"]["id"].as_str().unwrap().to_string();
    let digest = inst_json["review"]["digest"].as_str().unwrap().to_string();
    let confirm = inst_json["review"]["confirmation_required"]
        .as_str()
        .unwrap()
        .to_string();

    let (dec_code, dec_json) = send(
        "POST",
        "/setup/api/decisions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "approved": true,
                "request_id": req_id,
                "review_id": rev_id,
                "digest": digest,
                "confirmation": confirm,
                "execute_live": true
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(dec_code, StatusCode::OK);
    assert_eq!(dec_json["phase"], "working");

    let mut paused = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
        if st["phase"] != "working" {
            paused = st;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(paused["phase"], "blocked");
    assert_eq!(paused["execution"]["failed_stage"], "identities_rbac");
    assert_eq!(
        paused["execution"]["completed_stages"],
        json!(["providers_rg", "acr_images"])
    );
    assert_eq!(
        paused["telemetry"]["resume_checkpoint"]["can_resume_in_place"],
        true
    );
    assert_eq!(
        paused["telemetry"]["resume_checkpoint"]["resume_from_stage"],
        "identities_rbac"
    );
    assert_eq!(
        paused["telemetry"]["resume_checkpoint"]["completed_count"],
        2
    );

    let (bad_res_code, bad_res_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "resume",
                "payload": { "resume_from_stage": "not_a_real_stage" }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(bad_res_code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_res_json["error"], "invalid_resume_stage");

    let (res_code, res_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(json!({ "action": "resume", "payload": {} }).to_string()),
    )
    .await;
    assert_eq!(res_code, StatusCode::OK);
    assert_eq!(res_json["phase"], "working");
    assert_eq!(res_json["action"], "resume");
    assert_eq!(res_json["execution"]["resume_from_stage"], "identities_rbac");
    assert_eq!(
        res_json["execution"]["completed_stages"],
        json!(["providers_rg", "acr_images"])
    );

    let mut done = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
        if st["phase"] != "working" {
            done = st;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(done["phase"], "ready");
    assert_eq!(done["deployment_ready"], true);
    assert_eq!(done["console_url"], "https://console-resumed.example.invalid");
    assert!(done["execution"]["failed_stage"].is_null());
    assert_eq!(
        done["execution"]["skipped_stages"],
        json!(["providers_rg", "acr_images"])
    );

    let logged = std::fs::read_to_string(&argv_log).unwrap();
    let lines: Vec<&str> = logged.lines().collect();
    assert_eq!(lines.len(), 2, "expected 2 invocations, got: {logged}");
    assert!(!lines[0].contains("--resume-from"));
    assert!(
        lines[1].contains("--resume-from identities_rbac"),
        "resumed run missing --resume-from identities_rbac: {}",
        lines[1]
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
    srv.abort();
}

#[tokio::test]
async fn state_reconcile_tracks_repaired_and_skipped_stages_without_resume_flag() {
    assert_eq!(
        parse_stage_marker("FDAI_STAGE_REPAIRED=runtime_infra\n"),
        Some(StageProgressEvent::Repaired(String::from("runtime_infra")))
    );
    assert_eq!(
        resolve_failed_stage(
            "console",
            None,
            &[],
            &[],
            None,
            "FDAI_STAGE_SKIPPED=providers_rg\nFDAI_STAGE_START=acr_images\nFDAI_STAGE_REPAIRED=acr_images\nFDAI_STAGE_START=identities_rbac\nERROR: boom"
        ),
        Some(String::from("identities_rbac"))
    );

    let tmp_dir = std::env::temp_dir().join(format!(
        "fdai-reconcile-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let mock_script = tmp_dir.join("mock-reconcile.sh");
    let script_body = r#"#!/usr/bin/env bash
set -euo pipefail
echo "FDAI_STAGE_SKIPPED=providers_rg"
echo "FDAI_STAGE_START=acr_images"
echo "FDAI_STAGE_REPAIRED=acr_images"
echo "FDAI_STAGE_SKIPPED=identities_rbac"
echo "FDAI_STAGE_SKIPPED=database"
echo "FDAI_STAGE_SKIPPED=entra_app"
echo "FDAI_STAGE_START=runtime_infra"
echo "FDAI_STAGE_REPAIRED=runtime_infra"
echo "FDAI_STAGE_SKIPPED=db_migrations"
echo "FDAI_STAGE_START=workloads_verify"
echo "FDAI_STAGE_DONE=workloads_verify"
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=public): https://console-reconciled.example.invalid"
exit 0
"#;
    std::fs::write(&mock_script, script_body).unwrap();
    std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700)).unwrap();

    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_bootstrap_routes_with_test_executor(
        Arc::clone(&hub),
        BootstrapDefaults::public_network(),
        mock_script.clone(),
        true,
    )
    .with_state(hub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let origin = format!("http://127.0.0.1:{port}");
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
        let c = client.clone();
        async move {
            let mut b = HyperRequest::builder()
                .method(method)
                .uri(format!("http://127.0.0.1:{port}{path}"));
            if body.is_some() {
                b = b.header("content-type", "application/json");
            }
            for (k, v) in extra {
                b = b.header(k, v);
            }
            let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
            let resp = c.request(req).await.unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
        }
    };

    let (_, st0) = send("GET", "/setup/api/status", vec![], None).await;
    let csrf = st0["csrf_token"].as_str().unwrap().to_string();

    let (inst_code, inst_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-aca",
                    "region": "westus3"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(inst_code, StatusCode::OK);
    let req_id = inst_json["request_id"].as_str().unwrap().to_string();
    let rev_id = inst_json["review"]["id"].as_str().unwrap().to_string();
    let digest = inst_json["review"]["digest"].as_str().unwrap().to_string();
    let confirm = inst_json["review"]["confirmation_required"]
        .as_str()
        .unwrap()
        .to_string();

    let (dec_code, _) = send(
        "POST",
        "/setup/api/decisions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "approved": true,
                "request_id": req_id,
                "review_id": rev_id,
                "digest": digest,
                "confirmation": confirm,
                "execute_live": true
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(dec_code, StatusCode::OK);

    let mut done = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
        if st["phase"] != "working" {
            done = st;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(done["phase"], "ready");
    assert_eq!(done["deployment_ready"], true);
    assert_eq!(
        done["execution"]["skipped_stages"],
        json!([
            "providers_rg",
            "identities_rbac",
            "database",
            "entra_app",
            "db_migrations"
        ])
    );
    assert_eq!(
        done["execution"]["repaired_stages"],
        json!(["acr_images", "runtime_infra"])
    );
    let timings = done["execution"]["stage_timings"].as_array().unwrap();
    assert_eq!(
        timings.iter().find(|t| t["id"] == "acr_images").unwrap()["status"],
        "repaired"
    );
    assert_eq!(
        timings.iter().find(|t| t["id"] == "runtime_infra").unwrap()["status"],
        "repaired"
    );
    assert_eq!(
        timings.iter().find(|t| t["id"] == "providers_rg").unwrap()["status"],
        "skipped"
    );
    assert_eq!(
        timings.iter().find(|t| t["id"] == "workloads_verify").unwrap()["status"],
        "completed"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
    srv.abort();
}

#[test]
fn skipped_stage_records_start_time_and_activates_next_pending_stage() {
    let mut s = super::new_bootstrap_session(BootstrapDefaults::from_env());
    let started_at = String::from("2026-12-23T12:58:00Z");
    let mut timings = super::init_stage_timings("console", &[]);
    timings[0].status = String::from("active");
    timings[0].started_at = Some(started_at.clone());
    s.execution = Some(super::BootstrapExecutionRecord {
        job_id: String::from("job-stage-advance"),
        request_id: String::from("req-1"),
        review_id: String::from("rev-1"),
        status: String::from("running"),
        dry_run: false,
        install_target: String::from("console"),
        runtime_platform: String::from("container-apps"),
        database_placement: String::from("postgres-aca"),
        region: String::from("koreacentral"),
        resource_group: Some(String::from("rg-test")),
        started_at,
        finished_at: None,
        exit_code: None,
        command_preview: String::from("deploy-console-azure.sh"),
        console_url: None,
        error_code: None,
        log_tail: String::new(),
        current_stage: Some(String::from("providers_rg")),
        completed_stages: Vec::new(),
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: None,
        stage_timings: timings,
        job_kind: String::new(),
        child_process: None,
        notes: Vec::new(),
    });

    super::apply_stage_progress_event(
        &mut s,
        "job-stage-advance",
        StageProgressEvent::Skipped(String::from("providers_rg")),
    );

    let exec = s.execution.as_ref().unwrap();
    assert_eq!(exec.current_stage.as_deref(), Some("acr_images"));
    let st0 = exec.stage_timings.iter().find(|t| t.id == "providers_rg").unwrap();
    assert_eq!(st0.status, "skipped");
    assert!(st0.started_at.is_some());
    assert!(st0.finished_at.is_some());

    let st1 = exec.stage_timings.iter().find(|t| t.id == "acr_images").unwrap();
    assert_eq!(st1.status, "active");
    let precheck_started_at = st1.started_at.clone();
    assert!(precheck_started_at.is_some());

    // Subsequent explicit Started event keeps the original precheck start timestamp and single active stage.
    super::apply_stage_progress_event(
        &mut s,
        "job-stage-advance",
        StageProgressEvent::Started(String::from("acr_images")),
    );
    let exec = s.execution.as_ref().unwrap();
    let st1_after = exec.stage_timings.iter().find(|t| t.id == "acr_images").unwrap();
    assert_eq!(st1_after.status, "active");
    assert_eq!(st1_after.started_at, precheck_started_at);
    assert_eq!(
        exec.stage_timings.iter().filter(|t| t.status == "active").count(),
        1
    );
}

#[tokio::test]
async fn dry_run_policy_conflict_blocks_and_inline_resume_updates_tags_region_and_network() {
    use super::{
        handle_setup_api_actions, handle_setup_api_decisions, handle_setup_api_status,
        new_bootstrap_session, BootstrapContext, Router, RwLock, get, post,
    };
    use std::sync::Mutex;

    let tmp_dir = std::env::temp_dir().join(format!(
        "fdai-dryrun-policy-resume-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let argv_log = tmp_dir.join("argv.log");
    let mock_script = tmp_dir.join("mock-dryrun.sh");
    let script_body = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\nprintf '%s\\n' \"$*\" >> \"{}\"\necho '[deploy-console-azure] DRY-RUN plan (no Azure changes applied):'\nexit 0\n",
        argv_log.display()
    );
    std::fs::write(&mock_script, script_body).unwrap();
    std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700)).unwrap();

    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let defaults = BootstrapDefaults::from_env();
    let ctx = Arc::new(BootstrapContext {
        hub: Arc::clone(&hub),
        session: RwLock::new(new_bootstrap_session(defaults)),
        active_task_seq: std::sync::atomic::AtomicU64::new(0),
        active_task: Mutex::new(None),
        checkpoint_path: None,
        checkpoint_io_lock: Arc::new(Mutex::new(())),
        test_script_override: Some((mock_script.clone(), false)),
    });

    // Pre-populate a measured read-only policy inspection with custom allowed tag values,
    // allowed locations, and public network access restriction.
    {
        let mut s = ctx.session.write().unwrap();
        let mut allowed_tags = std::collections::BTreeMap::new();
        allowed_tags.insert(
            String::from("env"),
            vec![
                String::from("prd"),
                String::from("dev"),
                String::from("qas"),
                String::from("poc"),
                String::from("com"),
            ],
        );
        let pol = crate::hub_bootstrap_policy_inspector::ReadOnlyPolicyInspection {
            status: String::from("measured"),
            total_assignments_scanned: 3,
            public_network_access_restricted: true,
            shared_key_or_dataplane_restricted: false,
            https_only_storage_mandated: false,
            storage_default_deny_mandated: false,
            local_auth_disabled_mandated: false,
            subnet_nsg_mandated: false,
            https_ingress_only_mandated: false,
            aks_local_accounts_disabled: false,
            allowed_locations_restricted: true,
            allowed_locations: vec![String::from("koreacentral")],
            private_endpoint_mandated: false,
            tag_or_naming_restricted: true,
            required_tags: vec![String::from("env")],
            allowed_tag_values: allowed_tags,
            constraints: Vec::new(),
            recommendations: Vec::new(),
            recommendations_ko: Vec::new(),
            error: None,
            truncated: false,
            total_assignments_listed: 0,
            exempted_assignments: 0,
            effects_resolved_from_definitions: 0,
        };
        s.permissions_probe = Some(crate::hub_bootstrap_permissions::AzurePermissionsProbe {
            checked_at: String::from("2026-12-23T00:00:00Z"),
            subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            account_user: Some(String::from("admin@example.com")),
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
            registered_providers: 7,
            total_providers: 7,
            missing_providers: Vec::new(),
            rp_register_commands: Vec::new(),
            runtime_discovery_registered_providers: 7,
            runtime_discovery_total_providers: 7,
            runtime_discovery_missing_providers: Vec::new(),
            runtime_discovery_rp_commands: Vec::new(),
            policy_inspection: Some(pol),
            detail: String::new(),
            detail_ko: String::new(),
        });
    }

    let app: Router = Router::new()
        .route("/setup/api/status", get(handle_setup_api_status))
        .route("/setup/api/actions", post(handle_setup_api_actions))
        .route("/setup/api/decisions", post(handle_setup_api_decisions))
        .with_state(Arc::clone(&ctx));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let origin = format!("http://127.0.0.1:{port}");
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
        let c = client.clone();
        async move {
            let mut b = HyperRequest::builder()
                .method(method)
                .uri(format!("http://127.0.0.1:{port}{path}"));
            if body.is_some() {
                b = b.header("content-type", "application/json");
            }
            for (k, v) in extra {
                b = b.header(k, v);
            }
            let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
            let resp = c.request(req).await.unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
        }
    };

    let (_, st0) = send("GET", "/setup/api/status", vec![], None).await;
    let csrf = st0["csrf_token"].as_str().unwrap().to_string();

    // 1. Configure a plan that violates tag policy (env=prod), region (eastus), and network (public).
    let (inst_code, inst_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-aca",
                    "region": "eastus",
                    "network_access_mode": "public",
                    "resource_tags": "env=prod, service=fdai"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(inst_code, StatusCode::OK);
    let req_id = inst_json["request_id"].as_str().unwrap().to_string();
    let rev_id = inst_json["review"]["id"].as_str().unwrap().to_string();
    let digest = inst_json["review"]["digest"].as_str().unwrap().to_string();
    let confirm = inst_json["review"]["confirmation_required"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. Execute dry-run: must catch tag policy conflict BEFORE live apply!
    let (dec_code, _) = send(
        "POST",
        "/setup/api/decisions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "approved": true,
                "request_id": req_id,
                "review_id": rev_id,
                "digest": digest,
                "confirmation": confirm,
                "execute_live": false
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(dec_code, StatusCode::OK);

    let mut blocked_status = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
        if st["phase"] != "working" {
            blocked_status = st;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(blocked_status["phase"], "blocked");
    assert_eq!(blocked_status["error_code"], "dry_run_policy_conflict");
    assert_eq!(blocked_status["execution"]["dry_run"], true);
    assert_eq!(blocked_status["last_failure_diagnosis"]["category"], "azure_policy_denied");
    assert_eq!(
        blocked_status["last_failure_diagnosis"]["allowed_tag_values"]["env"],
        json!(["prd", "dev", "qas", "poc", "com"])
    );

    // 3. A switch to a private network needs a reviewed outbound path, so resume refuses it and
    //    leaves the retained plan as it was.
    let (net_code, net_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(json!({"action": "resume", "payload": {"network_access_mode": "private-backends"}}).to_string()),
    )
    .await;
    assert_eq!(net_code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(net_json["error"], "network_change_needs_new_plan");
    let (_, kept) = send("GET", "/setup/api/status", vec![], None).await;
    assert_eq!(kept["phase"], "blocked");
    assert_eq!(kept["guided_profile"]["network_access_mode"], "public");

    // 4. Inline modify tags + region via resume WITHOUT resetting!
    let (res_code, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "resume",
                "payload": {
                    "resource_tags": "env=prd, service=fdai",
                    "region": "koreacentral"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(res_code, StatusCode::OK);

    let mut passed_status = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, st) = send("GET", "/setup/api/status", vec![], None).await;
        if st["phase"] != "working" {
            passed_status = st;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(passed_status["phase"], "unverified");
    assert_eq!(passed_status["execution"]["dry_run"], true);
    assert_eq!(passed_status["execution"]["status"], "succeeded");
    assert_eq!(passed_status["guided_profile"]["region"], "koreacentral");
    assert_eq!(passed_status["guided_profile"]["network_access_mode"], "public");
    assert_eq!(passed_status["guided_profile"]["resource_tags"]["env"], "prd");

    let logged = std::fs::read_to_string(&argv_log).unwrap_or_default();
    let last_line = logged.lines().last().unwrap_or("");
    assert!(last_line.contains("--region koreacentral"), "last_line={last_line}");
    assert!(!last_line.contains("--network-mode"), "last_line={last_line}");
    assert!(last_line.contains("env=prd"), "last_line={last_line}");

    srv.abort();
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn audit_regression_utf8_redaction_cidr_classification_stage_and_scripts() {
    // 1. UTF-8 multi-byte safety in redact_bootstrap_log_line (no panic when byte 2048 splits Korean char)
    let korean_long = format!("{} bearer tok1 token=abc secret=xyz", "가".repeat(700));
    let redacted_line = crate::hub_bootstrap::redact_bootstrap_log_line(&korean_long);
    assert!(redacted_line.len() <= 2048);

    // 2. Secret redaction catches AccountKey, embedded FDAI_DB_DSN, compact JSON tokens, quoted SAS
    let secret_log = concat!(
        "DefaultEndpointsProtocol=https;AccountName=sttest;AccountKey=SUPERSECRETKEY==;EndpointSuffix=core.windows.net\n",
        "FDAI_DB_DSN=postgresql://fdai:DbPass123@pg.internal:5432/fdai\n",
        "{\"type\":\"bearer\",\"accessToken\":\"EYJ_COMPACT_SECRET\"}\n",
        "\"https://st.blob.core.windows.net/c/f?sv=2022&sig=MY_SAS_SIG\""
    );
    let cleaned = crate::hub_bootstrap_exec::redact_log_secrets(secret_log);
    assert!(!cleaned.contains("SUPERSECRETKEY"), "AccountKey leaked: {cleaned}");
    assert!(!cleaned.contains("DbPass123"), "DB DSN password leaked: {cleaned}");
    assert!(!cleaned.contains("EYJ_COMPACT_SECRET"), "Compact JSON token leaked: {cleaned}");
    assert!(!cleaned.contains("MY_SAS_SIG"), "Quoted SAS sig leaked: {cleaned}");

    // 3. Private/RFC1918 CIDRs rejected for external Console HTTPS allowlist
    for private_cidr in ["10.0.0.0/24", "172.16.0.1/32", "192.168.1.0/24", "127.0.0.1/32", "100.64.0.1/32"] {
        assert_eq!(
            crate::hub_bootstrap_validation::validate_optional_cidr_list(private_cidr),
            Err("invalid_console_allowed_cidrs_private_ip"),
            "private CIDR {private_cidr} must be rejected"
        );
    }
    assert_eq!(
        crate::hub_bootstrap_validation::validate_optional_cidr_list("203.0.113.10/32"),
        Ok(String::from("203.0.113.10/32"))
    );

    // 4. Failure classification & multi-line JSON error detail compaction
    let rbac_envoy = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "HTTP 403 Forbidden\nRBAC: access denied",
    );
    assert_eq!(rbac_envoy.category, "console_ingress_ip_restricted");
    assert!(rbac_envoy.retryable);

    let dns_fail = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "ERROR: (InvalidParameterValueInContainerTemplate) failed to resolve registry 'acr.azurecr.io': lookup acr.azurecr.io on 10.0.0.1:53: no such host",
    );
    assert_eq!(dns_fail.category, "transient_dns_propagation");
    assert!(dns_fail.retryable);

    let mig_multiline = "FDAI_STAGE_START=db_migrations\nERROR: ACA PostgreSQL migration job did not succeed (execution=job-1, status=Failed): {\n  \"status\": \"Failed\",\n  \"detailedStatus\": { \"reason\": \"OOMKilled\" }\n}";
    let mig_diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(mig_multiline);
    assert_eq!(mig_diag.category, "database_readiness_or_migration");
    let det = mig_diag.error_detail.as_deref().unwrap_or("");
    assert!(det.contains("OOMKilled"), "multi-line JSON detail must not truncate at '{{': {det}");

    // Bare "14:29:00" or UUID containing "429" must NOT trigger 429 throttling
    let non_429 = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "[14:29:00] job=00004290-1111-2222-3333-444444444444\nERROR: unexpected crash",
    );
    assert_ne!(non_429.category, "transient_network_or_throttling");

    // 5. Stage progress regression: skipping providers_rg while db_migrations is active must NOT jump to workloads_verify
    let mut sess = new_bootstrap_session(BootstrapDefaults::from_env());
    let prior = vec![
        String::from("providers_rg"),
        String::from("acr_images"),
        String::from("identities_rbac"),
        String::from("database"),
        String::from("entra_app"),
        String::from("runtime_infra"),
    ];
    let mut timings = init_stage_timings("console", &prior);
    if let Some(t) = timings.iter_mut().find(|t| t.id == "db_migrations") {
        t.status = String::from("active");
        t.started_at = Some(String::from("2026-12-23T00:00:00Z"));
    }
    sess.execution = Some(BootstrapExecutionRecord {
        job_id: String::from("job-stage-test"),
        request_id: String::from("req-1"),
        review_id: String::from("rev-1"),
        status: String::from("running"),
        dry_run: false,
        install_target: String::from("console"),
        runtime_platform: String::from("container-apps"),
        database_placement: String::from("postgres-aca"),
        region: String::from("koreacentral"),
        resource_group: Some(String::from("rg-test")),
        started_at: String::from("2026-12-23T00:00:00Z"),
        finished_at: None,
        exit_code: None,
        command_preview: String::from("deploy"),
        console_url: None,
        error_code: None,
        log_tail: String::new(),
        current_stage: Some(String::from("db_migrations")),
        completed_stages: prior,
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: Some(String::from("db_migrations")),
        stage_timings: timings,
        job_kind: String::new(),
        child_process: None,
        notes: Vec::new(),
    });
    apply_stage_progress_event(&mut sess, "job-stage-test", StageProgressEvent::Skipped(String::from("providers_rg")));
    let exec = sess.execution.as_ref().unwrap();
    assert_eq!(exec.current_stage.as_deref(), Some("db_migrations"));
    let active_count = exec.stage_timings.iter().filter(|t| t.status == "active").count();
    assert_eq!(active_count, 1);
    assert_eq!(exec.stage_timings.iter().find(|t| t.id == "workloads_verify").unwrap().status, "pending");

    // 6. Audit-only Azure Policy assignment must NOT block dry-run evaluate_plan_against_policy
    let audit_pol = crate::hub_bootstrap_policy_inspector::inspect_policy_assignments_from_json(
        &serde_json::json!([{
            "name": "asb-audit-pna",
            "displayName": "Audit public network access on storage accounts",
            "enforcementMode": "Default",
            "parameters": { "effect": { "value": "Audit" } },
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        }]),
    );
    assert!(!audit_pol.public_network_access_restricted);
    assert!(
        crate::hub_bootstrap_policy_inspector::evaluate_plan_against_policy(
            "koreacentral",
            "production",
            "console",
            "public",
            &BTreeMap::new(),
            &audit_pol,
        )
        .is_none()
    );

    // 7. Shell script hardening invariants
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deploy_sh = std::fs::read_to_string(repo_root.join("scripts/deployment/azure/deploy-console-azure.sh")).unwrap();
    assert!(deploy_sh.contains("Cleared ${_removed_stale_cidrs} stale Console HTTPS ingress IP restriction rule(s)"));
    assert!(deploy_sh.contains("root_redirect=302->entra"));
    assert!(deploy_sh.contains("--append --display-name"));
    let lic_sh = std::fs::read_to_string(repo_root.join("scripts/deployment/azure/console-installation-licensing.sh")).unwrap();
    assert!(lic_sh.contains("refusing to overwrite secrets with an empty array"));
    assert!(lic_sh.contains("console_url=\"http://${ca_console}\""));
    let hub_sh = std::fs::read_to_string(repo_root.join("scripts/deployment/azure/deploy-lifecycle-hub-azure.sh")).unwrap();
    assert!(hub_sh.contains("if [[ \"$h_code\" == \"403\" && \"$effective_mode\" != \"full-private\" && -n \"$ALLOWED_CIDRS\" ]]"));
    assert!(hub_sh.contains("Cleared ${_h_removed} stale Lifecycle Hub HTTPS ingress IP restriction rule(s)"));
}

#[test]
fn stage_started_keeps_monotonic_order_and_clears_unverified_completed_below_active() {
    let mut sess = new_bootstrap_session(BootstrapDefaults::from_env());
    let prior = vec![
        String::from("providers_rg"),
        String::from("acr_images"),
        String::from("identities_rbac"),
        String::from("database"),
    ];
    let mut timings = init_stage_timings("console", &prior);
    if let Some(t) = timings.iter_mut().find(|t| t.id == "entra_app") {
        t.status = String::from("active");
        t.started_at = Some(String::from("2026-12-24T06:47:00Z"));
    }
    sess.execution = Some(BootstrapExecutionRecord {
        job_id: String::from("job-monotonic"),
        request_id: String::from("req-1"),
        review_id: String::from("rev-1"),
        status: String::from("running"),
        dry_run: false,
        install_target: String::from("console"),
        runtime_platform: String::from("container-apps"),
        database_placement: String::from("postgres-aca"),
        region: String::from("koreacentral"),
        resource_group: Some(String::from("rg-test")),
        started_at: String::from("2026-12-24T06:47:00Z"),
        finished_at: None,
        exit_code: None,
        command_preview: String::from("deploy"),
        console_url: None,
        error_code: None,
        log_tail: String::new(),
        current_stage: Some(String::from("entra_app")),
        completed_stages: prior,
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: Some(String::from("entra_app")),
        stage_timings: timings,
        job_kind: String::from("deploy"),
        child_process: None,
        notes: Vec::new(),
    });

    // If stage 2 drifts and starts, unverified completed rows below it (3, 4) and active stage 5
    // must reset to pending so the UI never displays completed stages below an active stage.
    apply_stage_progress_event(
        &mut sess,
        "job-monotonic",
        StageProgressEvent::Skipped(String::from("providers_rg")),
    );
    apply_stage_progress_event(
        &mut sess,
        "job-monotonic",
        StageProgressEvent::Started(String::from("acr_images")),
    );
    // A stage that waits repeats its marker. The operator sees its start once.
    apply_stage_progress_event(&mut sess, "job-monotonic", StageProgressEvent::Started(String::from("acr_images")));
    assert_eq!(sess.logs.iter().filter(|l| l.message.starts_with("Stage started: acr_images")).count(), 1);
    let exec = sess.execution.as_ref().unwrap();
    assert_eq!(exec.current_stage.as_deref(), Some("acr_images"));
    let status_of = |id: &str| {
        exec.stage_timings
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .status
            .as_str()
    };
    assert_eq!(status_of("providers_rg"), "skipped");
    assert_eq!(status_of("acr_images"), "active");
    assert_eq!(status_of("identities_rbac"), "pending");
    assert_eq!(status_of("database"), "pending");
    assert_eq!(status_of("entra_app"), "pending");

    // If a later stage starts directly while an earlier stage is still active, complete the
    // earlier stage rather than resetting it backward to pending.
    apply_stage_progress_event(
        &mut sess,
        "job-monotonic",
        StageProgressEvent::Started(String::from("identities_rbac")),
    );
    let exec = sess.execution.as_ref().unwrap();
    let st_acr = exec.stage_timings.iter().find(|t| t.id == "acr_images").unwrap();
    assert_eq!(st_acr.status, "completed");
    assert!(st_acr.finished_at.is_some());
    assert_eq!(
        exec.stage_timings
            .iter()
            .find(|t| t.id == "identities_rbac")
            .unwrap()
            .status,
        "active"
    );
}

#[tokio::test]
async fn resume_starts_live_stage_timings_sequentially_from_stage_one() {
    let tmp = std::env::temp_dir().join(format!(
        "fdai-resume-seq-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    let script = tmp.join("mock-deploy.sh");
    let flag = tmp.join("failed-once");
    let body = format!(
        r#"#!/usr/bin/env bash
set -euo pipefail
if [[ ! -f "{flag}" ]]; then
  touch "{flag}"
  for st in providers_rg acr_images identities_rbac database; do
    echo "FDAI_STAGE_START=$st"
    echo "FDAI_STAGE_DONE=$st"
  done
  echo "FDAI_STAGE_START=entra_app"
  echo "ERROR: transient entra failure" >&2
  exit 2
fi
sleep 0.6
echo "FDAI_STAGE_SKIPPED=providers_rg"
echo "FDAI_STAGE_START=acr_images"
echo "FDAI_STAGE_REPAIRED=acr_images"
echo "FDAI_STAGE_SKIPPED=identities_rbac"
echo "FDAI_STAGE_SKIPPED=database"
for st in entra_app runtime_infra db_migrations workloads_verify; do
  echo "FDAI_STAGE_START=$st"
  echo "FDAI_STAGE_DONE=$st"
done
echo "[deploy-console-azure] READY (ACA, db=self-hosted, network=private-backends): https://console-seq.example.invalid"
exit 0
"#,
        flag = flag.display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();

    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_bootstrap_routes_with_test_executor(
        Arc::clone(&hub),
        BootstrapDefaults::public_network(),
        script,
        true,
    )
    .with_state(hub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });

    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let send = |method: &'static str, path: &'static str, csrf: Option<&str>, body: Option<Value>| {
        let client = client.clone();
        let uri = format!("http://127.0.0.1:{port}{path}");
        let csrf = csrf.map(str::to_string);
        async move {
            let mut req = HyperRequest::builder()
                .method(method)
                .uri(&uri)
                .header("host", format!("127.0.0.1:{port}"))
                .header("origin", format!("http://127.0.0.1:{port}"))
                .header("sec-fetch-site", "same-origin");
            if let Some(c) = csrf {
                req = req.header("x-fdai-csrf", c);
            }
            let payload = match body {
                Some(v) => {
                    req = req.header("content-type", "application/json");
                    Bytes::from(serde_json::to_vec(&v).unwrap())
                }
                None => Bytes::new(),
            };
            let resp = client.request(req.body(Full::new(payload)).unwrap()).await.unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            (status, val)
        }
    };

    let (_, st0) = send("GET", "/setup/api/status", None, None).await;
    let csrf = st0["csrf_token"].as_str().unwrap().to_string();
    let (code, plan_resp) = send(
        "POST",
        "/setup/api/actions",
        Some(&csrf),
        Some(json!({
            "action": "install",
            "payload": {
                "runtime_platform": "container-apps",
                "database_placement": "postgres-aca",
                "region": "koreacentral",
                "resource_group": "rg-seq-test"
            }
        })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "install plan failed: {plan_resp}");
    let rev = &plan_resp["review"];
    let (dcode, dec_resp) = send(
        "POST",
        "/setup/api/decisions",
        Some(&csrf),
        Some(json!({
            "approved": true,
            "request_id": plan_resp["request_id"],
            "review_id": rev["id"],
            "digest": rev["digest"],
            "confirmation": rev["confirmation_required"],
            "execute_live": true
        })),
    )
    .await;
    assert_eq!(dcode, StatusCode::OK, "decision failed: {dec_resp}");

    // Wait for first run to fail at entra_app.
    let mut failed = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, cur) = send("GET", "/setup/api/status", None, None).await;
        if cur["phase"] == "failed" {
            failed = cur;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(failed["phase"], "failed");
    assert_eq!(
        failed["telemetry"]["resume_checkpoint"]["resume_from_stage"],
        "entra_app"
    );

    // Resume: initial live state must start sequentially at providers_rg (not optimistically at
    // entra_app with stages 2..4 marked completed and empty timestamps).
    let (rcode, resumed) = send(
        "POST",
        "/setup/api/actions",
        Some(&csrf),
        Some(json!({ "action": "resume", "payload": {} })),
    )
    .await;
    assert_eq!(rcode, StatusCode::OK);
    assert_eq!(resumed["execution"]["resume_from_stage"], "entra_app");
    assert_eq!(resumed["execution"]["current_stage"], "providers_rg");
    let initial_timings = resumed["execution"]["stage_timings"].as_array().unwrap();
    assert_eq!(initial_timings[0]["id"], "providers_rg");
    assert_eq!(initial_timings[0]["status"], "active");
    assert!(initial_timings[0]["started_at"].as_str().is_some());
    for row in &initial_timings[1..] {
        assert_eq!(row["status"], "pending", "later stage must start pending: {row}");
    }

    // Wait for completion and confirm every stage has non-empty start and finish timestamps.
    let mut ready = Value::Null;
    for _ in 0..STATUS_POLLS {
        let (_, cur) = send("GET", "/setup/api/status", None, None).await;
        if cur["phase"] == "ready" {
            ready = cur;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(ready["phase"], "ready");
    let final_timings = ready["execution"]["stage_timings"].as_array().unwrap();
    for row in final_timings {
        assert!(row["started_at"].as_str().is_some(), "missing started_at: {row}");
        assert!(row["finished_at"].as_str().is_some(), "missing finished_at: {row}");
    }

    srv.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn completed_and_skipped_events_normalize_earlier_active_and_later_unverified_stages() {
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    let mut timings = init_stage_timings(
        "console",
        &[String::from("identities_rbac"), String::from("database")],
    );
    timings[0].status = String::from("active");
    timings[0].started_at = Some(String::from("2026-12-24T06:00:00Z"));
    s.execution = Some(BootstrapExecutionRecord {
        job_id: String::from("job-mono-skip"),
        request_id: String::from("req-1"),
        review_id: String::from("rev-1"),
        status: String::from("running"),
        dry_run: false,
        install_target: String::from("console"),
        runtime_platform: String::from("container-apps"),
        database_placement: String::from("postgres-aca"),
        region: String::from("koreacentral"),
        resource_group: Some(String::from("rg-test")),
        started_at: String::from("2026-12-24T06:00:00Z"),
        finished_at: None,
        exit_code: None,
        command_preview: String::new(),
        console_url: None,
        error_code: None,
        log_tail: String::new(),
        current_stage: Some(String::from("providers_rg")),
        completed_stages: vec![String::from("identities_rbac"), String::from("database")],
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: None,
        stage_timings: timings,
        job_kind: String::from("deploy"),
        child_process: None,
        notes: Vec::new(),
    });

    // If stage 2 emits Skipped directly while stage 1 was still active and stages 3-4 had
    // unverified completed rows, stage 1 completes (never reverts to pending), stage 2 is
    // skipped, stage 3 becomes active, and stage 4 resets to pending.
    apply_stage_progress_event(
        &mut s,
        "job-mono-skip",
        StageProgressEvent::Skipped(String::from("acr_images")),
    );
    let exec = s.execution.as_ref().unwrap();
    assert_eq!(exec.stage_timings[0].status, "completed");
    assert!(exec.stage_timings[0].finished_at.is_some());
    assert_eq!(exec.stage_timings[1].status, "skipped");
    assert_eq!(exec.stage_timings[2].id, "identities_rbac");
    assert_eq!(exec.stage_timings[2].status, "active");
    assert_eq!(exec.stage_timings[3].id, "database");
    assert_eq!(exec.stage_timings[3].status, "pending");
    assert_eq!(exec.current_stage.as_deref(), Some("identities_rbac"));
}

#[tokio::test]
async fn ready_session_allows_fresh_reset_and_direct_reinstall_without_stale_state() {
    use super::{handle_setup_api_actions, new_bootstrap_session, BootstrapContext, RwLock};
    use fdai_http_runtime::axum::body::Body;
    use fdai_http_runtime::axum::extract::State;
    use fdai_http_runtime::axum::http::Request;

    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let mut initial = new_bootstrap_session(BootstrapDefaults::public_network());
    initial.phase = String::from("ready");
    initial.deployment_ready = true;
    initial.request_id = Some(String::from("req-finished-001"));
    initial.console_url = Some(String::from("https://old-console.example.invalid"));
    initial.install_target = String::from("lifecycle-hub");
    initial.hub_app_name = Some(String::from("ca-fdai-hub-old"));
    initial.hub_entra_bound = true;
    initial.resource_group = Some(String::from("rg-fdai-old-custom"));
    initial.console_allowed_cidrs = Some(String::from("203.0.113.10/32"));
    initial.console_entra_app_id = Some(String::from("11111111-1111-1111-1111-111111111111"));
    initial.console_owner_id = Some(String::from("22222222-2222-2222-2222-222222222222"));
    initial.network_access_mode = String::from("private-backends");
    initial.egress = crate::hub_bootstrap_egress::EgressProfile::parse(Some("existing"), None, None).unwrap();
    initial.naming.mode = String::from("custom");
    initial.naming.org_code = String::from("acme");
    initial.stencil_profile_json = Some(String::from("{\"stencil_id\":\"custom-1\"}"));
    initial.stencil_profile_summary = Some(json!({ "watermark_free": true }));
    initial.last_decision = Some(json!({ "approved": true, "resource_group": "rg-fdai-old-custom" }));
    initial.accounts = vec![json!({
        "id": "00000000-0000-0000-0000-00000000a060",
        "name": "Demo Sub",
        "tenant_id": "11111111-1111-1111-1111-111111111111",
        "user": "ops@example.com"
    })];
    let csrf = initial.csrf_token.clone();

    let ckpt_path = std::env::temp_dir().join(format!(
        "fdai-hub-ready-reinstall-ckpt-{}.json",
        super::generate_hex_random(8)
    ));
    std::fs::write(&ckpt_path, b"{\"stale\":true}").unwrap();

    let ctx = Arc::new(BootstrapContext {
        hub: Arc::clone(&hub),
        session: RwLock::new(initial),
        active_task_seq: std::sync::atomic::AtomicU64::new(0),
        active_task: std::sync::Mutex::new(None),
        checkpoint_path: Some(ckpt_path.clone()),
        checkpoint_io_lock: Arc::new(std::sync::Mutex::new(())),
        test_script_override: None,
    });

    let post_action = |body: Value| {
        let ctx = Arc::clone(&ctx);
        let csrf = csrf.clone();
        async move {
            let req = Request::builder()
                .method("POST")
                .uri("/setup/api/actions")
                .header("host", "127.0.0.1:8021")
                .header("origin", "http://127.0.0.1:8021")
                .header("content-type", "application/json")
                .header("x-fdai-csrf", csrf)
                .body(Body::from(body.to_string()))
                .unwrap();
            let resp = handle_setup_api_actions(State(ctx), req).await;
            let status = resp.status();
            let bytes = fdai_http_runtime::axum::body::to_bytes(resp.into_body(), 1024 * 1024)
                .await
                .unwrap();
            let val: Value = serde_json::from_slice(&bytes).unwrap();
            (status, val)
        }
    };

    // 1. Direct install from `ready` (e.g. navigating back to Step 2) clears stale completion
    //    state and creates a fresh review switching back from lifecycle-hub to console.
    let (st_install, install_json) = post_action(json!({
        "action": "install",
        "payload": {
            "install_target": "console",
            "runtime_platform": "aks",
            "database_placement": "postgres-flex",
            "region": "japaneast",
            "resource_group": "rg-fdai-second-jp"
        }
    }))
    .await;
    assert_eq!(st_install, StatusCode::OK, "install from ready must succeed: {install_json}");
    assert_eq!(install_json["phase"], "review");
    assert_eq!(install_json["deployment_ready"], false);
    assert!(install_json["console_url"].is_null());
    assert!(install_json["execution"].is_null());
    assert!(install_json["last_decision"].is_null());
    assert_eq!(install_json["review"]["target"]["install_target"], "console");
    assert!(install_json["guided_profile"]["hub_image"].is_null());
    assert_eq!(install_json["review"]["target"]["runtime_platform"], "aks");
    assert_eq!(install_json["review"]["target"]["region"], "japaneast");
    assert_eq!(install_json["review"]["target"]["resource_group"], "rg-fdai-second-jp");
    assert_ne!(install_json["request_id"], "req-finished-001");
    assert!(!ckpt_path.exists(), "starting a fresh install must clear any stale on-disk checkpoint");

    // 2. Restore `ready` and verify `reset` from `ready` clears per-environment overrides
    //    (including stencil profile) while preserving the signed-in Azure account.
    {
        let mut g = ctx.session.write().unwrap();
        g.phase = String::from("ready");
        g.deployment_ready = true;
        g.request_id = Some(String::from("req-finished-002"));
        g.console_url = Some(String::from("https://second-console.example.invalid"));
        g.install_target = String::from("lifecycle-hub");
        g.resource_group = Some(String::from("rg-fdai-old-custom"));
        g.console_allowed_cidrs = Some(String::from("203.0.113.10/32"));
        g.console_entra_app_id = Some(String::from("11111111-1111-1111-1111-111111111111"));
        g.console_owner_id = Some(String::from("22222222-2222-2222-2222-222222222222"));
        g.network_access_mode = String::from("private-backends");
        g.naming.mode = String::from("custom");
        g.naming.org_code = String::from("acme");
        g.stencil_profile_json = Some(String::from("{\"stencil_id\":\"custom-1\"}"));
        g.stencil_profile_summary = Some(json!({ "watermark_free": true }));
        g.hub_entra_bound = true;
    }

    let (st_reset, reset_json) = post_action(json!({ "action": "reset", "payload": {} })).await;
    assert_eq!(st_reset, StatusCode::OK);
    assert_eq!(reset_json["phase"], "idle");
    assert_eq!(reset_json["deployment_ready"], false);
    assert!(reset_json["request_id"].is_null());
    assert!(reset_json["console_url"].is_null());
    assert!(reset_json["last_decision"].is_null());
    assert_eq!(reset_json["accounts"].as_array().map(Vec::len), Some(1));
    assert_eq!(reset_json["guided_profile"]["install_target"], "console");
    assert_eq!(reset_json["guided_profile"]["resource_group_mode"], "auto");
    assert_eq!(reset_json["guided_profile"]["network_access_mode"], "public");
    assert!(reset_json["guided_profile"]["console_allowed_cidrs"].is_null());
    assert!(reset_json["guided_profile"]["console_entra_app_id"].is_null());
    assert!(reset_json["guided_profile"]["console_owner_id"].is_null());
    assert_eq!(reset_json["guided_profile"]["stencil_profile_loaded"], false);
    assert!(reset_json["guided_profile"]["stencil_profile_summary"].is_null());
    assert_eq!(reset_json["guided_profile"]["naming"]["mode"], "caf");
    assert_eq!(reset_json["guided_profile"]["naming"]["org_code"], "");

    // 3. Switching accounts / re-signing in from `ready` must clear stale `request_id`,
    //    `deployment_ready`, and per-environment overrides so tenant-specific settings never leak.
    {
        let mut g = ctx.session.write().unwrap();
        g.phase = String::from("ready");
        g.deployment_ready = true;
        g.request_id = Some(String::from("req-finished-003"));
        g.console_url = Some(String::from("https://third-console.example.invalid"));
        g.hub_entra_bound = true;
        g.last_decision = Some(json!({ "approved": true }));
        g.requested_subscription_id = Some(String::from("00000000-0000-0000-0000-00000000a060"));
        g.resource_group = Some(String::from("rg-tenant-a-custom"));
        g.console_entra_app_id = Some(String::from("11111111-1111-1111-1111-111111111111"));
        g.console_owner_id = Some(String::from("22222222-2222-2222-2222-222222222222"));
        g.stencil_profile_json = Some(String::from("{\"stencil_id\":\"tenant-a\"}"));
        g.naming.mode = String::from("custom");
        g.naming.org_code = String::from("tenanta");
        g.clear_completed_session_if_ready();
        assert_eq!(g.phase, "idle");
        assert!(!g.deployment_ready);
        assert!(g.request_id.is_none());
        assert!(g.console_url.is_none());
        assert!(!g.hub_entra_bound);
        assert!(g.last_decision.is_none());
        assert!(g.requested_subscription_id.is_none());
        assert!(g.resource_group.is_none());
        assert!(g.console_entra_app_id.is_none());
        assert!(g.console_owner_id.is_none());
        assert!(g.stencil_profile_json.is_none());
        assert_eq!(g.naming.mode, "caf");
        assert_eq!(g.naming.org_code, "");
    }

    // 4. Applying a Step-2 `configure` patch (e.g. policy override) while `phase == "ready"`
    //    must transition out of `ready` cleanly without keeping stale `console_url`/`request_id`.
    {
        let mut g = ctx.session.write().unwrap();
        g.phase = String::from("ready");
        g.deployment_ready = true;
        g.request_id = Some(String::from("req-finished-004"));
        g.console_url = Some(String::from("https://fourth-console.example.invalid"));
    }
    let (st_cfg, cfg_json) = post_action(json!({
        "action": "configure",
        "payload": {
            "region": "westus3",
            "network_access_mode": "private-backends"
        }
    }))
    .await;
    assert_eq!(st_cfg, StatusCode::OK, "configure from ready must succeed: {cfg_json}");
    assert_eq!(cfg_json["phase"], "idle");
    assert_eq!(cfg_json["deployment_ready"], false);
    assert!(cfg_json["request_id"].is_null());
    assert!(cfg_json["console_url"].is_null());
    assert_eq!(cfg_json["guided_profile"]["region"], "westus3");
    assert_eq!(cfg_json["guided_profile"]["network_access_mode"], "private-backends");
}

#[test]
fn the_installation_report_choice_reaches_the_installer_and_survives_a_restart() {
    let args = |plan: &RetainedExecutionPlan| exec_spec_for_plan(plan, None).unwrap().argv;
    let mut plan = RetainedExecutionPlan {
        resource_group: String::from("rg-fdai-report"),
        release_hub_url: String::from("https://hub.example.com"),
        ..RetainedExecutionPlan::default()
    };
    assert!(!args(&plan).iter().any(|a| a == "--installation-report"));
    for (choice, value) in [(true, "on"), (false, "off")] {
        plan.installation_report = Some(choice);
        let saved = serde_json::to_string(&plan).unwrap();
        let resumed: RetainedExecutionPlan = serde_json::from_str(&saved).unwrap();
        assert!(args(&resumed).windows(2).any(|w| w == ["--installation-report", value]));
    }
    // A checkpoint from before the choice existed still opens.
    let mut old = serde_json::to_value(&plan).unwrap();
    old.as_object_mut().unwrap().remove("installation_report");
    let old: RetainedExecutionPlan = serde_json::from_value(old).unwrap();
    assert_eq!(old.installation_report, None);
}
